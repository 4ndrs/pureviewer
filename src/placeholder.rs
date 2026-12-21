use crate::loading::LoadError;
use eframe::egui::{self, Color32, FontId, Rect, Stroke, vec2};

pub fn drag_window(ctx: &egui::Context) {
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

pub fn waiting(ctx: &egui::Context, started_at: std::time::Instant) {
    let delay = std::time::Duration::from_millis(150).saturating_sub(started_at.elapsed());
    if delay.is_zero() {
        loading(ctx);
    } else {
        ctx.request_repaint_after(delay);
        drag_window(ctx);
    }
}

pub fn loading(ctx: &egui::Context) {
    drag_window(ctx);
    ctx.layer_painter(egui::LayerId::background()).text(
        ctx.content_rect().center(),
        egui::Align2::CENTER_CENTER,
        "Loading…",
        FontId::proportional(19.),
        Color32::WHITE,
    );
}

pub fn show(ctx: &egui::Context, error: &LoadError) {
    drag_window(ctx);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let window = ctx.content_rect();
    let width = (window.width() - 32.).max(1.);
    let reason = painter.layout(
        error.reason.to_owned(),
        FontId::proportional(19.),
        Color32::WHITE,
        width,
    );
    let name = painter.layout(
        error.filename.clone(),
        FontId::proportional(15.),
        Color32::from_gray(180),
        width,
    );
    let height = reason.size().y + 8. + name.size().y;
    let center = window.center();
    let top = center.y - (height + 56.) / 2.;
    let icon = egui::pos2(center.x, top + 18.);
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
    let mut y = top + 56.;
    for text in [reason, name] {
        let pos = egui::pos2(center.x - text.size().x / 2., y);
        y += text.size().y + 8.;
        painter.galley(pos, text, Color32::WHITE);
    }
}

pub fn sorting(
    ctx: &egui::Context,
    started: std::time::Instant,
    sort: pureviewer::discovery::Sort,
) {
    let delay = std::time::Duration::from_millis(150).saturating_sub(started.elapsed());
    if !delay.is_zero() {
        ctx.request_repaint_after(delay);
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("sort"),
    ));
    let position = ctx.content_rect().right_top() + vec2(-10., 10.);
    let label = if sort == pureviewer::discovery::Sort::Shuffle {
        "Shuffling…"
    } else {
        "Sorting…"
    };
    let galley =
        painter.layout_no_wrap(label.to_owned(), FontId::proportional(14.), Color32::WHITE);
    let rect = egui::Align2::RIGHT_TOP.anchor_size(position, galley.size());
    painter.rect_filled(rect.expand(5.), 4., Color32::from_black_alpha(180));
    painter.galley(rect.min, galley, Color32::WHITE);
}
