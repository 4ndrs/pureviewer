use eframe::egui::{self, Color32, Context, Key, Pos2};
use pureviewer::preferences::{Background, hex_color, parse_color};

#[derive(Debug, PartialEq)]
pub(super) enum Decision {
    Pending,
    Choose(Background),
    Dismiss,
}

pub(super) struct ColorEditor {
    position: Pos2,
    custom: [u8; 3],
    hex: String,
}

impl ColorEditor {
    pub fn new(position: Pos2, custom: [u8; 3]) -> Self {
        Self {
            position,
            custom,
            hex: hex_color(custom),
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Decision {
        let size = (ctx.content_rect().size() - egui::Vec2::splat(16.)).max(egui::Vec2::splat(1.));
        let mut decision = Decision::Pending;
        let area = egui::Area::new(egui::Id::unique("background choices"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.position)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(size.x.min(290.));
                    ui.set_max_height(size.y);
                    egui::ScrollArea::both()
                        .min_scrolled_height(1.)
                        .min_scrolled_width(1.)
                        .show(ui, |ui| {
                            decision = self.editor(ui);
                        });
                });
            });
        if ctx.input(|i| {
            !i.focused
                || i.key_pressed(Key::Escape)
                || i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !area.response.rect.contains(p))
        }) {
            decision = Decision::Dismiss;
        }
        ctx.input_mut(|i| {
            i.events
                .retain(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone))
        });
        decision
    }

    fn editor(&mut self, ui: &mut egui::Ui) -> Decision {
        let hex = &mut self.hex;
        let [r, g, b] = self.custom;
        let mut color = Color32::from_rgb(r, g, b);
        ui.horizontal(|ui| {
            ui.label("Hex");
            if ui
                .add(egui::TextEdit::singleline(hex).desired_width(86.))
                .changed()
                && let Some(rgb) = parse_color(hex)
            {
                self.custom = rgb;
                color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            }
        });
        let valid = parse_color(hex).is_some();
        if !valid {
            ui.label("Use #RRGGBB");
        }
        let apply = ui.add_enabled(valid, egui::Button::new("Apply")).clicked();
        if apply || valid && ui.input(|i| i.key_pressed(Key::Enter)) {
            return Decision::Choose(Background::Custom(self.custom));
        }
        if egui::color_picker::color_picker_color32(
            ui,
            &mut color,
            egui::color_picker::Alpha::Opaque,
        ) {
            let [r, g, b, _] = color.to_array();
            self.custom = [r, g, b];
            *hex = hex_color(self.custom);
        }
        Decision::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;

    fn select(keys: &[Key]) -> Decision {
        let ctx = Context::default();
        let mut menu = ColorEditor::new(egui::pos2(100., 50.), [1, 2, 3]);
        let mut result = Decision::Pending;
        for &key in keys {
            assert_eq!(result, Decision::Pending);
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(180., 100.),
                )),
                ..Default::default()
            };
            let _ = ctx.test_pass(input, |ctx| {
                result = menu.show(ctx);
                assert!(ctx.input(|i| i.events.is_empty()));
            });
        }
        result
    }

    #[test]
    fn small_color_editor_keeps_input_and_dismissal_out_of_the_viewer() {
        use Key::*;
        assert_eq!(select(&[R, Escape]), Decision::Dismiss);
        assert_eq!(
            select(&[Enter]),
            Decision::Choose(Background::Custom([1, 2, 3]))
        );
    }
}
