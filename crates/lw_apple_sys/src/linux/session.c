#include "platform.h"
#include <glib.h>
#include <string.h>

typedef struct {
    GMutex lock;
    LWSessionEvent events[32];
    unsigned head, count;
    uint64_t sequence, pause, processed;
    gboolean overflow;
    void (*wake)(void);
} Session;

void *lw_session_create(void (*wake)(void)) {
    Session *s = g_new0(Session, 1);
    g_mutex_init(&s->lock);
    s->wake = wake;
    return s;
}

int lw_session_activate(void *raw, char **error) {
    if (lw_is_main_thread()) {
        if (error) *error = strdup("Audio session activation must run on a worker");
        return -1;
    }
    Session *s = raw;
    g_mutex_lock(&s->lock);
    int ready = !s->overflow && s->pause <= s->processed;
    g_mutex_unlock(&s->lock);
    return ready;
}

int lw_session_peek(void *raw, LWSessionEvent *event) {
    Session *s = raw;
    g_mutex_lock(&s->lock);
    int present = s->count != 0;
    if (present) *event = s->events[s->head];
    g_mutex_unlock(&s->lock);
    return present;
}

void lw_session_ack(void *raw, uint64_t sequence) {
    Session *s = raw;
    g_mutex_lock(&s->lock);
    if (s->count && s->events[s->head].sequence == sequence) {
        if (s->events[s->head].kind == 4) s->overflow = FALSE;
        s->head = (s->head + 1) % 32;
        s->count--;
    }
    g_mutex_unlock(&s->lock);
}

void lw_session_processed(void *raw, uint64_t sequence) {
    Session *s = raw;
    g_mutex_lock(&s->lock);
    s->processed = MAX(s->processed, sequence);
    g_mutex_unlock(&s->lock);
}

void lw_session_release(void *raw) {
    Session *s = raw;
    g_mutex_clear(&s->lock);
    g_free(s);
}

#ifdef LW_INTEROP_TEST
void lw_session_test_push(void *raw, uint32_t kind, int resume) {
    Session *s = raw;
    g_mutex_lock(&s->lock);
    if (s->count == 32) {
        s->head = s->count = 0;
        s->overflow = TRUE;
        kind = 4;
        resume = 0;
    }
    if (!s->overflow || !s->count) {
        s->events[(s->head + s->count++) % 32] = (LWSessionEvent){++s->sequence, kind, resume != 0};
        if (kind != 2) s->pause = s->sequence;
    }
    g_mutex_unlock(&s->lock);
    if (s->wake) s->wake();
}

int lw_session_test_notifications(void) { return 0; }

int lw_session_test_activation(void) {
    Session *s = lw_session_create(NULL);
    int ok = lw_session_activate(s, NULL) == 1;
    lw_session_test_push(s, 1, 0);
    lw_session_ack(s, 1);
    ok &= lw_session_activate(s, NULL) == 0;
    lw_session_test_push(s, 5, 0);
    lw_session_processed(s, 1);
    ok &= lw_session_activate(s, NULL) == 0;
    lw_session_processed(s, 2);
    ok &= lw_session_activate(s, NULL) == 1;
    lw_session_release(s);
    return !ok;
}
#endif
