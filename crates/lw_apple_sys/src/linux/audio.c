#include "platform.h"
#include <gst/pbutils/pbutils.h>
#include <errno.h>
#include <math.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

#define LIMIT (64 * 1024 * 1024)

typedef struct {
    char *text[6];
    size_t lengths[6];
    double numbers[7];
    unsigned char *art, digest[32];
    size_t art_size;
} Audio;

static int fail(char **error, const char *reason) {
    if (error) *error = strdup(reason);
    return 0;
}

int lw_file_probe(const char *path, int known, LWFileInfo *info, char **error) {
    if (lw_is_main_thread()) return fail(error, "File probes must run on a worker thread");
    if (!path || *path != '/') return fail(error, "Expected an absolute audio path");
    struct stat st;
    if (stat(path, &st)) return fail(error, g_strerror(errno));
    if (S_ISDIR(st.st_mode)) return fail(error, "Audio path is a folder");
    if (!S_ISREG(st.st_mode)) return fail(error, "Audio source must be a regular file");
    g_autofree char *full = realpath(path, NULL);
    if (!full) return fail(error, g_strerror(errno));
    int provider = strstr(full, "/Library/CloudStorage/") || strstr(full, "/Library/CloudDocs/") ||
        strstr(full, "/Library/Mobile Documents/") || strstr(full, "/Library/FileProvider/") ||
        strstr(full, "/FileProviderStorage/") || strstr(full, "/File Provider Storage/") ||
        (g_str_has_prefix(full, "/run/user/") && strstr(full, "/gvfs/"));
    *info = (LWFileInfo){(known || !provider) && !access(path, R_OK), provider, st.st_size,
                         st.st_mtim.tv_sec + st.st_mtim.tv_nsec * 1e-9};
    return 1;
}

static void tags(Audio *a, const GstTagList *list) {
    if (!list) return;
    const char *names[] = {GST_TAG_ARTIST, GST_TAG_TITLE, GST_TAG_ALBUM, GST_TAG_ALBUM_ARTIST};
    for (unsigned i = 0; i < 4; i++) {
        if (!a->text[i] && gst_tag_list_get_string_index(list, names[i], 0, &a->text[i]))
            a->lengths[i] = strlen(a->text[i]);
    }
    GstDateTime *date;
    GDate *day;
    if (gst_tag_list_get_date_time(list, GST_TAG_DATE_TIME, &date)) {
        a->numbers[3] = gst_date_time_get_year(date);
        gst_date_time_unref(date);
    } else if (gst_tag_list_get_date(list, GST_TAG_DATE, &day)) {
        a->numbers[3] = g_date_get_year(day);
        g_date_free(day);
    }
    guint number;
    if (gst_tag_list_get_uint(list, GST_TAG_TRACK_NUMBER, &number)) a->numbers[4] = number;
    if (gst_tag_list_get_uint(list, GST_TAG_ALBUM_VOLUME_NUMBER, &number)) a->numbers[5] = number;
    GstSample *image;
    if (!a->art && (gst_tag_list_get_sample(list, GST_TAG_IMAGE, &image) ||
                    gst_tag_list_get_sample(list, GST_TAG_PREVIEW_IMAGE, &image))) {
        GstBuffer *buffer = gst_sample_get_buffer(image);
        size_t size = buffer ? gst_buffer_get_size(buffer) : 0;
        GstMapInfo map;
        if (size >= 4 && size <= LIMIT && gst_buffer_map(buffer, &map, GST_MAP_READ)) {
            if (!memcmp(map.data, "\x89PNG", 4) || !memcmp(map.data, "\xff\xd8\xff", 3)) {
                a->art = g_memdup2(map.data, size);
                a->art_size = size;
            }
            gst_buffer_unmap(buffer, &map);
        }
        gst_sample_unref(image);
    }
}

// GStreamer strings end at NUL. Keep the full UTF-8 payload of iTunes text atoms.
static void mp4_text(Audio *a, int fd, off_t start, off_t end, unsigned depth) {
    const char *boxes[] = {"moov", "udta", "meta", "ilst"};
    const char *keys[] = {"\251ART", "\251nam", "\251alb", "aART"};
    unsigned char h[24];
    for (unsigned boxes_read = 0; boxes_read < 4096 && end - start >= 8; boxes_read++) {
        if (pread(fd, h, 8, start) != 8) return;
        guint32 size = GST_READ_UINT32_BE(h);
        if (size < 8 || size > end - start) return;
        if (depth < 4) {
            if (!memcmp(h + 4, boxes[depth], 4)) {
                mp4_text(a, fd, start + (depth == 2 ? 12 : 8), start + size, depth + 1);
                return;
            }
        } else if (size > 24 && size <= LIMIT && pread(fd, h, 24, start) == 24 &&
                   !memcmp(h + 12, "data", 4) && GST_READ_UINT32_BE(h + 8) == size - 8 &&
                   GST_READ_UINT32_BE(h + 16) == 1) {
            for (unsigned i = 0; i < 4; i++) {
                if (memcmp(h + 4, keys[i], 4)) continue;
                size_t n = size - 24;
                g_autofree char *data = g_malloc(n);
                if (pread(fd, data, n, start + 24) == (ssize_t)n && memchr(data, 0, n)) {
                    g_free(a->text[i]);
                    a->text[i] = g_steal_pointer(&data);
                    a->lengths[i] = n;
                }
            }
        }
        start += size;
    }
}

static void discover(Audio *a, const char *path) {
    gst_init(NULL, NULL);
    g_autofree char *uri = gst_filename_to_uri(path, NULL);
    GstDiscoverer *reader = gst_discoverer_new(3 * GST_SECOND, NULL);
    GstDiscovererInfo *info = reader && uri ? gst_discoverer_discover_uri(reader, uri, NULL) : NULL;
    GList *streams = info ? gst_discoverer_info_get_audio_streams(info) : NULL;
    if (streams && gst_discoverer_info_get_result(info) == GST_DISCOVERER_OK) {
        GstDiscovererAudioInfo *audio = streams->data;
        GstClockTime duration = gst_discoverer_info_get_duration(info);
        if (GST_CLOCK_TIME_IS_VALID(duration)) a->numbers[0] = (double)duration / GST_SECOND;
        a->numbers[1] = gst_discoverer_audio_info_get_sample_rate(audio);
        a->numbers[6] = gst_discoverer_audio_info_get_bitrate(audio);
        g_autoptr(GstCaps) caps = gst_discoverer_stream_info_get_caps(streams->data);
        if (caps) a->text[5] = gst_pb_utils_get_codec_description(caps);
        // A lossy codec has no bit depth; the discoverer reports its decoder's output.
        const char *codec = caps ? gst_structure_get_name(gst_caps_get_structure(caps, 0)) : "";
        if (!strcmp(codec, "audio/x-flac") || !strcmp(codec, "audio/x-alac") || !strcmp(codec, "audio/x-raw"))
            a->numbers[2] = gst_discoverer_audio_info_get_depth(audio);
        if (a->text[5]) a->lengths[5] = strlen(a->text[5]);
        tags(a, gst_discoverer_stream_info_get_tags(streams->data));
        GstDiscovererStreamInfo *root = gst_discoverer_info_get_stream_info(info);
        if (GST_IS_DISCOVERER_CONTAINER_INFO(root))
            tags(a, gst_discoverer_container_info_get_tags(GST_DISCOVERER_CONTAINER_INFO(root)));
        if (root) gst_discoverer_stream_info_unref(root);
    } else {
        a->text[4] = g_strdup("Could not read audio file");
        a->lengths[4] = strlen(a->text[4]);
    }
    gst_discoverer_stream_info_list_free(streams);
    if (info) gst_discoverer_info_unref(info);
    if (reader) gst_object_unref(reader);
}

void lw_audio_release(void *raw) {
    Audio *a = raw;
    if (!a) return;
    for (unsigned i = 0; i < G_N_ELEMENTS(a->text); i++) g_free(a->text[i]);
    g_free(a->art);
    g_free(a);
}

void *lw_audio_read(const char *path, int known, int (*cancelled)(void *), void *user,
                    int (*extra)(void *, const char *), void *ctx, char **error) {
    LWFileInfo before, after;
    if (lw_is_main_thread()) { fail(error, "Audio import must run on a worker thread"); return NULL; }
    if (cancelled(user)) { fail(error, "Audio import was cancelled"); return NULL; }
    if (!lw_file_probe(path, known, &before, error)) return NULL;
    if (before.provider && !before.availability) { fail(error, "Audio file is not confirmed local"); return NULL; }
    FILE *file = fopen(path, "rbe");
    if (!file) { fail(error, g_strerror(errno)); return NULL; }
    Audio *a = g_new0(Audio, 1);
    for (unsigned i = 0; i < G_N_ELEMENTS(a->numbers); i++) a->numbers[i] = NAN;
    discover(a, path);
    g_autoptr(GChecksum) sum = g_checksum_new(G_CHECKSUM_SHA256);
    g_autofree unsigned char *buffer = g_malloc(256 * 1024);
    size_t n;
    while (!cancelled(user) && (n = fread(buffer, 1, 256 * 1024, file)))
        g_checksum_update(sum, buffer, n);
    int failed = ferror(file);
    if (!failed && !cancelled(user) && !a->text[4]) mp4_text(a, fileno(file), 0, before.size, 0);
    fclose(file);
    if (cancelled(user)) fail(error, "Audio import was cancelled");
    else if (failed) fail(error, "Could not read audio file");
    else if (!extra(ctx, path)) fail(error, "Additional audio metadata read failed");
    else if (lw_file_probe(path, known, &after, error)) {
        if (before.size == after.size && before.modified == after.modified) {
            n = sizeof(a->digest);
            g_checksum_get_digest(sum, a->digest, &n);
            return a;
        }
        fail(error, "Audio file changed during import; retry it");
    }
    lw_audio_release(a);
    return NULL;
}

const unsigned char *lw_audio_text(void *raw, unsigned slot, size_t *len) {
    Audio *a = raw;
    *len = slot < G_N_ELEMENTS(a->text) ? a->lengths[slot] : 0;
    return slot < G_N_ELEMENTS(a->text) ? (unsigned char *)a->text[slot] : NULL;
}

double lw_audio_number(void *raw, unsigned slot) {
    Audio *a = raw;
    return slot < G_N_ELEMENTS(a->numbers) ? a->numbers[slot] : NAN;
}

const unsigned char *lw_audio_data(void *raw, unsigned slot, size_t *len) {
    Audio *a = raw;
    *len = slot ? sizeof(a->digest) : a->art_size;
    return slot ? a->digest : a->art;
}
