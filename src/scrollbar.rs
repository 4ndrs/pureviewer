use eframe::egui::{self, Painter, Rect, ScrollArea, Ui, scroll_area::ScrollAreaOutput};

pub fn paint(
    painter: &Painter,
    track: Rect,
    axis: usize,
    span: std::ops::Range<f32>,
    expanded: bool,
    fade: f32,
) {
    let style = painter.ctx().global_style();
    let visuals = &style.visuals;
    let scroll = style.spacing.scroll;
    let cross = 1 - axis;
    let width = if expanded {
        painter.rect_filled(
            track,
            0.,
            visuals
                .extreme_bg_color
                .gamma_multiply(scroll.active_background_opacity * fade),
        );
        track.size()[cross]
    } else {
        // Keep the fill visible inside the outline even when collapsed.
        scroll.floating_width.max(6.).min(track.size()[cross])
    };
    let mut rect = track;
    rect.min[axis] = span.start;
    rect.max[axis] = span.end;
    rect.min[cross] = track.center()[cross] - width * 0.5;
    rect.max[cross] = rect.min[cross] + width;
    let mut stroke = visuals.window_stroke;
    if expanded {
        // Keep the active edge legible even over tiles that match the fill.
        stroke.color = visuals.strong_text_color().gamma_multiply(0.7);
    }
    painter.rect(
        rect,
        rect.width().min(rect.height()) * 0.5,
        crate::appearance::floating_control_fill(visuals).gamma_multiply(fade),
        (stroke.width, stroke.color.gamma_multiply(fade)),
        egui::StrokeKind::Inside,
    );
}

pub trait StyledScroll: Sized {
    fn show_styled<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> ScrollAreaOutput<R> {
        self.show_styled_viewport(ui, |ui, _| contents(ui))
    }

    fn show_styled_viewport<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> ScrollAreaOutput<R>;
}

impl StyledScroll for ScrollArea {
    fn show_styled_viewport<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui, Rect) -> R,
    ) -> ScrollAreaOutput<R> {
        // egui owns geometry, hit testing, drag, focus and kinetic scrolling.
        // Replace only its scrollbar paint, preserving styles inside the pane.
        let original = ui.style().clone();
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.dormant_background_opacity = 0.;
        scroll.active_background_opacity = 0.;
        scroll.interact_background_opacity = 0.;
        scroll.dormant_handle_opacity = 0.;
        scroll.active_handle_opacity = 0.;
        scroll.interact_handle_opacity = 0.;
        let out = self.show_viewport(ui, |ui, viewport| {
            ui.set_style(original.clone());
            contents(ui, viewport)
        });
        ui.set_style(original);
        for axis in 0..2 {
            let content = out.content_size[axis];
            if content <= out.inner_rect.size()[axis].ceil() {
                continue;
            }
            // egui 0.38 registers each scrollbar under its axis index. Use its
            // actual response rect so nested clips and reserved gutters agree.
            let Some(bar) = ui.ctx().read_response(out.id.with(axis)) else {
                continue;
            };
            let track = bar.rect;
            let extent = track.size()[axis];
            if extent <= 0. || content <= extent {
                continue;
            }
            let active = bar.hovered() || bar.is_pointer_button_down_on();
            let shown = active
                || ui.rect_contains_pointer(out.inner_rect)
                || out.state.velocity() != egui::Vec2::ZERO;
            let fade = ui
                .ctx()
                .animate_bool_responsive(bar.id.with("visible"), shown);
            if fade <= 0. {
                continue;
            }
            let length = (extent * extent / content)
                .max(ui.spacing().scroll.handle_min_length)
                .min(extent);
            let start = track.min[axis]
                + (extent - length) * out.state.clamped_offset()[axis] / (content - extent);
            paint(
                ui.painter(),
                track,
                axis,
                start..start + length,
                active,
                fade,
            );
        }
        out
    }
}
