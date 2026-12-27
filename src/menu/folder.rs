use super::classic::{self, Colors};
use crate::Depth;
use eframe::egui::{self, Color32, Context, Key, Stroke, Ui, vec2};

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

fn preset(ui: &mut Ui, label: &str, selected: bool, custom: bool) -> egui::Response {
    let width = ui.available_width();
    let title = ui.painter().layout(
        label.into(),
        classic::font(),
        Color32::PLACEHOLDER,
        (width - if custom { 42. } else { 30. }).max(1.),
    );
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, (title.size().y + 4.).max(24.)),
        egui::Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    let colors = Colors::new(ui.visuals().dark_mode);
    let painter = ui.painter();
    let text = if selected {
        painter.rect_filled(rect, 6., colors.blue);
        classic::check(painter, rect.left_center() + vec2(6., 0.), Color32::WHITE);
        Color32::WHITE
    } else {
        if response.hovered() {
            painter.rect_filled(rect, 6., colors.line);
        }
        colors.text
    };
    painter.galley(
        rect.left_center() + vec2(21., -title.size().y * 0.5),
        title,
        text,
    );
    if custom {
        classic::chevron(painter, rect.right_center() - vec2(10., 0.), text);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn caption(ui: &mut Ui, label: &str) {
    let colors = Colors::new(ui.visuals().dark_mode);
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(7, 4))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(13.).color(colors.soft));
        });
}

fn panel_style(ui: &mut Ui, colors: &Colors) {
    let style = ui.style_mut();
    style.override_font_id = Some(classic::font());
    style.spacing.item_spacing.y = 1.;
    style.spacing.interact_size.y = 24.;
    style.spacing.icon_width = 15.;
    style.spacing.icon_spacing = 6.;
    style.visuals.selection.stroke = Stroke::new(1.5, colors.blue);
    style.visuals.selection.bg_fill = colors.blue.gamma_multiply(0.25);
    let widgets = &mut style.visuals.widgets;
    widgets.noninteractive.fg_stroke.color = colors.text;
    widgets.inactive.fg_stroke = Stroke::new(1.6, colors.text);
    widgets.inactive.bg_fill = colors.surface;
    widgets.inactive.weak_bg_fill = colors.line.gamma_multiply(0.35);
    widgets.inactive.corner_radius = 6.into();
    widgets.inactive.bg_stroke = Stroke::new(1., colors.soft);
    for widget in [&mut widgets.hovered, &mut widgets.active] {
        widget.fg_stroke = Stroke::new(1.6, colors.text);
        widget.bg_fill = colors.surface;
        widget.weak_bg_fill = colors.line;
        widget.corner_radius = 6.into();
        widget.expansion = 0.;
        widget.bg_stroke = Stroke::new(2., colors.blue);
    }
}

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
        let dark = ctx.global_style().visuals.dark_mode;
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(super::surface(dark, true))
            .show(ctx, |ui| {
                panel_style(ui, &Colors::new(dark));
                ui.set_width(size.x.min(260.));
                ui.set_max_height(size.y);
                egui::ScrollArea::vertical()
                    .min_scrolled_height(1.)
                    .show(ui, |ui| {
                        let outcome = match &mut self.custom {
                            Some(custom) => custom.show(ui),
                            None => self.presets(ui),
                        };
                        if let Some(control) = ui
                            .memory(|m| m.focused())
                            .and_then(|id| ui.ctx().read_response(id))
                            && control.layer_id == ui.layer_id()
                            && control.gained_focus()
                        {
                            control.scroll_to_me(None);
                        }
                        outcome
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
        let hidden = egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.checkbox(&mut self.include_hidden, "Include hidden files and folders")
            })
            .inner;
        super::separator(ui);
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
            let response = preset(ui, label, selected, presets[index].1.is_none());
            if down || up {
                response.surrender_focus();
                if selected {
                    response.scroll_to_me(None);
                }
            } else if response.has_focus() && !selected {
                // Shift+Tab can move focus on the frame after the key press.
                self.selected = index;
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
        super::separator(ui);
        caption(
            ui,
            "Applies to every selected folder. Each starts at level 1. Only names starting with a dot count as hidden.",
        );
        Outcome::Open
    }
}

impl Custom {
    fn limit(&self) -> Option<u32> {
        self.limit.parse().ok().filter(|n| *n >= 2)
    }

    fn show(&mut self, ui: &mut Ui) -> Outcome {
        let colors = Colors::new(ui.visuals().dark_mode);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Include subfolders")
                        .color(colors.text)
                        .strong(),
                );
                ui.radio_value(&mut self.unlimited, true, "All subfolders");
                ui.radio_value(&mut self.unlimited, false, "Max depth");
            });
        let mut submit = false;
        if !self.unlimited {
            ui.horizontal_wrapped(|ui| {
                let step = vec2(24., 24.);
                ui.spacing_mut().item_spacing.x = 4.;
                ui.spacing_mut().button_padding = vec2(4., 2.);
                let field = (ui.available_width() - 2. * (step.x + 4.) - 8.).clamp(20., 86.);
                let lower = self.limit().filter(|n| *n > 2);
                if ui
                    .add_enabled(lower.is_some(), egui::Button::new("−").min_size(step))
                    .clicked()
                    && let Some(n) = lower
                {
                    self.limit = (n - 1).to_string();
                }
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let number = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.limit)
                            .desired_width(field)
                            .align(egui::Align2::CENTER_CENTER),
                    )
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
                    .add_enabled(higher.is_some(), egui::Button::new("+").min_size(step))
                    .clicked()
                    && let Some(n) = higher
                {
                    self.limit = n.to_string();
                }
            });
        }
        caption(ui, "The chosen folder is level 1");
        let depth = if self.unlimited {
            Some(Depth::Recursive)
        } else {
            self.limit().map(Depth::Limited)
        };
        if depth.is_none() {
            ui.label("Enter a whole number from 2 to 4294967295.");
        }
        super::separator(ui);
        ui.spacing_mut().item_spacing.y = 4.;
        let size = vec2(ui.available_width(), 26.);
        let choose = if depth.is_some() {
            egui::Button::new(egui::RichText::new("Choose Folder…").color(Color32::WHITE))
                .fill(colors.blue)
        } else {
            egui::Button::new("Choose Folder…")
        };
        let choose = ui.add_enabled(depth.is_some(), choose.min_size(size));
        if choose.has_focus() || choose.hovered() {
            ui.painter().rect_stroke(
                choose.rect.shrink(2.),
                4.,
                (1., Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        if (choose.clicked() || submit)
            && let Some(depth) = depth
        {
            return Outcome::Choose(depth);
        }
        if ui.add(egui::Button::new("Cancel").min_size(size)).clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    }
}
