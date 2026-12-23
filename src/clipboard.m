#import <AppKit/AppKit.h>

NSInteger pureviewer_change_count(void) {
    return NSPasteboard.generalPasteboard.changeCount;
}

bool pureviewer_copy_png(const unsigned char *data, size_t len, NSInteger expected) {
    @autoreleasepool {
        NSPasteboardItem *item = [[[NSPasteboardItem alloc] init] autorelease];
        NSData *bytes = [NSData dataWithBytes:data length:len];
        if (![item setData:bytes forType:NSPasteboardTypePNG]) return false;
        NSPasteboard *board = NSPasteboard.generalPasteboard;
        if (board.changeCount != expected) return false;
        [board clearContents];
        return [board writeObjects:@[item]];
    }
}
