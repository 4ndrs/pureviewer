use super::*;

#[test]
fn gallery_close_button_closes_the_window_instead_of_opening_a_tile() {
    let ctx = egui::Context::default();
    let mut viewer = viewer(&ctx, None);
    draw(&ctx, &mut viewer, &[Key::G]);
    let input = egui::RawInput {
        events: [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(487., 25.),
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            })
            .into(),
        ..Default::default()
    };
    let out = ctx.test_ui(input, |ui| viewer.draw(ui, None));
    assert!(
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Close)
    );
    assert!(viewer.gallery.visible);
}

#[test]
fn gallery_grip_requests_window_movement_only_when_floating() {
    for layout in [
        Layout::Floating,
        Layout::Tiled,
        Layout::MaximizedOrFullscreen,
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        let input = egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(300., 21.),
                pressed: true,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        let out = ctx.test_ui(input, |ui| v.draw_with_window(ui, None, layout, None));
        assert_eq!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::StartDrag),
            layout == Layout::Floating
        );
    }
}

#[test]
fn switching_views_keeps_the_frame_without_resizing_an_opaque_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let framed = |out: &crate::test_ui::TestOutput| {
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(
                    c,
                    ViewportCommand::InnerSize(_)
                        | ViewportCommand::OuterPosition(_)
                        | ViewportCommand::Decorations(_)
                ))
        );
        let has = |match_shape: fn(&egui::Shape) -> bool| {
            out.shapes.iter().any(|s| match_shape(&s.shape))
        };
        let grip = has(
            |s| matches!(s, egui::Shape::Rect(r) if r.rect == egui::Rect::from_center_size(egui::pos2(256., 21.), egui::vec2(112., 26.))),
        );
        let close = has(
            |s| matches!(s, egui::Shape::Circle(c) if c.radius + c.stroke.width == 15. && c.center == egui::pos2(487., 25.)),
        );
        let edge = has(
            |s| matches!(s, egui::Shape::Rect(r) if r.corner_radius == egui::CornerRadius::same(14) && r.stroke == egui::Stroke::new(1., Color32::from_white_alpha(107))),
        );
        assert_eq!((grip, close), (edge, edge));
        edge
    };
    let size = egui::vec2(512., 256.);
    assert!(framed(&draw_at(&ctx, &mut v, &[Key::G], size)));
    let mut fullscreen = egui::RawInput::default();
    fullscreen
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .fullscreen = Some(true);
    assert!(!framed(&ctx.test_ui(fullscreen, |ui| v.draw(ui, None))));
    assert!(framed(&draw_at(&ctx, &mut v, &[], size)));
    assert!(framed(&draw_at(&ctx, &mut v, &[Key::Enter], size)));
    for background in [
        Background::White,
        Background::Checkerboard,
        Background::Custom([7, 42, 63]),
    ] {
        v.background.for_window(background);
        assert!(framed(&draw_at(&ctx, &mut v, &[], size)));
    }
    v.background.for_window(Background::Transparent);
    assert!(!framed(&draw_at(&ctx, &mut v, &[], size)));
    assert!(framed(&draw_at(&ctx, &mut v, &[Key::G], size)));
    assert!(!framed(&draw_at(&ctx, &mut v, &[Key::Enter], size)));
    v.background.for_window(Background::Black);
    v.gallery.frame_enabled = false;
    assert!(!framed(&draw_at(&ctx, &mut v, &[], size)));
}

#[test]
fn closing_the_gallery_requires_an_active_click_released_on_the_button() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let button = |pressed, y| Event::PointerButton {
        pos: egui::pos2(487., y),
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    for (events, close) in [
        (vec![button(true, 25.)], false),
        (vec![button(false, 80.)], false),
        (vec![Event::WindowFocused(true), button(true, 25.)], false),
        (vec![button(false, 25.)], false),
        (vec![button(true, 25.)], false),
        (vec![button(false, 25.)], true),
    ] {
        let out = ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert_eq!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close),
            close
        );
        assert!(v.gallery.visible);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_shadow_follows_view_background_and_fullscreen_per_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut other = viewer(&ctx, None);
    other.background.for_window(Background::Transparent);
    let shadow = |v: &Viewer, fullscreen| {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .fullscreen = Some(fullscreen);
        let mut enabled = false;
        ctx.test_ui(input, |ui| {
            let frame = v.window_frame(ui.ctx());
            enabled = v.window_shadow(ui.ctx(), frame.is_some());
        });
        enabled
    };
    for choice in [
        Background::Black,
        Background::White,
        Background::Checkerboard,
        Background::Custom([10, 20, 30]),
    ] {
        v.background.for_window(choice);
        assert!(shadow(&v, false));
        assert!(!shadow(&v, true));
        assert!(!shadow(&other, false));
    }
    v.background.for_window(Background::Transparent);
    assert!(!shadow(&v, false));
    draw(&ctx, &mut v, &[Key::G]);
    assert!(shadow(&v, false));
    assert!(!shadow(&v, true));
    v.gallery.frame_enabled = false;
    v.background.for_window(Background::White);
    assert!(!shadow(&v, false));
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(shadow(&v, false));
    v.session = Ok(None);
    assert!(!shadow(&v, false));
    v.gallery.frame_enabled = true;
    assert!(shadow(&v, false));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_viewports_start_borderless_and_without_an_image_shadow() {
    let viewport = base_viewport().unwrap();
    assert_eq!(viewport.decorations, Some(false));
    assert_eq!(viewport.has_shadow, Some(false));
    assert_eq!(viewport.transparent, Some(true));
    assert_eq!(viewport.resizable, Some(true));
}

#[test]
fn narrow_gallery_keeps_grip_clear_of_the_close_button_and_position() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    let out = draw_at(&ctx, &mut v, &[Key::G], egui::vec2(128., 240.));
    let grip = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.corner_radius.nw == 13 => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(grip.center().x, 64.);
    assert!(grip.right() < 88.);
    let position = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "1 of 4" => Some(t.visual_bounding_rect()),
            _ => None,
        })
        .unwrap();
    assert!(position.top() > grip.bottom());
}

#[test]
fn pending_picker_blocks_gallery_controls_and_the_underlying_tiles() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    v.picker
        .update(&ctx, Some(empty::Action::File), |_| std::future::pending());
    for x in [487., 300.] {
        let input = egui::RawInput {
            events: [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: egui::pos2(x, 25.),
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                })
                .into(),
            ..Default::default()
        };
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        assert!(v.gallery.visible);
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }
}

#[test]
fn gallery_ignores_clicks_in_the_transparent_corners() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    for (x, y) in [(1., 1.), (511., 1.), (1., 255.), (511., 255.)] {
        let input = egui::RawInput {
            events: [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: egui::pos2(x, y),
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                })
                .into(),
            ..Default::default()
        };
        ctx.test_ui(input, |ui| v.draw(ui, None));
        assert!(v.gallery.visible);
    }
}

#[test]
fn empty_prompt_has_the_gallery_outline_in_both_themes() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        let out = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect == ctx.content_rect() && r.corner_radius == egui::CornerRadius::same(14)
            && r.stroke == egui::Stroke::new(1., Color32::from_white_alpha(107))))
        );
    }
}

fn pointer(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::RawInput {
    egui::RawInput {
        events: vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button,
                modifiers: Default::default(),
            },
        ],
        ..Default::default()
    }
}

#[test]
fn empty_frame_owns_close_grip_and_transparent_corner_presses() {
    for layout in [
        Layout::Floating,
        Layout::Tiled,
        Layout::MaximizedOrFullscreen,
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        draw(&ctx, &mut v, &[]);
        for pos in [
            egui::pos2(1., 1.),
            egui::pos2(256., 21.),
            egui::pos2(487., 25.),
        ] {
            for pressed in [true, false] {
                let input = pointer(pos, egui::PointerButton::Primary, pressed);
                let out = ctx.test_ui(input, |ui| v.draw_with_window(ui, None, layout, None));
                let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
                assert_eq!(
                    commands.contains(&ViewportCommand::StartDrag),
                    layout == Layout::Floating && pressed && pos.x == 256.,
                    "{pos:?} {layout:?}"
                );
                assert_eq!(
                    commands.contains(&ViewportCommand::Close),
                    !pressed && pos.x == 487.
                );
            }
        }
    }
}

#[test]
fn short_empty_tab_scrolls_below_the_frame() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let size = egui::vec2(180., 96.);
    draw_at(&ctx, &mut v, &[], size);
    let first = tabs::shortcut(&ctx, &mut v, tabs::command(), Key::T);
    let visible = |out: &crate::test_ui::TestOutput, label| {
        out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == label && s.clip_rect.top() >= 40.
            && s.clip_rect.contains_rect(t.visual_bounding_rect()))
        })
    };
    assert!(visible(&first, "Drop images or folders"));
    crate::test_ui::scroll_to_bottom(&ctx, &mut v);
    let last = draw_at(&ctx, &mut v, &[], size);
    assert!(visible(&last, "Saved galleries…"));
}

#[test]
fn short_empty_window_scrolls_to_the_focused_control() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let size = egui::vec2(320., 96.);
    draw_at(&ctx, &mut v, &[], size);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    for _ in 0..20 {
        draw_at(&ctx, &mut v, &[], size);
    }
    let id = ctx.memory(|m| m.focused()).unwrap();
    let control = ctx.read_response(id).unwrap().rect;
    assert!(
        ctx.content_rect().with_min_y(40.).contains_rect(control),
        "{control:?}"
    );
}

#[test]
fn empty_scrollbar_press_does_not_move_the_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let pos = egui::pos2(315., 60.);
    draw_at(&ctx, &mut v, &[], egui::vec2(320., 140.));
    let input = pointer(pos, egui::PointerButton::Primary, true);
    let out = ctx.test_ui(input, |ui| v.draw(ui, None));
    assert!(
        !out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
}

#[test]
fn dismissing_an_empty_menu_over_open_folder_consumes_the_whole_click() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let initial = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 512.));
    let folder = initial
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Open Folder" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let mut click = |button, pos| {
        for pressed in [true, false] {
            let input = pointer(pos, button, pressed);
            ctx.test_ui(input, |ui| v.draw(ui, None));
        }
        v.menu.is_open()
    };
    assert!(click(egui::PointerButton::Secondary, egui::pos2(16., 62.)));
    assert!(!click(egui::PointerButton::Primary, folder));
    assert!(click(egui::PointerButton::Primary, folder));
}

#[test]
fn cancelled_close_above_scrolled_open_folder_leaves_the_prompt_alone() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let size = egui::vec2(180., 96.);
    draw_at(&ctx, &mut v, &[], size);
    crate::test_ui::scroll_to_bottom(&ctx, &mut v);
    draw_at(&ctx, &mut v, &[], size);
    let down = pointer(egui::pos2(155., 39.), egui::PointerButton::Primary, true);
    let up = pointer(egui::pos2(155., 42.), egui::PointerButton::Primary, false);
    let mut combined = down.clone();
    combined.events.extend(up.events.clone());
    for input in [down, up, combined] {
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
        assert!(!v.menu.is_open());
    }
}

#[test]
fn frame_controls_follow_appearance_over_bright_and_dark_tiles() {
    use egui::{
        Theme::{Dark, Light},
        ThemePreference::System,
        pos2,
    };
    for empty in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        if empty {
            v.session = Ok(None);
        } else {
            v.gallery.visible = true;
        }
        let grip = pos2(256., 21.);
        let close = pos2(487., 25.);
        for (preference, system, expected) in [
            (Light.into(), Dark, Light),
            (Dark.into(), Light, Dark),
            (System, Light, Light),
            (System, Dark, Dark),
        ] {
            ctx.set_theme(preference);
            let input = egui::RawInput {
                system_theme: Some(system),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            };
            let out = ctx.test_ui(input, |ui| v.draw(ui, None));
            let mut plate = None;
            let mut bar = None;
            let mut circle = None;
            let mut cross = vec![];
            for s in &out.shapes {
                match &s.shape {
                    egui::Shape::Rect(r) if r.rect.center() == grip && r.rect.height() == 26. => {
                        plate = Some((r.fill, r.stroke))
                    }
                    egui::Shape::Rect(r) if r.rect.center() == grip && r.rect.height() == 4. => {
                        bar = Some(r.fill)
                    }
                    egui::Shape::Circle(c) if c.center == close => {
                        circle = Some((c.fill, c.stroke))
                    }
                    egui::Shape::LineSegment { points, stroke }
                        if points[0].lerp(points[1], 0.5) == close =>
                    {
                        cross.push(stroke.color)
                    }
                    _ => {}
                }
            }
            let ink = bar.expect("grip mark");
            assert_eq!(cross, [ink; 2]);
            let (fill, stroke) = tab_strip_style(&out);
            assert_eq!(plate, Some((fill, stroke)), "grip must match the tab strip");
            assert_eq!(
                circle,
                Some((fill, stroke)),
                "close must match the tab strip"
            );
            for tile in [Color32::WHITE, Color32::BLACK] {
                let difference = tile.blend(fill).intensity() - ink.intensity();
                assert!(
                    if expected == Light {
                        difference > 0.65
                    } else {
                        difference < -0.65
                    },
                    "{expected:?} on {tile:?}, empty={empty}, fill={fill:?}, ink={ink:?}"
                );
            }
        }
    }
}
