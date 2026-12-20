use pureviewer::preferences::{Background, Store};

#[test]
fn remembered_custom_color_survives_other_background_choices_and_window_updates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    assert_eq!(store.read().unwrap().background, Background::Black);
    store
        .set_background(Background::Custom([38, 89, 190]))
        .unwrap();
    let other = Store::new(path.clone());
    assert_eq!(
        other.read().unwrap().background,
        Background::Custom([38, 89, 190])
    );
    other.set_history(false).unwrap();
    for mode in [
        Background::White,
        Background::Checkerboard,
        Background::Transparent,
        Background::Black,
    ] {
        store.set_background(mode).unwrap();
        let prefs = other.read().unwrap();
        assert_eq!(prefs.background, mode);
        assert_eq!(prefs.background_color, [38, 89, 190]);
        assert!(!prefs.remember_recent_images);
    }
    assert!(std::fs::read_to_string(path).unwrap().contains("#2659BE"));
}

#[test]
fn invalid_background_preferences_never_get_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    for text in [
        r#"background = "gray""#,
        "background = 1",
        "background_color = 'red'",
        "background_color = '#12345678'",
        "background_color = '#+12345'",
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(store.read().is_err());
        assert!(store.set_background(Background::White).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}
