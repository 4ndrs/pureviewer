use super::*;
use egui::{Color32, Context, Rect, vec2};

#[derive(Default)]
pub(super) struct Panel {
    compact_opacity: f32,
    editor: Option<editor::Editor>,
    focus: Option<usize>,
    first: usize,
    wheel: f32,
    reveal: bool,
    previous_bounds: Option<Rect>,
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

    fn row(&self, slot: usize) -> Rect {
        let center = self.bounds.center_top() + vec2(0., 7. + self.pitch * (0.5 + slot as f32));
        Rect::from_center_size(
            center,
            vec2(
                (self.bounds.width() - 10.).max(1.),
                (self.pitch - 3.).max(1.),
            ),
        )
    }
}

impl Panel {
    pub(super) fn selected(&mut self, index: usize) {
        self.reveal = true;
        if self.focus.is_some() {
            self.focus = Some(index);
        }
    }

    pub(super) fn show(&mut self, ctx: &Context, viewer: &Viewer) -> Option<Command> {
        let count = viewer.tabs.inactive.len() + 1;
        let mut layout = Layout::new(ctx.content_rect(), count);
        let rows = layout.rows;
        let previous = self.previous_bounds.take();
        let editing = self.editor.is_some();
        let progress = if editing {
            Some(1.)
        } else {
            self.motion(ctx, viewer, layout.bounds, previous)
        };
        self.compact_opacity = 1. - progress.unwrap_or_default();
        let progress = progress?;
        layout.bounds = layout.bounds.translate(vec2(-12. * (1. - progress), 0.));
        self.previous_bounds = Some(layout.bounds);
        self.first = self.first.min(count - rows);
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
        egui::Area::new(egui::Id::unique("collection tabs"))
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
                ui.set_min_size(layout.bounds.size());
                ui.set_opacity(progress);
                let painter = ui.painter();

                painter.rect(
                    layout.bounds,
                    16.,
                    Color32::from_rgba_unmultiplied(22, 22, 25, 240),
                    (1., Color32::from_gray(62)),
                    egui::StrokeKind::Inside,
                );
                for (slot, index) in (self.first..self.first + rows).chain([count]).enumerate() {
                    let tab = (index < count).then(|| viewer.tab_row(index));
                    if let Some(clicked) = row_button(
                        ui,
                        layout.row(slot),
                        index,
                        tab.as_ref(),
                        self.focus == Some(index),
                    ) {
                        self.focus = None;
                        action = Some(clicked);
                    }
                }
            });
        match action {
            Some(Action::Activate(index)) if index == count => return Some(Command::New),
            Some(Action::Activate(index)) => return Some(Command::Select(index)),
            Some(Action::Edit(index)) => {
                let row = viewer.tab_row(index);
                self.editor = Some(editor::Editor::new(index, row.name, row.color));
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
        if ctx.text_edit_focused() {
            self.focus = None;
        } else if !down && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6)) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
            self.focus = Some(viewer.tabs.active);
            self.reveal = true;
            self.entered.get_or_insert(now);
        }
        let edge = pos.is_some_and(|p| p.x <= ctx.content_rect().left() + 24.);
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
        if self.entered.is_none() {
            if !edge || self.dismissed || down {
                self.dismissed |= edge && down;
                return None;
            }
            self.reveal = true;
            self.entered = Some(now);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.dismissed = true;
            self.focus = None;
            self.entered = None;
            self.leave_at = None;
            ctx.request_repaint();
            return None;
        }
        let nearby = pos.is_some_and(|p| {
            p.x <= bounds.left() + 42.
                || bounds.expand(16.).contains(p)
                || p.x <= bounds.right() + 16.
                    && ((p.y < bounds.top() && moved.y > 0.)
                        || (p.y > bounds.bottom() && moved.y < 0.))
        });
        let reduced = crate::placeholder::reduced_motion(ctx);
        let mut progress = if reduced {
            1.
        } else {
            ((now - self.entered?) / 0.2).clamp(0., 1.)
        };
        if nearby || self.focus.is_some() {
            self.leave_at = None;
        } else {
            let at = *self.leave_at.get_or_insert(now + 0.24);
            if now < at {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
            } else if reduced || now >= at + 0.15 {
                self.entered = None;
                self.leave_at = None;
                return None;
            } else {
                progress = 1. - (now - at) / 0.15;
            }
        }
        if progress < 1. {
            ctx.request_repaint();
        }
        Some(egui::emath::easing::quadratic_out(progress as f32))
    }
}

// Paint only. The existing left-edge gesture still owns reveal and the
// underlying view keeps any pan or drag that started outside the panel.
impl Viewer {
    pub(crate) fn paint_tab_dots(&self, ctx: &Context) {
        let tabs = &self.tabs;
        let opacity = tabs.panel.compact_opacity;
        if !self.always_show_tab_dots || opacity <= 0. {
            return;
        }
        let mut window = ctx.content_rect();
        let x = window.left() + 16_f32.min(window.width() * 0.5);
        let radius = 7.;
        let column = window.with_min_x(x - radius).with_max_x(x + radius);
        window.min.y = window.top().max(self.gallery.overlay_bottom(column));
        if let Some(top) = self.file_info_hud.top {
            window.max.y = window.bottom().min(top);
        }
        if let Some(prompt) = &self.picker.prompt_bounds {
            // The empty prompt ends above the Recent images strip.
            window.max.y = if prompt.controls.intersects(column) {
                prompt.controls.top()
            } else {
                prompt.bottom
            };
        }
        let pitch = 18.;
        let count = tabs.inactive.len() + 1;
        let visible = count.min((window.height() / pitch) as usize);
        let first = tabs.active.saturating_sub(visible / 2).min(count - visible);
        let mut painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("compact tab dots"),
        ));
        painter.multiply_opacity(opacity);
        let top = window.center().y - pitch * (visible as f32 - 1.) * 0.5;
        for slot in 0..visible {
            let index = first + slot;
            let center = egui::pos2(x, top + slot as f32 * pitch);
            painter.circle_filled(center, radius, Color32::from_black_alpha(170));
            dot(&painter, center, tabs.color(index), index == tabs.active);
        }
    }
}

fn dot(painter: &egui::Painter, center: egui::Pos2, color: Color32, active: bool) {
    painter.circle(
        center,
        4.5,
        if active { color } else { Color32::TRANSPARENT },
        (1.5, color),
    );
}

fn row_button(
    ui: &egui::Ui,
    row: Rect,
    index: usize,
    tab: Option<&Row>,
    focused: bool,
) -> Option<Action> {
    let painter = ui.painter();
    let center = row.left_center() + vec2(13., 0.);
    let start = center + vec2(18., 0.);
    let can_edit = tab.is_some() && row.width() > 57.;
    let pick = if can_edit {
        row.with_max_x(row.right() - 30.)
    } else {
        row
    };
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
            Color32::from_white_alpha(if response.hovered() { 35 } else { 20 }),
        );
    }
    if focused {
        painter.rect_stroke(
            row,
            10.,
            (1., Color32::LIGHT_BLUE),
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
                painter.rect_filled(more, 9., Color32::from_white_alpha(26));
            }
            painter.text(
                more.center() - vec2(0., 3.),
                egui::Align2::CENTER_CENTER,
                "…",
                egui::FontId::proportional(18.),
                if bright {
                    Color32::WHITE
                } else {
                    Color32::from_gray(174)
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
        if row.width() >= 320. {
            right -= 148.;
            for (slot, &texture) in tab.previews.iter().enumerate() {
                let rect = Rect::from_min_size(
                    egui::pos2(right + slot as f32 * 50., center.y - 24.),
                    vec2(48., 48.),
                );
                painter.image(
                    texture,
                    rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            right -= 12.;
        }
        if row.width() >= 132. {
            right = painter
                .text(
                    egui::pos2(right, center.y),
                    egui::Align2::RIGHT_CENTER,
                    &tab.count,
                    egui::FontId::proportional(11.),
                    Color32::from_gray(187),
                )
                .left()
                - 6.;
        }
    } else {
        for axis in [egui::Vec2::X, egui::Vec2::Y] {
            painter.line_segment(
                [center - axis * 6., center + axis * 6.],
                (1.7, Color32::WHITE),
            );
        }
    }
    let color = if active || tab.is_none() {
        Color32::WHITE
    } else {
        Color32::LIGHT_GRAY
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
