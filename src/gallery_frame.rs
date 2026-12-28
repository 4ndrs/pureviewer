use crate::gallery::Gallery;
use eframe::egui::{self, Context, Event, PointerButton, Rect, vec2};

#[derive(Default)]
pub struct FrameInput {
    pub close: bool,
    pub consumed_press: bool,
}

pub struct Frame {
    close: Rect,
    grip: Rect,
    compact: bool,
}

impl Gallery {
    pub fn frame(&self, ctx: &Context) -> Option<Frame> {
        self.window_frame(ctx, false)
    }

    pub fn window_frame(&self, ctx: &Context, empty: bool) -> Option<Frame> {
        ((self.visible || empty)
            && self.frame_enabled
            && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)))
        .then(|| {
            let window = ctx.content_rect();
            let close =
                Rect::from_center_size(window.right_top() + vec2(-25., 25.), vec2(30., 30.));
            // Keep the grip centered until it must move to leave a usable target.
            let compact =
                window.height() < 146. && window.width() >= 160. && !empty && self.search_visible();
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
            Frame {
                grip,
                close,
                compact,
            }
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

    pub fn input(
        &self,
        ctx: &Context,
        managed: bool,
        blocked: bool,
        close_pressed: &mut bool,
    ) -> FrameInput {
        let window = ctx.content_rect();
        let mut result = FrameInput::default();
        let mut drag = false;
        ctx.input_mut(|input| {
            let active = !blocked
                && input.focused
                && input.viewport().focused != Some(false)
                && !input
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::WindowFocused(_)));
            *close_pressed &= active;
            input.events.retain(|event| {
                if matches!(event, Event::PointerGone) {
                    *close_pressed = false;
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
                    if primary && std::mem::take(close_pressed) {
                        result.close |= self.close.contains(pos);
                        return false;
                    }
                    return true;
                }
                let on_close = self.close.contains(pos);
                if primary {
                    *close_pressed = active && on_close;
                    drag = active && self.grip.contains(pos);
                }
                let consumed = on_close
                    || self.grip.contains(pos)
                    || !crate::window::border::contains(window, pos);
                result.consumed_press |= primary && consumed;
                !consumed
            });
            drag &= input.pointer.primary_down();
        });
        if drag && !managed && !result.close {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        result
    }

    fn paint_controls(&self, ctx: &Context) {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let visuals = &ctx.global_style().visuals;
        let overlay = crate::appearance::overlay(visuals);
        let ink = visuals.strong_text_color();
        if self.grip.is_positive() {
            painter.rect(
                self.grip,
                13,
                overlay.fill,
                overlay.stroke,
                egui::StrokeKind::Inside,
            );
            let line = vec2(self.grip.width() * 62. / 112., 4.);
            painter.rect_filled(Rect::from_center_size(self.grip.center(), line), 2, ink);
        }
        let center = self.close.center();
        // egui adds the circle stroke outside the fill radius.
        let radius = self.close.width() * 0.5 - overlay.stroke.width;
        painter.circle(center, radius, overlay.fill, overlay.stroke);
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
