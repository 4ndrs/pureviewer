mod reorder;
use super::*;
use egui::{Color32, Context, Rect, vec2};

#[derive(Default)]
pub(super) struct Panel {
    editor: Option<editor::Editor>,
    reorder: reorder::Reorder,
    focus: Option<usize>,
    first: usize,
    wheel: f32,
    reveal: bool,
    previous_bounds: Option<Rect>,
    resting: Option<Rect>,
    single_dot: Option<(usize, Rect)>,
    entered: Option<f64>,
    leave_at: Option<f64>,
    dismissed: bool,
}

enum Action {
    Activate(usize),
    Edit(usize),
}

struct Layout {
    bounds: Rect,
    count: usize,
    rows: usize,
    pitch: f32,
}

impl Layout {
    fn new(window: Rect, count: usize) -> Self {
        let usable = (window.height() - 24.).max(2.);
        let previews = window.width() >= 350. && usable >= 120.;
        let pitch = (usable * 0.5).min(if previews { 60. } else { 44. });
        let rows = count.min((usable / pitch) as usize - 1);
        let size = vec2(
            (window.width() - 20.).clamp(1., if previews { 400. } else { 242. }),
            14. + pitch * (rows + 1) as f32,
        );
        let pos = window.left_center() + vec2(10., -size.y * 0.5);
        Self {
            bounds: Rect::from_min_size(pos, size),
            count,
            rows,
            pitch,
        }
    }

    fn pinned(window: Rect, count: usize) -> Self {
        let padding = (window.height() - 36.).clamp(0., 14.);
        // Reserve equal headroom for status and path text, even when hidden.
        // Keep one tab and the add button in shorter windows.
        let usable = (window.height() - padding).max(2.);
        let usable = (usable - 144.).max(usable.min(88.));
        let pitch = (usable * 0.5).min(44.);
        let rows = count.min((usable / pitch) as usize - 1);
        let size = vec2(
            (window.width() - 20.).clamp(1., 334.),
            padding + pitch * (rows + 1) as f32,
        );
        let pos = window.left_center() + vec2(10., -size.y * 0.5);
        Self {
            bounds: Rect::from_min_size(pos, size),
            count,
            rows,
            pitch,
        }
    }

    fn marker(&self, slot: usize) -> egui::Pos2 {
        self.bounds.left_center() + vec2(14., self.pitch * (slot as f32 - self.rows as f32 * 0.5))
    }

    fn row(&self, slot: usize) -> Rect {
        let center = egui::pos2(self.bounds.center().x, self.marker(slot).y);
        Rect::from_center_size(
            center,
            vec2(
                (self.bounds.width() - 10.).max(1.),
                (self.pitch - 3.).max(1.),
            ),
        )
    }
}

#[cfg(target_os = "macos")]
impl Viewer {
    pub(crate) fn show_tabs(&mut self, ctx: &Context) {
        self.tabs.panel.focus_tab(ctx, self.tabs.active);
        ctx.request_repaint();
    }
}

impl Panel {
    fn focus_tab(&mut self, ctx: &Context, active: usize) {
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        self.focus = Some(active);
        self.reveal = true;
        self.entered.get_or_insert(ctx.input(|i| i.time));
    }

    pub(super) fn selected(&mut self, index: usize) {
        self.reorder = Default::default();
        self.single_dot = None;
        self.reveal = true;
        if self.focus.is_some() {
            self.focus = Some(index);
        }
    }

    pub(super) fn show(&mut self, ctx: &Context, viewer: &Viewer) -> Option<Command> {
        let count = viewer.tabs.inactive.len() + 1;
        let pinned = viewer.dots_pinned();
        let window = ctx.content_rect();
        let mut layout = if pinned {
            Layout::pinned(window, count)
        } else {
            Layout::new(window, count)
        };
        let rows = layout.rows;
        let previous = self.previous_bounds.take().or(self.resting);
        let editing = self.editor.is_some();
        let progress = if editing {
            Some(1.)
        } else {
            self.motion(ctx, viewer, layout.bounds, previous)
        };
        let progress = progress?;
        // A hover event can arrive just before a press on a displaced dot.
        // Keep its original hit area until the expansion finishes.
        let single_dot = self.single_dot;
        if progress >= 1. {
            self.single_dot = None;
        }
        let width = layout.bounds.width();
        if pinned {
            layout
                .bounds
                .set_width(egui::lerp(28_f32.min(width)..=width, progress));
        } else {
            layout.bounds = layout.bounds.translate(vec2(-12. * (1. - progress), 0.));
        }
        self.previous_bounds = Some(layout.bounds);
        self.first = self.first.min(count - rows);
        let visible = layout.bounds;
        layout.bounds.set_width(width);
        let released = !editing
            && self
                .reorder
                .update(ctx, &layout, &mut self.first, previous, single_dot, visible);
        layout.bounds = visible;
        if self.reorder.dragging() {
            self.focus = None;
            self.reveal = false;
        }
        let mut action = if editing {
            None
        } else {
            self.input(ctx, &layout, previous)
        };
        if std::mem::take(&mut self.reveal) || self.focus.is_some() {
            let target = self.focus.unwrap_or(viewer.tabs.active);
            if target < count {
                self.first = self.first.clamp((target + 1).saturating_sub(rows), target);
            }
        }
        layout.bounds.set_width(width);
        tab_area()
            .order(egui::Order::Foreground)
            .enabled(!editing)
            .fixed_pos(layout.bounds.min)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure collection tabs");
                }
                ui.set_min_size(visible.size());
                if pinned {
                    ui.set_clip_rect(visible);
                } else {
                    ui.set_opacity(progress);
                }
                backdrop(ui.painter(), visible, pinned);
                if self.reorder.animating() {
                    row_button(ui, layout.row(rows), count, None, false, pinned);
                    self.reorder.paint(ui, &layout, self.first, viewer, pinned);
                    return;
                }
                for (slot, index) in (self.first..self.first + rows).chain([count]).enumerate() {
                    let tab = (index < count).then(|| viewer.tab_row(index));
                    if let Some(clicked) = row_button(
                        ui,
                        layout.row(slot),
                        index,
                        tab.as_ref(),
                        self.focus == Some(index),
                        pinned,
                    ) {
                        self.focus = None;
                        action = Some(clicked);
                    }
                }
            });
        if released {
            return self.reorder.finish(ctx, self.first);
        }
        match action {
            Some(Action::Activate(index)) if index == count => return Some(Command::New),
            Some(Action::Activate(index)) => return Some(Command::Select(index)),
            Some(Action::Edit(index)) => {
                let row = viewer.tab_row(index);
                self.editor = Some(editor::Editor::new(
                    index,
                    row.name,
                    row.color,
                    viewer.describe_tabs().is_some(),
                ));
                ctx.request_repaint();
            }
            None => {}
        }
        if let Some(editor) = &mut self.editor
            && let Some(command) = editor.show(ctx)
        {
            self.editor = None;
            return command;
        }
        None
    }

    fn input(&mut self, ctx: &Context, layout: &Layout, previous: Option<Rect>) -> Option<Action> {
        let Layout {
            bounds: panel,
            count,
            rows,
            pitch,
        } = *layout;
        let mut action = None;
        // The gallery, image and window handle raw events independently of egui.
        ctx.input_mut(|i| {
            let inside = |p| panel.contains(p) || previous.is_some_and(|rect| rect.contains(p));
            let over = i.pointer.hover_pos().is_some_and(inside);
            if over {
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            }
            i.events.retain(|event| match event {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } if self.focus.is_some()
                    && (modifiers.is_none()
                        || (*key == Key::Tab && *modifiers == Modifiers::SHIFT)) =>
                {
                    let index = self.focus.unwrap().min(count);
                    let next = match key {
                        Key::Tab if modifiers.shift => (index + count) % (count + 1),
                        Key::ArrowUp => (index + count) % (count + 1),
                        Key::ArrowDown | Key::Tab => (index + 1) % (count + 1),
                        Key::ArrowLeft | Key::ArrowRight => index,
                        Key::PageDown => (index + rows).min(count),
                        Key::PageUp => index.saturating_sub(rows),
                        Key::F2 if index < count && !repeat => {
                            action = Some(Action::Edit(index));
                            index
                        }
                        Key::Home => 0,
                        Key::End => count,
                        Key::Enter | Key::Space => {
                            if !repeat {
                                action = Some(Action::Activate(index));
                            }
                            index
                        }
                        _ => return true,
                    };
                    self.focus = Some(next);
                    self.reveal = true;
                    false
                }
                Event::MouseWheel { .. } if self.reorder.held() => false,
                Event::MouseWheel { unit, delta, .. } if over => {
                    self.focus = None;
                    self.reveal = false;
                    self.wheel -= delta.y
                        * match unit {
                            egui::MouseWheelUnit::Point => 1.,
                            egui::MouseWheelUnit::Line => pitch,
                            egui::MouseWheelUnit::Page => pitch * rows as f32,
                        };
                    let by = (self.wheel / pitch).trunc();
                    self.wheel -= by * pitch;
                    self.first = self
                        .first
                        .saturating_add_signed(by as isize)
                        .min(count - rows);
                    false
                }
                Event::PointerButton { pos, .. } => !inside(*pos),
                Event::Zoom(_) => !over,
                _ => true,
            });
        });
        if self.focus.is_some() {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        action
    }

    fn motion(
        &mut self,
        ctx: &Context,
        viewer: &Viewer,
        bounds: Rect,
        previous: Option<Rect>,
    ) -> Option<f32> {
        let (now, pos, moved, down, blocked) = ctx.input(|i| {
            (
                i.time,
                i.pointer.hover_pos(),
                i.pointer.delta(),
                i.pointer.any_down() || i.pointer.any_released(),
                !i.focused
                    || i.viewport().focused == Some(false)
                    || !i.raw.hovered_files.is_empty(),
            )
        });
        if blocked
            || viewer.settings.is_some()
            || viewer.menu.is_open()
            || viewer.background.editing()
            || viewer.picker.is_open()
            || viewer.gallery.drag.active()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| {
                m.top_modal_layer()
                    .is_some_and(|layer| layer.id != editor::id())
            })
        {
            *self = Self::default();
            return None;
        }
        let editing_text = ctx.text_edit_focused();
        if editing_text {
            self.focus = None;
        }
        if !down
            && (!editing_text || viewer.dots_pinned())
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6))
        {
            self.focus_tab(ctx, viewer.tabs.active);
        }
        let edge = pos.is_some_and(|p| {
            if viewer.dots_pinned() {
                // The expanded viewport can cover search even when no strip fits.
                previous.is_some_and(|rect| rect.contains(p))
            } else {
                p.x <= ctx.content_rect().left() + 24.
            }
        });
        if !edge {
            self.dismissed = false;
        }
        // A gesture belongs to the layer under its press, including the
        // narrow gutter left of the panel. Keep its eventual release intact.
        if ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, Event::PointerButton {
            pressed: true, pos, ..
        } if !previous.is_some_and(|rect| rect.contains(*pos)))
            })
        }) {
            *self = Self {
                dismissed: edge,
                ..Default::default()
            };
            return None;
        }
        if viewer.dots_pinned() && self.entered.is_none() && ctx.input(|i| i.pointer.any_pressed())
        {
            // The press landed on the resting strip. Other presses returned above.
            self.entered = Some(now);
            self.dismissed = false;
        }
        if self.entered.is_none() {
            if !edge || self.dismissed || down {
                self.dismissed |= edge && down;
                return None;
            }
            self.reveal = true;
            self.entered = Some(now);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.reorder.held() {
                self.reorder.cancel(ctx, self.first);
                ctx.request_repaint();
                return Some(1.);
            }
            self.dismissed = true;
            self.focus = None;
            self.entered = None;
            self.leave_at = None;
            ctx.request_repaint();
            return None;
        }
        let pinned = viewer.dots_pinned();
        let nearby = pos.is_some_and(|p| {
            if pinned {
                // Keep a displaced fallback marker hot until the pointer
                // leaves it, even if it is outside the expanded list.
                return bounds.expand(12.).contains(p)
                    || self.resting.is_some_and(|strip| strip.contains(p));
            }
            p.x <= bounds.left() + 42.
                || bounds.expand(16.).contains(p)
                || p.x <= bounds.right() + 16.
                    && ((p.y < bounds.top() && moved.y > 0.)
                        || (p.y > bounds.bottom() && moved.y < 0.))
        });
        let reduced = crate::placeholder::reduced_motion(ctx);
        let duration = if pinned { 0.205 } else { 0.2 };
        let close_time = if pinned { duration } else { 0.15 };
        let mut progress = if reduced {
            1.
        } else {
            ((now - self.entered?) / duration).clamp(0., 1.)
        };
        if nearby || self.focus.is_some() || self.reorder.held() {
            if let Some(at) = self.leave_at.take()
                && pinned
                && !reduced
                && now > at
            {
                // Reverse from the current width rather than snapping open.
                progress = (1. - (now - at) / close_time).max(0.);
                self.entered = Some(now - progress * duration);
            }
        } else {
            let at = *self.leave_at.get_or_insert(now + 0.24);
            if now < at {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
            } else if reduced || now >= at + close_time {
                self.entered = None;
                self.leave_at = None;
                return None;
            } else {
                progress = 1. - (now - at) / close_time;
            }
        }
        if progress < 1. {
            ctx.request_repaint();
        }
        Some(if pinned {
            egui::emath::easing::cubic_out(progress as f32)
        } else {
            egui::emath::easing::quadratic_out(progress as f32)
        })
    }
}

// Paint the resting strip after measuring the current overlays. On hover
// the interactive area takes over with exactly the same row positions.
impl Viewer {
    pub(crate) fn dots_pinned(&self) -> bool {
        use pureviewer::preferences::TabDots;
        match self.tab_dots {
            TabDots::GalleryAndEmpty => self.gallery.visible || self.empty_prompt(),
            TabDots::Always => true,
            TabDots::AutoHide => false,
        }
    }

    pub(crate) fn paint_tab_dots(&mut self, ctx: &Context) {
        if self.tabs.panel.previous_bounds.is_some() {
            return;
        }
        self.tabs.panel.resting = None;
        self.tabs.panel.single_dot = None;
        if !self.dots_pinned() {
            return;
        }
        let tabs = &mut self.tabs;
        let window = ctx.content_rect();
        let layout = Layout::pinned(window, tabs.inactive.len() + 1);
        let mut column = window
            .with_min_x(window.left() + 10.)
            .with_max_x(window.left() + 38.);
        column.min.y = window.top().max(self.gallery.overlay_bottom(column));
        if let Some(top) = self.file_info_hud.top {
            column.max.y = window.bottom().min(top);
        }
        if let Some(prompt) = &self.picker.prompt_bounds {
            column.max.y = if prompt.controls.intersects(column) {
                prompt.controls.top()
            } else {
                prompt.bottom
            };
            // Scrolling can move the prompt completely above the viewport.
            // Keep the remaining space beside the grip available for tabs.
            if let Some(frame) = self.gallery.window_frame(ctx, true) {
                let top = frame.content_area(window).top();
                column.max.y = column.max.y.max(top).min(window.bottom());
                if frame.overlaps_grip(column) {
                    column.min.y = top;
                }
            }
        }
        if column.height() < 16. {
            return;
        }
        let first = tabs
            .panel
            .first
            .min(layout.count - layout.rows)
            .clamp((tabs.active + 1).saturating_sub(layout.rows), tabs.active);
        tabs.panel.first = first;
        let mut strip = column.intersect(layout.bounds);
        let active = layout.marker(tabs.active - first);
        let single = strip.height() < 36. || !strip.shrink(7.).contains(active);
        if single {
            // If controls cover the active slot, keep one accessible marker
            // as close to its normal position as the remaining space permits.
            let height = column.height().min(32.);
            let center = if column.height() <= height {
                column.center()
            } else {
                column.shrink2(vec2(0., height * 0.5)).clamp(active)
            };
            strip = Rect::from_center_size(center, vec2(28., height));
        }
        tabs.panel.resting = Some(strip);
        // Resting rows have fixed bounds. Register them immediately without
        // replaying an entire gallery frame for an Area sizing pass.
        let layer = tab_area().order(egui::Order::Middle).layer();
        let ui = egui::Ui::new(
            ctx.clone(),
            layer.id,
            egui::UiBuilder::new().layer_id(layer).max_rect(strip),
        );
        let painter = ui.painter();
        backdrop(painter, strip, true);
        if single {
            // There is room only for the active dot. On reveal the
            // full list can use the viewport above the other controls.
            tabs.panel.single_dot = Some((tabs.active, strip));
            dot(painter, strip.center(), tabs.color(tabs.active), true);
            return;
        }
        for (slot, index) in (first..first + layout.rows)
            .chain([layout.count])
            .enumerate()
        {
            if !strip.shrink(7.).contains(layout.marker(slot)) {
                continue;
            }
            ui.interact(
                layout.row(slot).intersect(strip),
                ui.scope_id().with(index),
                egui::Sense::CLICK,
            );
            let center = layout.marker(slot);
            if index == layout.count {
                plus(painter, center);
            } else {
                dot(painter, center, tabs.color(index), index == tabs.active);
            }
        }
    }
}

fn tab_area() -> egui::Area {
    egui::Area::new(egui::Id::unique("collection tabs"))
}

fn backdrop(painter: &egui::Painter, bounds: Rect, pinned: bool) {
    let visuals = &painter.ctx().global_style().visuals;
    painter.rect(
        bounds,
        16.,
        visuals
            .window_fill
            .gamma_multiply(if pinned { 0.92 } else { 0.96 }),
        visuals.window_stroke,
        egui::StrokeKind::Inside,
    );
}

fn plus(painter: &egui::Painter, center: egui::Pos2) {
    for axis in [egui::Vec2::X, egui::Vec2::Y] {
        painter.line_segment(
            [center - axis * 6., center + axis * 6.],
            (
                1.7,
                painter.ctx().global_style().visuals.strong_text_color(),
            ),
        );
    }
}

fn dot(painter: &egui::Painter, center: egui::Pos2, color: Color32, active: bool) {
    let color = editor::marker(color, &painter.ctx().global_style().visuals);
    painter.circle(
        center,
        4.5,
        if active { color } else { Color32::TRANSPARENT },
        (1.5, color),
    );
}

fn pick_rect(row: Rect, tab: bool) -> Rect {
    if tab && row.width() > 57. {
        row.with_max_x(row.right() - 30.)
    } else {
        row
    }
}

fn row_button(
    ui: &egui::Ui,
    row: Rect,
    index: usize,
    tab: Option<&Row>,
    focused: bool,
    pinned: bool,
) -> Option<Action> {
    let painter = ui.painter();
    let visuals = ui.visuals();
    let center = row.left_center() + vec2(if pinned { 9. } else { 13. }, 0.);
    let start = center + vec2(18., 0.);
    let pick = pick_rect(row, tab.is_some());
    let can_edit = pick != row;
    // F6 and the arrow keys manage focus as one list, including offscreen rows.
    let response = ui
        .interact(pick, ui.scope_id().with(index), egui::Sense::CLICK)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let active = tab.is_some_and(|tab| tab.active);
    let name = tab.map_or("New tab", |tab| tab.name.as_str());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, active, name)
    });
    let mut action = response.clicked().then_some(Action::Activate(index));
    if response.hovered() || active {
        painter.rect_filled(
            row,
            11.,
            if response.hovered() {
                visuals.widgets.hovered.weak_bg_fill
            } else {
                visuals.widgets.inactive.weak_bg_fill
            },
        );
    }
    if focused {
        painter.rect_stroke(
            row,
            10.,
            (1., visuals.hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    let mut right = pick.right() - 4.;
    if let Some(tab) = tab {
        if response.secondary_clicked() {
            action = Some(Action::Edit(index));
        }
        if can_edit {
            let more = row.with_min_x(pick.right());
            let button = ui.interact(
                more,
                ui.scope_id().with(("more", index)),
                egui::Sense::CLICK,
            );
            let bright = button.hovered();
            if bright {
                painter.rect_filled(more, 9., visuals.widgets.hovered.bg_fill);
            }
            painter.text(
                more.center() - vec2(0., 3.),
                egui::Align2::CENTER_CENTER,
                "…",
                egui::FontId::proportional(18.),
                if bright {
                    visuals.strong_text_color()
                } else {
                    visuals.text_color()
                },
            );
            if button.clicked() || button.secondary_clicked() {
                action = Some(Action::Edit(index));
            }
            button
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Edit or close tab");
        }
        dot(painter, center, tab.color, active);
        if pinned && row.width() >= 216. && row.height() >= 30. {
            let slots = if row.width() >= 306. { 3 } else { 1 };
            let width = slots as f32 * 32. - 2.;
            right -= width;
            let strip = Rect::from_min_size(egui::pos2(right, center.y - 15.), vec2(width, 30.));
            if tab.previews.is_empty() {
                painter.rect_filled(strip, 5., visuals.widgets.inactive.bg_fill);
            }
            for (slot, &texture) in tab.previews.iter().take(slots).enumerate() {
                let rect =
                    Rect::from_min_size(strip.min + vec2(slot as f32 * 32., 0.), vec2(30., 30.));
                let left = if slot == 0 { 5 } else { 0 };
                let right = if slot + 1 == slots { 5 } else { 0 };
                let corners = egui::CornerRadius {
                    nw: left,
                    sw: left,
                    ne: right,
                    se: right,
                };
                let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                painter.rect_filled(rect, corners, Color32::BLACK);
                painter.add(
                    egui::epaint::RectShape::filled(rect, corners, Color32::WHITE)
                        .with_texture(texture, uv),
                );
            }
            right -= 12.;
        } else if !pinned && row.width() >= 320. {
            right -= 148.;
            for (slot, &texture) in tab.previews.iter().enumerate() {
                let rect = Rect::from_min_size(
                    egui::pos2(right + slot as f32 * 50., center.y - 24.),
                    vec2(48., 48.),
                );
                painter.rect_filled(rect, 0., Color32::BLACK);
                painter.image(
                    texture,
                    rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            right -= 12.;
        }
        if row.width() >= if pinned { 216. } else { 132. } {
            right = painter
                .text(
                    egui::pos2(right, center.y),
                    egui::Align2::RIGHT_CENTER,
                    &tab.count,
                    egui::FontId::proportional(11.),
                    visuals.weak_text_color(),
                )
                .left()
                - 6.;
        }
    } else {
        plus(painter, center);
    }
    let color = if active || tab.is_none() {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    if right - start.x >= 14. {
        let mut job = egui::text::LayoutJob::simple(
            name.into(),
            egui::FontId::proportional(13.),
            color,
            right - start.x,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(right - start.x);
        let title = painter.layout_job(job);
        if title.elided {
            response.on_hover_text(name);
        }
        painter.galley(start - vec2(0., title.size().y * 0.5), title, color);
    }
    action
}
