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
    let menu = frame(vec![]);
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
    open("tests/images/corners-rotate.png");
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
                vec![Event::Key {
                    key: Key::F,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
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
