mod animation;
mod appearance;
mod background;
mod clipboard;
mod collection;
mod color_editor;
#[cfg(any(test, target_os = "linux"))]
mod desktop;
mod dialog;
mod dialog_window;
mod downscale;
mod empty;
mod file_drag;
mod file_info;
#[cfg(target_os = "macos")]
mod finder;
mod fonts;
mod gallery;
mod gallery_frame;
#[cfg(target_os = "linux")]
mod hyprland;
mod idle_pointer;
mod loader;
mod loading;
#[cfg(target_os = "macos")]
mod macos;
mod memory;
mod menu;
mod opening;
mod path_stream;
mod placeholder;
mod preference_writer;
mod recent;
mod rotation;
mod scrollbar;
mod session;
mod settings;
mod shortcut_input;
mod startup;
mod tabs;
#[cfg(test)]
mod test_ui;
mod video;
mod view;
mod watch;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

use crate::scrollbar::StyledScroll as _;
use eframe::egui::{self, Color32, ViewportCommand};
use loader::{Content, Loader};
use pureviewer::discovery::{Depth, FolderOptions, Sort};
use pureviewer::preferences::Background;
use session::OpenPaths;
use std::{path::PathBuf, time::Instant};
use window::Layout;

const PREFERENCE_CONFLICT: &str = "Preferences changed elsewhere. Using saved defaults.";
const PRODUCT_NAME: &str = "PureViewer";
const LOADING_SIZE: [f32; 2] = [480., 280.];

fn usage() -> String {
    let orders = Sort::ALL.map(Sort::name).join("|");
    let mut text = format!(
        "Usage: pureviewer [-g|--gallery] [-r|--recursive] [image-or-directory ...]
       pureviewer [-g|--gallery] --max-depth N image-or-directory [...]
       pureviewer [-g|--gallery] [-0] -
       pureviewer -h | --help
       pureviewer --version

Examples:
  pureviewer photo.jpg
  pureviewer pictures/
  pureviewer -rg pictures/
  pureviewer - < paths.txt
  pureviewer --max-depth 0 favorite.jpg root/
  pureviewer --max-depth 2 root/
  pureviewer -g --sort name --max-depth 2 cats/ favorite.jpg dogs/

Files and directories:
A single directory opens in the gallery, including with -r.
Use -g or --gallery for thumbnails with other inputs. Combine with recursion as -rg.
Use -r or --recursive to browse nested images in the supplied directories.
Use --include-hidden to include dot-prefixed files and folders at the chosen depth
for all supplied directories. Requires paths and cannot be used with stdin.
Use --max-depth N once to limit recursion to N steps from each path. Implies -r.
0 keeps explicit files only. 1 includes direct children. 2 adds one folder level.
Give N as a separate decimal number from 0 to 4294967295.

Standard input:
Use - to read paths from standard input, one per line. Use -0 with - for NUL separators.
Use ./- for a file named -.

Background:
Use --background black|white|checkerboard|transparent|'#RRGGBB' once before
the paths or -. Quote hex colors in the shell. Background changes stay in
this window, even if you start without an input.

Sorting:
Use --sort {orders} before the paths or -.
One directory uses directory_sort (default original). Lists and stdin default to
original. --sort overrides the default for this launch only.
Original streams folders in filesystem order, which can vary between launches.
Galleries show sorted batches for natural filename order (name), natural folder
then filename order (folder), and modification time (newest or oldest).
Items may move as more paths arrive.
These orders wait for the full input or EOF when opening directly in image view.
In all views, shuffle always waits for the full input or EOF.

Image formats: JPEG, PNG, APNG, GIF, WebP, BMP, TIFF, ICO"
    );
    if cfg!(heic_decoder) {
        text.push_str(", HEIC/HEIF (primary HEVC still)");
    }
    if pureviewer::preferences::VIDEO_SUPPORTED {
        text.push_str("\nOptional video playback with libmpv: WebM, MKV, MP4, MOV");
    }
    text
}

#[derive(Debug, PartialEq)]
enum Launch {
    Empty,
    Help,
    Version,
    Stdin(bool, u8, Sort),
    Open(bool, FolderOptions, PathBuf, Vec<PathBuf>, Option<Sort>),
}

#[derive(Debug, PartialEq)]
struct CliError {
    reason: String,
    example: &'static str,
}

impl CliError {
    fn new(reason: impl Into<String>, example: &'static str) -> Self {
        Self {
            reason: reason.into(),
            example,
        }
    }

    fn standalone(arg: &std::ffi::OsStr) -> Self {
        let option = if arg == "--version" {
            "--version"
        } else {
            "--help"
        };
        Self::new(format!("use {option} alone"), option)
    }

    fn depth(reason: &str) -> Self {
        Self::new(format!("--max-depth {reason}"), "--max-depth 2 .")
    }

    fn sort(reason: &str) -> Self {
        let orders = Sort::ALL.map(Sort::name).join(", ");
        Self::new(format!("{reason}. Choose from {orders}."), "--sort name .")
    }
}

fn parse_max_depth(value: Option<std::ffi::OsString>) -> Result<u32, CliError> {
    let value = value.ok_or_else(|| CliError::depth("requires a number"))?;
    let bytes = value.as_encoded_bytes();
    if let Some(rest) = bytes.strip_prefix(b"-") {
        return Err(if rest.first().is_some_and(u8::is_ascii_digit) {
            CliError::depth("cannot have a minus sign")
        } else {
            CliError::depth("requires a number")
        });
    }
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return Err(CliError::depth("expects decimal digits"));
    }
    value
        .to_string_lossy()
        .parse()
        .map_err(|_| CliError::depth("exceeds 4294967295"))
}

fn parse_launch(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<(Launch, Option<Background>), CliError> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok((Launch::Empty, None));
    };
    if first == "-h" || first == "--help" || first == "--version" {
        return if args.next().is_none() {
            let action = if first == "--version" {
                Launch::Version
            } else {
                Launch::Help
            };
            Ok((action, None))
        } else {
            Err(CliError::standalone(&first))
        };
    }
    let mut background = None;
    let mut gallery = false;
    let mut depth = Depth::Shallow;
    let mut include_hidden = false;
    let mut sort = None;
    let mut nul = false;
    let mut paths = Vec::new();
    let mut args = std::iter::once(first).chain(args).peekable();
    while let Some(arg) = args.next() {
        match arg.as_encoded_bytes() {
            b"-r" | b"--recursive" | b"-rg" | b"-gr" => {
                gallery |= arg == "-rg" || arg == "-gr";
                if depth == Depth::Shallow {
                    depth = Depth::Recursive;
                }
            }
            b"-g" | b"--gallery" => gallery = true,
            b"--include-hidden" => include_hidden = true,
            b"--max-depth" => {
                if matches!(depth, Depth::Limited(_)) {
                    return Err(CliError::depth("can only be used once"));
                }
                depth = Depth::Limited(parse_max_depth(args.next())?);
            }
            bytes if bytes.starts_with(b"--max-depth=") => {
                return Err(CliError::depth("requires a separate number"));
            }
            b"-h" | b"--help" | b"--version" => return Err(CliError::standalone(&arg)),
            b"--background" => {
                let error = |reason| CliError::new(reason, "--background white .");
                if background.is_some() {
                    return Err(error("--background can only be used once"));
                }
                let value = args
                    .next()
                    .ok_or_else(|| error("--background requires a color"))?;
                background = Some(match value.to_str() {
                    Some("black") => Background::Black,
                    Some("white") => Background::White,
                    Some("checkerboard") => Background::Checkerboard,
                    Some("transparent") => Background::Transparent,
                    rgb => Background::Custom(
                        rgb.and_then(pureviewer::preferences::parse_color)
                            .ok_or_else(|| error("invalid background. Use black, white, checkerboard, transparent or '#RRGGBB'."))?,
                    ),
                });
            }
            bytes if bytes.starts_with(b"--sort=") => {
                return Err(CliError::sort("--sort requires a separate order"));
            }
            b"--sort" => {
                if sort.is_some() {
                    return Err(CliError::new(
                        "--sort can only be used once",
                        "--sort name .",
                    ));
                }
                let value = args
                    .next()
                    .ok_or_else(|| CliError::sort("--sort requires an order"))?;
                sort = Some(
                    value
                        .to_str()
                        .and_then(Sort::parse)
                        .ok_or_else(|| CliError::sort(&format!("invalid sort order {value:?}")))?,
                );
            }
            b"-0" if nul => return Err(CliError::new("-0 can only be used once", "-0 -")),
            b"-0" => nul = true,
            b"-" => {
                if matches!(depth, Depth::Limited(_))
                    || args.peek().is_some_and(|arg| arg == "--max-depth")
                {
                    return Err(CliError::depth("cannot be used with stdin"));
                }
                if include_hidden {
                    return Err(CliError::new(
                        "--include-hidden cannot be used with stdin",
                        "--include-hidden .",
                    ));
                }
                if depth != Depth::Shallow {
                    return Err(CliError::new(
                        "--recursive cannot be used with stdin",
                        "-r .",
                    ));
                }
                if !paths.is_empty() || args.peek().is_some() {
                    return Err(CliError::new(
                        "place stdin (-) last, without other paths",
                        "-",
                    ));
                }
                return Ok((
                    Launch::Stdin(
                        gallery,
                        if nul { 0 } else { b'\n' },
                        sort.unwrap_or_default(),
                    ),
                    background,
                ));
            }
            bytes if bytes.starts_with(b"-") => {
                return Err(CliError::new(
                    format!(
                        "unknown option {arg:?}. Use './' before filenames that start with '-'."
                    ),
                    ".",
                ));
            }
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    if nul {
        return Err(CliError::new(
            "-0 requires stdin (-) instead of paths",
            "-0 -",
        ));
    }
    let mut paths = paths.into_iter();
    let Some(first) = paths.next() else {
        return Err(match depth {
            Depth::Limited(_) => CliError::depth("requires a path"),
            Depth::Recursive => CliError::new("--recursive requires a path", "-r ."),
            _ if include_hidden => {
                CliError::new("--include-hidden requires a path", "--include-hidden .")
            }
            _ if gallery => CliError::new("--gallery requires input", "-g ."),
            _ if sort.is_some() => CliError::new("--sort requires input", "--sort name ."),
            _ => return Ok((Launch::Empty, background)),
        });
    };
    Ok((
        Launch::Open(
            gallery,
            FolderOptions {
                depth,
                include_hidden,
            },
            first,
            paths.collect(),
            sort,
        ),
        background,
    ))
}

fn base_viewport() -> Result<egui::ViewportBuilder, Box<dyn std::error::Error>> {
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("pureviewer")
        .with_decorations(false)
        .with_transparent(true)
        .with_mouse_passthrough(false)
        .with_resizable(true)
        .with_inner_size(LOADING_SIZE);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_has_shadow(false)
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false)
        .with_titlebar_buttons_shown(false)
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
            "../pureviewer.png"
        ))?);
    Ok(viewport)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let requested_at = Instant::now();
    let (launch, background) = parse_launch(std::env::args_os().skip(1)).unwrap_or_else(|error| {
        eprintln!(
            "error: {}\nTry: pureviewer {}\nRun 'pureviewer --help' for more information.",
            error.reason, error.example
        );
        std::process::exit(1);
    });
    let (initial_selection, stdin, gallery) = match launch {
        Launch::Version => {
            println!("pureviewer {}", env!("PUREVIEWER_VERSION"));
            return Ok(());
        }
        Launch::Help => {
            println!("{}", usage());
            return Ok(());
        }
        Launch::Open(gallery, options, first, remaining, sort) => (
            Some(OpenPaths::new(first, remaining, options).sorted(sort)),
            None,
            gallery,
        ),
        Launch::Empty => (None, None, false),
        Launch::Stdin(gallery, separator, sort) => (None, Some((separator, sort)), gallery),
    };
    // winit builds About, Hide and Quit labels from the process name.
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};
        finder::install();
        NSProcessInfo::processInfo().setProcessName(&NSString::from_str(PRODUCT_NAME));
    }

    use pureviewer::preferences::{DEFAULT_MEMORY_BUDGET_MIB, MIB, Store};
    let (budget_mib, prefetch, gallery_size, fit_window) =
        match Store::for_user().and_then(|store| store.read()) {
            Ok(preferences) => {
                video::configure(
                    preferences.video_playback,
                    preferences.limit_video_resolution,
                    preferences.libmpv_path,
                );
                (
                    preferences.memory_budget_mib,
                    [preferences.prefetch_backward, preferences.prefetch_forward],
                    preferences.gallery_window_size,
                    preferences.fit_window_to_image,
                )
            }
            Err(error) => {
                eprintln!("Cannot load PureViewer preferences: {error}");
                video::configure(false, true, None);
                (DEFAULT_MEMORY_BUDGET_MIB, [0, 0], None, false)
            }
        };
    let budget = memory::Budget::new(budget_mib * MIB);
    let fit_selection = fit_window
        && !gallery
        && (stdin.is_some()
            || initial_selection
                .as_ref()
                .is_some_and(|paths| paths.single_path().is_none()));
    let viewport = base_viewport()?;
    #[cfg(target_os = "linux")]
    let event_loop = winit::event_loop::EventLoop::with_user_event().build()?;
    #[cfg(target_os = "linux")]
    let (output, drops) = wayland::setup(event_loop.owned_display_handle()).unwrap_or_default();
    #[cfg(target_os = "linux")]
    let startup_monitor = output.as_ref().map(|output| window::StartupMonitor {
        size: output.display.into(),
        rotated: output.rotated,
    });
    #[cfg(target_os = "linux")]
    let startup_scale = output.as_ref().map(|output| output.scale);
    #[cfg(target_os = "linux")]
    let viewport = wayland_startup_viewport(
        viewport,
        initial_selection.as_ref(),
        startup_monitor.zip(startup_scale),
        gallery_size,
        budget.clone(),
        fit_window && !gallery,
        requested_at,
    );
    #[cfg(target_os = "linux")]
    let requested_input = initial_selection.is_some() || stdin.is_some();
    let requested_size =
        cfg!(target_os = "linux") || initial_selection.is_some() || stdin.is_some();
    #[cfg(target_os = "macos")]
    let child_viewport = viewport.clone().with_title(PRODUCT_NAME);
    #[cfg(target_os = "macos")]
    let dimensions = if fit_window
        && !gallery
        && let Some((path, _)) = initial_selection.as_ref().and_then(OpenPaths::single_path)
    {
        startup::Probe::file(requested_at, path.to_owned(), budget.clone()).wait()
    } else {
        StartupSize::Gallery
    };
    let options = eframe::NativeOptions {
        viewport,
        // We attach the same provider after enumeration, off the first paint path.
        system_font_fallback: false,
        // Query AppKit after the event loop starts, before creating the root window.
        #[cfg(target_os = "macos")]
        window_builder: Some(Box::new(move |viewport| {
            if requested_size {
                macos::opening_viewport(viewport, dimensions, gallery_size)
            } else {
                viewport
            }
        })),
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
        if let Some(choice) = background {
            viewer.background.for_window(choice);
        }
        viewer.filter = cc.gl.as_deref().and_then(downscale::Filter::new);
        viewer.gallery.visible = gallery;
        viewer.requested_size = requested_size;
        viewer.startup = initial_selection;
        viewer.stdin = stdin.map(|(separator, sort)| {
            path_stream::PathStream::from_stdin(&cc.egui_ctx, separator).sorted(sort)
        });
        #[cfg(wayland_popup)]
        if let Some(window) = cc.winit_window() {
            viewer.menu.connect_popup(window);
        }
        if fit_selection && let Some(window) = cc.winit_window() {
            // eframe keeps the root hidden until it presents the first frame.
            let dimensions =
                viewer.first_selection(&cc.egui_ctx, requested_at, config.budget.clone());
            if let StartupSize::Image(image) = dimensions {
                #[cfg(target_os = "linux")]
                if let Some((monitor, scale)) = startup_monitor.zip(startup_scale) {
                    // Before the first Wayland commit current_monitor can still be unknown.
                    let [w, h] = view::initial_size(image, scale, monitor.size.into());
                    let _ = window.request_inner_size(winit::dpi::LogicalSize::new(w, h));
                }
                #[cfg(target_os = "macos")]
                {
                    let placement = macos::opening_viewport(
                        Default::default(),
                        StartupSize::Image(image),
                        gallery_size,
                    );
                    let scale = window.scale_factor() as f32;
                    if let Some(size) = placement.inner_size {
                        let mut physical = window.inner_size();
                        physical.width = (size.x * scale).round().max(1.) as u32;
                        physical.height = (size.y * scale).round().max(1.) as u32;
                        let _ = window.request_inner_size(physical);
                    }
                    if let (Some(pos), Ok(mut physical)) =
                        (placement.position, window.outer_position())
                    {
                        physical.x = (pos.x * scale).round() as i32;
                        physical.y = (pos.y * scale).round() as i32;
                        window.set_outer_position(physical);
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if !requested_input {
                viewer.restore_previous_tabs(&cc.egui_ctx);
            }
            viewer.desktop.listen(cc.egui_ctx.clone());
            viewer.startup_monitor = startup_monitor;
            viewer.tiling = hyprland::Tiling::start(cc.egui_ctx.clone());
            viewer.drops = drops.map(|mut listener| {
                viewer.gallery.drag.wayland = listener.outbound.take();
                listener.attach(cc.egui_ctx.clone())
            });
        }
        #[cfg(target_os = "macos")]
        {
            file_drag::install(&cc.egui_ctx);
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

#[cfg(any(test, target_os = "linux"))]
fn wayland_gallery_viewport(
    viewport: egui::ViewportBuilder,
    startup: Option<window::StartupMonitor>,
    preferred: Option<[u32; 2]>,
) -> egui::ViewportBuilder {
    // eframe would clamp against winit's untransformed mode a second time.
    let viewport = gallery_viewport(viewport, None, startup.map(|hint| hint.size), preferred);
    if startup.is_some_and(|hint| hint.rotated) {
        viewport.with_clamp_size_to_monitor_size(false)
    } else {
        viewport
    }
}

#[test]
fn explicit_rotated_gallery_avoids_the_raw_mode_height_limit() {
    let portrait = window::StartupMonitor {
        size: egui::vec2(1080., 1920.),
        rotated: true,
    };
    let viewport = wayland_gallery_viewport(Default::default(), Some(portrait), None);
    assert_eq!(viewport.inner_size, Some(egui::vec2(864., 1536.)));
    assert_eq!(viewport.clamp_size_to_monitor_size, Some(false));
}

fn gallery_viewport(
    viewport: egui::ViewportBuilder,
    usable: Option<egui::Rect>,
    monitor: Option<egui::Vec2>,
    preferred: Option<[u32; 2]>,
) -> egui::ViewportBuilder {
    let (size, position) = window::gallery_placement(usable, monitor, preferred);
    let viewport = viewport.with_inner_size(size);
    match position {
        Some(origin) => viewport.with_position(origin),
        None => viewport,
    }
}

struct ViewerConfig {
    store: Option<pureviewer::preferences::Store>,
    budget: memory::Budget,
    prefetch: [usize; 2],
    alpha: bool,
}

impl ViewerConfig {
    fn viewer(&self, ctx: &egui::Context, viewport: egui::ViewportId) -> Viewer {
        ctx.plugin_or_default::<fonts::Fallback>();
        appearance::configure(ctx);
        let mut shortcuts = Default::default();
        let mut prefetch = self.prefetch;
        #[cfg(target_os = "macos")]
        let mut image_shadow = true;
        let mut recovery_generation = None;
        let mut load_restored_tabs_on_selection = true;
        let opening = opening::Opening::new(self.store.clone());
        let (show_file_info, tab_dots, background, custom, gallery_size, directory_sort) = self
            .store
            .as_ref()
            .and_then(|store| store.read().ok())
            .map(|p| {
                appearance::set_preference(ctx, p.appearance);
                recovery_generation = p.restore_previous_tabs.then_some(p.recovery_generation);
                load_restored_tabs_on_selection = p.load_restored_tabs_on_selection;
                prefetch = [p.prefetch_backward, p.prefetch_forward];
                #[cfg(target_os = "macos")]
                {
                    image_shadow = p.image_shadow;
                    opening.set_skip_folder_rescans(p.skip_folder_rescans);
                }
                shortcuts = p.shortcuts;
                (
                    p.show_file_info,
                    p.tab_dots,
                    p.background,
                    p.background_color,
                    p.gallery_window_size,
                    p.directory_sort,
                )
            })
            .unwrap_or_default();
        Viewer {
            #[cfg(target_os = "macos")]
            last_focus: None,
            #[cfg(target_os = "macos")]
            image_shadow,
            filter: None,
            idle_pointer: Default::default(),
            #[cfg(any(test, target_os = "linux"))]
            desktop: Default::default(),
            #[cfg(target_os = "linux")]
            drops: None,
            #[cfg(target_os = "linux")]
            tiling: Default::default(),
            gallery: gallery::Gallery::new(self.store.clone(), self.budget.clone()),
            close_pressed: false,
            prompt_press_blocked: false,
            #[cfg(target_os = "macos")]
            always_on_top: Default::default(),
            #[cfg(target_os = "macos")]
            fullscreen_key: Default::default(),
            menu: Default::default(),
            settings: None,
            restore_focus: None,
            preference_notice: None,
            copy: clipboard::CopyImage::new(self.budget.clone()),
            recovery_generation,
            load_restored_tabs_on_selection,
            tabs: Default::default(),
            session: Ok(None),
            startup: None,
            stdin: None,
            opening,
            loader: Loader::new(ctx.clone(), self.budget.clone()),
            prefetch,
            store: self.store.clone(),
            sort_workers: Default::default(),
            directory_sort: preference_writer::PreferenceWriter::new(
                self.store.clone(),
                directory_sort,
                pureviewer::preferences::Store::try_set_directory_sort,
            ),
            show_file_info,
            tab_dots,
            shortcuts,
            file_info_hud: Default::default(),
            error_top: None,
            picker: empty::Picker::new(self.store.clone()),
            recent: recent::Recent::new(ctx, viewport, self.budget.clone(), self.store.clone()),
            initial_load: true,
            retry_after_gallery: false,
            requested_size: false,
            startup_monitor: None,
            gallery_size: window::GallerySize::new(gallery_size, self.store.clone()),
            first_window_size: None,
            first_window_origin: None,
            background: background::Canvas::new(self.alpha, background, custom, self.store.clone()),
        }
    }
}

struct Viewer {
    close_pressed: bool,
    prompt_press_blocked: bool,
    #[cfg(target_os = "macos")]
    last_focus: Option<Instant>,
    #[cfg(target_os = "macos")]
    image_shadow: bool,
    #[cfg(any(test, target_os = "linux"))]
    desktop: desktop::Appearance,
    filter: Option<downscale::Filter>,
    idle_pointer: idle_pointer::IdlePointer,
    recovery_generation: Option<i64>,
    load_restored_tabs_on_selection: bool,
    tabs: tabs::Tabs,
    copy: clipboard::CopyImage,
    startup: Option<OpenPaths>,
    // Drop the gallery's Wayland pointer queue before the listener's display handle.
    gallery: gallery::Gallery,
    #[cfg(target_os = "linux")]
    drops: Option<wayland::Listener>,
    #[cfg(target_os = "linux")]
    tiling: hyprland::Tiling,
    #[cfg(target_os = "macos")]
    always_on_top: window::Pin,
    #[cfg(target_os = "macos")]
    fullscreen_key: window::FullscreenKey,
    menu: menu::Menu,
    settings: Option<settings::Dialog>,
    restore_focus: Option<egui::Id>,
    preference_notice: Option<(f64, &'static str)>,
    session: Result<Option<session::Session>, loading::LoadError>,
    opening: opening::Opening,
    stdin: Option<path_stream::PathStream>,
    loader: Loader,
    prefetch: [usize; 2],
    store: Option<pureviewer::preferences::Store>,
    sort_workers: session::SortWorkers,
    directory_sort: preference_writer::PreferenceWriter<Sort>,
    show_file_info: bool,
    tab_dots: pureviewer::preferences::TabDots,
    shortcuts: pureviewer::shortcuts::Bindings,
    file_info_hud: file_info::Hud,
    error_top: Option<f32>,
    picker: empty::Picker,
    recent: recent::Recent,
    initial_load: bool,
    retry_after_gallery: bool,
    requested_size: bool,
    startup_monitor: Option<window::StartupMonitor>,
    gallery_size: window::GallerySize,
    first_window_size: Option<egui::Vec2>,
    first_window_origin: Option<egui::Pos2>,
    background: background::Canvas,
}

impl eframe::App for Viewer {
    #[cfg(any(test, target_os = "linux"))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        input.system_theme = input.system_theme.or_else(|| self.desktop.theme());
        // Immediate dialogs bypass this hook and can report no system theme.
        // Keep their shared fallback in sync, including when the portal goes away.
        ctx.options_mut(|opt| opt.fallback_theme = input.system_theme.unwrap_or(egui::Theme::Dark));
        #[cfg(target_os = "linux")]
        if let Some(drops) = &self.drops {
            drops.forward(input);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(filter), Some(gl)) = (self.filter.take(), gl) {
            filter.destroy(gl);
        }
        #[cfg(target_os = "linux")]
        Viewer::save_recovery_on_exit([&*self]);
        self.recent.flush_on_exit();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.draw(ui, Some(frame));
    }
}

impl Viewer {
    fn first_selection(
        &mut self,
        ctx: &egui::Context,
        start: Instant,
        budget: memory::Budget,
    ) -> StartupSize {
        if let Some(paths) = self.startup.take() {
            self.opening.submit(paths, ctx);
        }
        let dimensions = startup::first_image(start, budget, &mut self.session, |session| {
            if let Some(stream) = &mut self.stdin {
                stream.update(ctx, session, &self.sort_workers, false);
            } else {
                self.opening.update(ctx, session);
            }
        });
        if self
            .stdin
            .as_ref()
            .is_some_and(path_stream::PathStream::finished)
        {
            self.stdin = None;
        }
        dimensions
    }

    fn discovering(&self, ctx: &egui::Context) -> bool {
        self.receiving()
            || matches!(&self.session, Ok(Some(session)) if self.gallery.showing_sort_progress(ctx, session))
    }

    fn empty_prompt(&self) -> bool {
        matches!(self.session, Ok(None))
            && self.opening.started_at().is_none()
            && self.stdin.is_none()
    }

    fn apply_settings(
        &mut self,
        ctx: &egui::Context,
        prefs: pureviewer::preferences::Settings,
        pending: settings::Pending,
    ) {
        self.recovery_generation = prefs
            .restore_previous_tabs
            .then_some(prefs.recovery_generation);
        self.tabs.recovery_available = None;
        self.load_restored_tabs_on_selection = prefs.load_restored_tabs_on_selection;
        appearance::apply_during_frame(ctx, prefs.appearance);
        if self.tab_dots != prefs.tab_dots {
            self.tab_dots = prefs.tab_dots;
            ctx.request_repaint();
        }
        #[cfg(target_os = "macos")]
        {
            self.image_shadow = prefs.image_shadow;
            self.opening
                .set_skip_folder_rescans(prefs.skip_folder_rescans);
        }
        self.prefetch = [prefs.backward, prefs.forward];
        self.gallery.spacing = prefs.thumbnail_spacing;
        self.gallery.gif_thumbnails = prefs.gif_thumbnails;
        self.gallery.gif_preview_limit = prefs.gif_preview_limit;
        self.gallery
            .set_preview_limits(ctx, prefs.limit_large_gifs, prefs.gif_workers);
        self.gallery.frame_enabled = prefs.gallery_frame;
        if !pending.thumbnail {
            self.gallery.apply_thumbnail_size(prefs.thumbnail_size);
        }
        if !pending.sort {
            self.directory_sort.observe(prefs.directory_sort);
        }
    }

    fn sync_preferences(&mut self, ctx: &egui::Context) -> settings::Pending {
        // Snapshot before reading. An in-flight writer can finish during the read.
        let thumbnail = self.gallery.poll_thumbnail_size();
        let sort = self.directory_sort.poll();
        let conflict = thumbnail.conflict || sort.conflict;
        let pending = settings::Pending {
            thumbnail: thumbnail.pending,
            sort: sort.pending,
        };
        let now = ctx.input(|i| i.time);
        if conflict {
            self.preference_notice = Some((now + 3., PREFERENCE_CONFLICT));
        }
        if let Some((until, message)) = self.preference_notice
            && until > now
        {
            placeholder::status(ctx, message);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
        }
        if pending.sort || pending.thumbnail {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if (conflict || ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))))
            && let Some(store) = &self.store
            && let Ok(prefs) = store.read()
        {
            self.background.reload(&prefs);
            self.apply_settings(ctx, prefs.settings(), pending);
            self.shortcuts = prefs.shortcuts;
        }
        pending
    }

    fn replace_collection(&mut self, ctx: &egui::Context, paths: OpenPaths) {
        self.gallery.forget_tab(ctx, &self.session);
        self.gallery.clear_preview(ctx);
        self.gallery.close(ctx);
        self.gallery.reset_search(ctx);
        self.stdin = None;
        self.session = Ok(None);
        // Single directories signal gallery mode when discovery identifies them.
        if paths.gallery && paths.single_path().is_none() {
            self.gallery.visible = true;
            self.gallery.reveal();
        }
        self.opening.submit(paths, ctx);
        self.menu.reset_for_collection();
        self.background.dismiss();
        self.picker.supersede(ctx);
        self.loader.clear(ctx);
        self.initial_load = true;
        self.requested_size = true;
    }

    fn draw(&mut self, ui: &mut egui::Ui, frame: Option<&mut eframe::Frame>) {
        // Overlays can consume focus events and defer polling the dialog.
        #[cfg(any(target_os = "linux", test))]
        self.picker.observe_focus(ui.ctx());
        #[cfg(target_os = "linux")]
        if let (Some(drag), Some(frame)) = (&mut self.gallery.drag.wayland, frame.as_deref()) {
            drag.update(frame, ui.ctx());
        }
        #[cfg(target_os = "linux")]
        let layout = self.tiling.layout();
        #[cfg(not(target_os = "linux"))]
        let layout = Layout::Unknown;
        #[cfg(target_os = "macos")]
        let live_resize = Some(macos::take_live_resize(ui.ctx()));
        #[cfg(not(target_os = "macos"))]
        let live_resize = None;
        #[cfg(target_os = "macos")]
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.last_focus = Some(Instant::now());
            self.recent.refresh_menu();
        }
        self.file_info_hud.top = None;
        self.error_top = None;
        self.picker.prompt_bounds = None;
        // The empty prompt keeps polling under menus and dialogs. Give them
        // priority over the hint through the pass that dismisses them.
        #[cfg(any(target_os = "linux", test))]
        let menu_was_open = self.menu.is_open() || self.settings.is_some();
        self.draw_with_window(ui, frame, layout, live_resize);
        self.paint_window_frame(ui.ctx());
        if self.show_file_info
            && let Some(status) = self.opening.folder_status()
        {
            if self
                .gallery
                .snapshot_panel(ui, status, self.opening.refreshing(), &self.shortcuts)
            {
                self.opening.request_refresh(ui.ctx());
            }
        } else {
            self.gallery.hide_snapshot(ui.ctx());
        }
        self.gallery.paint_search_pill(ui.ctx());
        #[cfg(any(target_os = "linux", test))]
        if !menu_was_open
            && !self.menu.is_open()
            && self.settings.is_none()
            && let Some(hint) = self.picker.recovery_hint(ui.ctx())
        {
            let window = ui.ctx().content_rect();
            // Leave room for the window controls and top-center confirmations.
            let top = self.gallery.overlay_bottom(window).max(window.top() + 40.);
            let bottom = self
                .error_top
                .or(self.file_info_hud.top)
                .unwrap_or(window.bottom());
            placeholder::picker_hint(ui.ctx(), hint, window.with_min_y(top).with_max_y(bottom));
        }
        // The overlays and empty prompt have now measured their content.
        self.paint_tab_dots(ui.ctx());
        self.idle_pointer.update(ui.ctx());
        #[cfg(target_os = "macos")]
        macos::menus::publish(self, ui.ctx());
        // Let a path click supersede even an image result ready in this frame.
        self.copy.poll(
            ui.ctx(),
            self.session.as_ref().ok().and_then(Option::as_ref),
            self.gallery.visible,
        );
        #[cfg(target_os = "macos")]
        self.menu.finish_pointer_input(ui.ctx());
    }

    fn draw_with_window(
        &mut self,
        ui: &mut egui::Ui,
        frame: Option<&mut eframe::Frame>,
        layout: Layout,
        live_resize: Option<bool>,
    ) {
        let ctx = ui.ctx();
        let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        #[cfg(target_os = "macos")]
        if fullscreen {
            self.always_on_top.set(ctx, false);
        }
        let tiled = layout == Layout::Tiled;
        // Hyprland sets the XDG maximized flag to hide client decorations.
        // Only a confirmed floating window can disregard that flag.
        let managed = tiled
            || layout == Layout::MaximizedOrFullscreen
            || ctx.input(|i| {
                let viewport = i.viewport();
                viewport.fullscreen == Some(true)
                    || (viewport.maximized == Some(true) && layout != Layout::Floating)
            });
        self.gallery_size
            .observe(ctx, self.gallery.visible, managed, live_resize);
        // A slow folder can be identified after the user has moved or resized the window.
        self.first_window_size
            .get_or_insert_with(|| ctx.viewport_rect().size());
        let origin = || ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
        if !self.requested_size && self.first_window_origin.is_none() {
            self.first_window_origin = origin();
        }
        self.update_inactive(ctx);
        // Holding Escape must not dismiss successive layers of the viewer.
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        repeat: true,
                        ..
                    }
                )
            });
        });
        // The track menu owns input before tab and viewer shortcuts run.
        if let Some(clip) = &mut self.loader.clip {
            clip.track_input(ctx);
        }
        // Tab editors and Saved Galleries can consume the focus event.
        let previous_prefetch = self.prefetch;
        let pending = self.sync_preferences(ctx);
        let saved_was_open = self.saved_open();
        if self.tab_input(ctx) {
            return;
        }
        // Snapshot owns physical Enter and Space, never a translated gallery action.
        if self.gallery.panel_input(ctx, self.opening.refreshing()) {
            self.opening.request_refresh(ctx);
        }
        // Filter overlay and frame gestures before ordering Find against grid
        // input. Leave open dialogs their events and defer window actions until
        // we know whether this batch opens a dialog or switches tabs.
        self.gallery.begin_frame(ctx);
        let gallery_input = self
            .gallery
            .frame(ctx)
            .filter(|_| !saved_was_open && !self.viewer_input_blocked(ctx))
            .map(|frame| frame.input(ctx, false, self.close_pressed));
        #[cfg(not(target_os = "macos"))]
        let find_requests = self.route_shortcuts(ctx, None);
        #[cfg(target_os = "macos")]
        let mut find_requests = Vec::new();
        #[cfg(target_os = "macos")]
        let mut native_action = None;
        #[cfg(target_os = "macos")]
        if macos::menus::route_input(self, ctx, &mut native_action, &mut find_requests) {
            return;
        }
        let saved_active = saved_was_open || self.saved_open();
        // Native menu validation still needs the previous frame's held cells.
        self.gallery.begin_tiles(ctx);
        if let Some(paths) = self.startup.take() {
            self.opening
                .submit(paths.for_gallery(self.gallery.visible), ctx);
        }
        // Use the interface surface until image view supplies its own canvas.
        let painter = ctx.layer_painter(egui::LayerId::background());
        let base = painter.rect_filled(ctx.content_rect(), 0., ui.visuals().panel_fill);
        if self.settings.is_none()
            && !self.menu.is_open()
            && !self.background.editing()
            && settings::shortcut(ctx)
        {
            self.settings = Some(settings::Dialog::open(ctx, self.store.as_ref()));
        }
        if self.settings.is_some() {
            ctx.input_mut(|input| input.raw.dropped_files.clear());
        }
        let files = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        if let Some(paths) = OpenPaths::from_drop(&files) {
            self.replace_collection(ctx, paths);
        }

        let empty = self.empty_prompt();
        self.recent.update(ctx, empty);
        let editing_color = self.background.editing();
        self.background.interact(ctx);
        let menu_was_open =
            saved_active || editing_color || self.menu.is_open() || self.settings.is_some();
        if (saved_active || editing_color || self.settings.is_some())
            && let Ok(Some(session)) = &mut self.session
        {
            session
                .view
                .suspend_pan(ctx.input(|i| i.pointer.latest_pos()));
        }
        if let Some(dialog) = &mut self.settings {
            let outcome = dialog.show(ctx, self.store.as_ref(), pending, || {
                let picker = rfd::AsyncFileDialog::new();
                #[cfg(target_os = "macos")]
                let picker = picker
                    .set_title("Choose a trusted libmpv.2.dylib")
                    .add_filter("Shared libraries", &["dylib"]);
                #[cfg(not(target_os = "macos"))]
                let picker = picker.set_title("Choose a trusted libmpv.so.2");
                let picker = match frame.as_deref() {
                    Some(frame) => picker.set_parent(frame),
                    None => picker,
                };
                async move { picker.pick_file().await.map(|file| file.path().to_owned()) }
            });
            if !matches!(outcome, settings::Outcome::Open) {
                self.restore_focus = dialog.previous_focus;
                self.settings = None;
                if let settings::Outcome::Saved(prefs, shortcuts) = outcome {
                    self.shortcuts = shortcuts;
                    self.apply_settings(ctx, prefs, pending);
                }
            }
            ctx.input_mut(|input| {
                input.events.clear();
                input.smooth_scroll_delta = egui::Vec2::ZERO;
            });
        }
        fn toggle_file_info(visible: &mut bool, store: Option<&pureviewer::preferences::Store>) {
            *visible = !*visible;
            if let Some(store) = store
                && let Err(error) = store.set_show_file_info(*visible)
            {
                eprintln!("Cannot save PureViewer file path preference: {error}");
            }
        }
        let blocked = menu_was_open || self.viewer_input_blocked(ctx);
        let frame_input = gallery_input
            .or_else(|| {
                self.window_frame(ctx)
                    .map(|frame| frame.input(ctx, blocked, self.close_pressed))
            })
            .unwrap_or_default();
        self.close_pressed = !blocked && frame_input.close_pressed;
        if !blocked && frame_input.drag && !managed {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let mut close = frame_input.close && !blocked;
        let image_menu_active = !self.initial_load && self.loader.showing_image();
        if let Ok(Some(session)) = &self.session
            && let Some(pos) = menu::secondary_press(ctx)
        {
            let index = if self.gallery.visible {
                self.gallery.copy_index(ctx, session, pos)
            } else {
                self.loader
                    .file_info()
                    .filter(|_| {
                        image_menu_active
                            && self.loader.playing().is_none()
                            && self.loader.clip.is_none()
                    })
                    .and_then(|info| info.source.version)
                    .map(|version| (session.index(), version))
            };
            self.copy.target(session, index, self.gallery.visible);
            if let Some(clip) = &mut self.loader.clip
                && !self.gallery.visible
                && clip.path == session.current()
            {
                clip.menu_version = clip.metadata.version;
            }
        }
        #[cfg(target_os = "macos")]
        let pin = (!fullscreen).then_some(self.always_on_top);
        #[cfg(target_os = "linux")]
        let pin = self.tiling.pin().filter(|_| !fullscreen);
        self.menu.set_pin(ctx, pin);
        let mut change_pin = false;
        let mut chosen_sort = None;
        let mut open_settings = false;
        let mut pick = None;
        self.menu.shortcuts = self.shortcuts.clone();
        self.menu.updates_paused = self.opening.updates_paused;
        self.menu.can_add = self.can_add_to_tab();
        self.menu.can_reopen_tab = self.can_reopen_tab() && !ctx.text_edit_focused();
        let can_refresh = self.opening.can_refresh();
        let mode = if empty {
            Some(menu::Mode::Empty)
        } else {
            match &self.session {
                Err(_) => Some(menu::Mode::Error),
                Ok(Some(session))
                    if !self.gallery.visible
                        && !self.initial_load
                        && self
                            .loader
                            .clip
                            .as_ref()
                            .is_some_and(|clip| clip.path == session.current()) =>
                {
                    Some(menu::Mode::Video(
                        session.sort(),
                        self.loader
                            .clip
                            .as_ref()
                            .is_some_and(|clip| clip.menu_version.is_some()),
                    ))
                }
                Ok(Some(session)) if image_menu_active => Some(match self.loader.playing() {
                    Some(playing) => menu::Mode::Animated(session.sort(), playing),
                    None => menu::Mode::Image(session.sort()),
                }),
                Ok(Some(session))
                    if !self.gallery.visible
                        && (self.loader.showing_error()
                            || session.current_open_error().is_some()) =>
                {
                    Some(menu::Mode::ImageError(session.sort()))
                }
                Ok(Some(session)) if self.gallery.visible => Some(menu::Mode::Collection(
                    session.sort(),
                    self.copy.has_target(session),
                )),
                _ => None,
            }
        };
        #[cfg(target_os = "macos")]
        let mode = mode.or_else(|| native_action.is_some().then_some(menu::Mode::Empty));
        // Keep tracking an open desktop menu or dialog across loading transitions.
        let mode = mode.or_else(|| self.menu.is_open().then_some(menu::Mode::Empty));
        if let Some(mode) = mode {
            if image_menu_active
                && ctx.input(|i| i.pointer.secondary_pressed())
                && let Ok(Some(session)) = &mut self.session
            {
                session.view.cancel_pan();
            }
            let action = self.menu.show_with_history(
                ctx,
                self.show_file_info,
                self.recent.enabled(),
                can_refresh,
                mode,
                self.background.settings(),
            );
            #[cfg(target_os = "macos")]
            let action = native_action.or(action);
            if matches!(
                mode,
                menu::Mode::Image(_) | menu::Mode::Animated(..) | menu::Mode::Video(..)
            ) && let Ok(Some(session)) = &mut self.session
            {
                if self.loader.playing().is_some() {
                    let blocked = menu_was_open || self.menu.is_open() || action.is_some();
                    menu::animation_shortcuts(ctx, blocked, |command| self.loader.command(command));
                }
                match action {
                    Some(menu::Action::Fit) => session.view.fit_to_window(),
                    Some(menu::Action::Actual) => session.view.actual_size(),
                    Some(menu::Action::Rotate(turn)) => session.turn(turn),
                    None => session.handle_turns(ctx),
                    _ => {}
                }
            }
            match action {
                Some(menu::Action::SetAppearance {
                    expected,
                    requested,
                }) => {
                    let until = ctx.input(|i| i.time) + 3.;
                    if let Some(store) = &self.store
                        && let Ok(saved) = store.try_set_appearance(expected, requested)
                    {
                        appearance::apply_during_frame(ctx, saved);
                        self.preference_notice =
                            (saved != requested).then_some((until, PREFERENCE_CONFLICT));
                    } else {
                        self.preference_notice = Some((until, "Cannot save appearance."));
                    }
                    ctx.request_repaint();
                }
                Some(menu::Action::ToggleHistory) => self.recent.toggle(ctx),
                Some(menu::Action::ClearHistory) => self.recent.clear(ctx),
                Some(menu::Action::ToggleFileInfo) => {
                    toggle_file_info(&mut self.show_file_info, self.store.as_ref());
                }
                Some(menu::Action::SetBackground(choice)) => self.background.apply(ctx, choice),
                Some(menu::Action::CustomColor) => self.background.open(ctx),
                Some(menu::Action::Sort(sort)) => chosen_sort = Some(sort),
                Some(menu::Action::Reshuffle) => {
                    if let Ok(Some(session)) = &mut self.session {
                        session.request_sort(Sort::Shuffle);
                    }
                }
                Some(menu::Action::Fullscreen) => {
                    #[cfg(target_os = "macos")]
                    self.always_on_top.set(ctx, false);
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fullscreen))
                }
                Some(menu::Action::About) => self.menu.open_about(ctx),
                Some(menu::Action::ReopenClosedTab { available: true }) => {
                    self.apply_tab_command(ctx, tabs::Command::Reopen);
                    return;
                }
                Some(menu::Action::Close) => close = true,
                Some(menu::Action::Animation(command)) => self.loader.command(command),
                Some(menu::Action::OpenExternally) => {
                    if let Some(clip) = &mut self.loader.clip {
                        clip.open_external(ctx)
                    }
                }
                Some(menu::Action::CopyImage) => self.copy.start(
                    ctx,
                    #[cfg(target_os = "linux")]
                    self.drops.as_ref(),
                ),
                Some(menu::Action::ToggleLiveUpdates) => self.opening.toggle_live_updates(ctx),
                Some(menu::Action::TogglePin) => change_pin = true,
                Some(menu::Action::Refresh) => self.opening.request_refresh(ctx),
                Some(menu::Action::Settings) => open_settings = true,
                Some(menu::Action::Pick(action)) if !action.adds() || self.menu.can_add => {
                    pick = Some(action)
                }
                Some(menu::Action::FolderOptions) => self.menu.folder_options(ctx),
                Some(menu::Action::AddFolderOptions) if self.menu.can_add => {
                    self.menu.add_folder_options(ctx)
                }
                Some(menu::Action::AboutClosed) => self.restore_focus = self.menu.previous_focus,
                _ => {}
            }
        }
        if open_settings {
            let mut dialog = settings::Dialog::open(ctx, self.store.as_ref());
            dialog.previous_focus = self.menu.previous_focus;
            self.settings = Some(dialog);
        }
        // egui blocks the underlying field until the last modal frame retires.
        if let Some(id) = self.restore_focus {
            if ctx.memory(|m| m.top_modal_layer().is_some()) {
                ctx.request_repaint();
            } else {
                ctx.memory_mut(|m| m.request_focus(id));
                self.restore_focus = None;
            }
        }
        // Capture navigation before search consumes input. The first batch
        // can arrive in this very frame, before the grid processes the gesture.
        let cancel_restore = (self.opening.selection.is_some()
            || self.opening.closed_view.is_some())
            && self.gallery.visible
            && !menu_was_open
            && !self.menu.is_open()
            && (!find_requests.is_empty() || self.gallery.interacting_with_results(ctx));
        self.gallery.search_input(
            ctx,
            self.session.as_mut().ok().and_then(Option::as_mut),
            menu_was_open || self.menu.is_open(),
            &find_requests,
        );
        let shortcuts = !menu_was_open && !self.menu.is_open();
        if let Some(pin) = pin
            && (change_pin || (shortcuts && !self.picker.is_open() && menu::pin_shortcut(ctx)))
        {
            #[cfg(target_os = "linux")]
            {
                self.tiling.toggle_pin(pin);
                // Skip egui's optimistic checkbox before IPC confirmation.
                if change_pin {
                    ctx.request_discard("awaiting Hyprland pin confirmation");
                }
            }
            #[cfg(target_os = "macos")]
            self.always_on_top.set(ctx, !pin.checked);
        }
        if shortcuts {
            if can_refresh && menu::hard_refresh(ctx) {
                self.gallery.cancel_pending(ctx);
                if self.loader.cancel_pending(ctx) {
                    self.initial_load = true;
                }
                self.opening.request_hard_refresh(ctx);
            } else if menu::shortcut(ctx, egui::Key::F5) {
                self.opening.request_refresh(ctx);
            }
        }
        if let Some(sort) = chosen_sort
            && let Ok(Some(session)) = &mut self.session
        {
            // A later Home must take precedence, even if the worker has
            // not published the newly chosen order yet.
            if session.sort() != sort {
                self.gallery.preserve_selection();
            }
            self.opening.selection = None;
            self.opening.closed_view = None;
            session.choose_sort(sort, &mut self.directory_sort);
        }
        // Claim Escape after overlays, before the window can leave fullscreen.
        // On macOS this also cancels a held F before its release.
        let return_to_gallery = shortcuts
            && !self.gallery.visible
            && matches!(self.session, Ok(Some(_)))
            && gallery::take_switch_key(ctx, egui::Key::Escape);
        #[cfg(target_os = "macos")]
        let command = self.fullscreen_key.window_command(
            ctx,
            fullscreen,
            shortcuts && native_action.is_none() && !(fullscreen && return_to_gallery),
        );
        #[cfg(not(target_os = "macos"))]
        let command = ctx.input(|input| {
            input
                .events
                .iter()
                .find_map(|event| window::command(event, fullscreen))
        });
        if let Some(command) = command {
            if command == ViewportCommand::Close {
                close = true;
            } else {
                #[cfg(target_os = "macos")]
                if command == ViewportCommand::Fullscreen(true) {
                    self.always_on_top.set(ctx, false);
                }
                ctx.send_viewport_cmd(command);
            }
        }

        if close {
            self.picker.supersede(ctx);
            self.recent.close_window(ctx);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.picker.supersede(ctx);
        }
        let pick_paths = |(action, directory): (empty::Action, Option<PathBuf>)| {
            let mut dialog = rfd::AsyncFileDialog::new();
            if let Some(directory) = directory {
                dialog = dialog.set_directory(directory);
            }
            // Finder viewports have no Frame. rfd uses AppKit's main window.
            action.pick(match frame.as_deref() {
                Some(frame) => dialog.set_parent(frame),
                None => dialog,
            })
        };
        if (pick.is_some() || (!empty && shortcuts && !self.background.editing()))
            && let Some(choice) = self.picker.update(ctx, pick, pick_paths)
        {
            match choice {
                empty::Choice::Open(paths) => self.replace_collection(ctx, paths),
                empty::Choice::Add(paths) => self.add_to_tab(ctx, paths),
            }
            ctx.request_repaint();
            return;
        }

        // Input queued while loading still belongs to discovery on its final frame.
        let was_discovering = self.discovering(ctx);
        let mut requested_at = self.opening.started_at().filter(|_| self.initial_load);
        let mut neighbors_may_have_changed = false;
        if let Some(stdin) = &mut self.stdin {
            if self.initial_load {
                requested_at = Some(stdin.started_at());
            }
            neighbors_may_have_changed = stdin.update(
                ctx,
                &mut self.session,
                &self.sort_workers,
                self.gallery.visible,
            );
            if stdin.finished() {
                self.stdin = None;
            }
        }
        let update = self.opening.update(ctx, &mut self.session);
        if cancel_restore && matches!(self.session, Ok(Some(_))) {
            self.opening.selection = None;
            self.opening.closed_view = None;
        }
        self.gallery.snapshot = self.show_file_info && self.opening.folder_status().is_some();
        neighbors_may_have_changed |= update.appended;
        if update.folder {
            self.gallery.visible = true;
            self.gallery.reveal();
            if !self.requested_size {
                if !managed
                    && self.first_window_size == Some(ctx.viewport_rect().size())
                    && self.first_window_origin == origin()
                {
                    window::place_folder_gallery(
                        ctx,
                        self.startup_monitor,
                        self.gallery_size.preferred,
                    );
                }
                self.requested_size = true;
            }
        }
        if matches!(self.session, Ok(None))
            && let Some(started_at) = self
                .opening
                .started_at()
                .or_else(|| self.stdin.as_ref().map(path_stream::PathStream::started_at))
        {
            self.loader.poll(ctx, Instant::now());
            if self.gallery.visible {
                let (count, folder_since) = if let Some(stdin) = &self.stdin {
                    (stdin.buffered_images(), None)
                } else {
                    // Global sorts update a counter without queueing one repaint per image.
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    (self.opening.buffered_images(), self.opening.folder_since())
                };
                self.gallery.waiting(ctx, count, folder_since);
                return placeholder::drag_window(ctx, tiled);
            }
            return placeholder::waiting(ctx, started_at, tiled);
        }

        let hold = menu_was_open || self.menu.is_open() || self.gallery.hold_order(ctx);
        match self.update_collection(ctx, hold) {
            collection::Update::Unchanged => {}
            collection::Update::Changed => neighbors_may_have_changed = true,
            collection::Update::ImageRemoved => {
                // Input for the removed image must not activate its neighbor.
                ctx.request_repaint();
                return;
            }
        }
        let receiving = self.receiving();

        let has_folder_status = self.opening.folder_status().is_some();
        let toggle_gallery_info = |visible: &mut bool, gallery: &mut gallery::Gallery| {
            if !was_discovering
                && !menu_was_open
                && !self.menu.is_open()
                && menu::shortcut(ctx, egui::Key::I)
            {
                toggle_file_info(visible, self.store.as_ref());
                gallery.snapshot = *visible && has_folder_status;
            }
        };
        // The backend supplies its texture limit with the first frame.
        let session = match &mut self.session {
            Ok(Some(session)) => session,
            Ok(None) => {
                self.loader.poll(ctx, Instant::now());
                // Egui can deliver a click beneath a menu or frame control even
                // when the press and release arrive in the same pass.
                let blocked = menu_was_open
                    || self.menu.is_open()
                    || self.picker.is_open()
                    || self.background.editing()
                    || egui::Popup::is_any_open(ui.ctx())
                    || ui.memory(|m| m.top_modal_layer().is_some())
                    || frame_input.consumed_press
                    || self.prompt_press_blocked;
                self.prompt_press_blocked = blocked && ui.input(|i| i.pointer.any_down());
                let mut bounds = ui.available_rect_before_wrap();
                if let Some(frame) = self.gallery.frame_layout(ui.ctx()) {
                    bounds = frame.content_area(bounds);
                }
                let restore = self.recovery_available(ui.ctx());
                let recent_height = self.recent.panel_height(ui.ctx(), bounds.height());
                // Keep the prompt legible above Saved, optional Restore and Recent.
                let actions_height =
                    tabs::SAVED_HEIGHT + if restore { tabs::RESTORE_HEIGHT } else { 0. };
                let min_height = 82. + actions_height + recent_height.unwrap_or(0.);
                let mut body = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                body.shrink_clip_rect(bounds);
                let scroll = &mut body.spacing_mut().scroll;
                let original_width = scroll.floating_allocated_width;
                scroll.floating_allocated_width = scroll.bar_width + scroll.bar_outer_margin;
                let mut area = egui::ScrollArea::vertical();
                if blocked {
                    area = area.scroll_source(egui::scroll_area::ScrollSource::NONE);
                }
                let choice = area
                    .min_scrolled_height(0.)
                    .show_styled(&mut body, |ui| {
                        // Only the vertical bar needs a gutter for window dragging.
                        ui.spacing_mut().scroll.floating_allocated_width = original_width;
                        ui.set_height(bounds.height().max(min_height));
                        let recent =
                            recent_height.and_then(|height| self.recent.show(ui, blocked, height));
                        let scale = empty::prompt_scale(
                            ui.available_size() - egui::vec2(0., actions_height),
                        );
                        self.saved_button(ui, blocked, scale);
                        if restore && self.recovery_button(ui, blocked, scale) {
                            self.restore_previous_tabs(ui.ctx());
                            return None;
                        }
                        let choice = recent
                            .map(|path| {
                                self.picker.supersede(ui.ctx());
                                OpenPaths::new(path, vec![], Depth::Shallow)
                            })
                            .or_else(|| {
                                self.picker
                                    .show(ui, &mut self.menu, blocked, tiled, pick_paths)
                            });
                        if !blocked
                            && let Some(control) = ui
                                .memory(|m| m.focused())
                                .and_then(|id| ui.ctx().read_response(id))
                            && control.gained_focus()
                            && control.layer_id == ui.layer_id()
                        {
                            control.scroll_to_me(None);
                        }
                        choice
                    })
                    .inner;
                if let Some(paths) = choice {
                    if !paths.gallery && paths.single_path().is_some() {
                        self.session = Ok(Some(session::Session::single_file(paths.first.clone())));
                        self.opening.remember_inputs(paths);
                    } else {
                        self.replace_collection(ui.ctx(), paths);
                    }
                    self.initial_load = true;
                    self.requested_size = true;
                    ui.ctx().request_repaint();
                }
                return;
            }
            Err(error) => {
                if self.opening.folder_status().is_some() || self.opening.refreshing() {
                    toggle_gallery_info(&mut self.show_file_info, &mut self.gallery);
                }
                if let Some(label) =
                    self.gallery
                        .refresh_label(ctx, &self.opening, self.show_file_info)
                {
                    self.gallery.overlay(ctx, label);
                }
                // Drain any worker from the previous session without uploading it.
                self.loader.poll(ctx, Instant::now());
                self.error_top = Some(placeholder::show(
                    ctx,
                    error,
                    self.gallery.notice_rect(ctx),
                    tiled,
                ));
                return;
            }
        };
        if self.gallery.restoring_image() {
            return placeholder::drag_window(ctx, tiled);
        }
        let discovering = receiving || self.gallery.showing_sort_progress(ctx, session);
        let switch = shortcuts
            && ((!self.gallery.visible && return_to_gallery)
                || gallery::take_switch_key(ctx, egui::Key::G));
        // The gallery may reopen the image before its first draw if
        // retiring the texture takes a frame. Cancel image navigation now.
        if self.gallery.visible || switch {
            session.cancel_pending_step();
        }
        if switch && !self.gallery.visible {
            let retiring = self.loader.showing_image();
            self.loader.clear(ctx);
            self.recent.no_current_image();
            session.view.cancel_pan();
            self.initial_load = true;
            self.requested_size = true;
            self.gallery.clear_preview(ctx);
            self.gallery.preserve_selection();
            self.gallery.visible = true;
            self.gallery.reveal();
            if retiring {
                ctx.request_repaint();
                return;
            }
        } else if switch && self.gallery.can_activate(session) {
            self.gallery.open_current(ctx, session);
            return;
        }
        if self.gallery.visible {
            // Keep the pixels behind transparent thumbnails independent of appearance.
            if session.matches().len() > 0 {
                painter.set(
                    base,
                    egui::Shape::rect_filled(ctx.content_rect(), 0., Color32::BLACK),
                );
            }
            self.loader.poll(ctx, Instant::now());
            self.gallery.draw(
                ctx,
                tiled,
                session,
                self.loader.draining(),
                receiving,
                blocked || self.menu.is_open() || self.picker.is_open(),
            );
            if self.gallery.visible {
                if !discovering {
                    toggle_gallery_info(&mut self.show_file_info, &mut self.gallery);
                }
                // Retry warnings remain actionable while a live sort catches up.
                self.gallery.status(
                    ctx,
                    session,
                    self.show_file_info && !discovering,
                    &self.opening,
                );
            }
            return;
        }
        let mut changed = std::mem::take(&mut self.initial_load);
        if session.handle_navigation_in(ctx, self.gallery.image_files(session)) {
            self.gallery.navigated(ctx, session);
            self.gallery.clear_preview(ctx);
            changed = true;
        }
        if changed {
            self.recent.no_current_image();
        }
        if !image_menu_active
            && self.loader.clip.is_none()
            && (self.loader.showing_error()
                || session.current_open_error().is_some()
                || session.pending_since().is_some()
                || self.opening.refreshing())
            && !menu_was_open
            && !self.menu.is_open()
            && menu::shortcut(ctx, egui::Key::I)
        {
            toggle_file_info(&mut self.show_file_info, self.store.as_ref());
            self.gallery.snapshot = self.show_file_info && self.opening.folder_status().is_some();
        }
        // Keep the position above the image, including while its texture loads.
        let image_layer = painter.add(egui::Shape::Noop);
        self.gallery.show_progress(ctx, session, receiving);
        self.gallery.status(
            ctx,
            session,
            self.show_file_info && !discovering,
            &self.opening,
        );
        let mut show_error = |error: &loading::LoadError| {
            let mut available = ctx.content_rect();
            if self.show_file_info
                && let Some(path) = &error.absolute_path
            {
                available.set_bottom(
                    self.file_info_hud
                        .show_error(
                            ctx,
                            path,
                            menu_was_open || self.menu.is_open(),
                            &mut self.copy,
                        )
                        .top(),
                );
            }
            self.error_top = Some(placeholder::show(ctx, error, available, tiled));
        };
        if let Some(error) = session.current_open_error() {
            if changed {
                self.loader.clear(ctx);
            }
            self.loader.poll(ctx, Instant::now());
            return show_error(error);
        }
        if changed {
            let [backward, forward] = self.prefetch;
            self.retry_after_gallery = self.gallery.draining();
            self.loader.request_window(
                ctx,
                session.order_id,
                session.current().to_owned(),
                session.neighbors_in(self.gallery.image_files(session), backward, forward),
                requested_at.unwrap_or_else(Instant::now),
            );
        } else if neighbors_may_have_changed || self.prefetch != previous_prefetch {
            let [backward, forward] = self.prefetch;
            self.loader.update_neighbors(
                session.order_id,
                session.current(),
                session.neighbors_in(self.gallery.image_files(session), backward, forward),
            );
        }
        let playable = !self.loader.showing_error();
        let loading = !self.loader.showing_image();
        if let Some(clip) = &mut self.loader.clip {
            if playable && shortcuts && !self.picker.is_open() && !self.background.editing() {
                clip.controls(
                    ctx,
                    loading,
                    &mut self.loader.sound,
                    &mut self.loader.volume,
                );
            } else {
                clip.end_hold();
            }
            clip.status(ctx);
        }
        // Texture frees run after paint, so the preview remains usable on
        // the frame that releases its reservation for playback.
        let preview = self.gallery.preview(session);
        let content = self
            .loader
            .poll_with_preview(ctx, Instant::now(), |shortfall| {
                self.gallery.release_for_playback(ctx, shortfall)
            });
        if matches!(content, Content::Image(_) | Content::Error(_)) {
            self.gallery.clear_preview(ctx);
        }
        // A new current image can spend several frames without a texture.
        // Keep the same pointer deadline across that wait.
        self.idle_pointer.on_canvas = matches!(
            content,
            Content::Image(_) | Content::Waiting(_) | Content::Loading(_)
        ) && !menu_was_open
            && !self.menu.is_open()
            && self.settings.is_none()
            && !self.picker.is_open()
            && !self.background.editing();
        let (texture_id, image) = match content {
            Content::Image(texture) => (texture.id(), texture.resolution_vec2()),
            Content::Error(error)
                if error.budget_shortfall.is_some()
                    && (self.gallery.evict_cached_tabs(ctx)
                        || preview.is_some()
                        || (self.retry_after_gallery && !self.gallery.draining())) =>
            {
                self.initial_load = true;
                ctx.request_repaint();
                return;
            }
            Content::Error(error) => {
                self.gallery.check_filmstrip(ctx, session, None);
                if !error.hard_limit
                    && error.budget_shortfall.is_none()
                    && self.gallery.retry_open(ctx, session)
                {
                    self.initial_load = true;
                }
                return show_error(error);
            }
            Content::Waiting(delay) => {
                let Some(preview) = preview else {
                    ctx.request_repaint_after(*delay);
                    return placeholder::drag_window(ctx, tiled);
                };
                preview
            }
            Content::Idle => return placeholder::drag_window(ctx, tiled),
            Content::Loading(elapsed) => {
                let Some(preview) = preview else {
                    return placeholder::image_wait(ctx, tiled, *elapsed);
                };
                preview
            }
        };
        if let Some(info) = self.loader.file_info() {
            self.gallery
                .check_filmstrip(ctx, session, info.source.version);
        }
        let scale = ctx.pixels_per_point();
        let window = ctx.content_rect();
        painter.set(base, self.background.paint(ctx));
        if self.show_file_info
            && let Some(info) = self.loader.file_info()
        {
            self.file_info_hud.show(
                ctx,
                &info,
                menu_was_open || self.menu.is_open(),
                &mut self.copy,
            );
        }
        if self.loader.showing_image()
            && self.idle_pointer.on_canvas
            && let Some(clip) = &mut self.loader.clip
        {
            let mut bounds = window;
            if let Some(top) = self.file_info_hud.top {
                bounds.set_bottom(top);
            }
            if clip.overlay(
                ctx,
                bounds,
                &mut self.loader.sound,
                &mut self.loader.volume,
                &self.idle_pointer,
            ) {
                self.idle_pointer.on_canvas = false;
                session
                    .view
                    .suspend_pan(ctx.input(|i| i.pointer.latest_pos()));
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::PointerButton { .. }
                                | egui::Event::PointerMoved(_)
                                | egui::Event::Zoom(_)
                                | egui::Event::MouseWheel { .. }
                        )
                    })
                });
            }
        }
        let rotation = session.rotation();
        let target = ctx.input(|input| {
            session
                .view
                .update(rotation.size(image), window, scale, &input.events)
        });
        if session.view.take_window_drag(tiled) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mesh = rotation.mesh(texture_id, target);
        let reduction = target.size().max_elem() * scale / image.max_elem();
        if target.is_positive()
            && window.intersects(target)
            && let Some(filter) = self.filter
            && let Some(sampling) = self.loader.still_sampling(reduction)
        {
            painter.set(image_layer, filter.paint(ctx, mesh, sampling));
        } else {
            painter.set(image_layer, mesh);
        }
        if target.is_positive()
            && window.intersects(target)
            && let Some(info) = self.loader.file_info()
            && let Some(path) = &info.source.absolute_path
        {
            self.recent.present(session.session_id, path);
        }
    }
}

enum StartupSize {
    Gallery,
    Image([f32; 2]),
}

#[cfg(any(test, target_os = "linux"))]
fn wayland_startup_viewport(
    viewport: egui::ViewportBuilder,
    paths: Option<&OpenPaths>,
    output: Option<(window::StartupMonitor, f32)>,
    preferred: Option<[u32; 2]>,
    budget: memory::Budget,
    fit_window: bool,
    start: Instant,
) -> egui::ViewportBuilder {
    let monitor = output.map(|(monitor, _)| monitor);
    let viewport = wayland_gallery_viewport(viewport, monitor, preferred);
    if fit_window
        && let Some((monitor, scale)) = output
        && let Some((path, _)) = paths.and_then(OpenPaths::single_path)
        && let StartupSize::Image(image) =
            startup::Probe::file(start, path.to_owned(), budget).wait()
    {
        return viewport.with_inner_size(view::initial_size(image, scale, monitor.size.into()));
    }
    viewport
}

#[test]
fn fit_window_applies_the_minimum_after_orientation_and_scaling() {
    let monitor = window::StartupMonitor {
        size: egui::vec2(1920., 1080.),
        rotated: false,
    };
    let rotated = loading::rotated_jpeg();
    for (path, expected) in [
        (rotated.path(), [480., 600.]),
        (
            std::path::Path::new("tests/images/corners-rotate.png"),
            [480., 280.],
        ),
        (std::path::Path::new("missing.png"), [900., 600.]),
    ] {
        let paths = OpenPaths::new(path.into(), vec![], Depth::Recursive);
        let viewport = wayland_startup_viewport(
            Default::default(),
            Some(&paths),
            Some((monitor, 2.)),
            Some([900, 600]),
            memory::Budget::new(loading::BUDGET),
            true,
            Instant::now(),
        );
        assert_eq!(viewport.inner_size, Some(expected.into()));
    }
}

#[test]
fn expired_fit_opens_at_the_saved_size_even_for_a_fast_local_image() {
    let paths = OpenPaths::new(
        "tests/images/corners-rotate.png".into(),
        vec![],
        Depth::Shallow,
    );
    let monitor = window::StartupMonitor {
        size: egui::vec2(1280., 800.),
        rotated: false,
    };
    let viewport = wayland_startup_viewport(
        Default::default(),
        Some(&paths),
        Some((monitor, 1.)),
        Some([310, 200]),
        memory::Budget::new(loading::BUDGET),
        true,
        Instant::now() - std::time::Duration::from_millis(150),
    );
    assert_eq!(viewport.inner_size, Some(egui::vec2(310., 200.)));
}

#[test]
fn default_direct_launch_requests_saved_size_before_the_first_frame() {
    let paths = OpenPaths::new(
        "tests/images/corners-rotate.png".into(),
        vec![],
        Depth::Shallow,
    );
    let monitor = window::StartupMonitor {
        size: egui::vec2(1920., 1080.),
        rotated: false,
    };
    let viewport = wayland_startup_viewport(
        Default::default(),
        Some(&paths),
        Some((monitor, 1.)),
        Some([310, 200]),
        memory::Budget::new(loading::BUDGET),
        false,
        Instant::now(),
    );
    assert_eq!(viewport.inner_size, Some(egui::vec2(310., 200.)));
}

#[cfg(test)]
fn launch(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Launch, CliError> {
    parse_launch(args).map(|(input, background)| {
        assert_eq!(background, None);
        input
    })
}

#[test]
fn background_accepts_presets_or_rgb_with_any_input() {
    use pureviewer::preferences::Background::*;
    for (value, choice) in [
        ("black", Black),
        ("white", White),
        ("checkerboard", Checkerboard),
        ("transparent", Transparent),
        ("#26a9BE", Custom([38, 169, 190])),
    ] {
        for (input, expected) in [
            (vec![], Launch::Empty),
            (
                vec!["image.png"],
                Launch::Open(
                    false,
                    Depth::Shallow.into(),
                    "image.png".into(),
                    vec![],
                    None,
                ),
            ),
            (
                vec!["-rg", "photos"],
                Launch::Open(true, Depth::Recursive.into(), "photos".into(), vec![], None),
            ),
            (vec!["-0", "-"], Launch::Stdin(false, 0, Sort::Original)),
        ] {
            let args = ["--background", value].into_iter().chain(input);
            assert_eq!(
                parse_launch(args.map(Into::into)),
                Ok((expected, Some(choice)))
            );
        }
    }
}

#[test]
fn launch_without_a_path_is_empty_and_dot_slash_escapes_help() {
    assert_eq!(launch([]), Ok(Launch::Empty));
    assert_eq!(
        launch(["./--help".into()]),
        Ok(Launch::Open(
            false,
            Depth::Shallow.into(),
            "./--help".into(),
            vec![],
            None
        ))
    );
}

#[test]
fn launch_preserves_non_utf8_paths_and_accepts_repeated_gallery_flags() {
    use std::os::unix::ffi::OsStringExt;
    let path = std::ffi::OsString::from_vec(b"photo-\xff.jpg".to_vec());
    assert_eq!(
        launch([
            "-rg".into(),
            path.clone(),
            "-gr".into(),
            "--sort".into(),
            "name".into()
        ]),
        Ok(Launch::Open(
            true,
            Depth::Recursive.into(),
            path.into(),
            vec![],
            Some(Sort::Name)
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
            Depth::Shallow.into(),
            names[0].into(),
            names[1..].iter().map(PathBuf::from).collect(),
            None
        ))
    );
    assert!(launch(["photo 2.jpg".into(), "--help".into()]).is_err());
}

#[test]
fn stdin_is_an_explicit_and_exclusive_path_source() {
    assert_eq!(
        launch(["-".into()]),
        Ok(Launch::Stdin(false, b'\n', Sort::Original))
    );
    assert_eq!(
        launch(["-0".into(), "-".into()]),
        Ok(Launch::Stdin(false, 0, Sort::Original))
    );
    assert_eq!(
        launch(["./-".into()]),
        Ok(Launch::Open(
            false,
            Depth::Shallow.into(),
            "./-".into(),
            vec![],
            None
        ))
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
fn include_hidden_applies_to_all_explicit_roots_without_changing_depth() {
    for (flags, depth) in [
        (vec![], Depth::Shallow),
        (vec!["-r"], Depth::Recursive),
        (vec!["--max-depth", "2"], Depth::Limited(2)),
    ] {
        let args = flags.into_iter().chain(["one", "--include-hidden", "two"]);
        assert_eq!(
            launch(args.map(Into::into)),
            Ok(Launch::Open(
                false,
                FolderOptions {
                    depth,
                    include_hidden: true
                },
                "one".into(),
                vec!["two".into()],
                None
            ))
        );
    }
    for args in [
        vec!["--include-hidden"],
        vec!["--include-hidden", "-"],
        vec!["-", "--include-hidden"],
    ] {
        assert!(launch(args.into_iter().map(Into::into)).is_err());
    }
}

#[test]
fn max_depth_applies_to_the_entire_launch_with_or_without_recursion_flags() {
    for flag in ["-r", "--recursive", "-rg", "-gr"] {
        for args in [
            [flag, "root", "--max-depth", "002", "file", "--sort", "name"],
            ["--max-depth", "002", "--sort", "name", "root", "file", flag],
        ] {
            assert_eq!(
                launch(args.map(Into::into)),
                Ok(Launch::Open(
                    flag.contains('g'),
                    Depth::Limited(2).into(),
                    "root".into(),
                    vec!["file".into()],
                    Some(Sort::Name)
                ))
            );
        }
    }
    for (number, depth) in [("0", 0), ("4294967295", u32::MAX)] {
        assert_eq!(
            launch(["--max-depth", number, "root"].map(Into::into)),
            Ok(Launch::Open(
                false,
                Depth::Limited(depth).into(),
                "root".into(),
                vec![],
                None
            ))
        );
    }
    assert_eq!(
        launch(["-r", "2"].map(Into::into)),
        Ok(Launch::Open(
            false,
            Depth::Recursive.into(),
            "2".into(),
            vec![],
            None
        ))
    );
}

#[test]
fn explicit_recursive_flags_accept_mixed_paths() {
    let short = launch(["-r", "photos", "favorite.png", "vacation"].map(Into::into));
    let long = launch(["--recursive", "photos", "favorite.png", "vacation"].map(Into::into));
    assert_eq!(
        short,
        Ok(Launch::Open(
            false,
            Depth::Recursive.into(),
            "photos".into(),
            vec!["favorite.png".into(), "vacation".into()],
            None,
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
            Depth::Recursive.into(),
            "photos".into(),
            vec![],
            None
        ))
    );
    assert_eq!(
        launch(["--gallery", "-0", "-"].map(Into::into)),
        Ok(Launch::Stdin(true, 0, Sort::Original))
    );
    assert!(launch(["-g", "photo.png", "-"].map(Into::into)).is_err());
}

#[cfg(test)]
mod gallery_tests;

#[test]
fn sort_accepts_gallery_pipelines_and_recursive_selections() {
    assert_eq!(
        launch(["-r", "--sort", "folder", "."].map(Into::into)),
        Ok(Launch::Open(
            false,
            Depth::Recursive.into(),
            ".".into(),
            vec![],
            Some(Sort::Folder)
        ))
    );
    assert_eq!(
        launch(["-g", "-0", "--sort", "newest", "-"].map(Into::into)),
        Ok(Launch::Stdin(true, 0, Sort::Newest))
    );
    assert_eq!(
        launch(["-rg", "--sort", "original", "."].map(Into::into)),
        Ok(Launch::Open(
            true,
            Depth::Recursive.into(),
            ".".into(),
            vec![],
            Some(Sort::Original)
        ))
    );
    assert!(launch(["--sort", "size", "."].map(Into::into)).is_err());
}

#[test]
fn explicit_gallery_uses_the_work_area_before_the_full_monitor() {
    let viewport = gallery_viewport(
        Default::default(),
        Some(egui::Rect::from_min_size(
            egui::pos2(-1400., 32.),
            egui::vec2(1512., 920.),
        )),
        Some(egui::vec2(1512., 982.)),
        None,
    );
    assert_eq!(viewport.inner_size, Some(egui::vec2(1285., 782.)));
    assert_eq!(viewport.position, Some(egui::pos2(-1286.5, 101.)));
}

#[test]
fn gallery_respects_small_monitors_and_falls_back_only_without_valid_geometry() {
    let small = Some(egui::vec2(800., 600.));
    let invalid = Some(egui::vec2(0., f32::NAN));
    for (usable, monitor, expected) in [
        (None, small, [640., 480.]),
        (invalid, small, [640., 480.]),
        (Some(egui::vec2(1920., 1080.)), small, [680., 510.]),
        (None, None, [960., 640.]),
        (None, invalid, [960., 640.]),
    ] {
        let usable = usable.map(|size| egui::Rect::from_min_size(egui::Pos2::ZERO, size));
        let viewport = gallery_viewport(Default::default(), usable, monitor, None);
        assert_eq!(viewport.inner_size, Some(expected.into()));
    }
}

#[test]
fn explicit_gallery_centers_the_preferred_size_within_screen_margins() {
    let area = egui::Rect::from_min_size(egui::pos2(-1400., 32.), egui::vec2(1400., 920.));
    let viewport = gallery_viewport(Default::default(), Some(area), None, Some([1380, 1200]));
    assert_eq!(viewport.inner_size, Some(egui::vec2(1380., 874.)));
    assert_eq!(viewport.position, Some(egui::pos2(-1390., 55.)));
}

#[test]
fn explicit_gallery_limits_saved_dimensions_without_display_geometry() {
    let viewport = wayland_gallery_viewport(Default::default(), None, Some([5000, 500]));
    assert_eq!(viewport.inner_size, Some(egui::vec2(960., 500.)));
}

#[test]
fn wayland_folder_opens_at_gallery_size_before_any_compositor_resize() {
    let monitor = window::StartupMonitor {
        size: egui::vec2(1920., 1080.),
        rotated: false,
    };
    let portrait = window::StartupMonitor {
        size: egui::vec2(1080., 1920.),
        rotated: true,
    };
    for (output, preferred, expected) in [
        (Some((monitor, 1.)), None, [1536., 864.]),
        (Some((portrait, 2.)), Some([960, 1550]), [960., 1550.]),
        (None, None, [960., 640.]),
        (None, Some([920, 680]), [920., 640.]),
    ] {
        for depth in [Depth::Shallow, Depth::Recursive] {
            let paths = OpenPaths::new("tests/images".into(), vec![], depth);
            let viewport = wayland_startup_viewport(
                egui::ViewportBuilder::default().with_inner_size(LOADING_SIZE),
                Some(&paths),
                output,
                preferred,
                memory::Budget::new(loading::BUDGET),
                true,
                Instant::now(),
            );
            assert_eq!(viewport.inner_size, Some(expected.into()));
            if output.is_some_and(|(monitor, _)| monitor.rotated) {
                assert_eq!(viewport.clamp_size_to_monitor_size, Some(false));
            }
        }
    }
}

#[test]
fn empty_wayland_launch_requests_gallery_size_before_first_paint() {
    let output = |width, height| {
        Some((
            window::StartupMonitor {
                size: egui::vec2(width, height),
                rotated: false,
            },
            1.,
        ))
    };
    for (monitor, saved, expected) in [
        (output(1920., 1080.), Some([910, 630]), [910., 630.]),
        (output(1920., 1080.), None, [1536., 864.]),
        (output(800., 600.), Some([910, 630]), [760., 570.]),
        (None, None, [960., 640.]),
        (None, Some([920, 680]), [920., 640.]),
    ] {
        let viewport = wayland_startup_viewport(
            egui::ViewportBuilder::default().with_inner_size(LOADING_SIZE),
            None,
            monitor,
            saved,
            memory::Budget::new(loading::BUDGET),
            true,
            Instant::now(),
        );
        assert_eq!(viewport.inner_size, Some(expected.into()));
    }
}
