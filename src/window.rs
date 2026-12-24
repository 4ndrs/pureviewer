use eframe::egui::{Context, Event, Key, Pos2, Rect, Vec2, ViewportCommand};

#[derive(Clone, Copy)]
pub struct StartupMonitor {
    pub size: Vec2,
    pub rotated: bool,
}

fn valid(size: &Vec2) -> bool {
    size.is_finite() && size.x >= 1. && size.y >= 1.
}

pub fn place_folder_gallery(ctx: &Context, startup: Option<StartupMonitor>) {
    let current = ctx.input(|i| i.viewport().monitor_size).filter(valid);
    // winit 0.30 reports the raw Wayland mode, even for quarter-turn transforms.
    // Use the rotated hint only when the mode matches that output.
    let monitor = match (current, startup) {
        (Some(size), Some(hint)) if hint.rotated && size == Vec2::new(hint.size.y, hint.size.x) => {
            Some(hint.size)
        }
        (Some(size), _) => Some(size),
        (None, hint) => hint.map(|h| h.size),
    };
    #[cfg(target_os = "macos")]
    let (usable, monitor) = {
        let center = ctx.input(|i| i.viewport().outer_rect.map(|r| r.center()));
        let (usable, screen) = crate::macos::screen_geometry(center);
        (usable, monitor.or(screen))
    };
    #[cfg(not(target_os = "macos"))]
    let usable = None;
    request_gallery(ctx, usable, monitor);
}

fn request_gallery(ctx: &Context, usable: Option<Rect>, monitor: Option<Vec2>) {
    let (size, position) = gallery_placement(usable, monitor);
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
    if let Some(origin) = position {
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
    }
}

pub fn gallery_placement(usable: Option<Rect>, monitor: Option<Vec2>) -> (Vec2, Option<Pos2>) {
    let monitor = monitor.filter(valid);
    if let Some(area) = usable.filter(|rect| rect.is_finite() && valid(&rect.size())) {
        let size = (area.size().min(monitor.unwrap_or(area.size())) * 0.85).round();
        (size, Some(area.center() - size * 0.5))
    } else if let Some(size) = monitor {
        ((size * 0.8).round(), None)
    } else {
        (Vec2::new(960., 640.), None)
    }
}

pub fn drag_modifier(modifiers: eframe::egui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.mac_cmd
    } else {
        modifiers.alt
    }
}

// A worker can finish while another viewport is drawing.
pub struct Repaint(Context, eframe::egui::ViewportId);

impl Repaint {
    pub fn current(ctx: &Context) -> Self {
        Self(ctx.clone(), ctx.viewport_id())
    }

    pub fn request(&self) {
        self.0.request_repaint_of(self.1);
    }
}

impl std::task::Wake for Repaint {
    fn wake(self: std::sync::Arc<Self>) {
        self.request();
    }
}

#[cfg(target_os = "macos")]
pub fn command_w(event: &Event) -> bool {
    matches!(event, Event::Key {
        key: Key::W,
        pressed: true,
        repeat: false,
        modifiers,
        ..
    } if modifiers.mac_cmd && !modifiers.shift && !modifiers.alt && !modifiers.ctrl)
}

pub fn command(event: &Event, fullscreen: bool) -> Option<ViewportCommand> {
    if matches!(event, Event::Text(text) if text == "q") {
        return Some(ViewportCommand::Close);
    }
    let Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    match key {
        Key::F if modifiers.is_none() => Some(ViewportCommand::Fullscreen(!fullscreen)),
        Key::Escape if fullscreen => Some(ViewportCommand::Fullscreen(false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use eframe::egui::Modifiers;

    #[test]
    fn folder_gallery_centers_the_enlarged_window_within_the_visible_frame() {
        let ctx = Context::default();
        let area = Rect::from_min_size(Pos2::new(80., 30.), Vec2::new(1400., 920.));
        let out = ctx.test_pass(Default::default(), |ctx| {
            request_gallery(ctx, Some(area), None)
        });
        assert!(
            out.viewport_output[&eframe::egui::ViewportId::ROOT]
                .commands
                .windows(2)
                .any(|commands| commands
                    == [
                        ViewportCommand::InnerSize(Vec2::new(1190., 782.)),
                        ViewportCommand::OuterPosition(Pos2::new(185., 99.)),
                    ])
        );
    }

    #[test]
    fn completion_wakes_the_viewer_that_started_work_even_after_another_draw() {
        use eframe::egui::{RawInput, ViewportId};
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let child = ViewportId::from_hash_of("second");
        let mut input = RawInput {
            viewport_id: child,
            ..Default::default()
        };
        input.viewports.entry(child).or_default();
        let mut wake = None;
        for _ in 0..3 {
            let _ = ctx.test_pass(input.clone(), |ctx| wake = Some(Repaint::current(ctx)));
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |request| sender.send(request.viewport_id).unwrap());
        let _ = ctx.test_pass(Default::default(), |ctx| {
            ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            wake.as_ref().unwrap().request();
        });
        assert!(receiver.try_iter().any(|id| id == child));
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn f_toggles_the_reported_fullscreen_state() {
        let f = press(Key::F, Modifiers::NONE);
        assert_eq!(command(&f, false), Some(ViewportCommand::Fullscreen(true)));
        assert_eq!(command(&f, true), Some(ViewportCommand::Fullscreen(false)));
    }

    #[test]
    fn escape_leaves_fullscreen_and_does_nothing_when_windowed() {
        let esc = press(Key::Escape, Modifiers::NONE);
        assert_eq!(
            command(&esc, true),
            Some(ViewportCommand::Fullscreen(false))
        );
        assert_eq!(command(&esc, false), None);
    }

    #[test]
    fn only_lowercase_q_quits_directly_in_both_states() {
        for fullscreen in [false, true] {
            assert_eq!(
                command(&Event::Text("q".into()), fullscreen),
                Some(ViewportCommand::Close)
            );
            assert_eq!(command(&Event::Text("Q".into()), fullscreen), None);
            assert_eq!(command(&press(Key::Q, Modifiers::SHIFT), fullscreen), None);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn command_w_closes_the_focused_window_and_command_q_belongs_to_appkit() {
        let close = press(Key::W, Modifiers::MAC_CMD | Modifiers::COMMAND);
        let quit = press(Key::Q, Modifiers::MAC_CMD | Modifiers::COMMAND);
        assert!(command_w(&close));
        assert!(!command_w(&quit));
        for fullscreen in [false, true] {
            assert_eq!(command(&quit, fullscreen), None);
        }
    }
}
