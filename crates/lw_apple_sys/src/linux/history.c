#include "preferences.h"
#include <fcntl.h>
#include <math.h>

void *lw_preferences_history(void *raw) { return snapshot(raw, FALSE); }
void lw_history_get(void *raw, int64_t song, int64_t *plays, double *last) {
    char key[48];
    g_snprintf(key, sizeof key, "history/%" G_GINT64_FORMAT, song);
    *plays = 0;
    *last = NAN;
    if (raw) g_variant_dict_lookup(((Preferences *)raw)->values, key, "(xd)", plays, last);
    if (*plays < 0) *plays = 0;
}
void lw_preferences_record_playback(void *raw, int64_t song, double now) {
    Preferences *p = snapshot(raw, TRUE);
    if (!p) return;
    char key[48];
    g_snprintf(key, sizeof key, "history/%" G_GINT64_FORMAT, song);
    int64_t count;
    double last;
    lw_history_get(p, song, &count, &last);
    if (count < INT64_MAX) ++count;
    g_variant_dict_insert(p->values, key, "(xd)", count, now);
    save(raw, p, FALSE);
}

int lw_touch_cache_file(const char *path, const char *root, double now) {
    g_autofree char *dir = g_path_get_dirname(path);
    if (strcmp(dir, root) || !isfinite(now) || now < 0 || now >= (double)INT64_MAX) return 0;
    int parent = open(root, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW);
    if (parent < 0) return 0;
    g_autofree char *name = g_path_get_basename(path);
    int fd = openat(parent, name, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    close(parent);
    if (fd < 0) return 0;
    struct stat status;
    struct timespec times[] = {{.tv_nsec = UTIME_OMIT}, {(time_t)now, (long)((now - floor(now)) * 1e9)}};
    int ok = !fstat(fd, &status) && S_ISREG(status.st_mode) && status.st_nlink == 1 && !futimens(fd, times);
    close(fd);
    return ok;
}
