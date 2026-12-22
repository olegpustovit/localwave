#include "platform.h"
#include <gst/app/gstappsink.h>
#include <gst/audio/audio.h>
#include <math.h>
#include <sys/stat.h>

static int fail(char **error, const char *reason) {
    if (error) *error = strdup(reason);
    return 0;
}

void lw_sha256(const unsigned char *bytes, uint32_t length, unsigned char digest[32]) {
    g_autoptr(GChecksum) sum = g_checksum_new(G_CHECKSUM_SHA256);
    g_checksum_update(sum, bytes, length);
    gsize n = 32;
    g_checksum_get_digest(sum, digest, &n);
}

int lw_waveform_version(const char *path, int known, LWFileInfo *info, char **error) {
    if (!lw_file_probe(path, known, info, error)) return 0;
    if (info->provider && !info->availability) return fail(error, "Waveform source is not confirmed local");
    struct stat st;
    if (lstat(path, &st) || !S_ISREG(st.st_mode)) return fail(error, "Waveform source must be a regular file");
    return 1;
}

static int accumulate(GstSample *sample, gint64 duration, float *peaks, char **error) {
    GstBuffer *buffer = gst_sample_get_buffer(sample);
    GstAudioInfo format;
    if (!gst_audio_info_from_caps(&format, gst_sample_get_caps(sample)) ||
        format.rate <= 0 || format.channels <= 0 || format.bpf != format.channels * 4)
        return fail(error, "Invalid waveform sample format");
    GstClockTime start = GST_BUFFER_PTS(buffer);
    if (!GST_CLOCK_TIME_IS_VALID(start)) return 1;
    GstMapInfo map;
    if (!gst_buffer_map(buffer, &map, GST_MAP_READ)) return fail(error, "Could not read waveform PCM");
    const float *pcm = (const float *)map.data;
    for (size_t frame = 0; frame < map.size / format.bpf; frame++) {
        double position = (start + (double)frame * GST_SECOND / format.rate) / duration;
        unsigned bucket = position >= 1 ? 511 : (unsigned)(position * 512);
        for (int channel = 0; channel < format.channels; channel++) {
            float value = fabsf(*pcm++);
            if (isfinite(value)) peaks[bucket] = fmaxf(peaks[bucket], value);
        }
    }
    gst_buffer_unmap(buffer, &map);
    return 1;
}

static int decode(GstElement *pipeline, GstAppSink *sink, int (*cancelled)(void *), void *user,
                  float *peaks, char **error) {
    g_autoptr(GstBus) bus = gst_element_get_bus(pipeline);
    gint64 duration = 0;
    gint64 deadline = g_get_monotonic_time() + 3 * G_USEC_PER_SEC;
    if (gst_element_set_state(pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE)
        return fail(error, "Could not configure waveform reader");
    for (;;) {
        if (cancelled(user)) return fail(error, "Waveform decoding was cancelled");
        g_autoptr(GstSample) sample = gst_app_sink_try_pull_sample(sink, 10 * GST_MSECOND);
        g_autoptr(GstMessage) message = gst_bus_pop_filtered(bus, GST_MESSAGE_ERROR | GST_MESSAGE_EOS);
        if (message && GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR)
            return fail(error, "Waveform audio read did not complete");
        if (!sample) {
            if ((duration || message) && gst_app_sink_is_eos(sink)) break;
            if (g_get_monotonic_time() >= deadline) return fail(error, "Waveform audio loading timed out");
            continue;
        }
        deadline = g_get_monotonic_time() + 3 * G_USEC_PER_SEC;
        // Without a VBR header the parser estimates the duration only after several frames.
        for (int i = 0; !duration && i < 50 && !cancelled(user); i++) {
            if (!gst_element_query_duration(pipeline, GST_FORMAT_TIME, &duration) || duration <= 0) {
                duration = 0;
                g_usleep(10000);
            }
        }
        if (!duration) return 2;
        if (!accumulate(sample, duration, peaks, error)) return 0;
    }
    if (!duration) return 2;
    float maximum = 0;
    for (unsigned i = 0; i < 512; i++) maximum = fmaxf(maximum, peaks[i]);
    if (maximum > 0) for (unsigned i = 0; i < 512; i++) peaks[i] = powf(peaks[i] / maximum, 0.7f);
    return 1;
}

int lw_waveform_decode(const char *path, int known, const LWFileInfo *expected,
                       int (*cancelled)(void *), void *user, float peaks[512], char **error) {
    if (lw_is_main_thread()) return fail(error, "Waveform decoding must run on a worker thread");
    if (cancelled(user)) return fail(error, "Waveform decoding was cancelled");
    LWFileInfo before, after;
    struct stat initial, final;
    if (!lw_waveform_version(path, known, &before, error)) return 0;
    if (expected->size != before.size || expected->modified != before.modified || stat(path, &initial))
        return fail(error, "Waveform source changed before decoding; retry it");
    memset(peaks, 0, 512 * sizeof(float));
    gst_init(NULL, NULL);
    g_autofree char *uri = gst_filename_to_uri(path, NULL);
    g_autoptr(GstElement) pipeline = gst_element_factory_make("playbin", NULL);
    g_autoptr(GstElement) sink = gst_element_factory_make("appsink", NULL);
    if (!pipeline || !sink || !uri) return fail(error, "Could not configure waveform reader");
    gst_object_ref_sink(sink);
    g_autoptr(GstCaps) caps = gst_caps_from_string("audio/x-raw,format=F32LE,layout=interleaved");
    g_object_set(sink, "sync", FALSE, "max-buffers", 60u, "caps", caps, NULL);
    g_object_set(pipeline, "flags", 2, "uri", uri, "audio-sink", sink, NULL);
    int result = decode(pipeline, GST_APP_SINK(sink), cancelled, user, peaks, error);
    gst_element_set_state(pipeline, GST_STATE_NULL);
    if (!result || !lw_waveform_version(path, known, &after, error)) return 0;
    if (before.size != after.size || before.modified != after.modified || stat(path, &final) ||
        initial.st_ino != final.st_ino || initial.st_dev != final.st_dev)
        return fail(error, "Waveform source changed during decoding; retry it");
    if (cancelled(user)) return fail(error, "Waveform decoding was cancelled");
    return result;
}
