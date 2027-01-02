use crate::animation::{Command, Direction};
use crate::scrollbar::StyledScroll as _;
use pureviewer::shortcuts::{Action as Shortcut, Bindings};
mod about;
#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
pub(crate) use appkit::{Pending as TabMenu, tab_menu};
pub(crate) mod classic;
mod folder;
#[cfg(wayland_popup)]
mod popup;
use pureviewer::{
    discovery::Sort,
    preferences::{Appearance, Background},
};

pub const SORTS: [Sort; 6] = [
    Sort::Original,
    Sort::Name,
    Sort::Folder,
    Sort::Newest,
    Sort::Oldest,
    Sort::Shuffle,
];

pub fn sort_label(sort: Sort) -> &'static str {
    match sort {
        Sort::Original => "Original order",
        Sort::Name => "Name",
        Sort::Folder => "Folder, then Name",
        Sort::Newest => "Newest first",
        Sort::Oldest => "Oldest first",
        Sort::Shuffle => "Shuffle",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Submenu {
    Open,
    Sort,
    Background,
    Options,
}

#[derive(Clone, Copy)]
enum Entry {
    Run(Action),
    Disabled,
    Open(Submenu),
}
use crate::rotation::Turn;
use crate::window::Pin;
use eframe::egui::{self, Context, Key};

#[derive(Clone, Copy)]
pub enum Mode {
    Error,
    Empty,
    Image(Sort),
    Animated(Sort, bool),
    Video(Sort, bool),
    Collection(Sort, bool),
    ImageError(Sort),
}

// Keep the last input method across idle repaints.
#[derive(Clone, Copy, Default)]
enum Highlight {
    #[default]
    None,
    // Enter may activate only the last visible, enabled row under the pointer.
    Pointer(egui::Rect),
    Keyboard,
}

#[derive(Default)]
pub struct Menu {
    pub shortcuts: Bindings,
    pin: Option<Pin>,
    pin_row: bool,
    pub updates_paused: bool,
    pub can_add: bool,
    pub can_reopen_tab: bool,
    position: Option<egui::Pos2>,
    pub previous_focus: Option<egui::Id>,
    hover: Option<(usize, f64)>,
    highlight: Highlight,
    child_active: bool,
    selected: usize,
    submenu: Option<Submenu>,
    option_selected: usize,
    about: Option<about::About>,
    folders: Option<folder::Options>,
    #[cfg(target_os = "macos")]
    native: Option<appkit::Pending>,
    #[cfg(target_os = "macos")]
    pending_secondary_release: bool,
    #[cfg(wayland_popup)]
    popup: Option<popup::Bridge>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Pick(crate::empty::Action),
    ReopenClosedTab {
        available: bool,
    },
    FolderOptions,
    AddFolderOptions,
    Animation(Command),
    Sort(Sort),
    Reshuffle,
    Refresh,
    Rotate(Turn),
    Fit,
    Actual,
    Fullscreen,
    TogglePin,
    SetBackground(Background),
    CustomColor,
    ToggleFileInfo,
    ToggleLiveUpdates,
    SetAppearance {
        expected: Appearance,
        requested: Appearance,
    },
    ToggleHistory,
    ClearHistory,
    CopyImage,
    OpenExternally,
    Settings,
    About,
    AboutClosed,
    Close,
}

impl Action {
    fn enabled(self, can_pin: bool) -> bool {
        match self {
            Self::ReopenClosedTab { available } => available,
            Self::TogglePin => can_pin,
            _ => true,
        }
    }
}

fn pointer_tracking(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::PointerMoved(_) | egui::Event::PointerGone
    )
}

pub fn animation_shortcuts(ctx: &Context, blocked: bool, mut apply: impl FnMut(Command)) {
    if blocked
        || ctx.egui_wants_keyboard_input()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || ctx.input(|i| !i.focused || i.events.contains(&egui::Event::WindowFocused(false)))
    {
        apply(Command::EndHold);
        return;
    }
    ctx.input(|i| {
        for command in i.events.iter().filter_map(animation_command) {
            apply(command);
        }
    })
}

pub(crate) fn animation_command(event: &egui::Event) -> Option<Command> {
    let egui::Event::Key {
        key,
        pressed,
        repeat,
        modifiers,
        ..
    } = *event
    else {
        return None;
    };
    let direction = match key {
        Key::Comma => Direction::Back,
        Key::Period => Direction::Forward,
        Key::Space if pressed && !repeat && modifiers.is_none() => return Some(Command::Toggle),
        Key::Home if pressed && !repeat && modifiers.is_none() => return Some(Command::Restart),
        _ => return None,
    };
    Some(if !pressed || !modifiers.is_none() {
        Command::Release(direction)
    } else if repeat {
        Command::Repeat(direction)
    } else {
        Command::Step(direction)
    })
}

pub fn shortcut(ctx: &Context, shortcut: Key) -> bool {
    modified_shortcut(ctx, shortcut, egui::Modifiers::NONE)
}

pub fn open_shortcut(ctx: &Context) -> Option<crate::empty::Action> {
    if ctx.input(|i| {
        !i.focused
            || i.viewport().focused == Some(false)
            || i.events.contains(&egui::Event::WindowFocused(false))
    }) {
        return None;
    }
    if modified_shortcut(
        ctx,
        Key::O,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    ) {
        Some(crate::empty::Action::Folder(crate::Depth::Shallow.into()))
    } else {
        modified_shortcut(ctx, Key::O, egui::Modifiers::COMMAND)
            .then_some(crate::empty::Action::File)
    }
}

pub fn pin_shortcut(ctx: &Context) -> bool {
    shortcuts_allowed(ctx)
        && ctx.input(|i| {
            if !i.focused
                || i.viewport().focused == Some(false)
                || i.events.contains(&egui::Event::WindowFocused(false))
            {
                return false;
            }
            // Multiple taps can arrive together after a delayed frame.
            let presses = i
                .events
                .iter()
                .filter(|e| {
                    matches!(e, egui::Event::Key {
                        key: Key::T, pressed: true, repeat: false, modifiers, ..
                    } if *modifiers == egui::Modifiers::SHIFT)
                })
                .count();
            !presses.is_multiple_of(2)
        })
}

pub fn hard_refresh(ctx: &Context) -> bool {
    #[cfg(target_os = "macos")]
    let chord = (Key::R, egui::Modifiers::MAC_CMD | egui::Modifiers::SHIFT);
    #[cfg(not(target_os = "macos"))]
    let chord = (Key::F5, egui::Modifiers::CTRL);
    modified_shortcut(ctx, chord.0, chord.1)
}

pub(crate) fn shortcuts_allowed(ctx: &Context) -> bool {
    (!ctx.egui_wants_keyboard_input() || crate::gallery::status_focused(ctx))
        && !egui::Popup::is_any_open(ctx)
        && ctx.memory(|m| m.top_modal_layer().is_none())
}

fn modified_shortcut(ctx: &Context, shortcut: Key, required: egui::Modifiers) -> bool {
    shortcuts_allowed(ctx)
        && ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key {
                        key, pressed: true, repeat: false, modifiers, ..
                    } if *key == shortcut && modifiers.matches_exact(required))
            })
        })
}

pub fn secondary_press(ctx: &Context) -> Option<egui::Pos2> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                button: egui::PointerButton::Secondary,
                pressed: true,
                pos,
                ..
            } => Some(*pos),
            _ => None,
        })
    })
}

fn next_enabled(current: usize, key: Key, len: usize, enabled: impl Fn(usize) -> bool) -> usize {
    let step = if key == Key::ArrowUp { len - 1 } else { 1 };
    (1..=len)
        .map(|offset| (current + offset * step) % len)
        .find(|&index| enabled(index))
        .unwrap_or(current)
}

impl Menu {
    fn point_at(
        &mut self,
        ctx: &Context,
        row: usize,
        item: Entry,
        clicked: bool,
        pending: Option<f64>,
    ) -> Option<Action> {
        self.selected = row;
        self.child_active = clicked && matches!(item, Entry::Open(_));
        self.option_selected = 0;
        let next = match item {
            Entry::Open(submenu) => Some(submenu),
            Entry::Run(command) if clicked => return Some(command),
            _ => None,
        };
        // Give the pointer time to cross adjacent rows on its way to the submenu.
        if next != self.submenu {
            let now = ctx.input(|i| i.time);
            let delay = if self.submenu.is_some() { 0.18 } else { 0.09 };
            let deadline = pending.unwrap_or(now + delay);
            if clicked || now >= deadline {
                self.submenu = next;
            } else {
                self.hover = Some((row, deadline));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
            }
        }
        None
    }

    pub fn set_pin(&mut self, ctx: &Context, pin: Option<Pin>) {
        // A press on an old checkbox must not activate its replacement.
        // Leave the row disabled until the gesture is over.
        if self.position.is_some() && self.pin != pin {
            let (held, activate) = ctx.input(|i| {
                (
                    i.pointer.primary_down(),
                    i.pointer.primary_released() || i.key_pressed(Key::Enter),
                )
            });
            if held || activate {
                self.pin = None;
                if !held {
                    ctx.request_repaint();
                }
                return;
            }
        }
        self.pin = pin;
    }

    pub(crate) fn reset_for_collection(&mut self) {
        // A popup belongs to the old selection. Its Wayland connection belongs to the window.
        *self = Self {
            #[cfg(wayland_popup)]
            popup: self.popup.take().map(popup::Bridge::dismiss),
            ..Default::default()
        };
    }

    pub fn is_open(&self) -> bool {
        self.position.is_some() || self.about.is_some() || self.folders.is_some()
    }

    pub fn folder_options(&mut self, ctx: &Context) {
        self.folders = Some(folder::Options::default());
        ctx.request_repaint();
    }

    pub fn add_folder_options(&mut self, ctx: &Context) {
        self.folders = Some(folder::Options::for_add());
        ctx.request_repaint();
    }

    pub fn open_about(&mut self, ctx: &Context) {
        self.about = Some(about::About::new(ctx));
        ctx.request_repaint();
    }
    #[cfg(test)]
    pub fn show(&mut self, ctx: &Context, show_file_info: bool) -> Option<Action> {
        self.show_with_history(
            ctx,
            show_file_info,
            true,
            false,
            Mode::Image(Sort::Original),
            Default::default(),
        )
    }

    pub fn show_with_history(
        &mut self,
        ctx: &Context,
        show_file_info: bool,
        history_enabled: bool,
        can_refresh: bool,
        mode: Mode,
        background: crate::background::Settings,
    ) -> Option<Action> {
        #[cfg(target_os = "macos")]
        if let Some(pending) = &self.native {
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            let action = pending.poll(ctx)?;
            self.native = None;
            self.finish_menu(ctx);
            return action;
        }
        #[cfg(wayland_popup)]
        if let Some(bridge) = &mut self.popup {
            bridge.dispatch();
            if bridge.active() {
                ctx.input_mut(|i| i.events.retain(pointer_tracking));
                let action = bridge.poll(ctx, self.pin)?;
                self.finish_menu(ctx);
                return action;
            }
        }
        if let Some(options) = &mut self.folders {
            let result = options.show(ctx);
            ctx.input_mut(|i| {
                i.events.retain(pointer_tracking);
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            });
            let choice = match result {
                folder::Outcome::Open => return None,
                folder::Outcome::Cancel => None,
                folder::Outcome::Choose(depth) => {
                    let settings = crate::FolderOptions {
                        depth,
                        include_hidden: options.include_hidden,
                    };
                    Some(Action::Pick(if options.add {
                        crate::empty::Action::AddFolders(settings)
                    } else {
                        crate::empty::Action::Folder(settings)
                    }))
                }
            };
            self.folders = None;
            ctx.request_repaint();
            return choice;
        }
        if let Some(about) = &self.about {
            let closed = !about.show(ctx);
            if closed {
                self.about = None;
                ctx.request_repaint();
            }
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            return closed.then_some(Action::AboutClosed);
        }
        let crate::background::Settings {
            current,
            custom,
            local,
        } = background;
        let image = matches!(mode, Mode::Image(_) | Mode::Animated(..) | Mode::Video(..));
        let sort = match mode {
            Mode::Error | Mode::Empty => Sort::Original,
            Mode::Video(sort, _)
            | Mode::Animated(sort, _)
            | Mode::Image(sort)
            | Mode::Collection(sort, _)
            | Mode::ImageError(sort) => sort,
        };
        let opening = secondary_press(ctx);
        if self.position.is_none() || opening.is_some() {
            // Reserve the same rows throughout an open menu, including
            // while the compositor rechecks the viewer's eligibility.
            self.pin_row = self.pin.is_some();
        }
        if let Some(pos) = opening {
            // Capture the active field before the menu disables the search bar.
            if self.position.is_none() {
                self.previous_focus = ctx.memory(|m| m.focused());
            }
            // A secondary click can arrive before the window receives focus.
            if !ctx.input(|i| i.focused) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            self.position = Some(pos);
            self.hover = None;
            self.highlight = Highlight::None;
            self.child_active = false;
            self.selected = 0;
            self.submenu = None;
            self.option_selected = 0;
        }
        let Some(pos) = self.position else {
            return (image && shortcut(ctx, Key::I)).then_some(Action::ToggleFileInfo);
        };
        let loaded = !matches!(mode, Mode::Empty | Mode::Error);
        let mut items = vec![(Entry::Open(Submenu::Open), "Open", "", false)];
        if matches!(mode, Mode::Image(_) | Mode::Collection(..)) {
            let copy = if matches!(mode, Mode::Collection(_, false)) {
                Entry::Disabled
            } else {
                Entry::Run(Action::CopyImage)
            };
            items.push((copy, "Copy Image", "", false));
        }
        if let Mode::Video(_, available) = mode {
            let action = if available {
                Entry::Run(Action::OpenExternally)
            } else {
                Entry::Disabled
            };
            items.push((action, "Open Externally", "", false));
        }
        if let Mode::Animated(_, playing) = mode {
            items.extend([
                (
                    Entry::Run(Action::Animation(Command::Toggle)),
                    if playing { "Pause" } else { "Resume" },
                    "Space",
                    true,
                ),
                (
                    Entry::Run(Action::Animation(Command::Restart)),
                    "Restart",
                    "Home",
                    false,
                ),
            ]);
        }
        let hint = |action| self.shortcuts.hint(action, false);
        let [left, right, fit, actual, refresh, settings] = [
            Shortcut::RotateLeft,
            Shortcut::RotateRight,
            Shortcut::Fit,
            Shortcut::Actual,
            Shortcut::Refresh,
            Shortcut::Settings,
        ]
        .map(hint);
        if image {
            items.extend([
                (
                    Entry::Run(Action::Rotate(Turn::Left)),
                    "Rotate Left",
                    left.as_str(),
                    true,
                ),
                (
                    Entry::Run(Action::Rotate(Turn::Right)),
                    "Rotate Right",
                    &right,
                    false,
                ),
                (Entry::Run(Action::Fit), "Fit to Window", &fit, true),
                (Entry::Run(Action::Actual), "Actual Size", &actual, false),
                (Entry::Run(Action::Fullscreen), "Fullscreen", "F", false),
                (
                    Entry::Open(Submenu::Background),
                    if local {
                        "Background (This Window)"
                    } else {
                        "Background"
                    },
                    "",
                    true,
                ),
            ]);
        }
        if loaded {
            items.push((Entry::Open(Submenu::Sort), "Sort by", "", !image));
        }
        if can_refresh {
            items.push((Entry::Run(Action::Refresh), "Refresh", &refresh, !loaded));
        }
        items.extend([
            (Entry::Open(Submenu::Options), "Options", "", true),
            (Entry::Run(Action::Settings), "Settings…", &settings, false),
            (Entry::Run(Action::About), "About PureViewer", "", true),
            (Entry::Run(Action::Close), "Close", "Q", false),
        ]);
        let mut options = Vec::with_capacity(8);
        if loaded {
            options.push((
                Action::ToggleFileInfo,
                "Show File Info",
                Some(show_file_info),
            ));
        }
        options.push((
            Action::ToggleLiveUpdates,
            "Live Updates",
            Some(!self.updates_paused),
        ));
        if self.pin_row {
            options.push((
                Action::TogglePin,
                if cfg!(target_os = "macos") {
                    "Always on Top"
                } else {
                    "Pin Across Workspaces"
                },
                self.pin.map(|pin| pin.checked),
            ));
        }
        let expected = crate::appearance::current(ctx);
        options.extend(crate::appearance::CHOICES.map(|(mode, label)| {
            (
                Action::SetAppearance {
                    expected,
                    requested: mode,
                },
                label,
                Some(expected == mode),
            )
        }));
        options.extend([
            (
                Action::ToggleHistory,
                "Remember Recent Images",
                Some(history_enabled),
            ),
            (Action::ClearHistory, "Clear Recent Images", None),
        ]);
        let backgrounds = [
            (
                Action::SetBackground(Background::Black),
                "Black",
                Some(current == Background::Black),
            ),
            (
                Action::SetBackground(Background::White),
                "White",
                Some(current == Background::White),
            ),
            (
                Action::SetBackground(Background::Checkerboard),
                "Checkerboard",
                Some(current == Background::Checkerboard),
            ),
            (
                Action::SetBackground(Background::Transparent),
                "Transparent",
                Some(current == Background::Transparent),
            ),
            (
                Action::CustomColor,
                "Custom Color…",
                Some(matches!(current, Background::Custom(_))),
            ),
        ];
        let mut orders = [(Action::Reshuffle, "Reshuffle", None); SORTS.len() + 1];
        for (row, method) in orders.iter_mut().zip(SORTS) {
            *row = (
                Action::Sort(method),
                sort_label(method),
                Some(sort == method),
            );
        }
        let orders = if sort == Sort::Shuffle {
            &orders[..]
        } else {
            &orders[..SORTS.len()]
        };
        let mut open = vec![
            (Action::Pick(crate::empty::Action::File), "Open File", None),
            (Action::FolderOptions, "Open Folder…", None),
        ];
        if self.can_add {
            open.extend([
                (
                    Action::Pick(crate::empty::Action::AddFiles),
                    "Add Files…",
                    None,
                ),
                (Action::AddFolderOptions, "Add Folders…", None),
            ]);
        }
        open.push((
            Action::ReopenClosedTab {
                available: self.can_reopen_tab,
            },
            "Reopen Closed Tab",
            None,
        ));
        let choices = |submenu| match submenu {
            Submenu::Open => open.as_slice(),
            Submenu::Sort => orders,
            Submenu::Background => &backgrounds[..],
            Submenu::Options => options.as_slice(),
        };
        #[cfg(target_os = "macos")]
        if crate::dialog_window::appkit(ctx) {
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            self.native = Some(appkit::start(
                ctx,
                &items,
                choices,
                &self.shortcuts,
                self.pin.is_some(),
            ));
            return None;
        }
        #[cfg(wayland_popup)]
        if opening.is_some()
            && let Some(bridge) = &mut self.popup
            && bridge.open(ctx, &items, choices, &self.shortcuts, self.pin)
        {
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            return None;
        }
        self.selected = self.selected.min(items.len() - 1);

        let mut action = None;
        let mut moved = false;
        let previous_submenu = self.submenu;
        let mut dismiss = ctx.input(|i| {
            i.events.contains(&egui::Event::WindowFocused(false))
                || (previous_submenu.is_none() && i.key_pressed(Key::Escape))
        });
        // The viewer reads raw events after this, including on the dismissal frame.
        ctx.input_mut(|i| {
            for event in &i.events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = event
                {
                    if *key == Key::Enter
                        && !moved
                        && let Highlight::Pointer(rect) = self.highlight
                        && !i.pointer.hover_pos().is_some_and(|pos| rect.contains(pos))
                    {
                        continue;
                    }
                    if self.child_active
                        && let Some(submenu) = self.submenu
                    {
                        let options = choices(submenu);
                        self.option_selected = self.option_selected.min(options.len() - 1);
                        match key {
                            Key::Escape | Key::ArrowLeft => self.submenu = None,
                            Key::ArrowUp | Key::ArrowDown => {
                                self.option_selected =
                                    next_enabled(self.option_selected, *key, options.len(), |i| {
                                        options[i].0.enabled(self.pin.is_some())
                                    });
                            }
                            Key::Enter => action = Some(options[self.option_selected].0),
                            _ => continue,
                        }
                        moved = true;
                        break;
                    }
                    match key {
                        Key::Escape | Key::ArrowLeft if self.submenu.is_some() => {
                            self.submenu = None
                        }
                        Key::ArrowUp | Key::ArrowDown => {
                            self.submenu = None;
                            self.selected = next_enabled(self.selected, *key, items.len(), |i| {
                                !matches!(items[i].0, Entry::Disabled)
                            });
                        }
                        Key::Enter | Key::ArrowRight => {
                            match items[self.selected].0 {
                                Entry::Open(submenu) => {
                                    self.submenu = Some(submenu);
                                    self.child_active = true;
                                    self.option_selected = 0;
                                }
                                Entry::Run(command) if *key == Key::Enter => action = Some(command),
                                _ => continue,
                            }
                            moved = true;
                            break;
                        }
                        _ => continue,
                    }
                    moved = true;
                }
            }
            // Opening cancels pan. Keep tracking the next zoom anchor without
            // passing through the press that dismissed the menu.
            i.events.retain(pointer_tracking);
        });
        if self.submenu.is_none() {
            self.child_active = false;
        }
        if moved {
            self.hover = None;
            self.highlight = Highlight::Keyboard;
        }
        let pointing = !moved
            && opening.is_none()
            && ctx.input(|i| i.events.iter().any(pointer_tracking) || i.pointer.primary_pressed());
        let pointer_mode = pointing || matches!(self.highlight, Highlight::Pointer(_));
        if pointer_mode {
            self.highlight = Highlight::Pointer(egui::Rect::NOTHING);
        }
        // egui retains the last interaction position for one frame after PointerGone.
        let highlight = if pointer_mode && !ctx.input(|i| i.pointer.has_pointer()) {
            Highlight::None
        } else {
            self.highlight
        };
        let track_hover = matches!(highlight, Highlight::Pointer(_));
        let size = (ctx.content_rect().size() - egui::Vec2::splat(16.)).max(egui::Vec2::splat(1.));
        let mut anchor = None;
        let hover = self.hover.take();
        let viewport = ctx.viewport_id();
        let area = egui::Area::new(egui::Id::unique(("viewer menu", viewport)))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                surface(ui.visuals().dark_mode, false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let menu_width = if local && image { 247. } else { 203. };
                    ui.set_width(size.x.min(menu_width));
                    // Area remembers its previous size, even after the window grows.
                    ui.set_max_height(size.y);
                    let mut menu_scroll_area = egui::ScrollArea::vertical().min_scrolled_height(1.);
                    if opening.is_some() {
                        menu_scroll_area = menu_scroll_area.vertical_scroll_offset(0.);
                    }
                    menu_scroll_area.show_styled(ui, |ui| {
                        for (n, (item, label, shortcut, new_group)) in
                            items.iter().copied().enumerate()
                        {
                            if n > 0 && new_group {
                                separator(ui);
                            }
                            let selected = n == self.selected;
                            let response = Row {
                                label,
                                entry: item,
                                hint: shortcut,
                                checked: None,
                                swatch: None,
                            }
                            .show(
                                ui,
                                !self.child_active && selected,
                                highlight,
                            );
                            if moved && selected {
                                response.scroll_to_me(None);
                            }
                            let deadline = hover
                                .filter(|(row, _)| *row == n)
                                .map(|(_, deadline)| deadline);
                            if track_hover && response.hovered() && !matches!(item, Entry::Disabled)
                            {
                                self.highlight = Highlight::Pointer(response.interact_rect);
                                // Scrolling can change the row without starting a submenu timer.
                                if !selected {
                                    self.selected = n;
                                    self.child_active = false;
                                }
                            }
                            if response.clicked()
                                || track_hover
                                    && response.hovered()
                                    && (pointing || deadline.is_some())
                            {
                                action = self.point_at(ctx, n, item, response.clicked(), deadline);
                            }
                            if let Entry::Open(submenu) = item
                                && self.submenu == Some(submenu)
                            {
                                anchor = Some((n, response.rect));
                            }
                        }
                    });
                });
            });
        let mut submenu_rect = None;
        if let Some(kind) = self.submenu
            && let Some((parent_index, anchor)) = anchor
        {
            let options = choices(kind);
            let parent = area.response.rect;
            let right = ctx.content_rect().right() - parent.right();
            let left = parent.left() - ctx.content_rect().left();
            // Wrap on the roomier side before allowing overlap in tiny windows.
            let width = size.x.min((right.max(left) - 7.).clamp(140., 226.));
            let overlaps_parent = right.max(left) < width + 7.;
            let popup_left = if right >= width + 7. || right >= left {
                parent.right() - 3.
            } else {
                parent.left() - width - 7.
            };
            let id = egui::Id::unique(("viewer submenu", viewport, kind));
            let submenu =
                egui::Area::new(id)
                    .order(egui::Order::Foreground)
                    .fade_in(false)
                    .fixed_pos(egui::pos2(popup_left, anchor.top() - 5.))
                    .show(ctx, |ui| {
                        surface(ui.visuals().dark_mode, overlaps_parent).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            ui.set_width(width);
                            ui.set_max_height(size.y);
                            egui::ScrollArea::vertical()
                                .min_scrolled_height(1.)
                                .show_styled(ui, |ui| {
                                    for (index, (choice, label, check)) in
                                        options.iter().copied().enumerate()
                                    {
                                        if matches!(
                                            choice,
                                            Action::SetAppearance {
                                                requested: Appearance::Auto,
                                                ..
                                            }
                                        ) {
                                            separator(ui);
                                            appearance_heading(ui);
                                        } else if choice == Action::ToggleHistory {
                                            separator(ui);
                                        }
                                        let selected = self.option_selected == index;
                                        let enabled = choice.enabled(self.pin.is_some());
                                        let response = Row {
                                            label,
                                            hint: &shortcut_hint(&self.shortcuts, choice),
                                            entry: if enabled {
                                                Entry::Run(choice)
                                            } else {
                                                Entry::Disabled
                                            },
                                            checked: check,
                                            swatch: (choice == Action::CustomColor)
                                                .then_some(custom),
                                        }
                                        .show(ui, self.child_active && selected, highlight);
                                        if track_hover && response.hovered() && enabled {
                                            self.highlight =
                                                Highlight::Pointer(response.interact_rect);
                                            self.selected = parent_index;
                                            self.option_selected = index;
                                            self.child_active = true;
                                        }
                                        if moved && selected {
                                            response.scroll_to_me(None);
                                        }
                                        if response.clicked() {
                                            action = Some(choice);
                                        }
                                    }
                                });
                        });
                    });
            submenu_rect = Some(submenu.response.rect);
        }
        if previous_submenu != self.submenu {
            ctx.request_repaint();
        }
        dismiss |= ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !area.response.rect.contains(p)
                        && submenu_rect.is_none_or(|rect| !rect.contains(p))
                })
        });
        if dismiss || action.is_some_and(|choice| !choice.enabled(self.pin.is_some())) {
            action = None;
        }
        if dismiss || action.is_some() {
            self.finish_menu(ctx);
        }
        action
    }

    fn finish_menu(&mut self, ctx: &Context) {
        self.position = None;
        self.submenu = None;
        #[cfg(target_os = "macos")]
        {
            self.pending_secondary_release = ctx.input(|i| i.pointer.secondary_down());
        }
        ctx.request_repaint();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn finish_pointer_input(&mut self, ctx: &Context) {
        // AppKit can consume rightMouseUp while tracking the menu. A leftover
        // press looks like a drag to egui, even after a dialog has closed.
        if !self.pending_secondary_release {
            return;
        }
        // Run after the viewer handles releases, before the next pointer move.
        self.pending_secondary_release = ctx.input_mut(|i| {
            use egui::PointerButton::{Extra1, Extra2, Middle, Primary};
            if !i.pointer.secondary_down() || i.pointer.secondary_pressed() {
                return false;
            }
            // egui only exposes a whole-pointer reset. Wait out any other drag.
            if [Primary, Middle, Extra1, Extra2]
                .into_iter()
                .any(|b| i.pointer.button_down(b))
            {
                return true;
            }
            i.pointer = Default::default();
            false
        });
    }
}

pub(crate) fn surface(dark: bool, opaque: bool) -> egui::Frame {
    let color = classic::Colors::new(dark).surface;
    egui::Frame::new()
        .inner_margin(4)
        .corner_radius(12)
        .fill(if opaque {
            color
        } else {
            color.gamma_multiply(241. / 255.)
        })
        .stroke((
            1.,
            egui::Color32::from_white_alpha(if dark { 56 } else { 171 }),
        ))
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 2,
            color: egui::Color32::from_black_alpha(65),
        })
}

fn appearance_heading(ui: &mut egui::Ui) {
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 20.));
    ui.painter().text(
        rect.left_center() + egui::vec2(20., 0.),
        egui::Align2::LEFT_CENTER,
        "Appearance",
        egui::FontId::proportional(12.),
        ui.visuals().weak_text_color(),
    );
}

pub(crate) fn separator(ui: &mut egui::Ui) {
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 9.));
    let color = classic::Colors::new(ui.visuals().dark_mode).line;
    ui.painter()
        .hline(rect.shrink(8.).x_range(), rect.center().y, (1., color));
}

fn shortcut_hint(bindings: &Bindings, choice: Action) -> String {
    match choice {
        Action::Pick(crate::empty::Action::File) => bindings.hint(Shortcut::OpenFile, false),
        Action::ReopenClosedTab { .. } => bindings.hint(Shortcut::ReopenClosedTab, false),
        Action::ToggleFileInfo => bindings.hint(Shortcut::FileInfo, false),
        Action::TogglePin => "Shift+T".into(),
        _ => String::new(),
    }
}

struct Row<'a> {
    label: &'a str,
    hint: &'a str,
    entry: Entry,
    checked: Option<bool>,
    swatch: Option<[u8; 3]>,
}

impl Row<'_> {
    fn show(self, ui: &mut egui::Ui, selected: bool, highlight: Highlight) -> egui::Response {
        use egui::{Color32, FontId, Role, WidgetInfo, vec2};
        let dark = ui.visuals().dark_mode;
        let width = ui.available_width();
        let chevron = matches!(self.entry, Entry::Open(_));
        let enabled = !matches!(self.entry, Entry::Disabled);
        let hint = ui.painter().layout_no_wrap(
            self.hint.into(),
            FontId::proportional(13.),
            Color32::PLACEHOLDER,
        );
        let right = if chevron || self.swatch.is_some() {
            20.
        } else if self.hint.is_empty() {
            0.
        } else {
            hint.size().x + 10.
        };
        let available = (width - 31.).max(1.);
        let stack = !self.hint.is_empty() && available - right < 85.;
        let label = ui.painter().layout(
            self.label.into(),
            classic::font(),
            Color32::PLACEHOLDER,
            if stack {
                available
            } else {
                (available - right).max(1.)
            },
        );
        let height = label.size().y + if stack { hint.size().y } else { 0. };
        let (rect, response) = ui.allocate_exact_size(
            vec2(width, (height + 4.).max(24.)),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        response.widget_info(|| match self.checked {
            Some(checked) => {
                WidgetInfo::selected(Role::MenuItemCheckBox, enabled, checked, self.label)
            }
            None => WidgetInfo::labeled(Role::MenuItem, enabled, self.label),
        });
        let active = enabled
            && match highlight {
                Highlight::None => false,
                Highlight::Pointer(_) => response.hovered(),
                Highlight::Keyboard => selected,
            };
        let painter = ui.painter();
        let colors = classic::Colors::new(dark);
        if active {
            painter.rect_filled(rect, 6., colors.blue);
        }
        let soft = colors.soft;
        let text = if !enabled {
            Color32::from_gray(if dark { 151 } else { 128 })
        } else if active {
            Color32::WHITE
        } else {
            colors.text
        };
        let top = rect.center().y - height / 2.;
        let end = rect.right_center() - vec2(11., 0.);
        painter.galley(egui::pos2(rect.left() + 20., top), label, text);
        if chevron {
            classic::chevron(painter, end, text);
        } else if let Some([r, g, b]) = self.swatch {
            let swatch = egui::Rect::from_center_size(end - vec2(7., 0.), egui::Vec2::splat(14.));
            painter.rect_filled(swatch, 2., Color32::from_rgb(r, g, b));
            painter.rect_stroke(swatch, 2., (1., soft), egui::StrokeKind::Inside);
        } else if !self.hint.is_empty() {
            let y = if stack {
                top + height - hint.size().y
            } else {
                end.y - hint.size().y / 2.
            };
            painter.galley(
                egui::pos2(end.x - hint.size().x, y),
                hint,
                if active || !enabled { text } else { soft },
            );
        }
        if self.checked == Some(true) {
            let start = rect.left_center() + vec2(5., 0.);
            classic::check(painter, start, text);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

    fn frame(ctx: &Context, menu: &mut Menu, event: Event) -> Option<Action> {
        let mut action = None;
        let _ = ctx.test_pass(
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                action = menu.show(ctx, false);
                assert!(ctx.input(|i| i.events.is_empty()));
            },
        );
        action
    }

    fn open() -> Event {
        Event::PointerButton {
            pos: pos2(100., 100.),
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }
    }
    fn press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn closing_menu_keeps_other_buttons_until_release_then_allows_hover() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let middle = |pressed| Event::PointerButton {
            pos: pos2(100., 100.),
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut draw = |events| {
            let mut released = false;
            let _ = ctx.test_pass(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    menu.show(ctx, false);
                    released |= ctx.input(|i| i.pointer.button_released(PointerButton::Middle));
                    menu.finish_pointer_input(ctx);
                },
            );
            (menu.is_open(), released)
        };
        assert_eq!(draw(vec![open()]), (true, false));
        assert_eq!(draw(vec![middle(true), press(Key::Escape)]), (false, false));
        assert!(ctx.input(|i| i.pointer.button_down(PointerButton::Middle)));
        assert_eq!(draw(vec![middle(false)]), (false, true));
        draw(vec![Event::PointerMoved(pos2(20., 200.))]);
        assert!(!ctx.input(|i| i.pointer.any_down()));
    }

    #[test]
    fn gallery_skips_unavailable_copy_with_both_pointer_and_keyboard() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |events| {
            let mut action = None;
            let out = ctx.test_pass(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    action = menu.show_with_history(
                        ctx,
                        false,
                        true,
                        false,
                        Mode::Collection(Sort::Original, false),
                        Default::default(),
                    );
                },
            );
            (out, action)
        };
        draw(vec![open()]);
        let out = draw(vec![]).0;
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Copy Image" => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            draw(
                [true, false]
                    .map(|pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE
                    })
                    .to_vec()
            )
            .1,
            None
        );
        draw(vec![press(Key::ArrowDown), press(Key::ArrowRight)]);
        assert_eq!(
            draw(vec![press(Key::Enter)]).1,
            Some(Action::Sort(Sort::Original))
        );
    }

    fn center(out: &crate::test_ui::TestOutput, label: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    }

    #[test]
    fn arrows_skip_a_pin_that_became_unavailable() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.set_pin(&ctx, Some(Pin::default()));
        frame(&ctx, &mut menu, open());
        for _ in 0..4 {
            frame(&ctx, &mut menu, press(Key::ArrowUp));
        }
        frame(&ctx, &mut menu, press(Key::ArrowRight));
        menu.set_pin(&ctx, None);
        for _ in 0..2 {
            frame(&ctx, &mut menu, press(Key::ArrowDown));
        }
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::SetAppearance {
                expected: Appearance::Auto,
                requested: Appearance::Auto
            })
        );
    }

    #[test]
    fn clicking_options_again_resets_the_choice_before_enter() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |events| {
            let mut action = None;
            let out = ctx.test_pass(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            (out, action)
        };
        let click = |pos| {
            [true, false]
                .map(|pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        draw(vec![
            open(),
            Event::PointerButton {
                pos: pos2(100., 100.),
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        let options = center(&draw(vec![]).0, "Options").unwrap();
        draw(click(options));
        draw(vec![]);
        let clear = center(&draw(vec![]).0, "Clear Recent Images").unwrap();
        draw(vec![Event::PointerMoved(clear)]);
        draw(vec![Event::PointerMoved(options)]);
        draw(click(options));
        assert_eq!(
            draw(vec![press(Key::Enter)]).1,
            Some(Action::ToggleFileInfo)
        );
    }

    #[test]
    fn enter_activates_settings_while_the_options_submenu_is_still_visible() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |time, events| {
            let mut action = None;
            let out = ctx.test_pass(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            (out, action)
        };
        draw(
            0.,
            vec![
                open(),
                Event::PointerButton {
                    pos: pos2(100., 100.),
                    button: PointerButton::Secondary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let menu = draw(0.01, vec![]).0;
        let options = center(&menu, "Options").unwrap();
        let settings = center(&menu, "Settings…").unwrap();
        draw(0.02, vec![Event::PointerMoved(options)]);
        draw(0.12, vec![]);
        draw(0.13, vec![]);
        let crossing = draw(0.14, vec![Event::PointerMoved(settings)]).0;
        assert!(center(&crossing, "Show File Info").is_some());
        assert_eq!(
            draw(0.15, vec![press(Key::Enter)]).1,
            Some(Action::Settings)
        );
    }

    #[test]
    fn enter_follows_the_row_scrolled_under_a_stationary_pointer() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |events| {
            let mut action = None;
            let out = ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 180.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            (out, action)
        };
        draw(vec![
            open(),
            Event::PointerButton {
                pos: pos2(100., 100.),
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        let left = center(&draw(vec![]).0, "Rotate Left").unwrap();
        draw(vec![Event::PointerMoved(left)]);
        draw(vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -24.),
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..30 {
            draw(vec![]);
        }
        let right = center(&draw(vec![]).0, "Rotate Right").unwrap();
        assert!((right.y - left.y).abs() < 2., "{left:?} {right:?}");
        assert_eq!(
            draw(vec![press(Key::Enter)]).1,
            Some(Action::Rotate(Turn::Right))
        );
    }

    #[test]
    fn menu_highlight_stays_clear_after_pointer_exit() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |events| {
            ctx.test_pass(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(menu.show(ctx, false), None);
                },
            )
        };
        let blue = |out: &crate::test_ui::TestOutput| {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill.b().saturating_sub(r.fill.r()) > 100 => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        draw(vec![
            open(),
            Event::PointerButton {
                pos: pos2(100., 100.),
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        let popup = draw(vec![]);
        let settings = center(&popup, "Settings…").unwrap();
        let options = center(&popup, "Options").unwrap();
        assert_eq!(blue(&draw(vec![Event::PointerMoved(settings)])).len(), 1);
        let counts = [Some(pos2(40., 40.)), None, Some(pos2(20., 20.)), None]
            .map(|pos| blue(&draw(pos.map(Event::PointerMoved).into_iter().collect())).len());
        assert_eq!(counts, [0, 0, 0, 0]);
        // Keyboard selection stays on Options even with the pointer parked on Settings.
        draw(vec![Event::PointerMoved(settings)]);
        draw(vec![press(Key::ArrowUp)]);
        let selected = blue(&draw(vec![]));
        assert_eq!(selected.len(), 1);
        assert!(selected[0].contains(options));
        draw(vec![press(Key::ArrowRight)]);
        let clear = center(&draw(vec![]), "Clear Recent Images").unwrap();
        for exit in [Event::PointerMoved(pos2(20., 20.)), Event::PointerGone] {
            draw(vec![Event::PointerMoved(clear)]);
            let selected = blue(&draw(vec![]));
            assert_eq!(selected.len(), 1);
            assert!(selected[0].contains(clear));
            assert!(blue(&draw(vec![exit])).is_empty());
            assert!(blue(&draw(vec![])).is_empty());
            draw(vec![press(Key::Enter)]);
        }
    }

    #[test]
    fn hovering_opens_and_switches_submenus_then_keyboard_takes_over() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            ctx.global_style_mut(|s| s.animation_time = 0.);
            let mut menu = Menu::default();
            let mut draw = |events| {
                let mut action = None;
                let out = ctx.test_pass(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| action = menu.show(ctx, false),
                );
                (out, action)
            };
            draw(vec![
                open(),
                Event::PointerButton {
                    pos: pos2(100., 100.),
                    button: PointerButton::Secondary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]);
            let menu = draw(vec![]).0;
            let options = center(&menu, "Options").unwrap();
            let sort = center(&menu, "Sort by").unwrap();
            assert!((options.y - sort.y - 33.).abs() <= 1.);
            menu.assert_contrast(theme, &["Open", "Settings…", "Q"]);
            draw(vec![Event::PointerMoved(options)]);
            for _ in 0..7 {
                draw(vec![]);
            }
            let choices = draw(vec![]).0;
            assert!(center(&choices, "Show File Info").is_some());
            // Cross the next row en route to a child, then linger to switch.
            let live = center(&choices, "Live Updates").unwrap();
            draw(vec![Event::PointerMoved(sort)]);
            draw(vec![Event::PointerMoved(live)]);
            for _ in 0..12 {
                draw(vec![]);
            }
            assert!(center(&draw(vec![]).0, "Live Updates").is_some());
            let crossing = draw(vec![Event::PointerMoved(sort)]).0;
            assert!(center(&crossing, "Show File Info").is_some());
            for _ in 0..12 {
                draw(vec![]);
            }
            let choices = draw(vec![]).0;
            assert!(center(&choices, "Show File Info").is_none());
            assert!(center(&choices, "Original order").is_some());
            draw(vec![press(Key::ArrowRight)]);
            draw(vec![press(Key::ArrowDown)]);
            assert_eq!(
                draw(vec![press(Key::Enter)]).1,
                Some(Action::Sort(Sort::Name))
            );
        }
    }

    #[test]
    fn menu_hints_have_visible_glyphs() {
        use egui::epaint::text::ByteRangeExt;

        // Narrow menus place longer hints below the label.
        for width in [640., 140.] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut draw = |events| {
                ctx.test_pass(
                    RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 640.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        menu.show(ctx, false);
                    },
                )
            };
            draw(vec![open()]);
            draw(vec![]);
            let output = draw(vec![]);
            let mut hints = vec![];
            for shape in &output.shapes {
                if let egui::Shape::Text(text) = &shape.shape {
                    let job = &text.galley.job;
                    hints.push(job.text.as_str());
                    assert!(
                        shape.clip_rect.contains_rect(text.visual_bounding_rect()),
                        "Clipped {:?}",
                        job.text
                    );
                    for section in &job.sections {
                        let hint = &job.text[section.byte_range.as_usize()];
                        assert!(
                            ctx.fonts_mut(|fonts| fonts.has_glyphs(&section.format.font_id, hint)),
                            "Missing glyph in {hint:?}"
                        );
                    }
                }
            }
            assert_eq!(
                output
                    .shapes
                    .iter()
                    .filter(|s| matches!(&s.shape,egui::Shape::Path(p) if p.points.len()==3))
                    .count(),
                4
            );
            if cfg!(target_os = "macos") {
                assert!(hints.iter().any(|s| s.contains("⌘,")));
                assert!(!hints.iter().any(|s| s.contains("⌘W")));
                assert!(hints.iter().any(|s| s.contains('Q')));
            } else {
                assert!(hints.iter().any(|s| s.contains("Ctrl+,")));
                assert!(hints.iter().any(|s| s.contains('Q')));
            }
        }
    }

    fn is_hint(text: &str) -> bool {
        matches!(
            text,
            "Shift+R" | "R" | "0" | "1" | "F" | "Q" | "⌘," | "Ctrl+," | "F5" | "Space" | "Home"
        )
    }

    #[test]
    fn separators_only_appear_between_visible_command_groups() {
        let sort = Sort::Original;
        for (mode, refresh, expected) in [
            (
                Mode::Image(sort),
                false,
                "Open,Copy Image,|,Rotate Left,Rotate Right,|,Fit to Window,Actual Size,Fullscreen,|,Background,Sort by",
            ),
            (
                Mode::Animated(sort, true),
                true,
                "Open,|,Pause,Restart,|,Rotate Left,Rotate Right,|,Fit to Window,Actual Size,Fullscreen,|,Background,Sort by,Refresh",
            ),
            (
                Mode::Animated(sort, false),
                false,
                "Open,|,Resume,Restart,|,Rotate Left,Rotate Right,|,Fit to Window,Actual Size,Fullscreen,|,Background,Sort by",
            ),
            (Mode::Empty, false, "Open"),
            (Mode::Empty, true, "Open,|,Refresh"),
            (Mode::Error, true, "Open,|,Refresh"),
            (Mode::Error, false, "Open"),
            (Mode::ImageError(sort), false, "Open,|,Sort by"),
            (
                Mode::Collection(sort, false),
                false,
                "Open,Copy Image,|,Sort by",
            ),
            (
                Mode::Collection(sort, true),
                true,
                "Open,Copy Image,|,Sort by,Refresh",
            ),
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut draw = |events| {
                ctx.test_pass(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        menu.show_with_history(ctx, false, true, refresh, mode, Default::default());
                    },
                )
            };
            draw(vec![open()]);
            draw(vec![]);
            let frame = draw(vec![]);
            let rows = frame
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::LineSegment { .. } => Some("|"),
                    egui::Shape::Text(text) if !is_hint(text.galley.text()) => {
                        Some(text.galley.text())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                rows.join(","),
                format!("{expected},|,Options,Settings…,|,About PureViewer,Close")
            );
        }
    }

    #[test]
    fn reopening_after_enlarging_shows_all_actions_without_scrolling() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |size, events| {
            let output = ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    menu.show(ctx, false);
                },
            );
            output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape
                        && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                    {
                        Some(text.galley.text().to_owned())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let small = egui::vec2(240., 80.);
        let large = egui::vec2(1437., 975.);
        let click = |size: egui::Vec2| Event::PointerButton {
            pos: (size * 0.5).to_pos2(),
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        draw(small, vec![click(small)]);
        draw(small, vec![]);
        assert!(!draw(small, vec![]).contains(&"Close".into()));
        draw(small, vec![press(Key::ArrowUp)]);
        draw(small, vec![press(Key::Escape)]);
        draw(large, vec![]);
        draw(large, vec![click(large)]);
        draw(large, vec![]);
        let visible = draw(large, vec![])
            .into_iter()
            .filter(|text| !is_hint(text))
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            [
                "Open",
                "Copy Image",
                "Rotate Left",
                "Rotate Right",
                "Fit to Window",
                "Actual Size",
                "Fullscreen",
                "Background",
                "Sort by",
                "Options",
                "Settings…",
                "About PureViewer",
                "Close",
            ]
        );
    }

    #[test]
    fn plain_i_toggles_file_info_and_menu_keeps_the_shortcut_to_itself() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let shortcut = |menu: &mut Menu, event: Event| {
            let mut action = None;
            let _ = ctx.test_pass(
                RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            action
        };
        assert_eq!(
            shortcut(&mut menu, press(Key::I)),
            Some(Action::ToggleFileInfo)
        );
        let mut repeated = press(Key::I);
        if let Event::Key { repeat, .. } = &mut repeated {
            *repeat = true;
        }
        assert_eq!(shortcut(&mut menu, repeated), None);
        frame(&ctx, &mut menu, open());
        assert_eq!(shortcut(&mut menu, press(Key::I)), None);
    }

    #[test]
    fn arrows_and_enter_choose_viewer_actions_without_passing_keys_to_image() {
        for (index, action) in [
            (1, Action::CopyImage),
            (2, Action::Rotate(Turn::Left)),
            (3, Action::Rotate(Turn::Right)),
            (4, Action::Fit),
            (5, Action::Actual),
            (6, Action::Fullscreen),
            (10, Action::Settings),
            (11, Action::About),
            (12, Action::Close),
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            assert_eq!(frame(&ctx, &mut menu, open()), None);
            for _ in 0..index {
                assert_eq!(frame(&ctx, &mut menu, press(Key::ArrowDown)), None);
            }
            assert_eq!(frame(&ctx, &mut menu, press(Key::Enter)), Some(action));
        }
    }
    #[test]
    fn background_returns_to_its_row_before_reopening() {
        for (enter, back) in [(Key::Enter, Key::Escape), (Key::ArrowRight, Key::ArrowLeft)] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            frame(&ctx, &mut menu, open());
            for _ in 0..7 {
                frame(&ctx, &mut menu, press(Key::ArrowDown));
            }
            for key in [enter, back, enter, Key::ArrowDown] {
                assert_eq!(frame(&ctx, &mut menu, press(key)), None);
                assert!(menu.is_open());
            }
            assert_eq!(
                frame(&ctx, &mut menu, press(Key::Enter)),
                Some(Action::SetBackground(Background::White))
            );
            assert!(!menu.is_open());
        }
    }

    #[test]
    fn options_opens_with_right_or_enter_and_left_returns_to_the_menu() {
        for open_key in [Key::ArrowRight, Key::Enter] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            assert_eq!(frame(&ctx, &mut menu, open()), None);
            for _ in 0..9 {
                assert_eq!(frame(&ctx, &mut menu, press(Key::ArrowDown)), None);
            }
            assert_eq!(frame(&ctx, &mut menu, press(open_key)), None);
            assert_eq!(frame(&ctx, &mut menu, press(Key::ArrowLeft)), None);
            assert_eq!(frame(&ctx, &mut menu, press(open_key)), None);
            assert_eq!(
                frame(&ctx, &mut menu, press(Key::Enter)),
                Some(Action::ToggleFileInfo)
            );
        }
    }

    #[test]
    fn sort_by_offers_all_collection_orders() {
        for (label, sort) in [
            ("Original order", Sort::Original),
            ("Name", Sort::Name),
            ("Folder, then Name", Sort::Folder),
            ("Newest first", Sort::Newest),
            ("Oldest first", Sort::Oldest),
            ("Shuffle", Sort::Shuffle),
        ] {
            assert_eq!(
                click_option("Sort by", label, false, true, 540.),
                Some(Action::Sort(sort))
            );
        }
    }

    #[test]
    fn reshuffle_is_available_only_while_shuffled() {
        for (sort, expected) in [
            (Sort::Name, Action::Sort(Sort::Shuffle)),
            (Sort::Shuffle, Action::Reshuffle),
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut draw = |events| {
                let mut action = None;
                let _ = ctx.test_pass(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        action = menu.show_with_history(
                            ctx,
                            false,
                            true,
                            false,
                            Mode::Image(sort),
                            Default::default(),
                        );
                    },
                );
                action
            };
            draw(vec![open()]);
            draw(vec![press(Key::ArrowDown); 8]);
            draw(vec![press(Key::ArrowRight)]);
            draw(vec![press(Key::ArrowUp)]);
            assert_eq!(draw(vec![press(Key::Enter)]), Some(expected));
        }
    }

    #[test]
    fn open_submenu_routes_file_and_folder_even_in_short_windows() {
        let sort = Sort::Original;
        for mode in [
            Mode::Image(sort),
            Mode::Animated(sort, true),
            Mode::Animated(sort, false),
            Mode::Collection(sort, false),
            Mode::Collection(sort, true),
            Mode::Error,
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut draw = |events| {
                let mut action = None;
                let output = ctx.test_pass(
                    RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(440., 112.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        action = menu.show_with_history(
                            ctx,
                            false,
                            true,
                            true,
                            mode,
                            Default::default(),
                        );
                    },
                );
                (output, action)
            };
            draw(vec![open()]);
            draw(vec![]);
            // Scroll to the last row, then reopen the menu.
            draw(vec![press(Key::ArrowUp)]);
            for _ in 0..20 {
                draw(vec![]);
            }
            draw(vec![press(Key::Escape)]);
            draw(vec![open()]);
            let (output, _) = draw(vec![]);
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "Open" && s.clip_rect.contains_rect(t.visual_bounding_rect()))));
            draw(vec![press(Key::ArrowRight)]);
            assert_eq!(
                draw(vec![press(Key::Enter)]).1,
                Some(Action::Pick(crate::empty::Action::File))
            );
            draw(vec![release_enter()]);
            draw(vec![open()]);
            draw(vec![press(Key::ArrowRight)]);
            draw(vec![press(Key::ArrowDown)]);
            assert_eq!(draw(vec![press(Key::Enter)]).1, Some(Action::FolderOptions));
        }
    }

    #[test]
    fn open_submenu_offers_reopen_closed_tab_only_with_history() {
        assert_eq!(
            click_option("Open", "Reopen Closed Tab", false, true, 540.),
            Some(Action::ReopenClosedTab { available: true })
        );
        assert_eq!(
            click_option("Open", "Reopen Closed Tab", true, true, 540.),
            None
        );
    }

    #[test]
    fn open_submenu_offers_additions() {
        for (label, action) in [
            ("Add Files…", Action::Pick(crate::empty::Action::AddFiles)),
            ("Add Folders…", Action::AddFolderOptions),
        ] {
            assert_eq!(click_option("Open", label, false, true, 540.), Some(action));
        }
    }

    #[test]
    fn open_submenu_hides_additions_without_reusable_inputs() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        frame(&ctx, &mut menu, open());
        frame(&ctx, &mut menu, press(Key::ArrowRight));
        let output = ctx.test_pass(Default::default(), |ctx| {
            menu.show(ctx, false);
        });
        let visible = |label: &str| {
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
        };
        assert!(visible("Open File"));
        assert!(!visible("Add Files…"));
        assert!(!visible("Add Folders…"));
    }

    #[test]
    fn open_submenu_picks_files_directly_and_offers_folder_options() {
        assert_eq!(
            click_option("Open", "Open File", false, true, 540.),
            Some(Action::Pick(crate::empty::Action::File))
        );
        assert_eq!(
            click_option("Open", "Open Folder…", false, true, 540.),
            Some(Action::FolderOptions)
        );
    }

    fn compact_folder_frame(
        ctx: &Context,
        menu: &mut Menu,
        size: egui::Vec2,
        events: Vec<Event>,
    ) -> crate::test_ui::TestOutput {
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        ctx.test_pass(input, |ctx| {
            assert!(menu.show(ctx, false).is_none());
        })
    }

    #[test]
    fn opening_and_adding_folders_show_depth_and_hidden_switch_together() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let surface =
                egui::Color32::from_gray(if theme == egui::Theme::Dark { 32 } else { 246 });
            let panel = |out: &crate::test_ui::TestOutput| {
                out.shapes
                    .iter()
                    .find_map(|s| {
                        let egui::Shape::Vec(group) = &s.shape else {
                            return None;
                        };
                        group.iter().find_map(|shape| match shape {
                            egui::Shape::Rect(r) if r.fill == surface && r.rect.width() > 250. => {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                    })
                    .expect("missing Classic dialog frame")
            };
            for (add, size, width) in [
                (false, egui::vec2(360., 420.), 314.),
                (true, egui::vec2(276., 320.), 268.),
            ] {
                let mut menu = Menu::default();
                if add {
                    menu.add_folder_options(&ctx);
                } else {
                    menu.folder_options(&ctx);
                }
                let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
                draw(vec![]);
                let choices = draw(vec![]);
                let outer = panel(&choices);
                assert_eq!(outer.width(), width);
                let title = if add { "Add Folders" } else { "Open Folder" };
                let hidden = "Include hidden files and folders";
                choices.assert_contrast(theme, &[title, hidden, "The chosen folder is level 1"]);
                assert!(center(&choices, "This folder only").is_none());
                let switch = center(&choices, hidden).unwrap();
                assert!(center(&choices, "+").unwrap().y < switch.y);
                assert!(switch.y < center(&choices, "Choose Folder…").unwrap().y);
                assert!(
                    choices
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Circle(c)
                    if c.center.x > switch.x && (c.center.y - switch.y).abs() <= 2.
                        && outer.contains(c.center)))
                );
                draw(vec![press(Key::Escape)]);
            }
        }
    }

    #[test]
    fn folder_menu_waits_for_a_depth_before_requesting_a_picker() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        for event in [open(), press(Key::ArrowRight), press(Key::ArrowDown)] {
            assert_eq!(frame(&ctx, &mut menu, event), None);
        }
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::FolderOptions)
        );
        menu.folder_options(&ctx);
        frame(&ctx, &mut menu, release_enter());
        let output = ctx.test_pass(Default::default(), |ctx| {
            menu.show(ctx, false);
        });
        for label in [
            "Open Folder",
            "Include hidden files and folders",
            "All subfolders",
            "Max depth",
            "1",
            "Choose Folder…",
            "Cancel",
        ] {
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)),
                "missing {label}"
            );
        }
        assert_eq!(frame(&ctx, &mut menu, Event::Text("2".into())), None);
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Limited(2).into()
            )))
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn add_folders_keeps_add_intent_through_depth_selection() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.add_folder_options(&ctx);
        let size = egui::vec2(320., 300.);
        compact_folder_frame(&ctx, &mut menu, size, vec![]);
        compact_folder_frame(&ctx, &mut menu, size, vec![]);
        compact_folder_frame(&ctx, &mut menu, size, vec![Event::Text("2".into())]);
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::AddFolders(
                crate::Depth::Limited(2).into()
            )))
        );
    }

    fn release_enter() -> Event {
        let mut event = press(Key::Enter);
        if let Event::Key { pressed, .. } = &mut event {
            *pressed = false;
        }
        event
    }

    #[test]
    fn include_hidden_switch_toggles_before_choosing_direct_images_and_resets() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        for include_hidden in [true, false] {
            menu.folder_options(&ctx);
            let mut draw = |events| {
                let mut action = None;
                let output = ctx.test_pass(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| action = menu.show(ctx, false),
                );
                (output, action)
            };
            draw(vec![]);
            let (output, _) = draw(vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.text() == "Include hidden files and folders" =>
                    {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("missing hidden files switch");
            if include_hidden {
                for pressed in [true, false] {
                    assert_eq!(
                        draw(vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE
                            }
                        ])
                        .1,
                        None
                    );
                }
            }
            assert_eq!(
                draw(vec![press(Key::Enter)]).1,
                Some(Action::Pick(crate::empty::Action::Folder(
                    crate::FolderOptions {
                        depth: crate::Depth::Shallow,
                        include_hidden
                    }
                )))
            );
            draw(vec![release_enter()]);
        }
    }

    #[test]
    fn holding_enter_does_not_confirm_a_new_folder_menu() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        ctx.test_pass(
            RawInput {
                events: vec![press(Key::Enter)],
                ..Default::default()
            },
            |_| {},
        );
        assert_eq!(frame(&ctx, &mut menu, press(Key::Enter)), None);
        assert!(menu.is_open());
    }

    #[test]
    fn opening_folder_options_in_another_window_preserves_the_depth_cursor() {
        let ctx = Context::default();
        let other = egui::ViewportId::from_hash_of("finder");
        let mut root = Menu::default();
        let mut child = Menu::default();
        root.folder_options(&ctx);
        child.add_folder_options(&ctx);
        let draw = |menu: &mut Menu, viewport_id, events| {
            let mut input = RawInput {
                viewport_id,
                events,
                ..Default::default()
            };
            input.viewports.entry(other).or_default();
            ctx.test_pass(input, |ctx| assert_eq!(menu.show(ctx, false), None))
        };
        for _ in 0..2 {
            draw(&mut root, egui::ViewportId::ROOT, vec![]);
        }
        draw(
            &mut root,
            egui::ViewportId::ROOT,
            vec![Event::Text("2".into())],
        );
        for _ in 0..2 {
            draw(&mut child, other, vec![]);
        }
        draw(
            &mut root,
            egui::ViewportId::ROOT,
            vec![Event::Text("3".into())],
        );
        assert_eq!(
            frame(&ctx, &mut root, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Limited(23).into()
            )))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn detached_folder_picker_waits_for_the_viewer_to_reclaim_focus() {
        use crate::empty::Action as Pick;
        let settings = crate::Depth::Shallow.into();
        let open: fn(&mut Menu, &Context) = Menu::folder_options;
        for (start, expected) in [
            (open, Pick::Folder(settings)),
            (Menu::add_folder_options, Pick::AddFolders(settings)),
        ] {
            let ctx = Context::default();
            ctx.set_embed_viewports(false);
            Context::set_immediate_viewport_renderer(|ctx, viewport| {
                let mut input = RawInput {
                    viewport_id: viewport.ids.this,
                    events: vec![press(Key::Enter)],
                    ..Default::default()
                };
                input.viewports.entry(viewport.ids.this).or_default();
                ctx.run_ui(input, viewport.viewport_ui_cb)
                    .textures_delta
                    .clear();
            });
            let mut menu = Menu::default();
            start(&mut menu, &ctx);
            let mut requests = Vec::new();
            for (frame, focused) in [false, false, true, true].into_iter().enumerate() {
                let out = ctx.test_pass(
                    RawInput {
                        focused,
                        ..Default::default()
                    },
                    |ctx| {
                        if let Some(action) = menu.show(ctx, false) {
                            requests.push(action);
                        }
                    },
                );
                if !focused {
                    assert!(menu.is_open());
                    assert!(
                        requests.is_empty(),
                        "picker would restore the detached options window"
                    );
                }
                if frame == 0 {
                    assert!(
                        out.viewport_output[&egui::ViewportId::ROOT]
                            .commands
                            .contains(&egui::ViewportCommand::Focus)
                    );
                } else {
                    assert_eq!(
                        out.viewport_output.len(),
                        1,
                        "options still visible on frame {frame}"
                    );
                }
            }
            assert_eq!(requests, [Action::Pick(expected)]);
            assert!(!menu.is_open());
        }
    }

    #[test]
    fn first_enter_accepts_shallow_folder_options() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Shallow.into()
            )))
        );
    }

    #[test]
    fn recursive_folder_keyboard_skips_disabled_depth_and_toggles_hidden_before_choosing() {
        let ctx = Context::default();
        let size = egui::vec2(260., 240.);
        let mut menu = open_folder_dialog(&ctx, size);
        let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
        for _ in 0..2 {
            let mut back = press(Key::Tab);
            if let Event::Key { modifiers, .. } = &mut back {
                *modifiers = Modifiers::SHIFT;
            }
            draw(vec![back]);
            draw(vec![]);
        }
        draw(vec![press(Key::Enter)]); // All subfolders
        draw(vec![release_enter()]);
        draw(vec![press(Key::Tab)]); // Max depth
        draw(vec![press(Key::Tab)]); // Include hidden files and folders
        draw(vec![press(Key::Enter)]);
        draw(vec![release_enter()]);
        draw(vec![press(Key::Tab)]);
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::FolderOptions {
                    depth: crate::Depth::Recursive,
                    include_hidden: true
                }
            )))
        );
    }

    #[test]
    fn tab_keeps_folder_controls_visible_in_a_short_window() {
        let ctx = Context::default();
        ctx.global_style_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        let mut draw =
            |events| compact_folder_frame(&ctx, &mut menu, egui::vec2(180., 150.), events);
        draw(vec![]);
        draw(vec![]);
        let tab = |back: bool| {
            [true, false]
                .map(|pressed| Event::Key {
                    key: Key::Tab,
                    pressed,
                    repeat: false,
                    physical_key: None,
                    modifiers: if back {
                        Modifiers::SHIFT
                    } else {
                        Modifiers::NONE
                    },
                })
                .into()
        };
        let visible = |out: &crate::test_ui::TestOutput, label| {
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == label && s.clip_rect.contains_rect(t.visual_bounding_rect()))), "clipped {label}");
        };
        draw(vec![Event::Text("4".into())]);
        // Shift+Tab settles one pass later, then the scroll offset takes effect.
        for (back, label) in [
            (false, "+"),
            (false, "Include hidden files and folders"),
            (false, "Choose Folder…"),
            (false, "Cancel"),
            (true, "Choose Folder…"),
            (true, "Include hidden files and folders"),
            (true, "+"),
            (true, "4"),
            (true, "−"),
            (true, "Max depth"),
            (true, "All subfolders"),
        ] {
            draw(tab(back));
            if back {
                draw(vec![]);
            }
            draw(vec![]);
            visible(&draw(vec![]), label);
        }
    }

    fn open_folder_dialog(ctx: &Context, size: egui::Vec2) -> Menu {
        let mut menu = Menu::default();
        menu.folder_options(ctx);
        compact_folder_frame(ctx, &mut menu, size, vec![]);
        compact_folder_frame(ctx, &mut menu, size, vec![]);
        menu
    }

    fn click_control(
        draw: &mut impl FnMut(Vec<Event>) -> crate::test_ui::TestOutput,
        pos: egui::Pos2,
    ) -> crate::test_ui::TestOutput {
        let [_, released] = [true, false].map(|pressed| {
            draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ])
        });
        released
    }

    #[test]
    fn folder_dialog_offers_two_accessible_choices_in_one_row() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            ctx.enable_accesskit();
            let size = egui::vec2(640., 400.);
            let mut menu = open_folder_dialog(&ctx, size);
            let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
            let out = draw(vec![]);
            let all = center(&out, "All subfolders").unwrap();
            let max = center(&out, "Max depth").unwrap();
            assert!(
                all.x < max.x && (all.y - max.y).abs() <= 2.,
                "{all:?} {max:?}"
            );
            out.assert_contrast(
                theme,
                &[
                    "Open Folder",
                    "The chosen folder is level 1",
                    "All subfolders",
                ],
            );
            out.assert_contrast(egui::Theme::Dark, &["Max depth"]);
            for (label, role) in [
                ("All subfolders", egui::Role::RadioButton),
                ("Max depth", egui::Role::RadioButton),
                ("Include hidden files and folders", egui::Role::CheckBox),
            ] {
                assert!(
                    out.platform_output
                        .accesskit_update
                        .as_ref()
                        .unwrap()
                        .nodes
                        .iter()
                        .any(|(_, node)| { node.label() == Some(label) && node.role() == role })
                );
            }
            let choose = center(&out, "Choose Folder…").unwrap();
            click_control(&mut draw, all);
            let unlimited = draw(vec![Event::PointerGone]);
            unlimited.assert_contrast(egui::Theme::Dark, &["All subfolders"]);
            unlimited.assert_contrast(theme, &["Max depth"]);
            assert_eq!(center(&unlimited, "Choose Folder…"), Some(choose));
        }
    }

    #[test]
    fn switching_back_to_max_depth_paints_and_announces_one_selection_on_release() {
        let ctx = Context::default();
        ctx.set_theme(egui::Theme::Light);
        ctx.enable_accesskit();
        let size = egui::vec2(640., 400.);
        let mut menu = open_folder_dialog(&ctx, size);
        let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
        let initial = draw(vec![]);
        click_control(&mut draw, center(&initial, "All subfolders").unwrap());
        let release = click_control(&mut draw, center(&initial, "Max depth").unwrap());
        let selected: Vec<_> = release
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == egui::Role::RadioButton
                    && node.toggled() == Some(egui::accesskit::Toggled::True)
            })
            .filter_map(|(_, node)| node.label())
            .collect();
        assert_eq!(selected, ["Max depth"]);
        release.assert_contrast(egui::Theme::Light, &["All subfolders"]);
        release.assert_contrast(egui::Theme::Dark, &["Max depth"]);
    }

    #[test]
    fn unlimited_depth_protects_the_saved_limit_from_accessibility_edits() {
        use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
        let ctx = Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(640., 400.);
        let mut menu = open_folder_dialog(&ctx, size);
        let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
        let initial = draw(vec![]);
        let unlimited = click_control(&mut draw, center(&initial, "All subfolders").unwrap());
        let (id, field) = unlimited
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Maximum depth"))
            .unwrap();
        let edit = Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: Some(ActionData::Value("7".into())),
        });
        draw(vec![edit.clone()]);
        let limited = click_control(&mut draw, center(&initial, "Max depth").unwrap());
        assert!(center(&limited, "1").is_some());
        assert!(!field.supports_action(Action::SetValue));
        assert!(center(&draw(vec![edit]), "7").is_some());
    }

    #[test]
    fn folder_dialog_centers_a_high_contrast_selected_number_between_step_buttons() {
        for (theme, blue) in [
            (egui::Theme::Light, egui::Color32::from_rgb(8, 103, 220)),
            (egui::Theme::Dark, egui::Color32::from_rgb(18, 101, 206)),
        ] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let size = egui::vec2(640., 400.);
            let mut menu = open_folder_dialog(&ctx, size);
            let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
            let out = draw(vec![]);
            let minus = center(&out, "−").unwrap();
            let plus = center(&out, "+").unwrap();
            let number = center(&out, "1").unwrap();
            assert!((number.x - size.x / 2.).abs() <= 1., "{number:?}");
            assert!(number.distance(minus.lerp(plus, 0.5)) <= 2.);
            // Selection colors are baked into the text mesh, not the label style.
            let row = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "1" => {
                        Some(&t.galley.rows[0].visuals)
                    }
                    _ => None,
                })
                .unwrap();
            assert!(
                row.mesh.vertices[row.glyph_vertex_range.clone()]
                    .iter()
                    .all(|v| v.color == egui::Color32::WHITE)
            );
            assert!(row.mesh.vertices.iter().any(|v| v.color == blue));
            for (pos, expected) in [(plus, "2"), (minus, "1")] {
                click_control(&mut draw, pos);
                assert!(center(&draw(vec![]), expected).is_some());
            }
        }
    }

    #[test]
    fn folder_dialog_places_cancel_beside_choose_and_stacks_them_in_narrow_windows() {
        // Raising the panel inset as the window grows must not re-stack the controls.
        for width in [180., 259., 260., 266., 640.] {
            let ctx = Context::default();
            let size = egui::vec2(width, 340.);
            let mut menu = open_folder_dialog(&ctx, size);
            let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
            let out = draw(vec![]);
            let button = |label| {
                let pos = center(&out, label).unwrap();
                out.shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect.contains(pos) && s.clip_rect.contains_rect(r.rect) =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .min_by(|a, b| a.area().total_cmp(&b.area()))
                    .unwrap()
            };
            let choose = button("Choose Folder…");
            let cancel = button("Cancel");
            for (label, rect) in [("Choose Folder…", choose), ("Cancel", cancel)] {
                assert_eq!(rect.height(), 32.);
                assert!(
                    rect.center().distance(center(&out, label).unwrap()) <= 2.,
                    "{label} {rect:?} {:?}",
                    center(&out, label)
                );
            }
            let all = center(&out, "All subfolders").unwrap();
            let max = center(&out, "Max depth").unwrap();
            if width >= 259. {
                assert!((all.y - max.y).abs() <= 2., "stacked at {width}");
                assert!(cancel.right() < choose.left());
                assert_eq!(cancel.y_range(), choose.y_range());
            } else {
                assert!(all.y < max.y);
                assert_eq!(cancel.x_range(), choose.x_range());
                assert!(choose.bottom() < cancel.top());
            }
            click_control(&mut draw, cancel.center());
            assert!(!menu.is_open());
        }
    }

    #[test]
    fn narrow_folder_dialog_keeps_every_digit_of_the_maximum_visible_after_tab() {
        let ctx = Context::default();
        let size = egui::vec2(150., 300.);
        let mut menu = open_folder_dialog(&ctx, size);
        let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
        let max = "4294967295";
        draw(vec![Event::Text(max.into())]);
        draw(vec![press(Key::Tab)]);
        let out = draw(vec![]);
        let (clip, digits) = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == max => {
                    Some((s.clip_rect, t.visual_bounding_rect()))
                }
                _ => None,
            })
            .unwrap();
        assert!(clip.contains_rect(digits), "{digits:?} clipped by {clip:?}");
        assert!(digits.left() > center(&out, "−").unwrap().x);
        assert!(digits.right() < center(&out, "+").unwrap().x);
    }

    #[test]
    fn folder_dialog_keeps_the_stepper_together_and_marks_a_valid_choice() {
        for (theme, blue) in [
            (egui::Theme::Light, egui::Color32::from_rgb(8, 103, 220)),
            (egui::Theme::Dark, egui::Color32::from_rgb(18, 101, 206)),
        ] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let mut menu = Menu::default();
            menu.add_folder_options(&ctx);
            let mut draw =
                |events| compact_folder_frame(&ctx, &mut menu, egui::vec2(150., 300.), events);
            draw(vec![]);
            draw(vec![]);
            let out = draw(vec![]);
            let minus = center(&out, "−").unwrap();
            let plus = center(&out, "+").unwrap();
            assert!(
                minus.x < plus.x && (minus.y - plus.y).abs() < 3.,
                "{minus:?} {plus:?}"
            );
            let enabled = |out: &crate::test_ui::TestOutput| {
                let pos = center(out, "Choose Folder…").unwrap();
                out.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Rect(r)
                    if r.rect.contains(pos) && r.fill == blue && s.clip_rect.contains_rect(r.rect))
                })
            };
            assert!(enabled(&out));
            out.assert_contrast(egui::Theme::Dark, &["Choose Folder…"]);
            out.assert_contrast(egui::Theme::Dark, &["Max depth"]);
            out.assert_contrast(theme, &["All subfolders", "Cancel", "−", "+"]);
            let invalid = draw(vec![Event::Text("0".into())]);
            assert!(!enabled(&invalid));
            invalid.assert_contrast(theme, &["Choose Folder…"]);
            assert!(center(&invalid, "Enter a whole number from 1 to 4,294,967,295.").is_some());
        }
    }

    #[test]
    fn compact_folder_actions_separate_hover_press_and_keyboard_focus() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let size = egui::vec2(180., 340.);
            let mut menu = open_folder_dialog(&ctx, size);
            let mut draw = |events| compact_folder_frame(&ctx, &mut menu, size, events);
            draw(vec![Event::Text("2".into())]);
            let idle = draw(vec![]);
            let button = |out: &crate::test_ui::TestOutput, label| {
                let pos = center(out, label).unwrap();
                out.shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect.contains(pos) && r.fill != egui::Color32::TRANSPARENT =>
                        {
                            Some(r.fill)
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            for label in ["Cancel", "−", "+"] {
                let hover = draw(vec![Event::PointerMoved(center(&idle, label).unwrap())]);
                let fill = button(&hover, label);
                assert_ne!(fill, button(&idle, label), "{label}");
                assert!(fill.r().abs_diff(fill.b()) < 10, "{fill:?}");
                hover.assert_contrast(theme, &[label]);
            }
            let choose = "Choose Folder…";
            let pos = center(&idle, choose).unwrap();
            let hover = draw(vec![Event::PointerMoved(pos)]);
            let blue = button(&hover, choose);
            assert_ne!(blue, button(&idle, choose));
            assert!(blue.b() > blue.r());
            hover.assert_contrast(egui::Theme::Dark, &[choose]);
            for (target, other) in [("+", choose), (choose, "+")] {
                if target == choose {
                    draw(vec![press(Key::Tab)]); // Include hidden files and folders
                }
                let frame = draw(vec![press(Key::Tab)]);
                let outlined = |name| {
                    let center = center(&frame, name).unwrap();
                    frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                        if r.rect.contains(center) && r.stroke.width >= 2. && s.clip_rect.contains_rect(r.rect)))
                };
                assert!(outlined(target), "missing focus on {target}");
                assert!(!outlined(other), "stale focus on {other}");
            }
            let pressed = draw(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
            assert!(button(&pressed, choose).b() < blue.b());
            pressed.assert_contrast(egui::Theme::Dark, &[choose]);
        }
    }

    #[test]
    fn folder_dialog_can_be_changed_by_keyboard_before_choosing() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        let mut draw = |events| {
            let mut action = None;
            let output = ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(180., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            (output, action)
        };
        draw(vec![]);
        let output = draw(vec![]).0;
        assert!(
            output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Maximum depth"))
        );
        for label in [
            "Max depth",
            "The chosen folder is level 1",
            "Choose Folder…",
            "Cancel",
        ] {
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label && s.clip_rect.contains_rect(t.visual_bounding_rect()))), "missing {label}");
        }
        draw(vec![Event::Text("7".into())]);
        for key in [Key::Tab, Key::Tab, Key::Space, Key::Tab] {
            assert_eq!(draw(vec![press(key)]).1, None);
        }
        assert_eq!(
            draw(vec![press(Key::Enter)]).1,
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::FolderOptions {
                    depth: crate::Depth::Limited(7),
                    include_hidden: true
                }
            )))
        );
    }

    #[test]
    fn live_updates_is_clickable_before_and_after_opening_an_image() {
        for empty in [true, false] {
            assert_eq!(
                click_option("Options", "Live Updates", empty, true, 540.),
                Some(Action::ToggleLiveUpdates)
            );
        }
    }

    #[test]
    fn overlapping_options_cover_the_parent_and_receive_the_click() {
        assert_eq!(
            click_option("Options", "Show File Info", false, true, 146.),
            Some(Action::ToggleFileInfo)
        );
    }

    #[test]
    fn right_click_on_an_inactive_window_keeps_history_options_clickable() {
        for empty in [true, false] {
            assert_eq!(
                click_option("Options", "Clear Recent Images", empty, false, 540.),
                Some(Action::ClearHistory)
            );
            assert_eq!(
                click_option("Options", "Remember Recent Images", empty, false, 540.),
                Some(Action::ToggleHistory)
            );
        }
    }

    #[test]
    fn background_flips_at_the_edge_and_keeps_choices_readable() {
        for width in [540., 440., 146.] {
            assert_eq!(
                click_option("Background", "Transparent", false, true, width),
                Some(Action::SetBackground(Background::Transparent))
            );
        }
        assert_eq!(
            click_option("Background", "Custom Color…", false, true, 600.),
            Some(Action::CustomColor)
        );
    }

    fn click_option(
        parent: &str,
        label: &str,
        empty: bool,
        focused: bool,
        width: f32,
    ) -> Option<Action> {
        let ctx = Context::default();
        let mut menu = Menu {
            can_add: !empty,
            can_reopen_tab: !empty,
            ..Default::default()
        };
        let mut draw = |events| {
            let mut action = None;
            let output = ctx.test_pass(
                RawInput {
                    focused,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 430.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    action = menu.show_with_history(
                        ctx,
                        true,
                        true,
                        false,
                        if empty {
                            Mode::Empty
                        } else {
                            Mode::Image(Sort::Original)
                        },
                        Default::default(),
                    )
                },
            );
            (output, action)
        };
        let label_center = |output: crate::test_ui::TestOutput, label| {
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let mut click = open();
        if width == 540.
            && let Event::PointerButton { pos, .. } = &mut click
        {
            pos.x = width - 5.;
        }
        let opened = draw(vec![click]).0;
        if !focused {
            assert!(
                opened.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .contains(&egui::ViewportCommand::Focus)
            );
        }
        draw(vec![]);
        let output = draw(vec![]).0;
        assert!(label_center(draw(vec![]).0, label).is_none());
        let options = label_center(output, parent).unwrap();
        draw(vec![Event::PointerMoved(options), button(options, true)]);
        assert_eq!(draw(vec![button(options, false)]).1, None);
        draw(vec![]);
        let output = draw(vec![]).0;
        if parent == "Open" {
            let entries: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with("Open ") => {
                        Some(t.galley.text())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(entries, ["Open File", "Open Folder…"]);
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if matches!(t.galley.text(), "Shift+⌘O" | "Ctrl+Shift+O")))
            );
            let hint = if cfg!(target_os = "macos") {
                "⌘O"
            } else {
                "Ctrl+O"
            };
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == hint && s.clip_rect.contains_rect(t.visual_bounding_rect())
                && ctx.fonts_mut(|f| f.has_glyphs(&t.galley.job.sections[0].format.font_id, hint)))));
        }
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(text)
                    if matches!(
                        text.galley.text(),
                        "Open File"
                            | "Open Folder…"
                            | "Add Files…"
                            | "Add Folders…"
                            | "Show File Info"
                            | "Live Updates"
                            | "Auto"
                            | "Dark"
                            | "Light"
                            | "Remember Recent Images"
                            | "Clear Recent Images"
                            | "Black"
                            | "White"
                            | "Checkerboard"
                            | "Transparent"
                            | "Custom Color…"
                            | "Original order"
                            | "Name"
                            | "Newest first"
                            | "Oldest first"
                            | "Shuffle"
                    ) =>
                {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            labels.len(),
            if matches!(parent, "Background" | "Sort by") {
                5
            } else if parent == "Open" && empty {
                2
            } else if parent == "Open" {
                4
            } else {
                6 + usize::from(!empty)
            }
        );
        assert!(
            labels
                .iter()
                .all(|r| (r.left() - labels[0].left()).abs() <= 1.
                    && r.left() >= 0.
                    && r.right() <= width),
            "{labels:?}"
        );
        assert!(
            labels
                .windows(2)
                .all(|pair| pair[0].bottom() <= pair[1].top()),
            "{labels:?}"
        );
        if parent == "Background" && width >= 440. {
            let origin = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == parent => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap();
            assert!((labels[0].center().y - origin.center().y).abs() < 12.);
            if width == 540. {
                assert!(labels.iter().all(|l| l.right() < origin.left()));
            } else {
                assert!(labels[0].left() > origin.right());
            }
        }
        let target = label_center(output, label).unwrap();
        if width == 146. {
            // In a narrow window the submenu covers commands behind the choice.
            fn covers(shape: &egui::Shape, point: egui::Pos2) -> bool {
                match shape {
                    egui::Shape::Vec(shapes) => shapes.iter().any(|s| covers(s, point)),
                    egui::Shape::Rect(r) => {
                        r.rect.contains(point) && r.fill.is_opaque() && r.rect.height() > 50.
                    }
                    _ => false,
                }
            }
            assert!(
                draw(vec![])
                    .0
                    .shapes
                    .iter()
                    .any(|s| covers(&s.shape, target))
            );
        }
        draw(vec![Event::PointerMoved(target), button(target, true)]);
        draw(vec![button(target, false)]).1
    }

    #[test]
    fn dismissal_returns_input_to_the_image() {
        for event in [
            Event::WindowFocused(false),
            press(Key::Escape),
            Event::PointerButton {
                pos: pos2(5., 5.),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            frame(&ctx, &mut menu, open());
            assert_eq!(frame(&ctx, &mut menu, event), None);
            let _ = ctx.test_pass(
                RawInput {
                    events: vec![press(Key::ArrowRight)],
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(menu.show(ctx, false), None);
                    assert!(ctx.input(|i| i.key_pressed(Key::ArrowRight)));
                },
            );
        }
    }
    #[test]
    fn click_first_item_in_small_window_after_opening_near_corner() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let pos = pos2(45., 15.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut action = None;
        for event in [
            open(),
            Event::PointerButton {
                pos: pos2(100., 100.),
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::PointerMoved(pos),
            button(true),
            button(false),
            press(Key::Enter),
        ] {
            let _ = ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_max(pos2(0., 0.), pos2(190., 110.))),
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    action = menu.show(ctx, false);
                },
            );
        }
        assert_eq!(action, Some(Action::Pick(crate::empty::Action::File)));
    }

    #[test]
    fn wheel_after_dismissal_uses_latest_pointer_or_center_if_gone() {
        use egui::{Rect, vec2};
        let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 300.));
        let cursor = pos2(350., 225.);
        for gone in [false, true] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut view = crate::view::View::default();
            let mut frame = |event| {
                let mut target = Rect::NOTHING;
                let _ = ctx.test_pass(
                    RawInput {
                        screen_rect: Some(window),
                        events: vec![event],
                        ..Default::default()
                    },
                    |ctx| {
                        assert_eq!(menu.show(ctx, false), None);
                        target =
                            ctx.input(|i| view.update(vec2(800., 600.), window, 1., &i.events));
                    },
                );
                target
            };
            frame(Event::PointerMoved(pos2(100., 100.)));
            let before = frame(press(Key::Num1));
            frame(open());
            assert_eq!(frame(Event::PointerMoved(cursor)), before);
            if gone {
                frame(Event::PointerGone);
                assert_eq!(frame(press(Key::Escape)), before);
            } else {
                assert_eq!(
                    frame(Event::PointerButton {
                        pos: cursor,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE
                    }),
                    before
                );
            }
            let after = frame(Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                modifiers: Modifiers::NONE,
            });
            let anchor = if gone { window.center() } else { cursor };
            assert!(after.width() > before.width());
            assert_eq!(after.min + (anchor - before.min) * 1.25, anchor);
        }
    }

    #[test]
    fn compact_about_keeps_keyboard_close_visible_in_both_themes() {
        for (theme, gray, focus, hover) in [
            (egui::Theme::Light, 246, [0, 95, 190], [230, 230, 233]),
            (egui::Theme::Dark, 32, [130, 195, 255], [64, 64, 68]),
        ] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            ctx.global_style_mut(|s| s.animation_time = 0.);
            let mut menu = Menu::default();
            menu.open_about(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(230., 170.));
            let mut draw = |events| {
                ctx.test_pass(
                    RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        menu.show(ctx, false);
                    },
                )
            };
            draw(vec![]);
            draw(vec![]);
            let output = draw(vec![]);
            assert!(output.shapes.iter().any(|s| {
                let egui::Shape::Vec(group) = &s.shape else {
                    return false;
                };
                group.iter().any(|shape| {
                    matches!(shape, egui::Shape::Rect(r)
                    if r.fill == egui::Color32::from_gray(gray)
                        && r.rect.contains(screen.center()) && screen.contains_rect(r.rect))
                })
            }));
            for _ in 0..10 {
                draw(vec![press(Key::Tab)]);
                // Allow the scroll animation to settle after each focus change.
                for _ in 0..20 {
                    draw(vec![]);
                }
                let output = draw(vec![]);
                let Some(control) = ctx
                    .memory(|m| m.focused())
                    .and_then(|id| ctx.read_response(id))
                else {
                    continue;
                };
                if output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.text() == "Close" && control.rect.contains(t.visual_bounding_rect().center())
                    && s.clip_rect.contains_rect(t.visual_bounding_rect()))) {
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Rect(r) if r.rect.contains(control.rect.center())
                        && r.stroke.color.to_array()[..3] == focus && r.stroke.width >= 2.)));
                    let hovered = draw(vec![Event::PointerMoved(control.rect.center())]);
                    assert!(hovered.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Rect(r) if r.rect == control.rect
                        && r.fill.to_array()[..3] == hover)));
                    draw(vec![press(Key::Enter)]);
                    break;
                }
            }
            assert!(!menu.is_open(), "Close must be reachable by keyboard");
        }
    }

    #[test]
    fn about_shows_credits_copies_contact_and_opens_project_links() {
        let _guard = crate::clipboard::COPY_TEST.lock().unwrap();
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.open_about(&ctx);
        let mut draw = |events| {
            ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520., 560.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert!(matches!(
                        menu.show(ctx, false),
                        None | Some(Action::AboutClosed)
                    ));
                    assert!(
                        ctx.input(|i| i.events.iter().all(|e| matches!(e, Event::PointerMoved(_))))
                    );
                },
            )
        };
        draw(vec![]);
        draw(vec![press(Key::R)]);
        let output = draw(vec![]);
        let text = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.text() == label
                            && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
                    {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        text("PureViewer");
        let commit = env!("PUREVIEWER_COMMIT");
        if commit.is_empty() {
            text(&format!("Version {}", env!("PUREVIEWER_VERSION")));
        } else {
            text(&format!("Version {} (", env!("CARGO_PKG_VERSION")));
            text(")");
        }
        text("A fast, lightweight image viewer.");
        text("Developed by");
        text("Andres Eloy Rivera Garcia");
        let mut click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(vec![Event::PointerMoved(pos), button(true)]);
            draw(vec![button(false)]).platform_output.commands.clone()
        };
        assert!(
            click(text("me@4ndrs.dev"))
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "me@4ndrs.dev"))
        );
        if !commit.is_empty() {
            let url = format!("https://github.com/4ndrs/pureviewer/commit/{commit}");
            assert!(click(text(&commit[..7])).iter().any(|command| {
                matches!(command, egui::OutputCommand::OpenUrl(link) if link.url == url)
            }));
        }
        for (label, url) in [
            (
                "PureViewer contributors",
                "https://github.com/4ndrs/pureviewer/graphs/contributors",
            ),
            ("GitHub", "https://github.com/4ndrs/pureviewer"),
            (
                "Report an issue",
                "https://github.com/4ndrs/pureviewer/issues/new/choose",
            ),
            (
                "GPL-3.0-or-later",
                "https://www.gnu.org/licenses/gpl-3.0.html",
            ),
        ] {
            assert!(
                click(text(label)).iter().any(|command| {
                    matches!(command, egui::OutputCommand::OpenUrl(link) if link.url == url)
                }),
                "{label}"
            );
        }
        click(text("Close"));
        let _ = ctx.test_pass(
            RawInput {
                events: vec![press(Key::ArrowRight)],
                ..Default::default()
            },
            |ctx| {
                menu.show(ctx, false);
                assert!(ctx.input(|i| i.key_pressed(Key::ArrowRight)));
            },
        );
    }
    #[test]
    fn animation_shortcuts_and_context_menu_leave_navigation_alone() {
        use crate::animation::Command;
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |event| {
            let mut action = None;
            let _ = ctx.test_pass(
                egui::RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    action = menu.show_with_history(
                        ctx,
                        false,
                        true,
                        false,
                        Mode::Animated(Sort::Original, true),
                        Default::default(),
                    );
                    if action.is_none() && !menu.is_open() {
                        animation_shortcuts(ctx, false, |command| {
                            action = Some(Action::Animation(command))
                        });
                    }
                },
            );
            action
        };
        for (key, cmd) in [
            (Key::Home, Command::Restart),
            (Key::Space, Command::Toggle),
            (Key::Comma, Command::Step(Direction::Back)),
            (Key::Period, Command::Step(Direction::Forward)),
        ] {
            assert_eq!(draw(press(key)), Some(Action::Animation(cmd)));
            if matches!(key, Key::Home | Key::Space) {
                assert_eq!(draw(press(key)), None);
            }
        }
        assert_eq!(draw(press(Key::ArrowRight)), None);
        assert_eq!(draw(press(Key::Enter)), None);
        assert_eq!(draw(open()), None);
        assert_eq!(draw(press(Key::ArrowDown)), None);
        assert_eq!(
            draw(press(Key::Enter)),
            Some(Action::Animation(Command::Toggle))
        );
    }
}
