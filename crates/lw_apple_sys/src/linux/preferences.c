#include "preferences.h"
#include <fcntl.h>
#include <math.h>
#include <stdatomic.h>
#include <sys/file.h>

static GRecMutex cache_lock;
// Shared across worker handles under cache_lock until a complete protection update succeeds.
static GHashTable *unsafe_suites;
int lw_preferences_save_failed(void *raw) { return ((Preferences *)raw)->failed; }
static _Atomic uint64_t generation;
uint64_t lw_cache_generation(void) { return atomic_load(&generation); }
void lw_cache_lock(void) { g_rec_mutex_lock(&cache_lock); }
void lw_cache_unlock(void) { g_rec_mutex_unlock(&cache_lock); }

void lw_preferences_release(void *raw) {
    Preferences *p = raw;
    if (!p) return;
    if (p->lock >= 0) close(p->lock);
    g_free(p->path);
    g_clear_pointer(&p->values, g_variant_dict_unref);
    g_clear_pointer(&p->original, g_variant_unref);
    g_clear_pointer(&p->queue, g_variant_unref);
    g_clear_pointer(&p->context, g_variant_unref);
    g_free(p);
}

static void checksum(const unsigned char *data, size_t size, unsigned char digest[32]) {
    g_autoptr(GChecksum) sum = g_checksum_new(G_CHECKSUM_SHA256);
    g_checksum_update(sum, data, size);
    size_t n = 32;
    g_checksum_get_digest(sum, digest, &n);
}

Preferences *snapshot(Preferences *owner, gboolean writing) {
    Preferences *p = g_new0(Preferences, 1);
    p->lock = -1;
    g_autofree char *data = NULL;
    g_autoptr(GError) error = NULL;
    g_autoptr(GVariant) value = NULL;
    size_t size;
    // Lock the directory: rename replaces the file inode, and readers see complete snapshots.
    if (writing) {
        owner->failed = TRUE;
        g_autofree char *dir = g_path_get_dirname(owner->path);
        p->lock = open(dir, O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (p->lock < 0 || flock(p->lock, LOCK_EX)) goto bad;
    }
    if (g_file_get_contents(owner->path, &data, &size, &error)) {
        unsigned char digest[32];
        if (size < 32) goto bad;
        checksum((unsigned char *)data + 32, size - 32, digest);
        if (memcmp(data, digest, 32)) goto bad;
        value = g_variant_ref_sink(g_variant_new_from_data(G_VARIANT_TYPE_VARDICT,
            data + 32, size - 32, FALSE, g_free, data));
        data = NULL;
        if (!g_variant_is_normal_form(value)) goto bad;
    } else if (!g_error_matches(error, G_FILE_ERROR, G_FILE_ERROR_NOENT)) goto bad;
    p->values = g_variant_dict_new(value);
    if (writing) p->original = g_steal_pointer(&value);
    return p;
bad:
    g_warning("Cannot read or lock LocalWave preferences. Leaving file unchanged.");
    lw_preferences_release(p);
    return NULL;
}

// GVariantDict iteration order can change when reloading the same keys.
static gboolean unchanged(GVariant *original, GVariant *value) {
    if (!original) return !g_variant_n_children(value);
    if (g_variant_n_children(original) != g_variant_n_children(value)) return FALSE;
    g_autoptr(GVariantDict) old = g_variant_dict_new(original);
    GVariantIter iter;
    const char *key;
    GVariant *item;
    g_variant_iter_init(&iter, value);
    while (g_variant_iter_next(&iter, "{&sv}", &key, &item)) {
        g_autoptr(GVariant) before = g_variant_dict_lookup_value(old, key, NULL);
        gboolean same = before && g_variant_equal(before, item);
        g_variant_unref(item);
        if (!same) return FALSE;
    }
    return TRUE;
}

void save(Preferences *owner, Preferences *edit, gboolean protection_changed) {
    g_autoptr(GVariant) value = g_variant_ref_sink(g_variant_dict_end(edit->values));
    owner->failed = FALSE;
    if (!unchanged(edit->original, value)) {
        size_t size = g_variant_get_size(value);
        g_autofree unsigned char *data = g_malloc(32 + size);
        g_variant_store(value, data + 32);
        checksum(data + 32, size, data);
        owner->failed = !g_file_set_contents_full(owner->path, (char *)data, size + 32,
            G_FILE_SET_CONTENTS_CONSISTENT | G_FILE_SET_CONTENTS_DURABLE, 0600, NULL);
        if (owner->failed) g_warning("Could not save LocalWave preferences");
        else if (protection_changed) atomic_fetch_add(&generation, 1);
    }
    lw_preferences_release(edit);
}

void *lw_preferences_open(const char *suite) {
    // Named suites are isolated fixtures. Keep them out of the user's configuration.
    g_autofree char *temporary = suite ? lw_app_path(2) : NULL;
    if (suite && !temporary) return NULL;
    g_autofree char *dir = suite ? g_build_filename(temporary, "suites", NULL)
                                 : g_build_filename(g_get_user_config_dir(), "localwave", NULL);
    if (g_mkdir_with_parents(dir, 0700)) return NULL;
    g_autofree char *key = suite ? g_compute_checksum_for_string(G_CHECKSUM_SHA256, suite, -1) : NULL;
    Preferences *p = g_new0(Preferences, 1);
    p->lock = -1;
    p->path = g_strdup_printf("%s/%s.gv", dir, key ? key : "standard");
    Preferences *check = snapshot(p, FALSE);
    if (!check) { lw_preferences_release(p); return NULL; }
    lw_preferences_release(check);
    return p;
}
void *lw_preferences_for_ui_test(const char *id) {
    if (!id || !g_uuid_string_is_valid(id)) return lw_preferences_open(NULL);
    g_autofree char *uuid = g_ascii_strup(id, -1);
    g_autofree char *suite = g_strconcat("com.olegpustovit.localwave.ui-test.", uuid, NULL);
    return lw_preferences_open(suite);
}
int lw_preferences_is_standard(void *raw) {
    return g_str_has_suffix(((Preferences *)raw)->path, "/standard.gv");
}

int lw_preferences_no_network(void *raw) {
    Preferences *p = snapshot(raw, FALSE);
    if (!p) return 1;
    int disabled = 0;
    g_variant_dict_lookup(p->values, "lwSimulateNoNetwork", "b", &disabled);
    lw_preferences_release(p);
    return disabled;
}
void lw_preferences_set_no_network(void *raw, int disabled) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    g_variant_dict_insert(p->values, "lwSimulateNoNetwork", "b", disabled);
    save(raw, p, FALSE);
}

int lw_preferences_bookmark(void *raw, int64_t hash, LWBytes *out) {
    Preferences *p = snapshot(raw, FALSE);
    if (!p) return -1;
    char key[32];
    g_snprintf(key, sizeof key, "%" G_GINT64_FORMAT, hash);
    g_autoptr(GVariant) value = g_variant_dict_lookup_value(p->values, key, G_VARIANT_TYPE_BYTESTRING);
    lw_preferences_release(p);
    if (!value) return 0;
    out->len = g_variant_get_size(value);
    if (out->len > 64 * 1024 * 1024) return -1;
    out->data = g_malloc(MAX(1, out->len));
    if (out->len) memcpy(out->data, g_variant_get_data(value), out->len);
    return 1;
}
void lw_preferences_set_bookmark(void *raw, int64_t hash, const unsigned char *data, size_t len) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    char key[32];
    g_snprintf(key, sizeof key, "%" G_GINT64_FORMAT, hash);
    if (data) g_variant_dict_insert_value(p->values, key, g_variant_new_fixed_array(G_VARIANT_TYPE_BYTE, data, len, 1));
    else g_variant_dict_remove(p->values, key);
    save(raw, p, FALSE);
}

void *lw_preferences_import_snapshot(void *raw) { return snapshot(raw, FALSE); }
void *lw_preferences_cache_snapshot(void *raw) {
    Preferences *owner = raw;
    if (unsafe_suites && g_hash_table_contains(unsafe_suites, owner->path)) return NULL;
    return snapshot(owner, FALSE);
}

static void protection_status(Preferences *owner, gboolean pins) {
    if (owner->failed) {
        if (!unsafe_suites) unsafe_suites = g_hash_table_new_full(g_str_hash, g_str_equal, g_free, NULL);
        g_hash_table_add(unsafe_suites, g_strdup(owner->path));
        atomic_fetch_add(&generation, 1);
    } else if (!pins && unsafe_suites && g_hash_table_remove(unsafe_suites, owner->path)) {
        atomic_fetch_add(&generation, 1);
    }
}
int lw_preferences_pinned(void *raw, int64_t song) {
    char key[48];
    g_snprintf(key, sizeof key, "lwPinnedSongs/%" G_GINT64_FORMAT, song);
    return !raw || g_variant_dict_contains(((Preferences *)raw)->values, key);
}
void lw_preferences_set_pins(void *raw, const int64_t *ids, size_t count, int pinned) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) { protection_status(raw, TRUE); return; }
    for (size_t i = 0; i < count; ++i) {
        char key[48];
        g_snprintf(key, sizeof key, "lwPinnedSongs/%" G_GINT64_FORMAT, ids[i]);
        if (pinned) g_variant_dict_insert(p->values, key, "b", TRUE);
        else g_variant_dict_remove(p->values, key);
    }
    save(raw, p, TRUE);
    protection_status(raw, TRUE);
}
int lw_preferences_cache_owner_protected(void *raw, int64_t song) {
    int64_t active;
    return lw_preferences_pinned(raw, song) ||
        (g_variant_dict_lookup(((Preferences *)raw)->values, "lwActiveSongID", "x", &active) && active == song);
}
int lw_preferences_cache_path_protected(void *raw, const char *path) {
    Preferences *p = raw;
    if (!p) return 1;
    const char *active;
    if (g_variant_dict_lookup(p->values, "lwActiveCachePath", "&s", &active) && !strcmp(active, path)) return 1;
    g_autoptr(GVariant) paths = g_variant_dict_lookup_value(p->values, "lwQueuedCachePaths", G_VARIANT_TYPE_STRING_ARRAY);
    if (!paths) return 0;
    GVariantIter iter;
    g_variant_iter_init(&iter, paths);
    while (g_variant_iter_next(&iter, "&s", &active)) if (!strcmp(active, path)) return 1;
    return 0;
}
void lw_preferences_set_cache_protection(void *raw, int64_t song, const char *active,
                                         const char *const *queued, size_t count) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) { protection_status(raw, FALSE); return; }
    if (song >= 0) g_variant_dict_insert(p->values, "lwActiveSongID", "x", song);
    else g_variant_dict_remove(p->values, "lwActiveSongID");
    if (active) g_variant_dict_insert(p->values, "lwActiveCachePath", "s", active);
    else g_variant_dict_remove(p->values, "lwActiveCachePath");
    g_variant_dict_insert_value(p->values, "lwQueuedCachePaths", g_variant_new_strv(queued, count));
    save(raw, p, TRUE);
    protection_status(raw, FALSE);
}
int64_t cache_gb(Preferences *p) {
    int64_t gb = 0;
    if (p) g_variant_dict_lookup(p->values, "lwCacheGB", "x", &gb);
    return gb == 2 || gb == 4 || gb == 16 || gb == 32 ? gb : 8;
}
uint64_t lw_preferences_cache_limit(void *raw) { return cache_gb(raw) * 1073741824; }
void lw_preferences_set_cache_limit(void *raw, int64_t gb) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    g_variant_dict_insert(p->values, "lwCacheGB", "x", gb);
    save(raw, p, TRUE);
}
int lw_preferences_cache_matches(void *raw, int64_t song, const char *path, double modified, int64_t size) {
    char key[64];
    g_snprintf(key, sizeof key, "lwCacheSourceVersions/%" G_GINT64_FORMAT, song);
    const char *saved;
    double date;
    int64_t bytes;
    if (!raw || !g_variant_dict_lookup(((Preferences *)raw)->values, key, "(&sdx)", &saved, &date, &bytes)
        || strcmp(saved, path)) return -1;
    return (modified == date || (!isfinite(modified) && !isfinite(date))) && size == bytes;
}
void lw_preferences_set_cache_version(void *raw, int64_t song, const char *path, double modified, int64_t size) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    char key[64];
    g_snprintf(key, sizeof key, "lwCacheSourceVersions/%" G_GINT64_FORMAT, song);
    if (path) g_variant_dict_insert(p->values, key, "(sdx)", path, modified, size);
    else g_variant_dict_remove(p->values, key);
    save(raw, p, FALSE);
}
