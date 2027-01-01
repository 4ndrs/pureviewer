use super::*;
use egui::{Event, Key, Modifiers};

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn each_f_tap_finishes_before_the_fullscreen_transition_in_root_and_finder_windows() {
    for finder in [false, true] {
        let ctx = egui::Context::default();
        let mut app = app(
            &ctx,
            Some(Session::single_file("tests/images/red.png".into())),
            None,
        );
        if finder {
            open("tests/images/red.png");
        }
        let root = draw(&ctx, &mut app, false);
        let id = if finder {
            *root
                .viewport_output
                .keys()
                .find(|id| **id != ViewportId::ROOT)
                .unwrap()
        } else {
            ViewportId::ROOT
        };
        // Finder opens asynchronously. Before the photo appears, Escape
        // belongs to the empty window and should leave fullscreen.
        if finder {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while !draw_child(&ctx, &root, id, false)
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
            {
                assert!(std::time::Instant::now() < deadline);
            }
        }
        let mut frame = |fullscreen, events| {
            let mut input = egui::RawInput {
                viewport_id: id,
                events,
                ..Default::default()
            };
            input.viewports.entry(id).or_default().fullscreen = Some(fullscreen);
            let out = ctx.test_ui(input, |ui| {
                if finder {
                    root.viewport_output[&id].viewport_ui_cb.as_ref().unwrap()(ui);
                } else {
                    run(&mut app, ui);
                }
            });
            out.viewport_output[&id]
                .commands
                .iter()
                .filter_map(|command| match command {
                    ViewportCommand::Fullscreen(value) => Some(*value),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        for fullscreen in [false, true, false, true, false] {
            for _ in 0..3 {
                assert!(frame(fullscreen, vec![key(Key::F, true)]).is_empty());
            }
            assert_eq!(frame(fullscreen, vec![key(Key::F, false)]), [!fullscreen]);
        }
        assert!(frame(true, vec![key(Key::F, true)]).is_empty());
        assert!(frame(true, vec![key(Key::Escape, true)]).is_empty());
        assert!(frame(true, vec![key(Key::Escape, false)]).is_empty());
        assert!(frame(true, vec![key(Key::F, false)]).is_empty());
        assert_eq!(frame(true, vec![key(Key::Escape, true)]), [false]);
        assert!(frame(false, vec![key(Key::Escape, false)]).is_empty());
        assert_eq!(
            frame(false, vec![key(Key::F, true), key(Key::F, false)]),
            [true]
        );
    }
}

#[test]
fn leaving_the_viewer_or_opening_a_menu_cancels_a_held_fullscreen_shortcut() {
    let ctx = egui::Context::default();
    let mut app = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !draw(&ctx, &mut app, false)
        .shapes
        .iter()
        .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
    {
        assert!(std::time::Instant::now() < deadline);
    }
    let mut frame = |events| {
        let out = ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| run(&mut app, ui),
        );
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Fullscreen(true))
    };
    assert!(!frame(vec![key(Key::F, true)]));
    assert!(!frame(vec![Event::WindowFocused(false)]));
    assert!(!frame(vec![Event::WindowFocused(true), key(Key::F, false)]));
    assert!(!frame(vec![key(Key::F, true)]));
    assert!(!frame(
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(40., 40.),
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            })
            .to_vec()
    ));
    assert!(!frame(vec![
        key(Key::Escape, true),
        key(Key::Escape, false)
    ]));
    assert!(!frame(vec![key(Key::F, false)]));
    assert!(frame(vec![key(Key::F, true), key(Key::F, false)]));
}
