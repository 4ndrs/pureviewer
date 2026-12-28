// Temporary #416 probe. Keep the ordinary full suite and the seven-test group intact.
use std::{
    io::Write,
    process::Command,
    time::{Duration, Instant},
};

fn enabled() -> bool {
    std::env::var("GITHUB_HEAD_REF").as_deref() == Ok("test/416-rotation-stall")
}

pub(super) fn phase(name: &str) {
    if !enabled() {
        return;
    }
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed();
    // Direct stderr stays visible even when libtest captures a stalled test.
    writeln!(
        std::io::stderr(),
        "[#416] {elapsed:?} {} {name}",
        std::thread::current().name().unwrap_or("?")
    )
    .unwrap();
}

#[test]
fn repeat_offscreen_group() {
    if !enabled() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let list = Command::new(&exe).arg("--list").output().unwrap();
    assert!(list.status.success());
    let list = String::from_utf8(list.stdout).unwrap();
    let names: Vec<_> = list
        .lines()
        .filter_map(|s| s.strip_suffix(": test"))
        .collect();
    let index = names
        .iter()
        .position(|s| s.starts_with("gallery_tests::downscaling::rotated_translucent"))
        .unwrap();
    let nearby = &names[index - 13..index + 11];
    assert_eq!(
        nearby
            .iter()
            .filter(|s| s.starts_with("gallery_tests::downscaling::"))
            .count(),
        7
    );
    assert!(!nearby.iter().any(|s| s.contains("rotation_probe")));
    for trial in 0..110 {
        let (workers, neighbors) = match trial % 11 {
            0 => (1, false),
            1..=5 => (3, false),
            _ => (3, true),
        };
        let mut command = Command::new(&exe);
        if neighbors {
            command.arg("--exact").args(nearby);
        } else {
            command.arg("gallery_tests::downscaling::");
        }
        let start = Instant::now();
        let log = tempfile::NamedTempFile::new().unwrap();
        let mut tests = command
            .arg(format!("--test-threads={workers}"))
            .stdout(std::process::Stdio::null())
            .stderr(log.reopen().unwrap())
            .spawn()
            .unwrap();
        let status = loop {
            if let Some(status) = tests.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > Duration::from_secs(30) {
                let _ = tests.kill();
                break tests.wait().unwrap();
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let trace = std::fs::read_to_string(log.path()).unwrap();
        if !status.success() || !trace.contains("rotation done") {
            for line in trace.lines().filter(|s| s.starts_with("[#416]")) {
                phase(line);
            }
            panic!("trial {trial}, workers {workers}, neighbors {neighbors}: {status}");
        }
        let mut running = false;
        let mut overlap = false;
        for line in trace.lines() {
            if line.contains("::eighth_size_") {
                running = !line.ends_with("context gone");
            }
            if line.contains("::rotated_translucent") && line.ends_with("choose pixel format") {
                overlap = running;
            }
        }
        phase(&format!(
            "trial {trial} workers={workers} neighbors={neighbors} overlap={overlap} group_ms={}",
            start.elapsed().as_millis()
        ));
    }
}

// Also cover the original invocation in the full suite.
pub(super) fn watch_rotation() -> Option<std::sync::mpsc::Sender<()>> {
    if !enabled() {
        return None;
    }
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if wait.recv_timeout(Duration::from_secs(10))
            != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            return;
        }
        phase("rotation outstanding after 10s, sampling");
        std::thread::spawn(sample);
        if wait.recv_timeout(Duration::from_secs(8))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            phase("rotation stalled for 18s");
            std::process::exit(1);
        }
    });
    Some(done)
}

fn sample() {
    let report = tempfile::NamedTempFile::new().unwrap();
    let result = Command::new("/usr/bin/sample")
        .arg(std::process::id().to_string())
        .args(["1", "-file"])
        .arg(report.path())
        .output();
    if !result.is_ok_and(|output| output.status.success()) {
        phase("sample unavailable");
        return;
    }
    // Only print stack frames from the affected thread, excluding paths and metadata.
    let text = std::fs::read_to_string(report.path()).unwrap();
    let mut rotation = false;
    for line in text.lines() {
        if line.contains("Thread_") {
            rotation = line.contains("rotated_translucent");
        } else if rotation && line.contains(" (in ") && !line.contains('/') {
            phase(line);
        }
    }
}
