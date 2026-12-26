use super::*;
use egui::{Color32, Context, Id, vec2};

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

// Retain the tab hue while keeping the pastel markers distinct from a light panel.
pub(super) fn marker(color: Color32, visuals: &egui::Visuals) -> Color32 {
    if visuals.dark_mode {
        color
    } else {
        color.lerp_to_gamma(Color32::BLACK, 0.46)
    }
}

pub(super) fn id() -> Id {
    Id::unique("edit collection tab")
}

pub(super) struct Editor {
    index: usize,
    name: String,
    color: Color32,
    start: bool,
    initial_name: String,
    initial_color: Color32,
    can_save: [bool; 2],
}

impl Editor {
    pub fn new(index: usize, name: String, color: Color32, can_save: [bool; 2]) -> Self {
        Self {
            index,
            initial_name: name.clone(),
            initial_color: color,
            can_save,
            name,
            color,
            start: true,
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Option<Option<Command>> {
        let size = ctx.content_rect().size();
        let compact = size.x < 330. || size.y < 190.;
        let margin = if compact { 6 } else { 14 };
        let space = (size - egui::Vec2::splat(2. * margin as f32 + 12.)).max(vec2(1., 1.));
        let field = id().with(ctx.viewport_id());
        let mut save =
            ctx.memory(|m| m.has_focus(field)) && ctx.input(|i| i.key_pressed(Key::Enter));
        let mut close = false;
        let mut action = None;
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let frame = crate::appearance::dialog(ctx).inner_margin(margin);
        let modal = egui::Modal::new(id())
            .frame(frame)
            .area(egui::Modal::default_area(id()).fade_in(false))
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure tab editor");
                }
                ui.set_width(space.x.min(342.));
                ui.set_max_height(space.y);
                ui.spacing_mut().item_spacing = vec2(6., if compact { 4. } else { 10. });
                egui::ScrollArea::vertical()
                    .max_height(space.y)
                    .min_scrolled_height(1.)
                    .show(ui, |ui| {
                        ui.strong("Edit tab");
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.name)
                                .id(field)
                                .desired_width(f32::INFINITY)
                                .margin(6),
                        );
                        if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
                            let mut state = egui::text_edit::TextEditState::default();
                            state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::select_all_str(&self.name),
                            ));
                            state.store(ctx, field);
                            response.request_focus();
                        }
                        ui.horizontal_wrapped(|ui| {
                            for (name, color) in COLORS {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(26., 26.), egui::Sense::click());
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::accesskit::Role::RadioButton,
                                        true,
                                        self.color == color,
                                        name,
                                    )
                                });
                                if response.clicked() {
                                    self.color = color;
                                }
                                let painter = ui.painter();
                                if self.color == color {
                                    painter.circle_stroke(
                                        rect.center(),
                                        12.,
                                        (1.5, ui.visuals().strong_text_color()),
                                    );
                                }
                                if response.has_focus() || response.hovered() {
                                    painter.rect_stroke(
                                        rect,
                                        5.,
                                        (1., ui.visuals().hyperlink_color),
                                        egui::StrokeKind::Outside,
                                    );
                                }
                                painter.circle_filled(
                                    rect.center(),
                                    9.,
                                    marker(color, ui.visuals()),
                                );
                                response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(name);
                            }
                        });
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            let dirty =
                                self.name != self.initial_name || self.color != self.initial_color;
                            for (label, command, enabled) in [
                                (
                                    "Save gallery…",
                                    Command::Save(Some(self.index)),
                                    self.can_save[0],
                                ),
                                ("Save all tabs…", Command::Save(None), self.can_save[1]),
                                ("Saved galleries…", Command::Saved(Some(self.index)), true),
                            ] {
                                if ui
                                    .add_enabled(!dirty && enabled, egui::Button::new(label))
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
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().interact_size.y = 26.;
                            close = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Close tab")
                                            .color(ui.visuals().error_fg_color),
                                    )
                                    .frame(false),
                                )
                                .clicked();
                            ui.add_space((ui.available_width() - 114.).max(0.));
                            cancel |= ui.button("Cancel").clicked();
                            save |= ui
                                .add_enabled(
                                    !self.name.trim().is_empty(),
                                    egui::Button::new("Save").selected(true),
                                )
                                .clicked();
                        });
                    });
            });
        ctx.input_mut(|i| {
            i.events.clear();
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            i.raw.dropped_files.clear();
        });
        let name = self.name.trim();
        let result = if cancel || modal.backdrop_response.clicked() {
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
}
