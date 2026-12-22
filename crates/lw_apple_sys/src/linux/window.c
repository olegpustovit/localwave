#include "storage.h"
#include <gio/gio.h>

int lw_window_open_link(int kind) {
    if (!lw_is_main_thread() || (kind != 0 && kind != 1)) return 0;
    return g_app_info_launch_default_for_uri(kind == 0 ?
        "https://github.com/olegpustovit/localwave/blob/dev/docs/privacy.md" :
        "https://github.com/olegpustovit/localwave/issues", NULL, NULL);
}
static void *reveal(void *raw) {
    g_autofree char *path = raw;
    g_autofree char *uri = lw_normalized_file_url(path);
    if (!uri) return NULL;
    g_autoptr(GDBusConnection) bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
    if (bus) {
        const char *items[] = {uri, NULL};
        g_autoptr(GVariant) result = g_dbus_connection_call_sync(bus, "org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1", "ShowItems",
            g_variant_new("(^ass)", items, ""), NULL, G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
        if (result) return NULL;
    }
    g_autofree char *folder = g_path_get_dirname(path);
    g_autofree char *parent = lw_normalized_file_url(folder);
    if (parent) g_app_info_launch_default_for_uri(parent, NULL, NULL);
    return NULL;
}
int lw_window_reveal_file(const char *path) {
    if (!path || *path != '/') return 0;
    char *copy = g_strdup(path);
    GThread *thread = g_thread_try_new("lw-reveal", reveal, copy, NULL);
    if (!thread) { g_free(copy); return 0; }
    g_thread_unref(thread);
    return 1;
}
int lw_window_route_picker(double x, double y) {
    (void)x; (void)y;
    return 0;
}
int lw_window_share_files(const char *const *paths, size_t count, double x, double y) {
    (void)paths; (void)count; (void)x; (void)y;
    return 0;
}
