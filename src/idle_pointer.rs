use egui::{Context, CursorIcon, Event};
use std::time::Duration;

#[derive(Default)]
pub struct IdlePointer {
    pub on_canvas: bool,
    deadline: Option<f64>,
}

impl IdlePointer {
    pub fn controls_alpha(&self, ctx: &Context) -> f32 {
        if ctx.input(|i| {
            i.pointer.any_down()
                || i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::PointerMoved(_)
                            | Event::PointerButton { .. }
                            | Event::MouseWheel { .. }
                            | Event::Zoom(_)
                    )
                })
        }) {
            return 1.;
        }
        let Some(deadline) = self.deadline else {
            return 1.;
        };
        let until = deadline - ctx.input(|i| i.time);
        if until > 0.18 {
            ctx.request_repaint_after(Duration::from_secs_f64(until - 0.18));
        } else if until > 0. {
            ctx.request_repaint();
        }
        (until / 0.18).clamp(0., 1.) as f32
    }
    pub fn update(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.on_canvas)
            || ctx.is_pointer_over_egui()
            || ctx.output(|o| o.cursor_icon != CursorIcon::Default)
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || ctx.input(|i| {
                !i.focused
                    || i.viewport().focused == Some(false)
                    || i.raw.events.contains(&Event::WindowFocused(false))
                    || !i.raw.hovered_files.is_empty()
                    || i.pointer
                        .hover_pos()
                        .is_none_or(|pos| !i.content_rect().contains(pos))
                    || i.pointer.any_down()
            })
        {
            self.deadline = None;
            return;
        }
        let (now, active) = ctx.input(|i| {
            (
                i.time,
                i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::PointerMoved(_)
                            | Event::PointerButton { .. }
                            | Event::MouseWheel { .. }
                            | Event::Zoom(_)
                    )
                }),
            )
        });
        if active {
            self.deadline = None;
        }
        let remaining = *self.deadline.get_or_insert(now + 2.) - now;
        if remaining > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
        } else {
            ctx.set_cursor_icon(CursorIcon::None);
        }
    }
}
