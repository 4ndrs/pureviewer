pub(crate) mod border;

use crate::preference_writer::PreferenceWriter;
use eframe::egui::{Context, Event, Key, Pos2, Rect, Vec2, ViewportCommand};
use pureviewer::preferences::Store;

/// Window layout confirmed by the compositor, when available.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Unknown,
    Tiled,
    Floating,
    MaximizedOrFullscreen,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pin {
    pub checked: bool,
    #[cfg(target_os = "linux")]
    pub stable_id: u64,
}

#[cfg(target_os = "macos")]
impl Pin {
    pub fn set(&mut self, ctx: &Context, enabled: bool) {
        use eframe::egui::WindowLevel;
        if self.checked != enabled {
            self.checked = enabled;
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if enabled {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }
    }
}

pub struct GallerySize {
    pub preferred: Option<[u32; 2]>,
    writer: PreferenceWriter<[u32; 2]>,
    previous: Option<Geometry>,
}

struct Geometry {
    display: (Option<Vec2>, f32),
    size: Vec2,
    state: ResizeState,
}

enum ResizeState {
    Settling(f64),
    Idle,
    Dragging(f64),
}

impl GallerySize {
    pub fn new(preferred: Option<[u32; 2]>, store: Option<Store>) -> Self {
        Self {
            preferred,
            writer: PreferenceWriter::new(store, preferred.unwrap_or_default(), |s, _, value| {
                s.try_set_gallery_window_size(value).map(|()| value)
            }),
            previous: None,
        }
    }

    pub fn observe(
        &mut self,
        ctx: &Context,
        gallery: bool,
        managed: bool,
        live_resize: Option<bool>,
    ) {
        let size = ctx.viewport_rect().size().round();
        let (now, focused, display) = ctx.input(|i| {
            (
                i.time,
                i.viewport().focused,
                (i.viewport().monitor_size, i.pixels_per_point()),
            )
        });
        if managed || !valid(&size) {
            self.previous = None;
            return;
        }
        if !gallery {
            self.flush();
            self.previous = None;
            return;
        }

        if let Some(completed) = live_resize {
            if completed && focused == Some(true) {
                self.writer.save([size.x as u32, size.y as u32]);
            }
            return;
        }

        // Wayland supplies no resize intent. Let initial placement and display
        // changes settle, then coalesce a drag until its last size is stable.
        const QUIET: f64 = 0.25;
        if self
            .previous
            .as_ref()
            .is_some_and(|last| last.display != display)
        {
            self.previous = None;
        }
        let geometry = self.previous.get_or_insert(Geometry {
            display,
            size,
            state: ResizeState::Settling(now),
        });
        if geometry.size != size {
            geometry.size = size;
            // Keyboard focus can return partway through a compositor drag.
            // Once settled, use background sizes only as a baseline for
            // the next focused change.
            geometry.state = match geometry.state {
                ResizeState::Settling(_) => ResizeState::Settling(now),
                _ if focused == Some(true) => ResizeState::Dragging(now),
                _ => ResizeState::Idle,
            };
        }
        let changed_at = match geometry.state {
            ResizeState::Idle => return,
            ResizeState::Settling(time) | ResizeState::Dragging(time) => time,
        };
        let wait = QUIET - (now - changed_at);
        if wait > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        } else {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if let Some(geometry) = &mut self.previous
            && matches!(
                std::mem::replace(&mut geometry.state, ResizeState::Idle),
                ResizeState::Dragging(_)
            )
        {
            self.writer
                .save([geometry.size.x as u32, geometry.size.y as u32]);
        }
    }
}

impl Drop for GallerySize {
    fn drop(&mut self) {
        self.flush();
    }
}

#[derive(Clone, Copy)]
pub struct StartupMonitor {
    pub size: Vec2,
    pub rotated: bool,
}

fn valid(size: &Vec2) -> bool {
    size.is_finite() && size.x >= 1. && size.y >= 1.
}

pub fn place_folder_gallery(
    ctx: &Context,
    startup: Option<StartupMonitor>,
    preferred: Option<[u32; 2]>,
) {
    let current = ctx.input(|i| i.viewport().monitor_size).filter(valid);
    // winit 0.30 reports the raw Wayland mode, even for quarter-turn transforms.
    // Use the rotated hint only when the mode matches that output.
    let monitor = match (current, startup) {
        (Some(size), Some(hint)) if hint.rotated && size == Vec2::new(hint.size.y, hint.size.x) => {
            Some(hint.size)
        }
        (Some(size), _) => Some(size),
        (None, hint) => hint.map(|h| h.size),
    };
    #[cfg(target_os = "macos")]
    let (usable, monitor) = {
        let center = ctx.input(|i| i.viewport().outer_rect.map(|r| r.center()));
        let (usable, screen) = crate::macos::screen_geometry(center);
        (usable, monitor.or(screen))
    };
    #[cfg(not(target_os = "macos"))]
    let usable = None;
    request_gallery(ctx, usable, monitor, preferred);
}

fn request_gallery(
    ctx: &Context,
    usable: Option<Rect>,
    monitor: Option<Vec2>,
    preferred: Option<[u32; 2]>,
) {
    let (size, position) = gallery_placement(usable, monitor, preferred);
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
    if let Some(origin) = position {
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
    }
}

pub fn gallery_placement(
    usable: Option<Rect>,
    monitor: Option<Vec2>,
    preferred: Option<[u32; 2]>,
) -> (Vec2, Option<Pos2>) {
    let preferred = preferred.map(|[w, h]| Vec2::new(w as f32, h as f32));
    let fit = |bounds: Vec2, fraction| {
        let fit_axis = |side: f32, limit: f32| {
            if side > limit { limit * 0.95 } else { side }
        };
        match preferred {
            Some(size) => Vec2::new(fit_axis(size.x, bounds.x), fit_axis(size.y, bounds.y)),
            None => bounds * fraction,
        }
        .round()
    };
    let monitor = monitor.filter(valid);
    if let Some(area) = usable.filter(|rect| rect.is_finite() && valid(&rect.size())) {
        let size = fit(area.size().min(monitor.unwrap_or(area.size())), 0.85);
        (size, Some(area.center() - size * 0.5))
    } else if let Some(size) = monitor {
        (fit(size, 0.8), None)
    } else {
        let fallback = Vec2::new(960., 640.);
        (preferred.map_or(fallback, |size| size.min(fallback)), None)
    }
}

pub fn drag_modifier(modifiers: eframe::egui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.mac_cmd
    } else {
        modifiers.alt
    }
}

// A worker can finish while another viewport is drawing.
#[derive(Clone)]
pub struct Repaint(
    Context,
    eframe::egui::ViewportId,
    Option<std::sync::Weak<std::sync::atomic::AtomicBool>>,
);

impl Repaint {
    #[cfg(target_os = "macos")]
    pub fn deferred(
        ctx: &Context,
        id: eframe::egui::ViewportId,
        registered: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self(ctx.clone(), id, Some(std::sync::Arc::downgrade(registered)))
    }

    pub fn current(ctx: &Context) -> Self {
        Self(ctx.clone(), ctx.viewport_id(), None)
    }

    pub fn request(&self) {
        // A repaint request creates an egui viewport. Until the host submits
        // the sized builder, it polls discovery itself.
        if let Some(flag) = &self.2
            && !flag
                .upgrade()
                .is_some_and(|registered| registered.load(std::sync::atomic::Ordering::Acquire))
        {
            return;
        }
        self.0.request_repaint_of(self.1);
    }
}

impl std::task::Wake for Repaint {
    fn wake(self: std::sync::Arc<Self>) {
        self.request();
    }
}

#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct FullscreenKey {
    armed: bool,
}

#[cfg(target_os = "macos")]
impl FullscreenKey {
    pub fn window_command(
        &mut self,
        ctx: &Context,
        fullscreen: bool,
        enabled: bool,
    ) -> Option<ViewportCommand> {
        let enabled = enabled && !ctx.text_edit_focused();
        ctx.input(|input| {
            let enabled = enabled
                && input.focused
                && input.viewport().focused != Some(false)
                && !input.events.contains(&Event::WindowFocused(false));
            self.armed &= enabled;
            let result = input.events.iter().find_map(|event| {
                let action = command(event, fullscreen);
                // Starting the native transition on press can lose the release,
                // making egui classify the next tap as a held-key repeat.
                match event {
                    Event::Key {
                        key: Key::F,
                        pressed: false,
                        ..
                    } => std::mem::take(&mut self.armed)
                        .then_some(ViewportCommand::Fullscreen(!fullscreen)),
                    Event::Key {
                        key: Key::F,
                        repeat: false,
                        ..
                    } => {
                        self.armed = enabled && action.is_some();
                        None
                    }
                    _ => action,
                }
            });
            // Escape can exit while F is held, or an editor can consume the release.
            self.armed &= result.is_none() && input.key_down(Key::F);
            result
        })
    }
}

pub fn command(event: &Event, fullscreen: bool) -> Option<ViewportCommand> {
    if matches!(event, Event::Text(text) if text == "q") {
        return Some(ViewportCommand::Close);
    }
    let Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    match key {
        Key::F if modifiers.is_none() => Some(ViewportCommand::Fullscreen(!fullscreen)),
        Key::Escape if fullscreen => Some(ViewportCommand::Fullscreen(false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use eframe::egui::Modifiers;

    #[test]
    fn folder_gallery_centers_the_enlarged_window_within_the_visible_frame() {
        let ctx = Context::default();
        let area = Rect::from_min_size(Pos2::new(80., 30.), Vec2::new(1400., 920.));
        let out = ctx.test_pass(Default::default(), |ctx| {
            request_gallery(ctx, Some(area), None, None)
        });
        assert!(
            out.viewport_output[&eframe::egui::ViewportId::ROOT]
                .commands
                .windows(2)
                .any(|commands| commands
                    == [
                        ViewportCommand::InnerSize(Vec2::new(1190., 782.)),
                        ViewportCommand::OuterPosition(Pos2::new(185., 99.)),
                    ])
        );
    }

    #[test]
    fn completion_wakes_the_viewer_that_started_work_even_after_another_draw() {
        use eframe::egui::{RawInput, ViewportId};
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let child = ViewportId::from_hash_of("second");
        let mut input = RawInput {
            viewport_id: child,
            ..Default::default()
        };
        input.viewports.entry(child).or_default();
        let mut wake = None;
        for _ in 0..3 {
            let _ = ctx.test_pass(input.clone(), |ctx| wake = Some(Repaint::current(ctx)));
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |request| sender.send(request.viewport_id).unwrap());
        let _ = ctx.test_pass(Default::default(), |ctx| {
            ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            wake.as_ref().unwrap().request();
        });
        assert!(receiver.try_iter().any(|id| id == child));
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn f_toggles_the_reported_fullscreen_state() {
        let f = press(Key::F, Modifiers::NONE);
        assert_eq!(command(&f, false), Some(ViewportCommand::Fullscreen(true)));
        assert_eq!(command(&f, true), Some(ViewportCommand::Fullscreen(false)));
    }

    #[test]
    fn escape_leaves_fullscreen_and_does_nothing_when_windowed() {
        let esc = press(Key::Escape, Modifiers::NONE);
        assert_eq!(
            command(&esc, true),
            Some(ViewportCommand::Fullscreen(false))
        );
        assert_eq!(command(&esc, false), None);
    }

    #[test]
    fn only_lowercase_q_quits_directly_in_both_states() {
        for fullscreen in [false, true] {
            assert_eq!(
                command(&Event::Text("q".into()), fullscreen),
                Some(ViewportCommand::Close)
            );
            assert_eq!(command(&Event::Text("Q".into()), fullscreen), None);
            assert_eq!(command(&press(Key::Q, Modifiers::SHIFT), fullscreen), None);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn command_w_closes_the_focused_window_and_command_q_belongs_to_appkit() {
        let close = press(Key::W, Modifiers::MAC_CMD | Modifiers::COMMAND);
        let quit = press(Key::Q, Modifiers::MAC_CMD | Modifiers::COMMAND);
        assert_eq!(
            crate::tabs::commands(&[close], &Default::default(), false),
            [crate::tabs::Command::Close]
        );
        assert!(
            crate::tabs::commands(std::slice::from_ref(&quit), &Default::default(), false)
                .is_empty()
        );
        for fullscreen in [false, true] {
            assert_eq!(command(&quit, fullscreen), None);
        }
    }
}
