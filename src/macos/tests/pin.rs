use super::*;
use crate::test_ui::TestOutput;
use egui::{Event, Key, PointerButton, WindowLevel};

fn click(button: PointerButton, pos: egui::Pos2) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::PointerButton {
            button,
            pos,
            pressed,
            modifiers: Default::default(),
        })
        .to_vec()
}

fn label(frame: &TestOutput, text: &str) -> Option<egui::Pos2> {
    frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

fn choose(mut frame: impl FnMut(Vec<Event>) -> TestOutput, text: &str) -> TestOutput {
    frame(click(PointerButton::Secondary, egui::pos2(40., 40.)));
    let mut menu = frame(vec![]);
    if text == "Always on Top" {
        assert!(label(&menu, text).is_none());
        let options = label(&menu, "Options").expect("Options");
        let gallery_or_error =
            label(&menu, "Sort by").is_some() && label(&menu, "Fullscreen").is_none();
        frame(click(PointerButton::Primary, options));
        menu = frame(vec![]);
        assert!(label(&menu, "Shift+T").is_some());
        if gallery_or_error {
            assert!(label(&menu, "Remember Recent Images").is_none());
            assert!(label(&menu, "Clear Recent Images").is_none());
        } else {
            let pin = label(&menu, text).unwrap().y;
            if label(&menu, "Fullscreen").is_some() {
                assert!(label(&menu, "Show File Info").unwrap().y < pin);
            } else {
                assert!(label(&menu, "Show File Info").is_none());
            }
            let history = label(&menu, "Remember Recent Images").unwrap().y;
            assert!(pin < history && history < label(&menu, "Clear Recent Images").unwrap().y);
        }
    }
    let point = label(&menu, text).unwrap_or_else(|| panic!("missing {text}"));
    frame(click(PointerButton::Primary, point))
}

fn expect_level(output: &TestOutput, id: ViewportId, level: WindowLevel) {
    assert!(
        output.viewport_output[&id]
            .commands
            .contains(&ViewportCommand::WindowLevel(level))
    );
    for (other, viewport) in &output.viewport_output {
        assert!(!viewport.commands.contains(&ViewportCommand::Focus));
        if *other != id {
            assert!(
                !viewport
                    .commands
                    .iter()
                    .any(|c| matches!(c, ViewportCommand::WindowLevel(_)))
            );
        }
    }
}

#[test]
fn finder_image_and_root_gallery_change_level_independently() {
    let ctx = egui::Context::default();
    let mut app = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    app.root.as_mut().unwrap().gallery.visible = true;
    open("tests/images/red.gif");
    let root = draw(&ctx, &mut app, false);
    let (&id, child) = root
        .viewport_output
        .iter()
        .find(|(id, _)| **id != ViewportId::ROOT)
        .unwrap();
    let callback = child.viewport_ui_cb.as_ref().unwrap();
    let mut child_frame = |events| {
        let mut input = egui::RawInput {
            viewport_id: id,
            events,
            ..Default::default()
        };
        input.viewports.entry(id).or_default();
        ctx.test_ui(input, |ui| callback(ui))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !child_frame(vec![])
        .shapes
        .iter()
        .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
    {
        assert!(std::time::Instant::now() < deadline);
    }
    expect_level(
        &choose(&mut child_frame, "Always on Top"),
        id,
        WindowLevel::AlwaysOnTop,
    );
    let root_frame = |events| {
        ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| run(&mut app, ui),
        )
    };
    expect_level(
        &choose(root_frame, "Always on Top"),
        ViewportId::ROOT,
        WindowLevel::AlwaysOnTop,
    );
    child_frame(vec![Event::WindowFocused(false)]);
    child_frame(vec![Event::WindowFocused(true)]);
    expect_level(
        &choose(child_frame, "Always on Top"),
        id,
        WindowLevel::Normal,
    );
    let hidden = draw(&ctx, &mut app, true);
    expect_level(&hidden, ViewportId::ROOT, WindowLevel::Normal);
}

#[test]
fn menu_key_and_native_fullscreen_entry_clear_the_level_until_reenabled() {
    let ctx = egui::Context::default();
    let mut app = app(
        &ctx,
        Some(Session::single_file(
            "tests/images/corners-rotate.png".into(),
        )),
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
    let root = ViewportId::ROOT;
    let mut frame = |fullscreen, events| {
        let mut input = egui::RawInput {
            events,
            ..Default::default()
        };
        input.viewports.get_mut(&root).unwrap().fullscreen = Some(fullscreen);
        ctx.test_ui(input, |ui| run(&mut app, ui))
    };
    for source in ["menu", "keyboard", "native"] {
        expect_level(
            &choose(|e| frame(false, e), "Always on Top"),
            root,
            WindowLevel::AlwaysOnTop,
        );
        let entry = match source {
            "menu" => choose(|e| frame(false, e), "Fullscreen"),
            "keyboard" => frame(
                false,
                [true, false]
                    .map(|pressed| Event::Key {
                        key: Key::F,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    })
                    .to_vec(),
            ),
            _ => frame(true, vec![]),
        };
        expect_level(&entry, root, WindowLevel::Normal);
        if source != "native" {
            assert!(
                entry.viewport_output[&root]
                    .commands
                    .windows(2)
                    .any(|commands| commands
                        == [
                            ViewportCommand::WindowLevel(WindowLevel::Normal),
                            ViewportCommand::Fullscreen(true)
                        ])
            );
        }
        frame(true, click(PointerButton::Secondary, egui::pos2(40., 40.)));
        let options = label(&frame(true, vec![]), "Options").unwrap();
        frame(true, click(PointerButton::Primary, options));
        assert!(label(&frame(true, vec![]), "Always on Top").is_none());
        let exit = frame(false, vec![]);
        assert!(
            !exit.viewport_output[&root]
                .commands
                .contains(&ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop))
        );
    }
}

#[test]
fn empty_window_can_disable_after_an_unsuccessful_drop() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx, None, None);
    let mut frame = |input| ctx.test_ui(input, |ui| run(&mut app, ui));
    expect_level(
        &choose(
            |events| {
                frame(egui::RawInput {
                    events,
                    ..Default::default()
                })
            },
            "Always on Top",
        ),
        ViewportId::ROOT,
        WindowLevel::AlwaysOnTop,
    );
    frame(egui::RawInput {
        dropped_files: vec![crate::session::dropped("missing.jpg".into())],
        ..Default::default()
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while label(&frame(Default::default()), "missing.jpg").is_none() {
        assert!(std::time::Instant::now() < deadline);
    }
    expect_level(
        &choose(
            |events| {
                frame(egui::RawInput {
                    events,
                    ..Default::default()
                })
            },
            "Always on Top",
        ),
        ViewportId::ROOT,
        WindowLevel::Normal,
    );
}

fn key_t(modifiers: egui::Modifiers, pressed: bool) -> Event {
    Event::Key {
        key: Key::T,
        pressed,
        physical_key: None,
        modifiers,
        repeat: false,
    }
}

fn expect_no_level(out: &TestOutput) {
    assert!(
        !out.viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .any(|c| matches!(c, ViewportCommand::WindowLevel(_)))
    );
}

#[test]
fn shift_t_is_exact_and_toggles_once_in_the_focused_window() {
    use egui::Modifiers;
    let ctx = egui::Context::default();
    let mut app = app(&ctx, None, None);
    let mut frame = |focused, fullscreen, events| {
        let mut input = egui::RawInput {
            focused,
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .fullscreen = Some(fullscreen);
        ctx.test_ui(input, |ui| run(&mut app, ui))
    };
    let shift = Modifiers::SHIFT;
    let tap = |mods| vec![key_t(mods, true), key_t(mods, false)];
    for other in [
        Modifiers::NONE,
        shift | Modifiers::CTRL,
        shift | Modifiers::ALT,
        shift | Modifiers::MAC_CMD,
    ] {
        expect_no_level(&frame(true, false, tap(other)));
    }
    expect_no_level(&frame(false, false, tap(shift)));
    expect_no_level(&frame(true, true, tap(shift)));
    let mut lost_focus = tap(shift);
    lost_focus.push(Event::WindowFocused(false));
    expect_no_level(&frame(true, false, lost_focus));
    expect_level(
        &frame(true, false, vec![key_t(shift, true)]),
        ViewportId::ROOT,
        WindowLevel::AlwaysOnTop,
    );
    expect_no_level(&frame(true, false, vec![key_t(shift, true)]));
    expect_no_level(&frame(true, false, vec![key_t(shift, false)]));
    expect_level(
        &frame(true, false, tap(shift)),
        ViewportId::ROOT,
        WindowLevel::Normal,
    );
}

#[test]
fn shift_t_taps_in_one_frame_request_only_the_final_level() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx, None, None);
    let mut taps = |count| {
        let events = (0..count)
            .flat_map(|_| [true, false].map(|pressed| key_t(egui::Modifiers::SHIFT, pressed)))
            .collect();
        ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| run(&mut app, ui),
        )
    };
    expect_no_level(&taps(2));
    let out = taps(3);
    let levels: Vec<_> = out.viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .filter_map(|command| {
            if let ViewportCommand::WindowLevel(level) = command {
                Some(*level)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(levels, [WindowLevel::AlwaysOnTop]);
}

#[test]
fn shift_t_leaves_gallery_typing_menus_and_dialogs_alone() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    windows.root.as_mut().unwrap().gallery.visible = true;
    let input = |events| egui::RawInput {
        events,
        ..Default::default()
    };
    let shift_t = || {
        vec![
            key_t(egui::Modifiers::SHIFT, true),
            Event::Text("T".into()),
            key_t(egui::Modifiers::SHIFT, false),
        ]
    };
    let mut frame = |events| ctx.test_ui(input(events), |ui| run(&mut windows, ui));
    frame(vec![Event::Text("/".into())]);
    frame(vec![]);
    assert!(ctx.egui_wants_keyboard_input());
    let typed = frame(shift_t());
    expect_no_level(&typed);
    let filtered = frame(vec![]);
    assert!(label(&filtered, "No matches").is_some());
    frame(click(PointerButton::Secondary, egui::pos2(150., 180.)));
    let menu = frame(shift_t());
    assert!(label(&menu, "Options").is_some());
    expect_no_level(&menu);

    let ctx = egui::Context::default();
    let mut empty = app(&ctx, None, None);
    let picker = &mut empty.root.as_mut().unwrap().picker;
    ctx.test_ui(
        input(vec![Event::Key {
            key: Key::O,
            modifiers: egui::Modifiers::COMMAND,
            pressed: true,
            repeat: false,
            physical_key: None,
        }]),
        |ui| {
            picker.show(ui, &mut Default::default(), false, false, |_| {
                std::future::pending()
            });
        },
    );
    expect_no_level(&ctx.test_ui(input(shift_t()), |ui| run(&mut empty, ui)));
}
