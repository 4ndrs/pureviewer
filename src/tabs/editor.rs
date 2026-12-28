use super::*;
use crate::color_editor::{ColorEditor, Decision};
use crate::dialog;
use crate::scrollbar::StyledScroll as _;
use egui::{Align, Color32, Context, Id, Layout, Ui, vec2};

pub(super) const COLORS: [(&str, Color32); 8] = [
    ("Peach", Color32::from_rgb(255, 177, 138)),
    ("Mint", Color32::from_rgb(166, 234, 189)),
    ("Sky", Color32::from_rgb(155, 216, 255)),
    ("Lilac", Color32::from_rgb(198, 181, 255)),
    ("Rose", Color32::from_rgb(255, 171, 199)),
    ("Lemon", Color32::from_rgb(245, 223, 142)),
    ("Ice", Color32::from_rgb(165, 236, 234)),
    ("Pearl", Color32::from_rgb(238, 238, 237)),
];

// Adapt the small marker for contrast without changing the saved RGB value.
pub(super) fn marker(color: Color32, visuals: &egui::Visuals) -> Color32 {
    let lightness = color.intensity();
    if visuals.dark_mode {
        if lightness < 0.45 {
            return color.lerp_to_gamma(Color32::WHITE, (0.45 - lightness) / (1. - lightness));
        }
    } else if COLORS.iter().any(|&(_, c)| c == color) {
        return color.lerp_to_gamma(Color32::BLACK, 0.46);
    } else if lightness > 0.54 {
        return color.lerp_to_gamma(Color32::BLACK, 1. - 0.54 / lightness);
    }
    color
}

fn swatch(ui: &mut Ui, side: f32, name: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::accesskit::Role::RadioButton,
            ui.is_enabled(),
            selected,
            name,
        )
    });
    if selected {
        ui.painter()
            .circle_stroke(rect.center(), 12., (1.5, ui.visuals().text_color()));
    }
    if response.has_focus() || response.hovered() {
        ui.painter().rect_stroke(
            rect.expand((30. - side) / 2.),
            5.,
            (
                if response.has_focus() { 2. } else { 1. },
                ui.visuals().selection.bg_fill,
            ),
            egui::StrokeKind::Inside,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(name)
}

pub(super) fn id() -> Id {
    Id::unique("edit collection tab")
}

pub(super) struct Editor {
    index: usize,
    pub(super) name: String,
    pub(super) color: Color32,
    start: bool,
    initial_name: String,
    initial_color: Color32,
    picker: Option<ColorEditor>,
    can_save: bool,
}

impl Editor {
    pub fn new(index: usize, name: String, color: Color32, can_save: bool) -> Self {
        Self {
            index,
            initial_name: name.clone(),
            initial_color: color,
            picker: None,
            can_save,
            name,
            color,
            start: true,
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.name != self.initial_name || self.color != self.initial_color
    }

    // Consume this frame even on dismissal so Escape and Enter stop at the picker.
    pub(super) fn pick_color(&mut self, ctx: &Context) -> bool {
        let Some(picker) = &mut self.picker else {
            return false;
        };
        match picker.show(ctx) {
            Decision::Pending => return true,
            Decision::Choose([r, g, b]) => self.color = Color32::from_rgb(r, g, b),
            Decision::Dismiss => {}
        }
        self.picker = None;
        ctx.request_repaint();
        true
    }

    pub fn show(&mut self, ctx: &Context) -> Option<Option<Command>> {
        let picking = self.pick_color(ctx);
        let size = ctx.content_rect().size();
        let short = size.y < 200. || size.x < 236.;
        let space = dialog::available(size, short);
        let width = space.x.min(374.);
        let compact = space.x <= 583. || space.y < 334.;
        let (padding, bar) = dialog::spacing(width, short, compact);
        let field = id().with(ctx.viewport_id());
        let mut save =
            ctx.memory(|m| m.has_focus(field)) && ctx.input(|i| i.key_pressed(Key::Enter));
        let close_button = || dialog::Action::Risk.button(egui::Button::new("Close tab"));
        let mut close = false;
        let mut action = None;
        let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let modal = dialog::modal(ctx, id())
            .area(egui::Modal::default_area(id()).fade_in(false))
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure tab editor");
                }
                dialog::apply(ui);
                if picking {
                    ui.disable();
                }
                ui.set_width(width);
                ui.set_max_height(space.y);

                egui::ScrollArea::vertical()
                    .max_height(space.y)
                    .min_scrolled_height(1.)
                    .show_styled(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        let row = vec2(ui.available_width(), bar);
                        ui.allocate_ui_with_layout(
                            row,
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add_space(padding);
                                dialog::heading(ui, "Edit tab", compact);
                            },
                        );
                        ui.add(egui::Separator::default().spacing(0.));
                        egui::Frame::new()
                            .inner_margin(padding as i8)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.;
                                action = self.fields(ui, field);
                                if width < 236. {
                                    close = ui.add(close_button()).clicked();
                                }
                            });
                        ui.add(egui::Separator::default().spacing(0.));
                        ui.allocate_ui_with_layout(
                            row,
                            Layout::right_to_left(Align::Center).with_main_wrap(true),
                            |ui| {
                                if short {
                                    ui.spacing_mut().interact_size.y = 22.;
                                }
                                ui.add_space(padding);
                                save |= dialog::save_cancel(
                                    ui,
                                    width < 260.,
                                    if self.name.trim().is_empty() {
                                        dialog::Save::Disabled
                                    } else if self.dirty() {
                                        dialog::Save::Edited
                                    } else {
                                        dialog::Save::Unchanged
                                    },
                                );
                                if width >= 236. {
                                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                        ui.add_space(padding);
                                        close = ui.add(close_button()).clicked();
                                    });
                                }
                            },
                        );
                        dialog::reveal_focus(ui);
                    });
            });
        ctx.input_mut(|i| {
            i.events.clear();
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            i.raw.dropped_files.clear();
        });
        if picking {
            return None;
        }
        let name = self.name.trim();
        let result = if cancel || modal.response.should_close() || modal.backdrop_response.clicked()
        {
            None
        } else if action.is_some() {
            action
        } else if close {
            Some(Command::CloseAt(self.index))
        } else if save && !name.is_empty() {
            Some(Command::Customize(self.index, name.to_owned(), self.color))
        } else {
            return None;
        };
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(field));
        ctx.request_repaint();
        Some(result)
    }

    pub(super) fn basic(&mut self, ui: &mut Ui, field: Id) {
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .id(field)
                .desired_width(f32::INFINITY)
                .margin(6),
        );
        if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.name)));
            state.store(ui.ctx(), field);
            response.request_focus();
        }
        dialog::field_edge(ui, &response);
        ui.horizontal_wrapped(|ui| {
            // Keep a single row when the original 26-point targets still fit.
            let slots = (COLORS.len() + 1) as f32;
            let gap = ((ui.available_width() - 26. * slots) / (slots - 1.)).floor();
            ui.spacing_mut().item_spacing.x = ui.spacing().item_spacing.x.min(gap.max(2.));
            let gaps = ui.spacing().item_spacing.x * (slots - 1.);
            let side = ((ui.available_width() - gaps) / slots)
                .floor()
                .clamp(26., 30.);
            for (name, color) in COLORS {
                let response = swatch(ui, side, name, self.color == color);
                ui.painter()
                    .circle_filled(response.rect.center(), 9., marker(color, ui.visuals()));
                if response.clicked() {
                    self.color = color;
                }
            }
            let custom = !COLORS.iter().any(|&(_, c)| c == self.color);
            let button = swatch(ui, side, "Custom Color", custom);
            let center = button.rect.center();
            for i in 0..36 {
                let hue = i as f32 / 36.;
                let angle = std::f32::consts::TAU * hue;
                let tint = egui::ecolor::Hsva::new(hue, 0.72, 0.96, 1.);
                ui.painter().circle_filled(
                    center + egui::Vec2::angled(angle) * 9.,
                    1.6,
                    Color32::from(tint),
                );
            }
            if custom {
                ui.painter().circle_filled(center, 7., self.color);
            } else {
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "+",
                    egui::FontId::proportional(14.),
                    ui.visuals().text_color(),
                );
            }
            if button.clicked() {
                let [r, g, b, _] = self.color.to_array();
                self.picker = Some(ColorEditor::new(button.rect.left_bottom(), [r, g, b]));
                ui.ctx().request_repaint();
            }
        });
    }

    fn fields(&mut self, ui: &mut Ui, field: Id) -> Option<Command> {
        self.basic(ui, field);
        let mut action = None;
        let dirty = self.dirty();
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            for (label, command, enabled) in [
                ("Save all tabs…", Command::SaveAll, self.can_save),
                ("Saved galleries…", Command::Saved, true),
            ] {
                if ui
                    .add_enabled(
                        !dirty && enabled,
                        dialog::Action::Secondary.button(egui::Button::new(label)),
                    )
                    .on_disabled_hover_text(if dirty {
                        "Save tab edits first."
                    } else {
                        "Empty tabs, pipes and unsupported paths are skipped."
                    })
                    .clicked()
                {
                    action = Some(command);
                }
            }
        });

        action
    }
}
