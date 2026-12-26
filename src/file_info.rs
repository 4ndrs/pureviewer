use crate::{clipboard::CopyImage, loading::ImageMetadata};
use eframe::egui::{self, Context, Event, PointerButton, Sense};

pub struct FileInfo<'a> {
    pub dimensions: [usize; 2],
    pub source: &'a ImageMetadata,
}

impl FileInfo<'_> {
    fn details(&self) -> String {
        let [width, height] = self.dimensions;
        let dimensions = match self.source.reduced_from {
            Some([original_width, original_height]) => {
                format!(
                    "Reduced {width} × {height} (original {original_width} × {original_height})"
                )
            }
            None => format!("{width} × {height}"),
        };
        let mut fields = vec![dimensions];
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
        if let Some(modified) = &self.source.modified_local {
            fields.push(format!("Modified {modified}"));
        }
        fields.join(" · ")
    }
}

#[derive(Default)]
pub struct Hud {
    pub top: Option<f32>,
    capture_primary: bool,
    dismissing_with_pointer: bool,
}

fn clipboard_path(path: &std::path::Path) -> Option<&str> {
    path.to_str()
}

impl Hud {
    pub fn show(
        &mut self,
        ctx: &Context,
        info: &FileInfo<'_>,
        menu_active: bool,
        copy: &mut CopyImage,
    ) {
        self.panel(
            ctx,
            info.source.absolute_path.as_deref(),
            Some(info.details()),
            menu_active,
            copy,
        );
    }

    pub fn show_error(
        &mut self,
        ctx: &Context,
        path: &std::path::Path,
        menu_active: bool,
        copy: &mut CopyImage,
    ) -> egui::Rect {
        self.panel(ctx, Some(path), None, menu_active, copy)
    }

    fn panel(
        &mut self,
        ctx: &Context,
        path: Option<&std::path::Path>,
        details: Option<String>,
        menu_active: bool,
        copy: &mut CopyImage,
    ) -> egui::Rect {
        let interactive = !menu_active && !self.dismissing_with_pointer;
        self.dismissing_with_pointer = !interactive && ctx.input(|i| i.pointer.primary_down());
        const OUTSIDE_MARGIN: f32 = 8.;
        let max_width = (ctx.content_rect().width() - 2. * OUTSIDE_MARGIN).max(1.);
        let area = egui::Area::new(egui::Id::unique("file info hud"))
            .order(egui::Order::Middle)
            .anchor(egui::Align2::LEFT_BOTTOM, [OUTSIDE_MARGIN, -OUTSIDE_MARGIN])
            .movable(false)
            .show(ctx, |ui| {
                ui.set_max_width(max_width);
                crate::appearance::overlay(ui.visuals())
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        let font = egui::FontId::proportional(11.);
                        let inline = path.is_some_and(|path| {
                            let path = path.to_string_lossy();
                            let Some(details) = &details else {
                                return false;
                            };
                            let width = |text: &str| {
                                ui.painter()
                                    .layout_no_wrap(
                                        text.into(),
                                        font.clone(),
                                        ui.visuals().strong_text_color(),
                                    )
                                    .size()
                                    .x
                            };
                            width(&path) + width(details) + ui.spacing().item_spacing.x
                                <= ui.available_width()
                        });
                        let row = if inline {
                            egui::Layout::left_to_right(egui::Align::Center)
                        } else {
                            egui::Layout::top_down(egui::Align::Min)
                        };
                        ui.with_layout(row, |ui| {
                            if let Some(path) = path {
                                let full = path.to_string_lossy();
                                let job_for = |text| {
                                    let mut job = egui::text::LayoutJob::simple(
                                        text,
                                        font.clone(),
                                        ui.visuals().strong_text_color(),
                                        ui.available_width(),
                                    );
                                    job.wrap.max_rows = 2;
                                    job
                                };
                                let mut galley = ui.painter().layout_job(job_for(full.to_string()));
                                let shortened = galley.elided;
                                if shortened && let Some(filename) = path.file_name() {
                                    galley = ui.painter().layout_job(job_for(format!(
                                        "…/{}",
                                        filename.to_string_lossy()
                                    )));
                                }

                                let clipboard = clipboard_path(path).filter(|_| interactive);
                                let label = egui::Label::new(galley)
                                    .selectable(false)
                                    .show_tooltip_when_elided(false);
                                let response = if clipboard.is_some() {
                                    // This pointer shortcut must leave Tab available to
                                    // the folder status controls.
                                    ui.add(label.sense(Sense::CLICK))
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                } else {
                                    ui.add(label)
                                };
                                if shortened && interactive {
                                    let margins = egui::Frame::popup(&ctx.global_style())
                                        .total_margin()
                                        .sum();
                                    let width = (ctx.content_rect().width() - margins.x - 2.)
                                        .clamp(1., 360.);
                                    egui::Tooltip::for_enabled(&response)
                                        .width(width)
                                        .show(|ui| {
                                            ui.set_max_width(width);
                                            ui.add(
                                                egui::Label::new(full.as_ref())
                                                    .wrap()
                                                    .selectable(false),
                                            );
                                        });
                                }
                                if let Some(path) = clipboard
                                    && response.clicked()
                                {
                                    copy.copy_path(ctx, path.to_owned());
                                }
                            }
                            if let Some(details) = details {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(details)
                                            .size(11.)
                                            .color(ui.visuals().text_color()),
                                    )
                                    .selectable(false),
                                );
                            }
                        });
                    });
            });

        // The image view consumes raw pointer events after the HUD handles its widgets.
        ctx.input_mut(|input| {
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
                _ => true,
            });
        });
        self.top = Some(area.response.rect.top());
        area.response.rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Modifiers, MouseWheelUnit, OutputCommand, Pos2, RawInput, Rect, Shape, vec2};

    #[test]
    fn file_info_labels_original_and_reduced_dimensions() {
        let source = ImageMetadata {
            format: Some("PNG"),
            reduced_from: Some([800, 200]),
            ..Default::default()
        };
        let details = FileInfo {
            dimensions: [400, 100],
            source: &source,
        }
        .details();
        assert_eq!(details, "Reduced 400 × 100 (original 800 × 200) · PNG");
    }

    #[test]
    fn wide_window_keeps_long_path_and_metadata_on_one_row() {
        let path = "/very-long-directory".repeat(7) + "/photo.png";
        let source = ImageMetadata {
            absolute_path: Some(path.clone().into()),
            format: Some("PNG"),
            bytes: Some(256),
            ..Default::default()
        };
        let info = FileInfo {
            dimensions: [32, 24],
            source: &source,
        };
        let window = Rect::from_min_size(Pos2::ZERO, vec2(1080., 370.));
        let ctx = Context::default();
        let mut hud = Hud::default();
        let mut copy = CopyImage::new(crate::memory::Budget::new(8 << 20));
        let mut draw = || {
            ctx.test_pass(
                RawInput {
                    screen_rect: Some(window),
                    ..Default::default()
                },
                |ctx| hud.show(ctx, &info, false, &mut copy),
            )
        };
        draw();
        draw();
        let output = draw();
        let galley = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(text) if text.galley.text() == label => Some(text),
                    _ => None,
                })
                .unwrap()
        };
        let path = galley(&path);
        let details = galley("32 × 24 · 256 B · PNG");
        assert_eq!(path.galley.rows.len(), 1);
        assert!(path.galley.size().x > 540.);
        assert!(
            (path.visual_bounding_rect().center().y - details.visual_bounding_rect().center().y)
                .abs()
                <= 2.
        );
        assert!(details.visual_bounding_rect().right() <= window.right() - 8.);
    }

    #[test]
    fn hud_wraps_at_window_corner_and_copies_without_changing_view() {
        let _guard = crate::clipboard::COPY_TEST.lock().unwrap();
        let path = "/Volumes/Pictures/album of summer images/averylongdirectorysegmentwithoutanyspacesthatmustwrapinsidethedesktopwindow/another even longer nested folder/été avec des amis.png";
        let info = ImageMetadata {
            absolute_path: Some(path.into()),
            modified_local: Some("2026-04-18 17:42:09".into()),
            format: Some("PNG"),
            bytes: Some(256),
            ..Default::default()
        };
        let info = FileInfo {
            dimensions: [32, 24],
            source: &info,
        };
        let window = Rect::from_min_size(Pos2::ZERO, vec2(200., 370.));
        let ctx = Context::default();
        ctx.global_style_mut(|style| style.interaction.tooltip_delay = 0.);
        let mut time = 0.;
        let mut hud = Hud::default();
        let mut copy = CopyImage::new(crate::memory::Budget::new(8 << 20));
        let mut menu = crate::menu::Menu::default();
        let mut view = crate::view::View::default();
        let mut draw = |events| {
            time += 0.1;
            let mut view_rect = Rect::NOTHING;
            let output = ctx.test_pass(
                RawInput {
                    screen_rect: Some(window),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let menu_was_open = menu.is_open();
                    menu.show(ctx, true);
                    hud.show(ctx, &info, menu_was_open || menu.is_open(), &mut copy);
                    copy.poll(ctx, None, false);
                    view_rect = ctx.input(|i| view.update(vec2(800., 600.), window, 1., &i.events));
                    assert!(!view.take_window_drag(false));
                },
            );
            (output, view_rect)
        };
        draw(vec![]);
        draw(vec![]);
        let (output, before) = draw(vec![]);
        let overlay = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(text) if text.galley.text().starts_with('…') => Some(text),
                _ => None,
            })
            .unwrap();
        let details = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(text)
                    if text.galley.text().contains("Modified 2026-04-18 17:42:09") =>
                {
                    Some(text)
                }
                _ => None,
            })
            .unwrap();
        assert!(window.contains_rect(details.visual_bounding_rect()));
        let bounds = overlay.visual_bounding_rect();
        let visible = overlay
            .galley
            .rows
            .iter()
            .flat_map(|row| row.glyphs.iter().map(|glyph| glyph.chr))
            .collect::<String>();
        assert!(visible.contains("été avec des amis.png"), "{visible}");
        assert!(window.contains_rect(bounds));
        assert!(bounds.left() < 24. && bounds.bottom() > window.bottom() - 45.);
        // The context menu can cover the top of the path. Click the exposed text.
        let pointer = bounds.left_bottom() + vec2(12., -3.);
        draw(vec![Event::PointerMoved(pointer)]);
        draw(vec![]);
        draw(vec![]);
        let (hovered, _) = draw(vec![]);
        let tooltip = hovered
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(text) if text.galley.text() == path => Some(text),
                _ => None,
            })
            .expect("full path tooltip");
        let tooltip_bounds = tooltip.visual_bounding_rect();
        assert!(window.contains_rect(tooltip_bounds), "{tooltip_bounds:?}");
        assert!(tooltip.galley.rows.len() > 2);
        let click = |pressed| Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let menu_button = |pressed| Event::PointerButton {
            pos: egui::pos2(100., 12.),
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        draw(vec![menu_button(true)]);
        draw(vec![menu_button(false)]);
        draw(vec![Event::PointerMoved(pointer), click(true)]);
        let (dismissed, _) = draw(vec![click(false)]);
        assert!(dismissed.platform_output.commands.is_empty());
        draw(vec![]);
        let (_, after_press) = draw(vec![Event::PointerMoved(pointer), click(true)]);
        assert_eq!(before, after_press);
        let (output, after_release) = draw(vec![click(false)]);
        assert_eq!(before, after_release);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::CopyText(path.into()))
        );
        let notices = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Path copied"))
                .count()
        };
        assert_eq!(notices(&output), 1);
        for _ in 0..20 {
            draw(vec![]);
        }
        draw(vec![click(true)]);
        assert_eq!(notices(&draw(vec![click(false)]).0), 1);
        for _ in 0..20 {
            draw(vec![]);
        }
        assert_eq!(notices(&draw(vec![]).0), 1);
        for _ in 0..10 {
            draw(vec![]);
        }
        assert_eq!(notices(&draw(vec![]).0), 0);
        let (_, zoomed) = draw(vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: MouseWheelUnit::Line,
            delta: vec2(0., 1.),
            modifiers: Modifiers::NONE,
        }]);
        assert!(zoomed.width() > before.width());
        assert!(!ctx.egui_wants_keyboard_input());
    }

    #[cfg(unix)]
    #[test]
    fn lossy_display_does_not_replace_unrepresentable_path_on_clipboard() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let path = OsString::from_vec(b"/tmp/image-\xff.png".to_vec());
        assert_eq!(clipboard_path(path.as_ref()), None);
    }
}
