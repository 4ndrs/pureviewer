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
    assert!(help.contains(
        "pureviewer --version\n\nExamples:\n  pureviewer photo.jpg\n  pureviewer pictures/"
    ));
    assert!(help.contains("pureviewer -rg pictures/"));
    assert!(help.contains("pureviewer - < paths.txt"));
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

fn diagnostic(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_pureviewer"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{args:?}");
    assert!(output.stdout.is_empty());
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(!message.contains("Usage:"), "{args:?}");
    assert!(message.contains("Try: pureviewer "), "{message}");
    assert!(message.ends_with("Run 'pureviewer --help' for more information.\n"));
    message
}

#[test]
fn invalid_arguments_explain_the_problem_and_show_a_correction() {
    for (args, reason, example) in [
        (vec!["-h", "a"], "alone", "--help"),
        (vec!["--help", "a"], "alone", "--help"),
        (vec!["a", "-h"], "alone", "--help"),
        (vec!["a", "--help"], "alone", "--help"),
        (vec!["--version", "a"], "alone", "--version"),
        (vec!["a", "--version"], "alone", "--version"),
        (vec!["--invalid"], "unknown option \"--invalid\"", "."),
        (
            vec!["--background"],
            "requires a color",
            "--background white .",
        ),
        (
            vec!["--background", "custom", "."],
            "invalid background",
            "--background white .",
        ),
        (
            vec!["--background", "#123", "."],
            "invalid background",
            "--background white .",
        ),
        (
            vec!["--background", "#11223344", "."],
            "invalid background",
            "--background white .",
        ),
        (
            vec!["--background", "white", "--background", "white", "."],
            "--background can only be used once",
            "--background white .",
        ),
        (
            vec!["--background", "black", "-r"],
            "requires a path",
            "-r .",
        ),
        (
            vec!["--sort", "name", "--sort", "name", "."],
            "--sort can only be used once",
            "--sort name .",
        ),
        (vec!["-0", "-0", "-"], "-0 can only be used once", "-0 -"),
        (vec!["-0"], "requires stdin", "-0 -"),
        (vec!["-", "other.png"], "stdin", "-"),
        (vec!["other.png", "-"], "stdin", "-"),
        (vec!["-r"], "requires a path", "-r ."),
        (vec!["-r", "-"], "stdin", "-r ."),
        (vec!["-0", "-", "--recursive"], "stdin", "-"),
        (vec!["--recursive", "-0", "-"], "stdin", "-r ."),
        (vec!["--recursive"], "requires a path", "-r ."),
        (vec!["--include-hidden", "-"], "stdin", "--include-hidden ."),
        (
            vec!["--include-hidden"],
            "requires a path",
            "--include-hidden .",
        ),
        (vec!["-g"], "requires input", "-g ."),
        (vec!["--sort", "name"], "requires input", "--sort name ."),
    ] {
        let message = diagnostic(&args);
        assert!(message.contains(reason), "{args:?}: {message}");
        assert!(
            message.contains(&format!("Try: pureviewer {example}\n")),
            "{args:?}: {message}"
        );
    }
}

#[test]
fn sort_errors_list_the_supported_orders() {
    for (args, reason) in [
        (vec!["--sort=name", "."], "requires a separate order"),
        (vec!["--sort"], "--sort requires an order"),
        (vec!["--sort", "size", "."], "invalid sort order \"size\""),
    ] {
        let message = diagnostic(&args);
        assert!(message.contains(reason));
        assert!(message.contains("original, name, folder, newest, oldest, shuffle"));
        assert!(message.contains("Try: pureviewer --sort name .\n"));
    }
}

#[test]
fn max_depth_explains_invalid_values_and_shows_a_valid_limit() {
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
        let message = diagnostic(&args);
        assert!(message.contains(&format!("--max-depth {reason}")));
        assert!(message.contains("Try: pureviewer --max-depth 2 .\n"));
    }
}

#[test]
fn diagnostics_escape_control_characters() {
    for args in [vec!["--bad\n\x1b[2J"], vec!["--sort", "bad\n\x1b[2J", "."]] {
        let message = diagnostic(&args);
        assert!(message.contains(r"bad\n"));
        assert!(!message.contains('\x1b'));
        assert_eq!(message.lines().count(), 3);
    }
}

#[test]
fn both_command_names_use_canonical_help_errors_and_version() {
    let binary = std::path::Path::new(env!("CARGO_BIN_EXE_pureviewer"));
    let dir = tempfile::tempdir().unwrap();
    let alias = dir.path().join("pview");
    std::os::unix::fs::symlink(binary, &alias).unwrap();
    for args in [
        vec!["--help"],
        vec!["-h"],
        vec!["--sort", "size", "."],
        vec!["--invalid"],
    ] {
        assert_eq!(
            Command::new(&alias).args(&args).output().unwrap(),
            Command::new(binary).args(&args).output().unwrap()
        );
    }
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
