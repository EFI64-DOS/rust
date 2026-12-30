// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
#include <os_api.h>
#include <time.h>
#include <errno.h>
#include <sys/stat.h>
#include <stdint.h>
#include <unistd.h>

void edos_sleep(uint64_t sec, uint32_t ns) {
    struct timespec t = {(time_t)sec, (long)ns};
    while (nanosleep(&t, &t) < 0 && errno == EINTR) {
    }
}

int edos_metadata(const char *path, int fd, int follow, uint32_t *mode, uint64_t *length,
                  uint64_t *modified, uint64_t *created) {
    struct stat s;
    if ((path ? (follow ? stat(path, &s) : lstat(path, &s)) : fstat(fd, &s)) < 0)
        return -1;
    *mode = s.st_mode;
    *length = s.st_size;
    *modified = s.st_mtime;
    __builtin_memcpy(created, s.st_spare4, sizeof *created);
    return 0;
}

int edos_names(const char *path, char *names, unsigned cap) {
    intptr_t n = efi64dos_syscall(SYS_LIST_NAMES, (uintptr_t)path, (uintptr_t)names, cap);
    if (n < 0)
        errno = efi64dos_syscall(SYS_ERROR, 0, 0, 0);
    return n;
}

// LLVM's x64 COFF stack probe receives the frame size in RAX. Touch each
// intervening page without modifying RAX, RSP or the argument registers.
__asm__(".text\n"
        ".globl __chkstk\n"
        "__chkstk:\n"
        "lea 8(%rsp),%r10\n"
        "mov %rax,%r11\n"
        "1: cmp $4096,%r11\n"
        "jb 2f\n"
        "sub $4096,%r10\n"
        "testb $0,(%r10)\n"
        "sub $4096,%r11\n"
        "jmp 1b\n"
        "2: sub %r11,%r10\n"
        "testb $0,(%r10)\n"
        "ret\n");

#include <fcntl.h>
#include <signal.h>
#include <sys/wait.h>

#include <poll.h>

// Keep both endpoints out of the standard descriptor range, even when
// the caller started with stdin, stdout or stderr closed.
int edos_pipe(int pair[2]) {
    if (pipe(pair) < 0)
        return -1;
    for (int i = 0; i < 2; i++) {
        if (pair[i] < 3) {
            int fd = fcntl(pair[i], F_DUPFD_CLOEXEC, 3);
            if (fd < 0)
                goto fail;
            close(pair[i]);
            pair[i] = fd;
        } else if (fcntl(pair[i], F_SETFD, FD_CLOEXEC) < 0)
            goto fail;
    }
    return 0;
fail:
    {
        int err = errno;
        close(pair[0]);
        close(pair[1]);
        errno = err;
        return -1;
    }
}

int edos_ready(int out, int err) {
    struct pollfd fds[2] = {{out, POLLIN, 0}, {err, POLLIN, 0}};
    int n;
    do
        n = poll(fds, 2, -1);
    while (n < 0 && errno == EINTR);
    return n < 0 ? -1 : (!!fds[0].revents | (!!fds[1].revents << 1));
}

// A successful exec closes the error pipe. A failed one reports errno
// before exiting, so the parent can distinguish it from an exit code of 127.
int edos_spawn(char *const *args, const char *cwd, char **env, const int redirects[3]) {
    int channel[2];
    if (edos_pipe(channel) < 0)
        return -1;
    int child = fork();
    int err = errno;
    if (!child) {
        close(channel[0]);
        int src[3];
        for (int i = 0; i < 3; i++) {
            src[i] = redirects[i];
            if (src[i] == -1)
                continue;
            if (src[i] == -2) {
                src[i] = open("/dev/null", i ? O_WRONLY : O_RDONLY);
                if (src[i] < 0)
                    goto failed;
            }
            if (src[i] < 3) {
                src[i] = fcntl(src[i], F_DUPFD_CLOEXEC, 3);
                if (src[i] < 0)
                    goto failed;
            }
        }
        for (int i = 0; i < 3; i++) {
            if (src[i] < 0)
                continue;
            if (dup2(src[i], i) < 0)
                goto failed;
            if (redirects[i] == -2)
                close(src[i]);
        }
        if (env)
            environ = env;
        if (!cwd || !chdir(cwd))
            execvp(args[0], args);
    failed:
        err = errno;
        write(channel[1], &err, sizeof err);
        _exit(127);
    }
    close(channel[1]);
    if (child > 0) {
        ssize_t n;
        do
            n = read(channel[0], &err, sizeof err);
        while (n < 0 && errno == EINTR);
        if (!n) {
            close(channel[0]);
            return child;
        }
        if (n < 0) {
            err = errno;
            kill(child, SIGKILL);
        }
        waitpid(child, NULL, 0);
    }
    close(channel[0]);
    errno = err;
    return -1;
}

#include <pthread.h>
#include <sched.h>
#include <linux/futex.h>

int edos_thread_new(pthread_t *out, size_t stack, void *(*run)(void *), void *data) {
    pthread_attr_t attr;
    int err = pthread_attr_init(&attr);
    if (err)
        return err;
    err = pthread_attr_setstacksize(&attr, stack < 65536 ? 65536 : stack);
    if (!err)
        err = pthread_create(out, &attr, run, data);
    pthread_attr_destroy(&attr);
    return err;
}

size_t edos_parallelism(void) {
    cpu_set_t cpus;
    return sched_getaffinity(0, sizeof cpus, &cpus) < 0 ? 0 : CPU_COUNT(&cpus);
}

int edos_wait(volatile int *word, int expected, uint64_t ns) {
    struct timespec timeout = {ns / 1000000000, ns % 1000000000};
    int saved = errno;
    int rc = futex(word, FUTEX_WAIT, expected, ns == UINT64_MAX ? NULL : &timeout, NULL, 0);
    int timed_out = rc < 0 && errno == ETIMEDOUT;
    errno = saved;
    return !timed_out;
}

int edos_wake(volatile int *word, int count) { return futex(word, FUTEX_WAKE, count, NULL, NULL, 0); }
int edos_dup(int fd) { return fcntl(fd, F_DUPFD_CLOEXEC, 3); }

#include <string.h>
#include <stdio.h>
int edos_mtime(int fd, uint64_t seconds) {
    if (efi64dos_syscall(SYS_FMTIME, fd, seconds, 0) >= 0)
        return 0;
    errno = efi64dos_syscall(SYS_ERROR, 0, 0, 0);
    return -1;
}

int edos_canonical(const char *path, char result[264]) {
    char full[256];
    struct stat st;
    if (stat(path, &st) < 0)
        return -1;
    if (!strcmp(path, "/proc/self/exe")) {
        ssize_t n = readlink(path, result, 263);
        if (n < 0)
            return -1;
        result[n] = 0;
        return 0;
    }
    if (efi64dos_syscall(SYS_RESOLVE, (uintptr_t)path, (uintptr_t)full, 0) < 0) {
        errno = efi64dos_syscall(SYS_ERROR, 0, 0, 0);
        return -1;
    }
    // SYS_RESOLVE follows intermediate root links. Resolve the last one too.
    char link[16];
    if (lstat(full, &st) < 0)
        return -1;
    if (S_ISLNK(st.st_mode)) {
        ssize_t len = readlink(full, link, sizeof link - 1);
        if (len < 0)
            return -1;
        link[len] = 0;
        snprintf(result, 264, "/%s", link);
    } else if (full[0] == 'C')
        strcpy(result, full + 2);
    else
        snprintf(result, 264, "/mnt/%c%s", full[0], full + 2);
    return 0;
}

int edos_inet(int fd, OsInet *req) {
    intptr_t rc = efi64dos_syscall(SYS_INET, fd, (uintptr_t)req, 0);
    if (rc < 0)
        errno = efi64dos_syscall(SYS_ERROR, 0, 0, 0);
    return rc;
}

// Walk the fixed-size x64 COFF prologues described by the SDK linker's
// exception directory. No return addresses are guessed by scanning data.
struct trace_frame {
    uintptr_t ip, sp, start;
};
extern const uint8_t __ImageBase[];
static uint32_t fetch32(const uint8_t *p) {
    uint32_t n;
    memcpy(&n, p, sizeof n);
    return n;
}

// The COFF ABI permits RBP anywhere in a frame. Capture the true return
// slot at function entry, before the compiler emits a prologue.
__asm__(".text\n.globl edos_trace\nedos_trace:\n"
        "mov %rsp,%r8\njmp edos_trace_walk\n");
size_t edos_trace_walk(struct trace_frame *frames, size_t cap, uintptr_t slot) {
    pthread_attr_t attr;
    void *stack;
    size_t size;
    if (pthread_getattr_np(pthread_self(), &attr))
        return 0;
    int err = pthread_attr_getstack(&attr, &stack, &size);
    pthread_attr_destroy(&attr);
    if (err || size < 8 || slot < (uintptr_t)stack)
        return 0;
    uintptr_t last = (uintptr_t)stack + size - 8;
    const uint8_t *base = __ImageBase;
    uint32_t rva = fetch32(base), bytes = fetch32(base + 4), limit = fetch32(base + 8);
    if (bytes % 12 || rva > limit || bytes > limit - rva)
        return 0;
    size_t count = 0;
    while (slot <= last && count < cap) {
        uintptr_t ip;
        memcpy(&ip, (void *)slot, 8);
        uintptr_t pc = ip - 1 - (uintptr_t)base;
        if (pc >= limit)
            break;
        unsigned lo = 0, hi = bytes / 12;
        while (lo < hi) {
            unsigned m = lo + (hi - lo) / 2;
            if (fetch32(base + rva + 12 * m) <= pc)
                lo = m + 1;
            else
                hi = m;
        }
        if (!lo)
            break;
        const uint8_t *fn = base + rva + 12 * (lo - 1);
        if (pc >= fetch32(fn + 4))
            break;
        frames[count++] = (struct trace_frame){ip, slot + 8, (uintptr_t)base + fetch32(fn)};
        uint32_t record = fetch32(fn + 8);
        if (limit < 4 || record > limit - 4)
            break;
        const uint8_t *info = base + record;
        // Chained records and dynamic frame registers need a full unwinder.
        if (info[0] != 1 || info[3] || info[2] * 2u > limit - record - 4)
            break;
        uint64_t step = 8;
        for (unsigned i = 0; i < info[2]; i++) {
            const uint8_t *code = info + 4 + 2 * i;
            unsigned arg = code[1] >> 4;
            switch (code[1] & 15) {
            case 0:
                step += 8;
                break; // PUSH_NONVOL
            case 1:    // ALLOC_LARGE
                if (arg > 1 || i + 1 + arg >= info[2])
                    return count;
                step += arg ? fetch32(code + 2) : 8u * (code[2] + 256u * code[3]);
                i += 1 + arg;
                break;
            case 2:
                step += 8 * (arg + 1);
                break; // ALLOC_SMALL
            case 4:
            case 8:
                i++;
                break; // SAVE_NONVOL, SAVE_XMM128
            case 5:
            case 9:
                i += 2;
                break;
            default:
                return count;
            }
        }
        if (step > last - slot)
            break;
        slot += step;
    }
    return count;
}
