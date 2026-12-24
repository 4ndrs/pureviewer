use super::*;

fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) -> crate::test_ui::TestOutput {
    let events = events
        .into_iter()
        .flat_map(|event| {
            let release = if let Event::Key { key, modifiers, .. } = event {
                Some(Event::Key {
                    key,
                    modifiers,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                })
            } else {
                None
            };
            std::iter::once(event).chain(release)
        })
        .collect();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 300.),
        )),
        events,
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}
fn press(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

#[test]
fn gallery_search_focus_filters_the_grid_and_down_leaves_the_outline_in_place() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![press(Key::Slash), Event::Text("/".into())],
    );
    assert!(ctx.egui_wants_keyboard_input());
    let result = frame(&ctx, &mut v, vec![Event::Text("T".into())]);
    assert!(ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    assert_eq!(outline(&result).left(), 1.);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    assert!(!ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

#[test]
fn gallery_search_protects_shortcuts_and_opens_only_a_highlighted_match() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![Event::Key {
            key: Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    assert!(ctx.egui_wants_keyboard_input());
    let keys = vec![
        press(Key::G),
        Event::Text("g".into()),
        press(Key::I),
        Event::Text("i".into()),
        press(Key::F),
        Event::Text("f".into()),
        press(Key::Q),
        Event::Text("q".into()),
    ];
    let out = frame(&ctx, &mut v, keys);
    assert!(v.gallery.visible);
    assert!(!v.show_file_info);
    assert!(
        !out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(
                cmd,
                egui::ViewportCommand::Close | egui::ViewportCommand::Fullscreen(_)
            ))
    );
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="No matches"))
    );
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(v.gallery.visible);
    assert!(ctx.egui_wants_keyboard_input());
    draw(&ctx, &mut v, &[Key::Backspace; 4]);
    frame(&ctx, &mut v, vec![Event::Text("three".into())]);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

#[test]
fn gallery_search_escape_restores_the_original_position_unless_navigated() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 300.));
    let before = outline(&initial);
    for moved in [false, true] {
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(&ctx, &mut v, vec![Event::Text("t".into())]);
        if moved {
            frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
            frame(&ctx, &mut v, vec![press(Key::ArrowRight)]);
        }
        let after = frame(&ctx, &mut v, vec![press(Key::Escape)]);
        assert!(!ctx.egui_wants_keyboard_input());
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.matches().len(), 4);
        assert_eq!(session.index(), if moved { 2 } else { 3 });
        if !moved {
            assert_eq!(outline(&after), before);
        }
    }
}
