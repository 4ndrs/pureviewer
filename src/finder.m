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
