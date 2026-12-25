use super::*;
use egui::Modifiers;

fn shortcut(
    ctx: &egui::Context,
    v: &mut Viewer,
    modifiers: Modifiers,
    key: Key,
) -> crate::test_ui::TestOutput {
    let events = [true, false].map(|pressed| Event::Key {
        key,
        modifiers,
        pressed,
        physical_key: None,
        repeat: false,
    });
    ctx.test_ui(
        egui::RawInput {
            events: events.into(),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    )
}

fn command() -> Modifiers {
    Modifiers::COMMAND
        | if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD
        } else {
            Modifiers::CTRL
        }
}

#[test]
fn new_tab_offers_open_and_cycling_restores_the_scrolled_duplicate() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 256.));
    let empty = shortcut(&ctx, &mut v, command(), Key::T);
    for text in ["Open File", "Open Folder"] {
        assert!(
            empty
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text)),
            "missing {text}"
        );
    }

    let restored = shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(outline(&restored), outline(&initial));
    assert_eq!(v.session.unwrap().unwrap().index(), 3);
}

fn closed(output: &crate::test_ui::TestOutput) -> bool {
    output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&ViewportCommand::Close)
}

#[test]
fn reverse_cycle_and_close_leave_the_window_until_the_last_tab() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert!(!v.gallery.visible);
    shortcut(&ctx, &mut v, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert!(v.gallery.visible);
    assert!(!closed(&shortcut(&ctx, &mut v, command(), Key::W)));
    assert!(!v.gallery.visible);
    assert!(!closed(&shortcut(&ctx, &mut v, command(), Key::W)));
    assert!(closed(&shortcut(&ctx, &mut v, command(), Key::W)));
}

fn type_text(ctx: &egui::Context, v: &mut Viewer, text: &str) {
    ctx.test_ui(
        egui::RawInput {
            events: vec![Event::Text(text.into())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

#[test]
fn editor_owns_tab_commands_and_the_filter_stays_with_its_gallery() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "one");
    assert!(ctx.text_edit_focused());
    shortcut(&ctx, &mut v, command(), Key::T);
    assert!(v.gallery.visible);
    // egui gives Ctrl+W to the field to delete the previous word.
    assert!(!closed(&shortcut(
        &ctx,
        &mut v,
        Modifiers::CTRL | Modifiers::COMMAND,
        Key::W
    )));
    assert_eq!(current(&v).matches().len(), 4);
    type_text(&ctx, &mut v, "one");
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    shortcut(&ctx, &mut v, command(), Key::T);
    assert!(!v.gallery.visible);
    let restored = shortcut(&ctx, &mut v, Modifiers::CTRL | Modifiers::COMMAND, Key::Tab);
    assert!(
        restored
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "one"))
    );
    assert_eq!(v.session.unwrap().unwrap().matches().len(), 2);
}

use std::time::Duration;

fn wait_until(ctx: &egui::Context, v: &mut Viewer, ready: impl Fn(&Viewer) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(v) {
        draw(ctx, v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn switching_releases_pixels_and_restores_the_rotated_zoomed_and_panned_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(768, 640).save(&path).unwrap();
    let ctx = egui::Context::default();
    let budget = memory::Budget::new(32 << 20);
    let mut v = ViewerConfig {
        budget: budget.clone(),
        prefetch: [0; 2],
        alpha: false,
        store: None,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    v.session = Ok(Some(session::Session::single_file(path)));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    draw(&ctx, &mut v, &[Key::R, Key::Num1, Key::Plus]);
    let center = egui::pos2(286., 148.);
    ctx.test_ui(
        egui::RawInput {
            events: vec![
                Event::PointerButton {
                    pos: egui::pos2(256., 128.),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerMoved(center),
            ],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(budget.reserve(budget.limit()).is_none());
    shortcut(&ctx, &mut v, command(), Key::T);
    draw(&ctx, &mut v, &[]);
    assert!(budget.reserve(budget.limit()).is_some());

    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Mesh(mesh)
        if mesh.calc_bounds() == egui::Rect::from_center_size(center, egui::vec2(800.,960.))))
    );
    assert!(
        !frame.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, ViewportCommand::InnerSize(_)))
    );
}

#[test]
fn inactive_pipe_drains_beyond_the_channel_capacity_and_keeps_its_order() {
    use std::{
        io::{BufReader, Write},
        os::unix::net::UnixStream,
    };
    let (reader, mut writer) = UnixStream::pair().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.stdin = Some(path_stream::PathStream::start(&ctx, 0, move || {
        BufReader::new(reader)
    }));
    shortcut(&ctx, &mut v, command(), Key::T);
    let send = std::thread::spawn(move || {
        writer
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let data = "continued.png\0".repeat(16384) + "last.png\0";
        writer.write_all(data.as_bytes())
    });
    wait_until(&ctx, &mut v, |_| send.is_finished());
    send.join().unwrap().unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(matches!(v.session, Ok(None)));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| v.stdin.is_none());
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.len(), 16385);
    assert_eq!(session.image(16384), std::path::Path::new("last.png"));
}

fn current(v: &Viewer) -> &session::Session {
    v.session.as_ref().unwrap().as_ref().unwrap()
}

#[test]
fn returning_to_a_snapshot_shows_retained_results_then_reconciles_at_the_original_depth() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("sub/deep")).unwrap();
    std::fs::write(root.join("first.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.set_watch_budget(1);
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(root.to_owned(), vec![], Depth::Limited(2)));
    draw(&ctx, &mut v, &[]);
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    let saved = current(&v).current_occurrence();
    shortcut(&ctx, &mut v, command(), Key::T);
    assert!(!v.opening.can_refresh());
    std::fs::write(root.join("sub/late.png"), []).unwrap();
    std::fs::write(root.join("sub/deep/outside.png"), []).unwrap();

    let frame = shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert!(outline(&frame).is_positive());
    assert_eq!(current(&v).len(), 1);
    assert!(!v.opening.refreshing());
    wait_until(&ctx, &mut v, |v| {
        current(v).len() > 1 && !v.opening.refreshing()
    });
    assert_eq!(current(&v).current_occurrence(), saved);
    assert_eq!(current(&v).len(), 2);
    assert_eq!(current(&v).image(1), root.join("sub/late.png"));
    assert!(
        v.opening.folder_status().is_some(),
        "watch budget must stay shared"
    );
    std::fs::remove_file(root.join("sub/late.png")).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait_until(&ctx, &mut v, |v| !v.opening.refreshing());
    assert_eq!(current(&v).len(), 1);
}

fn drop_path(ctx: &egui::Context, v: &mut Viewer, path: &std::path::Path) {
    ctx.test_ui(
        egui::RawInput {
            dropped_files: vec![session::dropped(path.into())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

#[test]
fn two_stalled_folder_walks_bound_new_drops_and_cannot_replace_the_active_tab() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    std::fs::write(folder.join("from-folder.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut releases = vec![];
    for _ in 0..2 {
        releases.push(v.opening.pause_after_folder());
        drop_path(&ctx, &mut v, folder);
        wait_until(&ctx, &mut v, |v| v.gallery.visible);
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    let file = folder.join("fixed.png");
    drop_path(&ctx, &mut v, &file);
    let until = Instant::now() + Duration::from_millis(100);
    while Instant::now() < until {
        draw(&ctx, &mut v, &[]);
        assert!(
            matches!(v.session, Ok(None)),
            "a third walk acquired a worker"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    releases.pop().unwrap().send(()).unwrap();
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    assert_eq!(current(&v).current(), file);
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    shortcut(&ctx, &mut v, command(), Key::W);
    releases.pop().unwrap().send(()).unwrap();
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    assert_eq!(current(&v).current(), folder.join("from-folder.png"));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).current(), file);
}

#[test]
fn inactive_live_orders_leave_room_to_sort_another_folder() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for n in 0..3 {
        if n > 0 {
            shortcut(&ctx, &mut v, command(), Key::T);
        }
        let folder = dir.path().join(n.to_string());
        std::fs::create_dir(&folder).unwrap();
        for name in ["10.png", "2.png"] {
            std::fs::write(folder.join(name), []).unwrap();
        }
        v.replace_collection(
            &ctx,
            OpenPaths::new(folder.clone(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
        );
        wait_until(&ctx, &mut v, |v| {
            v.opening.started_at().is_none() && !current(v).extending()
        });
        assert_eq!(current(&v).image(0), folder.join("2.png"));
    }

    std::fs::write(dir.path().join("0/1.png"), []).unwrap();
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).image(0), dir.path().join("0/2.png"));
    wait_until(&ctx, &mut v, |v| current(v).len() == 3);
    assert_eq!(current(&v).image(0), dir.path().join("0/1.png"));
}

#[test]
fn editing_a_second_search_preserves_the_first_cursor_and_undo_history() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("two.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "ne");
    draw(&ctx, &mut v, &[Key::Home]);
    // Let egui record the stable edit as an undo point.
    ctx.test_ui(
        egui::RawInput {
            time: Some(2.),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    shortcut(&ctx, &mut v, command(), Key::T);
    drop_path(&ctx, &mut v, dir.path());
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "two");
    draw(&ctx, &mut v, &[Key::ArrowDown]);

    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "o");
    assert_eq!(
        current(&v).matches().len(),
        2,
        "the cursor must still be before ne"
    );
    let undo = shortcut(&ctx, &mut v, command(), Key::Z);
    assert!(
        undo.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "ne"))
    );
}
