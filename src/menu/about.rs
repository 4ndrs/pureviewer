use crate::dialog;
use crate::scrollbar::StyledScroll as _;
use eframe::egui::{self, Context, RichText, TextureHandle, Ui};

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
        if crate::dialog_window::separate(ctx) {
            return crate::dialog_window::window(
                ctx,
                crate::dialog_window::ABOUT,
                [
                    390.,
                    if cfg!(target_os = "linux") {
                        474.
                    } else {
                        462.
                    },
                ],
                false,
                |ui| {
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        return false;
                    }
                    dialog::apply(ui);
                    let mut margin = egui::Margin::same(16);
                    if crate::dialog_window::unified(ui.ctx()) {
                        margin.top = if cfg!(target_os = "linux") { 38 } else { 26 };
                    }
                    egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                        egui::ScrollArea::vertical().show_styled(ui, |ui| {
                            ui.vertical_centered(|ui| self.show_contents(ui))
                        });
                    });
                    true
                },
            )
            .unwrap_or(false);
        }
        let viewport = ctx.content_rect().size();
        let short = viewport.y < 200.;
        let available = dialog::available(viewport, short);
        let (padding, _) = dialog::spacing(available.x, short, available.x < 400.);
        let size = (available - egui::Vec2::splat(2. * padding)).max(egui::Vec2::splat(1.));
        let dialog = dialog::modal(ctx, egui::Id::unique("about"))
            .frame(dialog::frame(ctx).inner_margin(padding as i8))
            .show(ctx, |ui| {
                dialog::apply(ui);
                ui.set_width(size.x.min(368.));
                ui.set_max_height(size.y);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .min_scrolled_height(1.)
                    .show_styled(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            self.show_contents(ui);
                            dialog::reveal_focus(ui);
                        });
                    });
            });
        !dialog.should_close()
    }

    fn show_contents(&self, ui: &mut Ui) {
        let icon_size = ui.available_width().min(70.);
        ui.image((self.0.id(), egui::Vec2::splat(icon_size)));
        ui.label(
            RichText::new(crate::PRODUCT_NAME)
                .size(24.)
                .strong()
                .color(ui.visuals().text_color()),
        );
        ui.add_space(4.);
        let commit = env!("PUREVIEWER_COMMIT");
        let label = |text: &str| RichText::new(text).size(LINK_SIZE).weak();
        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        if commit.is_empty() {
            ui.label(label(&version));
        } else {
            let short = env!("PUREVIEWER_SHORT_COMMIT");
            let prefix = format!("{version} (");
            let hash = |ui: &mut Ui| {
                ui.hyperlink_to(
                    RichText::new(short).size(LINK_SIZE),
                    format!("https://github.com/4ndrs/pureviewer/commit/{commit}"),
                );
                ui.label(label(")"));
            };
            link_row(ui, &[&prefix, short, ")"], 0., |ui, horizontal| {
                if horizontal {
                    ui.label(label(&prefix));
                    hash(ui);
                } else {
                    ui.label(label(&version));
                    link_row(ui, &["(", short, ")"], 0., |ui, _| {
                        ui.label(label("("));
                        hash(ui);
                    });
                }
            });
        }

        ui.add_space(18.);
        ui.label(RichText::new("A fast, lightweight image viewer.").size(16.));

        ui.add_space(24.);
        ui.label(RichText::new("Developed by").size(14.));
        ui.add_space(5.);
        ui.label(
            RichText::new("Andres Eloy Rivera Garcia")
                .size(16.)
                .strong()
                .color(ui.visuals().text_color()),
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
        link_row(ui, &["and", "PureViewer contributors"], 8., |ui, _| {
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
            8.,
            |ui, horizontal| {
                ui.hyperlink_to(
                    RichText::new("GitHub").size(LINK_SIZE),
                    "https://github.com/4ndrs/pureviewer",
                );
                if horizontal {
                    ui.label(RichText::new("·").size(LINK_SIZE).weak());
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
        let close =
            egui::Button::new("Close").min_size(egui::vec2(ui.available_width().min(84.), 0.));
        if ui.add(dialog::Action::Secondary.button(close)).clicked() {
            ui.close();
        }
    }
}

fn link_row(ui: &mut Ui, labels: &[&str], spacing: f32, add_contents: impl FnOnce(&mut Ui, bool)) {
    let width: f32 = labels
        .iter()
        .map(|&label| {
            ui.painter()
                .layout_no_wrap(
                    label.to_owned(),
                    egui::FontId::proportional(LINK_SIZE),
                    ui.visuals().text_color(),
                )
                .size()
                .x
                .ceil()
        })
        .sum::<f32>()
        + spacing * (labels.len() - 1) as f32;
    if width <= ui.available_width() {
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                add_contents(ui, true);
            },
        );
    } else {
        add_contents(ui, false);
    }
}
