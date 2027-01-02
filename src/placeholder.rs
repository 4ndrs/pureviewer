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

fn loading(ctx: &egui::Context, tiled: bool) {
    drag_window(ctx, tiled);
    ctx.layer_painter(egui::LayerId::background()).text(
        ctx.content_rect().center(),
        egui::Align2::CENTER_CENTER,
        "Loading…",
        FontId::proportional(19.),
        ctx.global_style().visuals.strong_text_color(),
    );
}

/// Return the top of the painted error for overlays sharing this window.
pub fn show(ctx: &egui::Context, error: &LoadError, window: Rect, tiled: bool) -> f32 {
    drag_window(ctx, tiled);
    let visuals = &ctx.global_style().visuals;
    let painter = ctx.layer_painter(egui::LayerId::background());
    let width = (window.width() - 32.).max(1.);
    let reason = painter.layout(
        error.reason.to_owned(),
        FontId::proportional(19.),
        visuals.strong_text_color(),
        width,
    );
    let font = FontId::proportional(15.);
    let row_height = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let mut job = egui::text::LayoutJob::simple(
        error.filename.clone(),
        font,
        visuals.weak_text_color(),
        width,
    );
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
    let stroke = Stroke::new(2_f32, visuals.weak_text_color());
    let frame = Rect::from_center_size(icon, vec2(44., 34.));
    painter.rect_stroke(frame, 4., stroke, egui::StrokeKind::Inside);
    painter.circle_filled(icon + vec2(-10., -7.), 3., stroke.color);
    let line = |a, b| painter.line_segment([icon + a, icon + b], stroke);
    line(vec2(-21., 10.), vec2(-10., 0.));
    line(vec2(-10., 0.), vec2(-3., 7.));
    line(vec2(1., 4.), vec2(10., -6.));
    line(vec2(10., -6.), vec2(21., 6.));
    let slash = [icon + vec2(-13., 20.), icon + vec2(13., -20.)];
    let outline = Stroke::new(7_f32, visuals.panel_fill);
    painter.line_segment(slash, outline);
    painter.line_segment(slash, Stroke::new(2.5_f32, visuals.error_fg_color));
    let mut y = top + header;
    let error_top = (slash[1].y - outline.width / 2.).min(y);
    for text in [reason, name] {
        let pos = egui::pos2(center.x - text.size().x / 2., y);
        y += text.size().y + gap;
        painter.galley(pos, text, visuals.strong_text_color());
    }
    error_top
}

pub fn progress_due(ctx: &egui::Context, started: std::time::Instant) -> bool {
    let delay = std::time::Duration::from_millis(150).saturating_sub(started.elapsed());
    if !delay.is_zero() {
        ctx.request_repaint_after(delay);
        return false;
    }
    true
}

pub fn sorting_label(
    ctx: &egui::Context,
    started: std::time::Instant,
    sort: pureviewer::discovery::Sort,
) -> Option<&'static str> {
    progress_due(ctx, started).then(|| sort_cue(sort))
}

pub fn sort_cue(sort: pureviewer::discovery::Sort) -> &'static str {
    if sort == pureviewer::discovery::Sort::Shuffle {
        "Shuffling…"
    } else {
        "Sorting…"
    }
}

pub fn status(ctx: &egui::Context, label: &str) {
    paint_status(ctx, label, ctx.content_rect().with_max_y(f32::INFINITY));
}

fn status_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, egui::Id::unique("folder status"))
}

#[cfg(any(target_os = "linux", test))]
pub fn picker_hint(ctx: &egui::Context, label: &str, bounds: Rect) {
    // Preference, tab and playback notices take priority.
    if ctx.graphics(|g| g.get(status_layer()).is_none_or(|list| list.is_empty())) {
        paint_status(ctx, label, bounds);
    }
}

fn paint_status(ctx: &egui::Context, label: &str, bounds: Rect) {
    let visuals = &ctx.global_style().visuals;
    let painter = ctx.layer_painter(status_layer());
    let position = bounds.right_top() + vec2(-10., 10.);
    let galley = painter.layout(
        label.to_owned(),
        FontId::proportional(14.),
        visuals.strong_text_color(),
        (bounds.width() - 20.).max(1.),
    );
    let rect = egui::Align2::RIGHT_TOP.anchor_size(position, galley.size());
    if rect.bottom() + 5. > bounds.bottom() {
        return;
    }
    painter.rect_filled(
        rect.expand(5.),
        4.,
        crate::appearance::overlay(visuals).fill,
    );
    painter.galley(rect.min, galley, visuals.strong_text_color());
}

pub fn image_wait(ctx: &egui::Context, tiled: bool, elapsed: std::time::Duration) {
    if reduced_motion(ctx) {
        return loading(ctx, tiled);
    }
    drag_window(ctx, tiled);
    wave(
        &ctx.layer_painter(egui::LayerId::background()),
        ctx.content_rect().center(),
        elapsed.as_secs_f32(),
        9.,
        10.,
        ctx.global_style().visuals.text_color(),
    );
}

fn wave(
    painter: &egui::Painter,
    center: egui::Pos2,
    elapsed: f32,
    diameter: f32,
    lift: f32,
    color: Color32,
) {
    const PERIOD: f32 = 0.9;
    const STAGGER: f32 = 0.11;
    const RISE: f32 = PERIOD * 0.28;
    const LAST_LANDING: f32 = 2. * STAGGER + 2. * RISE;
    for i in 0..3 {
        let age = elapsed - i as f32 * STAGGER;
        let progress = if (0. ..2. * PERIOD).contains(&age) {
            let time = (age % PERIOD).min(2. * RISE);
            (1. - (std::f32::consts::PI * time / RISE).cos()) / 2.
        } else {
            0.
        };
        let offset = vec2((i as f32 - 1.) * 2. * diameter, -lift * progress);
        painter.circle_filled(
            center + offset,
            diameter / 2.,
            color.gamma_multiply(0.72 + 0.28 * progress),
        );
    }
    // Sleep through the gap between waves and stop after the final landing.
    if (LAST_LANDING..PERIOD).contains(&elapsed) {
        painter
            .ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(PERIOD - elapsed));
    } else if elapsed < PERIOD + LAST_LANDING {
        painter.ctx().request_repaint();
    }
}

pub fn thumbnail_wait(painter: &egui::Painter, rect: Rect, started: f64, settle: f64) {
    if reduced_motion(painter.ctx()) {
        return;
    }
    let now = painter.ctx().input(|i| i.time);
    let due = started + 0.35;
    if now < due.max(settle) {
        painter
            .ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(due.max(settle) - now));
        return;
    }
    wave(
        &painter.with_clip_rect(rect),
        rect.center(),
        (now - due) as f32,
        6.,
        6.,
        painter.ctx().global_style().visuals.text_color(),
    );
}

pub fn reduced_motion(ctx: &egui::Context) -> bool {
    let reduce = ctx.global_style().animation_time <= 0.;
    #[cfg(target_os = "macos")]
    let reduce = reduce || crate::macos::reduce_motion();
    reduce
}
