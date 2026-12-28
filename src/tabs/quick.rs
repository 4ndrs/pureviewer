//! A menu owns its target until dismissal, even for an inactive tab.
use eframe::egui::{self, Context, Key};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Edit(usize),
    Manage(usize),
    Close(usize),
    Rename(usize),
    Delete(usize),
}
pub(super) enum Items {
    Tab(usize),
    Inspected(usize),
    Saved(usize),
}

pub(super) struct Menu {
    #[cfg(target_os = "macos")]
    native: Option<crate::menu::TabMenu<Choice>>,
    pos: egui::Pos2,
    title: String,
    rows: Vec<(&'static str, Choice)>,
    selected: usize,
}

impl Menu {
    pub(super) fn new(ctx: &Context, title: &str, items: Items) -> Self {
        use Choice::*;
        let rows = match items {
            Items::Tab(i) => vec![
                ("Edit Tab…", Edit(i)),
                ("Manage Tabs…", Manage(i)),
                ("Close Tab", Close(i)),
            ],
            Items::Inspected(i) => vec![("Edit Tab…", Edit(i)), ("Close Tab", Close(i))],
            Items::Saved(i) => vec![("Rename…", Rename(i)), ("Delete Gallery…", Delete(i))],
        };
        ctx.request_repaint();
        Self {
            #[cfg(target_os = "macos")]
            native: crate::dialog_window::appkit(ctx)
                .then(|| crate::menu::tab_menu(ctx, title, &rows)),
            pos: ctx
                .pointer_latest_pos()
                .unwrap_or_else(|| ctx.content_rect().center()),
            title: title.into(),
            rows,
            selected: 0,
        }
    }

    pub(super) fn poll(&mut self, ctx: &Context) -> Option<Option<Choice>> {
        #[cfg(target_os = "macos")]
        if let Some(native) = &self.native {
            return native.poll(ctx);
        }
        let n = self.rows.len();
        let response = ctx.input(|i| {
            if !i.focused || i.key_pressed(Key::Escape) {
                return Some(None);
            }
            for event in &i.events {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                match key {
                    Key::Tab if modifiers.shift => self.selected = (self.selected + n - 1) % n,
                    Key::ArrowDown | Key::Tab => self.selected = (self.selected + 1) % n,
                    Key::ArrowUp => self.selected = (self.selected + n - 1) % n,
                    Key::Enter | Key::Space if !repeat => {
                        return Some(Some(self.rows[self.selected].1));
                    }
                    _ => {}
                }
            }
            None
        });
        if response.is_some() {
            return response;
        }
        let mut result = None;
        let id = egui::Id::unique("tab actions").with(ctx.viewport_id());
        let bounds = ctx.content_rect();
        let size = egui::vec2(215., 60. + n as f32 * 36.).min(bounds.size());
        let pos = self.pos.min(bounds.max - size).max(bounds.min);
        let popup = egui::Modal::new(id)
            .area(
                egui::Area::new(id)
                    .fixed_pos(pos)
                    .movable(false)
                    .order(egui::Order::Foreground)
                    .fade_in(false),
            )
            .backdrop_color(egui::Color32::TRANSPARENT)
            .show(ctx, |ui| {
                crate::dialog::apply(ui);
                ui.set_width((size.x - 18.).max(1.));
                ui.add(egui::Label::new(egui::RichText::new(&self.title).weak()).truncate());
                for (j, &(label, choice)) in self.rows.iter().enumerate() {
                    if j + 1 == n {
                        ui.separator();
                    }
                    let res = ui.add_sized(
                        [ui.available_width(), 30.],
                        egui::Button::selectable(j == self.selected, label),
                    );
                    if res.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.selected = j;
                    }
                    if self.selected == j {
                        res.request_focus();
                    }
                    if res.clicked() {
                        result = Some(Some(choice));
                    }
                }
            });
        if popup.backdrop_response.clicked() || popup.backdrop_response.secondary_clicked() {
            return Some(None);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    #[test]
    fn keyboard_actions_keep_the_original_target_and_cancel_cleanly() {
        for (keys, expected) in [
            (vec![vec![Key::Enter]], Some(Choice::Edit(2))),
            (
                vec![vec![Key::ArrowDown], vec![Key::Enter]],
                Some(Choice::Manage(2)),
            ),
            (
                vec![vec![Key::ArrowUp], vec![Key::Enter]],
                Some(Choice::Close(2)),
            ),
            (vec![vec![Key::Escape]], None),
            (
                vec![vec![Key::ArrowUp], vec![Key::Tab], vec![Key::Enter]],
                Some(Choice::Edit(2)),
            ),
            (
                vec![vec![Key::ArrowDown, Key::Enter]],
                Some(Choice::Manage(2)),
            ),
            (vec![vec![Key::Enter, Key::ArrowUp]], Some(Choice::Edit(2))),
        ] {
            let ctx = egui::Context::default();
            let mut menu = Menu::new(&ctx, "Target", Items::Tab(2));
            let mut result = None;
            for frame in [vec![], vec![]].into_iter().chain(keys) {
                ctx.test_ui(
                    egui::RawInput {
                        events: frame
                            .into_iter()
                            .map(|key| egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: Default::default(),
                            })
                            .collect(),
                        ..Default::default()
                    },
                    |_| {
                        if result.is_none() {
                            result = menu.poll(&ctx);
                        }
                    },
                );
            }
            assert_eq!(result, Some(expected));
        }
    }
}
