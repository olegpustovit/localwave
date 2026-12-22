#include "platform.h"
#include <gst/app/gstappsink.h>
#include <gst/app/gstappsrc.h>
#include <math.h>
#include <sys/stat.h>

#define PCM "audio/x-raw,format=F32LE,layout=interleaved,rate=48000,channels=2"

typedef struct {
    gatomicrefcount refs;
    GstElement *decoder, *sink;
    GstBus *bus;
    uint64_t token, occurrence;
    int status;
    gboolean decoding, remote, consumed, started, fed, eos, seek;
    double duration, offset;
    GstClockTime start, end;
} Item;

typedef struct {
    GMutex lock;
    GCond changed;
    GThread *thread;
    GstElement *output, *source, *volume;
    GstBus *bus;
    Item *items[3];
    unsigned count, head, pending;
    uint64_t generation, frames;
    LWPlayerEvent events[64];
    gboolean playing, running, overflow, closed, failed;
    double position;
    float level;
    int control;
    void (*wake)(void);
} Player;

static int fail(char **error, const char *reason) {
    if (error) *error = strdup(reason);
    return 0;
}

void lw_player_prepared_release(void *raw) {
    Item *item = raw;
    if (!item || !g_atomic_ref_count_dec(&item->refs)) return;
    if (item->decoder) gst_element_set_state(item->decoder, GST_STATE_NULL);
    gst_clear_object(&item->bus);
    gst_clear_object(&item->decoder);
    gst_clear_object(&item->sink);
    g_free(item);
}

static gboolean ready(Item *item) {
    g_autoptr(GstSample) sample = gst_app_sink_try_pull_preroll(GST_APP_SINK(item->sink), 0);
    if (!sample) return FALSE;
    gint64 duration;
    if (gst_element_query_duration(item->decoder, GST_FORMAT_TIME, &duration) && duration > 0)
        item->duration = (double)duration / GST_SECOND;
    item->status = 1;
    return TRUE;
}

void *lw_player_prepare(const char *path, uint64_t token, uint64_t occurrence, int known,
                        int remote, int (*cancelled)(void *), void *user, char **error) {
    const char *reason = NULL;
    if (lw_is_main_thread()) reason = "Audio preparation must run on a worker thread";
    else if (!token || !occurrence) reason = "Playback identities must be nonzero";
    else if (cancelled(user)) reason = "Audio preparation was cancelled";
    else if (remote) {
        g_autoptr(GUri) url = path ? g_uri_parse(path, G_URI_FLAGS_ENCODED, NULL) : NULL;
        if (!url || !g_uri_get_host(url) || !*g_uri_get_host(url) || g_uri_get_userinfo(url) ||
            (strcmp(g_uri_get_scheme(url), "https") && strcmp(g_uri_get_scheme(url), "http")))
            reason = "Invalid HTTP(S) playback URL";
    } else {
        LWFileInfo info;
        struct stat st;
        if (!lw_file_probe(path, known, &info, error)) return NULL;
        if (info.provider && !info.availability) reason = "Playback source is not confirmed local";
        else if (lstat(path, &st) || !S_ISREG(st.st_mode)) reason = "Playback source must be a regular file";
    }
    if (reason) { fail(error, reason); return NULL; }
    gst_init(NULL, NULL);
    Item *item = g_new0(Item, 1);
    g_atomic_ref_count_init(&item->refs);
    item->token = token;
    item->occurrence = occurrence;
    item->remote = remote;
    item->decoder = gst_element_factory_make("playbin3", NULL);
    item->sink = gst_element_factory_make("appsink", NULL);
    g_autofree char *uri = remote ? g_strdup(path) : gst_filename_to_uri(path, NULL);
    g_autoptr(GstCaps) caps = gst_caps_from_string(PCM);
    reason = "The audio file could not be decoded";
    if (!item->decoder || !item->sink || !uri) goto failed;
    gst_object_ref_sink(item->sink);
    g_object_set(item->sink, "caps", caps, "sync", FALSE, "max-buffers", 8u, NULL);
    g_object_set(item->decoder, "flags", 2, "uri", uri, "audio-sink", item->sink, NULL);
    item->bus = gst_element_get_bus(item->decoder);
    if (remote) return item;
    if (gst_element_set_state(item->decoder, GST_STATE_PAUSED) == GST_STATE_CHANGE_FAILURE) goto failed;
    gint64 deadline = g_get_monotonic_time() + 3 * G_USEC_PER_SEC;
    for (;;) {
        if (cancelled(user)) { reason = "Audio preparation was cancelled"; break; }
        if (g_get_monotonic_time() >= deadline) { reason = "Audio preparation timed out"; break; }
        GstStateChangeReturn result = gst_element_get_state(item->decoder, NULL, NULL, 10 * GST_MSECOND);
        if (result == GST_STATE_CHANGE_ASYNC) continue;
        if (result == GST_STATE_CHANGE_SUCCESS && ready(item)) return item;
        break;
    }
failed:
    lw_player_prepared_release(item);
    fail(error, reason);
    return NULL;
}

static void push(Player *p, int kind, Item *item) {
    if (p->pending == 64) {
        p->overflow = TRUE;
        p->playing = FALSE;
        return;
    }
    LWPlayerEvent *event = &p->events[(p->head + p->pending++) % 64];
    *event = (LWPlayerEvent){.kind = kind, .generation = p->generation, .status = p->control};
    if (item) {
        event->token = item->token;
        event->occurrence = item->occurrence;
        event->seconds = item->duration;
        event->status = item->status;
    }
    if (kind == 6) strcpy(event->message, "The audio engine failed");
    if (kind == 3) strcpy(event->message, item->remote ? "Could not play audio from the server" :
                                                        "The audio file could not be decoded");
    if (p->pending == 1 && p->wake) p->wake();
}

static void state(Player *p, int control) {
    if (p->control == control) return;
    p->control = control;
    push(p, 5, NULL);
}

static void reset_output(Player *p) {
    gst_element_set_state(p->output, GST_STATE_NULL);
    p->running = FALSE;
    p->frames = 0;
    for (unsigned i = 0; i < p->count; i++) {
        Item *item = p->items[i];
        if (item->fed || item->eos) item->seek = TRUE;
        item->fed = item->eos = FALSE;
        item->offset = i ? 0 : p->position;
        item->start = item->end = 0;
    }
}

static void advance(Player *p, gboolean finished) {
    Item *old = p->items[0];
    if (finished) push(p, 2, old);
    p->count--;
    memmove(p->items, p->items + 1, p->count * sizeof(Item *));
    p->items[p->count] = NULL;
    p->position = 0;
    if (!p->count) p->playing = FALSE;
    if (!finished || !p->count || !p->items[0]->fed) reset_output(p);
    if (p->count && p->items[0]->status == 2) p->playing = FALSE;
    push(p, 1, p->items[0]);
    if (!p->playing) state(p, 0);
    lw_player_prepared_release(old);
}

static void failed(Player *p, Item *item) {
    if (item->status == 2) return;
    item->status = 2;
    push(p, 3, item);
    if (item == p->items[0]) p->playing = FALSE;
}

static gboolean error_pending(GstBus *bus) {
    g_autoptr(GstMessage) error = gst_bus_pop_filtered(bus, GST_MESSAGE_ERROR);
    return error != NULL;
}

static GstClockTime timestamp(Player *p) {
    return gst_util_uint64_scale(p->frames, GST_SECOND, 48000);
}

// A single clocked sink consumes contiguous PCM across independently prerolled decoders.
// Decoder EOS marks a boundary. Only crossing it on the output clock finishes the item.
static gboolean feed(Player *p, Item *item) {
    g_autoptr(GstSample) sample = gst_app_sink_try_pull_sample(GST_APP_SINK(item->sink), 0);
    if (!sample) {
        if (gst_app_sink_is_eos(GST_APP_SINK(item->sink))) {
            if (error_pending(item->bus)) failed(p, item);
            else {
                item->eos = TRUE;
                item->end = timestamp(p);
            }
        }
        return FALSE;
    }
    GstBuffer *buffer = gst_buffer_copy(gst_sample_get_buffer(sample));
    GstClockTime start = timestamp(p);
    if (!item->fed) item->start = start;
    item->fed = TRUE;
    p->frames += gst_buffer_get_size(buffer) / 8;
    GST_BUFFER_PTS(buffer) = start;
    GST_BUFFER_DTS(buffer) = GST_CLOCK_TIME_NONE;
    GST_BUFFER_DURATION(buffer) = timestamp(p) - start;
    GST_BUFFER_OFFSET(buffer) = GST_BUFFER_OFFSET_END(buffer) = GST_BUFFER_OFFSET_NONE;
    if (start) GST_BUFFER_FLAG_UNSET(buffer, GST_BUFFER_FLAG_DISCONT);
    if (gst_app_src_push_buffer(GST_APP_SRC(p->source), buffer) != GST_FLOW_OK) p->failed = TRUE;
    return TRUE;
}

static void service_item(Player *p, Item *item) {
    if (item->status == 2) return;
    if (error_pending(item->bus)) { failed(p, item); return; }
    if (!item->status) {
        GstStateChangeReturn result = gst_element_get_state(item->decoder, NULL, NULL, 0);
        if (result == GST_STATE_CHANGE_ASYNC) return;
        if (result != GST_STATE_CHANGE_SUCCESS || !ready(item)) { failed(p, item); return; }
        push(p, 4, item);
    }
    if (item->seek) {
        if (item->duration > 0) item->offset = MIN(item->duration, item->offset);
        if (item == p->items[0]) p->position = item->offset;
        if (!gst_element_seek_simple(item->decoder, GST_FORMAT_TIME, GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE,
                                     (gint64)(item->offset * GST_SECOND))) {
            failed(p, item);
            return;
        }
        item->seek = FALSE;
        push(p, 5, NULL);
    }
    if (item->decoding) return;
    item->decoding = TRUE;
    if (gst_element_set_state(item->decoder, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) failed(p, item);
}

static gpointer pump(gpointer raw) {
    Player *p = raw;
    g_mutex_lock(&p->lock);
    while (!p->closed) {
        gboolean loading = FALSE;
        for (unsigned i = 0; i < p->count; i++) {
            service_item(p, p->items[i]);
            loading |= !p->items[i]->status;
        }
        if (!p->failed && error_pending(p->bus)) p->failed = TRUE;
        if (p->failed && p->playing) {
            p->playing = FALSE;
            push(p, 6, NULL);
        }
        Item *item = p->items[0];
        if (!p->playing || !item || item->status != 1) {
            if (p->running) gst_element_set_state(p->output, GST_STATE_PAUSED);
            p->running = FALSE;
            state(p, p->playing ? 1 : 0);
            if (!loading) { g_cond_wait(&p->changed, &p->lock); continue; }
        } else {
            if (!p->running) {
                if (gst_element_set_state(p->output, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) {
                    p->failed = TRUE;
                    continue;
                }
                p->running = TRUE;
            }
            GstClockTime now = gst_element_get_current_running_time(p->output);
            gboolean clocked = p->frames && GST_CLOCK_TIME_IS_VALID(now) &&
                gst_element_get_state(p->output, NULL, NULL, 0) == GST_STATE_CHANGE_SUCCESS;
            if (!clocked) now = 0;
            if (item->eos && now >= item->end) { advance(p, TRUE); continue; }
            if (item->fed && now >= item->start) {
                p->position = item->offset + (double)(MIN(now, timestamp(p)) - item->start) / GST_SECOND;
                if (item->duration > 0) p->position = MIN(item->duration, p->position);
            }
            for (unsigned i = 0; i < p->count && timestamp(p) < now + 40 * GST_MSECOND; i++) {
                Item *next = p->items[i];
                if (next->status != 1) break;
                while (!next->eos && !p->failed && timestamp(p) < now + 40 * GST_MSECOND && feed(p, next)) {}
                if (!next->eos) break;
            }
            if (clocked && item->fed && !item->started) {
                item->started = TRUE;
                push(p, 7, item);
            }
            if (item->fed && !item->eos && now > timestamp(p) + 10 * GST_MSECOND) {
                // A network stall must freeze track time instead of replaying late buffers in a burst.
                item->fed = FALSE;
                reset_output(p);
                state(p, 1);
            } else if (clocked) state(p, 2);
        }
        g_cond_wait_until(&p->changed, &p->lock, g_get_monotonic_time() + 10000);
    }
    g_mutex_unlock(&p->lock);
    return NULL;
}

void *lw_player_create(char **error) {
    if (!lw_is_main_thread()) {
        fail(error, "The native queue player belongs to the main thread");
        return NULL;
    }
    gst_init(NULL, NULL);
    const char *sink = g_getenv("LW_AUDIO_FAKESINK") ? "fakesink sync=true" : "autoaudiosink";
    g_autofree char *description = g_strconcat("appsrc name=pcm format=time caps=", PCM,
        " ! volume name=level ! audioconvert ! audioresample ! ", sink, NULL);
    g_autoptr(GError) problem = NULL;
    GstElement *output = gst_parse_launch(description, &problem);
    if (!output || problem) {
        gst_clear_object(&output);
        fail(error, "The audio engine failed");
        return NULL;
    }
    Player *p = g_new0(Player, 1);
    p->output = output;
    p->source = gst_bin_get_by_name(GST_BIN(output), "pcm");
    p->volume = gst_bin_get_by_name(GST_BIN(output), "level");
    p->bus = gst_element_get_bus(output);
    p->level = 1;
    g_mutex_init(&p->lock);
    g_cond_init(&p->changed);
    p->thread = g_thread_new("lw-audio", pump, p);
    return p;
}

static void attach(Player *p, Item *item) {
    item->consumed = TRUE;
    g_atomic_ref_count_inc(&item->refs);
    p->items[p->count++] = item;
    if (item->remote && gst_element_set_state(item->decoder, GST_STATE_PAUSED) == GST_STATE_CHANGE_FAILURE)
        failed(p, item);
    if (item->status == 1) push(p, 4, item);
    g_cond_signal(&p->changed);
}

static void truncate_queue(Player *p, unsigned count) {
    gboolean flush = FALSE;
    while (p->count > count) {
        Item *old = p->items[--p->count];
        flush |= old->fed;
        p->items[p->count] = NULL;
        lw_player_prepared_release(old);
    }
    if (flush || !count) reset_output(p);
    g_cond_signal(&p->changed);
}

static void stop(Player *p) {
    truncate_queue(p, 0);
    p->pending = p->head = 0;
    p->overflow = p->playing = FALSE;
    p->control = 0;
    p->position = 0;
}

int lw_player_replace(void *raw, uint64_t generation, void *prepared, char **error) {
    Player *p = raw;
    Item *item = prepared;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (!generation || !item || item->consumed) return fail(error, "A playback item can be installed only once");
    if (p->failed) return fail(error, "The audio engine failed; create a new queue player before retrying");
    stop(p);
    p->generation = generation;
    push(p, 1, item);
    attach(p, item);
    return 1;
}

static gboolean current(Player *p, uint64_t generation, uint64_t token) {
    return generation == p->generation && p->count && p->items[0]->token == token;
}

static int install(Player *p, uint64_t generation, uint64_t token, void *const *items,
                   size_t count, gboolean append, char **error) {
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (!current(p, generation, token)) return 2;
    if (count > 2) return fail(error, "Only two upcoming audio items may be prepared");
    if (append && p->count == 3) return fail(error, "The native prequeue already contains two upcoming items");
    for (unsigned i = 0; i < count; i++) {
        Item *item = items[i];
        if (!item || item->consumed) return fail(error, "A playback item can be installed only once");
        for (unsigned j = 0; j < p->count; j++)
            if (item->token == p->items[j]->token) return fail(error, "Playback tokens must be distinct");
        if (i && item->token == ((Item *)items[0])->token) return fail(error, "Upcoming playback identities must be distinct");
    }
    if (!append) truncate_queue(p, 1);
    for (unsigned i = 0; i < count; i++) attach(p, items[i]);
    return 1;
}

int lw_player_upcoming(void *raw, uint64_t generation, uint64_t token, void *const *items, size_t count, char **error) {
    return install(raw, generation, token, items, count, FALSE, error);
}

int lw_player_append(void *raw, uint64_t generation, uint64_t token, void *item, char **error) {
    return install(raw, generation, token, &item, 1, TRUE, error);
}

int lw_player_trim(void *raw, uint64_t generation, uint64_t token, size_t keep, char **error) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (!current(p, generation, token)) return 2;
    if (keep >= p->count) return fail(error, "Invalid native prequeue prefix");
    truncate_queue(p, keep + 1);
    return 1;
}

void lw_player_set_wake(void *raw, void (*wake)(void)) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    p->wake = wake;
}

void lw_player_play(void *raw) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (!p->count || p->overflow || p->items[0]->status == 2) return;
    p->playing = TRUE;
    if (!p->control) state(p, 1);
    g_cond_signal(&p->changed);
}

void lw_player_pause(void *raw) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    p->playing = FALSE;
    state(p, 0);
    g_cond_signal(&p->changed);
}

void lw_player_stop(void *raw) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    stop(p);
}

void lw_player_advance(void *raw) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (p->count) advance(p, FALSE);
    g_cond_signal(&p->changed);
}

void lw_player_seek(void *raw, double seconds) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (!p->count || !isfinite(seconds)) return;
    Item *item = p->items[0];
    p->position = CLAMP(seconds, 0, item->duration > 0 ? item->duration : G_MAXINT64 / GST_SECOND);
    reset_output(p);
    item->seek = TRUE;
    g_cond_signal(&p->changed);
}

void lw_player_volume(void *raw, float volume) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    p->level = volume;
    g_object_set(p->volume, "volume", (double)volume, NULL);
}

void lw_player_snapshot(void *raw, LWPlayerSnapshot *s) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    *s = (LWPlayerSnapshot){.generation = p->generation, .volume = p->level, .position = p->position,
                            .rate = p->playing, .time_control = p->control};
    if (p->count) {
        Item *item = p->items[0];
        s->token = item->token;
        s->occurrence = item->occurrence;
        s->duration = item->duration;
        s->status = item->status;
        for (unsigned i = 0; i < p->count; i++) s->queued[i] = p->items[i]->token;
    }
}

int lw_player_event(void *raw, LWPlayerEvent *event) {
    Player *p = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&p->lock);
    if (p->overflow) return -1;
    if (!p->pending) return 0;
    *event = p->events[p->head];
    p->head = (p->head + 1) % 64;
    p->pending--;
    return 1;
}

void lw_player_release(void *raw) {
    Player *p = raw;
    g_mutex_lock(&p->lock);
    p->closed = TRUE;
    stop(p);
    g_mutex_unlock(&p->lock);
    g_thread_join(p->thread);
    gst_object_unref(p->source);
    gst_object_unref(p->volume);
    gst_object_unref(p->output);
    gst_object_unref(p->bus);
    g_mutex_clear(&p->lock);
    g_cond_clear(&p->changed);
    g_free(p);
}

void lw_player_run_loop(double seconds) {
    gint64 deadline = g_get_monotonic_time() + seconds * G_USEC_PER_SEC;
    while (!g_main_context_iteration(NULL, FALSE)) {
        gint64 remaining = deadline - g_get_monotonic_time();
        if (remaining <= 0) break;
        g_usleep(MIN(remaining, 1000));
    }
}
