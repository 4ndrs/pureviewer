use super::*;
use crate::test_ui::tab_modifier;
use egui::Modifiers;

pub(super) fn shortcut(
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

pub(super) fn command() -> Modifiers {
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

pub(super) fn wait_until(
    ctx: &egui::Context,
    v: &mut Viewer,
    mut ready: impl FnMut(&Viewer) -> bool,
) {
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
        io::{self, BufReader, Read, Write},
        os::unix::net::UnixStream,
        sync::mpsc,
    };
    // A successful write can finish in the socket buffer before the reader
    // drains the bounded path channel. Observe EOF at the receiving end.
    struct Reader(UnixStream, mpsc::Sender<()>);
    impl Read for Reader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let count = self.0.read(buf)?;
            if count == 0 && !buf.is_empty() {
                self.1.send(()).unwrap();
            }
            Ok(count)
        }
    }

    let (reader, mut writer) = UnixStream::pair().unwrap();
    let (finished, eof) = mpsc::channel();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.stdin = Some(path_stream::PathStream::start(&ctx, 0, move || {
        BufReader::new(Reader(reader, finished))
    }));
    shortcut(&ctx, &mut v, command(), Key::T);
    let send = std::thread::spawn(move || {
        writer
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let data = "continued.png\0".repeat(16384) + "last.png\0";
        writer.write_all(data.as_bytes())
    });
    wait_until(&ctx, &mut v, |_| eof.try_recv().is_ok());
    send.join().unwrap().unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(matches!(v.session, Ok(None)));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| v.stdin.is_none());
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.len(), 16385);
    assert_eq!(session.image(16384), std::path::Path::new("last.png"));
}

#[test]
fn inactive_date_sort_finishes_later_pipe_batches_before_returning_to_the_tab() {
    use std::{
        io::{BufReader, Write},
        os::unix::net::UnixStream,
        sync::mpsc,
        time::UNIX_EPOCH,
    };
    let (reader, mut writer) = UnixStream::pair().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.stdin = Some(
        path_stream::PathStream::start(&ctx, 0, move || BufReader::new(reader))
            .sorted(Sort::Newest),
    );
    let (entered, calls) = mpsc::channel();
    v.sort_workers = session::SortWorkers::new(move |path| {
        entered.send(path.to_owned()).unwrap();
        Some(UNIX_EPOCH)
    });
    writer.write_all(b"one.png\0two.png\0").unwrap();
    wait_until(
        &ctx,
        &mut v,
        |v| matches!(&v.session, Ok(Some(s)) if s.len() == 2),
    );
    shortcut(&ctx, &mut v, command(), Key::T);
    writer.write_all(b"one.png\0last.png\0").unwrap();
    drop(writer);
    let mut paths = Vec::new();
    wait_until(&ctx, &mut v, |_| {
        paths.extend(calls.try_iter());
        paths.len() >= 4
    });
    assert!(matches!(v.session, Ok(None)));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| current(v).len() == 4);
    paths.extend(calls.try_iter());
    assert_eq!(
        paths,
        ["one.png", "two.png", "one.png", "last.png"].map(PathBuf::from)
    );
    assert_ne!(current(&v).occurrence(0), current(&v).occurrence(2));
}

#[test]
fn returning_to_a_stalled_manual_sort_keeps_the_count_and_selected_cell() {
    use std::{
        sync::{Mutex, mpsc},
        time::UNIX_EPOCH,
    };
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    let mut first = session::Session::first_arrival("one.png".into(), Sort::Original);
    first.arrive("two.png".into());
    first.arrive("three.png".into());
    v.session = Ok(Some(first));
    v.gallery.visible = true;
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    let first = v.session.as_mut().unwrap().as_mut().unwrap();
    let selected = first.current_occurrence();
    first.request_sort(Sort::Newest);
    let (release, stalled) = mpsc::channel();
    let stalled = Mutex::new(stalled);
    let (entered, calls) = mpsc::channel();
    v.sort_workers = session::SortWorkers::new(move |path| {
        entered.send(path.to_owned()).unwrap();
        if path.ends_with("three.png") {
            stalled
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(8))
                .ok()?;
        }
        Some(UNIX_EPOCH)
    });
    let size = egui::vec2(512., 256.);
    let original = draw_at(&ctx, &mut v, &[], size);
    for name in ["one.png", "two.png", "three.png"] {
        assert_eq!(
            calls.recv_timeout(Duration::from_secs(2)).unwrap(),
            PathBuf::from(name)
        );
    }
    shortcut(&ctx, &mut v, command(), Key::T);
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/corners-rotate.png".into(),
    )));
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 2);
    // The overlay delay uses wall time, independent of egui’s sample clock.
    std::thread::sleep(Duration::from_millis(160));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    let resumed = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(ctx.input(|i| i.time) + 1.),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(resumed.shapes.iter().any(
        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Reading dates… 2 / 3")
    ));
    assert_eq!(outline(&original), outline(&resumed));
    release.send(()).unwrap();
    wait_until(&ctx, &mut v, |v| current(v).pending_since().is_none());
    assert_eq!(current(&v).current_occurrence(), selected);
    assert!(calls.try_recv().is_err());
}

pub(super) fn current(v: &Viewer) -> &session::Session {
    v.session.as_ref().unwrap().as_ref().unwrap()
}

#[test]
fn returning_to_a_quiet_watched_folder_skips_reconciliation() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for n in 0..8 {
        if n != 0 {
            shortcut(&ctx, &mut v, command(), Key::T);
        }
        let folder = dir.path().join(n.to_string());
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("photo.png"), []).unwrap();
        v.replace_collection(&ctx, OpenPaths::new(folder, vec![], Depth::Shallow));
        wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
        assert!(v.opening.folder_status().is_none());
    }
    for n in 0..8 {
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        assert_eq!(
            current(&v).current(),
            dir.path().join(format!("{}/photo.png", n % 8))
        );
        for _ in 0..12 {
            draw(&ctx, &mut v, &[]);
            assert!(!v.opening.refreshing());
        }
    }
    draw(&ctx, &mut v, &[Key::F5]);
    assert!(v.opening.refreshing());
}

#[test]
#[ignore = "measure process threads in isolation with --ignored --nocapture"]
fn many_tabs_share_watch_workers() {
    fn threads() -> usize {
        #[cfg(target_os = "linux")]
        return std::fs::read_dir("/proc/self/task").unwrap().count();
        #[cfg(target_os = "macos")]
        {
            let ps = std::process::Command::new("ps")
                .args(["-M", "-p", &std::process::id().to_string()])
                .output()
                .unwrap();
            assert!(ps.status.success());
            String::from_utf8(ps.stdout).unwrap().lines().count() - 1
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut warm = 0;
    for n in 0..40 {
        if n != 0 {
            shortcut(&ctx, &mut v, command(), Key::T);
        }
        let folder = dir.path().join(n.to_string());
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("photo.png"), []).unwrap();
        let depth = if n % 2 == 0 {
            Depth::Shallow
        } else {
            Depth::Limited(2)
        };
        v.replace_collection(&ctx, OpenPaths::new(folder, vec![], depth));
        wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
        assert!(v.opening.folder_status().is_none());
        if n == 3 || n == 39 {
            std::thread::sleep(Duration::from_millis(250));
            let count = threads();
            eprintln!("{} watched tabs, {count} process threads", n + 1);
            if n == 3 {
                warm = count;
            } else {
                assert!(count <= warm + 4);
            }
        }
    }
}

#[test]
fn shared_folders_deliver_changes_while_away_and_survive_closing_one_tab() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = root.join("old.png");
    let new = root.join("new.png");
    let image = image::RgbImage::new(1, 1);
    image.save(&old).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for depth in [Depth::Shallow, Depth::Limited(2)] {
        v.replace_collection(&ctx, OpenPaths::new(root.into(), vec![], depth));
        wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
        assert!(v.opening.folder_status().is_none());
        shortcut(&ctx, &mut v, command(), Key::T);
    }

    image.save(&new).unwrap();
    std::fs::remove_file(old).unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(matches!(v.session, Ok(None)));
    for _ in 0..2 {
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        wait_until(&ctx, &mut v, |v| {
            assert!(!v.opening.refreshing());
            matches!(&v.session, Ok(Some(s)) if s.len() == 1 && s.current() == new)
        });
    }

    shortcut(&ctx, &mut v, command(), Key::W);
    assert!(matches!(v.session, Ok(None)));
    image.save(root.join("later.png")).unwrap();
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| {
        assert!(!v.opening.refreshing());
        current(v).len() == 2
    });
}

#[test]
fn snapshot_return_rechecks_silent_edits_during_a_manual_date_sort() {
    use std::{
        sync::{Arc, Mutex, mpsc},
        time::UNIX_EPOCH,
    };
    for finish_while_hidden in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = |i| dir.path().join(format!("{i}.png"));
        let touch = |i, seconds| {
            std::fs::File::open(path(i))
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        };
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let mut first = session::Session::first_arrival(path(0), Sort::Original);
        for i in 0..32 {
            std::fs::copy("tests/images/red.png", path(i)).unwrap();
            touch(i, i + 1);
            if i > 0 {
                first.arrive(path(i));
            }
        }
        v.opening
            .silent_folders(Arc::new([(0, dir.path().to_owned())].into()), None);
        v.opening
            .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
        let (release, stalled) = mpsc::channel();
        let stalled = Mutex::new(Some(stalled));
        let (entered, waiting) = mpsc::channel();
        let (read, calls) = mpsc::channel();
        let (last, finished) = mpsc::channel();
        v.sort_workers = session::SortWorkers::new(move |path| {
            let date = path.metadata().unwrap().modified().unwrap();
            read.send(path.to_owned()).unwrap();
            if path.ends_with("31.png") {
                last.send(()).unwrap();
            }
            if path.ends_with("24.png")
                && let Some(gate) = stalled.lock().unwrap().take()
            {
                entered.send(()).unwrap();
                gate.recv_timeout(Duration::from_secs(8)).unwrap();
            }
            Some(date)
        });
        first.request_sort(Sort::Newest);
        v.gallery.visible = true;
        v.session = Ok(Some(first));
        draw(&ctx, &mut v, &[]);
        waiting.recv_timeout(Duration::from_secs(3)).unwrap();
        shortcut(&ctx, &mut v, command(), Key::T);
        if finish_while_hidden {
            release.send(()).unwrap();
            finished.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        // These offscreen dates span a published prefix, the next batch
        // and a call that may still be in flight when the scan starts.
        touch(12, 100);
        touch(20, 200);
        touch(24, 300);
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        wait_until(&ctx, &mut v, |v| v.opening.refreshing());
        wait_until(&ctx, &mut v, |v| !v.opening.refreshing());
        if !finish_while_hidden {
            release.send(()).unwrap();
        }
        wait_until(&ctx, &mut v, |v| current(v).image(0) == path(24));
        assert_eq!(current(&v).image(1), path(20));
        assert_eq!(current(&v).image(2), path(12));
        assert_eq!(calls.try_iter().count(), 35);
    }
}

#[test]
fn returning_to_partial_coverage_rechecks_only_the_snapshot_until_f5() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live");
    let snapshot = dir.path().join("snapshot");
    std::fs::create_dir(&live).unwrap();
    std::fs::create_dir(&snapshot).unwrap();
    std::fs::write(live.join("first.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(
        &ctx,
        OpenPaths::new(live.clone(), vec![snapshot.clone()], Depth::Shallow),
    );
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    let roots = std::sync::Arc::new([(0, live.clone()), (1, snapshot.clone())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(1, opening::Coverage::Snapshot("Notifications unavailable"));
    shortcut(&ctx, &mut v, command(), Key::T);
    // Simulate a network save that produced no notification in a healthy root.
    std::fs::write(live.join("silent.png"), []).unwrap();
    std::fs::write(snapshot.join("missed.png"), []).unwrap();
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| {
        current(v).len() > 1 && !v.opening.refreshing()
    });
    assert_eq!(current(&v).len(), 2);
    assert_eq!(current(&v).image(1), snapshot.join("missed.png"));
    draw(&ctx, &mut v, &[Key::F5]);
    wait_until(&ctx, &mut v, |v| !v.opening.refreshing());
    assert_eq!(current(&v).len(), 3);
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

#[test]
fn picking_a_folder_in_a_new_tab_follows_the_first_sorted_arrival() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    store.set_directory_sort(Sort::Name).unwrap();
    std::fs::write(dir.path().join("20.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    shortcut(&ctx, &mut v, command(), Key::T);
    pick_in_tab(
        &ctx,
        &mut v,
        empty::Action::Folder(Depth::Shallow.into()),
        vec![dir.path().to_owned()],
    );
    assert_eq!(current(&v).current(), dir.path().join("20.png"));
    std::fs::write(dir.path().join("10.png"), []).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait_until(&ctx, &mut v, |v| current(v).len() == 2);
    assert_eq!(current(&v).current(), dir.path().join("10.png"));
}

fn pick_in_tab(
    ctx: &egui::Context,
    v: &mut Viewer,
    action: empty::Action,
    paths: Vec<std::path::PathBuf>,
) {
    let mut wait = true;
    v.picker.update(ctx, Some(action), |_| {
        std::future::poll_fn(move |_| {
            if std::mem::take(&mut wait) {
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(Some(paths.clone()))
            }
        })
    });
    wait_until(ctx, v, |v| {
        !v.picker.is_open() && v.opening.started_at().is_none() && matches!(v.session, Ok(Some(_)))
    });
}

#[test]
fn picking_multiple_files_replaces_only_the_current_tab() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    shortcut(&ctx, &mut v, command(), Key::T);
    pick_in_tab(
        &ctx,
        &mut v,
        empty::Action::File,
        vec!["a".into(), "b".into()],
    );
    pick_in_tab(
        &ctx,
        &mut v,
        empty::Action::File,
        vec!["c".into(), "d".into()],
    );
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert!(v.gallery.visible);
    assert_eq!(current(&v).index(), 3);
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert!(!v.gallery.visible);
    assert_eq!(current(&v).len(), 2);
    assert_eq!(current(&v).current(), std::path::Path::new("c"));
}

#[test]
fn returning_after_a_shared_thumbnail_resize_reflows_around_the_highlight() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("photo.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    shortcut(&ctx, &mut v, command(), Key::T);
    drop_path(&ctx, &mut v, dir.path());
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    draw(&ctx, &mut v, &[Key::Plus, Key::Plus]);
    let restored = shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).index(), 3);
    assert_eq!(outline(&restored).width(), 512.);
    assert!(outline(&restored).contains(ctx.content_rect().center()));
}

#[test]
fn switching_tabs_in_a_finder_window_leaves_the_root_editor_alone() {
    let ctx = egui::Context::default();
    let mut root = viewer(&ctx, None);
    draw(&ctx, &mut root, &[Key::G]);
    draw(&ctx, &mut root, &[Key::Slash]);
    type_text(&ctx, &mut root, "ne");
    draw(&ctx, &mut root, &[Key::Home]);
    draw(&ctx, &mut root, &[Key::ArrowDown]);

    let child_id = egui::ViewportId::from_hash_of("finder");
    let mut child = viewer(&ctx, None);
    let mut input = egui::RawInput {
        viewport_id: child_id,
        events: vec![Event::Key {
            key: Key::T,
            modifiers: command(),
            pressed: true,
            repeat: false,
            physical_key: None,
        }],
        ..Default::default()
    };
    input.viewports.entry(child_id).or_default();
    ctx.test_ui(input, |ui| child.draw(ui, None));
    assert!(matches!(child.session, Ok(None)));

    draw(&ctx, &mut root, &[Key::Slash]);
    type_text(&ctx, &mut root, "o");
    assert_eq!(current(&root).matches().len(), 2);
}

#[test]
fn queued_tab_shortcuts_run_in_order_and_ignore_held_keys() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let keys = [
        (Key::T, command()),
        (Key::T, command()),
        (Key::Tab, Modifiers::CTRL),
    ];
    let events = keys
        .into_iter()
        .flat_map(|(key, modifiers)| {
            [(true, false), (true, true), (false, false)].map(move |(pressed, repeat)| Event::Key {
                key,
                modifiers,
                pressed,
                repeat,
                physical_key: None,
            })
        })
        .collect();
    ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(v.gallery.visible);
    assert!(!closed(&shortcut(&ctx, &mut v, command(), Key::W)));
    assert!(!closed(&shortcut(&ctx, &mut v, command(), Key::W)));
    assert!(closed(&shortcut(&ctx, &mut v, command(), Key::W)));
}

#[test]
fn a_late_image_cannot_replace_the_same_path_in_another_tab() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, requests) = loader::controlled_neighbors();
    v.loader = loader;
    draw(&ctx, &mut v, &[]);
    let (path, cancelled, late) = requests.try_recv().unwrap();
    shortcut(&ctx, &mut v, command(), Key::T);
    assert!(cancelled.load(std::sync::atomic::Ordering::Relaxed));
    drop_path(&ctx, &mut v, &path);
    wait_until(&ctx, &mut v, |v| v.opening.started_at().is_none());
    assert!(
        requests.try_recv().is_err(),
        "the old decode still occupies its slot"
    );

    let pixels = |size| {
        Ok((
            egui::ColorImage::filled(size, Color32::RED),
            memory::Budget::new(1024).reserve(1024).unwrap(),
            loading::ImageMetadata::default(),
        ))
    };
    late.send(pixels([8, 4])).unwrap();
    let after = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(preview::displayed_mesh(&after).is_none());
    let (replacement, _, fresh) = requests.try_recv().unwrap();
    assert_eq!(replacement, path);
    fresh.send(pixels([4, 8])).unwrap();
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert_eq!(
        preview::displayed_mesh(&frame)
            .unwrap()
            .calc_bounds()
            .size(),
        egui::vec2(128., 256.)
    );
}

fn label(out: &crate::test_ui::TestOutput, name: &str) -> Option<egui::Rect> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect()),
        _ => None,
    })
}

fn panel_frame(
    ctx: &egui::Context,
    v: &mut Viewer,
    time: f64,
    events: Vec<Event>,
) -> crate::test_ui::TestOutput {
    ctx.test_ui(
        egui::RawInput {
            time: Some(time),
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    )
}

pub(super) fn expect_glyphs(ctx: &egui::Context, v: &mut Viewer, text: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let frame = draw_at(ctx, v, &[], egui::vec2(512., 256.));
        let galley = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(&t.galley),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected visible {text}"));
        let font = &galley.job.sections[0].format.font_id;
        let missing: String =
            ctx.fonts_mut(|f| text.chars().filter(|&c| !f.has_glyph(font, c)).collect());
        if missing.is_empty() {
            assert!(galley.rows[0].glyphs.iter().all(|g| g.uv_rect.size.y > 0.));
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "missing glyphs {missing}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn fresh_tab_renders_japanese_without_file_info() {
    let mixed =
        cfg!(target_os = "macos") || std::env::var_os("PUREVIEWER_REQUIRE_CJK_FONT").is_some();
    if !mixed && std::env::var_os("PUREVIEWER_REQUIRE_JAPANESE_FONT").is_none() {
        return;
    }
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    assert!(!v.show_file_info);
    let name = if mixed {
        "étéやる気猫简體한.png"
    } else {
        "やる気猫.png"
    };
    v.session = OpenPaths::new(name.into(), vec![], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    draw(&ctx, &mut v, &[Key::F6]);
    expect_glyphs(&ctx, &mut v, name);

    draw(&ctx, &mut v, &[Key::Home, Key::F2]);
    let edited = if mixed {
        "City東京汉字한국"
    } else {
        "City東京"
    };
    type_text(&ctx, &mut v, edited);
    expect_glyphs(&ctx, &mut v, edited);
    draw(&ctx, &mut v, &[Key::Enter]);
    expect_glyphs(&ctx, &mut v, edited);
}

#[test]
fn gallery_search_renders_mixed_text_without_opening_tabs_or_file_info() {
    if cfg!(target_os = "linux") && std::env::var_os("PUREVIEWER_REQUIRE_CJK_FONT").is_none() {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    let query = "猫简體한abc";
    type_text(&ctx, &mut v, query);
    expect_glyphs(&ctx, &mut v, query);
}

#[test]
fn shared_han_keeps_the_japanese_shape_regardless_of_tab_order() {
    if cfg!(target_os = "linux") && std::env::var_os("PUREVIEWER_REQUIRE_CJK_FONT").is_none() {
        return;
    }
    fn rendered(first: &str, second: &str) -> (egui::ColorImage, egui::ColorImage) {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        v.session = OpenPaths::new(first.into(), vec![], Depth::Shallow)
            .open(&Default::default())
            .map(Some);
        draw(&ctx, &mut v, &[Key::F6]);
        expect_glyphs(&ctx, &mut v, first);
        draw(&ctx, &mut v, &[Key::Home, Key::F2]);
        type_text(&ctx, &mut v, second);
        draw(&ctx, &mut v, &[Key::Enter]);
        expect_glyphs(&ctx, &mut v, second);
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        let tab = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == second => Some(&t.galley),
                _ => None,
            })
            .unwrap();
        let pixels = |ctx: &egui::Context, galley: &egui::Galley| {
            let uv = galley.rows[0]
                .glyphs
                .iter()
                .find(|g| g.chr == '骨')
                .unwrap()
                .uv_rect;
            let size = [uv.max[0] - uv.min[0], uv.max[1] - uv.min[1]];
            ctx.fonts(|fonts| {
                fonts
                    .image()
                    .region_by_pixels(uv.min.map(usize::from), size.map(usize::from))
            })
        };
        let reference = egui::Context::default();
        reference.add_font_provider(std::sync::Arc::new(
            egui_system_font_provider::SystemFontProvider::new().with_locale(Some("ja")),
        ));
        let font = tab.job.sections[0].format.font_id.clone();
        let expected = reference
            .fonts_mut(|fonts| fonts.layout_no_wrap("あ骨".into(), font, egui::Color32::WHITE));
        #[cfg(target_os = "macos")]
        reference.fonts_mut(|fonts| {
            let faces = fonts.characters(&egui::FontFamily::Proportional);
            assert!(
                faces[&'骨']
                    .first()
                    .is_some_and(|face| face.contains("Hiragino Sans"))
            );
        });
        (pixels(&ctx, tab), pixels(&reference, &expected))
    }
    for (first, second) in [
        ("あ骨", "骨简體"),
        ("简汉骨", "骨あ"),
        ("ㄅ", "骨あ"),
        ("한", "骨あ"),
        ("。", "骨あ"),
    ] {
        if first == "ㄅ" {
            // Some system providers cannot resolve Bopomofo.
            let probe = egui::Context::default();
            probe.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new().with_locale(Some("ja")),
            ));
            if !probe.fonts_mut(|fonts| fonts.has_glyph(&egui::FontId::proportional(13.), 'ㄅ')) {
                continue;
            }
        }
        let (actual, japanese) = rendered(first, second);
        assert!(actual == japanese, "wrong form of 骨 after {first}");
    }
}

pub(super) fn dots(out: &crate::test_ui::TestOutput) -> Vec<&egui::epaint::CircleShape> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.radius == 4.5 => Some(c),
            _ => None,
        })
        .collect()
}

#[test]
fn pinned_strip_expands_in_place_and_keeps_plus_and_tab_targets_aligned() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    shortcut(&ctx, &mut v, command(), Key::T);
    let initial = draw_at(&ctx, &mut v, &[], egui::vec2(512., 300.));
    let width = |out: &crate::test_ui::TestOutput| {
        let dots = dots(out);
        assert_eq!(dots.len(), 2);
        assert_eq!(dots[0].center, egui::pos2(24., 106.));
        assert_eq!(dots[1].center, egui::pos2(24., 150.));
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::LineSegment {points, ..}
            if points[0].lerp(points[1], 0.5) == egui::pos2(24., 194.)))
        );
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.left() == 10.
                        && r.rect.height() == 146.
                        && r.fill.a() > 180
                        && r.fill.a() < 255 =>
                {
                    Some(r.rect.width())
                }
                _ => None,
            })
            .expect("one continuous translucent strip")
    };
    assert_eq!(width(&initial), 28.);
    let hover = Event::PointerMoved(egui::pos2(33., 106.));
    assert_eq!(width(&panel_frame(&ctx, &mut v, 1., vec![hover])), 28.);
    let opening = width(&panel_frame(&ctx, &mut v, 1.1, vec![]));
    assert!(opening > 181. && opening < 334.);
    assert_eq!(width(&panel_frame(&ctx, &mut v, 1.21, vec![])), 334.);
    panel_frame(
        &ctx,
        &mut v,
        2.,
        vec![Event::PointerMoved(egui::pos2(24., 8.))],
    );
    let closing = width(&panel_frame(&ctx, &mut v, 2.34, vec![]));
    assert!(closing > 28. && closing < 334.);
    let back = panel_frame(
        &ctx,
        &mut v,
        2.35,
        vec![Event::PointerMoved(egui::pos2(24., 106.))],
    );
    assert!((width(&back) - closing).abs() < 45.);
    assert_eq!(width(&panel_frame(&ctx, &mut v, 2.6, vec![])), 334.);
    let selected = click_panel(&ctx, &mut v, egui::pos2(24., 106.));
    assert!(label(&selected, "Open File").is_none());
    let opened = click_panel(&ctx, &mut v, egui::pos2(24., 194.));
    assert!(label(&opened, "Open File").is_some());
}

#[test]
fn pressing_the_resting_plus_without_a_hover_frame_opens_a_tab() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    let out = draw_at(&ctx, &mut v, &[Key::G], egui::vec2(512., 300.));
    let plus = dots(&out)[0].center + egui::vec2(0., 44.);
    panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(plus), mouse(plus, true)],
    );
    let opened = panel_frame(&ctx, &mut v, 1.02, vec![mouse(plus, false)]);
    assert!(label(&opened, "Open File").is_some());
}

#[test]
fn dots_default_to_gallery_and_empty_tabs_even_without_readable_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = pureviewer::preferences::Store::new(path.clone());
    for contents in [None, Some("show_file_info = false"), Some("tab_dots = 42")] {
        let prefs = contents.map(|contents| {
            std::fs::write(&path, contents).unwrap();
            store.clone()
        });
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, prefs);
        let size = egui::vec2(512., 300.);
        assert!(dots(&draw_at(&ctx, &mut v, &[], size)).is_empty());
        assert_eq!(dots(&draw_at(&ctx, &mut v, &[Key::G], size)).len(), 1);
        shortcut(&ctx, &mut v, command(), Key::T);
        assert_eq!(dots(&draw_at(&ctx, &mut v, &[], size)).len(), 2);
    }
}

#[test]
fn saved_dots_follow_focus_and_restart_and_expand_without_moving_the_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    std::fs::write(
        dir.path().join("preferences.toml"),
        "tab_dots = 'auto-hide'",
    )
    .unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, Some(store.clone()));
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 256.));
    assert!(dots(&initial).is_empty());
    let original = store.read().unwrap().settings();
    let mut draft = original;
    draft.tab_dots = pureviewer::preferences::TabDots::Always;
    store.save_settings(original, draft).unwrap();
    panel_frame(&ctx, &mut v, 1., vec![Event::WindowFocused(true)]);
    let compact = panel_frame(&ctx, &mut v, 1.1, vec![]);
    assert_eq!(outline(&compact), outline(&initial));
    assert!(label(&compact, "New tab").is_none());
    let dot = dots(&compact)[0];
    assert_ne!(dot.fill, Color32::TRANSPARENT);
    let shown = panel_frame(&ctx, &mut v, 2., vec![Event::PointerMoved(dot.center)]);
    assert!(label(&shown, "Selection").is_some());
    assert_eq!(dots(&shown)[0].fill, dot.fill);
    assert_eq!(outline(&shown), outline(&initial));
    panel_frame(
        &ctx,
        &mut v,
        3.,
        vec![Event::PointerMoved(egui::pos2(480., 40.))],
    );
    let hidden = panel_frame(&ctx, &mut v, 4., vec![]);
    assert!(label(&hidden, "New tab").is_none());
    assert_eq!(dots(&hidden)[0].center, dot.center);

    let ctx = egui::Context::default();
    let mut reopened = viewer(&ctx, Some(store));
    assert_eq!(dots(&panel_frame(&ctx, &mut reopened, 1., vec![])).len(), 1);
    shortcut(&ctx, &mut reopened, command(), Key::T);
    let empty = panel_frame(&ctx, &mut reopened, 2., vec![]);
    let pair = dots(&empty);
    assert_eq!(pair.len(), 2);
    assert_eq!(pair[0].fill, Color32::TRANSPARENT);
    assert_eq!(pair[0].stroke.color, dot.fill);
    assert_ne!(pair[1].fill, dot.fill);
    assert_ne!(pair[1].fill, Color32::TRANSPARENT);
}

#[test]
fn short_windows_keep_the_active_dot_visible_through_drag_and_reveal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    for _ in 1..40 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    let out = draw_at(&ctx, &mut v, &[], egui::vec2(180., 96.));
    let visible = dots(&out);
    assert!(visible.len() < 40 && !visible.is_empty());
    assert!(
        visible
            .iter()
            .all(|c| ctx.content_rect().contains(c.center))
    );
    for name in ["Drop images or folders", "Open File"] {
        let text = label(&out, name).unwrap();
        assert!(
            visible
                .iter()
                .all(|dot| !text.expand(7.).contains(dot.center))
        );
    }
    let active = visible.last().unwrap();
    assert_ne!(active.fill, Color32::TRANSPARENT);
    let center = ctx.content_rect().center();
    let hover = Event::PointerMoved(active.center);
    panel_frame(&ctx, &mut v, 2., vec![mouse(center, true)]);
    let drag = panel_frame(&ctx, &mut v, 2.3, vec![hover.clone()]);
    assert!(label(&drag, "New tab").is_none());
    assert_eq!(dots(&drag).last().unwrap().fill, active.fill);
    panel_frame(
        &ctx,
        &mut v,
        2.4,
        vec![mouse(active.center, false), Event::PointerMoved(center)],
    );
    let entering = panel_frame(&ctx, &mut v, 3., vec![hover]);
    assert!(dots(&entering).iter().any(|c| c.fill == active.fill));
    let full = panel_frame(&ctx, &mut v, 3.3, vec![]);
    assert!(label(&full, "New tab").is_some());
    assert_eq!(dots(&full)[0].fill, active.fill);
}

#[test]
fn file_info_does_not_move_the_pinned_strip_or_expanded_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    for _ in 1..20 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    let size = egui::vec2(512., 480.);
    let markers = |out: &crate::test_ui::TestOutput| {
        let mut points = dots(out)
            .into_iter()
            .map(|dot| dot.center)
            .collect::<Vec<_>>();
        let plus = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, .. }
                    if points[0].lerp(points[1], 0.5).x == 24. =>
                {
                    Some(points[0].lerp(points[1], 0.5))
                }
                _ => None,
            })
            .expect("plus");
        points.push(plus);
        points
    };
    let initial = markers(&draw_at(&ctx, &mut v, &[], size));
    assert!(initial.len() >= 4);
    assert_eq!(
        initial[0].lerp(*initial.last().unwrap(), 0.5),
        egui::pos2(24., 240.)
    );
    for keys in [&[Key::I][..], &[Key::G], &[Key::F6], &[Key::I]] {
        draw_at(&ctx, &mut v, keys, size);
        assert_eq!(markers(&draw_at(&ctx, &mut v, &[], size)), initial);
    }
}

#[test]
fn compact_dots_leave_room_for_file_info_in_image_and_gallery_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'\nshow_file_info = true").unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    for _ in 1..20 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    let size = egui::vec2(320., 216.);
    for (keys, text) in [(vec![], "red.png"), (vec![Key::G], "1 of 1")] {
        draw_at(&ctx, &mut v, &keys, size);
        let frame = draw_at(&ctx, &mut v, &[], size);
        let info = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains(text) => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
            .expect(text);
        let visible = dots(&frame);
        assert!(visible.iter().any(|dot| dot.fill != Color32::TRANSPARENT));
        for dot in visible {
            assert!(!info.expand(7.).contains(dot.center), "dot covers {text}");
        }
    }
}

#[test]
fn compact_dots_clear_search_during_open_and_close_without_file_info() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    for _ in 1..12 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    let size = egui::vec2(320., 216.);
    let before = draw_at(&ctx, &mut v, &[Key::G], size);
    assert_eq!(dots(&before).len(), 1);
    shortcut(&ctx, &mut v, command(), Key::F);
    let start = ctx.input(|i| i.time);
    for elapsed in [0.1, 0.25, 0.35] {
        if elapsed == 0.35 {
            draw_at(&ctx, &mut v, &[Key::Escape], size);
        }
        let out = panel_frame(&ctx, &mut v, start + elapsed, vec![]);
        let search = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.corner_radius.nw == 16 && r.rect.width() > 280. => {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("search bar");
        let visible = dots(&out);
        assert!(visible.iter().any(|dot| dot.fill != Color32::TRANSPARENT));
        assert!(
            visible
                .iter()
                .all(|dot| !search.expand(7.).contains(dot.center)),
            "search at {elapsed}"
        );
    }
    assert_eq!(
        dots(&panel_frame(&ctx, &mut v, start + 0.5, vec![])).len(),
        1
    );
}

#[test]
fn pinned_active_marker_stays_accessible_below_search_and_folder_status() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    for _ in 1..16 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    let mut roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    std::sync::Arc::get_mut(&mut roots).unwrap().options.depth = Depth::Limited(1);
    let _events = v.opening.silent_folders(roots, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let size = egui::vec2(210., 280.);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    panel_frame(&ctx, &mut v, 1., vec![]);
    let status = panel_frame(&ctx, &mut v, 1.1, vec![]);
    let refresh = label(&status, "Refresh").unwrap();
    let active = dots(&status)
        .into_iter()
        .find(|dot| dot.fill != Color32::TRANSPARENT)
        .expect("active marker");
    assert!(active.center.y > refresh.bottom());
    let open = panel_frame(&ctx, &mut v, 1.2, vec![Event::PointerMoved(active.center)]);
    assert!(label(&open, "New tab").is_some());
}

#[test]
fn narrow_search_only_reveals_pinned_tabs_over_a_visible_marker_or_with_f6() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    for height in [96., 64.] {
        let size = egui::vec2(180., height);
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(
            &ctx,
            Some(pureviewer::preferences::Store::new(path.clone())),
        );
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::Slash], size);
        panel_frame(&ctx, &mut v, 1., vec![]);
        let over_search = panel_frame(
            &ctx,
            &mut v,
            1.1,
            vec![Event::PointerMoved(egui::pos2(24., 24.))],
        );
        assert!(label(&over_search, "New tab").is_none());
        assert!(ctx.text_edit_focused());
        if height == 96. {
            let marker = dots(&over_search)[0].center;
            let open = panel_frame(&ctx, &mut v, 1.2, vec![Event::PointerMoved(marker)]);
            assert!(label(&open, "New tab").is_some());
        } else {
            assert!(dots(&over_search).is_empty());
            let open = draw_at(&ctx, &mut v, &[Key::F6], size);
            assert!(label(&open, "New tab").is_some());
        }
    }
}

#[test]
fn compact_dots_leave_the_empty_prompt_and_recent_heading_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'\nremember_recent_images = true").unwrap();
    let store = pureviewer::preferences::Store::new(path);
    let photo = dir.path().join("example.png");
    image::RgbaImage::new(16, 16).save(&photo).unwrap();
    store
        .record_recent(store.history().unwrap().generation, &photo)
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    ctx.set_theme(egui::Theme::Light);
    for _ in 1..16 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    for size in [egui::vec2(320., 216.), egui::vec2(180., 96.)] {
        let out = loop {
            let frame = draw_at(&ctx, &mut v, &[], size);
            if size.y < 100. {
                crate::test_ui::scroll_to_bottom(&ctx, &mut v);
            }
            if label(&frame, "Recent images").is_some() {
                break frame;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let image = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.brush.is_some() => Some(r),
                _ => None,
            })
            .expect("recent thumbnail");
        assert_black_backing(&out, image.rect, image.corner_radius);
        let visible = dots(&out);
        assert!(visible.iter().any(|dot| dot.fill != Color32::TRANSPARENT));
        let heading = label(&out, "Recent images").unwrap();
        assert!(heading.top() >= 40.);
        for name in ["Recent images", "Drop images or folders", "Open File"] {
            if size.y < 100. && name != "Recent images" {
                // At the bottom of the short window the prompt is above the clip.
                continue;
            }
            let text = label(&out, name).unwrap();
            assert!(
                visible
                    .iter()
                    .all(|dot| !text.expand(7.).contains(dot.center)),
                "{name} in {size:?}"
            );
        }
    }
}

#[test]
fn left_edge_reveals_tabs_without_moving_the_gallery() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 256.));
    assert!(label(&initial, "New tab").is_none());
    let shown = panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(egui::pos2(5., 10.))],
    );
    assert!(label(&shown, "New tab").is_some());
    assert!(label(&shown, "Selection").is_some());
    assert!(label(&shown, "4").is_some());
    assert_eq!(outline(&shown), outline(&initial));
}

fn mouse(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn tab_panel_ignores_drags_and_slides_and_fades_only_with_motion_enabled() {
    for reduced in [false, true] {
        let ctx = egui::Context::default();
        if reduced {
            ctx.global_style_mut(|s| s.animation_time = 0.);
        }
        let mut v = viewer(&ctx, None);
        v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
        draw(&ctx, &mut v, &[Key::G]);
        let edge = egui::pos2(7., 8.);
        let away = Event::PointerMoved(egui::pos2(375., 16.));
        let near = Event::PointerMoved(edge);
        let mut frame = |time, events| panel_frame(&ctx, &mut v, time, events);
        frame(1., vec![mouse(egui::pos2(318., 80.), true)]);
        let drag = frame(1.3, vec![near.clone()]);
        assert!(label(&drag, "New tab").is_none());
        frame(1.4, vec![mouse(edge, false), away.clone()]);
        frame(2., vec![near.clone()]);
        let position = |out: &crate::test_ui::TestOutput| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Circle(c) if c.radius == 4.5 => Some((c.center.x, c.fill.a())),
                    _ => None,
                })
                .unwrap()
        };
        let (x, alpha) = position(&frame(2.07, vec![]));
        let settled = frame(2.4, vec![Event::PointerMoved(egui::pos2(80., 110.))]);
        let (end, opaque) = position(&settled);
        assert_eq!(x < end && alpha < opaque, !reduced);
        frame(3., vec![away.clone()]);
        assert!(label(&frame(3.2, vec![]), "New tab").is_some());
        assert!(label(&frame(3.6, vec![]), "New tab").is_none());
        frame(4., vec![near]);
        frame(4.4, vec![]);
        draw(&ctx, &mut v, &[Key::Escape]);
        let dismissed = panel_frame(&ctx, &mut v, 5., vec![]);
        assert!(label(&dismissed, "New tab").is_none());
        assert!(v.gallery.visible);
    }
}

fn click_panel(ctx: &egui::Context, v: &mut Viewer, pos: egui::Pos2) -> crate::test_ui::TestOutput {
    let now = ctx.input(|i| i.time);
    panel_frame(ctx, v, now + 0.01, vec![Event::PointerMoved(pos)]);
    let press = panel_frame(ctx, v, now + 0.02, vec![mouse(pos, true)]);
    assert!(
        !press.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
    panel_frame(ctx, v, now + 0.03, vec![mouse(pos, false)])
}

#[test]
fn selecting_an_image_during_reveal_keeps_the_strip_expanding_in_place() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    let resting = draw_at(&ctx, &mut v, &[], egui::vec2(512., 360.));
    let image = dots(&resting)[0].center;
    panel_frame(&ctx, &mut v, 1., vec![Event::PointerMoved(image)]);
    click_panel(&ctx, &mut v, image);
    assert_eq!(current(&v).len(), 4);
    let opening = panel_frame(&ctx, &mut v, 1.06, vec![]);
    assert_eq!(dots(&opening)[0].center, image);
    let full = panel_frame(&ctx, &mut v, 1.3, vec![]);
    assert_eq!(dots(&full)[0].center, image);
}

#[test]
fn expanded_tab_targets_stay_put_when_switching_between_gallery_and_image() {
    for size in [
        egui::vec2(512., 300.),
        egui::vec2(280., 256.),
        egui::vec2(180., 256.),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        shortcut(&ctx, &mut v, command(), Key::T);
        v.session = Ok(Some(session::Session::single_file(
            "tests/images/red.png".into(),
        )));
        v.gallery.visible = true;
        wait_for_gallery_texture(&ctx, &mut v, 4);
        let gallery = draw_at(&ctx, &mut v, &[], size);
        let image = dots(&gallery)[0].center;
        panel_frame(&ctx, &mut v, 1., vec![Event::PointerMoved(image)]);
        let open = panel_frame(&ctx, &mut v, 1.3, vec![]);
        let targets = |frame: &crate::test_ui::TestOutput| {
            let new_tab = label(frame, "New tab").unwrap();
            let bounds = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.rect.left() == 10. && r.rect.contains_rect(new_tab) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap();
            (
                bounds,
                dots(frame).iter().map(|dot| dot.center).collect::<Vec<_>>(),
                ["Selection", "4", "red.png", "1", "…", "New tab"]
                    .map(|name| label(frame, name).unwrap()),
                filmstrip(frame)
                    .into_iter()
                    .map(|(_, rect)| rect)
                    .collect::<Vec<_>>(),
            )
        };
        let expected = targets(&open);
        let (_, markers, labels, previews) = &expected;
        assert_eq!(markers.len(), 2);
        assert_eq!(previews.len(), usize::from(size.x > 180.));
        for (row, gallery) in [(0, false), (1, true)] {
            let release = click_panel(&ctx, &mut v, labels[row * 2].center());
            assert_eq!(v.gallery.visible, gallery);
            assert_eq!(targets(&release), expected);
            let now = ctx.input(|i| i.time);
            for delay in [0.01, 0.3] {
                let frame = panel_frame(&ctx, &mut v, now + delay, vec![]);
                assert_eq!(targets(&frame), expected);
                assert_ne!(dots(&frame)[row].fill, Color32::TRANSPARENT);
            }
        }
    }
}

#[test]
fn tab_panel_owns_clicks_and_restores_the_scrolled_gallery_after_adding_an_empty_tab() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 256.));
    let shown = panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(egui::pos2(5., 10.))],
    );
    let same = click_panel(&ctx, &mut v, label(&shown, "Selection").unwrap().center());
    assert_eq!(outline(&same), outline(&initial));
    let open = click_panel(&ctx, &mut v, label(&same, "New tab").unwrap().center());
    assert!(label(&open, "Open File").is_some());
    let updated = panel_frame(&ctx, &mut v, 1.3, vec![]);
    assert!(label(&updated, "Empty").is_some());
    let restored = click_panel(&ctx, &mut v, label(&updated, "Selection").unwrap().center());
    assert_eq!(outline(&restored), outline(&initial));
    assert_eq!(current(&v).index(), 3);
    assert!(
        !restored.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|c| matches!(c, ViewportCommand::InnerSize(_)))
    );
}

#[test]
fn keyboard_panel_keeps_the_plus_and_focused_row_visible_with_forty_tabs() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    let size = egui::vec2(180., 96.);
    let start = draw_at(&ctx, &mut v, &[Key::G, Key::End], size);
    for _ in 1..40 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    draw_at(&ctx, &mut v, &[Key::F6], egui::vec2(512., 300.));
    let shown = draw_at(&ctx, &mut v, &[], size);
    assert!(
        ctx.content_rect()
            .contains_rect(label(&shown, "Empty").unwrap())
    );
    assert!(shown.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Circle(c)
        if c.radius==4.5 && c.fill != Color32::TRANSPARENT && ctx.content_rect().contains(c.center))));
    assert!(label(&shown, "Selection").is_none());
    let first = draw_at(&ctx, &mut v, &[Key::Home], size);
    let row = label(&first, "Selection").unwrap();
    let plus = label(&first, "New tab").unwrap();
    assert!(ctx.content_rect().contains_rect(row.union(plus)));
    assert!(row.bottom() < plus.top());
    let idle = panel_frame(&ctx, &mut v, 3., vec![]);
    assert_eq!(label(&idle, "Selection"), Some(row));
    let selected = draw_at(&ctx, &mut v, &[Key::Enter], size);
    assert_eq!(outline(&selected), outline(&start));
    assert_eq!(current(&v).index(), 3);
    let wheel = panel_frame(
        &ctx,
        &mut v,
        4.,
        vec![
            Event::PointerMoved(row.center()),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0., -3.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!(label(&wheel, "Selection").is_none());
    assert_eq!(outline(&wheel), outline(&start));
    let opened = click_panel(&ctx, &mut v, plus.center());
    assert!(label(&opened, "Open Folder").is_some());
}

#[test]
fn edit_an_inactive_tab_without_switching_or_sending_shortcuts_to_the_viewer() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    shortcut(&ctx, &mut v, command(), Key::T);
    draw(&ctx, &mut v, &[Key::F6, Key::Home, Key::F2]);
    let edit = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(label(&edit, "Edit tab").is_some());
    let typed = panel_frame(&ctx, &mut v, 2., vec![Event::Text("q".into())]);
    assert!(!closed(&typed));
    type_text(&ctx, &mut v, "uiet");
    let swatch = edit
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == Color32::from_rgb(155, 216, 255) => Some(c.center),
            _ => None,
        })
        .unwrap();
    let picked = click_panel(&ctx, &mut v, swatch);
    click_panel(&ctx, &mut v, label(&picked, "Save").unwrap().center());
    let saved = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(label(&saved, "Open File").is_some());
    assert!(label(&saved, "quiet").is_some());
    assert!(saved.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Circle(c) if c.stroke.color==Color32::from_rgb(155,216,255) && c.fill==Color32::TRANSPARENT)));
    draw(&ctx, &mut v, &[Key::Enter]);
    let switched = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(v.gallery.visible);
    assert!(switched.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Circle(c) if c.fill==Color32::from_rgb(155,216,255))
    ));
}

#[test]
fn saved_gallery_commands_leave_pending_tab_edits_for_explicit_cancel() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::F6, Key::F2]);
    draw(&ctx, &mut v, &[]);
    type_text(&ctx, &mut v, "Draft");
    for action in ["Save all tabs…", "Saved galleries…", "Cancel"] {
        let out = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        assert!(label(&out, "Draft").is_some());
        assert!(!closed(&click_panel(
            &ctx,
            &mut v,
            label(&out, action).unwrap().center()
        )));
    }
    let out = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(label(&out, "Edit tab").is_none());
    assert!(label(&out, "Selection").is_some());
}

#[test]
fn edit_tab_keeps_footer_commands_separate_and_accepts_an_unchanged_name() {
    for (width, height) in [
        (236., 480.),
        (246., 480.),
        (269., 480.),
        (270., 480.),
        (310., 260.),
        (320., 260.),
        (960., 680.),
    ] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        let size = egui::vec2(width, height);
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::F6, Key::F2], size);
        draw_at(&ctx, &mut v, &[], size);
        let out = draw_at(&ctx, &mut v, &[], size);
        let [close, cancel, save] = ["Close tab", "Cancel", "Save"].map(|text| {
            let rect = label(&out, text).unwrap();
            assert!(ctx.content_rect().contains_rect(rect), "{width} {text}");
            if text != "Close tab" {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(button)
                    if button.rect.contains(rect.center()) && button.rect.height() == 30. && s.clip_rect.contains_rect(button.rect))), "clipped {text} at {width}");
            }
            rect
        });
        assert!(!close.intersects(cancel) && cancel.right() < save.left());
        click_panel(&ctx, &mut v, save.center());
        let saved = draw_at(&ctx, &mut v, &[], size);
        assert!(label(&saved, "Edit tab").is_none(), "{width}");
    }
}

#[test]
fn compact_tab_editor_keeps_close_red_and_keyboard_focus_visible_on_hover() {
    use super::settings::{button_fill, tab_to};
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        let size = egui::vec2(236., 480.);
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::F6, Key::F2], size);
        draw_at(&ctx, &mut v, &[], size);
        let mut draw = |events| panel_frame(&ctx, &mut v, ctx.input(|i| i.time) + 0.02, events);
        let name = "Close tab";
        let rest = draw(vec![]);
        rest.assert_contrast(theme, &[name]);
        let ink = |out: &crate::test_ui::TestOutput| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.override_text_color.unwrap_or(t.fallback_color))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let red = ink(&rest);
        assert!(red.r() > red.g() && red.r() > red.b(), "{red:?}");
        let close = label(&rest, name).unwrap().center();
        let focused = tab_to(&ctx, &mut draw, Modifiers::NONE, name);
        assert_eq!(button_fill(&focused, name), button_fill(&rest, name));
        let hover = draw(vec![Event::PointerMoved(close)]);
        assert!(hover.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect.contains(close) && r.stroke.width >= 2. && s.clip_rect.contains_rect(r.rect))));
        let press = draw(vec![mouse(close, true)]);
        assert!(button_fill(&press, name).r() < button_fill(&hover, name).r());
        for out in [hover, press] {
            assert_eq!(ink(&out), Color32::WHITE);
            let fill = button_fill(&out, name);
            assert!(
                fill.r() > fill.b().saturating_mul(2) && fill.g() < 90,
                "{fill:?}"
            );
            out.assert_contrast(egui::Theme::Dark, &[name]);
        }
    }
}

#[test]
fn compact_tab_editor_reveals_keyboard_focus_and_saves_the_chosen_color() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        let size = egui::vec2(236., 128.);
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::F6, Key::F2], size);
        draw_at(&ctx, &mut v, &[], size);
        assert!(ctx.text_edit_focused());
        for _ in 0..2 {
            draw_at(&ctx, &mut v, &[Key::Tab], size);
        }
        let focused = draw_at(&ctx, &mut v, &[], size);
        let blue = crate::menu::classic::Colors::new(theme == egui::Theme::Dark).blue;
        assert!(focused.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.stroke.color == blue && r.stroke.width >= 2. && s.clip_rect.contains_rect(r.rect))));
        draw_at(&ctx, &mut v, &[Key::Space], size);
        let mut frame = |events| {
            ctx.test_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            )
        };
        let out = super::settings::tab_to(&ctx, &mut frame, Modifiers::NONE, "Save");
        assert_eq!(super::settings::button_fill(&out, "Save"), blue);
        draw_at(&ctx, &mut v, &[Key::Enter], size);
        let saved = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        assert!(label(&saved, "Edit tab").is_none());
        let mint = Color32::from_rgb(166, 234, 189);
        let expected = if theme == egui::Theme::Dark {
            mint
        } else {
            mint.lerp_to_gamma(Color32::BLACK, 0.46)
        };
        assert!(
            saved
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == expected))
        );
    }
}

#[test]
fn closing_the_inactive_row_keeps_the_current_tab_and_closing_the_last_exits() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/corners-rotate.png".into(),
    )));
    v.gallery.visible = true;
    let original = wait_for_gallery_texture(&ctx, &mut v, 2);
    shortcut(&ctx, &mut v, command(), Key::T);
    let mut frame = draw_at(&ctx, &mut v, &[Key::F6], egui::vec2(512., 256.));
    for last in [false, true] {
        let more = label(&frame, "…").unwrap().center();
        click_panel(&ctx, &mut v, more);
        let dialog = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        let close = label(&dialog, "Close tab").unwrap().center();
        let result = click_panel(&ctx, &mut v, close);
        assert_eq!(closed(&result), last);
        if !last {
            assert!(result.textures_delta.free.contains(&original));
            frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
            assert!(label(&frame, "corners-rotate.png").is_none());
            assert!(label(&frame, "Open File").is_some());
        }
    }
}

#[test]
fn narrow_panel_truncates_long_names_before_the_count_and_edit_control() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..1234).map(|i| format!("frame-{i}.png").into()),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::F6, Key::F2]);
    draw(&ctx, &mut v, &[]);
    let long = "Study for the full gallery title with a long ending";
    type_text(&ctx, &mut v, long);
    draw(&ctx, &mut v, &[Key::Enter]);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(180., 135.));
    let name = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == long => Some(t),
            _ => None,
        })
        .unwrap();
    let count = label(&frame, "1,234").unwrap();
    let edit = label(&frame, "…").unwrap();
    assert!(name.galley.elided);
    assert_eq!(name.galley.rows[0].glyphs.last().unwrap().chr, '…');
    assert!(name.visual_bounding_rect().right() < count.left());
    assert!(count.right() < edit.left());
    assert!(ctx.content_rect().contains_rect(edit));
}

#[test]
fn the_tab_panel_does_not_activate_the_search_field_or_empty_buttons_beneath_it() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    let size = egui::vec2(435., 128.);
    draw_at(&ctx, &mut v, &[Key::G], size);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    type_text(&ctx, &mut v, "one");
    draw_at(&ctx, &mut v, &[Key::ArrowDown], size);
    let shown = panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(egui::pos2(5., 30.))],
    );
    let search = label(&shown, "one").unwrap().center();
    let clicked = click_panel(&ctx, &mut v, search);
    assert!(!ctx.text_edit_focused());
    assert_eq!(current(&v).matches().len(), 2);
    assert!(label(&clicked, "New tab").is_some());
    let empty = click_panel(&ctx, &mut v, label(&clicked, "New tab").unwrap().center());
    let button = label(&empty, "Open File").unwrap().center();
    let result = click_panel(&ctx, &mut v, button);
    assert!(label(&result, "Untitled").is_some());
    assert!(!v.picker.is_open());
}

#[test]
fn escape_hides_tabs_before_search_and_hidden_rows_do_not_intercept_a_thumbnail() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "one");
    let shown = panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(egui::pos2(5., 10.))],
    );
    let point = label(&shown, "Selection").unwrap().center();
    let hidden = draw_at(&ctx, &mut v, &[Key::Escape], egui::vec2(512., 256.));
    assert!(label(&hidden, "New tab").is_none());
    assert_eq!(current(&v).matches().len(), 2);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert_eq!(current(&v).matches().len(), 2);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert_eq!(current(&v).matches().len(), 4);
    click_panel(&ctx, &mut v, point);
    assert!(!v.gallery.visible);
}

#[test]
fn image_pan_suppresses_tabs_and_zoom_over_the_panel_leaves_the_image_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(768, 640).save(&path).unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    draw(&ctx, &mut v, &[Key::Num1]);
    let center = egui::pos2(256., 128.);
    let edge = egui::pos2(3., 128.);
    let start = ctx.input(|i| i.time);
    let mut frame = |time, events| panel_frame(&ctx, &mut v, start + time, events);
    frame(0.1, vec![mouse(center, true)]);
    let pan = frame(0.4, vec![Event::PointerMoved(edge)]);
    assert!(label(&pan, "New tab").is_none());
    frame(0.5, vec![mouse(edge, false), Event::PointerMoved(center)]);
    let before = frame(0.6, vec![Event::PointerMoved(edge)]);
    let name = label(&before, "photo.png").unwrap().center();
    let zoom = frame(0.8, vec![Event::PointerMoved(name), Event::Zoom(2.)]);
    assert_eq!(
        preview::displayed_mesh(&before).unwrap().calc_bounds(),
        preview::displayed_mesh(&zoom).unwrap().calc_bounds()
    );
    assert!(!v.gallery.visible);
}

#[test]
fn starting_a_search_returns_arrow_keys_to_the_gallery() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::F6]);
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "one");
    assert!(ctx.text_edit_focused());
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    assert!(!ctx.text_edit_focused());
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(current(&v).index(), 3);
}

#[test]
fn pan_starting_beside_tabs_owns_the_release_inside_the_previous_panel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(768, 640).save(&path).unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    draw(&ctx, &mut v, &[Key::Num1]);
    let start = ctx.input(|i| i.time);
    let mut frame = |time, events| panel_frame(&ctx, &mut v, start + time, events);
    let gutter = egui::pos2(5., 128.);
    let shown = frame(0.1, vec![Event::PointerMoved(gutter)]);
    let row = label(&shown, "photo.png").unwrap().center();
    frame(0.2, vec![mouse(gutter, true)]);
    let released = frame(0.3, vec![Event::PointerMoved(row), mouse(row, false)]);
    let hover = frame(0.4, vec![Event::PointerMoved(egui::pos2(310., 100.))]);
    assert_eq!(
        preview::displayed_mesh(&released).unwrap().calc_bounds(),
        preview::displayed_mesh(&hover).unwrap().calc_bounds()
    );
    assert!(label(&released, "New tab").is_none());
}

#[test]
fn keyboard_panel_navigation_never_advances_or_opens_the_gallery() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::F6]);
    for key in [Key::ArrowRight, Key::PageDown, Key::ArrowLeft, Key::PageUp] {
        draw(&ctx, &mut v, &[key]);
        assert_eq!(current(&v).index(), 0);
    }
    draw(&ctx, &mut v, &[Key::Tab]);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(matches!(v.session, Ok(None)));
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert!(v.gallery.visible);
}

#[test]
fn holding_escape_cancels_the_edit_without_dismissing_the_list() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::F6, Key::F2]);
    draw(&ctx, &mut v, &[]);
    type_text(&ctx, &mut v, "discard");
    let escape = Event::Key {
        key: Key::Escape,
        physical_key: None,
        repeat: false,
        modifiers: Modifiers::NONE,
        pressed: true,
    };
    panel_frame(&ctx, &mut v, 1., vec![escape.clone()]);
    let held = panel_frame(&ctx, &mut v, 1.3, vec![escape]);
    assert!(label(&held, "Selection").is_some());
    assert!(label(&held, "Edit tab").is_none());
    assert!(v.gallery.visible);
}

fn assert_black_backing(
    frame: &crate::test_ui::TestOutput,
    image: egui::Rect,
    corners: egui::CornerRadius,
) {
    let backing = frame
        .shapes
        .iter()
        .take_while(|s| !match &s.shape {
            egui::Shape::Rect(r) => r.brush.is_some() && r.rect == image,
            egui::Shape::Mesh(mesh) => mesh.calc_bounds() == image,
            _ => false,
        })
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.rect.contains(image.center()) && r.fill != Color32::TRANSPARENT =>
            {
                Some(r)
            }
            _ => None,
        })
        .last();
    let backing = backing.expect("missing thumbnail backing");
    assert_eq!(
        (backing.rect, backing.corner_radius, backing.fill),
        (image, corners, Color32::BLACK)
    );
}

fn filmstrip(frame: &crate::test_ui::TestOutput) -> Vec<(egui::TextureId, egui::Rect)> {
    frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.size() == egui::vec2(30., 30.) => {
                Some((r.brush.as_ref()?.fill_texture_id, r.rect))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_watched_gallery_reuses_the_visible_texture_until_hard_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.bmp");
    image::RgbImage::new(192, 192).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(
        &ctx,
        OpenPaths::new(dir.path().into(), vec![], Depth::Shallow),
    );
    let original = wait_for_gallery_texture(&ctx, &mut v, 192);
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_until(&ctx, &mut v, |v| !v.gallery.draining());
    let restored = gallery_page(&ctx, &mut v, 0.);
    assert!(restored.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Mesh(mesh) if mesh.texture_id == original)));
    super::refresh::hard_refresh(&ctx, &mut v);
    assert_ne!(wait_for_gallery_texture(&ctx, &mut v, 192), original);
}

#[test]
fn a_blocked_replacement_cannot_pin_the_old_tile_or_prevent_a_visible_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slow.bmp");
    let large = dir.path().join("large.bmp");
    image::RgbImage::new(47, 47).save(&path).unwrap();
    // The full decode of the second image needs the entire budget.
    image::RgbaImage::new(256, 256).save(&large).unwrap();
    let ctx = egui::Context::default();
    let mut v = ViewerConfig {
        budget: memory::Budget::new(1 << 20),
        store: None,
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    v.session = Ok(Some(session::Session::synthetic_paths(
        [path.clone(), large].into_iter(),
    )));
    v.gallery.visible = true;
    let original = wait_for_gallery_texture(&ctx, &mut v, 47);
    shortcut(&ctx, &mut v, command(), Key::T);
    std::fs::remove_file(&path).unwrap();
    let (_, opened) = blocked_path(dir.path());
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    let writer = opened.recv_timeout(Duration::from_secs(2)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        assert!(
            !frame.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == original)
            )
        );
        if frame
            .uploads()
            .any(|(_, d)| d.image.resolution() == [256, 256])
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the replaced tile blocked the visible decode"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    shortcut(&ctx, &mut v, command(), Key::T);
    std::fs::remove_file(&path).unwrap();
    image::RgbImage::new(53, 53).save(&path).unwrap();
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    drop(writer);
    wait_for_gallery_texture(&ctx, &mut v, 53);
}

#[test]
fn scrolling_the_active_gallery_has_priority_over_an_inactive_tab() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.bmp");
    image::RgbImage::new(256, 256).save(&path).unwrap();
    let ctx = egui::Context::default();
    // Exactly one 256 px tile fits the window's 512 KiB offscreen allowance.
    let mut v = ViewerConfig {
        budget: memory::Budget::new(4 << 20),
        store: None,
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    v.gallery.visible = true;
    let inactive = wait_for_gallery_texture(&ctx, &mut v, 256);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.session = Ok(Some(session::Session::synthetic_paths(
        [path.clone(), path].into_iter(),
    )));
    v.gallery.visible = true;
    let active = wait_for_gallery_texture(&ctx, &mut v, 256);
    let scrolled = gallery_page(&ctx, &mut v, -1.);
    assert!(scrolled.textures_delta.free.contains(&inactive));
    assert!(!scrolled.textures_delta.free.contains(&active));
    let back = gallery_page(&ctx, &mut v, 1.);
    assert!(
        back.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == active))
    );
}

#[test]
fn filmstrip_survives_switch_without_the_file_or_gallery_texture() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.bmp");
    // A tile larger than the offscreen allowance still supplies a filmstrip.
    image::RgbImage::new(180, 120).save(&path).unwrap();
    let ctx = egui::Context::default();
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = ViewerConfig {
        budget: memory::Budget::new(1 << 20),
        store: None,
        alpha: false,
        prefetch: [0; 2],
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    v.gallery.visible = true;
    let original = wait_for_gallery_texture(&ctx, &mut v, 120);
    std::fs::remove_file(path).unwrap();
    let switched = shortcut(&ctx, &mut v, command(), Key::T);
    assert!(switched.textures_delta.free.contains(&original));
    let size = egui::vec2(512., 256.);
    let shown = draw_at(&ctx, &mut v, &[Key::F6], size);
    let strip = filmstrip(&shown);
    assert_eq!(strip.len(), 1);
    assert_ne!(strip[0].0, original);
    assert_black_backing(
        &shown,
        strip[0].1,
        egui::CornerRadius {
            nw: 5,
            sw: 5,
            ..Default::default()
        },
    );
    assert!(filmstrip(&draw_at(&ctx, &mut v, &[], egui::vec2(180., 135.))).is_empty());
    let again = draw_at(&ctx, &mut v, &[], size);
    assert_eq!(filmstrip(&again), strip);
    assert!(
        !again
            .uploads()
            .any(|(_, d)| d.image.resolution() == [30, 30])
    );
    click_panel(&ctx, &mut v, strip[0].1.center());
    assert!(v.gallery.visible);
}

#[test]
fn closing_the_tab_keeps_its_filmstrip_charged_until_after_paint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(120, 60).save(&path).unwrap();
    let ctx = egui::Context::default();
    let budget = memory::Budget::new(8 << 20);
    let mut v = ViewerConfig {
        budget: budget.clone(),
        prefetch: [0; 2],
        alpha: false,
        store: None,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.session = Ok(Some(session::Session::single_file(path)));
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 60);
    let close = shortcut(&ctx, &mut v, command(), Key::W);
    assert_eq!(close.textures_delta.free.len(), 2);
    assert!(budget.reserve(budget.limit() - 120 * 60 * 8).is_none());
    draw(&ctx, &mut v, &[]);
    assert!(budget.reserve(budget.limit()).is_some());
}

#[test]
fn filmstrip_updates_when_a_restored_thumbnail_has_changed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(120, 60).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 60);
    let initial = v.gallery.filmstrip(current(&v));
    shortcut(&ctx, &mut v, command(), Key::T);
    image::RgbImage::new(60, 160).save(&path).unwrap();
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    wait_for_gallery_texture(&ctx, &mut v, 60);
    let reloaded = v.gallery.filmstrip(current(&v));
    assert_eq!(reloaded.len(), 1);
    assert_ne!(initial, reloaded);
}

#[test]
fn forty_tabs_share_a_filmstrip_allowance_without_blocking_visible_tiles() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let budget = memory::Budget::new(1 << 20);
    let config = ViewerConfig {
        budget: budget.clone(),
        prefetch: [0; 2],
        alpha: false,
        store: None,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.bmp");
    image::RgbImage::new(47, 47).save(&path).unwrap();
    for _ in 0..39 {
        v.session = Ok(Some(session::Session::single_file(path.clone())));
        v.gallery.visible = true;
        wait_for_gallery_texture(&ctx, &mut v, 47);
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    // Two 7,200-byte filmstrip samples and seven 17,672-byte tiles fit
    // their respective 16 KiB and 128 KiB limits across all 40 tabs.
    let frame = draw_at(&ctx, &mut v, &[Key::F6, Key::Home], egui::vec2(512., 300.));
    assert_eq!(filmstrip(&frame).len(), 2);
    let used = 2 * 7200 + 7 * 17672;
    assert!(budget.reserve(budget.limit() - used).is_some());
    assert!(budget.reserve(budget.limit() - used + 1).is_none());

    // A second viewer sharing the same image budget cannot exceed the quota.
    let other_ctx = egui::Context::default();
    let mut other = config.viewer(&other_ctx, egui::ViewportId::ROOT);
    other.session = Ok(Some(session::Session::single_file(path)));
    other.gallery.visible = true;
    wait_for_gallery_texture(&other_ctx, &mut other, 47);
    assert!(other.gallery.filmstrip(current(&other)).is_empty());
}

#[test]
fn revealing_an_inactive_filmstrip_leaves_uncached_files_unopened() {
    let dir = tempfile::tempdir().unwrap();
    let (slow, opened) = blocked_path(dir.path());
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["tests/images/corners-rotate.png".into(), slow.clone()].into_iter(),
    )));
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 2);
    shortcut(&ctx, &mut v, command(), Key::T);
    let frame = draw_at(&ctx, &mut v, &[Key::F6], egui::vec2(512., 256.));
    assert_eq!(filmstrip(&frame).len(), 1);
    assert!(opened.recv_timeout(Duration::from_millis(100)).is_err());
    // Release the waiting pipe writer.
    let _reader = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(slow)
        .unwrap();
    opened.recv_timeout(Duration::from_secs(2)).unwrap();
}

#[test]
fn pinned_panel_uses_a_rounded_three_preview_strip_with_two_point_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "tab_dots = 'always'").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let files = (0..3).map(|i| {
        let photo = dir.path().join(format!("{i}.png"));
        image::RgbaImage::new(120, 60).save(&photo).unwrap();
        photo
    });
    v.session = Ok(Some(session::Session::synthetic_paths(files)));
    let size = egui::vec2(1024., 256.);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    let mut crops = 0;
    let mut frame = draw_at(&ctx, &mut v, &[Key::G], size);
    while crops < 3 {
        crops += frame
            .uploads()
            .filter(|(_, delta)| delta.image.resolution() == [92, 92])
            .count();
        assert!(Instant::now() < deadline);
        frame = draw_at(&ctx, &mut v, &[], size);
    }
    let frame = draw_at(&ctx, &mut v, &[Key::F6], size);
    let strip: Vec<_> = frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.brush.is_some() && r.rect.size() == egui::vec2(30., 30.) => {
                Some(r)
            }
            _ => None,
        })
        .collect();
    assert_eq!(strip.len(), 3);
    assert_eq!(strip[0].corner_radius.nw, 5);
    assert_eq!(strip[2].corner_radius.se, 5);
    for preview in &strip {
        assert_black_backing(&frame, preview.rect, preview.corner_radius);
    }
    for pair in strip.windows(2) {
        assert_eq!(pair[1].rect.left() - pair[0].rect.right(), 2.);
    }
    assert_eq!(strip[0].rect.center().y, dots(&frame)[0].center.y);
}

#[test]
fn filmstrip_center_crops_three_of_four_loaded_thumbnails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.bmp");
    // Alternating red and green columns must blend in a 2:1 reduction.
    image::RgbImage::from_fn(368, 184, |x, _| {
        if (92..276).contains(&x) {
            if x % 2 == 0 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 255, 0])
            }
        } else {
            image::Rgb([0, 0, 255])
        }
    })
    .save(&path)
    .unwrap();
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.);
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    v.session = Ok(Some(session::Session::synthetic_paths(
        std::iter::repeat_n(path, 4),
    )));
    v.gallery.visible = true;
    let size = egui::vec2(1024., 256.);
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut loaded = 0;
    let mut crops = 0;
    while loaded < 4 {
        let out = draw_at(&ctx, &mut v, &[], size);
        for (_, delta) in out.uploads() {
            match delta.image.resolution() {
                [368, 184] => loaded += 1,
                [92, 92] => {
                    let egui::ImageData::Color(image) = &delta.image;
                    assert!(
                        image
                            .pixels()
                            .iter()
                            .all(|&pixel| pixel == Color32::from_rgb(128, 128, 0))
                    );
                    crops += 1;
                }
                _ => {}
            }
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(crops, 3);
    let strip = filmstrip(&draw_at(&ctx, &mut v, &[Key::F6], size));
    assert_eq!(strip.len(), 3);
    assert_eq!(strip[2].1.right() - strip[0].1.left(), 94.);
}

#[test]
fn restored_image_invalidates_the_filmstrip_on_change_or_failure() {
    check_restored_crops(false);
}

#[test]
fn restored_gallery_invalidates_offscreen_copies_after_one_thumbnail_reload() {
    check_restored_crops(true);
}

fn check_restored_crops(gallery: bool) {
    for (deleted, unrelated) in [(false, false), (true, false), (false, true), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.bmp");
        image::RgbImage::new(47, 47).save(&path).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let third = if unrelated {
            let other = dir.path().join("other.bmp");
            image::RgbImage::new(51, 51).save(&other).unwrap();
            other
        } else {
            path.clone()
        };
        v.session = Ok(Some(session::Session::synthetic_paths(
            [path.clone(), path.clone(), third].into_iter(),
        )));
        v.gallery.visible = true;
        let deadline = Instant::now() + Duration::from_secs(3);
        while v.gallery.filmstrip(current(&v)).len() < 3 {
            draw_at(&ctx, &mut v, &[], egui::vec2(768., 256.));
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        if gallery {
            gallery_page(&ctx, &mut v, 0.);
        } else {
            draw(&ctx, &mut v, &[Key::Enter]);
            wait_until(&ctx, &mut v, |v| v.loader.showing_image());
        }
        let originals = v.gallery.filmstrip(current(&v));
        assert_eq!(originals.len(), 3);
        shortcut(&ctx, &mut v, command(), Key::T);
        if deleted {
            std::fs::remove_file(&path).unwrap();
        } else {
            image::RgbImage::new(48, 48).save(&path).unwrap();
        }
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        if gallery {
            let deadline = Instant::now() + Duration::from_secs(3);
            while v.gallery.draining() {
                gallery_page(&ctx, &mut v, 0.);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
        } else {
            wait_until(&ctx, &mut v, |v| {
                v.loader.showing_image() || v.loader.showing_error()
            });
        }
        let restored = v.gallery.filmstrip(current(&v));
        assert_eq!(
            restored.iter().filter(|id| originals.contains(id)).count(),
            usize::from(unrelated)
        );
        assert_eq!(
            restored.len(),
            usize::from(unrelated) + usize::from(gallery && !deleted)
        );
    }
}

#[test]
fn visible_gallery_can_reclaim_another_windows_inactive_filmstrip() {
    let dir = tempfile::tempdir().unwrap();
    let small = dir.path().join("small.bmp");
    let large = dir.path().join("large.bmp");
    image::RgbImage::new(47, 47).save(&small).unwrap();
    image::RgbaImage::new(256, 256).save(&large).unwrap();
    let ctx = egui::Context::default();
    let config = ViewerConfig {
        budget: memory::Budget::new(1 << 20),
        store: None,
        alpha: false,
        prefetch: [0; 2],
    };
    let mut a = config.viewer(&ctx, egui::ViewportId::ROOT);
    a.session = Ok(Some(session::Session::single_file(small)));
    a.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut a, 47);
    shortcut(&ctx, &mut a, command(), Key::T);
    draw(&ctx, &mut a, &[]);
    assert!(config.budget.reserve(1 << 20).is_none());
    let mut b = config.viewer(&ctx, egui::ViewportId::ROOT);
    b.session = Ok(Some(session::Session::single_file(large)));
    b.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut b, 256);
}

#[test]
fn appearance_keeps_tab_labels_and_editor_actions_legible() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        shortcut(&ctx, &mut v, command(), Key::T);
        let size = egui::vec2(512., 256.);
        draw(&ctx, &mut v, &[Key::F6, Key::Home]);
        let panel = draw_at(&ctx, &mut v, &[], size);
        panel.assert_contrast(theme, &["New tab", "Selection"]);
        draw(&ctx, &mut v, &[Key::Home, Key::F2]);
        // Let the modal center before comparing the focus rectangle to its outline.
        draw_at(&ctx, &mut v, &[], size);
        let edit = draw_at(&ctx, &mut v, &[], size);
        super::settings::assert_field_focus(&ctx, &edit);
        edit.assert_contrast(theme, &["Edit tab", "Close tab", "Save", "Cancel"]);
        use super::settings::button_fill;
        let palette = crate::menu::classic::Colors::new(theme == egui::Theme::Dark);
        assert_eq!(button_fill(&edit, "Cancel"), palette.surface);
        assert_ne!(button_fill(&edit, "Save"), palette.blue);
        let cancel = label(&edit, "Cancel").unwrap().center();
        panel_frame(
            &ctx,
            &mut v,
            2.,
            vec![Event::Text("Edited".into()), Event::PointerMoved(cancel)],
        );
        let edited = draw_at(&ctx, &mut v, &[], size);
        assert_eq!(button_fill(&edited, "Save"), palette.blue);
        assert_ne!(button_fill(&edited, "Cancel"), palette.blue);
        assert_ne!(button_fill(&edited, "Cancel"), palette.surface);
        edited.assert_contrast(theme, &["Cancel"]);
        edited.assert_contrast(egui::Theme::Dark, &["Save"]);
    }
}

#[test]
fn pending_picker_pauses_tab_commands_only_in_its_window() {
    for action in [
        empty::Action::File,
        empty::Action::Folder(Depth::Shallow.into()),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw_at(&ctx, &mut v, &[Key::G], egui::vec2(800., 600.));
        shortcut(&ctx, &mut v, command(), Key::T);
        let before = panel_frame(&ctx, &mut v, 1., vec![]);
        assert_eq!(dots(&before).len(), 2);
        let first = dots(&before)[0].center;
        let (finish, result) = std::sync::mpsc::channel();
        v.picker.update(&ctx, Some(action), |_| {
            std::future::poll_fn(move |_| match result.try_recv() {
                Ok(paths) => std::task::Poll::Ready(paths),
                Err(_) => std::task::Poll::Pending,
            })
        });
        panel_frame(
            &ctx,
            &mut v,
            1.1,
            vec![Event::PointerMoved(first), mouse(first, true)],
        );
        let released = panel_frame(&ctx, &mut v, 1.2, vec![mouse(first, false)]);
        assert!(label(&released, "Open File").is_some());
        for (modifiers, key) in [
            (Modifiers::CTRL, Key::Tab),
            (Modifiers::CTRL | Modifiers::SHIFT, Key::Tab),
            (command(), Key::T),
            (command(), Key::W),
            (command(), Key::K),
            (Modifiers::NONE, Key::F6),
        ] {
            let frame = shortcut(&ctx, &mut v, modifiers, key);
            assert!(!closed(&frame));
            assert!(!v.saved_open());
            assert!(label(&frame, "Open File").is_some(), "{key:?}");
            assert!(label(&frame, "Untitled").is_none());
        }
        let other_ctx = egui::Context::default();
        let mut other = viewer(&other_ctx, None);
        draw(&other_ctx, &mut other, &[Key::G]);
        let opened = shortcut(&other_ctx, &mut other, command(), Key::T);
        assert!(label(&opened, "Open File").is_some());

        finish.send(None).unwrap();
        panel_frame(&ctx, &mut v, 2., vec![Event::PointerGone]);
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        assert!(v.gallery.visible);
        let resumed = panel_frame(&ctx, &mut v, 2.1, vec![]);
        assert_eq!(dots(&resumed).len(), 2);
    }
}

#[test]
fn moving_an_inactive_tab_keeps_the_current_collection_and_changes_the_cycle() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, command(), Key::T);
    let shown = draw_at(&ctx, &mut v, &[Key::F6], egui::vec2(512., 320.));
    let from = label(&shown, "Selection").unwrap().center();
    let to = dots(&shown)[2].center;
    panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(from), mouse(from, true)],
    );
    panel_frame(&ctx, &mut v, 1.1, vec![Event::PointerMoved(to)]);
    // A later pointer move in the same frame must not change the drop.
    panel_frame(
        &ctx,
        &mut v,
        1.2,
        vec![mouse(to, false), Event::PointerMoved(from)],
    );
    assert!(matches!(v.session, Ok(None)));
    let dropped = panel_frame(&ctx, &mut v, 1.3, vec![]);
    assert!(
        label(&dropped, "Selection").unwrap().center().y
            > label(&dropped, "Untitled").unwrap().center().y
    );
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).len(), 4);
}

#[test]
fn dragging_a_dot_preserves_the_grab_point_and_opens_a_gap_before_release() {
    for reduced in [false, true] {
        let ctx = egui::Context::default();
        if reduced {
            ctx.global_style_mut(|s| s.animation_time = 0.);
        }
        let mut v = viewer(&ctx, None);
        shortcut(&ctx, &mut v, command(), Key::T);
        let resting = draw_at(&ctx, &mut v, &[], egui::vec2(512., 360.));
        let top = dots(&resting)[0].center;
        let bottom = dots(&resting)[1].center;
        let from = bottom + egui::vec2(0., 3.);
        let to = top + egui::vec2(0., 11.);
        panel_frame(
            &ctx,
            &mut v,
            1.,
            vec![Event::PointerMoved(from), mouse(from, true)],
        );
        let lift = panel_frame(&ctx, &mut v, 1.01, vec![Event::PointerMoved(to)]);
        assert!(
            dots(&lift)
                .iter()
                .any(|dot| (dot.center.y - top.y - 8.).abs() < 0.1)
        );
        let preview = panel_frame(&ctx, &mut v, 1.08, vec![]);
        let neighbor = label(&preview, "Selection").unwrap().center().y;
        if reduced {
            assert!((neighbor - bottom.y).abs() < 2.);
        } else {
            assert!(neighbor > top.y && neighbor < bottom.y + 6.);
        }
        panel_frame(&ctx, &mut v, 1.4, vec![mouse(to, false)]);
        let settled = panel_frame(&ctx, &mut v, 1.8, vec![]);
        assert!((label(&settled, "Selection").unwrap().center().y - bottom.y).abs() < 2.);
        assert!(matches!(v.session, Ok(None)));
    }
}

#[test]
fn edge_scrolling_reaches_both_ends_with_one_visible_tab() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.tab_dots = pureviewer::preferences::TabDots::AutoHide;
    for _ in 0..4 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    let size = egui::vec2(180., 96.);
    let shown = draw_at(&ctx, &mut v, &[Key::F6, Key::Home], size);
    let from = label(&shown, "Selection").unwrap().center();
    let down = from + egui::vec2(0., 15.);
    panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(from), mouse(from, true)],
    );
    for step in 0..20 {
        panel_frame(
            &ctx,
            &mut v,
            1.1 + step as f64 * 0.1,
            vec![Event::PointerMoved(down)],
        );
    }
    panel_frame(&ctx, &mut v, 3.2, vec![mouse(down, false)]);
    let last = draw_at(&ctx, &mut v, &[Key::F6, Key::End, Key::ArrowUp], size);
    assert!(label(&last, "Selection").is_some());
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(current(&v).len(), 4);
    let shown = draw_at(&ctx, &mut v, &[], size);
    let from = label(&shown, "Selection").unwrap().center();
    let up = from - egui::vec2(0., 15.);
    panel_frame(
        &ctx,
        &mut v,
        4.,
        vec![Event::PointerMoved(from), mouse(from, true)],
    );
    for step in 0..20 {
        panel_frame(
            &ctx,
            &mut v,
            4.1 + step as f64 * 0.1,
            vec![Event::PointerMoved(up)],
        );
    }
    panel_frame(&ctx, &mut v, 6.2, vec![mouse(up, false)]);
    draw_at(&ctx, &mut v, &[Key::F6], size);
    assert!(label(&draw_at(&ctx, &mut v, &[Key::Home], size), "Selection").is_some());
}

#[test]
fn cancelling_a_tab_drag_restores_the_original_order() {
    for cancel in [
        Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        Event::PointerGone,
        Event::WindowFocused(false),
        Event::PointerMoved(egui::pos2(480., 100.)),
    ] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        v.tab_dots = pureviewer::preferences::TabDots::Always;
        shortcut(&ctx, &mut v, command(), Key::T);
        let size = egui::vec2(512., 360.);
        let shown = draw_at(&ctx, &mut v, &[Key::F6], size);
        let from = dots(&shown)[0].center;
        let to = dots(&shown)[1].center;
        panel_frame(
            &ctx,
            &mut v,
            1.,
            vec![Event::PointerMoved(from), mouse(from, true)],
        );
        panel_frame(&ctx, &mut v, 1.1, vec![Event::PointerMoved(to)]);
        let release = if let Event::PointerMoved(p) = cancel {
            p
        } else {
            to
        };
        panel_frame(&ctx, &mut v, 1.2, vec![cancel.clone()]);
        panel_frame(
            &ctx,
            &mut v,
            1.3,
            vec![Event::PointerMoved(release), mouse(release, false)],
        );
        let shown = draw_at(&ctx, &mut v, &[Key::F6], size);
        assert!(
            label(&shown, "Selection").unwrap().center().y
                < label(&shown, "Untitled").unwrap().center().y,
            "{cancel:?}"
        );
        assert!(matches!(v.session, Ok(None)));
    }
}

#[test]
fn release_outside_the_expanding_tab_strip_cancels_the_drag() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    let resting = draw_at(&ctx, &mut v, &[], egui::vec2(512., 300.));
    let from = dots(&resting)[0].center;
    let to = egui::pos2(240., dots(&resting)[1].center.y);
    panel_frame(
        &ctx,
        &mut v,
        1.,
        vec![Event::PointerMoved(from), mouse(from, true)],
    );
    panel_frame(&ctx, &mut v, 1.02, vec![Event::PointerMoved(to)]);
    let release = panel_frame(&ctx, &mut v, 1.04, vec![mouse(to, false)]);
    assert!(release.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Circle(c) if c.radius==4.5 && s.clip_rect.right()<to.x)
    ));
    let settled = panel_frame(&ctx, &mut v, 1.4, vec![]);
    assert!(
        label(&settled, "Selection").unwrap().center().y
            < label(&settled, "Untitled").unwrap().center().y
    );
}

#[test]
fn a_displaced_dot_keeps_clicks_and_drags_during_expansion() {
    for (hover, movement) in [(false, 8.), (true, 8.), (true, 2.)] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.tab_dots = pureviewer::preferences::TabDots::Always;
        shortcut(&ctx, &mut v, command(), Key::T);
        shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
        let size = egui::vec2(180., 96.);
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::Slash], size);
        let resting = panel_frame(&ctx, &mut v, 1., vec![]);
        let from = dots(&resting)[0].center;
        if hover {
            panel_frame(&ctx, &mut v, 1.08, vec![Event::PointerMoved(from)]);
        }
        panel_frame(
            &ctx,
            &mut v,
            1.1,
            vec![Event::PointerMoved(from), mouse(from, true)],
        );
        let to = from - egui::vec2(0., movement);
        if movement == 2. {
            panel_frame(
                &ctx,
                &mut v,
                1.12,
                vec![Event::PointerMoved(to), mouse(to, false)],
            );
            assert!(
                v.gallery.visible,
                "a click on the active dot opened a new tab"
            );
            continue;
        }
        let lifted = panel_frame(&ctx, &mut v, 1.12, vec![Event::PointerMoved(to)]);
        assert!(
            (dots(&lifted)[0].center.y - to.y).abs() < 0.1,
            "{hover:?} {from:?} {:?}",
            dots(&lifted)[0].center
        );
    }
}

#[test]
fn customized_shortcuts_reload_on_focus_during_tab_rename() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(
        &ctx,
        Some(pureviewer::preferences::Store::new(path.clone())),
    );
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::F6, Key::F2]);
    let edit = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(label(&edit, "Edit tab").is_some());
    std::fs::write(&path, "[shortcuts]\ntoggle_gallery = ['B']").unwrap();
    panel_frame(&ctx, &mut v, 2., vec![Event::WindowFocused(true)]);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[]);
    assert!(v.gallery.visible);
    draw(&ctx, &mut v, &[Key::B]);
    assert!(!v.gallery.visible);
}

#[test]
fn saved_tab_shortcuts_replace_defaults_in_image_gallery_and_empty_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nnext_tab = ['N']\nprevious_tab = ['P']\nclose_tab = ['W']\n",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, Modifiers::CTRL, Key::Tab);
    assert_eq!(v.active_tab(), 2);
    shortcut(&ctx, &mut v, Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    assert_eq!(v.active_tab(), 2);
    shortcut(&ctx, &mut v, command(), Key::W);
    assert_eq!(v.tab_count(), 3);

    draw(&ctx, &mut v, &[Key::N]);
    assert_eq!(v.active_tab(), 0);
    draw(&ctx, &mut v, &[Key::P]);
    assert_eq!(v.active_tab(), 2);
    draw(&ctx, &mut v, &[Key::N]);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    assert!(ctx.text_edit_focused());
    draw(&ctx, &mut v, &[Key::N, Key::P, Key::W]);
    assert_eq!((v.active_tab(), v.tab_count()), (0, 3));
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::W]);
    assert_eq!((v.active_tab(), v.tab_count()), (0, 2));
}

#[test]
fn numbered_tab_shortcuts_follow_the_current_order_and_nine_selects_the_last() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    shortcut(&ctx, &mut v, command(), Key::T);
    shortcut(&ctx, &mut v, tab_modifier(), Key::Num1);
    assert!(v.gallery.visible);
    shortcut(&ctx, &mut v, tab_modifier(), Key::Num3);
    assert_eq!(v.active_tab(), 0);
    shortcut(&ctx, &mut v, tab_modifier(), Key::Num9);
    assert_eq!(v.active_tab(), 1);
    v.apply_tab_command(&ctx, crate::tabs::Command::Move(0, 1));
    shortcut(&ctx, &mut v, tab_modifier(), Key::Num2);
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).index(), 3);

    for _ in 2..10 {
        shortcut(&ctx, &mut v, command(), Key::T);
    }
    for (index, key) in [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
    ]
    .into_iter()
    .enumerate()
    {
        shortcut(&ctx, &mut v, tab_modifier(), key);
        assert_eq!(v.active_tab(), index);
    }
    shortcut(&ctx, &mut v, tab_modifier(), Key::Num9);
    assert_eq!(v.active_tab(), 9);
}

#[test]
fn first_tab_shortcut_never_changes_zoom_even_after_reassignment() {
    for bindings in ["", "[shortcuts]\ntab_1 = ['B']"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.toml");
        std::fs::write(&path, bindings).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
        v.session = Ok(Some(session::Session::single_file(
            "tests/images/red.png".into(),
        )));
        wait_until(&ctx, &mut v, |v| v.loader.showing_image());
        let size =
            |out: &egui::FullOutput| preview::displayed_mesh(out).unwrap().calc_bounds().size();
        let fit = size(&draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.)));
        assert_eq!(
            size(&shortcut(&ctx, &mut v, tab_modifier(), Key::Num1)),
            fit
        );
        assert_ne!(
            size(&shortcut(&ctx, &mut v, Modifiers::NONE, Key::Num1)),
            fit
        );
    }
}

#[test]
fn reopen_closed_tabs_returns_to_their_slots_in_reverse_close_order() {
    use crate::tabs::Command::*;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let reopen = |v: &mut Viewer| {
        shortcut(&ctx, v, command() | Modifiers::SHIFT, Key::T);
    };
    for (i, title) in ["First", "Second", "Third"].into_iter().enumerate() {
        shortcut(&ctx, &mut v, command(), Key::T);
        v.apply_tab_command(&ctx, Customize(i + 1, title.into(), egui::Color32::RED));
    }
    v.apply_tab_command(&ctx, CloseAt(1));
    shortcut(&ctx, &mut v, command(), Key::W);
    assert_eq!(v.tab_count(), 2);
    reopen(&mut v);
    assert_eq!((v.tab_count(), v.active_tab()), (3, 2));
    assert_eq!(v.tab_title(2), "Third");
    reopen(&mut v);
    assert_eq!(v.active_tab(), 1);
    assert_eq!(
        [1, 2, 3].map(|i| v.tab_title(i)),
        ["First", "Second", "Third"]
    );
    reopen(&mut v);
    assert_eq!((v.tab_count(), v.active_tab()), (4, 1));
}

#[test]
fn reopen_closed_folder_refreshes_files_and_restores_the_filtered_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let add = |name| std::fs::copy("tests/images/red.png", dir.path().join(name)).unwrap();
    add("bird2.png");
    add("bird3.png");
    add("cloud.png");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(
        &ctx,
        OpenPaths::new(dir.path().into(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
    );
    wait_until(&ctx, &mut v, |v| {
        !v.receiving() && matches!(&v.session, Ok(Some(s)) if s.len()==3)
    });
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "bird");
    wait_until(&ctx, &mut v, |v| current(v).matches().len() == 2);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(current(&v).current(), dir.path().join("bird3.png"));
    shortcut(&ctx, &mut v, command(), Key::T);
    v.apply_tab_command(&ctx, crate::tabs::Command::CloseAt(0));
    add("bird1.png");
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    wait_until(&ctx, &mut v, |v| !v.receiving());
    assert!(v.gallery.visible);
    wait_until(
        &ctx,
        &mut v,
        |v| matches!(&v.session, Ok(Some(s)) if s.len()==4 && s.matches().len()==3 && !s.searching()),
    );
    assert_eq!(current(&v).sort(), Sort::Name);
    assert_eq!(current(&v).current(), dir.path().join("bird3.png"));
}

#[test]
fn reopen_closed_image_keeps_its_rotation_and_zoom() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(768, 640).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.replace_collection(&ctx, OpenPaths::new(path, vec![], Depth::Shallow));
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    draw(&ctx, &mut v, &[Key::R, Key::Num1, Key::Plus]);
    let size = |v: &mut Viewer| {
        preview::displayed_mesh(&draw_at(&ctx, v, &[], egui::vec2(512., 256.)))
            .unwrap()
            .calc_bounds()
            .size()
    };
    let before = size(&mut v);
    assert_eq!(before, egui::vec2(800., 960.));
    shortcut(&ctx, &mut v, command(), Key::W);
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    wait_until(&ctx, &mut v, |v| v.loader.showing_image());
    assert_eq!(size(&mut v), before);
}

#[test]
fn reopen_closed_gallery_keeps_partial_scroll() {
    let dir = tempfile::tempdir().unwrap();
    let earlier = dir.path().join("earlier.png");
    std::fs::copy("tests/images/red.png", &earlier).unwrap();
    let photo = std::path::PathBuf::from("tests/images/red.png");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.replace_collection(
        &ctx,
        OpenPaths::new(
            dir.path().into(),
            vec![photo.clone(), "tests/images/corners-rotate.png".into()],
            Depth::Shallow,
        )
        .for_gallery(true),
    );
    wait_until(&ctx, &mut v, |v| !v.receiving());
    let size = egui::vec2(256., 256.);
    draw_at(&ctx, &mut v, &[Key::ArrowDown], size);
    assert_eq!(current(&v).current(), photo);
    let scrolled = outline(&gallery_page(&ctx, &mut v, -0.25));
    assert!(scrolled.height() < 240., "{scrolled:?}");
    shortcut(&ctx, &mut v, command(), Key::W);
    std::fs::remove_file(earlier).unwrap();
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    let start = Instant::now();
    while v.receiving() {
        draw_at(&ctx, &mut v, &[], size);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    assert_eq!(current(&v).current(), photo);
    assert_eq!(outline(&draw_at(&ctx, &mut v, &[], size)), scrolled);
}

#[test]
fn reopen_closed_folder_reports_a_missing_selected_image() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone.png");
    let kept = dir.path().join("kept.png");
    for path in [&gone, &kept] {
        std::fs::copy("tests/images/red.png", path).unwrap();
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.replace_collection(
        &ctx,
        OpenPaths::new(dir.path().into(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
    );
    wait_until(&ctx, &mut v, |v| {
        !v.receiving() && matches!(&v.session,Ok(Some(s)) if s.len()==2)
    });
    assert_eq!(current(&v).current(), gone);
    shortcut(&ctx, &mut v, command(), Key::W);
    std::fs::remove_file(gone).unwrap();
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    wait_until(&ctx, &mut v, |v| {
        !v.receiving() && matches!(&v.session,Ok(Some(s)) if s.len()==1)
    });
    assert_eq!(current(&v).current(), kept);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Could not restore gone.png"))));
}

#[test]
fn reopen_closed_tab_history_is_bounded_and_local_to_the_window() {
    use crate::tabs::Command::*;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for i in 0..11 {
        v.apply_tab_command(&ctx, New);
        v.apply_tab_command(&ctx, Customize(1, i.to_string(), egui::Color32::BLUE));
        v.apply_tab_command(&ctx, Close);
    }
    let mut other = viewer(&ctx, None);
    other.apply_tab_command(&ctx, Reopen);
    assert_eq!(other.tab_count(), 1);
    for i in (1..=10).rev() {
        v.apply_tab_command(&ctx, Reopen);
        assert_eq!(v.tab_title(v.active_tab()), i.to_string());
    }
    v.apply_tab_command(&ctx, Reopen);
    assert_eq!(v.tab_count(), 11);
}

#[test]
fn remapped_reopen_closed_tab_ignores_search_dialogs_and_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nreopen_closed_tab = ['B']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    for _ in 0..2 {
        shortcut(&ctx, &mut v, command(), Key::T);
        shortcut(&ctx, &mut v, command(), Key::W);
    }
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    assert_eq!(v.tab_count(), 1);
    shortcut(&ctx, &mut v, command(), Key::Comma);
    draw(&ctx, &mut v, &[Key::B]);
    assert!(v.settings.is_some());
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[Key::Slash]);
    assert!(ctx.text_edit_focused());
    draw(&ctx, &mut v, &[Key::B]);
    assert_eq!(v.tab_count(), 1);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    let events = [false, true, true]
        .into_iter()
        .map(|repeat| Event::Key {
            key: Key::B,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat,
            physical_key: None,
        })
        .collect();
    ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert_eq!(v.tab_count(), 2);
}

#[test]
fn reopen_closed_tab_skips_completed_and_empty_standard_input() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for stream in [&b"tests/images/red.png\n"[..], &b""[..]] {
        v.apply_tab_command(&ctx, crate::tabs::Command::New);
        v.stdin = Some(crate::path_stream::PathStream::start(
            &ctx,
            b'\n',
            move || stream,
        ));
        wait_until(&ctx, &mut v, |v| !v.receiving());
        v.apply_tab_command(&ctx, crate::tabs::Command::Close);
        shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
        assert_eq!(v.tab_count(), 1);
    }
}

#[test]
fn reopen_closed_selection_reports_a_missing_source_hidden_by_search() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("album");
    std::fs::create_dir(&folder).unwrap();
    let kept = dir.path().join("bird.png");
    std::fs::copy("tests/images/red.png", &kept).unwrap();
    std::fs::copy("tests/images/red.png", folder.join("cloud.png")).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    shortcut(&ctx, &mut v, command(), Key::T);
    v.replace_collection(
        &ctx,
        OpenPaths::new(kept.clone(), vec![folder.clone()], Depth::Shallow).for_gallery(true),
    );
    wait_until(&ctx, &mut v, |v| !v.receiving());
    draw(&ctx, &mut v, &[Key::Slash]);
    type_text(&ctx, &mut v, "bird");
    wait_until(&ctx, &mut v, |v| current(v).matches().len() == 1);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    shortcut(&ctx, &mut v, command(), Key::W);
    std::fs::remove_dir_all(folder).unwrap();
    shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
    wait_until(&ctx, &mut v, |v| {
        !v.receiving() && matches!(&v.session,Ok(Some(s)) if s.matches().len()==1 && !s.searching())
    });
    assert_eq!(current(&v).current(), kept);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Could not restore album"))));
}

fn click_reopen(ctx: &egui::Context, v: &mut Viewer) {
    let mut frame = |events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024., 768.),
            )),
            events,
            ..Default::default()
        };
        ctx.test_ui(input, |ui| v.draw(ui, None))
    };
    let pos = egui::pos2(200., 100.);
    let secondary = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    };
    frame(vec![Event::PointerMoved(pos), secondary(true)]);
    frame(vec![secondary(false)]);
    let menu = frame(vec![]);
    let open = label(&menu, "Open").expect("visible Open menu").center();
    frame(vec![Event::PointerMoved(open), mouse(open, true)]);
    frame(vec![mouse(open, false)]);
    frame(vec![]);
    let submenu = frame(vec![]);
    let reopen = label(&submenu, "Reopen Closed Tab")
        .expect("visible Reopen Closed Tab row")
        .center();
    frame(vec![Event::PointerMoved(reopen), mouse(reopen, true)]);
    frame(vec![mouse(reopen, false)]);
}

#[test]
fn pending_native_picker_blocks_reopen_from_gallery_context_menu() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.png");
    let closed = dir.path().join("closed.png");
    let picked_folder = dir.path().join("picked");
    std::fs::create_dir(&picked_folder).unwrap();
    let picked = picked_folder.join("picked.png");
    for path in [&original, &closed, &picked] {
        std::fs::copy("tests/images/red.png", path).unwrap();
    }
    for (action, selected) in [
        (empty::Action::File, Some(picked.clone())),
        (empty::Action::File, None),
        (
            empty::Action::Folder(Depth::Shallow.into()),
            Some(picked_folder.clone()),
        ),
        (empty::Action::Folder(Depth::Shallow.into()), None),
    ] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        v.replace_collection(
            &ctx,
            OpenPaths::new(original.clone(), vec![], Depth::Shallow),
        );
        wait_until(&ctx, &mut v, |v| v.loader.showing_image());
        draw(&ctx, &mut v, &[Key::G]);
        shortcut(&ctx, &mut v, command(), Key::T);
        v.replace_collection(&ctx, OpenPaths::new(closed.clone(), vec![], Depth::Shallow));
        wait_until(&ctx, &mut v, |v| v.loader.showing_image());
        shortcut(&ctx, &mut v, command(), Key::W);
        assert!(v.can_reopen_tab());
        assert_eq!(current(&v).current(), original);
        assert!(v.gallery.visible);

        let (finish, result) = std::sync::mpsc::channel();
        v.picker.update(&ctx, Some(action), |_| {
            std::future::poll_fn(move |_| match result.try_recv() {
                Ok(paths) => std::task::Poll::Ready(paths),
                Err(_) => std::task::Poll::Pending,
            })
        });
        shortcut(&ctx, &mut v, command() | Modifiers::SHIFT, Key::T);
        assert_eq!((v.tab_count(), v.active_tab()), (1, 0));
        click_reopen(&ctx, &mut v);
        assert!(v.menu.is_open(), "disabled row should leave the menu open");
        draw(&ctx, &mut v, &[Key::Escape]);
        draw(&ctx, &mut v, &[Key::Escape]);

        // A native menu can return a command captured before the picker opened.
        v.apply_tab_command(&ctx, crate::tabs::Command::Reopen);
        assert_eq!((v.tab_count(), v.active_tab()), (1, 0));
        assert!(v.picker.is_open());
        let expected = if selected.is_some() {
            &picked
        } else {
            &original
        };
        finish.send(selected.map(|path| vec![path])).unwrap();
        wait_until(&ctx, &mut v, |v| {
            !v.picker.is_open()
                && v.opening.started_at().is_none()
                && matches!(v.session, Ok(Some(_)))
        });
        assert_eq!(current(&v).current(), expected);
        assert_eq!((v.tab_count(), v.active_tab()), (1, 0));
        wait_until(&ctx, &mut v, |v| {
            v.gallery.visible || v.loader.showing_image()
        });
        click_reopen(&ctx, &mut v);
        assert_eq!((v.tab_count(), v.active_tab()), (2, 1));
        wait_until(&ctx, &mut v, |v| matches!(v.session, Ok(Some(_))));
        assert_eq!(current(&v).current(), closed);
    }
}
