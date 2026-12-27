#include <CoreServices/CoreServices.h>
#include <dispatch/dispatch.h>

// Use a shared serial queue. Each stream can keep its own lifetime without
// a dedicated run loop or restarting other streams to change their paths.
static dispatch_queue_t queue;

static void create_queue(void *unused) {
    (void)unused;
    queue = dispatch_queue_create("pureviewer.folder-events", DISPATCH_QUEUE_SERIAL);
}

extern const void *pv_events_retain(const void *);
extern void pv_events_release(const void *);
extern void pv_event(void *, const char *, int);

void pv_receive(ConstFSEventStreamRef stream, void *context, size_t count,
                void *paths, const FSEventStreamEventFlags flags[],
                const FSEventStreamEventId ids[]) {
    (void)stream;
    (void)ids;
    for (size_t i = 0; i < count; ++i) {
        const char *path = ((const char **)paths)[i];
        FSEventStreamEventFlags f = flags[i];
        if (f & kFSEventStreamEventFlagHistoryDone) continue;
        if (f & (kFSEventStreamEventFlagEventIdsWrapped |
                 kFSEventStreamEventFlagKernelDropped |
                 kFSEventStreamEventFlagUserDropped)) pv_event(context, path, 0);
        else if (f & kFSEventStreamEventFlagMustScanSubDirs) pv_event(context, path, 8);
        if (f & (kFSEventStreamEventFlagMount |
                 kFSEventStreamEventFlagUnmount)) pv_event(context, path, 1);
        if (f & kFSEventStreamEventFlagRootChanged) pv_event(context, path, 7);
        if (f & kFSEventStreamEventFlagItemCreated) pv_event(context, path, 2);
        if (f & kFSEventStreamEventFlagItemRemoved) pv_event(context, path, 3);
        if (f & kFSEventStreamEventFlagItemRenamed) pv_event(context, path, 4);
        if (f & (kFSEventStreamEventFlagItemInodeMetaMod |
                 kFSEventStreamEventFlagItemFinderInfoMod |
                 kFSEventStreamEventFlagItemChangeOwner |
                 kFSEventStreamEventFlagItemXattrMod)) pv_event(context, path, 5);
        if (f & kFSEventStreamEventFlagItemModified)
            pv_event(context, path, (f & kFSEventStreamEventFlagItemIsDir) ? 9 : 6);
    }
}

FSEventStreamRef pv_watch(const char *const paths[], size_t count, void *context) {
    static dispatch_once_t once;
    dispatch_once_f(&once, NULL, create_queue);
    if (!queue) return NULL;
    CFMutableArrayRef roots = CFArrayCreateMutable(NULL, count, &kCFTypeArrayCallBacks);
    if (!roots) return NULL;
    for (size_t i = 0; i < count; ++i) {
        CFStringRef root = CFStringCreateWithFileSystemRepresentation(NULL, paths[i]);
        if (!root) {
            CFRelease(roots);
            return NULL;
        }
        CFArrayAppendValue(roots, root);
        CFRelease(root);
    }
    FSEventStreamContext info = {0, context, pv_events_retain, pv_events_release, NULL};
    FSEventStreamRef stream = FSEventStreamCreate(
        NULL, pv_receive, &info, roots, kFSEventStreamEventIdSinceNow, 0,
        kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer |
        kFSEventStreamCreateFlagWatchRoot);
    CFRelease(roots);
    if (!stream) return NULL;
    FSEventStreamSetDispatchQueue(stream, queue);
    if (!FSEventStreamStart(stream)) {
        FSEventStreamInvalidate(stream);
        FSEventStreamRelease(stream);
        return NULL;
    }
    return stream;
}

void pv_unwatch(FSEventStreamRef stream) {
    FSEventStreamStop(stream);
    FSEventStreamInvalidate(stream);
    FSEventStreamRelease(stream);
}
