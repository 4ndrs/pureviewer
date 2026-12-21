use std::process::Command;

#[test]
fn explicit_help_prints_usage_and_exits() {
    let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"Usage: pureviewer [image-or-directory ...]\n"
    );
}

#[test]
fn invalid_arguments_report_usage() {
    for args in [vec!["a", "--help"], vec!["--invalid"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: pureviewer"));
    }
}
