#include "storage.h"
#include <fcntl.h>
#include <stdlib.h>

// Mount IDs identify a live grant only. Persist the mount path, which survives reboot.
typedef struct {
    uint64_t inode, mount_id;
    char path[];
} Access;

static gboolean identity(const char *path, struct statx *st) {
    unsigned mask = STATX_INO | STATX_MNT_ID;
    return !statx(AT_FDCWD, path, 0, mask, st) && (st->stx_mask & mask) == mask;
}

static char *mount_point(const char *path, struct statx *st) {
    g_autofree char *dir = realpath(path, NULL);
    if (!dir || !identity(dir, st)) return NULL;
    while (strcmp(dir, "/")) {
        g_autofree char *parent = g_path_get_dirname(dir);
        struct statx above;
        if (!identity(parent, &above)) return NULL;
        if (above.stx_mnt_id != st->stx_mnt_id) break;
        g_free(dir);
        dir = g_steal_pointer(&parent);
    }
    return g_steal_pointer(&dir);
}

static void encode(const char *path, const char *mount, guint64 ino, LWBytes *out) {
    g_autoptr(GVariant) value = g_variant_ref_sink(g_variant_new("(ytss)", 2, ino, path, mount));
    out->len = g_variant_get_size(value);
    out->data = g_memdup2(g_variant_get_data(value), out->len);
}

int lw_bookmark_create(const char *path, LWBytes *out, char **error) {
    if (!path || *path != '/') return fail(error, "Expected an absolute file path");
    struct statx st;
    g_autofree char *mount = mount_point(path, &st);
    if (!mount || !g_utf8_validate(mount, -1, NULL)) return fail(error, "Could not identify source mount");
    encode(path, mount, st.stx_ino, out);
    return 1;
}

static Access *grant(const char *path, const struct statx *st) {
    Access *a = g_malloc(sizeof *a + strlen(path) + 1);
    a->inode = st->stx_ino;
    a->mount_id = st->stx_mnt_id;
    strcpy(a->path, path);
    return a;
}

static Access *resolve(const char *path, const char *mount, guint64 ino, LWBytes *renewed) {
    struct statx st;
    g_autofree char *current = mount_point(path, &st);
    gboolean present = current && !strcmp(current, mount) && !access(path, R_OK);
    if (present && st.stx_ino == ino) return grant(path, &st);

    // Portal paths are grants; a sibling with a reused FUSE inode is not the same grant.
    g_autofree char *portal = g_build_filename(g_get_user_runtime_dir(), "doc/", NULL);
    if (!g_str_has_prefix(path, portal) && strcmp(path, mount)) {
        g_autofree char *parent = g_path_get_dirname(path);
        g_autoptr(GDir) dir = g_dir_open(parent, 0, NULL);
        const char *name;
        while (dir && (name = g_dir_read_name(dir))) {
            if (!g_utf8_validate(name, -1, NULL)) continue;
            g_autofree char *item = g_build_filename(parent, name, NULL);
            struct stat candidate;
            if (lstat(item, &candidate) || S_ISLNK(candidate.st_mode) || candidate.st_ino != ino) continue;
            struct statx found;
            g_autofree char *where = mount_point(item, &found);
            if (where && !strcmp(where, mount) && found.stx_ino == ino && !access(item, R_OK)) {
                encode(item, mount, ino, renewed);
                return grant(item, &found);
            }
        }
    }
    if (!present) return NULL;
    encode(path, mount, st.stx_ino, renewed);
    return grant(path, &st);
}

void *lw_bookmark_resolve(const unsigned char *data, size_t len, LWBytes *renewed, char **error) {
    if (!len) { fail(error, "Bookmark is empty"); return NULL; }
    g_autoptr(GVariant) value = g_variant_ref_sink(g_variant_new_from_data(
        G_VARIANT_TYPE("(ytss)"), data, len, FALSE, NULL, NULL));
    if (g_variant_is_normal_form(value)) {
        guint8 version;
        guint64 ino;
        const char *path, *mount;
        g_variant_get(value, "(yt&s&s)", &version, &ino, &path, &mount);
        if (version == 2 && *path == '/' && *mount == '/') {
            Access *a = resolve(path, mount, ino, renewed);
            if (a) return a;
        }
    }
    fail(error, "Folder access has expired. Reconnect its source folder.");
    return NULL;
}
int lw_bookmark_current(void *raw) {
    Access *a = raw;
    struct statx st;
    return identity(a->path, &st) && st.stx_ino == a->inode && st.stx_mnt_id == a->mount_id;
}
char *lw_bookmark_path(void *raw) { return g_strdup(((Access *)raw)->path); }
void *lw_bookmark_url(void *raw) { return ((Access *)raw)->path; }
void lw_bookmark_release(void *raw) { g_free(raw); }
