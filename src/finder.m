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
bool pureviewer_screen_size(bool hasCenter, double x, double y, float *sizes) {
    NSScreen *screen = nil;
    if (hasCenter) {
        NSPoint center = NSMakePoint(x, CGDisplayBounds(CGMainDisplayID()).size.height - y);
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
    NSSize visible = screen.visibleFrame.size;
    sizes[0] = visible.width;
    sizes[1] = visible.height;
    sizes[2] = screen.frame.size.width;
    sizes[3] = screen.frame.size.height;
    return true;
}
