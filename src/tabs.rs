mod editor;
mod panel;
use crate::{Viewer, gallery, loading::LoadError, session::Session};
use eframe::egui::{self, Event, Key, Modifiers};

#[derive(Debug, PartialEq)]
pub enum Command {
    New,
    Select(usize),
    Customize(usize, String, egui::Color32),
    Next,
    Previous,
    Close,
    CloseAt(usize),
}

pub fn command(event: &Event) -> Option<Command> {
    let Event::Key {
        key,
        modifiers,
        pressed: true,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.mac_cmd && modifiers.ctrl {
        return None;
    }
    match key {
        Key::T if modifiers.matches_exact(Modifiers::COMMAND) => Some(Command::New),
        Key::W if modifiers.matches_exact(Modifiers::COMMAND) => Some(Command::Close),
        Key::Tab if modifiers.ctrl && !modifiers.mac_cmd && !modifiers.alt => {
            Some(if modifiers.shift {
                Command::Previous
            } else {
                Command::Next
            })
        }
        _ => None,
    }
}

#[derive(Default)]
struct Appearance {
    name: Option<String>,
    color: Option<egui::Color32>,
}

struct Tab {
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
    appearance: Appearance,
    inactive: Vec<Tab>,
    active: usize,
}

impl Tabs {
    fn color(&self, index: usize) -> egui::Color32 {
        let appearance = if index == self.active {
            &self.appearance
        } else {
            &self.inactive[self.inactive_slot(index)].appearance
        };
        appearance.color.unwrap_or(editor::COLORS[0].1)
    }

    // The active tab is the gap in the inactive list.
    fn inactive_slot(&self, index: usize) -> usize {
        debug_assert_ne!(index, self.active);
        index - usize::from(index > self.active)
    }
}

struct Row {
    previews: Vec<egui::TextureId>,
    name: String,
    count: String,
    color: egui::Color32,
    active: bool,
}

impl Viewer {
    fn tab_row(&self, index: usize) -> Row {
        let active = index == self.tabs.active;
        let (opening, session, appearance) = if active {
            (&self.opening, &self.session, &self.tabs.appearance)
        } else {
            let tab = &self.tabs.inactive[self.tabs.inactive_slot(index)];
            (&tab.opening, &tab.session, &tab.appearance)
        };
        let session = session.as_ref().ok().and_then(Option::as_ref);
        let name = appearance
            .name
            .as_ref()
            .or(opening.name.as_ref())
            .cloned()
            .unwrap_or_else(|| match session {
                None => "Untitled".into(),
                Some(s) if s.len() == 1 => s
                    .current()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                Some(_) => "Selection".into(),
            });
        let count = match session.map_or(0, Session::discovered_len) {
            0 => "Empty".into(),
            images => gallery::grouped_count(images),
        };
        Row {
            previews: session
                .map(|s| self.gallery.filmstrip(s))
                .unwrap_or_default(),
            name,
            count,
            color: self.tabs.color(index),
            active,
        }
    }

    pub(super) fn update_inactive(&mut self, ctx: &egui::Context) {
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
        let mut panel = std::mem::take(&mut self.tabs.panel);
        let action = panel.show(ctx, self);
        self.tabs.panel = panel;
        if let Some(action) = action {
            return self.apply_tab_command(ctx, action);
        }
        let commands = ctx.input(|i| i.events.iter().filter_map(command).collect::<Vec<_>>());
        if commands.is_empty()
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
            if self.background.editing() && command != Command::Close {
                continue;
            }
            if self.apply_tab_command(ctx, command) {
                return true;
            }
        }
        false
    }

    fn apply_tab_command(&mut self, ctx: &egui::Context, command: Command) -> bool {
        let tabs = &mut self.tabs;
        let count = tabs.inactive.len() + 1;
        let index = match command {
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
            Command::CloseAt(index) => {
                if index == tabs.active {
                    return self.apply_tab_command(ctx, Command::Close);
                }
                let removed = tabs.inactive.remove(tabs.inactive_slot(index));
                self.gallery.forget_tab(ctx, &removed.session);
                tabs.active -= usize::from(index < tabs.active);
                tabs.panel.selected(tabs.active);
                return false;
            }
            Command::New => count,
            Command::Select(index) => index,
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
                appearance: Appearance {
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
            appearance: std::mem::replace(&mut tabs.appearance, next.appearance),
            opening: std::mem::replace(&mut self.opening, next.opening),
            startup: std::mem::replace(&mut self.startup, next.startup),
            stdin: std::mem::replace(&mut self.stdin, next.stdin),
            session: std::mem::replace(&mut self.session, next.session),
            gallery,
        };
        if command == Command::Close {
            self.gallery.forget_tab(ctx, &current.session);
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
