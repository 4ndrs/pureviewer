use super::*;
use crate::session::{FileType, Filter};

enum Place {
    Selected(Occurrence),
    Initial {
        occurrence: Occurrence,
        anchor: Option<Anchor>,
        offset: f32,
        follow_top: bool,
    },
}

const OPEN_TIME: f64 = 0.20;
const CLOSE_TIME: f64 = 0.15;

fn field_id(ctx: &egui::Context) -> egui::Id {
    // All Finder windows share egui's widget data map.
    egui::Id::unique(("gallery filter", ctx.viewport_id()))
}

// egui keeps selection and undo history under the widget id, separately
// from the text. Move both with the tab and release them on replacement.
pub(super) fn switch_editor(
    ctx: &egui::Context,
    next: Option<egui::text_edit::TextEditState>,
) -> Option<egui::text_edit::TextEditState> {
    let id = field_id(ctx);
    let saved = ctx.data_mut(|data| data.remove_temp::<egui::text_edit::TextEditState>(id));
    if let Some(editor) = next {
        editor.store(ctx, id);
    }
    saved
}

pub(super) struct Bar {
    started_at: f64,
    bounds: Rect,
    previous: Option<Place>,
    session: Option<u64>,
    filter: Filter,
    focused: bool,
    opening_press: bool,
    dirty: bool,
    pub(super) editing_at_press: bool,
    pub(super) refocus_after_click: bool,
    pub(super) after_click: Vec<Event>,
    pub(super) activate: Option<Occurrence>,
    pub(super) pending_move: Option<Event>,
}

const TYPES: [(FileType, &str); 9] = [
    (FileType::Jpeg, "JPEG"),
    (FileType::Png, "PNG"),
    (FileType::Gif, "GIF"),
    (FileType::Webp, "WebP"),
    (FileType::Heic, "HEIC"),
    (FileType::Tiff, "TIFF"),
    (FileType::Bmp, "BMP"),
    (FileType::Ico, "ICO"),
    (FileType::Other, "Other"),
];

impl Bar {
    fn progress(&self, now: f64, closing: bool) -> f64 {
        let elapsed = now - self.started_at;
        if closing {
            1. - (elapsed / CLOSE_TIME).clamp(0., 1.)
        } else {
            (elapsed / OPEN_TIME).clamp(0., 1.)
        }
    }

    fn show(&mut self, ctx: &egui::Context, now: f64, menu: bool, closing: bool) {
        let progress = self.progress(now, closing);
        if closing || progress < 1. {
            ctx.request_repaint();
        }
        let slide = egui::emath::easing::quadratic_out(progress as f32);
        let window = ctx.content_rect();
        let width = (window.width() - 32.).clamp(1., 600.);
        let travel = if window.width() < 320. { 70. } else { 46. };
        let previous = self.bounds;
        self.bounds = egui::Area::new(egui::Id::unique("gallery search"))
            .fixed_pos(egui::pos2(
                window.center().x - width / 2. - 8.,
                window.top() + 8. - travel * (1. - slide),
            ))
            .fade_in(false)
            .enabled(!menu && !closing)
            .interactable(!closing)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                ui.set_opacity(progress as f32);
                // The translucent frame stays dark even in light appearance.
                *ui.visuals_mut() = egui::Visuals {
                    weak_text_color: Some(Color32::from_gray(170)),
                    ..egui::Visuals::dark()
                };
                crate::file_info::overlay_frame()
                    .corner_radius(16)
                    .inner_margin(7)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        if window.width() < 320. {
                            self.field(ui, width - 10.);
                            ui.horizontal(|ui| self.controls(ui));
                        } else {
                            ui.horizontal(|ui| {
                                self.field(ui, width - 190.);
                                self.controls(ui);
                            });
                        }
                    });
            })
            .response
            .rect;
        // A press targets the last painted panel. Cover its new position
        // too while it moves, including the inactive dismissal frames.
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(event,
                    Event::PointerButton { pos, pressed: true, .. }
                        if self.bounds.contains(*pos) || previous.contains(*pos)
                )
            });
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.;
        self.dirty |= ui
            .toggle_value(&mut self.filter.path, "Path")
            .on_hover_text("Include folders in the search")
            .changed();
        let case = if ui.ctx().content_rect().width() < 216. {
            "Aa"
        } else {
            "Match Case"
        };
        self.dirty |= ui
            .toggle_value(&mut self.filter.case, case)
            .on_hover_text("Match Case")
            .changed();
        let button = ui.add(egui::Button::new("Type").selected(!self.filter.types.is_empty()));
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 105.).max(40.))
                    .show(ui, |ui| {
                        for (kind, label) in TYPES {
                            let mut selected = self.filter.types.contains(&kind);
                            if ui.checkbox(&mut selected, label).changed() {
                                if selected {
                                    self.filter.types.push(kind);
                                } else {
                                    self.filter.types.retain(|t| *t != kind);
                                }
                                self.dirty = true;
                            }
                        }
                    });
            });
    }

    fn field(&mut self, ui: &mut egui::Ui, width: f32) {
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.filter.text)
                .id(field_id(ui.ctx()))
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 3)))
                .return_key(None)
                .desired_width(width.max(1.))
                .hint_text(if self.filter.path {
                    "Search paths"
                } else {
                    "Search filenames"
                }),
        );
        self.dirty |= response.changed();
        self.focused = response.has_focus();
    }

    // The editor runs before the grid validates the click. Remember focus at
    // press time and reserve later keys for a successful handoff on release.
    fn prepare_click(&mut self, input: &mut egui::InputState) {
        use egui::Modifiers;
        self.editing_at_press = self.focused;
        self.refocus_after_click = false;
        self.after_click.clear();
        let mut pressed = false;
        let mut released = false;
        input.events.retain(|event| {
            if let Event::PointerButton {
                button: egui::PointerButton::Primary, pressed: down, pos, ..
            } = event && !self.bounds.contains(*pos) {
                pressed |= *down;
                released |= !down;
            }
            if released && is_press(event, Modifiers::COMMAND, Key::F) {
                self.refocus_after_click = true;
            }
            if released && self.editing_at_press && let Event::Key {
                key: Key::Enter | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight,
                pressed: true, repeat: false, modifiers, ..
            } = event && modifiers.is_none() {
                // Refocusing returns arrows to the field, but Enter still opens the clicked match.
                if self.refocus_after_click && !is_press(event, Modifiers::NONE, Key::Enter) {
                    return true;
                }
                self.after_click.push(event.clone());
                return false;
            }
            if !pressed && !released {
                if is_press(event, Modifiers::NONE, Key::ArrowDown) {
                    self.editing_at_press = false;
                } else if is_press(event, Modifiers::COMMAND, Key::F)
                    || is_press(event, Modifiers::NONE, Key::Slash)
                    || matches!(event, Event::Text(text) if text == "/")
                {
                    self.editing_at_press = true;
                }
            }
            true
        });
    }

    pub(super) fn moved(&mut self, occurrence: Occurrence) {
        self.previous = Some(Place::Selected(occurrence));
        self.pending_move = None;
    }
}

fn is_press(event: &Event, required: egui::Modifiers, desired: Key) -> bool {
    matches!(event, Event::Key{key,modifiers,pressed:true,repeat:false,..}
        if *key == desired && modifiers.matches_exact(required) && !(modifiers.mac_cmd && modifiers.ctrl))
}

fn take_press(input: &mut egui::InputState, required: egui::Modifiers, desired: Key) -> bool {
    let Some(at) = input
        .events
        .iter()
        .position(|event| is_press(event, required, desired))
    else {
        return false;
    };
    input.events.remove(at);
    true
}

fn consume_dialog_input(ctx: &egui::Context) {
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            matches!(
                e,
                Event::PointerMoved(_) | Event::PointerGone | Event::WindowFocused(_)
            )
        })
    });
}

fn consume_typing(ctx: &egui::Context) {
    ctx.input_mut(|i| {
        i.events
            .retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)))
    });
}

impl Gallery {
    pub(super) fn search_bounds(&self) -> Rect {
        self.search
            .as_ref()
            .or(self.closing_search.as_deref())
            .map_or(Rect::NOTHING, |bar| bar.bounds)
    }

    pub fn notice_rect(&self, ctx: &egui::Context) -> Rect {
        let mut rect = ctx.content_rect();
        rect.min.y = self
            .search_bounds()
            .bottom()
            .clamp(rect.top(), rect.bottom());
        rect
    }

    pub fn reset_search(&mut self, ctx: &egui::Context) {
        switch_editor(ctx, None);
        self.closing_search = None;
        if self.search.take().is_some() {
            let field = field_id(ctx);
            ctx.memory_mut(|m| m.surrender_focus(field));
            egui::Popup::close_all(ctx);
        }
    }

    pub fn search_input(&mut self, ctx: &egui::Context, session: Option<&mut Session>, menu: bool) {
        if let Some(bar) = &mut self.search
            && session.is_none()
        {
            bar.session = None;
            bar.previous = None;
        }
        if !self.visible {
            return;
        }
        let now = ctx.input(|i| i.time);
        let field = field_id(ctx);
        let popup = egui::Popup::is_any_open(ctx);
        let editing = self.search.as_ref().is_some_and(|s| s.focused);
        if let Some(bar) = &mut self.search
            && !menu
            && !popup
        {
            ctx.input_mut(|input| bar.prepare_click(input));
        }
        let open = !menu
            && !popup
            && ctx.input_mut(|input| {
                if take_press(input, egui::Modifiers::COMMAND, Key::F) {
                    return true;
                }
                if editing {
                    return false;
                }
                let slash = take_press(input, egui::Modifiers::NONE, Key::Slash);
                if let Some(i) = input
                    .events
                    .iter()
                    .position(|e| matches!(e,Event::Text(t) if t=="/"))
                {
                    input.events.remove(i);
                    return true;
                }
                slash
            });
        if open {
            if self.search.is_none() {
                // A gesture begun before opening search belongs to the old view.
                self.pressed_cell = None;
                self.scrollbar.grab = None;
                ctx.input_mut(|input| {
                    input.events.retain(|event| {
                        !matches!(
                            event,
                            Event::PointerButton {
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                ..
                            }
                        )
                    })
                });
            }
            self.search.get_or_insert_with(|| Bar {
                started_at: self
                    .closing_search
                    .take()
                    .map_or(now, |bar| now - OPEN_TIME * bar.progress(now, true)),
                bounds: Rect::NOTHING,
                previous: session.as_deref().filter(|s| s.len() > 0).map(|session| {
                    Place::Initial {
                        occurrence: session.current_occurrence(),
                        anchor: self.anchor,
                        offset: self.offset,
                        follow_top: self.follow_top,
                    }
                }),
                session: session.as_ref().map(|s| s.session_id),
                filter: Default::default(),
                focused: false,
                opening_press: ctx.input(|i| i.pointer.primary_down()),
                dirty: false,
                editing_at_press: false,
                refocus_after_click: false,
                after_click: Vec::new(),
                activate: None,
                pending_move: None,
            });
            ctx.memory_mut(|m| m.request_focus(field));
        }
        if !menu
            && !popup
            && self.search.is_some()
            && ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::Escape))
        {
            consume_dialog_input(ctx);
            let mut bar = self.search.take().unwrap();
            let previous = bar.previous.take();
            bar.started_at = now - CLOSE_TIME * (1. - bar.progress(now, false));
            self.closing_search = Some(Box::new(bar));
            self.dismiss_search(ctx, now);
            ctx.memory_mut(|m| m.surrender_focus(field));
            let Some(session) = session else {
                return;
            };
            session.set_filter(Filter::default());
            self.pressed_cell = None;
            self.scrollbar.grab = None;
            self.tiles.visible = 0..0;
            if let Some(Place::Initial {
                occurrence,
                follow_top,
                anchor,
                offset,
            }) = previous
                && let Some(index) = session.position_of(occurrence)
            {
                session.select(index);
                self.follow_top = follow_top;
                self.anchor = anchor;
                self.offset = offset;
                self.viewport = ctx.content_rect().size();
                self.restore_anchor(session);
            } else {
                if let Some(Place::Selected(occurrence)) = previous
                    && let Some(index) = session.position_of(occurrence)
                {
                    session.select(index);
                }
                self.anchor = None;
                self.follow_top = false;
                self.reveal();
            }
            return;
        }
        let Some(bar) = &mut self.search else {
            self.dismiss_search(ctx, now);
            return;
        };
        let down =
            editing && ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::ArrowDown));
        // Preserve the occurrence that was highlighted when Enter arrived.
        // Discovery and live updates run after editing, before the next paint.
        let enter = editing && ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::Enter));
        bar.activate = session
            .as_deref()
            .filter(|s| {
                enter && !self.was_empty && s.len() > 0 && s.matches().position(s.index()).is_some()
            })
            .map(Session::current_occurrence);
        bar.show(ctx, now, menu, false);
        // egui also processes the release as an outside click. It still
        // belongs to the grid that was visible before the shortcut.
        let released = bar.opening_press && ctx.input(|i| !i.pointer.primary_down());
        if open || released {
            ctx.memory_mut(|m| m.request_focus(field));
            bar.focused = true;
            if released {
                bar.opening_press = false;
            }
        }
        if popup || egui::Popup::is_any_open(ctx) {
            consume_dialog_input(ctx);
        }
        if bar.dirty {
            bar.after_click.clear();
            bar.activate = None;
        }
        if editing || open || bar.focused {
            if down {
                ctx.memory_mut(|m| m.surrender_focus(field));
                bar.focused = false;
            }
            consume_typing(ctx);
        }
    }

    fn dismiss_search(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(bar) = &mut self.closing_search {
            if bar.progress(now, true) > 0. {
                bar.show(ctx, now, false, true);
            } else {
                self.closing_search = None;
            }
        }
    }

    pub fn navigated(&mut self, ctx: &egui::Context, session: &Session) {
        if let Some(bar) = &mut self.search {
            bar.moved(session.current_occurrence());
            bar.focused = false;
            let field = field_id(ctx);
            ctx.memory_mut(|m| m.surrender_focus(field));
        }
    }

    pub(super) fn take_activation(&mut self, session: &Session) -> bool {
        self.search.as_mut().and_then(|bar| bar.activate.take())
            == Some(session.current_occurrence())
            && self.can_activate(session)
    }

    pub fn update_search(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        hold: bool,
    ) -> bool {
        let Some(bar) = &mut self.search else {
            return false;
        };
        // The last removal retires Session. An arrival in the same live
        // collection creates a fresh session, even within the same frame.
        let first = bar.session != Some(session.session_id);
        if first {
            bar.session = Some(session.session_id);
            bar.previous = None;
            bar.dirty = true;
        }
        if hold && !first {
            if bar.dirty || session.searching() {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
            return false;
        }
        let changed = std::mem::take(&mut bar.dirty);
        if changed {
            bar.pending_move = None;
            session.set_filter(bar.filter.clone());
            self.anchor = None;
            self.offset = 0.;
            self.follow_top = true;
        }
        if !changed && !session.searching() {
            return false;
        }
        session.advance_search();
        if session.searching() {
            ctx.request_repaint();
        }
        if self.visible {
            let hits = session.matches();
            if hits.len() > 0 && (self.follow_top || hits.position(session.index()).is_none()) {
                session.select(hits.session_index(0));
            }
            self.restore_anchor(session);
        }
        true
    }
}
