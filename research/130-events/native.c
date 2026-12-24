// Raw native callbacks for the synthetic test directory, one event per line.
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <stdint.h>
#include <stdlib.h>

static void emit(const char *path, uint32_t flags, unsigned long long id) {
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    const char *base = strrchr(path, '/');
    printf("%lld native %s %08x %llu\n",
           (long long)now.tv_sec * 1000000 + now.tv_nsec / 1000,
           base ? base + 1 : path, flags, id);
}

#ifdef __APPLE__
#include <CoreServices/CoreServices.h>

static void callback(ConstFSEventStreamRef ref, void *ctx, size_t count,
                     void *paths, const FSEventStreamEventFlags *flags,
                     const FSEventStreamEventId *ids) {
    for (size_t i = 0; i < count; ++i)
        emit(((char **)paths)[i], flags[i], ids[i]);
}
#else
#include <sys/inotify.h>
#include <unistd.h>
#endif

int main(int argc, char **argv) {
    if (argc != 2) return 1;
    setbuf(stdout, NULL);
#ifdef __APPLE__
    CFStringRef path = CFStringCreateWithCString(NULL, argv[1], kCFStringEncodingUTF8);
    CFArrayRef paths = CFArrayCreate(NULL, (const void **)&path, 1, &kCFTypeArrayCallBacks);
    FSEventStreamRef s = FSEventStreamCreate(NULL, callback, NULL, paths,
        kFSEventStreamEventIdSinceNow, 0,
        kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer);
    if (!s) return 2;
    FSEventStreamSetDispatchQueue(s, dispatch_get_main_queue());
    if (!FSEventStreamStart(s)) return 3;
    emit("ready", 0, 0);
    dispatch_main();
#else
    int fd = inotify_init1(IN_CLOEXEC);
    if (fd < 0 || inotify_add_watch(fd, argv[1], IN_CREATE | IN_DELETE |
        IN_MODIFY | IN_CLOSE_WRITE | IN_MOVED_FROM | IN_MOVED_TO | IN_ATTRIB |
        IN_MOVE_SELF | IN_DELETE_SELF) < 0) return 2;
    emit("ready", 0, 0);
    for (;;) {
        _Alignas(struct inotify_event) char buf[16384];
        ssize_t n = read(fd, buf, sizeof(buf));
        if (n <= 0) return 3;
        for (ssize_t i = 0; i < n;) {
            struct inotify_event *e = (void *)(buf + i);
            emit(e->len ? e->name : "-", e->mask, e->cookie);
            i += sizeof(*e) + e->len;
        }
    }
#endif
}
