use std::{env, path::Path, process::Command};

pub fn main() {
    let package = env!("CARGO_PKG_VERSION");
    println!("cargo:rerun-if-env-changed=GITHUB_REF");
    println!("cargo:rerun-if-env-changed=PUREVIEWER_RELEASE");
    println!("cargo:rerun-if-env-changed=PUREVIEWER_GIT_REVISION");
    let tag = format!("refs/tags/v{package}");
    let revision = if env::var("GITHUB_REF").as_deref() == Ok(&tag)
        || env::var("PUREVIEWER_RELEASE").as_deref() == Ok("true")
    {
        None
    } else if Path::new(".git").exists() {
        checkout_revision(&tag)
    } else {
        env::var("PUREVIEWER_GIT_REVISION").ok()
    }
    .filter(|sha| {
        sha.len() == 40
            && sha.bytes().all(|b| b.is_ascii_hexdigit())
            && sha.bytes().any(|b| b != b'0')
    })
    .map(|sha| sha.to_ascii_lowercase());
    let short = revision.as_deref().map(|sha| &sha[..7]);
    let version = match short {
        Some(id) => format!("{package} ({id})"),
        None => package.to_owned(),
    };
    println!("cargo:rustc-env=PUREVIEWER_VERSION={version}");
    println!(
        "cargo:rustc-env=PUREVIEWER_SHORT_COMMIT={}",
        short.unwrap_or_default()
    );
    println!(
        "cargo:rustc-env=PUREVIEWER_COMMIT={}",
        revision.unwrap_or_default()
    );
}

fn checkout_revision(tag: &str) -> Option<String> {
    watch("HEAD");
    // Reftable updates its table list instead of the loose refs or HEAD.
    for location in ["--git-dir", "--git-common-dir"] {
        if let Some(dir) = git(&["rev-parse", location]) {
            watch_path(&format!("{dir}/reftable/tables.list"));
        }
    }
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && !watch(&branch)
    {
        // A commit on a packed branch creates a loose ref without changing HEAD.
        watch("refs/heads");
    }
    watch("refs/tags");
    watch("packed-refs");
    let head = git(&["rev-parse", "--verify", "HEAD^{commit}"])?;
    let release = git(&["rev-parse", "--verify", &format!("{tag}^{{commit}}")]);
    (release.as_ref() != Some(&head)).then_some(head)
}

fn watch(name: &str) -> bool {
    git(&["rev-parse", "--git-path", name]).is_some_and(|path| watch_path(&path))
}

fn watch_path(path: &str) -> bool {
    if Path::new(path).exists() {
        println!("cargo:rerun-if-changed={path}");
        return true;
    }
    false
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("--git-dir=.git")
        .args(args)
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .output()
        .ok()?;
    output.status.success().then_some(())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}
