use crate::{Viewer, ViewerConfig, finder};
use eframe::egui::{self, ViewportCommand, ViewportId};
use std::sync::{Arc, Mutex};

struct Child {
    id: ViewportId,
    viewer: Arc<Mutex<Option<Viewer>>>,
}

pub struct Windows {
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
            bare: matches!(root.session, Ok(None))
                && root.startup.is_none()
                && root.stdin.is_none(),
            root: Some(root),
            children: Vec::new(),
            config,
            viewport,
            next_id: 0,
        }
    }
}

impl eframe::App for Windows {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let mut requests = finder::take_requests().into_iter();
        if std::mem::take(&mut self.bare)
            && let Some(root) = &mut self.root
        {
            root.startup = requests.next();
        }
        for paths in requests {
            let mut viewer = self.config.viewer(ctx);
            viewer.startup = Some(paths);
            self.next_id += 1;
            self.children.push(Child {
                id: ViewportId::from_hash_of(self.next_id),
                viewer: Arc::new(Mutex::new(Some(viewer))),
            });
        }
        self.children
            .retain(|child| child.viewer.lock().unwrap().is_some());
        // eframe exits when its root closes. Retire that viewer immediately,
        // keeping only the hidden native host while other viewers are open.
        if ctx.input(|i| i.viewport().close_requested()) {
            self.root = None;
            if !self.children.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        } else if let Some(root) = &mut self.root {
            root.draw(ctx, Some(frame));
        } else if self.children.is_empty() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        for child in &self.children {
            // Viewer owns an egui context. Capturing it strongly here would form a cycle.
            let state = Arc::downgrade(&child.viewer);
            ctx.show_viewport_deferred(child.id, self.viewport.clone(), move |ctx, _| {
                let Some(state) = state.upgrade() else { return };
                let mut state = state.lock().unwrap();
                if ctx.input(|i| i.viewport().close_requested()) {
                    *state = None;
                    ctx.request_repaint_of(ViewportId::ROOT);
                } else if let Some(viewer) = state.as_mut() {
                    viewer.draw(ctx, None);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OpenPaths, ViewerConfig, memory, path_stream::PathStream, session::Session};
    use eframe::{
        App,
        egui::{self, ViewportCommand, ViewportId},
    };

    fn app(ctx: &egui::Context, session: Option<Session>, stdin: Option<PathStream>) -> Windows {
        ctx.set_embed_viewports(false);
        let config = ViewerConfig {
            budget: memory::Budget::new(1024 * 1024),
            prefetch: [0; 2],
            alpha: false,
        };
        let mut viewer = config.viewer(ctx);
        viewer.session = Ok(session);
        viewer.stdin = stdin;
        Windows::new(viewer, config, Default::default())
    }

    fn draw(ctx: &egui::Context, app: &mut Windows, close: bool) -> egui::FullOutput {
        let mut input = egui::RawInput::default();
        if close {
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .events
                .push(egui::ViewportEvent::Close);
        }
        ctx.run(input, |ctx| {
            app.update(ctx, &mut eframe::Frame::_new_kittest())
        })
    }

    fn open(path: &str) {
        crate::finder::enqueue(OpenPaths {
            first: path.into(),
            remaining: vec![],
        });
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
        let zoom = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Zoom(2.)],
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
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
    ) -> egui::FullOutput {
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
        ctx.run(input, |ctx| cb(ctx))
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
        let result = ctx.run(input, |ctx| {
            app.root.as_mut().unwrap().background.open(ctx);
            app.update(ctx, &mut eframe::Frame::_new_kittest());
        });
        assert!(
            result.viewport_output[&ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::Close)
        );
    }
}
