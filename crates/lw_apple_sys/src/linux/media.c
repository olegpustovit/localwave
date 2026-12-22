#include "platform.h"
#include <gio/gio.h>
#include <gdk-pixbuf/gdk-pixbuf.h>
#include <math.h>
#include <unistd.h>

#define ROOT "org.mpris.MediaPlayer2"
#define PLAYER ROOT ".Player"
#define PATH "/org/mpris/MediaPlayer2"
#define PROP(name, type) "<property name='" #name "' type='" type "' access='read'/>"
#define METHOD(name) "<method name='" #name "'/>"
static const char xml[] =
    "<node><interface name='" ROOT "'>"
    METHOD(Raise) METHOD(Quit)
    PROP(CanQuit,"b") PROP(CanRaise,"b") PROP(HasTrackList,"b") PROP(Identity,"s")
    PROP(SupportedUriSchemes,"as") PROP(SupportedMimeTypes,"as")
    "</interface><interface name='" PLAYER "'>"
    METHOD(Play) METHOD(Pause) METHOD(PlayPause) METHOD(Stop) METHOD(Next) METHOD(Previous)
    "<method name='Seek'><arg type='x' direction='in'/></method>"
    "<method name='SetPosition'><arg type='o' direction='in'/><arg type='x' direction='in'/></method>"
    "<method name='OpenUri'><arg type='s' direction='in'/></method>"
    "<signal name='Seeked'><arg type='x'/></signal>"
    PROP(PlaybackStatus,"s") PROP(Metadata,"a{sv}") PROP(Position,"x")
    PROP(Rate,"d") PROP(MinimumRate,"d") PROP(MaximumRate,"d") PROP(Volume,"d")
    PROP(CanGoNext,"b") PROP(CanGoPrevious,"b") PROP(CanPlay,"b") PROP(CanPause,"b")
    PROP(CanSeek,"b") PROP(CanControl,"b")
    "</interface></node>";

typedef struct {
    GMutex lock;
    LWMediaCommand pending[32];
    unsigned head, count, enabled;
    void (*wake)(void);
    LWMediaState state;
    gint64 at;
    char *title, *artist, *album, *art_uri;
    char track[96];
    GBytes *pixels;
    uint64_t revision;
    gboolean closed, seeked;
    GThread *thread;
    GMainContext *context;
    GCancellable *cancel;
} Media;

static int enqueue(Media *m, int kind, double seconds) {
    if (m->closed || kind < 1 || kind > 7 || !isfinite(seconds) || seconds < 0) return 200;
    if (!(m->enabled & (1u << kind))) return 110;
    if (m->count == 32) return 200;
    m->pending[(m->head + m->count++) % 32] = (LWMediaCommand){kind, seconds};
    if (m->wake) m->wake();
    return 0;
}

static gint64 micros(double seconds) {
    return seconds >= (double)G_MAXINT64 / G_USEC_PER_SEC ? G_MAXINT64 : (gint64)(seconds * G_USEC_PER_SEC);
}

static double position(Media *m) {
    double value = m->state.position;
    if (m->state.playback_state == 1) value += (g_get_monotonic_time() - m->at) / 1e6;
    return m->state.duration > 0 ? MIN(value, m->state.duration) : value;
}

static void method(GDBusConnection *bus, const char *sender, const char *path, const char *interface,
                   const char *name, GVariant *args, GDBusMethodInvocation *call, gpointer raw) {
    (void)bus; (void)sender; (void)path; (void)interface;
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    const char *commands[] = {"Play", "Pause", "PlayPause", "Stop", "Next", "Previous"};
    int kind = 0;
    for (unsigned i = 0; i < G_N_ELEMENTS(commands); i++) if (!strcmp(name, commands[i])) kind = i + 1;
    double seconds = 0;
    gint64 us;
    if (!strcmp(name, "Seek")) {
        g_variant_get(args, "(x)", &us);
        seconds = fmax(0, position(m) + us / 1e6);
        kind = seconds > m->state.duration && m->state.duration > 0 ? 5 : 7;
        if (kind == 5) seconds = 0;
    } else if (!strcmp(name, "SetPosition")) {
        const char *track;
        g_variant_get(args, "(&ox)", &track, &us);
        seconds = us / 1e6;
        if (strcmp(track, m->track) || us < 0 || seconds > m->state.duration) {
            g_dbus_method_invocation_return_value(call, NULL);
            return;
        }
        kind = 7;
    }
    if (!kind) g_dbus_method_invocation_return_error_literal(call, G_DBUS_ERROR, G_DBUS_ERROR_NOT_SUPPORTED,
                                                             "Unsupported media command");
    else if (enqueue(m, kind, seconds) == 200)
        g_dbus_method_invocation_return_error_literal(call, G_DBUS_ERROR, G_DBUS_ERROR_LIMITS_EXCEEDED,
                                                    "Media command queue is full");
    else g_dbus_method_invocation_return_value(call, NULL);
}

static GVariant *metadata(Media *m) {
    GVariantBuilder b;
    g_variant_builder_init(&b, G_VARIANT_TYPE_VARDICT);
    if (m->state.song) {
        g_variant_builder_add(&b, "{sv}", "mpris:trackid", g_variant_new_object_path(m->track));
        g_variant_builder_add(&b, "{sv}", "mpris:length", g_variant_new_int64(micros(m->state.duration)));
        g_variant_builder_add(&b, "{sv}", "xesam:title", g_variant_new_string(m->title));
        g_variant_builder_add(&b, "{sv}", "xesam:artist", g_variant_new_strv((const char *[]){m->artist}, 1));
        g_variant_builder_add(&b, "{sv}", "xesam:album", g_variant_new_string(m->album));
        if (m->art_uri) g_variant_builder_add(&b, "{sv}", "mpris:artUrl", g_variant_new_string(m->art_uri));
    }
    return g_variant_builder_end(&b);
}

static GVariant *property(Media *m, const char *name) {
    if (!strcmp(name, "Identity")) return g_variant_new_string("LocalWave");
    if (g_str_has_prefix(name, "Supported")) return g_variant_new_strv(NULL, 0);
    if (!strcmp(name, "Metadata")) return metadata(m);
    if (!strcmp(name, "Position")) return g_variant_new_int64(micros(position(m)));
    if (!strcmp(name, "PlaybackStatus")) {
        const char *states[] = {"Stopped", "Playing", "Paused", "Stopped"};
        return g_variant_new_string(states[m->state.playback_state]);
    }
    if (g_str_has_suffix(name, "Rate") || !strcmp(name, "Volume")) return g_variant_new_double(1);
    if (!strcmp(name, "CanControl")) return g_variant_new_boolean(TRUE);
    if (!strcmp(name, "CanSeek")) return g_variant_new_boolean(m->enabled & (1u << 7));
    if (!strcmp(name, "CanPause")) return g_variant_new_boolean(m->state.song != 0);
    if (!strcmp(name, "CanPlay") || g_str_has_prefix(name, "CanGo")) return g_variant_new_boolean(m->enabled & 2);
    return g_variant_new_boolean(FALSE);
}

static GVariant *get(GDBusConnection *bus, const char *sender, const char *path, const char *interface,
                     const char *name, GError **error, gpointer raw) {
    (void)bus; (void)sender; (void)path; (void)interface; (void)error;
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    return property(m, name);
}

static char *save_art(GBytes *bytes, unsigned width, unsigned height) {
    if (!bytes) return NULL;
    g_autofree char *file = g_build_filename(g_get_user_runtime_dir(), "localwave-XXXXXX", NULL);
    int fd = g_mkstemp(file);
    if (fd < 0) return NULL;
    g_autoptr(GdkPixbuf) image = gdk_pixbuf_new_from_bytes(bytes, GDK_COLORSPACE_RGB, TRUE, 8,
                                                          width, height, width * 4);
    g_autofree char *png = NULL;
    gsize length;
    gboolean ok = gdk_pixbuf_save_to_buffer(image, &png, &length, "png", NULL, NULL) &&
                  write(fd, png, length) == (ssize_t)length;
    if (close(fd) || !ok) { unlink(file); return NULL; }
    return g_steal_pointer(&file);
}

static void publish(Media *m, GDBusConnection *bus, GVariant **last) {
    const char *names[] = {"Metadata", "PlaybackStatus", "CanGoNext", "CanGoPrevious", "CanPlay", "CanPause", "CanSeek"};
    GVariantBuilder changes;
    g_variant_builder_init(&changes, G_VARIANT_TYPE_VARDICT);
    gboolean changed = FALSE;
    for (unsigned i = 0; i < G_N_ELEMENTS(names); i++) {
        g_autoptr(GVariant) value = g_variant_ref_sink(property(m, names[i]));
        if (last[i] && g_variant_equal(last[i], value)) continue;
        g_variant_builder_add(&changes, "{sv}", names[i], value);
        g_clear_pointer(&last[i], g_variant_unref);
        last[i] = g_steal_pointer(&value);
        changed = TRUE;
    }
    if (changed) g_dbus_connection_emit_signal(bus, NULL, PATH, "org.freedesktop.DBus.Properties",
        "PropertiesChanged", g_variant_new("(sa{sv}as)", PLAYER, &changes, NULL), NULL);
    else g_variant_builder_clear(&changes);
    if (m->seeked) g_dbus_connection_emit_signal(bus, NULL, PATH, PLAYER, "Seeked",
        g_variant_new("(x)", micros(m->state.position)), NULL);
    m->seeked = FALSE;
}

// A private dispatch context keeps desktop commands live while the UI sleeps.
static gpointer serve(gpointer raw) {
    Media *m = raw;
    g_autoptr(GDBusNodeInfo) node = g_dbus_node_info_new_for_xml(xml, NULL);
    g_autofree char *address = g_dbus_address_get_for_bus_sync(G_BUS_TYPE_SESSION, m->cancel, NULL);
    if (!address || !node) return NULL;
    g_autoptr(GDBusConnection) bus = g_dbus_connection_new_for_address_sync(address,
        G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
        NULL, m->cancel, NULL);
    if (!bus) return NULL;
    g_main_context_push_thread_default(m->context);
    const GDBusInterfaceVTable table = {.method_call = method, .get_property = get};
    guint ids[2];
    for (unsigned i = 0; i < 2; i++) ids[i] = g_dbus_connection_register_object(bus, PATH, node->interfaces[i],
                                                                             &table, m, NULL, NULL);
    // The private connection releases the name on disconnect. Avoid a blocking ReleaseName on quit.
    g_dbus_connection_call(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "RequestName", g_variant_new("(su)", ROOT ".localwave", 0u),
        NULL, G_DBUS_CALL_FLAGS_NONE, -1, m->cancel, NULL, NULL);
    GVariant *last[7] = {0};
    uint64_t revision = 0, updates = 0;
    g_autofree char *file = NULL;
    for (;;) {
        g_mutex_lock(&m->lock);
        if (m->closed) { g_mutex_unlock(&m->lock); break; }
        if (revision != m->revision) {
            revision = m->revision;
            unsigned width = m->state.artwork_width, height = m->state.artwork_height;
            g_autoptr(GBytes) bytes = g_steal_pointer(&m->pixels);
            g_mutex_unlock(&m->lock);
            if (file) unlink(file);
            g_free(file);
            file = save_art(bytes, width, height);
            g_mutex_lock(&m->lock);
            if (revision != m->revision) { g_mutex_unlock(&m->lock); continue; }
            if (file) m->art_uri = g_filename_to_uri(file, NULL, NULL);
            updates = 0;
        }
        if (updates != m->state.updates) {
            publish(m, bus, last);
            updates = m->state.updates;
        }
        g_mutex_unlock(&m->lock);
        g_main_context_iteration(m->context, TRUE);
    }
    if (file) unlink(file);
    for (unsigned i = 0; i < G_N_ELEMENTS(last); i++) g_clear_pointer(&last[i], g_variant_unref);
    for (unsigned i = 0; i < 2; i++) if (ids[i]) g_dbus_connection_unregister_object(bus, ids[i]);
    g_dbus_connection_close_sync(bus, m->cancel, NULL);
    g_main_context_pop_thread_default(m->context);
    return NULL;
}

void *lw_media_create(int publish, void (*wake)(void)) {
    if (!lw_is_main_thread()) return NULL;
    Media *m = g_new0(Media, 1);
    g_mutex_init(&m->lock);
    m->wake = wake;
    if (publish) {
        m->context = g_main_context_new();
        m->cancel = g_cancellable_new();
        m->thread = g_thread_new("lw-mpris", serve, m);
    }
    return m;
}

int lw_media_peek(void *raw, LWMediaCommand *command) {
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    if (!m->count) return 0;
    *command = m->pending[m->head];
    return 1;
}

void lw_media_ack(void *raw) {
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    if (m->count) {
        m->head = (m->head + 1) % 32;
        m->count--;
    }
}

static void clear_art(Media *m) {
    g_clear_pointer(&m->art_uri, g_free);
    g_clear_pointer(&m->pixels, g_bytes_unref);
    m->state.artwork_width = m->state.artwork_height = 0;
    m->revision++;
}

static char *string(const unsigned char *bytes, size_t length) {
    if (!length) return g_strdup("");
    if (!bytes || length > G_MAXSSIZE) return NULL;
    char *s = g_malloc(length + 1);
    memcpy(s, bytes, length);
    for (size_t i = 0; i < length; i++) if (!s[i]) s[i] = ' ';
    if (!g_utf8_validate(s, length, NULL)) { g_free(s); return NULL; }
    s[length] = 0;
    return s;
}

int lw_media_update(void *raw, const LWMediaInfo *v) {
    if (!lw_is_main_thread() || !isfinite(v->position) || v->position < 0 || !isfinite(v->duration) ||
        v->duration < 0 || v->playback_state < 1 || v->playback_state > 3) return 0;
    g_autofree char *title = string(v->title, v->title_len);
    g_autofree char *artist = string(v->artist, v->artist_len);
    g_autofree char *album = string(v->album, v->album_len);
    if (!title || !artist || !album) return 0;
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    if (v->song != m->state.song || v->generation != m->state.generation) {
        clear_art(m);
        g_snprintf(m->track, sizeof(m->track), PATH "/track/t%" G_GUINT64_FORMAT "_%" G_GUINT64_FORMAT,
                   (guint64)v->song, v->generation);
        m->seeked = FALSE;
    } else if (v->song && fabs(position(m) - v->position) >=
               (m->state.playback_state == 1 ? 0.25 : 0.000001)) m->seeked = TRUE;
    g_free(m->title); g_free(m->artist); g_free(m->album);
    m->title = g_steal_pointer(&title);
    m->artist = g_steal_pointer(&artist);
    m->album = g_steal_pointer(&album);
    m->enabled = v->has_queue ? (1u << 1) | (1u << 3) | (1u << 5) | (1u << 6) : 0;
    if (v->song) m->enabled |= (1u << 2) | (1u << 4);
    if (v->song && v->duration > 0) m->enabled |= 1u << 7;
    m->state = (LWMediaState){v->song, v->generation, v->position, v->duration, v->playback_state,
                              m->state.artwork_width, m->state.artwork_height, m->state.updates + 1};
    m->at = g_get_monotonic_time();
    if (m->context) g_main_context_wakeup(m->context);
    return 1;
}

int lw_media_artwork(void *raw, const unsigned char *pixels, size_t len, uint32_t width, uint32_t height) {
    if (!lw_is_main_thread() || width > 1024 || height > 1024 || len != (size_t)width * height * 4 ||
        (len && !pixels) || (!width != !height)) return 0;
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    if (!m->state.song) return 1;
    clear_art(m);
    m->state.artwork_width = width;
    m->state.artwork_height = height;
    if (m->context) {
        if (len) m->pixels = g_bytes_new(pixels, len);
        g_main_context_wakeup(m->context);
    }
    return 1;
}

void lw_media_release(void *raw) {
    Media *m = raw;
    if (m->thread) {
        g_mutex_lock(&m->lock);
        m->closed = TRUE;
        g_mutex_unlock(&m->lock);
        g_cancellable_cancel(m->cancel);
        g_main_context_wakeup(m->context);
        g_thread_join(m->thread);
        g_object_unref(m->cancel);
        g_main_context_unref(m->context);
    }
    clear_art(m);
    g_free(m->title); g_free(m->artist); g_free(m->album);
    g_mutex_clear(&m->lock);
    g_free(m);
}

#ifdef LW_INTEROP_TEST
int lw_media_test_enqueue(void *raw, int kind, double seconds) {
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    return enqueue(m, kind, seconds);
}

void lw_media_test_state(void *raw, LWMediaState *state) {
    Media *m = raw;
    g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&m->lock);
    *state = m->state;
}

int lw_media_test_callbacks(void) {
    Media *m = lw_media_create(0, NULL);
    if (!m) return 1;
    LWMediaInfo v = {.song = 7, .generation = 8, .duration = 20, .playback_state = 1, .has_queue = 1};
    int ok = lw_media_test_enqueue(m, 1, 0) == 110 && lw_media_update(m, &v);
    for (int i = 0; i < 32; i++) ok &= lw_media_test_enqueue(m, 1 + i % 7, 6.25) == 0;
    ok &= lw_media_test_enqueue(m, 1, 0) == 200;
    for (int i = 0; i < 32; i++) {
        LWMediaCommand c;
        ok &= lw_media_peek(m, &c) && c.kind == 1 + i % 7 && c.seconds == 6.25;
        lw_media_ack(m);
    }
    ok &= lw_media_artwork(m, (unsigned char[]){1,2,3,4}, 4, 1, 1);
    ok &= lw_media_update(m, &v) && m->state.artwork_width == 1;
    v.generation++;
    ok &= lw_media_update(m, &v) && !m->state.artwork_width;
    lw_media_release(m);
    return !ok;
}
#endif
