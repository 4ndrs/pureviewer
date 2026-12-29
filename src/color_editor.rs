mod sampler;
use crate::dialog;
use crate::scrollbar::StyledScroll as _;
use eframe::egui::{self, Color32, Context, Key, Pos2};
use pureviewer::preferences::{hex_color, parse_color};
use sampler::{Request, Sample};

#[derive(Debug, PartialEq)]
pub(crate) enum Decision {
    Pending,
    Choose([u8; 3]),
    Dismiss,
}

pub(crate) struct ColorEditor {
    position: Pos2,
    custom: [u8; 3],
    hex: String,
    pick: fn(sampler::Reply),
    pending: Option<Request>,
    unavailable: bool,
    sampled: bool,
}

#[derive(Clone, Copy)]
enum Layout {
    Popup,
    Compact,
    Window,
}

impl ColorEditor {
    fn panel_size(unified: bool) -> [f32; 2] {
        [284., if unified { 456. } else { 430. }]
    }

    pub fn new(position: Pos2, custom: [u8; 3]) -> Self {
        Self {
            position,
            custom,
            hex: hex_color(custom),
            pick: sampler::start,
            pending: None,
            unavailable: false,
            sampled: false,
        }
    }

    pub fn preview(&self) -> Option<[u8; 3]> {
        self.sampled.then_some(self.custom)
    }

    pub fn show(&mut self, ctx: &Context) -> Decision {
        let decision = self.present(ctx);
        ctx.input_mut(|i| {
            i.events.clear();
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        });
        decision
    }

    fn present(&mut self, ctx: &Context) -> Decision {
        if crate::dialog_window::separate(ctx) {
            let unified = crate::dialog_window::unified(ctx);
            return crate::dialog_window::window(
                ctx,
                crate::dialog_window::CUSTOM_COLOR,
                Self::panel_size(unified),
                false,
                |ui| self.panel(ui, unified),
            )
            .unwrap_or(Decision::Dismiss);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.request_repaint();
            return self.escape();
        }
        let viewport = ctx.content_rect().size();
        let short = viewport.y < 200. || viewport.x < 236.;
        let space = dialog::available(viewport, short);
        let (padding, _) = dialog::spacing(space.x, short, true);
        let frame = dialog::frame(ctx).inner_margin(padding as i8);
        let size = (space - frame.total_margin().sum()).max(egui::Vec2::splat(1.));
        let mut decision = Decision::Pending;
        let id = egui::Id::unique("custom color");
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(self.position)
            .fade_in(false)
            .sense(egui::Sense::hover());
        let popup = egui::Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let compact = size.y < 130.;
                ui.spacing_mut().item_spacing.y = if compact { 2. } else { 6. };
                // Leave room around the square for the title, Hex, RGB row,
                // swatch, hue strip and footer before resorting to scrolling.
                ui.set_width(size.x.min((size.y - 176.).clamp(196., 260.)));
                ui.set_max_height(size.y);
                let (title, drag) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), if compact { 20. } else { 24. }),
                    egui::Sense::DRAG,
                );
                ui.painter().text(
                    title.left_center(),
                    egui::Align2::LEFT_CENTER,
                    "Custom Color",
                    egui::FontId::proportional(16.),
                    ui.visuals().text_color(),
                );
                let cursor = if drag.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                };
                let drag = drag.on_hover_and_drag_cursor(cursor);
                decision = self.controls(
                    ui,
                    if compact {
                        Layout::Compact
                    } else {
                        Layout::Popup
                    },
                );
                drag
            });
        let drag = popup.inner;
        // A final move and release may share a pass. drag_delta() is zero on release.
        let primary = egui::PointerButton::Primary;
        if drag.drag_stopped_by(primary) || (drag.dragged_by(primary) && !drag.drag_started()) {
            self.position = popup.response.rect.min + ctx.input(|i| i.pointer.delta());
            ctx.request_repaint();
        }
        decision
    }

    fn escape(&mut self) -> Decision {
        if self.pending.take().is_some() {
            Decision::Pending
        } else {
            Decision::Dismiss
        }
    }

    fn panel(&mut self, ui: &mut egui::Ui, unified: bool) -> Decision {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            ui.ctx().request_repaint();
            return self.escape();
        }
        let mut margin = egui::Margin::same(12);
        if unified {
            // Match the 32-point AppKit drag strip and leave the field below it.
            margin.top = 38;
            ui.painter().text(
                ui.max_rect().center_top() + egui::vec2(0., 16.),
                egui::Align2::CENTER_CENTER,
                "Custom Color",
                egui::FontId::proportional(16.),
                ui.visuals().text_color(),
            );
        }
        egui::Frame::new()
            .inner_margin(margin)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                self.controls(ui, Layout::Window)
            })
            .inner
    }

    fn controls(&mut self, ui: &mut egui::Ui, layout: Layout) -> Decision {
        let sampling = self.pending.is_some();
        if let Some(result) = self.pending.as_ref().and_then(Request::result) {
            self.pending = None;
            match result {
                Sample::Picked(rgb) => {
                    self.sampled = true;
                    self.custom = rgb;
                    self.hex = hex_color(rgb);
                }
                Sample::Cancelled => {}
                Sample::Unavailable => self.unavailable = true,
            }
            ui.ctx().request_repaint();
        }
        let height = if matches!(layout, Layout::Compact) {
            24.
        } else {
            30.
        };
        let enter = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        let mut submit = ui.memory(|m| m.focused().is_none());
        egui::ScrollArea::both()
            .max_height((ui.available_height() - height - ui.spacing().item_spacing.y).max(1.))
            .min_scrolled_height(1.)
            .min_scrolled_width(1.)
            .show_styled(ui, |ui| {
                if sampling {
                    ui.disable();
                }
                submit |= self.editor(ui, layout);
                dialog::reveal_focus(ui);
            });
        self.actions(ui, height, !sampling && submit && enter)
    }

    fn editor(&mut self, ui: &mut egui::Ui, layout: Layout) -> bool {
        let inline_hint = !matches!(layout, Layout::Popup);
        let field = ui
            .scope(|ui| {
                dialog::apply(ui);
                let field = ui
                    .horizontal(|ui| {
                        ui.label(if inline_hint && parse_color(&self.hex).is_none() {
                            "#RRGGBB"
                        } else {
                            "Hex"
                        });
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut self.hex)
                                .desired_width(f32::INFINITY)
                                .margin(if matches!(layout, Layout::Compact) {
                                    3
                                } else {
                                    6
                                }),
                        );
                        dialog::field_edge(ui, &field);
                        if field.changed()
                            && let Some(rgb) = parse_color(&self.hex)
                        {
                            self.custom = rgb;
                        }
                        field
                    })
                    .inner;
                if !inline_hint && parse_color(&self.hex).is_none() {
                    ui.label("Use #RRGGBB");
                }
                field
            })
            .inner;
        if self.unavailable {
            ui.label("Screen picker unavailable");
        }
        let [r, g, b] = self.custom;
        let mut color = Color32::from_rgb(r, g, b);
        ui.spacing_mut().slider_width = ui.available_width();
        if ui.available_width() < 228. {
            ui.spacing_mut().button_padding.x = 2.;
            ui.spacing_mut().interact_size.x = 32.;
        }
        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
        if egui::color_picker::color_picker_color32(
            ui,
            &mut color,
            egui::color_picker::Alpha::Opaque,
        ) {
            let [r, g, b, _] = color.to_array();
            self.custom = [r, g, b];
            self.hex = hex_color(self.custom);
        }
        field.has_focus() || field.lost_focus()
    }

    fn actions(&mut self, ui: &mut egui::Ui, height: f32, submit: bool) -> Decision {
        use dialog::Action::{Primary, Secondary};
        dialog::apply(ui);
        ui.spacing_mut().interact_size.y = height;
        let valid = self.pending.is_none() && parse_color(&self.hex).is_some();
        let role = if valid { Primary } else { Secondary };
        let width = if ui.available_width() < 137. {
            ui.spacing_mut().button_padding.x = 4.;
            ui.spacing_mut().item_spacing.x = 4.;
            52.
        } else {
            65.
        };
        let button = |label| egui::Button::new(label).min_size(egui::vec2(width, height));
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let apply = ui.add_enabled(valid, role.button(button("Apply")));
                let cancel = ui.add(Secondary.button(button("Cancel")));
                if ui.available_width() >= width {
                    ui.add_space(ui.available_width() - width);
                    let pick = if self.pending.is_some() {
                        button("Picking…")
                    } else {
                        egui::Button::new((eyedropper(), "Pick"))
                            .gap(4.)
                            .min_size(egui::vec2(width, height))
                    };
                    if ui
                        .add_enabled(self.pending.is_none(), Secondary.button(pick))
                        .on_hover_text("Pick a color from the screen")
                        .clicked()
                    {
                        self.unavailable = false;
                        self.pending = Some(Request::new(ui.ctx(), self.pick));
                        ui.ctx().request_repaint();
                    }
                }
                if cancel.clicked() {
                    self.escape()
                } else if valid && (apply.clicked() || submit) {
                    Decision::Choose(self.custom)
                } else {
                    Decision::Pending
                }
            },
        )
        .inner
    }
}

fn eyedropper() -> egui::Atom<'static> {
    egui::Atom::paint(egui::Vec2::splat(14.), |ui, icon| {
        let p = |x, y| icon.rect.center() + egui::vec2(x, y);
        let ink = icon.fallback_text_color;
        let painter = ui.painter();
        painter.add(egui::Shape::closed_line(
            vec![
                p(-6., 6.),
                p(-5.4, 3.),
                p(0., -2.4),
                p(2.4, 0.),
                p(-3., 5.4),
            ],
            (1.4, ink),
        ));
        painter.line_segment([p(-1.5, -3.9), p(3.9, 1.5)], (1.6, ink));
        painter.line_segment([p(1.3, -1.3), p(4.7, -4.7)], (4.2, ink));
        painter.circle_filled(p(4.7, -4.7), 2.1, ink);
    })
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

    fn label(out: &crate::test_ui::TestOutput, text: &str) -> Rect {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t)
                    if t.galley.text() == text
                        && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
                {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing visible {text}"))
    }

    fn picker(out: &crate::test_ui::TestOutput) -> Rect {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.brush.is_some() && r.rect.height() >= 100. => Some(r.rect),
                _ => None,
            })
            .unwrap()
    }

    fn color_panel(
        editor: &mut ColorEditor,
        theme: Theme,
    ) -> impl FnMut(Vec<Event>, Decision) -> crate::test_ui::TestOutput {
        let ctx = Context::default();
        ctx.set_theme(theme);
        let mut draw = move |events, expected| {
            ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        Pos2::ZERO,
                        ColorEditor::panel_size(true).into(),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| assert_eq!(editor.panel(ui, true), expected),
            )
        };
        draw(vec![], Decision::Pending);
        draw
    }

    fn pick_screen(
        editor: &mut ColorEditor,
        pick: fn(sampler::Reply),
    ) -> impl FnMut(Vec<Event>, Decision) -> crate::test_ui::TestOutput {
        editor.pick = pick;
        let mut draw = color_panel(editor, Theme::Dark);
        let before = draw(vec![], Decision::Pending);
        let point = label(&before, "Pick").center();
        draw(
            vec![Event::PointerMoved(point), pointer(point, true)],
            Decision::Pending,
        );
        draw(vec![pointer(point, false)], Decision::Pending);
        draw
    }

    #[test]
    fn pick_icon_is_visible_and_clickable_in_both_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
            editor.pick = |reply| reply.finish(Sample::Picked([38, 89, 190]));
            let mut draw = color_panel(&mut editor, theme);
            let out = draw(vec![], Decision::Pending);
            let text = label(&out, "Pick");
            let button = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r) if r.rect.contains_rect(text) && r.rect.width() < 100. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("Pick button");
            assert!((button.width() - 65.).abs() < 1., "{button:?}");
            let icon = out
                .shapes
                .iter()
                .find_map(|s| {
                    let r = s.shape.visual_bounding_rect();
                    (button.contains_rect(r)
                        && s.clip_rect.contains_rect(r)
                        && r.width() >= 8.
                        && r.height() >= 8.
                        && r.right() < text.left())
                    .then_some(r)
                })
                .expect("visible icon left of Pick");
            let pos = icon.center();
            draw(
                vec![Event::PointerMoved(pos), pointer(pos, true)],
                Decision::Pending,
            );
            draw(vec![pointer(pos, false)], Decision::Pending);
            label(&draw(vec![], Decision::Pending), "#2659BE");
        }
    }

    #[test]
    fn screen_pick_previews_only_after_a_successful_sample() {
        let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
        assert_eq!(editor.preview(), None);
        pick_screen(&mut editor, |reply| reply.finish(Sample::Cancelled))(
            vec![],
            Decision::Pending,
        );
        assert_eq!(editor.preview(), None);
        pick_screen(&mut editor, |reply| {
            reply.finish(Sample::Picked([38, 89, 190]))
        })(vec![], Decision::Pending);
        assert_eq!(editor.preview(), Some([38, 89, 190]));
    }

    #[test]
    fn screen_pick_updates_the_draft_and_requires_apply() {
        let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
        let mut draw = pick_screen(&mut editor, |reply| {
            reply.finish(Sample::Picked([38, 89, 190]))
        });
        let picked = draw(vec![], Decision::Pending);
        label(&picked, "#2659BE");
        let apply = label(&picked, "Apply").center();
        draw(
            vec![Event::PointerMoved(apply), pointer(apply, true)],
            Decision::Pending,
        );
        draw(vec![pointer(apply, false)], Decision::Choose([38, 89, 190]));
    }

    #[test]
    fn screen_pick_cancel_and_unavailable_keep_the_draft_editable() {
        for sample in [Sample::Cancelled, Sample::Unavailable] {
            let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
            let mut draw = pick_screen(
                &mut editor,
                match sample {
                    Sample::Cancelled => |reply| reply.finish(Sample::Cancelled),
                    _ => |reply| reply.finish(Sample::Unavailable),
                },
            );
            draw(vec![], Decision::Pending);
            let after = draw(vec![], Decision::Pending);
            if matches!(sample, Sample::Unavailable) {
                label(&after, "Screen picker unavailable");
            }
            let hex = label(&after, "#010203").center();
            draw(
                vec![Event::PointerMoved(hex), pointer(hex, true)],
                Decision::Pending,
            );
            draw(vec![pointer(hex, false)], Decision::Pending);
            let mut select = key(Key::A);
            if let Event::Key { modifiers, .. } = &mut select {
                *modifiers = Modifiers::COMMAND;
            }
            let manual = draw(
                vec![select, Event::Text("#332211".into())],
                Decision::Pending,
            );
            label(&manual, "#332211");
            draw(vec![key(Key::Enter)], Decision::Choose([51, 34, 17]));
        }
    }

    #[test]
    fn screen_pick_escape_beats_a_simultaneous_result_in_the_embedded_editor() {
        let ctx = Context::default();
        let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
        editor.pick = |reply| reply.finish(Sample::Picked([38, 89, 190]));
        let mut draw = |events| {
            ctx.test_pass(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| assert_eq!(editor.show(ctx), Decision::Pending),
            )
        };
        draw(vec![]);
        let pos = label(&draw(vec![]), "Pick").center();
        draw(vec![Event::PointerMoved(pos), pointer(pos, true)]);
        draw(vec![pointer(pos, false)]);
        draw(vec![key(Key::Escape)]);
        label(&draw(vec![]), "#010203");
    }

    #[test]
    fn separate_color_panel_keeps_header_clear_and_submits_only_on_request() {
        for unified in [false, true] {
            let ctx = Context::default();
            let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
            let mut draw = |events, expected| {
                ctx.test_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            ColorEditor::panel_size(unified).into(),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| assert_eq!(editor.panel(ui, unified), expected),
                )
            };
            draw(vec![], Decision::Pending);
            let out = draw(vec![], Decision::Pending);
            let hex = label(&out, "#010203");
            if unified {
                let title = label(&out, "Custom Color");
                assert!((title.center().y - 16.).abs() <= 1.5, "{title:?}");
                assert!(title.left() >= 78.);
                assert!((42.0..=48.0).contains(&hex.top()), "{hex:?}");
            } else {
                assert!(hex.top() >= 10.);
            }
            assert!(picker(&out).bottom() < label(&out, "Cancel").top());
            let pick = label(&out, "Pick");
            assert!(pick.right() < label(&out, "Cancel").left());
            assert!((pick.top() - label(&out, "Apply").top()).abs() < 1.);
            assert!(label(&out, "Apply").right() <= 284.);
            let bottom = ColorEditor::panel_size(unified)[1] - label(&out, "Apply").center().y;
            assert!(
                (22.0..=32.0).contains(&bottom),
                "footer center {bottom}pt from bottom"
            );
            draw(vec![key(Key::Enter)], Decision::Choose([1, 2, 3]));
            draw(vec![key(Key::Escape)], Decision::Dismiss);
            editor.hex = "#12".to_owned();
            let invalid = ctx.test_ui(egui::RawInput::default(), |ui| {
                assert_eq!(editor.panel(ui, unified), Decision::Pending);
            });
            assert_eq!(label(&invalid, "Apply"), label(&out, "Apply"));
            assert_eq!(picker(&invalid), picker(&out));
        }
    }

    #[test]
    fn only_the_title_drags_the_popup_and_it_stays_in_the_viewport() {
        let ctx = Context::default();
        let start = egui::pos2(100., 50.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let mut editor = ColorEditor::new(start, [1, 2, 3]);
        let mut draw = |events| {
            ctx.test_pass(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(editor.show(ctx), Decision::Pending);
                    assert!(ctx.input(|i| i.events.is_empty()));
                },
            )
        };
        draw(vec![]);
        let idle = draw(vec![]);
        let title = |out: &crate::test_ui::TestOutput| label(out, "Custom Color").center();
        let pos = title(&idle);
        assert!(pos.distance(start) < 100.);
        assert_eq!(
            draw(vec![Event::PointerMoved(pos)])
                .platform_output
                .cursor_icon,
            egui::CursorIcon::Grab
        );
        draw(vec![pointer(pos, true)]);
        let to = pos + vec2(120., 40.);
        draw(vec![Event::PointerMoved(to)]);
        let moved = draw(vec![pointer(to, false)]);
        assert!(title(&moved).distance(to) < 2.);
        let square = picker(&moved);
        let point = square.center();
        draw(vec![Event::PointerMoved(point), pointer(point, true)]);
        let changed = draw(vec![Event::PointerMoved(point + vec2(10., 10.))]);
        assert_eq!(title(&changed), title(&moved));
        let release = draw(vec![pointer(point + vec2(10., 10.), false)]);
        assert!(
            !release
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text()=="#010203"))
        );
        draw(vec![Event::PointerMoved(to), pointer(to, true)]);
        // The last motion can arrive in the same frame as the release.
        draw(vec![
            Event::PointerMoved(screen.max),
            pointer(screen.max, false),
        ]);
        let edge = draw(vec![]);
        assert!(screen.contains_rect(label(&edge, "Apply")));
        assert!(title(&edge).x > to.x);
    }

    #[test]
    fn custom_color_uses_dialog_controls_and_keyboard_focus() {
        for theme in [Theme::Light, Theme::Dark] {
            for size in [
                vec2(800., 600.),
                vec2(360., 420.),
                vec2(180., 100.),
                vec2(128., 100.),
            ] {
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
                                assert!(
                                    screen.intersect(s.clip_rect).contains_rect(rect),
                                    "{title} {rect:?} {:?}",
                                    s.clip_rect
                                );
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
                let cancel = label("Cancel");
                assert!(cancel.x < apply.x && (cancel.y - apply.y).abs() < 2.);
                output.assert_contrast(theme, &["Custom Color", "Hex", "Cancel"]);
                if size.x > 300. {
                    let square = picker(&output);
                    assert!(square.width() >= 196.);
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
                        if r.brush.is_some() && r.rect.top() >= square.bottom() && r.rect.x_range() == square.x_range() && s.clip_rect.contains_rect(r.rect))), "missing hue strip at {size:?}");
                    assert!(square.top() > hex.y && square.bottom() < apply.y);
                    assert!((square.left() - label("Hex").x).abs() < 16.);
                }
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
                let mut tab_to = |point: Pos2| {
                    for _ in 0..15 {
                        let tab = frame(vec![key(Key::Tab)], Decision::Pending);
                        if tab.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
                            if r.rect.contains(point) && r.stroke.width>=2. && s.clip_rect.contains_rect(r.rect))) {
                            return;
                        }
                    }
                    panic!("no visible focus at {point:?}");
                };
                tab_to(apply);
                tab_to(cancel);
                frame(vec![key(Key::Enter)], Decision::Dismiss);
            }
        }
    }

    #[test]
    fn hex_enter_applies_the_edit_and_cancel_discards_it() {
        for cancel in [false, true] {
            let ctx = Context::default();
            let mut editor = ColorEditor::new(egui::pos2(100., 50.), [1, 2, 3]);
            let mut draw = |events, expected| {
                ctx.test_pass(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| assert_eq!(editor.show(ctx), expected),
                )
            };
            draw(vec![], Decision::Pending);
            draw(vec![key(Key::Tab)], Decision::Pending);
            let mut all = key(Key::A);
            if let Event::Key { modifiers, .. } = &mut all {
                *modifiers = Modifiers::COMMAND;
            }
            let edited = draw(vec![all, Event::Text("#2659BE".into())], Decision::Pending);
            label(&edited, "#2659BE");
            if cancel {
                let pos = label(&edited, "Cancel").center();
                draw(
                    vec![Event::PointerMoved(pos), pointer(pos, true)],
                    Decision::Pending,
                );
                draw(vec![pointer(pos, false)], Decision::Dismiss);
            } else {
                draw(vec![key(Key::Enter)], Decision::Choose([38, 89, 190]));
            }
        }
    }

    #[test]
    fn short_editor_keeps_the_hex_format_visible_while_typing() {
        for width in [128., 180.] {
            let ctx = Context::default();
            let mut editor = ColorEditor::new(Pos2::ZERO, [1, 2, 3]);
            let mut draw = |events| {
                ctx.test_pass(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 100.))),
                        ..Default::default()
                    },
                    |ctx| assert_eq!(editor.show(ctx), Decision::Pending),
                )
            };
            draw(vec![]);
            draw(vec![key(Key::Tab)]);
            draw(vec![Event::Text("x".into())]);
            let invalid = draw(vec![]);
            label(&invalid, "#RRGGBB");
            label(&invalid, "Cancel");
            assert!(ctx.text_edit_focused());
        }
    }

    #[test]
    fn invalid_hex_survives_outside_input_and_blocks_enter_until_escape() {
        for theme in [Theme::Light, Theme::Dark] {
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
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                if t.galley.text() == "Use #RRGGBB" && t.galley.job.sections[0].format.font_id == crate::menu::classic::font())));
            let apply = label(&output, "Apply").center();
            let surface = crate::menu::classic::Colors::new(theme == Theme::Dark).surface;
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Rect(r)
                    if r.rect.contains(apply) && r.fill == surface.gamma_multiply(0.78)))
            );
            let outside = egui::pos2(5., 5.);
            for pressed in [true, false] {
                frame(
                    egui::RawInput {
                        events: vec![Event::PointerMoved(outside), pointer(outside, pressed)],
                        ..Default::default()
                    },
                    Decision::Pending,
                );
            }
            frame(
                egui::RawInput {
                    focused: false,
                    ..Default::default()
                },
                Decision::Pending,
            );
            frame(Default::default(), Decision::Pending).assert_contrast(theme, &["Use #RRGGBB"]);
            frame(
                egui::RawInput {
                    events: vec![key(Key::Escape)],
                    ..Default::default()
                },
                Decision::Dismiss,
            );
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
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
        assert_eq!(select(&[Enter]), Decision::Choose([1, 2, 3]));
    }
}
