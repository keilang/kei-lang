#include <errno.h>
#include <dirent.h>
#include <sys/stat.h>
#include <limits.h>
#ifdef _WIN32
#include <process.h>
#else
#include <unistd.h>
#include <sys/wait.h>
#include <poll.h>
#include <fcntl.h>
#include <signal.h>
#endif
static char *kei_cstr(kei_arr *s) {
    char *p = (char *)malloc((size_t)s->len + 1);
    if (!p) kei_no_memory();
    memcpy(p, s->data, (size_t)s->len); p[s->len] = 0;
    return p;
}
/* To the system a string ends at its first NUL byte, so one with a NUL byte
   inside would name something else than it says ("a\0b" the file a). */
static int kei_has_nul(kei_arr *s) { return memchr(s->data, 0, (size_t)s->len) != NULL; }
/* The name of a file or a variable for the system. One with a NUL byte
   becomes the empty name, which names nothing. */
static char *kei_name(kei_arr *s) {
    char *p = kei_cstr(s);
    if (kei_has_nul(s)) p[0] = 0;
    return p;
}
#ifndef _WIN32
/* What a path of std/fs names, for the system calls that take a directory and
   a name in it. A path from a function `.._beneath` is "\0DIR\0NAME": NAME is looked up
   from DIR part by part, no part may be `..` or a symbolic link, and so it
   leads nowhere else than below DIR, whatever others do to the tree
   meanwhile. `kei_place_open` returns an errno value, 0 for success; then
   `kei_place_close` has to follow. */
typedef struct { char *buf; const char *name; int dir; bool below; } kei_place;
#ifdef O_PATH
#define KEI_WALK (O_PATH | O_DIRECTORY | O_CLOEXEC)
#else
#define KEI_WALK (O_RDONLY | O_DIRECTORY | O_CLOEXEC)
#endif
static void kei_place_close(kei_place *q) {
    int e = errno;
    if (q->below && q->dir >= 0) close(q->dir);
    free(q->buf);
    errno = e;
}
static int kei_place_open(kei_place *q, kei_arr *path) {
    q->below = path->len > 0 && path->data[0] == 0;
    q->dir = AT_FDCWD;
    if (!q->below) { q->buf = kei_name(path); q->name = q->buf; return 0; }
    q->buf = kei_cstr(path);
    char *base = q->buf + 1, *end = q->buf + path->len;
    char *at = base + strlen(base);
    if (at < end) at++;
    q->name = ".";
    if (strlen(at) != (size_t)(end - at)) { free(q->buf); return EINVAL; }
    q->dir = open(base, KEI_WALK);
    bool more = false;
    while (q->dir >= 0) {
        while (*at == '/') at++;
        if (!*at) return 0;
        char *part = at;
        at += strcspn(at, "/");
        if (*at) *at++ = 0;
        if (!strcmp(part, "..")) { errno = EACCES; break; }
        if (!strcmp(part, ".")) continue;
        if (more) {
            int d = openat(q->dir, q->name, KEI_WALK | O_NOFOLLOW);
            int e = errno;
            close(q->dir);
            errno = e;
            q->dir = d;
            if (d < 0) break;
        }
        more = true;
        q->name = part;
    }
    int e = errno ? errno : EIO;
    kei_place_close(q);
    return e;
}
/* The file that a path of std/fs names, or -1 with errno. Below a directory
   nothing but a file or a directory is opened: no symbolic link, and nothing
   that could keep the program waiting. */
static int kei_open(kei_arr *path, int flags) {
    kei_place q;
    int e = kei_place_open(&q, path);
    if (e) { errno = e; return -1; }
    int f = openat(q.dir, q.name, flags | O_CLOEXEC | (q.below ? O_NOFOLLOW | O_NONBLOCK : 0), 0666);
    kei_place_close(&q);
    struct stat st;
    if (f >= 0 && q.below && (fstat(f, &st) != 0 || !(S_ISREG(st.st_mode) || S_ISDIR(st.st_mode)))) {
        close(f);
        errno = EACCES;
        return -1;
    }
    return f;
}
#endif
static FILE *kei_fopen(kei_arr *path, const char *mode) {
#ifdef _WIN32
    char *p = kei_name(path);
    FILE *fp = fopen(p, mode);
    free(p);
    return fp;
#else
    int f = kei_open(path, mode[0] == 'r' ? O_RDONLY : O_WRONLY | O_CREAT | (mode[0] == 'a' ? O_APPEND : O_TRUNC));
    if (f < 0) return NULL;
    FILE *fp = fdopen(f, mode);
    if (!fp) { int e = errno; close(f); errno = e; }
    return fp;
#endif
}
/* A program and its arguments for exec, or NULL if there is no program or a
   string among them has a NUL byte. */
static char **kei_argv_c(kei_arr *argv) {
    int64_t n = argv->len;
    if (n == 0) return NULL;
    for (int64_t i = 0; i < n; i++) if (kei_has_nul(((kei_arr **)argv->data)[i])) return NULL;
    char **a = (char **)malloc((size_t)(n + 1) * sizeof(char *));
    if (!a) kei_no_memory();
    for (int64_t i = 0; i < n; i++) a[i] = kei_cstr(((kei_arr **)argv->data)[i]);
    a[n] = NULL;
    return a;
}
static void kei_argv_free(char **a) {
    for (int64_t i = 0; a[i]; i++) free(a[i]);
    free(a);
}
static kei_arr *kei_read_all(FILE *fp) {
    size_t cap = 4096, n = 0; unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) return 0;
    for (;;) {
        if (n == cap) { cap *= 2; unsigned char *nb = (unsigned char *)realloc(buf, cap); if (!nb) { free(buf); return 0; } buf = nb; }
        size_t r = fread(buf + n, 1, cap - n, fp);
        n += r;
        if (r == 0) break;
    }
    if (ferror(fp)) { free(buf); return 0; }
    kei_arr *a = kei_str_lit((const char *)buf, (int64_t)n);
    free(buf);
    return a;
}
static int kei_cmp_names(const void *a, const void *b) {
    kei_arr *x = *(kei_arr *const *)a, *y = *(kei_arr *const *)b;
    int64_t n = x->len < y->len ? x->len : y->len;
    int c = memcmp(x->data, y->data, (size_t)n);
    return c ? c : (x->len > y->len) - (x->len < y->len);
}
/* Directory entries sorted by name; directories get a trailing '/', and so do
   symbolic links to one, but not below a directory. NULL on error. */
static kei_arr *kei_list_dir(kei_arr *path) {
#ifdef _WIN32
    char *p = kei_name(path);
    DIR *d = opendir(p);
    if (!d) { free(p); return 0; }
#else
    bool below = path->len > 0 && path->data[0] == 0;
    int f = kei_open(path, O_RDONLY | O_DIRECTORY);
    DIR *d = f < 0 ? NULL : fdopendir(f);
    if (!d) { int e = errno; if (f >= 0) close(f); errno = e; return 0; }
#endif
    kei_arr *a = kei_arr_alloc(0, sizeof(kei_arr *), 0);
    struct dirent *e;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        size_t nl = strlen(e->d_name);
        struct stat st;
#ifdef _WIN32
        size_t pl = strlen(p);
        char *full = (char *)malloc(pl + nl + 2);
        if (!full) kei_no_memory();
        memcpy(full, p, pl); full[pl] = '/'; memcpy(full + pl + 1, e->d_name, nl + 1);
        int dir = stat(full, &st) == 0 && S_ISDIR(st.st_mode);
        free(full);
#else
        int dir = fstatat(dirfd(d), e->d_name, &st, below ? AT_SYMLINK_NOFOLLOW : 0) == 0 && S_ISDIR(st.st_mode);
#endif
        kei_arr *s = kei_arr_alloc((int64_t)nl + dir, 1, 0);
        memcpy(s->data, e->d_name, nl);
        if (dir) s->data[nl] = '/';
        kei_push(&a, &s, 0, 0);
    }
    closedir(d);
#ifdef _WIN32
    free(p);
#endif
    qsort(a->data, (size_t)a->len, sizeof(kei_arr *), kei_cmp_names);
    return a;
}
static kei_arr *kei_real_path(kei_arr *path) {
    char *p = kei_name(path);
    char buf[PATH_MAX];
#ifdef _WIN32
    struct stat st;
    char *r = _fullpath(buf, p, PATH_MAX);
    if (r && stat(buf, &st) != 0) r = NULL;
#else
    char *r = realpath(p, buf);
#endif
    free(p);
    if (!r) return kei_str_lit("", 0);
    return kei_str_lit(buf, (int64_t)strlen(buf));
}
static int64_t kei_run(kei_arr *argv) {
    char **a = kei_argv_c(argv);
    if (!a) return -1;
    fflush(stdout);
    fflush(stderr);
    int64_t r = -1;
#ifdef _WIN32
    r = _spawnvp(_P_WAIT, a[0], (const char *const *)a);
#else
    pid_t pid = fork();
    if (pid == 0) {
        execvp(a[0], a);
        _exit(127);
    }
    int st = 0;
    pid_t w = -1;
    /* a signal that this program handles must not end the wait */
    while (pid > 0 && (w = waitpid(pid, &st, 0)) < 0 && errno == EINTR) {}
    if (w > 0 && WIFEXITED(st)) r = WEXITSTATUS(st);
#endif
    kei_argv_free(a);
    return r;
}
/* Every variable of the environment, as `NAME=value`. */
#ifndef _WIN32
extern char **environ;
#endif
static kei_arr *kei_x_environ(void) {
#ifdef _WIN32
    char **e = _environ;
#else
    char **e = environ;
#endif
    int64_t n = 0;
    while (e && e[n]) n++;
    kei_arr *a = kei_arr_alloc(n, sizeof(kei_arr *), 0);
    for (int64_t i = 0; i < n; i++) ((kei_arr **)a->data)[i] = kei_str_lit(e[i], (int64_t)strlen(e[i]));
    return a;
}
/* A pipe whose ends are not inherited by programs started later: a child
   started by another thread must not keep this child's input open. */
#ifndef _WIN32
#ifdef __linux__
int pipe2(int pipefd[2], int flags);
#endif
static int kei_pipe(int fd[2]) {
#ifdef __linux__
    return pipe2(fd, O_CLOEXEC);
#else
    if (pipe(fd) != 0) return -1;
    fcntl(fd[0], F_SETFD, FD_CLOEXEC);
    fcntl(fd[1], F_SETFD, FD_CLOEXEC);
    return 0;
#endif
}
/* Writing to a child that no longer reads is an error of that write, and
   must not stop this program. What SIGPIPE does belongs to the whole process,
   where another thread may be writing to its standard output, so only this
   write is kept from raising it: by its descriptor where the system can do
   that (macOS sends the signal to the process), and by this thread otherwise,
   which takes back the signal that its own write raised. */
static void kei_pipe_quiet(int fd) {
#ifdef F_SETNOSIGPIPE
    fcntl(fd, F_SETNOSIGPIPE, 1);
#else
    (void)fd;
#endif
}
#ifdef KEI_THREADS
#define KEI_SIGMASK pthread_sigmask
#else
#define KEI_SIGMASK sigprocmask
#endif
static ssize_t kei_pipe_write(int fd, const void *data, size_t n) {
#ifdef F_SETNOSIGPIPE
    return write(fd, data, n);
#else
    sigset_t one, before, now;
    sigemptyset(&one);
    sigaddset(&one, SIGPIPE);
    KEI_SIGMASK(SIG_BLOCK, &one, &before);
    sigpending(&now);
    int had = sigismember(&now, SIGPIPE);
    ssize_t w = write(fd, data, n);
    int e = errno;
    if (w < 0 && e == EPIPE && !had) {
        int got;
        sigpending(&now);
        if (sigismember(&now, SIGPIPE)) sigwait(&one, &got);
    }
    KEI_SIGMASK(SIG_SETMASK, &before, NULL);
    errno = e;
    return w;
#endif
}
#endif
/* std/os run_io: runs argv with `input` on its standard input and returns
   what it wrote to standard output; its standard error is inherited. The
   exit status (-1 if it could not be run or was killed) is kept for the
   next sys_run_status call. Input is written while output is read, so a
   program that answers before it has read everything does not deadlock. */
KEI_EACH(int64_t kei_my_run_status, kei_my_run_status, 0);
#define kei_run_status KEI_MY(kei_my_run_status)
static int64_t kei_x_sys_run_status(void) { return kei_run_status; }
static kei_arr *kei_x_sys_run_io(kei_arr *argv, kei_arr *input) {
    kei_run_status = -1;
#ifdef _WIN32
    (void)argv; (void)input;
    return kei_str_lit("", 0);
#else
    char **a = kei_argv_c(argv);
    if (!a) return kei_str_lit("", 0);
    int in[2], out[2];
    if (kei_pipe(in) != 0) { in[0] = in[1] = -1; }
    if (in[0] < 0 || kei_pipe(out) != 0) {
        if (in[0] >= 0) { close(in[0]); close(in[1]); }
        kei_argv_free(a);
        return kei_str_lit("", 0);
    }
    fflush(stdout);
    fflush(stderr);
    pid_t pid = fork();
    if (pid == 0) {
        signal(SIGPIPE, SIG_DFL);
        dup2(in[0], 0);
        dup2(out[1], 1);
        close(in[0]); close(in[1]); close(out[0]); close(out[1]);
        execvp(a[0], a);
        _exit(127);
    }
    close(in[0]);
    close(out[1]);
    kei_argv_free(a);
    size_t cap = 4096, got = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) kei_no_memory();
    if (pid > 0) {
        int wfd = in[1];
        int64_t sent = 0;
        kei_pipe_quiet(wfd);
        fcntl(wfd, F_SETFL, fcntl(wfd, F_GETFL) | O_NONBLOCK);
        if (input->len == 0) { close(wfd); wfd = -1; }
        for (;;) {
            struct pollfd fds[2];
            int k = 0;
            fds[k].fd = out[0]; fds[k].events = POLLIN; fds[k].revents = 0; k++;
            if (wfd >= 0) { fds[k].fd = wfd; fds[k].events = POLLOUT; fds[k].revents = 0; k++; }
            if (poll(fds, (nfds_t)k, -1) < 0) { if (errno == EINTR) continue; break; }
            if (wfd >= 0 && fds[1].revents) {
                ssize_t w = kei_pipe_write(wfd, input->data + sent, (size_t)(input->len - sent));
                if (w > 0) sent += w;
                if ((w < 0 && errno != EAGAIN && errno != EINTR) || sent == input->len) { close(wfd); wfd = -1; }
            }
            if (fds[0].revents) {
                if (got == cap) {
                    cap *= 2;
                    unsigned char *nb = (unsigned char *)realloc(buf, cap);
                    if (!nb) kei_no_memory();
                    buf = nb;
                }
                ssize_t r = read(out[0], buf + got, cap - got);
                if (r > 0) got += (size_t)r;
                else if (r == 0 || (errno != EINTR && errno != EAGAIN)) break;
            }
        }
        if (wfd >= 0) close(wfd);
        int st = 0;
        pid_t w;
        while ((w = waitpid(pid, &st, 0)) < 0 && errno == EINTR) {}
        if (w == pid && WIFEXITED(st)) kei_run_status = WEXITSTATUS(st);
    } else {
        close(in[1]);
    }
    close(out[0]);
    kei_arr *r = kei_str_lit((const char *)buf, (int64_t)got);
    free(buf);
    return r;
#endif
}
/* Standard input is read without holding its stdio lock: a task blocked
   reading it must not keep another task's `exit` from closing the streams
   (musl's exit locks every FILE). Only one task reads standard input at a
   time, as a program that reads requests does. */
#ifdef _WIN32
#define kei_stdin_getc() getc(stdin)
#else
#define kei_stdin_getc() getc_unlocked(stdin)
#endif
/* std/os read_line: one line of standard input without its line break,
   after flushing standard output; at the end of input kei_stdin_ended is 1
   (a last line without a line break is still a line). */
KEI_EACH(int64_t kei_my_stdin_ended, kei_my_stdin_ended, 0);
#define kei_stdin_ended KEI_MY(kei_my_stdin_ended)
static int64_t kei_x_sys_stdin_ended(void) { return kei_stdin_ended; }
static kei_arr *kei_x_sys_read_line(void) {
    fflush(stdout);
    size_t cap = 256, n = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) kei_no_memory();
    int ch;
    while ((ch = kei_stdin_getc()) != EOF && ch != '\n') {
        if (n == cap) {
            cap *= 2;
            unsigned char *nb = (unsigned char *)realloc(buf, cap);
            if (!nb) kei_no_memory();
            buf = nb;
        }
        buf[n++] = (unsigned char)ch;
    }
    kei_stdin_ended = ch == EOF && n == 0;
    kei_arr *r = kei_str_lit((const char *)buf, (int64_t)n);
    free(buf);
    return r;
}
/* std/os read_bytes: n bytes of standard input (fewer only where the input
   ends), after flushing standard output. It reads from the same buffer as
   read_line, so a header line and the body after it can be read in turn.
   The buffer grows as bytes arrive, so a large n from a peer costs memory
   only for the bytes actually sent. */
static kei_arr *kei_x_sys_read_bytes(int64_t n) {
    fflush(stdout);
    size_t cap = 256, got = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) kei_no_memory();
    while (n > 0 && got < (size_t)n) {
        if (got == cap) {
            cap *= 2;
            unsigned char *nb = (unsigned char *)realloc(buf, cap);
            if (!nb) kei_no_memory();
            buf = nb;
        }
        int ch = kei_stdin_getc();
        if (ch == EOF) break;
        buf[got++] = (unsigned char)ch;
    }
    kei_arr *a = kei_str_lit((const char *)buf, (int64_t)got);
    free(buf);
    return a;
}
/* std/os flush: writes out what standard output holds. */
static void kei_x_flush(void) { fflush(stdout); }
/* std/os self_path: the absolute path of the running program's executable,
   with symbolic links resolved, or "" when the system cannot tell. */
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif
static kei_arr *kei_x_self_path(void) {
#if defined(_WIN32)
    char *p = NULL;
    if (_get_pgmptr(&p) != 0 || !p || !*p) return kei_str_lit("", 0);
    return kei_real_path(kei_str_lit(p, (int64_t)strlen(p)));
#elif defined(__APPLE__)
    char buf[PATH_MAX];
    uint32_t size = sizeof buf;
    if (_NSGetExecutablePath(buf, &size) != 0) return kei_str_lit("", 0);
    return kei_real_path(kei_str_lit(buf, (int64_t)strlen(buf)));
#elif defined(__linux__)
    return kei_real_path(kei_str_lit("/proc/self/exe", 14));
#else
    return kei_real_path(kei_str_lit("/proc/curproc/file", 18));
#endif
}
/* std/os start/exchange/stop: a program that runs alongside this one,
   talked to through its standard input and output (its standard error is
   inherited). exchange writes the input while it reads the output, so a
   child that answers before it has read everything does not deadlock; it
   returns the output up to the first line equal to `until`, keeping what
   follows for the next call. If the child closes its output first, it
   returns all that is left and the child is over (kei_child_answered = 0).
   Calls on one child from several tasks take turns (its `mu`); none of them
   gives up the thread while it holds the lock. */
#ifdef KEI_THREADS
#include <pthread.h>
#define KEI_CHILD_LOCK(c) pthread_mutex_lock(&(c)->mu)
#define KEI_CHILD_UNLOCK(c) pthread_mutex_unlock(&(c)->mu)
#else
#define KEI_CHILD_LOCK(c) ((void)0)
#define KEI_CHILD_UNLOCK(c) ((void)0)
#endif
typedef struct {
    int pid;
    int in;
    int out;
    unsigned char *buf;
    size_t len, cap;
    int over;
#ifdef KEI_THREADS
    pthread_mutex_t mu;
#endif
} kei_child;
KEI_STATE(kei_child **kei_children, 0);
KEI_STATE(int64_t kei_nchildren, 0);
#ifdef KEI_THREADS
KEI_STATE(pthread_mutex_t kei_children_mu, PTHREAD_MUTEX_INITIALIZER);
#define KEI_CHILDREN_LOCK() pthread_mutex_lock(&kei_children_mu)
#define KEI_CHILDREN_UNLOCK() pthread_mutex_unlock(&kei_children_mu)
#else
#define KEI_CHILDREN_LOCK() ((void)0)
#define KEI_CHILDREN_UNLOCK() ((void)0)
#endif
#ifndef _WIN32
static int64_t kei_child_add(kei_child *c) {
    KEI_CHILDREN_LOCK();
    kei_child **t = (kei_child **)realloc(kei_children, (size_t)(kei_nchildren + 1) * sizeof(kei_child *));
    if (!t) kei_no_memory();
    kei_children = t;
    t[kei_nchildren] = c;
    int64_t id = kei_nchildren++;
    KEI_CHILDREN_UNLOCK();
    return id;
}
/* The child with this number, or null. */
static kei_child *kei_child_get(int64_t id) {
    KEI_CHILDREN_LOCK();
    kei_child *c = id >= 0 && id < kei_nchildren ? kei_children[id] : 0;
    KEI_CHILDREN_UNLOCK();
    return c;
}
#endif
KEI_EACH(int64_t kei_my_child_answered, kei_my_child_answered, 0);
#define kei_child_answered KEI_MY(kei_my_child_answered)
static int64_t kei_x_sys_child_answered(void) { return kei_child_answered; }
static int64_t kei_x_sys_child_start(kei_arr *argv) {
#ifdef _WIN32
    (void)argv;
    return -1;
#else
    char **a = kei_argv_c(argv);
    if (!a) return -1;
    int in[2], out[2];
    if (kei_pipe(in) != 0) { kei_argv_free(a); return -1; }
    if (kei_pipe(out) != 0) { close(in[0]); close(in[1]); kei_argv_free(a); return -1; }
    fflush(stdout);
    fflush(stderr);
    pid_t pid = fork();
    if (pid == 0) {
        signal(SIGPIPE, SIG_DFL);
        dup2(in[0], 0);
        dup2(out[1], 1);
        close(in[0]); close(in[1]); close(out[0]); close(out[1]);
        execvp(a[0], a);
        _exit(127);
    }
    kei_argv_free(a);
    close(in[0]);
    close(out[1]);
    if (pid < 0) { close(in[1]); close(out[0]); return -1; }
    fcntl(in[1], F_SETFD, FD_CLOEXEC);
    fcntl(out[0], F_SETFD, FD_CLOEXEC);
    kei_pipe_quiet(in[1]);
    fcntl(in[1], F_SETFL, fcntl(in[1], F_GETFL) | O_NONBLOCK);
    kei_child *c = (kei_child *)malloc(sizeof(kei_child));
    if (!c) kei_no_memory();
    c->pid = (int)pid; c->in = in[1]; c->out = out[0]; c->buf = NULL; c->len = 0; c->cap = 0; c->over = 0;
#ifdef KEI_THREADS
    pthread_mutex_init(&c->mu, NULL);
#endif
    return kei_child_add(c);
#endif
}
#ifndef _WIN32
/* The length of the output before the line `until` and the length with it
   (both -1 if the buffer has no such line yet). The lines before *line are
   not it, and the one that starts there has no end before *seen, so that the
   next search, after more output, goes on from there. */
static void kei_child_find(kei_child *c, kei_arr *until, size_t *line, size_t *seen, int64_t *before, int64_t *after) {
    size_t u = (size_t)until->len;
    *before = -1; *after = -1;
    while (*seen < c->len) {
        unsigned char *nl = (unsigned char *)memchr(c->buf + *seen, '\n', c->len - *seen);
        if (!nl) { *seen = c->len; return; }
        size_t start = *line, end = (size_t)(nl - c->buf);
        *line = end + 1; *seen = end + 1;
        if (end - start == u && memcmp(c->buf + start, until->data, u) == 0) {
            *before = (int64_t)start; *after = (int64_t)end + 1;
            return;
        }
    }
}
#endif
static kei_arr *kei_x_sys_child_exchange(int64_t id, kei_arr *input, kei_arr *until) {
    kei_child_answered = 0;
#ifdef _WIN32
    (void)id; (void)input; (void)until;
    return kei_str_lit("", 0);
#else
    kei_child *c = kei_child_get(id);
    if (!c) return kei_str_lit("", 0);
    kei_out_settle();
    KEI_CHILD_LOCK(c);
    int64_t sent = 0, before = -1, after = -1;
    size_t line = 0, seen = 0;
    int writing = !c->over && c->in >= 0 && input->len > 0;
    kei_child_find(c, until, &line, &seen, &before, &after);
    /* all of the input is written, also when the line came before that or was
       kept from an earlier exchange */
    while (!c->over && (before < 0 || writing)) {
        struct pollfd fds[2];
        int k = 0;
        fds[k].fd = c->out; fds[k].events = POLLIN; fds[k].revents = 0; k++;
        if (writing) { fds[k].fd = c->in; fds[k].events = POLLOUT; fds[k].revents = 0; k++; }
        kei_out_settle();
        if (poll(fds, (nfds_t)k, -1) < 0) { if (errno == EINTR) continue; c->over = 1; break; }
        if (writing && fds[1].revents) {
            ssize_t w = kei_pipe_write(c->in, input->data + sent, (size_t)(input->len - sent));
            if (w > 0) sent += w;
            if (w < 0 && errno != EAGAIN && errno != EINTR) writing = 0;
            if (sent == input->len) writing = 0;
        }
        if (fds[0].revents) {
            if (c->len == c->cap) {
                size_t nc = c->cap ? c->cap * 2 : 4096;
                unsigned char *nb = (unsigned char *)realloc(c->buf, nc);
                if (!nb) kei_no_memory();
                c->buf = nb; c->cap = nc;
            }
            ssize_t r = read(c->out, c->buf + c->len, c->cap - c->len);
            if (r > 0) { c->len += (size_t)r; if (before < 0) kei_child_find(c, until, &line, &seen, &before, &after); }
            else if (r == 0 || (errno != EINTR && errno != EAGAIN)) c->over = 1;
        }
    }
    kei_arr *r;
    if (before >= 0) {
        r = kei_str_lit((const char *)c->buf, before);
        memmove(c->buf, c->buf + after, c->len - (size_t)after);
        c->len -= (size_t)after;
        kei_child_answered = 1;
    } else {
        r = kei_str_lit((const char *)c->buf, (int64_t)c->len);
        c->len = 0;
    }
    KEI_CHILD_UNLOCK(c);
    return r;
#endif
}
/* Closes the child's input and waits for it: its exit status, or -1. */
static int64_t kei_x_sys_child_stop(int64_t id) {
#ifdef _WIN32
    (void)id;
    return -1;
#else
    kei_child *c = kei_child_get(id);
    if (!c) return -1;
    kei_out_settle();
    KEI_CHILD_LOCK(c);
    if (c->pid <= 0) { KEI_CHILD_UNLOCK(c); return -1; }
    if (c->in >= 0) { close(c->in); c->in = -1; }
    if (c->out >= 0) { close(c->out); c->out = -1; }
    free(c->buf); c->buf = NULL; c->len = c->cap = 0; c->over = 1;
    int st = 0;
    pid_t w;
    while ((w = waitpid((pid_t)c->pid, &st, 0)) < 0 && errno == EINTR) {}
    c->pid = 0;
    KEI_CHILD_UNLOCK(c);
    return w > 0 && WIFEXITED(st) ? WEXITSTATUS(st) : -1;
#endif
}
/* ---- std/fs, std/time and std/rand. File operations return an errno value
   (0 on success) or keep it in kei_fs_err for the next fs_error call, so the
   Kei side turns every failure into an `fs.Error` value. std/fs rejects a
   path with a NUL byte before it calls this code, except those that its own
   `beneath` makes. */
#include <time.h>
#ifdef _WIN32
#include <direct.h>
#include <fcntl.h>
#include <io.h>
#include <windows.h>
errno_t rand_s(unsigned int *r);
#else
#ifdef __linux__
#include <sys/random.h>
#endif
#endif
KEI_EACH(int kei_my_fs_err, kei_my_fs_err, 0);
#define kei_fs_err KEI_MY(kei_my_fs_err)
static int64_t kei_x_fs_error(void) { return kei_fs_err; }
/* The kind of an errno value, as the index of std/fs's `ErrorKind`. */
static int64_t kei_x_fs_kind(int64_t e) {
    switch (e) {
    case ENOENT: return 0;
    case EEXIST: return 1;
    case EACCES: case EPERM: return 2;
    case ENOTDIR: return 3;
    case EISDIR: return 4;
    case ENOTEMPTY: return 5;
    case EINVAL: case ENAMETOOLONG: return 6;
    default: return 7;
    }
}
static kei_arr *kei_x_fs_message(int64_t e) {
    const char *m = strerror((int)e);
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_x_fs_read(kei_arr *path) {
    FILE *fp = kei_fopen(path, "rb");
    if (!fp) { kei_fs_err = errno; return kei_str_lit("", 0); }
    kei_arr *a = kei_read_all(fp);
    int e = errno;
    fclose(fp);
    if (!a) { kei_fs_err = e ? e : EIO; return kei_str_lit("", 0); }
    kei_fs_err = 0;
    return a;
}
/* Up to n bytes of a file from an offset, "" at its end. What has no offsets
   (a pipe, a terminal) is an error. The file is opened for each call, so
   nothing stays open between them. */
static kei_arr *kei_x_fs_read_at(kei_arr *path, int64_t at, int64_t n) {
    FILE *fp = kei_fopen(path, "rb");
    if (!fp) { kei_fs_err = errno; return kei_str_lit("", 0); }
    kei_arr *a;
    errno = 0;
#ifdef _WIN32
    int moved = _fseeki64(fp, at, SEEK_SET) == 0;
#else
    int moved = (int64_t)(off_t)at == at && fseeko(fp, (off_t)at, SEEK_SET) == 0;
#endif
    if (moved) {
        unsigned char *buf = (unsigned char *)malloc((size_t)n);
        if (!buf) kei_no_memory();
        setvbuf(fp, NULL, _IONBF, 0);
        size_t r = fread(buf, 1, (size_t)n, fp);
        a = ferror(fp) ? NULL : kei_str_lit((const char *)buf, (int64_t)r);
        free(buf);
    } else {
        a = NULL;
    }
    int e = errno;
    fclose(fp);
    if (!a) { kei_fs_err = e ? e : EIO; return kei_str_lit("", 0); }
    kei_fs_err = 0;
    return a;
}
static int64_t kei_fs_put(kei_arr *path, kei_arr *data, const char *mode) {
    FILE *fp = kei_fopen(path, mode);
    if (!fp) return errno;
    size_t w = fwrite(data->data, 1, (size_t)data->len, fp);
    int e = w == (size_t)data->len ? 0 : (errno ? errno : EIO);
    if (fclose(fp) != 0 && !e) e = errno ? errno : EIO;
    return e;
}
static int64_t kei_x_fs_write(kei_arr *path, kei_arr *data) { return kei_fs_put(path, data, "wb"); }
static int64_t kei_x_fs_append(kei_arr *path, kei_arr *data) { return kei_fs_put(path, data, "ab"); }
/* [errno, kind (0 file, 1 directory, 2 other), size, permission bits,
   modification time in Unix seconds]. */
static kei_arr *kei_fs_info(int e, const struct stat *st) {
    kei_arr *a = kei_arr_alloc(5, sizeof(int64_t), 0);
    int64_t *v = (int64_t *)a->data;
    memset(v, 0, 5 * sizeof(int64_t));
    if (e) { v[0] = e; return a; }
    v[1] = S_ISREG(st->st_mode) ? 0 : S_ISDIR(st->st_mode) ? 1 : 2;
    v[2] = st->st_size < 0 ? 0 : (int64_t)st->st_size;
    v[3] = (int64_t)(st->st_mode & 07777);
    v[4] = (int64_t)st->st_mtime;
    return a;
}
/* Follows symbolic links, but below a directory they are something other. */
static kei_arr *kei_x_fs_stat(kei_arr *path) {
    struct stat st;
#ifdef _WIN32
    char *p = kei_name(path);
    int e = stat(p, &st) == 0 ? 0 : errno ? errno : EIO;
    free(p);
#else
    kei_place q;
    int e = kei_place_open(&q, path);
    if (!e) {
        if (fstatat(q.dir, q.name, &st, q.below ? AT_SYMLINK_NOFOLLOW : 0) != 0) e = errno ? errno : EIO;
        kei_place_close(&q);
    }
#endif
    return kei_fs_info(e, &st);
}
#ifdef _WIN32
static int64_t kei_x_fs_mkdir(kei_arr *path) {
    char *p = kei_name(path);
    int e = _mkdir(p) == 0 ? 0 : errno;
    free(p);
    return e;
}
static int64_t kei_x_fs_remove(kei_arr *path) {
    char *p = kei_name(path);
    int e = remove(p) == 0 || _rmdir(p) == 0 ? 0 : errno;
    free(p);
    return e;
}
static int64_t kei_x_fs_rename(kei_arr *from, kei_arr *to) {
    char *a = kei_name(from), *b = kei_name(to);
    int e = rename(a, b) == 0 ? 0 : errno;
    free(a);
    free(b);
    return e;
}
static int64_t kei_x_fs_truncate(kei_arr *path, int64_t size) {
    char *p = kei_name(path);
    int f = _open(p, _O_WRONLY | _O_BINARY);
    int e = f < 0 ? errno : _chsize_s(f, size);
    if (f >= 0) _close(f);
    free(p);
    return e;
}
#else
static int64_t kei_x_fs_mkdir(kei_arr *path) {
    kei_place q;
    int e = kei_place_open(&q, path);
    if (e) return e;
    e = mkdirat(q.dir, q.name, 0777) == 0 ? 0 : errno;
    kei_place_close(&q);
    return e;
}
static int64_t kei_x_fs_remove(kei_arr *path) {
    kei_place q;
    int e = kei_place_open(&q, path);
    if (e) return e;
    struct stat st;
    int dir = fstatat(q.dir, q.name, &st, AT_SYMLINK_NOFOLLOW) == 0 && S_ISDIR(st.st_mode);
    e = unlinkat(q.dir, q.name, dir ? AT_REMOVEDIR : 0) == 0 ? 0 : errno;
    kei_place_close(&q);
    return e;
}
static int64_t kei_x_fs_rename(kei_arr *from, kei_arr *to) {
    kei_place a, b;
    int e = kei_place_open(&a, from);
    if (e) return e;
    e = kei_place_open(&b, to);
    if (!e) {
        e = renameat(a.dir, a.name, b.dir, b.name) == 0 ? 0 : errno;
        kei_place_close(&b);
    }
    kei_place_close(&a);
    return e;
}
static int64_t kei_x_fs_truncate(kei_arr *path, int64_t size) {
    if ((int64_t)(off_t)size != size) return EFBIG;
    int f = kei_open(path, O_WRONLY | O_NONBLOCK);
    if (f < 0) return errno;
    int e = ftruncate(f, (off_t)size) == 0 ? 0 : errno;
    close(f);
    return e;
}
#endif
/* Open files. A handle is (generation << 32) | descriptor, as for sockets, so
   that one used after `close` is refused even if its number was given out
   again; a descriptor is closed when no call uses it any more. */
typedef struct { uint32_t gen, busy; bool open, closing; } kei_file;
KEI_STATE(kei_file *kei_files, 0);
KEI_STATE(int kei_nfiles, 0);
#ifdef KEI_THREADS
KEI_STATE(pthread_mutex_t kei_files_mu, PTHREAD_MUTEX_INITIALIZER);
#define KEI_FILES_LOCK() pthread_mutex_lock(&kei_files_mu)
#define KEI_FILES_UNLOCK() pthread_mutex_unlock(&kei_files_mu)
#else
#define KEI_FILES_LOCK() ((void)0)
#define KEI_FILES_UNLOCK() ((void)0)
#endif
#ifdef _WIN32
static int64_t kei_x_fs_open(kei_arr *path) { (void)path; kei_fs_err = ENOSYS; return -1; }
static kei_arr *kei_x_fs_file_info(int64_t h) { struct stat st; (void)h; return kei_fs_info(EBADF, &st); }
static kei_arr *kei_x_fs_file_read(int64_t h, int64_t at, int64_t n) { (void)h; (void)at; (void)n; kei_fs_err = EBADF; return kei_str_lit("", 0); }
static void kei_x_fs_close(int64_t h) { (void)h; }
#else
/* A handle of the file for reading, or -1. What is no file is an error. */
static int64_t kei_x_fs_open(kei_arr *path) {
    int f = kei_open(path, O_RDONLY | O_NONBLOCK);
    if (f < 0) { kei_fs_err = errno; return -1; }
    struct stat st;
    int e = fstat(f, &st) != 0 ? errno : S_ISREG(st.st_mode) ? 0 : S_ISDIR(st.st_mode) ? EISDIR : EINVAL;
    if (e) { close(f); kei_fs_err = e; return -1; }
    KEI_FILES_LOCK();
    if (f >= kei_nfiles) {
        int n = kei_nfiles ? kei_nfiles : 64;
        while (n <= f) n *= 2;
        kei_file *t = (kei_file *)realloc(kei_files, (size_t)n * sizeof *t);
        if (!t) kei_no_memory();
        memset(t + kei_nfiles, 0, (size_t)(n - kei_nfiles) * sizeof *t);
        kei_files = t;
        kei_nfiles = n;
    }
    kei_file *t = &kei_files[f];
    t->gen = (t->gen + 1) & 0x7fffffff;
    t->open = true;
    t->closing = false;
    int64_t h = ((int64_t)t->gen << 32) | f;
    KEI_FILES_UNLOCK();
    kei_fs_err = 0;
    return h;
}
/* The descriptor of a handle for one call, or -1. `kei_file_done` follows. */
static int kei_file_use(int64_t h) {
    int f = (int)(h & 0xffffffff);
    KEI_FILES_LOCK();
    if (h < 0 || f >= kei_nfiles || !kei_files[f].open || (int64_t)kei_files[f].gen != (h >> 32)) f = -1;
    else kei_files[f].busy++;
    KEI_FILES_UNLOCK();
    return f;
}
static void kei_file_done(int f) {
    KEI_FILES_LOCK();
    bool last = --kei_files[f].busy == 0 && kei_files[f].closing;
    if (last) kei_files[f].closing = false;
    KEI_FILES_UNLOCK();
    if (last) close(f);
}
static kei_arr *kei_x_fs_file_info(int64_t h) {
    struct stat st;
    int f = kei_file_use(h);
    if (f < 0) return kei_fs_info(EBADF, &st);
    int e = fstat(f, &st) == 0 ? 0 : errno;
    kei_file_done(f);
    return kei_fs_info(e, &st);
}
/* Up to n bytes from an offset; fewer only at the end. */
static kei_arr *kei_x_fs_file_read(int64_t h, int64_t at, int64_t n) {
    int f = kei_file_use(h);
    if (f < 0) { kei_fs_err = EBADF; return kei_str_lit("", 0); }
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    int64_t got = 0;
    int e = 0;
    while (got < n) {
        ssize_t k = at > INT64_MAX - n || (int64_t)(off_t)(at + n) != at + n ? 0 : pread(f, a->data + got, (size_t)(n - got), (off_t)(at + got));
        if (k < 0 && errno == EINTR) continue;
        if (k < 0) e = errno;
        if (k <= 0) break;
        got += k;
    }
    kei_file_done(f);
    kei_fs_err = e;
    if (got == n) return a;
    kei_arr *b = kei_str_lit((const char *)a->data, e ? 0 : got);
    kei_release(a, 0);
    return b;
}
static void kei_x_fs_close(int64_t h) {
    int f = kei_file_use(h);
    if (f < 0) return;
    KEI_FILES_LOCK();
    kei_files[f].open = false;
    kei_files[f].closing = true;
    KEI_FILES_UNLOCK();
    kei_file_done(f);
}
#endif
/* Writes what the system still holds of a file or a directory to the disk.
   Opening it again is enough: fsync is about the file, not the descriptor. On
   macOS only F_FULLFSYNC also empties the cache of the disk itself; file
   systems without it get fsync. */
static int64_t kei_x_fs_sync(kei_arr *path) {
#ifdef _WIN32
    char *p = kei_name(path);
    int f = _open(p, _O_WRONLY | _O_BINARY);
    int e = f < 0 ? errno : _commit(f) == 0 ? 0 : errno;
    if (f >= 0) _close(f);
    free(p);
#else
    int f = kei_open(path, O_RDONLY);
    if (f < 0) return errno;
#ifdef F_FULLFSYNC
    int r = fcntl(f, F_FULLFSYNC) == 0 ? 0 : fsync(f);
#else
    int r = fsync(f);
#endif
    int e = r == 0 ? 0 : errno;
    close(f);
#endif
    return e;
}
static kei_arr *kei_x_fs_list(kei_arr *path) {
    kei_arr *a = kei_list_dir(path);
    if (!a) { kei_fs_err = errno ? errno : EIO; return kei_arr_alloc(0, sizeof(kei_arr *), 0); }
    kei_fs_err = 0;
    return a;
}
/* Wall-clock milliseconds, kept within the dates std/time covers
   (0001-01-01 to 9999-12-31), as its extern contract promises. */
static int64_t kei_x_time_unix_ms(void) {
#ifdef KEI_SIM
    /* a simulation starts at 2025-01-01T00:00:00Z on its virtual clock */
    KEI_SIM_POINT();
    /* within the dates std/time covers, like the real clock below */
    return kei_sim_now > INT64_C(253402300799999) - INT64_C(1735689600000) ? INT64_C(253402300799999) : INT64_C(1735689600000) + kei_sim_now;
#endif
    struct timespec ts;
    int64_t ms;
    if (timespec_get(&ts, TIME_UTC) != TIME_UTC) ms = (int64_t)time(NULL) * 1000;
    else ms = (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    if (ms < -62135596800000LL) ms = -62135596800000LL;
    if (ms > 253402300799999LL) ms = 253402300799999LL;
    return ms;
}
static int64_t kei_x_time_mono_ms(void) {
#ifdef KEI_SIM
    KEI_SIM_POINT();
    return kei_sim_now;
#endif
#ifdef _WIN32
    return (int64_t)GetTickCount64();
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
#endif
}
static void kei_x_time_sleep_ms(int64_t ms) {
#ifdef KEI_FIBERS
    /* a light task sleeps without holding its thread (roadmap C3c) */
    if (kei_fiber_sleep(ms)) return;
#endif
    kei_out_settle();
#ifdef _WIN32
    Sleep((DWORD)ms);
#else
    struct timespec ts = { (time_t)(ms / 1000), (long)(ms % 1000) * 1000000L };
    while (nanosleep(&ts, &ts) != 0 && errno == EINTR) {}
#endif
}
/* n bytes from the operating system's CSPRNG; whether it gave them. */
static bool kei_random(unsigned char *p, int64_t n) {
#if defined(KEI_SIM)
    /* under simulation the bytes come from the run's seed */
    for (int64_t i = 0; i < n; i++) p[i] = (unsigned char)(kei_sim_next(&kei_sim_rand_rng) >> 56);
#elif defined(_WIN32)
    for (int64_t i = 0; i < n; i++) {
        unsigned int r;
        if (rand_s(&r) != 0) return false;
        p[i] = (unsigned char)r;
    }
#elif defined(__linux__)
    int64_t got = 0;
    while (got < n) {
        ssize_t k = getrandom(p + got, (size_t)(n - got), 0);
        if (k < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        got += k;
    }
#else
    if (n > 0) arc4random_buf(p, (size_t)n);
#endif
    return true;
}
/* std/rand: randomness never degrades silently; if the generator fails, the
   program stops. */
static kei_arr *kei_x_rand_bytes(int64_t n) {
    kei_arr *o = kei_arr_alloc(n, 1, 0);
    if (!kei_random(o->data, n)) { fputs("kei: the operating system's random number generator failed\n", stderr); exit(103); }
    return o;
}
/* std/crypto: empty if the generator fails, or n is not positive. */
static kei_arr *kei_x_crypto_random(int64_t n) {
    if (n <= 0) return kei_str_lit("", 0);
    kei_arr *o = kei_arr_alloc(n, 1, 0);
    if (kei_random(o->data, n)) return o;
    kei_release(o, 0);
    return kei_str_lit("", 0);
}
