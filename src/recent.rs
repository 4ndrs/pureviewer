use crate::{
    loading,
    memory::{Budget, Reservation},
};
use eframe::egui;
use pureviewer::preferences::{History, Store};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::Duration,
};

const THUMBNAIL_EDGE: u32 = 144;

enum Change {
    Record(u128, PathBuf),
    Clear,
    Enable(bool),
}

pub struct Recent {
    history: History,
    changes: Sender<Change>,
    snapshots: Receiver<(History, bool)>,
    pending_privacy: usize,
    presented: Option<(u64, PathBuf)>,
    thumbnails: Thumbnails,
}

impl Recent {
    pub fn new(ctx: &egui::Context, budget: Budget, store: std::io::Result<Store>) -> Self {
        let history = store
            .as_ref()
            .ok()
            .and_then(|store| store.history().ok())
            .unwrap_or_default();
        let (changes, requests) = mpsc::channel();
        let (snapshots, updates) = mpsc::channel();
        let context = ctx.clone();
        let viewport = ctx.viewport_id();
        let mut observed = history.clone();
        std::thread::spawn(move || {
            let Ok(store) = store else { return };
            loop {
                let (result, privacy) = match requests.recv_timeout(Duration::from_secs(1)) {
                    Ok(Change::Record(generation, path)) => {
                        (store.record_recent(generation, &path), false)
                    }
                    Ok(Change::Clear) => (store.clear_history(), true),
                    Ok(Change::Enable(enabled)) => (store.set_history(enabled), true),
                    Err(RecvTimeoutError::Timeout) => (Ok(()), false),
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                if let Err(error) = result {
                    eprintln!("Cannot update PureViewer recent images: {error}");
                }
                let current = store.history().unwrap_or_default();
                if privacy || current != observed {
                    observed = current.clone();
                    if snapshots.send((current, privacy)).is_err() {
                        return;
                    }
                    context.request_repaint_of(viewport);
                }
            }
        });
        Self {
            history,
            changes,
            snapshots: updates,
            pending_privacy: 0,
            presented: None,
            thumbnails: Thumbnails::new(budget),
        }
    }

    pub fn update(&mut self, showing_empty: bool) {
        self.thumbnails.retired.clear();
        for (snapshot, privacy) in self.snapshots.try_iter() {
            if privacy {
                self.pending_privacy = self.pending_privacy.saturating_sub(1);
            }
            if self.pending_privacy != 0 {
                continue;
            }
            if snapshot.paths != self.history.paths
                || snapshot.generation != self.history.generation
                || snapshot.enabled != self.history.enabled
            {
                self.thumbnails.reset();
            }
            self.history = snapshot;
        }
        if !showing_empty {
            self.thumbnails.reset();
        }
    }

    pub fn enabled(&self) -> bool {
        self.history.enabled
    }

    pub fn clear(&mut self) {
        self.thumbnails.reset();
        self.history.paths.clear();
        if self.changes.send(Change::Clear).is_ok() {
            self.pending_privacy += 1;
        }
    }

    pub fn toggle(&mut self) {
        let enabled = !self.enabled();
        if !enabled {
            self.thumbnails.reset();
            self.history.paths.clear();
        }
        if self.changes.send(Change::Enable(enabled)).is_ok() {
            self.pending_privacy += 1;
        }
    }

    pub fn present(&mut self, order: u64, path: &Path) {
        if self
            .presented
            .as_ref()
            .is_some_and(|(previous_order, previous)| *previous_order == order && previous == path)
        {
            return;
        }
        self.presented = Some((order, path.to_owned()));
        if self.enabled() && self.pending_privacy == 0 {
            let _ = self
                .changes
                .send(Change::Record(self.history.generation, path.to_owned()));
        }
    }

    pub fn no_current_image(&mut self) {
        self.presented = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, menu_active: bool) -> Option<PathBuf> {
        self.thumbnails.poll(ctx, &self.history.paths);
        if self.thumbnails.entries.is_empty() {
            return None;
        }
        let mut open = None;
        let height = (ctx.content_rect().height() * 0.4).min(105.);
        egui::TopBottomPanel::bottom("recent images")
            .exact_height(height)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)))
            .show(ctx, |ui| {
                ui.label("Recent images");
                let edge = (ui.available_height() - 3.).max(1.);
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for entry in &self.thumbnails.entries {
                            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str());
                            let button = match &entry.image {
                                Some((texture, _)) => {
                                    let size = texture.size_vec2();
                                    let size = size * (edge / size.x.max(size.y));
                                    egui::Button::image(egui::Image::new((texture.id(), size)))
                                        .min_size(egui::Vec2::splat(edge))
                                }
                                None => egui::Button::new(name.to_string_lossy())
                                    .truncate()
                                    .min_size(egui::Vec2::splat(edge)),
                            };
                            let response = ui
                                .add_enabled(!menu_active, button)
                                .on_hover_text(name.to_string_lossy());
                            if response.clicked() {
                                open = Some(entry.path.clone());
                            }
                        }
                    });
                });
            });
        open
    }
}

struct Pending {
    cancelled: Arc<AtomicBool>,
    updates: Receiver<Thumbnail>,
}

struct Thumbnail {
    path: PathBuf,
    image: Option<(egui::ColorImage, Reservation)>,
}

struct Entry {
    path: PathBuf,
    image: Option<(egui::TextureHandle, Reservation)>,
}

struct Thumbnails {
    budget: Budget,
    pending: Option<Pending>,
    started: bool,
    entries: Vec<Entry>,
    retired: Vec<Reservation>,
}

impl Thumbnails {
    fn new(budget: Budget) -> Self {
        Self {
            budget,
            pending: None,
            started: false,
            entries: Vec::new(),
            retired: Vec::new(),
        }
    }

    fn reset(&mut self) {
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Relaxed);
        }
        self.started = false;
        // Keep uploaded pixels in the budget for the frame that frees them.
        self.retired
            .extend(self.entries.drain(..).filter_map(|entry| {
                let (texture, reservation) = entry.image?;
                drop(texture);
                Some(reservation)
            }));
    }

    fn poll(&mut self, ctx: &egui::Context, paths: &[PathBuf]) {
        if let Some(pending) = &self.pending {
            loop {
                match pending.updates.try_recv() {
                    Ok(thumbnail) if !pending.cancelled.load(Ordering::Relaxed) => {
                        let image = thumbnail.image.map(|(pixels, reservation)| {
                            (
                                ctx.load_texture("recent image", pixels, Default::default()),
                                reservation,
                            )
                        });
                        self.entries.push(Entry {
                            path: thumbnail.path,
                            image,
                        });
                    }
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.pending = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                }
            }
        }
        if self.started || paths.is_empty() {
            return;
        }
        self.started = true;
        let cancelled = Arc::new(AtomicBool::new(false));
        let (result, updates) = mpsc::channel();
        self.pending = Some(Pending {
            cancelled: cancelled.clone(),
            updates,
        });
        let paths = paths.to_vec();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let max_side = ctx.input(|input| input.max_texture_side);
        let budget = self.budget.with_headroom(self.budget.limit() / 2);
        std::thread::spawn(move || {
            for path in paths {
                if cancelled.load(Ordering::Relaxed) {
                    break;
                }
                if !path.is_file() {
                    continue;
                }
                let image =
                    std::panic::catch_unwind(|| thumbnail(&path, max_side, &budget, &cancelled))
                        .ok()
                        .flatten();
                if cancelled.load(Ordering::Relaxed)
                    || result.send(Thumbnail { path, image }).is_err()
                {
                    break;
                }
                ctx.request_repaint_of(viewport);
            }
            drop(result);
            ctx.request_repaint_of(viewport);
        });
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        self.reset();
    }
}

fn thumbnail(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Option<(egui::ColorImage, Reservation)> {
    let edge = THUMBNAIL_EDGE.min(max_side.try_into().unwrap_or(u32::MAX));
    let bytes = u64::from(edge).pow(2) * 4;
    // Hold room for resize pixels, egui conversion and the uploaded texture.
    let mut thumbnail = budget.try_reserve(3 * bytes).ok()?;
    let (source, source_memory, _) =
        loading::load_cancelable(path, max_side, budget, cancelled).ok()?;
    let resized = image::DynamicImage::ImageRgba8(source)
        .thumbnail(edge, edge)
        .into_rgba8();
    drop(source_memory);
    let dimensions = [resized.width() as usize, resized.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(dimensions, &resized);
    drop(resized);
    thumbnail.resize(dimensions.iter().product::<usize>() as u64 * 8);
    Some((pixels, thumbnail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_results_never_restore_a_thumbnail() {
        let ctx = egui::Context::default();
        let mut thumbnails = Thumbnails::new(Budget::new(1024));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (sender, updates) = mpsc::channel();
        thumbnails.pending = Some(Pending {
            cancelled: cancelled.clone(),
            updates,
        });
        thumbnails.reset();
        assert!(cancelled.load(Ordering::Relaxed));
        sender
            .send(Thumbnail {
                path: "/late.png".into(),
                image: None,
            })
            .unwrap();
        drop(sender);

        thumbnails.poll(&ctx, &[]);
        assert!(thumbnails.entries.is_empty());
    }

    #[test]
    fn skips_missing_paths_and_loads_them_after_they_return() {
        let dir = tempfile::tempdir().unwrap();
        let offline = dir.path().join("offline.png");
        let available = dir.path().join("available.png");
        let fixture = image::RgbaImage::new(16, 16);
        fixture.save(&available).unwrap();

        let ctx = egui::Context::default();
        let mut thumbnails = Thumbnails::new(Budget::new(16 * 1024 * 1024));
        let paths = [offline.clone(), available.clone()];
        let finish = |worker: &mut Thumbnails| {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                worker.poll(&ctx, &paths);
                if worker.pending.is_none() {
                    return;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        finish(&mut thumbnails);
        assert_eq!(thumbnails.entries.len(), 1);
        assert_eq!(thumbnails.entries[0].path, available);
        assert!(thumbnails.entries[0].image.is_some());

        fixture.save(&offline).unwrap();
        thumbnails.reset();
        finish(&mut thumbnails);
        assert_eq!(thumbnails.entries.len(), 2);
        assert_eq!(thumbnails.entries[0].path, offline);
        assert_eq!(thumbnails.entries[1].path, available);
    }
}
