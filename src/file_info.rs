use crate::loading::ImageMetadata;
use eframe::egui::{self, Color32, Context};
use std::ffi::OsStr;

pub struct FileInfo<'a> {
    pub filename: &'a OsStr,
    pub dimensions: [usize; 2],
    pub source: &'a ImageMetadata,
}

impl FileInfo<'_> {
    pub fn show_header(&self, ui: &mut egui::Ui) {
        ui.add(egui::Label::new(egui::RichText::new("File Info").strong()).selectable(false));
        let filename = self.filename.to_string_lossy();
        ui.add(
            egui::Label::new(filename.as_ref())
                .truncate()
                .selectable(false),
        )
        .on_hover_text(filename);
        let [width, height] = self.dimensions;
        let mut fields = vec![format!("{width} × {height}")];
        if let Some(format) = self.source.format {
            fields.push(format.into());
        }
        if let Some(bytes) = self.source.bytes {
            fields.push(format!("{bytes} B"));
        }
        ui.add(egui::Label::new(egui::RichText::new(fields.join(" · ")).small()).selectable(false));
        ui.separator();
    }

    pub fn clipboard_path(&self) -> Option<&str> {
        self.source.absolute_path.as_deref()?.to_str()
    }

    pub fn copy_path(&self, ctx: &Context) {
        if let Some(path) = self.clipboard_path() {
            ctx.copy_text(path.to_owned());
        }
    }

    pub fn paint_path(&self, ctx: &Context, image: egui::Rect) {
        let Some(path) = &self.source.absolute_path else {
            return;
        };
        let visible = ctx.content_rect().intersect(image);
        if !visible.is_positive() {
            return;
        }
        let window = ctx.content_rect().shrink(6.);
        let padding = egui::vec2(5., 3.);
        let left = (visible.left() + 6.)
            .min(window.right() - 96.)
            .max(window.left());
        let size = egui::vec2(window.right() - left, window.height()) - 2. * padding;
        if size.x < 10. || size.y < 17. {
            return;
        }
        let mut job = egui::text::LayoutJob::simple(
            path.to_string_lossy().into_owned(),
            egui::FontId::proportional(11.),
            Color32::WHITE,
            size.x,
        );
        job.wrap.max_rows = (size.y / 17.) as usize;
        let painter = ctx.layer_painter(egui::LayerId::background());
        let galley = painter.layout_job(job);
        let box_size = galley.size() + 2. * padding;
        let bounds = egui::Rect::from_min_size(
            egui::pos2(left, (visible.bottom() - 6. - box_size.y).max(window.top())),
            box_size,
        );
        painter.rect_filled(bounds, 3., Color32::from_black_alpha(180));
        painter.galley(bounds.min + padding, galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{OutputCommand, Pos2, RawInput, Rect, Shape, vec2};

    #[cfg(unix)]
    #[test]
    fn path_with_invalid_utf8_is_unavailable_for_clipboard_copy() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let source = ImageMetadata {
            absolute_path: Some(OsString::from_vec(b"/tmp/image-\xff.png".to_vec()).into()),
            ..Default::default()
        };
        let file_info = FileInfo {
            filename: source.absolute_path.as_ref().unwrap().file_name().unwrap(),
            dimensions: [8, 8],
            source: &source,
        };
        assert_eq!(file_info.clipboard_path(), None);
        let output = Context::default().run(Default::default(), |ctx| file_info.copy_path(ctx));
        assert!(output.platform_output.commands.is_empty());
    }

    #[test]
    fn small_overlay_wraps_and_copy_keeps_the_complete_unicode_path() {
        let path = "/Volumes/Pictures/album of summer images/vacances/été avec des amis.png";
        let info = ImageMetadata {
            absolute_path: Some(path.into()),
            format: Some("PNG"),
            bytes: Some(256),
        };
        let file_info = FileInfo {
            filename: OsStr::new("été avec des amis.png"),
            dimensions: [32, 24],
            source: &info,
        };
        let window = Rect::from_min_size(Pos2::ZERO, vec2(160., 120.));
        let ctx = Context::default();
        let output = ctx.run(
            RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ctx| {
                file_info.paint_path(
                    ctx,
                    Rect::from_min_max(egui::pos2(24., 5.), egui::pos2(136., 96.)),
                );
                file_info.copy_path(ctx);
            },
        );
        let overlay = output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Text(text) if text.galley.text() == path => Some(text),
                _ => None,
            })
            .unwrap();
        assert!(overlay.galley.rows.len() > 1);
        assert!(window.contains_rect(overlay.visual_bounding_rect()));
        assert!(overlay.visual_bounding_rect().left() > 30.);
        assert!(overlay.visual_bounding_rect().bottom() > 65.);
        assert!(overlay.visual_bounding_rect().bottom() < 96.);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::CopyText(path.into()))
        );
    }
}
