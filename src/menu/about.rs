use eframe::egui::{self, Color32, Context, RichText, TextureHandle, Ui};

const EMAIL: &str = "me@4ndrs.dev";
const LINK_SIZE: f32 = 14.;

pub struct About(TextureHandle);

impl About {
    pub fn new(ctx: &Context) -> Self {
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../pureviewer.png"))
            .expect("bundled application icon");
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        Self(ctx.load_texture("pureviewer-icon", pixels, Default::default()))
    }

    pub fn show(&self, ctx: &Context) -> bool {
        let viewport = ctx.content_rect().size();
        let padding = (viewport.min_elem() / 12.).clamp(0., 20.) as i8;
        let size = (viewport - egui::Vec2::splat(2. * f32::from(padding) + 24.))
            .max(egui::Vec2::splat(1.));
        let frame = egui::Frame::new()
            .inner_margin(padding)
            .corner_radius(12)
            .fill(Color32::from_gray(32))
            .stroke(egui::Stroke::new(1_f32, Color32::from_gray(58)));
        let dialog = egui::Modal::new(egui::Id::unique("about"))
            .frame(frame)
            .show(ctx, |ui| {
                let mut visuals = egui::Visuals::dark();
                visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(202);
                visuals.weak_text_color = Some(Color32::from_gray(168));
                visuals.hyperlink_color = Color32::from_rgb(150, 182, 221);
                *ui.visuals_mut() = visuals;
                ui.set_width(size.x.min(368.));
                ui.set_max_height(size.y);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .min_scrolled_height(1.)
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            self.show_contents(ui);
                        });
                    });
            });
        !dialog.should_close()
    }

    fn show_contents(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = egui::vec2(4., 4.);
        let icon_size = ui.available_width().min(70.);
        ui.image((self.0.id(), egui::Vec2::splat(icon_size)));
        ui.label(RichText::new(crate::PRODUCT_NAME).size(24.).strong());
        ui.add_space(4.);
        ui.label(
            RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                .size(14.)
                .weak(),
        );

        ui.add_space(18.);
        ui.label(RichText::new("A fast, lightweight image viewer.").size(16.));

        ui.add_space(24.);
        ui.label(RichText::new("Developed by").size(14.));
        ui.add_space(5.);
        ui.label(
            RichText::new("Andres Eloy Rivera Garcia")
                .size(16.)
                .strong(),
        );
        ui.add_space(5.);
        if ui
            .link(RichText::new(EMAIL).size(LINK_SIZE))
            .on_hover_text("Copy email address")
            .clicked()
        {
            crate::clipboard::copy_text(ui.ctx(), EMAIL.to_owned());
        }
        ui.add_space(4.);
        link_row(ui, &["and", "PureViewer contributors"], |ui, _| {
            ui.label(RichText::new("and").size(LINK_SIZE).weak());
            ui.hyperlink_to(
                RichText::new("PureViewer contributors").size(LINK_SIZE),
                "https://github.com/4ndrs/pureviewer/graphs/contributors",
            );
        });

        ui.add_space(24.);
        link_row(
            ui,
            &["GitHub", "·", "Report an issue"],
            |ui, horizontal| {
                ui.hyperlink_to(
                    RichText::new("GitHub").size(LINK_SIZE),
                    "https://github.com/4ndrs/pureviewer",
                );
                if horizontal {
                    ui.label(
                        RichText::new("·")
                            .size(LINK_SIZE)
                            .color(Color32::from_gray(110)),
                    );
                }
                ui.hyperlink_to(
                    RichText::new("Report an issue").size(LINK_SIZE),
                    "https://github.com/4ndrs/pureviewer/issues/new/choose",
                );
            },
        );
        ui.add_space(6.);
        ui.hyperlink_to(
            RichText::new(env!("CARGO_PKG_LICENSE")).size(LINK_SIZE),
            "https://www.gnu.org/licenses/gpl-3.0.html",
        );

        ui.add_space(18.);
        let close = egui::Button::new(RichText::new("Close").size(14.).strong())
            .corner_radius(8)
            .min_size(egui::vec2(ui.available_width().min(84.), 28.));
        if ui.add(close).clicked() {
            ui.close();
        }
    }
}

fn link_row(ui: &mut Ui, labels: &[&str], add_contents: impl FnOnce(&mut Ui, bool)) {
    let width: f32 = labels
        .iter()
        .map(|&label| {
            ui.painter()
                .layout_no_wrap(
                    label.to_owned(),
                    egui::FontId::proportional(LINK_SIZE),
                    Color32::WHITE,
                )
                .size()
                .x
                .ceil()
        })
        .sum::<f32>()
        + 8. * (labels.len() - 1) as f32;
    if width <= ui.available_width() {
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                add_contents(ui, true);
            },
        );
    } else {
        add_contents(ui, false);
    }
}
