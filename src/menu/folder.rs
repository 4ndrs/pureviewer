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

const CUSTOM_ROW_WIDTH: f32 = 228.;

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
        let window = ctx.content_rect().size();
        let frame_space = 10.;
        let (margin, width) = if self.custom.is_some() {
            // Grow the inset only after both choices fit side by side.
            let spare = window.x - frame_space - CUSTOM_ROW_WIDTH;
            ((spare / 2.).clamp(7., 14.) as i8, 284.)
        } else {
            (4, 260.)
        };
        let inset = frame_space + 2. * f32::from(margin);
        let size = (window - egui::Vec2::splat(inset)).max(egui::Vec2::splat(1.));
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
            .frame(super::surface(dark, true).inner_margin(margin))
            .show(ctx, |ui| {
                panel_style(ui, &Colors::new(dark));
                ui.set_width(size.x.min(width));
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

    fn mode(&mut self, ui: &mut Ui, colors: &Colors, compact: bool) {
        let (_, track) =
            ui.allocate_space(vec2(ui.available_width(), if compact { 56. } else { 34. }));
        ui.painter()
            .rect_filled(track, 8., colors.line.gamma_multiply(0.55));
        let inner = track.shrink(2.);
        let (all, max) = if compact {
            (
                inner.with_max_y(inner.center().y),
                inner.with_min_y(inner.center().y),
            )
        } else {
            (
                inner.with_max_x(inner.center().x),
                inner.with_min_x(inner.center().x),
            )
        };
        let choices = [(all, "All subfolders", true), (max, "Max depth", false)].map(
            |(rect, label, unlimited)| {
                let response = ui
                    .interact(rect, ui.make_persistent_id(label), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    self.unlimited = unlimited;
                }
                (response, label, unlimited)
            },
        );
        // Resolve both interactions before painting and announcing either choice.
        for (response, label, unlimited) in choices {
            let rect = response.rect;
            let selected = self.unlimited == unlimited;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label)
            });
            let ink = if selected {
                Color32::WHITE
            } else {
                colors.text
            };
            if selected {
                ui.painter().rect_filled(rect, 6., colors.blue);
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 6., colors.line);
            }
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                classic::font(),
                ink,
            );
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(1.5),
                    5.,
                    (1.5, if selected { ink } else { colors.blue }),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    fn stepper(&mut self, ui: &mut Ui, colors: &Colors) -> bool {
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 32.));
        // Reserve ten digits and the field margins before widening the step buttons.
        let side = ((row.width() - 84.) * 0.5)
            .clamp(20., 42.)
            .min(row.width() * 0.25);
        ui.spacing_mut().button_padding.x = 0.;
        let field = row.shrink2(vec2(side, 0.));
        let fill = if ui.visuals().dark_mode {
            Color32::from_gray(31)
        } else {
            Color32::WHITE
        };
        ui.painter().rect_filled(row, 6., fill);
        let step = |ui: &mut Ui, label: &str, enabled: bool, rect, radius| {
            let response = ui.place(rect, |ui: &mut Ui| {
                ui.add_enabled(
                    enabled,
                    egui::Button::new(egui::RichText::new(label).size(18.))
                        .stroke(Stroke::NONE)
                        .corner_radius(radius),
                )
            });
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(1.),
                    radius,
                    (1.5, colors.blue),
                    egui::StrokeKind::Inside,
                );
            }
            response.clicked()
        };
        let lower = self.limit().filter(|n| *n > 2);
        if step(
            ui,
            "−",
            lower.is_some(),
            row.with_max_x(field.left()),
            egui::CornerRadius {
                nw: 6,
                sw: 6,
                ..Default::default()
            },
        ) && let Some(n) = lower
        {
            self.limit = (n - 1).to_string();
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        ui.visuals_mut().selection.bg_fill = colors.blue;
        ui.visuals_mut().selection.stroke.color = Color32::WHITE;
        let number = ui
            .place(
                field,
                egui::TextEdit::singleline(&mut self.limit)
                    .interactive(!self.unlimited)
                    .frame(egui::Frame::NONE.inner_margin(2))
                    .desired_width(field.width())
                    .align(egui::Align2::CENTER_CENTER),
            )
            .accessible_name("Maximum depth");
        if !ui.is_sizing_pass() && std::mem::take(&mut self.focus) {
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.limit)));
            state.store(ui.ctx(), number.id);
            number.request_focus();
        }
        let higher = self.limit().and_then(|n| n.checked_add(1));
        if step(
            ui,
            "+",
            higher.is_some(),
            row.with_min_x(field.right()),
            egui::CornerRadius {
                ne: 6,
                se: 6,
                ..Default::default()
            },
        ) && let Some(n) = higher
        {
            self.limit = n.to_string();
        }
        for x in [field.left(), field.right()] {
            ui.painter().vline(x, row.y_range(), (1., colors.line));
        }
        let border = if number.has_focus() {
            (1.5, colors.blue)
        } else {
            (1., colors.line)
        };
        ui.painter()
            .rect_stroke(row, 6., border, egui::StrokeKind::Inside);
        enter && (number.has_focus() || number.lost_focus())
    }

    fn show(&mut self, ui: &mut Ui) -> Outcome {
        let colors = Colors::new(ui.visuals().dark_mode);
        let compact = ui.available_width() < CUSTOM_ROW_WIDTH;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.label(
            egui::RichText::new("Custom depth")
                .size(if compact { 15. } else { 17. })
                .strong()
                .color(colors.text),
        );
        ui.add_space(if compact { 1. } else { 3. });
        ui.label(
            egui::RichText::new("The chosen folder is level 1")
                .size(if compact { 12. } else { 13. })
                .color(colors.soft),
        );
        ui.add_space(if compact { 6. } else { 14. });
        self.mode(ui, &colors, compact);
        ui.add_space(if compact { 6. } else { 12. });
        let submit = ui
            .add_enabled_ui(!self.unlimited, |ui| self.stepper(ui, &colors))
            .inner;
        let depth = if self.unlimited {
            Some(Depth::Recursive)
        } else {
            self.limit().map(Depth::Limited)
        };
        if depth.is_none() {
            ui.add_space(6.);
            ui.label(
                egui::RichText::new("Enter a whole number from 2 to 4,294,967,295.")
                    .size(13.)
                    .color(colors.text),
            );
        }
        ui.add_space(if compact { 8. } else { 18. });
        Self::actions(ui, &colors, compact, depth, submit)
    }

    fn actions(
        ui: &mut Ui,
        colors: &Colors,
        compact: bool,
        depth: Option<Depth>,
        submit: bool,
    ) -> Outcome {
        let (_, footer) =
            ui.allocate_space(vec2(ui.available_width(), if compact { 70. } else { 32. }));
        let (primary, secondary) = if compact {
            (
                footer.with_max_y(footer.top() + 32.),
                footer.with_min_y(footer.bottom() - 32.),
            )
        } else {
            let split = footer.left() + footer.width() * 0.43;
            (footer.with_min_x(split + 5.), footer.with_max_x(split - 5.))
        };
        // Keep Tab moving from + to Choose and then Cancel in either layout.
        let choose = ui.place(primary, |ui: &mut Ui| {
            let button = if depth.is_some() {
                egui::Button::new(egui::RichText::new("Choose Folder…").color(Color32::WHITE))
                    .fill(colors.blue)
            } else {
                egui::Button::new("Choose Folder…")
            };
            ui.add_enabled(depth.is_some(), button.stroke(Stroke::NONE))
        });
        if choose.has_focus() || choose.hovered() {
            ui.painter().rect_stroke(
                primary.shrink(2.),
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
        let cancel = ui.place(secondary, egui::Button::new("Cancel").stroke(Stroke::NONE));
        let border = if cancel.has_focus() || cancel.hovered() {
            (1.5, colors.blue)
        } else {
            (1., colors.line)
        };
        ui.painter()
            .rect_stroke(secondary, 6., border, egui::StrokeKind::Inside);
        if cancel.clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    }
}
