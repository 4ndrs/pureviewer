use eframe::egui::{self, Context, Pos2, Rect};

const RADIUS: u8 = 14;

pub fn contains(window: Rect, pos: Pos2) -> bool {
    let radius = f32::from(RADIUS).min(window.size().min_elem() * 0.5);
    window.shrink(radius).distance_to_pos(pos) <= radius
}

/// Finish the window after its contents, including edge-to-edge tiles or sidebars.
pub fn paint(ctx: &Context, framed: bool) {
    if !framed && !cfg!(target_os = "macos") {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::background());
    let finish = eframe::egui_glow::CallbackFn::new(move |info, painter| {
        #[cfg(target_os = "macos")]
        crate::macos::gallery_shadow(framed);
        if framed {
            clip_corners(info, painter);
        }
    });
    painter.add(egui::PaintCallback {
        rect: ctx.viewport_rect(),
        callback: std::sync::Arc::new(finish),
    });
    if framed {
        painter.rect_stroke(
            ctx.content_rect(),
            RADIUS,
            (1., egui::Color32::from_white_alpha(107)),
            egui::StrokeKind::Inside,
        );
    }
}

// Egui clips to rectangles. Clear the pixels outside each arc in the current viewport.
fn clip_corners(info: egui::PaintCallbackInfo, painter: &eframe::egui_glow::Painter) {
    use eframe::glow::{self, HasContext};
    let [width, height] = info.screen_size_px.map(|v| v as i32);
    let radius = (f32::from(RADIUS) * info.pixels_per_point).min(width.min(height) as f32 * 0.5);
    let gl = painter.gl();
    // SAFETY: egui_glow makes this viewport current with scissoring enabled
    // and resets the scissor for each subsequent draw. Our clear is transparent.
    unsafe {
        gl.clear_color(0., 0., 0., 0.);
        for row in 0..radius.ceil() as i32 {
            let dy = radius - (row as f32 + 0.5);
            let cut = (radius - (radius * radius - dy * dy).sqrt()).round() as i32;
            if cut <= 0 {
                break;
            }
            for x in [0, width - cut] {
                for y in [row, height - 1 - row] {
                    gl.scissor(x, y, cut, 1);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
            }
        }
    }
}
