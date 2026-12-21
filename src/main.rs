mod background;
mod empty;
mod file_info;
#[cfg(target_os = "macos")]
mod finder;
mod gallery;
mod loader;
mod loading;
#[cfg(target_os = "macos")]
mod macos;
mod memory;
mod menu;
mod opening;
mod path_stream;
mod placeholder;
mod recent;
mod rotation;
mod session;
mod view;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

use eframe::egui::{self, Color32, ViewportCommand};
use loader::{Content, Loader};
use pureviewer::discovery::Depth;
use session::OpenPaths;
use std::{path::PathBuf, time::Instant};

const PRODUCT_NAME: &str = "PureViewer";
const LOADING_SIZE: [f32; 2] = [480., 280.];

const USAGE: &str = "Usage: pureviewer [-g|--gallery] [-r|--recursive] [image-or-directory ...]
       pureviewer [-g|--gallery] [-0] -

Use -g or --gallery to start with thumbnails. Combine with recursion as -rg.
Use -r or --recursive to browse nested images in the supplied directories.
Use - to read paths from standard input, one per line. Use -0 with - for NUL separators.
Use ./- for a file named -.";

#[derive(Debug, PartialEq)]
enum Launch {
    Empty,
    Help,
    Stdin(bool, u8),
    Open(bool, Depth, PathBuf, Vec<PathBuf>),
}

fn launch(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Launch, &'static str> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Launch::Empty);
    };
    if first == "--help" {
        return if args.next().is_none() {
            Ok(Launch::Help)
        } else {
            Err(USAGE)
        };
    }
    let mut gallery = false;
    let mut depth = Depth::Shallow;
    let mut paths = Vec::new();
    let mut args = std::iter::once(first).chain(args);
    while let Some(arg) = args.next() {
        match arg.as_encoded_bytes() {
            b"-r" | b"--recursive" => depth = Depth::Recursive,
            b"-g" | b"--gallery" => gallery = true,
            b"-rg" | b"-gr" => {
                gallery = true;
                depth = Depth::Recursive;
            }
            b"-" | b"-0" if paths.is_empty() && depth == Depth::Shallow => {
                let separator = if arg == "-" {
                    b'\n'
                } else if args.next().is_some_and(|a| a == "-") {
                    0
                } else {
                    return Err(USAGE);
                };
                return args
                    .next()
                    .is_none()
                    .then_some(Launch::Stdin(gallery, separator))
                    .ok_or(USAGE);
            }
            bytes if bytes.starts_with(b"-") => return Err(USAGE),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    let mut paths = paths.into_iter();
    let first = paths.next().ok_or(USAGE)?;
    Ok(Launch::Open(gallery, depth, first, paths.collect()))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (session, initial_selection, stdin_separator, gallery) =
        match launch(std::env::args_os().skip(1))? {
            Launch::Help => {
                println!("{USAGE}");
                return Ok(());
            }
            Launch::Open(false, Depth::Shallow, first, remaining) if remaining.is_empty() => {
                (session::Session::open(first).map(Some), None, None, false)
            }
            Launch::Open(gallery, depth, first, remaining) => (
                Ok(None),
                Some(OpenPaths::new(first, remaining, depth)),
                None,
                gallery,
            ),
            Launch::Empty => (Ok(None), None, None, false),
            Launch::Stdin(gallery, separator) => (Ok(None), None, Some(separator), gallery),
        };
    // winit builds About, Hide and Quit labels from the process name.
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};
        finder::install();
        NSProcessInfo::processInfo().setProcessName(&NSString::from_str(PRODUCT_NAME));
    }

    use pureviewer::preferences::{DEFAULT_MEMORY_BUDGET_MIB, MIB, Store};
    let (budget_mib, prefetch) = match Store::for_user().and_then(|store| store.read()) {
        Ok(preferences) => (
            preferences.memory_budget_mib,
            [preferences.prefetch_backward, preferences.prefetch_forward],
        ),
        Err(error) => {
            eprintln!("Cannot load PureViewer preferences: {error}");
            (DEFAULT_MEMORY_BUDGET_MIB, [0, 0])
        }
    };
    let budget = memory::Budget::new(budget_mib * MIB);
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("pureviewer")
        .with_decorations(cfg!(target_os = "macos"))
        .with_transparent(true)
        .with_mouse_passthrough(false)
        .with_resizable(true)
        .with_inner_size(if gallery { [960., 640.] } else { LOADING_SIZE });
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
    #[cfg(target_os = "macos")]
    let child_viewport = viewport.clone().with_title(PRODUCT_NAME);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let create: eframe::AppCreator<'_> = Box::new(move |cc| {
        cc.egui_ctx
            .options_mut(|options| options.zoom_with_keyboard = false);
        let config = ViewerConfig {
            store: Store::for_user().ok(),
            budget,
            prefetch,
            alpha: cc.gl.as_deref().is_some_and(background::has_alpha),
        };
        let mut viewer = config.viewer(&cc.egui_ctx, egui::ViewportId::ROOT);
        viewer.gallery.visible = gallery;
        viewer.requested_size = gallery;
        viewer.session = session;
        viewer.startup = initial_selection;
        viewer.stdin = stdin_separator
            .map(|separator| path_stream::PathStream::from_stdin(&cc.egui_ctx, separator));
        #[cfg(target_os = "linux")]
        {
            viewer.drops = drops.map(|listener| listener.attach(cc.egui_ctx.clone()));
        }
        #[cfg(target_os = "macos")]
        {
            finder::attach(&cc.egui_ctx);
            Ok(Box::new(macos::Windows::new(
                viewer,
                config,
                child_viewport,
            )))
        }
        #[cfg(not(target_os = "macos"))]
        Ok(Box::new(viewer))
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

struct ViewerConfig {
    store: Option<pureviewer::preferences::Store>,
    budget: memory::Budget,
    prefetch: [usize; 2],
    alpha: bool,
}

impl ViewerConfig {
    fn viewer(&self, ctx: &egui::Context, viewport: egui::ViewportId) -> Viewer {
        let (show_file_info, background, custom) = self
            .store
            .as_ref()
            .and_then(|store| store.read().ok())
            .map(|p| (p.show_file_info, p.background, p.background_color))
            .unwrap_or_default();
        Viewer {
            #[cfg(target_os = "linux")]
            drops: None,
            gallery: gallery::Gallery::new(self.store.clone(), self.budget.clone()),
            menu: Default::default(),
            session: Ok(None),
            startup: None,
            stdin: None,
            opening: Default::default(),
            loader: Loader::new(ctx.clone(), self.budget.clone()),
            prefetch: self.prefetch,
            show_file_info,
            file_info_hud: Default::default(),
            picker: Default::default(),
            recent: recent::Recent::new(ctx, viewport, self.budget.clone(), self.store.clone()),
            initial_load: true,
            requested_size: false,
            background: background::Canvas::new(self.alpha, background, custom),
        }
    }
}

struct Viewer {
    startup: Option<OpenPaths>,
    #[cfg(target_os = "linux")]
    drops: Option<wayland::Listener>,
    gallery: gallery::Gallery,
    menu: menu::Menu,
    session: Result<Option<session::Session>, loading::LoadError>,
    opening: opening::Opening,
    stdin: Option<path_stream::PathStream>,
    loader: Loader,
    prefetch: [usize; 2],
    show_file_info: bool,
    file_info_hud: file_info::Hud,
    picker: empty::Picker,
    recent: recent::Recent,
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

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.recent.flush_on_exit();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.draw(ctx, Some(frame));
    }
}

impl Viewer {
    fn draw(&mut self, ctx: &egui::Context, frame: Option<&mut eframe::Frame>) {
        self.gallery.begin_frame(ctx);
        if let Some(paths) = self.startup.take() {
            self.opening.submit(paths, ctx);
        }
        // Keep prompts and status text on black until an image is available.
        let painter = ctx.layer_painter(egui::LayerId::background());
        let base = painter.rect_filled(ctx.content_rect(), 0., Color32::BLACK);
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if let Some(paths) = OpenPaths::from_drop(&files) {
            self.gallery.close(ctx);
            self.stdin = None;
            self.opening.submit(paths, ctx);
            self.menu = Default::default();
            self.background.dismiss();
            self.picker = Default::default();
            self.loader.clear(ctx);
            self.initial_load = true;
            self.requested_size = true;
        }

        let empty = matches!(self.session, Ok(None))
            && self.opening.started_at().is_none()
            && self.stdin.is_none();
        self.recent.update(ctx, empty);
        // Command-W belongs to the window even when a popover consumes keys.
        #[cfg(target_os = "macos")]
        if ctx.input(|i| i.events.iter().any(window::command_w)) {
            self.recent.close_window(ctx);
            return;
        }
        self.background.interact(ctx);
        let menu_was_open = self.menu.is_open();
        if empty {
            match self
                .menu
                .show_with_history(ctx, self.show_file_info, self.recent.enabled(), true)
            {
                Some(menu::Action::ToggleHistory) => self.recent.toggle(ctx),
                Some(menu::Action::ClearHistory) => self.recent.clear(ctx),
                Some(menu::Action::About) => self.menu.open_about(ctx),
                Some(menu::Action::Close) => self.recent.close_window(ctx),
                _ => {}
            }
        } else if !self.initial_load
            && self.loader.showing_image()
            && let Ok(Some(session)) = &mut self.session
        {
            if ctx.input(|i| i.pointer.secondary_pressed()) {
                session.view.cancel_pan();
            }
            match self.menu.show_with_history(
                ctx,
                self.show_file_info,
                self.recent.enabled(),
                false,
            ) {
                Some(menu::Action::ToggleHistory) => self.recent.toggle(ctx),
                Some(menu::Action::ClearHistory) => self.recent.clear(ctx),
                Some(menu::Action::ToggleFileInfo) => {
                    self.show_file_info = !self.show_file_info;
                    if let Err(error) = pureviewer::preferences::Store::for_user()
                        .and_then(|store| store.set_show_file_info(self.show_file_info))
                    {
                        eprintln!("Cannot save PureViewer file path preference: {error}");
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
                Some(menu::Action::Close) => self.recent.close_window(ctx),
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
            if command == ViewportCommand::Close {
                self.recent.close_window(ctx);
            } else {
                ctx.send_viewport_cmd(command);
            }
        }

        let mut requested_at = self.opening.started_at();
        let mut appended = false;
        if let Some(stdin) = &mut self.stdin {
            if self.initial_load {
                requested_at = Some(stdin.started_at());
            }
            appended = stdin.update(ctx, &mut self.session);
            if stdin.finished() {
                self.stdin = None;
            } else if matches!(self.session, Ok(None)) {
                return placeholder::waiting(ctx, stdin.started_at());
            }
        }
        if let Some(result) = self.opening.poll(ctx) {
            self.session = result.map(Some);
        }
        if let Some(started_at) = self.opening.started_at() {
            self.loader.poll(ctx, Instant::now());
            return placeholder::waiting(ctx, started_at);
        }

        // The backend supplies its texture limit with the first frame.
        let session = match &mut self.session {
            Ok(Some(session)) => session,
            Ok(None) => {
                // Only a bare launch can be empty, and its picker belongs to the root frame.
                let Some(frame) = frame else { return };
                let menu_active = menu_was_open || self.menu.is_open();
                if let Some(path) = self.recent.show(ctx, menu_active) {
                    self.session = Ok(Some(session::Session::single_file(path)));
                    self.initial_load = true;
                    self.requested_size = true;
                    ctx.request_repaint();
                } else if let Some(path) = self.picker.show(ctx, menu_active, || {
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
        if !self.gallery.visible && !menu_was_open && !self.menu.is_open() && gallery::toggle(ctx) {
            self.loader.clear(ctx);
            self.recent.no_current_image();
            session.view.cancel_pan();
            self.initial_load = true;
            self.requested_size = true;
            self.gallery.visible = true;
            self.gallery.reveal();
        } else if self.gallery.visible && gallery::toggle(ctx) {
            self.gallery.close(ctx);
        }
        if self.gallery.visible {
            self.loader.poll(ctx, Instant::now());
            self.gallery.draw(ctx, session);
            return;
        }
        let mut changed = std::mem::take(&mut self.initial_load);
        changed |= session.handle_navigation(ctx);
        if changed {
            self.recent.no_current_image();
        }
        if let Some(error) = session.current_open_error() {
            if changed {
                self.loader.clear(ctx);
            }
            self.loader.poll(ctx, Instant::now());
            return placeholder::show(ctx, error);
        }
        if changed {
            let [backward, forward] = self.prefetch;
            self.loader.request_window(
                ctx,
                session.order_id,
                session.current().to_owned(),
                session.neighbors(backward, forward),
                requested_at.unwrap_or_else(Instant::now),
            );
        } else if appended {
            let [backward, forward] = self.prefetch;
            self.loader.update_neighbors(
                session.order_id,
                session.current(),
                session.neighbors(backward, forward),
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
        let texture_id = texture.id();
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
        if self.show_file_info
            && let Some(info) = self.loader.file_info()
        {
            self.file_info_hud
                .show(ctx, &info, menu_was_open || self.menu.is_open());
        }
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
            .add(rotation.mesh(texture_id, target));
        if target.is_positive()
            && window.intersects(target)
            && let Some(info) = self.loader.file_info()
            && let Some(path) = &info.source.absolute_path
        {
            self.recent.present(session.order_id, path);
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
        Ok(Launch::Open(
            false,
            Depth::Shallow,
            "./--help".into(),
            vec![]
        ))
    );
}

#[test]
fn launch_preserves_the_order_and_repeated_occurrences_of_explicit_paths() {
    let names = [
        "photo 2.jpg",
        "Vacation/",
        "other/photo1.png",
        "photo 2.jpg",
    ];
    let invocation = launch(names.map(Into::into));
    assert_eq!(
        invocation,
        Ok(Launch::Open(
            false,
            Depth::Shallow,
            names[0].into(),
            names[1..].iter().map(PathBuf::from).collect()
        ))
    );
    assert!(launch(["photo 2.jpg".into(), "--help".into()]).is_err());
}

#[test]
fn stdin_is_an_explicit_and_exclusive_path_source() {
    assert_eq!(launch(["-".into()]), Ok(Launch::Stdin(false, b'\n')));
    assert_eq!(
        launch(["-0".into(), "-".into()]),
        Ok(Launch::Stdin(false, 0))
    );
    assert_eq!(
        launch(["./-".into()]),
        Ok(Launch::Open(false, Depth::Shallow, "./-".into(), vec![]))
    );
    for args in [
        vec!["-0"],
        vec!["-0", "-/"],
        vec!["-0", "-/."],
        vec!["-", "photo.png"],
        vec!["photo.png", "-"],
        vec!["-", "-"],
        vec!["-0", "-0", "-"],
    ] {
        assert!(launch(args.into_iter().map(Into::into)).is_err());
    }
}

#[test]
fn explicit_recursive_flags_accept_mixed_paths() {
    let short = launch(["-r", "photos", "favorite.png", "vacation"].map(Into::into));
    let long = launch(["--recursive", "photos", "favorite.png", "vacation"].map(Into::into));
    assert_eq!(
        short,
        Ok(Launch::Open(
            false,
            Depth::Recursive,
            "photos".into(),
            vec!["favorite.png".into(), "vacation".into()],
        ))
    );
    assert_eq!(short, long);
    assert!(launch(["--recursive".into()]).is_err());
}

#[test]
fn gallery_accepts_recursive_and_streamed_sources() {
    assert_eq!(
        launch(["-rg", "photos"].map(Into::into)),
        Ok(Launch::Open(
            true,
            Depth::Recursive,
            "photos".into(),
            vec![]
        ))
    );
    assert_eq!(
        launch(["--gallery", "-0", "-"].map(Into::into)),
        Ok(Launch::Stdin(true, 0))
    );
    assert!(launch(["-g", "photo.png", "-"].map(Into::into)).is_err());
}

#[cfg(test)]
mod gallery_tests {
    use super::*;
    use egui::{Event, Key};
    fn viewer(ctx: &egui::Context, store: Option<pureviewer::preferences::Store>) -> Viewer {
        let config = ViewerConfig {
            store,
            budget: memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        };
        let mut viewer = config.viewer(ctx, egui::ViewportId::ROOT);
        viewer.session = OpenPaths::new(
            "one".into(),
            vec!["two".into(), "three".into(), "one".into()],
            Depth::Shallow,
        )
        .open(&Default::default())
        .map(Some);
        viewer
    }
    fn draw(ctx: &egui::Context, viewer: &mut Viewer, keys: &[Key]) {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            ..Default::default()
        };
        for &key in keys {
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers: Default::default(),
                })
            }
        }
        let _ = ctx.run(input, |ctx| viewer.draw(ctx, None));
    }
    #[test]
    fn gallery_enter_opens_selected_row_and_return_tracks_current_image() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
        assert_eq!(
            v.session.as_ref().unwrap().as_ref().unwrap().current(),
            std::path::Path::new("three")
        );
        draw(&ctx, &mut v, &[Key::ArrowRight]);
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[Key::ArrowUp, Key::Enter]);
        assert_eq!(
            v.session.as_ref().unwrap().as_ref().unwrap().current(),
            std::path::Path::new("two")
        );
    }

    #[test]
    fn gallery_saves_size_within_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        draw(&ctx, &mut v, &[Key::G, Key::Plus]);
        assert_eq!(store.read().unwrap().thumbnail_size, 320);
        draw(&ctx, &mut v, &[Key::Minus; 6]);
        assert_eq!(store.read().unwrap().thumbnail_size, 128);
        draw(&ctx, &mut v, &[Key::Plus; 8]);
        assert_eq!(store.read().unwrap().thumbnail_size, 512);
    }

    #[test]
    fn gallery_only_uploads_visible_cells_and_releases_textures_on_exit() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let file = PathBuf::from("tests/images/corners-rotate.png");
        v.session = OpenPaths::new(file.clone(), vec!["missing".into(), file], Depth::Shallow)
            .open(&Default::default())
            .map(Some);
        draw(&ctx, &mut v, &[Key::G]);
        let mut uploads = vec![];
        for _ in 0..100 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| v.draw(ctx, None));
            uploads.extend(
                out.textures_delta
                    .set
                    .into_iter()
                    .filter(|(_, d)| d.image.size() == [2, 2])
                    .map(|(id, _)| id),
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(uploads.len(), 1);
        let out = ctx.run(
            egui::RawInput {
                events: vec![Event::Key {
                    key: Key::G,
                    pressed: true,
                    physical_key: None,
                    repeat: false,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |ctx| v.draw(ctx, None),
        );
        assert!(out.textures_delta.free.contains(&uploads[0]));
    }
}
