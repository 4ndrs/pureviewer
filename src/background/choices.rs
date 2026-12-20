use eframe::egui::{self, Color32, Context, Key, Pos2};
use pureviewer::preferences::{Background, hex_color, parse_color};

#[derive(Debug, PartialEq)]
pub(super) enum Decision {
    Pending,
    Choose(Background),
    Dismiss,
}

pub(super) struct Choices {
    position: Pos2,
    selected: usize,
    custom: [u8; 3],
    hex: Option<String>,
}

impl Choices {
    pub fn new(position: Pos2, custom: [u8; 3]) -> Self {
        Self {
            position,
            custom,
            selected: 0,
            hex: None,
        }
    }

    pub fn show(&mut self, ctx: &Context, current: Background) -> Decision {
        let size = (ctx.content_rect().size() - egui::Vec2::splat(16.)).max(egui::Vec2::splat(1.));
        let mut decision = Decision::Pending;
        let area = egui::Area::new("background choices".into())
            .order(egui::Order::Foreground)
            .fixed_pos(self.position)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(size.x.min(if self.hex.is_some() { 290. } else { 172. }));
                    ui.set_max_height(size.y);
                    egui::ScrollArea::both()
                        .min_scrolled_height(1.)
                        .min_scrolled_width(1.)
                        .show(ui, |ui| {
                            decision = if self.hex.is_some() {
                                self.editor(ui)
                            } else {
                                self.list(ui, current)
                            };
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

    fn list(&mut self, ui: &mut egui::Ui, current: Background) -> Decision {
        let items = [
            ("Black", Background::Black),
            ("White", Background::White),
            ("Checkerboard", Background::Checkerboard),
            ("Transparent", Background::Transparent),
            ("Custom Color…", Background::Custom(self.custom)),
        ];
        let moved = ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp));
        if moved {
            let delta = if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                1
            } else {
                items.len() - 1
            };
            self.selected = (self.selected + delta) % items.len();
        }
        for (index, (name, value)) in items.into_iter().enumerate() {
            let label = if current == value {
                format!("✓ {name}")
            } else {
                name.to_owned()
            };
            let selected = index == self.selected;
            let response = ui.add(
                egui::Button::new(label)
                    .selected(selected)
                    .min_size(egui::vec2(ui.available_width(), 22.)),
            );
            if let Background::Custom([r, g, b]) = value {
                let center = response.rect.right_center() - egui::vec2(12., 0.);
                let swatch = egui::Rect::from_center_size(center, egui::Vec2::splat(14.));
                ui.painter()
                    .rect_filled(swatch, 2., Color32::from_rgb(r, g, b));
                ui.painter().rect_stroke(
                    swatch,
                    2.,
                    ui.visuals().widgets.inactive.bg_stroke,
                    egui::StrokeKind::Inside,
                );
            }
            if response.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.selected = index;
            }
            if selected && moved {
                response.scroll_to_me(None);
            }
            if response.clicked() || selected && ui.input(|i| i.key_pressed(Key::Enter)) {
                if matches!(value, Background::Custom(_)) {
                    self.hex = Some(hex_color(self.custom));
                    ui.ctx().request_repaint();
                    return Decision::Pending;
                }
                return Decision::Choose(value);
            }
        }
        Decision::Pending
    }

    fn editor(&mut self, ui: &mut egui::Ui) -> Decision {
        let hex = self.hex.as_mut().unwrap();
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

    fn select(keys: &[Key]) -> Decision {
        let ctx = Context::default();
        let mut menu = Choices::new(egui::pos2(100., 50.), [1, 2, 3]);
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
            let _ = ctx.run(input, |ctx| {
                result = menu.show(ctx, Background::Black);
                assert!(ctx.input(|i| i.events.is_empty()));
            });
        }
        result
    }

    #[test]
    fn small_submenu_keeps_choices_and_dismissal_out_of_the_viewer() {
        use Key::*;
        assert_eq!(select(&[R, ArrowUp, Enter, R, Escape]), Decision::Dismiss);
        assert_eq!(
            select(&[ArrowUp, Enter, Enter]),
            Decision::Choose(Background::Custom([1, 2, 3]))
        );
        assert_eq!(
            select(&[ArrowDown, ArrowDown, ArrowDown, Enter]),
            Decision::Choose(Background::Transparent)
        );
    }
}
