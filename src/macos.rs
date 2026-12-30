pub mod menus;
pub mod window_drag;

use crate::{Viewer, ViewerConfig, finder};
use eframe::egui::{self, ViewportCommand, ViewportId};
use std::sync::{Arc, Mutex};

impl Viewer {
    pub(super) fn window_shadow(&self, ctx: &egui::Context, framed: bool) -> bool {
        if !self.in_image_view() {
            return framed;
        }
        self.image_shadow
            && self.background.settings().current != crate::Background::Transparent
            && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
    }
}

pub fn paint_shadow(ctx: &egui::Context, enabled: bool) {
    let callback = eframe::egui_glow::CallbackFn::new(move |_, _| set_window_shadow(enabled));
    ctx.layer_painter(egui::LayerId::background())
        .add(egui::PaintCallback {
            rect: ctx.viewport_rect(),
            callback: Arc::new(callback),
        });
}

fn set_window_shadow(enabled: bool) {
    unsafe extern "C" {
        fn pureviewer_window_shadow(enabled: bool);
    }
    // SAFETY: the paint callback supplies a current drawable. The bridge
    // checks the AppKit thread and never retains the associated window.
    unsafe { pureviewer_window_shadow(enabled) }
}

pub fn reduce_motion() -> bool {
    unsafe extern "C" {
        fn pureviewer_reduce_motion() -> bool;
    }
    // SAFETY: AppKit checks the main thread and returns a scalar only.
    unsafe { pureviewer_reduce_motion() }
}

pub fn take_live_resize(ctx: &egui::Context) -> bool {
    unsafe extern "C" {
        fn pureviewer_take_live_resize() -> bool;
    }
    // Finder children have no Frame handle. Only the focused viewport can
    // consume a resize from AppKit's key window, even when windows overlap.
    ctx.input(|i| i.viewport().focused == Some(true))
        // SAFETY: AppKit checks the main thread and returns a scalar only.
        && unsafe { pureviewer_take_live_resize() }
}

pub fn screen_geometry(center: Option<egui::Pos2>) -> (Option<egui::Rect>, Option<egui::Vec2>) {
    let (usable, monitor, _) = screen_info(center);
    (usable, monitor)
}

fn screen_info(center: Option<egui::Pos2>) -> (Option<egui::Rect>, Option<egui::Vec2>, f32) {
    unsafe extern "C" {
        fn pureviewer_screen_geometry(has_center: bool, x: f64, y: f64, geometry: *mut f32)
        -> bool;
    }
    let mut geometry = [0.; 7];
    let point = center.unwrap_or_default();
    // SAFETY: AppKit thread, with space for six logical coordinates and dimensions plus scale.
    if unsafe {
        pureviewer_screen_geometry(
            center.is_some(),
            point.x.into(),
            point.y.into(),
            geometry.as_mut_ptr(),
        )
    } {
        let [left, top, w, h, full_w, full_h, scale] = geometry;
        (
            Some(egui::Rect::from_min_size(
                egui::pos2(left, top),
                egui::vec2(w, h),
            )),
            Some(egui::vec2(full_w, full_h)),
            scale,
        )
    } else {
        (None, None, 1.)
    }
}

pub fn opening_viewport(
    viewport: egui::ViewportBuilder,
    dimensions: crate::StartupSize,
    preferred: Option<[u32; 2]>,
) -> egui::ViewportBuilder {
    let (usable, monitor, scale) = screen_info(None);
    if let (crate::StartupSize::Image(image), Some(monitor), Some(area)) =
        (dimensions, monitor, usable)
    {
        let size = egui::Vec2::from(crate::view::initial_size(image, scale, monitor.into()));
        viewport
            .with_inner_size(size)
            .with_position(area.center() - size * 0.5)
    } else {
        crate::gallery_viewport(viewport, usable, monitor, preferred)
    }
}

struct Child {
    id: ViewportId,
    registered: Arc<std::sync::atomic::AtomicBool>,
    viewport: egui::ViewportBuilder,
    pending: Option<(std::time::Instant, Option<crate::startup::Probe>)>,
    viewer: Arc<Mutex<Option<Viewer>>>,
}

pub struct Windows {
    retired_root: Vec<(u64, crate::memory::Reservation)>,
    retired_children: Arc<Mutex<Vec<crate::memory::Reservation>>>,
    filter: Option<crate::downscale::Filter>,
    root: Option<Viewer>,
    children: Vec<Child>,
    config: ViewerConfig,
    viewport: egui::ViewportBuilder,
    next_id: u64,
    bare: bool,
}

impl Windows {
    pub fn new(root: Viewer, config: ViewerConfig, viewport: egui::ViewportBuilder) -> Self {
        Self {
            bare: !root.requested_size
                && matches!(root.session, Ok(None))
                && root.startup.is_none()
                && root.stdin.is_none(),
            retired_root: Vec::new(),
            retired_children: Default::default(),
            filter: root.filter,
            root: Some(root),
            children: Vec::new(),
            config,
            viewport,
            next_id: 0,
        }
    }
}

// Keep drawing a closing window until Recent acknowledges its queued writes.
fn ready_to_close(ctx: &egui::Context, viewer: Option<&Viewer>) -> bool {
    ctx.input(|i| i.viewport().close_requested())
        && viewer
            .is_none_or(|viewer| !viewer.manager_dirty() && !viewer.recent.has_pending_writes())
}

impl eframe::App for Windows {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(filter), Some(gl)) = (self.filter.take(), gl) {
            filter.destroy(gl);
        }
        // AppKit quits all remaining viewers together. Pick one while
        // their tabs are still intact, independent of cleanup order.
        {
            let children: Vec<_> = self
                .children
                .iter()
                .map(|c| c.viewer.lock().unwrap())
                .collect();
            let mut candidates: Vec<_> = self
                .root
                .iter()
                .chain(children.iter().filter_map(|v| v.as_ref()))
                .collect();
            candidates.sort_by_key(|v| std::cmp::Reverse(v.last_focus));
            Viewer::save_recovery_on_exit(candidates);
        }
        if let Some(root) = &mut self.root {
            root.on_exit(None);
        }
        for child in &self.children {
            if let Some(viewer) = child.viewer.lock().unwrap().as_mut() {
                viewer.on_exit(None);
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // A deferred child closes in its own paint. By the next root
        // update its texture frees have run. Root logic can also run
        // without painting, so wait for an actual frame to finish.
        let frame_nr = ctx.cumulative_frame_nr();
        self.retired_children.lock().unwrap().clear();
        self.retired_root
            .retain(|(through, _)| *through >= frame_nr);
        let root_hidden = ctx.input(|i| i.viewport().visible() == Some(false));
        let hidden = ctx.input(|i| i.raw.viewports.values().all(|v| v.visible() == Some(false)));
        let requests = finder::take_requests();
        // When all windows are hidden, only logic runs. Creating a Finder
        // viewport needs one UI pass without restoring the initial window.
        if hidden && (!requests.is_empty() || self.children.iter().any(|c| c.pending.is_some())) {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
        let mut requests = requests.into_iter();
        let fit = requests.len() > 0
            && self
                .config
                .store
                .as_ref()
                .and_then(|store| store.read().ok())
                .is_some_and(|p| p.fit_window_to_image);
        if std::mem::take(&mut self.bare)
            && let Some(root) = &mut self.root
        {
            // A cold Finder request has priority over ordinary recovery.
            let start = if let Some((start, paths)) = requests.next() {
                root.startup = Some(paths);
                root.requested_size = true;
                Some(start)
            } else {
                root.restore_previous_tabs(ctx);
                None
            };
            // Only the very first pass can reuse the hidden, empty launch window.
            if (start.is_some() || root.opening.restored.is_some())
                && let Some(window) = frame.winit_window()
            {
                let dimensions = if let Some(start) = start.filter(|_| fit) {
                    if let Some((path, _)) = root
                        .startup
                        .as_ref()
                        .and_then(crate::OpenPaths::single_path)
                    {
                        crate::startup::Probe::file(
                            start,
                            path.to_owned(),
                            self.config.budget.clone(),
                        )
                        .wait()
                    } else {
                        root.first_selection(ctx, start, self.config.budget.clone())
                    }
                } else {
                    crate::StartupSize::Gallery
                };
                let viewport =
                    opening_viewport(Default::default(), dimensions, root.gallery_size.preferred);
                let scale = window.scale_factor() as f32;
                if let Some(size) = viewport.inner_size {
                    let mut physical = window.inner_size();
                    physical.width = (size.x * scale).round().max(1.) as u32;
                    physical.height = (size.y * scale).round().max(1.) as u32;
                    let _ = window.request_inner_size(physical);
                }
                if let (Some(pos), Ok(mut physical)) = (viewport.position, window.outer_position())
                {
                    physical.x = (pos.x * scale).round() as i32;
                    physical.y = (pos.y * scale).round() as i32;
                    window.set_outer_position(physical);
                }
            }
        }
        // Finder children wait offscreen. Poll without blocking any existing viewer.
        for child in &mut self.children {
            let Some((start, probe)) = &mut child.pending else {
                continue;
            };
            let mut state = child.viewer.lock().unwrap();
            let Some(viewer) = state.as_mut() else {
                continue;
            };
            let result = if let Some(probe) = probe {
                probe.poll()
            } else if start.elapsed() >= crate::startup::LIMIT {
                Some(crate::StartupSize::Gallery)
            } else {
                viewer.opening.update(ctx, &mut viewer.session);
                match &viewer.session {
                    Ok(Some(session)) => {
                        *probe = Some(crate::startup::Probe::file(
                            *start,
                            session.current().to_owned(),
                            self.config.budget.clone(),
                        ));
                        None
                    }
                    Err(_) => Some(crate::StartupSize::Gallery),
                    Ok(None) => None,
                }
            };
            if let Some(size) = result {
                child.viewport =
                    opening_viewport(self.viewport.clone(), size, viewer.gallery_size.preferred);
                child.pending = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(2));
            }
        }
        for (start, paths) in requests {
            self.next_id += 1;
            let id = ViewportId::from_hash_of(self.next_id);
            let mut viewer = self.config.viewer(ctx, id);
            viewer.filter = self.filter;
            let mut probe = None;
            let registered = Arc::default();
            if fit && paths.single_path().is_none() {
                viewer.opening.submit_to(
                    paths,
                    crate::window::Repaint::deferred(ctx, id, &registered),
                );
            } else {
                if fit {
                    probe = Some(crate::startup::Probe::file(
                        start,
                        paths.first.clone(),
                        self.config.budget.clone(),
                    ));
                }
                viewer.startup = Some(paths);
            }
            if fit {
                ctx.request_repaint();
            }
            viewer.requested_size = true;
            self.children.push(Child {
                id,
                registered,
                pending: fit.then_some((start, probe)),
                viewport: opening_viewport(
                    self.viewport.clone(),
                    crate::StartupSize::Gallery,
                    viewer.gallery_size.preferred,
                ),
                viewer: Arc::new(Mutex::new(Some(viewer))),
            });
        }
        self.children
            .retain(|child| child.viewer.lock().unwrap().is_some());
        // eframe exits when its root closes. Keep the hidden native host
        // while other viewers are open.
        if ready_to_close(ctx, self.root.as_ref()) {
            if let Some(root) = &mut self.root {
                Viewer::save_recovery_on_exit([&*root]);
                root.always_on_top.set(ctx, false);
                // A visible child can keep the hidden root's UI ticking
                // without Glow painting it. In that case the frees are
                // queued until the next forced paint.
                let through = frame_nr + u64::from(root_hidden);
                let retired = root.loader.close_window(ctx);
                self.retired_root
                    .extend(retired.map(|hold| (through, hold)));
            }
            self.root = None;
            if !self.children.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        } else if let Some(root) = &mut self.root {
            if hidden {
                root.recent.poll_history(ctx);
            }
        } else if self.children.is_empty() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if !self.retired_root.is_empty() && !self.children.is_empty() {
            if root_hidden {
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            }
            ctx.request_repaint();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(root) = &mut self.root {
            root.draw(ui, Some(frame));
        }
        for child in &self.children {
            if child.pending.is_some() {
                continue;
            }
            // Viewer owns an egui context. Capturing it strongly here would form a cycle.
            let state = Arc::downgrade(&child.viewer);
            let closing = self.retired_children.clone();
            ui.ctx()
                .show_viewport_deferred(child.id, child.viewport.clone(), move |ui, _| {
                    let ctx = ui.ctx();
                    let Some(state) = state.upgrade() else { return };
                    let mut state = state.lock().unwrap();
                    if ready_to_close(ctx, state.as_ref()) {
                        if let Some(mut viewer) = state.take() {
                            Viewer::save_recovery_on_exit([&viewer]);
                            let retired = viewer.loader.close_window(ctx);
                            closing.lock().unwrap().extend(retired);
                        }
                        ctx.request_repaint_of(ViewportId::ROOT);
                    } else if let Some(viewer) = state.as_mut() {
                        viewer.draw(ui, None);
                    }
                });
            child
                .registered
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    mod fullscreen;
    mod menus;
    mod pin;
    use super::*;
    use crate::test_ui::TestContext;
    use crate::{
        Depth, OpenPaths, ViewerConfig, memory, path_stream::PathStream, session::Session,
    };
    use eframe::{
        App,
        egui::{self, ViewportCommand, ViewportId},
    };

    fn app(ctx: &egui::Context, session: Option<Session>, stdin: Option<PathStream>) -> Windows {
        ctx.set_embed_viewports(false);
        let config = ViewerConfig {
            store: None,
            // Root and Finder windows can each need over 1 MiB of PNG scratch at once.
            budget: memory::Budget::new(4 << 20),
            prefetch: [0; 2],
            alpha: false,
        };
        let mut viewer = config.viewer(ctx, ViewportId::ROOT);
        viewer.session = Ok(session);
        viewer.stdin = stdin;
        Windows::new(viewer, config, Default::default())
    }

    fn run(app: &mut Windows, ui: &mut egui::Ui) {
        let mut frame = eframe::Frame::_new_kittest();
        app.logic(ui.ctx(), &mut frame);
        app.ui(ui, &mut frame);
    }

    fn draw(ctx: &egui::Context, app: &mut Windows, close: bool) -> crate::test_ui::TestOutput {
        let mut input = egui::RawInput::default();
        if close {
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
        }
        ctx.test_ui(input, |ui| run(app, ui))
    }

    fn open(path: &str) {
        crate::finder::enqueue(OpenPaths::new(path.into(), vec![], Depth::Shallow));
    }

    #[test]
    fn cold_open_uses_the_initial_window_and_running_opens_leave_it_in_place() {
        let ctx = egui::Context::default();
        open("tests/images/corners-rotate.png");
        let mut app = app(&ctx, None, None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let image = |output: &egui::FullOutput| {
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.calc_bounds())),
                _ => None,
            })
        };
        let original = loop {
            let first = draw(&ctx, &mut app, false);
            assert_eq!(first.viewport_output.len(), 1);
            if let Some(image) = image(&first) {
                break image;
            }
            assert!(std::time::Instant::now() < deadline, "cold open stalled");
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        let zoom = ctx.test_ui(
            egui::RawInput {
                events: vec![egui::Event::Zoom(2.)],
                ..Default::default()
            },
            |ui| run(&mut app, ui),
        );
        let zoomed = image(&zoom).unwrap();
        assert!(zoomed.1.width() > original.1.width());

        open("missing.jpg");
        let second = draw(&ctx, &mut app, false);
        assert_eq!(second.viewport_output.len(), 2);
        let child = *second
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        loop {
            let error = draw_child(&ctx, &second, child, false);
            if error.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "missing.jpg"),
            ) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "error placeholder missing"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        draw_child(&ctx, &second, child, true);
        let after = draw(&ctx, &mut app, false);
        assert_eq!(image(&after), Some(zoomed));
        assert!(
            !after.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }

    fn draw_child(
        ctx: &egui::Context,
        output: &egui::FullOutput,
        child: ViewportId,
        close: bool,
    ) -> crate::test_ui::TestOutput {
        let cb = output.viewport_output[&child]
            .viewport_ui_cb
            .as_ref()
            .unwrap();
        let mut input = egui::RawInput {
            viewport_id: child,
            ..Default::default()
        };
        let info = input.viewports.entry(child).or_default();
        if close {
            info.events.push(egui::ViewportEvent::Close);
        }
        ctx.test_ui(input, |ui| cb(ui))
    }

    #[test]
    fn finder_fit_keeps_the_existing_viewer_while_a_selection_is_prepared() {
        let ctx = egui::Context::default();
        let mut app = app(
            &ctx,
            Some(Session::single_file("tests/images/red.png".into())),
            None,
        );
        open("tests/images/red.png");
        let visible = draw(&ctx, &mut app, false);
        let existing = *visible
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let original = store.read().unwrap().settings();
        let mut fit = original;
        fit.fit_window_to_image = true;
        store.save_settings(original, fit).unwrap();
        app.config.store = Some(store);
        finder::enqueue(OpenPaths::new(
            "tests/images/corners-rotate.png".into(),
            vec!["tests/images/red.png".into()],
            Depth::Shallow,
        ));
        let first = draw(&ctx, &mut app, false);
        assert_eq!(first.viewport_output.len(), 2);
        std::thread::sleep(std::time::Duration::from_millis(15));
        let intervening = draw_child(&ctx, &first, existing, false);
        assert_eq!(
            intervening.viewport_output.len(),
            2,
            "discovery registered a window before placement"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let frame = draw(&ctx, &mut app, false);
            if let Some((&id, child)) = frame
                .viewport_output
                .iter()
                .find(|(id, _)| **id != ViewportId::ROOT && **id != existing)
            {
                assert_eq!(
                    child.builder.inner_size,
                    opening_viewport(
                        Default::default(),
                        crate::StartupSize::Image([2., 3.]),
                        None
                    )
                    .inner_size
                );
                let out = draw_child(&ctx, &frame, id, false);
                assert!(
                    !out.viewport_output[&id]
                        .commands
                        .iter()
                        .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline);
        }
    }

    #[test]
    fn finder_folder_sizes_its_own_window_after_an_explicit_gallery_launch() {
        let ctx = egui::Context::default();
        let image = Session::single_file("tests/images/red.png".into());
        let mut app = app(&ctx, Some(image), None);
        let root = app.root.as_mut().unwrap();
        root.gallery.visible = true;
        root.requested_size = true;
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.try_set_gallery_window_size([1110, 710]).unwrap();
        app.config.store = Some(store);
        open("tests/images");
        let drawn = draw(&ctx, &mut app, false);
        assert!(
            !drawn.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
        let (&id, child) = drawn
            .viewport_output
            .iter()
            .find(|(id, _)| **id != ViewportId::ROOT)
            .unwrap();
        let (usable, monitor) = screen_geometry(None);
        assert_eq!(
            child.builder.inner_size,
            Some(crate::window::gallery_placement(usable, monitor, Some([1110, 710])).0)
        );
        let out = draw_child(&ctx, &drawn, id, false);
        assert!(
            !out.viewport_output[&id]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
    }

    #[test]
    fn waiting_for_stdin_does_not_open_the_empty_window_menu() {
        let ctx = egui::Context::default();
        let (reader, _producer) = std::os::unix::net::UnixStream::pair().unwrap();
        let stream = PathStream::start(&ctx, b'\n', move || std::io::BufReader::new(reader));
        let mut app = app(&ctx, None, Some(stream));
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::PointerButton {
            pos: egui::pos2(40., 40.),
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: Default::default(),
        });
        let _ = ctx.test_ui(input, |ui| run(&mut app, ui));
        assert!(!app.root.as_ref().unwrap().menu.is_open());
    }

    #[test]
    fn finder_opens_separately_while_stdin_waits_for_its_first_path() {
        use std::{
            io::{BufReader, Write},
            os::unix::net::UnixStream,
        };

        let ctx = egui::Context::default();
        let (reader, mut producer) = UnixStream::pair().unwrap();
        let stream = PathStream::start(&ctx, b'\n', move || BufReader::new(reader));
        let mut app = app(&ctx, None, Some(stream));
        open("missing.jpg");
        let initial = draw(&ctx, &mut app, false);
        assert_eq!(initial.viewport_output.len(), 2);

        producer
            .write_all(b"tests/images/corners-rotate.png\n")
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let root = draw(&ctx, &mut app, false);
            if root
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "stdin image missing");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn finder_opens_another_window_when_the_initial_window_is_minimized() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx, None, None);
        draw(&ctx, &mut app, false);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .minimized = Some(true);
        open("second.png");

        // With no visible windows eframe runs logic alone until we ask for a frame.
        let hidden = ctx.run_logic(&input, |ctx| {
            app.logic(ctx, &mut eframe::Frame::_new_kittest())
        });
        assert!(
            hidden.viewport_commands.get(&ViewportId::ROOT).is_some_and(
                |commands| commands.contains(&ViewportCommand::RequestPaintWhileHidden)
            )
        );
        let opened = ctx.test_ui(input, |ui| run(&mut app, ui));
        assert_eq!(opened.viewport_output.len(), 2);
    }

    #[test]
    fn closing_either_window_keeps_the_texture_charged_through_its_free() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx, Some(Session::single_file("root.png".into())), None);
        let budget = memory::Budget::new(1024);
        let loaded = || {
            crate::loader::immediate(Ok((
                egui::ColorImage::filled([4, 4], egui::Color32::RED),
                budget.reserve(256).unwrap(),
                Default::default(),
            )))
        };
        app.root.as_mut().unwrap().loader = loaded();
        open("child.png");
        let initial = draw(&ctx, &mut app, false);
        let child = app.children[0].id;
        {
            let mut state = app.children[0].viewer.lock().unwrap();
            let viewer = state.as_mut().unwrap();
            viewer.startup = None;
            viewer.session = Ok(Some(Session::single_file("child.png".into())));
            viewer.loader = loaded();
        }
        draw_child(&ctx, &initial, child, false);
        let used = || budget.try_reserve(budget.limit()).err().unwrap_or_default();
        assert_eq!(used(), 256);
        // A visible child keeps a minimized root's UI ticking, but Glow
        // queues its texture deltas until a window actually paints.
        let mut input = egui::RawInput::default();
        input.viewports.entry(child).or_default().minimized = Some(false);
        let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
        root.minimized = Some(true);
        root.events.push(egui::ViewportEvent::Close);
        let closed = ctx.test_ui(input, |ui| run(&mut app, ui));
        assert!(!closed.textures_delta.free.is_empty());
        assert!(
            closed.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::RequestPaintWhileHidden)
        );
        assert_eq!(used(), 256);
        draw(&ctx, &mut app, false);
        assert_eq!(used(), 256);
        let next = draw(&ctx, &mut app, false);
        assert_eq!(used(), 128);
        let closed = draw_child(&ctx, &next, child, true);
        assert!(!closed.textures_delta.free.is_empty());
        assert_eq!(used(), 128);
        draw(&ctx, &mut app, false);
        assert_eq!(used(), 0);
    }

    #[test]
    fn closing_the_initial_cli_window_keeps_finder_alive_until_the_last_close() {
        let ctx = egui::Context::default();
        open("missing.jpg");
        let mut app = app(
            &ctx,
            Some(Session::open("pureviewer.png".into()).unwrap()),
            None,
        );
        let initial = draw(&ctx, &mut app, false);
        assert_eq!(initial.viewport_output.len(), 2);
        let child = *initial
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        let hidden = draw(&ctx, &mut app, true);
        let commands = &hidden.viewport_output[&ViewportId::ROOT].commands;
        assert!(commands.contains(&ViewportCommand::CancelClose));
        assert!(commands.contains(&ViewportCommand::Visible(false)));
        assert!(hidden.viewport_output.contains_key(&child));

        draw_child(&ctx, &hidden, child, true);
        let last = draw(&ctx, &mut app, false);
        assert!(
            last.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }

    #[test]
    fn closing_the_hidden_initial_window_waits_for_its_recent_image() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let path = dir.path().join("recent.png");
        let ctx = egui::Context::default();
        let mut app = app(&ctx, None, None);
        app.config.store = Some(store.clone());
        app.root = Some(app.config.viewer(&ctx, ViewportId::ROOT));
        draw(&ctx, &mut app, false);
        open("second.png");
        let initial = draw(&ctx, &mut app, false);
        let child = *initial
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .minimized = Some(true);
        input.viewports.entry(child).or_default().minimized = Some(true);
        let tick = |app: &mut Windows, close| {
            let mut input = input.clone();
            let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
            if close {
                root.events.push(egui::ViewportEvent::Close);
            }
            ctx.run_logic(&input, |ctx| {
                app.logic(ctx, &mut eframe::Frame::_new_kittest())
            })
            .viewport_commands
            .remove(&ViewportId::ROOT)
            .unwrap_or_default()
        };
        store
            .with_history_enabled(|| {
                app.root.as_mut().unwrap().recent.present(1, &path);
                assert!(tick(&mut app, true).contains(&ViewportCommand::CancelClose));
                Ok(())
            })
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !tick(&mut app, false).contains(&ViewportCommand::Close) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let hidden = tick(&mut app, true);
        assert!(hidden.contains(&ViewportCommand::CancelClose));
        assert!(hidden.contains(&ViewportCommand::Visible(false)));
        let resumed = draw(&ctx, &mut app, false);
        assert!(resumed.viewport_output.contains_key(&child));
        assert!(
            !resumed.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
        assert_eq!(store.history().unwrap().paths, [path]);
    }

    #[test]
    fn closing_a_finder_window_waits_for_its_displayed_image_to_be_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut app = app(
            &ctx,
            Some(Session::open("missing.jpg".into()).unwrap()),
            None,
        );
        app.config.store = Some(store.clone());
        let path = std::path::absolute("tests/images/corners-rotate.png").unwrap();
        open(path.to_str().unwrap());
        let initial = draw(&ctx, &mut app, false);
        let child = *initial
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let (wake, repaint) = std::sync::mpsc::channel();
        store
            .with_history_enabled(|| {
                loop {
                    let frame = draw_child(&ctx, &initial, child, false);
                    if frame
                        .shapes
                        .iter()
                        .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
                    {
                        break;
                    }
                    assert!(
                        std::time::Instant::now() < deadline,
                        "Finder image never displayed"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let closing = draw_child(&ctx, &initial, child, true);
                assert!(
                    closing.viewport_output[&child]
                        .commands
                        .contains(&ViewportCommand::CancelClose)
                );
                // Drain scheduled repaints before allowing the history worker to finish.
                for _ in 0..3 {
                    draw_child(&ctx, &initial, child, false);
                }
                ctx.set_request_repaint_callback(move |request| {
                    if request.viewport_id == child {
                        let _ = wake.send(());
                    }
                });
                Ok(())
            })
            .unwrap();
        repaint
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("history did not wake its Finder window");
        loop {
            let frame = draw_child(&ctx, &initial, child, false);
            if frame.viewport_output[&child]
                .commands
                .contains(&ViewportCommand::Close)
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Finder window never closed"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(store.history().unwrap().paths, [path]);
    }

    #[test]
    fn quit_restores_the_last_focused_eligible_window_and_finder_wins_cold_launch() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let mut settings = store.read().unwrap().settings();
        let before = settings;
        settings.restore_previous_tabs = true;
        store.save_settings(before, settings).unwrap();
        let launch = || {
            let mut windows = app(&ctx, None, None);
            windows.config.store = Some(store.clone());
            windows.root = Some(windows.config.viewer(&ctx, ViewportId::ROOT));
            windows
        };
        let mut windows = launch();
        open("tests/images/red.png");
        open("tests/images/corners-rotate.png");
        draw(&ctx, &mut windows, false);
        let prepare = |v: &mut Viewer, path: &str| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
            for new in [false, true] {
                if new {
                    ctx.test_ui(
                        egui::RawInput {
                            events: [true, false]
                                .map(|pressed| egui::Event::Key {
                                    key: egui::Key::T,
                                    modifiers: egui::Modifiers::COMMAND,
                                    pressed,
                                    repeat: false,
                                    physical_key: None,
                                })
                                .into(),
                            ..Default::default()
                        },
                        |ui| v.draw(ui, None),
                    );
                    v.replace_collection(&ctx, OpenPaths::new(path.into(), vec![], Depth::Shallow));
                }
                loop {
                    ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
                    if matches!(v.session, Ok(Some(_))) {
                        break;
                    }
                    assert!(std::time::Instant::now() < deadline);
                }
            }
            ctx.test_ui(
                egui::RawInput {
                    events: vec![egui::Event::WindowFocused(true)],
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
        };
        prepare(
            windows.children[0].viewer.lock().unwrap().as_mut().unwrap(),
            "tests/images/corners-rotate.png",
        );
        prepare(windows.root.as_mut().unwrap(), "tests/images/red.png");
        windows.on_exit(None);
        let mut finder = launch();
        open("tests/images/corners-rotate.png");
        draw(&ctx, &mut finder, false);
        let requested = finder.root.as_ref().unwrap();
        assert_eq!(
            requested.opening.name.as_deref(),
            Some("corners-rotate.png")
        );
        assert!(requested.opening.restored.is_none());
        let mut ordinary = launch();
        draw(&ctx, &mut ordinary, false);
        assert_eq!(
            ordinary.root.unwrap().opening.name.as_deref(),
            Some("red.png")
        );
    }

    #[test]
    fn application_quit_saves_recent_images_from_root_and_finder_windows() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut app = app(&ctx, None, None);
        app.config.store = Some(store.clone());
        app.root = Some(app.config.viewer(&ctx, ViewportId::ROOT));
        let root_path = std::path::absolute("tests/images/corners-rotate.png").unwrap();
        let child_path = dir.path().join("second.png");
        std::fs::copy(&root_path, &child_path).unwrap();
        open(root_path.to_str().unwrap());
        open(child_path.to_str().unwrap());
        let initial = draw(&ctx, &mut app, false);
        let child = *initial
            .viewport_output
            .keys()
            .find(|id| **id != ViewportId::ROOT)
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let displayed = |frame: &egui::FullOutput| {
            frame
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
        };
        // Queue both writes before either worker can publish an update.
        std::thread::scope(|scope| {
            let (done, finished) = std::sync::mpsc::channel();
            store
                .with_history_enabled(|| {
                    let mut first = displayed(&initial);
                    let mut second = false;
                    while !first || !second {
                        first |= displayed(&draw(&ctx, &mut app, false));
                        second |= displayed(&draw_child(&ctx, &initial, child, false));
                        assert!(
                            std::time::Instant::now() < deadline,
                            "images never displayed"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    scope.spawn(move || {
                        app.on_exit(None);
                        let _ = done.send(());
                    });
                    assert_eq!(
                        finished.recv_timeout(std::time::Duration::from_millis(30)),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    );
                    Ok(())
                })
                .unwrap();
            finished
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
        });
        let paths = store.history().unwrap().paths;
        assert!(paths.contains(&root_path));
        assert!(paths.contains(&child_path));
    }

    #[test]
    fn command_w_still_closes_a_fullscreen_window_with_background_choices_open() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx, None, None);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .fullscreen = Some(true);
        input.events.push(egui::Event::Key {
            key: egui::Key::W,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND,
        });
        let result = ctx.test_ui(input, |ui| {
            app.root.as_mut().unwrap().background.open(ui.ctx());
            run(&mut app, ui);
        });
        assert!(
            result.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }
}
