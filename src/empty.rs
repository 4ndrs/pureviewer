use eframe::egui;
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
    RecursiveFolder,
}

impl Action {
    pub fn paths(self, path: PathBuf) -> crate::OpenPaths {
        let depth = match self {
            Self::File | Self::Folder => crate::Depth::Shallow,
            Self::RecursiveFolder => crate::Depth::Recursive,
        };
        crate::OpenPaths::new(path, vec![], depth)
    }

    pub async fn pick(self, dialog: rfd::AsyncFileDialog) -> Option<PathBuf> {
        let selected = match self {
            Self::File => dialog.pick_file().await,
            Self::Folder | Self::RecursiveFolder => dialog.pick_folder().await,
        };
        selected.map(|file| file.path().to_owned())
    }
}

type Dialog = Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>;

pub struct PromptBounds {
    pub bottom: f32,
    pub controls: egui::Rect,
}

#[derive(Default)]
pub struct Picker {
    pending: Option<Dialog>,
    pub prompt_bounds: Option<PromptBounds>,
    action: Option<Action>,
    superseded_frame: Option<u64>,
}

impl Picker {
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    // A native sheet may outlive a drop. Drain it before accepting another request.
    pub fn supersede(&mut self, ctx: &egui::Context) {
        self.superseded_frame = Some(ctx.cumulative_frame_nr());
        self.action = None;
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
        let request = prompt(ui, menu_active, tiled, &mut self.prompt_bounds);
        self.update(ui.ctx(), request, pick)
    }

    pub fn update<F>(
        &mut self,
        ctx: &egui::Context,
        request: Option<Action>,
        pick: impl FnOnce(Action) -> F,
    ) -> Option<(Action, PathBuf)>
    where
        F: Future<Output = Option<PathBuf>> + Send + 'static,
    {
        if self.pending.is_none()
            && self.superseded_frame != Some(ctx.cumulative_frame_nr())
            && let Some(action) = request.or_else(|| crate::menu::open_shortcut(ctx))
        {
            self.action = Some(action);
            self.pending = Some(Box::pin(pick(action)));
        }
        let pending = self.pending.as_mut()?;
        let waker = Waker::from(Arc::new(crate::window::Repaint::current(ctx)));
        match pending
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
        {
            Poll::Pending => None,
            Poll::Ready(path) => {
                self.pending = None;
                self.action.take().zip(path)
            }
        }
    }
}

fn prompt(
    ui: &mut egui::Ui,
    menu_active: bool,
    tiled: bool,
    layout: &mut Option<PromptBounds>,
) -> Option<Action> {
    let mut open = None;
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
            let mut controls = painter.text(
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
                controls = controls.union(rect);
                let button = egui::Button::new(egui::RichText::new(label).size(15. * scale));
                if ui.put(rect, button).clicked() && !menu_active {
                    open = Some(action);
                }
            }
            *layout = Some(PromptBounds {
                bottom: bounds.bottom(),
                controls,
            });
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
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
        let mut release = shortcut(Modifiers::COMMAND);
        if let Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        send(release);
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
        request: Action,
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
        let _ = ctx.test_pass(Default::default(), |ctx| {
            viewer.picker.update(ctx, Some(request), |_| {
                let receive = receive.take().unwrap();
                std::future::poll_fn(move |_| match receive.try_recv() {
                    Ok(path) => Poll::Ready(Some(path)),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Poll::Ready(None),
                    Err(std::sync::mpsc::TryRecvError::Empty) => Poll::Pending,
                })
            });
        });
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
        let (mut viewer, selection) = waiting_viewer(&ctx, Some(store), Action::Folder);
        selection.send(dir.path().into()).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 2);
        assert_eq!(session.image(0), dir.path().join("2.png"));
        assert_eq!(session.image(1), dir.path().join("10.png"));
    }

    #[test]
    fn recursive_picker_replaces_the_collection_with_a_sorted_nested_gallery() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.set_directory_sort(crate::Sort::Name).unwrap();
        std::fs::create_dir_all(dir.path().join("nested/deep")).unwrap();
        for path in ["10.png", "nested/deep/2.png", "nested/.hidden.png"] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        for n in 11..=512 {
            std::fs::write(dir.path().join(format!("nested/{n}.png")), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, Some(store), Action::RecursiveFolder);
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        selection.send(dir.path().into()).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 504);
        assert_eq!(session.image(0), dir.path().join("nested/deep/2.png"));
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
        for request in [Action::Folder, Action::RecursiveFolder] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, request);
            let dropped = PathBuf::from("newer.png");
            let _ = ctx.test_ui(
                RawInput {
                    dropped_files: vec![crate::session::dropped(dropped.clone())],
                    ..Default::default()
                },
                |ui| viewer.draw(ui, None),
            );
            assert!(
                viewer.picker.is_open(),
                "a second dialog must wait until the first closes"
            );
            selection.send("late-folder".into()).unwrap();
            finish_opening(&ctx, &mut viewer);
            assert_eq!(opened_session(&viewer).current(), dropped);
            let mut frame = eframe::Frame::_new_kittest();
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
            assert_eq!(opened_session(&viewer).current(), dropped);
        }
    }

    #[test]
    fn new_tab_discards_a_late_picker_reply() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        let mut new_tab = shortcut(Modifiers::COMMAND);
        if let Event::Key { key, .. } = &mut new_tab {
            *key = Key::T;
        }
        ctx.test_ui(
            RawInput {
                events: vec![new_tab],
                ..Default::default()
            },
            |ui| viewer.draw(ui, None),
        );
        selection.send("late.png".into()).unwrap();
        ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
        assert!(!viewer.picker.is_open());
        assert!(matches!(viewer.session, Ok(None)));
    }

    #[test]
    fn closing_the_window_discards_a_recursive_picker_reply() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::RecursiveFolder);
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        selection.send("late-folder".into()).unwrap();
        let _ = ctx.test_ui(input, |ui| viewer.draw(ui, None));
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("original.png")
        );
    }

    #[test]
    fn a_drop_or_close_supersedes_even_a_shortcut_in_the_same_frame() {
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let _ = ctx.test_pass(
            RawInput {
                events: vec![shortcut(Modifiers::COMMAND)],
                ..Default::default()
            },
            |ctx| {
                picker.supersede(ctx);
                let choice =
                    picker.update(ctx, None, |_| std::future::ready(Some("late.png".into())));
                assert_eq!(choice, None);
            },
        );
    }

    #[test]
    fn collection_shortcuts_request_once_and_respect_text_focus() {
        for (modifiers, expected) in [
            (Modifiers::COMMAND, Action::File),
            (Modifiers::COMMAND | Modifiers::SHIFT, Action::Folder),
        ] {
            let ctx = egui::Context::default();
            let mut picker = Picker::default();
            let mut requests = Vec::new();
            let mut release = shortcut(modifiers);
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            for focused in [true, false, false] {
                let _ = ctx.test_pass(
                    RawInput {
                        events: if focused {
                            vec![shortcut(modifiers), release.clone()]
                        } else {
                            vec![shortcut(modifiers)]
                        },
                        ..Default::default()
                    },
                    |ctx| {
                        let field = egui::Id::unique("text");
                        ctx.memory_mut(|m| {
                            if focused {
                                m.request_focus(field)
                            } else {
                                m.surrender_focus(field)
                            }
                        });
                        assert_eq!(
                            picker.update(ctx, None, |action| {
                                requests.push(action);
                                std::future::ready(None)
                            }),
                            None
                        );
                    },
                );
                assert_eq!(requests.len(), usize::from(!focused));
            }
            assert_eq!(requests, [expected]);
        }
    }

    #[test]
    fn cancelling_a_folder_picker_keeps_the_gallery_and_its_current_image() {
        for request in [Action::Folder, Action::RecursiveFolder] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, request);
            viewer.session = Ok(Some(crate::session::Session::single_file(
                "original.png".into(),
            )));
            viewer.gallery.visible = true;
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
            assert!(viewer.gallery.visible);
            drop(selection);
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
            assert!(!viewer.picker.is_open());
            assert!(viewer.gallery.visible);
            assert_eq!(
                opened_session(&viewer).current(),
                std::path::Path::new("original.png")
            );
        }
    }

    #[test]
    fn a_picker_can_replace_an_empty_folder_error() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        let dir = tempfile::tempdir().unwrap();
        viewer.session = crate::session::Session::open(dir.path().into()).map(Some);
        assert!(viewer.session.is_err());
        selection.send("chosen.png".into()).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("chosen.png")
        );
    }

    #[test]
    fn choosing_a_file_replaces_the_gallery_in_the_same_window() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        viewer.gallery.visible = true;
        selection.send("chosen.png".into()).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("chosen.png")
        );
        assert!(!viewer.gallery.visible);
    }

    #[test]
    fn chosen_file_opens_without_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("chosen.png");
        std::fs::write(&image, []).unwrap();
        std::fs::write(dir.path().join("neighbor.png"), []).unwrap();
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        selection.send(image.clone()).unwrap();
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
        let session = opened_session(&viewer);
        assert!(!viewer.gallery.visible);
        assert_eq!(session.current(), image);
        assert_eq!(session.len(), 1);
    }
}
