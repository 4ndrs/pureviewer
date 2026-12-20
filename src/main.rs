mod loader;
mod loading;
mod menu;
mod placeholder;
mod session;
mod view;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

use eframe::egui::{self, Color32, Rect, ViewportCommand};
use loader::{Content, Loader};
use std::time::Instant;

const PRODUCT_NAME: &str = "PureViewer";
const LOADING_SIZE: [f32; 2] = [480., 280.];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // winit builds About, Hide and Quit labels from the process name.
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};
        NSProcessInfo::processInfo().setProcessName(&NSString::from_str(PRODUCT_NAME));
    }

    let mut args = std::env::args_os().skip(1);
    let Some(path) = args.next() else {
        println!("Usage: pureviewer <image-or-directory>");
        return Ok(());
    };
    if args.next().is_some() {
        return Err("Usage: pureviewer <image-or-directory>".into());
    }
    if let Err(error) = pureviewer::preferences::Store::for_user().and_then(|store| store.read()) {
        eprintln!("Cannot load PureViewer preferences: {error}");
    }
    let session = session::Session::open(path.into());
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("pureviewer")
        .with_decorations(cfg!(target_os = "macos"))
        .with_resizable(true)
        .with_inner_size(LOADING_SIZE);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false)
        .with_titlebar_buttons_shown(false)
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
            "../pureviewer.png"
        ))?);
    #[cfg(target_os = "linux")]
    let event_loop = winit::event_loop::EventLoop::with_user_event().build()?;
    #[cfg(target_os = "linux")]
    let (output, drops) = wayland::setup(event_loop.owned_display_handle()).unwrap_or_default();
    #[cfg(target_os = "linux")]
    let viewport = match (&session, output) {
        (Ok(session), Some(output)) => viewport.with_inner_size(startup_size(
            session.current(),
            output.display,
            output.scale,
        )),
        _ => viewport,
    };
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let create: eframe::AppCreator<'_> = Box::new(move |cc| {
        cc.egui_ctx
            .options_mut(|options| options.zoom_with_keyboard = false);
        let loader = Loader::new(cc.egui_ctx.clone());
        #[cfg(target_os = "linux")]
        let drops = drops.map(|listener| listener.attach(cc.egui_ctx.clone()));
        Ok(Box::new(Viewer {
            #[cfg(target_os = "linux")]
            drops,
            menu: Default::default(),
            session,
            loader,
            initial_load: true,
            requested_size: false,
        }))
    });
    #[cfg(target_os = "linux")]
    {
        let mut app = eframe::create_native(PRODUCT_NAME, options, create, &event_loop);
        event_loop.run_app(&mut app)?;
    }
    #[cfg(not(target_os = "linux"))]
    eframe::run_native(PRODUCT_NAME, options, create)?;
    Ok(())
}

struct Viewer {
    #[cfg(target_os = "linux")]
    drops: Option<wayland::Listener>,
    menu: menu::Menu,
    session: Result<session::Session, loading::LoadError>,
    loader: Loader,
    initial_load: bool,
    requested_size: bool,
}

impl eframe::App for Viewer {
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(drops) = &self.drops {
            drops.forward(input);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 1.]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if session::replace_from_drop(&mut self.session, &files) {
            self.menu = Default::default();
            if self.session.is_err() {
                self.loader.clear();
            }
            self.initial_load = true;
            self.requested_size = true;
        }

        if !self.initial_load
            && self.loader.showing_image()
            && let Ok(session) = &mut self.session
        {
            if ctx.input(|i| i.pointer.secondary_pressed()) {
                session.view.cancel_pan();
            }
            match self.menu.show(ctx) {
                Some(menu::Action::Fit) => session.view.fit_to_window(),
                Some(menu::Action::Actual) => session.view.actual_size(),
                Some(menu::Action::Fullscreen) => {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(
                        !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
                    ))
                }
                Some(menu::Action::Close) => ctx.send_viewport_cmd(ViewportCommand::Close),
                None => {}
            }
        }
        if let Some(command) = ctx.input(|input| {
            let fullscreen = input.viewport().fullscreen.unwrap_or(false);
            input
                .events
                .iter()
                .find_map(|event| window::command(event, fullscreen))
        }) {
            ctx.send_viewport_cmd(command);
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
        changed |= session.handle_navigation(ctx);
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

#[cfg(any(test, target_os = "linux"))]
fn startup_size(path: &std::path::Path, display: [f32; 2], scale: f32) -> [f32; 2] {
    // Slow storage must not hold up the first frame indefinitely.
    let path = path.to_owned();
    let (sender, pending) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(size) = loading::display_dimensions(&path) {
            let _ = sender.send(size);
        }
    });
    size_from_probe(pending, display, scale)
}

#[cfg(any(test, target_os = "linux"))]
fn size_from_probe(
    pending: std::sync::mpsc::Receiver<[f32; 2]>,
    display: [f32; 2],
    scale: f32,
) -> [f32; 2] {
    pending
        .recv_timeout(std::time::Duration::from_millis(100))
        .map(|image| view::initial_size(image, scale, display))
        .unwrap_or(LOADING_SIZE)
}

#[test]
fn first_window_uses_oriented_pixels_before_the_first_frame() {
    let path = std::path::Path::new("tests/images/corners-rotate.png");
    assert_eq!(startup_size(path, [2560., 1440.], 1.), [2., 3.]);
}

#[test]
fn slow_metadata_keeps_the_loading_window() {
    let (_sender, pending) = std::sync::mpsc::channel();
    assert_eq!(size_from_probe(pending, [2560., 1440.], 1.), [480., 280.]);
}
