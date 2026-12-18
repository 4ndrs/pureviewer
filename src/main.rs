mod loading;
mod placeholder;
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
    let loaded = loading::load(Path::new(&path));
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_resizable(true);
    if loaded.is_err() {
        viewport = viewport.with_inner_size([480., 280.]);
    }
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
            let content = loaded.map(|pixels| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
                cc.egui_ctx
                    .load_texture("current image", image, egui::TextureOptions::LINEAR)
            });
            Ok(Box::new(Viewer {
                view: view::View::default(),
                content,
                requested_size: false,
            }))
        }),
    )?;
    Ok(())
}

struct Viewer {
    view: view::View,
    content: Result<egui::TextureHandle, loading::LoadError>,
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

        let texture = match &self.content {
            Ok(texture) => texture,
            Err(error) => return placeholder::show(ctx, error),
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
        let target = ctx.input(|input| self.view.update(image, window, scale, &input.events));
        if self.view.take_window_drag() {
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
