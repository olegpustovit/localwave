#include "storage.h"
#include <fcntl.h>
#include <gdk-pixbuf/gdk-pixbuf.h>

#define LIMIT (64 * 1024 * 1024)

int lw_artwork_store(const char *documents, const unsigned char *bytes, size_t length, char **relative, char **error) {
    if (!length) return 0;
    if (*documents != '/' || length > LIMIT) { fail(error, "Invalid artwork location or size"); return -1; }
    const char *extension;
    if (length >= 4 && !memcmp(bytes, "\x89PNG", 4)) extension = "png";
    else if (length >= 4 && !memcmp(bytes, "\xff\xd8\xff", 3)) extension = "jpg";
    else if (length >= 12 && !memcmp(bytes, "RIFF", 4) && !memcmp(bytes + 8, "WEBP", 4)) extension = "webp";
    else return 0;
    g_autofree char *digest = g_compute_checksum_for_data(G_CHECKSUM_SHA256, bytes, length);
    g_autofree char *name = g_strdup_printf("CoverArt/cover-%s.%s", digest, extension);
    g_autofree char *path = g_build_filename(documents, name, NULL);
    g_autofree char *parent = g_path_get_dirname(path);
    if (g_mkdir_with_parents(parent, 0700) || (!g_file_test(path, G_FILE_TEST_IS_REGULAR) &&
        !g_file_set_contents_full(path, (const char *)bytes, length, G_FILE_SET_CONTENTS_CONSISTENT, 0600, NULL))) {
        fail(error, "Could not save cover art"); return -1;
    }
    *relative = g_steal_pointer(&name);
    return 1;
}

typedef struct { int maximum; gboolean valid; } Bounds;
static void size_prepared(GdkPixbufLoader *loader, int width, int height, Bounds *bounds) {
    bounds->valid = width > 0 && height > 0 && width <= 32768 && height <= 32768 && width * height <= LIMIT;
    if (!bounds->valid) gdk_pixbuf_loader_set_size(loader, 1, 1);
    else if (MAX(width, height) > bounds->maximum) {
        double scale = (double)bounds->maximum / MAX(width, height);
        gdk_pixbuf_loader_set_size(loader, MAX(1, (int)(width * scale + 0.5)), MAX(1, (int)(height * scale + 0.5)));
    }
}

void *lw_artwork_thumbnail(const char *path, uint32_t maximum, uint32_t *width, uint32_t *height, char **error) {
    if (lw_is_main_thread() || *path != '/' || !maximum || maximum > 1024) {
        fail(error, "Cover thumbnails require an absolute file path, a worker and 1...1024 pixels"); return NULL;
    }
    LWFileInfo before, after;
    if (!lw_file_probe(path, 0, &before, error)) return NULL;
    if (before.availability == 2 || (before.provider && before.availability != 1)) {
        fail(error, "Cover art is not confirmed local"); return NULL;
    }
    if (before.size > LIMIT) { fail(error, "Cover art exceeds 64 MiB"); return NULL; }
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    struct stat st;
    if (fd < 0 || fstat(fd, &st) || !S_ISREG(st.st_mode) || st.st_size != before.size) {
        if (fd >= 0) close(fd);
        fail(error, "Could not read cover art"); return NULL;
    }
    g_autoptr(GdkPixbufLoader) loader = gdk_pixbuf_loader_new();
    Bounds bounds = {(int)maximum, FALSE};
    g_signal_connect(loader, "size-prepared", G_CALLBACK(size_prepared), &bounds);
    unsigned char buffer[65536];
    int64_t total = 0;
    while (total < before.size) {
        ssize_t n = read(fd, buffer, MIN((int64_t)sizeof buffer, before.size - total));
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0 || !gdk_pixbuf_loader_write(loader, buffer, n, NULL)) break;
        total += n;
    }
    close(fd);
    gboolean ok = gdk_pixbuf_loader_close(loader, NULL);
    if (!bounds.valid) { fail(error, "Could not verify cover art source pixel bound"); return NULL; }
    GdkPixbuf *pixbuf = gdk_pixbuf_loader_get_pixbuf(loader);
    if (!ok || total != before.size || !pixbuf) { fail(error, "Could not decode cover art"); return NULL; }
    if (!lw_file_probe(path, 0, &after, error)) return NULL;
    if (before.size != after.size || before.modified != after.modified) {
        fail(error, "Cover art changed during decoding; retry it"); return NULL;
    }
    g_autoptr(GdkPixbuf) oriented = gdk_pixbuf_apply_embedded_orientation(pixbuf);
    if (!oriented) { fail(error, "Could not decode cover art"); return NULL; }
    *width = gdk_pixbuf_get_width(oriented);
    *height = gdk_pixbuf_get_height(oriented);
    if (!*width || !*height || *width > maximum || *height > maximum) {
        fail(error, "Invalid cover thumbnail dimensions"); return NULL;
    }
    return g_steal_pointer(&oriented);
}
int lw_artwork_pixels(void *image, unsigned char *out, size_t len) {
    if (lw_is_main_thread() || !image || !out) return 0;
    size_t width = gdk_pixbuf_get_width(image), height = gdk_pixbuf_get_height(image);
    if (len != width * height * 4) return 0;
    const unsigned char *pixels = gdk_pixbuf_read_pixels(image);
    int channels = gdk_pixbuf_get_n_channels(image);
    for (size_t y = 0; y < height; ++y) {
        const unsigned char *p = pixels + y * gdk_pixbuf_get_rowstride(image);
        for (size_t x = 0; x < width; ++x, p += channels, out += 4) {
            out[3] = channels == 4 ? p[3] : 255;
            if (out[3]) memcpy(out, p, 3);
            else memset(out, 0, 3);
        }
    }
    return 1;
}
void lw_artwork_thumbnail_release(void *image) { g_object_unref(image); }
