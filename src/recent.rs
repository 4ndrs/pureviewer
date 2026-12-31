use crate::scrollbar::StyledScroll as _;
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
    #[cfg(target_os = "macos")]
    RefreshMenu,
    Record(Option<u128>, PathBuf),
    Clear,
    Enable(bool),
    FinishClose,
    FinishExit(Sender<()>),
}

pub struct Recent {
    history: Arc<History>,
    changes: Sender<Change>,
    snapshots: Receiver<HistoryUpdate>,
    #[cfg(target_os = "macos")]
    menu_refreshes: usize,
    pending_privacy: bool,
    pending_records: usize,
    closing: bool,
    privacy_error: bool,
    store: Option<Store>,
    presented: Option<(u64, PathBuf)>,
    thumbnails: Thumbnails,
}

impl Recent {
    pub fn new(
        ctx: &egui::Context,
        viewport: egui::ViewportId,
        budget: Budget,
        store: Option<Store>,
    ) -> Self {
        let history = store
            .as_ref()
            .and_then(|store| store.history().ok())
            .unwrap_or_default();
        let (changes, requests) = mpsc::channel();
        let (snapshots, updates) = mpsc::channel();
        let context = ctx.clone();
        let observed = history.clone();
        if let Some(worker_store) = store.clone() {
            std::thread::spawn(move || {
                run_history_worker(worker_store, observed, requests, |update| {
                    if snapshots.send(update).is_ok() {
                        context.request_repaint_of(viewport);
                    }
                });
            });
        }
        Self {
            history: Arc::new(history),
            changes,
            snapshots: updates,
            #[cfg(target_os = "macos")]
            menu_refreshes: 0,
            pending_privacy: false,
            pending_records: 0,
            closing: false,
            privacy_error: false,
            store,
            presented: None,
            thumbnails: Thumbnails::new(budget),
        }
    }

    pub fn poll_history(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        self.thumbnails
            .retired
            .retain(|(retired_frame, _)| *retired_frame == frame);
        // Match the window host's close decision before consuming newly arrived writes.
        if ctx.input(|input| input.viewport().close_requested()) && self.has_pending_writes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.queue_close();
        }
        let mut close_flushed = false;
        for update in self.snapshots.try_iter() {
            #[cfg(target_os = "macos")]
            if update.menu_refreshed {
                self.menu_refreshes -= 1;
            }
            close_flushed |= update.close_flushed;
            if update.record_finished {
                self.pending_records -= 1;
            }
            if let Some(success) = update.privacy_saved {
                self.pending_privacy = false;
                self.privacy_error = !success;
            }
            if self.pending_privacy {
                continue;
            }
            if update.history != *self.history {
                self.thumbnails.reset(frame);
                self.history = Arc::new(update.history);
            }
        }
        if self.closing && close_flushed {
            self.closing = false;
            if !self.privacy_error {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn update(&mut self, ctx: &egui::Context, showing_empty: bool) {
        self.poll_history(ctx);
        if !showing_empty {
            self.thumbnails.reset(ctx.cumulative_frame_nr());
        }
        let message = if self.pending_privacy {
            Some("Saving recent image settings…")
        } else if self.privacy_error {
            Some("Could not save recent image settings")
        } else {
            None
        };
        if let Some(message) = message {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("recent image settings"),
            ));
            crate::appearance::notice(&painter, message);
        }
    }

    pub fn close_window(&mut self, ctx: &egui::Context) {
        if self.has_pending_writes() {
            self.queue_close();
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn flush_on_exit(&self) {
        if self.has_pending_writes() {
            let (finished, wait) = mpsc::channel();
            if self.changes.send(Change::FinishExit(finished)).is_ok() {
                let _ = wait.recv();
            }
        }
    }

    pub fn has_pending_writes(&self) -> bool {
        self.pending_privacy || self.pending_records != 0 || self.closing
    }

    fn queue_close(&mut self) {
        if !self.closing && self.changes.send(Change::FinishClose).is_ok() {
            self.closing = true;
        }
    }

    #[cfg(target_os = "macos")]
    pub fn refresh_menu(&mut self) {
        // Another window can disable or clear history between worker polls.
        // Hide menu entries until this window's worker confirms the new state.
        if self.changes.send(Change::RefreshMenu).is_ok() {
            self.menu_refreshes += 1;
        }
    }

    #[cfg(target_os = "macos")]
    pub fn menu_history(&self) -> Option<&Arc<History>> {
        (self.store.is_some() && self.menu_refreshes == 0 && !self.pending_privacy && !self.closing)
            .then_some(&self.history)
    }

    pub fn enabled(&self) -> bool {
        self.history.enabled
    }

    pub fn clear(&mut self, ctx: &egui::Context) {
        self.change_privacy(ctx, Change::Clear);
    }

    pub fn toggle(&mut self, ctx: &egui::Context) {
        self.change_privacy(ctx, Change::Enable(!self.enabled()));
    }

    fn change_privacy(&mut self, ctx: &egui::Context, change: Change) {
        if self.pending_privacy || self.closing {
            return;
        }
        self.privacy_error = self.changes.send(change).is_err();
        self.pending_privacy = !self.privacy_error;
        if self.pending_privacy {
            self.thumbnails.reset(ctx.cumulative_frame_nr());
        }
        ctx.request_repaint();
    }

    pub fn present(&mut self, session_id: u64, path: &Path) {
        if self
            .presented
            .as_ref()
            .is_some_and(|(previous_session_id, previous)| {
                *previous_session_id == session_id && previous == path
            })
        {
            return;
        }
        self.presented = Some((session_id, path.to_owned()));
        if !self.closing && (self.enabled() || self.pending_privacy) {
            let generation = (!self.pending_privacy).then_some(self.history.generation);
            if self
                .changes
                .send(Change::Record(generation, path.to_owned()))
                .is_ok()
            {
                self.pending_records += 1;
            }
        }
    }

    pub fn no_current_image(&mut self) {
        self.presented = None;
    }

    pub fn panel_height(&mut self, ctx: &egui::Context, available: f32) -> Option<f32> {
        if self.pending_privacy {
            return None;
        }
        if let Some(store) = &self.store {
            self.thumbnails.poll(ctx, &self.history, store);
        }
        (!self.thumbnails.entries.is_empty()).then_some((available * 0.4).clamp(56., 105.))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, menu_active: bool, height: f32) -> Option<PathBuf> {
        let mut open = None;
        egui::Panel::bottom("recent images")
            .exact_size(height)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)))
            .show(ui, |ui| {
                ui.label("Recent images");
                let edge = (ui.available_height() - 3.).max(1.);
                egui::ScrollArea::horizontal().show_styled(ui, |ui| {
                    ui.horizontal(|ui| {
                        for entry in &self.thumbnails.entries {
                            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str());
                            let button = match &entry.image {
                                Some((texture, _, _)) => {
                                    let size = texture.resolution_vec2();
                                    let size = size * (edge / size.x.max(size.y));
                                    egui::Button::image(
                                        egui::Image::new((texture.id(), size))
                                            .bg_fill(egui::Color32::BLACK),
                                    )
                                    .min_size(egui::Vec2::splat(edge))
                                }
                                None => egui::Button::new(name.to_string_lossy())
                                    .truncate()
                                    .min_size(egui::Vec2::splat(edge)),
                            };
                            let response = ui
                                .add_enabled(!menu_active, button)
                                .on_hover_text(name.to_string_lossy());
                            if response.gained_focus() {
                                response.scroll_to_me(None);
                            }
                            if matches!(&entry.image, Some((_, _, true))) {
                                crate::appearance::ThumbnailMark::Animation
                                    .paint(ui.painter(), response.rect);
                            }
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

struct HistoryUpdate {
    #[cfg(target_os = "macos")]
    menu_refreshed: bool,
    history: History,
    privacy_saved: Option<bool>,
    close_flushed: bool,
    record_finished: bool,
}

fn run_history_worker(
    store: Store,
    mut observed: History,
    requests: Receiver<Change>,
    mut publish: impl FnMut(HistoryUpdate),
) {
    let mut after_change = None;
    loop {
        let request = requests.recv_timeout(Duration::from_secs(1));
        #[cfg(target_os = "macos")]
        let menu_refreshed = matches!(request, Ok(Change::RefreshMenu));
        #[cfg(not(target_os = "macos"))]
        let menu_refreshed = false;
        let (privacy, record_finished) = match request {
            #[cfg(target_os = "macos")]
            Ok(Change::RefreshMenu) => (None, false),
            Ok(Change::Record(generation, path)) => {
                if let Some(generation) = generation.or(after_change)
                    && let Err(error) = store.record_recent(generation, &path)
                {
                    eprintln!("Cannot record PureViewer recent image: {error}");
                }
                (None, true)
            }
            Ok(Change::Clear) => (Some(store.clear_history()), false),
            Ok(Change::Enable(enabled)) => (Some(store.set_history_generation(enabled)), false),
            Ok(Change::FinishClose) => {
                publish(HistoryUpdate {
                    history: observed.clone(),
                    privacy_saved: None,
                    #[cfg(target_os = "macos")]
                    menu_refreshed: false,
                    close_flushed: true,
                    record_finished: false,
                });
                continue;
            }
            Ok(Change::FinishExit(finished)) => {
                let _ = finished.send(());
                return;
            }
            Err(RecvTimeoutError::Timeout) => (None, false),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if let Some(result) = &privacy {
            after_change = result.as_ref().ok().copied();
            if let Err(error) = result {
                eprintln!("Cannot update PureViewer recent images: {error}");
            }
        }
        let current = store.history().unwrap_or_default();
        if menu_refreshed || privacy.is_some() || record_finished || current != observed {
            observed = current.clone();
            publish(HistoryUpdate {
                #[cfg(target_os = "macos")]
                menu_refreshed,
                history: current,
                privacy_saved: privacy.map(|result| result.is_ok()),
                close_flushed: false,
                record_finished,
            });
        }
    }
}

struct Pending {
    cancelled: Arc<AtomicBool>,
    updates: Receiver<Thumbnail>,
}

struct Thumbnail {
    path: PathBuf,
    image: Option<(egui::ColorImage, Reservation, bool)>,
}

struct Entry {
    path: PathBuf,
    image: Option<(egui::TextureHandle, Reservation, bool)>,
}

struct Thumbnails {
    budget: Budget,
    pending: Option<Pending>,
    started: bool,
    entries: Vec<Entry>,
    retired: Vec<(u64, Reservation)>,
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

    fn reset(&mut self, frame: u64) {
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Relaxed);
            // Keep the receiver until disconnection so a blocked worker stays
            // the only worker. Each viewing frame also discards late results.
            pending.updates.try_iter().for_each(drop);
        }
        self.started = false;
        // Keep uploaded pixels in the budget for the frame that frees them.
        self.retired
            .extend(self.entries.drain(..).filter_map(|entry| {
                let (texture, reservation, _) = entry.image?;
                drop(texture);
                Some((frame, reservation))
            }));
    }

    fn poll(&mut self, ctx: &egui::Context, history: &History, store: &Store) {
        if let Some(pending) = &self.pending {
            loop {
                match pending.updates.try_recv() {
                    Ok(thumbnail) if !pending.cancelled.load(Ordering::Relaxed) => {
                        let image = thumbnail.image.map(|(pixels, reservation, animated)| {
                            (
                                ctx.load_texture("recent image", pixels, Default::default()),
                                reservation,
                                animated,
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
        if self.started || !history.enabled || history.paths.is_empty() {
            return;
        }
        self.started = true;
        let cancelled = Arc::new(AtomicBool::new(false));
        let (result, updates) = mpsc::channel();
        self.pending = Some(Pending {
            cancelled: cancelled.clone(),
            updates,
        });
        let paths = history.paths.clone();
        let generation = history.generation;
        let store = store.clone();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let max_side = ctx.input(|input| input.max_texture_side);
        let limit = self.budget.limit();
        let decode_share = (limit / 4).min(128 * 1024 * 1024);
        let budget = self.budget.with_headroom(limit - decode_share);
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
                if cancelled.load(Ordering::Relaxed) {
                    break;
                }
                if !path.is_file() {
                    continue;
                }
                // Filesystem work may have outlasted history clearing in another window.
                let thumbnail = Thumbnail {
                    path: path.clone(),
                    image,
                };
                match store.with_recent_path(generation, &path, || result.send(thumbnail)) {
                    Ok(Some(Ok(()))) => ctx.request_repaint_of(viewport),
                    Ok(None) => continue,
                    _ => break,
                }
            }
            drop(result);
            ctx.request_repaint_of(viewport);
        });
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

fn thumbnail(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Option<(egui::ColorImage, Reservation, bool)> {
    let edge = THUMBNAIL_EDGE.min(max_side.try_into().unwrap_or(u32::MAX));
    let bytes = u64::from(edge).pow(2) * 4;
    // Hold room for resize pixels, egui conversion and the uploaded texture.
    let mut thumbnail = budget.try_reserve(3 * bytes).ok()?;
    let (source, source_memory, metadata) =
        loading::load_cancelable(path, max_side, budget, cancelled).ok()?;
    let resized = image::DynamicImage::ImageRgba8(source)
        .thumbnail(edge, edge)
        .into_rgba8();
    drop(source_memory);
    let dimensions = [resized.width() as usize, resized.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(dimensions, &resized);
    drop(resized);
    thumbnail.resize(dimensions.iter().product::<usize>() as u64 * 8);
    Some((pixels, thumbnail, metadata.animation.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;

    #[test]
    fn recent_images_use_the_floating_thumb_only_when_the_row_overflows() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            let mut recent = Recent::new(&ctx, egui::ViewportId::ROOT, Budget::new(0), None);
            ctx.global_style_mut(|s| s.animation_time = 0.);
            let mut render = |count, events| {
                recent.thumbnails.entries = (0..count)
                    .map(|i| Entry {
                        path: format!("{i}.png").into(),
                        image: None,
                    })
                    .collect();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(320., 230.),
                    )),
                    events,
                    ..Default::default()
                };
                let out = ctx.test_ui(input, |ui| {
                    assert!(
                        recent.show(ui, false, 105.).is_none(),
                        "scroll opened a file"
                    );
                });
                let visuals = &ctx.global_style().visuals;
                out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.rect.width() > 30.
                            && r.rect.height() <= 10.
                            && r.fill == crate::appearance::floating_control_fill(visuals)
                            && r.stroke.width == 1. =>
                    {
                        Some((r.rect, r.corner_radius.nw, r.stroke))
                    }
                    _ => None,
                })
            };
            use egui::Event::{PointerButton, PointerMoved};
            let button = |pressed, pos| PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            };
            render(12, vec![]);
            let (thumb, radius, stroke) =
                render(12, vec![PointerMoved(egui::pos2(130., 180.))]).expect("horizontal thumb");
            assert_eq!((thumb.height(), radius), (6., 3));
            assert_eq!(stroke, ctx.global_style().visuals.window_stroke);
            let start = thumb.center();
            let end = start + egui::vec2(120., -30.);
            render(12, vec![PointerMoved(start), button(true, start)]);
            let (dragged, _, _) = render(12, vec![PointerMoved(end)]).expect("dragging thumb");
            assert!(dragged.left() > thumb.left() && dragged.height() == 10.);
            render(12, vec![button(false, end)]);
            assert!(render(1, vec![]).is_none());
        }
    }

    #[test]
    fn application_exit_drains_records_and_privacy_changes_without_another_frame() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let previous = dir.path().join("before-clear.png");
        let next = dir.path().join("after-clear.png");
        let ctx = egui::Context::default();
        let mut recent = Recent::new(
            &ctx,
            egui::ViewportId::ROOT,
            Budget::new(1024),
            Some(store.clone()),
        );

        recent.present(1, &previous);
        recent.clear(&ctx);
        recent.present(1, &next);
        recent.flush_on_exit();

        assert_eq!(store.history().unwrap().paths, [next]);
    }

    #[test]
    fn native_close_is_deferred_if_a_write_completes_before_the_close_frame() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut recent = Recent::new(&ctx, egui::ViewportId::ROOT, Budget::new(1024), Some(store));
        for _ in 0..3 {
            let _ = ctx.test_pass(Default::default(), |_| {});
        }
        let (wake, repaint) = mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            let _ = wake.send(());
        });
        recent.present(1, &dir.path().join("recent.png"));
        repaint.recv_timeout(Duration::from_secs(2)).unwrap();

        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let frame = ctx.test_pass(input, |ctx| recent.update(ctx, false));
        // The window host has already elected to keep this viewer for another frame.
        assert!(
            frame.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
    }

    #[test]
    fn closing_waits_for_a_pending_record_without_a_privacy_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let path = dir.path().join("last-viewed.png");
        let ctx = egui::Context::default();
        let mut recent = Recent::new(
            &ctx,
            egui::ViewportId::ROOT,
            Budget::new(1024),
            Some(store.clone()),
        );
        let close_sent = |output: &egui::FullOutput| {
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Close)
        };
        store
            .with_history_enabled(|| {
                let frame = ctx.test_pass(Default::default(), |ctx| {
                    recent.present(1, &path);
                    recent.close_window(ctx);
                });
                assert!(!close_sent(&frame));
                Ok(())
            })
            .unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !close_sent(&ctx.test_pass(Default::default(), |ctx| recent.update(ctx, false))) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(store.history().unwrap().paths, [path]);
    }

    #[test]
    fn closing_waits_for_clear_and_keeps_only_images_first_painted_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let previous = dir.path().join("painted-before.png");
        let next = dir.path().join("painted-after.png");
        let history = store.history().unwrap();
        store.record_recent(history.generation, &previous).unwrap();
        let ctx = egui::Context::default();
        let mut recent = Recent::new(
            &ctx,
            egui::ViewportId::ROOT,
            Budget::new(1024),
            Some(store.clone()),
        );
        let close_sent = |output: &egui::FullOutput| {
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Close)
        };

        // Hold the store lock so the window cannot acknowledge the clear
        // until after its first close attempt.
        store
            .with_history_enabled(|| {
                let frame = ctx.test_pass(Default::default(), |ctx| {
                    recent.present(1, &previous);
                    recent.clear(ctx);
                    recent.present(1, &previous);
                    recent.present(1, &next);
                    recent.close_window(ctx);
                });
                assert!(!close_sent(&frame));
                Ok(())
            })
            .unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let frame = ctx.test_pass(Default::default(), |ctx| recent.update(ctx, false));
            if close_sent(&frame) {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(store.history().unwrap().paths, [next]);
    }

    #[test]
    fn recent_keyboard_focus_scrolls_in_both_directions_in_a_short_window() {
        let ctx = egui::Context::default();
        let mut v = crate::ViewerConfig {
            store: None,
            budget: Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(&ctx, egui::ViewportId::ROOT);
        for n in 0..8 {
            v.recent.thumbnails.entries.push(Entry {
                path: format!("{n}.png").into(),
                image: None,
            });
        }
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(180., 96.));
        let mut draw = |events| {
            ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            )
        };
        draw(vec![]);
        for _ in 0..8 {
            draw(
                [true, false]
                    .map(|pressed| egui::Event::Key {
                        key: egui::Key::Tab,
                        pressed,
                        physical_key: None,
                        modifiers: Default::default(),
                        repeat: false,
                    })
                    .into(),
            );
            for _ in 0..20 {
                draw(vec![]);
            }
            let id = ctx.memory(|m| m.focused()).unwrap();
            let control = ctx.read_response(id).unwrap().rect;
            assert!(bounds.with_min_y(40.).contains_rect(control), "{control:?}");
        }
    }

    #[test]
    fn only_unused_empty_window_space_starts_a_drag() {
        use egui::{Event, PointerButton, RawInput, Rect, pos2, vec2};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        for (pos, menu_active, drag) in [
            (pos2(32., 360.), false, false),
            (pos2(32., 32.), true, false),
            (pos2(32., 32.), false, true),
            (pos2(250., 150.), false, false),
        ] {
            let ctx = egui::Context::default();
            let mut recent = Recent::new(
                &ctx,
                egui::ViewportId::ROOT,
                Budget::new(1024),
                Some(store.clone()),
            );
            recent.thumbnails.entries.push(Entry {
                path: "/recent.png".into(),
                image: None,
            });
            let mut picker = crate::empty::Picker::default();
            let mut opened = None;
            for pressed in [None, Some(true), Some(false)] {
                let event = match pressed {
                    None => Event::PointerMoved(pos),
                    Some(pressed) => Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                };
                let output = ctx.test_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(500., 400.))),
                        events: vec![event],
                        ..Default::default()
                    },
                    |ui| {
                        opened = recent.show(ui, menu_active, 105.);
                        picker.show(ui, &mut Default::default(), menu_active, false, |_| {
                            std::future::ready(None)
                        });
                    },
                );
                let dragging = output.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .contains(&egui::ViewportCommand::StartDrag);
                assert_eq!(
                    dragging,
                    drag && pressed == Some(true),
                    "{pos:?}, menu {menu_active}"
                );
            }
            if pos.y == 360. {
                assert_eq!(opened, Some("/recent.png".into()));
            }
        }
    }

    #[test]
    fn retired_thumbnail_remains_reserved_for_every_pass_of_its_frame() {
        let ctx = egui::Context::default();
        let budget = Budget::new(4);
        let mut recent = Recent::new(&ctx, egui::ViewportId::ROOT, budget.clone(), None);
        let _ = ctx.test_pass(Default::default(), |ctx| {
            let reservation = budget.try_reserve(4).unwrap();
            let texture = ctx.load_texture(
                "thumbnail",
                egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
                Default::default(),
            );
            recent.thumbnails.entries.push(Entry {
                path: "/thumbnail.png".into(),
                image: Some((texture, reservation, false)),
            });
            recent.update(ctx, false);
            recent.update(ctx, false);
            assert!(budget.try_reserve(4).is_err());
        });
        let _ = ctx.test_pass(Default::default(), |ctx| {
            recent.update(ctx, false);
            assert!(budget.try_reserve(4).is_ok());
        });
    }

    #[test]
    fn opening_an_image_releases_queued_thumbnail_memory() {
        let ctx = egui::Context::default();
        let budget = Budget::new(4);
        let mut recent = Recent::new(&ctx, egui::ViewportId::ROOT, budget.clone(), None);
        let (sender, updates) = mpsc::channel();
        recent.thumbnails.pending = Some(Pending {
            cancelled: Arc::new(AtomicBool::new(false)),
            updates,
        });
        let send = || {
            sender.send(Thumbnail {
                path: "/queued.png".into(),
                image: Some((
                    egui::ColorImage::filled([1, 1], egui::Color32::WHITE),
                    budget.try_reserve(4).unwrap(),
                    false,
                )),
            })
        };
        send().unwrap();
        recent.update(&ctx, false);
        assert!(budget.try_reserve(4).is_ok());
        // A worker can still be publishing when the window changes.
        drop(send());
        recent.update(&ctx, false);
        assert!(budget.try_reserve(4).is_ok());
    }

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
        thumbnails.reset(ctx.cumulative_frame_nr());
        assert!(cancelled.load(Ordering::Relaxed));
        sender
            .send(Thumbnail {
                path: "/late.png".into(),
                image: None,
            })
            .unwrap();
        drop(sender);

        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("preferences.toml"));
        thumbnails.poll(&ctx, &History::default(), &store);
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
        let store = Store::new(dir.path().join("preferences.toml"));
        let generation = store.history().unwrap().generation;
        store.record_recent(generation, &available).unwrap();
        store.record_recent(generation, &offline).unwrap();
        let history = store.history().unwrap();
        let finish = |worker: &mut Thumbnails| {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                worker.poll(&ctx, &history, &store);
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
        thumbnails.reset(ctx.cumulative_frame_nr());
        finish(&mut thumbnails);
        assert_eq!(thumbnails.entries.len(), 2);
        assert_eq!(thumbnails.entries[0].path, offline);
        assert_eq!(thumbnails.entries[1].path, available);
    }
}
