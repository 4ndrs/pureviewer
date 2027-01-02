use crate::{
    Background, Sort, Viewer, animation::Command as Playback, menu::Action, rotation::Turn, tabs,
};
use eframe::egui::{self, Context, Key, Modifiers, ViewportId};
use pureviewer::shortcuts::Action as Shortcut;
use std::{borrow::Cow, cell::RefCell};

#[derive(Debug, PartialEq)]
enum Command {
    Recent(std::sync::Arc<pureviewer::preferences::History>, usize),
    ShowTabs,
    Find,
    Tab(tabs::Command),
    Viewer(Action),
    Key(Key, Modifiers),
}

#[derive(Debug, PartialEq)]
pub(super) struct Item {
    pub menu: &'static str,
    pub group: &'static str,
    pub title: Cow<'static, str>,
    pub hint: Cow<'static, str>,
    pub checked: bool,
    command: Option<Command>,
}

impl Item {
    pub fn enabled(&self) -> bool {
        self.command.is_some()
    }
}

struct Section<'a> {
    rows: &'a mut Vec<Item>,
    menu: &'static str,
    group: &'static str,
    free: bool,
}

impl Section<'_> {
    fn add(
        &mut self,
        title: impl Into<Cow<'static, str>>,
        hint: impl Into<Cow<'static, str>>,
        command: Command,
        enabled: bool,
        checked: bool,
    ) {
        self.rows.push(Item {
            menu: self.menu,
            group: self.group,
            title: title.into(),
            hint: hint.into(),
            checked,
            command: (self.free && enabled).then_some(command),
        });
    }

    fn separator(&mut self) {
        self.rows.push(Item {
            menu: self.menu,
            group: self.group,
            title: "".into(),
            hint: "".into(),
            checked: false,
            command: None,
        });
    }
}

pub(super) fn items(viewer: &Viewer, ctx: &Context) -> Vec<Item> {
    use Command::{Tab, Viewer as Run};
    let hint = |action| viewer.shortcuts.hint(action, true);
    let key = |key| Command::Key(key, Modifiers::NONE);
    let mut rows = Vec::with_capacity(64);
    let unblocked = !viewer.picker.is_open()
        && !viewer.menu.is_open()
        && !viewer.saved_open()
        && viewer.settings.is_none()
        && !viewer.background.editing()
        && !viewer.gallery.drag.active()
        && !egui::Popup::is_any_open(ctx)
        && ctx.memory(|m| m.top_modal_layer().is_none());
    let free = unblocked && !ctx.text_edit_focused();
    let session = viewer.session.as_ref().ok().and_then(Option::as_ref);
    let loaded = session.is_some();
    let gallery = loaded && viewer.gallery.visible;
    let image = loaded && !gallery && !viewer.initial_load && viewer.loader.showing_image();
    let playing = viewer.loader.playing().filter(|_| image);
    let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
    let tabs = viewer.tab_count() > 1;
    let refresh = viewer.opening.can_refresh();

    let mut app = Section {
        rows: &mut rows,
        menu: "PureViewer",
        group: "",
        free,
    };
    app.add("About PureViewer", "", Run(Action::About), true, false);
    app.add(
        "Settings…",
        hint(Shortcut::Settings),
        Run(Action::Settings),
        true,
        false,
    );
    let mut file = Section {
        rows: &mut rows,
        menu: "File",
        group: "",
        free,
    };
    file.add(
        "New Tab",
        hint(Shortcut::NewTab),
        Tab(tabs::Command::New),
        true,
        false,
    );
    file.add(
        "Reopen Closed Tab",
        hint(Shortcut::ReopenClosedTab),
        Tab(tabs::Command::Reopen),
        viewer.can_reopen_tab(),
        false,
    );
    file.separator();
    file.add(
        "Open File…",
        hint(Shortcut::OpenFile),
        Run(Action::Pick(crate::empty::Action::File)),
        true,
        false,
    );
    file.add("Open Folder…", "", Run(Action::FolderOptions), true, false);
    let can_add = viewer.can_add_to_tab();
    file.add(
        "Add Files…",
        "",
        Run(Action::Pick(crate::empty::Action::AddFiles)),
        can_add,
        false,
    );
    file.add(
        "Add Folders…",
        "",
        Run(Action::AddFolderOptions),
        can_add,
        false,
    );
    file.group = "Recent Images";
    let history = viewer.recent.menu_history();
    let recent = history.filter(|h| h.enabled && !h.paths.is_empty());
    if let Some(history) = recent {
        for (index, path) in history.paths.iter().enumerate() {
            if let Some(name) = path.file_name() {
                file.add(
                    name.to_string_lossy().into_owned(),
                    "",
                    Command::Recent(history.clone(), index),
                    true,
                    false,
                );
            }
        }
        file.separator();
    }
    file.add(
        "Remember Recent Images",
        "",
        Run(Action::ToggleHistory),
        history.is_some(),
        viewer.recent.enabled(),
    );
    file.add(
        "Clear Recent Images",
        "",
        Run(Action::ClearHistory),
        recent.is_some(),
        false,
    );
    file.group = "";
    file.separator();
    file.add(
        "Tab Manager…",
        if viewer.manager_shortcut_available() {
            "⌘⇧K"
        } else {
            ""
        },
        Tab(tabs::Command::Manager(None)),
        true,
        false,
    );
    file.add(
        "Saved Galleries…",
        "⌘K",
        Tab(tabs::Command::Saved),
        true,
        false,
    );
    file.add(
        "Save All Tabs…",
        "",
        Tab(tabs::Command::SaveAll),
        viewer.can_save_tabs(),
        false,
    );
    file.separator();
    file.add(
        "Refresh",
        hint(Shortcut::Refresh),
        Run(Action::Refresh),
        refresh,
        false,
    );
    file.add(
        "Hard Refresh",
        "⇧⌘R",
        Command::Key(
            Key::R,
            Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::SHIFT,
        ),
        refresh,
        false,
    );
    file.separator();
    file.add(
        if tabs {
            "Close Tab"
        } else {
            "Close Last Tab and Window"
        },
        hint(Shortcut::CloseTab),
        Tab(tabs::Command::Close),
        true,
        false,
    );
    file.add("Close Window", "Q", Run(Action::Close), true, false);
    let mut edit = Section {
        rows: &mut rows,
        menu: "Edit",
        group: "",
        free,
    };
    edit.add(
        "Copy Image",
        "",
        Run(Action::CopyImage),
        viewer.menu_copy_target().is_some(),
        false,
    );
    edit.add(
        "Find in Gallery…",
        hint(Shortcut::Search),
        Command::Find,
        gallery,
        false,
    );
    let mut view = Section {
        rows: &mut rows,
        menu: "View",
        group: "",
        free,
    };
    let switch = session.is_some_and(|s| !gallery || viewer.gallery.can_activate(s));
    view.add(
        if gallery {
            "Show Image"
        } else {
            "Show Gallery"
        },
        hint(Shortcut::Gallery),
        key(Key::G),
        switch,
        false,
    );
    let file_info = if gallery || session.is_none() {
        (gallery || viewer.opening.folder_status().is_some()) && !viewer.discovering(ctx)
    } else {
        image
            || viewer.loader.showing_error()
            || viewer.opening.refreshing()
            || session
                .is_some_and(|s| s.current_open_error().is_some() || s.pending_since().is_some())
    };
    view.add(
        "Show File Info",
        hint(Shortcut::FileInfo),
        Run(Action::ToggleFileInfo),
        file_info,
        viewer.show_file_info,
    );
    view.separator();
    view.add(
        "Zoom In",
        hint(Shortcut::ZoomIn),
        key(Key::Plus),
        image,
        false,
    );
    view.add(
        "Zoom Out",
        hint(Shortcut::ZoomOut),
        key(Key::Minus),
        image,
        false,
    );
    let (fit, actual) = session
        .filter(|_| image)
        .map(|s| s.view.zoom_presets())
        .unwrap_or_default();
    view.add(
        "Fit to Window",
        hint(Shortcut::Fit),
        Run(Action::Fit),
        image,
        fit,
    );
    view.add(
        "Actual Size",
        hint(Shortcut::Actual),
        Run(Action::Actual),
        image,
        actual,
    );
    view.separator();
    view.add(
        "Rotate Left",
        hint(Shortcut::RotateLeft),
        Run(Action::Rotate(Turn::Left)),
        image,
        false,
    );
    view.add(
        "Rotate Right",
        hint(Shortcut::RotateRight),
        Run(Action::Rotate(Turn::Right)),
        image,
        false,
    );
    view.group = "Background";
    let current = viewer.background.settings().current;
    for (name, bg) in [
        ("Black", Background::Black),
        ("White", Background::White),
        ("Checkerboard", Background::Checkerboard),
        ("Transparent", Background::Transparent),
    ] {
        view.add(
            name,
            "",
            Run(Action::SetBackground(bg)),
            image,
            current == bg,
        );
    }
    view.add(
        "Custom Color…",
        "",
        Run(Action::CustomColor),
        image,
        matches!(current, Background::Custom(_)),
    );
    view.group = "Playback";
    view.add(
        if playing == Some(false) {
            "Resume"
        } else {
            "Pause"
        },
        "Space",
        Run(Action::Animation(Playback::Toggle)),
        playing.is_some(),
        false,
    );
    view.add(
        "Restart",
        "Home",
        Run(Action::Animation(Playback::Restart)),
        playing.is_some(),
        false,
    );
    view.group = "";
    view.separator();
    let (larger, smaller) = viewer.gallery.thumbnail_resizing();
    view.add(
        "Larger Thumbnails",
        "+",
        key(Key::Plus),
        gallery && larger,
        false,
    );
    view.add(
        "Smaller Thumbnails",
        "−",
        key(Key::Minus),
        gallery && smaller,
        false,
    );
    view.group = "Sort By";
    let order = session.filter(|s| s.len() > 1 || refresh).map(|s| s.sort());
    for sort in crate::menu::SORTS {
        let name = match sort {
            Sort::Original => "Original Order",
            Sort::Newest => "Newest First",
            Sort::Oldest => "Oldest First",
            _ => crate::menu::sort_label(sort),
        };
        view.add(
            name,
            "",
            Run(Action::Sort(sort)),
            order.is_some(),
            order == Some(sort),
        );
    }
    if order == Some(Sort::Shuffle) {
        view.add("Reshuffle", "", Run(Action::Reshuffle), true, false);
    }
    view.group = "";
    view.separator();
    view.add(
        if fullscreen {
            "Exit Full Screen"
        } else {
            "Enter Full Screen"
        },
        "F",
        Run(Action::Fullscreen),
        true,
        false,
    );
    let mut go = Section {
        rows: &mut rows,
        menu: "Go",
        group: "",
        free,
    };
    let multiple = !gallery && session.is_some_and(|s| s.matches().len() > 1);
    go.add(
        "Previous Image",
        hint(Shortcut::PreviousImage),
        key(Key::ArrowLeft),
        multiple,
        false,
    );
    go.add(
        "Next Image",
        hint(Shortcut::NextImage),
        key(Key::ArrowRight),
        multiple,
        false,
    );
    go.separator();
    go.free = free || (unblocked && gallery && viewer.dots_pinned());
    go.add("Show Tabs", "F6", Command::ShowTabs, true, false);
    go.free = free;
    go.add(
        "Previous Tab",
        hint(Shortcut::PreviousTab),
        Tab(tabs::Command::Previous),
        tabs,
        false,
    );
    go.add(
        "Next Tab",
        hint(Shortcut::NextTab),
        Tab(tabs::Command::Next),
        tabs,
        false,
    );
    let mut window = Section {
        rows: &mut rows,
        menu: "Window",
        group: "",
        free,
    };
    window.group = "Tabs";
    for index in 0..viewer.tab_count() {
        let mut shortcut = Shortcut::NUMBERED_TABS
            .get(index)
            .copied()
            .map(hint)
            .unwrap_or_default();
        if shortcut.is_empty() && index + 1 == viewer.tab_count() {
            shortcut = hint(Shortcut::LastTab);
        }
        window.add(
            viewer.tab_title(index),
            shortcut,
            Tab(tabs::Command::Select(index)),
            true,
            viewer.active_tab() == index,
        );
    }
    window.group = "";
    window.separator();
    window.add(
        "Always on Top",
        "⇧T",
        Run(Action::TogglePin),
        !fullscreen,
        viewer.always_on_top.checked,
    );
    rows
}

impl Viewer {
    fn menu_copy_target(&self) -> Option<(usize, crate::loading::SourceVersion)> {
        let session = self.session.as_ref().ok()?.as_ref()?;
        if self.gallery.visible {
            return self.gallery.selected_copy_target(session);
        }
        if self.initial_load
            || !self.loader.showing_image()
            || self.loader.playing().is_some()
            || self.loader.clip.is_some()
        {
            return None;
        }
        Some((session.index(), self.loader.file_info()?.source.version?))
    }
}

struct Click {
    index: usize,
    retries: u8,
}

struct Published {
    active: (usize, usize),
    ctx: Context,
    owner: ViewportId,
    rows: Vec<Item>,
    pending: std::collections::VecDeque<Click>,
}

thread_local! {
    static MENU: RefCell<Option<Published>> = const { RefCell::new(None) };
}

fn focused(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.focused
            && i.viewport().focused == Some(true)
            && !i.viewport().close_requested()
            && !i.events.contains(&egui::Event::WindowFocused(false))
    })
}

pub fn publish(viewer: &Viewer, ctx: &Context) {
    let owner = ctx.viewport_id();
    if !focused(ctx) {
        MENU.with_borrow_mut(|current| {
            if current.as_ref().is_some_and(|menu| menu.owner == owner) {
                *current = None;
            }
        });
        return;
    }
    let rows = items(viewer, ctx);
    let active = (viewer.active_tab(), viewer.tab_count());
    if MENU.with_borrow(|current| {
        current
            .as_ref()
            .is_some_and(|menu| menu.owner == owner && menu.active == active && menu.rows == rows)
    }) && !ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)))
    {
        return;
    }
    // A native tracking loop can send several commands before egui repaints.
    // Carry only choices which still denote the same enabled action and tab.
    let mut pending = std::collections::VecDeque::new();
    if let Some(previous) = MENU.take()
        && previous.owner == owner
        && previous.active == active
    {
        pending.extend(previous.pending.into_iter().filter(|click| {
            let index = click.index;
            rows.get(index).is_some_and(|row| {
                row.command == previous.rows[index].command
                    && row.title == previous.rows[index].title
            })
        }));
    }
    #[cfg(not(test))]
    update(&rows);
    MENU.set(Some(Published {
        ctx: ctx.clone(),
        owner,
        active,
        rows,
        pending,
    }));
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn pureviewer_menu_clicked(index: usize) {
    MENU.with_borrow_mut(|current| {
        if let Some(menu) = current
            && menu.rows.get(index).is_some_and(Item::enabled)
        {
            menu.pending.push_back(Click { index, retries: 0 });
            menu.ctx.request_repaint_of(menu.owner);
        }
    })
}

// Tab shortcuts run before route_input. Leave the first search keystrokes
// alone until the pending menu click is validated and opens the field.
pub fn find_pending(viewer: &Viewer, ctx: &Context) -> bool {
    MENU.with_borrow(|current| {
        current.as_ref().is_some_and(|menu| {
            menu.owner == ctx.viewport_id()
                && menu.active == (viewer.active_tab(), viewer.tab_count())
                && menu.pending.front().is_some_and(|click| {
                    matches!(menu.rows[click.index].command, Some(Command::Find))
                })
        })
    })
}

pub fn route_input(
    viewer: &mut Viewer,
    ctx: &Context,
    action: &mut Option<Action>,
    find_requests: &mut Vec<crate::gallery::Find>,
) -> bool {
    let command = MENU.with_borrow_mut(|current| {
        let menu = current.as_mut()?;
        if menu.owner != ctx.viewport_id() {
            return None;
        }
        let mut click = menu.pending.pop_front()?;
        let index = click.index;
        if !menu.pending.is_empty() {
            ctx.request_repaint();
        }
        if !focused(ctx) || menu.active != (viewer.active_tab(), viewer.tab_count()) {
            return None;
        }
        let item = items(viewer, ctx).into_iter().nth(index)?;
        if item != menu.rows[index] {
            return None;
        }
        if let Some(Command::Recent(ref snapshot, slot)) = item.command {
            let path = snapshot.paths.get(slot)?;
            match viewer.store.as_ref()?.try_history() {
                Ok(history)
                    if history.generation == snapshot.generation
                        && history.paths.get(slot) == Some(path) => {}
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock && click.retries < 20 =>
                {
                    click.retries += 1;
                    menu.pending.push_front(click);
                    ctx.request_repaint_after(std::time::Duration::from_millis(25));
                    return None;
                }
                _ => return None,
            }
        }
        item.command
    });
    // Find owns text from the start of this batch. Translate hardware
    // shortcuts before any other menu command injects a synthetic key.
    let menu_find =
        matches!(command, Some(Command::Find)).then_some(crate::gallery::Find::default());
    *find_requests = viewer.route_shortcuts(ctx, menu_find);
    match command {
        Some(Command::ShowTabs) => {
            viewer.show_tabs(ctx);
            false
        }
        Some(Command::Tab(tab)) => viewer.apply_tab_command(ctx, tab),
        Some(Command::Recent(history, index)) => {
            let path = history.paths[index].clone();
            viewer.replace_collection(
                ctx,
                crate::OpenPaths::new(path, vec![], crate::Depth::Shallow),
            );
            ctx.request_repaint();
            true
        }
        Some(Command::Viewer(choice)) => {
            if matches!(
                choice,
                Action::Settings | Action::About | Action::FolderOptions | Action::AddFolderOptions
            ) {
                viewer.menu.previous_focus = ctx.memory(|m| m.focused());
            }
            if choice == Action::CopyImage
                && let Ok(Some(session)) = &viewer.session
            {
                viewer
                    .copy
                    .target(session, viewer.menu_copy_target(), viewer.gallery.visible);
            }
            *action = Some(choice);
            false
        }
        Some(Command::Key(key, modifiers)) => {
            // A non-text widget may own navigation keys. A menu selection
            // explicitly returns control to the viewer, after editor guards.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            ctx.input_mut(|input| {
                input.events.push(egui::Event::Key {
                    key,
                    modifiers,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                })
            });
            false
        }
        Some(Command::Find) | None => false,
    }
}

#[cfg(not(test))]
fn update(items: &[Item]) {
    use std::ffi::{CString, c_char};
    #[repr(C)]
    struct NativeItem {
        menu: *const c_char,
        group: *const c_char,
        title: *const c_char,
        hint: *const c_char,
        enabled: bool,
        checked: bool,
    }
    unsafe extern "C" {
        fn pureviewer_update_menu(items: *const NativeItem, count: usize);
    }
    let mut strings = Vec::with_capacity(4 * items.len());
    let mut string = |s: &str| {
        let value = CString::new(s).unwrap_or_else(|_| CString::new(s.replace('\0', "�")).unwrap());
        let ptr = value.as_ptr();
        strings.push(value);
        ptr
    };
    let rows: Vec<_> = items
        .iter()
        .map(|item| NativeItem {
            menu: string(item.menu),
            group: string(item.group),
            title: string(&item.title),
            hint: string(&item.hint),
            enabled: item.enabled(),
            checked: item.checked,
        })
        .collect();
    // SAFETY: AppKit copies all strings on the main thread during this call.
    unsafe {
        pureviewer_update_menu(rows.as_ptr(), rows.len());
    }
}
