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
    for trial in 1..=10 {
        for workers in [1, 3] {
            let start = Instant::now();
            let mut tests = Command::new(std::env::current_exe().unwrap())
                .arg("gallery_tests::downscaling::")
                .arg(format!("--test-threads={workers}"))
                .spawn()
                .unwrap();
            loop {
                if let Some(status) = tests.try_wait().unwrap() {
                    assert!(
                        status.success(),
                        "trial {trial}, workers {workers}: {status}"
                    );
                    break;
                }
                if start.elapsed() > Duration::from_secs(20) {
                    let _ = tests.kill();
                    tests.wait().unwrap();
                    panic!("trial {trial}, workers {workers} exceeded 20 seconds");
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            phase(&format!(
                "trial {trial}, workers {workers} passed in {:?}",
                start.elapsed()
            ));
        }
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
