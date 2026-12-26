use super::*;
use egui::{PointerButton, Pos2};

struct Drag {
    from: usize,
    origin: Pos2,
    offset: f32,
    pointer: Pos2,
    lifted: bool,
    displaced: bool,
    edge: Option<(isize, f64)>,
    target: Option<usize>,
}

#[derive(Default)]
pub(super) struct Reorder {
    drag: Option<Drag>,
    slides: Vec<Slide>,
    front: Option<usize>,
    lift: Slide,
}

#[derive(Default)]
struct Slide {
    start: f64,
    offset: f32,
    target: f32,
}

impl Slide {
    fn at(position: f32) -> Self {
        Self {
            offset: position,
            target: position,
            start: 0.,
        }
    }

    fn moving(&self, now: f64) -> bool {
        self.offset != self.target && now - self.start < 0.26
    }

    // Ease out with a small overshoot. Restart at the current position if
    // the pointer reverses direction before a neighboring row settles.
    fn position(&self, now: f64) -> f32 {
        let t = ((now - self.start) / 0.26).clamp(0., 1.) as f32 - 1.;
        self.target + (self.target - self.offset) * t * t * (2.2 * t + 1.2)
    }

    fn aim(&mut self, now: f64, target: f32) {
        if self.target != target {
            self.offset = self.position(now);
            self.target = target;
            self.start = now;
        }
    }
}

impl Reorder {
    pub(super) fn held(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.lifted)
    }

    pub(super) fn animating(&self) -> bool {
        self.front.is_some()
    }

    // Capture only presses in the pick portion of a visible tab. Leave small
    // movements, secondary clicks, the edit button and New tab to egui.
    fn input(
        &mut self,
        ctx: &Context,
        layout: &Layout,
        first: usize,
        previous: Option<Rect>,
        single_dot: Option<(usize, Rect)>,
    ) -> bool {
        let mut released = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                if released {
                    return true;
                }
                match *event {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } => {
                        *self = Self::default();
                        let fallback = single_dot.filter(|(_, strip)| strip.contains(pos));
                        if (layout.count > 1 || fallback.is_some())
                            && previous.is_some_and(|b| b.contains(pos))
                            && let Some((from, center)) = fallback
                                .map(|(index, strip)| (index, strip.center().y))
                                .or_else(|| {
                                    (0..layout.rows)
                                        .find(|&slot| {
                                            pick_rect(layout.row(slot), true).contains(pos)
                                        })
                                        .map(|slot| (first + slot, layout.marker(slot).y))
                                })
                        {
                            self.drag = Some(Drag {
                                from,
                                origin: pos,
                                offset: pos.y - center,
                                pointer: pos,
                                lifted: false,
                                displaced: fallback.is_some(),
                                edge: None,
                                target: None,
                            });
                        }
                    }
                    Event::PointerMoved(pos)
                    | Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    } if let Some(drag) = &mut self.drag => {
                        drag.pointer = pos;
                        drag.lifted |= layout.count > 1 && pos.distance(drag.origin) >= 5.;
                        if matches!(event, Event::PointerButton { .. }) {
                            released = true;
                            return !drag.lifted;
                        }
                    }
                    Event::PointerGone | Event::WindowFocused(false) => *self = Self::default(),
                    Event::PointerButton { pressed: true, .. } | Event::MouseWheel { .. }
                        if !self.held() =>
                    {
                        *self = Self::default()
                    }
                    _ => {}
                }
                true
            });
            if !released && self.held() && !input.pointer.primary_down() {
                *self = Self::default();
            }
        });
        released
    }

    pub(super) fn update(
        &mut self,
        ctx: &Context,
        layout: &Layout,
        first: &mut usize,
        previous: Option<Rect>,
        single_dot: Option<(usize, Rect)>,
        visible: Rect,
    ) -> bool {
        let released = self.input(ctx, layout, *first, previous, single_dot);
        let Some(drag) = self.drag.as_mut() else {
            return false;
        };
        if !drag.lifted {
            // A displaced dot always represents the active tab. Its click is
            // a no-op even if New tab has expanded under the pointer.
            let consume = released && drag.displaced;
            if released {
                self.drag = None;
            }
            return consume;
        }
        let now = ctx.input(|i| i.time);
        let from = drag.from;
        let top = layout.marker(0).y;
        let bottom = layout.marker(layout.rows - 1).y;
        let inside = visible
            .with_max_y(bottom + layout.pitch / 2.)
            .contains(drag.pointer);
        // The compact strip can displace the active dot below the list.
        // Clamp the destination only, so the lifted row keeps its grab point.
        let y = drag.pointer.y - drag.offset;
        let reduced = crate::placeholder::reduced_motion(ctx);
        if self.front.is_none() {
            self.slides = (0..layout.count)
                .map(|i| Slide::at(i as f32 - *first as f32))
                .collect();
            self.front = Some(from);
            if !reduced {
                self.lift.aim(now, 1.);
            }
        }
        drag.scroll(ctx, layout, first, inside && !released, now);
        let first = *first;
        let to = if inside {
            first + ((y.clamp(top, bottom) - top) / layout.pitch).round() as usize
        } else {
            from
        };
        drag.target = inside.then_some(to);
        // Positions are in visible row units. Scrolling and opening a gap
        // therefore use the same motion, even while the list is moving.
        for (index, slide) in self.slides.iter_mut().enumerate() {
            if index == from {
                *slide = Slide::at((y - top) / layout.pitch);
                continue;
            }
            let slot = index as f32 - first as f32;
            let target = if (from..=to).contains(&index) {
                slot - 1.
            } else if (to..=from).contains(&index) {
                slot + 1.
            } else {
                slot
            };
            if reduced {
                *slide = Slide::at(target);
            } else {
                slide.aim(now, target);
            }
        }
        released
    }

    pub(super) fn cancel(&mut self, ctx: &Context, first: usize) {
        let now = ctx.input(|i| i.time);
        if crate::placeholder::reduced_motion(ctx)
            || self
                .drag
                .as_ref()
                .is_some_and(|d| d.edge.is_some() || d.from < first)
        {
            *self = Self::default();
            return;
        }
        self.drag = None;
        self.lift.aim(now, 0.);
        for (index, slide) in self.slides.iter_mut().enumerate() {
            slide.aim(now, index as f32 - first as f32);
        }
    }

    // Commit only after painting the release frame in its original order.
    pub(super) fn finish(&mut self, ctx: &Context, first: usize) -> Option<Command> {
        if self.drag.as_ref()?.target.is_none() {
            self.cancel(ctx, first);
            ctx.request_repaint();
            return None;
        }
        let drag = self.drag.take()?;
        let from = drag.from;
        let to = drag.target?;
        let now = ctx.input(|i| i.time);
        if crate::placeholder::reduced_motion(ctx) {
            *self = Self::default();
        } else {
            let mut source = self.slides.remove(from);
            source.aim(now, to as f32 - first as f32);
            self.slides.insert(to, source);
            self.front = Some(to);
            self.lift.aim(now, 0.);
        }
        ctx.request_repaint();
        (from != to).then_some(Command::Move(from, to))
    }

    pub(super) fn paint(
        &mut self,
        ui: &mut egui::Ui,
        layout: &Layout,
        first: usize,
        viewer: &Viewer,
        pinned: bool,
    ) {
        let now = ui.ctx().input(|i| i.time);
        let Some(front) = self.front else {
            return;
        };
        let clip = ui.clip_rect();
        let list = layout.row(0).union(layout.row(layout.rows - 1));
        ui.set_clip_rect(clip.intersect(list));
        if let Some(target) = self.drag.as_ref().and_then(|d| d.target) {
            ui.painter().rect(
                layout.row(target - first),
                10.,
                Color32::from_black_alpha(65),
                (1., ui.visuals().hyperlink_color),
                egui::StrokeKind::Inside,
            );
        }
        let row_at = |slide: &Slide| {
            layout
                .row(0)
                .translate(vec2(0., slide.position(now) * layout.pitch))
        };
        for (index, slide) in self
            .slides
            .iter()
            .enumerate()
            .take(first + layout.rows + 2)
            .skip(first.saturating_sub(2))
        {
            let row = row_at(slide);
            if index != front && row.intersects(list) {
                row_button(ui, row, index, Some(&viewer.tab_row(index)), false, pinned);
            }
        }
        let row = row_at(&self.slides[front]);
        if self.dragging() || list.contains(row.center()) {
            ui.set_clip_rect(clip);
        }
        let lift = self.lift.position(now);
        // Lift the backing without moving the dot away from the grab point.
        let card = row.expand2(vec2(3., 1.5) * lift);
        let visuals = ui.visuals();
        if self.dragging() || lift > 0. {
            ui.painter().add(visuals.window_shadow.as_shape(card, 10.));
            ui.painter().rect(
                card,
                10.,
                visuals.window_fill,
                visuals.window_stroke,
                egui::StrokeKind::Inside,
            );
        }
        row_button(ui, row, front, Some(&viewer.tab_row(front)), false, pinned);
        ui.set_clip_rect(clip);
        if self.dragging() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if self.lift.moving(now) || self.slides.iter().any(|slide| slide.moving(now)) {
            ui.ctx().request_repaint();
        } else if !self.dragging() {
            *self = Self::default();
        }
    }
}

impl Drag {
    fn scroll(
        &mut self,
        ctx: &Context,
        layout: &Layout,
        first: &mut usize,
        inside: bool,
        now: f64,
    ) {
        let top = layout.marker(0).y;
        let bottom = layout.marker(layout.rows - 1).y;
        let edge = layout.pitch * 0.32;
        let direction = if !inside {
            0
        } else if self.pointer.y < top - layout.pitch / 2. + edge && *first > 0 {
            -1
        } else if self.pointer.y > bottom + layout.pitch / 2. - edge
            && *first + layout.rows < layout.count
        {
            1
        } else {
            0
        };
        if direction == 0 {
            self.edge = None;
        } else {
            let at = match self.edge {
                Some((dir, at)) if dir == direction => at,
                _ => now + 0.22,
            };
            let next = if now >= at {
                *first = first.saturating_add_signed(direction);
                now + 0.13
            } else {
                at
            };
            self.edge = Some((direction, next));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(next - now));
        }
    }
}
