#import <AppKit/AppKit.h>

void pureviewer_install_edit_menu(void) {
    NSMenu *mainMenu = NSApp.mainMenu;
    if ([mainMenu itemWithTitle:@"Edit"]) return;

    NSMenu *app = [mainMenu itemAtIndex:0].submenu;
    if (app.numberOfItems && [app itemAtIndex:0].action == @selector(orderFrontStandardAboutPanel:))
        [app removeItemAtIndex:0];

    for (NSString *title in @[@"File", @"Edit", @"View", @"Go", @"Window"]) {
        [mainMenu addItemWithTitle:title action:nil keyEquivalent:@""].submenu =
            [[NSMenu alloc] initWithTitle:title];
    }

    // Leave targets nil so AppKit validates each action against the first
    // responder, including the field editor in an Open panel.
    NSMenu *edit = [mainMenu itemWithTitle:@"Edit"].submenu;
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItem:NSMenuItem.separatorItem];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [edit addItem:NSMenuItem.separatorItem];
    NSApp.windowsMenu = [mainMenu itemWithTitle:@"Window"].submenu;
}

struct PVItem {
    const char *menu, *group, *title, *hint;
    bool enabled, checked;
};

extern void pureviewer_menu_clicked(size_t index);

@interface PureViewerMenu : NSObject <NSMenuItemValidation>
@property (weak) NSWindow *window;
@end

// NSMenuItem targets are weak. Replacing the target also invalidates stale
// commands whose indices may mean something else in the next snapshot.
static PureViewerMenu *current;

@implementation PureViewerMenu
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    return self == current && item.tag >= 0 && self.window && self.window == NSApp.keyWindow;
}

- (void)performCommand:(NSMenuItem *)item {
    if ([self validateMenuItem:item]) pureviewer_menu_clicked(item.tag);
}
@end

// egui owns the shortcuts. Display a right-aligned hint without registering
// a second key equivalent that could intercept typing.
static void align_hints(NSMenu *menu) {
    NSMutableDictionary *attributes = [@{ NSFontAttributeName: [NSFont menuFontOfSize:0] } mutableCopy];
    CGFloat labelWidth = 0, hintWidth = 0;
    for (NSMenuItem *item in menu.itemArray) {
        if (item.target != current || !item.representedObject) continue;
        NSString *hint = item.representedObject;
        labelWidth = MAX(labelWidth, [item.title sizeWithAttributes:attributes].width);
        hintWidth = MAX(hintWidth, [hint sizeWithAttributes:attributes].width);
    }
    NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
    style.tabStops = @[[[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentRight
        location:ceil(labelWidth + hintWidth) + 32 options:@{}]];
    attributes[NSParagraphStyleAttributeName] = style;
    for (NSMenuItem *item in menu.itemArray) {
        if (item.target != current || !item.representedObject) continue;
        item.accessibilityLabel = item.title;
        NSString *text = [item.title stringByAppendingFormat:@"\t%@", item.representedObject];
        item.attributedTitle = [[NSAttributedString alloc] initWithString:text attributes:attributes];
    }
}

void pureviewer_update_menu(const struct PVItem *items, size_t count) {
    NSWindow *window = NSApp.keyWindow;
    current = [PureViewerMenu new];
    if (![window isKindOfClass:NSPanel.class]) current.window = window;

    // Replace only our own entries. AppKit maintains the window list and winit
    // provides the system commands below About and Settings.
    static NSMutableArray<NSMenuItem *> *entries;
    for (NSMenuItem *entry in entries) [entry.menu removeItem:entry];
    entries = [NSMutableArray new];

    NSMenu *bar = NSApp.mainMenu;
    NSMenu *app = [bar itemAtIndex:0].submenu;
    NSInteger appIndex = 0, windowIndex = 0;
    NSMutableSet<NSMenu *> *withHints = [NSMutableSet new];
    NSMenuItem *group = nil;
    for (size_t i = 0; i < count; i++) {
        const struct PVItem *row = &items[i];
        NSString *name = @(row->menu);
        NSMenu *parent = [name isEqual:@"PureViewer"] ? app : [bar itemWithTitle:name].submenu;
        if (!row->group[0]) group = nil;

        NSMenuItem *entry;
        if (!row->title[0]) {
            entry = NSMenuItem.separatorItem;
        } else {
            entry = [[NSMenuItem alloc] initWithTitle:@(row->title)
                action:@selector(performCommand:) keyEquivalent:@""];
            if (row->hint[0]) entry.representedObject = @(row->hint);
            entry.target = current;
            entry.tag = row->enabled ? (NSInteger)i : -1;
            entry.enabled = row->enabled;
            entry.state = row->checked ? NSControlStateValueOn : NSControlStateValueOff;
        }
        if (row->group[0]) {
            NSString *title = @(row->group);
            if (group.menu != parent || ![group.title isEqual:title]) {
                group = [[NSMenuItem alloc] initWithTitle:title action:nil keyEquivalent:@""];
                group.submenu = [[NSMenu alloc] initWithTitle:title];
                group.enabled = NO;
            }
            // Finder windows share a product title. Distinguish even duplicate
            // tab names without exposing directory paths or renaming windows.
            if (current.window && parent == NSApp.windowsMenu && row->checked && [title isEqual:@"Tabs"]) {
                NSString *label = [NSString stringWithFormat:@"%@ (%ld)",
                    entry.title.lastPathComponent, (long)window.windowNumber];
                [NSApp changeWindowsItem:window title:label filename:NO];
            }
            [group.submenu addItem:entry];
            if (row->enabled) group.enabled = YES;
        }
        if (row->hint[0]) [withHints addObject:group ? group.submenu : parent];
        if (group.menu) continue;
        if (group) entry = group;
        if (parent == app) [parent insertItem:entry atIndex:appIndex++];
        else if (parent == NSApp.windowsMenu) [parent insertItem:entry atIndex:windowIndex++];
        else [parent addItem:entry];
        [entries addObject:entry];
    }
    for (NSMenu *menu in withHints) align_hints(menu);
}
