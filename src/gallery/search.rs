use super::*;
use crate::session::Filter;

struct Place {
    occurrence: Occurrence,
    anchor: Option<Anchor>,
    offset: f32,
    follow_top: bool,
}

pub(super) struct Bar {
    previous: Option<Place>,
    session: u64,
    filter: Filter,
    focused: bool,
    dirty: bool,
    activate: bool,
}

impl Bar {
    pub(super) fn moved(&mut self) {
        self.previous = None;
    }
}

impl Gallery {
    pub(super) fn grid_rect(&self, ctx: &egui::Context) -> Rect {
        let mut rect = ctx.content_rect();
        if self.search.is_some() {
            rect.min.y = (rect.min.y + 52.).min(rect.max.y);
        }
        rect
    }

    pub fn search_input(&mut self, ctx: &egui::Context, session: &mut Session, menu: bool) {
        if self
            .search
            .as_ref()
            .is_some_and(|s| s.session != session.session_id)
        {
            self.search = None;
        }
        if !self.visible {
            return;
        }
        let field = egui::Id::unique("gallery filter");
        let editing = self.search.as_ref().is_some_and(|s| s.focused);
        let open = !menu
            && ctx.input_mut(|input| {
                if input.consume_key(egui::Modifiers::COMMAND, Key::F) {
                    return true;
                }
                if !editing && input.consume_key(egui::Modifiers::NONE, Key::Slash) {
                    if let Some(i) = input
                        .events
                        .iter()
                        .position(|e| matches!(e,Event::Text(t) if t=="/"))
                    {
                        input.events.remove(i);
                    }
                    return true;
                }
                false
            });
        if open {
            self.search.get_or_insert_with(|| Bar {
                previous: Some(Place {
                    occurrence: session.current_occurrence(),
                    anchor: self.anchor,
                    offset: self.offset,
                    follow_top: self.follow_top,
                }),
                session: session.session_id,
                filter: Default::default(),
                focused: false,
                dirty: false,
                activate: false,
            });
            ctx.memory_mut(|m| m.request_focus(field));
        }
        if !menu
            && self.search.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            let previous = self.search.take().unwrap().previous;
            ctx.memory_mut(|m| m.surrender_focus(field));
            session.set_filter(Filter::default());
            self.pressed_cell = None;
            self.scrollbar.grab = None;
            self.tiles.visible = 0..0;
            if let Some(place) = previous
                && let Some(index) = session.position_of(place.occurrence)
            {
                session.select(index);
                self.follow_top = place.follow_top;
                self.anchor = place.anchor;
                self.offset = place.offset;
                self.viewport = ctx.content_rect().size();
                self.restore_anchor(session);
            } else {
                self.anchor = None;
                self.follow_top = false;
                self.reveal();
            }
            return;
        }
        let Some(bar) = &mut self.search else { return };
        let down =
            editing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
        bar.activate =
            editing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let window = ctx.content_rect();
        let width = (window.width() - 32.).clamp(1., 600.);
        egui::Area::new(egui::Id::unique("gallery search"))
            .fixed_pos(egui::pos2(
                window.center().x - width / 2. - 8.,
                window.top() + 8.,
            ))
            .movable(false)
            .show(ctx, |ui| {
                crate::file_info::overlay_frame()
                    .corner_radius(16)
                    .inner_margin(7)
                    .show(ui, |ui| {
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut bar.filter.text)
                                .id(field)
                                .desired_width(width - 10.)
                                .hint_text("Search filenames"),
                        );
                        bar.dirty |= response.changed();
                        bar.focused = response.has_focus();
                    });
            });
        if open {
            ctx.memory_mut(|m| m.request_focus(field));
            bar.focused = true;
        }
        if editing || open || bar.focused {
            if down {
                ctx.memory_mut(|m| m.surrender_focus(field));
                bar.focused = false;
            }
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)))
            });
        }
    }

    pub(super) fn navigated(&mut self, ctx: &egui::Context) {
        if let Some(bar) = &mut self.search {
            bar.previous = None;
            bar.focused = false;
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("gallery filter")));
        }
    }

    pub(super) fn take_activation(&mut self, ctx: &egui::Context) -> bool {
        if let Some(bar) = &mut self.search
            && std::mem::take(&mut bar.activate)
        {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("gallery filter")));
            bar.focused = false;
            return true;
        }
        false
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
        if bar.session != session.session_id {
            self.search = None;
            return false;
        }
        if hold {
            return false;
        }
        let changed = std::mem::take(&mut bar.dirty);
        if changed {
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
