use super::*;

impl Gallery {
    pub fn snapshot_panel(&mut self, ui: &mut egui::Ui, checking: bool) -> bool {
        let ctx = ui.ctx();
        let frame = crate::file_info::overlay_frame().inner_margin(egui::Margin::symmetric(8, 5));
        let available = ctx.content_rect().shrink(8.) - frame.total_margin();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let layout = |text: &str, color| {
            painter.layout(
                text.into(),
                egui::FontId::proportional(14.),
                color,
                available.width().max(1.),
            )
        };
        let label = layout("Snapshot", Color32::WHITE);
        let busy = layout("Checking…", Color32::WHITE);
        let action = layout("Refresh", Color32::from_rgb(171, 216, 255));
        let progress = self
            .progress_label
            .take()
            .map(|text| layout(&text, Color32::WHITE));
        let row = label.size().y.max(20.);
        let width =
            (label.size().x + 20. + busy.size().x.max(action.size().x)).min(available.width());
        let stacked = width < label.size().x + 20. + busy.size().x.max(action.size().x);
        let size = egui::vec2(
            width.max(progress.as_ref().map_or(0., |p| p.size().x)),
            progress.as_ref().map_or(0., |p| p.size().y + 2.)
                + row
                + if stacked { busy.size().y.max(20.) } else { 0. },
        );
        let mut rect = Rect::from_min_size(available.min, size);
        let search = self.search_bounds();
        if self.visible && search.expand(8.).intersects(rect + frame.total_margin()) {
            rect = rect.translate(Vec2::new(0., search.bottom() - ctx.content_rect().top()));
        }
        self.panel_bounds = rect + frame.total_margin();
        painter.add(frame.paint(rect));
        let mut pos = rect.min;
        if let Some(p) = progress {
            let height = p.size().y;
            painter.galley(pos, p, Color32::WHITE);
            pos.y += height + 2.;
        }
        let offset = if stacked {
            egui::vec2(0., row)
        } else {
            egui::vec2(label.size().x + 20., 0.)
        };
        painter.galley(pos, label, Color32::WHITE);
        pos += offset;
        let response = ui.interact(
            Rect::from_min_max(pos, rect.max),
            ui.scope_id().with("refresh snapshot"),
            egui::Sense::click(),
        );
        painter.galley(pos, if checking { busy } else { action }, Color32::WHITE);
        !checking && response.clicked()
    }
}
