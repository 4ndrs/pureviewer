//! The editor and the pill share one filter and slide clock.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Edit,
    Clear,
}

#[derive(Clone, Copy, PartialEq)]
enum Presentation {
    Editor,
    Folded,
    Reopening,
}

pub(in crate::gallery) struct Pill {
    presentation: Presentation,
    pub hide_requested: bool,
    pub rect: Rect,
    pressed: Option<Hit>,
}

impl Default for Pill {
    fn default() -> Self {
        Self {
            presentation: Presentation::Editor,
            hide_requested: false,
            rect: Rect::NOTHING,
            pressed: None,
        }
    }
}

impl Pill {
    pub(super) fn folded(&self) -> bool {
        self.presentation == Presentation::Folded
    }

    fn hit(&self, pos: egui::Pos2) -> Option<Hit> {
        self.rect.contains(pos).then(|| {
            if pos.x >= self.rect.right() - 29. {
                Hit::Clear
            } else {
                Hit::Edit
            }
        })
    }

    pub(super) fn input(&mut self, ctx: &egui::Context) -> Option<Hit> {
        if !self.folded() {
            return None;
        }
        let mut clicked = None;
        ctx.input_mut(|input| {
            input.events.retain(|e| {
                match e {
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        ..
                    } => {
                        let hit = self.hit(*pos);
                        if *pressed {
                            self.pressed = hit;
                            return hit.is_none();
                        }
                        if let Some(press) = self.pressed.take() {
                            if Some(press) == hit {
                                clicked = hit;
                            }
                            return false;
                        }
                    }
                    Event::WindowFocused(false) | Event::PointerGone => self.pressed = None,
                    _ => {}
                }
                true
            })
        });
        clicked
    }
}

impl Bar {
    // Let the editor start moving before the pill appears. Drive both
    // directions from the same clock, including reversals during a slide.
    pub(super) fn pill_progress(&self, now: f64) -> f64 {
        const DELAY: f64 = 0.23;
        ((1. - self.progress(now, self.pill.folded()) - DELAY) / (1. - DELAY)).clamp(0., 1.)
    }

    pub(super) fn restore_presentation(&mut self, now: f64, folded: bool) {
        self.pill = Pill::default();
        self.started_at = now - OPEN_TIME.max(CLOSE_TIME);
        if folded {
            self.pill.presentation = Presentation::Folded;
            self.bounds = Rect::NOTHING;
            self.filter_bounds = Rect::NOTHING;
        }
    }

    pub(super) fn can_fold(&self) -> bool {
        !self.filter.text.is_empty() || self.filter.types.iter().any(|kind| kind.available())
    }

    pub(super) fn fold(&mut self, ctx: &egui::Context, now: f64) {
        self.started_at = now - CLOSE_TIME * (1. - self.progress(now, false));
        self.pill.presentation = Presentation::Folded;
        self.focused = false;
        self.editing_at_press = false;
        self.after_click.clear();
        self.opening_press = false;
        self.activate = None;
        self.pending_move = None;
        let field = field_id(ctx);
        ctx.memory_mut(|m| m.surrender_focus(field));
        ctx.request_repaint();
    }

    pub(super) fn unfold(&mut self, now: f64) {
        if self.pill.folded() {
            self.started_at = now - OPEN_TIME * self.progress(now, true);
            self.pill.presentation = Presentation::Reopening;
            self.pill.pressed = None;
        }
    }

    pub(super) fn fold_control(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let button = control(ui, rect, "Collapse search", None);
        ui.painter().rect_filled(
            rect,
            9.,
            ui.visuals()
                .text_color()
                .gamma_multiply(if button.hovered() { 0.17 } else { 0.08 }),
        );
        let center = rect.center();
        ui.painter().add(egui::Shape::line(
            vec![
                center + vec2(-5., 2.),
                center - vec2(0., 3.),
                center + vec2(5., 2.),
            ],
            (1.6, ui.visuals().strong_text_color()),
        ));
        self.pill.hide_requested = button.clicked();
        button.on_hover_text("Collapse search (Esc)");
    }
}

// Keep a gap beside the center grip. Stack beneath the status if the
// remaining space would hide the query or the clear target.
fn beside_status(window: Rect, left: f32) -> f32 {
    window.center().x - 64. - left
}

impl Gallery {
    pub(in crate::gallery) fn pill_reserve(&self, window: Rect, status: Rect) -> f32 {
        if self.visible
            && self.search.as_ref().is_some_and(|b| b.pill.folded())
            && beside_status(window, status.right() + 6.) < 125.
        {
            36. // 30 points plus the gap below the status
        } else {
            0.
        }
    }

    pub fn paint_search_pill(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        let closing = self.search.is_none();
        let Some(bar) = self.search.as_mut().or(self.closing_search.as_deref_mut()) else {
            return;
        };
        let now = ctx.input(|i| i.time);
        bar.pill.rect = Rect::NOTHING;
        if bar.pill.presentation == Presentation::Editor {
            return;
        }
        let reduced = crate::placeholder::reduced_motion(ctx);
        let fraction = if reduced {
            if bar.pill.folded() && !closing {
                1.
            } else {
                0.
            }
        } else if closing {
            bar.progress(now, true)
        } else {
            bar.pill_progress(now)
        } as f32;
        if fraction <= 0. {
            if !bar.pill.folded() {
                bar.pill.presentation = Presentation::Editor;
            }
            return;
        }
        let alpha = fraction * fraction * (3. - 2. * fraction);
        let win = ctx.content_rect().shrink(8.);
        let counter = self.overlay_bounds.union(self.panel_bounds);
        let mut origin = win.min;
        if counter.is_positive() {
            origin.x = counter.right() + 6.;
        }
        let mut space = beside_status(win, origin.x);
        if space < 125. {
            origin = egui::pos2(win.left(), (win.top() + 38.).max(counter.bottom() + 6.));
            space = win.width();
            // The folder toggle occupies the lower right of very short windows.
            if origin.y + 30. > folders::button(ctx.content_rect()).top() {
                space = (folders::button(ctx.content_rect()).left() - origin.x - 6.).max(1.);
            }
        }
        let v = &ctx.global_style().visuals;
        let ink = v.strong_text_color();
        let accent = v.hyperlink_color;
        let mut painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(win);
        painter.set_opacity(alpha);
        let f = &bar.filter;
        let mut labels = TYPES
            .iter()
            .filter(|(kind, _)| kind.available() && f.types.contains(kind))
            .map(|(_, label)| *label);
        let label = if f.text.is_empty() {
            labels.next().unwrap_or("Filter")
        } else {
            f.text.as_str()
        };
        let extra = labels.count() + usize::from(f.path) + usize::from(f.case);
        let badge = if extra == 0 { 0. } else { 23. };
        let mut job = egui::text::LayoutJob::simple_singleline(
            label.to_owned(),
            FontId::proportional(13.),
            ink,
        );
        job.wrap =
            egui::text::TextWrapping::truncate_at_width((space - 60. - badge).clamp(1., 220.));
        let text = painter.layout_job(job);
        let rect = Rect::from_min_size(
            origin - vec2(0., (1. - alpha) * 3.),
            vec2(text.size().x + 60. + badge, 30.),
        );
        bar.pill.rect = rect;
        let hover = ctx.pointer_hover_pos().and_then(|pos| bar.pill.hit(pos));
        let surface = crate::appearance::overlay(v);
        painter.rect(
            rect,
            9.,
            surface.fill,
            surface.stroke,
            egui::StrokeKind::Inside,
        );
        if hover.is_some() && !closing && bar.pill.folded() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            let area = if hover == Some(Hit::Clear) {
                rect.with_min_x(rect.right() - 29.)
            } else {
                rect.with_max_x(rect.right() - 29.)
            };
            painter.rect_filled(area.shrink(2.), 7., ink.gamma_multiply(0.10));
        }
        let glass = rect.left_center() + vec2(14., -1.);
        painter.circle_stroke(glass, 5., (1.5, accent));
        painter.line_segment(
            [glass + vec2(3.5, 3.5), glass + vec2(7., 7.)],
            (1.5, accent),
        );
        painter.galley(
            rect.left_center() + vec2(29., -text.size().y / 2.),
            text,
            ink,
        );
        if extra > 0 {
            let at = rect.right_center() - vec2(39., 0.);
            painter.circle_filled(at, 9., accent);
            painter.text(
                at,
                Align2::CENTER_CENTER,
                extra.to_string(),
                FontId::proportional(11.),
                v.window_fill,
            );
        }
        let close = rect.right_center() - vec2(14., 0.);
        for x in [-4., 4.] {
            let d = vec2(x, 4.);
            painter.line_segment([close - d, close + d], (1.5, ink));
        }
    }
}
