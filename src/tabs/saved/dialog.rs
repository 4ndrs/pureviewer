use super::{Change, Library, PreviousTabs};
use crate::scrollbar::StyledScroll as _;
use crate::{
    Viewer,
    dialog::{self, Action as Role},
    tabs::{Command, editor},
};
use eframe::egui::{self, Context, Key, Modifiers, Ui, class::HasClasses as _, vec2};

mod manager;
enum Page {
    Search,
    Save(PreviousTabs),
    Update(usize, PreviousTabs),
    Manage(usize),
    Rename(usize),
    Delete(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Open(usize),
    Manage(usize),
    Rename(usize),
    Delete(usize),
    SaveAll,
    Update(usize),
    Submit,
    New,
    Settings,
    Cancel,
}

pub(in crate::tabs) struct Dialog {
    split: Option<manager::Manager>,
    library: Result<Library, String>,
    page: Page,
    query: String,
    results: Results,
    can_save: bool,
    tab_count: usize,
    name: String,
    cursor: usize,
    remember: bool,
    start: bool,
    error: Option<String>,
    previous_focus: Option<egui::Id>,
}

pub(in crate::tabs) fn consume(ctx: &Context) {
    ctx.input_mut(|input| {
        input.events.clear();
        input.smooth_scroll_delta = egui::Vec2::ZERO;
        input.raw.dropped_files.clear();
    });
}

impl Viewer {
    pub(crate) fn saved_open(&self) -> bool {
        self.tabs.saved.is_some() || self.tabs.actions.is_some()
    }

    pub(crate) fn saved_button(&mut self, ui: &mut Ui, blocked: bool, scale: f32) {
        egui::Panel::bottom("saved galleries")
            .show_separator_line(false)
            .resizable(false)
            .exact_size(crate::tabs::SAVED_HEIGHT)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                if crate::empty::reopen_button(
                    ui,
                    blocked,
                    scale,
                    "Saved galleries…",
                    crate::empty::Icon::Saved,
                )
                .on_hover_text(if cfg!(target_os = "macos") {
                    "Command+K"
                } else {
                    "Ctrl+K"
                })
                .clicked()
                {
                    self.open_saved(ui.ctx(), Command::Saved);
                }
            });
    }

    pub(in crate::tabs) fn open_saved(&mut self, ctx: &Context, command: Command) {
        let library = self
            .store
            .as_ref()
            .ok_or_else(|| "Local storage is unavailable.".to_owned())
            .and_then(|store| {
                Library::load(store).map_err(|e| format!("Cannot read saved galleries. {e}"))
            });
        let mut dialog = Dialog {
            split: if matches!(command, Command::Manager(_) | Command::EditTab(_))
                || (crate::dialog_window::separate(ctx) && command == Command::SaveAll)
            {
                Some(manager::Manager::new(self, &command))
            } else {
                None
            },
            library,
            can_save: self.describe_tabs().is_some(),
            results: Results::default(),
            tab_count: self.tabs.inactive.len() + 1,
            page: Page::Search,
            query: String::new(),
            name: String::new(),
            cursor: 0,
            remember: true,
            start: true,
            error: None,
            previous_focus: ctx.memory(|m| m.focused()),
        };
        if command == Command::SaveAll {
            dialog.save_all(self, None);
        }
        self.tabs.saved = Some(dialog);
        consume(ctx);
        ctx.request_repaint();
    }
}

impl Dialog {
    fn save_all(&mut self, viewer: &Viewer, target: Option<usize>) {
        let Ok(library) = &self.library else { return };
        let Some(group) = viewer.describe_tabs() else {
            self.error = Some(
                "No reusable tabs. Empty tabs, pipes and unsupported paths are skipped.".into(),
            );
            return;
        };
        if let Some(i) = target {
            self.page = Page::Update(i, group);
        } else {
            self.name = library.suggest("My tab set");
            self.page = Page::Save(group);
        }
    }

    pub(in crate::tabs) fn show(&mut self, ctx: &Context, viewer: &mut Viewer) -> bool {
        if let Some(mut split) = self.split.take() {
            let keep = split.show(ctx, self, viewer);
            self.split = Some(split);
            consume(ctx);
            if !keep {
                viewer.restore_focus = self.previous_focus;
                ctx.request_repaint();
            }
            return keep;
        }
        let id = egui::Id::unique("saved galleries dialog").with(ctx.viewport_id());
        ctx.input_mut(|input| {
            input.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Enter,
                        repeat: true,
                        ..
                    }
                )
            })
        });
        let viewport = ctx.content_rect().size();
        let short = viewport.y < 200. || viewport.x < 236.;
        let space = dialog::available(viewport, short);
        let width = space.x.min(446.);
        let compact = space.x <= 583. || space.y < 334.;
        let (padding, _) = dialog::spacing(width, short, compact);
        let height = (space.y - 2. * padding).max(1.);
        let mut action = None;
        let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let modal = dialog::modal(ctx, id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure saved galleries");
                }
                dialog::apply(ui);
                ui.set_width(width);
                ui.set_max_height(space.y);
                egui::Frame::new()
                    .inner_margin(padding as i8)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(height)
                            .min_scrolled_height(1.)
                            .show_styled(ui, |ui| {
                                action = match &self.library {
                                    Err(message) => {
                                        ui.colored_label(ui.visuals().error_fg_color, message);
                                        ui.add(Role::Secondary.button(egui::Button::new("Close")))
                                            .clicked()
                                            .then_some(Action::Cancel)
                                    }
                                    Ok(_) if matches!(self.page, Page::Search) => {
                                        self.search(ui, height)
                                    }
                                    Ok(_) => self.form(ui, compact),
                                };
                                if let Some(message) = &self.error {
                                    let error =
                                        ui.colored_label(ui.visuals().error_fg_color, message);
                                    if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
                                        error.scroll_to_me_animation(
                                            None,
                                            egui::style::ScrollAnimation::none(),
                                        );
                                    }
                                }
                                dialog::reveal_focus(ui);
                            });
                    });
            });
        consume(ctx);
        if cancel || modal.backdrop_response.clicked() {
            action = Some(Action::Cancel);
        }
        let Some(action) = action else {
            return true;
        };
        ctx.request_repaint();
        self.error = None;
        self.start = true;
        ctx.memory_mut(|m| m.stop_text_input());
        let viewport = ctx.viewport_id();
        ctx.data_mut(|d| {
            for id in [
                egui::Id::unique("saved query"),
                egui::Id::unique("saved name"),
            ] {
                d.remove::<egui::text_edit::TextEditState>(id.with(viewport));
            }
        });
        match action {
            Action::Cancel => {
                viewer.restore_focus = self.previous_focus;
                return false;
            }
            Action::New => {
                viewer.apply_tab_command(ctx, Command::New);
                return false;
            }
            Action::Settings => {
                viewer.settings = Some(crate::settings::Dialog::open(ctx, viewer.store.as_ref()));
                return false;
            }
            Action::SaveAll => self.save_all(viewer, None),
            Action::Update(i) => self.save_all(viewer, Some(i)),
            Action::Manage(i) => self.page = Page::Manage(i),
            Action::Rename(i) => {
                self.name = self.library.as_ref().unwrap().items[i].name.clone();
                self.page = Page::Rename(i);
            }
            Action::Delete(i) => self.page = Page::Delete(i),
            Action::Open(i) => {
                let group = self.library.as_ref().unwrap().items[i].group.clone();
                viewer.add_saved(ctx, group);
                return false;
            }
            Action::Submit => match self.submit(viewer) {
                Ok(()) => {
                    viewer.restore_focus = self.previous_focus;
                    return false;
                }
                Err(e) if matches!(self.page, Page::Update(..)) => {
                    self.error = Some(format!("Cannot update saved gallery. {e}"));
                }
                Err(e) => self.error = Some(e.to_string()),
            },
        }
        true
    }

    fn submit(&self, viewer: &Viewer) -> std::io::Result<()> {
        let change = match &self.page {
            Page::Save(group) => Change::Save(&self.name, group, self.remember),
            Page::Update(i, group) => Change::Update(*i, group, self.remember),
            Page::Rename(i) => Change::Rename(*i, &self.name),
            Page::Delete(i) => Change::Delete(*i),
            _ => unreachable!(),
        };
        self.library
            .as_ref()
            .unwrap()
            .apply(viewer.store.as_ref().unwrap(), change)
    }

    fn search(&mut self, ui: &mut Ui, height: f32) -> Option<Action> {
        let mut action = None;
        let field = egui::Id::unique("saved query").with(ui.ctx().viewport_id());
        let focused = ui.memory(|m| m.has_focus(field));
        let key = |key| focused && ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let down = key(Key::ArrowDown);
        let up = key(Key::ArrowUp);
        if down || up {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        let enter = key(Key::Enter);
        let mut reset = self.start;
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .id(field)
                    .margin(7)
                    .desired_width((ui.available_width() - 48.).max(1.))
                    .hint_text("Find a saved gallery or command…"),
            );
            if response.changed() {
                self.cursor = 0;
                reset = true;
            }
            if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
                response.request_focus();
            }
            dialog::field_edge(ui, &response);
            if ui
                .add(Role::Secondary.button(egui::Button::new("×")))
                .on_hover_text("Dismiss")
                .clicked()
            {
                action = Some(Action::Cancel);
            }
        });
        let library = self.library.as_ref().unwrap();
        if reset {
            self.results = Results::filter(library, &self.query, self.can_save);
        }
        let count = self.results.choices.len();
        if self.results.rows.is_empty() {
            ui.label("No matches");
            return action;
        }
        if count > 0 {
            self.cursor = (self.cursor + count + usize::from(down) - usize::from(up)) % count;
        }
        let choice = self.results.choices.get(self.cursor).copied();
        let selected = choice.map(|(_, action)| action);
        let highlight = selected.filter(|_| ui.memory(|m| m.has_focus(field)));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("matches")
            .max_height((height - 78.).clamp(72., 320.));
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let row_height = ui.spacing().interact_size.y;
        let pitch = row_height + ui.spacing().item_spacing.y;
        scroll.show_styled_viewport(ui, |ui, viewport| {
            dialog::choices(ui);
            let rows = &self.results.rows;
            ui.set_height(pitch * rows.len() as f32 - ui.spacing().item_spacing.y);
            // Keep a tab stop on both sides, even across a caption and disabled Save.
            let start = ((viewport.top() / pitch).floor() as usize)
                .saturating_sub(3)
                .min(rows.len());
            let end = ((viewport.bottom() / pitch).ceil() as usize + 3).min(rows.len());
            if (up || down)
                && let Some((target, _)) = choice
            {
                let top = ui.cursor().min + vec2(0., pitch * target as f32);
                ui.scroll_to_rect(egui::Rect::from_min_size(top, vec2(1., row_height)), None);
            }
            ui.add_space(pitch * start as f32);
            ui.skip_ahead_auto_ids(start);
            for row in &rows[start..end] {
                if let Some(clicked) = row.show(ui, library, highlight, self.tab_count) {
                    action = Some(clicked);
                }
            }
            dialog::reveal_focus(ui);
        });
        if enter && selected.is_some() {
            action = selected;
        }
        ui.separator();
        ui.small("↑ ↓ Choose    ·    Enter Run    ·    Esc Dismiss");
        action
    }

    fn form(&mut self, ui: &mut Ui, compact: bool) -> Option<Action> {
        let mut action = None;
        let title = match self.page {
            Page::Save(_) => "Save all tabs",
            Page::Update(..) => "Update saved gallery",
            Page::Manage(_) => "Saved gallery",
            Page::Rename(_) => "Rename saved gallery",
            Page::Delete(_) => "Delete saved gallery?",
            Page::Search => unreachable!(),
        };
        dialog::heading(ui, title, compact);
        if matches!(self.page, Page::Save(_) | Page::Rename(_)) {
            action = self.name_field(ui);
        }
        let items = &self.library.as_ref().unwrap().items;
        match &self.page {
            Page::Delete(i) => {
                ui.label(&items[*i].name);
            }
            Page::Manage(i) | Page::Update(i, _) => {
                ui.add(egui::Label::new(&items[*i].name).truncate());
            }
            _ => {}
        }
        match &self.page {
            Page::Save(group) | Page::Update(_, group) => {
                if let Page::Update(i, _) = self.page {
                    ui.label(format!(
                        "Replace {} with {} from this window?",
                        tab_count(items[i].group.tabs.len()),
                        tab_count(group.tabs.len())
                    ));
                    ui.small("Includes all reusable tabs, even those opened separately.");
                }
                details(ui, group);
                if group.skipped > 0 {
                    ui.label(format!(
                        "Skipped {} · Empty, piped or unsupported inputs",
                        tab_count(group.skipped)
                    ));
                }
                dialog::switch(ui, &mut self.remember, "Remember current image");
                ui.small("Saves local paths, tab names, colors, search and sort. Folders reopen with their current contents.");
            }
            Page::Manage(i) => {
                details(ui, &items[*i].group);
                if ui
                    .add_enabled(
                        self.can_save,
                        Role::Secondary.button(egui::Button::new("Update from this window…")),
                    )
                    .clicked()
                {
                    action = Some(Action::Update(*i));
                }
                if !self.can_save {
                    ui.small(format!(
                        "No reusable tabs. Skipped {}.",
                        tab_count(self.tab_count)
                    ));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(Role::Secondary.button(egui::Button::new("Rename…")))
                        .clicked()
                    {
                        action = Some(Action::Rename(*i));
                    }
                    let delete = ui.add(Role::Risk.button(egui::Button::new("Delete…")));
                    if delete.clicked() {
                        action = Some(Action::Delete(*i));
                    }
                });
            }
            Page::Delete(_) => {
                ui.label("Open tabs, files and previous window recovery stay unchanged.");
            }
            _ => {}
        }
        ui.separator();
        self.form_buttons(ui).or(action)
    }
    fn name_field(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let field = egui::Id::unique("saved name").with(ui.ctx().viewport_id());
        if ui.memory(|m| m.has_focus(field)) && ui.input(|i| i.key_pressed(Key::Enter)) {
            action = Some(Action::Submit);
        }
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .id(field)
                .desired_width(f32::INFINITY)
                .margin(6)
                .hint_text("Name"),
        );
        if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.name)));
            state.store(ui.ctx(), field);
            response.request_focus();
        }
        dialog::field_edge(ui, &response);
        action
    }
    fn form_buttons(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        // Keep Cancel first in the tab order, especially on the delete page.
        ui.horizontal_wrapped(|ui| {
            let narrow = ui.available_width() < 236.;
            let width = if narrow {
                ui.spacing_mut().button_padding.x = 4.;
                ui.spacing_mut().item_spacing.x = 4.;
                52.
            } else {
                65.
            };
            let (label, choice, role) = match self.page {
                Page::Manage(i) => ("Add to this window", Action::Open(i), Role::Primary),
                Page::Update(..) => ("Update", Action::Submit, Role::Primary),
                Page::Delete(_) => ("Delete", Action::Submit, Role::ConfirmDelete),
                _ => ("Save", Action::Submit, Role::Primary),
            };
            let text = ui.painter().layout_no_wrap(
                label.into(),
                egui::TextStyle::Button.resolve(ui.style()),
                egui::Color32::WHITE,
            );
            let confirm_width = (text.size().x + 2. * ui.spacing().button_padding.x)
                .ceil()
                .max(width);
            let gap = ui.available_width() - width - confirm_width - ui.spacing().item_spacing.x;
            ui.add_space(gap.max(0.));
            let cancel = ui
                .add(Role::Secondary.button(egui::Button::new("Cancel").min_size(vec2(width, 0.))));
            if matches!(self.page, Page::Delete(_))
                && self.error.is_none()
                && !ui.is_sizing_pass()
                && std::mem::take(&mut self.start)
            {
                cancel.request_focus();
            }
            if cancel.clicked() {
                action = Some(Action::Cancel);
            }
            let confirm =
                ui.add(role.button(egui::Button::new(label).min_size(vec2(confirm_width, 0.))));
            if confirm.clicked() {
                action = Some(choice);
            }
        });
        action
    }
}

fn tab_count(count: usize) -> String {
    if count == 1 {
        "1 tab".to_owned()
    } else {
        format!("{count} tabs")
    }
}

fn details(ui: &mut Ui, group: &PreviousTabs) {
    egui::ScrollArea::vertical()
        .id_salt("tabs")
        .max_height(122.)
        .show_styled(ui, |ui| {
            for tab in &group.tabs {
                ui.horizontal(|ui| {
                    let color = tab
                        .color
                        .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
                        .unwrap_or(editor::COLORS[0].1);
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), egui::Sense::hover());
                    ui.painter().circle_filled(
                        dot.center(),
                        4.,
                        editor::marker(color, ui.visuals()),
                    );
                    let path = tab.inputs.first.to_string_lossy();
                    let text = tab
                        .name
                        .as_ref()
                        .map_or_else(|| path.to_string(), |name| format!("{name}  ·  {path}"));
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(path.as_ref());
                });
            }
        });
}

#[derive(Default)]
struct Results {
    rows: Vec<Row>,
    // Keyboard stops also include the manage button and skip unavailable commands.
    choices: Vec<(usize, Action)>,
}

enum Row {
    Caption(&'static str),
    Saved(usize),
    Command(&'static str, Action, bool),
}

impl Results {
    fn filter(library: &Library, query: &str, can_save: bool) -> Self {
        let q = query.trim().to_lowercase();
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let mut result = Self::default();
        for (index, item) in library.items.iter().enumerate() {
            if matches(&item.name)
                || item.group.tabs.iter().any(|tab| {
                    tab.name.as_deref().is_some_and(matches)
                        || (tab.name.is_none()
                            && tab.inputs.single_path().is_none()
                            && matches("Selection"))
                        || tab
                            .inputs
                            .input_paths()
                            .any(|p| matches(&p.to_string_lossy()))
                })
            {
                if result.rows.is_empty() {
                    result
                        .rows
                        .push(Row::Caption("Saved galleries  ·  Add to this window"));
                }
                let row = result.rows.len();
                result
                    .choices
                    .extend([(row, Action::Open(index)), (row, Action::Manage(index))]);
                result.rows.push(Row::Saved(index));
            }
        }
        let mut first = true;
        for (label, command, enabled) in [
            ("Save all tabs…", Action::SaveAll, can_save),
            ("New tab", Action::New, true),
            ("Window settings…", Action::Settings, true),
        ] {
            if matches(label) {
                if first {
                    result.rows.push(Row::Caption("Commands"));
                    first = false;
                }
                if enabled {
                    result.choices.push((result.rows.len(), command));
                }
                result.rows.push(Row::Command(label, command, enabled));
            }
        }
        result
    }
}

impl Row {
    fn show(
        &self,
        ui: &mut Ui,
        library: &Library,
        current: Option<Action>,
        window_tabs: usize,
    ) -> Option<Action> {
        let width = ui.available_width();
        let height = ui.spacing().interact_size.y;
        match *self {
            Row::Caption(text) => {
                ui.allocate_ui_with_layout(
                    vec2(width, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(text).small()).truncate());
                    },
                );
                None
            }
            Row::Saved(i) => {
                ui.horizontal(|ui| {
                    let item = &library.items[i];
                    let selected = current == Some(Action::Open(i));
                    let mut label = egui::text::LayoutJob::default();
                    for tab in item.group.tabs.iter().take(3) {
                        let color = tab
                            .color
                            .map(|[r, g, b]| egui::Color32::from_rgb(r, g, b))
                            .unwrap_or(editor::COLORS[0].1);
                        label.append(
                            "● ",
                            0.,
                            egui::TextFormat::simple(
                                egui::TextStyle::Small.resolve(ui.style()),
                                editor::marker(color, ui.visuals()),
                            ),
                        );
                    }
                    label.append(
                        &item.name,
                        4.,
                        egui::TextFormat::simple(
                            egui::TextStyle::Button.resolve(ui.style()),
                            egui::Color32::PLACEHOLDER,
                        ),
                    );
                    let count = tab_count(item.group.tabs.len());
                    let button = egui::Button::new(label)
                        .right_text(count)
                        .truncate()
                        .with_class_if(egui::Button::CLASS_SELECTED, selected)
                        .frame_when_inactive(selected);

                    let open = ui
                        .add_sized(
                            [(width - 30. - ui.spacing().item_spacing.x).max(1.), height],
                            button,
                        )
                        .on_hover_text(&item.name);
                    if selected {
                        dialog::blue_edge(ui, &open);
                    }
                    if open.clicked() {
                        return Some(Action::Open(i));
                    }
                    let selected = current == Some(Action::Manage(i));
                    let manage = ui
                        .add_sized(
                            [30., height],
                            egui::Button::new("…")
                                .with_class_if(egui::Button::CLASS_SELECTED, selected),
                        )
                        .on_hover_text("Manage saved gallery");
                    if selected {
                        dialog::blue_edge(ui, &manage);
                    }
                    manage.clicked().then_some(Action::Manage(i))
                })
                .inner
            }
            Row::Command(label, choice, enabled) => {
                let selected = current == Some(choice);
                let button = egui::Button::new(label)
                    .right_text("")
                    .truncate()
                    .min_size(vec2(width, height))
                    .with_class_if(egui::Button::CLASS_SELECTED, selected)
                    .frame_when_inactive(selected);
                let command = ui.add_enabled(enabled, button).on_disabled_hover_text(
                    if choice == Action::SaveAll && window_tabs > 1 {
                        format!("None of the {window_tabs} tabs can be saved.")
                    } else {
                        "This tab has no reusable inputs.".to_owned()
                    },
                );
                if selected {
                    dialog::blue_edge(ui, &command);
                }
                command.clicked().then_some(choice)
            }
        }
    }
}
