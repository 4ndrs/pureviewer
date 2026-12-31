use pureviewer::preferences::Store;

#[test]
fn missing_file_uses_defaults_without_creating_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let prefs = Store::new(path.clone()).read().unwrap();
    assert!(prefs.remember_recent_images);
    assert_eq!(prefs.thumbnail_size, 256);
    assert_eq!(prefs.memory_budget_mib, 512);
    assert!(!path.exists());
}

#[test]
fn partial_file_defaults_only_missing_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "remember_recent_images = false").unwrap();
    let prefs = Store::new(path).read().unwrap();
    assert!(!prefs.remember_recent_images);
    assert_eq!(prefs.thumbnail_size, 256);
}

#[test]
fn independent_windows_preserve_concurrent_changes_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "other = 1\n").unwrap();
    let running = Store::new(path.clone());
    assert!(running.read().unwrap().remember_recent_images);
    std::thread::scope(|s| {
        s.spawn(|| Store::new(path.clone()).set_history(false).unwrap());
        s.spawn(|| Store::new(path.clone()).set_thumbnail_size(128).unwrap());
    });
    assert!(!running.read().unwrap().remember_recent_images);
    assert_eq!(Store::new(path.clone()).read().unwrap().thumbnail_size, 128);
    assert!(std::fs::read_to_string(path).unwrap().contains("other = 1"));
}

#[test]
fn invalid_preferences_block_writes_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    for text in [
        "[",
        "thumbnail_size = 0",
        "gif_preview_limit = 3",
        "gif_workers = 0",
        "gif_workers = 17",
        "limit_large_gifs = 1",
        "gif_thumbnails = 'unknown'",
        "remember_recent_images = 1",
        "memory_budget_mib = 0",
        "memory_budget_mib = 9223372036854775807",
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(store.read().is_err());
        assert!(store.set_history(true).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
    let impossible = Store::new(path.join("preferences.toml"));
    assert!(impossible.set_history(false).is_err());
}

#[test]
fn disabling_history_stops_other_instances_before_their_next_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let running = Store::new(path.clone());
    let mut count = 0;
    running
        .with_history_enabled(|| {
            count += 1;
            Ok(())
        })
        .unwrap();
    Store::new(path).set_history(false).unwrap();
    running
        .with_history_enabled(|| {
            count += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn only_gallery_sizes_can_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    for size in [128, 192, 256, 320, 384, 512] {
        store.set_thumbnail_size(size).unwrap();
        assert_eq!(store.read().unwrap().thumbnail_size, size);
    }
    for size in [0, 129, u32::MAX] {
        assert!(store.set_thumbnail_size(size).is_err());
    }
    assert_eq!(store.read().unwrap().thumbnail_size, 512);
}

#[test]
fn malformed_file_does_not_leak_contents_or_allow_recording() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "private text").unwrap();
    let store = Store::new(path);
    let error = store
        .with_history_enabled(|| panic!("must not record"))
        .unwrap_err();
    assert!(!error.to_string().contains("private text"));
}

#[test]
fn memory_budget_can_be_increased_and_invalid_values_preserve_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    std::fs::write(&path, "unknown = true\n").unwrap();
    store.set_memory_budget_mib(1024).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(store.read().unwrap().memory_budget_mib, 1024);
    assert!(saved.contains("unknown = true"));
    for value in [0, -1, i64::MAX] {
        assert!(store.set_memory_budget_mib(value).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    }
}

#[test]
fn prefetch_counts_default_to_zero_and_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let defaults = store.read().unwrap();
    assert_eq!(
        (defaults.prefetch_backward, defaults.prefetch_forward),
        (0, 0)
    );
    std::fs::write(&path, "prefetch_forward = 5\n").unwrap();
    let updated = store.read().unwrap();
    assert_eq!(
        (updated.prefetch_backward, updated.prefetch_forward),
        (0, 5)
    );
    std::fs::write(&path, "prefetch_backward = 7\nprefetch_forward = 2\n").unwrap();
    let updated = store.read().unwrap();
    assert_eq!(
        (updated.prefetch_backward, updated.prefetch_forward),
        (7, 2)
    );
    std::fs::write(&path, "prefetch_forward = -1\n").unwrap();
    assert!(store.read().is_err());
}

#[test]
fn show_file_info_defaults_off_and_persists_without_changing_other_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    std::fs::write(&path, "prefetch_forward = 3\n").unwrap();
    assert!(!store.read().unwrap().show_file_info);
    for enabled in [true, false] {
        store.set_show_file_info(enabled).unwrap();
        let preferences = Store::new(path.clone()).read().unwrap();
        assert_eq!(preferences.show_file_info, enabled);
        assert_eq!(preferences.prefetch_forward, 3);
    }
}

#[test]
fn directory_sort_defaults_to_original_and_rejects_bad_values_without_overwriting() {
    use pureviewer::{discovery::Sort, preferences::Store};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert_eq!(store.read().unwrap().directory_sort, Sort::Original);
    for sort in [
        Sort::Shuffle,
        Sort::Oldest,
        Sort::Name,
        Sort::Newest,
        Sort::Original,
    ] {
        store.set_directory_sort(sort).unwrap();
        assert_eq!(store.read().unwrap().directory_sort, sort);
    }
    let invalid = "directory_sort = 'size'";
    std::fs::write(&path, invalid).unwrap();
    assert!(store.read().is_err());
    assert!(store.set_directory_sort(Sort::Name).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), invalid);
}

#[test]
fn gallery_window_size_survives_restart_and_other_windows_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert_eq!(store.read().unwrap().gallery_window_size, None);
    store.set_thumbnail_size(192).unwrap();
    Store::new(path.clone())
        .try_set_gallery_window_size([1357, 816])
        .unwrap();
    store.set_show_file_info(true).unwrap();
    let prefs = Store::new(path).read().unwrap();
    assert_eq!(prefs.gallery_window_size, Some([1357, 816]));
    assert_eq!(prefs.thumbnail_size, 192);
    assert!(prefs.show_file_info);
}

#[test]
fn invalid_gallery_window_sizes_leave_other_preferences_usable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    for invalid in [
        "[0, 100]",
        "[100, -1]",
        "[100]",
        "[100, 200, 300]",
        "false",
        "[100, 4294967296]",
    ] {
        std::fs::write(
            &path,
            format!("gallery_window_size = {invalid}\nthumbnail_size = 192"),
        )
        .unwrap();
        let prefs = store.read().unwrap();
        assert_eq!(prefs.gallery_window_size, None);
        assert_eq!(prefs.thumbnail_size, 192);
        store.try_set_gallery_window_size([780, 640]).unwrap();
        assert!(store.try_set_gallery_window_size([800, 0]).is_err());
        assert_eq!(store.read().unwrap().gallery_window_size, Some([780, 640]));
    }
}

#[test]
fn settings_save_merges_changed_fields_and_preserves_comments_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "# title\nprefetch_forward = 1 # network\nunknown = 3\n",
    )
    .unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    let mut draft = original;
    assert!(original.gallery_frame);
    let mut other = original;
    other.gallery_frame = false;
    store.save_settings(original, other).unwrap();
    draft.forward = 4;
    draft.budget_mib = 1024;
    store.set_thumbnail_size(192).unwrap();
    store.save_settings(original, draft).unwrap();
    let reopened = Store::new(path.clone()).read().unwrap();
    assert_eq!(reopened.thumbnail_size, 192);
    assert!(!reopened.gallery_frame);
    assert_eq!(reopened.prefetch_forward, 4);
    assert_eq!(reopened.memory_budget_mib, 1024);
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("# title\nprefetch_forward = 4 # network\nunknown = 3"));
    assert!(!text.contains("prefetch_backward"));
}

#[test]
fn settings_conflicts_or_invalid_edits_leave_every_field_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    let mut draft = original;
    draft.backward = 1;
    draft.thumbnail_size = 512;
    store.set_thumbnail_size(192).unwrap();
    let saved = std::fs::read(&path).unwrap();
    assert!(store.save_settings(original, draft).is_err());
    draft.thumbnail_size = original.thumbnail_size;
    draft.budget_mib = 0;
    assert!(store.save_settings(original, draft).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    std::fs::write(&path, "broken = [").unwrap();
    assert!(store.save_settings(original, original).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
}

#[test]
fn gallery_spacing_defaults_to_compact_and_merges_only_unchanged_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "thumbnail_size = 192").unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    assert_eq!(original.thumbnail_spacing, 4);
    let mut draft = original;
    draft.thumbnail_spacing = 8;
    store.save_settings(original, draft).unwrap();
    draft.thumbnail_spacing = 16;
    assert!(store.save_settings(original, draft).is_err());
    let reopened = Store::new(path).read().unwrap().settings();
    assert_eq!(reopened.thumbnail_spacing, 8);
    store.save_settings(reopened, draft).unwrap();
    assert_eq!(store.read().unwrap().thumbnail_spacing, 16);
    let saved = draft;
    draft.thumbnail_spacing = 5;
    assert!(store.save_settings(saved, draft).is_err());
}

#[test]
fn image_windows_default_to_gallery_size_until_fit_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert!(!store.read().unwrap().settings().fit_window_to_image);
    std::fs::write(&path, "gallery_window_size = [812, 614]").unwrap();
    let original = store.read().unwrap().settings();
    assert!(!original.fit_window_to_image);
    let mut draft = original;
    draft.fit_window_to_image = true;
    store.save_settings(original, draft).unwrap();
    let reopened = Store::new(path).read().unwrap();
    assert!(reopened.settings().fit_window_to_image);
    assert_eq!(reopened.gallery_window_size, Some([812, 614]));
}

#[test]
fn conflicting_tab_dot_choices_keep_the_first_saved_choice() {
    use pureviewer::preferences::TabDots;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let original = store.read().unwrap().settings();
    assert_eq!(original.tab_dots, TabDots::GalleryAndEmpty);
    let mut first = original;
    first.tab_dots = TabDots::Always;
    store.save_settings(original, first).unwrap();
    let mut second = original;
    second.tab_dots = TabDots::AutoHide;
    assert!(store.save_settings(original, second).is_err());
    assert_eq!(store.read().unwrap().tab_dots, TabDots::Always);
    store.save_settings(first, second).unwrap();
    assert_eq!(store.read().unwrap().tab_dots, TabDots::AutoHide);
}

#[test]
fn appearance_merges_unrelated_edits_and_rejects_competing_choices() {
    use pureviewer::preferences::Appearance;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "other = 1\n").unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    assert_eq!(original.appearance, Appearance::Auto);
    let mut dark = original;
    dark.appearance = Appearance::Dark;
    let mut light = original;
    light.appearance = Appearance::Light;
    store.save_settings(original, light).unwrap();
    assert!(store.save_settings(original, dark).is_err());
    let mut other = original;
    other.forward = 1;
    store.save_settings(original, other).unwrap();
    let saved = Store::new(path.clone()).read().unwrap();
    assert_eq!(saved.appearance, Appearance::Light);
    assert_eq!(saved.prefetch_forward, 1);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("other = 1")
    );
    std::fs::write(&path, "appearance = 'dusk'").unwrap();
    assert!(store.read().is_err());
}

#[test]
fn gif_thumbnails_default_to_still_and_merge_independent_window_edits() {
    use pureviewer::preferences::{GifPreviewLimit, GifThumbnails::*};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert_eq!(store.read().unwrap().gif_thumbnails, Still);
    std::fs::write(&path, "thumbnail_size = 192\nother = 1\n").unwrap();
    let original = store.read().unwrap().settings();
    assert_eq!(original.gif_thumbnails, Still);
    assert_eq!(original.gif_preview_limit, GifPreviewLimit::Four);
    assert_eq!(original.gif_workers, 4);
    let mut other = original;
    other.gif_preview_limit = GifPreviewLimit::Eight;
    other.gif_workers = 16;
    store.save_settings(original, other).unwrap();
    let mut draft = original;
    draft.gif_thumbnails = Visible;
    store.set_thumbnail_size(320).unwrap();
    store.save_settings(original, draft).unwrap();
    draft.gif_thumbnails = Hover;
    assert!(store.save_settings(original, draft).is_err());
    let saved = Store::new(path.clone()).read().unwrap();
    assert_eq!(saved.gif_thumbnails, Visible);
    assert_eq!(saved.gif_preview_limit, GifPreviewLimit::Eight);
    assert_eq!(saved.gif_workers, 16);
    assert_eq!(saved.thumbnail_size, 320);
    assert!(std::fs::read_to_string(path).unwrap().contains("other = 1"));
}

#[test]
fn video_playback_requires_opt_in_and_survives_other_windows_saving() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    assert!(!original.video_playback);
    let mut draft = original;
    draft.video_playback = true;
    store.save_settings(original, draft).unwrap();
    let mut other = original;
    other.forward = 2;
    store.save_settings(original, other).unwrap();
    let restarted = Store::new(path.clone()).read().unwrap();
    assert!(restarted.video_playback);
    assert_eq!(restarted.prefetch_forward, 2);
    std::fs::write(path, "video_playback = 'yes'").unwrap();
    assert!(store.read().is_err());
}

#[test]
fn video_resolution_defaults_to_limited_and_survives_restart_with_playback_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let original = store.read().unwrap().settings();
    assert!(original.limit_video_resolution);
    let mut draft = original;
    draft.limit_video_resolution = false;
    store.save_settings(original, draft).unwrap();
    let restarted = Store::new(path.clone()).read().unwrap();
    assert!(!restarted.video_playback);
    assert!(!restarted.limit_video_resolution);
    std::fs::write(path, "limit_video_resolution = 'no'").unwrap();
    assert!(store.read().is_err());
}

#[test]
fn saved_libmpv_path_is_independent_of_playback_and_picker_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert_eq!(store.read().unwrap().libmpv_path, None);
    std::fs::write(&path, "libmpv_path = '/source build/libmpv.2.dylib'").unwrap();
    let prefs = store.read().unwrap();
    assert_eq!(
        prefs.libmpv_path.as_deref(),
        Some("/source build/libmpv.2.dylib")
    );
    assert!(!prefs.video_playback);
    assert!(!std::fs::read_to_string(path).unwrap().contains("picker"));
}

#[test]
fn library_edits_merge_with_unrelated_preferences_and_reject_stale_choices() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "file_picker_directory = '/images'").unwrap();
    let store = Store::new(path.clone());
    let prefs = store.read().unwrap();
    let settings = prefs.settings();
    let save = |before: Option<&str>, after: Option<&str>| {
        store.save_dialog(
            settings,
            settings,
            &prefs.shortcuts,
            &prefs.shortcuts,
            before,
            after,
        )
    };
    let choice = Some("/trusted/光/libmpv.so.2");
    save(None, choice).unwrap();
    assert!(save(None, Some("/other/library")).is_err());
    let mut edit = settings;
    edit.gallery_frame = !edit.gallery_frame;
    store.save_settings(settings, edit).unwrap();
    let current = store.read().unwrap();
    assert_eq!(current.libmpv_path.as_deref(), choice);
    assert!(!current.video_playback);
    save(choice, None).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(!text.contains("libmpv_path"));
    assert!(text.contains("file_picker_directory = '/images'"));
}
