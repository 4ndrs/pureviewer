#[test]
fn desktop_entry_opens_one_local_image_without_a_terminal() {
    let entry = std::fs::read_to_string("pureviewer.desktop").unwrap();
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
            "image/bmp",
            "image/gif",
            "image/jpeg",
            "image/png",
            "image/tiff",
            "image/vnd.microsoft.icon",
            "image/webp"
        ]
    );
}
