// Exercise Cargo's actual rebuild decisions without recompiling the viewer.
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    invoke(dir, program, args, &[])
}

fn invoke(dir: &Path, program: &str, args: &[&str], vars: &[(&str, &str)]) -> String {
    let output = Command::new(program)
        .current_dir(dir)
        .args(args)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("PUREVIEWER_GIT_REVISION")
        .env_remove("GITHUB_REF")
        .env_remove("PUREVIEWER_RELEASE")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn fixture(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname='probe'\nversion='1.2.3'\nedition='2024'",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.rs"),
        r#"fn main() { println!("{}", env!("PUREVIEWER_VERSION")); }"#,
    )
    .unwrap();
    fs::copy("scripts/build-version.rs", dir.join("build.rs")).unwrap();
}

fn version(dir: &Path, vars: &[(&str, &str)]) -> String {
    invoke(dir, env!("CARGO"), &["run", "--offline", "--quiet"], vars)
}

fn commit(dir: &Path, message: &str) -> String {
    run(
        dir,
        "git",
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            message,
        ],
    );
    let sha = run(dir, "git", &["rev-parse", "HEAD"]);
    format!("1.2.3 ({})", &sha[..7])
}

#[test]
fn incremental_build_follows_branch_detached_head_and_release_tags() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fixture(dir);
    run(dir, "git", &["init", "-b", "main"]);
    let first = commit(dir, "first");
    assert_eq!(version(dir, &[]), first);
    let second = commit(dir, "second");
    assert_eq!(version(dir, &[]), second);

    run(
        dir,
        "git",
        &["worktree", "add", "--detach", "linked", "HEAD~"],
    );
    let linked = dir.join("linked");
    fixture(&linked);
    assert_eq!(version(&linked, &[]), first);
    run(&linked, "git", &["checkout", "--detach", "main"]);
    assert_eq!(version(&linked, &[]), second);
    assert_eq!(
        version(&linked, &[("GITHUB_REF", "refs/tags/v1.2.3")]),
        "1.2.3"
    );
    assert_eq!(version(&linked, &[]), second);
    assert_eq!(version(&linked, &[("PUREVIEWER_RELEASE", "true")]), "1.2.3");
    assert_eq!(version(&linked, &[("PUREVIEWER_RELEASE", "false")]), second);
    run(dir, "git", &["tag", "v1.2.3"]);
    assert_eq!(version(dir, &[]), "1.2.3");
    run(dir, "git", &["pack-refs", "--all"]);
    assert_eq!(version(&linked, &[]), "1.2.3");
    assert_eq!(version(dir, &[]), "1.2.3");
    let third = commit(dir, "after packing");
    assert_eq!(version(dir, &[]), third);
}

#[test]
fn nested_archive_only_uses_an_explicit_full_package_revision() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    run(dir, "git", &["init", "-b", "main"]);
    commit(dir, "unrelated");
    let archive = dir.join("archive");
    fixture(&archive);
    assert_eq!(version(&archive, &[]), "1.2.3");
    assert_eq!(
        version(
            &archive,
            &[
                ("GIT_DIR", "../.git"),
                ("GITHUB_SHA", "1234567890123456789012345678901234567890")
            ]
        ),
        "1.2.3"
    );
    assert_eq!(
        version(
            &archive,
            &[(
                "PUREVIEWER_GIT_REVISION",
                "fedcba9876543210fedcba9876543210fedcba98"
            )]
        ),
        "1.2.3 (fedcba9)"
    );
    assert_eq!(
        version(&archive, &[("PUREVIEWER_GIT_REVISION", "not-a-commit")]),
        "1.2.3"
    );
}

#[test]
fn incremental_build_follows_reftable_commits_when_supported() {
    let help = Command::new("git")
        .args(["init", "-h"])
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    if !String::from_utf8_lossy(&help.stdout).contains("--ref-format") {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fixture(dir);
    run(dir, "git", &["init", "--ref-format=reftable", "-b", "main"]);
    for msg in ["first", "second"] {
        let expected = commit(dir, msg);
        assert_eq!(version(dir, &[]), expected);
    }
}
