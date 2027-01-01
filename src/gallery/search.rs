use super::*;
use crate::session::{FileType, Filter, SearchSelection};
use egui::{Align2, FontId, Stroke, vec2};

mod filters;
mod pill;
use pill::{Hit, Pill};

// A menu request starts the batch. Keyboard Find follows only the gestures
// and navigation keys that can affect focus, independent of other input.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Find {
    preceding_inputs: usize,
}

impl Find {
    pub fn observe(&mut self, event: &Event) {
        if matches!(
            event,
            Event::PointerButton {
                button: egui::PointerButton::Primary,
                ..
            } | Event::Key {
                key: Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Enter,
                pressed: true,
                repeat: false,
                ..
            }
        ) {
            self.preceding_inputs += 1;
        }
    }
}

#[derive(Clone)]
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

fn panel_id(ctx: &egui::Context) -> egui::Id {
    field_id(ctx).with("filter panel")
}

// An interrupted fade must not resume over a different gallery or collection.
pub(super) fn hide_filters(ctx: &egui::Context) {
    let id = panel_id(ctx);
    egui::Popup::close_id(ctx, id);
    ctx.animate_bool_with_time(id, false, 0.);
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
    pub(super) pill: Pill,
    started_at: f64,
    bounds: Rect,
    pub(super) filter_bounds: Rect,
    previous: Option<Place>,
    folder_place: Option<folders::Place>,
    folder_root: Option<std::path::PathBuf>,
    session: Option<u64>,
    filter: Filter,
    focused: bool,
    opening_press: bool,
    dirty: bool,
    text_edited: bool,
    edit_selection: Option<Occurrence>,
    restoring_image: bool,
    pub(super) editing_at_press: bool,
    pub(super) refocus_after_click: bool,
    pub(super) after_click: Vec<Event>,
    pub(super) activate: Option<Occurrence>,
    pub(super) pending_move: Option<Event>,
}

const TYPES: [(FileType, &str); 13] = [
    (FileType::Jpeg, "JPEG"),
    (FileType::Png, "PNG"),
    (FileType::Gif, "GIF"),
    (FileType::Webp, "WebP"),
    (FileType::Heic, "HEIC"),
    (FileType::Tiff, "TIFF"),
    (FileType::Bmp, "BMP"),
    (FileType::Ico, "ICO"),
    (FileType::Webm, "WebM"),
    (FileType::Mp4, "MP4"),
    (FileType::Mov, "MOV"),
    (FileType::Mkv, "MKV"),
    (FileType::Other, "Other"),
];

fn surface(v: &egui::Visuals) -> egui::Frame {
    crate::appearance::overlay(v).fill(v.window_fill.gamma_multiply(if v.dark_mode {
        0.93
    } else {
        0.95
    }))
}

fn control(ui: &egui::Ui, rect: Rect, name: &str, selected: Option<bool>) -> egui::Response {
    let id = field_id(ui.ctx()).with(name);
    if ui.memory(|m| m.has_focus(id)) {
        // Holding the key that opened Filters must not activate Path too.
        ui.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    Event::Key {
                        key: Key::Enter | Key::Space,
                        repeat: true,
                        ..
                    }
                )
            })
        });
    }
    let response = ui.interact(rect, id, egui::Sense::click());
    response.widget_info(|| match selected {
        Some(on) => {
            egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, ui.is_enabled(), on, name)
        }
        None => egui::WidgetInfo::labeled(egui::accesskit::Role::Button, ui.is_enabled(), name),
    });
    if response.gained_focus() {
        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.),
            10.,
            (1.5, ui.visuals().hyperlink_color),
            egui::StrokeKind::Outside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn wrap_filter_focus(ctx: &egui::Context, field: egui::Id) {
    if egui::Popup::is_id_open(ctx, panel_id(ctx)) {
        let last = field.with("Other");
        let focus = ctx.memory(|m| m.focused());
        let wrap = ctx.input_mut(|input| {
            if focus == Some(last) && take_press(input, egui::Modifiers::NONE, Key::Tab) {
                Some(field)
            } else if focus == Some(field) && take_press(input, egui::Modifiers::SHIFT, Key::Tab) {
                Some(last)
            } else {
                None
            }
        });
        if let Some(target) = wrap {
            ctx.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                m.request_focus(target);
            });
        }
    }
}

impl Bar {
    fn new() -> Self {
        Self {
            started_at: 0.,
            pill: Pill::default(),
            bounds: Rect::NOTHING,
            filter_bounds: Rect::NOTHING,
            previous: None,
            folder_place: None,
            folder_root: None,
            session: None,
            filter: Default::default(),
            focused: false,
            opening_press: false,
            dirty: false,
            text_edited: false,
            edit_selection: None,
            restoring_image: false,
            editing_at_press: false,
            refocus_after_click: false,
            after_click: Vec::new(),
            activate: None,
            pending_move: None,
        }
    }

    fn progress(&self, now: f64, closing: bool) -> f64 {
        let elapsed = now - self.started_at;
        if closing {
            1. - (elapsed / CLOSE_TIME).clamp(0., 1.)
        } else {
            (elapsed / OPEN_TIME).clamp(0., 1.)
        }
    }

    fn show(
        &mut self,
        ctx: &egui::Context,
        now: f64,
        menu: bool,
        closing: bool,
        folders: bool,
        frame: Option<crate::gallery_frame::Frame>,
    ) {
        let progress = if crate::placeholder::reduced_motion(ctx) {
            1.
        } else {
            self.progress(now, closing)
        };
        if closing || progress < 1. {
            ctx.request_repaint();
        }
        let slide = egui::emath::easing::quadratic_out(progress as f32);
        let window = ctx.content_rect();
        let window = frame.as_ref().map_or(window, |f| f.content_area(window));
        let margin = if window.width() < 112. { 3 } else { 7 };
        let width = (window.width() - 18. - 2. * f32::from(margin)).clamp(1., 600.);
        let travel = if frame.is_some() { 8. } else { 46. };
        let previous = self.bounds;
        let field = field_id(ctx);
        wrap_filter_focus(ctx, field);
        self.bounds = egui::Area::new(egui::Id::unique("gallery search"))
            .fixed_pos(egui::pos2(
                window.center().x - width / 2. - f32::from(margin) - 1.,
                window.top() + 8. - travel * (1. - slide),
            ))
            .fade_in(false)
            .enabled(!menu && !closing)
            .interactable(!closing)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                ui.set_opacity(progress as f32);
                let mut frame = surface(ui.visuals());
                if !closing && ui.memory(|m| m.has_focus(field)) {
                    frame.stroke.color = ui.visuals().hyperlink_color;
                }
                frame
                    .corner_radius(16)
                    .inner_margin(egui::Margin::symmetric(margin, 5))
                    .show(ui, |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(width, 30.), egui::Sense::hover());
                        let show_fold = rect.width() >= 170.;
                        let content = if show_fold {
                            rect.with_max_x(rect.right() - 36.)
                        } else {
                            rect
                        };
                        self.field(ui, content, folders);
                        self.controls(
                            ui,
                            Rect::from_min_size(
                                content.right_top() - vec2(34., 0.),
                                vec2(34., 30.),
                            ),
                        );
                        if show_fold {
                            self.fold_control(ui, rect.with_min_x(rect.right() - 30.));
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

    fn focus_field(&mut self, ctx: &egui::Context) {
        let field = field_id(ctx);
        ctx.memory_mut(|m| m.request_focus(field));
        self.focused = true;
    }

    fn field(&mut self, ui: &mut egui::Ui, rect: Rect, folders: bool) {
        let mut field = rect;
        let clear_button = rect.width() >= 105.;
        field.max.x -= if clear_button { 65. } else { 34. };
        let stroke = Stroke::new(1.4, ui.visuals().text_color());
        if rect.width() >= 184. {
            let glass = rect.left_center() + vec2(13., -1.5);
            ui.painter().circle_stroke(glass, 5., stroke);
            ui.painter()
                .line_segment([glass + vec2(3.5, 3.5), glass + vec2(7., 7.)], stroke);
            field.min.x += 32.;
        }
        field.max.x = field.max.x.max(field.min.x + 1.);
        let response = ui.place(
            field,
            egui::TextEdit::singleline(&mut self.filter.text)
                .id(field_id(ui.ctx()))
                .font(FontId::proportional(14.))
                .align(Align2::LEFT_CENTER)
                .min_size(field.size())
                .frame(egui::Frame::NONE)
                .return_key(None)
                .desired_width(field.width())
                .hint_text(if self.filter.path {
                    "Search paths"
                } else if folders {
                    "Search files and folders"
                } else {
                    "Search filenames"
                }),
        );
        self.text_edited |= response.changed();
        self.focused = response.has_focus();
        if clear_button && !self.filter.text.is_empty() {
            let center = rect.right_center() - vec2(51., 0.);
            let clear = control(
                ui,
                Rect::from_center_size(center, Vec2::splat(21.)),
                "Clear text",
                None,
            );
            ui.painter().circle_stroke(center, 6.5, stroke);
            for x in [-2.5, 2.5] {
                let diagonal = vec2(x, 2.5);
                ui.painter()
                    .line_segment([center - diagonal, center + diagonal], stroke);
            }
            if clear.clicked() {
                self.filter.text.clear();
                self.text_edited = true;
                self.focus_field(ui.ctx());
            }
        }
        self.dirty |= self.text_edited;
    }

    // The editor runs before the grid validates the click. Remember focus at
    // press time and reserve later keys for a successful handoff on release.
    fn prepare_click(&mut self, input: &mut egui::InputState, find_requests: &[Find]) {
        use egui::Modifiers;
        self.editing_at_press = self.focused;
        self.refocus_after_click = false;
        self.after_click.clear();
        let mut pressed = false;
        let mut released = false;
        let mut requests = find_requests.iter().copied().peekable();
        let mut position = Find::default();
        input.events.retain(|event| {
            if requests.next_if_eq(&position).is_some() {
                if !pressed && !released {
                    self.editing_at_press = true;
                }
                self.refocus_after_click = released;
            }
            position.observe(event);
            if let Event::PointerButton {
                button: egui::PointerButton::Primary, pressed: down, pos, ..
            } = event && !self.bounds.contains(*pos) {
                pressed |= *down;
                released |= !down;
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
            if !pressed && !released && is_press(event, Modifiers::NONE, Key::ArrowDown) {
                self.editing_at_press = false;
                // Down affects any intervening click, but a later Find
                // supersedes its focus change before the field is drawn.
                if self.focused && requests.peek().is_some() {
                    return false;
                }
            }
            true
        });
        if released && requests.next() == Some(position) {
            self.refocus_after_click = true;
        }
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
        i.events.retain(|e| {
            !matches!(
                e,
                Event::Key { .. }
                    | Event::Text(_)
                    | Event::PointerButton {
                        button: egui::PointerButton::Extra1 | egui::PointerButton::Extra2,
                        ..
                    }
            )
        })
    });
}

impl Gallery {
    pub fn search_visible(&self) -> bool {
        self.search.is_some() || self.closing_search.is_some()
    }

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

    pub fn interacting_with_results(&self, ctx: &egui::Context) -> bool {
        let editing = self.search.as_ref().is_some_and(|s| s.focused);
        ctx.input(|i| {
            i.events.iter().any(|e| match e {
                Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => true,
                Event::MouseWheel {
                    modifiers, delta, ..
                } => !modifiers.command && delta.y != 0.,
                Event::Text(_) => editing,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none() => {
                    matches!(
                        key,
                        Key::Home
                            | Key::End
                            | Key::PageUp
                            | Key::PageDown
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::G
                            | Key::Enter
                    ) || (*key == Key::Escape && self.search.is_some())
                }
                _ => false,
            })
        })
    }

    pub fn search_input(
        &mut self,
        ctx: &egui::Context,
        session: Option<&mut Session>,
        menu: bool,
        find_requests: &[Find],
    ) {
        if let Some(bar) = &mut self.search
            && session.is_none()
        {
            bar.session = None;
            bar.previous = None;
            bar.folder_place = None;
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
            ctx.input_mut(|input| bar.prepare_click(input, find_requests));
        }
        let hit = if !menu && !popup {
            if let Some(bar) = &mut self.search {
                bar.pill.input(ctx)
            } else {
                // A double-click on Clear must not open the thumbnail behind it.
                if let Some(bar) = &mut self.closing_search {
                    bar.pill.input(ctx);
                }
                None
            }
        } else {
            None
        };
        let open = !menu && !popup && (!find_requests.is_empty() || hit == Some(Hit::Edit));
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
            self.search
                .get_or_insert_with(|| Bar {
                    started_at: self
                        .closing_search
                        .take()
                        .filter(|bar| !bar.pill.folded())
                        .map_or(now, |bar| now - OPEN_TIME * bar.progress(now, true)),
                    bounds: Rect::NOTHING,
                    filter_bounds: Rect::NOTHING,
                    folder_place: self.folders.active.then(|| self.folders.place()),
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
                    opening_press: ctx.input(|i| i.pointer.primary_down()),
                    ..Bar::new()
                })
                .unfold(now);
            ctx.memory_mut(|m| m.request_focus(field));
        }
        let escape = !menu
            && !popup
            && self.search.is_some()
            && (self
                .search
                .as_mut()
                .is_some_and(|b| std::mem::take(&mut b.pill.hide_requested))
                || ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::Escape)));
        if escape
            && let Some(bar) = &mut self.search
            && !bar.pill.folded()
            && bar.can_fold()
        {
            consume_dialog_input(ctx);
            bar.fold(ctx, now);
            self.pressed_cell = None;
            self.scrollbar.grab = None;
        } else if escape || hit == Some(Hit::Clear) {
            consume_dialog_input(ctx);
            let mut bar = self.search.take().unwrap();
            let previous = bar.previous.take();
            let folder_place = bar.folder_place.take();
            bar.started_at = if bar.pill.folded() {
                // A second Escape can arrive before the pill is fully visible.
                let visible = bar.pill_progress(now);
                now - CLOSE_TIME * (1. - visible)
            } else {
                now - CLOSE_TIME * (1. - bar.progress(now, false))
            };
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
            if let Some(place) = folder_place {
                self.folders.restore(place);
            }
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
        let frame = self.frame(ctx);
        let Some(bar) = &mut self.search else {
            self.dismiss_search(ctx, now);
            return;
        };
        if bar.pill.folded() {
            if !crate::placeholder::reduced_motion(ctx) && bar.progress(now, true) > 0. {
                bar.show(ctx, now, true, true, self.folders.active, frame);
            } else {
                bar.bounds = Rect::NOTHING;
                bar.filter_bounds = Rect::NOTHING;
            }
            return;
        }
        let down = editing
            && !popup
            && ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::ArrowDown));
        // Preserve the occurrence that was highlighted when Enter arrived.
        // Discovery and live updates run after editing, before the next paint.
        let enter = editing
            && !popup
            && ctx.input_mut(|i| take_press(i, egui::Modifiers::NONE, Key::Enter));
        bar.activate = session
            .as_deref()
            .filter(|s| {
                enter && !self.was_empty && s.len() > 0 && s.matches().position(s.index()).is_some()
            })
            .map(Session::current_occurrence);
        bar.show(ctx, now, menu, false, self.folders.active, frame);
        // A sort can clear the published matches between input and update.
        // Capture the actual highlight now, while an empty grid is unambiguous.
        if bar.text_edited {
            bar.edit_selection = session.and_then(|s| {
                if self.folders.active {
                    self.folders.saved_selection()
                } else {
                    (s.matches().len() > 0 && s.matches().position(s.index()).is_some())
                        .then(|| s.current_occurrence())
                }
            });
        }
        if bar.pill.hide_requested {
            ctx.request_repaint();
            consume_dialog_input(ctx);
            return;
        }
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
        let frame = self.frame(ctx);
        if let Some(bar) = &mut self.closing_search {
            if !crate::placeholder::reduced_motion(ctx) && bar.progress(now, true) > 0. {
                if bar.pill.folded() {
                    ctx.request_repaint();
                } else {
                    bar.show(ctx, now, false, true, self.folders.active, frame);
                }
            } else {
                self.closing_search = None;
            }
        }
    }

    pub(super) fn highlighted_by_click(&mut self, ctx: &egui::Context, session: &Session) {
        if self
            .search
            .as_ref()
            .is_some_and(|bar| bar.refocus_after_click)
        {
            // Search already handled the later Find. Keep the click for Escape.
            self.remember_navigation(session);
        } else {
            self.navigated(ctx, session);
        }
    }

    fn remember_navigation(&mut self, session: &Session) {
        if let Some(bar) = &mut self.search {
            bar.moved(session.current_occurrence());
            if self.folders.opened {
                self.folders.follow_image(session);
            }
            bar.folder_place = self.folders.active.then(|| self.folders.place());
        }
    }

    pub fn navigated(&mut self, ctx: &egui::Context, session: &Session) {
        self.remember_navigation(session);
        if let Some(bar) = &mut self.search {
            bar.focused = false;
            let field = field_id(ctx);
            ctx.memory_mut(|m| m.surrender_focus(field));
        }
    }

    pub(super) fn take_activation(&mut self, session: &Session) -> bool {
        self.search.as_mut().and_then(|bar| bar.activate.take())
            == Some(session.current_occurrence())
            && self.available(session)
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
            bar.folder_place = None;
            bar.dirty = true;
        }
        if hold && !first {
            if bar.dirty || session.searching() {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
            return false;
        }
        let edited = std::mem::take(&mut bar.dirty);
        let text_edited = std::mem::take(&mut bar.text_edited) && !first;
        let follow = bar
            .edit_selection
            .take()
            .and_then(|file| session.position_of(file));
        if text_edited {
            self.viewport = egui::Vec2::ZERO;
        }
        let root = (self.folders.active && bar.filter.searches_names() && session.len() > 0)
            .then(|| self.folders.collection_root(session));
        let changed = edited || root != bar.folder_root.as_deref();
        if changed {
            bar.folder_root = root.map(std::path::Path::to_owned);
            bar.pending_move = None;
            if edited {
                self.folders.begin_search(first, text_edited);
            }
            session.set_filter(bar.filter.clone());
            self.anchor = None;
            if follow.is_none() {
                self.offset = 0.;
            }
            // Switching views reruns the same query. Its saved selection may be
            // beyond the first batch of matches in the destination view.
            let selection = if edited {
                follow
            } else {
                self.folders
                    .saved_selection()
                    .and_then(|file| session.position_of(file))
            };
            if let Some(index) = selection {
                session.select(index);
                session.keep_search_selection(if text_edited {
                    SearchSelection::Follow
                } else {
                    SearchSelection::Restore
                });
            } else if first && !self.follow_top {
                session.keep_search_selection(SearchSelection::Restore);
            } else {
                self.follow_top = true;
            }
        }
        if !changed && !session.searching() {
            return false;
        }
        if self.folders.active {
            session.advance_search_with_folders(|path, filter| {
                self.folders.matches_folder(path, filter)
            });
        } else {
            session.advance_search();
        }
        if session.searching() {
            ctx.request_repaint();
        }
        // Resolve the initial image once. A later rename may intentionally
        // leave the open image outside the results.
        if self.visible || bar.restoring_image {
            let hits = session.matches();
            if bar.restoring_image {
                if hits.len() == 0 && session.searching() {
                    return true;
                }
                bar.restoring_image = false;
                self.visible = hits.len() == 0;
            }
            let missing = hits.position(session.index()).is_none();
            if follow.is_some() {
                self.follow_top = missing;
            }
            if hits.len() > 0 && (self.follow_top || missing) {
                session.select(hits.session_index(0));
            }
            if self.visible {
                self.restore_anchor(session);
            }
        }
        true
    }
}

impl Position {
    pub fn saved_filter(&self) -> Option<&Filter> {
        self.search.as_ref().map(|bar| &bar.filter)
    }
}

impl Gallery {
    pub fn saved_filter(&self) -> Option<&Filter> {
        self.search.as_ref().map(|bar| &bar.filter)
    }

    pub fn restoring_image(&self) -> bool {
        self.search.as_ref().is_some_and(|bar| bar.restoring_image)
    }

    pub fn restore_filter(&mut self, filter: Option<Filter>) {
        self.search = filter.map(|filter| Bar {
            filter,
            restoring_image: !self.visible,
            ..Bar::new()
        });
        self.follow_top = self.visible;
        self.reveal();
    }
}

// Keep the query and Escape destination, leaving focus, animation and editor
// undo buffers with the live UI.
pub(super) struct SavedSearch {
    folded: bool,
    filter: Filter,
    previous: Option<Place>,
    folder_place: Option<folders::Place>,
}

impl Gallery {
    pub(super) fn save_search(&self) -> Option<SavedSearch> {
        self.search.as_ref().map(|bar| SavedSearch {
            folded: bar.pill.folded(),
            filter: bar.filter.clone(),
            previous: bar.previous.clone(),
            folder_place: bar.folder_place.clone(),
        })
    }

    pub(super) fn revisit_search(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        saved: Option<SavedSearch>,
    ) {
        self.closing_search = None;
        let Some(saved) = saved else {
            if self.search.is_some() {
                self.reset_search(ctx);
                session.set_filter(Filter::default());
            }
            return;
        };
        if self.saved_filter() != Some(&saved.filter) {
            self.reset_search(ctx);
            self.search = Some(Bar {
                filter: saved.filter,
                ..Bar::new()
            });
        }
        self.update_search(ctx, session, false);
        let bar = self.search.as_mut().unwrap();
        bar.restore_presentation(ctx.input(|i| i.time), saved.folded);
        bar.previous = saved.previous;
        bar.folder_place = saved.folder_place;
        bar.pending_move = None;
    }
}
