use std::process::Command;

#[test]
fn explicit_help_prints_usage_and_exits() {
    let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("Usage: pureviewer"));
    assert!(help.contains("-r|--recursive"));
}

#[test]
fn invalid_arguments_report_usage() {
    for args in [
        vec!["a", "--help"],
        vec!["--invalid"],
        vec!["-r"],
        vec!["--recursive"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: pureviewer"));
    }
}
