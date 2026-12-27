use crate::Depth;
use eframe::egui::{self, Context, Key, Ui};

#[derive(Default)]
pub(super) struct Options {
    selected: usize,
    pub(super) add: bool,
    pub(super) include_hidden: bool,
    custom: Option<Custom>,
}

struct Custom {
    limit: String,
    unlimited: bool,
    focus: bool,
}

pub(super) enum Outcome {
    Open,
    Cancel,
    Choose(Depth),
}

const PRESETS: [(&str, Option<Depth>); 5] = [
    ("This folder only", Some(Depth::Shallow)),
    ("One level down", Some(Depth::Limited(2))),
    ("Two levels down", Some(Depth::Limited(3))),
    ("All subfolders", Some(Depth::Recursive)),
    ("Custom depth…", None),
];

impl Options {
    pub(super) fn for_add() -> Self {
        Self {
            add: true,
            ..Default::default()
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Outcome {
        let size = (ctx.content_rect().size() - egui::Vec2::splat(18.)).max(egui::Vec2::splat(1.));
        let id = egui::Id::unique(("folder depth", self.custom.is_some()));
        // Holding Enter while opening either step must not confirm the next.
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter,
                        repeat: true,
                        ..
                    }
                )
            })
        });
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let modal = egui::Modal::new(id).show(ctx, |ui| {
            ui.set_width(size.x.min(260.));
            ui.set_max_height(size.y);
            egui::ScrollArea::vertical()
                .min_scrolled_height(1.)
                .show(ui, |ui| match &mut self.custom {
                    Some(custom) => custom.show(ui),
                    None => self.presets(ui),
                })
                .inner
        });
        if escape || modal.should_close() {
            Outcome::Cancel
        } else {
            modal.inner
        }
    }

    fn presets(&mut self, ui: &mut Ui) -> Outcome {
        let presets = &PRESETS;
        let hidden = ui.checkbox(&mut self.include_hidden, "Include hidden files and folders");
        ui.separator();
        // Enter follows the highlighted row. Consume it before egui can also
        // activate a button that held focus during arrow-key navigation.
        let checkbox_focused = hidden.has_focus();
        let (down, up, enter) = ui.input_mut(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                !checkbox_focused && i.consume_key(egui::Modifiers::NONE, Key::Enter),
            )
        });
        if down || up {
            hidden.surrender_focus();
            self.selected =
                (self.selected + if down { 1 } else { presets.len() - 1 }) % presets.len();
        }
        let mut clicked = None;
        for (index, (label, _)) in presets.iter().copied().enumerate() {
            let selected = index == self.selected;
            let response = ui.add(
                egui::Button::new(label)
                    .wrap()
                    .selected(selected)
                    .min_size(egui::vec2(ui.available_width(), 24.)),
            );
            if down || up {
                response.surrender_focus();
                if selected {
                    response.scroll_to_me(None);
                }
            } else if response.has_focus() && !selected {
                // Shift+Tab can move focus on the frame after the key press.
                self.selected = index;
                response.scroll_to_me(None);
                ui.ctx().request_repaint();
            }
            if response.clicked() {
                clicked = Some(index);
            }
        }
        if let Some(index) = clicked.or(enter.then_some(self.selected)) {
            if let Some(depth) = presets[index].1 {
                return Outcome::Choose(depth);
            }
            self.custom = Some(Custom {
                limit: "4".into(),
                unlimited: false,
                focus: true,
            });
            ui.ctx().request_repaint();
        }
        ui.weak("Applies to every selected folder. Each starts at level 1. Only names starting with a dot count as hidden.");
        Outcome::Open
    }
}

impl Custom {
    fn limit(&self) -> Option<u32> {
        self.limit.parse().ok().filter(|n| *n >= 2)
    }

    fn show(&mut self, ui: &mut Ui) -> Outcome {
        ui.strong("Include subfolders");
        ui.radio_value(&mut self.unlimited, true, "All subfolders");
        ui.radio_value(&mut self.unlimited, false, "Max depth");
        let mut submit = false;
        if !self.unlimited {
            ui.horizontal_wrapped(|ui| {
                let lower = self.limit().filter(|n| *n > 2);
                if ui
                    .add_enabled(lower.is_some(), egui::Button::new("−"))
                    .clicked()
                    && let Some(n) = lower
                {
                    self.limit = (n - 1).to_string();
                }
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let number = ui
                    .add(egui::TextEdit::singleline(&mut self.limit).desired_width(86.))
                    .accessible_name("Maximum depth");
                if !ui.is_sizing_pass() && std::mem::take(&mut self.focus) {
                    let mut state = egui::text_edit::TextEditState::default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::select_all_str(
                            &self.limit,
                        )));
                    state.store(ui.ctx(), number.id);
                    number.request_focus();
                }
                submit = enter && (number.has_focus() || number.lost_focus());
                let higher = self.limit().and_then(|n| n.checked_add(1));
                if ui
                    .add_enabled(higher.is_some(), egui::Button::new("+"))
                    .clicked()
                    && let Some(n) = higher
                {
                    self.limit = n.to_string();
                }
            });
        }
        ui.weak("The chosen folder is level 1");
        let depth = if self.unlimited {
            Some(Depth::Recursive)
        } else {
            self.limit().map(Depth::Limited)
        };
        if depth.is_none() {
            ui.label("Enter a whole number from 2 to 4294967295.");
        }
        let choose = ui.add_enabled(depth.is_some(), egui::Button::new("Choose Folder…"));
        if (choose.clicked() || submit)
            && let Some(depth) = depth
        {
            return Outcome::Choose(depth);
        }
        if ui.button("Cancel").clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    }
}
