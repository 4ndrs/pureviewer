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
        ui.strong("File Info");
        let filename = self.filename.to_string_lossy();
        ui.add(egui::Label::new(filename.as_ref()).truncate())
            .on_hover_text(filename);
        let [width, height] = self.dimensions;
        let mut fields = vec![format!("{width} × {height}")];
        if let Some(format) = self.source.format {
            fields.push(format.into());
        }
        if let Some(bytes) = self.source.bytes {
            fields.push(format!("{bytes} B"));
        }
        ui.small(fields.join(" · "));
        ui.separator();
    }

    pub fn copy_path(&self, ctx: &Context) {
        if let Some(path) = &self.source.absolute_path {
            ctx.copy_text(path.to_string_lossy().into_owned());
        }
    }

    pub fn paint_path(&self, ctx: &Context) {
        let Some(path) = &self.source.absolute_path else {
            return;
        };
        let window = ctx.content_rect().shrink(6.);
        let padding = egui::vec2(5., 3.);
        let size = window.size() - 2. * padding;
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
            egui::pos2(window.left(), window.bottom() - box_size.y),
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
                file_info.paint_path(ctx);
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
        assert!(overlay.visual_bounding_rect().bottom() > 100.);
        assert!(
            output
                .platform_output
                .commands
                .contains(&OutputCommand::CopyText(path.into()))
        );
    }
}
