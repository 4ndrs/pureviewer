#import <AppKit/AppKit.h>

extern bool pureviewer_open_documents(NSAppleEventDescriptor *list);

@interface PureViewerDocuments : NSObject
@end

@implementation PureViewerDocuments
+ (void)prepare:(NSNotification *)notification {
    // AppKit has initialized its event handlers. Replace only Open Documents,
    // before launch-time events arrive, leaving winit's delegate in place.
    [[NSAppleEventManager sharedAppleEventManager]
        setEventHandler:self
            andSelector:@selector(openDocuments:reply:)
          forEventClass:kCoreEventClass
             andEventID:kAEOpenDocuments];
}

+ (void)openDocuments:(NSAppleEventDescriptor *)event
                reply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *list = [event paramDescriptorForKeyword:keyDirectObject];
    if (!list || !pureviewer_open_documents(list)) {
        [reply setParamDescriptor:[NSAppleEventDescriptor descriptorWithInt32:errAEWrongDataType]
                       forKeyword:keyErrorNumber];
    }
}
@end

// AppKit sends these for live resize gestures, independently of winit's
// resize events for startup placement, display changes and fullscreen.
static NSInteger resizedWindow = -1;

bool pureviewer_take_live_resize(void) {
    if (!NSThread.isMainThread || !NSApp.keyWindow ||
        NSApp.keyWindow.windowNumber != resizedWindow) return false;
    resizedWindow = -1;
    return true;
}

void pureviewer_install_documents(void) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    static NSSize originalSize;
    [center addObserverForName:NSWindowWillStartLiveResizeNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
            NSWindow *window = note.object;
            originalSize = window.frame.size;
        }];
    [center addObserverForName:NSWindowDidEndLiveResizeNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
            NSWindow *window = note.object;
            if (!window.isKeyWindow || window.isZoomed ||
                (window.styleMask & NSWindowStyleMaskFullScreen) ||
                NSEqualSizes(originalSize, window.frame.size)) return;
            resizedWindow = window.windowNumber;
            // The final size may already have been drawn during the gesture.
            window.contentView.needsDisplay = YES;
        }];
    [center addObserverForName:NSWindowDidResignKeyNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
            NSWindow *window = note.object;
            if (window.windowNumber == resizedWindow) resizedWindow = -1;
        }];

    [center addObserver:PureViewerDocuments.class
           selector:@selector(prepare:)
               name:NSApplicationWillFinishLaunchingNotification
             object:nil];
}

// Winit reports the window center in points from the primary display's top left.
// Finder windows can be on a different screen from the key window.
bool pureviewer_screen_geometry(bool hasCenter, double x, double y, float *geometry) {
    if (!NSThread.isMainThread) return false;
    CGFloat height = CGDisplayBounds(CGMainDisplayID()).size.height;
    NSScreen *screen = nil;
    if (hasCenter) {
        NSPoint center = NSMakePoint(x, height - y);
        for (NSScreen *candidate in NSScreen.screens) {
            if (NSPointInRect(center, candidate.frame)) {
                screen = candidate;
                break;
            }
        }
    } else {
        screen = NSScreen.mainScreen;
    }
    if (!screen) return false;
    NSRect visible = screen.visibleFrame;
    geometry[0] = NSMinX(visible);
    geometry[1] = height - NSMaxY(visible);
    geometry[2] = NSWidth(visible);
    geometry[3] = NSHeight(visible);
    geometry[4] = screen.frame.size.width;
    geometry[5] = screen.frame.size.height;
    geometry[6] = screen.backingScaleFactor;
    return true;
}

bool pureviewer_reduce_motion(void) {
    return NSThread.isMainThread && NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

// Glutin attaches this viewport's view before running its paint callbacks.
// Key-window and frame comparisons are ambiguous for overlapping Finder windows.
void pureviewer_gallery_shadow(bool enabled) {
    if (!NSThread.isMainThread) return;
    // Use the same deprecated OpenGL API as the active glutin backend.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    NSWindow *window = NSOpenGLContext.currentContext.view.window;
#pragma clang diagnostic pop
    if (window && window.hasShadow != enabled) window.hasShadow = enabled;
}

// A file URL preserves spaces and punctuation with no shell.
bool pureviewer_open_external_clip(const char *path) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
        NSURL *app = [workspace URLForApplicationToOpenURL:url];
        if (!app || [app isEqual:NSBundle.mainBundle.bundleURL] ||
            [[NSBundle bundleWithURL:app].bundleIdentifier isEqualToString:@"dev.4ndrs.pureviewer"])
            return false;
        return [workspace openURL:url];
    }
}
