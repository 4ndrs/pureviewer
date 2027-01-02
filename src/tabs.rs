mod closed;
mod editor;
mod panel;
mod quick;
mod recovery;
mod saved;
use crate::{Viewer, gallery, loading::LoadError, session::Session};
pub(crate) use closed::ClosedView;
use eframe::egui::{self, Event, Key, Modifiers};
use pureviewer::shortcuts::{Action, Bindings, Chord, Scope};

pub(crate) const SAVED_HEIGHT: f32 = crate::empty::BUTTON_HEIGHT + 16.;
pub(crate) const RESTORE_HEIGHT: f32 = crate::empty::BUTTON_HEIGHT + 8.;

#[derive(Debug, PartialEq)]
pub enum Command {
    TabActions(usize),
    Manager(Option<usize>),
    EditTab(usize),
    Saved,
    SaveAll,
    New,
    Reopen,
    Select(usize),
    Last,
    Move(usize, usize),
    Customize(usize, String, egui::Color32),
    Next,
    Previous,
    Close,
    CloseAt(usize),
}

impl Command {
    pub fn from_shortcut(action: Action) -> Option<Self> {
        match action {
            Action::ReopenClosedTab => Some(Self::Reopen),
            Action::NewTab => Some(Self::New),
            Action::NextTab => Some(Self::Next),
            Action::PreviousTab => Some(Self::Previous),
            Action::CloseTab => Some(Self::Close),
            Action::LastTab => Some(Self::Last),
            _ => Action::NUMBERED_TABS
                .iter()
                .position(|&tab| tab == action)
                .map(Self::Select),
        }
    }
}

pub fn commands(events: &[Event], shortcuts: &Bindings, gallery: bool) -> Vec<Command> {
    let scope = if gallery {
        Scope::Gallery
    } else {
        Scope::Image
    };
    let mut commands = Vec::new();
    for event in events {
        // Find owns subsequent keystrokes, even before its field gains focus.
        // Some keyboard layouts report the opening slash only as text.
        if gallery
            && matches!(event, Event::Text(text) if text == "/")
            && shortcuts.resolve(scope, Chord::new(Key::Slash, Modifiers::NONE))
                == Some(Action::Search)
        {
            break;
        }
        let Event::Key {
            key,
            modifiers,
            pressed: true,
            repeat: false,
            ..
        } = *event
        else {
            continue;
        };
        if let Some(action) = shortcuts.resolve(scope, Chord::new(key, modifiers)) {
            if action == Action::Search {
                break;
            }
            if let Some(command) = Command::from_shortcut(action) {
                commands.push(command);
            }
            continue;
        }
        if modifiers.mac_cmd && modifiers.ctrl {
            continue;
        }
        let command = match key {
            Key::K if modifiers.matches_exact(Modifiers::COMMAND | Modifiers::SHIFT) => {
                Command::Manager(None)
            }
            Key::K if modifiers.matches_exact(Modifiers::COMMAND) => Command::Saved,
            _ => continue,
        };
        commands.push(command);
    }
    commands
}

#[derive(Default)]
struct Appearance {
    single_image_title: Option<String>,
    name: Option<String>,
    color: Option<egui::Color32>,
}

impl Appearance {
    fn color(&self) -> egui::Color32 {
        self.color.unwrap_or(editor::COLORS[0].1)
    }
}

struct Tab {
    sound: bool,
    volume: u8,
    appearance: Appearance,
    opening: crate::opening::Opening,
    startup: Option<crate::OpenPaths>,
    stdin: Option<crate::path_stream::PathStream>,
    session: Result<Option<Session>, LoadError>,
    gallery: gallery::Position,
}

// The active collection lives on Viewer. Its position is the gap in this list.
#[derive(Default)]
pub struct Tabs {
    panel: panel::Panel,
    actions: Option<quick::Menu>,
    saved: Option<saved::Dialog>,
    suppress_return: bool,
    notice: Option<(f64, String)>,
    pub(super) recovery_available: Option<bool>,
    appearance: Appearance,
    closed: std::collections::VecDeque<closed::ClosedTab>,
    inactive: Vec<Tab>,
    active: usize,
}

impl Tabs {
    fn marker_color(&self, index: usize) -> egui::Color32 {
        let appearance = if index == self.active {
            &self.appearance
        } else {
            let tab = &self.inactive[self.inactive_slot(index)];
            if tab.opening.unloaded() {
                return egui::Color32::GRAY;
            }
            &tab.appearance
        };
        appearance.color()
    }

    // The active tab is the gap in the inactive list.
    fn inactive_slot(&self, index: usize) -> usize {
        debug_assert_ne!(index, self.active);
        index - usize::from(index > self.active)
    }
}

// Inspect a collection without copying its input list or switching to it.
struct TabDetails<'a> {
    opening: &'a crate::opening::Opening,
    session: Option<&'a Session>,
    appearance: &'a Appearance,
    gallery: bool,
    filter: Option<&'a crate::session::Filter>,
}

impl TabDetails<'_> {
    fn explicit_title(&self) -> Option<&String> {
        self.appearance.name.as_ref().or(self.opening.name.as_ref())
    }

    fn single_image_title(&self) -> Option<String> {
        if self.explicit_title().is_some() {
            return None;
        }
        if self.opening.unloaded() {
            return self.appearance.single_image_title.clone();
        }
        let session = self.session.filter(|s| s.len() == 1)?;
        Some(
            session
                .current()
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn title(&self) -> String {
        if let Some(name) = self
            .explicit_title()
            .cloned()
            .or_else(|| self.single_image_title())
        {
            return name;
        }
        if self.session.is_some() || self.opening.unloaded() {
            "Selection".into()
        } else {
            "Untitled".into()
        }
    }
}

struct Row {
    previews: Vec<egui::TextureId>,
    name: String,
    // None until selection starts discovery. An opened tab can have zero images.
    count: Option<usize>,
    marker: egui::Color32,
    color: egui::Color32,
    active: bool,
}

impl Row {
    fn count_label(&self) -> String {
        match self.count {
            None => "Unloaded".into(),
            Some(0) => "Empty".into(),
            Some(n) => gallery::grouped_count(n),
        }
    }

    fn contents(&self) -> String {
        match self.count {
            Some(1) => "1 image".into(),
            Some(n) if n > 1 => format!("{} images", self.count_label()),
            _ => self.count_label(),
        }
    }
}

impl Viewer {
    pub(crate) fn manager_shortcut_available(&self) -> bool {
        let chord = Chord::new(Key::K, Modifiers::COMMAND | Modifiers::SHIFT);
        self.shortcuts.resolve(Scope::Both, chord).is_none()
    }

    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.inactive.len() + 1
    }
    pub(crate) fn active_tab(&self) -> usize {
        self.tabs.active
    }

    fn tab_details(&self, index: usize) -> TabDetails<'_> {
        if index == self.tabs.active {
            TabDetails {
                opening: &self.opening,
                session: self.session.as_ref().ok().and_then(Option::as_ref),
                appearance: &self.tabs.appearance,
                gallery: self.gallery.visible,
                filter: self.gallery.saved_filter(),
            }
        } else {
            let tab = &self.tabs.inactive[self.tabs.inactive_slot(index)];
            TabDetails {
                opening: &tab.opening,
                session: tab.session.as_ref().ok().and_then(Option::as_ref),
                appearance: &tab.appearance,
                gallery: tab.gallery.visible,
                filter: tab.gallery.saved_filter(),
            }
        }
    }

    pub(crate) fn tab_title(&self, index: usize) -> String {
        self.tab_details(index).title()
    }

    fn tab_row(&self, index: usize) -> Row {
        let active = index == self.tabs.active;
        let tab = self.tab_details(index);
        let session = tab.session;
        let name = tab.title();
        Row {
            previews: session
                .map(|s| self.gallery.filmstrip(s))
                .unwrap_or_default(),
            name,
            count: (!tab.opening.unloaded()).then(|| session.map_or(0, Session::discovered_len)),
            marker: self.tabs.marker_color(index),
            color: tab.appearance.color(),
            active,
        }
    }

    pub(super) fn update_inactive(&mut self, ctx: &egui::Context) {
        if let Some((until, message)) = &self.tabs.notice {
            let left = until - ctx.input(|i| i.time);
            if left > 0. {
                crate::placeholder::status(ctx, message);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            } else {
                self.tabs.notice = None;
            }
        }
        let workers = self.sort_workers.background();
        for tab in &mut self.tabs.inactive {
            if tab.opening.started_at().is_some() {
                let update = tab.opening.update(ctx, &mut tab.session);
                tab.gallery.visible |= update.folder;
            }
            if let Some(stream) = &mut tab.stdin {
                stream.update(ctx, &mut tab.session, &workers, tab.gallery.visible);
                if stream.finished() {
                    tab.stdin = None;
                }
            }
            if let Ok(Some(session)) = &mut tab.session
                && matches!(session.sort(), crate::Sort::Newest | crate::Sort::Oldest)
            {
                let receiving = tab.stdin.is_some() || tab.opening.started_at().is_some();
                session.poll_order(ctx, receiving, &workers, false);
            }
        }
    }

    pub(super) fn tab_input(&mut self, ctx: &egui::Context) -> bool {
        if let Some(mut dialog) = self.tabs.saved.take() {
            if dialog.show(ctx, self) {
                self.tabs.saved = Some(dialog);
            } else {
                self.tabs.suppress_return = ctx.input(|i| i.key_down(Key::Enter));
            }
            return false;
        }
        if self.tabs.suppress_return {
            ctx.input_mut(|input| {
                input.events.retain(|event| {
                    if let Event::Key {
                        key: Key::Enter,
                        repeat,
                        ..
                    } = event
                    {
                        if *repeat && self.tabs.suppress_return {
                            return false;
                        }
                        self.tabs.suppress_return = false;
                    }
                    true
                });
            });
        }
        let mut panel = std::mem::take(&mut self.tabs.panel);
        let action = panel.show(ctx, self);
        self.tabs.panel = panel;
        if let Some(menu) = &mut self.tabs.actions {
            let result = menu.poll(ctx);
            saved::consume(ctx);
            let Some(choice) = result else {
                return false;
            };
            self.tabs.actions = None;
            ctx.request_repaint();
            use quick::Choice::*;
            let command = match choice {
                Some(Edit(i)) => Command::EditTab(i),
                Some(Manage(i)) => Command::Manager(Some(i)),
                Some(Close(i)) => Command::CloseAt(i),
                _ => return false,
            };
            return self.apply_tab_command(ctx, command);
        }
        if let Some(action) = action {
            return self.apply_tab_command(ctx, action);
        }
        #[cfg(target_os = "macos")]
        if crate::macos::menus::find_pending(self, ctx) {
            return false;
        }
        let commands = ctx.input(|i| commands(&i.events, &self.shortcuts, self.gallery.visible));
        if commands.is_empty()
            || self.picker.is_open()
            || self.settings.is_some()
            || self.menu.is_open()
            || ctx.text_edit_focused()
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| {
                !i.focused
                    || i.viewport().focused == Some(false)
                    || i.events.contains(&Event::WindowFocused(false))
            })
        {
            return false;
        }
        for command in commands {
            if matches!(command, Command::Manager(_)) && !self.manager_shortcut_available() {
                continue;
            }
            if self.background.editing() && command != Command::Close {
                continue;
            }
            if self.apply_tab_command(ctx, command) {
                return true;
            }
            if self.tabs.saved.is_some() {
                break;
            }
        }
        false
    }

    pub(crate) fn apply_tab_command(&mut self, ctx: &egui::Context, command: Command) -> bool {
        // A native menu may have captured Reopen before the picker opened.
        if command == Command::Reopen && !self.can_reopen_tab() {
            return false;
        }
        let tabs = &mut self.tabs;
        tabs.recovery_available = None;
        let count = tabs.inactive.len() + 1;
        let index = match command {
            Command::TabActions(i) => {
                let title = self.tab_title(i);
                self.tabs.actions = Some(quick::Menu::new(ctx, &title, quick::Items::Tab(i)));
                saved::consume(ctx);
                return false;
            }
            Command::Saved | Command::SaveAll | Command::Manager(_) | Command::EditTab(_) => {
                self.open_saved(ctx, command);
                return false;
            }
            Command::Customize(index, name, color) => {
                let appearance = if index == tabs.active {
                    &mut tabs.appearance
                } else {
                    let slot = tabs.inactive_slot(index);
                    &mut tabs.inactive[slot].appearance
                };
                appearance.name = Some(name);
                appearance.color = Some(color);
                return false;
            }
            Command::Move(from, to) => {
                if from == tabs.active {
                    tabs.active = to;
                } else {
                    let tab = tabs.inactive.remove(tabs.inactive_slot(from));
                    tabs.active -= usize::from(from < tabs.active);
                    tabs.active += usize::from(to <= tabs.active);
                    tabs.inactive.insert(tabs.inactive_slot(to), tab);
                }
                ctx.request_repaint();
                return false;
            }
            Command::CloseAt(index) => {
                if index == tabs.active {
                    return self.apply_tab_command(ctx, Command::Close);
                }
                let removed = tabs.inactive.remove(tabs.inactive_slot(index));
                self.gallery.forget_tab(ctx, &removed.session);
                tabs.remember_closed(index, removed);
                tabs.active -= usize::from(index < tabs.active);
                tabs.panel.selected(tabs.active);
                return false;
            }
            Command::Reopen => {
                self.reopen_closed(ctx);
                return false;
            }
            Command::New => count,
            Command::Select(index) if index >= count => return false,
            Command::Select(index) => index,
            Command::Last => count - 1,
            Command::Previous => (tabs.active + count - 1) % count,
            Command::Next => (tabs.active + 1) % count,
            Command::Close if count == 1 => {
                self.copy.cancel();
                self.picker.supersede(ctx);
                self.recent.close_window(ctx);
                return true;
            }
            Command::Close => tabs.active.min(count - 2),
        };
        let next = match command {
            Command::New => Tab {
                sound: false,
                volume: 65,
                appearance: Appearance {
                    single_image_title: None,
                    name: None,
                    color: Some(editor::COLORS[count % editor::COLORS.len()].1),
                },
                opening: self.opening.new_tab(),
                startup: None,
                stdin: None,
                session: Ok(None),
                gallery: Default::default(),
            },
            Command::Close => tabs.inactive.remove(index),
            _ if index == tabs.active => return false,
            _ => tabs.inactive.remove(tabs.inactive_slot(index)),
        };
        ctx.memory_mut(|m| {
            m.stop_text_input();
            m.move_focus(egui::FocusDirection::None);
        });
        self.background.dismiss();
        self.picker.supersede(ctx);
        self.copy.cancel();
        self.loader.clear(ctx);
        self.recent.no_current_image();
        self.initial_load = true;
        self.requested_size = true;
        if let Ok(Some(session)) = &mut self.session {
            session.view.cancel_pan();
            session.suspend_sort();
        }
        self.opening.suspend();
        let gallery = self.gallery.switch(
            ctx,
            next.gallery,
            self.session
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .filter(|_| command != Command::Close),
            next.session.as_ref().ok().and_then(Option::as_ref),
        );
        let current = Tab {
            volume: std::mem::replace(&mut self.loader.volume, next.volume),
            sound: std::mem::replace(&mut self.loader.sound, next.sound),
            appearance: std::mem::replace(&mut tabs.appearance, next.appearance),
            opening: std::mem::replace(&mut self.opening, next.opening),
            startup: std::mem::replace(&mut self.startup, next.startup),
            stdin: std::mem::replace(&mut self.stdin, next.stdin),
            session: std::mem::replace(&mut self.session, next.session),
            gallery,
        };
        if command == Command::Close {
            self.gallery.forget_tab(ctx, &current.session);
            tabs.remember_closed(tabs.active, current);
        } else {
            tabs.inactive
                .insert(tabs.active - usize::from(index < tabs.active), current);
        }
        self.opening.resume(ctx);
        tabs.active = index;
        tabs.panel.selected(index);
        ctx.request_repaint();
        false
    }
}

#[cfg(test)]
mod recovery_tests {
    mod unloaded;
    mod update;
    use super::*;
    use crate::{Depth, OpenPaths, Sort, ViewerConfig, memory, test_ui::TestContext};
    use pureviewer::preferences::{Settings, Store};
    use std::{fs, path::PathBuf, time::Instant};

    pub(super) fn config(store: Store) -> ViewerConfig {
        let off = store.read().unwrap().settings();
        store
            .save_settings(
                off,
                Settings {
                    restore_previous_tabs: true,
                    ..off
                },
            )
            .unwrap();
        ViewerConfig {
            store: Some(store),
            budget: memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
    }

    #[test]
    fn tab_actions_keep_the_strip_visible_and_block_switching() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = config(Store::new(dir.path().join("preferences.toml")))
            .viewer(&ctx, egui::ViewportId::ROOT);
        v.apply_tab_command(&ctx, Command::New);
        for (i, name) in ["First", "Second"].into_iter().enumerate() {
            v.apply_tab_command(&ctx, Command::Customize(i, name.into(), egui::Color32::RED));
        }
        let mut frame = |open, events| {
            ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820., 540.),
                    )),
                    events,
                    ..Default::default()
                },
                |_| {
                    if open {
                        v.apply_tab_command(&ctx, Command::TabActions(0));
                    }
                    v.tab_input(&ctx);
                },
            )
        };
        frame(true, vec![]);
        frame(false, vec![]);
        let out = frame(
            false,
            vec![Event::Key {
                key: Key::Tab,
                modifiers: Modifiers::CTRL,
                pressed: true,
                physical_key: None,
                repeat: false,
            }],
        );
        for label in ["Manage Tabs…", "First", "Second"] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)),
                "missing {label}"
            );
        }
        assert_eq!(v.active_tab(), 1);
    }

    #[test]
    fn split_manager_opens_on_selected_tab_without_switching_it() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = config(Store::new(dir.path().join("preferences.toml")))
            .viewer(&ctx, egui::ViewportId::ROOT);
        v.apply_tab_command(&ctx, Command::New);
        let input = egui::RawInput {
            events: vec![Event::Key {
                key: Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
            }],
            ..Default::default()
        };
        ctx.test_ui(input, |_| {
            v.tab_input(&ctx);
        });
        assert!(v.saved_open());
        assert_eq!(v.tabs.active, 1);
    }

    fn settle(ctx: &egui::Context, v: &mut Viewer) {
        let start = Instant::now();
        loop {
            ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
            if v.opening.started_at().is_none()
                && v.stdin.is_none()
                && !matches!(&v.session,Ok(Some(s)) if s.pending_since().is_some() || s.len()!=s.discovered_len())
            {
                break;
            }
            assert!(start.elapsed().as_secs() < 5);
        }
    }

    fn opening_button<'a>(
        out: &'a crate::test_ui::TestOutput,
        name: &str,
    ) -> (&'a egui::epaint::RectShape, f32) {
        let text = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => Some(t),
                _ => None,
            })
            .unwrap();
        let button = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.contains(text.visual_bounding_rect().center()) => {
                    Some(r)
                }
                _ => None,
            })
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .unwrap();
        (button, button.rect.width() - text.galley.size().x)
    }

    fn assert_reopening_buttons_match(out: &crate::test_ui::TestOutput) {
        let (open, padding) = opening_button(out, "Open File");
        let (saved, _) = opening_button(out, "Saved galleries…");
        let (restore, _) = opening_button(out, "Restore previous tabs");
        assert_eq!(open.rect.height(), 32.);
        for name in ["Open Folder", "Saved galleries…", "Restore previous tabs"] {
            let (button, inset) = opening_button(out, name);
            assert_eq!(button.rect.height(), open.rect.height(), "{name}");
            assert!(
                (inset - padding).abs() <= 2.,
                "{name} padding {inset} vs {padding}"
            );
            assert_eq!(button.fill, open.fill);
            assert_eq!(button.corner_radius, open.corner_radius);
        }
        assert!(saved.rect.top() - restore.rect.bottom() >= 8.);
        assert!((saved.rect.center().x - restore.rect.center().x).abs() <= 1.);
    }

    #[test]
    fn compact_empty_view_keeps_both_reopening_actions_and_the_open_prompt_visible() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        store.set_history(false).unwrap();
        let config = config(store.clone());
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        for i in 0..2 {
            if i > 0 {
                v.apply_tab_command(&ctx, Command::New);
            }
            v.replace_collection(
                &ctx,
                OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
            );
            settle(&ctx, &mut v);
        }
        assert!(v.save_recovery());
        drop(v);
        for (size, with_recent) in [
            (egui::vec2(480., 420.), false),
            (egui::vec2(480., 420.), true),
            (egui::vec2(320., 160.), false),
            (egui::vec2(240., 140.), false),
            (egui::vec2(480., 320.), true),
            (egui::vec2(180., 220.), true),
            (egui::vec2(240., 220.), true),
            (egui::vec2(320., 240.), true),
        ] {
            let generation = store.set_history_generation(with_recent).unwrap();
            if with_recent {
                store
                    .record_recent(
                        generation,
                        &fs::canonicalize("tests/images/red.png").unwrap(),
                    )
                    .unwrap();
            }
            let ctx = egui::Context::default();
            let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
            let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let draw = |viewer: &mut Viewer| {
                ctx.test_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ui| viewer.draw(ui, None),
                )
            };
            draw(&mut v);
            let start = Instant::now();
            let (out, recent) = loop {
                let frame = draw(&mut v);
                let heading = frame.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Recent images" => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                });
                if !with_recent || heading.is_some() {
                    if size.y >= 400. {
                        assert_reopening_buttons_match(&frame);
                        let mut hover = None;
                        for name in [
                            "Open File",
                            "Open Folder",
                            "Saved galleries…",
                            "Restore previous tabs",
                        ] {
                            let idle = opening_button(&frame, name).0;
                            let over = ctx.test_ui(
                                egui::RawInput {
                                    events: vec![egui::Event::PointerMoved(idle.rect.center())],
                                    ..Default::default()
                                },
                                |ui| v.draw(ui, None),
                            );
                            let fill = opening_button(&over, name).0.fill;
                            assert_ne!(fill, idle.fill, "{name}");
                            assert_eq!(*hover.get_or_insert(fill), fill, "{name}");
                        }
                    }
                    break (frame, heading);
                }
                assert!(
                    start.elapsed().as_secs() < 5,
                    "Recent images did not appear"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            };
            assert_eq!(recent.is_some(), with_recent);
            let initial = out;
            assert!(
                initial
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "Open File" && t.visual_bounding_rect().height() >= 9.)),
                "{size:?} recent={with_recent}"
            );
            crate::test_ui::scroll_to_bottom(&ctx, &mut v);
            let out = draw(&mut v);
            let recent = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Recent images" => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            });
            assert_eq!(recent.is_some(), with_recent);
            for label in [
                "Saved galleries…",
                "Restore previous tabs",
                "Drop images or folders",
            ] {
                let out = if label == "Drop images or folders" {
                    &initial
                } else {
                    &out
                };
                let (clip, text) = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some((s.clip_rect, t.visual_bounding_rect()))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"));
                if label != "Drop images or folders" {
                    let button = opening_button(out, label).0.rect;
                    let open = opening_button(&initial, "Open File").0.rect;
                    assert!(
                        clip.contains_rect(button),
                        "{label} {button:?} clipped by {clip:?}"
                    );
                    assert!(
                        (button.height() - open.height()).abs() <= 1.,
                        "{label} {button:?} vs {open:?} at {size:?}"
                    );
                }
                if label == "Saved galleries…" {
                    let button = opening_button(out, label).0.rect;
                    // The button's strip sits above any recent thumbnails.
                    if let Some(heading) = recent {
                        assert!(bounds.contains_rect(heading) && clip.bottom() <= heading.top());
                    } else {
                        assert_eq!(clip.bottom(), bounds.bottom());
                    }
                    let above = button.top() - clip.top();
                    let below = clip.bottom() - button.bottom();
                    assert!(
                        above >= 7. && (above - below).abs() <= 1.,
                        "button {button:?}, above={above}, below={below}"
                    );
                }
                assert!(
                    bounds.contains_rect(text) && clip.contains_rect(text),
                    "{label} {text:?} {clip:?}"
                );
            }
        }
    }

    #[test]
    fn quick_search_saves_filters_and_dismisses_without_leaking_keys() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = config(store).viewer(&ctx, egui::ViewportId::ROOT);
        v.show_file_info = false;
        let photo = dir.path().join("weekend.png");
        fs::copy("tests/images/red.png", &photo).unwrap();
        v.replace_collection(&ctx, OpenPaths::new(photo, vec![], Depth::Shallow));
        settle(&ctx, &mut v);
        let key = |key, modifiers| Event::Key {
            key,
            modifiers,
            pressed: true,
            repeat: false,
            physical_key: None,
        };
        let quick = || key(Key::K, Modifiers::COMMAND);
        let enter = || key(Key::Enter, Modifiers::NONE);
        let frame = |v: &mut Viewer, events| {
            ctx.test_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
            let releases = [Key::K, Key::Enter, Key::ArrowDown, Key::Escape]
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    modifiers: Modifiers::NONE,
                    pressed: false,
                    repeat: false,
                    physical_key: None,
                })
                .collect();
            let out = ctx.test_ui(
                egui::RawInput {
                    events: releases,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
            out.shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some(t.galley.text())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("|")
        };
        let actions = frame(&mut v, vec![quick()]);
        assert!(actions.contains("Save all tabs…"));
        assert!(!actions.contains("Save gallery…"));
        assert!(ctx.text_edit_focused());
        let save = frame(&mut v, vec![enter()]);
        assert!(save.contains("Save all tabs"));
        assert!(save.contains("Remember current image"));
        frame(&mut v, vec![Event::Text("Favorites".into())]);
        frame(&mut v, vec![enter()]);
        frame(&mut v, vec![quick()]);
        assert!(frame(&mut v, vec![Event::Text("weekend".into())]).contains("Favorites"));
        assert!(frame(&mut v, vec![Event::Text("xyz".into())]).contains("No matches"));
        frame(
            &mut v,
            vec![
                key(Key::I, Modifiers::NONE),
                key(Key::T, Modifiers::COMMAND),
                key(Key::Escape, Modifiers::NONE),
            ],
        );
        assert!(!v.show_file_info);
        assert!(!ctx.text_edit_focused());
        assert!(v.tabs.inactive.is_empty());
        frame(&mut v, vec![quick()]);
        frame(&mut v, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        frame(&mut v, vec![enter()]);
        assert!(frame(&mut v, vec![]).contains("Rename"));
    }

    #[test]
    fn held_return_after_saving_does_not_advance_the_image() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = config(store).viewer(&ctx, egui::ViewportId::ROOT);
        let a = temp.path().join("a.png");
        let b = temp.path().join("b.png");
        for path in [&a, &b] {
            fs::copy("tests/images/red.png", path).unwrap();
        }
        v.replace_collection(
            &ctx,
            OpenPaths::new(a.clone(), vec![b.clone()], Depth::Shallow).sorted(Some(Sort::Name)),
        );
        settle(&ctx, &mut v);
        v.gallery.visible = false;
        v.apply_tab_command(&ctx, Command::SaveAll);
        let mut draw = |events| {
            ctx.test_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
            v.session
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .current()
                .to_owned()
        };
        let enter = |pressed| Event::Key {
            key: Key::Enter,
            modifiers: Modifiers::NONE,
            pressed,
            repeat: false,
            physical_key: None,
        };
        draw(vec![]);
        draw(vec![enter(true)]);
        draw(vec![]);
        assert_eq!(draw(vec![enter(true)]), a);
        draw(vec![enter(false)]);
        assert_eq!(draw(vec![enter(true)]), b);
    }

    #[test]
    fn saved_newest_gallery_shows_thumbnails_before_discovery_finishes() {
        for navigate in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let mut v = config(Store::new(dir.path().join("preferences.toml")))
                .viewer(&ctx, egui::ViewportId::ROOT);
            let path = dir.path().join("frame.png");
            fs::copy("tests/images/red.png", &path).unwrap();
            let inputs = OpenPaths::new(path.clone(), vec![path.clone(); 300], Depth::Shallow)
                .sorted(Some(Sort::Newest))
                .for_gallery(true);
            let resume = v.opening.pause_after_prefix();
            v.add_saved(
                &ctx,
                recovery::PreviousTabs {
                    id: 1,
                    active: 0,
                    skipped: 0,
                    tabs: vec![recovery::Collection {
                        single_image_title: None,
                        inputs,
                        selected: Some((300, path)),
                        image_view: false,
                        updates_paused: false,
                        name: None,
                        color: None,
                        filter: Some(crate::session::Filter {
                            text: "frame".into(),
                            ..Default::default()
                        }),
                    }],
                },
            );
            let start = Instant::now();
            loop {
                let frame = ctx.test_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(512., 256.),
                        )),
                        ..Default::default()
                    },
                    |ui| v.draw(ui, None),
                );
                assert!(
                    v.opening.started_at().is_some(),
                    "discovery finished before a thumbnail was visible"
                );
                if frame
                    .shapes
                    .iter()
                    .filter(|s| matches!(s.shape, egui::Shape::Mesh(_)))
                    .count()
                    >= 2
                {
                    break;
                }
                assert!(
                    start.elapsed().as_secs() < 5,
                    "no thumbnails while discovery paused"
                );
            }
            let expected = if navigate {
                ctx.test_ui(
                    egui::RawInput {
                        events: vec![Event::Key {
                            key: Key::ArrowRight,
                            modifiers: Modifiers::NONE,
                            pressed: true,
                            repeat: true,
                            physical_key: None,
                        }],
                        ..Default::default()
                    },
                    |ui| v.draw(ui, None),
                );
                let session = v.session.as_ref().unwrap().as_ref().unwrap();
                assert_eq!(session.index(), 1);
                session.current_occurrence().1
            } else {
                ctx.test_ui(
                    egui::RawInput {
                        events: vec![
                            Event::Key {
                                key: Key::F,
                                modifiers: Modifiers::NONE,
                                pressed: true,
                                repeat: false,
                                physical_key: None,
                            },
                            Event::Text("f".into()),
                        ],
                        ..Default::default()
                    },
                    |ui| v.draw(ui, None),
                );
                assert_eq!(
                    v.describe_tabs().unwrap().tabs[0]
                        .selected
                        .as_ref()
                        .unwrap()
                        .0,
                    300
                );
                v.apply_tab_command(&ctx, Command::New);
                300
            };
            drop(resume);
            if !navigate {
                while v.tabs.inactive[0].opening.started_at().is_some() {
                    ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
                    assert!(start.elapsed().as_secs() < 5);
                }
                v.apply_tab_command(&ctx, Command::Select(0));
            }
            settle(&ctx, &mut v);
            let session = v.session.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(session.current_occurrence().1, expected);
        }
    }

    #[test]
    fn missing_or_forgotten_images_follow_the_first_sorted_gallery_result() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = config(store).viewer(&ctx, egui::ViewportId::ROOT);
        let a = temp.path().join("a.png");
        let z = temp.path().join("z.png");
        for path in [&a, &z] {
            fs::copy("tests/images/red.png", path).unwrap();
        }
        let mut paths = vec![z.clone(); 256];
        paths.push(a.clone());
        v.replace_collection(
            &ctx,
            OpenPaths::new(z.clone(), paths, Depth::Shallow)
                .sorted(Some(Sort::Name))
                .for_gallery(true),
        );
        settle(&ctx, &mut v);
        v.gallery.visible = true;
        let mut group = v.describe_tabs().unwrap();
        for (selection, expected) in [
            (None, &a),
            (Some((0, temp.path().join("missing.png"))), &a),
            (Some((257, z.clone())), &z),
        ] {
            group.tabs[0].selected = selection;
            v.add_saved(&ctx, group.clone());
            settle(&ctx, &mut v);
            assert!(v.gallery.visible);
            assert_eq!(
                v.session.as_ref().unwrap().as_ref().unwrap().current(),
                expected
            );
        }
    }

    #[test]
    fn named_sets_reuse_only_an_active_empty_tab_and_read_new_folder_contents() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = config(store).viewer(&ctx, egui::ViewportId::ROOT);
        v.recovery_generation = None;
        let folder = temp.path().join("photos");
        fs::create_dir(&folder).unwrap();
        let first = folder.join("b.png");
        fs::copy("tests/images/red.png", &first).unwrap();
        let open = |v: &mut Viewer, path: PathBuf| {
            v.replace_collection(
                &ctx,
                OpenPaths::new(path, vec![], Depth::Shallow).sorted(Some(Sort::Name)),
            );
            settle(&ctx, v);
        };
        open(&mut v, first.clone());
        let single = v.describe_tabs().unwrap();
        assert_eq!(single.tabs.len(), 1);
        v.apply_tab_command(&ctx, Command::New);
        open(&mut v, folder.clone());
        v.apply_tab_command(&ctx, Command::New);
        v.apply_tab_command(&ctx, Command::Select(1));
        let group = v.describe_tabs().unwrap();
        assert_eq!(group.skipped, 1);
        fs::copy("tests/images/red.png", folder.join("a.png")).unwrap();
        v.add_saved(&ctx, group);
        settle(&ctx, &mut v);
        assert_eq!(v.tabs.active, 4);
        assert_eq!(v.tabs.inactive.len(), 4);
        let album = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(album.len(), 2);
        assert_eq!(album.current(), first);
        v.apply_tab_command(&ctx, Command::Select(2));
        v.add_saved(&ctx, single);
        settle(&ctx, &mut v);
        assert_eq!(v.tabs.active, 2);
        assert_eq!(v.tabs.inactive.len(), 4);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().len(), 1);
        v.apply_tab_command(&ctx, Command::Select(0));
        assert_eq!(
            v.session.as_ref().unwrap().as_ref().unwrap().current(),
            first
        );
    }

    #[test]
    fn forgetting_the_image_preserves_a_saved_folders_image_view() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = config(store).viewer(&ctx, egui::ViewportId::ROOT);
        fs::copy("tests/images/red.png", temp.path().join("photo.png")).unwrap();
        v.replace_collection(
            &ctx,
            OpenPaths::new(temp.path().into(), vec![], Depth::Shallow),
        );
        settle(&ctx, &mut v);
        v.gallery.visible = false;
        let mut group = v.describe_tabs().unwrap();
        group.tabs[0].selected = None;
        v.add_saved(&ctx, group);
        settle(&ctx, &mut v);
        assert!(!v.gallery.visible);
    }

    #[test]
    fn saved_and_recovered_tabs_follow_the_drop_order_and_keep_the_active_tab() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(Store::new(temp.path().join("preferences.toml")));
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        for (index, name) in ["A", "B", "C", "D"].into_iter().enumerate() {
            if index > 0 {
                v.apply_tab_command(&ctx, Command::New);
            }
            v.replace_collection(
                &ctx,
                OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
            );
            settle(&ctx, &mut v);
            v.apply_tab_command(
                &ctx,
                Command::Customize(index, name.into(), egui::Color32::RED),
            );
        }
        v.apply_tab_command(&ctx, Command::Move(3, 1));
        v.apply_tab_command(&ctx, Command::Move(3, 0));
        let saved = v.describe_tabs().unwrap();
        assert!(v.save_recovery());
        drop(v);
        for recover in [true, false] {
            let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
            if recover {
                reopened.restore_previous_tabs(&ctx);
            } else {
                reopened.add_saved(&ctx, saved.clone());
            }
            settle(&ctx, &mut reopened);
            let record = reopened.describe_tabs().unwrap();
            assert_eq!(record.active, 2);
            assert_eq!(
                record
                    .tabs
                    .iter()
                    .map(|tab| tab.name.as_deref().unwrap())
                    .collect::<Vec<_>>(),
                ["C", "A", "D", "B"]
            );
        }
    }

    #[test]
    fn saved_and_recovered_tabs_keep_hidden_and_live_updates_choices_for_the_same_folder() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(Store::new(temp.path().join("preferences.toml")));
        let ctx = egui::Context::default();
        let folder = temp.path().join("album");
        fs::create_dir_all(folder.join(".cache")).unwrap();
        fs::copy("tests/images/red.png", folder.join("visible.png")).unwrap();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        v.opening.toggle_live_updates(&ctx);
        for include_hidden in [false, true] {
            if include_hidden {
                v.apply_tab_command(&ctx, Command::New);
                assert!(!v.opening.updates_paused);
            }
            v.replace_collection(
                &ctx,
                OpenPaths::new(
                    folder.clone(),
                    vec![],
                    crate::FolderOptions {
                        depth: Depth::Limited(2),
                        include_hidden,
                    },
                ),
            );
            settle(&ctx, &mut v);
        }
        let saved = serde_json::to_vec(&v.describe_tabs().unwrap()).unwrap();
        assert!(v.save_recovery());
        drop(v);
        fs::copy("tests/images/red.png", folder.join(".cache/.entry")).unwrap();
        for recover in [true, false] {
            let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
            if recover {
                reopened.restore_previous_tabs(&ctx);
            } else {
                reopened.add_saved(&ctx, serde_json::from_slice(&saved).unwrap());
            }
            settle(&ctx, &mut reopened);
            assert!(!reopened.opening.updates_paused);
            assert_eq!(
                reopened.session.as_ref().unwrap().as_ref().unwrap().len(),
                2
            );
            reopened.apply_tab_command(&ctx, Command::Select(0));
            settle(&ctx, &mut reopened);
            assert!(reopened.opening.updates_paused);
            assert_eq!(
                reopened.session.as_ref().unwrap().as_ref().unwrap().len(),
                1
            );
        }
    }

    #[test]
    fn restart_reopens_current_inputs_in_order_and_keeps_the_selected_image() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let config = config(store.clone());
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        let folder = temp.path().join("album");
        fs::create_dir_all(folder.join("nested")).unwrap();
        let selected = folder.join("nested/b.png");
        let add = |path: &PathBuf| {
            fs::copy("tests/images/red.png", path).unwrap();
        };
        add(&selected);
        let fixed = temp.path().join("c.png");
        add(&fixed);
        v.replace_collection(
            &ctx,
            OpenPaths::new(
                folder.clone(),
                vec![fixed.clone(), fixed.clone()],
                Depth::Limited(2),
            )
            .sorted(Some(Sort::Name))
            .for_gallery(true),
        );
        settle(&ctx, &mut v);
        for events in [
            vec![Event::Key {
                key: Key::F,
                pressed: true,
                modifiers: Modifiers::COMMAND,
                repeat: false,
                physical_key: None,
            }],
            vec![Event::Text(".png".into())],
        ] {
            ctx.test_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
        }
        v.apply_tab_command(
            &ctx,
            Command::Customize(0, "Album".into(), egui::Color32::RED),
        );
        v.apply_tab_command(&ctx, Command::New);
        v.replace_collection(&ctx, OpenPaths::new(fixed.clone(), vec![], Depth::Shallow));
        settle(&ctx, &mut v);
        v.apply_tab_command(&ctx, Command::New);
        v.stdin = Some(crate::path_stream::PathStream::start(&ctx, b'\n', || {
            &b"private-pipe.png\n"[..]
        }));
        settle(&ctx, &mut v);
        v.apply_tab_command(&ctx, Command::New);
        v.apply_tab_command(&ctx, Command::Select(0));
        v.save_recovery();
        let saved = String::from_utf8(store.previous_tabs().unwrap().unwrap()).unwrap();
        assert!(!saved.contains("private-pipe"));
        assert!(saved.contains("Album"));
        let added = folder.join("a.png");
        add(&added);
        add(&folder.join("extra.jpg"));
        let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
        reopened.restore_previous_tabs(&ctx);
        settle(&ctx, &mut reopened);
        assert_eq!(reopened.tabs.inactive.len(), 1);
        assert_eq!(reopened.tab_row(0).name, "Album");
        assert_eq!(reopened.tab_row(0).color, egui::Color32::RED);
        let session = reopened.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.len(), 5);
        assert_eq!(session.matches().len(), 4);
        assert_eq!(session.image(0), added);
        assert_eq!(session.current(), selected);
        assert_eq!(session.sort(), Sort::Name);
        reopened.apply_tab_command(&ctx, Command::Close);
        reopened.save_recovery();
        let mut again = config.viewer(&ctx, egui::ViewportId::ROOT);
        again.restore_previous_tabs(&ctx);
        assert_eq!(again.tabs.inactive.len(), 1);
        let mut other = config.viewer(&ctx, egui::ViewportId::ROOT);
        other.restore_previous_tabs(&ctx);
        settle(&ctx, &mut other);
        let empty = temp.path().join("empty");
        fs::create_dir(&empty).unwrap();
        other.apply_tab_command(&ctx, Command::New);
        other.replace_collection(&ctx, OpenPaths::new(empty, vec![], Depth::Shallow));
        settle(&ctx, &mut other);
        other.save_recovery();
        again.apply_tab_command(&ctx, Command::New);
        again.restore_previous_tabs(&ctx);
        assert!(again.empty_prompt());
    }

    #[test]
    fn restored_folder_in_image_view_keeps_its_view_and_a_missing_selection_falls_back() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        let config = config(store);
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        let first = temp.path().join("a.png");
        let second = temp.path().join("b.png");
        for path in [&first, &second] {
            fs::copy("tests/images/red.png", path).unwrap();
        }
        v.replace_collection(&ctx, OpenPaths::new(first.clone(), vec![], Depth::Shallow));
        settle(&ctx, &mut v);
        v.apply_tab_command(&ctx, Command::New);
        v.replace_collection(
            &ctx,
            OpenPaths::new(temp.path().into(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
        );
        settle(&ctx, &mut v);
        let album = v.session.as_mut().unwrap().as_mut().unwrap();
        let index = (0..album.len())
            .find(|&index| album.image(index) == second)
            .unwrap();
        album.select(index);
        assert_eq!(album.current(), second);
        v.gallery.visible = false;
        v.save_recovery();
        fs::remove_file(&second).unwrap();
        let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
        reopened.restore_previous_tabs(&ctx);
        settle(&ctx, &mut reopened);
        assert_eq!(reopened.tabs.active, 1);
        assert!(!reopened.gallery.visible);
        assert_eq!(
            reopened
                .session
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .current(),
            first
        );
    }

    #[test]
    fn save_availability_follows_reusable_tabs_across_switches_and_closes() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        let temp = tempfile::tempdir().unwrap();
        let config = config(Store::new(temp.path().join("preferences.toml")));
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        assert!(!v.can_save_tabs());
        let image = PathBuf::from("tests/images/red.png");
        let unsupported = temp
            .path()
            .join(OsString::from_vec(b"bad\xff.png".to_vec()));
        v.replace_collection(
            &ctx,
            OpenPaths::new(image.clone(), vec![unsupported], Depth::Shallow),
        );
        settle(&ctx, &mut v);
        assert!(!v.can_save_tabs());
        assert!(v.describe_tabs().is_none());

        v.apply_tab_command(&ctx, Command::New);
        v.replace_collection(&ctx, OpenPaths::new(image, vec![], Depth::Shallow));
        assert!(v.can_save_tabs());
        settle(&ctx, &mut v);
        v.apply_tab_command(&ctx, Command::New);
        assert!(v.can_save_tabs());
        let group = v.describe_tabs().unwrap();
        assert_eq!((group.tabs.len(), group.skipped, group.active), (1, 2, 0));
        assert!(!v.save_recovery());
        v.apply_tab_command(&ctx, Command::CloseAt(1));
        assert!(!v.can_save_tabs());
        assert!(v.describe_tabs().is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn relative_tab_in_non_utf8_directory_cannot_be_saved() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        // Isolate the working directory from tests running in parallel.
        let temp = tempfile::tempdir().unwrap();
        if std::env::var_os("PV_TEST_RELATIVE_SAVE").is_none() {
            let cwd = temp.path().join(OsString::from_vec(b"bad\xff".to_vec()));
            fs::create_dir(&cwd).unwrap();
            fs::copy("tests/images/red.png", cwd.join("red.png")).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env("PV_TEST_RELATIVE_SAVE", "1")
                .current_dir(cwd)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let config = config(Store::new(temp.path().join("preferences.toml")));
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        v.replace_collection(
            &ctx,
            OpenPaths::new("red.png".into(), vec![], Depth::Shallow),
        );
        settle(&ctx, &mut v);
        assert!(v.describe_tabs().is_none());
        assert!(!v.can_save_tabs());
    }

    #[test]
    fn closing_during_discovery_preserves_reusable_inputs_without_waiting_for_images() {
        let temp = tempfile::tempdir().unwrap();
        let config = config(Store::new(temp.path().join("preferences.toml")));
        let ctx = egui::Context::default();
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        let folder = temp.path().join("offline");
        fs::create_dir(&folder).unwrap();
        v.replace_collection(
            &ctx,
            OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
        );
        settle(&ctx, &mut v);
        v.apply_tab_command(&ctx, Command::New);
        let pause = v.opening.pause_after_folder();
        v.replace_collection(
            &ctx,
            OpenPaths::new(folder.clone(), vec![], Depth::Recursive),
        );
        v.save_recovery();
        drop(pause);
        let nested = folder.join("sub");
        fs::create_dir(&nested).unwrap();
        let image = nested.join("arrival.png");
        fs::copy("tests/images/red.png", &image).unwrap();
        let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
        reopened.restore_previous_tabs(&ctx);
        settle(&ctx, &mut reopened);
        assert_eq!(reopened.tabs.active, 1);
        assert!(reopened.gallery.visible);
        assert_eq!(
            reopened
                .session
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .current(),
            image
        );
    }
}
