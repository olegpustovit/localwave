#include "storage.h"
#include <curl/curl.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned char *body; uint64_t size; } LWHTTPResult;
typedef struct {
    CURL *easy;
    int fd;
    size_t limit, capacity;
    LWHTTPResult *result;
    const char *failure;
    int (*cancelled)(void *);
    int (*progress)(void *, uint64_t);
    void *user;
    uint64_t reported;
    gint64 next_report;
} Transfer;

static int report(Transfer *t) {
    t->reported = t->result->size;
    t->next_report = g_get_monotonic_time() + 50000;
    if (t->progress(t->user, t->reported)) return 1;
    t->failure = "HTTPS progress callback failed";
    return 0;
}
static size_t receive(char *bytes, size_t unit, size_t count, void *raw) {
    Transfer *t = raw;
    LWHTTPResult *r = t->result;
    size_t n = unit * count;
    if (t->cancelled(t->user)) return 0;
    if (t->easy) {
        long code = 0;
        curl_easy_getinfo(t->easy, CURLINFO_RESPONSE_CODE, &code);
        if (code != 200) return 0;
    }
    if (t->fd < 0) {
        if (n > t->limit - r->size) { t->failure = "HTTPS response exceeds the byte limit"; return 0; }
        if (r->size + n > t->capacity) {
            t->capacity = MIN(t->limit, MAX(2 * t->capacity, r->size + n));
            unsigned char *body = g_try_realloc(r->body, t->capacity);
            if (!body) { t->failure = "Could not allocate HTTPS response"; return 0; }
            r->body = body;
        }
        if (n) memcpy(r->body + r->size, bytes, n);
    } else if (!write_all(t->fd, (unsigned char *)bytes, n)) {
        t->failure = g_strerror(errno); return 0;
    }
    r->size += n;
    if (t->fd >= 0 && g_get_monotonic_time() >= t->next_report && !report(t)) return 0;
    return n;
}

static int request(Transfer *t, const char *url, char **error) {
#ifdef LW_INTEROP_TEST
    if (g_str_has_prefix(url, "https://localwave.invalid/")) {
        const char *path = url + strlen("https://localwave.invalid");
        if (!strcmp(path, "/missing")) return fail(error, "HTTP status 404");
        if (!strcmp(path, "/error")) return fail(error, "Fixture transport failure");
        if (strcmp(path, "/empty")) receive("abcdef", 1, 6, t);
        return !t->failure || fail(error, t->failure);
    }
#endif
    CURL *easy = t->easy = curl_easy_init();
    CURLM *multi = curl_multi_init();
    int ok = 0;
    if (!easy || !multi || curl_easy_setopt(easy, CURLOPT_URL, url) ||
        curl_easy_setopt(easy, CURLOPT_PROTOCOLS_STR, "https") ||
        curl_easy_setopt(easy, CURLOPT_FOLLOWLOCATION, 0L) ||
        curl_easy_setopt(easy, CURLOPT_NOSIGNAL, 1L) ||
        curl_easy_setopt(easy, CURLOPT_CONNECTTIMEOUT, 20L) ||
        curl_easy_setopt(easy, CURLOPT_LOW_SPEED_LIMIT, 1L) ||
        curl_easy_setopt(easy, CURLOPT_LOW_SPEED_TIME, 20L) ||
        curl_easy_setopt(easy, CURLOPT_WRITEFUNCTION, receive) ||
        curl_easy_setopt(easy, CURLOPT_WRITEDATA, t) || curl_multi_add_handle(multi, easy)) {
        fail(error, "Could not start HTTPS request"); goto done;
    }
    // Poll even during DNS and TLS so worker cancellation and deadlines stay responsive.
    int running = 1;
    while (running && !t->cancelled(t->user)) {
        if (curl_multi_perform(multi, &running) ||
            (running && curl_multi_poll(multi, NULL, 0, 50, NULL))) break;
    }
    int remaining;
    CURLMsg *message = curl_multi_info_read(multi, &remaining);
    long status = 0;
    curl_easy_getinfo(easy, CURLINFO_RESPONSE_CODE, &status);
    if (t->cancelled(t->user)) ok = 0;
    else if (t->failure) fail(error, t->failure);
    else if (status && status != 200) *error = g_strdup_printf("HTTP status %ld", status);
    else if (!message || message->msg != CURLMSG_DONE) fail(error, "HTTPS request failed");
    else if (message->data.result != CURLE_OK) {
        fail(error, curl_easy_strerror(message->data.result));
        switch (message->data.result) { // no answer from the server: a later attempt can succeed
            case CURLE_COULDNT_RESOLVE_HOST: case CURLE_COULDNT_CONNECT: case CURLE_OPERATION_TIMEDOUT:
            case CURLE_SEND_ERROR: case CURLE_RECV_ERROR: case CURLE_GOT_NOTHING: case CURLE_PARTIAL_FILE: ok = -3;
            default: break;
        }
    }
    else if (status != 200) fail(error, "Expected an HTTP response");
    else ok = 1;
    curl_multi_remove_handle(multi, easy);
done:
    if (multi) curl_multi_cleanup(multi);
    if (easy) curl_easy_cleanup(easy);
    return ok;
}

int lw_http_get(const char *url, size_t limit, const char *destination, char *temp,
                int (*cancelled)(void *), int (*progress)(void *, uint64_t), void *user,
                LWHTTPResult *result, char **error) {
    g_autoptr(GUri) uri = g_uri_parse(url, G_URI_FLAGS_ENCODED, NULL);
    if (!uri || g_ascii_strcasecmp(g_uri_get_scheme(uri), "https") || !g_uri_get_host(uri) ||
        !*g_uri_get_host(uri) || strpbrk(url, " \t\r\n\\")) {
        fail(error, "Expected an absolute HTTPS URL"); return -2;
    }
    Transfer t = {.fd = -1, .limit = limit, .result = result, .cancelled = cancelled,
                  .progress = progress, .user = user, .next_report = g_get_monotonic_time() + 50000};
    if (destination && (t.fd = mkostemp(temp, O_CLOEXEC)) < 0) return fail(error, g_strerror(errno));
    int ok = request(&t, url, error);
    if (destination) {
        if (ok == 1 && !cancelled(user) && (!t.reported || t.reported != result->size) && !report(&t))
            ok = fail(error, t.failure);
        if (close(t.fd) && ok == 1) ok = fail(error, g_strerror(errno));
    }
    if (cancelled(user)) {
        if (destination) unlink(temp);
        g_clear_pointer(error, g_free);
        fail(error, "HTTPS request cancelled"); return -1;
    }
    if (destination) {
        if (ok == 1 && rename(temp, destination)) ok = fail(error, g_strerror(errno));
        if (ok != 1) unlink(temp);
    }
    return ok;
}
