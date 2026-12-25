use super::*;
use egui::{Color32, Context, Rect, vec2};

#[derive(Default)]
pub(super) struct Panel {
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

impl Panel {
    pub(super) fn selected(&mut self, index: usize) {
        self.reveal = true;
        if self.focus.is_some() {
            self.focus = Some(index);
        }
    }

    pub(super) fn show(&mut self, ctx: &Context, viewer: &Viewer) -> Option<Command> {
        let window = ctx.content_rect();
        let count = viewer.tabs.inactive.len() + 1;
        let usable = (window.height() - 24.).max(2.);
        let pitch = (usable * 0.5).min(44.);
        let rows = count.min((usable / pitch) as usize - 1);
        let size = vec2(
            (window.width() - 20.).clamp(1., 242.),
            14. + pitch * (rows + 1) as f32,
        );
        let pos = window.left_center() + vec2(10., -size.y * 0.5);
        let bounds = Rect::from_min_size(pos, size);
        let previous = self.previous_bounds.take();
        let editing = self.editor.is_some();
        let progress = if editing {
            1.
        } else {
            self.motion(ctx, viewer, bounds)?
        };
        let pos = pos - vec2(12. * (1. - progress), 0.);
        let panel = Rect::from_min_size(pos, size);
        self.previous_bounds = Some(panel);
        self.first = self.first.min(count - rows);
        let mut action = None;
        let mut edit = None;
        // The gallery, image and window handle raw events independently of egui.
        if !editing {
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
                    } if modifiers.is_none() && self.focus.is_some() => {
                        let index = self.focus.unwrap().min(count);
                        let next = match key {
                            Key::ArrowUp => (index + count) % (count + 1),
                            Key::ArrowDown => (index + 1) % (count + 1),
                            Key::F2 if index < count && !repeat => {
                                edit = Some(index);
                                index
                            }
                            Key::Home => 0,
                            Key::End => count,
                            Key::Enter | Key::Space => {
                                if !repeat {
                                    action = Some(if index == count {
                                        Command::New
                                    } else {
                                        Command::Select(index)
                                    });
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
        }
        if std::mem::take(&mut self.reveal) {
            let target = self.focus.unwrap_or(viewer.tabs.active);
            if target < count {
                self.first = self.first.clamp((target + 1).saturating_sub(rows), target);
            }
        }
        egui::Area::new(egui::Id::unique("collection tabs"))
            .order(egui::Order::Foreground)
            .enabled(!editing)
            .fixed_pos(pos)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure collection tabs");
                }
                ui.set_min_size(size);
                ui.set_opacity(progress);
                let painter = ui.painter();

                painter.rect(
                    panel,
                    16.,
                    Color32::from_rgba_unmultiplied(22, 22, 25, 240),
                    (1., Color32::from_gray(62)),
                    egui::StrokeKind::Inside,
                );
                for (slot, index) in (self.first..self.first + rows).chain([count]).enumerate() {
                    let center = pos + vec2(18., 7. + pitch * (0.5 + slot as f32));
                    let text = |p, align, label: &str, size, color| {
                        painter.text(p, align, label, egui::FontId::proportional(size), color);
                    };
                    let row = Rect::from_center_size(
                        center + vec2(size.x / 2. - 18., 0.),
                        vec2((size.x - 10.).max(1.), (pitch - 3.).max(1.)),
                    );
                    let can_edit = index != count && row.width() > 57.;
                    let mut pick = row;
                    if can_edit {
                        pick.max.x -= 30.;
                    }
                    let response = ui
                        .interact(pick, ui.scope_id().with(index), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if self.focus == Some(index) {
                        painter.rect_stroke(
                            row,
                            10.,
                            (1., Color32::LIGHT_BLUE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if response.clicked() {
                        self.focus = None;
                        action = Some(if index == count {
                            Command::New
                        } else {
                            Command::Select(index)
                        });
                    }
                    if response.hovered() {
                        painter.rect_filled(row, 11., Color32::from_white_alpha(30));
                    }
                    let start = center + vec2(18., 0.);
                    if index == count {
                        for axis in [egui::Vec2::X, egui::Vec2::Y] {
                            painter.line_segment(
                                [center - axis * 6., center + axis * 6.],
                                (1.7, Color32::WHITE),
                            );
                        }
                        text(
                            start,
                            egui::Align2::LEFT_CENTER,
                            "New tab",
                            13.,
                            Color32::WHITE,
                        );
                        continue;
                    }
                    let active = index == viewer.tabs.active;
                    let (opening, session, appearance) = if active {
                        (&viewer.opening, &viewer.session, &viewer.tabs.appearance)
                    } else {
                        let tab =
                            &viewer.tabs.inactive[index - usize::from(index > viewer.tabs.active)];
                        (&tab.opening, &tab.session, &tab.appearance)
                    };
                    let session = session.as_ref().ok().and_then(Option::as_ref);
                    let single = session
                        .filter(|s| s.len() == 1)
                        .and_then(|s| s.current().file_name())
                        .map(|file| file.to_string_lossy());
                    let name = appearance
                        .name
                        .as_deref()
                        .or(opening.name.as_deref())
                        .or(single.as_deref())
                        .unwrap_or(if session.is_some() {
                            "Selection"
                        } else {
                            "Untitled"
                        });
                    let images = session.map_or(0, Session::discovered_len);
                    let label = if images == 0 {
                        "Empty".into()
                    } else {
                        gallery::grouped_count(images)
                    };
                    let color = appearance.color.unwrap_or(editor::COLORS[0].1);
                    if response.secondary_clicked() {
                        edit = Some(index);
                    }
                    if can_edit {
                        let more = row.with_min_x(pick.right());
                        let button = ui.interact(
                            more,
                            ui.scope_id().with(("more", index)),
                            egui::Sense::click(),
                        );
                        let bright = button.hovered() || button.has_focus();
                        if bright {
                            painter.rect_filled(more, 9., Color32::from_white_alpha(26));
                        }
                        text(
                            more.center() - vec2(0., 3.),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            18.,
                            if bright {
                                Color32::WHITE
                            } else {
                                Color32::from_gray(174)
                            },
                        );
                        if button.clicked() || button.secondary_clicked() {
                            edit = Some(index);
                        }
                        button
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Edit or close tab");
                    }
                    if edit == Some(index) {
                        self.editor = Some(editor::Editor::new(index, name.to_owned(), color));
                        ctx.request_repaint();
                    }
                    if active {
                        painter.rect_filled(row, 11., Color32::from_white_alpha(20));
                    }
                    painter.circle(
                        center,
                        4.5,
                        if active { color } else { Color32::TRANSPARENT },
                        (1.5, color),
                    );
                    let mut right = pick.right() - 4.;
                    if size.x >= 142. {
                        right = painter
                            .text(
                                egui::pos2(right, center.y),
                                egui::Align2::RIGHT_CENTER,
                                label,
                                egui::FontId::proportional(11.),
                                Color32::from_gray(187),
                            )
                            .left()
                            - 6.;
                    }
                    let color = if active {
                        Color32::WHITE
                    } else {
                        Color32::LIGHT_GRAY
                    };
                    let mut job = egui::text::LayoutJob::simple(
                        name.into(),
                        egui::FontId::proportional(13.),
                        color,
                        (right - start.x).max(1.),
                    );
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let title = painter.layout_job(job);
                    painter.galley(start - vec2(0., title.size().y * 0.5), title, color);
                }
            });
        if let Some(editor) = &mut self.editor {
            if let Some(command) = editor.show(ctx) {
                self.editor = None;
                return command;
            }
            return None;
        }
        action
    }

    fn motion(&mut self, ctx: &Context, viewer: &Viewer, bounds: Rect) -> Option<f32> {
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
        if !down
            && !ctx.text_edit_focused()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6))
        {
            self.focus = Some(viewer.tabs.active);
            self.reveal = true;
            self.entered.get_or_insert(now);
        }
        let edge = pos.is_some_and(|p| p.x <= ctx.content_rect().left() + 24.);
        if !edge {
            self.dismissed = false;
        }
        if ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !bounds.expand(12.).contains(p))
        }) {
            self.focus = None;
            self.entered = None;
            self.leave_at = None;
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
