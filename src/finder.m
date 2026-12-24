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

void pureviewer_install_documents(void) {
    [[NSNotificationCenter defaultCenter]
        addObserver:PureViewerDocuments.class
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
    return true;
}
