use super::*;
use egui::{CursorIcon, RawInput, ViewportId, pos2};
use std::time::Duration;

fn image(ctx: &egui::Context) -> Viewer {
    let mut v = viewer(ctx, None);
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    refresh::wait_for_image(ctx, &mut v);
    v
}

fn frame(
    ctx: &egui::Context,
    v: &mut Viewer,
    time: f64,
    events: Vec<Event>,
) -> crate::test_ui::TestOutput {
    let input = RawInput {
        time: Some(time),
        events,
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}

#[test]
fn idle_pointer_hides_after_two_seconds_then_the_image_sleeps() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    let mut draw = |time, events| frame(&ctx, &mut v, time, events);
    draw(10., vec![Event::PointerMoved(pos2(300., 160.))]);
    draw(10.1, vec![]);
    let waiting = draw(11.5, vec![]);
    assert_eq!(waiting.platform_output.cursor_icon, CursorIcon::Default);
    // The controls start fading 180 ms before the two-second deadline.
    assert_eq!(
        waiting.viewport_output[&ViewportId::ROOT].repaint_delay,
        Duration::from_millis(320)
    );
    let idle = draw(12., vec![]);
    assert_eq!(idle.platform_output.cursor_icon, CursorIcon::None);
    assert_eq!(
        idle.viewport_output[&ViewportId::ROOT].repaint_delay,
        Duration::MAX
    );
}

#[test]
fn fullscreen_motion_wheel_and_pan_restore_the_pointer_without_consuming_input() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    let mut draw = |time, events| {
        let mut input = RawInput {
            time: Some(time),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .fullscreen = Some(true);
        let output = ctx.test_ui(input, |ui| v.draw(ui, None));
        (
            output.platform_output.cursor_icon,
            preview::displayed_mesh(&output).unwrap().calc_bounds(),
        )
    };
    let pos = pos2(300., 160.);
    draw(10., vec![Event::PointerMoved(pos)]);
    assert_eq!(draw(12., vec![]).0, CursorIcon::None);
    let (cursor, original) = draw(13., vec![Event::PointerMoved(pos + egui::Vec2::X)]);
    assert_eq!(cursor, CursorIcon::Default);
    assert_eq!(draw(15., vec![]).0, CursorIcon::None);
    let (cursor, zoomed) = draw(
        16.,
        vec![Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::Vec2::Y,
            modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
        }],
    );
    assert_eq!(cursor, CursorIcon::Default);
    assert!(zoomed.width() > original.width());
    assert_eq!(draw(18., vec![]).0, CursorIcon::None);
    let press = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    assert_eq!(draw(19., vec![press(true)]).0, CursorIcon::Default);
    let (cursor, panned) = draw(20., vec![Event::PointerMoved(pos + egui::Vec2::X * 10.)]);
    assert_eq!(cursor, CursorIcon::Default);
    assert!(panned.left() > zoomed.left());
    assert_eq!(draw(23., vec![]).0, CursorIcon::Default);
    assert_eq!(draw(24., vec![press(false)]).0, CursorIcon::Default);
    assert_eq!(draw(26., vec![]).0, CursorIcon::None);
}

#[test]
fn leaving_the_window_or_losing_focus_restarts_the_wait() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    let mut cursor = |time, focused, events| {
        let input = RawInput {
            time: Some(time),
            focused,
            events,
            ..Default::default()
        };
        ctx.test_ui(input, |ui| v.draw(ui, None))
            .platform_output
            .cursor_icon
    };
    let moved = Event::PointerMoved(pos2(300., 160.));
    cursor(10., true, vec![moved.clone()]);
    assert_eq!(cursor(12., true, vec![]), CursorIcon::None);
    assert_eq!(
        cursor(13., false, vec![Event::WindowFocused(false)]),
        CursorIcon::Default
    );
    assert_eq!(cursor(16., false, vec![]), CursorIcon::Default);
    assert_eq!(
        cursor(17., true, vec![Event::WindowFocused(true)]),
        CursorIcon::Default
    );
    assert_eq!(cursor(19., true, vec![]), CursorIcon::None);
    assert_eq!(
        cursor(20., true, vec![Event::PointerGone]),
        CursorIcon::Default
    );
    assert_eq!(cursor(23., true, vec![moved]), CursorIcon::Default);
    assert_eq!(cursor(25., true, vec![]), CursorIcon::None);
}

#[test]
fn an_open_menu_keeps_the_pointer_visible_even_outside_its_bounds() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    let pos = pos2(100., 80.);
    let click = [true, false].map(|pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    });
    frame(&ctx, &mut v, 10., vec![Event::PointerMoved(pos)]);
    assert_eq!(
        frame(&ctx, &mut v, 12., vec![]).platform_output.cursor_icon,
        CursorIcon::None
    );
    let shown = frame(&ctx, &mut v, 13., click.into());
    assert_eq!(shown.platform_output.cursor_icon, CursorIcon::Default);
    frame(
        &ctx,
        &mut v,
        14.,
        vec![Event::PointerMoved(pos2(490., 210.))],
    );
    let menu = frame(&ctx, &mut v, 17., vec![]);
    assert!(
        menu.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Actual Size"))
    );
    assert_eq!(menu.platform_output.cursor_icon, CursorIcon::Default);
}

#[test]
fn the_file_info_path_keeps_its_hand_cursor() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    v.show_file_info = true;
    frame(&ctx, &mut v, 10., vec![]);
    let hud = frame(&ctx, &mut v, 11., vec![]);
    let path = hud
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().ends_with("red.png") => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    frame(&ctx, &mut v, 12., vec![Event::PointerMoved(path)]);
    let idle = frame(&ctx, &mut v, 15., vec![]);
    assert_eq!(idle.platform_output.cursor_icon, CursorIcon::PointingHand);
}

#[test]
fn keyboard_navigation_keeps_the_stationary_pointer_hidden() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    let mut draw = |time, events| frame(&ctx, &mut v, time, events);
    let finish = |color| {
        let (path, send) = requests.try_recv().unwrap();
        send.send(Ok((
            egui::ColorImage::filled([8, 8], color),
            memory::Budget::new(1 << 20).reserve(256).unwrap(),
            Default::default(),
        )))
        .unwrap();
        path
    };
    let press = |key| {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]
    };
    draw(9., vec![]);
    assert_eq!(finish(Color32::RED), PathBuf::from("one"));
    draw(10., vec![Event::PointerMoved(pos2(300., 160.))]);
    let first = draw(12., vec![]);
    assert!(preview::displayed_mesh(&first).is_some());
    assert_eq!(first.platform_output.cursor_icon, CursorIcon::None);
    let space = draw(13., press(Key::Space));
    assert_eq!(space.platform_output.cursor_icon, CursorIcon::None);
    let navigating = draw(14., press(Key::ArrowRight));
    let waiting = draw(14.1, vec![]);
    assert!(preview::displayed_mesh(&waiting).is_none());
    assert_eq!(finish(Color32::BLUE), PathBuf::from("two"));
    let loaded = draw(14.2, vec![]);
    assert!(preview::displayed_mesh(&loaded).is_some());
    let settled = draw(14.5, vec![]);
    for out in [&navigating, &waiting, &loaded, &settled] {
        assert!(!image_close_visible(out));
    }
    assert_eq!(
        [&navigating, &waiting, &loaded, &settled].map(|out| out.platform_output.cursor_icon),
        [CursorIcon::None; 4]
    );
    assert_eq!(
        settled.viewport_output[&ViewportId::ROOT].repaint_delay,
        Duration::MAX
    );

    // Navigating before the deadline also preserves the original wait.
    draw(15., vec![Event::PointerMoved(pos2(320., 160.))]);
    draw(16., press(Key::ArrowLeft));
    assert_eq!(finish(Color32::RED), PathBuf::from("one"));
    draw(16.1, vec![]);
    let pending = draw(16.5, vec![]);
    assert_eq!(pending.platform_output.cursor_icon, CursorIcon::Default);
    assert_eq!(
        pending.viewport_output[&ViewportId::ROOT].repaint_delay,
        Duration::from_millis(320)
    );
    assert_eq!(
        draw(17., vec![]).platform_output.cursor_icon,
        CursorIcon::None
    );
}

fn image_close_visible(out: &crate::test_ui::TestOutput) -> bool {
    out.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Circle(c)
        if c.radius + c.stroke.width == 15.)
    })
}

#[test]
fn image_controls_fade_with_the_cursor_but_the_outline_and_image_stay_put() {
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    let mut draw = |time, events| frame(&ctx, &mut v, time, events);
    let start = draw(10., vec![Event::PointerMoved(pos2(300., 160.))]);
    assert!(image_close_visible(&start));
    let idle = draw(12., vec![]);
    assert!(!image_close_visible(&idle));
    assert!(idle.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r)
        if r.corner_radius == egui::CornerRadius::same(14) && r.stroke == egui::Stroke::new(1.,Color32::from_white_alpha(107)))));
    let bounds = |out| preview::displayed_mesh(out).unwrap().calc_bounds();
    assert_eq!(bounds(&start), bounds(&idle));

    let close = ctx.content_rect().right_top() + egui::vec2(-25., 25.);
    let click = || {
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: close,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            })
            .to_vec()
    };
    let closed = |out: &crate::test_ui::TestOutput| {
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Close)
    };
    let wake = draw(13., click());
    assert!(!closed(&wake));
    assert!(image_close_visible(&wake));
    draw(13.1, vec![Event::PointerMoved(close)]);
    let hover = draw(16., vec![]);
    assert!(image_close_visible(&hover));
    assert_eq!(hover.platform_output.cursor_icon, CursorIcon::Default);
    assert!(closed(&draw(16.1, click())));
}

#[test]
fn file_info_takes_priority_over_the_image_grip_in_short_windows() {
    let _guard = crate::clipboard::COPY_TEST.lock().unwrap();
    let ctx = egui::Context::default();
    let mut v = image(&ctx);
    v.show_file_info = true;
    let size = egui::vec2(210., 74.);
    draw_at(&ctx, &mut v, &[], size);
    let out = draw_at(&ctx, &mut v, &[], size);
    let path = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().ends_with("red.png") => {
                Some(t.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap();
    let pos = path.intersect(egui::Rect::from_center_size(
        pos2(105., 21.),
        egui::vec2(112., 26.),
    ));
    assert!(
        pos.is_positive(),
        "expected path over the grip, got {path:?}"
    );
    let pos = pos.center();
    let mut press = |pressed| {
        frame(
            &ctx,
            &mut v,
            if pressed { 20. } else { 20.1 },
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ],
        )
    };
    let down = press(true);
    assert!(
        !down.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
    assert!(
        press(false)
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(path) if path.ends_with("red.png")))
    );
}
