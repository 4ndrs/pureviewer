use eframe::egui::{Event, Key, ViewportCommand};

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
        Key::Escape => Some(ViewportCommand::Close),
        #[cfg(target_os = "macos")]
        Key::Q if modifiers.mac_cmd && !modifiers.shift => Some(ViewportCommand::Close),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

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
    fn escape_leaves_fullscreen_before_quitting() {
        let esc = press(Key::Escape, Modifiers::NONE);
        assert_eq!(
            command(&esc, true),
            Some(ViewportCommand::Fullscreen(false))
        );
        assert_eq!(command(&esc, false), Some(ViewportCommand::Close));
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
    fn command_q_quits_even_without_a_text_event() {
        let quit = press(Key::Q, Modifiers::MAC_CMD | Modifiers::COMMAND);
        for fullscreen in [false, true] {
            assert_eq!(command(&quit, fullscreen), Some(ViewportCommand::Close));
        }
    }
}
