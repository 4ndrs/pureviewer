#import <AppKit/AppKit.h>

// winit forwards the position and button, but AppKit also needs the
// original event. All access, including the deferred start, is on main.
static NSEvent *press;
static uint64_t generation;

@interface PureViewerDrag : NSObject <NSDraggingSource>
@end

@implementation PureViewerDrag
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
        sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return context == NSDraggingContextOutsideApplication
        ? NSDragOperationCopy : NSDragOperationNone;
}
@end

void pureviewer_install_drag(void) {
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp
        handler:^NSEvent *(NSEvent *event) {
            ++generation;
            press = event.type == NSEventTypeLeftMouseDown ? event : nil;
            return event;
        }];
    [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidResignKeyNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
            if (press.window == note.object) press = nil;
        }];
}

uint64_t pureviewer_drag_press(double x, double y, double left, double top) {
    NSWindow *window = press.window;
    NSView *view = window.contentView;
    if (!view) return 0;
    // Match winit's flipped content coordinates and outer screen origin.
    // Finder-created viewports don't have an eframe::Frame.
    NSPoint pos = [view convertPoint:press.locationInWindow fromView:nil];
    CGFloat height = CGDisplayBounds(CGMainDisplayID()).size.height;
    if (fabs(pos.x - x) > 1 || fabs(pos.y - y) > 1 ||
        fabs(NSMinX(window.frame) - left) > 1 ||
        fabs(height - NSMaxY(window.frame) - top) > 1) return 0;
    return generation;
}

bool pureviewer_start_drag(uint64_t token, const char *path) {
    if (!press || token != generation) return false;
    NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    if (!url) return false;
    // Let eframe finish drawing and release any Finder viewer lock before
    // starting a native session. Reject a release or replacement in between.
    dispatch_async(dispatch_get_main_queue(), ^{
        NSEvent *event = press;
        if (!event || token != generation) return;
        press = nil;
        NSView *view = event.window.contentView;
        if (!view || !(NSEvent.pressedMouseButtons & 1)) return;
        NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:url];
        NSPoint point = [view convertPoint:event.locationInWindow fromView:nil];
        [item setDraggingFrame:NSMakeRect(point.x - 16, point.y - 16, 32, 32)
                      contents:[NSImage imageNamed:NSImageNameApplicationIcon]];
        static PureViewerDrag *source;
        if (!source) source = [PureViewerDrag new];
        [view beginDraggingSessionWithItems:@[item] event:event source:source];
    });
    return true;
}
