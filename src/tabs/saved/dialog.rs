use super::{Change, Library, PreviousTabs};
use crate::{
    Viewer,
    tabs::{Command, editor},
};
use eframe::egui::{self, Context, Key, Modifiers, Ui, vec2};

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

fn consume(ctx: &Context) {
    ctx.input_mut(|input| {
        input.events.clear();
        input.smooth_scroll_delta = egui::Vec2::ZERO;
        input.raw.dropped_files.clear();
    });
}

impl Viewer {
    pub(crate) fn saved_open(&self) -> bool {
        self.tabs.saved.is_some()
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
        let size = (ctx.content_rect().size() - vec2(40., 40.)).max(vec2(1., 1.));
        let mut action = None;
        let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(crate::appearance::dialog(ctx).inner_margin(12))
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure saved galleries");
                }
                ui.set_width(size.x.min(414.));
                ui.set_max_height(size.y);
                ui.spacing_mut().item_spacing = vec2(6., 7.);
                ui.spacing_mut().interact_size.y = 26.;
                egui::ScrollArea::vertical()
                    .max_height(size.y)
                    .min_scrolled_height(1.)
                    .show(ui, |ui| {
                        action = match &self.library {
                            Err(message) => {
                                ui.colored_label(ui.visuals().error_fg_color, message);
                                ui.button("Close").clicked().then_some(Action::Cancel)
                            }
                            Ok(_) if matches!(self.page, Page::Search) => self.search(ui, size.y),
                            Ok(_) => self.form(ui),
                        };
                        if let Some(message) = &self.error {
                            let error = ui.colored_label(ui.visuals().error_fg_color, message);
                            if !ui.is_sizing_pass() && std::mem::take(&mut self.start) {
                                error.scroll_to_me_animation(
                                    None,
                                    egui::style::ScrollAnimation::none(),
                                );
                            }
                        }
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
            Action::Submit => {
                let change = match &self.page {
                    Page::Save(group) => Change::Save(&self.name, group, self.remember),
                    Page::Update(i, group) => Change::Update(*i, group, self.remember),
                    Page::Rename(i) => Change::Rename(*i, &self.name),
                    Page::Delete(i) => Change::Delete(*i),
                    _ => unreachable!(),
                };
                match self
                    .library
                    .as_ref()
                    .unwrap()
                    .apply(viewer.store.as_ref().unwrap(), change)
                {
                    Ok(()) => {
                        viewer.restore_focus = self.previous_focus;
                        return false;
                    }
                    Err(e) if matches!(self.page, Page::Update(..)) => {
                        self.error = Some(format!("Cannot update saved gallery. {e}"));
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        }
        true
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
            if ui.button("×").on_hover_text("Dismiss").clicked() {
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
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("matches")
            .max_height((height - 78.).clamp(72., 320.));
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let pitch = 28. + ui.spacing().item_spacing.y;
        scroll.show_rows(ui, 28., self.results.rows.len(), |ui, range| {
            if (up || down)
                && let Some((target, _)) = choice
            {
                let top = ui.cursor().min + vec2(0., pitch * (target as f32 - range.start as f32));
                ui.scroll_to_rect(egui::Rect::from_min_size(top, vec2(1., 28.)), None);
            }
            for row in &self.results.rows[range] {
                if let Some(clicked) = row.show(ui, library, selected, self.tab_count) {
                    action = Some(clicked);
                }
            }
        });
        if enter && selected.is_some() {
            action = selected;
        }
        ui.separator();
        ui.small("↑ ↓ Choose    ·    Enter Run    ·    Esc Dismiss");
        action
    }

    fn form(&mut self, ui: &mut Ui) -> Option<Action> {
        let items = &self.library.as_ref().unwrap().items;
        let mut action = None;
        let title = match self.page {
            Page::Save(_) => "Save all tabs",
            Page::Update(..) => "Update saved gallery",
            Page::Manage(_) => "Saved gallery",
            Page::Rename(_) => "Rename saved gallery",
            Page::Delete(_) => "Delete saved gallery?",
            Page::Search => unreachable!(),
        };
        ui.strong(title);
        if matches!(self.page, Page::Save(_) | Page::Rename(_)) {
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
        }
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
                ui.checkbox(&mut self.remember, "Remember current image");
                ui.small("Saves local paths, tab names, colors, search and sort. Folders reopen with their current contents.");
            }
            Page::Manage(i) => {
                details(ui, &items[*i].group);
                if ui
                    .add_enabled(self.can_save, egui::Button::new("Update from this window…"))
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
                    if ui.button("Rename…").clicked() {
                        action = Some(Action::Rename(*i));
                    }
                    if ui.button("Delete…").clicked() {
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
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                action = Some(Action::Cancel);
            }
            let (label, choice) = match self.page {
                Page::Manage(i) => ("Add to this window", Action::Open(i)),
                Page::Update(..) => ("Update", Action::Submit),
                Page::Delete(_) => ("Delete", Action::Submit),
                _ => ("Save", Action::Submit),
            };
            if ui.add(egui::Button::new(label).selected(true)).clicked() {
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
        .show(ui, |ui| {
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
        match *self {
            Row::Caption(text) => {
                ui.allocate_ui_with_layout(
                    vec2(width, 28.),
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
                            ui.visuals().text_color(),
                        ),
                    );
                    let count = tab_count(item.group.tabs.len());
                    let button = egui::Button::new(label)
                        .shortcut_text(count)
                        .truncate()
                        .selected(selected)
                        .frame_when_inactive(selected);

                    if ui
                        .add_sized([(width - 36.).max(1.), 28.], button)
                        .on_hover_text(&item.name)
                        .clicked()
                    {
                        return Some(Action::Open(i));
                    }
                    ui.add_sized(
                        [30., 28.],
                        egui::Button::new("…").selected(current == Some(Action::Manage(i))),
                    )
                    .on_hover_text("Manage saved gallery")
                    .clicked()
                    .then_some(Action::Manage(i))
                })
                .inner
            }
            Row::Command(label, choice, enabled) => {
                let selected = current == Some(choice);
                let button = egui::Button::new(label)
                    .right_text("")
                    .truncate()
                    .min_size(vec2(width, 28.))
                    .selected(selected)
                    .frame_when_inactive(selected);
                ui.add_enabled(enabled, button)
                    .on_disabled_hover_text(if choice == Action::SaveAll && window_tabs > 1 {
                        format!("None of the {window_tabs} tabs can be saved.")
                    } else {
                        "This tab has no reusable inputs.".to_owned()
                    })
                    .clicked()
                    .then_some(choice)
            }
        }
    }
}
