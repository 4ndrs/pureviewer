use eframe::egui::{self, Key, Modifiers};
use std::{
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Poll, Waker},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    File,
    Folder,
}

impl Action {
    pub async fn pick(self, dialog: rfd::AsyncFileDialog) -> Option<PathBuf> {
        let selected = match self {
            Self::File => dialog.pick_file().await,
            Self::Folder => dialog.pick_folder().await,
        };
        selected.map(|file| file.path().to_owned())
    }
}

type Dialog = Pin<Box<dyn Future<Output = Option<(Action, PathBuf)>> + Send>>;

#[derive(Default)]
pub struct Picker {
    pending: Option<Dialog>,
}

impl Picker {
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    pub fn show<F>(
        &mut self,
        ui: &mut egui::Ui,
        menu_active: bool,
        tiled: bool,
        pick: impl FnOnce(Action) -> F,
    ) -> Option<(Action, PathBuf)>
    where
        F: Future<Output = Option<PathBuf>> + Send + 'static,
    {
        if let Some(action) = prompt(ui, menu_active, tiled)
            && self.pending.is_none()
        {
            let selection = pick(action);
            self.pending = Some(Box::pin(async move {
                selection.await.map(|path| (action, path))
            }));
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

fn prompt(ui: &mut egui::Ui, menu_active: bool, tiled: bool) -> Option<Action> {
    let mut open = ui.input_mut(|input| {
        // egui also accepts extra Shift on the plain shortcut.
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O) {
            Some(Action::Folder)
        } else {
            input
                .consume_key(Modifiers::COMMAND, Key::O)
                .then_some(Action::File)
        }
    });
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
            let hint = prompt.with_max_y(center.y + 20. * scale);
            let response = ui
                .interact(hint, ui.make_persistent_id("open"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if !menu_active && response.clicked() {
                open = Some(Action::File);
            }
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
            painter.text(
                center + egui::vec2(0., 4.) * scale,
                egui::Align2::CENTER_CENTER,
                "Drop images or folders",
                egui::FontId::proportional(18. * scale),
                egui::Color32::WHITE,
            );
            ui.spacing_mut().interact_size *= scale;
            ui.spacing_mut().button_padding *= scale;
            for (action, label, x) in [
                (Action::File, "Open File", -55.),
                (Action::Folder, "Open Folder", 55.),
            ] {
                let rect = egui::Rect::from_center_size(
                    center + egui::vec2(x, 38.) * scale,
                    egui::vec2(102., 30.) * scale,
                );
                let button = egui::Button::new(egui::RichText::new(label).size(15. * scale));
                if ui.put(rect, button).clicked() && !menu_active {
                    open = Some(action);
                }
            }
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Event, PointerButton, RawInput, Rect, pos2, vec2};
    use std::time::{Duration, Instant};

    #[test]
    fn small_window_shows_both_open_actions_below_the_drop_hint() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let output = ctx.test_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                Picker::default().show(ui, false, false, |_| std::future::ready(None));
            },
        );
        let label = |name| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let hint = label("Drop images or folders");
        let file = label("Open File");
        let folder = label("Open Folder");
        assert!(file.top() > hint.bottom() && folder.top() > hint.bottom());
        assert!(file.right() < folder.left());
        assert!(screen.contains_rect(file.union(folder)));
    }

    fn shortcut(modifiers: Modifiers) -> Event {
        Event::Key {
            key: Key::O,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn both_shortcuts_and_buttons_choose_the_right_dialog_after_cancellation() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let mut picker = Picker::default();
        let mut requests = Vec::new();
        let mut send = |event| {
            let _ = ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: vec![event],
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(
                        picker.show(ui, false, false, |action| {
                            requests.push(action);
                            std::future::ready(None)
                        }),
                        None
                    );
                },
            );
        };
        send(shortcut(Modifiers::COMMAND));
        send(shortcut(Modifiers::COMMAND | Modifiers::SHIFT));
        for pos in [pos2(45., 75.), pos2(135., 75.)] {
            send(Event::PointerMoved(pos));
            for pressed in [true, false] {
                send(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        assert_eq!(
            requests,
            [Action::File, Action::Folder, Action::File, Action::Folder]
        );
    }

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
        let shortcut = shortcut(Modifiers::COMMAND);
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
                    path = picker.show(ui, false, false, |_| {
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
        assert_eq!(path, Some((Action::File, "chosen.png".into())));
    }

    fn waiting_viewer(
        ctx: &egui::Context,
        store: Option<pureviewer::preferences::Store>,
        modifiers: Modifiers,
    ) -> (crate::Viewer, std::sync::mpsc::Sender<PathBuf>) {
        let mut viewer = crate::ViewerConfig {
            store,
            budget: crate::memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(ctx, egui::ViewportId::ROOT);
        let (send, receive) = std::sync::mpsc::channel();
        let mut receive = Some(receive);
        let _ = ctx.test_ui(
            RawInput {
                events: vec![shortcut(modifiers)],
                ..Default::default()
            },
            |ui| {
                viewer.picker.show(ui, false, false, |_| {
                    let receive = receive.take().unwrap();
                    std::future::poll_fn(move |_| match receive.try_recv() {
                        Ok(path) => Poll::Ready(Some(path)),
                        Err(_) => Poll::Pending,
                    })
                });
            },
        );
        (viewer, send)
    }

    #[test]
    fn chosen_folder_opens_a_shallow_gallery_in_the_saved_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.set_directory_sort(crate::Sort::Name).unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        for path in ["10.png", "2.png", "nested/1.png"] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, Some(store), Modifiers::COMMAND | Modifiers::SHIFT);
        selection.send(dir.path().into()).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 2);
        assert_eq!(session.image(0), dir.path().join("2.png"));
        assert_eq!(session.image(1), dir.path().join("10.png"));
    }

    fn opened_session(viewer: &crate::Viewer) -> &crate::session::Session {
        viewer.session.as_ref().unwrap().as_ref().unwrap()
    }

    fn finish_opening(ctx: &egui::Context, viewer: &mut crate::Viewer) {
        let mut frame = eframe::Frame::_new_kittest();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
            if let Some(session) = viewer.session.as_ref().unwrap()
                && viewer.opening.started_at().is_none()
                && !session.extending()
            {
                return;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn dropping_a_file_discards_a_late_folder_result() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, None, Modifiers::COMMAND | Modifiers::SHIFT);
        let dropped = PathBuf::from("newer.png");
        let _ = ctx.test_ui(
            RawInput {
                dropped_files: vec![crate::session::dropped(dropped.clone())],
                ..Default::default()
            },
            |ui| viewer.draw(ui, None),
        );
        let _ = selection.send("late-folder".into());
        finish_opening(&ctx, &mut viewer);
        assert_eq!(opened_session(&viewer).current(), dropped);
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
        assert_eq!(opened_session(&viewer).current(), dropped);
    }

    #[test]
    fn chosen_file_opens_without_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("chosen.png");
        std::fs::write(&image, []).unwrap();
        std::fs::write(dir.path().join("neighbor.png"), []).unwrap();
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Modifiers::COMMAND);
        selection.send(image.clone()).unwrap();
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
        let session = opened_session(&viewer);
        assert!(!viewer.gallery.visible);
        assert_eq!(session.current(), image);
        assert_eq!(session.len(), 1);
    }
}
