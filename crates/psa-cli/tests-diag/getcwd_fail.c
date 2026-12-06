// getcwd_fail.c -- fault-injection helper for the tests-diag
// H014 current-dir-unknown runtime check (G-30, G26-A3).
//
// Interposes getcwd(3) and makes it fail with ENOENT, but ONLY
// when the calling process image is the psa binary itself (its
// /proc/self/exe path ends in "/psa"). The sla subprocess that
// build-exe spawns is therefore unaffected, and the build reaches
// psa's own current_dir() call, which must then fail cleanly with
// H014 current-dir-unknown (rc=1) instead of the old rc=101
// unwrap panic. Adapted from the G-26 fault-injection probe;
// the suite compiles it fresh with cc on every run and deletes
// it with the scratch dir, so no binary is committed and nothing
// leaks into later checks.
#define _GNU_SOURCE
#include <unistd.h>
#include <errno.h>
#include <dlfcn.h>
#include <string.h>
#include <limits.h>
static int decided = -1;
static char *(*real_getcwd)(char *, size_t) = NULL;
char *getcwd(char *buf, size_t size) {
    if (decided == -1) {
        char exe[PATH_MAX];
        ssize_t n = readlink("/proc/self/exe", exe, sizeof(exe) - 1);
        decided = 0;
        if (n > 0) {
            exe[n] = 0;
            size_t L = strlen(exe);
            if (L >= 4 && strcmp(exe + L - 4, "/psa") == 0) decided = 1;
        }
    }
    if (decided == 1) { errno = ENOENT; return NULL; }
    if (!real_getcwd) real_getcwd = dlsym(RTLD_NEXT, "getcwd");
    return real_getcwd(buf, size);
}
