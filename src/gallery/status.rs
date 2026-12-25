use super::*;
use crate::opening::{Coverage, FolderStatus};
use pureviewer::discovery::Depth;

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
    if status.inputs.len() == 1 {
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

fn details(ui: &mut egui::Ui, status: &FolderStatus) {
    let multi = status.inputs.len() > 1;
    let mut line = |text: String| {
        ui.label(egui::RichText::new(text).color(Color32::WHITE).size(13.));
    };
    for (&input, coverage) in &status.inputs {
        let description = match coverage {
            Coverage::Watching(Depth::Shallow) => "Watching direct images".into(),
            Coverage::Watching(_) => "Watching subfolders".into(),
            Coverage::Unavailable if !multi => "Restore access and retry".into(),
            Coverage::Unavailable => "Folder unavailable".into(),
            Coverage::Snapshot(reason) if !multi => reason.to_string(),
            Coverage::Snapshot(reason) => format!("Snapshot · {reason}"),
        };
        line(if multi {
            format!("Input {} · {description}", input + 1)
        } else {
            description
        });
    }
    line(
        if multi {
            "F5 · Refresh all folders"
        } else {
            "F5 · Refresh"
        }
        .into(),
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
            (1., Color32::LIGHT_BLUE),
            egui::StrokeKind::Outside,
        );
    }
    enabled
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

impl Gallery {
    pub fn panel_input(&mut self, ctx: &egui::Context, checking: bool) -> bool {
        if !self.panel_bounds.is_positive() {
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
    ) -> bool {
        let frame = crate::file_info::overlay_frame().inner_margin(egui::Margin::symmetric(8, 5));
        let window = ui.ctx().content_rect();
        let available = window.shrink(8.) - frame.total_margin();
        let painter = ui.painter().clone();
        let width = available.width().max(1.);
        let layout = |text: &str, color, limit| {
            painter.layout(text.into(), egui::FontId::proportional(14.), color, limit)
        };
        let title = summary(status);
        let label = layout(&title, Color32::WHITE, (width - 16.).max(1.));
        let busy = layout("Checking…", Color32::WHITE, width);
        let action = layout("Refresh", Color32::from_rgb(171, 216, 255), width);
        let progress = self
            .progress_label
            .take()
            .map(|text| layout(&text, Color32::WHITE, width));
        // Reserve both states up front, including the longer retry label.
        let reserve = if status.inputs.len() == 1 {
            "Folder unavailable".to_string()
        } else {
            format!("{} folders need refresh", status.inputs.len())
        };
        let longest = layout(&reserve, Color32::WHITE, (width - 16.).max(1.));
        let label_size = label.size().max(longest.size()) + egui::vec2(16., 0.);
        let action_size = busy.size().max(action.size()).max(egui::vec2(0., 20.));
        let stacked = label_size.x + 16. + action_size.x > width;
        let offset = if stacked {
            egui::vec2(0., label_size.y.max(20.) + 2.)
        } else {
            egui::vec2(label_size.x + 16., 0.)
        };
        let row = label_size.max(offset + action_size);
        // A refresh can outlast initial discovery or begin a new sort. Keep
        // the progress slot until the check finishes, unless the window changes.
        let measured = progress
            .as_ref()
            .map_or(Vec2::ZERO, |p| p.size() + egui::vec2(0., 2.));
        let slot = if checking
            && let Some((viewport, slot)) = self.progress_slot
            && viewport == window.size()
        {
            slot
        } else {
            self.progress_slot = Some((window.size(), measured));
            measured
        };
        let mut size = egui::vec2(row.x.max(slot.x).min(width), row.y + slot.y);
        if self.details {
            size.x = size.x.max(310f32.min(width));
        }
        let mut rect = Rect::from_min_size(available.min, size);
        let search = self.search_bounds();
        if self.visible && search.expand(8.).intersects(rect + frame.total_margin()) {
            rect = rect.translate(Vec2::new(0., search.bottom() - window.top()));
        }
        // When a slow sort starts after Refresh there may be no progress
        // row. Show its cue in the disabled action without widening it.
        let busy = if checking
            && slot.y == 0.
            && let Some(p) = &progress
            && let Some((cue, _)) = p.text().split_once('…')
        {
            let cue = if cue == "Reading dates" {
                "Sorting"
            } else {
                cue
            };
            let short = layout(&format!("{cue}…"), Color32::WHITE, width);
            if short.size().x <= action_size.x && short.size().y <= action_size.y {
                short
            } else {
                busy
            }
        } else {
            busy
        };
        let refresh_button = |ui: &mut egui::Ui, rect: Rect| {
            let clicked = button(ui, refresh_id(), rect, "Refresh", !checking);
            painter.galley(
                rect.min,
                if checking || clicked { busy } else { action },
                Color32::WHITE,
            );
            clicked
        };
        // A two-line search bar can leave only one row for status.
        // Keep Refresh reachable even when the summary has to collapse.
        let remaining = available.bottom() - rect.top();
        if remaining < row.y {
            if remaining < action_size.y {
                return false;
            }
            let compact = Rect::from_min_size(rect.min, action_size);
            self.panel_bounds = compact + frame.total_margin();
            painter.add(frame.paint(compact));
            return refresh_button(ui, compact);
        }
        let slot = if rect.bottom() > available.bottom() {
            rect.set_height(row.y);
            Vec2::ZERO
        } else {
            slot
        };
        let background = painter.add(egui::Shape::Noop);
        if let Some(p) = progress
            && p.size().y <= slot.y
            && p.size().x <= rect.width()
        {
            painter.galley(rect.min, p, Color32::WHITE);
        }
        let start = rect.min + egui::vec2(0., slot.y);
        let toggle = Rect::from_min_size(start, label_size.max(egui::vec2(0., 20.)));
        if button(ui, toggle_id(), toggle, &title, true) {
            self.details = !self.details;
        }
        let arrow = start + egui::vec2(label.size().x + 9., 9.);
        let dy = if self.details { -2. } else { 2. };
        painter.add(egui::Shape::line(
            vec![
                arrow + egui::vec2(-4., -dy),
                arrow + egui::vec2(0., dy),
                arrow + egui::vec2(4., -dy),
            ],
            (1.5, Color32::WHITE),
        ));
        painter.galley(start, label, Color32::WHITE);
        if !stacked {
            painter.text(
                start + egui::vec2(label_size.x + 8., 8.),
                egui::Align2::CENTER_CENTER,
                "·",
                egui::FontId::proportional(14.),
                Color32::WHITE,
            );
        }
        let refresh = Rect::from_min_size(start + offset, action_size);
        let clicked = refresh_button(ui, refresh);
        if self.details && rect.bottom() + 20. < available.bottom() {
            let space = Rect::from_min_max(
                rect.left_bottom() + egui::vec2(0., 4.),
                egui::pos2(rect.right(), available.bottom()),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(space)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            // Input descriptions can wrap differently as individual roots
            // finish. Scroll within the pre-check height until all are done.
            let fixed = self
                .details_height
                .filter(|_| checking)
                .map(|h| h.min(space.height()));
            egui::ScrollArea::vertical()
                .max_height(fixed.unwrap_or(space.height()))
                .min_scrolled_height(0.)
                .show(&mut child, |ui| details(ui, status));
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
