// Throwaway comparison of per-path debounce policies for synthetic PNGs.
use notify::event::{AccessKind, AccessMode, ModifyKind, RenameMode};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros()
}

struct Due {
    start: Instant,
    when: Instant,
    retry: u32,
}

fn worker(mode: &str, events: Receiver<(PathBuf, bool)>) {
    let ms = Duration::from_millis;
    let mut due: HashMap<PathBuf, Due> = HashMap::new();
    loop {
        let next = due.iter().min_by_key(|(_, d)| d.when);
        let mut timeout = ms(500);
        if let Some((path, d)) = next {
            timeout = d.when.saturating_duration_since(Instant::now());
            if timeout.is_zero() {
                let name = path.file_name().unwrap().to_string_lossy();
                let mut result = String::new();
                let mut retry = false;
                match path.symlink_metadata() {
                    Ok(m) if m.is_file() => {
                        let decoded =
                            image::open(path).map(|img| img.thumbnail(160, 160).to_rgb8());
                        match decoded {
                            Ok(t) => result.push_str(&format!("ready-{}", t.get_pixel(0, 0)[0])),
                            Err(_) => {
                                result.push_str("incomplete");
                                retry = true;
                            }
                        }
                    }
                    Ok(_) => result.push_str("skip"),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => result.push_str("absent"),
                    Err(_) => {
                        result.push_str("stat-error");
                        retry = true;
                    }
                }
                println!("{} {mode} {name} {result} {}", now(), d.retry);
                let path = path.clone();
                let mut d = due.remove(&path).unwrap();
                if retry && d.retry < 4 {
                    d.when = Instant::now() + ms(200 << d.retry);
                    d.retry += 1;
                    due.insert(path, d);
                }
                continue;
            }
        }
        match events.recv_timeout(timeout) {
            Ok((path, hint)) => {
                let time = Instant::now();
                let start = due
                    .get(&path)
                    .filter(|d| d.retry == 0)
                    .map(|d| d.start)
                    .unwrap_or(time);
                let when = if hint && mode == "hint" {
                    time
                } else {
                    (time + ms(200)).min(start + ms(1000))
                };
                due.insert(
                    path,
                    Due {
                        start,
                        when,
                        retry: 0,
                    },
                );
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => (),
        }
    }
}

fn main() -> notify::Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("watched path")).canonicalize()?;
    let (a, rx) = channel();
    std::thread::spawn(move || worker("quiet", rx));
    let (b, rx) = channel();
    std::thread::spawn(move || worker("hint", rx));
    let mut watcher = notify::recommended_watcher(move |e: notify::Result<Event>| {
        let Ok(event) = e else {
            println!("{} notify error", now());
            return;
        };
        let hint = matches!(
            event.kind,
            EventKind::Access(AccessKind::Close(AccessMode::Write))
                | EventKind::Modify(ModifyKind::Name(RenameMode::To))
        );
        if matches!(event.kind, EventKind::Access(_)) && !hint {
            return;
        }
        if event.need_rescan() {
            println!("{} notify rescan", now());
        }
        let names = event
            .paths
            .iter()
            .filter_map(|path| path.file_name())
            .map(|n| n.to_string_lossy())
            .collect::<Vec<_>>()
            .join(",");
        println!("{} notify {} {:?}", now(), names, event.kind);
        // In this notify version, Both duplicates the preceding From and To.
        if matches!(
            event.kind,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
        ) {
            return;
        }
        for path in event.paths {
            if path.extension().is_some_and(|ext| ext == "png") {
                a.send((path.clone(), hint)).unwrap();
                b.send((path, hint)).unwrap();
            }
        }
    })?;
    watcher.watch(&root, RecursiveMode::NonRecursive)?;
    println!("{} notify ready", now());
    loop {
        std::thread::park();
    }
}
