#import <AppKit/AppKit.h>
#include <assert.h>

NSApplication *PVTestApplication;

struct PVItem {
    const char *menu, *group, *title, *hint;
    bool enabled, checked;
};

extern void pureviewer_install_edit_menu(void);
extern void pureviewer_update_menu(const struct PVItem *items, size_t count);

// Stand in for the application without launching it or creating any windows.
@interface TestApp : NSObject
@property NSMenu *mainMenu;
@property NSMenu *windowsMenu;
@property id keyWindow;
@property NSString *windowTitle;
@end
@implementation TestApp
- (void)changeWindowsItem:(NSWindow *)window title:(NSString *)title filename:(BOOL)filename {
    assert(window == self.keyWindow && !filename);
    self.windowTitle = title;
}
@end

@interface TestWindow : NSObject
@property NSInteger windowNumber;
@end
@implementation TestWindow
@end

@interface TestPanel : NSObject
@end
@implementation TestPanel
- (BOOL)isKindOfClass:(Class)type {
    return type == NSPanel.class || [super isKindOfClass:type];
}
@end

static void click(NSMenuItem *item) {
    IMP send = [item.target methodForSelector:item.action];
    if (send) ((void (*)(id, SEL, id))send)(item.target, item.action, item);
}

static size_t clicks, clicked;
void pureviewer_menu_clicked(size_t index) {
    clicks++;
    clicked = index;
}

int main(void) {
    @autoreleasepool {
        NSMenu *bar = [NSMenu new];
        NSMenuItem *app = [bar addItemWithTitle:@"PureViewer" action:nil keyEquivalent:@""];
        app.submenu = [NSMenu new];
        [app.submenu addItemWithTitle:@"About" action:@selector(orderFrontStandardAboutPanel:) keyEquivalent:@""];
        [app.submenu addItem:NSMenuItem.separatorItem];
        NSMenuItem *quit = [app.submenu addItemWithTitle:@"Quit" action:@selector(terminate:) keyEquivalent:@"q"];

        TestApp *application = [TestApp new];
        application.mainMenu = bar;
        application.keyWindow = [TestWindow new];
        [application.keyWindow setWindowNumber:4];
        NSApp = (id)application;
        pureviewer_install_edit_menu();
        pureviewer_install_edit_menu();
        assert(application.windowsMenu == [bar itemWithTitle:@"Window"].submenu);

        const struct PVItem items[] = {
            {"PureViewer", "", "About PureViewer", "", true, false},
            {"PureViewer", "", "Settings…", "⌘,", true, false},
            {"File", "", "New Tab", "⌘T", true, false},
            {"Edit", "", "Find in Gallery…", "⌘F", false, false},
            {"View", "Sort By", "Name", "", true, true},
            {"File", "", "Open File…", "⌘O", true, false},
            {"File", "", "Open Folder…", "", true, false},
            {"Window", "Tabs", "Flower.png", "", true, true},
            {"Window", "Tabs", "Other.png", "", true, false},
        };
        const size_t count = sizeof(items) / sizeof(items[0]);
        pureviewer_update_menu(items, count);
        pureviewer_update_menu(items, count);
        assert([application.windowTitle isEqual:@"Flower.png (4)"]);
        assert([application.windowsMenu itemWithTitle:@"Tabs"].submenu.numberOfItems == 2);
        assert(bar.numberOfItems == 6);
        NSArray *menus = @[@"PureViewer", @"File", @"Edit", @"View", @"Go", @"Window"];
        assert([[bar.itemArray valueForKey:@"title"] isEqual:menus]);
        assert([bar itemAtIndex:0] == app);
        assert(app.submenu.numberOfItems == 4);
        assert([app.submenu itemAtIndex:3] == quit);
        assert([[app.submenu itemAtIndex:0].title isEqual:@"About PureViewer"]);
        NSMenu *file = [bar itemWithTitle:@"File"].submenu;
        assert(file.numberOfItems == 3);
        NSMenuItem *folder = [file itemWithTitle:@"Open Folder…"];
        assert(folder && folder.keyEquivalent.length == 0);
        NSMenuItem *create = [file itemAtIndex:0];
        assert([create.accessibilityLabel isEqual:@"New Tab"]);
        assert([create.attributedTitle.string isEqual:@"New Tab\t⌘T"]);
        NSParagraphStyle *style = [create.attributedTitle attribute:NSParagraphStyleAttributeName
                                                           atIndex:0 effectiveRange:nil];
        NSParagraphStyle *other = [[file itemAtIndex:1].attributedTitle
            attribute:NSParagraphStyleAttributeName atIndex:0 effectiveRange:nil];
        assert(style.tabStops.firstObject.alignment == NSTextAlignmentRight);
        assert(style.tabStops.firstObject.location > 0);
        assert([style.tabStops isEqual:other.tabStops]);
        assert(create.keyEquivalent.length == 0);
        NSMenu *sort = [[bar itemWithTitle:@"View"].submenu itemWithTitle:@"Sort By"].submenu;
        assert([sort itemWithTitle:@"Name"].state == NSControlStateValueOn);
        NSMenu *edit = [bar itemWithTitle:@"Edit"].submenu;
        assert(edit.autoenablesItems);
        click(create);
        assert(clicks == 1 && clicked == 2);
        click(edit.itemArray.lastObject);
        assert(clicks == 1);

        application.keyWindow = [TestWindow new];
        [application.keyWindow setWindowNumber:9];
        click(create);
        assert(clicks == 1);
        pureviewer_update_menu(items, count);
        assert([application.windowTitle isEqual:@"Flower.png (9)"]);
        click(create);
        assert(clicks == 1);
        click([file itemAtIndex:0]);
        assert(clicks == 2);

        application.keyWindow = [TestPanel new];
        pureviewer_update_menu(items, count);
        click([file itemAtIndex:0]);
        assert(clicks == 2);
        assert([application.windowTitle isEqual:@"Flower.png (9)"]);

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
