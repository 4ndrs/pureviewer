use eframe::egui::{self, Context, TextureHandle};

const EMAIL: &str = "me@4ndrs.dev";

pub struct About(TextureHandle);

impl About {
    pub fn new(ctx: &Context) -> Self {
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../pureviewer.png"))
            .expect("bundled kitten icon");
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        Self(ctx.load_texture("kitten", pixels, Default::default()))
    }

    pub fn show(&self, ctx: &Context) -> bool {
        let size = (ctx.content_rect().size() - egui::Vec2::splat(24.)).max(egui::Vec2::splat(1.));
        let dialog = egui::Modal::new("about".into()).show(ctx, |ui| {
            ui.set_width(size.x.min(364.));
            ui.set_max_height(size.y);
            egui::ScrollArea::vertical()
                .min_scrolled_height(1.)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.image((self.0.id(), egui::Vec2::splat(64.)));
                        ui.heading(format!(
                            "{} {}",
                            crate::PRODUCT_NAME,
                            env!("CARGO_PKG_VERSION")
                        ));
                        ui.label("Andres Eloy Rivera Garcia and PureViewer contributors");
                        ui.hyperlink_to(
                            env!("CARGO_PKG_LICENSE"),
                            "https://www.gnu.org/licenses/gpl-3.0.html",
                        );
                        ui.separator();
                        ui.add(
                            egui::Label::new(format!("Andres Eloy Rivera Garcia ({EMAIL})"))
                                .selectable(true),
                        );
                        if ui.button("Copy email").clicked() {
                            ctx.copy_text(EMAIL.to_owned());
                        }
                        ui.add_space(6.);
                        if ui.button("Close").clicked() {
                            ui.close();
                        }
                    });
                });
        });
        !dialog.should_close()
    }
}
