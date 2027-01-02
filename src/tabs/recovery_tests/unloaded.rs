use super::*;
use std::path::Path;

fn previous_window(ctx: &egui::Context, dir: &Path) -> ViewerConfig {
    let config = config(Store::new(dir.join("preferences.toml")));
    let mut v = config.viewer(ctx, egui::ViewportId::ROOT);
    for (i, name) in ["First", "Second", "Third"].into_iter().enumerate() {
        let folder = dir.join(name);
        fs::create_dir(&folder).unwrap();
        fs::copy("tests/images/red.png", folder.join("red.png")).unwrap();
        if i > 0 {
            v.apply_tab_command(ctx, Command::New);
        }
        v.replace_collection(
            ctx,
            OpenPaths::new(folder, vec![], Depth::Shallow).sorted(Some(Sort::Name)),
        );
        settle(ctx, &mut v);
        if i == 2 {
            v.gallery.restore_filter(Some(crate::session::Filter {
                text: "red".into(),
                ..Default::default()
            }));
        }
        if i == 0 {
            v.gallery.visible = false;
        }
    }
    v.apply_tab_command(ctx, Command::Select(1));
    assert!(v.save_recovery());
    config
}

#[test]
fn restored_folders_wait_for_selection_even_across_a_second_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    fs::remove_dir_all(dir.path().join("First")).unwrap();
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    assert_eq!(v.active_tab(), 1);
    assert_eq!(v.tab_row(1).count, Some(1));
    assert_eq!(v.tab_row(0).count, None);
    assert_eq!(v.tab_row(2).count, None);
    for i in [0, 2] {
        let tab = v.tab_details(i);
        assert!(tab.opening.started_at().is_none() && tab.session.is_none());
    }
    v.apply_tab_command(
        &ctx,
        Command::Customize(0, "Offline".into(), egui::Color32::RED),
    );
    v.apply_tab_command(&ctx, Command::Move(0, 2));
    assert!(v.save_recovery());
    drop(v);

    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    assert_eq!(v.active_tab(), 0);
    assert_eq!(v.tab_title(2), "Offline");
    assert_eq!(v.tab_row(2).color, egui::Color32::RED);
    assert_eq!(v.tab_row(2).count, None);
    fs::copy("tests/images/red.png", dir.path().join("Third/new.png")).unwrap();
    v.apply_tab_command(&ctx, Command::Next);
    settle(&ctx, &mut v);
    assert_eq!(v.tab_row(1).count, Some(2));
    let session = v.tab_details(1).session.unwrap();
    assert_eq!(session.sort(), Sort::Name);
    assert_eq!(session.current(), dir.path().join("Third/red.png"));
    assert_eq!(session.matches().len(), 1);
    let id = session.current_occurrence();
    v.apply_tab_command(&ctx, Command::Next);
    settle(&ctx, &mut v);
    assert!(!v.gallery.visible);
    assert!(v.session.is_err());
    v.apply_tab_command(&ctx, Command::Previous);
    settle(&ctx, &mut v);
    assert_eq!(v.tab_details(1).session.unwrap().current_occurrence(), id);
}

#[test]
fn saved_galleries_and_recovery_with_the_switch_off_open_all_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    update::save(&ctx, &mut v, "All three");
    assert_eq!(v.tab_row(0).count, None);
    assert_eq!(v.tab_row(2).count, None);
    let assert_all_tabs_load = |mut v: Viewer| {
        let start = Instant::now();
        assert_eq!(v.active_tab(), 1);
        assert_eq!(v.tab_count(), 3);
        for i in 0..3 {
            assert_ne!(v.tab_row(i).count, None);
            while v.tab_row(i).count != Some(1) {
                ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
                assert!(start.elapsed().as_secs() < 5);
            }
        }
    };
    let mut explicit = config.viewer(&ctx, egui::ViewportId::ROOT);
    explicit.apply_tab_command(&ctx, Command::Saved);
    update::frame(&ctx, &mut explicit, vec![]);
    update::frame(&ctx, &mut explicit, vec![Event::Text("All three".into())]);
    update::key(&ctx, &mut explicit, Key::Enter);
    assert_all_tabs_load(explicit);

    let store = config.store.as_ref().unwrap();
    let on = store.read().unwrap().settings();
    store
        .save_settings(
            on,
            Settings {
                load_restored_tabs_on_selection: false,
                ..on
            },
        )
        .unwrap();
    let mut eager = config.viewer(&ctx, egui::ViewportId::ROOT);
    eager.restore_previous_tabs(&ctx);
    assert_all_tabs_load(eager);
}

#[test]
fn inspecting_unloaded_tabs_in_the_strip_and_manager_waits_for_a_switch() {
    use super::update::{click, frame, key, label};
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let config = previous_window(&ctx, dir.path());
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        ctx.set_theme(theme);
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(820., 542.),
                )),
                ..Default::default()
            },
            |_| {},
        );
        ctx.global_style_mut(|s| s.animation_time = 0.);
        v.restore_previous_tabs(&ctx);
        settle(&ctx, &mut v);
        key(&ctx, &mut v, Key::F6);
        let strip = frame(&ctx, &mut v, vec![]);
        label(&strip, "Unloaded");
        let pos = label(&strip, "First");
        frame(&ctx, &mut v, vec![Event::PointerMoved(pos)]);
        key(&ctx, &mut v, Key::Escape);
        v.apply_tab_command(&ctx, Command::Manager(Some(0)));
        frame(&ctx, &mut v, vec![]);
        let manager = frame(&ctx, &mut v, vec![]);
        label(&manager, "Unloaded");
        assert_eq!(v.active_tab(), 1);
        assert!(v.tab_details(0).opening.started_at().is_none());
        assert_eq!(v.tab_row(0).count, None);
        click(&ctx, &mut v, "Switch to Tab");
        settle(&ctx, &mut v);
        assert_eq!(v.active_tab(), 0);
        assert_eq!(v.tab_row(0).count, Some(1));
        assert_eq!(v.tab_row(2).count, None);
        v.apply_tab_command(&ctx, Command::CloseAt(2));
        assert_eq!(v.tab_count(), 2);
        assert_eq!(v.active_tab(), 0);
    }
}

#[test]
fn restored_search_cannot_hide_a_missing_source() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    fs::remove_dir_all(dir.path().join("Third")).unwrap();
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    assert_eq!(v.tab_row(2).count, None);
    update::key(&ctx, &mut v, Key::F6);
    update::click(&ctx, &mut v, "Third");
    settle(&ctx, &mut v);
    assert_eq!(v.active_tab(), 2);
    update::label(&update::frame(&ctx, &mut v, vec![]), "File not found");
}

#[test]
fn restored_tab_keeps_its_original_folder_title_after_adding_another_folder() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    v.add_to_tab(
        &ctx,
        OpenPaths::new(dir.path().join("Third"), vec![], Depth::Shallow),
    );
    settle(&ctx, &mut v);
    assert_eq!(v.tab_title(1), "Second");
    assert_eq!(v.tab_row(1).count, Some(2));
    v.apply_tab_command(&ctx, Command::Previous);
    settle(&ctx, &mut v);
    assert!(v.save_recovery());
    let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
    reopened.restore_previous_tabs(&ctx);
    assert_eq!(reopened.tab_title(1), "Second");
    reopened.apply_tab_command(&ctx, Command::Next);
    settle(&ctx, &mut reopened);
    assert_eq!(reopened.tab_title(1), "Second");
    assert_eq!(reopened.tab_row(1).count, Some(2));
}

#[test]
fn single_image_selection_title_survives_until_the_first_visit() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let empty = dir.path().join("Empty");
    fs::create_dir(&empty).unwrap();
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    v.replace_collection(
        &ctx,
        OpenPaths::new(
            dir.path().join("Second"),
            vec![empty.clone()],
            Depth::Shallow,
        )
        .for_gallery(true),
    );
    settle(&ctx, &mut v);
    assert_eq!(v.tab_title(1), "red.png");
    v.apply_tab_command(&ctx, Command::Previous);
    settle(&ctx, &mut v);
    assert!(v.save_recovery());
    fs::copy("tests/images/red.png", empty.join("second.png")).unwrap();
    for _ in 0..2 {
        v = config.viewer(&ctx, egui::ViewportId::ROOT);
        v.restore_previous_tabs(&ctx);
        settle(&ctx, &mut v);
        assert_eq!(v.tab_title(1), "red.png");
        assert!(v.save_recovery());
    }
    fs::remove_file(dir.path().join("Second/red.png")).unwrap();
    // Complete discovery in the background, before the next visit resolves
    // the saved selection against the new contents.
    v.apply_tab_command(&ctx, Command::Next);
    v.apply_tab_command(&ctx, Command::Previous);
    let start = Instant::now();
    while v.tab_details(1).opening.started_at().is_some() {
        update::frame(&ctx, &mut v, vec![]);
        assert!(start.elapsed().as_secs() < 5);
    }
    assert_eq!(v.tab_title(1), "second.png");
    assert!(v.save_recovery());
    v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    assert_eq!(v.tab_title(1), "second.png");
    fs::copy("tests/images/red.png", empty.join("third.png")).unwrap();
    v.apply_tab_command(&ctx, Command::Next);
    settle(&ctx, &mut v);
    assert_eq!(v.tab_title(1), "Selection");
}

#[test]
fn a_locked_exit_reports_failure_and_preserves_the_previous_window() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let store = config.store.as_ref().unwrap();
    let saved = store.previous_tabs().unwrap().unwrap();
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    v.apply_tab_command(&ctx, Command::Move(0, 2));
    let lock = fs::File::open(dir.path().join(".preferences.lock")).unwrap();
    lock.lock().unwrap();
    assert_eq!(
        Viewer::save_recovery_on_exit([&v]),
        recovery::RecoveryOutcome::Failed
    );
    assert_eq!(store.previous_tabs().unwrap().unwrap(), saved);
}

#[test]
fn quit_tries_only_the_first_eligible_window_even_if_its_record_is_too_large() {
    use pureviewer::preferences::PreviousTabsWrite;
    use recovery::RecoveryOutcome;

    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let store = config.store.as_ref().unwrap();
    let saved = store.previous_tabs().unwrap().unwrap();
    let empty = config.viewer(&ctx, egui::ViewportId::ROOT);
    assert_eq!(
        Viewer::save_recovery_on_exit([&empty]),
        RecoveryOutcome::NoCandidate
    );
    assert_eq!(store.previous_tabs().unwrap().unwrap(), saved);

    let mut latest = config.viewer(&ctx, egui::ViewportId::ROOT);
    latest.restore_previous_tabs(&ctx);
    latest.apply_tab_command(
        &ctx,
        Command::Customize(0, "x".repeat(1 << 20), egui::Color32::RED),
    );
    let mut older = config.viewer(&ctx, egui::ViewportId::ROOT);
    older.restore_previous_tabs(&ctx);
    older.apply_tab_command(
        &ctx,
        Command::Customize(0, "Older".into(), egui::Color32::RED),
    );

    assert_eq!(
        Viewer::save_recovery_on_exit([&empty, &latest, &older]),
        RecoveryOutcome::Failed
    );
    assert_eq!(store.previous_tabs().unwrap().unwrap(), saved);
    assert_eq!(
        Viewer::save_recovery_on_exit([&empty, &older]),
        RecoveryOutcome::Write(PreviousTabsWrite::Saved)
    );
    assert_ne!(store.previous_tabs().unwrap().unwrap(), saved);
}

#[test]
fn exit_reports_a_settings_change_without_replacing_a_newer_record() {
    use pureviewer::preferences::PreviousTabsWrite;
    use recovery::RecoveryOutcome;

    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let store = config.store.as_ref().unwrap();
    let saved = store.previous_tabs().unwrap().unwrap();
    let mut stale = config.viewer(&ctx, egui::ViewportId::ROOT);
    stale.restore_previous_tabs(&ctx);
    stale.apply_tab_command(&ctx, Command::Move(0, 2));

    let on = store.read().unwrap().settings();
    let off = store
        .save_settings(
            on,
            Settings {
                restore_previous_tabs: false,
                ..on
            },
        )
        .unwrap();
    assert_eq!(
        Viewer::save_recovery_on_exit([&stale]),
        RecoveryOutcome::Write(PreviousTabsWrite::Disabled)
    );
    let current = store.save_settings(off, on).unwrap();
    assert!(store.previous_tabs().unwrap().is_none());
    store
        .save_previous_tabs(current.recovery_generation, &saved)
        .unwrap();
    assert_eq!(
        Viewer::save_recovery_on_exit([&stale]),
        RecoveryOutcome::Write(PreviousTabsWrite::StaleGeneration)
    );
    assert_eq!(store.previous_tabs().unwrap().unwrap(), saved);
}

#[test]
fn jumping_to_the_last_restored_tab_loads_only_that_folder() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = previous_window(&ctx, dir.path());
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.restore_previous_tabs(&ctx);
    settle(&ctx, &mut v);
    assert_eq!(v.tab_row(2).count, None);
    update::modified_key(&ctx, &mut v, Key::Num9, crate::test_ui::tab_modifier());
    settle(&ctx, &mut v);
    assert_eq!(v.active_tab(), 2);
    assert_eq!(v.tab_row(2).count, Some(1));
    assert_eq!(v.tab_row(0).count, None);
}
