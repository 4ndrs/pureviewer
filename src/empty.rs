use eframe::egui::{self, Key, Modifiers};
use std::{
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Poll, Waker},
};

#[derive(Default)]
pub struct Picker {
    pending: Option<Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>>,
}

impl Picker {
    pub fn show<F>(
        &mut self,
        ui: &mut egui::Ui,
        menu_active: bool,
        tiled: bool,
        pick: impl FnOnce() -> F,
    ) -> Option<PathBuf>
    where
        F: Future<Output = Option<PathBuf>> + Send + 'static,
    {
        if prompt(ui, menu_active, tiled) && self.pending.is_none() {
            self.pending = Some(Box::pin(pick()));
        }
        let pending = self.pending.as_mut()?;
        let waker = Waker::from(Arc::new(crate::window::Repaint::current(ui.ctx())));
        match pending
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
        {
            Poll::Pending => None,
            Poll::Ready(path) => {
                self.pending = None;
                path
            }
        }
    }
}

fn prompt(ui: &mut egui::Ui, menu_active: bool, tiled: bool) -> bool {
    let mut open = ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::O));
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let bounds = ui.max_rect();
            if !bounds.is_positive() {
                return;
            }
            let scale = (bounds.width() / 224.).min(bounds.height() / 112.).min(1.);
            let center = bounds.center();
            let prompt = egui::Rect::from_center_size(center, egui::vec2(224., 112.) * scale);
            let response = ui
                .interact(prompt, ui.make_persistent_id("open"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            open |= !menu_active && response.clicked();
            if !menu_active && ui.rect_contains_pointer(bounds) && !ui.rect_contains_pointer(prompt)
            {
                crate::placeholder::drag_window(ui.ctx(), tiled);
            }
            let painter = ui.painter();
            let muted = egui::Color32::from_gray(if response.hovered() { 220 } else { 165 });
            let icon = egui::Rect::from_center_size(
                center - egui::vec2(0., 29.) * scale,
                egui::vec2(40., 31.) * scale,
            );
            let stroke = egui::Stroke::new(1.6 * scale, muted);
            painter.rect_stroke(icon, 4., stroke, egui::StrokeKind::Inside);
            for axis in [egui::Vec2::X, egui::Vec2::Y] {
                painter.line_segment(
                    [
                        icon.center() - axis * 8. * scale,
                        icon.center() + axis * 8. * scale,
                    ],
                    stroke,
                );
            }
            for (text, y, size, color) in [
                ("Drop images or folders", 10., 18., egui::Color32::WHITE),
                ("or click to open", 34., 15., muted),
            ] {
                painter.text(
                    center + egui::vec2(0., y) * scale,
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(size * scale),
                    color,
                );
            }
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Event, PointerButton, RawInput, Rect, pos2, vec2};
    #[test]
    fn cancel_then_click_in_a_small_window_still_opens_the_selection() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let press = |pressed| Event::PointerButton {
            pos: screen.center(),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let shortcut = Event::Key {
            key: Key::O,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let mut picker = Picker::default();
        let mut calls = 0;
        let mut path = None;
        for event in [
            shortcut.clone(),
            shortcut,
            Event::PointerMoved(screen.center()),
            press(true),
            press(false),
        ] {
            let _ = ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: vec![event],
                    ..Default::default()
                },
                |ui| {
                    path = picker.show(ui, false, false, || {
                        calls += 1;
                        let mut pending = calls == 1;
                        let selected = calls == 2;
                        std::future::poll_fn(move |cx| {
                            if std::mem::take(&mut pending) {
                                cx.waker().wake_by_ref();
                                return std::task::Poll::Pending;
                            }
                            std::task::Poll::Ready(selected.then(|| PathBuf::from("chosen.png")))
                        })
                    });
                },
            );
        }
        assert_eq!(calls, 2);
        assert_eq!(path, Some("chosen.png".into()));
    }
}
