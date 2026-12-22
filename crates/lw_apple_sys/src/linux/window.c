#include "storage.h"
#include <gio/gio.h>

int lw_window_open_link(int kind) {
    if (!lw_is_main_thread() || (kind != 0 && kind != 1)) return 0;
    return g_app_info_launch_default_for_uri(kind == 0 ?
        "https://github.com/olegpustovit/localwave/blob/dev/docs/privacy.md" :
        "https://github.com/olegpustovit/localwave/issues", NULL, NULL);
}
int lw_window_reveal_file(const char *path) {
    g_autofree char *uri = lw_normalized_file_url(path);
    if (!uri) return 0;
    g_autoptr(GDBusConnection) bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
    if (bus) {
        const char *items[] = {uri, NULL};
        g_autoptr(GVariant) result = g_dbus_connection_call_sync(bus, "org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1", "ShowItems",
            g_variant_new("(^ass)", items, ""), NULL, G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
        if (result) return 1;
    }
    g_autofree char *folder = g_path_get_dirname(path);
    g_autofree char *parent = lw_normalized_file_url(folder);
    return parent && g_app_info_launch_default_for_uri(parent, NULL, NULL);
}
int lw_window_route_picker(double x, double y) {
    (void)x; (void)y;
    return 0;
}
int lw_window_share_files(const char *const *paths, size_t count, double x, double y) {
    (void)paths; (void)count; (void)x; (void)y;
    return 0;
}
