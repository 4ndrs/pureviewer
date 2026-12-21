mod background;
mod empty;
mod file_info;
mod loader;
mod loading;
mod memory;
mod menu;
mod placeholder;
mod rotation;
mod session;
mod view;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

use eframe::egui::{self, Color32, ViewportCommand};
use loader::{Content, Loader};
use std::time::Instant;

const PRODUCT_NAME: &str = "PureViewer";
const LOADING_SIZE: [f32; 2] = [480., 280.];

const USAGE: &str = "Usage: pureviewer [image-or-directory]";

#[derive(Debug, PartialEq)]
enum Launch {
    Empty,
    Help,
    Open(std::path::PathBuf),
}

fn launch(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Launch, &'static str> {
    let mut args = args.into_iter();
    match (args.next(), args.next()) {
        (None, None) => Ok(Launch::Empty),
        (Some(arg), None) if arg == "--help" => Ok(Launch::Help),
        (Some(arg), None) if !arg.as_encoded_bytes().starts_with(b"-") => {
            Ok(Launch::Open(arg.into()))
        }
        _ => Err(USAGE),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = match launch(std::env::args_os().skip(1))? {
        Launch::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        Launch::Open(path) => session::Session::open(path).map(Some),
        Launch::Empty => Ok(None),
    };
    // winit builds About, Hide and Quit labels from the process name.
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};
        NSProcessInfo::processInfo().setProcessName(&NSString::from_str(PRODUCT_NAME));
    }

    use pureviewer::preferences::{DEFAULT_MEMORY_BUDGET_MIB, MIB, Store};
    let (budget_mib, prefetch, show_file_path) =
        match Store::for_user().and_then(|store| store.read()) {
            Ok(preferences) => (
                preferences.memory_budget_mib,
                [preferences.prefetch_backward, preferences.prefetch_forward],
                preferences.show_file_path,
            ),
            Err(error) => {
                eprintln!("Cannot load PureViewer preferences: {error}");
                (DEFAULT_MEMORY_BUDGET_MIB, [0, 0], false)
            }
        };
    let budget = memory::Budget::new(budget_mib * MIB);
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("pureviewer")
        .with_decorations(cfg!(target_os = "macos"))
        .with_transparent(true)
        .with_mouse_passthrough(false)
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
        (Ok(Some(session)), Some(output)) => viewport.with_inner_size(startup_size(
            session.current(),
            output.display,
            output.scale,
            budget.clone(),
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
        let loader = Loader::new(cc.egui_ctx.clone(), budget);
        #[cfg(target_os = "linux")]
        let drops = drops.map(|listener| listener.attach(cc.egui_ctx.clone()));
        Ok(Box::new(Viewer {
            #[cfg(target_os = "linux")]
            drops,
            menu: Default::default(),
            session,
            loader,
            prefetch,
            show_file_path,
            picker: Default::default(),
            initial_load: true,
            requested_size: false,
            background: background::Canvas::new(cc),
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
    session: Result<Option<session::Session>, loading::LoadError>,
    loader: Loader,
    prefetch: [usize; 2],
    show_file_path: bool,
    picker: empty::Picker,
    initial_load: bool,
    requested_size: bool,
    background: background::Canvas,
}

impl eframe::App for Viewer {
    #[cfg(target_os = "linux")]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(drops) = &self.drops {
            drops.forward(input);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Keep prompts and status text on black until an image is available.
        let painter = ctx.layer_painter(egui::LayerId::background());
        let base = painter.rect_filled(ctx.content_rect(), 0., Color32::BLACK);
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if session::replace_from_drop(&mut self.session, &files) {
            self.menu = Default::default();
            self.background.dismiss();
            self.picker = Default::default();
            if self.session.is_err() {
                self.loader.clear(ctx);
            }
            self.initial_load = true;
            self.requested_size = true;
        }

        self.background.interact(ctx);
        if !self.initial_load
            && self.loader.showing_image()
            && let Ok(Some(session)) = &mut self.session
        {
            if ctx.input(|i| i.pointer.secondary_pressed()) {
                session.view.cancel_pan();
            }
            let file_info = self.loader.file_info();
            match self.menu.show(ctx, file_info.as_ref(), self.show_file_path) {
                Some(menu::Action::TogglePath) => {
                    self.show_file_path = !self.show_file_path;
                    if let Err(error) = pureviewer::preferences::Store::for_user()
                        .and_then(|store| store.set_show_file_path(self.show_file_path))
                    {
                        eprintln!("Cannot save PureViewer file path preference: {error}");
                    }
                }
                Some(menu::Action::CopyFilePath) => {
                    if let Some(info) = file_info {
                        info.copy_path(ctx);
                    }
                }
                Some(menu::Action::Background) => self.background.open(ctx),
                Some(menu::Action::Fit) => session.view.fit_to_window(),
                Some(menu::Action::Actual) => session.view.actual_size(),
                Some(menu::Action::Fullscreen) => {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(
                        !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
                    ))
                }
                Some(menu::Action::About) => self.menu.open_about(ctx),
                Some(menu::Action::Close) => ctx.send_viewport_cmd(ViewportCommand::Close),
                Some(menu::Action::Rotate(turn)) => session.turn(turn),
                None => session.handle_turns(ctx),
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
            Ok(Some(session)) => session,
            Ok(None) => {
                if let Some(path) = self.picker.show(ctx, || {
                    let selection = rfd::AsyncFileDialog::new().set_parent(frame).pick_file();
                    async move { selection.await.map(|file| file.path().to_owned()) }
                }) {
                    self.session = session::Session::open(path).map(Some);
                    self.initial_load = true;
                    self.requested_size = true;
                    ctx.request_repaint();
                }
                return;
            }
            Err(error) => {
                // Drain any worker from the previous session without uploading it.
                self.loader.poll(ctx, Instant::now());
                return placeholder::show(ctx, error);
            }
        };
        let mut changed = std::mem::take(&mut self.initial_load);
        changed |= session.handle_navigation(ctx);
        if changed {
            let [backward, forward] = self.prefetch;
            self.loader.request_window(
                ctx,
                session.order_id,
                session.current().to_owned(),
                session.neighbors(backward, forward),
                Instant::now(),
            );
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

        painter.set(base, self.background.paint(ctx));
        let window = ctx.content_rect();
        let rotation = session.rotation();
        let target = ctx.input(|input| {
            session
                .view
                .update(rotation.size(image), window, scale, &input.events)
        });
        if session.view.take_window_drag() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        ctx.layer_painter(egui::LayerId::background())
            .add(rotation.mesh(texture.id(), target));
        if self.show_file_path
            && let Some(info) = self.loader.file_info()
        {
            info.paint_path(ctx, target);
        }
    }
}

#[cfg(any(test, target_os = "linux"))]
fn startup_size(
    path: &std::path::Path,
    display: [f32; 2],
    scale: f32,
    budget: memory::Budget,
) -> [f32; 2] {
    // Slow storage must not hold up the first frame indefinitely.
    let path = path.to_owned();
    let (sender, pending) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(size) = loading::display_dimensions(&path, &budget) {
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
    assert_eq!(
        startup_size(
            path,
            [2560., 1440.],
            1.,
            memory::Budget::new(loading::BUDGET)
        ),
        [2., 3.]
    );
}

#[test]
fn slow_metadata_keeps_the_loading_window() {
    let (_sender, pending) = std::sync::mpsc::channel();
    assert_eq!(size_from_probe(pending, [2560., 1440.], 1.), [480., 280.]);
}

#[test]
fn launch_without_a_path_is_empty_and_dot_slash_escapes_help() {
    assert_eq!(launch([]), Ok(Launch::Empty));
    assert_eq!(
        launch(["./--help".into()]),
        Ok(Launch::Open("./--help".into()))
    );
}
