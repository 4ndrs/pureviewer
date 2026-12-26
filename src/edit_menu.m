#import <AppKit/AppKit.h>

void pureviewer_add_edit_menu(NSMenu *mainMenu) {
    if ([mainMenu itemWithTitle:@"Edit"]) return;

    // Leave targets nil so AppKit validates each action against the first
    // responder, including the field editor in an Open panel.
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItem:NSMenuItem.separatorItem];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [mainMenu addItemWithTitle:@"Edit" action:nil keyEquivalent:@""].submenu = edit;
}

void pureviewer_install_edit_menu(void) {
    pureviewer_add_edit_menu(NSApp.mainMenu);
}
