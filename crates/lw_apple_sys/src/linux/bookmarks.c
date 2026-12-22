#include "storage.h"

// Document portal grants survive remounts, but their FUSE device and inode may change.
static gboolean portal(const char *path) {
    g_autofree char *prefix = g_build_filename(g_get_user_runtime_dir(), "doc/", NULL);
    return g_str_has_prefix(path, prefix);
}

int lw_bookmark_create(const char *path, LWBytes *out, char **error) {
    if (!path || *path != '/') return fail(error, "Expected an absolute file path");
    struct stat st;
    if (stat(path, &st)) return fail(error, g_strerror(errno));
    g_autoptr(GVariant) value = g_variant_ref_sink(g_variant_new("(ytts)", 1,
        (guint64)st.st_dev, (guint64)st.st_ino, path));
    out->len = g_variant_get_size(value);
    out->data = g_memdup2(g_variant_get_data(value), out->len);
    return 1;
}

static gboolean matches(const char *path, guint64 dev, guint64 ino) {
    struct stat st;
    return !stat(path, &st) && ((st.st_dev == dev && st.st_ino == ino) || portal(path));
}

void *lw_bookmark_resolve(const unsigned char *data, size_t len, LWBytes *renewed, char **error) {
    if (!len) { fail(error, "Bookmark is empty"); return NULL; }
    g_autoptr(GVariant) value = g_variant_ref_sink(g_variant_new_from_data(
        G_VARIANT_TYPE("(ytts)"), data, len, FALSE, NULL, NULL));
    guint8 version;
    guint64 dev, ino;
    const char *path;
    if (g_variant_is_normal_form(value)) {
        g_variant_get(value, "(ytt&s)", &version, &dev, &ino, &path);
        if (version == 1 && *path == '/') {
            if (matches(path, dev, ino) && !access(path, R_OK)) return g_strdup(path);
            g_autofree char *parent = g_path_get_dirname(path);
            g_autoptr(GDir) dir = portal(path) ? NULL : g_dir_open(parent, 0, NULL);
            const char *name;
            while (dir && (name = g_dir_read_name(dir))) {
                if (!g_utf8_validate(name, -1, NULL)) continue;
                g_autofree char *item = g_build_filename(parent, name, NULL);
                if (matches(item, dev, ino) && !access(item, R_OK) && !g_file_test(item, G_FILE_TEST_IS_SYMLINK)) {
                    if (!lw_bookmark_create(item, renewed, error)) return NULL;
                    return g_steal_pointer(&item);
                }
            }
        }
    }
    fail(error, "Folder access has expired. Reconnect its source folder.");
    return NULL;
}
char *lw_bookmark_path(void *raw) { return g_strdup(raw); }
void *lw_bookmark_url(void *raw) { return raw; }
void lw_bookmark_release(void *raw) { g_free(raw); }
