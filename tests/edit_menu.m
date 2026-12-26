#import <AppKit/AppKit.h>
#include <assert.h>

extern void pureviewer_add_edit_menu(NSMenu *mainMenu);

int main(void) {
    @autoreleasepool {
        NSMenu *bar = [NSMenu new];
        NSMenuItem *app = [bar addItemWithTitle:@"PureViewer" action:nil keyEquivalent:@""];
        app.submenu = [NSMenu new];
        NSMenuItem *quit = [app.submenu addItemWithTitle:@"Quit" action:@selector(terminate:) keyEquivalent:@"q"];

        pureviewer_add_edit_menu(bar);
        pureviewer_add_edit_menu(bar);
        assert(bar.numberOfItems == 2);
        assert([bar itemAtIndex:0] == app);
        assert([app.submenu itemAtIndex:0] == quit);
        NSMenu *edit = [bar itemWithTitle:@"Edit"].submenu;
        assert(edit.autoenablesItems);
        NSDictionary *commands = @{@"Cut": @[@"cut:", @"x"], @"Copy": @[@"copy:", @"c"],
                                   @"Paste": @[@"paste:", @"v"], @"Select All": @[@"selectAll:", @"a"]};
        for (NSString *title in commands) {
            NSMenuItem *item = [edit itemWithTitle:title];
            assert(item.target == nil);
            assert(item.action == NSSelectorFromString(commands[title][0]));
            assert([item.keyEquivalent isEqual:commands[title][1]]);
            assert(item.keyEquivalentModifierMask == NSEventModifierFlagCommand);
        }
    }
}
