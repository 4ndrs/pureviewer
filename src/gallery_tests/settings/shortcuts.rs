use super::*;

fn open(ctx: &egui::Context, v: &mut Viewer) -> TestOutput {
    frame(ctx, v, LARGE, shortcut());
    frame(ctx, v, LARGE, vec![]);
    let page = frame(ctx, v, LARGE, vec![]);
    frame(ctx, v, LARGE, click(label(&page, "Shortcuts").center()));
    frame(ctx, v, LARGE, vec![])
}

#[test]
fn shortcuts_capture_blocks_conflicts_and_saves_alternatives_only_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    for save in [false, true] {
        let page = open(&ctx, &mut v);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        button_in_row(&page, "Next Image", "Enter");
        draw(click(button_in_row(&page, "Next Image", "+")));
        draw(vec![]);
        draw(key(Key::ArrowLeft, Modifiers::NONE));
        let blocked = draw(vec![]);
        label(
            &blocked,
            "Left is already assigned to Previous Image in image view.",
        );
        draw(click(label(&blocked, "Add").center()));
        draw(key(Key::Escape, Modifiers::NONE));
        let page = draw(vec![]);
        draw(click(button_in_row(&page, "Next Image", "+")));
        draw(vec![]);
        let mut events = key(Key::N, Modifiers::NONE);
        events.push(Event::Text("n".into()));
        draw(events);
        draw(key(Key::ShiftLeft, Modifiers::SHIFT));
        draw(key(Key::Tab, Modifiers::SHIFT));
        let valid = draw(vec![]);
        draw(click(label(&valid, "Add").center()));
        let page = draw(vec![]);
        button_in_row(&page, "Next Image", "N");
        button_in_row(&page, "Next Image", "Right");
        assert!(!path.exists());
        draw(click(
            label(&page, if save { "Save" } else { "Cancel" }).center(),
        ));
        draw(vec![]);
        draw(key(Key::N, Modifiers::NONE));
        assert_eq!(gallery_session(&v).index(), usize::from(save));
    }
    let ctx = egui::Context::default();
    let mut reopened = viewer(&ctx, Some(store));
    draw(&ctx, &mut reopened, &[Key::N, Key::ArrowRight, Key::Enter]);
    assert_eq!(gallery_session(&reopened).index(), 3);
}

#[test]
fn shortcuts_filter_replace_remove_and_restore_work_in_both_themes() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let page = open(&ctx, &mut v);
        page.assert_contrast(theme, &["Next Image", "Right", "Enter", "+"]);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(click(label(&page, "Find action or key").center()));
        draw(vec![Event::Text("gallery".into())]);
        let page = draw(vec![]);
        assert_field_focus(&ctx, &page);
        label(&page, "Open Highlighted Thumbnail");
        assert!(
            !page.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Next Image")
            )
        );
        draw(click(button_in_row(&page, "Move Right", "Right")));
        draw(vec![]);
        draw(key(Key::N, Modifiers::SHIFT));
        let capture = tab_to(&ctx, &mut draw, Modifiers::NONE, "Replace");
        label(&capture, "Shift+N");
        if theme == egui::Theme::Light {
            let text = label(&capture, "Replace");
            assert!(capture.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains_rect(text) && r.stroke.width >= 2. && r.stroke.color == egui::Color32::WHITE)));
        }
        draw(key(Key::Enter, Modifiers::NONE));
        draw(vec![]);
        let page = draw(vec![]);
        draw(click(button_in_row(&page, "Move Right", "Shift+N")));
        draw(vec![]);
        let capture = draw(vec![]);
        draw(click(label(&capture, "Remove").center()));
        let page = draw(vec![]);
        button_in_row(&page, "Move Right", "Unassigned");
        draw(click(label(&page, "Restore defaults").center()));
        let page = draw(vec![]);
        button_in_row(&page, "Move Right", "Right");
        draw(key(Key::Escape, Modifiers::NONE));
        assert!(v.settings.is_none());
    }
}

#[test]
fn shortcuts_compact_selector_scroll_and_capture_keep_controls_reachable() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let small = vec2(320., 128.);
    frame(&ctx, &mut v, small, shortcut());
    frame(&ctx, &mut v, small, vec![]);
    let page = frame(&ctx, &mut v, small, vec![]);
    frame(&ctx, &mut v, small, click(label(&page, "Loading").center()));
    frame(&ctx, &mut v, small, vec![]);
    tab_to(
        &ctx,
        &mut |events| frame(&ctx, &mut v, small, events),
        Modifiers::NONE,
        "Shortcuts",
    );
    frame(&ctx, &mut v, small, key(Key::Enter, Modifiers::NONE));
    frame(&ctx, &mut v, small, vec![]);
    let page = frame(&ctx, &mut v, small, vec![]);
    label(&page, "Find action or key");
    let mut draw = |events| frame(&ctx, &mut v, vec2(320., 260.), events);
    draw(vec![]);
    let initial = draw(vec![]);
    let position = label(&initial, "Find action or key");
    tab_to(&ctx, &mut draw, Modifiers::NONE, "Right");
    let down = tab_to(&ctx, &mut draw, Modifiers::NONE, "Down");
    assert_eq!(position, label(&down, "Find action or key"));
    let up = tab_to(&ctx, &mut draw, Modifiers::SHIFT, "Right");
    assert_eq!(position, label(&up, "Find action or key"));
    draw(key(Key::Enter, Modifiers::NONE));
    draw(vec![]);
    draw(key(Key::N, Modifiers::NONE));
    tab_to(&ctx, &mut draw, Modifiers::NONE, "Replace");
    draw(key(Key::Escape, Modifiers::NONE));
    label(&draw(vec![]), "Find action or key");
}

#[test]
fn customized_primary_settings_chord_works_while_typing_and_restores_search_focus() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nsettings = ['Mod+J']\nsearch_gallery = ['Mod+L']",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(key(Key::G, Modifiers::NONE));
    draw(key(Key::L, Modifiers::COMMAND));
    draw(vec![Event::Text("tw".into())]);
    assert!(ctx.text_edit_focused());
    draw(key(Key::J, Modifiers::COMMAND));
    draw(vec![]);
    label(&draw(vec![]), "Settings");
    draw(key(Key::Escape, Modifiers::NONE));
    draw(vec![]);
    label(&draw(vec![Event::Text("o".into())]), "two");
}

#[test]
fn customized_settings_keeps_editing_commands_in_gallery_search() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nsettings = ['Mod+Left','Mod+Right','Mod+Backspace','Mod+Delete']",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    frame(&ctx, &mut v, LARGE, vec![Event::Text("one".into())]);
    for code in [Key::ArrowLeft, Key::ArrowRight, Key::Delete, Key::Backspace] {
        frame(&ctx, &mut v, LARGE, key(code, Modifiers::COMMAND));
        assert!(v.settings.is_none());
        assert!(ctx.text_edit_focused());
    }
    draw(&ctx, &mut v, &[Key::Escape]);
    frame(&ctx, &mut v, LARGE, key(Key::ArrowLeft, Modifiers::COMMAND));
    assert!(v.settings.is_some());
}

#[test]
fn customized_settings_respects_ctrl_deletion_in_gallery_search() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    // Linux reports both ctrl and command for a physical Ctrl key.
    let hide = if cfg!(target_os = "macos") {
        ""
    } else {
        ", 'Mod+Shift+H'"
    };
    std::fs::write(
        &path,
        format!(
            "[shortcuts]\nsettings = ['Mod+Ctrl+U','Mod+Ctrl+Shift+K','Mod+Ctrl+Shift+W'{hide}]"
        ),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    for code in [Key::U, Key::H, Key::K, Key::W] {
        let modifiers = if code == Key::U {
            ctrl
        } else {
            ctrl | Modifiers::SHIFT
        };
        frame(&ctx, &mut v, LARGE, vec![Event::Text("one".into())]);
        frame(&ctx, &mut v, LARGE, key(code, modifiers));
        assert!(v.settings.is_none());
        assert!(ctx.text_edit_focused());
    }
    draw(&ctx, &mut v, &[Key::Escape]);
    frame(&ctx, &mut v, LARGE, key(Key::U, ctrl));
    assert!(v.settings.is_some());
}

#[test]
fn shortcut_controls_keep_contrast_on_hover_focus_and_disabled_states() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let page = open(&ctx, &mut v);
        let blue = button_fill(&page, "Shortcuts");
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        let hover = |out: &TestOutput, name| vec![Event::PointerMoved(label(out, name).center())];
        draw(hover(&page, "Restore defaults"));
        let disabled = draw(vec![]);
        assert_ne!(button_fill(&disabled, "Restore defaults"), blue);
        disabled.assert_contrast(theme, &["Restore defaults"]);
        for name in ["+", "Right"] {
            draw(hover(&page, name));
            let out = draw(vec![]);
            out.assert_contrast(theme, &[name]);
            assert_eq!(button_fill(&page, name), button_fill(&out, name));
        }
        draw(vec![Event::PointerGone]);
        let keycap = tab_to(&ctx, &mut draw, Modifiers::NONE, "Right");
        keycap.assert_contrast(theme, &["Right"]);
        draw(key(Key::Enter, Modifiers::NONE));
        draw(vec![]);
        let capture = draw(vec![]);
        draw(hover(&capture, "Replace"));
        let disabled = draw(vec![]);
        disabled.assert_contrast(theme, &["Replace"]);
        assert_ne!(button_fill(&disabled, "Replace"), blue);
        draw(hover(&capture, "Remove"));
        let remove = draw(vec![]);
        let red = button_fill(&remove, "Remove");
        assert!(red.r() > red.b() && red.r() > red.g());
        remove.assert_contrast(egui::Theme::Dark, &["Remove"]);
        draw(key(Key::N, Modifiers::NONE));
        let capture = draw(vec![]);
        draw(hover(&capture, "Replace"));
        let hovered = draw(vec![]);
        assert_eq!(button_fill(&capture, "Replace"), blue);
        assert_ne!(button_fill(&hovered, "Replace"), blue);
        hovered.assert_contrast(egui::Theme::Dark, &["Replace"]);
        draw(vec![Event::PointerGone]);
        let focused = tab_to(&ctx, &mut draw, Modifiers::NONE, "Replace");
        focused.assert_contrast(egui::Theme::Dark, &["Replace"]);
        draw(key(Key::Enter, Modifiers::NONE));
        draw(vec![]);
        let page = draw(vec![]);
        draw(hover(&page, "Restore defaults"));
        let out = draw(vec![]);
        assert_ne!(button_fill(&out, "Restore defaults"), blue);
        out.assert_contrast(theme, &["Restore defaults"]);
        draw(click(label(&page, "Find action or key").center()));
        draw(vec![Event::PointerGone]);
        let focused = tab_to(&ctx, &mut draw, Modifiers::SHIFT, "Restore defaults");
        focused.assert_contrast(theme, &["Restore defaults"]);
    }
}

fn punctuation(key_code: Key, mods: Modifiers, symbol: &str) -> Vec<Event> {
    let mut keys = key(key_code, mods);
    keys.insert(1, Event::Text(symbol.into()));
    keys
}

#[test]
fn layout_punctuation_survives_capture_search_restart_and_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut page = open(&ctx, &mut v);
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    for (row, old, mods, symbol) in [
        ("Next Image", "Right", Modifiers::NONE, "<"),
        ("Previous Image", "Left", Modifiers::SHIFT, ">"),
    ] {
        draw(click(button_in_row(&page, row, old)));
        draw(vec![]);
        draw(punctuation(Key::Backtick, mods, symbol));
        let out = draw(vec![]);
        label(&out, symbol);
        draw(click(label(&out, "Replace").center()));
        page = draw(vec![]);
        button_in_row(&page, row, symbol);
    }
    draw(click(label(&page, "Save").center()));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    frame(&ctx, &mut v, LARGE, key(Key::Backtick, Modifiers::NONE));
    assert_eq!(gallery_session(&v).index(), 1);
    frame(&ctx, &mut v, LARGE, key(Key::Backtick, Modifiers::SHIFT));
    assert_eq!(gallery_session(&v).index(), 0);
    use pureviewer::shortcuts::Action;
    for native in [true, false] {
        assert_eq!(v.shortcuts.hint(Action::NextImage, native), "<");
        assert_eq!(v.shortcuts.hint(Action::PreviousImage, native), ">");
    }
    let page = open(&ctx, &mut v);
    button_in_row(&page, "Next Image", "<");
    button_in_row(&page, "Previous Image", ">");
    frame(
        &ctx,
        &mut v,
        LARGE,
        click(label(&page, "Find action or key").center()),
    );
    frame(&ctx, &mut v, LARGE, vec![Event::Text(">".into())]);
    let page = frame(&ctx, &mut v, LARGE, vec![]);
    button_in_row(&page, "Previous Image", ">");
    assert!(
        !page
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Next Image"))
    );
}

#[test]
fn layout_punctuation_can_relabel_a_legacy_binding_without_allowing_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nnext_image = ['Backtick']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    let page = open(&ctx, &mut v);
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(click(label(&page, "`").center()));
    draw(vec![]);
    for text in ["`", "two", "z"] {
        draw(punctuation(Key::Backtick, Modifiers::NONE, text));
        let out = draw(vec![]);
        label(&out, "Change `");
        label(&out, "` is already assigned to Next Image in image view.");
    }
    draw(vec![
        Event::Text("<".into()),
        Event::Ime(egui::ImeEvent::Commit(">".into())),
    ]);
    label(
        &draw(vec![]),
        "` is already assigned to Next Image in image view.",
    );
    draw(punctuation(Key::Backtick, Modifiers::NONE, "<"));
    let capture = draw(vec![]);
    draw(click(label(&capture, "Replace").center()));
    let page = draw(vec![]);
    button_in_row(&page, "Next Image", "<");
    draw(click(button_in_row(&page, "Next Image", "+")));
    draw(vec![]);
    draw(punctuation(Key::Backtick, Modifiers::NONE, "`"));
    label(
        &draw(vec![]),
        "` is already assigned to Next Image in image view.",
    );
    draw(punctuation(Key::Slash, Modifiers::COMMAND, ">"));
    label(
        &draw(vec![]),
        if cfg!(target_os = "macos") {
            "⌘/"
        } else {
            "Ctrl+/"
        },
    );
    draw(punctuation(Key::IntlBackslash, Modifiers::SHIFT, ">"));
    label(&draw(vec![]), ">");
    draw(punctuation(Key::R, Modifiers::SHIFT, "R"));
    label(
        &draw(vec![]),
        "Shift+R is already assigned to Rotate Left in image view.",
    );
}

#[test]
fn video_shortcuts_follow_experimental_switch_and_commit_only_on_save() {
    use pureviewer::{preferences::VIDEO_SUPPORTED, shortcuts::Action};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, Some(store.clone()));
    if !VIDEO_SUPPORTED {
        std::fs::write(&path, "video_playback = true").unwrap();
    }
    for save in [false, true] {
        let page = open(&ctx, &mut v);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(click(label(&page, "Find action or key").center()));
        draw(vec![Event::Text("video".into())]);
        let mut page = draw(vec![]);
        assert!(
            !page
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Video"))
        );
        if !VIDEO_SUPPORTED {
            return;
        }
        for item in ["Experimental", "Video playback", "Shortcuts"] {
            draw(click(label(&page, item).center()));
            draw(vec![]);
            page = draw(vec![]);
        }
        label(&page, "Video");
        button_in_row(&page, "Seek Backward 5 Seconds", "J");
        button_in_row(&page, "Seek Forward 5 Seconds", "L");
        button_in_row(&page, "Toggle Subtitles", "V");
        draw(click(button_in_row(&page, "Play/Pause", "Space")));
        draw(vec![]);
        draw(key(Key::J, Modifiers::NONE));
        let blocked = draw(vec![]);
        label(
            &blocked,
            "J is already assigned to Seek Backward 5 Seconds in video.",
        );
        draw(key(Key::K, Modifiers::NONE));
        let valid = draw(vec![]);
        draw(click(label(&valid, "Replace").center()));
        let page = draw(vec![]);
        button_in_row(&page, "Play/Pause", "K");
        assert!(!path.exists());
        draw(click(
            label(&page, if save { "Save" } else { "Cancel" }).center(),
        ));
        draw(vec![]);
        let saved = store.read().unwrap();
        assert_eq!(saved.video_playback, save);
        assert_eq!(
            saved.shortcuts.keys(Action::VideoPlayPause)[0].key,
            if save { Key::K } else { Key::Space }
        );
    }
}

#[test]
fn gallery_find_consumes_only_the_opening_key_and_keeps_a_batched_slash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nsearch_gallery = ['N', 'Mod+L']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = key(Key::N, Modifiers::NONE);
    events.push(Event::Text("n".into()));
    events.extend(key(Key::Slash, Modifiers::NONE));
    events.push(Event::Text("/".into()));
    events.push(Event::Text("two".into()));
    frame(&ctx, &mut v, LARGE, events);
    assert!(ctx.text_edit_focused());
    label(&frame(&ctx, &mut v, LARGE, vec![]), "/two");
}

#[test]
fn gallery_find_does_not_eat_query_text_when_slash_has_no_text_event() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = key(Key::Slash, Modifiers::NONE);
    events.push(Event::Text("two".into()));
    frame(&ctx, &mut v, LARGE, events);
    label(&frame(&ctx, &mut v, LARGE, vec![]), "two");
}

#[test]
fn gallery_find_respects_settings_focus_and_removed_defaults() {
    for keys in ["[]", "['Mod+L']"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(&path, format!("[shortcuts]\nsearch_gallery = {keys}")).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(path)));
        draw(&ctx, &mut v, &[Key::G]);
        let mut render = |events| frame(&ctx, &mut v, LARGE, events);
        render(key(Key::F, Modifiers::COMMAND));
        render(key(Key::Slash, Modifiers::NONE));
        render(vec![Event::Text("/".into())]);
        assert!(!ctx.text_edit_focused());
        render(shortcut());
        render(vec![]);
        label(&render(key(Key::L, Modifiers::COMMAND)), "Settings");
        render(key(Key::Escape, Modifiers::NONE));
        render(vec![]);
        render(vec![]);
        assert!(!ctx.text_edit_focused());
        render(key(Key::L, Modifiers::COMMAND));
        assert_eq!(ctx.text_edit_focused(), keys != "[]");
    }
}

#[test]
fn gallery_find_preserves_unrelated_single_characters_after_the_shortcut() {
    for (binding, code, generated, query) in [
        ("F8", Key::F8, None, "/"),
        ("F8", Key::F8, None, "x"),
        ("N", Key::N, None, "x"),
        ("N", Key::N, Some("n"), "/"),
        ("Backtick:>", Key::Backtick, Some(">"), "x"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(
            &path,
            format!("[shortcuts]\nsearch_gallery = ['{binding}']"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(path)));
        draw(&ctx, &mut v, &[Key::G]);
        let mut events = key(code, Modifiers::NONE);
        if let Some(text) = generated {
            events.push(Event::Text(text.into()));
        }
        events.push(Event::Text(query.into()));
        frame(&ctx, &mut v, LARGE, events);
        label(&frame(&ctx, &mut v, LARGE, vec![]), query);
    }
}

#[test]
fn gallery_find_requires_the_exact_primary_modifier_even_when_remapped() {
    for (binding, code) in [("Mod+F", Key::F), ("Mod+L", Key::L)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(
            &path,
            format!("[shortcuts]\nsearch_gallery = ['{binding}']"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(path)));
        draw(&ctx, &mut v, &[Key::G]);
        let primary = Modifiers::COMMAND
            | if cfg!(target_os = "macos") {
                Modifiers::MAC_CMD
            } else {
                Modifiers::CTRL
            };
        let mixed = Modifiers::COMMAND | Modifiers::CTRL | Modifiers::MAC_CMD;
        frame(&ctx, &mut v, LARGE, key(code, mixed));
        assert!(!ctx.text_edit_focused());
        frame(&ctx, &mut v, LARGE, key(code, primary));
        assert!(ctx.text_edit_focused());
    }
}

#[test]
fn gallery_find_consumes_only_adjacent_text_from_a_printable_physical_fallback() {
    for (binding, code, modifiers, text, expected) in [
        ("Shift+2", Key::Num2, Modifiers::SHIFT, "@", "x"),
        ("F8", Key::F8, Modifiers::NONE, "@", "@x"),
        ("N", Key::N, Modifiers::NONE, "x", "xx"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(
            &path,
            format!("[shortcuts]\nsearch_gallery = ['{binding}']"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(path)));
        draw(&ctx, &mut v, &[Key::G]);
        let mut events = key(code, modifiers);
        if let Event::Key { physical_key, .. } = &mut events[0] {
            *physical_key = Some(code);
        }
        events.insert(1, Event::Text(text.into()));
        events.push(Event::Text("x".into()));
        frame(&ctx, &mut v, LARGE, events);
        label(&frame(&ctx, &mut v, LARGE, vec![]), expected);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn gallery_find_with_physical_control_preserves_the_next_typed_slash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nsearch_gallery = ['Ctrl+Slash']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = key(Key::Slash, Modifiers::CTRL);
    events.push(Event::Text("/".into()));
    frame(&ctx, &mut v, LARGE, events);
    assert!(ctx.text_edit_focused());
    label(&frame(&ctx, &mut v, LARGE, vec![]), "/");
}

#[test]
fn gallery_search_focus_follows_the_last_of_down_and_find() {
    use pureviewer::shortcuts::{Action, Chord};

    for code in [Key::F, Key::L] {
        for find_last in [true, false] {
            let ctx = egui::Context::default();
            let mut v = viewer(&ctx, None);
            if code == Key::L {
                v.shortcuts
                    .edit(
                        Action::Search,
                        Some(1),
                        Some(Chord::new(code, Modifiers::COMMAND)),
                    )
                    .unwrap();
            }
            draw(&ctx, &mut v, &[Key::G]);
            draw(&ctx, &mut v, &[Key::Slash]);
            assert!(ctx.text_edit_focused());
            let find = key(code, Modifiers::COMMAND);
            let down = key(Key::ArrowDown, Modifiers::NONE);
            let batch = if find_last {
                [down, find]
            } else {
                [find, down]
            };
            frame(&ctx, &mut v, LARGE, batch.concat());
            assert_eq!(ctx.text_edit_focused(), find_last);
            assert_eq!(gallery_session(&v).index(), 0);
        }
    }
}

#[test]
fn gallery_history_shortcuts_can_be_reassigned_and_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let page = open(&ctx, &mut v);
    let mut render = |events| frame(&ctx, &mut v, LARGE, events);
    render(click(label(&page, "Find action or key").center()));
    let (prefix, modifiers) = if cfg!(target_os = "macos") {
        ("⌘", Modifiers::COMMAND | Modifiers::MAC_CMD)
    } else {
        ("Alt+", Modifiers::ALT)
    };
    render(vec![Event::Text(prefix.into())]);
    let page = render(vec![]);
    button_in_row(&page, "Forward", &format!("{prefix}Right"));
    button_in_row(&page, "Up", &format!("{prefix}Up"));
    render(click(button_in_row(
        &page,
        "Back",
        &format!("{prefix}Left"),
    )));
    render(vec![]);
    render(key(Key::N, Modifiers::NONE));
    let capture = render(vec![]);
    render(click(label(&capture, "Replace").center()));
    let page = render(vec![]);
    render(click(label(&page, "Save").center()));
    render(vec![]);
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    draw(&ctx, &mut v, &[Key::G]);
    let size = egui::vec2(512., 256.);
    super::super::folders::click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    frame(&ctx, &mut v, size, key(Key::ArrowLeft, modifiers));
    assert!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .is_some()
    );
    draw(&ctx, &mut v, &[Key::N]);
    assert!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .is_none()
    );
}

#[test]
fn folder_view_shortcut_can_be_reassigned_and_reopened() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let page = open(&ctx, &mut v);
    let mut render = |events| frame(&ctx, &mut v, LARGE, events);
    render(click(label(&page, "Find action or key").center()));
    render(vec![Event::Text("folder view".into())]);
    let page = render(vec![]);
    render(click(button_in_row(&page, "Toggle Folder View", "D")));
    render(vec![]);
    render(key(Key::N, Modifiers::NONE));
    let capture = render(vec![]);
    render(click(label(&capture, "Replace").center()));
    let page = render(vec![]);
    render(click(label(&page, "Save").center()));
    render(vec![]);
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::D]);
    assert!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .is_none()
    );
    draw(&ctx, &mut v, &[Key::N]);
    assert!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .is_some()
    );
}

#[test]
fn tab_shortcuts_are_searchable_and_can_be_reassigned_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    let mut v = viewer(&ctx, Some(store.clone()));
    let page = open(&ctx, &mut v);
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(click(label(&page, "Find action or key").center()));
    draw(vec![Event::Text("tab".into())]);
    let mut page = draw(vec![]);
    let (new, close) = if cfg!(target_os = "macos") {
        ("⌘T", "⌘W")
    } else {
        ("Ctrl+T", "Ctrl+W")
    };
    button_in_row(&page, "Close Tab", close);
    button_in_row(&page, "Previous Tab", "Ctrl+Shift+Tab");
    for (action, old, replacement) in [("New Tab", new, Key::T), ("Next Tab", "Ctrl+Tab", Key::N)] {
        draw(click(button_in_row(&page, action, old)));
        draw(vec![]);
        draw(key(replacement, Modifiers::NONE));
        let capture = draw(vec![]);
        draw(click(label(&capture, "Replace").center()));
        page = draw(vec![]);
        button_in_row(&page, action, replacement.name());
    }
    draw(click(button_in_row(&page, "Previous Tab", "+")));
    draw(vec![]);
    draw(key(Key::Tab, Modifiers::CTRL));
    let capture = draw(vec![]);
    draw(click(label(&capture, "Add").center()));
    let page = draw(vec![]);
    button_in_row(&page, "Previous Tab", "Ctrl+Tab");
    draw(click(label(&page, "Save").center()));
    let ctx = egui::Context::default();
    let mut reopened = viewer(&ctx, Some(store));
    frame(
        &ctx,
        &mut reopened,
        LARGE,
        key(Key::T, super::super::tabs::command()),
    );
    assert_eq!(reopened.tab_count(), 1);
    for _ in 0..2 {
        frame(&ctx, &mut reopened, LARGE, key(Key::T, Modifiers::NONE));
    }
    assert_eq!(reopened.active_tab(), 2);
    frame(&ctx, &mut reopened, LARGE, key(Key::Tab, Modifiers::CTRL));
    assert_eq!(reopened.active_tab(), 1);
}

#[test]
fn typing_a_tab_shortcut_in_the_same_frame_as_find_keeps_the_tab_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nclose_tab = ['W']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = key(Key::Slash, Modifiers::NONE);
    events.extend(key(Key::W, Modifiers::NONE));
    events.push(Event::Text("w".into()));
    frame(&ctx, &mut v, LARGE, events);
    label(&frame(&ctx, &mut v, LARGE, vec![]), "w");
}

#[test]
fn remapped_tab_position_survives_restart_and_leaves_search_and_settings_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let page = open(&ctx, &mut v);
    let mut render = |events| frame(&ctx, &mut v, LARGE, events);
    render(click(label(&page, "Find action or key").center()));
    render(vec![Event::Text("switch to tab 2".into())]);
    let page = render(vec![]);
    let default = if cfg!(target_os = "macos") {
        "⌘2"
    } else {
        "Alt+2"
    };
    render(click(button_in_row(&page, "Switch to Tab 2", default)));
    render(vec![]);
    render(key(Key::B, Modifiers::NONE));
    let capture = render(vec![]);
    render(click(label(&capture, "Replace").center()));
    let page = render(vec![]);
    render(click(label(&page, "Save").center()));

    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    draw(&ctx, &mut v, &[Key::G]);
    v.apply_tab_command(&ctx, crate::tabs::Command::New);
    v.apply_tab_command(&ctx, crate::tabs::Command::Select(0));
    frame(
        &ctx,
        &mut v,
        LARGE,
        key(Key::Num2, crate::test_ui::tab_modifier()),
    );
    assert_eq!(v.active_tab(), 0);
    frame(&ctx, &mut v, LARGE, shortcut());
    draw(&ctx, &mut v, &[Key::B]);
    assert!(v.settings.is_some());
    assert_eq!(v.active_tab(), 0);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[Key::Slash]);
    assert!(ctx.text_edit_focused());
    draw(&ctx, &mut v, &[Key::B]);
    assert_eq!(v.active_tab(), 0);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::B]);
    assert_eq!(v.active_tab(), 1);
}
