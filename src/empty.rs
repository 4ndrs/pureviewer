use crate::Depth;
use eframe::egui::{self, emath::GuiRounding};
use std::{
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Poll, Waker},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    File,
    Folder(Depth),
}

impl Action {
    fn paths(self, paths: Vec<PathBuf>) -> Option<crate::OpenPaths> {
        // rfd can split blank Zenity output into one empty path.
        let mut paths = paths
            .into_iter()
            .filter(|path| !path.as_os_str().is_empty());
        let depth = match self {
            Self::File => Depth::Shallow,
            Self::Folder(depth) => depth,
        };
        Some(
            crate::OpenPaths::new(paths.next()?, paths.collect(), depth)
                .for_gallery(matches!(self, Self::Folder(_))),
        )
    }

    pub async fn pick(self, dialog: rfd::AsyncFileDialog) -> Option<Vec<PathBuf>> {
        let selected = match self {
            Self::File => dialog.pick_files().await,
            Self::Folder(_) => dialog.pick_folders().await,
        };
        selected.map(|files| {
            files
                .into_iter()
                .map(|file| file.path().to_owned())
                .collect()
        })
    }
}

type Dialog = Pin<Box<dyn Future<Output = Option<Vec<PathBuf>>> + Send>>;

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
        menu: &mut crate::menu::Menu,
        menu_active: bool,
        tiled: bool,
        pick: impl FnOnce(Action) -> F,
    ) -> Option<crate::OpenPaths>
    where
        F: Future<Output = Option<Vec<PathBuf>>> + Send + 'static,
    {
        let request = prompt(ui, menu, menu_active, tiled, &mut self.prompt_bounds);
        self.update(ui.ctx(), request, pick)
    }

    pub fn update<F>(
        &mut self,
        ctx: &egui::Context,
        request: Option<Action>,
        pick: impl FnOnce(Action) -> F,
    ) -> Option<crate::OpenPaths>
    where
        F: Future<Output = Option<Vec<PathBuf>>> + Send + 'static,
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
            Poll::Ready(paths) => {
                self.pending = None;
                self.action.take()?.paths(paths?)
            }
        }
    }
}

fn prompt(
    ui: &mut egui::Ui,
    menu: &mut crate::menu::Menu,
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
            let scale = (bounds.width() / 236.).min(bounds.height() / 112.).min(1.);
            let center = bounds.center();
            let prompt = egui::Rect::from_center_size(center, egui::vec2(236., 112.) * scale);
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
            let muted = if response.hovered() {
                ui.visuals().strong_text_color()
            } else {
                ui.visuals().weak_text_color()
            };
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
            let controls = painter.text(
                center + egui::vec2(0., 4.) * scale,
                egui::Align2::CENTER_CENTER,
                "Drop images or folders",
                egui::FontId::proportional(18. * scale),
                ui.visuals().strong_text_color(),
            );
            let density = ui.ctx().pixels_per_point();
            let row = egui::Rect::from_min_size(
                egui::pos2(prompt.left(), center.y + 22. * scale),
                egui::vec2(prompt.width(), 32. * scale),
            )
            .round_to_pixels(density);
            let file = row
                .with_max_x(row.left() + 91. * scale)
                .round_to_pixels(density);
            let arrow = row
                .with_min_x(row.right() - 25. * scale)
                .round_to_pixels(density);
            // Keep at least one physical pixel between the two hit targets.
            let divider = scale.round_to_pixels(density).max(1. / density);
            let folder = row
                .with_min_x(file.right() + 8. * scale)
                .with_max_x(arrow.left() - divider)
                .round_to_pixels(density);
            let round = egui::CornerRadius::same((6. * scale).round() as u8);
            for (action, label, rect, corners) in [
                (Some(Action::File), "Open File", file, round),
                (
                    Some(Action::Folder(Depth::Shallow)),
                    "Open Folder",
                    folder,
                    egui::CornerRadius {
                        ne: 0,
                        se: 0,
                        ..round
                    },
                ),
                (
                    None,
                    "Folder options",
                    arrow,
                    egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ..round
                    },
                ),
            ] {
                let response =
                    ui.interact(rect, ui.make_persistent_id(label), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label)
                });
                let visuals = ui.style().interact(&response);
                painter.rect(
                    rect,
                    corners,
                    visuals.weak_bg_fill,
                    visuals.bg_stroke,
                    egui::StrokeKind::Inside,
                );
                let color = visuals.text_color();
                if action.is_some() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(15. * scale),
                        color,
                    );
                } else {
                    let middle = rect.center();
                    painter.add(egui::Shape::line(
                        vec![
                            middle + egui::vec2(-4., -2.) * scale,
                            middle + egui::vec2(0., 2.) * scale,
                            middle + egui::vec2(4., -2.) * scale,
                        ],
                        egui::Stroke::new(1.5 * scale, color),
                    ));
                    response.clone().on_hover_text(label);
                }
                if response.clicked() && !menu_active {
                    if action.is_none() {
                        menu.folder_options(ui.ctx(), true);
                    }
                    open = action;
                }
            }
            *layout = Some(PromptBounds {
                bottom: bounds.bottom(),
                controls: controls.union(row),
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

    fn chevron(frame: &crate::test_ui::TestOutput) -> Rect {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Path(path) if path.points.len() == 3 => {
                    let p = &path.points;
                    assert!(p[0].x < p[1].x && p[1].x < p[2].x);
                    assert!(p[0].y == p[2].y && p[1].y > p[0].y);
                    Some(path.visual_bounding_rect())
                }
                _ => None,
            })
            .expect("downward chevron")
    }

    #[test]
    fn split_folder_control_keeps_a_single_row_at_retina_and_narrow_sizes() {
        for density in [2., 1.] {
            for size in [vec2(512., 300.), vec2(160., 220.), vec2(320., 64.)] {
                let ctx = egui::Context::default();
                ctx.plugin_or_default::<crate::fonts::Fallback>();
                let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut input = RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let output = ctx.test_ui(input, |ui| {
                    Picker::default().show(ui, &mut Default::default(), false, false, |_| {
                        std::future::ready(None)
                    });
                });
                assert_eq!(output.pixels_per_point, density);
                let buttons: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.rect.top() > screen.center().y => Some(r),
                        _ => None,
                    })
                    .collect();
                let [file, folder, arrow] = buttons.as_slice() else {
                    panic!("missing button frames")
                };
                for (button, label) in [(file, "Open File"), (folder, "Open Folder")] {
                    let text = output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                            _ => None,
                        })
                        .unwrap();
                    assert_eq!(text.galley.rows.len(), 1, "{label} at {density}x {size:?}");
                    assert!(ctx.fonts_mut(|f| {
                        f.has_glyphs(&text.galley.job.sections[0].format.font_id, label)
                    }));
                    assert!(button.rect.contains_rect(text.visual_bounding_rect()));
                    assert!(
                        (text.pos.y + text.galley.size().y / 2. - button.rect.center().y).abs()
                            <= 1.
                    );
                }
                for button in [file, folder, arrow] {
                    assert!(screen.contains_rect(button.rect));
                    assert_eq!(button.rect.y_range(), file.rect.y_range());
                }
                assert!(arrow.rect.left() - folder.rect.right() >= 1. / density);
                assert_eq!(folder.corner_radius.ne, 0);
                assert_eq!(folder.corner_radius.se, 0);
                assert_eq!(arrow.corner_radius.nw, 0);
                assert_eq!(arrow.corner_radius.sw, 0);
                assert!(folder.corner_radius.nw > 0 && arrow.corner_radius.ne > 0);
                if size.x == 512. {
                    assert_eq!(file.rect.size(), vec2(91., 32.));
                    assert_eq!(folder.rect.size(), vec2(111., 32.));
                    assert_eq!(arrow.rect.size(), vec2(25., 32.));
                    assert_eq!(folder.rect.left() - file.rect.right(), 8.);
                    assert_eq!(arrow.rect.left() - folder.rect.right(), 1.);
                }
                assert!(arrow.rect.contains_rect(chevron(&output)));
                assert!(arrow.rect.center().distance(chevron(&output).center()) < 1.);
            }
        }
    }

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
                Picker::default().show(ui, &mut Default::default(), false, false, |_| {
                    std::future::ready(None)
                });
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

    #[test]
    fn narrow_prompt_arrow_opens_presets_and_escape_returns_to_prompt() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut viewer = crate::ViewerConfig {
            store: None,
            budget: crate::memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(&ctx, egui::ViewportId::ROOT);
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 240.));
        let mut draw = |events| {
            ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| viewer.draw(ui, None),
            )
        };
        let label = |frame: &crate::test_ui::TestOutput, name: &str| {
            frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect()),
                _ => None,
            })
        };
        let frame = draw(vec![]);
        assert!(
            frame
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Folder options"))
        );
        let arrow = chevron(&frame);
        assert!(screen.contains_rect(arrow));
        assert!(arrow.left() > label(&frame, "Open Folder").unwrap().right());
        let pos = arrow.center();
        for pressed in [true, false] {
            draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        draw(vec![]);
        let options = draw(vec![]);
        for name in [
            "This folder only",
            "All subfolders",
            "One level down",
            "Two levels down",
            "Custom depth…",
        ] {
            assert!(screen.contains_rect(label(&options, name).unwrap()));
        }
        draw(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(label(&draw(vec![]), "This folder only").is_none());
        assert!(!viewer.picker.is_open());
    }

    #[test]
    fn tab_reaches_the_arrow_and_keyboard_selection_requests_two_levels_down() {
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let mut menu = crate::menu::Menu::default();
        let mut requests = Vec::new();
        for key in [
            None,
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Enter),
            None,
            None,
            Some(Key::ArrowUp),
            Some(Key::ArrowUp),
            Some(Key::Enter),
        ] {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| Event::Key {
                        key,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                        physical_key: None,
                    })
                })
                .collect();
            ctx.test_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let active = menu.is_open();
                    if let Some(crate::menu::Action::Pick(action)) = menu.show(ui.ctx(), false) {
                        requests.push(action);
                    }
                    picker.show(ui, &mut menu, active, false, |action| {
                        requests.push(action);
                        std::future::ready(None)
                    });
                },
            );
        }
        assert_eq!(requests, [Action::Folder(Depth::Limited(3))]);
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
                        picker.show(ui, &mut Default::default(), false, false, |action| {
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
            [
                Action::File,
                Action::Folder(Depth::Shallow),
                Action::File,
                Action::Folder(Depth::Shallow)
            ]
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
                    path = picker.show(ui, &mut Default::default(), false, false, |_| {
                        calls += 1;
                        let mut pending = calls == 1;
                        let selected = calls == 2;
                        std::future::poll_fn(move |cx| {
                            if std::mem::take(&mut pending) {
                                cx.waker().wake_by_ref();
                                return std::task::Poll::Pending;
                            }
                            std::task::Poll::Ready(
                                selected.then(|| vec![PathBuf::from("chosen.png")]),
                            )
                        })
                    });
                },
            );
        }
        assert_eq!(calls, 2);
        assert_eq!(
            path,
            Some(crate::OpenPaths::new(
                "chosen.png".into(),
                vec![],
                Depth::Shallow
            ))
        );
    }

    fn waiting_viewer(
        ctx: &egui::Context,
        store: Option<pureviewer::preferences::Store>,
        request: Action,
    ) -> (crate::Viewer, std::sync::mpsc::Sender<Vec<PathBuf>>) {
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
    fn picked_folders_share_one_gallery_and_depth_in_picker_order() {
        let dir = tempfile::tempdir().unwrap();
        let roots = ["z", "a"].map(|name| dir.path().join(name));
        for root in &roots {
            std::fs::create_dir_all(root.join("b/c/d/e")).unwrap();
            for level in ["", "b", "b/c", "b/c/d", "b/c/d/e"] {
                std::fs::write(root.join(level).join("photo.png"), []).unwrap();
            }
        }
        for (depth, count) in [
            (Depth::Shallow, 1),
            (Depth::Limited(2), 2),
            (Depth::Limited(3), 3),
            (Depth::Limited(4), 4),
            (Depth::Recursive, 5),
        ] {
            let ctx = egui::Context::default();
            let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
            store.set_directory_sort(crate::Sort::Name).unwrap();
            let (mut viewer, selection) = waiting_viewer(&ctx, Some(store), Action::Folder(depth));
            if count > 1 {
                viewer.session = Ok(Some(crate::session::Session::single_file(
                    "original.png".into(),
                )));
            }
            selection.send(roots.to_vec()).unwrap();
            finish_opening(&ctx, &mut viewer);
            let session = opened_session(&viewer);
            assert!(viewer.gallery.visible);
            assert_eq!(session.sort(), crate::Sort::Original);
            assert_eq!(session.len(), count * 2);
            for (i, root) in roots.iter().enumerate() {
                assert!(
                    (0..count).all(|offset| session.image(i * count + offset).starts_with(root))
                );
            }
        }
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
            waiting_viewer(&ctx, Some(store), Action::Folder(Depth::Shallow));
        selection.send(vec![dir.path().into()]).unwrap();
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
        let (mut viewer, selection) =
            waiting_viewer(&ctx, Some(store), Action::Folder(Depth::Recursive));
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        selection.send(vec![dir.path().into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 504);
        assert_eq!(session.image(0), dir.path().join("nested/deep/2.png"));
        assert_eq!(session.image(1), dir.path().join("10.png"));
    }

    #[test]
    fn one_level_down_replaces_the_collection_and_stops_before_grandchildren() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("child/grandchild")).unwrap();
        for path in [
            "root.png",
            "child/included.png",
            "child/grandchild/excluded.png",
        ] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::Folder(Depth::Limited(2)));
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        selection.send(vec![dir.path().into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.len(), 2);
        assert!((0..2).any(|i| session.image(i) == dir.path().join("child/included.png")));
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
        for request in [
            Action::Folder(Depth::Shallow),
            Action::Folder(Depth::Recursive),
            Action::Folder(Depth::Limited(3)),
        ] {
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
            selection
                .send(vec!["late-folder".into(), "another-folder".into()])
                .unwrap();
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
        selection
            .send(vec!["late.png".into(), "later.png".into()])
            .unwrap();
        ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
        assert!(!viewer.picker.is_open());
        assert!(matches!(viewer.session, Ok(None)));
        assert!(viewer.opening.started_at().is_none());
    }

    #[test]
    fn closing_the_window_discards_a_recursive_picker_reply() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::Folder(Depth::Recursive));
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
        selection
            .send(vec!["late-folder".into(), "another-folder".into()])
            .unwrap();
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
                let choice = picker.update(ctx, None, |_| {
                    std::future::ready(Some(vec!["late.png".into(), "later.png".into()]))
                });
                assert_eq!(choice, None);
            },
        );
    }

    #[test]
    fn collection_shortcuts_request_once_and_respect_text_focus() {
        for (modifiers, expected) in [
            (Modifiers::COMMAND, Action::File),
            (
                Modifiers::COMMAND | Modifiers::SHIFT,
                Action::Folder(Depth::Shallow),
            ),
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
    fn cancelled_or_empty_replies_keep_the_gallery_and_its_current_image() {
        for (request, reply) in [
            (Action::File, None),
            (Action::File, Some(vec![])),
            (Action::File, Some(vec![PathBuf::new()])),
            (Action::Folder(Depth::Shallow), None),
            (Action::Folder(Depth::Recursive), None),
            (Action::Folder(Depth::Limited(3)), None),
            (Action::Folder(Depth::Limited(4)), Some(vec![])),
            (Action::Folder(Depth::Shallow), Some(vec![PathBuf::new()])),
        ] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, request);
            viewer.session = Ok(Some(crate::session::Session::single_file(
                "original.png".into(),
            )));
            viewer.gallery.visible = true;
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
            assert!(viewer.gallery.visible);
            if let Some(paths) = reply {
                selection.send(paths).unwrap();
            }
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
        selection.send(vec!["chosen.png".into()]).unwrap();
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
        selection.send(vec!["chosen.png".into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("chosen.png")
        );
        assert!(!viewer.gallery.visible);
    }

    #[test]
    fn picked_files_open_in_image_view_and_navigate_in_returned_order() {
        for loaded in [false, true] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
            if loaded {
                viewer.session = Ok(Some(crate::session::Session::single_file(
                    "original.png".into(),
                )));
                viewer.gallery.visible = true;
            }
            selection
                .send(vec!["z.png".into(), "a.png".into(), "b.png".into()])
                .unwrap();
            finish_opening(&ctx, &mut viewer);
            assert!(!viewer.gallery.visible);
            assert_eq!(opened_session(&viewer).len(), 3);
            assert_eq!(
                opened_session(&viewer).current(),
                std::path::Path::new("z.png")
            );
            for next in ["a.png", "b.png"] {
                let input = RawInput {
                    events: vec![Event::Key {
                        key: Key::ArrowRight,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                ctx.test_ui(input, |ui| viewer.draw(ui, None));
                assert_eq!(
                    opened_session(&viewer).current(),
                    std::path::Path::new(next)
                );
            }
        }
    }

    #[test]
    fn chosen_file_opens_without_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("chosen.png");
        std::fs::write(&image, []).unwrap();
        std::fs::write(dir.path().join("neighbor.png"), []).unwrap();
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        selection.send(vec![image.clone()]).unwrap();
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
        let session = opened_session(&viewer);
        assert!(!viewer.gallery.visible);
        assert_eq!(session.current(), image);
        assert_eq!(session.len(), 1);
    }
}
