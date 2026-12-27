use crate::dialog;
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
        let viewport = ctx.content_rect().size();
        let short = viewport.y < 200. || viewport.x < 236.;
        let space = dialog::available(viewport, short);
        let (padding, _) = dialog::spacing(space.x, short, true);
        let frame = dialog::frame(ctx).inner_margin(padding as i8);
        let size = (space - frame.total_margin().sum()).max(egui::Vec2::splat(1.));
        let mut decision = Decision::Pending;
        let area = egui::Area::new(egui::Id::unique("background choices"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.position)
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(size.x.min(290.));
                    ui.set_max_height(size.y);
                    egui::ScrollArea::both()
                        .min_scrolled_height(1.)
                        .min_scrolled_width(1.)
                        .show(ui, |ui| {
                            decision = self.editor(ui);
                            dialog::reveal_focus(ui);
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
        let apply = ui
            .scope(|ui| {
                dialog::apply(ui);
                ui.horizontal(|ui| {
                    ui.label("Hex");
                    let field =
                        ui.add(egui::TextEdit::singleline(hex).desired_width(86.).margin(6));
                    dialog::field_edge(ui, &field);
                    if field.changed()
                        && let Some(rgb) = parse_color(hex)
                    {
                        self.custom = rgb;
                        color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    }
                });
                let valid = parse_color(hex).is_some();
                let action = if valid {
                    dialog::Action::Primary
                } else {
                    ui.label("Use #RRGGBB");
                    dialog::Action::Secondary
                };
                let apply = ui.add_enabled(valid, action.button(egui::Button::new("Apply")));
                apply.clicked() || valid && ui.input(|i| i.key_pressed(Key::Enter))
            })
            .inner;
        if apply {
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
    use egui::{Event, Modifiers, Rect, Shape, Theme, vec2};

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn custom_color_uses_dialog_controls_and_keyboard_focus() {
        for theme in [Theme::Light, Theme::Dark] {
            for size in [vec2(800., 600.), vec2(180., 100.)] {
                let ctx = Context::default();
                ctx.set_theme(theme);
                let mut editor = ColorEditor::new(egui::pos2(100., 50.), [1, 2, 3]);
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                let mut frame = |events, expected| {
                    let input = egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    };
                    ctx.test_pass(input, |ctx| assert_eq!(editor.show(ctx), expected))
                };
                for _ in 0..12 {
                    frame(vec![], Decision::Pending);
                }
                let output = frame(vec![], Decision::Pending);
                let label = |title| {
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            Shape::Text(t) if t.galley.text() == title => {
                                let rect = t.visual_bounding_rect();
                                assert!(screen.intersect(s.clip_rect).contains_rect(rect));
                                assert_eq!(
                                    t.galley.job.sections[0].format.font_id,
                                    crate::menu::classic::font()
                                );
                                Some(rect.center())
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                label("Hex");
                let hex = label("#010203");
                let apply = label("Apply");
                let blue = crate::menu::classic::Colors::new(theme == Theme::Dark).blue;
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(apply) && r.fill == blue))
                );

                let hovered = frame(vec![egui::Event::PointerMoved(apply)], Decision::Pending);
                let hover = match theme {
                    Theme::Dark => Color32::from_rgb(21, 109, 215),
                    Theme::Light => Color32::from_rgb(0, 90, 197),
                };
                assert!(
                    hovered
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(apply) && r.fill == hover))
                );
                frame(vec![egui::Event::PointerGone], Decision::Pending);

                let field = frame(vec![key(Key::Tab)], Decision::Pending);
                let focus_color = ctx.global_style().visuals.hyperlink_color;
                assert!(
                    field
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(hex) && r.stroke == egui::Stroke::new(2., focus_color)))
                );
                assert!(ctx.text_edit_focused());
                let focused = frame(vec![key(Key::Tab)], Decision::Pending);
                assert!(focused.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(apply) && r.stroke == egui::Stroke::new(2., Color32::WHITE))));
                frame(
                    vec![key(Key::Space)],
                    Decision::Choose(Background::Custom([1, 2, 3])),
                );
            }
        }
    }

    #[test]
    fn invalid_hex_explains_the_format_and_blocks_enter_until_dismissed() {
        for theme in [Theme::Light, Theme::Dark] {
            for dismissal in [
                egui::RawInput {
                    focused: false,
                    ..Default::default()
                },
                egui::RawInput {
                    events: vec![Event::PointerButton {
                        pos: egui::pos2(5., 5.),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                egui::RawInput {
                    events: vec![key(Key::Escape)],
                    ..Default::default()
                },
            ] {
                let ctx = Context::default();
                ctx.set_theme(theme);
                let mut editor = ColorEditor::new(egui::pos2(100., 50.), [1, 2, 3]);
                let mut frame = |input, expected| {
                    ctx.test_pass(input, |ctx| assert_eq!(editor.show(ctx), expected))
                };
                for _ in 0..12 {
                    frame(Default::default(), Decision::Pending);
                }
                for event in [key(Key::Tab), Event::Text("x".into()), key(Key::Enter)] {
                    frame(
                        egui::RawInput {
                            events: vec![event],
                            ..Default::default()
                        },
                        Decision::Pending,
                    );
                }
                let output = frame(Default::default(), Decision::Pending);
                output.assert_contrast(theme, &["Use #RRGGBB"]);
                let apply = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == "Apply" => {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .unwrap();
                let surface = crate::menu::classic::Colors::new(theme == Theme::Dark).surface;
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(apply) && r.fill == surface.gamma_multiply(0.78)))
                );
                frame(dismissal, Decision::Dismiss);
            }
        }
    }

    fn select(keys: &[Key]) -> Decision {
        let ctx = Context::default();
        let mut menu = ColorEditor::new(egui::pos2(100., 50.), [1, 2, 3]);
        let mut result = Decision::Pending;
        for &pressed in keys {
            assert_eq!(result, Decision::Pending);
            let input = egui::RawInput {
                events: vec![key(pressed)],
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
