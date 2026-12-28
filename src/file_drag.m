#import <AppKit/AppKit.h>

// winit forwards the position and button, but AppKit also needs the
// original event. All access, including the deferred start, is on main.
static NSEvent *press;
static uint64_t generation;
static uint64_t activeDrag;

bool pureviewer_drag_active(uint64_t token) {
    return activeDrag == token;
}

@interface PureViewerDrag : NSObject <NSDraggingSource>
@property NSHashTable<NSWindow *> *suspended;
@end

@implementation PureViewerDrag
// winit 0.30 accepts its own filename drops without checking the source
// mask. Suspend just its windows, including Finder-created viewers.
- (void)suspendDropsFrom:(NSWindow *)origin {
    self.suspended = [NSHashTable weakObjectsHashTable];
    for (NSWindow *window in NSApp.windows) {
        if ([window isMemberOfClass:origin.class]) {
            [self.suspended addObject:window];
            [window unregisterDraggedTypes];
        }
    }
}

- (void)restoreDrops {
    // Match the sole registration in winit's macOS window_delegate.rs.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    for (NSWindow *window in self.suspended) {
        [window registerForDraggedTypes:@[NSFilenamesPboardType]];
    }
#pragma clang diagnostic pop
    self.suspended = nil;
}

- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point
              operation:(NSDragOperation)operation {
    activeDrag = 0;
    [self restoreDrops];
}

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

void pureviewer_move_window(uint64_t token) {
    // Defer until the Finder viewer and egui plugin locks have been released.
    dispatch_async(dispatch_get_main_queue(), ^{
        NSEvent *event = press;
        if (!event || token != generation || activeDrag ||
            !event.window.isKeyWindow || !(NSEvent.pressedMouseButtons & 1)) return;
        press = nil;
        [event.window performWindowDragWithEvent:event];
    });
}

// Matches NativeTile in file_drag.rs. Offsets and edge are in view
// points, and the crop uses normalized, top-left gallery coordinates.
typedef struct {
    float x, y, edge;
    float u, v, du, dv;
} NativeTile;

// Own the pixels before returning to Rust. As on Wayland, allow up to
// 768 points at two pixels per point, including on Retina displays.
static NSImage *dragImage(const uint8_t *rgba, size_t width, size_t height, NativeTile tile) {
    if (!rgba || !width || !height ||
        !(tile.edge > 0 && tile.edge <= 768)) return nil;
    NSSize size = NSMakeSize(tile.edge, tile.edge);
    size_t w = ceil(size.width * 2), h = w;
    NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:NULL pixelsWide:w pixelsHigh:h
        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:w * 4 bitsPerPixel:32];
    if (!bitmap.bitmapData) return nil;
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!space) return nil;
    CGDataProviderRef data = CGDataProviderCreateWithData(NULL, rgba, width * height * 4, NULL);
    if (!data) {
        CGColorSpaceRelease(space);
        return nil;
    }
    CGBitmapInfo format = kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big;
    CGImageRef image = CGImageCreate(width, height, 8, 32, width * 4, space,
        format, data, NULL, true, kCGRenderingIntentDefault);
    CGContextRef context = CGBitmapContextCreate(bitmap.bitmapData, w, h, 8, w * 4,
        space, format);
    bool ready = context && image;
    if (ready) {
        CGContextSetBlendMode(context, kCGBlendModeCopy);
        CGContextSetInterpolationQuality(context, kCGInterpolationHigh);
        // Clip the scaled texture to the tile. Core Graphics starts at
        // the bottom left, unlike the gallery's texture coordinates.
        CGFloat fullWidth = (CGFloat)w / tile.du;
        CGFloat fullHeight = (CGFloat)h / tile.dv;
        CGContextDrawImage(context, CGRectMake(-tile.u * fullWidth,
            h - (1 - tile.v) * fullHeight, fullWidth, fullHeight), image);
    }
    CGContextRelease(context);
    CGImageRelease(image);
    CGDataProviderRelease(data);
    CGColorSpaceRelease(space);
    if (!ready) return nil;
    NSImage *result = [[NSImage alloc] initWithSize:size];
    bitmap.size = size;
    [result addRepresentation:bitmap];
    return result;
}

static NSRect dragFrame(NSPoint pressPoint, NSPoint offset, NSSize size, BOOL flipped) {
    CGFloat dy = flipped ? offset.y : -offset.y - size.height;
    return NSMakeRect(pressPoint.x + offset.x, pressPoint.y + dy, size.width, size.height);
}

bool pureviewer_start_drag(uint64_t token, const char *path,
                           const uint8_t *rgba, size_t width, size_t height, NativeTile tile) {
    if (activeDrag || !press || token != generation) return false;
    NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    if (!url) return false;
    NSImage *preview = dragImage(rgba, width, height, tile);
    NSPoint offset = preview ? NSMakePoint(tile.x, tile.y) : NSMakePoint(-16, -16);
    // Let eframe finish drawing and release any Finder viewer lock before
    // starting a native session. Reject a release or replacement in between.
    activeDrag = token;
    dispatch_async(dispatch_get_main_queue(), ^{
        // Every early return ends the pending drag, including a mouse-up
        // before AppKit gets a chance to start the session.
        activeDrag = 0;
        NSEvent *event = press;
        if (!event || token != generation) return;
        press = nil;
        NSView *view = event.window.contentView;
        if (!view || !(NSEvent.pressedMouseButtons & 1)) return;
        NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:url];
        NSPoint point = [view convertPoint:event.locationInWindow fromView:nil];
        NSSize size = preview ? preview.size : NSMakeSize(32, 32);
        NSRect frame = dragFrame(point, offset, size, view.isFlipped);
        [item setDraggingFrame:frame contents:preview ?: [NSImage imageNamed:NSImageNameQuickLookTemplate]];
        static PureViewerDrag *source;
        if (!source) source = [PureViewerDrag new];
        if (source.suspended) return;
        [source suspendDropsFrom:event.window];
        activeDrag = token;
        if (![view beginDraggingSessionWithItems:@[item] event:event source:source]) {
            activeDrag = 0;
            [source restoreDrops];
        }
    });
    return true;
}
