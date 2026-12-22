#include "platform.h"
#include <stdlib.h>
#include <sys/syscall.h>
#include <unistd.h>

void lw_free_string(char *text) { free(text); }

int lw_is_main_thread(void) { return getpid() == (pid_t)syscall(SYS_gettid); }
