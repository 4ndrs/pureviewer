use crate::animation::{Command, Direction};
mod about;
mod folder;
use pureviewer::{discovery::Sort, preferences::Background};

#[derive(Clone, Copy, Debug, PartialEq, Hash)]
enum Submenu {
    Open,
    Sort,
    Background,
    Options,
}

#[derive(Clone, Copy)]
enum Entry {
    Run(Action),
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
    Collection(Sort, bool),
}

#[derive(Default)]
pub struct Menu {
    pin: Option<Pin>,
    pin_row: bool,
    pub updates_paused: bool,
    position: Option<egui::Pos2>,
    pub previous_focus: Option<egui::Id>,
    selected: usize,
    submenu: Option<Submenu>,
    option_selected: usize,
    about: Option<about::About>,
    folders: Option<folder::Options>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Pick(crate::empty::Action),
    FolderOptions,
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
    ToggleHistory,
    ClearHistory,
    CopyImage,
    Settings,
    About,
    Close,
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
        for event in &i.events {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            let direction = match key {
                Key::Comma => Direction::Back,
                Key::Period => Direction::Forward,
                Key::Space if *pressed && !repeat && modifiers.is_none() => {
                    apply(Command::Toggle);
                    continue;
                }
                Key::Home if *pressed && !repeat && modifiers.is_none() => {
                    apply(Command::Restart);
                    continue;
                }
                _ => continue,
            };
            apply(if !pressed || !modifiers.is_none() {
                Command::Release(direction)
            } else if *repeat {
                Command::Repeat(direction)
            } else {
                Command::Step(direction)
            });
        }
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

fn shortcuts_allowed(ctx: &Context) -> bool {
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

impl Menu {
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

    pub fn is_open(&self) -> bool {
        self.position.is_some() || self.about.is_some() || self.folders.is_some()
    }

    pub fn folder_options(&mut self, ctx: &Context) {
        self.folders = Some(folder::Options::default());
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
        if let Some(options) = &mut self.folders {
            let result = options.show(ctx);
            ctx.input_mut(|i| {
                i.events.retain(pointer_tracking);
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            });
            let choice = match result {
                folder::Outcome::Open => return None,
                folder::Outcome::Cancel => None,
                folder::Outcome::Choose(depth) => Some(Action::Pick(crate::empty::Action::Folder(
                    crate::FolderOptions {
                        depth,
                        include_hidden: options.include_hidden,
                    },
                ))),
            };
            self.folders = None;
            ctx.request_repaint();
            return choice;
        }
        if let Some(about) = &self.about {
            if !about.show(ctx) {
                self.about = None;
                ctx.request_repaint();
            }
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            return None;
        }
        let crate::background::Settings {
            current,
            custom,
            local,
        } = background;
        let empty = matches!(mode, Mode::Error | Mode::Empty | Mode::Collection(..));
        let sort = match mode {
            Mode::Error | Mode::Empty => Sort::Original,
            Mode::Animated(sort, _) | Mode::Image(sort) | Mode::Collection(sort, _) => sort,
        };
        let items = [
            (
                Entry::Run(Action::Animation(Command::Toggle)),
                if matches!(mode, Mode::Animated(_, true)) {
                    "Pause"
                } else {
                    "Resume"
                },
                "Space",
                true,
            ),
            (
                Entry::Run(Action::Animation(Command::Restart)),
                "Restart",
                "Home",
                false,
            ),
            (
                Entry::Run(Action::Rotate(Turn::Left)),
                "Rotate Left",
                "Shift+R",
                true,
            ),
            (
                Entry::Run(Action::Rotate(Turn::Right)),
                "Rotate Right",
                "R",
                false,
            ),
            (Entry::Run(Action::Fit), "Fit to Window", "0", true),
            (Entry::Run(Action::Actual), "Actual Size", "1", false),
            (Entry::Run(Action::Fullscreen), "Fullscreen", "F", false),
            (
                Entry::Open(Submenu::Background),
                if local {
                    "Background (This Window)"
                } else {
                    "Background"
                },
                "▶",
                true,
            ),
            (Entry::Open(Submenu::Sort), "Sort by", "▶", false),
            (Entry::Open(Submenu::Options), "Options", "▶", false),
            (Entry::Run(Action::About), "About PureViewer", "", true),
            (Entry::Run(Action::Close), "Close", "Q", true),
        ];
        let items = match mode {
            Mode::Animated(..) => &items[..],
            Mode::Image(_) => &items[2..],
            Mode::Collection(..) => &items[8..9],
            Mode::Error | Mode::Empty if can_refresh => &[],
            Mode::Error | Mode::Empty => &items[9..],
        };

        let compact_options = matches!(mode, Mode::Collection(..))
            || matches!(mode, Mode::Empty | Mode::Error) && can_refresh;
        let opening = secondary_press(ctx);
        if self.position.is_none() || opening.is_some() {
            // Reserve the same rows throughout an open menu, including
            // while the compositor rechecks the viewer's eligibility.
            self.pin_row = self.pin.is_some();
        }
        let mut options = [
            (
                Action::ToggleFileInfo,
                "Show File Info",
                Some(show_file_info),
            ),
            (
                Action::ToggleLiveUpdates,
                "Live Updates",
                Some(!self.updates_paused),
            ),
            (
                Action::ToggleHistory,
                "Remember Recent Images",
                Some(history_enabled),
            ),
            (Action::ClearHistory, "Clear Recent Images", None),
            (
                Action::TogglePin,
                if cfg!(target_os = "macos") {
                    "Always on Top"
                } else {
                    "Pin Across Workspaces"
                },
                self.pin.map(|pin| pin.checked),
            ),
        ];
        let regular_count = options.len() - 1;
        if self.pin_row {
            // Keep Pin first in gallery and empty tabs when supported.
            options[1..].rotate_right(1);
        }
        let options = if compact_options {
            &options[1..2 + usize::from(self.pin_row)]
        } else {
            &options[usize::from(empty)..regular_count + usize::from(self.pin_row)]
        };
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
        let order = |method, label| (Action::Sort(method), label, Some(sort == method));
        let orders = [
            order(Sort::Original, "Original order"),
            order(Sort::Name, "Name"),
            order(Sort::Newest, "Newest first"),
            order(Sort::Oldest, "Oldest first"),
            order(Sort::Shuffle, "Shuffle"),
            (Action::Reshuffle, "Reshuffle", None),
        ];
        let orders = if sort == Sort::Shuffle {
            &orders[..]
        } else {
            &orders[..5]
        };
        let open = [
            (Action::Pick(crate::empty::Action::File), "Open File", None),
            (
                Action::Pick(crate::empty::Action::Folder(crate::Depth::Shallow.into())),
                "Open Folder",
                None,
            ),
            (Action::FolderOptions, "Open Folder Options…", None),
        ];
        let choices = |submenu| match submenu {
            Submenu::Open => &open[..],
            Submenu::Sort => orders,
            Submenu::Background => &backgrounds[..],
            Submenu::Options => options,
        };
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
            self.selected = 0;
            self.submenu = None;
            self.option_selected = 0;
        }
        let Some(pos) = self.position else {
            return (!empty && shortcut(ctx, Key::I)).then_some(Action::ToggleFileInfo);
        };
        let mut items = items.to_vec();
        let copy = (Entry::Run(Action::CopyImage), "Copy Image", "", true);
        match mode {
            Mode::Image(_) => items.insert(8, copy),
            Mode::Collection(_, true) => items.push(copy),
            _ => {}
        }
        let settings = (
            Entry::Run(Action::Settings),
            "Settings…",
            if cfg!(target_os = "macos") {
                "⌘,"
            } else {
                "Ctrl+,"
            },
            false,
        );
        let before_about = items
            .iter()
            .position(|row| matches!(row.0, Entry::Run(Action::About)));
        items.insert(before_about.unwrap_or(items.len()), settings);
        let refresh = (Entry::Run(Action::Refresh), "Refresh", "F5", false);
        match mode {
            Mode::Error | Mode::Empty if can_refresh => items.insert(0, refresh),
            Mode::Collection(..) if can_refresh => items.push(refresh),
            Mode::Image(_) | Mode::Animated(..) if can_refresh => {
                let about = items.len() - 2;
                items.insert(about, refresh);
            }
            _ => {}
        }
        if compact_options {
            items.push((Entry::Open(Submenu::Options), "Options", "▶", true));
        }
        if !matches!(mode, Mode::Empty) {
            items.insert(0, (Entry::Open(Submenu::Open), "Open", "▶", false));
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
                    if let Some(submenu) = self.submenu {
                        let options = choices(submenu);
                        self.option_selected = self.option_selected.min(options.len() - 1);
                        match key {
                            Key::Escape | Key::ArrowLeft => self.submenu = None,
                            Key::ArrowUp => {
                                self.option_selected =
                                    (self.option_selected + options.len() - 1) % options.len();
                            }
                            Key::ArrowDown => {
                                self.option_selected = (self.option_selected + 1) % options.len();
                            }
                            Key::Enter => action = Some(options[self.option_selected].0),
                            _ => continue,
                        }
                        moved = true;
                        break;
                    }
                    match key {
                        Key::ArrowUp => {
                            self.selected = (self.selected + items.len() - 1) % items.len()
                        }
                        Key::ArrowDown => self.selected = (self.selected + 1) % items.len(),
                        Key::Enter | Key::ArrowRight => {
                            match items[self.selected].0 {
                                Entry::Open(submenu) => {
                                    self.submenu = Some(submenu);
                                    self.option_selected = 0;
                                }
                                Entry::Run(command) if *key == Key::Enter => action = Some(command),
                                _ => continue,
                            }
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
        let size = (ctx.content_rect().size() - egui::Vec2::splat(16.)).max(egui::Vec2::splat(1.));
        let mut anchor = None;
        let viewport = ctx.viewport_id();
        let area = egui::Area::new(egui::Id::unique(("viewer menu", viewport)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let menu_width = if local && !empty { 216. } else { 172. };
                    ui.set_width(size.x.min(menu_width));
                    // Area remembers its previous size, even after the window grows.
                    ui.set_max_height(size.y);
                    let mut menu_scroll_area = egui::ScrollArea::vertical();
                    if opening.is_some() {
                        menu_scroll_area = menu_scroll_area.vertical_scroll_offset(0.);
                    }
                    menu_scroll_area.min_scrolled_height(1.).show(ui, |ui| {
                        for (n, (item, label, shortcut, separator)) in
                            items.iter().copied().enumerate()
                        {
                            if n > 0 && separator {
                                ui.separator();
                            }
                            let selected = n == self.selected;
                            let size = egui::vec2(ui.available_width(), 22.);
                            let button = if shortcut.is_empty() {
                                egui::Button::new(label).wrap()
                            } else if ui.available_width() < 130.
                                || (local
                                    && matches!(item, Entry::Open(Submenu::Background))
                                    && ui.available_width() < menu_width)
                            {
                                egui::Button::new(format!("{label} ({shortcut})")).wrap()
                            } else {
                                egui::Button::new(label).shortcut_text(shortcut)
                            };
                            let response = ui.add(button.selected(selected).min_size(size));
                            if response.hovered()
                                && self.submenu.is_none()
                                && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                            {
                                self.selected = n;
                            }
                            if moved && selected {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                match item {
                                    Entry::Open(submenu) => {
                                        self.selected = n;
                                        self.submenu =
                                            (self.submenu != Some(submenu)).then_some(submenu);
                                        self.option_selected = 0;
                                    }
                                    Entry::Run(command) => action = Some(command),
                                }
                            }
                            if let Entry::Open(submenu) = item
                                && self.submenu == Some(submenu)
                            {
                                anchor = Some(response.rect);
                            }
                        }
                    });
                });
            });
        let mut submenu_rect = None;
        if let Some(kind) = self.submenu
            && let Some(anchor) = anchor
        {
            let options = choices(kind);
            let parent = area.response.rect;
            let right = ctx.content_rect().right() - parent.right();
            let left = parent.left() - ctx.content_rect().left();
            // Wrap on the roomier side before allowing overlap in tiny windows.
            let max_width = match kind {
                Submenu::Options if self.pin_row => 225.,
                Submenu::Open => 195.,
                _ => 172.,
            };
            let width = size.x.min((right.max(left) - 16.).clamp(130., max_width));
            let popup_left = if right >= width + 16. || right >= left {
                parent.right()
            } else {
                parent.left() - width - 16.
            };
            let submenu = egui::Area::new(egui::Id::unique(("viewer submenu", viewport, kind)))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(popup_left, anchor.top()))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(width);
                        ui.set_max_height(size.y);
                        egui::ScrollArea::vertical()
                            .min_scrolled_height(1.)
                            .show(ui, |ui| {
                                for (index, (choice, label, check)) in
                                    options.iter().copied().enumerate()
                                {
                                    let selected = self.option_selected == index;
                                    let response = choice_row(
                                        ui, kind, choice, label, check, selected, custom,
                                    );
                                    if response.hovered()
                                        && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                                    {
                                        self.option_selected = index;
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
        if dismiss || (action == Some(Action::TogglePin) && self.pin.is_none()) {
            action = None;
        }
        if dismiss || action.is_some() {
            self.position = None;
            self.submenu = None;
            ctx.request_repaint();
        }
        action
    }
}

fn checkbox(
    ui: &mut egui::Ui,
    label: &str,
    state: Option<bool>,
    selected: bool,
    pin: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let mut checked = state.unwrap_or(false);
        if state.is_none() {
            ui.disable();
        }
        if selected {
            ui.visuals_mut().widgets.inactive.bg_fill = ui.visuals().selection.bg_fill;
        }
        let mut atoms = egui::Atoms::new(label);
        let compact = pin && ui.available_width() < 160.;
        if !compact {
            atoms.push_right(egui::Atom::grow());
        }
        if pin {
            let hint = egui::RichText::new("Shift+T").weak();
            atoms.push_right(if compact { hint.small() } else { hint });
        }
        ui.add_sized(
            [ui.available_width(), 22.],
            egui::Checkbox::new(&mut checked, atoms).indeterminate(state.is_none()),
        )
    })
    .inner
}

fn choice_row(
    ui: &mut egui::Ui,
    kind: Submenu,
    choice: Action,
    label: &str,
    check: Option<bool>,
    selected: bool,
    custom: [u8; 3],
) -> egui::Response {
    if kind == Submenu::Open {
        let shortcut = match (choice, cfg!(target_os = "macos")) {
            (Action::Pick(crate::empty::Action::File), true) => "⌘O",
            (Action::Pick(crate::empty::Action::Folder(_)), true) => "Shift+⌘O",
            (Action::Pick(crate::empty::Action::File), false) => "Ctrl+O",
            (Action::Pick(crate::empty::Action::Folder(_)), false) => "Ctrl+Shift+O",
            _ => "",
        };
        let button = if shortcut.is_empty() {
            egui::Button::new(label).wrap()
        } else if ui.available_width() < 175. {
            egui::Button::new(format!("{label} ({shortcut})")).wrap()
        } else {
            egui::Button::new(label).shortcut_text(shortcut)
        };
        return ui.add(
            button
                .selected(selected)
                .min_size(egui::vec2(ui.available_width(), 22.)),
        );
    }
    if kind == Submenu::Options && choice != Action::ClearHistory {
        return checkbox(ui, label, check, selected, choice == Action::TogglePin);
    }
    let row = [ui.available_width(), 22.];
    ui.scope(|ui| {
        let Some(checked) = check else {
            let spacer = egui::Atom::custom(
                egui::IdSalt::new("blank icon"),
                egui::Vec2::splat(ui.spacing().icon_width),
            );
            ui.spacing_mut().button_padding.x = 0.;
            return ui.add_sized(
                row,
                egui::Button::new((spacer, label, egui::Atom::grow()))
                    .wrap()
                    .selected(selected),
            );
        };
        if selected {
            ui.visuals_mut().widgets.inactive.bg_fill = ui.visuals().selection.bg_fill;
        }
        let mut atoms = egui::Atoms::new((label, egui::Atom::grow()));
        if choice == Action::CustomColor {
            atoms.push_right(egui::Atom::custom(
                egui::IdSalt::new("swatch"),
                egui::Vec2::splat(14.),
            ));
        }
        let response = ui.add_sized(row, egui::RadioButton::new(checked, atoms));
        if choice == Action::CustomColor {
            let [r, g, b] = custom;
            let center = response.rect.right_center() - egui::vec2(7., 0.);
            let swatch = egui::Rect::from_center_size(center, egui::Vec2::splat(14.));
            ui.painter()
                .rect_filled(swatch, 2., egui::Color32::from_rgb(r, g, b));
            ui.painter().rect_stroke(
                swatch,
                2.,
                ui.visuals().widgets.inactive.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        response
    })
    .inner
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

    #[test]
    fn menu_hints_have_visible_glyphs() {
        use egui::epaint::text::ByteRangeExt;

        // Wide menus right-align hints. Narrow ones wrap them into the label.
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
            assert_eq!(hints.iter().filter(|s| s.contains('▶')).count(), 4);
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

    #[test]
    fn separators_only_appear_between_visible_command_groups() {
        let sort = Sort::Original;
        for (mode, refresh, expected) in [
            (
                Mode::Image(sort),
                false,
                &[
                    "Open",
                    "|",
                    "Rotate Left",
                    "Rotate Right",
                    "|",
                    "Fit to Window",
                ][..],
            ),
            (
                Mode::Animated(sort, true),
                false,
                &["Open", "|", "Pause", "Restart", "|", "Rotate Left"],
            ),
            (
                Mode::Animated(sort, false),
                false,
                &["Open", "|", "Resume", "Restart", "|", "Rotate Left"],
            ),
            (
                Mode::Empty,
                false,
                &["Options", "Settings…", "|", "About PureViewer"],
            ),
            (Mode::Empty, true, &["Refresh", "Settings…"]),
            (Mode::Error, true, &["Open", "Refresh", "Settings…"]),
            (Mode::Error, false, &["Open", "Options", "Settings…"]),
            (
                Mode::Collection(sort, false),
                false,
                &["Open", "Sort by", "Settings…"],
            ),
            (
                Mode::Collection(sort, true),
                false,
                &["Open", "Sort by", "|", "Copy Image", "Settings…"],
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
                    egui::Shape::Text(text) if expected.contains(&text.galley.text()) => {
                        Some(text.galley.text())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(rows.starts_with(expected), "{rows:?} expected {expected:?}");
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
            .filter(|text| {
                !matches!(
                    text.as_str(),
                    "Shift+R" | "R" | "0" | "1" | "F" | "▶" | "Q" | "⌘," | "Ctrl+,"
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            [
                "Open",
                "Rotate Left",
                "Rotate Right",
                "Fit to Window",
                "Actual Size",
                "Fullscreen",
                "Background",
                "Sort by",
                "Options",
                "Copy Image",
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
            (1, Action::Rotate(Turn::Left)),
            (2, Action::Rotate(Turn::Right)),
            (3, Action::Fit),
            (4, Action::Actual),
            (5, Action::Fullscreen),
            (9, Action::CopyImage),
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
            for _ in 0..6 {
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
            for _ in 0..8 {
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
    fn sort_by_offers_the_five_collection_orders() {
        for (label, sort) in [
            ("Original order", Sort::Original),
            ("Name", Sort::Name),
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
            draw(vec![press(Key::ArrowDown); 7]);
            draw(vec![press(Key::ArrowRight)]);
            draw(vec![press(Key::ArrowUp)]);
            assert_eq!(draw(vec![press(Key::Enter)]), Some(expected));
        }
    }

    #[test]
    fn first_row_requests_open_file_even_in_short_windows() {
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
        }
    }

    #[test]
    fn open_submenu_requests_the_clicked_picker() {
        for (label, action) in [
            ("Open File", crate::empty::Action::File),
            (
                "Open Folder",
                crate::empty::Action::Folder(crate::Depth::Shallow.into()),
            ),
        ] {
            assert_eq!(
                click_option("Open", label, false, true, 540.),
                Some(Action::Pick(action))
            );
        }
    }

    #[test]
    fn folder_menu_waits_for_a_depth_before_requesting_a_picker() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        for event in [
            open(),
            press(Key::ArrowRight),
            press(Key::ArrowDown),
            press(Key::ArrowDown),
        ] {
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
            "This folder only",
            "Include hidden files and folders",
            "All subfolders",
            "One level down",
            "Two levels down",
            "Custom depth…",
        ] {
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)),
                "missing {label}"
            );
        }
        assert_eq!(frame(&ctx, &mut menu, press(Key::ArrowDown)), None);
        assert_eq!(
            frame(&ctx, &mut menu, press(Key::Enter)),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Limited(2).into()
            )))
        );
        assert!(!menu.is_open());
    }

    fn release_enter() -> Event {
        let mut event = press(Key::Enter);
        if let Event::Key { pressed, .. } = &mut event {
            *pressed = false;
        }
        event
    }

    #[test]
    fn include_hidden_checkbox_toggles_before_choosing_direct_images_and_resets() {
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
                .expect("missing hidden files checkbox");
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
    fn tabbing_to_a_preset_activates_the_focused_choice() {
        assert_eq!(
            tabbed_choice(false),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Limited(2).into()
            )))
        );
        assert_eq!(
            tabbed_choice(true),
            Some(Action::Pick(crate::empty::Action::Folder(
                crate::Depth::Shallow.into()
            )))
        );
    }

    fn tabbed_choice(reverse: bool) -> Option<Action> {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        let mut draw = |event: Option<Event>| {
            let mut action = None;
            ctx.test_pass(
                RawInput {
                    events: event.into_iter().collect(),
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            action
        };
        draw(None);
        draw(None);
        draw(Some(press(Key::Tab)));
        draw(Some(press(Key::Tab)));
        draw(Some(press(Key::Tab)));
        if reverse {
            let mut back = press(Key::Tab);
            if let Event::Key { modifiers, .. } = &mut back {
                *modifiers = Modifiers::SHIFT;
            }
            draw(Some(back));
            draw(None);
        }
        draw(Some(press(Key::Enter)))
    }

    #[test]
    fn custom_depth_can_be_changed_by_keyboard_before_choosing() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut menu = Menu::default();
        menu.folder_options(&ctx);
        // Let the modal finish sizing before tabbing to the checkbox.
        for _ in 0..2 {
            ctx.test_pass(Default::default(), |ctx| {
                menu.show(ctx, false);
            });
        }
        for key in [Key::Tab, Key::Space, Key::ArrowUp, Key::Enter] {
            assert_eq!(frame(&ctx, &mut menu, press(key)), None);
        }
        let mut draw = |events| {
            let mut action = None;
            let output = ctx.test_pass(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(180., 240.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, false),
            );
            (output, action)
        };
        draw(vec![release_enter()]);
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
    fn pointer_opens_options_and_clicks_its_checkbox() {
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
        let mut menu = Menu::default();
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
            assert_eq!(
                entries,
                ["Open File", "Open Folder", "Open Folder Options…"]
            );
            let hint = if cfg!(target_os = "macos") {
                "Shift+⌘O"
            } else {
                "Ctrl+Shift+O"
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
                            | "Open Folder"
                            | "Open Folder Options…"
                            | "Show File Info"
                            | "Live Updates"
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
            } else if parent == "Options" && !empty {
                4
            } else {
                3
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
                    assert_eq!(menu.show(ctx, false), None);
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
