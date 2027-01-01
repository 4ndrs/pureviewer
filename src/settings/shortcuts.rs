use super::{group, note, style};
use crate::scrollbar::StyledScroll as _;
use egui::{Align, Button, Color32, Context, Event, Id, Key, Layout, RichText, Ui, vec2};
use pureviewer::shortcuts::{Action, Bindings, Chord, Scope};
use style::Action::{Primary, Risk, Secondary};

pub(super) struct Editor {
    pub original: Bindings,
    pub draft: Bindings,
    filter: String,
    capture: Option<Capture>,
}

struct Capture {
    action: Action,
    slot: Option<usize>,
    key: Option<Chord>,
    previous: Id,
}

impl Editor {
    pub fn new(original: Bindings) -> Self {
        Self {
            draft: original.clone(),
            original,
            filter: String::new(),
            capture: None,
        }
    }

    pub fn changes(&self) -> usize {
        Action::ALL
            .iter()
            .filter(|&&a| self.original.keys(a) != self.draft.keys(a))
            .count()
    }

    pub fn restore(&mut self, ui: &mut Ui, video: bool) {
        let reset = self.draft.restored(video);
        let title = RichText::new(if ui.available_width() < 132. {
            "Reset"
        } else {
            "Restore defaults"
        })
        .size(13.);
        if ui
            .add_enabled(
                self.draft != reset,
                Secondary.button(Button::new(title).frame_when_inactive(false)),
            )
            .clicked()
        {
            self.draft = reset;
        }
    }

    pub fn tools(&mut self, ui: &mut Ui) -> bool {
        let compact = ui.available_height() < 185.;
        ui.add_space(if compact { 3. } else { 12. });
        let field = ui.add_sized(
            [ui.available_width(), if compact { 24. } else { 30. }],
            egui::TextEdit::singleline(&mut self.filter)
                .desired_width(f32::INFINITY)
                .hint_text("Find action or key"),
        );
        style::field_edge(ui, &field);
        if !compact {
            note(
                ui,
                "Select a key to change or remove it. Use + to add another.",
            );
        }
        field.changed()
    }

    pub fn rows(&mut self, ui: &mut Ui, video: bool) {
        let q = self.filter.trim().to_lowercase();
        let matches = |s: &str| s.to_lowercase().contains(&q);
        let mut group_shown = None;
        for &action in Action::ALL {
            let keys = self.draft.keys(action);
            let scope = action.scope();
            if scope == Scope::Video && !video {
                continue;
            }
            if !matches(action.name())
                && !matches(scope.name())
                && !keys.iter().any(|key| matches(&key.label(false)))
            {
                continue;
            }
            if group_shown != Some(scope) {
                let hint = match scope {
                    Scope::Image => None,
                    Scope::Video => Some("Videos only"),
                    Scope::Gallery => Some("Enter can do something different here"),
                    Scope::Both => Some("Active in either view"),
                };
                group(ui, scope.name(), hint.map(|s| RichText::new(s).weak()));
                group_shown = Some(scope);
            }
            ui.push_id(action, |ui| {
                ui.add_space(6.);
                let title = RichText::new(action.name());
                let title = if keys != action.defaults() {
                    title.color(ui.visuals().hyperlink_color)
                } else {
                    title
                };
                let mut controls = |ui: &mut Ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 4.);
                    ui.spacing_mut().button_padding.x = 8.;
                    ui.with_layout(
                        Layout::right_to_left(Align::Center).with_main_wrap(true),
                        |ui| {
                            let mut button =
                                |ui: &mut Ui,
                                 slot: Option<usize>,
                                 text: &str,
                                 description: String| {
                                    let response =
                                        keycap(ui, text, slot.is_none()).on_hover_text(description);
                                    if response.clicked() {
                                        ui.memory_mut(|m| m.stop_text_input());
                                        self.capture = Some(Capture {
                                            action,
                                            slot,
                                            key: None,
                                            previous: response.id,
                                        });
                                    }
                                };
                            button(ui, None, "+", format!("Add shortcut to {}", action.name()));
                            if keys.is_empty() {
                                ui.weak("Unassigned");
                            }
                            for (slot, key) in keys.iter().enumerate().rev() {
                                let text = key.label(false);
                                button(
                                    ui,
                                    Some(slot),
                                    &text,
                                    format!("Change {text} for {}", action.name()),
                                );
                            }
                        },
                    );
                };
                if ui.available_width() < 370. {
                    ui.label(title);
                    ui.add_space(4.);
                    ui.horizontal(controls);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(title);
                        controls(ui);
                    });
                }
                ui.add_space(6.);
            });
        }
        if group_shown.is_none() {
            ui.weak("No shortcuts found");
        }
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn dialog(&mut self, ctx: &Context, video: bool) {
        let Some(capture) = &mut self.capture else {
            return;
        };
        let mut close = false;
        let focused = ctx.memory(|m| m.focused().is_some());
        // Take input before rendering buttons. Return and Space record a
        // binding until Tab puts focus on a dialog action.
        ctx.input_mut(|input| {
            // egui-winit emits the printable symbol immediately after its key
            // press. Never carry a pending key across events or frames.
            let mut pending: Option<Chord> = None;
            input.events.retain(|event| {
                let previous = pending.take();
                match event {
                    Event::Text(text) => {
                        if let Some(chord) = previous {
                            capture.key = Some(chord.with_punctuation(text));
                        }
                    }
                    Event::Key {
                        key: Key::Tab,
                        modifiers,
                        ..
                    } if !modifiers.ctrl => return true,
                    Event::Key {
                        key: Key::Escape,
                        pressed: true,
                        ..
                    } => close = true,
                    Event::Key {
                        key: Key::Enter | Key::Space,
                        repeat: false,
                        ..
                    } if focused => return true,
                    Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } => {
                        let key = Chord::new(*key, *modifiers);
                        if !key.modifier_only() {
                            capture.key = Some(key);
                            pending = Some(key);
                        }
                    }
                    Event::Copy | Event::Cut | Event::Paste(_) => {
                        capture.key = Some(Chord::new(Key::Copy, egui::Modifiers::NONE));
                    }
                    Event::Key { .. } => {}
                    _ => return true,
                }
                false
            })
        });
        let action = capture.action;
        let slot = capture.slot;
        let response = egui::Modal::new(Id::unique("Capture shortcut"))
            .frame(style::frame(ctx).inner_margin(16))
            .show(ctx, |ui| {
                ui.ctx().move_to_top(ui.layer_id());
                style::apply(ui);
                ui.set_width((ctx.content_rect().width() - 54.).clamp(120., 394.));
                ui.set_max_height((ctx.content_rect().height() - 54.).max(30.));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 54.).max(30.))
                    .min_scrolled_height(1.)
                    .show_styled(ui, |ui| {
                        let title = slot.map_or_else(
                            || "Add shortcut".into(),
                            |i| format!("Change {}", self.draft.keys(action)[i].label(false)),
                        );
                        ui.heading(title);
                        ui.weak(format!("{} · {}", action.scope().name(), action.name()));
                        ui.add_space(8.);
                        egui::Frame::new()
                            .fill(ui.visuals().extreme_bg_color)
                            .stroke((1., ui.visuals().hyperlink_color))
                            .corner_radius(6)
                            .show(ui, |ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 76.),
                                    egui::Sense::hover(),
                                );
                                if let Some(key) = capture.key {
                                    let text = key.label(false);
                                    let width = ui
                                        .painter()
                                        .layout_no_wrap(
                                            text.clone(),
                                            egui::FontId::proportional(16.),
                                            ui.visuals().text_color(),
                                        )
                                        .size()
                                        .x
                                        + 24.;
                                    let cap = egui::Rect::from_center_size(
                                        rect.center(),
                                        vec2(width.clamp(40., rect.width().max(40.)), 36.),
                                    );
                                    ui.put(
                                        cap,
                                        key_button(ui, &text, 16.).sense(egui::Sense::hover()),
                                    );
                                    key_edge(ui, cap);
                                } else {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        if rect.width() < 212. {
                                            "Press a key"
                                        } else {
                                            "Press a key or combination"
                                        },
                                        egui::FontId::proportional(16.),
                                        ui.visuals().text_color(),
                                    );
                                }
                            });
                        ui.add_space(8.);
                        let valid = if let Some(key) = capture.key {
                            match self.draft.check_for(action, slot, key, video) {
                                Err(message) => {
                                    ui.colored_label(danger(ui), message);
                                    false
                                }
                                Ok(()) => {
                                    if let Some(other) = self.draft.resolve(Scope::Both, key)
                                        && other != action
                                    {
                                        ui.label(format!(
                                            "Available here. In {}, {} still runs {}.",
                                            other.scope().name().to_lowercase(),
                                            key.label(false),
                                            other.name()
                                        ));
                                    } else {
                                        ui.label(format!("Available for {}.", action.name()));
                                    }
                                    true
                                }
                            }
                        } else {
                            ui.label("Use Tab to reach the buttons.");
                            false
                        };
                        note(ui, "Press another key to retry. Esc cancels.");
                        ui.horizontal_wrapped(|ui| {
                            if slot.is_some()
                                && ui.add(Risk.button(Button::new("Remove"))).clicked()
                            {
                                close = self.draft.edit(action, slot, None).is_ok();
                            }
                            let width = 70.;
                            let gap = ui.available_size_before_wrap().x
                                - 2. * width
                                - ui.spacing().item_spacing.x;
                            if gap > 0. {
                                ui.add_space(gap);
                            }
                            close |= ui
                                .add(
                                    Secondary
                                        .button(Button::new("Cancel").min_size(vec2(width, 30.))),
                                )
                                .clicked();
                            let label = if slot.is_some() { "Replace" } else { "Add" };
                            let role = if valid { Primary } else { Secondary };
                            let confirm = ui.add_enabled(
                                valid,
                                role.button(Button::new(label).min_size(vec2(width, 30.))),
                            );
                            if confirm.clicked() {
                                close = self.draft.edit(action, slot, capture.key).is_ok();
                            }
                        });
                        style::reveal_focus(ui);
                    });
            });
        if close || response.backdrop_response.clicked() {
            ctx.memory_mut(|m| m.request_focus(capture.previous));
            self.capture = None;
            ctx.request_repaint();
        }
    }
}

fn danger(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(255, 166, 151)
    } else {
        Color32::from_rgb(153, 43, 26)
    }
}

fn keycap(ui: &mut Ui, text: &str, add: bool) -> egui::Response {
    let dark = ui.visuals().dark_mode;

    let accent = ui.visuals().hyperlink_color;
    let button = if add {
        Button::new(RichText::new(text).size(18.).color(accent))
            .fill(
                Color32::from_gray(if dark { 48 } else { 250 }).lerp_to_gamma(
                    ui.visuals().selection.bg_fill,
                    if dark { 0.22 } else { 0.12 },
                ),
            )
            .min_size(vec2(30., 30.))
    } else {
        key_button(ui, text, 13.).min_size(vec2(32., 30.))
    };
    let response = ui.add(button);
    let rect = response.rect;
    if !add {
        key_edge(ui, rect);
    }
    if response.has_focus() || response.hovered() {
        ui.painter().rect_stroke(
            rect.expand(1.),
            5.,
            (if response.has_focus() { 2. } else { 1. }, accent),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn key_button(ui: &Ui, text: &str, size: f32) -> Button<'static> {
    let gray = |a, b| Color32::from_gray(if ui.visuals().dark_mode { a } else { b });
    Button::new(RichText::new(text).size(size).color(gray(242, 32)))
        .fill(gray(51, 250))
        .stroke((1., gray(85, 171)))
}

fn key_edge(ui: &Ui, rect: egui::Rect) {
    let color = Color32::from_gray(if ui.visuals().dark_mode { 96 } else { 148 });
    ui.painter().hline(
        (rect.left() + 4.)..=(rect.right() - 4.),
        rect.bottom() - 1.,
        (2., color),
    );
}
