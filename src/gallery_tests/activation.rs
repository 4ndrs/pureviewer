use super::*;

fn inactive_gallery() -> (egui::Context, Viewer) {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, false, vec![Event::WindowFocused(false)]);
    (ctx, v)
}

fn frame(ctx: &egui::Context, v: &mut Viewer, focused: bool, events: Vec<Event>) {
    ctx.test_ui(
        egui::RawInput {
            focused,
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

fn primary(pressed: bool) -> Event {
    Event::PointerButton {
        pos: egui::pos2(350., 100.),
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    }
}

#[test]
fn keeps_the_highlight_and_the_next_click_opens() {
    for events in [
        vec![Event::WindowFocused(true), primary(true)],
        vec![primary(true), Event::WindowFocused(true)],
    ] {
        let (ctx, mut v) = inactive_gallery();
        frame(&ctx, &mut v, true, events);
        frame(&ctx, &mut v, true, vec![primary(false)]);
        assert!(v.gallery.visible);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);

        frame(&ctx, &mut v, true, vec![primary(true), primary(false)]);
        assert!(!v.gallery.visible);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    }
}

#[test]
fn press_before_focus_arrives_cannot_open_on_release() {
    let (ctx, mut v) = inactive_gallery();
    frame(&ctx, &mut v, false, vec![primary(true)]);
    frame(
        &ctx,
        &mut v,
        true,
        vec![Event::WindowFocused(true), primary(false)],
    );
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

#[test]
fn consumes_only_one_press_even_with_batched_clicks() {
    for previous_press in [false, true] {
        let (ctx, mut v) = inactive_gallery();
        let mut events = vec![Event::WindowFocused(true)];
        if previous_press {
            frame(&ctx, &mut v, false, vec![primary(true)]);
        } else {
            events.push(primary(true));
        }
        let first_tile = |pressed| Event::PointerButton {
            pos: egui::pos2(100., 100.),
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        events.extend([primary(false), first_tile(true), first_tile(false)]);
        frame(&ctx, &mut v, true, events);
        assert!(!v.gallery.visible);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    }
}

#[test]
fn refocus_after_a_cancelled_press_still_only_focuses() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        true,
        vec![
            primary(true),
            Event::WindowFocused(false),
            Event::WindowFocused(true),
            primary(true),
            primary(false),
        ],
    );
    assert!(v.gallery.visible);
}

#[test]
fn separate_focus_gain_leaves_the_first_click_available() {
    let (ctx, mut v) = inactive_gallery();
    frame(&ctx, &mut v, true, vec![Event::WindowFocused(true)]);
    frame(&ctx, &mut v, true, vec![primary(true), primary(false)]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

#[test]
fn activation_press_can_drag_the_file_without_moving_the_highlight() {
    let (ctx, mut v) = inactive_gallery();
    v.gallery.drag.accept = true;
    frame(
        &ctx,
        &mut v,
        true,
        vec![Event::WindowFocused(true), primary(true)],
    );
    frame(
        &ctx,
        &mut v,
        true,
        vec![Event::PointerMoved(egui::pos2(300., 100.))],
    );
    assert_eq!(
        v.gallery.drag.offered,
        [std::path::absolute("two").unwrap()]
    );
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
}

#[test]
fn activation_right_click_opens_the_menu_without_moving_the_highlight() {
    let (ctx, mut v) = inactive_gallery();
    let right = Event::PointerButton {
        pos: egui::pos2(350., 100.),
        pressed: true,
        button: egui::PointerButton::Secondary,
        modifiers: Default::default(),
    };
    frame(&ctx, &mut v, true, vec![Event::WindowFocused(true), right]);
    assert!(v.menu.is_open());
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
}

#[test]
fn activating_with_search_focused_also_leaves_text_entry() {
    for batched in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[Key::Slash]);
        frame(&ctx, &mut v, true, vec![Event::Text("one".into())]);
        frame(&ctx, &mut v, false, vec![Event::WindowFocused(false)]);
        let mut events = vec![Event::WindowFocused(true), primary(true), primary(false)];
        if batched {
            events.extend([primary(true), primary(false)]);
        }
        frame(&ctx, &mut v, true, events);
        if !batched {
            assert!(v.gallery.visible);
            assert!(!ctx.egui_wants_keyboard_input());
            assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
            frame(&ctx, &mut v, true, vec![primary(true), primary(false)]);
        }
        assert!(!v.gallery.visible);
        assert_eq!(v.session.unwrap().unwrap().index(), 3);
    }
}
