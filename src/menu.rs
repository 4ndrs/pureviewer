use crate::rotation::Turn;
use eframe::egui::{self, Context, Key};

#[derive(Default)]
pub struct Menu {
    position: Option<egui::Pos2>,
    selected: usize,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Rotate(Turn),
    Fit,
    Actual,
    Fullscreen,
    Background,
    Close,
}

impl Menu {
    pub fn show(&mut self, ctx: &Context) -> Option<Action> {
        let items = [
            (Action::Rotate(Turn::Left), "Rotate Left", "Shift+R"),
            (Action::Rotate(Turn::Right), "Rotate Right", "R"),
            (Action::Fit, "Fit to Window", "0"),
            (Action::Actual, "Actual Size", "1"),
            (Action::Fullscreen, "Fullscreen", "F"),
            (Action::Background, "Background", "▶"),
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
        let pos = self.position?;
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
            i.events.retain(|event| {
                matches!(
                    event,
                    egui::Event::PointerMoved(_) | egui::Event::PointerGone
                )
            });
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
                            for (n, (item, label, shortcut)) in items.into_iter().enumerate() {
                                if matches!(item, Action::Fit | Action::Background | Action::Close)
                                {
                                    ui.separator();
                                }
                                let selected = n == self.selected;
                                let button = if ui.available_width() < 130. {
                                    egui::Button::new(format!("{label} ({shortcut})")).wrap()
                                } else {
                                    egui::Button::new(label).shortcut_text(shortcut)
                                }
                                .selected(selected)
                                .min_size(egui::vec2(ui.available_width(), 22.));
                                let response = ui.add(button);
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
                action = menu.show(ctx);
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
                    menu.show(ctx);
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
            "Background",
            "Close",
        ] {
            assert!(visible.iter().any(|text| text == label), "{visible:?}");
        }
    }

    #[test]
    fn arrows_and_enter_choose_viewer_actions_without_passing_keys_to_image() {
        for (index, action) in [
            Action::Rotate(Turn::Left),
            Action::Rotate(Turn::Right),
            Action::Fit,
            Action::Actual,
            Action::Fullscreen,
            Action::Background,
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
                    assert_eq!(menu.show(ctx), None);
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
                    action = menu.show(ctx);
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
                        assert_eq!(menu.show(ctx), None);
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
}
