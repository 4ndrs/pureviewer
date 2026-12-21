use pureviewer::preferences::Store;

#[test]
fn keeps_only_the_twenty_most_recent_distinct_paths_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("preferences.toml");
    let store = Store::new(config.clone());
    let generation = store.history().unwrap().generation;
    let paths = (0..21)
        .map(|index| dir.path().join(format!("image {index}.png")))
        .collect::<Vec<_>>();
    for path in &paths {
        store.record_recent(generation, path).unwrap();
    }
    store.record_recent(generation, &paths[1]).unwrap();
    let restarted = Store::new(config).history().unwrap();
    assert!(restarted.enabled);
    assert_eq!(restarted.paths[0], paths[1]);
    assert_eq!(restarted.paths[1], paths[20]);
    assert_eq!(restarted.paths.len(), 20);
    assert!(!restarted.paths.contains(&paths[0]));
}

#[test]
fn disabling_then_enabling_clears_history_and_ignores_an_old_record() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("preferences.toml");
    let other_window = Store::new(config.clone());
    let control = Store::new(config);
    let path = dir.path().join("from another window.png");
    let old = other_window.history().unwrap().generation;
    other_window.record_recent(old, &path).unwrap();

    control.set_history(false).unwrap();
    assert!(!other_window.history().unwrap().enabled);
    other_window.record_recent(old, &path).unwrap();
    control.set_history(true).unwrap();
    other_window.record_recent(old, &path).unwrap();
    let reopened = other_window.history().unwrap();
    assert!(reopened.enabled);
    assert!(reopened.paths.is_empty());

    other_window
        .record_recent(reopened.generation, &path)
        .unwrap();
    assert_eq!(other_window.history().unwrap().paths, [path]);
}

#[test]
fn clearing_a_damaged_history_rejects_delayed_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let file = dir.path().join("old.png");
    let original = store.history().unwrap().generation;
    store.record_recent(original, &file).unwrap();
    let old = store.history().unwrap().generation;
    std::fs::write(dir.path().join("recent-images"), "damaged").unwrap();

    store.clear_history().unwrap();
    store.record_recent(old, &file).unwrap();
    assert!(store.history().unwrap().paths.is_empty());
}

#[test]
fn another_window_cannot_publish_a_delayed_thumbnail_after_clear() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("preferences.toml");
    let display = Store::new(config.clone());
    let control = Store::new(config);
    let path = dir.path().join("image.png");
    let generation = display.history().unwrap().generation;
    display.record_recent(generation, &path).unwrap();

    let (release, delayed) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let path = &path;
        let worker = scope.spawn(move || {
            delayed.recv().unwrap();
            display
                .with_recent_path(generation, path, || panic!("stale thumbnail"))
                .unwrap()
        });
        control.clear_history().unwrap();
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), None);
    });
}
