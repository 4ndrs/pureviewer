use crate::{Viewer, gallery::Find};
use egui::{Context, Event, Key, Modifiers};
use pureviewer::shortcuts::{Action, Chord, Scope};

// egui-winit falls back to the physical key when the layout produces
// a character without an egui key. Its text immediately follows the press.
fn printable_physical_key(key: Key) -> bool {
    matches!(key, Key::Quote | Key::Minus | Key::IntlBackslash) || key.symbol_or_name().len() == 1
}

impl Viewer {
    pub(super) fn viewer_input_blocked(&self, ctx: &Context) -> bool {
        self.settings.is_some()
            || self.menu.is_open()
            || self.background.editing()
            || self.saved_open()
            || self.picker.is_open()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
    }

    // Resolve Find before translating other hardware shortcuts. The menu
    // can request the same action independently of the current bindings.
    pub(super) fn route_shortcuts(&mut self, ctx: &Context, menu_find: Option<Find>) -> Vec<Find> {
        let defaults = self.shortcuts.is_default();
        // Even with default bindings, the first-tab shortcut must not
        // reach image zoom, which also handles modified 1 presses.
        if (defaults && !self.gallery.visible && !ctx.input(|i| i.key_pressed(Key::Num1)))
            || self.viewer_input_blocked(ctx)
        {
            return Vec::new();
        }
        let mut requests: Vec<_> = menu_find.into_iter().collect();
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
        let editor_focused = ctx.text_edit_focused();
        let mut physical_fallback = false;
        let mut opening_key: Option<Chord> = None;
        let slash = Chord::new(Key::Slash, Modifiers::NONE);
        ctx.input_mut(|input| {
            let mut route = |event: &mut Event, position| {
                let adjacent_fallback = std::mem::take(&mut physical_fallback);
                let editing = editor_focused || !requests.is_empty();
                if let Event::Text(text) = event {
                    // The opening key may have no text event. Keep a batched
                    // query even when it immediately follows that key.
                    if let Some(chord) = opening_key.take()
                        && text.chars().count() == 1
                    {
                        let labeled = chord.with_punctuation(text);
                        let logical = Key::from_name(text);
                        if logical == Some(chord.key)
                            || (adjacent_fallback && logical.is_none())
                            || (labeled != chord
                                && self.shortcuts.keys(Action::Search).contains(&labeled))
                        {
                            return false;
                        }
                    }
                    // A keyboard layout may produce '/' only as text.
                    if scope == Scope::Gallery && !editing && text == "/" {
                        if self.shortcuts.resolve(scope, slash) == Some(Action::Search) {
                            requests.push(position);
                        }
                        return false;
                    }
                }
                // Release the original step even if Shift was released first.
                if !defaults
                    && scope == Scope::Video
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
                    physical_key,
                    pressed: true,
                    repeat,
                    ..
                } = event
                else {
                    return true;
                };
                opening_key = None;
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
                if binding == Some(Action::Search) && (!editing || editor_command) {
                    // Linux folds Ctrl into the primary modifier. Never let
                    // that turn Cmd+Ctrl into a primary-only Find binding.
                    if modifiers.mac_cmd && modifiers.ctrl && !chord.modifiers.ctrl {
                        return true;
                    }
                    if !*repeat {
                        requests.push(position);
                    }
                    // egui-winit emits no text for Control or Command presses.
                    opening_key = (!(modifiers.ctrl || modifiers.command || modifiers.mac_cmd))
                        .then_some(chord);
                    physical_fallback = *physical_key == Some(*key) && printable_physical_key(*key);
                    return false;
                }
                if editing && !editor_command {
                    // Settings still reads its default chord later in the frame.
                    return !Action::Settings.defaults().contains(&chord)
                        || binding == Some(Action::Settings);
                }
                // Tab commands already ran before viewer input.
                if binding
                    .and_then(crate::tabs::Command::from_shortcut)
                    .is_some()
                {
                    return false;
                }
                if defaults {
                    return true;
                }
                let Some(action) = binding else {
                    if Action::ALL.iter().any(|action| {
                        scope.accepts(action.scope())
                            && (!empty || action.scope() == Scope::Both)
                            && action.defaults().contains(&chord)
                    }) {
                        return false;
                    }
                    if !empty
                        && scope.accepts(Scope::Image)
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
                    return true;
                };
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
                let canonical = action.defaults()[0];
                *key = canonical.key;
                *modifiers = canonical.modifiers;
                if modifiers.command {
                    modifiers.mac_cmd = cfg!(target_os = "macos");
                    modifiers.ctrl = !modifiers.mac_cmd;
                }
                true
            };
            let mut position = Find::default();
            input.events.retain_mut(|event| {
                let keep = route(event, position);
                if keep {
                    position.observe(event);
                }
                keep
            })
        });
        // egui also treats Enter as a click when painting a focused button.
        // Return focus to the viewer before the translated event reaches it.
        if opening_thumbnail && crate::gallery::status_focused(ctx) {
            ctx.memory_mut(|m| m.stop_text_input());
        }
        // Find is idempotent until a click or navigation key intervenes.
        requests.dedup();
        requests
    }
}
