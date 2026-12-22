#include "storage.h"
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>

static int system_fail(char **error) { return fail(error, g_strerror(errno)); }
static int interrupted(char **error) { fail(error, "Offline copy was cancelled"); return -1; }
static int require_local(const char *source, char **error) {
    LWFileInfo info;
    if (!lw_file_probe(source, 0, &info, error)) return 0;
    if (info.availability == 1) return 1;
    fail(error, "The audio file is not confirmed local while network simulation is enabled");
    return -2;
}
static int network_check(const char *source, void *preferences, char **error) {
    return lw_preferences_no_network(preferences) ? require_local(source, error) : 1;
}
static ssize_t chunk(int fd, unsigned char *buffer, size_t capacity) {
    size_t total = 0;
    while (total < capacity) {
        ssize_t count = read(fd, buffer + total, capacity - total);
        if (count < 0) { if (errno == EINTR) continue; return -1; }
        if (!count) break;
        total += (size_t)count;
    }
    return (ssize_t)total;
}
static gboolean identical(const char *left, const char *right, int (*cancelled)(void *), void *user) {
    int a = open(left, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    int b = open(right, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    struct stat sa, sb;
    gboolean same = a >= 0 && b >= 0 && !fstat(a, &sa) && !fstat(b, &sb) && S_ISREG(sa.st_mode) && S_ISREG(sb.st_mode) && sa.st_size == sb.st_size;
    unsigned char first[64 * 1024], second[64 * 1024];
    while (same) {
        if (cancelled(user)) { same = FALSE; break; }
        ssize_t size = chunk(a, first, sizeof(first)), other = chunk(b, second, sizeof(second));
        if (size < 0 || size != other || memcmp(first, second, (size_t)size)) { same = FALSE; break; }
        if (!size) break;
    }
    if (a >= 0) close(a);
    if (b >= 0) close(b);
    return same;
}

static int stream(const char *source, int input, int output, GChecksum *hash, void *preferences,
                  int (*cancelled)(void *), void *user, int (*progress)(void *, uint64_t),
                  void *progress_user, LWFileInfo *version, char **error) {
    struct stat original, after, current;
    if (fstat(input, &original)) return system_fail(error);
    if (!S_ISREG(original.st_mode)) return fail(error, "Offline audio source is not a regular file");
    unsigned char buffer[256 * 1024];
    uint64_t total = 0;
    for (;;) {
        if (cancelled(user)) return interrupted(error);
        if (version->availability != 1) {
            int status = network_check(source, preferences, error);
            if (status != 1) return status;
        }
        ssize_t n = read(input, buffer, sizeof buffer);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0 || !write_all(output, buffer, n)) return system_fail(error);
        if (!n) break;
        if (hash) g_checksum_update(hash, buffer, n);
        total += n;
        if (!progress(progress_user, total)) return fail(error, "Offline copy progress callback failed");
    }
    if (fstat(input, &after) || stat(source, &current)) return system_fail(error);
    LWFileInfo before = *version;
    if (!lw_file_probe(source, 0, version, error)) return 0;
    if (original.st_dev != current.st_dev || original.st_ino != current.st_ino ||
        original.st_size != after.st_size || (uint64_t)original.st_size != total ||
        original.st_mtim.tv_sec != after.st_mtim.tv_sec || original.st_mtim.tv_nsec != after.st_mtim.tv_nsec ||
        before.size != version->size || before.modified != version->modified)
        return fail(error, "Audio file changed during offline copy; retry it");
    struct timespec times[] = {{.tv_nsec = UTIME_OMIT}, original.st_mtim};
    if (futimens(output, times) || fsync(output)) return system_fail(error);
    return 1;
}

int lw_file_copy(const char *source, const char *dir, int preserve, const char *exact, void *preferences,
                 int (*cancelled)(void *), void *user, int (*progress)(void *, uint64_t),
                 void *progress_user, LWCopyResult *result, char **error) {
    if (lw_is_main_thread()) return fail(error, "Offline copies must run on a worker thread");
    if (cancelled(user)) return interrupted(error);
    if (*source != '/' || *dir != '/' || (exact && (strchr(exact, '/') || !strcmp(exact, "..") || !strcmp(exact, "."))))
        return fail(error, "Offline copy requires absolute file locations");
    LWFileInfo version;
    if (!lw_file_probe(source, 0, &version, error)) return 0;
    int status = network_check(source, preferences, error);
    if (status != 1) return status;
    if (g_mkdir_with_parents(dir, 0700)) return system_fail(error);
    g_autofree char *temp = g_build_filename(dir, ".localwave-XXXXXX.partial", NULL);
    int input = open(source, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    if (input < 0) return system_fail(error);
    int output = mkostemps(temp, 8, O_CLOEXEC);
    if (output < 0) { system_fail(error); close(input); return 0; }
    g_autoptr(GChecksum) hash = preserve ? NULL : g_checksum_new(G_CHECKSUM_SHA256);
    status = stream(source, input, output, hash, preferences, cancelled, user, progress, progress_user, &version, error);
    close(input);
    if (close(output) && status == 1) status = system_fail(error);
    if (status == 1 && cancelled(user)) status = interrupted(error);
    if (status != 1) { unlink(temp); return status; }

    g_autofree char *name = exact ? g_strdup(exact) : g_path_get_basename(source);
    if (hash) {
        char *dot = strrchr(name, '.');
        g_autofree char *suffix = dot && dot != name && dot[1] ? g_utf8_strdown(dot, -1) : NULL;
        g_free(name);
        name = g_strconcat(g_checksum_get_string(hash), suffix, NULL);
    }
    g_autofree char *dest = g_build_filename(dir, name, NULL);
    if (renameat2(AT_FDCWD, temp, AT_FDCWD, dest, RENAME_NOREPLACE)) {
        if (errno != EEXIST) status = system_fail(error);
        else if (exact) status = 2;
        else if (!identical(temp, dest, cancelled, user)) {
            if (cancelled(user)) status = interrupted(error);
            else if (!preserve) status = fail(error, "The existing offline file does not match its content digest");
            else {
                g_autofree char *uuid = g_uuid_string_random();
                g_free(dest);
                dest = g_strdup_printf("%s/%s-%s", dir, uuid, name);
                if (renameat2(AT_FDCWD, temp, AT_FDCWD, dest, RENAME_NOREPLACE)) status = system_fail(error);
            }
        }
        unlink(temp);
        if (status != 1) return status;
    }
    if (cancelled(user)) return interrupted(error);
    result->path = realpath(dest, NULL);
    if (!result->path) return system_fail(error);
    result->modified = version.modified;
    result->size = version.size;
    return 1;
}
