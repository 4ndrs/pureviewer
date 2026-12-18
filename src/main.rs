mod view;
mod window;

use eframe::egui::{self, Color32, Rect, ViewportCommand};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let Some(path) = args.next() else {
        println!("Usage: pureviewer <image>");
        return Ok(());
    };
    if args.next().is_some() {
        return Err("Usage: pureviewer <image>".into());
    }
    let pixels = load(Path::new(&path))?;
    let size = [pixels.width() as usize, pixels.height() as usize];
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native(
        "PureViewer",
        options,
        Box::new(move |cc| {
            cc.egui_ctx
                .options_mut(|options| options.zoom_with_keyboard = false);
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
            let texture =
                cc.egui_ctx
                    .load_texture("current image", image, egui::TextureOptions::LINEAR);
            Ok(Box::new(Viewer {
                view: view::View::default(),
                texture,
                requested_size: false,
            }))
        }),
    )?;
    Ok(())
}

struct Viewer {
    view: view::View,
    texture: egui::TextureHandle,
    requested_size: bool,
}

impl eframe::App for Viewer {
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

        let image = self.texture.size_vec2();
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
        let target = ctx.input(|input| self.view.update(image, window, scale, &input.events));
        if self.view.take_window_drag() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        ctx.layer_painter(egui::LayerId::background()).image(
            self.texture.id(),
            target,
            uv,
            Color32::WHITE,
        );
    }
}

fn load(path: &Path) -> image::ImageResult<image::RgbaImage> {
    image::open(path).map(|img| img.into_rgba8())
}

#[test]
fn opens_supported_images_including_only_the_first_gif_frame() {
    for extension in ["jpg", "png", "webp", "bmp", "tiff", "ico", "gif"] {
        let path = format!("tests/images/red.{extension}");
        let image = load(Path::new(&path)).unwrap();
        assert_eq!(image.dimensions(), (4, 4));
        let [r, g, b, a] = image.get_pixel(0, 0).0;
        assert!(r > 240 && g < 15 && b < 15 && a == 255, "{path}");
    }
}
