use crate::loading::LoadError;
use eframe::egui::{self, Color32, FontId, Rect, Stroke, vec2};

pub fn drag_window(ctx: &egui::Context, tiled: bool) {
    if ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } if !tiled || crate::window::drag_modifier(*modifiers)
            )
        })
    }) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

pub fn waiting(ctx: &egui::Context, started_at: std::time::Instant, tiled: bool) {
    let delay = std::time::Duration::from_millis(150).saturating_sub(started_at.elapsed());
    if delay.is_zero() {
        loading(ctx, tiled);
    } else {
        ctx.request_repaint_after(delay);
        drag_window(ctx, tiled);
    }
}

pub fn loading(ctx: &egui::Context, tiled: bool) {
    drag_window(ctx, tiled);
    ctx.layer_painter(egui::LayerId::background()).text(
        ctx.content_rect().center(),
        egui::Align2::CENTER_CENTER,
        "Loading…",
        FontId::proportional(19.),
        Color32::WHITE,
    );
}

pub fn show(ctx: &egui::Context, error: &LoadError, window: Rect, tiled: bool) {
    drag_window(ctx, tiled);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let width = (window.width() - 32.).max(1.);
    let reason = painter.layout(
        error.reason.to_owned(),
        FontId::proportional(19.),
        Color32::WHITE,
        width,
    );
    let font = FontId::proportional(15.);
    let row_height = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let mut job =
        egui::text::LayoutJob::simple(error.filename.clone(), font, Color32::from_gray(180), width);
    // The slash extends six points above the normal icon box.
    let available = window.height() - reason.size().y;
    let (header, gap) = if available < 56. + 8. + row_height {
        (51., 4.)
    } else {
        (56., 8.)
    };
    job.wrap.max_rows = (((available - header - gap) / row_height).floor() as usize).max(1);
    let name = painter.layout_job(job);
    let height = reason.size().y + gap + name.size().y;
    let center = window.center();
    let top = center.y - (height + header) / 2.;
    let icon = egui::pos2(center.x, (top + 18.).max(window.top() + 24.));
    let stroke = Stroke::new(2_f32, Color32::from_gray(165));
    let frame = Rect::from_center_size(icon, vec2(44., 34.));
    painter.rect_stroke(frame, 4., stroke, egui::StrokeKind::Inside);
    painter.circle_filled(icon + vec2(-10., -7.), 3., stroke.color);
    let line = |a, b| painter.line_segment([icon + a, icon + b], stroke);
    line(vec2(-21., 10.), vec2(-10., 0.));
    line(vec2(-10., 0.), vec2(-3., 7.));
    line(vec2(1., 4.), vec2(10., -6.));
    line(vec2(10., -6.), vec2(21., 6.));
    let slash = [icon + vec2(-13., 20.), icon + vec2(13., -20.)];
    painter.line_segment(slash, Stroke::new(7_f32, Color32::BLACK));
    painter.line_segment(
        slash,
        Stroke::new(2.5_f32, Color32::from_rgb(255, 154, 120)),
    );
    let mut y = top + header;
    for text in [reason, name] {
        let pos = egui::pos2(center.x - text.size().x / 2., y);
        y += text.size().y + gap;
        painter.galley(pos, text, Color32::WHITE);
    }
}

fn progress_due(ctx: &egui::Context, started: std::time::Instant) -> bool {
    let delay = std::time::Duration::from_millis(150).saturating_sub(started.elapsed());
    if !delay.is_zero() {
        ctx.request_repaint_after(delay);
        return false;
    }
    true
}

pub fn refresh_label(
    ctx: &egui::Context,
    started: Option<std::time::Instant>,
    failed: bool,
) -> Option<&'static str> {
    if failed {
        Some("Folder unavailable. Refresh to retry.")
    } else {
        started
            .filter(|start| progress_due(ctx, *start))
            .map(|_| "Refreshing…")
    }
}

pub fn sorting_label(
    ctx: &egui::Context,
    started: std::time::Instant,
    sort: pureviewer::discovery::Sort,
) -> Option<&'static str> {
    if !progress_due(ctx, started) {
        return None;
    }
    Some(if sort == pureviewer::discovery::Sort::Shuffle {
        "Shuffling…"
    } else {
        "Sorting…"
    })
}

pub fn sorting(
    ctx: &egui::Context,
    started: std::time::Instant,
    sort: pureviewer::discovery::Sort,
) {
    let Some(label) = sorting_label(ctx, started, sort) else {
        return;
    };
    status(ctx, label);
}

pub fn status(ctx: &egui::Context, label: &str) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("folder status"),
    ));
    let position = ctx.content_rect().right_top() + vec2(-10., 10.);
    let galley = painter.layout(
        label.to_owned(),
        FontId::proportional(14.),
        Color32::WHITE,
        (ctx.content_rect().width() - 20.).max(1.),
    );
    let rect = egui::Align2::RIGHT_TOP.anchor_size(position, galley.size());
    painter.rect_filled(rect.expand(5.), 4., Color32::from_black_alpha(180));
    painter.galley(rect.min, galley, Color32::WHITE);
}
