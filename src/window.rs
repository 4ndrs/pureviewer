use eframe::egui::{Context, Event, Key, ViewportCommand};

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
