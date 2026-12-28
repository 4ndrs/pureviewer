use super::*;

#[test]
#[ignore = "scripts/performance.py runs one isolated release trial per process"]
fn trial() {
    let report = measure();
    assert!(report["image_worker_us"] <= report["image_cold_us"]);
    assert!(report["first_tile_worker_us"] <= report["row_cold_us"]);
    assert!(report["scroll_cold_us"] > 0);
    assert!(report["scroll_warm_us"] > 0);
    assert!(report["refresh_us"] > 0);
    println!("PERF {}", serde_json::to_string(&report).unwrap());
}

use std::{
    collections::BTreeMap,
    fs,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub(crate) static IMAGE: OnceLock<Instant> = OnceLock::new();
pub(crate) static TILE: OnceLock<Instant> = OnceLock::new();
pub(crate) static READS: AtomicU64 = AtomicU64::new(0);

fn keys(key: Key) -> Vec<Event> {
    let modifiers = match key {
        Key::Tab => egui::Modifiers::CTRL,
        Key::T => tabs::command(),
        _ => Default::default(),
    };
    [true, false]
        .map(|pressed| Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed,
            repeat: false,
        })
        .into()
}

struct Run {
    ctx: egui::Context,
    v: Viewer,
    clock: Instant,
    delay: Duration,
    frames: Vec<u64>,
    inputs: Vec<u64>,
    repaint: Duration,
}

fn us(d: Duration) -> u64 {
    d.as_micros() as u64
}

impl Run {
    fn new(startup: OpenPaths, delay: Duration) -> Self {
        let clock = Instant::now();
        let ctx = egui::Context::default();
        let mut v = ViewerConfig {
            store: None,
            budget: memory::Budget::new(512 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(&ctx, egui::ViewportId::ROOT);
        v.opening.set_watch_budget(0);
        v.startup = Some(startup);
        Self {
            ctx,
            v,
            clock,
            delay,
            frames: vec![],
            inputs: vec![],
            repaint: Duration::ZERO,
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> usize {
        let start = Instant::now();
        let input = !events.is_empty();
        if input && !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        let raw = egui::RawInput {
            events,
            time: Some(self.clock.elapsed().as_secs_f64()),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(raw, |ui| self.v.draw(ui, None));
        self.repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        let meshes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let elapsed = us(start.elapsed());
        self.frames.push(elapsed);
        if input {
            self.inputs.push(elapsed);
        }
        let manager = self.ctx.tex_manager();
        let textures = manager.read();
        let count = meshes
            .iter()
            .filter(|m| {
                let egui::epaint::Primitive::Mesh(mesh) = &m.primitive else {
                    return false;
                };
                textures
                    .meta(mesh.texture_id)
                    .is_some_and(|meta| matches!(meta.name.as_str(), "gallery" | "current image"))
            })
            .count();
        out.textures_delta.clear();
        count
    }
    #[track_caller]
    fn until(&mut self, mut events: Vec<Event>, done: impl Fn(&Viewer, usize) -> bool) -> u64 {
        let start = Instant::now();
        loop {
            let count = self.frame(std::mem::take(&mut events));
            if done(&self.v, count) {
                return us(start.elapsed());
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "viewer did not settle"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn measure() -> BTreeMap<&'static str, u64> {
    let n: usize = std::env::var("PV_FILES").unwrap().parse().unwrap();
    let delay = Duration::from_millis(std::env::var("PV_DELAY_MS").unwrap().parse().unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let set = root.join("inner/set");
    let new = tmp.path().join("new");
    fs::create_dir_all(&set).unwrap();
    fs::create_dir(&new).unwrap();
    let anchor = root.join("anchor.png");
    image::RgbImage::from_fn(256, 192, |x, y| image::Rgb([x as u8, y as u8, 64]))
        .save(&anchor)
        .unwrap();
    let png = fs::read(&anchor).unwrap();
    for i in 0..n {
        for (dir, prefix) in [(&set, "old"), (&new, "new")] {
            fs::write(dir.join(format!("{prefix}{i:06}.png")), &png).unwrap();
        }
    }
    let mut stats = BTreeMap::new();
    let mut image = Run::new(OpenPaths::new(anchor, vec![], Depth::Shallow), delay);
    image.until(vec![], |_, count| count == 1);
    stats.insert("image_cold_us", us(image.clock.elapsed()));
    stats.insert("image_worker_us", us(*IMAGE.get().unwrap() - image.clock));
    stats.insert("image_warm_us", image.until(vec![], |_, count| count == 1));
    drop(image);
    let mut r = Run::new(
        OpenPaths::new(root.clone(), vec![root], Depth::Recursive)
            .sorted(Some(Sort::Original))
            .for_gallery(true),
        delay,
    );
    r.v.gallery.visible = true;
    r.until(vec![], |v, count| v.gallery.visible && count >= 2);
    stats.insert("row_cold_us", us(r.clock.elapsed()));
    stats.insert("first_tile_worker_us", us(*TILE.get().unwrap() - r.clock));
    let settled = |v: &Viewer, _| {
        v.opening.started_at().is_none()
            && !v.opening.refreshing()
            && gallery_session(v).all_entries_published()
            && gallery_session(v).pending_since().is_none()
            && gallery_session(v).len() == 2 * (n + 1)
    };
    r.until(vec![], settled);
    stats.insert("recursive_us", us(r.clock.elapsed()));
    stats.insert("row_warm_us", r.until(vec![], |_, count| count >= 2));
    // Switch away before drawing the new selection so its tiles start cold.
    r.v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .select(n / 2);
    r.v.gallery.reveal();
    r.frame(keys(Key::T));
    assert!(!r.v.gallery.visible);
    for tab in ["tab_cold_us", "tab_warm_us"] {
        stats.insert(
            tab,
            r.until(keys(Key::Tab), |v, count| v.gallery.visible && count >= 2),
        );
        if tab == "tab_cold_us" {
            r.frame(keys(Key::Tab));
            assert!(!r.v.gallery.visible);
        }
    }
    for (scroll, reads) in [
        ("scroll_cold_us", "scroll_cold_reads"),
        ("scroll_warm_us", "scroll_warm_reads"),
    ] {
        r.until(keys(Key::Home), |v, count| {
            gallery_session(v).index() == 0 && count >= 2
        });
        let before = READS.load(Ordering::Relaxed);
        let t = Instant::now();
        for _ in 0..20 {
            let old = gallery_session(&r.v).index();
            r.until(keys(Key::ArrowDown), |v, count| {
                gallery_session(v).index() > old && count >= 2
            });
        }
        stats.insert(scroll, us(t.elapsed()));
        stats.insert(reads, READS.load(Ordering::Relaxed) - before);
    }
    r.frame(keys(Key::Slash));
    stats.insert(
        "search_us",
        r.until(vec![Event::Text("anchor".into())], |v, _| {
            gallery_session(v).matches().len() == 2
        }),
    );
    r.frame(keys(Key::Escape));
    r.until(keys(Key::Home), |v, count| {
        gallery_session(v).index() == 0 && count >= 2
    });
    fs::rename(&set, tmp.path().join("old")).unwrap();
    fs::rename(&new, &set).unwrap();
    stats.insert("refresh_us", r.until(keys(Key::F5), settled));
    // Open Sort by from the gap between the two cells.
    r.frame(vec![Event::PointerButton {
        pos: egui::pos2(256., 120.),
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    assert!(r.v.menu.is_open());
    r.frame(keys(Key::ArrowDown));
    r.frame(keys(Key::ArrowRight));
    r.frame(keys(Key::ArrowDown));
    stats.insert(
        "sort_us",
        r.until(keys(Key::Enter), |v, _| {
            gallery_session(v).sort() == Sort::Name && gallery_session(v).pending_since().is_none()
        }),
    );
    let s = gallery_session(&r.v);
    for i in 0..n {
        let expected = set.join(format!("new{i:06}.png"));
        assert_eq!(s.image(2 * i + 2), expected);
        assert_eq!(s.image(2 * i + 3), expected);
    }
    r.until(vec![], |_, count| count >= 2);
    std::thread::sleep(Duration::from_millis(100));
    r.frame(vec![]);
    let reads = READS.load(Ordering::Relaxed);
    let idle = Instant::now();
    let mut redraws = 0;
    while idle.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(
            r.repaint
                .min(Duration::from_millis(500).saturating_sub(idle.elapsed())),
        );
        if idle.elapsed() < Duration::from_millis(500) {
            r.frame(vec![]);
            redraws += 1;
        }
    }
    stats.insert("idle_redraws", redraws);
    stats.insert("idle_reads", READS.load(Ordering::Relaxed) - reads);
    for (mut times, p95, max) in [
        (r.frames, "frame_p95_us", "frame_max_us"),
        (r.inputs, "input_p95_us", "input_max_us"),
    ] {
        times.sort_unstable();
        stats.insert(p95, times[(times.len() * 95).div_ceil(100) - 1]);
        stats.insert(max, *times.last().unwrap());
    }
    let mut usage = std::mem::MaybeUninit::uninit();
    // SAFETY: getrusage initializes the supplied struct on success.
    let peak = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init().ru_maxrss as u64
    };
    stats.insert(
        "peak_kib",
        if cfg!(target_os = "macos") {
            peak / 1024
        } else {
            peak
        },
    );
    stats
}
