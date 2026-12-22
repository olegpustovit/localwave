#include "storage.h"
#include <fts.h>
#include <stdlib.h>

typedef struct {
    FTS *tree;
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

void lw_scan_release(void *raw) {
    Scan *scan = raw;
    if (scan->tree) fts_close(scan->tree);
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
    char *roots[] = {scan->root, NULL};
    scan->tree = fts_open(roots, FTS_PHYSICAL | FTS_NOCHDIR, NULL);
    if (scan->tree) return scan;
    fail(error, g_strerror(errno));
bad:
    lw_scan_release(scan);
    return NULL;
}

int lw_scan_next(void *raw, LWScanEntry *out, char **error) {
    Scan *scan = raw;
    for (;;) {
        errno = 0;
        FTSENT *e = fts_read(scan->tree);
        if (!e && !errno) return 0;
        if (!e || e->fts_info == FTS_ERR || e->fts_info == FTS_DNR || e->fts_info == FTS_NS) {
            fail(error, g_strerror(e ? e->fts_errno : errno)); return -1;
        }
        if (!e->fts_level || e->fts_info == FTS_DP) continue;
        gboolean skip = *e->fts_name == '.' || !g_utf8_validate(e->fts_name, -1, NULL) || excluded(scan, e->fts_path);
        if (e->fts_info == FTS_D && (skip || package(e->fts_name))) fts_set(scan->tree, e, FTS_SKIP);
        if (skip) continue;
        struct stat target, *st = e->fts_statp;
        if (e->fts_info == FTS_SL) {
            g_autofree char *path = realpath(e->fts_path, NULL);
            if (!path || !under(path, scan->root) || excluded(scan, path) || stat(path, &target)) continue;
            st = &target;
        }
        if (!S_ISREG(st->st_mode) && !S_ISDIR(st->st_mode)) continue;
        const char *relative = e->fts_path + strlen(scan->root);
        if (*relative == '/') ++relative;
        g_autofree char *identity = g_build_filename(scan->registered, relative, NULL);
        g_autofree char *parent = g_path_get_dirname(identity);
        out->relative = g_strdup(relative);
        out->name = g_strdup(e->fts_name);
        out->url = lw_normalized_file_url(identity);
        out->parent = lw_normalized_file_url(parent);
        out->directory = S_ISDIR(st->st_mode);
        out->size = out->directory ? -1 : st->st_size;
        out->modified = st->st_mtim.tv_sec + st->st_mtim.tv_nsec / 1e9;
        if (!out->url || !out->parent) { fail(error, "Could not encode an indexed file path"); return -1; }
        return 1;
    }
}
void lw_scan_entry_clear(LWScanEntry *entry) {
    g_free(entry->name); g_free(entry->relative); g_free(entry->url); g_free(entry->parent);
    *entry = (LWScanEntry){0};
}
