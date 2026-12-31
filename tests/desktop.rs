#[test]
fn desktop_entry_opens_one_local_image_without_a_terminal() {
    let entry = std::fs::read_to_string("pureviewer.desktop").unwrap();
    assert!(entry.lines().any(|line| line == "Name=PureViewer"));
    assert!(entry.lines().any(|line| line == "Exec=pureviewer %f"));
    assert!(entry.lines().any(|line| line == "Terminal=false"));
}

#[test]
fn desktop_entry_advertises_the_supported_image_formats() {
    let entry = std::fs::read_to_string("pureviewer.desktop").unwrap();
    let types = entry
        .lines()
        .find_map(|line| line.strip_prefix("MimeType="))
        .unwrap();
    let mut actual: Vec<_> = types.split_terminator(';').collect();
    actual.sort_unstable();
    assert_eq!(
        actual,
        [
            "image/apng",
            "image/bmp",
            "image/gif",
            "image/heic",
            "image/heif",
            "image/jpeg",
            "image/png",
            "image/tiff",
            "image/vnd.microsoft.icon",
            "image/webp"
        ]
    );
}

#[test]
fn desktop_icon_is_a_square_transparent_png() {
    let entry = include_str!("../pureviewer.desktop");
    assert!(entry.lines().any(|line| line == "Icon=pureviewer"));
    let icon = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/pureviewer.png")).unwrap();
    assert_eq!((icon.width(), icon.height()), (512, 512));
    assert_eq!(icon.to_rgba8().get_pixel(0, 0)[3], 0);
}

#[cfg(target_os = "macos")]
#[test]
fn native_menu_preserves_app_commands_and_routes_shortcuts_once() {
    // AppKit menus must be exercised on the main thread.
    let dir = tempfile::tempdir().unwrap();
    let test = dir.path().join("edit-menu");
    assert!(
        std::process::Command::new("clang")
            .args([
                "-fobjc-arc",
                "-DNSApp=PVTestApplication",
                "-framework",
                "AppKit",
                "tests/edit_menu.m",
                "src/edit_menu.m",
                "-o"
            ])
            .arg(&test)
            .status()
            .unwrap()
            .success()
    );
    assert!(std::process::Command::new(test).status().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
fn native_drag_keeps_the_tile_crop_scale_and_grab_point() {
    let dir = tempfile::tempdir().unwrap();
    let test = dir.path().join("file-drag");
    assert!(
        std::process::Command::new("clang")
            .args([
                "-fobjc-arc",
                "-framework",
                "AppKit",
                "-framework",
                "CoreGraphics",
                "tests/file_drag.m",
                "-o",
            ])
            .arg(&test)
            .status()
            .unwrap()
            .success()
    );
    assert!(std::process::Command::new(test).status().unwrap().success());
}

#[test]
fn reduced_linux_launcher_only_omits_heic_associations() {
    let default = include_str!("../pureviewer.desktop");
    let reduced = std::fs::read_to_string("packaging/linux/no-heic/pureviewer.desktop").unwrap();
    assert_eq!(reduced, default.replace("image/heic;image/heif;", ""));
}
