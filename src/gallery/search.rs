use super::*;
use crate::session::{FileType, Filter};

struct Place {
    occurrence: Occurrence,
    anchor: Option<Anchor>,
    offset: f32,
    follow_top: bool,
}

pub(super) struct Bar {
    previous: Option<Place>,
    session: Option<u64>,
    filter: Filter,
    focused: bool,
    dirty: bool,
    activate: bool,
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
    fn field(&mut self, ui: &mut egui::Ui, field: egui::Id, width: f32) {
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.filter.text)
                .id(field)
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

    pub(super) fn moved(&mut self) {
        self.previous = None;
    }
}

impl Gallery {
    pub fn grid_rect(&self, ctx: &egui::Context) -> Rect {
        let mut rect = ctx.content_rect();
        if self.search.is_some() {
            rect.min.y = (rect.min.y + if rect.width() < 320. { 80. } else { 52. })
                .min((rect.max.y - 1.).max(rect.min.y));
        }
        rect
    }

    pub fn reset_search(&mut self, ctx: &egui::Context) {
        if self.search.take().is_some() {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("gallery filter")));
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
        let field = egui::Id::unique("gallery filter");
        let popup = egui::Popup::is_any_open(ctx);
        let editing = self.search.as_ref().is_some_and(|s| s.focused);
        let open = !menu
            && !popup
            && ctx.input_mut(|input| {
                if input.consume_key(egui::Modifiers::COMMAND, Key::F) {
                    return true;
                }
                if editing {
                    return false;
                }
                let slash = input.consume_key(egui::Modifiers::NONE, Key::Slash);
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
            self.search.get_or_insert_with(|| Bar {
                previous: session
                    .as_deref()
                    .filter(|s| s.len() > 0)
                    .map(|session| Place {
                        occurrence: session.current_occurrence(),
                        anchor: self.anchor,
                        offset: self.offset,
                        follow_top: self.follow_top,
                    }),
                session: session.as_ref().map(|s| s.session_id),
                filter: Default::default(),
                focused: false,
                dirty: false,
                activate: false,
            });
            ctx.memory_mut(|m| m.request_focus(field));
        }
        if !menu
            && !popup
            && self.search.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            let previous = self.search.take().unwrap().previous;
            ctx.memory_mut(|m| m.surrender_focus(field));
            let Some(session) = session else {
                return;
            };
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
        let slide = ctx.animate_bool_with_time(
            egui::Id::unique("gallery search slide"),
            self.search.is_some(),
            0.14,
        );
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
                window.top() + 8. - 38. * (1. - slide),
            ))
            .enabled(!menu)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                crate::file_info::overlay_frame()
                    .corner_radius(16)
                    .inner_margin(7)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        if window.width() < 320. {
                            bar.field(ui, field, width - 10.);
                            ui.horizontal(|ui| bar.controls(ui));
                        } else {
                            ui.horizontal(|ui| {
                                bar.field(ui, field, width - 190.);
                                bar.controls(ui);
                            });
                        }
                    });
            });
        if open {
            ctx.memory_mut(|m| m.request_focus(field));
            bar.focused = true;
        }
        if popup || egui::Popup::is_any_open(ctx) {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    matches!(
                        e,
                        Event::PointerMoved(_) | Event::PointerGone | Event::WindowFocused(_)
                    )
                })
            });
        } else {
            let top = self.grid_rect(ctx).top();
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e,Event::PointerButton{pos,pressed:true,..} if pos.y<top))
            });
        }
        let Some(bar) = &mut self.search else {
            return;
        };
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
