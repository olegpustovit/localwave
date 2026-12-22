#pragma once
#include "platform.h"
#include <glib.h>
#include <errno.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static inline int fail(char **error, const char *reason) {
    if (error) *error = g_strdup(reason);
    return 0;
}

static inline int write_all(int fd, const unsigned char *data, size_t length) {
    while (length) {
        ssize_t n = write(fd, data, length);
        if (n < 0 && errno == EINTR) continue;
        if (!n) errno = EIO;
        if (n <= 0) return 0;
        data += n;
        length -= n;
    }
    return 1;
}
