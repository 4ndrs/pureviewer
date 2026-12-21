mod fonts;

use crate::loading::ImageMetadata;
use eframe::egui::{self, Color32, Context, Event, PointerButton, Sense};

pub struct FileInfo<'a> {
    pub dimensions: [usize; 2],
    pub source: &'a ImageMetadata,
}

impl FileInfo<'_> {
    fn clipboard_path(&self) -> Option<&str> {
        self.source.absolute_path.as_deref()?.to_str()
    }

    fn details(&self) -> String {
        let [width, height] = self.dimensions;
        let mut fields = vec![format!("{width} × {height}")];
        if let Some(bytes) = self.source.bytes {
            let size = if bytes >= 1024 * 1024 {
                format!("{:.1} MiB", bytes as f64 / (1024. * 1024.))
            } else if bytes >= 1024 {
                format!("{:.1} KiB", bytes as f64 / 1024.)
            } else {
                format!("{bytes} B")
            };
            fields.push(size);
        }
        if let Some(format) = self.source.format {
            fields.push(format.into());
        }
        fields.join(" · ")
    }
}

#[derive(Default)]
pub struct Hud {
    fonts: fonts::Fallback,
    capture_primary: bool,
}

impl Hud {
    pub fn show(&mut self, ctx: &Context, info: &FileInfo<'_>) {
        let max_width = (ctx.content_rect().width() - 34.).clamp(1., 540.);
        let area = egui::Area::new("file info hud".into())
            .order(egui::Order::Middle)
            .anchor(egui::Align2::LEFT_BOTTOM, [8., -8.])
            .movable(false)
            .show(ctx, |ui| {
                ui.set_max_width(max_width);
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(204))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_white_alpha(48)))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        let font = egui::FontId::proportional(11.);
                        let details = info.details();
                        let path = info
                            .source
                            .absolute_path
                            .as_ref()
                            .map(|path| path.to_string_lossy());
                        let inline = path.as_ref().is_some_and(|path| {
                            self.fonts.ensure(ctx, path);
                            let width = |text: &str| {
                                ui.painter()
                                    .layout_no_wrap(text.into(), font.clone(), Color32::WHITE)
                                    .size()
                                    .x
                            };
                            width(path) + width(&details) + ui.spacing().item_spacing.x
                                <= ui.available_width()
                        });
                        let row = if inline {
                            egui::Layout::left_to_right(egui::Align::Center)
                        } else {
                            egui::Layout::top_down(egui::Align::Min)
                        };
                        ui.with_layout(row, |ui| {
                            if let Some(path) = path {
                                let mut job = egui::text::LayoutJob::simple(
                                    path.into_owned(),
                                    font,
                                    Color32::WHITE,
                                    ui.available_width(),
                                );
                                job.wrap.max_rows = 2;
                                let label = egui::Label::new(job).selectable(false);
                                if let Some(path) = info.clipboard_path() {
                                    let response = ui
                                        .add(label.sense(Sense::click()))
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if response.clicked() {
                                        ctx.copy_text(path.to_owned());
                                    }
                                    response.surrender_focus();
                                } else {
                                    ui.add(label);
                                }
                            }
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(details)
                                        .size(11.)
                                        .color(Color32::from_gray(200)),
                                )
                                .selectable(false),
                            );
                        });
                    });
            });

        // The image view consumes raw pointer events after the HUD handles its widgets.
        ctx.input_mut(|input| {
            let hovered = input
                .pointer
                .hover_pos()
                .is_some_and(|p| area.response.rect.contains(p));
            input.events.retain(|event| match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    let captured = if *pressed {
                        self.capture_primary = area.response.rect.contains(*pos);
                        self.capture_primary
                    } else {
                        std::mem::take(&mut self.capture_primary)
                    };
                    !captured
                }
                Event::MouseWheel { .. } | Event::Zoom(_) => !hovered,
                _ => true,
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, MouseWheelUnit, OutputCommand, Pos2, RawInput, Rect, Shape, vec2};

    #[test]
    fn hud_wraps_at_window_corner_and_copies_without_changing_view() {
        let path = "/Volumes/Pictures/album of summer images/very long names/été avec des amis.png";
        let info = ImageMetadata {
            absolute_path: Some(path.into()),
            format: Some("PNG"),
            bytes: Some(256),
        };
        let info = FileInfo {
            dimensions: [32, 24],
            source: &info,
        };
        let window = Rect::from_min_size(Pos2::ZERO, vec2(200., 140.));
        let ctx = Context::default();
        let mut hud = Hud::default();
        let mut view = crate::view::View::default();
        let mut draw = |events| {
            let mut view_rect = Rect::NOTHING;
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(window),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    hud.show(ctx, &info);
                    view_rect = ctx.input(|i| view.update(vec2(800., 600.), window, 1., &i.events));
                    assert!(!view.take_window_drag());
                },
            );
            (output, view_rect)
        };
        draw(vec![]);
        draw(vec![]);
        let (output, before) = draw(vec![]);
        let overlay = output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Text(text) if text.galley.text() == path => Some(text),
                _ => None,
            })
            .unwrap();
        let bounds = overlay.visual_bounding_rect();
        assert!(overlay.galley.rows.len() > 1);
        assert!(window.contains_rect(bounds));
        assert!(bounds.left() < 24. && bounds.bottom() > 95.);
        let pointer = bounds.left_top() + vec2(12., 3.);
        let click = |pressed| Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (_, after_press) = draw(vec![Event::PointerMoved(pointer), click(true)]);
        assert_eq!(before, after_press);
        let (output, after_release) = draw(vec![
            click(false),
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(before, after_release);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::CopyText(path.into()))
        );
        assert!(!ctx.wants_keyboard_input());
    }

    #[cfg(unix)]
    #[test]
    fn lossy_display_does_not_replace_unrepresentable_path_on_clipboard() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let source = ImageMetadata {
            absolute_path: Some(OsString::from_vec(b"/tmp/image-\xff.png".to_vec()).into()),
            ..Default::default()
        };
        let info = FileInfo {
            dimensions: [8, 8],
            source: &source,
        };
        assert_eq!(info.clipboard_path(), None);
    }
}
