/* ---- std/net: TCP sockets, a readiness poller (epoll / kqueue), clocks and
   worker processes. A handle is (generation << 32) | fd: a handle used after
   its socket was closed (even if the fd number was reused) is rejected. */
#if !defined(_WIN32) && !defined(KEI_SIM)
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <time.h>
#ifdef __linux__
#include <sys/epoll.h>
#else
#include <sys/event.h>
#endif
KEI_STATE(uint32_t *kei_net_gen, 0);
KEI_STATE(uint8_t *kei_net_cur, 0);
KEI_STATE(uint8_t *kei_net_want, 0);
KEI_STATE(uint8_t *kei_net_in_dirty, 0);
KEI_STATE(uint8_t *kei_net_isconn, 0);
/* calls in progress on each descriptor, and whether its handle was closed
   meanwhile (the descriptor is then closed when the last call ends) */
KEI_STATE(uint32_t *kei_net_busy, 0);
KEI_STATE(uint8_t *kei_net_closing, 0);
/* the receive timeout set on a descriptor read by sys_recv_wait (0: none,
   the descriptor is still non-blocking) */
KEI_STATE(int32_t *kei_net_rcvto, 0);
KEI_STATE(int64_t kei_net_nconn, 0);
KEI_STATE(int *kei_net_dirty, 0);
KEI_STATE(int kei_net_ndirty, 0);
KEI_STATE(int kei_net_capdirty, 0);
KEI_STATE(int kei_net_ngen, 0);
KEI_STATE(int kei_net_q, -1);
KEI_EACH(int64_t kei_my_net_status, kei_my_net_status, 0);
#define kei_net_status KEI_MY(kei_my_net_status)
/* With tasks (roadmap C3) several threads use sockets: the handle table and
   the poller's bookkeeping are guarded by one lock. */
#ifdef KEI_THREADS
KEI_STATE(pthread_mutex_t kei_net_mu, PTHREAD_MUTEX_INITIALIZER);
#define KEI_NET_LOCK() pthread_mutex_lock(&kei_net_mu)
#define KEI_NET_UNLOCK() pthread_mutex_unlock(&kei_net_mu)
#else
#define KEI_NET_LOCK() ((void)0)
#define KEI_NET_UNLOCK() ((void)0)
#endif
KEI_STATE(volatile sig_atomic_t kei_net_stop, 0);
static void kei_net_on_stop(int s) { (void)s; __atomic_store_n(&kei_net_stop, 1, __ATOMIC_SEQ_CST); }
static int64_t kei_net_handle_locked(int fd) {
    if (fd >= kei_net_ngen) {
        int n = kei_net_ngen ? kei_net_ngen : 1024;
        while (n <= fd) n *= 2;
        uint32_t *g = (uint32_t *)realloc(kei_net_gen, (size_t)n * sizeof(uint32_t));
        uint8_t *c = (uint8_t *)realloc(kei_net_cur, (size_t)n);
        uint8_t *w = (uint8_t *)realloc(kei_net_want, (size_t)n);
        uint8_t *d = (uint8_t *)realloc(kei_net_in_dirty, (size_t)n);
        uint8_t *k = (uint8_t *)realloc(kei_net_isconn, (size_t)n);
        uint32_t *b = (uint32_t *)realloc(kei_net_busy, (size_t)n * sizeof(uint32_t));
        uint8_t *z = (uint8_t *)realloc(kei_net_closing, (size_t)n);
        int32_t *t = (int32_t *)realloc(kei_net_rcvto, (size_t)n * sizeof(int32_t));
        if (!g || !c || !w || !d || !k || !b || !z || !t) kei_no_memory();
        memset(g + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(uint32_t));
        memset(c + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(w + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(d + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(k + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(b + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(uint32_t));
        memset(z + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(t + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(int32_t));
        kei_net_gen = g; kei_net_cur = c; kei_net_want = w; kei_net_in_dirty = d; kei_net_isconn = k;
        kei_net_busy = b; kei_net_closing = z; kei_net_rcvto = t;
        kei_net_ngen = n;
    }
    kei_net_gen[fd] = (kei_net_gen[fd] + 1) & 0x7fffffff;
    if (!kei_net_gen[fd]) kei_net_gen[fd] = 1;
    kei_net_cur[fd] = 0;
    kei_net_want[fd] = 0;
    kei_net_rcvto[fd] = 0;
    return ((int64_t)kei_net_gen[fd] << 32) | fd;
}
static int64_t kei_net_handle(int fd) {
    KEI_NET_LOCK();
    int64_t h = kei_net_handle_locked(fd);
    KEI_NET_UNLOCK();
    return h;
}
/* A handle for a connection: accepted (counted in sys_conns) or dialed. */
static int64_t kei_net_conn_handle_locked(int fd, bool accepted) {
    int64_t h = kei_net_handle_locked(fd);
    kei_net_isconn[fd] = accepted ? 2 : 1;
    if (accepted) kei_net_nconn++;
    return h;
}
static int64_t kei_x_sys_conns(void) {
    KEI_NET_LOCK();
    int64_t n = kei_net_nconn;
    KEI_NET_UNLOCK();
    return n;
}
static int kei_net_fd_locked(int64_t h) {
    if (h < 0) return -1;
    int fd = (int)(h & 0xffffffff);
    if (fd >= kei_net_ngen || (int64_t)kei_net_gen[fd] != (h >> 32)) return -1;
    return fd;
}
static int kei_net_fd(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    KEI_NET_UNLOCK();
    return fd;
}
/* The descriptor of h for one system call, or -1. While the call runs the
   descriptor stays open even if another thread closes h, so its number
   cannot be reused for a new connection under the call (roadmap C3); the
   lock is not held during the call. Pair with kei_net_release. */
static int kei_net_acquire(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd >= 0) kei_net_busy[fd]++;
    KEI_NET_UNLOCK();
    return fd;
}
/* Closes a descriptor of the runtime; light tasks forget it first. */
static void kei_net_close_fd(int fd) {
#ifdef KEI_FIBERS
    kei_fiber_fd_closed(fd);
#endif
    close(fd);
}
static void kei_net_release(int fd) {
    KEI_NET_LOCK();
    if (--kei_net_busy[fd] == 0 && kei_net_closing[fd]) {
        kei_net_closing[fd] = 0;
        kei_net_close_fd(fd);
    }
    KEI_NET_UNLOCK();
}
KEI_STATE(int kei_net_ready, 0);
static void kei_net_init(void) {
    if (__atomic_exchange_n(&kei_net_ready, 1, __ATOMIC_SEQ_CST)) return;
    signal(SIGPIPE, SIG_IGN);
}
static void kei_fmt_u32(char *out, int v) {
    char b[16]; int n = 0;
    unsigned u = v < 0 ? 0 : (unsigned)v;
    do { b[n++] = (char)('0' + u % 10); u /= 10; } while (u);
    for (int i = 0; i < n; i++) out[i] = b[n - 1 - i];
    out[n] = 0;
}
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) {
    kei_net_init();
    if (kei_has_nul(host)) return -EINVAL;
    char *h = kei_cstr(host), ps[16];
    kei_fmt_u32(ps, (int)port);
    struct addrinfo hints, *res = 0;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC; hints.ai_socktype = SOCK_STREAM; hints.ai_flags = AI_PASSIVE;
    int rc = getaddrinfo(h[0] ? h : NULL, ps, &hints, &res);
    free(h);
    if (rc != 0) return -EINVAL;
    int fd = -1, err = EADDRNOTAVAIL;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) { err = errno; continue; }
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
#ifdef SO_REUSEPORT
        if (reuseport) setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one);
#endif
        if (bind(fd, a->ai_addr, a->ai_addrlen) == 0 && listen(fd, (int)backlog) == 0) break;
        err = errno; close(fd); fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) return -(int64_t)err;
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    return kei_net_handle(fd);
}
/* A new connection, -1 if none is waiting, or another negative errno. */
static int64_t kei_net_accept_fd(int lfd) {
    for (;;) {
#ifdef __linux__
        int fd = accept4(lfd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
#else
        int fd = accept(lfd, NULL, NULL);
#endif
        if (fd < 0) {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == ECONNABORTED) return -1;
            return -(int64_t)errno;
        }
#ifndef __linux__
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
        fcntl(fd, F_SETFD, FD_CLOEXEC);
#endif
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
#ifdef SO_NOSIGPIPE
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
        KEI_NET_LOCK();
        int64_t h = kei_net_conn_handle_locked(fd, true);
        KEI_NET_UNLOCK();
        return h;
    }
}
static int64_t kei_x_sys_accept(int64_t l) {
    int lfd = kei_net_acquire(l);
    if (lfd < 0) return -EBADF;
    int64_t r = kei_net_accept_fd(lfd);
    kei_net_release(lfd);
    return r;
}
/* Up to max bytes; when the result is empty, sys_status says why:
   1 = nothing to read yet, 2 = end of stream, 3 = error. */
KEI_EACH(unsigned char kei_net_buf[65536], kei_net_buf, {0}); /* without KEI_MY: only for the function below */
/* not inlined: no wait comes while it has the address of the buffer */
static KEI_NOINLINE kei_arr *kei_net_recv_fd(int fd, int64_t max, int flags) {
    if (max > (int64_t)sizeof kei_net_buf) max = (int64_t)sizeof kei_net_buf;
    if (max < 1) max = 1;
    for (;;) {
        ssize_t n = recv(fd, kei_net_buf, (size_t)max, flags);
        if (n > 0) { kei_net_status = 0; return kei_str_lit((const char *)kei_net_buf, (int64_t)n); }
        if (n == 0) { kei_net_status = 2; return kei_str_lit("", 0); }
        if (errno == EINTR) continue;
        kei_net_status = (errno == EAGAIN || errno == EWOULDBLOCK) ? 1 : 3;
        return kei_str_lit("", 0);
    }
}
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) {
    int fd = kei_net_acquire(h);
    if (fd < 0) { kei_net_status = 3; return kei_str_lit("", 0); }
    kei_arr *r = kei_net_recv_fd(fd, max, MSG_DONTWAIT);
    kei_net_release(fd);
    return r;
}
/* Like sys_recv, but sleeps in recv for at most timeout_ms: the descriptor
   becomes blocking with that receive timeout (set again only when it
   changes). Every other call keeps non-blocking behaviour with
   MSG_DONTWAIT. A timeout reads as "nothing yet" (status 1). */
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) {
    int fd = kei_net_acquire(h);
    if (fd < 0) { kei_net_status = 3; return kei_str_lit("", 0); }
#ifdef KEI_FIBERS
    /* a light task: read if something is there, else park until the
       scheduler's poller sees data (roadmap C3c) */
    if (kei_cur_fiber) {
        int64_t until = kei_mono_ms() + timeout_ms;
        uint32_t gen = (uint32_t)(h >> 32);
        for (;;) {
            kei_arr *r;
            bool empty;
            uint32_t seen = kei_fiber_fd_edges(fd, gen, false, &empty);
            if (empty) {
                /* nothing has arrived since the last read: wait first */
                kei_net_status = 1;
                r = kei_str_lit("", 0);
            } else {
                r = kei_net_recv_fd(fd, max, MSG_DONTWAIT);
                if (kei_net_status != 1) {
                    if (kei_net_status == 0) kei_fiber_fd_filled(fd);
                    kei_net_release(fd);
                    if (kei_net_status == 0) {
                        /* the status is per thread: keep it across the yield */
                        kei_fiber_tick();
                        kei_net_status = 0;
                    }
                    return r;
                }
            }
            int64_t left = until - kei_mono_ms();
            int w = left <= 0 ? 0 : kei_fiber_wait_fd(fd, gen, false, seen, left);
            /* other tasks of this thread ran meanwhile: set the status again */
            if (w == 0) { kei_net_release(fd); kei_net_status = 1; return r; }
            if (w < 0) break;
        }
    }
#endif
    int32_t t = timeout_ms < 1 ? 1 : timeout_ms > 86400000 ? 86400000 : (int32_t)timeout_ms;
    /* the descriptor's mode is changed under the lock, and the cache only
       after both changes succeeded */
    KEI_NET_LOCK();
    bool ok = kei_net_rcvto[fd] == t;
    if (!ok) {
        struct timeval tv;
        tv.tv_sec = t / 1000;
        tv.tv_usec = (t % 1000) * 1000;
        ok = setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv) == 0;
        if (ok && kei_net_rcvto[fd] == 0) ok = fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) & ~O_NONBLOCK) == 0;
        kei_net_rcvto[fd] = ok ? t : 0;
    }
    KEI_NET_UNLOCK();
    kei_out_settle();
    kei_arr *r = ok ? kei_net_recv_fd(fd, max, 0) : kei_net_recv_fd(fd, max, MSG_DONTWAIT);
    kei_net_release(fd);
    return r;
}
static int64_t kei_x_sys_status(void) { return kei_net_status; }
/* Writes data[from..]; the number of bytes written, -1 if none could be
   written yet, -2 on error. */
static int64_t kei_net_send_fd(int fd, kei_arr *data, int64_t from) {
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL | MSG_DONTWAIT;
#else
    int flags = MSG_DONTWAIT;
#endif
    for (;;) {
        ssize_t n = send(fd, data->data + from, (size_t)(data->len - from), flags);
        if (n >= 0) return (int64_t)n;
        if (errno == EINTR) continue;
        return (errno == EAGAIN || errno == EWOULDBLOCK) ? -1 : -2;
    }
}
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) {
    if (from < 0 || from > data->len) return -2;
    int fd = kei_net_acquire(h);
    if (fd < 0) return -2;
    int64_t r = from == data->len ? 0 : kei_net_send_fd(fd, data, from);
    kei_net_release(fd);
#ifdef KEI_FIBERS
    if (r >= 0) kei_fiber_tick();
#endif
    return r;
}
static void kei_x_sys_close(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd >= 0) {
        kei_net_gen[fd] = (kei_net_gen[fd] + 1) & 0x7fffffff;
        kei_net_cur[fd] = 0;
        kei_net_want[fd] = 0;
        uint8_t conn = kei_net_isconn[fd];
        if (conn == 2) kei_net_nconn--;
        kei_net_isconn[fd] = 0;
        /* the handle stops naming the descriptor before it is closed, so the
           number is reused only for a new handle; a call in progress on it
           closes it when it ends. A connection is shut down at once: that
           wakes a task waiting on it and sends the FIN now (not done for a
           listener, which forked workers share). */
        if (kei_net_busy[fd]) {
            kei_net_closing[fd] = 1;
            if (conn) shutdown(fd, SHUT_RDWR);
        } else {
            kei_net_close_fd(fd);
        }
    }
    KEI_NET_UNLOCK();
}
static bool kei_net_queue(void) {
    if (kei_net_q >= 0) return true;
#ifdef __linux__
    kei_net_q = epoll_create1(EPOLL_CLOEXEC);
#else
    kei_net_q = kqueue();
#endif
    return kei_net_q >= 0;
}
/* Sets which readiness of h the poller reports (both false: none).
   Changes are coalesced and flushed in kei_x_sys_wait. */
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd < 0 || !kei_net_queue()) { KEI_NET_UNLOCK(); return false; }
    uint8_t want = (uint8_t)((rd ? 1 : 0) | (wr ? 2 : 0));
    kei_net_want[fd] = want;
    if (want != kei_net_cur[fd] && !kei_net_in_dirty[fd]) {
        if (kei_net_ndirty == kei_net_capdirty) {
            int n = kei_net_capdirty ? kei_net_capdirty * 2 : 256;
            int *p = (int *)realloc(kei_net_dirty, (size_t)n * sizeof(int));
            if (!p) kei_no_memory();
            kei_net_dirty = p; kei_net_capdirty = n;
        }
        kei_net_dirty[kei_net_ndirty++] = fd;
        kei_net_in_dirty[fd] = 1;
    }
    KEI_NET_UNLOCK();
    return true;
}
/* Ready handles, as handle * 4 + 1 (readable) + 2 (writable), waiting at most
   timeout_ms (-1: no limit). Empty after a timeout or a signal. */
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) {
    enum { N = 1024 };
    int64_t out[N];
    int k = 0;
    if (timeout_ms != 0) kei_out_settle();
    KEI_NET_LOCK();
    bool q = kei_net_queue();
    if (!q) KEI_NET_UNLOCK();
    if (q) {
        int t = timeout_ms < 0 ? -1 : timeout_ms > 86400000 ? 86400000 : (int)timeout_ms;
#ifdef __linux__
        for (int i = 0; i < kei_net_ndirty; i++) {
            int fd = kei_net_dirty[i];
            kei_net_in_dirty[fd] = 0;
            uint8_t cur = kei_net_cur[fd], want = kei_net_want[fd];
            if (cur == want) continue;
            int64_t h = ((int64_t)kei_net_gen[fd] << 32) | fd;
            struct epoll_event ev;
            memset(&ev, 0, sizeof ev);
            ev.events = ((want & 1) ? EPOLLIN | EPOLLRDHUP : 0) | ((want & 2) ? EPOLLOUT : 0);
            ev.data.u64 = (uint64_t)h;
            int op = !want ? EPOLL_CTL_DEL : (!cur ? EPOLL_CTL_ADD : EPOLL_CTL_MOD);
            if (epoll_ctl(kei_net_q, op, fd, &ev) == 0 || (op == EPOLL_CTL_DEL && errno == ENOENT)) {
                kei_net_cur[fd] = want;
            } else if (op == EPOLL_CTL_MOD && errno == ENOENT && epoll_ctl(kei_net_q, EPOLL_CTL_ADD, fd, &ev) == 0) {
                kei_net_cur[fd] = want;
            }
        }
        kei_net_ndirty = 0;
        KEI_NET_UNLOCK();
        struct epoll_event evs[N];
        int n = epoll_wait(kei_net_q, evs, N, t);
        for (int i = 0; i < n; i++) {
            int64_t bits = ((evs[i].events & (EPOLLIN | EPOLLRDHUP | EPOLLHUP | EPOLLERR)) ? 1 : 0) | ((evs[i].events & EPOLLOUT) ? 2 : 0);
            out[k++] = (int64_t)evs[i].data.u64 * 4 + bits;
        }
#else
        struct kevent chg[N];
        int nchg = 0;
        for (int i = 0; i < kei_net_ndirty; i++) {
            int fd = kei_net_dirty[i];
            kei_net_in_dirty[fd] = 0;
            uint8_t cur = kei_net_cur[fd], want = kei_net_want[fd];
            if (cur == want) continue;
            int64_t h = ((int64_t)kei_net_gen[fd] << 32) | fd;
            if (nchg + 2 > N) {
                kevent(kei_net_q, chg, nchg, NULL, 0, NULL);
                nchg = 0;
            }
            if ((want & 1) != (cur & 1)) {
                EV_SET(&chg[nchg++], fd, EVFILT_READ, (want & 1) ? (EV_ADD | EV_ENABLE) : EV_DELETE, 0, 0, (void *)(intptr_t)h);
            }
            if ((want & 2) != (cur & 2)) {
                EV_SET(&chg[nchg++], fd, EVFILT_WRITE, (want & 2) ? (EV_ADD | EV_ENABLE) : EV_DELETE, 0, 0, (void *)(intptr_t)h);
            }
            kei_net_cur[fd] = want;
        }
        kei_net_ndirty = 0;
        /* the changes are applied under the lock, so that a handle closed
           meanwhile is not registered again */
        if (nchg) kevent(kei_net_q, chg, nchg, NULL, 0, NULL);
        KEI_NET_UNLOCK();
        struct kevent evs[N];
        struct timespec ts = { t / 1000, (long)(t % 1000) * 1000000L };
        int n = kevent(kei_net_q, NULL, 0, evs, N, t < 0 ? NULL : &ts);
        for (int i = 0; i < n; i++) {
            if (evs[i].flags & EV_ERROR) continue;
            int64_t bits = evs[i].filter == EVFILT_WRITE ? 2 : 1;
            out[k++] = (int64_t)(intptr_t)evs[i].udata * 4 + bits;
        }
#endif
    }
    if (k == 0) return KEI_EMPTY_ARR(sizeof(int64_t));
    kei_arr *a = kei_arr_alloc(k, sizeof(int64_t), 0);
    memcpy(a->data, out, (size_t)k * sizeof(int64_t));
    return a;
}
/* Connects to host:port (resolved with getaddrinfo, which may block),
   trying each address in turn and waiting at most timeout_ms in total.
   The handle of a connected non-blocking socket, -ETIMEDOUT, or another
   negative errno. */
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) {
    kei_net_init();
    if (kei_has_nul(host)) return -EHOSTUNREACH;
    char *h = kei_cstr(host), ps[16];
    kei_fmt_u32(ps, (int)port);
    struct addrinfo hints, *res = 0;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC; hints.ai_socktype = SOCK_STREAM;
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    int rc = getaddrinfo(h, ps, &hints, &res);
    free(h);
    if (rc != 0) return -EHOSTUNREACH;
    int fd = -1, err = EHOSTUNREACH;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) { err = errno; continue; }
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
        fcntl(fd, F_SETFD, FD_CLOEXEC);
        int r;
        do { r = connect(fd, a->ai_addr, a->ai_addrlen); } while (r < 0 && errno == EINTR);
        if (r < 0 && errno == EINPROGRESS) {
            struct timespec now;
            clock_gettime(CLOCK_MONOTONIC, &now);
            int64_t left = timeout_ms - ((int64_t)(now.tv_sec - t0.tv_sec) * 1000 + (now.tv_nsec - t0.tv_nsec) / 1000000);
            struct pollfd p;
            p.fd = fd; p.events = POLLOUT; p.revents = 0;
            int pr = -2;
#ifdef KEI_FIBERS
            uint32_t seen = 0;
            bool empty;
            /* woken by an edge that was not this connection's: wait on */
            for (;;) {
                pr = kei_fiber_wait_fd(fd, 0, true, seen, left < 0 ? 0 : left);
                if (pr != 1) break;
                seen = kei_fiber_fd_edges(fd, 0, true, &empty);
                if (poll(&p, 1, 0) > 0) break;
                clock_gettime(CLOCK_MONOTONIC, &now);
                left = timeout_ms - ((int64_t)(now.tv_sec - t0.tv_sec) * 1000 + (now.tv_nsec - t0.tv_nsec) / 1000000);
                if (left <= 0) { pr = 0; break; }
            }
            if (pr == -1) pr = -2;
#endif
            if (pr == -2) {
                kei_out_settle();
                do { pr = poll(&p, 1, left < 0 ? 0 : left > 2147483647 ? 2147483647 : (int)left); } while (pr < 0 && errno == EINTR);
            }
            if (pr == 0) { kei_net_close_fd(fd); fd = -1; err = ETIMEDOUT; break; }
            int e = 0;
            socklen_t l = sizeof e;
            if (pr < 0 || getsockopt(fd, SOL_SOCKET, SO_ERROR, &e, &l) < 0) e = errno;
            if (e == 0) break;
            errno = e;
        } else if (r == 0) {
            break;
        }
        err = errno; kei_net_close_fd(fd); fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) return -(int64_t)err;
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
#ifdef SO_NOSIGPIPE
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
    KEI_NET_LOCK();
    int64_t ch = kei_net_conn_handle_locked(fd, false);
    KEI_NET_UNLOCK();
    return ch;
}
/* Waits (outside the shared poller) until h is readable or writable:
   1 ready, 0 timed out, -1 error. */
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) {
    int fd = kei_net_acquire(h);
    if (fd < 0) return -1;
#ifdef KEI_FIBERS
    if (kei_cur_fiber) {
        /* the poller reports edges: look at the descriptor's state first,
           and park only when it is not ready */
        int64_t until = timeout_ms < 0 ? -1 : kei_mono_ms() + (timeout_ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : timeout_ms);
        for (;;) {
            bool empty;
            uint32_t seen = kei_fiber_fd_edges(fd, (uint32_t)(h >> 32), wr, &empty);
            struct pollfd p0;
            p0.fd = fd; p0.events = wr ? POLLOUT : POLLIN; p0.revents = 0;
            if (poll(&p0, 1, 0) > 0) { kei_net_release(fd); kei_fiber_tick(); return (p0.revents & POLLNVAL) ? -1 : 1; }
            int64_t left = until < 0 ? -1 : until - kei_mono_ms();
            int w = left == 0 || (until >= 0 && left < 0) ? 0 : kei_fiber_wait_fd(fd, (uint32_t)(h >> 32), wr, seen, left);
            if (w == 0) { kei_net_release(fd); return 0; }
            if (w < 0) break;
            /* woken: look at the descriptor again (the edge may be stale) */
        }
    }
#endif
    struct pollfd p;
    p.fd = fd; p.events = wr ? POLLOUT : POLLIN; p.revents = 0;
    int t = timeout_ms < 0 ? -1 : timeout_ms > 2147483647 ? 2147483647 : (int)timeout_ms;
    int64_t res;
    if (t != 0) kei_out_settle();
    for (;;) {
        int r = poll(&p, 1, t);
        if (r < 0 && errno == EINTR) continue;
        res = r < 0 ? -1 : r == 0 ? 0 : (p.revents & POLLNVAL) ? -1 : 1;
        break;
    }
    kei_net_release(fd);
    return res;
}
static kei_arr *kei_x_sys_strerror(int64_t code) {
    const char *m = strerror((int)(code < 0 ? -code : code));
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_net_peer_fd(int fd) {
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    char b[INET6_ADDRSTRLEN] = "";
    if (fd >= 0 && getpeername(fd, (struct sockaddr *)&ss, &sl) == 0) {
        if (ss.ss_family == AF_INET) inet_ntop(AF_INET, &((struct sockaddr_in *)&ss)->sin_addr, b, sizeof b);
        else if (ss.ss_family == AF_INET6) inet_ntop(AF_INET6, &((struct sockaddr_in6 *)&ss)->sin6_addr, b, sizeof b);
    }
    return kei_str_lit(b, (int64_t)strlen(b));
}
static kei_arr *kei_x_sys_peer(int64_t h) {
    int fd = kei_net_acquire(h);
    kei_arr *r = kei_net_peer_fd(fd);
    if (fd >= 0) kei_net_release(fd);
    return r;
}
static bool kei_x_sys_stopping(void) { return __atomic_load_n(&kei_net_stop, __ATOMIC_SEQ_CST) != 0; }
static void kei_net_on_child(int s) { (void)s; }
/* Runs n worker processes. Each returns from here with its index; the parent
   restarts workers that die, and on SIGTERM / SIGINT forwards the signal,
   waits for the workers to finish and exits. With n <= 1 there is no fork.
   The parent takes these signals only while it sleeps in sigsuspend, so one
   that arrives while it starts a worker is not lost. */
static int64_t kei_x_sys_workers(int64_t n) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = kei_net_on_stop; /* no SA_RESTART: blocking waits return */
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGINT, &sa, NULL);
    kei_net_init();
    if (n <= 1) return 0;
    if (n > 1024) n = 1024;
#ifdef KEI_FIBERS
    /* the schedulers' threads would not exist in the forked workers */
    if (__atomic_load_n(&kei_nscheds, __ATOMIC_ACQUIRE) > 0) {
        fputs("kei: net.workers must be called before any task that takes a capability starts\n", stderr);
        exit(104);
    }
    kei_sched_share = n;
#endif
    pid_t *kids = (pid_t *)calloc((size_t)n, sizeof(pid_t));
    sigset_t held, before;
    sigemptyset(&held);
    sigaddset(&held, SIGTERM);
    sigaddset(&held, SIGINT);
    sigaddset(&held, SIGCHLD);
    sigprocmask(SIG_BLOCK, &held, &before);
    sigset_t open = before; /* the signals held back while the parent sleeps */
    sigdelset(&open, SIGTERM);
    sigdelset(&open, SIGINT);
    sigdelset(&open, SIGCHLD);
    struct sigaction child_before;
    sa.sa_handler = kei_net_on_child; /* so that a worker's end wakes the parent */
    sigaction(SIGCHLD, &sa, &child_before);
    fflush(stdout); fflush(stderr);
    int64_t live = 0;
    for (int64_t i = 0; i < n; i++) {
        pid_t p = fork();
        if (p == 0) {
            free(kids);
            sigaction(SIGCHLD, &child_before, NULL);
            sigprocmask(SIG_SETMASK, &before, NULL);
            return i;
        }
        kids[i] = p;
        if (p > 0) live++;
    }
    bool told = false;
    while (live > 0) {
        if (kei_net_stop && !told) {
            told = true;
            for (int64_t i = 0; i < n; i++) if (kids[i] > 0) kill(kids[i], SIGTERM);
        }
        int st;
        pid_t p = waitpid(-1, &st, WNOHANG);
        if (p == 0) { sigsuspend(&open); continue; }
        if (p < 0) {
            if (errno == EINTR) continue;
            break;
        }
        for (int64_t i = 0; i < n; i++) {
            if (kids[i] != p) continue;
            kids[i] = 0;
            live--;
            if (!kei_net_stop) {
                fputs("kei: worker ", stderr);
                kei_write_i64(stderr, i);
                fputs(" exited (status ", stderr);
                kei_write_i64(stderr, (int64_t)st);
                fputs("); restarting\n", stderr);
                struct timespec d = { 0, 100000000L };
                nanosleep(&d, NULL);
                fflush(stdout); fflush(stderr);
                pid_t q = fork();
                if (q == 0) {
                    free(kids);
                    sigaction(SIGCHLD, &child_before, NULL);
                    sigprocmask(SIG_SETMASK, &before, NULL);
                    return i;
                }
                if (q > 0) { kids[i] = q; live++; }
            }
        }
    }
    exit(0);
}
#elif defined(KEI_SIM)
/* ---- std/net under `kei test --simulate` (roadmap C4): an in-memory
   network in the one process. A listener is known by its port (the host is
   not looked at); a connection is a pair of sockets, each with a receive
   buffer of KEI_SN_BUF bytes. Reads and writes move a random part of what
   they could (seeded, like the scheduler), so a program meets short reads
   and short writes; a closed side reads as the end of the stream on the
   other. Every call is a point where the scheduler may switch tasks, and a
   wait parks the task until a socket changes or its virtual deadline
   passes. A handle is (1 << 32) | index; indices are not reused. */
#include <time.h>
#define KEI_SN_BUF 65536
typedef struct {
    uint8_t kind;      /* 0 closed, 1 listener, 2 connection */
    uint8_t eof;       /* the other side has closed */
    uint8_t accepted;  /* counted in sys_conns */
    uint8_t want;      /* readiness sys_wait reports: 1 read, 2 write */
    int64_t port;
    int64_t peer;      /* the other side's index, -1 once it closed */
    int64_t *acc;      /* a listener's connections not yet accepted */
    int64_t nacc, capacc;
    unsigned char *buf;
    int64_t len;
} kei_sn_sock;
KEI_STATE(kei_sn_sock *kei_sn, 0);
KEI_STATE(int64_t kei_sn_n, 0);
KEI_STATE(int64_t kei_sn_cap, 0);
KEI_STATE(int64_t kei_sn_conns, 0);
KEI_STATE(pthread_mutex_t kei_sn_mu, PTHREAD_MUTEX_INITIALIZER);
KEI_STATE(kei_cond kei_sn_cv, KEI_COND_INIT);
KEI_EACH(int64_t kei_my_net_status, kei_my_net_status, 0);
#define kei_net_status KEI_MY(kei_my_net_status)
static int64_t kei_sn_new(uint8_t kind) {
    if (kei_sn_n == kei_sn_cap) {
        int64_t n = kei_sn_cap ? kei_sn_cap * 2 : 64;
        kei_sn_sock *p = (kei_sn_sock *)realloc(kei_sn, (size_t)n * sizeof *p);
        if (!p) kei_no_memory();
        kei_sn = p; kei_sn_cap = n;
    }
    kei_sn_sock *s = &kei_sn[kei_sn_n];
    memset(s, 0, sizeof *s);
    s->kind = kind;
    s->peer = -1;
    return kei_sn_n++;
}
static int64_t kei_sn_handle(int64_t i) { return ((int64_t)1 << 32) | i; }
static kei_sn_sock *kei_sn_at(int64_t h) {
    if (h < 0 || (h >> 32) != 1) return 0;
    int64_t i = h & 0xffffffff;
    if (i >= kei_sn_n || kei_sn[i].kind == 0) return 0;
    return &kei_sn[i];
}
static kei_sn_sock *kei_sn_peer(kei_sn_sock *s) { return s->peer < 0 ? 0 : &kei_sn[s->peer]; }
/* a random amount from 1 to n (half the time all of it) */
static int64_t kei_sn_part(int64_t n) {
    if (n <= 1 || (kei_sim_next(&kei_sim_sched_rng) & 1)) return n;
    return 1 + (int64_t)(kei_sim_next(&kei_sim_sched_rng) % (uint64_t)n);
}
static void kei_sn_changed(void) { kei_cond_broadcast(&kei_sn_cv); }
/* Waits for a change on the network until at_ms (-1: no limit): false
   once the deadline has passed. */
static bool kei_sn_wait(int64_t at_ms) {
    if (at_ms < 0) { kei_cond_wait(&kei_sn_cv, &kei_sn_mu); return true; }
    if (at_ms <= kei_sim_now) return false;
    struct timespec unused = { 0, 0 };
    return kei_cond_timedwait(&kei_sn_cv, &kei_sn_mu, &unused, at_ms) != ETIMEDOUT;
}
static int64_t kei_sn_deadline(int64_t timeout_ms) {
    if (timeout_ms < 0) return -1;
    return kei_sim_now + (timeout_ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : timeout_ms);
}
/* readiness of a socket: 1 readable, 2 writable */
static int kei_sn_ready(kei_sn_sock *s) {
    if (s->kind == 1) return s->nacc > 0 ? 1 : 0;
    kei_sn_sock *p = kei_sn_peer(s);
    return ((s->len > 0 || s->eof) ? 1 : 0) | ((!p || p->len < KEI_SN_BUF) ? 2 : 0);
}
static int64_t kei_x_sys_conns(void) { return kei_sn_conns; }
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) {
    (void)host; (void)backlog; (void)reuseport;
    KEI_SIM_POINT();
    if (port < 0 || port > 65535) return -EINVAL;
    if (port == 0) {
        /* any free port, as the system would choose one */
        for (port = 49152; port <= 65535; port++) {
            bool used = false;
            for (int64_t i = 0; i < kei_sn_n; i++)
                if (kei_sn[i].kind == 1 && kei_sn[i].port == port) used = true;
            if (!used) break;
        }
        if (port > 65535) return -EADDRINUSE;
    }
    for (int64_t i = 0; i < kei_sn_n; i++)
        if (kei_sn[i].kind == 1 && kei_sn[i].port == port) return -EADDRINUSE;
    int64_t i = kei_sn_new(1);
    kei_sn[i].port = port;
    return kei_sn_handle(i);
}
static int64_t kei_x_sys_accept(int64_t l) {
    KEI_SIM_POINT();
    kei_sn_sock *s = kei_sn_at(l);
    if (!s) return -EBADF;
    if (s->kind != 1) return -EINVAL;
    if (s->nacc == 0) { KEI_SIM_POLLED(); return -1; }
    int64_t i = s->acc[0];
    memmove(s->acc, s->acc + 1, (size_t)(s->nacc - 1) * sizeof(int64_t));
    s->nacc--;
    kei_sn[i].accepted = 1;
    kei_sn_conns++;
    return kei_sn_handle(i);
}
static kei_arr *kei_sn_recv(kei_sn_sock *s, int64_t max) {
    if (!s || s->kind != 2) { kei_net_status = 3; return kei_str_lit("", 0); }
    if (s->len == 0) { kei_net_status = s->eof ? 2 : 1; return kei_str_lit("", 0); }
    if (max < 1) max = 1;
    int64_t k = kei_sn_part(s->len < max ? s->len : max);
    kei_arr *r = kei_str_lit((const char *)s->buf, k);
    memmove(s->buf, s->buf + k, (size_t)(s->len - k));
    s->len -= k;
    kei_net_status = 0;
    kei_sn_changed();
    return r;
}
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) {
    KEI_SIM_POINT();
    kei_arr *r = kei_sn_recv(kei_sn_at(h), max);
    if (kei_net_status == 1) KEI_SIM_POLLED();
    return r;
}
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms < 0 ? 0 : timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    for (;;) {
        kei_arr *r = kei_sn_recv(kei_sn_at(h), max);
        if (kei_net_status != 1) { pthread_mutex_unlock(&kei_sn_mu); return r; }
        if (at <= kei_sim_now || !kei_sn_wait(at)) {
            /* timed out: other tasks may have set the status meanwhile */
            pthread_mutex_unlock(&kei_sn_mu);
            kei_net_status = 1;
            KEI_SIM_POLLED();
            return r;
        }
        kei_release(r, 0);
    }
}
static int64_t kei_x_sys_status(void) { return kei_net_status; }
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) {
    KEI_SIM_POINT();
    if (from < 0 || from > data->len) return -2;
    kei_sn_sock *s = kei_sn_at(h);
    if (!s || s->kind != 2) return -2;
    if (from == data->len) return 0;
    kei_sn_sock *p = kei_sn_peer(s);
    if (!p) return -2;
    int64_t room = KEI_SN_BUF - p->len;
    if (room <= 0) return -1;
    int64_t want = data->len - from;
    int64_t k = kei_sn_part(want < room ? want : room);
    if (!p->buf) {
        p->buf = (unsigned char *)malloc(KEI_SN_BUF);
        if (!p->buf) kei_no_memory();
    }
    memcpy(p->buf + p->len, data->data + from, (size_t)k);
    p->len += k;
    kei_sn_changed();
    return k;
}
static void kei_sn_close(int64_t i) {
    kei_sn_sock *s = &kei_sn[i];
    if (s->kind == 2) {
        if (s->accepted) kei_sn_conns--;
        kei_sn_sock *p = kei_sn_peer(s);
        if (p) { p->eof = 1; p->peer = -1; }
    } else if (s->kind == 1) {
        /* connections nobody accepted: the clients see them close */
        for (int64_t j = 0; j < s->nacc; j++) kei_sn_close(s->acc[j]);
        free(s->acc);
    }
    free(s->buf);
    memset(s, 0, sizeof *s);
    s->peer = -1;
}
static void kei_x_sys_close(int64_t h) {
    KEI_SIM_POINT();
    kei_sn_sock *s = kei_sn_at(h);
    if (!s) return;
    kei_sn_close(h & 0xffffffff);
    kei_sn_changed();
}
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) {
    kei_sn_sock *s = kei_sn_at(h);
    if (!s) return false;
    s->want = (uint8_t)((rd ? 1 : 0) | (wr ? 2 : 0));
    return true;
}
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    for (;;) {
        int64_t k = 0;
        for (int64_t i = 0; i < kei_sn_n; i++)
            if (kei_sn[i].kind && (kei_sn_ready(&kei_sn[i]) & kei_sn[i].want)) k++;
        if (k > 0) {
            kei_arr *a = kei_arr_alloc(k, sizeof(int64_t), 0);
            int64_t *o = (int64_t *)a->data;
            for (int64_t i = 0; i < kei_sn_n; i++) {
                int b = kei_sn[i].kind ? kei_sn_ready(&kei_sn[i]) & kei_sn[i].want : 0;
                if (b) *o++ = kei_sn_handle(i) * 4 + b;
            }
            pthread_mutex_unlock(&kei_sn_mu);
            return a;
        }
        if (timeout_ms == 0 || !kei_sn_wait(at)) break;
    }
    pthread_mutex_unlock(&kei_sn_mu);
    if (timeout_ms == 0) KEI_SIM_POLLED();
    return KEI_EMPTY_ARR(sizeof(int64_t));
}
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) {
    (void)host; (void)timeout_ms;
    KEI_SIM_POINT();
    int64_t l = -1;
    for (int64_t i = 0; i < kei_sn_n; i++)
        if (kei_sn[i].kind == 1 && kei_sn[i].port == port) l = i;
    if (l < 0 || kei_sn[l].nacc >= 4096) return -ECONNREFUSED;
    int64_t a = kei_sn_new(2), b = kei_sn_new(2);
    kei_sn[a].peer = b; kei_sn[b].peer = a;
    kei_sn[a].port = kei_sn[b].port = port;
    kei_sn_sock *s = &kei_sn[l];
    if (s->nacc == s->capacc) {
        int64_t n = s->capacc ? s->capacc * 2 : 16;
        int64_t *p = (int64_t *)realloc(s->acc, (size_t)n * sizeof(int64_t));
        if (!p) kei_no_memory();
        s->acc = p; s->capacc = n;
    }
    s->acc[s->nacc++] = b;
    kei_sn_changed();
    return kei_sn_handle(a);
}
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    int64_t r;
    for (;;) {
        kei_sn_sock *s = kei_sn_at(h);
        if (!s) { r = -1; break; }
        if (kei_sn_ready(s) & (wr ? 2 : 1)) { r = 1; break; }
        if (timeout_ms == 0 || !kei_sn_wait(at)) { r = 0; break; }
    }
    pthread_mutex_unlock(&kei_sn_mu);
    if (r == 0 && timeout_ms == 0) KEI_SIM_POLLED();
    return r;
}
static kei_arr *kei_x_sys_strerror(int64_t code) {
    const char *m = strerror((int)(code < 0 ? -code : code));
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_x_sys_peer(int64_t h) {
    return kei_sn_at(h) && kei_sn_at(h)->kind == 2 ? kei_str_lit("127.0.0.1", 9) : kei_str_lit("", 0);
}
static bool kei_x_sys_stopping(void) { return false; }
/* one process: a simulation does not fork */
static int64_t kei_x_sys_workers(int64_t n) { (void)n; return 0; }
#else
/* Windows: networking is not supported yet; every call fails. */
#include <time.h>
KEI_STATE(int64_t kei_net_status, 3);
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) { (void)host; (void)port; (void)backlog; (void)reuseport; return -ENOSYS; }
static int64_t kei_x_sys_accept(int64_t l) { (void)l; return -ENOSYS; }
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) { (void)h; (void)max; return kei_str_lit("", 0); }
static int64_t kei_x_sys_status(void) { return kei_net_status; }
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) { (void)h; (void)data; (void)from; return -2; }
static void kei_x_sys_close(int64_t h) { (void)h; }
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) { (void)h; (void)rd; (void)wr; return false; }
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) { (void)timeout_ms; return kei_arr_alloc(0, sizeof(int64_t), 0); }
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) { (void)host; (void)port; (void)timeout_ms; return -ENOSYS; }
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) { (void)h; (void)wr; (void)timeout_ms; return -1; }
static int64_t kei_x_sys_conns(void) { return 0; }
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) { (void)h; (void)max; (void)timeout_ms; return kei_str_lit("", 0); }
static kei_arr *kei_x_sys_strerror(int64_t code) { (void)code; return kei_str_lit("networking is not supported on this platform", 44); }
static kei_arr *kei_x_sys_peer(int64_t h) { (void)h; return kei_str_lit("", 0); }
static bool kei_x_sys_stopping(void) { return false; }
static int64_t kei_x_sys_workers(int64_t n) { (void)n; return 0; }
#endif
