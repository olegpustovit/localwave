#include "preferences.h"
#include <math.h>

static const char *appearances[] = {"system", "light", "dark"};
static const char *signals[] = {"blue", "red", "green", "mono"};

void lw_preferences_settings(void *raw, LWSettings *s) {
    Preferences *p = snapshot(raw, FALSE);
    *s = (LWSettings){.download_ahead = 1, .cache_gb = cache_gb(p)};
    if (!p) { s->no_network = 1; return; }
    GVariantDict *d = p->values;
    g_variant_dict_lookup(d, "lwDownloadAhead", "b", &s->download_ahead);
    g_variant_dict_lookup(d, "lwShowNonAudio", "b", &s->show_non_audio);
    g_variant_dict_lookup(d, "lwSimulateNoNetwork", "b", &s->no_network);
    g_variant_dict_lookup(d, "lwReduceMotion", "b", &s->reduce_motion);
    g_variant_dict_lookup(d, "lwDidStart", "b", &s->did_start);
    g_variant_dict_lookup(d, "lwSidebarHidden", "b", &s->sidebar_hidden);
    const char *value;
    if (g_variant_dict_lookup(d, "lwAppearance", "&s", &value))
        for (size_t i = 0; i < G_N_ELEMENTS(appearances); ++i) if (!strcmp(value, appearances[i])) s->appearance = i;
    if (g_variant_dict_lookup(d, "lwSignal", "&s", &value))
        for (size_t i = 0; i < G_N_ELEMENTS(signals); ++i) if (!strcmp(value, signals[i])) s->signal = i;
    lw_preferences_release(p);
}
void lw_preferences_save_settings(void *raw, const LWSettings *s) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    GVariantDict *d = p->values;
    g_variant_dict_insert(d, "lwDownloadAhead", "b", s->download_ahead);
    g_variant_dict_insert(d, "lwShowNonAudio", "b", s->show_non_audio);
    g_variant_dict_insert(d, "lwSimulateNoNetwork", "b", s->no_network);
    g_variant_dict_insert(d, "lwReduceMotion", "b", s->reduce_motion);
    g_variant_dict_insert(d, "lwDidStart", "b", s->did_start);
    g_variant_dict_insert(d, "lwSidebarHidden", "b", s->sidebar_hidden);
    g_variant_dict_insert(d, "lwAppearance", "s", appearances[s->appearance]);
    g_variant_dict_insert(d, "lwSignal", "s", signals[s->signal]);
    g_variant_dict_insert(d, "lwCacheGB", "x", s->cache_gb);
    save(raw, p, TRUE);
}

size_t lw_preferences_load_searches(void *raw, unsigned char *out, size_t capacity) {
    Preferences *p = snapshot(raw, FALSE);
    if (!p) return 0;
    GVariant *data = g_variant_dict_lookup_value(p->values, "lwRecentSearches", G_VARIANT_TYPE_BYTESTRING);
    size_t len = data ? g_variant_get_size(data) : 0;
    if (len > capacity) len = 0;
    if (len) memcpy(out, g_variant_get_data(data), len);
    if (data) g_variant_unref(data);
    lw_preferences_release(p);
    return len;
}
void lw_preferences_save_searches(void *raw, const unsigned char *data, size_t len) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    if (len) g_variant_dict_insert_value(p->values, "lwRecentSearches", g_variant_new_fixed_array(G_VARIANT_TYPE_BYTE, data, len, 1));
    else g_variant_dict_remove(p->values, "lwRecentSearches");
    save(raw, p, FALSE);
}

void *lw_preferences_player(void *raw, char **error) {
    Preferences *p = snapshot(raw, FALSE);
    if (!p) { fail(error, "Could not read player preferences"); return NULL; }
    if (g_variant_dict_contains(p->values, "currentQueueIndex"))
        p->queue = g_variant_dict_lookup_value(p->values, "currentQueue", G_VARIANT_TYPE("ax"));
    p->context = g_variant_dict_lookup_value(p->values, "lwPlaybackContext", G_VARIANT_TYPE_BYTESTRING);
    if (lw_player_preferences_count(p) > 1000000) fail(error, "Persisted queue exceeds one million entries");
    else if (p->context && g_variant_get_size(p->context) > 64 * 1024 * 1024)
        fail(error, "Playback context exceeds its memory limit");
    else return p;
    lw_preferences_release(p);
    return NULL;
}
size_t lw_player_preferences_count(void *raw) {
    Preferences *p = raw;
    return p->queue ? g_variant_n_children(p->queue) : 0;
}
int64_t lw_player_preferences_song(void *raw, size_t index) {
    Preferences *p = raw;
    return ((const int64_t *)g_variant_get_data(p->queue))[index];
}
int64_t lw_player_preferences_index(void *raw) {
    int64_t index = 0;
    g_variant_dict_lookup(((Preferences *)raw)->values, "currentQueueIndex", "x", &index);
    return index;
}
double lw_player_preferences_volume(void *raw) {
    double volume = NAN;
    g_variant_dict_lookup(((Preferences *)raw)->values, "playerVolume", "d", &volume);
    return volume;
}
const unsigned char *lw_player_preferences_context(void *raw, size_t *len, int *present) {
    Preferences *p = raw;
    *present = p->context != NULL;
    *len = p->context ? g_variant_get_size(p->context) : 0;
    return p->context ? g_variant_get_data(p->context) : NULL;
}
void lw_preferences_save_player(void *raw, const int64_t *queue, size_t count, int64_t index,
                                double volume, const unsigned char *context, size_t len) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    g_variant_dict_insert_value(p->values, "currentQueue", g_variant_new_fixed_array(G_VARIANT_TYPE_INT64, queue, count, 8));
    g_variant_dict_insert(p->values, "currentQueueIndex", "x", index);
    if (isfinite(volume)) g_variant_dict_insert(p->values, "playerVolume", "d", (float)volume);
    else g_variant_dict_remove(p->values, "playerVolume");
    if (context) g_variant_dict_insert_value(p->values, "lwPlaybackContext", g_variant_new_fixed_array(G_VARIANT_TYPE_BYTE, context, len, 1));
    else g_variant_dict_remove(p->values, "lwPlaybackContext");
    save(raw, p, FALSE);
}
void lw_preferences_save_player_index(void *raw, int64_t index) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    g_variant_dict_insert(p->values, "currentQueueIndex", "x", index);
    save(raw, p, FALSE);
}
void lw_preferences_save_player_volume(void *raw, float volume) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    g_variant_dict_insert(p->values, "playerVolume", "d", volume);
    save(raw, p, FALSE);
}
