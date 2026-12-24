use std::process::Command;

#[test]
fn explicit_help_prints_usage_and_exits() {
    let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let short = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("-h")
        .output()
        .unwrap();
    assert_eq!(short, output);
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(
        help.starts_with(
            "Usage: pureviewer [-g|--gallery] [-r|--recursive] [image-or-directory ...]"
        )
    );
    assert!(help.contains("pureviewer [-g|--gallery] [-0] -"));
    assert!(help.lines().count() > 2);
    assert!(!help.contains(r"\n"));
    assert!(help.contains("NUL separators"));
    assert!(help.contains("--sort original|name|newest|oldest|shuffle"));
    assert!(help.contains("filesystem order"));
    assert!(help.contains("sorted batches"));
    assert!(help.contains("image view"));
    assert!(help.contains("shuffle always waits"));
    assert!(help.contains("full input"));
    assert!(help.contains("directory_sort"));
}

#[test]
fn invalid_arguments_report_usage() {
    let help = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("--help")
        .output()
        .unwrap();
    for args in [
        vec!["-h", "a"],
        vec!["--help", "a"],
        vec!["a", "-h"],
        vec!["a", "--help"],
        vec!["--invalid"],
        vec!["--sort"],
        vec!["--sort", "size", "."],
        vec!["-0"],
        vec!["-", "other.png"],
        vec!["other.png", "-"],
        vec!["-r"],
        vec!["-r", "-"],
        vec!["-0", "-", "--recursive"],
        vec!["--recursive", "-0", "-"],
        vec!["--recursive"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, help.stdout);
    }
}
