#include "storage.h"
#include <dirent.h>
#include <fcntl.h>
#include <stdlib.h>

typedef struct Directory {
    DIR *dir;
    char *path;
    struct Directory *parent;
} Directory;

typedef struct {
    Directory *current;
    char *root, *registered, **excluded;
} Scan;

static gboolean under(const char *path, const char *root) {
    size_t n = strlen(root);
    return !strncmp(path, root, n) && (n == 1 || !path[n] || path[n] == '/');
}
static gboolean excluded(Scan *scan, const char *path) {
    for (char **p = scan->excluded; *p; ++p) if (under(path, *p)) return TRUE;
    return FALSE;
}
static gboolean package(const char *name) {
    const char *suffix = strrchr(name, '.');
    const char *types[] = {".app", ".bundle", ".framework", ".pkg", ".plugin", ".photoslibrary", ".musiclibrary", NULL};
    for (int i = 0; suffix && types[i]; ++i) if (!g_ascii_strcasecmp(suffix, types[i])) return TRUE;
    return FALSE;
}

static int pop(Scan *scan) {
    Directory *d = scan->current;
    scan->current = d->parent;
    g_free(d->path);
    DIR *dir = d->dir;
    g_free(d);
    return closedir(dir);
}

static gboolean push(Scan *scan, const char *path) {
    int fd = open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) return FALSE;
    DIR *dir = fdopendir(fd);
    if (!dir) { int err = errno; close(fd); errno = err; return FALSE; }
    Directory *next = g_new(Directory, 1);
    *next = (Directory){dir, g_strdup(path), scan->current};
    scan->current = next;
    return TRUE;
}

void lw_scan_release(void *raw) {
    Scan *scan = raw;
    while (scan->current) pop(scan);
    g_free(scan->root);
    g_free(scan->registered);
    g_strfreev(scan->excluded);
    g_free(scan);
}

void *lw_scan_open(void *root, const char *registered, const char *const *paths, size_t count, char **error) {
    if (lw_is_main_thread()) { fail(error, "Folder scans must run on a worker thread"); return NULL; }
    if (!root || *(char *)root != '/' || *registered != '/') {
        fail(error, "Folder scan requires absolute file locations"); return NULL;
    }
    Scan *scan = g_new0(Scan, 1);
    scan->root = realpath(root, NULL);
    scan->registered = g_strdup(registered);
    scan->excluded = g_new0(char *, count + 1);
    for (size_t i = 0; i < count; ++i) {
        if (*paths[i] != '/') { fail(error, "Generated-path exclusions must be absolute"); goto bad; }
        scan->excluded[i] = realpath(paths[i], NULL);
        if (!scan->excluded[i]) scan->excluded[i] = g_canonicalize_filename(paths[i], NULL);
    }
    if (!scan->root || !g_file_test(scan->root, G_FILE_TEST_IS_DIR)) {
        fail(error, "Music source is not a folder"); goto bad;
    }
    if (excluded(scan, scan->root)) {
        fail(error, "Choose your original music folder. LocalWave's generated cache cannot be used as a source."); goto bad;
    }
    if (push(scan, scan->root)) return scan;
    fail(error, g_strerror(errno));
bad:
    lw_scan_release(scan);
    return NULL;
}

int lw_scan_next(void *raw, LWScanEntry *out, char **error) {
    Scan *scan = raw;
    while (scan->current) {
        // fts can lose a readdir error at EOF. Never commit a partial listing as a deletion.
        Directory *d = scan->current;
        errno = 0;
        struct dirent *entry = readdir(d->dir);
        if (!entry) {
            if (errno || pop(scan)) goto bad;
            continue;
        }
        const char *name = entry->d_name;
        if (*name == '.' || !g_utf8_validate(name, -1, NULL)) continue;
        g_autofree char *path = g_build_filename(d->path, name, NULL);
        if (excluded(scan, path)) continue;
        struct stat st;
        if (fstatat(dirfd(d->dir), name, &st, AT_SYMLINK_NOFOLLOW)) goto bad;
        if (S_ISLNK(st.st_mode)) {
            g_autofree char *target = realpath(path, NULL);
            if (!target) {
                if (errno == ENOENT || errno == ELOOP || errno == ENOTDIR) continue;
                goto bad;
            }
            if (!under(target, scan->root) || excluded(scan, target)) continue;
            if (stat(target, &st)) goto bad;
        } else if (S_ISDIR(st.st_mode) && !package(name) && !push(scan, path)) {
            // A drive's root-only lost+found must not hide the rest of the music.
            if (errno == EACCES) continue;
            goto bad;
        }
        if (!S_ISREG(st.st_mode) && !S_ISDIR(st.st_mode)) continue;
        const char *relative = path + strlen(scan->root);
        if (*relative == '/') ++relative;
        g_autofree char *identity = g_build_filename(scan->registered, relative, NULL);
        g_autofree char *parent = g_path_get_dirname(identity);
        out->relative = g_strdup(relative);
        out->name = g_strdup(name);
        out->url = lw_normalized_file_url(identity);
        out->parent = lw_normalized_file_url(parent);
        out->directory = S_ISDIR(st.st_mode);
        out->size = out->directory ? -1 : st.st_size;
        out->modified = st.st_mtim.tv_sec + st.st_mtim.tv_nsec / 1e9;
        if (!out->url || !out->parent) { fail(error, "Could not encode an indexed file path"); return -1; }
        return 1;
    }
    return 0;
bad:
    fail(error, g_strerror(errno));
    return -1;
}
void lw_scan_entry_clear(LWScanEntry *entry) {
    g_free(entry->name); g_free(entry->relative); g_free(entry->url); g_free(entry->parent);
    *entry = (LWScanEntry){0};
}
