use crate::Viewer;
use egui::{Context, Event, Key, Modifiers};
use pureviewer::shortcuts::{Action, Chord, Scope};

impl Viewer {
    // Translate hardware input once. Native commands inject their canonical
    // events afterwards, so menu clicks work even for unassigned actions.
    pub(super) fn route_shortcuts(&mut self, ctx: &Context) {
        if self.shortcuts.is_default()
            || self.settings.is_some()
            || self.menu.is_open()
            || self.background.editing()
            || self.saved_open()
            || self.picker.is_open()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return;
        }
        let empty = self.empty_prompt();
        let scope = if self.gallery.visible {
            Scope::Gallery
        } else if !empty && self.loader.clip.is_some() {
            Scope::Video
        } else {
            Scope::Image
        };
        let mut frame_key = self.loader.clip.as_mut().map(|clip| &mut clip.frame_key);
        let mut opening_thumbnail = false;
        let mut editing = ctx.text_edit_focused();
        let mut swallow_text = false;
        let slash = Chord::new(Key::Slash, Modifiers::NONE);
        ctx.input_mut(|input| {
            input.events.retain_mut(|event| {
                if let Event::Text(text) = event {
                    if std::mem::take(&mut swallow_text) {
                        return false;
                    }
                    // A keyboard layout may produce '/' only as text.
                    if scope == Scope::Gallery && !editing && text == "/" {
                        return self.shortcuts.resolve(scope, slash) == Some(Action::Search);
                    }
                }
                // Release the original step even if Shift was released first.
                if scope == Scope::Video
                    && let Event::Key {
                        key,
                        pressed: false,
                        ..
                    } = event
                {
                    if let Some(held) = frame_key.as_deref_mut()
                        && let Some((source, canonical)) = *held
                        && *key == source
                    {
                        *key = canonical;
                        *held = None;
                        return true;
                    }
                    return !matches!(*key, Key::Comma | Key::Period);
                }
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = event
                else {
                    return true;
                };
                swallow_text = false;
                let chord = Chord::new(*key, *modifiers);
                let binding = self
                    .shortcuts
                    .resolve(scope, chord)
                    .filter(|action| !empty || action.scope() == Scope::Both);
                // egui uses physical Ctrl for deletion even with Shift.
                let deletes_text =
                    modifiers.ctrl && matches!(key, Key::H | Key::K | Key::U | Key::W);
                let editor_command = chord.modifiers.command
                    && !deletes_text
                    && matches!(binding, Some(Action::Search | Action::Settings))
                    && !matches!(
                        key,
                        Key::Backspace
                            | Key::Delete
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::Home
                            | Key::End
                            | Key::PageUp
                            | Key::PageDown
                    );
                if editing && !editor_command {
                    // The default Settings and Find chords can act even while
                    // typing. Suppress them if the user removed those bindings.
                    return [Action::Settings, Action::Search]
                        .into_iter()
                        .all(|action| {
                            !action.defaults().contains(&chord) || binding == Some(action)
                        });
                }
                let Some(action) = binding else {
                    if empty {
                        return !Action::ALL.iter().any(|action| {
                            action.scope() == Scope::Both && action.defaults().contains(&chord)
                        });
                    }
                    if scope.accepts(Scope::Image)
                        && matches!(
                            key,
                            Key::ArrowUp
                                | Key::ArrowDown
                                | Key::Plus
                                | Key::Minus
                                | Key::Num0
                                | Key::Num1
                        )
                    {
                        // The image view historically accepts these even with modifiers.
                        let plain = Chord::new(*key, Modifiers::NONE);
                        return self
                            .shortcuts
                            .resolve(scope, plain)
                            .is_some_and(|action| action.defaults().contains(&plain));
                    }
                    return !Action::ALL.iter().any(|action| {
                        scope.accepts(action.scope()) && action.defaults().contains(&chord)
                    });
                };
                if action == Action::Search {
                    editing = !*repeat;
                    swallow_text = !chord.modifiers.command;
                }
                opening_thumbnail |= action == Action::OpenThumbnail;
                if matches!(action, Action::VideoPreviousFrame | Action::VideoNextFrame)
                    && !*repeat
                    && let Some(held) = frame_key.as_deref_mut()
                {
                    *held = Some((*key, action.defaults()[0].key));
                }
                if action.defaults().contains(&chord) {
                    return true;
                }
                // Find uses the primary-modifier shortcut even with the field
                // focused. A literal slash there belongs to the query.
                let canonical = if action == Action::Search && chord.modifiers.command {
                    action.defaults()[1]
                } else {
                    action.defaults()[0]
                };
                *key = canonical.key;
                *modifiers = canonical.modifiers;
                if modifiers.command {
                    modifiers.mac_cmd = cfg!(target_os = "macos");
                    modifiers.ctrl = !modifiers.mac_cmd;
                }
                true
            })
        });
        // egui also treats Enter as a click when painting a focused button.
        // Return focus to the viewer before the translated event reaches it.
        if opening_thumbnail && crate::gallery::status_focused(ctx) {
            ctx.memory_mut(|m| m.stop_text_input());
        }
    }
}
