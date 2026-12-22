#include "storage.h"
#include <fts.h>
#include <poll.h>
#include <sys/eventfd.h>
#include <sys/inotify.h>

typedef struct {
    char *root;
    int stop;
    void (*notify)(void *, const char *);
    void (*done)(void *);
    void *context;
} Observer;

static gboolean stopping(Observer *o, int timeout) {
    struct pollfd fd = {o->stop, POLLIN, 0};
    int status;
    do { status = poll(&fd, 1, timeout); } while (status < 0 && errno == EINTR);
    return status != 0;
}

static gboolean walk(Observer *o, int fd, GHashTable *dirs, GChecksum *sum) {
    char *roots[] = {o->root, NULL};
    FTS *tree = fts_open(roots, FTS_NOCHDIR | FTS_PHYSICAL | FTS_COMFOLLOW, NULL);
    if (!tree) return FALSE;
    gboolean ok = TRUE;
    unsigned n = 0;
    FTSENT *e;
    while ((e = fts_read(tree))) {
        if (!(n++ % 128) && stopping(o, 0)) { ok = FALSE; break; }
        if (e->fts_level && *e->fts_name == '.') {
            if (e->fts_info == FTS_D) fts_set(tree, e, FTS_SKIP);
            continue;
        }
        if (e->fts_info == FTS_ERR || e->fts_info == FTS_NS || e->fts_info == FTS_DNR) {
            if (!e->fts_level) ok = FALSE;
            continue;
        }
        if (sum) {
            if (e->fts_info != FTS_D && e->fts_info != FTS_F && e->fts_info != FTS_SL) continue;
            g_checksum_update(sum, (unsigned char *)e->fts_path, strlen(e->fts_path) + 1);
            g_checksum_update(sum, (unsigned char *)&e->fts_statp->st_ino, sizeof(ino_t));
            g_checksum_update(sum, (unsigned char *)&e->fts_statp->st_ctim, sizeof(struct timespec));
        } else if (e->fts_info == FTS_D) {
            int wd = inotify_add_watch(fd, e->fts_path, IN_ONLYDIR | IN_CREATE | IN_CLOSE_WRITE |
                IN_ATTRIB | IN_DELETE | IN_MOVE | IN_DELETE_SELF | IN_MOVE_SELF);
            if (wd < 0 && errno == EACCES && e->fts_level) continue;
            if (wd < 0) { ok = FALSE; break; }
            g_hash_table_insert(dirs, GINT_TO_POINTER(wd), g_strdup(e->fts_path));
        }
    }
    fts_close(tree);
    return ok;
}

// A desktop can exhaust the per-user inotify quota. Poll for coarse changes until it recovers.
static void fallback(Observer *o, unsigned char previous[32], gboolean have_previous, gboolean changed) {
    g_autoptr(GChecksum) sum = g_checksum_new(G_CHECKSUM_SHA256);
    unsigned char current[32];
    for (int i = 0; i < 30 && !stopping(o, 0); ++i) {
        gint64 started = g_get_monotonic_time();
        g_checksum_reset(sum);
        walk(o, -1, NULL, sum);
        size_t length = sizeof current;
        g_checksum_get_digest(sum, current, &length);
        if (((!i && changed) || ((i || have_previous) && memcmp(current, previous, length)))
                && !stopping(o, 0)) o->notify(o->context, NULL);
        memcpy(previous, current, length);
        // Keep a large library's rescans under 5% of the time.
        if (stopping(o, (int)MIN(60000, 1000 + (g_get_monotonic_time() - started) / 50))) return;
    }
}

static void observe(Observer *o, int fd, GHashTable *dirs) {
    struct pollfd fds[] = {{o->stop, POLLIN, 0}, {fd, POLLIN, 0}};
    g_autoptr(GHashTable) paths = g_hash_table_new_full(g_str_hash, g_str_equal, g_free, NULL);
    gint64 deadline = 0;
    for (;;) {
        int timeout = deadline ? MAX(0, (deadline - g_get_monotonic_time()) / 1000) : -1;
        int ready = poll(fds, 2, timeout);
        if (ready < 0 && errno == EINTR) continue;
        if (ready < 0 || fds[0].revents) return;
        if (!ready || (deadline && g_get_monotonic_time() >= deadline)) {
            GHashTableIter iter;
            gpointer path;
            g_hash_table_iter_init(&iter, paths);
            while (g_hash_table_iter_next(&iter, &path, NULL)) o->notify(o->context, path);
            g_hash_table_remove_all(paths);
            deadline = 0;
            continue;
        }
        _Alignas(struct inotify_event) char buffer[16384];
        ssize_t size = read(fd, buffer, sizeof buffer);
        if (size < 0 && (errno == EAGAIN || errno == EINTR)) continue;
        if (size <= 0) return;
        for (ssize_t pos = 0; pos < size;) {
            struct inotify_event *e = (void *)(buffer + pos);
            pos += sizeof *e + e->len;
            const char *parent = g_hash_table_lookup(dirs, GINT_TO_POINTER(e->wd));
            // Rebuild the watch map on directory moves, unmount or queue overflow.
            if (!parent || !e->len || (e->mask & (IN_ISDIR | IN_Q_OVERFLOW | IN_UNMOUNT | IN_IGNORED))) return;
            if (*e->name == '.') continue;
            g_hash_table_add(paths, g_build_filename(parent, e->name, NULL));
            if (g_hash_table_size(paths) > 64) return;
            if (!deadline) deadline = g_get_monotonic_time() + 200000;
        }
    }
}

static void *run(void *raw) {
    Observer *o = raw;
    unsigned char previous[32];
    gboolean polling = FALSE, changed = FALSE;
    while (!stopping(o, 0)) {
        g_autoptr(GHashTable) dirs = g_hash_table_new_full(g_direct_hash, g_direct_equal, NULL, g_free);
        int fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
        if (fd < 0 || !walk(o, fd, dirs, NULL)) {
            if (fd >= 0) close(fd);
            fallback(o, previous, polling, changed);
            changed = FALSE;
            polling = TRUE;
        } else {
            // Report a coarse change only after watches cover the new tree.
            if ((polling || changed) && !stopping(o, 0)) o->notify(o->context, NULL);
            polling = FALSE;
            observe(o, fd, dirs);
            close(fd);
            // The next full rescan covers all events in this burst, including queue overflow.
            if (stopping(o, 200)) break;
            changed = TRUE;
        }
    }
    o->done(o->context);
    close(o->stop);
    g_free(o->root);
    g_free(o);
    return NULL;
}

void *lw_observer_create(const char *path, void (*notify)(void *, const char *), void (*done)(void *), void *context) {
    int stop = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    if (stop < 0) return NULL;
    Observer *o = g_new(Observer, 1);
    *o = (Observer){g_strdup(path), stop, notify, done, context};
    GThread *thread = g_thread_try_new("lw-observer", run, o, NULL);
    if (!thread) { close(stop); g_free(o->root); g_free(o); return NULL; }
    g_thread_unref(thread);
    return o;
}
void lw_observer_release(void *raw) {
    int stop = ((Observer *)raw)->stop;
    while (eventfd_write(stop, 1) && errno == EINTR) {}
}
