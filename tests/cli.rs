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
    assert!(help.contains("--background black|white|checkerboard|transparent|'#RRGGBB'"));
    assert!(help.contains("pureviewer --version"));
    assert!(help.contains("NUL separators"));
    assert!(help.contains("JPEG, PNG"));
    assert_eq!(
        help.contains("HEIC/HEIF"),
        cfg!(any(target_os = "macos", feature = "heic"))
    );
    assert_eq!(
        help.contains("WebM"),
        cfg!(any(target_os = "macos", feature = "video"))
    );
    assert!(help.contains("--sort original|name|folder|newest|oldest|shuffle"));
    assert!(help.contains("filesystem order"));
    assert!(help.contains("sorted batches"));
    assert!(help.contains("image view"));
    assert!(help.contains("shuffle always waits"));
    assert!(help.contains("full input"));
    assert!(help.contains("directory_sort"));
    assert!(help.contains("--include-hidden"));
    assert!(help.contains("--max-depth N"));
    assert!(help.contains("--max-depth 0 favorite.jpg root/"));
    assert!(help.contains("--max-depth 2 root/"));
    assert!(help.contains("-g --sort name --max-depth 2 cats/ favorite.jpg dogs/"));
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
        vec!["--version", "a"],
        vec!["a", "--version"],
        vec!["--invalid"],
        vec!["--background"],
        vec!["--background", "custom", "."],
        vec!["--background", "#123", "."],
        vec!["--background", "#11223344", "."],
        vec!["--background", "white", "--background", "white", "."],
        vec!["--background", "black", "-r"],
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

#[test]
fn max_depth_explains_invalid_values_before_usage() {
    let help = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .arg("--help")
        .output()
        .unwrap();
    for (args, reason) in [
        (vec!["--max-depth", "0"], "requires a path"),
        (vec!["--max-depth=2", "."], "requires a separate number"),
        (
            vec!["--max-depth", "1", ".", "--max-depth", "2"],
            "can only be used once",
        ),
        (vec!["--max-depth", "0", "-"], "cannot be used with stdin"),
        (
            vec!["-0", "--max-depth", "1", "-"],
            "cannot be used with stdin",
        ),
        (vec!["-", "--max-depth", "2"], "cannot be used with stdin"),
        (vec![".", "--max-depth"], "requires a number"),
        (vec![".", "--max-depth", "-g"], "requires a number"),
        (vec![".", "--max-depth", "-0"], "cannot have a minus sign"),
        (vec![".", "--max-depth", "-3"], "cannot have a minus sign"),
        (vec![".", "--max-depth", ""], "expects decimal digits"),
        (vec![".", "--max-depth", "+1"], "expects decimal digits"),
        (vec![".", "--max-depth", "1.2"], "expects decimal digits"),
        (vec![".", "--max-depth", "１"], "expects decimal digits"),
        (vec![".", "--max-depth", "text"], "expects decimal digits"),
        (vec![".", "--max-depth", "4294967296"], "exceeds 4294967295"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            output.stderr,
            [format!("--max-depth {reason}\n").as_bytes(), &help.stdout].concat()
        );
    }
}

#[test]
fn both_command_names_print_the_build_version_without_opening_a_window() {
    let binary = std::path::Path::new(env!("CARGO_BIN_EXE_pureviewer"));
    let dir = tempfile::tempdir().unwrap();
    let alias = dir.path().join("pview");
    std::os::unix::fs::symlink(binary, &alias).unwrap();
    for executable in [binary, alias.as_path()] {
        let output = Command::new(executable).arg("--version").output().unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert_eq!(
            output.stdout,
            format!("pureviewer {}\n", env!("PUREVIEWER_VERSION")).as_bytes()
        );
    }
}
