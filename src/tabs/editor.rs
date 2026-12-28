use super::*;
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
    pub(super) name: String,
    pub(super) color: Color32,
    start: bool,
    initial_name: String,
    initial_color: Color32,
    can_save: bool,
}

impl Editor {
    pub fn new(index: usize, name: String, color: Color32, can_save: bool) -> Self {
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

    pub(super) fn dirty(&self) -> bool {
        self.name != self.initial_name || self.color != self.initial_color
    }

    pub fn show(&mut self, ctx: &Context) -> Option<Option<Command>> {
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
            let gaps = ui.spacing().item_spacing.x * (COLORS.len() - 1) as f32;
            let side = ((ui.available_width() - gaps) / COLORS.len() as f32)
                .floor()
                .clamp(26., 30.);
            for (name, color) in COLORS {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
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
                    painter.circle_stroke(rect.center(), 12., (1.5, ui.visuals().text_color()));
                }
                if response.has_focus() || response.hovered() {
                    painter.rect_stroke(
                        rect.expand((30. - side) / 2.),
                        5.,
                        (
                            if response.has_focus() { 2. } else { 1. },
                            ui.visuals().selection.bg_fill,
                        ),
                        egui::StrokeKind::Inside,
                    );
                }
                painter.circle_filled(rect.center(), 9., marker(color, ui.visuals()));
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name);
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
