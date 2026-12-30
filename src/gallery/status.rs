use super::*;
use crate::opening::{Coverage, FolderStatus};
use crate::scrollbar::StyledScroll as _;
use pureviewer::discovery::Depth;
use pureviewer::shortcuts::{Action, Bindings};

#[derive(Default)]
pub(super) struct Motion {
    entered: Option<f64>,
    expanded: bool,
    changed: Option<f64>,
}

fn ease(ctx: &egui::Context, elapsed: f64, duration: f64) -> f32 {
    if elapsed >= duration {
        return 1.;
    }
    ctx.request_repaint();
    egui::emath::easing::quadratic_out((elapsed / duration).clamp(0., 1.) as f32)
}

fn toggle_id() -> egui::Id {
    egui::Id::unique("folder status details")
}
fn refresh_id() -> egui::Id {
    egui::Id::unique("folder status refresh")
}

pub fn status_focused(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.has_focus(toggle_id()) || m.has_focus(refresh_id()))
}

fn summary(status: &FolderStatus) -> String {
    if status.paused && status.affected == 0 {
        "Live updates paused".into()
    } else if status.inputs.len() == 1 {
        if matches!(status.inputs.values().next(), Some(Coverage::Unavailable)) {
            "Folder unavailable".into()
        } else {
            "Snapshot".into()
        }
    } else if status.affected == 1 {
        "1 folder needs refresh".into()
    } else {
        format!("{} folders need refresh", status.affected)
    }
}

fn details(ui: &mut egui::Ui, status: &FolderStatus, shortcuts: &Bindings) {
    let multi = status.inputs.len() > 1;
    let normal = ui.visuals().text_color();
    let muted = ui.visuals().weak_text_color();
    let mut line = |text: String, color| {
        ui.label(egui::RichText::new(text).color(color).size(12.));
    };
    for (&input, coverage) in &status.inputs {
        let description = match coverage {
            Coverage::Paused => "Live updates paused".into(),
            Coverage::Checking => "Checking folders…".into(),
            Coverage::Watching(Depth::Shallow | Depth::Limited(1)) => {
                "Watching direct images".into()
            }
            Coverage::Watching(_) => "Watching subfolders".into(),
            Coverage::Unavailable if !multi => "Restore access and retry".into(),
            Coverage::Unavailable => "Folder unavailable".into(),
            Coverage::Snapshot(reason) if !multi => reason.to_string(),
            Coverage::Snapshot(reason) => format!("Snapshot · {reason}"),
        };
        line(
            if multi {
                format!("Input {} · {description}", input + 1)
            } else {
                description
            },
            normal,
        );
    }
    let action = if multi {
        "Refresh all folders"
    } else {
        "Refresh"
    };
    let hint = shortcuts.hint(Action::Refresh, false);
    line(
        if hint.is_empty() {
            action.into()
        } else {
            format!("{hint} · {action}")
        },
        muted,
    );
}

fn button(ui: &mut egui::Ui, id: egui::Id, rect: Rect, text: &str, enabled: bool) -> bool {
    let response = ui.interact(rect, id, egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, text));
    if response.has_focus() || (enabled && response.hovered()) {
        ui.painter().rect_stroke(
            rect.expand(1.),
            3.,
            (1., ui.visuals().hyperlink_color),
            egui::StrokeKind::Outside,
        );
    }
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

impl Gallery {
    pub fn hide_snapshot(&mut self, ctx: &egui::Context) {
        if self.motion.entered.is_some() {
            ctx.memory_mut(|m| {
                m.ignore_focus(toggle_id());
                m.ignore_focus(refresh_id());
            });
            self.panel_bounds = Rect::NOTHING;
            self.motion = Default::default();
        }
    }

    pub fn panel_input(&mut self, ctx: &egui::Context, checking: bool) -> bool {
        if !self.panel_bounds.is_positive() {
            self.motion = Default::default();
            self.details = false;
            self.details_height = None;
            self.progress_slot = None;
            return false;
        }
        let Some(id) = ctx.memory(|m| m.focused()) else {
            return false;
        };
        if (id != toggle_id() && id != refresh_id())
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return false;
        }
        // The grid processes raw Enter presses before the panel is painted.
        let mut activate = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                if let Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                {
                    activate |= !repeat && modifiers.is_none();
                    return false;
                }
                true
            })
        });
        if activate && id == toggle_id() {
            self.details = !self.details;
        }
        activate && id == refresh_id() && !checking
    }

    pub fn snapshot_panel(
        &mut self,
        ui: &mut egui::Ui,
        status: &FolderStatus,
        checking: bool,
        shortcuts: &Bindings,
    ) -> bool {
        let style = ui.ctx().global_style();
        let visuals = &style.visuals;
        let text_color = visuals.strong_text_color();
        let frame = crate::appearance::overlay(visuals).inner_margin(egui::Margin::symmetric(8, 5));
        let window = ui.ctx().content_rect();
        let mut available = window.shrink(8.) - frame.total_margin();
        let mut painter = ui.painter().clone();
        let width = available.width().max(1.);
        let layout = |text: &str, color, limit| {
            painter.layout(text.into(), egui::FontId::proportional(14.), color, limit)
        };
        let title = summary(status);
        // Measure the whole row once. Alternate descriptions wrap in the
        // label column, leaving any spare space after the action.
        let reserve = if status.paused && status.affected == 0 {
            title.clone()
        } else if status.inputs.len() == 1 {
            "Snapshot".to_string()
        } else {
            format!("{} folders need refresh", status.inputs.len())
        };
        let natural = layout(&reserve, text_color, f32::INFINITY).size().x;
        let column = natural.min((width - 15.).max(1.));
        // The second line of “Folder unavailable” can use the space
        // below the chevron, keeping the full word intact.
        let label = layout(
            &title,
            text_color,
            if title == "Folder unavailable" {
                (column + 15.).min(width)
            } else {
                column
            },
        );
        let label_size = egui::vec2(column + 15., label.size().y);
        let busy = layout("Checking…", visuals.text_color(), width);
        let action = layout("Refresh", visuals.hyperlink_color, width);
        let action_size = busy.size().max(action.size()).max(egui::vec2(0., 20.));
        let stacked = label_size.x + 16. + action_size.x > width;
        let offset = if stacked {
            egui::vec2(0., label_size.y.max(20.) + 2.)
        } else {
            egui::vec2(label_size.x + 16., 0.)
        };
        let row = label_size.max(offset + action_size);
        let panel_width = (natural + 31. + action_size.x).min(width);
        let progress = self
            .progress_label
            .take()
            .map(|text| layout(&text, text_color, panel_width));
        // A sort starting with no position above the controls can use
        // the disabled action. File check counts need their own row.
        let short = progress
            .as_ref()
            .filter(|_| checking)
            .and_then(|p| p.text().split_once('…'))
            .map(|(cue, _)| {
                let cue = if matches!(cue, "Reading dates" | "Sorting names") {
                    "Sorting"
                } else {
                    cue
                };
                layout(&format!("{cue}…"), text_color, width)
            })
            .filter(|p| p.size().x <= action_size.x && p.size().y <= action_size.y);
        // A refresh can outlast initial discovery or begin a new sort. Keep
        // the progress slot until the check finishes, unless the window changes.
        let measured = progress
            .as_ref()
            .map_or(Vec2::ZERO, |p| p.size() + egui::vec2(0., 2.));
        let slot = if checking
            && let Some((viewport, slot)) = self.progress_slot
            && viewport == window.size()
        {
            // Keep the action in place when there wasn't a position above it.
            // A wrapped check count may need a second line in a narrow panel.
            if slot.y == 0. && short.is_some() {
                slot
            } else {
                slot.max(measured)
            }
        } else {
            measured
        };
        self.progress_slot = Some((window.size(), slot));
        let size = egui::vec2(panel_width, row.y + slot.y);
        let mut rect = Rect::from_min_size(available.min, size);
        rect = rect.translate(self.status_offset(ui.ctx(), rect + frame.total_margin()));
        // Leave the collapsed filter reachable even with expanded details.
        let reserve = self.pill_reserve(window, rect + frame.total_margin());
        if available.bottom() - rect.top() >= action_size.y + reserve {
            available.max.y -= reserve;
        }
        // Decide fit at rest. A hidden panel must not restart its
        // entrance on every frame, or it will never stop repainting.
        let remaining = available.bottom() - rect.top();
        if remaining < action_size.y {
            return false;
        }
        let tallest = if status.inputs.len() == 1 {
            let error = layout("Folder unavailable", text_color, (column + 15.).min(width));
            row.y + (error.size().y - label_size.y.max(20.)).max(0.)
        } else {
            row.y
        };
        let slot = if rect.bottom() > available.bottom() {
            rect.set_height(row.y);
            Vec2::ZERO
        } else {
            slot
        };
        let busy = if checking && slot.y == 0. {
            short.unwrap_or(busy)
        } else {
            busy
        };
        let now = ui.input(|i| i.time);
        let reduced = crate::placeholder::reduced_motion(ui.ctx());
        let elapsed = now - *self.motion.entered.get_or_insert(now);
        let entrance = if reduced {
            1.
        } else {
            ease(ui.ctx(), elapsed, 0.2)
        };
        painter.multiply_opacity(entrance);
        rect = rect.translate(egui::vec2(0., -4. * (1. - entrance)));
        let refresh_button = |ui: &mut egui::Ui, rect: Rect| {
            let clicked = button(ui, refresh_id(), rect, "Refresh", !checking);
            painter.galley(
                rect.min,
                if checking || clicked { busy } else { action },
                text_color,
            );
            clicked
        };
        // Search can leave only one row for status in a short window.
        // Keep Refresh reachable even when the summary has to collapse.
        if remaining < tallest {
            let compact = Rect::from_min_size(rect.min, action_size);
            self.panel_bounds = compact + frame.total_margin();
            painter.add(frame.paint(compact));
            return refresh_button(ui, compact);
        }
        let background = painter.add(egui::Shape::Noop);
        if let Some(p) = progress
            && p.size().y <= slot.y
            && p.size().x <= rect.width()
        {
            painter.galley(rect.min, p, text_color);
        }
        let start = rect.min + egui::vec2(0., slot.y);
        let toggle = Rect::from_min_size(start, label_size.max(egui::vec2(0., 20.)));
        if button(ui, toggle_id(), toggle, &title, true) {
            self.details = !self.details;
        }
        let arrow = start + egui::vec2(label.rows[0].size.x + 9., 9.);
        if self.motion.expanded != self.details {
            self.motion.expanded = self.details;
            self.motion.changed = Some(now);
        }
        let elapsed = self
            .motion
            .changed
            .filter(|_| !reduced)
            .map_or(f64::INFINITY, |t| now - t);
        let turn = ease(ui.ctx(), elapsed, 0.15);
        let angle = std::f32::consts::PI * if self.details { turn } else { 1. - turn };
        let rotation = egui::emath::Rot2::from_angle(angle);
        let points = [
            egui::vec2(-4., -2.),
            egui::vec2(0., 2.),
            egui::vec2(4., -2.),
        ];
        painter.add(egui::Shape::line(
            points.map(|v| arrow + rotation * v).into(),
            (1.5, visuals.text_color()),
        ));
        painter.galley(start, label, text_color);
        if !stacked {
            painter.text(
                start + egui::vec2(label_size.x + 8., 8.),
                egui::Align2::CENTER_CENTER,
                "·",
                egui::FontId::proportional(14.),
                text_color,
            );
        }
        let refresh = Rect::from_min_size(start + offset, action_size);
        let clicked = refresh_button(ui, refresh);
        if self.details && rect.bottom() + 20. < available.bottom() {
            let space = Rect::from_min_max(
                rect.left_bottom() + egui::vec2(0., 10.),
                egui::pos2(rect.right(), available.bottom()),
            );
            let fade = ease(ui.ctx(), elapsed, 0.18);
            let slide = egui::vec2(0., -4. * (1. - fade));
            painter.hline(
                rect.x_range(),
                rect.bottom() + 5. + slide.y,
                (1., visuals.window_stroke.color.gamma_multiply(fade)),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(space.translate(slide))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.multiply_opacity(entrance * fade);
            child.spacing_mut().item_spacing.y = 2.;
            // Input descriptions can wrap differently as individual roots
            // finish. Scroll within the pre-check height until all are done.
            let fixed = self
                .details_height
                .filter(|_| checking)
                .map(|h| h.min(space.height()));
            egui::ScrollArea::vertical()
                .max_height(fixed.unwrap_or(space.height()))
                .min_scrolled_height(0.)
                .show_styled(&mut child, |ui| details(ui, status, shortcuts));
            let height = fixed.unwrap_or(child.min_rect().height());
            rect.max.y = space.top() + height;
            self.details_height = Some(height);
        } else {
            self.details_height = None;
        }
        self.panel_bounds = rect + frame.total_margin();
        painter.set(background, frame.paint(rect));
        clicked
    }
}
