use crate::{Background, Viewer, gallery::Gallery};
use eframe::egui::{self, Context, Event, PointerButton, Rect, vec2};

#[derive(Default)]
pub struct FrameInput {
    pub close: bool,
    pub close_pressed: bool,
    pub consumed_press: bool,
    pub drag: bool,
}

pub struct Frame {
    close: Rect,
    grip: Rect,
    compact: bool,
    alpha: f32,
}

impl Viewer {
    pub(super) fn in_image_view(&self) -> bool {
        !self.gallery.visible && !self.empty_prompt()
    }

    pub(super) fn window_frame(&self, ctx: &Context) -> Option<Frame> {
        let mut frame = self.gallery.frame_layout(ctx)?;
        if self.in_image_view() {
            if self.background.settings().current == Background::Transparent {
                return None;
            }
            // A click that wakes the pointer must not activate a hidden close button.
            if self.idle_pointer.is_idle(ctx) {
                frame.alpha = 0.;
            }
        }
        Some(frame)
    }

    pub(super) fn paint_window_frame(&mut self, ctx: &Context) {
        let mut frame = self.window_frame(ctx);
        self.close_pressed &= frame.is_some();
        #[cfg(target_os = "macos")]
        crate::macos::paint_shadow(ctx, self.window_shadow(ctx, frame.is_some()));
        if let Some(frame) = &mut frame
            && self.in_image_view()
        {
            if ctx.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|pos| frame.close.contains(pos) || frame.grip.contains(pos))
            }) {
                self.idle_pointer.on_canvas = false;
                frame.alpha = 1.;
            } else {
                frame.alpha = self.idle_pointer.controls_alpha(ctx);
            }
        }
        paint(ctx, frame);
    }
}

impl Gallery {
    pub fn frame(&self, ctx: &Context) -> Option<Frame> {
        if !self.visible {
            return None;
        }
        self.frame_layout(ctx)
    }

    pub fn frame_layout(&self, ctx: &Context) -> Option<Frame> {
        if !self.frame_enabled || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            return None;
        }
        let window = ctx.content_rect();
        let close = Rect::from_center_size(window.right_top() + vec2(-25., 25.), vec2(30., 30.));
        // Keep the grip centered until it must move to leave a usable target.
        let compact = window.height() < 146.
            && window.width() >= 160.
            && self.visible
            && self.search_visible();
        let width = if compact {
            28.
        } else {
            (window.width() - 88.).clamp(28., 112.)
        };
        let right = if compact {
            close.left() - 4.
        } else {
            (window.center().x + width * 0.5).min(close.left() - 4.)
        };
        let grip = Rect::from_min_size(
            egui::pos2((right - width).max(window.left() + 8.), window.top() + 8.),
            vec2(width, 26.),
        )
        .with_max_x(right);
        Some(Frame {
            grip,
            close,
            compact,
            alpha: 1.,
        })
    }
}

impl Frame {
    pub fn content_area(&self, window: Rect) -> Rect {
        if self.compact {
            window.with_max_x(self.grip.left())
        } else {
            window.with_min_y(self.close.bottom())
        }
    }

    pub fn overlaps_grip(&self, bounds: Rect) -> bool {
        self.grip.intersects(bounds)
    }

    pub fn overlapping_controls(&self, bounds: Rect) -> Option<f32> {
        (self.grip.expand(8.).intersects(bounds) || self.close.expand(8.).intersects(bounds))
            .then_some(self.close.bottom())
    }

    pub fn input(&self, ctx: &Context, blocked: bool, mut close_pressed: bool) -> FrameInput {
        let window = ctx.content_rect();
        let mut result = FrameInput::default();
        // File Info can cover either control in a short window. Let the
        // overlay handle its own press instead of starting a window action.
        let covered = ctx
            .input(|i| i.pointer.interact_pos())
            .and_then(|pos| ctx.layer_id_at(pos))
            .is_some_and(|id| id.order > egui::Order::Background);
        let mut drag = false;
        ctx.input_mut(|input| {
            let active = !blocked
                && !covered
                && input.focused
                && input.viewport().focused != Some(false)
                && !input
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(_)));
            close_pressed &= active;
            input.events.retain(|event| {
                if matches!(event, Event::PointerGone) {
                    close_pressed = false;
                    drag = false;
                }
                let Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } = *event
                else {
                    return true;
                };
                let primary = button == PointerButton::Primary;
                if !pressed {
                    if primary && std::mem::take(&mut close_pressed) {
                        result.close |= self.close.contains(pos);
                        return false;
                    }
                    // A completed grip click in this batch owns its release.
                    // A held press still starts a window drag below.
                    return !(primary && std::mem::take(&mut drag));
                }
                let on_close = !covered && self.alpha > 0. && self.close.contains(pos);
                let on_grip = !covered && self.alpha > 0. && self.grip.contains(pos);
                if primary {
                    close_pressed = active && on_close;
                    drag = active && on_grip;
                }
                let consumed = on_close || on_grip || !crate::window::border::contains(window, pos);
                result.consumed_press |= primary && consumed;
                !consumed
            });
            drag &= input.pointer.primary_down();
        });
        result.close_pressed = close_pressed;
        result.drag = drag && !result.close;
        result
    }

    fn paint_controls(&self, ctx: &Context) {
        if self.alpha <= 0. {
            return;
        }
        let mut painter = ctx.layer_painter(egui::LayerId::background());
        painter.set_opacity(self.alpha);
        let visuals = &ctx.global_style().visuals;
        let fill = crate::appearance::floating_control_fill(visuals);
        let stroke = visuals.window_stroke;
        let ink = visuals.strong_text_color();
        if self.grip.is_positive() {
            painter.rect(self.grip, 13, fill, stroke, egui::StrokeKind::Inside);
            let line = vec2(self.grip.width() * 62. / 112., 4.);
            painter.rect_filled(Rect::from_center_size(self.grip.center(), line), 2, ink);
        }
        let center = self.close.center();
        // egui adds the circle stroke outside the fill radius.
        let radius = self.close.width() * 0.5 - stroke.width;
        painter.circle(center, radius, fill, stroke);
        for y in [-5., 5.] {
            let offset = vec2(5., y);
            painter.line_segment([center - offset, center + offset], (1.8, ink));
        }
    }
}

pub fn paint(ctx: &Context, frame: Option<Frame>) {
    if let Some(frame) = &frame {
        frame.paint_controls(ctx);
    }
    crate::window::border::paint(ctx, frame.is_some());
}
