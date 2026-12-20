mod about;
use crate::{file_info::FileInfo, rotation::Turn};
use eframe::egui::{self, Context, Key};

#[derive(Default)]
pub struct Menu {
    position: Option<egui::Pos2>,
    selected: usize,
    about: Option<about::About>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Rotate(Turn),
    Fit,
    Actual,
    Fullscreen,
    Background,
    CopyFilePath,
    TogglePath,
    About,
    Close,
}

fn pointer_tracking(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::PointerMoved(_) | egui::Event::PointerGone
    )
}

impl Menu {
    pub fn open_about(&mut self, ctx: &Context) {
        self.about = Some(about::About::new(ctx));
        ctx.request_repaint();
    }
    pub fn show(
        &mut self,
        ctx: &Context,
        file_info: Option<&FileInfo<'_>>,
        show_file_path: bool,
    ) -> Option<Action> {
        if let Some(about) = &self.about {
            if !about.show(ctx) {
                self.about = None;
                ctx.request_repaint();
            }
            ctx.input_mut(|i| i.events.retain(pointer_tracking));
            return None;
        }
        let items = [
            (Action::Rotate(Turn::Left), "Rotate Left", "Shift+R"),
            (Action::Rotate(Turn::Right), "Rotate Right", "R"),
            (Action::Fit, "Fit to Window", "0"),
            (Action::Actual, "Actual Size", "1"),
            (Action::Fullscreen, "Fullscreen", "F"),
            (Action::CopyFilePath, "Copy File Path", ""),
            (Action::Background, "Background", "▶"),
            (Action::TogglePath, "Show File Path", "P"),
            (Action::About, "About PureViewer", ""),
            (
                Action::Close,
                "Close",
                if cfg!(target_os = "macos") {
                    "Q / ⌘Q"
                } else {
                    "Q"
                },
            ),
        ];
        if let Some(pos) = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    pos,
                    ..
                } => Some(*pos),
                _ => None,
            })
        }) {
            self.position = Some(pos);
            self.selected = 0;
        }
        let Some(pos) = self.position else {
            return (!ctx.wants_keyboard_input()
                && !egui::Popup::is_any_open(ctx)
                && ctx.memory(|m| m.top_modal_layer().is_none())
                && ctx.input(|i| {
                    i.events.iter().any(|e| {
                        matches!(e, egui::Event::Key {
                        key: Key::P, pressed: true, repeat: false, modifiers, ..
                    } if modifiers.is_none())
                    })
                }))
            .then_some(Action::TogglePath);
        };
        let mut action = None;
        let mut moved = false;
        let mut dismiss = ctx.input(|i| !i.focused || i.key_pressed(Key::Escape));
        // The viewer reads raw events after this, including on the dismissal frame.
        ctx.input_mut(|i| {
            for event in &i.events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = event
                {
                    match key {
                        Key::ArrowUp => {
                            self.selected = (self.selected + items.len() - 1) % items.len()
                        }
                        Key::ArrowDown => self.selected = (self.selected + 1) % items.len(),
                        Key::Enter => {
                            action = Some(items[self.selected].0);
                            break;
                        }
                        _ => continue,
                    }
                    moved = true;
                }
            }
            // Opening cancels pan. Keep tracking the next zoom anchor without
            // passing through the press that dismissed the menu.
            i.events.retain(pointer_tracking);
        });
        let size = (ctx.content_rect().size() - egui::Vec2::splat(16.)).max(egui::Vec2::splat(1.));
        let area = egui::Area::new("viewer menu".into())
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(size.x.min(172.));
                    // Area remembers its previous size, even after the window grows.
                    ui.set_max_height(size.y);
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(1.)
                        .show(ui, |ui| {
                            if let Some(info) = file_info {
                                info.show_header(ui);
                            }
                            for (n, (item, label, shortcut)) in items.into_iter().enumerate() {
                                if matches!(
                                    item,
                                    Action::Fit
                                        | Action::CopyFilePath
                                        | Action::Background
                                        | Action::TogglePath
                                        | Action::About
                                        | Action::Close
                                ) {
                                    ui.separator();
                                }
                                if item == Action::TogglePath {
                                    ui.strong("Options");
                                }
                                let selected = n == self.selected;
                                let size = egui::vec2(ui.available_width(), 22.);
                                let response = if item == Action::TogglePath {
                                    let mut checked = show_file_path;
                                    let selected_fill = if selected {
                                        ui.visuals().selection.bg_fill
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    let row =
                                        egui::Frame::new().fill(selected_fill).show(ui, |ui| {
                                            ui.add_sized(
                                                size,
                                                egui::Checkbox::new(&mut checked, label),
                                            )
                                            .on_hover_text("P")
                                        });
                                    row.inner
                                } else {
                                    let button = if shortcut.is_empty() {
                                        egui::Button::new(label).wrap()
                                    } else if ui.available_width() < 130. {
                                        egui::Button::new(format!("{label} ({shortcut})")).wrap()
                                    } else {
                                        egui::Button::new(label).shortcut_text(shortcut)
                                    };
                                    ui.add(button.selected(selected).min_size(size))
                                };
                                if response.hovered()
                                    && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                                {
                                    self.selected = n;
                                }
                                if moved && selected {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    action = Some(item);
                                }
                            }
                        });
                });
            });
        dismiss |= ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if dismiss {
            action = None;
        }
        if dismiss || action.is_some() {
            self.position = None;
            ctx.request_repaint();
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

    fn frame(ctx: &Context, menu: &mut Menu, event: Event) -> Option<Action> {
        let mut action = None;
        let _ = ctx.run(
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                action = menu.show(ctx, None, false);
                assert!(ctx.input(|i| i.events.is_empty()));
            },
        );
        action
    }

    fn open() -> Event {
        Event::PointerButton {
            pos: pos2(100., 100.),
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }
    }
    fn press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn reopening_after_enlarging_shows_all_actions_without_scrolling() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let mut draw = |size, events| {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    menu.show(ctx, None, false);
                },
            );
            output
                .shapes
                .into_iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = shape.shape
                        && shape.clip_rect.contains_rect(text.visual_bounding_rect())
                    {
                        Some(text.galley.text().to_owned())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let small = egui::vec2(240., 80.);
        let large = egui::vec2(1437., 975.);
        let click = |size: egui::Vec2| Event::PointerButton {
            pos: (size * 0.5).to_pos2(),
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        draw(small, vec![click(small)]);
        draw(small, vec![]);
        assert!(!draw(small, vec![]).contains(&"Close".into()));
        draw(small, vec![press(Key::ArrowUp)]);
        draw(small, vec![press(Key::Escape)]);
        draw(large, vec![]);
        draw(large, vec![click(large)]);
        draw(large, vec![]);
        let visible = draw(large, vec![]);
        for label in [
            "Rotate Left",
            "Rotate Right",
            "Fit to Window",
            "Actual Size",
            "Fullscreen",
            "Copy File Path",
            "Background",
            "Show File Path",
            "About PureViewer",
            "Close",
        ] {
            assert!(visible.iter().any(|text| text == label), "{visible:?}");
        }
    }

    #[test]
    fn plain_p_toggles_the_path_and_menu_keeps_the_shortcut_to_itself() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let shortcut = |menu: &mut Menu, event: Event| {
            let mut action = None;
            let _ = ctx.run(
                RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| action = menu.show(ctx, None, false),
            );
            action
        };
        assert_eq!(shortcut(&mut menu, press(Key::P)), Some(Action::TogglePath));
        let mut repeated = press(Key::P);
        if let Event::Key { repeat, .. } = &mut repeated {
            *repeat = true;
        }
        assert_eq!(shortcut(&mut menu, repeated), None);
        frame(&ctx, &mut menu, open());
        assert_eq!(shortcut(&mut menu, press(Key::P)), None);
    }

    #[test]
    fn arrows_and_enter_choose_viewer_actions_without_passing_keys_to_image() {
        for (index, action) in [
            Action::Rotate(Turn::Left),
            Action::Rotate(Turn::Right),
            Action::Fit,
            Action::Actual,
            Action::Fullscreen,
            Action::CopyFilePath,
            Action::Background,
            Action::TogglePath,
            Action::About,
            Action::Close,
        ]
        .into_iter()
        .enumerate()
        {
            let ctx = Context::default();
            let mut menu = Menu::default();
            assert_eq!(frame(&ctx, &mut menu, open()), None);
            for _ in 0..index {
                assert_eq!(frame(&ctx, &mut menu, press(Key::ArrowDown)), None);
            }
            assert_eq!(frame(&ctx, &mut menu, press(Key::Enter)), Some(action));
        }
    }
    #[test]
    fn dismissal_absorbs_escape_or_outside_press_and_returns_input_to_image() {
        for event in [
            press(Key::Escape),
            Event::PointerButton {
                pos: pos2(5., 5.),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            frame(&ctx, &mut menu, open());
            assert_eq!(frame(&ctx, &mut menu, event), None);
            let _ = ctx.run(
                RawInput {
                    events: vec![press(Key::ArrowRight)],
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(menu.show(ctx, None, false), None);
                    assert!(ctx.input(|i| i.key_pressed(Key::ArrowRight)));
                },
            );
        }
    }
    #[test]
    fn click_first_item_in_small_window_after_opening_near_corner() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        let pos = pos2(45., 15.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut action = None;
        for event in [
            open(),
            Event::PointerButton {
                pos: pos2(100., 100.),
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::PointerMoved(pos),
            button(true),
            button(false),
        ] {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_max(pos2(0., 0.), pos2(190., 110.))),
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    action = menu.show(ctx, None, false);
                },
            );
        }
        assert_eq!(action, Some(Action::Rotate(Turn::Left)));
    }

    #[test]
    fn wheel_after_dismissal_uses_latest_pointer_or_center_if_gone() {
        use egui::{Rect, vec2};
        let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 300.));
        let cursor = pos2(350., 225.);
        for gone in [false, true] {
            let ctx = Context::default();
            let mut menu = Menu::default();
            let mut view = crate::view::View::default();
            let mut frame = |event| {
                let mut target = Rect::NOTHING;
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(window),
                        events: vec![event],
                        ..Default::default()
                    },
                    |ctx| {
                        assert_eq!(menu.show(ctx, None, false), None);
                        target =
                            ctx.input(|i| view.update(vec2(800., 600.), window, 1., &i.events));
                    },
                );
                target
            };
            frame(Event::PointerMoved(pos2(100., 100.)));
            let before = frame(press(Key::Num1));
            frame(open());
            assert_eq!(frame(Event::PointerMoved(cursor)), before);
            if gone {
                frame(Event::PointerGone);
                assert_eq!(frame(press(Key::Escape)), before);
            } else {
                assert_eq!(
                    frame(Event::PointerButton {
                        pos: cursor,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE
                    }),
                    before
                );
            }
            let after = frame(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                modifiers: Modifiers::NONE,
            });
            let anchor = if gone { window.center() } else { cursor };
            assert!(after.width() > before.width());
            assert_eq!(after.min + (anchor - before.min) * 1.25, anchor);
        }
    }

    #[test]
    fn about_shows_credits_copies_contact_and_opens_project_links() {
        let ctx = Context::default();
        let mut menu = Menu::default();
        menu.open_about(&ctx);
        let mut draw = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520., 560.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(menu.show(ctx, None, false), None);
                    assert!(
                        ctx.input(|i| i.events.iter().all(|e| matches!(e, Event::PointerMoved(_))))
                    );
                },
            )
        };
        draw(vec![]);
        draw(vec![press(Key::R)]);
        let output = draw(vec![]);
        let text = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.text() == label
                            && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
                    {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        text("PureViewer");
        text(&format!("Version {}", env!("CARGO_PKG_VERSION")));
        text("A fast, lightweight image viewer.");
        text("Developed by");
        text("Andres Eloy Rivera Garcia");
        let mut click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(vec![Event::PointerMoved(pos), button(true)]);
            draw(vec![button(false)]).platform_output.commands
        };
        assert!(
            click(text("me@4ndrs.dev"))
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "me@4ndrs.dev"))
        );
        for (label, url) in [
            (
                "PureViewer contributors",
                "https://github.com/4ndrs/pureviewer/graphs/contributors",
            ),
            ("GitHub", "https://github.com/4ndrs/pureviewer"),
            (
                "Report an issue",
                "https://github.com/4ndrs/pureviewer/issues/new/choose",
            ),
            (
                "GPL-3.0-or-later",
                "https://www.gnu.org/licenses/gpl-3.0.html",
            ),
        ] {
            assert!(
                click(text(label)).iter().any(|command| {
                    matches!(command, egui::OutputCommand::OpenUrl(link) if link.url == url)
                }),
                "{label}"
            );
        }
        click(text("Close"));
        let _ = ctx.run(
            RawInput {
                events: vec![press(Key::ArrowRight)],
                ..Default::default()
            },
            |ctx| {
                menu.show(ctx, None, false);
                assert!(ctx.input(|i| i.key_pressed(Key::ArrowRight)));
            },
        );
    }
}
