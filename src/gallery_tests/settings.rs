use super::*;
use crate::test_ui::TestOutput;
use egui::{Modifiers, Pos2, Rect, Vec2, vec2};
use pureviewer::preferences::Store;

fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            modifiers,
            pressed,
            repeat: false,
            physical_key: None,
        })
        .to_vec()
}

fn shortcut() -> Vec<Event> {
    key(
        Key::Comma,
        if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD
        } else {
            Modifiers::CTRL
        },
    )
}

fn click(pos: Pos2) -> Vec<Event> {
    let mut events = vec![Event::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    events
}

fn label(frame: &TestOutput, label: &str) -> Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == label
                    && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
            {
                Some(t.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing visible label {label}"))
}

fn frame(ctx: &egui::Context, viewer: &mut Viewer, size: Vec2, events: Vec<Event>) -> TestOutput {
    let mut input = egui::RawInput {
        events,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        ..Default::default()
    };
    eframe::App::raw_input_hook(viewer, ctx, &mut input);
    let out = ctx.test_ui(input, |ui| viewer.draw(ui, None));
    assert!(
        !out.viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .any(|command| matches!(
                command,
                ViewportCommand::InnerSize(_) | ViewportCommand::StartDrag | ViewportCommand::Close
            ))
    );
    out
}

#[test]
fn settings_categories_keep_controls_fixed_in_regular_and_narrow_windows() {
    for size in [
        vec2(960., 680.),
        vec2(320., 260.),
        vec2(320., 128.),
        vec2(236., 260.),
        vec2(600., 240.),
    ] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        let mut draw = |events| frame(&ctx, &mut v, size, events);
        draw(key(Key::G, Modifiers::NONE));
        draw(shortcut());
        draw(vec![]);
        let mut frame = draw(vec![]);
        let positions =
            |frame: &TestOutput| ["Settings", "×", "Cancel", "Save"].map(|s| label(frame, s));
        let initial = positions(&frame);
        let compact = size != LARGE;
        if !compact {
            let start = label(&frame, "Load nearby images").left();
            for row in ["Forward", "Backward", "Image memory (MiB)"] {
                assert!((label(&frame, row).left() - start).abs() < 2.);
            }
            assert!(label(&frame, "Appearance").bottom() < initial[2].top());
            assert!(initial[0].bottom() < label(&frame, "Loading").top());
        }
        let mut current = "Loading";
        label(&frame, "Load nearby images");
        for (tab, text) in [
            ("Appearance", "Interface"),
            ("Gallery", "Thumbnails"),
            ("Folders", "Sorting"),
            ("Window", "New windows"),
            ("Loading", "Load nearby images"),
        ] {
            if compact {
                let selector = label(&frame, current);
                assert!(
                    selector.left() > initial[0].right() && selector.right() < initial[1].left()
                );
                draw(click(selector.center()));
                draw(vec![]);
                frame = draw(vec![]);
            }
            draw(click(label(&frame, tab).center()));
            draw(vec![]);
            frame = draw(vec![]);
            assert_eq!(positions(&frame), initial);
            if size.y == 128. {
                label(&frame, "Appearance");
                break;
            }
            label(&frame, text);
            current = tab;
        }
    }
}

const LARGE: Vec2 = vec2(960., 680.);

fn button_in_row(frame: &TestOutput, row: &str, action: &str) -> Pos2 {
    let y = label(frame, row).center().y;
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == action
                    && (t.visual_bounding_rect().center().y - y).abs() < 5. =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {action} for {row}"))
}

#[test]
fn loading_groups_aligned_actions_and_marks_when_memory_takes_effect() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    frame(&ctx, &mut v, LARGE, shortcut());
    frame(&ctx, &mut v, LARGE, vec![]);
    let out = frame(&ctx, &mut v, LARGE, vec![]);
    let memory = label(&out, "Memory");
    let hint = label(&out, "Applies after restart");
    assert!(memory.right() < hint.left() && memory.y_range().intersects(hint.y_range()));
    let [ahead, behind, budget] =
        ["Forward", "Backward", "Image memory (MiB)"].map(|row| button_in_row(&out, row, "+"));
    assert!((behind.y - ahead.y - 42.).abs() < 1.);
    assert_eq!(ahead.x, behind.x);
    assert_eq!(ahead.x, budget.x);
    assert!(behind.y < memory.top() && memory.bottom() < budget.y);
}

#[test]
fn loading_outlines_each_invalid_number_without_flagging_valid_fields() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for (row, value) in [
            ("Forward", "x"),
            ("Backward", "9223372036854775808"),
            ("Image memory (MiB)", "0"),
        ] {
            let field = button_in_row(&out, row, "+") - vec2(56., 0.);
            draw(click(field));
            draw(key(Key::A, Modifiers::COMMAND));
            draw(vec![Event::Text(value.into())]);
            out = draw(vec![]);
            let error = ctx.global_style().visuals.error_fg_color;
            let invalid = |out: &TestOutput| {
                out.shapes.iter().any(|s| {
                    matches!(&s.shape,egui::Shape::Rect(r)
                if r.rect.contains(field) && r.stroke.width>=2. && r.stroke.color==error)
                })
            };
            assert!(invalid(&out), "{row} {value}");
            draw(key(Key::A, Modifiers::COMMAND));
            draw(vec![Event::Text("1".into())]);
            out = draw(vec![]);
            assert!(!invalid(&out));
        }
    }
}

// Allow each focus change and its scroll animation to settle. Verify the
// focused control's own text, since a page can show more than one choice.
pub(super) fn tab_to(
    ctx: &egui::Context,
    draw: &mut impl FnMut(Vec<Event>) -> TestOutput,
    direction: Modifiers,
    name: &str,
) -> TestOutput {
    for _ in 0..20 {
        draw(key(Key::Tab, direction));
        for _ in 0..18 {
            draw(vec![]);
        }
        let out = draw(vec![]);
        let Some(control) = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
        else {
            continue;
        };
        if out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == name && control.rect.contains(t.visual_bounding_rect().center())
                && s.clip_rect.contains_rect(t.visual_bounding_rect()))
        }) {
            return out;
        }
    }
    panic!("never visibly focused {name}");
}

pub(super) fn button_fill(out: &TestOutput, name: &str) -> Color32 {
    let center = label(out, name).center();
    out.shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.contains(center) && r.fill != Color32::TRANSPARENT => {
                Some(r.fill)
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn settings_use_the_empty_window_palette_for_buttons_and_selection() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        v.session = Ok(None);
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        let empty = draw(vec![]);
        let surface = button_fill(&empty, "Open File");
        let hover = Event::PointerMoved(label(&empty, "Open Folder").center());
        let neutral_hover = button_fill(&draw(vec![hover]), "Open Folder");
        assert_ne!(surface, neutral_hover);
        draw(shortcut());
        draw(vec![Event::PointerGone]);
        let out = draw(vec![]);
        let blue = button_fill(&out, "Loading");
        assert_eq!(button_fill(&out, "Cancel"), surface);
        assert_ne!(button_fill(&out, "Save"), blue);
        out.assert_contrast(theme, &["Save", "Cancel", "Load nearby images"]);
        draw(click(button_in_row(&out, "Forward", "+")));
        draw(vec![Event::PointerMoved(label(&out, "Cancel").center())]);
        let out = draw(vec![]);
        assert_eq!(button_fill(&out, "Save"), blue);
        assert_ne!(button_fill(&out, "Cancel"), blue);
        assert_eq!(button_fill(&out, "Cancel"), neutral_hover);
        out.assert_contrast(theme, &["Cancel"]);
        out.assert_contrast(egui::Theme::Dark, &["Save"]);
        let over = draw(vec![Event::PointerMoved(label(&out, "Save").center())]);
        assert_ne!(button_fill(&over, "Save"), blue);
        over.assert_contrast(egui::Theme::Dark, &["Save"]);
        draw(vec![Event::PointerMoved(
            label(&out, "Reset to 0").center(),
        )]);
        draw(vec![]).assert_contrast(theme, &["Reset to 0"]);
        draw(click(label(&out, "Window").center()));
        let window = draw(vec![]);
        let option = "Show rounded window frame";
        draw(vec![Event::PointerMoved(label(&window, option).center())]);
        draw(vec![]).assert_contrast(theme, &[option, "Window frame"]);
        draw(click(label(&window, "Folders").center()));
        let folders = draw(vec![]);
        let clear = "Clear both locations";
        folders.assert_contrast(theme, &[clear]);
        let picker = "Remember picker locations";
        let thumb = |out: &TestOutput| {
            let text = label(out, picker);
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Circle(c)
                        if c.radius == 7.5
                            && c.center.x > text.right()
                            && text.y_range().contains(c.center.y) =>
                    {
                        Some(c.center)
                    }
                    _ => None,
                })
                .expect("switch thumb to the right of the label")
        };
        let off = thumb(&folders);
        let on = draw(click(off));
        assert_eq!(thumb(&on), off + vec2(13., 0.));
        let over = draw(vec![Event::PointerMoved(label(&folders, clear).center())]);
        let red = button_fill(&over, clear);
        assert!(red.r() > red.g() && red.r() > red.b());
        over.assert_contrast(egui::Theme::Dark, &[clear]);
    }
}

#[test]
fn switches_in_different_windows_keep_independent_thumb_positions() {
    let ctx = egui::Context::default();
    let other = egui::ViewportId::from_hash_of("finder");
    let thumb = |viewport_id, mut value| {
        let mut input = egui::RawInput {
            viewport_id,
            ..Default::default()
        };
        input.viewports.entry(other).or_default();
        let mut draw = || {
            ctx.test_pass(input.clone(), |ctx| {
                crate::dialog::modal(ctx, egui::Id::unique("Settings")).show(ctx, |ui| {
                    ui.set_width(260.);
                    crate::dialog::switch(ui, &mut value, "Remember picker locations");
                });
            })
        };
        draw();
        let out = draw();
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Circle(c) => Some(c.center.x),
                _ => None,
            })
            .unwrap()
    };
    let off = thumb(egui::ViewportId::ROOT, false);
    assert_eq!(thumb(other, true), off + 13.);
    assert_eq!(thumb(egui::ViewportId::ROOT, false), off);
}

#[test]
fn compact_switch_wraps_and_reports_keyboard_changes_and_disabled_state() {
    use egui::accesskit::Toggled;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let name = "Show rounded window frame";
    let mut value = false;
    let mut draw = |enabled: bool, events| {
        ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                crate::dialog::apply(ui);
                ui.set_width(130.);
                if !enabled {
                    ui.disable();
                }
                crate::dialog::switch(ui, &mut value, name);
            },
        )
    };
    let check = |out: &TestOutput, state, disabled| {
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .unwrap();
        assert_eq!(node.role(), egui::Role::CheckBox);
        assert_eq!(node.toggled(), Some(state));
        assert_eq!(node.is_disabled(), disabled);
    };
    let initial = draw(true, vec![]);
    let text = label(&initial, name);
    assert!(text.height() > 30.);
    assert!(initial.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.size() == vec2(32., 19.) && r.rect.left() > text.right() && r.rect.right() <= 130.)));
    check(&initial, Toggled::False, false);
    draw(true, key(Key::Tab, Modifiers::NONE));
    let focused = draw(true, vec![]);
    assert!(
        focused
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.stroke.width >= 2. && r.rect.contains_rect(text)))
    );
    check(
        &draw(true, key(Key::Space, Modifiers::NONE)),
        Toggled::True,
        false,
    );
    check(
        &draw(true, key(Key::Enter, Modifiers::NONE)),
        Toggled::False,
        false,
    );
    check(&draw(false, click(text.center())), Toggled::False, true);
    assert!(!value);
}

#[test]
fn hovering_or_focusing_alternatives_keeps_only_the_selected_choice_blue() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        let blue = button_fill(&out, "Loading");
        draw(click(label(&out, "Appearance").center()));
        let mut out = draw(vec![]);
        let check = |out: &TestOutput, name: &str, focused: bool| {
            assert_ne!(button_fill(out, name), blue, "{name} looks selected");
            out.assert_contrast(theme, &[name]);
            let text = label(out, name);
            let min = if focused { 2. } else { 1. };
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Rect(r)
                if r.rect.contains_rect(text) && r.rect.height() < 40. && r.stroke.width >= min
                && r.stroke.color == blue)),
                "{name} missing outline"
            );
        };
        for name in ["Light", "Gallery"] {
            draw(vec![Event::PointerMoved(label(&out, name).center())]);
            out = draw(vec![]);
            check(&out, name, false);
            draw(vec![Event::PointerGone]);
            out = tab_to(&ctx, &mut draw, Modifiers::NONE, name);
            check(&out, name, true);
            for selected in ["Auto", "Appearance"] {
                assert_eq!(button_fill(&out, selected), blue);
            }
        }
        draw(click(label(&out, "Gallery").center()));
        out = draw(vec![]);
        draw(click(label(&out, "256 pt").center()));
        draw(vec![]);
        out = draw(vec![]);
        draw(vec![Event::PointerMoved(label(&out, "128 pt").center())]);
        check(&draw(vec![]), "128 pt", false);
        draw(vec![Event::PointerGone]);
        check(
            &tab_to(&ctx, &mut draw, Modifiers::NONE, "128 pt"),
            "128 pt",
            true,
        );
    }
}

#[test]
fn settings_show_keyboard_focus_on_blue_buttons() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(button_in_row(&out, "Forward", "+")));
        draw(click(label(&out, "Appearance").center()));
        draw(vec![]);
        for name in ["Appearance", "Auto", "Save"] {
            let out = tab_to(&ctx, &mut draw, Modifiers::NONE, name);
            let text = label(&out, name);
            out.assert_contrast(egui::Theme::Dark, &[name]);
            let visible_focus = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect.contains_rect(text) && r.stroke.width >= 2. && r.stroke.color == egui::Color32::WHITE));
            assert!(visible_focus, "missing contrasting focus on {name}");
        }
    }
}

#[test]
fn short_settings_category_list_reveals_the_last_choice_by_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut draw = |events| frame(&ctx, &mut v, vec2(320., 128.), events);
    draw(shortcut());
    draw(vec![]);
    let out = draw(vec![]);
    draw(click(label(&out, "Loading").center()));
    draw(vec![]);
    let out = draw(vec![]);
    let first = label(&out, "Appearance");
    let list = draw(vec![Event::PointerMoved(first.center())]);
    assert!(
        list.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.width() == 6. && r.rect.left() > first.right()
                && r.stroke == ctx.global_style().visuals.window_stroke
                && r.fill == crate::appearance::floating_control_fill(&ctx.global_style().visuals)
            )),
        "expected a floating thumb inside the dropdown"
    );
    tab_to(&ctx, &mut draw, Modifiers::NONE, "Window");
    draw(key(Key::Enter, Modifiers::NONE));
    draw(vec![]);
    label(&draw(vec![]), "New windows");
}

#[test]
fn compact_settings_keep_secondary_actions_neutral_on_hover() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, vec2(236., 260.), events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(key(Key::Tab, Modifiers::NONE)); // Category selector
        let focus = draw(key(Key::Tab, Modifiers::NONE));
        let close = label(&focus, "×").center();
        assert!(focus.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect.contains(close) && r.stroke.width >= 2. && s.clip_rect.contains_rect(r.rect))));
        draw(key(Key::Tab, Modifiers::NONE));
        for name in ["×", "Cancel"] {
            let hover = draw(vec![Event::PointerMoved(label(&out, name).center())]);
            let fill = button_fill(&hover, name);
            assert_ne!(fill, button_fill(&out, name));
            assert!(fill.r().abs_diff(fill.b()) < 10, "{name} {fill:?}");
            hover.assert_contrast(theme, &[name]);
        }
    }
}

#[test]
fn compact_settings_follow_keyboard_focus_through_loading_in_both_directions() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    let original = store.read().unwrap().settings();
    let mut prefs = original;
    prefs.forward = 13;
    prefs.backward = 17;
    store.save_settings(original, prefs).unwrap();
    let mut v = viewer(&ctx, Some(store));
    let mut draw = |events| frame(&ctx, &mut v, vec2(320., 260.), events);
    draw(shortcut());
    draw(vec![]);
    draw(vec![]);
    for field in ["13", "17", "512"] {
        tab_to(&ctx, &mut draw, Modifiers::NONE, field);
    }
    for field in ["17", "13"] {
        tab_to(&ctx, &mut draw, Modifiers::SHIFT, field);
    }
}

pub(super) fn assert_field_focus(ctx: &egui::Context, out: &TestOutput) {
    assert!(ctx.text_edit_focused());
    let field = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
        .unwrap();
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == field.rect && s.clip_rect.contains_rect(r.rect)
        && r.stroke.width >= 2. && r.stroke.color != Color32::WHITE)),
        "missing visible focus outline around the text field"
    );
}

#[test]
fn settings_number_fields_show_focus_when_tabbing_back_in_either_theme() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        let field = button_in_row(&out, "Forward", "+") - vec2(56., 0.);
        draw(click(field));
        let focused = ctx.memory(|m| m.focused()).unwrap();
        draw(key(Key::Tab, Modifiers::NONE));
        draw(vec![]);
        assert_ne!(ctx.memory(|m| m.focused()), Some(focused));
        draw(key(Key::Tab, Modifiers::SHIFT));
        let out = draw(vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(focused));
        assert_field_focus(&ctx, &out);
    }
}

#[test]
fn settings_report_edits_and_explain_disabled_save_across_categories() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    v.show_file_info = false;
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(shortcut());
    draw(vec![]);
    let mut out = draw(vec![]);
    label(&out, "›  Loading");
    assert!(ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(15.), '›')));
    for row in ["Forward", "Forward", "Backward"] {
        draw(click(button_in_row(&out, row, "+")));
        out = draw(vec![]);
    }
    label(&out, "2 edited");
    let field = button_in_row(&out, "Forward", "+").lerp(button_in_row(&out, "Forward", "−"), 0.5);
    draw(click(field));
    draw(vec![Event::Text("x".into())]);
    out = draw(vec![]);
    label(&out, "Enter a nonnegative whole count.");
    draw(click(label(&out, "Gallery").center()));
    out = draw(vec![]);
    label(&out, "Check Loading");
    draw(click(label(&out, "Save").center()));
    out = draw(vec![]);
    draw(click(label(&out, "Loading !").center()));
    out = draw(vec![]);
    draw(click(label(&out, "Reset to 0").center()));
    out = draw(vec![]);
    label(&out, "Off (default)");
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t)
        if t.galley.text()=="Check Loading"))
    );
}

#[test]
fn settings_stages_counts_and_memory_until_save_and_resets_only_counts() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(shortcut());
    draw(vec![]);
    let mut out = draw(vec![]);
    label(&out, "Off (default)");
    for row in ["Forward", "Forward", "Backward", "Image memory (MiB)"] {
        draw(click(button_in_row(&out, row, "+")));
        out = draw(vec![]);
    }
    label(&out, "2 ahead · 1 behind");
    draw(click(egui::pos2(5., 5.)));
    out = draw(vec![]);
    assert!(!path.exists());
    draw(click(label(&out, "Save").center()));
    let prefs = store.read().unwrap();
    assert_eq!(
        (
            prefs.prefetch_forward,
            prefs.prefetch_backward,
            prefs.memory_budget_mib
        ),
        (2, 1, 513)
    );
    draw(vec![]);
    draw(shortcut());
    out = draw(vec![]);
    draw(click(label(&out, "Reset to 0").center()));
    out = draw(vec![]);
    label(&out, "Off (default)");
    draw(click(label(&out, "Save").center()));
    let prefs = store.read().unwrap();
    assert_eq!(
        (
            prefs.prefetch_forward,
            prefs.prefetch_backward,
            prefs.memory_budget_mib
        ),
        (0, 0, 513)
    );
}

#[test]
fn settings_align_category_choices_and_keep_selected_theme_legible() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        assert!(label(&out, "Appearance").top() < label(&out, "Loading").top());
        for (page, pairs) in [
            (
                "Gallery",
                &[("Thumbnail size", "256 pt"), ("Spacing", "Compact (4 pt)")][..],
            ),
            ("Folders", &[("Default folder order", "Original order")][..]),
            (
                "Window",
                &[
                    ("Open images at", "Gallery size"),
                    ("Tab dots", "Gallery and empty tabs"),
                ][..],
            ),
            ("Appearance", &[("Theme", "Auto")][..]),
        ] {
            draw(click(label(&out, page).center()));
            out = draw(vec![]);
            out.assert_contrast(egui::Theme::Dark, &[page]);
            out.assert_contrast(theme, &["Loading", "Cancel"]);
            for &(name, choice) in pairs {
                let left = label(&out, name);
                let right = label(&out, choice);
                assert!(left.y_range().intersects(right.y_range()));
                assert!(right.left() > LARGE.x * 0.6, "{page} {name} {right:?}");
            }
        }
        out.assert_contrast(egui::Theme::Dark, &["Auto"]);
        out.assert_contrast(theme, &["Light", "Dark"]);
    }
}

#[test]
fn settings_gallery_and_folder_edits_save_together_without_resorting() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(key(Key::G, Modifiers::NONE));
    let before = outline(&draw(vec![]));
    draw(shortcut());
    draw(vec![]);
    let mut out = draw(vec![]);
    for title in [
        "Gallery",
        "256 pt",
        "128 pt",
        "Folders",
        "Original order",
        "Newest first",
        "Save",
    ] {
        draw(click(label(&out, title).center()));
        draw(vec![]);
        out = draw(vec![]);
    }
    let saved = store.read().unwrap();
    assert_eq!(saved.directory_sort, Sort::Newest);
    assert_eq!(saved.thumbnail_size, 128);
    assert!(outline(&out).width() < before.width());
    assert_eq!(v.session.unwrap().unwrap().sort(), Sort::Original);
}

#[test]
fn settings_apply_to_focused_and_new_windows_and_cancel_obsolete_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    for new_window in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.requested_size = true;
        let (loader, jobs) = loader::controlled_neighbors();
        v.loader = loader;
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(vec![]);
        let (path, _, tx) = jobs.try_recv().unwrap();
        assert_eq!(path, PathBuf::from("one"));
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], Color32::BLUE),
            memory::Budget::new(1024).reserve(96).unwrap(),
            Default::default(),
        )))
        .unwrap();
        draw(vec![]);
        let original = store.read().unwrap().settings();
        if !new_window {
            let mut draft = original;
            draft.forward = 1;
            draft.thumbnail_size = 128;
            store.save_settings(original, draft).unwrap();
            draw(vec![]);
            assert!(jobs.try_recv().is_err());
            draw(vec![Event::WindowFocused(true)]);
        }
        let (path, cancelled, _tx) = jobs.try_recv().expect("next image loads in the background");
        assert_eq!(path, PathBuf::from("two"));
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(label(&out, "Reset to 0").center()));
        let out = draw(vec![]);
        assert!(!cancelled.load(std::sync::atomic::Ordering::Relaxed));
        draw(click(label(&out, "Save").center()));
        assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
        if !new_window {
            let before = store.read().unwrap().settings();
            let mut edits = before;
            edits.forward = 1;
            store.save_settings(before, edits).unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn tab_hover_returns_when_the_context_menu_consumes_the_right_button_release() {
    for (button, held) in [
        (Some("Cancel"), false),
        (Some("Save"), false),
        (None, false),
        (None, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, Some(store));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(key(Key::G, Modifiers::NONE));
        let pos = egui::pos2(350., 200.);
        draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed: true,
                button: egui::PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            },
        ]);
        // AppKit tracks the menu and can consume the corresponding mouse-up.
        draw(vec![]);
        let menu = draw(vec![]);
        let middle = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Middle,
            modifiers: Modifiers::NONE,
        };
        let mut choose = click(label(&menu, "Settings…").center());
        if held {
            choose.push(middle(true));
        }
        draw(choose);
        draw(vec![]);
        let settings = draw(vec![]);
        if let Some(button) = button {
            if button == "Save" {
                draw(click(button_in_row(&settings, "Forward", "+")));
            }
            let ready = draw(vec![]);
            draw(click(label(&ready, button).center()));
        } else {
            draw(key(Key::Escape, Modifiers::NONE));
        }
        let gallery = if held {
            assert!(ctx.input(|i| i.pointer.button_down(egui::PointerButton::Middle)));
            draw(vec![middle(false)])
        } else {
            draw(vec![Event::PointerMoved(pos)])
        };
        let dot = super::tabs::dots(&gallery)[0].center;
        draw(vec![Event::PointerMoved(dot)]);
        label(&draw(vec![]), "New tab");
    }
}

#[test]
fn settings_returns_focus_to_gallery_search_and_consumes_dismissal_input() {
    for from_menu in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(key(Key::G, Modifiers::NONE));
        draw(key(Key::Slash, Modifiers::NONE));
        draw(vec![Event::Text("t".into())]);
        if from_menu {
            let popup = [true, false].map(|pressed| Event::PointerButton {
                pos: egui::pos2(150., 180.),
                pressed,
                button: egui::PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            });
            draw(popup.to_vec());
            draw(vec![]);
            let menu = draw(vec![]);
            draw(click(label(&menu, "Settings…").center()));
        } else {
            draw(shortcut());
        }
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(button_in_row(&out, "Forward", "+")));
        let mut events = key(Key::Escape, Modifiers::NONE);
        events.extend(key(Key::G, Modifiers::NONE));
        events.push(Event::Text("q".into()));
        events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::COMMAND,
            delta: vec2(0., 180.),
        });
        draw(events);
        draw(vec![]);
        let out = draw(vec![Event::Text("h".into())]);
        assert!(ctx.egui_wants_keyboard_input());
        label(&out, "th");
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
        assert_eq!(store.read().unwrap().prefetch_forward, 0);
        assert_eq!(store.read().unwrap().thumbnail_size, 256);
    }
}

#[test]
fn settings_shortcut_leaves_the_custom_color_editor_in_charge() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    frame(&ctx, &mut v, LARGE, key(Key::G, Modifiers::NONE));
    v.background.open(&ctx);
    frame(&ctx, &mut v, LARGE, vec![]);
    frame(&ctx, &mut v, LARGE, shortcut());
    let out = frame(&ctx, &mut v, LARGE, vec![]);
    label(&out, "Hex");
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Settings"))
    );
}

#[test]
fn settings_escape_dismisses_dropdown_before_discarding_changes() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(key(Key::G, Modifiers::NONE));
    draw(shortcut());
    draw(vec![]);
    let mut out = draw(vec![]);
    draw(click(button_in_row(&out, "Forward", "+")));
    for title in ["Gallery", "256 pt"] {
        draw(click(label(&out, title).center()));
        out = draw(vec![]);
    }
    label(&out, "128 pt");
    draw(key(Key::Escape, Modifiers::NONE));
    out = draw(vec![]);
    label(&out, "Thumbnail size");
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="128 pt"))
    );
    draw(key(Key::Escape, Modifiers::NONE));
    out = draw(vec![]);
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Settings"))
    );
    assert_eq!(store.read().unwrap().prefetch_forward, 0);
}

#[test]
fn settings_keeps_draft_on_save_error_until_cancel_or_close() {
    for cancel in ["Cancel", "×"] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let path = dir.path().join("preferences.toml");
        let store = Store::new(path.clone());
        let mut v = viewer(&ctx, Some(store));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(key(Key::G, Modifiers::NONE));
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        draw(click(button_in_row(&out, "Forward", "+")));
        out = draw(vec![]);
        std::fs::write(&path, "broken = [").unwrap();
        draw(click(label(&out, "Save").center()));
        out = draw(vec![]);
        label(&out, "1 ahead · 0 behind");
        label(&out, "Check preferences.toml");
        draw(click(label(&out, cancel).center()));
        out = draw(vec![]);
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Settings"))
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
    }
}

#[test]
fn settings_stops_a_pan_but_keeps_the_latest_wheel_anchor() {
    check_modal_pan(|ctx, v| {
        frame(ctx, v, LARGE, shortcut());
    });
}

#[test]
fn custom_color_stops_a_pan_but_keeps_the_latest_wheel_anchor() {
    check_modal_pan(|ctx, v| v.background.open(ctx));
}

fn check_modal_pan(open: impl FnOnce(&egui::Context, &mut Viewer)) {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    v.requested_size = true;
    v.loader = loader::immediate(Ok((
        egui::ColorImage::filled([96, 68], Color32::BLUE),
        memory::Budget::new(1 << 20).reserve(100_000).unwrap(),
        Default::default(),
    )));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    let center = |out: TestOutput| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) => Some(mesh.calc_bounds().center()),
                _ => None,
            })
            .unwrap()
    };
    draw(vec![]);
    draw(key(Key::Plus, Modifiers::NONE));
    let mut press = click(egui::pos2(300., 250.));
    press.pop();
    draw(press);
    open(&ctx, &mut v);
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(vec![]);
    let mut release = click(egui::pos2(600., 420.));
    release.remove(1);
    draw(release);
    draw(key(Key::Escape, Modifiers::NONE));
    let after = center(draw(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        source: egui::MouseWheelSource::Unknown,
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        delta: vec2(0., 1.),
    }]));
    assert_eq!(after, egui::pos2(450., 320.));
    assert_eq!(
        center(draw(vec![Event::PointerMoved(egui::pos2(643., 431.))])),
        after
    );
}

#[test]
fn settings_in_icon_sized_windows_preserves_a_draft_until_enlarged_or_escaped() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |size, events| frame(&ctx, &mut v, size, events);
    draw(LARGE, key(Key::G, Modifiers::NONE));
    draw(LARGE, shortcut());
    draw(LARGE, vec![]);
    let out = draw(LARGE, vec![]);
    draw(LARGE, click(button_in_row(&out, "Forward", "+")));
    let small = vec2(128., 100.);
    draw(small, vec![]);
    let out = draw(small, vec![]);
    label(&out, "Enlarge window for Settings");
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Save"))
    );
    draw(LARGE, vec![]);
    let out = draw(LARGE, vec![]);
    label(&out, "1 ahead · 0 behind");
    draw(small, key(Key::Escape, Modifiers::NONE));
    draw(LARGE, vec![]);
    let out = draw(LARGE, vec![]);
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Settings"))
    );
    assert_eq!(store.read().unwrap().prefetch_forward, 0);
}

#[test]
fn pending_thumbnail_choice_survives_focus_until_the_lock_is_released() {
    for wait_for_first in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let store = Store::new(dir.path().join("preferences.toml"));
        let mut v = viewer(&ctx, Some(store.clone()));
        let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
        lock.lock().unwrap();
        frame(&ctx, &mut v, LARGE, key(Key::G, Modifiers::NONE));
        let before = outline(&frame(
            &ctx,
            &mut v,
            LARGE,
            key(Key::Minus, Modifiers::NONE),
        ));
        let focused = outline(&frame(
            &ctx,
            &mut v,
            LARGE,
            vec![Event::WindowFocused(true)],
        ));
        assert_eq!(focused, before);
        if wait_for_first {
            lock.unlock().unwrap();
            let deadline = Instant::now() + std::time::Duration::from_secs(2);
            while store.read().unwrap().thumbnail_size != 192 {
                assert!(Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        frame(&ctx, &mut v, LARGE, key(Key::Minus, Modifiers::NONE));
        drop(lock);
        drop(v);
        assert_eq!(store.read().unwrap().thumbnail_size, 128);
    }
}

#[test]
fn queued_quick_changes_cannot_overwrite_newer_settings_from_another_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    std::fs::write(dir.path().join("a.png"), []).unwrap();
    std::fs::write(dir.path().join("b.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.session = Ok(Some(session::Session::open(dir.path().to_owned()).unwrap()));
    v.gallery.visible = true;
    let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
    lock.lock().unwrap();
    draw(&ctx, &mut v, &[Key::Minus]);
    gallery_sort(&ctx, &mut v, Sort::Name);
    // Finish a different window's transaction while both quick writers wait.
    std::fs::write(
        &path,
        "thumbnail_size = 128\ndirectory_sort = 'newest'\nprefetch_forward = 2\n",
    )
    .unwrap();
    drop(lock);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let out = frame(&ctx, &mut v, LARGE, vec![]);
        let notice = "Preferences changed elsewhere. Using saved defaults.";
        let notified = out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == notice));
        if notified && outline(&out).width() < 150. {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no conflict notice and updated thumbnail size"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop(v);
    let prefs = store.read().unwrap();
    assert_eq!(prefs.thumbnail_size, 128);
    assert_eq!(prefs.directory_sort, Sort::Newest);
    assert_eq!(prefs.prefetch_forward, 2);
}

#[test]
fn same_window_save_preserves_pending_size_and_keeps_a_conflicting_draft() {
    for change_size in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let store = Store::new(dir.path().join("preferences.toml"));
        let mut v = viewer(&ctx, Some(store.clone()));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
        lock.lock().unwrap();
        draw(key(Key::G, Modifiers::NONE));
        let queued = outline(&draw(key(Key::Minus, Modifiers::NONE)));
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        draw(click(button_in_row(&out, "Forward", "+")));
        if change_size {
            for item in ["Gallery", "256 pt", "128 pt"] {
                draw(click(label(&out, item).center()));
                draw(vec![]);
                out = draw(vec![]);
            }
        }
        let save = label(&out, "Save").center();
        drop(lock);
        draw(click(save));
        out = draw(vec![]);
        if change_size {
            label(&out, "128 pt");
            assert!(out.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    let text = t.galley.text();
                    text.contains("Retry Save") || text.contains("changed elsewhere")
                }
                _ => false,
            }));
            draw(key(Key::Escape, Modifiers::NONE));
        } else {
            // The writer can own the file lock during the first click.
            let deadline = Instant::now() + std::time::Duration::from_secs(2);
            while store.read().unwrap().prefetch_forward != 1 {
                assert!(Instant::now() < deadline);
                draw(click(save));
            }
        }
        assert_eq!(outline(&draw(vec![])), queued);
        drop(v);
        let prefs = store.read().unwrap();
        assert_eq!(prefs.thumbnail_size, 192);
        assert_eq!(prefs.prefetch_forward, usize::from(!change_size));
    }
}

#[test]
fn settings_conflict_is_readable_above_the_actions_in_small_windows() {
    for size in [vec2(320., 260.), vec2(236., 260.), vec2(236., 128.)] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let store = Store::new(dir.path().join("preferences.toml"));
        let mut v = viewer(&ctx, Some(store.clone()));
        let mut draw = |size, events| frame(&ctx, &mut v, size, events);
        draw(LARGE, key(Key::G, Modifiers::NONE));
        draw(LARGE, shortcut());
        draw(LARGE, vec![]);
        let out = draw(LARGE, vec![]);
        draw(LARGE, click(button_in_row(&out, "Forward", "+")));
        let original = store.read().unwrap().settings();
        let mut other = original;
        other.forward = 2;
        store.save_settings(original, other).unwrap();
        draw(size, vec![]);
        draw(size, vec![]);
        let out = draw(size, vec![]);
        let save = label(&out, "Save");
        let cancel = label(&out, "Cancel");
        let heading = label(&out, "Load nearby images").center();
        draw(
            size,
            vec![
                Event::PointerMoved(heading),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    source: egui::MouseWheelSource::Trackpad,
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    delta: vec2(0., -80.),
                },
            ],
        );
        let scrolled = draw(size, vec![]);
        assert!(!scrolled.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == "Load nearby images" && s.clip_rect.contains_rect(t.visual_bounding_rect()))));
        draw(size, click(save.center()));
        let out = draw(size, vec![]);
        let error = label(
            &out,
            "Settings changed elsewhere. Reopen Settings to review.",
        );
        assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(error));
        assert!(error.bottom() < save.top());
        assert_eq!(label(&out, "Save"), save);
        assert_eq!(label(&out, "Cancel"), cancel);
        draw(LARGE, vec![]);
        let out = draw(LARGE, vec![]);
        label(&out, "1 ahead · 0 behind");
        assert_eq!(store.read().unwrap().prefetch_forward, 2);
    }
}

#[test]
fn gallery_spacing_changes_on_save_and_focus_without_moving_the_highlight() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let other_ctx = egui::Context::default();
    let mut other = viewer(&other_ctx, Some(store.clone()));
    let compact = outline(&frame(
        &other_ctx,
        &mut other,
        LARGE,
        key(Key::G, Modifiers::NONE),
    ));
    let mut v = viewer(&ctx, Some(store.clone()));
    let size = vec2(480., 260.);
    let mut draw = |events| frame(&ctx, &mut v, size, events);
    draw(key(Key::G, Modifiers::NONE));
    let before = outline(&draw(key(Key::End, Modifiers::NONE)));
    for (choice, action) in [
        ("Comfortable (8 pt)", "Cancel"),
        ("Spacious (16 pt)", "Save"),
    ] {
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Loading", "Gallery", "Compact (4 pt)", choice] {
            let pos = label(&out, item).center();
            out = draw(vec![Event::PointerMoved(pos)]);
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, choice);
        assert_eq!(store.read().unwrap().thumbnail_spacing, 4);
        draw(click(label(&out, action).center()));
        assert_eq!(
            store.read().unwrap().thumbnail_spacing,
            if action == "Save" { 16 } else { 4 }
        );
        let after = outline(&draw(vec![]));
        if action == "Cancel" {
            assert_eq!(after, before);
        } else {
            assert_eq!(
                after,
                Rect::from_min_size(egui::pos2(248., 28.), vec2(232., 232.))
            );
        }
    }
    let spacious = Rect::from_min_size(Pos2::ZERO, vec2(228., 228.));
    assert_eq!(v.session.unwrap().unwrap().index(), 3);
    assert_eq!(
        outline(&frame(&other_ctx, &mut other, LARGE, vec![])),
        compact
    );
    assert_eq!(
        outline(&frame(
            &other_ctx,
            &mut other,
            LARGE,
            vec![Event::WindowFocused(true)]
        )),
        spacious
    );
    let ctx = egui::Context::default();
    let mut reopened = viewer(&ctx, Some(store));
    assert_eq!(
        outline(&frame(
            &ctx,
            &mut reopened,
            LARGE,
            key(Key::G, Modifiers::NONE)
        )),
        spacious
    );
}

#[cfg(target_os = "macos")]
#[test]
fn image_shadow_is_independent_and_only_changes_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    for action in ["Cancel", "Save"] {
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(label(&out, "Window").center()));
        let out = draw(vec![]);
        let out = draw(click(label(&out, "Show shadow in image view").center()));
        assert!(store.read().unwrap().image_shadow);
        draw(click(label(&out, action).center()));
        let saved = store.read().unwrap();
        assert_eq!(saved.image_shadow, action == "Cancel");
        assert!(saved.gallery_frame);
        assert_eq!(v.window_shadow(&ctx, false), action == "Cancel");
        let reopened = viewer(&ctx, Some(store.clone()));
        assert_eq!(reopened.window_shadow(&ctx, false), action == "Cancel");
    }
}

#[test]
fn window_settings_are_staged_until_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    for action in ["Cancel", "Save"] {
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in [
            "Window",
            "Gallery size",
            "Fit window to image",
            "Show rounded window frame",
            "Gallery and empty tabs",
            "Always",
        ] {
            let pos = label(&out, item).center();
            out = draw(vec![Event::PointerMoved(pos)]);
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        assert_eq!(
            store.read().unwrap().tab_dots,
            pureviewer::preferences::TabDots::GalleryAndEmpty
        );
        assert!(!store.read().unwrap().fit_window_to_image);
        assert!(store.read().unwrap().gallery_frame);
        draw(click(label(&out, action).center()));
        assert_eq!(
            store.read().unwrap().tab_dots == pureviewer::preferences::TabDots::Always,
            action == "Save"
        );
        assert_eq!(store.read().unwrap().fit_window_to_image, action == "Save");
        assert_eq!(store.read().unwrap().gallery_frame, action == "Cancel");
        let ctx = egui::Context::default();
        let mut reopened = viewer(&ctx, Some(store.clone()));
        reopened.session = Ok(None);
        let empty = frame(&ctx, &mut reopened, LARGE, vec![]);
        assert_eq!(empty.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Circle(c)
            if c.radius + c.stroke.width == 15. && c.center == ctx.content_rect().right_top() + egui::vec2(-25.,25.))), action == "Cancel");
        draw(vec![]);
    }
}

#[test]
fn portal_appearance_follows_initial_and_changed_color_scheme() {
    use egui::Theme::{Dark, Light};
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    for (scheme, expected) in [(2, Light), (1, Dark), (2, Light), (0, Dark), (99, Dark)] {
        v.desktop.report(&ctx, scheme);
        let frame = frame(&ctx, &mut v, LARGE, vec![]);
        frame.assert_contrast(expected, &["Drop images or folders", "Open File"]);
    }
}

#[test]
fn detached_about_follows_the_viewers_portal_theme() {
    use egui::Theme::{Dark, Light};

    // The immediate renderer is thread-local. Wayland supplies no theme for
    // this viewport, and eframe only runs the input hook for the viewer.
    std::thread::spawn(|| {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        let (send, dialogs) = std::sync::mpsc::channel();
        egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            let mut input = egui::RawInput {
                viewport_id: viewport.ids.this,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, LARGE)),
                ..Default::default()
            };
            input.viewports.entry(viewport.ids.this).or_default();
            send.send(ctx.test_ui(input, viewport.viewport_ui_cb))
                .unwrap();
        });

        v.menu.open_about(&ctx);
        for (scheme, expected) in [(2, Light), (1, Dark), (2, Light), (0, Dark)] {
            v.desktop.report(&ctx, scheme);
            frame(&ctx, &mut v, LARGE, vec![]);
            let about = dialogs.try_iter().last().expect("About rendered");
            about.assert_contrast(expected, &["PureViewer"]);
            assert_eq!(ctx.theme(), expected);
        }
    })
    .join()
    .unwrap();
}

#[test]
fn portal_appearance_only_wakes_auto_for_a_visible_change() {
    use egui::Theme::{Dark, Light};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path.clone())));
    v.session = Ok(None);
    let (wake, requests) = std::sync::mpsc::channel();
    ctx.set_repaint_observer(move |_| wake.send(()).unwrap());
    for (preference, scheme, repaint, expected) in [
        ("auto", 1, false, Dark),
        ("auto", 2, true, Light),
        ("auto", 2, false, Light),
        ("light", 1, false, Light),
        ("dark", 2, false, Dark),
        ("auto", 2, false, Light),
        ("auto", 0, true, Dark),
    ] {
        std::fs::write(&path, format!("appearance = '{preference}'")).unwrap();
        frame(&ctx, &mut v, LARGE, vec![Event::WindowFocused(true)]);
        requests.try_iter().for_each(drop);
        v.desktop.report(&ctx, scheme);
        assert_eq!(
            requests.try_recv().is_ok(),
            repaint,
            "{preference} {scheme}"
        );
        frame(&ctx, &mut v, LARGE, vec![]).assert_contrast(expected, &["Open File"]);
    }
}

fn right_click() -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::PointerButton {
            pos: egui::pos2(150., 90.),
            pressed,
            button: egui::PointerButton::Secondary,
            modifiers: Modifiers::NONE,
        })
        .to_vec()
}

fn open_options(ctx: &egui::Context, v: &mut Viewer) -> TestOutput {
    let mut draw = |events| frame(ctx, v, LARGE, events);
    draw(right_click());
    draw(vec![]);
    let menu = draw(vec![]);
    draw(click(label(&menu, "Options").center()));
    draw(vec![]);
    draw(vec![])
}

fn assert_appearance_checked(options: &TestOutput, expected: &str) {
    for name in ["Auto", "Dark", "Light"] {
        let row = label(options, name);
        let checked = options.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Path(path)
            if path.points.iter().all(|p| row.y_range().contains(p.y)
                && (row.left() - 20. ..row.left()).contains(&p.x)))
        });
        assert_eq!(checked, name == expected, "{name} when {expected} saved");
    }
}

#[test]
fn appearance_options_apply_and_save_in_empty_gallery_and_image_views() {
    use pureviewer::preferences::Appearance;
    for view in ["empty", "gallery", "image"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(&path, "show_file_info = true\nbackground = 'white'").unwrap();
        let store = Store::new(path);
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        // Avoid competing for the settings lock with recent image recording.
        v.recent = recent::Recent::new(&ctx, egui::ViewportId::ROOT, memory::Budget::new(0), None);
        if view == "empty" {
            v.session = Ok(None);
        } else {
            v.session = Ok(Some(session::Session::single_file(
                "tests/images/red.png".into(),
            )));
            refresh::wait_for_image(&ctx, &mut v);
            if view == "gallery" {
                frame(&ctx, &mut v, LARGE, key(Key::G, Modifiers::NONE));
                assert!(v.gallery.visible);
            }
        }
        let options = open_options(&ctx, &mut v);
        let rows = [
            "Live Updates",
            "Appearance",
            "Auto",
            "Dark",
            "Light",
            "Remember Recent Images",
            "Clear Recent Images",
        ]
        .map(|name| label(&options, name));
        assert!(rows.windows(2).all(|pair| pair[0].bottom() < pair[1].top()));
        assert_appearance_checked(&options, "Auto");
        options.assert_contrast(egui::Theme::Dark, &["Appearance", "Auto", "Dark", "Light"]);
        frame(
            &ctx,
            &mut v,
            LARGE,
            click(label(&options, "Appearance").center()),
        );
        assert!(v.menu.is_open());
        let changed = frame(
            &ctx,
            &mut v,
            LARGE,
            click(label(&options, "Light").center()),
        );
        assert_eq!(ctx.theme(), egui::Theme::Light);
        if view == "empty" {
            changed.assert_contrast(egui::Theme::Light, &["Drop images or folders"]);
        }
        assert_eq!(store.read().unwrap().appearance, Appearance::Light);

        let mut draw = |events| frame(&ctx, &mut v, vec2(580., 162.), events);
        draw(right_click());
        draw(vec![]);
        // Wrap up from Open to Options, then from the first option past Recent Images.
        for _ in 0..4 {
            draw(key(Key::ArrowUp, Modifiers::NONE));
        }
        draw(key(Key::ArrowRight, Modifiers::NONE));
        for _ in 0..4 {
            draw(key(Key::ArrowUp, Modifiers::NONE));
        }
        for _ in 0..30 {
            draw(vec![]);
        }
        label(&draw(vec![]), "Dark");
        draw(key(Key::Enter, Modifiers::NONE));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        let saved = store.read().unwrap();
        assert_eq!(saved.appearance, Appearance::Dark);
        assert!(saved.show_file_info);
        assert_eq!(saved.background, Background::White);
        assert_appearance_checked(&open_options(&ctx, &mut v), "Dark");
    }
}

#[test]
fn appearance_options_respect_concurrent_edits_and_preserve_comments() {
    use pureviewer::preferences::Appearance;
    for concurrent in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(&path, "appearance = 'auto' # desktop preference\n").unwrap();
        let store = Store::new(path.clone());
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.session = Ok(None);
        let options = open_options(&ctx, &mut v);
        assert_appearance_checked(&options, "Auto");
        if concurrent {
            let original = store.read().unwrap().settings();
            let mut edits = original;
            edits.appearance = Appearance::Dark;
            store.save_settings(original, edits).unwrap();
        }
        frame(
            &ctx,
            &mut v,
            LARGE,
            click(label(&options, "Light").center()),
        );
        if concurrent {
            assert_eq!(store.read().unwrap().appearance, Appearance::Dark);
            assert_eq!(ctx.theme(), egui::Theme::Dark);
            label(
                &frame(&ctx, &mut v, LARGE, vec![]),
                "Preferences changed elsewhere. Using saved defaults.",
            );
            assert_appearance_checked(&open_options(&ctx, &mut v), "Dark");
        } else {
            assert_eq!(store.read().unwrap().appearance, Appearance::Light);
        }
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("# desktop preference")
        );
    }
}

#[test]
fn appearance_options_report_failed_saves_without_switching_the_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "appearance = 'dark'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path.clone())));
    v.session = Ok(None);
    let options = open_options(&ctx, &mut v);
    std::fs::write(&path, "invalid = [").unwrap();
    frame(
        &ctx,
        &mut v,
        LARGE,
        click(label(&options, "Light").center()),
    );
    label(
        &frame(&ctx, &mut v, LARGE, vec![]),
        "Cannot save appearance.",
    );
    assert_eq!(ctx.theme(), egui::Theme::Dark);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "invalid = [");
}

#[test]
fn appearance_changes_on_save_and_follows_system_only_in_auto() {
    use egui::Theme::{Dark, Light};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let ctx = egui::Context::default();
    ctx.options_mut(|opt| opt.fallback_theme = Light);
    let mut v = viewer(&ctx, Some(store.clone()));
    let other = egui::Context::default();
    let mut sibling = viewer(&other, Some(store.clone()));
    sibling.session = Ok(None);
    let mut draw = |system_theme, events| {
        let input = egui::RawInput {
            system_theme,
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, LARGE)),
            ..Default::default()
        };
        ctx.test_ui(input, |ui| v.draw(ui, None))
    };
    for (system, expected) in [(None, Dark), (Some(Light), Light), (Some(Dark), Dark)] {
        draw(system, vec![]);
        assert_eq!(ctx.theme(), expected);
    }
    for dismiss in ["Cancel", "Escape", "Save"] {
        draw(None, shortcut());
        draw(None, vec![]);
        let mut out = draw(None, vec![]);
        for title in ["Appearance", "Light"] {
            draw(None, click(label(&out, title).center()));
            out = draw(None, vec![]);
        }
        assert_eq!(ctx.theme(), Dark);
        assert!(!path.exists());
        let events = if dismiss == "Escape" {
            key(Key::Escape, Modifiers::NONE)
        } else {
            click(label(&out, dismiss).center())
        };
        draw(None, events);
        draw(Some(Dark), vec![]);
        if dismiss != "Save" {
            assert_eq!(ctx.theme(), Dark);
            assert!(!path.exists());
        }
    }
    assert_eq!(ctx.theme(), Light);
    assert_eq!(other.theme(), Dark);
    let focused = frame(
        &other,
        &mut sibling,
        LARGE,
        vec![Event::WindowFocused(true)],
    );
    assert_eq!(other.theme(), Light);
    focused.assert_contrast(Light, &["Drop images or folders", "Open File"]);
    let restart = egui::Context::default();
    let mut reopened = viewer(&restart, Some(store.clone()));
    frame(&restart, &mut reopened, LARGE, vec![]);
    assert_eq!(restart.theme(), Light);

    let options = open_options(&other, &mut sibling);
    assert_appearance_checked(&options, "Light");
    options.assert_contrast(Light, &["Appearance", "Auto", "Dark", "Light"]);
    frame(
        &other,
        &mut sibling,
        LARGE,
        click(label(&options, "Auto").center()),
    );
    assert_eq!(other.theme(), Dark);
    draw(Some(Light), vec![Event::WindowFocused(true)]);
    assert_eq!(ctx.theme(), Light);
    assert_appearance_checked(&open_options(&ctx, &mut v), "Auto");

    let restart = egui::Context::default();
    let mut reopened = viewer(&restart, Some(store));
    reopened.session = Ok(None);
    restart.global_style_mut(|s| s.animation_time = 0.);
    let mut dialog = |events| frame(&restart, &mut reopened, LARGE, events);
    dialog(shortcut());
    dialog(vec![]);
    let settings = dialog(vec![]);
    assert_eq!(restart.theme(), Dark);
    dialog(click(label(&settings, "Appearance").center()));
    let settings = dialog(vec![]);
    let auto = label(&settings, "Auto");
    assert!(
        settings
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.contains_rect(auto) && r.fill == egui::Color32::from_rgb(18, 101, 206)))
    );
}

#[test]
fn live_updates_pause_only_the_current_gallery_and_resume_with_catch_up() {
    use super::tabs::{current, wait_until};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let add = |name| std::fs::copy("tests/images/red.png", root.join(name)).unwrap();
    add("first.png");
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    let open = |v: &mut Viewer| {
        v.replace_collection(&ctx, OpenPaths::new(root.into(), vec![], Depth::Shallow));
        wait_until(&ctx, v, |v| v.opening.started_at().is_none());
    };
    let toggle = |v: &mut Viewer| {
        let options = open_options(&ctx, v);
        let mut draw = |events| frame(&ctx, v, LARGE, events);
        draw(click(label(&options, "Live Updates").center()));
        draw(vec![]);
        draw(vec![])
    };
    open(&mut v);
    label(&toggle(&mut v), "Live updates paused");
    let hidden = frame(&ctx, &mut v, LARGE, key(Key::I, Modifiers::NONE));
    assert!(!hidden.shapes.iter().any(
        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Live updates paused")
    ));
    tabs::shortcut(&ctx, &mut v, tabs::command(), Key::T);
    open(&mut v);
    add("second.png");
    wait_until(&ctx, &mut v, |v| current(v).len() == 2);
    tabs::shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).len(), 1);
    assert!(!v.opening.settling());
    toggle(&mut v);
    wait_until(&ctx, &mut v, |v| {
        !v.opening.refreshing() && current(v).len() == 2
    });
    assert!(v.opening.folder_status().is_none());
    add("third.png");
    wait_until(&ctx, &mut v, |v| current(v).len() == 3);
}

#[test]
fn appearance_keeps_menu_settings_and_about_legible() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        let mut v = viewer(&ctx, Some(Store::new(path)));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        v.gallery.visible = true;
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        let popup = [true, false].map(|pressed| Event::PointerButton {
            pos: egui::pos2(150., 180.),
            pressed,
            button: egui::PointerButton::Secondary,
            modifiers: Modifiers::NONE,
        });
        draw(popup.to_vec());
        draw(vec![]);
        let menu = draw(vec![]);
        menu.assert_contrast(theme, &["Open", "Sort by", "Settings…"]);
        draw(click(label(&menu, "Sort by").center()));
        draw(vec![]);
        let submenu = draw(vec![]);
        submenu.assert_contrast(theme, &["Original order", "Name", "Newest first"]);
        draw(key(Key::ArrowLeft, Modifiers::NONE));
        draw(click(label(&menu, "Settings…").center()));
        draw(vec![]);
        let settings = draw(vec![]);
        settings.assert_contrast(
            theme,
            &["Settings", "Off (default)", "Cancel", "Reset to 0", "Save"],
        );
        settings.assert_contrast(egui::Theme::Dark, &["Loading"]);
        draw(key(Key::Escape, Modifiers::NONE));
        v.menu.open_about(&ctx);
        frame(&ctx, &mut v, LARGE, vec![]);
        let about = frame(&ctx, &mut v, LARGE, vec![]);
        about.assert_contrast(theme, &["PureViewer", "GitHub", "Developed by", "Close"]);
    }
}

#[test]
fn appearance_keeps_progress_errors_and_prompts_legible() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        v.gallery.visible = true;
        v.show_file_info = true;
        let dir = tempfile::tempdir().unwrap();
        let mut roots: session::Roots = std::sync::Arc::new([(0, dir.path().to_owned())].into());
        std::sync::Arc::get_mut(&mut roots).unwrap().options.depth = Depth::Limited(1);
        v.opening.silent_folders(roots, None);
        frame(&ctx, &mut v, LARGE, vec![]);
        let gallery = frame(&ctx, &mut v, LARGE, vec![]);
        gallery.assert_contrast(theme, &["1 of 4", "Snapshot", "Refresh"]);

        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        let empty = frame(&ctx, &mut v, LARGE, vec![]);
        empty.assert_contrast(theme, &["Drop images or folders", "Open File"]);
        v.session = Err(loading::LoadError::new("bad.png".as_ref(), "Invalid image"));
        let _guard = clipboard::COPY_TEST.lock().unwrap();
        v.copy.copy_path(&ctx, "bad.png".into());
        let error = frame(&ctx, &mut v, LARGE, vec![]);
        error.assert_contrast(theme, &["Invalid image", "bad.png", "Path copied"]);
    }
}

#[test]
fn appearance_changes_file_info_without_tinting_the_image_or_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "show_file_info = true\nbackground = 'white'").unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(path);
    let mut v = viewer(&ctx, Some(store.clone()));
    // Recent image recording and polling share the lock used by save_settings.
    v.recent = recent::Recent::new(&ctx, egui::ViewportId::ROOT, memory::Budget::new(0), None);
    v.background.for_window(Background::Custom([38, 89, 190]));
    let image = dir.path().join("busy.png");
    image::RgbaImage::from_fn(64, 32, |x, y| match (x + y) % 3 {
        0 => image::Rgba([255; 4]),
        1 => image::Rgba([0, 0, 0, 255]),
        _ => image::Rgba([0; 4]),
    })
    .save(&image)
    .unwrap();
    v.session = Ok(Some(session::Session::single_file(image.clone())));
    refresh::wait_for_image(&ctx, &mut v);
    let mut texture = None;
    use pureviewer::preferences::Appearance;
    for (mode, theme) in [
        (Appearance::Light, egui::Theme::Light),
        (Appearance::Dark, egui::Theme::Dark),
    ] {
        let saved = store.read().unwrap().settings();
        store
            .save_settings(
                saved,
                pureviewer::preferences::Settings {
                    appearance: mode,
                    ..saved
                },
            )
            .unwrap();
        frame(&ctx, &mut v, LARGE, vec![Event::WindowFocused(true)]);
        for _ in 0..15 {
            frame(&ctx, &mut v, LARGE, vec![]);
        }
        let out = frame(&ctx, &mut v, LARGE, vec![]);
        out.assert_contrast(theme, &[image.to_str().unwrap()]);
        let mesh = preview::displayed_mesh(&out).unwrap();
        assert_eq!(mesh.texture_id, *texture.get_or_insert(mesh.texture_id));
        assert!(mesh.vertices.iter().all(|v| v.color == Color32::WHITE));
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.rect == ctx.content_rect() && r.fill == Color32::from_rgb(38, 89, 190)
        )));
        assert_eq!(store.read().unwrap().background, Background::White);
    }
}

#[test]
fn previous_tabs_setting_is_staged_and_recovery_only_uses_an_empty_tab_once() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    store.set_history(false).unwrap();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    draw(shortcut());
    draw(vec![]);
    let out = draw(vec![]);
    draw(click(label(&out, "Window").center()));
    let out = draw(vec![]);
    draw(click(label(&out, "Restore previous tabs").center()));
    assert!(!store.read().unwrap().restore_previous_tabs);
    draw(click(label(&out, "Save").center()));
    assert!(store.read().unwrap().restore_previous_tabs);
    draw(vec![]);
    let new_tab = || key(Key::T, Modifiers::COMMAND);
    for path in ["tests/images/red.png", "tests/images/corners-rotate.png"] {
        frame(&ctx, &mut v, LARGE, new_tab());
        v.replace_collection(&ctx, OpenPaths::new(path.into(), vec![], Depth::Shallow));
        let start = Instant::now();
        while v.opening.started_at().is_some() {
            frame(&ctx, &mut v, LARGE, vec![]);
            assert!(start.elapsed().as_secs() < 5);
        }
    }
    assert!(v.save_recovery());

    let images = std::env::current_dir().unwrap().join("tests/images");
    for history in [false, true] {
        if history {
            let generation = store.set_history_generation(true).unwrap();
            store
                .record_recent(generation, &images.join("red.png"))
                .unwrap();
        }
        let ctx = egui::Context::default();
        let mut explicit = viewer(&ctx, Some(store.clone()));
        let mut draw = |events| frame(&ctx, &mut explicit, LARGE, events);
        draw(new_tab());

        // The first recent thumbnail moves Restore up. Measure it in the intended layout.
        let has_text = |out: &TestOutput, text: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
        };
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        let out = loop {
            let out = draw(vec![]);
            if !history || has_text(&out, "Recent images") {
                break out;
            }
            assert!(Instant::now() < deadline, "missing Recent images");
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        assert_eq!(has_text(&out, "Recent images"), history);
        draw(click(label(&out, "Restore previous tabs").center()));
        draw(vec![]);

        let previous = || key(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT);
        tabs::wait_until(&ctx, &mut explicit, |v| v.opening.started_at().is_none());
        assert_eq!(
            tabs::current(&explicit).current(),
            images.join("corners-rotate.png")
        );
        frame(&ctx, &mut explicit, LARGE, previous());
        tabs::wait_until(&ctx, &mut explicit, |v| v.opening.started_at().is_none());
        assert_eq!(tabs::current(&explicit).current(), images.join("red.png"));
        frame(&ctx, &mut explicit, LARGE, previous());
        assert_eq!(
            tabs::current(&explicit).current(),
            std::path::Path::new("one")
        );

        let mut draw = |events| frame(&ctx, &mut explicit, LARGE, events);
        draw(new_tab());
        let out = draw(vec![]);
        label(&out, "Drop images or folders");
        assert!(!has_text(&out, "Restore previous tabs"));
        draw(key(Key::Tab, Modifiers::CTRL));
        assert_eq!(
            tabs::current(&explicit).current(),
            std::path::Path::new("one")
        );
    }
}

#[test]
fn picker_locations_clear_only_on_save_and_old_dialogs_cannot_refill_them() {
    use pureviewer::preferences::PickerKind::{File, Folder};
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let store = Store::new(dir.path().join("preferences.toml"));
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    let mut edit = |action, button| {
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(label(&out, "Folders").center()));
        let out = draw(vec![]);
        draw(click(label(&out, action).center()));
        draw(click(label(&out, button).center()));
        draw(vec![]);
    };
    edit("Remember picker locations", "Save");
    let generation = store.picker_location(File).unwrap().unwrap().0;
    for kind in [File, Folder] {
        store
            .record_picker_location(kind, generation, dir.path(), &mut None)
            .unwrap();
    }
    edit("Clear both locations", "Cancel");
    for kind in [File, Folder] {
        assert_eq!(
            store.picker_location(kind).unwrap(),
            Some((generation, Some(dir.path().into())))
        );
    }
    edit("Clear both locations", "Save");
    for kind in [File, Folder] {
        store
            .record_picker_location(kind, generation, dir.path(), &mut None)
            .unwrap();
        assert_eq!(store.picker_location(kind).unwrap().unwrap().1, None);
    }
}

#[test]
fn customized_image_keys_apply_at_startup_and_on_window_focus() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nnext_image = ['N', 'Enter']").unwrap();
    let mut v = viewer(&ctx, Some(Store::new(path.clone())));
    let index = |v: &Viewer| v.session.as_ref().unwrap().as_ref().unwrap().index();
    draw(&ctx, &mut v, &[Key::N]);
    assert_eq!(index(&v), 1);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert_eq!(index(&v), 1);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert_eq!(index(&v), 2);
    std::fs::write(&path, "[shortcuts]\nprevious_image = ['Shift+P']").unwrap();
    let mut events = vec![Event::WindowFocused(true)];
    events.extend(key(Key::P, Modifiers::SHIFT));
    frame(&ctx, &mut v, LARGE, events);
    assert_eq!(index(&v), 1);
}

#[test]
fn customized_settings_shortcut_appears_in_context_menu_and_replaces_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nsettings = ['Shift+S']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    frame(&ctx, &mut v, LARGE, key(Key::G, Modifiers::NONE));
    frame(&ctx, &mut v, LARGE, right_click());
    frame(&ctx, &mut v, LARGE, vec![]);
    let menu = frame(&ctx, &mut v, LARGE, vec![]);
    label(&menu, "Shift+S");
    frame(&ctx, &mut v, LARGE, key(Key::Escape, Modifiers::NONE));
    frame(&ctx, &mut v, LARGE, shortcut());
    assert!(v.settings.is_none());
    frame(&ctx, &mut v, LARGE, key(Key::S, Modifiers::SHIFT));
    assert!(v.settings.is_some());
}

#[test]
fn conflicting_or_reserved_shortcuts_fall_back_without_losing_other_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    for key in [
        "Left", "G", "F", "Q", "Mod+X", "F6", "Mod+W", "Shift+T", "Escape", "Tab", "Space", "Home",
        "Mod+K", "Mod+T",
    ] {
        std::fs::write(
            &path,
            format!("show_file_info = false\n[shortcuts]\nnext_image = ['{key}']"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(path.clone())));
        draw(&ctx, &mut v, &[Key::ArrowRight]);
        assert!(!v.show_file_info);
        assert_eq!(gallery_session(&v).index(), 1, "{key}");
    }
}

mod shortcuts;

#[test]
fn customized_empty_window_keeps_folder_button_navigation_and_quick_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nopen_folder = ['B']\nnext_image = ['N']",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    v.session = Ok(None);
    let mut requests = Vec::new();
    let mut send = |events| {
        ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                v.route_shortcuts(ui.ctx(), None);
                let active = v.menu.is_open();
                v.picker
                    .show(ui, &mut v.menu, active, false, |(action, _)| {
                        requests.push(action);
                        std::future::ready(None)
                    });
            },
        )
    };
    send(vec![]);
    send(key(Key::O, Modifiers::COMMAND | Modifiers::SHIFT));
    send(key(Key::B, Modifiers::NONE));
    send(vec![]);
    for key_code in [Key::Tab, Key::Tab, Key::Tab, Key::Enter] {
        send(key(key_code, Modifiers::NONE));
    }
    assert_eq!(
        requests,
        [crate::empty::Action::Folder(Depth::Shallow.into())]
    );
    assert!(v.menu.is_open());
}

#[test]
fn gif_thumbnail_limit_is_visible_only_for_visible_mode_and_survives_mode_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    for (mode, choice, action) in [
        ("Still", "Visible", "Cancel"),
        ("Still", "Visible", "Save"),
        ("Visible", "Hover", "Save"),
        ("Hover", "Visible", "Cancel"),
    ] {
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Gallery", mode, choice] {
            let pos = label(&out, item).center();
            draw(vec![Event::PointerMoved(pos)]);
            draw(click(pos));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "Animated thumbnails");
        label(&out, "Applies to GIF, animated WebP and APNG files.");
        label(&out, choice);
        if choice == "Visible" {
            label(&out, "Preview limit");
            if mode == "Still" {
                for item in ["4", "All"] {
                    if item == "All" {
                        for value in ["2", "8", "16"] {
                            label(&out, value);
                        }
                    }
                    let pos = label(&out, item).center();
                    draw(vec![Event::PointerMoved(pos)]);
                    draw(click(pos));
                    draw(vec![]);
                    out = draw(vec![]);
                }
            }
            label(&out, "All");
        } else {
            assert!(!out.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Preview limit")
            ));
        }
        draw(click(label(&out, action).center()));
        draw(vec![]);
    }
}

#[test]
fn narrow_gallery_settings_can_reach_the_gif_preview_limit_by_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.toml");
    std::fs::write(&path, "gif_thumbnails='visible'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(path)));
    let mut draw = |events| frame(&ctx, &mut v, vec2(320., 260.), events);
    draw(shortcut());
    draw(vec![]);
    let mut out = draw(vec![]);
    for item in ["Loading", "Gallery"] {
        draw(click(label(&out, item).center()));
        draw(vec![]);
        out = draw(vec![]);
    }
    let save = label(&out, "Save");
    let out = tab_to(&ctx, &mut draw, Modifiers::NONE, "4");
    assert!(label(&out, "4").bottom() < save.top());
    assert_eq!(label(&out, "Save"), save);
}

#[test]
#[cfg(any(target_os = "macos", feature = "video"))]
fn experimental_video_playback_is_staged_until_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    for (action, expected) in [("Cancel", false), ("Save", true), ("Save", false)] {
        let before = store.read().unwrap().video_playback;
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Experimental", "Video playback"] {
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "Applies after restart");
        label(&out, "1 edited");
        assert_eq!(store.read().unwrap().video_playback, before);
        draw(click(label(&out, action).center()));
        draw(vec![]);
        assert_eq!(store.read().unwrap().video_playback, expected);
    }
}

#[test]
#[cfg(any(target_os = "macos", feature = "video"))]
fn video_resolution_edits_require_playback_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    let limit = "Limit video resolution to 1,280 px";
    for action in ["Cancel", "Save"] {
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Experimental", limit, "Video playback", limit] {
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "2 edited");
        assert!(store.read().unwrap().limit_video_resolution);
        draw(click(label(&out, action).center()));
        draw(vec![]);
        assert_eq!(
            store.read().unwrap().limit_video_resolution,
            action == "Cancel"
        );
    }
}

#[test]
#[cfg(any(target_os = "macos", feature = "video"))]
fn compact_settings_keep_video_playback_and_restart_notice_visible() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, vec2(236., 260.), events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        let save = label(&out, "Save");
        draw(click(label(&out, "Loading").center()));
        draw(vec![]);
        tab_to(&ctx, &mut draw, Modifiers::NONE, "Experimental");
        draw(key(Key::Enter, Modifiers::NONE));
        draw(vec![]);
        let out = draw(vec![]);
        assert!(label(&out, "Experimental").right() < label(&out, "×").left());
        assert!(label(&out, "Applies after restart").bottom() < save.top());
        assert!(label(&out, "Video playback").bottom() < save.top());
        #[cfg(target_os = "macos")]
        {
            let switch = "Skip automatic folder rescans";
            let warning = "Network folders can request a full rescan on every save. Files macOS reports by name still update. If it reports only the folder, you may miss changes until Refresh (F5).";
            let out = tab_to(&ctx, &mut draw, Modifiers::NONE, switch);
            assert!(label(&out, switch).bottom() < label(&out, warning).top());
            assert!(label(&out, warning).bottom() < save.top());
            assert_eq!(label(&out, "Save"), save);
            out.assert_contrast(theme, &[switch, warning]);
        }
        assert_eq!(label(&out, "Save"), save);
    }
}

#[test]
#[cfg(any(target_os = "macos", feature = "video"))]
fn experimental_video_has_one_bordered_notice_below_the_switch() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(label(&out, "Experimental").center()));
        draw(vec![]);
        let out = draw(vec![]);
        let playback = label(&out, "Video playback");
        let title = label(&out, "Applies after restart");
        assert!(playback.bottom() < title.top());
        let message =
            "Video playback and thumbnails can use extra CPU and exceed the image memory budget.";
        let body = label(&out, message);
        assert!(label(&out, "Requires mpv to be installed.").top() > body.bottom());
        assert!(title.bottom() < body.top());
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == "Local video" || t.galley.text().contains("brew")))
        );
        label(&out, "Choose libmpv…");
        label(&out, "Automatic lookup");
        label(
            &out,
            "Only choose a trusted library. It runs code inside PureViewer.",
        );
        let notices = out.shapes.iter().filter(|s| {
            let egui::Shape::Rect(r) = &s.shape else {
                return false;
            };
            r.rect.top() > playback.bottom()
                && r.rect.contains_rect(title.union(body))
                && r.fill.r() > r.fill.b()
                && r.fill.g() > r.fill.b()
                && r.stroke.width > 0.
        });
        assert_eq!(notices.count(), 1);
        out.assert_contrast(theme, &["Video playback", "Applies after restart", message]);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn experimental_folder_rescans_are_skipped_only_after_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let other_ctx = egui::Context::default();
    let mut other = viewer(&other_ctx, Some(store.clone()));
    assert!(!store.read().unwrap().skip_folder_rescans);
    for (action, expected) in [("Cancel", false), ("Save", true), ("Save", false)] {
        let before = store.read().unwrap().skip_folder_rescans;
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Experimental", "Skip automatic folder rescans"] {
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "1 edited");
        assert_eq!(store.read().unwrap().skip_folder_rescans, before);
        draw(click(label(&out, action).center()));
        draw(vec![]);
        assert_eq!(store.read().unwrap().skip_folder_rescans, expected);
        assert_eq!(v.opening.folder_hint_requests_rescan(), !expected);
        assert_eq!(v.opening.new_tab().folder_hint_requests_rescan(), !expected);
        assert_eq!(other.opening.folder_hint_requests_rescan(), !before);
        frame(
            &other_ctx,
            &mut other,
            LARGE,
            vec![Event::WindowFocused(true)],
        );
        assert_eq!(other.opening.folder_hint_requests_rescan(), !expected);
        let fresh = viewer(&egui::Context::default(), Some(store.clone()));
        assert_eq!(fresh.opening.folder_hint_requests_rescan(), !expected);
    }
}

#[test]
#[cfg(any(target_os = "macos", feature = "video"))]
fn experimental_library_picker_stages_a_single_choice_until_save() {
    use crate::settings::{Dialog, Pending};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let library = "/trusted build/libmpv.so.2";
    for (before, picks, action, after) in [
        (None, vec![Some(library), None], "Cancel", None),
        (None, vec![Some(library)], "Save", Some(library)),
        (Some(library), vec![None], "Cancel", Some(library)),
        (
            Some(library),
            vec![Some("relative")],
            "Cancel",
            Some(library),
        ),
        (Some(library), vec![], "Save", None),
    ] {
        let ctx = egui::Context::default();
        let mut dialog = Dialog::open(&ctx, Some(&store));
        let invalid = picks.contains(&Some("relative"));
        let reset = picks.is_empty();
        let count = picks.len();
        let mut picks = picks.into_iter();
        let mut draw = |events| {
            ctx.test_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, LARGE)),
                    ..Default::default()
                },
                |_| {
                    dialog.show(
                        &ctx,
                        Some(&store),
                        Pending {
                            thumbnail: false,
                            sort: false,
                        },
                        || {
                            let mut result = picks.next().unwrap().map(PathBuf::from);
                            let ctx = ctx.clone();
                            let opened = ctx.cumulative_frame_nr();
                            std::future::poll_fn(move |cx| {
                                if ctx.cumulative_frame_nr() == opened {
                                    cx.waker().wake_by_ref();
                                    std::task::Poll::Pending
                                } else {
                                    std::task::Poll::Ready(result.take())
                                }
                            })
                        },
                    );
                },
            )
        };
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in std::iter::once("Experimental")
            .chain(std::iter::repeat_n("Choose libmpv…", count))
            .chain(reset.then_some("Use automatic lookup"))
        {
            draw(click(label(&out, item).center()));
            if item == "Choose libmpv…" {
                // A Save click as the native sheet returns must not commit the draft.
                draw(click(label(&out, "Save").center()));
            } else {
                draw(vec![]);
            }
            out = draw(vec![]);
        }
        if invalid {
            label(&out, "Choose a library with an absolute UTF-8 path.");
        }
        label(&out, if reset { "Automatic lookup" } else { library });
        assert_eq!(store.read().unwrap().libmpv_path.as_deref(), before);
        draw(click(label(&out, action).center()));
        assert_eq!(store.read().unwrap().libmpv_path.as_deref(), after);
        assert!(!store.read().unwrap().video_playback);
    }
}

#[test]
fn compact_settings_thumb_expands_and_drags_without_moving_the_footer() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(Store::new(dir.path().join("preferences.toml"))));
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut draw = |events| frame(&ctx, &mut v, vec2(320., 260.), events);
    draw(shortcut());
    draw(vec![]);
    let start = draw(vec![]);
    let footer = label(&start, "Save");
    let heading = label(&start, "Load nearby images").center();
    let handle = |out: &TestOutput, width| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.width() == width
                        && r.rect.height() >= 12.
                        && r.fill
                            == crate::appearance::floating_control_fill(
                                &ctx.global_style().visuals,
                            )
                        && r.stroke.width == 1. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("visible settings thumb")
    };
    let thin = handle(&draw(vec![Event::PointerMoved(heading)]), 6.);
    let grab = thin.center();
    let expanded = handle(&draw(vec![Event::PointerMoved(grab)]), 10.);
    assert_eq!(thin.center(), expanded.center());
    let press = |pressed, pos| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    draw(vec![press(true, grab)]);
    let end = grab + vec2(-40., 60.);
    let dragged = draw(vec![Event::PointerMoved(end)]);
    assert!(handle(&dragged, 10.).top() > thin.top());
    let released = draw(vec![press(false, end)]);
    assert_eq!(label(&released, "Save"), footer);
}

#[test]
fn restored_tab_loading_is_on_by_default_and_changes_only_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    for action in ["Cancel", "Save"] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let out = draw(vec![]);
        draw(click(label(&out, "Loading").center()));
        let out = draw(vec![]);
        draw(click(
            label(&out, "Load restored tabs on selection").center(),
        ));
        assert!(store.read().unwrap().load_restored_tabs_on_selection);
        draw(click(label(&out, action).center()));
        let prefs = store.read().unwrap();
        assert_eq!(prefs.load_restored_tabs_on_selection, action == "Cancel");
        assert!(!prefs.restore_previous_tabs);
    }
}

#[test]
fn gif_thumbnail_file_limits_are_on_by_default_and_change_only_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "gif_thumbnails='visible'\ngif_preview_limit='all'").unwrap();
    let store = Store::new(path);
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
    assert!(store.read().unwrap().limit_large_gifs);
    for (action, expected) in [("Cancel", true), ("Save", false), ("Save", true)] {
        let before = store.read().unwrap().limit_large_gifs;
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Gallery", "Limit large animations"] {
            draw(click(label(&out, item).center()));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "All");
        label(&out, "1 edited");
        assert_eq!(store.read().unwrap().limit_large_gifs, before);
        draw(click(label(&out, action).center()));
        draw(vec![]);
        assert_eq!(store.read().unwrap().limit_large_gifs, expected);
    }
}

#[test]
fn gif_thumbnail_workers_are_independent_of_preview_count_and_saved_only_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "gif_thumbnails='visible'\ngif_preview_limit='all'").unwrap();
    let ctx = egui::Context::default();
    for (before, after, action) in [
        ("4 workers", "1 worker", "Cancel"),
        ("4 workers", "1 worker", "Save"),
        ("1 worker", "2 workers", "Save"),
    ] {
        let mut v = viewer(&ctx, Some(Store::new(path.clone())));
        let mut draw = |events| frame(&ctx, &mut v, LARGE, events);
        draw(shortcut());
        draw(vec![]);
        let mut out = draw(vec![]);
        for item in ["Gallery", before, after] {
            let pos = label(&out, item).center();
            draw(vec![Event::PointerMoved(pos)]);
            draw(click(pos));
            draw(vec![]);
            out = draw(vec![]);
        }
        label(&out, "All");
        label(&out, after);
        label(
            &out,
            "Each worker prepares one preview at a time. More workers can increase CPU, memory and network use. Playing many previews uses CPU and memory even with one worker.",
        );
        label(&out, "1 edited");
        draw(click(label(&out, action).center()));
        draw(vec![]);
    }
}
