//! One manager per viewer. A row is inspected before the user commits a switch.
mod detail;
mod locations;
mod sidebar;
#[cfg(test)]
mod tests;
use super::*;
use crate::tabs::quick;
use crate::{dialog_window as desktop, menu::classic::Colors};
use egui::{Align, Align2, Button, Color32, FontId, Layout, Rect, RichText, Sense, UiBuilder};

pub(super) struct Manager {
    quick: bool,
    saved: bool,
    index: [usize; 2],
    filter: [String; 2],
    locations: Vec<locations::Locations>,
    detail: bool,
    edit: Option<editor::Editor>,
    popup: Option<quick::Menu>,
    discard: bool,
    reveal: bool,
    first: bool,
    dragged: Option<usize>,
    closing: bool,
    close_owner: bool,
    original: Option<(String, bool)>,
}
enum Step {
    Wait,
    Back,
    Close,
    Edit(usize),
    CommitEdit,
    SaveAll,
    Open,
    CloseTab(usize),
    Move(usize, usize),
    Form(Action),
    Discard,
}
fn area(ui: &mut Ui, rect: Rect, horizontal: bool) -> Ui {
    let layout = if horizontal {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::top_down(Align::Min)
    };
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}
fn action(ui: &mut Ui, label: &str, role: Role) -> bool {
    ui.add(role.button(Button::new(label).min_size(vec2(68., 31.))))
        .clicked()
}
fn line(ui: &Ui, rect: Rect) {
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}
fn header(ui: &Ui, rect: Rect, title: &str) {
    ui.painter().text(
        rect.center_top() + vec2(0., 22.),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(16.),
        ui.visuals().text_color(),
    );
}
fn tab_label(t: &crate::tabs::recovery::Collection) -> String {
    if let Some(name) = &t.name {
        return name.clone();
    }
    let Some((path, _)) = t.inputs.single_path() else {
        return "Selection".into();
    };
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Manager {
    pub(super) fn new(viewer: &Viewer, c: &Command) -> Self {
        let i = match *c {
            Command::Manager(Some(i)) | Command::EditTab(i) => i,
            _ => viewer.active_tab(),
        };
        let quick = matches!(c, Command::EditTab(_));
        Self {
            quick,
            saved: false,
            index: [i, 0],
            filter: Default::default(),
            locations: Vec::new(),
            detail: false,
            edit: quick.then(|| Self::editor(viewer, i)),
            popup: None,
            discard: false,
            reveal: true,
            first: true,
            dragged: None,
            closing: false,
            close_owner: false,
            original: None,
        }
    }
    fn editor(v: &Viewer, i: usize) -> editor::Editor {
        let row = v.tab_row(i);
        editor::Editor::new(i, row.name, row.color, false)
    }
    pub(super) fn dirty(&self, d: &Dialog) -> bool {
        self.edit.as_ref().is_some_and(editor::Editor::dirty)
            || self
                .original
                .as_ref()
                .is_some_and(|(name, remember)| name != &d.name || *remember != d.remember)
    }

    pub(super) fn show(&mut self, ctx: &Context, d: &mut Dialog, v: &mut Viewer) -> bool {
        if self.original.is_none() && !matches!(d.page, Page::Search) {
            self.original = Some((d.name.clone(), d.remember));
        }
        // Intercept the owner's close before it reaches the recent-write queue.
        if self.dirty(d) && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            let owner = ctx.viewport_id();
            ctx.input_mut(|input| {
                if let Some(viewport) = input.raw.viewports.get_mut(&owner) {
                    viewport
                        .events
                        .retain(|e| !matches!(e, egui::ViewportEvent::Close));
                }
            });
            self.discard = true;
            self.closing = true;
            self.close_owner = true;
            ctx.request_repaint();
        }
        let (window, size) = if self.quick {
            (desktop::EDIT_TAB, [402., 226.])
        } else {
            (desktop::MANAGER, [820., 542.])
        };
        let step = desktop::window(ctx, window, size, !self.quick, |ui| {
            dialog::apply(ui);
            let rect = ui.ctx().content_rect();
            let step = self.draw(ui, rect, d, v);
            dialog::reveal_focus(ui);
            if !matches!(step, Step::Wait) {
                ui.ctx().request_repaint();
            }
            step
        })
        .unwrap_or(Step::Close);
        self.apply(ctx, d, v, step)
    }

    fn apply(&mut self, ctx: &Context, d: &mut Dialog, v: &mut Viewer, step: Step) -> bool {
        if matches!(step, Step::Wait) {
            return true;
        }
        ctx.request_repaint();
        let dirty = self.dirty(d);
        if matches!(step, Step::Back | Step::Close) && dirty && !self.discard {
            self.discard = true;
            self.closing = matches!(step, Step::Close);
            return true;
        }
        if self.discard && matches!(step, Step::Close | Step::Back) {
            self.discard = false;
            self.close_owner = false;
            return true;
        }
        if matches!(step, Step::Discard) && self.closing {
            if self.close_owner {
                v.recent.close_window(ctx);
            }
            return false;
        }
        let was_form = self.edit.is_some() || !matches!(d.page, Page::Search);
        d.error = None;
        d.start = true;
        if matches!(
            step,
            Step::Edit(_) | Step::Form(Action::Update(_) | Action::Rename(_) | Action::Delete(_))
        ) {
            self.reveal = true;
        }
        match step {
            Step::Wait => {}
            Step::Discard | Step::Back | Step::Form(Action::Cancel) => {
                self.discard = false;
                self.original = None;
                self.first = true;
                if self.quick {
                    return false;
                }
                if was_form {
                    self.edit = None;
                    d.page = Page::Search;
                } else if self.detail {
                    self.detail = false;
                    self.reveal = true;
                } else {
                    return false;
                }
            }
            Step::Close => return false,
            Step::Edit(i) => {
                self.detail = true;
                self.index[0] = i;
                self.edit = Some(Self::editor(v, i));
            }
            Step::CommitEdit => {
                let e = self.edit.take().unwrap();
                self.first = true;
                if !self.quick
                    && !self.locations[self.index[0]].matched()
                    && !e
                        .name
                        .to_lowercase()
                        .contains(&self.filter[0].trim().to_lowercase())
                {
                    self.filter[0].clear();
                    self.reveal = true;
                }
                v.apply_tab_command(
                    ctx,
                    Command::Customize(self.index[0], e.name.trim().to_owned(), e.color),
                );
                if self.quick {
                    return false;
                }
            }
            Step::Move(from, to) => {
                v.apply_tab_command(ctx, Command::Move(from, to));
                self.index[0] = to;
                self.reveal = true;
            }
            Step::CloseTab(i) => {
                if v.tab_count() > 1 {
                    v.apply_tab_command(ctx, Command::CloseAt(i));
                    d.can_save = v.can_save_tabs();
                    self.index[0] = v.active_tab();
                    self.detail = false;
                    self.reveal = true;
                } else {
                    v.apply_tab_command(ctx, Command::Close);
                    return false;
                }
            }
            Step::SaveAll => {
                d.remember = true;
                d.save_all(v, None);
            }
            Step::Open => {
                if self.saved {
                    if let Ok(lib) = &d.library {
                        v.add_saved(ctx, lib.items[self.index[1]].group.clone());
                    }
                } else {
                    v.apply_tab_command(ctx, Command::Select(self.index[0]));
                }
                return false;
            }
            Step::Form(Action::Update(i)) => {
                d.remember = d.library.as_ref().unwrap().items[i]
                    .group
                    .tabs
                    .iter()
                    .any(|t| t.selected.is_some());
                d.save_all(v, Some(i));
            }
            Step::Form(Action::Rename(i)) => {
                d.name = d.library.as_ref().unwrap().items[i].name.clone();
                d.page = Page::Rename(i);
            }
            Step::Form(Action::Delete(i)) => d.page = Page::Delete(i),
            Step::Form(Action::Submit) => match d.submit(v) {
                Err(e) => d.error = Some(e.to_string()),
                Ok(()) => {
                    if matches!(d.page, Page::Save(_)) {
                        self.index[1] = d.library.as_ref().unwrap().items.len();
                        self.filter[1].clear();
                        self.reveal = true;
                    }
                    if matches!(d.page, Page::Delete(_)) {
                        self.detail = false;
                    }
                    self.original = None;
                    self.first = true;
                    self.saved = true;
                    d.library = Library::load(v.store.as_ref().unwrap()).map_err(|e| e.to_string());
                    if let Page::Rename(i) | Page::Update(i, _) = d.page {
                        self.index[1] = i;
                        if let Ok(lib) = &d.library
                            && lib.items.get(i).is_some_and(|item| {
                                !item.matches(&self.filter[1].trim().to_lowercase())
                            })
                        {
                            self.filter[1].clear();
                        }
                        self.reveal = true;
                    }
                    d.page = Page::Search;
                }
            },
            Step::Form(_) => {}
        }
        true
    }
    fn draw(&mut self, ui: &mut Ui, r: Rect, d: &mut Dialog, v: &Viewer) -> Step {
        let ctx = ui.ctx().clone();
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter,
                        repeat: true,
                        ..
                    }
                )
            })
        });
        if !self.discard && self.edit.as_mut().is_some_and(|e| e.pick_color(&ctx)) {
            ui.disable();
        }
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let narrow = r.width() < 685.;

        if let Some(menu) = &mut self.popup {
            let result = menu.poll(&ctx);
            ui.disable();
            if let Some(choice) = result {
                self.popup = None;
                ctx.request_repaint();
                use quick::Choice::*;
                return match choice {
                    Some(Rename(i)) => Step::Form(Action::Rename(i)),
                    Some(Delete(i)) => Step::Form(Action::Delete(i)),
                    Some(Edit(i)) => Step::Edit(i),
                    Some(Close(i)) => Step::CloseTab(i),
                    _ => Step::Wait,
                };
            }
        }
        if !narrow {
            self.detail = false;
        }
        let form = !matches!(d.page, Page::Search);
        let editing = self.edit.is_some() || form;
        let bounds = r.with_min_y(r.top() + if self.quick { 46. } else { 55. });
        let side = bounds.with_max_x(if narrow {
            bounds.right()
        } else {
            bounds.left() + 292.
        });
        let right = if narrow {
            bounds
        } else {
            bounds.with_min_x(side.right() + 1.)
        };
        if self.quick {
            header(ui, r, "Edit Tab");
        } else {
            if !narrow {
                let backdrop = r.with_max_x(side.right());
                let bg = if ui.visuals().dark_mode {
                    Color32::from_rgb(39, 39, 42)
                } else {
                    Color32::from_rgb(234, 235, 239)
                };
                ui.painter().rect_filled(backdrop, 0., bg);
                ui.painter().vline(
                    side.right(),
                    r.y_range(),
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
            }
            line(ui, right);
            let section = match d.page {
                Page::Save(_) => "Save All Tabs",
                Page::Update(..) => "Update Gallery",
                Page::Rename(_) => "Rename Gallery",
                Page::Delete(_) => "Delete Gallery",
                _ if self.edit.is_some() => "Edit Tab",
                _ if self.saved => "Saved Galleries",
                _ => "Open Tabs",
            };
            let mut title = area(
                ui,
                Rect::from_min_max(
                    egui::pos2(
                        if narrow {
                            r.left() + 88.
                        } else {
                            right.left() + 21.
                        },
                        r.top(),
                    ),
                    right.right_top(),
                ),
                true,
            );
            dialog::heading(&mut title, "Tab Manager", false);
            title.label(RichText::new(format!("›  {section}")).size(15.).weak());
        }
        if self.quick
            && !self.discard
            && let Some(e) = &mut self.edit
        {
            let size = vec2(378_f32.min(bounds.width() - 32.), 156.);
            let mut edit = area(ui, Rect::from_center_size(bounds.center(), size), false);
            return Self::edit_fields(&mut edit, e);
        }
        if escape && self.popup.is_none() {
            return Step::Back;
        }
        if !self.quick {
            self.locations.resize_with(v.tab_count(), Default::default);
            for (i, locations) in self.locations.iter_mut().enumerate() {
                locations.update(v.tab_details(i));
            }
        }
        let mut step = Step::Wait;
        if !self.quick && (!narrow || !(self.detail || editing)) {
            let side = if narrow {
                side
            } else {
                side.with_min_y(r.top() + 46.)
            };
            let (action, has_selection) = self.sidebar(ui, side, d, v, editing);
            if !has_selection {
                if !narrow {
                    ui.painter().text(
                        right.center(),
                        Align2::CENTER_CENTER,
                        "No selection",
                        FontId::proportional(15.),
                        Colors::new(ui.visuals().dark_mode).soft,
                    );
                }
                return action;
            }
            step = action;
        }
        if self.discard {
            let mut u = area(ui, right.shrink(16.), false);
            u.vertical_centered(|ui| {
                ui.heading("Discard your changes?");
                ui.label(if self.close_owner {
                    "Discarding will also close the viewer."
                } else {
                    "Your edits haven’t been saved."
                });
            });
            u.add_space(16.);
            return u
                .horizontal(|ui| {
                    ui.add_space((ui.available_width() / 2. - 115.).max(0.));
                    if action(ui, "Keep Editing", Role::Secondary) || escape {
                        Step::Back
                    } else if action(ui, "Discard", Role::ConfirmDelete) {
                        Step::Discard
                    } else {
                        Step::Wait
                    }
                })
                .inner;
        }
        if form {
            return Self::gallery_form(ui, right, d);
        }
        if !narrow || self.detail || editing {
            let next = self.inspector(ui, right, narrow, d, v);
            if !matches!(next, Step::Wait) {
                step = next;
            }
        }
        step
    }
    fn actions(&mut self, ui: &Ui, d: &Dialog, v: &Viewer) {
        let i = self.index[self.saved as usize];
        let name = if self.saved {
            d.library.as_ref().unwrap().items[i].name.clone()
        } else {
            v.tab_title(i)
        };
        let items = if self.saved {
            quick::Items::Saved(i)
        } else {
            quick::Items::Inspected(i)
        };
        self.popup = Some(quick::Menu::new(ui.ctx(), &name, items));
    }
}
