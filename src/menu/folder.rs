use super::classic::{self, Colors};
use crate::Depth;
use crate::dialog::{
    self,
    Action::{Primary, Secondary},
};
use crate::scrollbar::StyledScroll as _;
use eframe::egui::{self, Color32, Context, Key, Stroke, Ui, vec2};

pub(super) struct Options {
    pub(super) add: bool,
    pub(super) include_hidden: bool,
    limit: String,
    unlimited: bool,
    focus: bool,
    #[cfg(target_os = "macos")]
    submitted: Option<Depth>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            add: false,
            include_hidden: false,
            limit: "1".into(),
            unlimited: false,
            focus: true,
            #[cfg(target_os = "macos")]
            submitted: None,
        }
    }
}

const ROW_WIDTH: f32 = 228.;

pub(super) enum Outcome {
    Open,
    Cancel,
    Choose(Depth),
}

fn panel_style(ui: &mut Ui, colors: &Colors) {
    let style = ui.style_mut();
    style.visuals.disabled_alpha = dialog::DISABLED_ALPHA;
    style.override_font_id = Some(classic::font());
    style.spacing.interact_size.y = 24.;
    style.visuals.selection.stroke = Stroke::new(1.5, colors.blue);
    style.visuals.selection.bg_fill = colors.blue.gamma_multiply(0.25);
    let widgets = &mut style.visuals.widgets;
    widgets.noninteractive.fg_stroke.color = colors.text;
    widgets.noninteractive.bg_stroke = Stroke::new(1., colors.line);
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
        #[cfg(target_os = "macos")]
        if let Some(depth) = self.submitted {
            return if ctx.input(|i| i.focused) {
                Outcome::Choose(depth)
            } else {
                Outcome::Open
            };
        }
        if crate::dialog_window::separate(ctx) {
            let dialog = if self.add {
                crate::dialog_window::ADD_FOLDERS
            } else {
                crate::dialog_window::OPEN_FOLDER
            };
            let unified = crate::dialog_window::unified(ctx);
            let outcome = crate::dialog_window::window(
                ctx,
                dialog,
                if unified { [362., 280.] } else { [332., 242.] },
                false,
                |ui| {
                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                        return Outcome::Cancel;
                    }
                    ui.input_mut(|i| {
                        i.events.retain(|e| {
                            !matches!(
                                e,
                                egui::Event::Key {
                                    key: Key::Enter,
                                    repeat: true,
                                    ..
                                }
                            )
                        })
                    });
                    panel_style(ui, &Colors::new(ui.visuals().dark_mode));
                    if unified {
                        ui.painter().text(
                            ui.max_rect().center_top() + vec2(0., 24.),
                            egui::Align2::CENTER_CENTER,
                            dialog.title,
                            egui::FontId::proportional(16.),
                            ui.visuals().text_color(),
                        );
                    }
                    egui::Frame::new()
                        .inner_margin(if unified {
                            egui::Margin {
                                top: 52,
                                bottom: 16,
                                left: 20,
                                right: 20,
                            }
                        } else {
                            egui::Margin::same(16)
                        })
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .show_styled(ui, |ui| self.controls(ui))
                                .inner
                        })
                        .inner
                },
            )
            .unwrap_or(Outcome::Cancel);
            // rfd restores the key window when its sheet finishes. Let AppKit
            // focus the viewer first, or it resurrects the retired dialog.
            #[cfg(target_os = "macos")]
            if let Outcome::Choose(depth) = outcome {
                self.submitted = Some(depth);
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
                return Outcome::Open;
            }
            return outcome;
        }
        let window = ctx.content_rect().size();
        let frame_space = 10.;
        // Grow the inset only after both depth choices fit side by side.
        let spare = window.x - frame_space - ROW_WIDTH;
        let margin = (spare / 2.).clamp(7., 14.) as i8;
        let inset = frame_space + 2. * f32::from(margin);
        let size = (window - egui::Vec2::splat(inset)).max(egui::Vec2::splat(1.));
        let id = egui::Id::unique("folder depth").with(ctx.viewport_id());
        // Holding Enter while opening the dialog must not confirm it.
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
        let modal = dialog::modal(ctx, id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(dialog::frame(ctx).inner_margin(margin))
            .show(ctx, |ui| {
                panel_style(ui, &Colors::new(dark));
                ui.set_width(size.x.min(284.));
                ui.set_max_height(size.y);
                egui::ScrollArea::vertical()
                    .min_scrolled_height(1.)
                    .show_styled(ui, |ui| {
                        let outcome = self.controls(ui);
                        dialog::reveal_focus(ui);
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

    fn limit(&self) -> Option<u32> {
        self.limit.parse().ok().filter(|n| *n >= 1)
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
            ui.place(rect, |ui: &mut Ui| {
                let button =
                    egui::Button::new(egui::RichText::new(label).size(18.)).corner_radius(radius);
                ui.add_enabled(enabled, Secondary.button(button))
            })
            .clicked()
        };
        let lower = self.limit().filter(|n| *n > 1);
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
        // lost_focus also stays true on the pass after Tab moved to a button.
        enter
            && (number.has_focus() || (number.lost_focus() && ui.memory(|m| m.focused().is_none())))
    }

    fn controls(&mut self, ui: &mut Ui) -> Outcome {
        let colors = Colors::new(ui.visuals().dark_mode);
        let compact = ui.available_width() < ROW_WIDTH;
        ui.spacing_mut().item_spacing.y = 0.;
        if !crate::dialog_window::separate(ui.ctx()) {
            ui.label(
                egui::RichText::new(if self.add {
                    "Add Folders"
                } else {
                    "Open Folder"
                })
                .size(if compact { 15. } else { 17. })
                .strong()
                .color(colors.text),
            );
            ui.add_space(if compact { 1. } else { 3. });
        }
        ui.label(
            egui::RichText::new("The chosen folder is level 1")
                .size(if compact { 12. } else { 13. })
                .color(colors.soft),
        );
        ui.add_space(if compact { 6. } else { 14. });
        self.mode(ui, &colors, compact);
        ui.add_space(if compact { 6. } else { 12. });
        // Enter also works before the first focus pass or after a pointer click.
        let default_enter = (self.focus || ui.memory(|m| m.focused().is_none()))
            && ui.input(|i| i.key_pressed(Key::Enter));
        let submit = ui
            .add_enabled_ui(!self.unlimited, |ui| self.stepper(ui, &colors))
            .inner;
        let depth = if self.unlimited {
            Some(Depth::Recursive)
        } else {
            self.limit().map(|limit| match limit {
                1 => Depth::Shallow,
                n => Depth::Limited(n),
            })
        };
        if depth.is_none() {
            ui.add_space(6.);
            ui.label(
                egui::RichText::new("Enter a whole number from 1 to 4,294,967,295.")
                    .size(13.)
                    .color(colors.text),
            );
        }
        ui.add_space(if compact { 6. } else { 12. });
        dialog::switch(
            ui,
            &mut self.include_hidden,
            "Include hidden files and folders",
        );
        ui.add_space(if compact { 8. } else { 16. });
        Self::actions(ui, compact, depth, submit || default_enter)
    }

    fn actions(ui: &mut Ui, compact: bool, depth: Option<Depth>, submit: bool) -> Outcome {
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
        // Keep Tab moving from the switch to Choose and then Cancel in either layout.
        let choose = ui.place(primary, |ui: &mut Ui| {
            ui.add_enabled(
                depth.is_some(),
                Primary.button(egui::Button::new("Choose Folder…")),
            )
        });
        if (choose.clicked() || submit)
            && let Some(depth) = depth
        {
            return Outcome::Choose(depth);
        }
        let cancel = ui.place(secondary, Secondary.button(egui::Button::new("Cancel")));
        if cancel.clicked() {
            Outcome::Cancel
        } else {
            Outcome::Open
        }
    }
}
