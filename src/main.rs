mod loader;
mod loading;
mod placeholder;
mod session;
mod view;
#[cfg(any(target_os = "linux", test))]
mod wayland;
mod window;

use eframe::egui::{self, Color32, Rect, ViewportCommand};
use loader::{Content, Loader};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let Some(path) = args.next() else {
        println!("Usage: pureviewer <image-or-directory>");
        return Ok(());
    };
    if args.next().is_some() {
        return Err("Usage: pureviewer <image-or-directory>".into());
    }
    let viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size([480., 280.]);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "PureViewer",
        options,
        Box::new(move |cc| {
            cc.egui_ctx
                .options_mut(|options| options.zoom_with_keyboard = false);
            let loader = Loader::new(cc.egui_ctx.clone());
            #[cfg(target_os = "linux")]
            let drops = {
                // winit 0.30 does not deliver file drops on Wayland.
                let ctx = cc.egui_ctx.clone();
                let drops = guth_wayland_dnd::FileDnd::attach(cc, move || ctx.request_repaint());
                if let Some(source) = &drops {
                    source.set_incoming_drop_policy(false, guth_wayland_dnd::DropAction::Copy);
                }
                drops
            };
            Ok(Box::new(Viewer {
                #[cfg(target_os = "linux")]
                drops,
                session: session::Session::open(path.into()),
                loader,
                initial_load: true,
                requested_size: false,
            }))
        }),
    )?;
    Ok(())
}

struct Viewer {
    #[cfg(target_os = "linux")]
    drops: Option<guth_wayland_dnd::FileDnd>,
    session: Result<session::Session, loading::LoadError>,
    loader: Loader,
    initial_load: bool,
    requested_size: bool,
}

impl eframe::App for Viewer {
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(source) = &self.drops {
            for event in source.poll() {
                wayland::forward_drop(event, input);
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        // Stop the worker while the native window is still alive.
        self.drops.take();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 1.]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(command) = ctx.input(|input| {
            let fullscreen = input.viewport().fullscreen.unwrap_or(false);
            input
                .events
                .iter()
                .find_map(|event| window::command(event, fullscreen))
        }) {
            ctx.send_viewport_cmd(command);
        }

        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if session::replace_from_drop(&mut self.session, &files) {
            if self.session.is_err() {
                self.loader.clear();
            }
            self.initial_load = true;
            self.requested_size = true;
        }

        // The backend supplies its texture limit with the first frame.
        let session = match &mut self.session {
            Ok(session) => session,
            Err(error) => {
                // Drain any worker from the previous session without uploading it.
                self.loader.poll(ctx, Instant::now());
                return placeholder::show(ctx, error);
            }
        };
        let mut changed = std::mem::take(&mut self.initial_load);
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    changed |= session.navigate(*key);
                }
            }
        });
        if changed {
            self.loader
                .request(session.current().to_owned(), Instant::now());
        }
        let texture = match self.loader.poll(ctx, Instant::now()) {
            Content::Image(texture) => texture,
            Content::Error(error) => return placeholder::show(ctx, error),
            Content::Waiting(delay) => {
                ctx.request_repaint_after(*delay);
                return placeholder::drag_window(ctx);
            }
            Content::Loading => return placeholder::loading(ctx),
        };
        let image = texture.size_vec2();
        let scale = ctx.pixels_per_point();
        // Request once so later compositor and user resizes always win.
        if !self.requested_size
            && let Some(display) = ctx.input(|i| i.viewport().monitor_size)
        {
            let size = view::initial_size(image.into(), scale, display.into());
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size.into()));
            self.requested_size = true;
        }

        let window = ctx.content_rect();
        let target = ctx.input(|input| session.view.update(image, window, scale, &input.events));
        if session.view.take_window_drag() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        ctx.layer_painter(egui::LayerId::background()).image(
            texture.id(),
            target,
            uv,
            Color32::WHITE,
        );
    }
}
