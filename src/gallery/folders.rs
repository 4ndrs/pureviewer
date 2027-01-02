use super::*;
use std::path::{Path, PathBuf};

mod history;
mod listing;
mod paint;
use crate::session::Filter;
use egui::{Align2, FontId, Pos2, pos2, vec2};
use listing::{Cell, Folder, Listing, common_root};
use pureviewer::{discovery::Sort, shortcuts::Action};

#[derive(PartialEq)]
struct Contents {
    session: u64,
    order: u64,
    loaded: usize,
}

impl Contents {
    fn of(session: &Session) -> Self {
        Self {
            session: session.session_id,
            order: session.order_id,
            loaded: session.len(),
        }
    }
}

#[derive(PartialEq)]
struct Version {
    contents: Contents,
    matches: usize,
    sort: Sort,
    filter: Option<Filter>,
}

#[derive(Clone, Copy)]
struct FlatPlace {
    file: Occurrence,
    offset: f32,
    follow_top: bool,
    anchor: Option<Anchor>,
}

#[derive(Default, Clone)]
pub(super) struct Place {
    selected: usize,
    selection_visible: bool,
    offset: f32,
    file: Option<Occurrence>,
    folder: Option<PathBuf>,
}

enum SearchTarget {
    First,
    Folder(PathBuf),
    File(Occurrence),
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) active: bool,
    pub(super) pressed: Option<Pos2>,
    search_target: Option<SearchTarget>,
    root: PathBuf,
    here: PathBuf,
    version: Option<Version>,
    root_contents: Option<Contents>,
    cells: Listing,
    base: std::sync::OnceLock<PathBuf>,
    selected: usize,
    selection_visible: bool,
    focus: Option<Occurrence>,
    pub(super) offset: f32,
    history: history::History,
    places: HashMap<PathBuf, Place>,
    flat: Option<FlatPlace>,
    restoring: Option<PathBuf>,
    resume: Option<Place>,
    pub(super) opened: bool,
}

struct Navigation {
    reveal: bool,
    open: bool,
    navigated: bool,
}

impl Browser {
    pub(super) fn begin_search(&mut self, first: bool, text_edited: bool) {
        self.resume = None;
        self.search_target = (self.active && !first).then(|| {
            if text_edited {
                self.selection_visible = true;
                // Further typing can arrive before the chosen folder does.
                if let Some(SearchTarget::Folder(path)) = self.search_target.take() {
                    return SearchTarget::Folder(path);
                }
                if let Some(path) = self.selected_folder() {
                    return SearchTarget::Folder(path);
                }
                if let Some(file) = self.focus {
                    return SearchTarget::File(file);
                }
            }
            SearchTarget::First
        });
    }

    pub(super) fn saved_selection(&self) -> Option<Occurrence> {
        if self.active {
            self.focus
        } else {
            self.flat.as_ref().map(|p| p.file)
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.version = None;
        self.root_contents = None;
    }

    fn base(&self) -> &Path {
        self.base
            .get_or_init(|| std::env::current_dir().unwrap_or_default())
    }

    // Search needs the same root as the tiles before publishing its first batch.
    pub(super) fn collection_root(&mut self, session: &Session) -> &Path {
        let contents = Contents::of(session);
        if self.root_contents.as_ref() != Some(&contents) {
            self.root = common_root(session, self.base());
            self.root_contents = Some(contents);
        }
        &self.root
    }

    pub(super) fn matches_folder(&self, path: &Path, filter: &Filter) -> bool {
        listing::resolved(self.base(), path)
            .strip_prefix(&self.root)
            .ok()
            .and_then(Path::parent)
            .is_some_and(|folders| folders.iter().any(|name| filter.matches_name(name)))
    }

    fn navigate(
        &mut self,
        ctx: &egui::Context,
        grid: &Grid,
        session: &Session,
        menu: bool,
        activate: bool,
    ) -> Navigation {
        let count = self.cells.len();
        let mut reveal = false;
        let mut navigated = false;
        let mut open = activate && !matches!(self.cells.get(self.selected), Some(Cell::Up));
        if std::mem::take(&mut self.opened) {
            reveal = self.follow_image(session);
        }
        if !menu && count > 0 && !ctx.egui_wants_keyboard_input() {
            ctx.input(|i| {
                for e in &i.events {
                    let Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        ..
                    } = e
                    else {
                        continue;
                    };
                    if !modifiers.is_none() {
                        continue;
                    }
                    if *key == Key::Enter {
                        open = true;
                        break;
                    }
                    let Some(next) = grid.step(*key, self.selected, count) else {
                        continue;
                    };
                    self.selected = next;
                    navigated = true;
                    reveal = true;
                }
            });
        }
        Navigation {
            reveal,
            open,
            navigated,
        }
    }

    fn destination(&self) -> Option<PathBuf> {
        match self.cells.get(self.selected) {
            Some(Cell::Up) => self.here.parent().map(Path::to_owned),
            Some(Cell::Folder(folder)) => Some(folder.path.clone()),
            _ => None,
        }
    }

    // Image steps happen while the grid is hidden. Keep the saved search
    // position on the occurrence the user last saw, including repeated paths.
    pub(super) fn follow_image(&mut self, session: &Session) -> bool {
        let Some(position) = self.cells.position(session.index()) else {
            return false;
        };
        self.selected = position;
        self.focus = Some(session.current_occurrence());
        self.selection_visible = true;
        true
    }

    fn select_file(&mut self, session: &mut Session) {
        self.focus = self.selected_file().map(|index| {
            session.select(index);
            session.occurrence(index)
        });
    }

    pub(super) fn refresh(&mut self, session: &Session, filter: Option<Filter>) {
        // A partial result can be shorter than the saved scroll range or
        // omit the selected folder. Restore once the full list is available.
        if !session.searching()
            && let Some(place) = self.resume.take()
        {
            self.restore(place);
        }
        let version = Version {
            contents: Contents::of(session),
            matches: session.matches().len(),
            sort: session.sort(),
            filter,
        };
        if self.version.as_ref() == Some(&version) {
            if !session.searching() {
                self.search_target = None;
            }
            return;
        }
        if session.len() == 0 {
            self.cells = Listing::default();
            self.version = None;
            return;
        }
        let focus = self.restoring.take().or_else(|| self.selected_folder());
        self.collection_root(session);
        if self.here.as_os_str().is_empty() || !self.here.starts_with(&self.root) {
            self.here.clone_from(&self.root);
        }
        self.cells = Listing::new(session, self.base(), &self.root, &self.here);
        if let Some(target) = self.search_target.take() {
            let position = match &target {
                SearchTarget::First => None,
                SearchTarget::Folder(path) => self.cells.folder_position(path),
                SearchTarget::File(id) => session
                    .position_of(*id)
                    .and_then(|i| self.cells.position(i)),
            };
            // An empty batch can leave no visible cell until the target arrives.
            if position.is_some() {
                self.selection_visible = true;
            }
            self.selected = position.unwrap_or_else(|| {
                self.offset = 0.;
                usize::from(self.here != self.root)
            });
            self.focus = None;
            // A folder may only appear in a later batch. A selected file is
            // already checked by the session, even beyond the scanned prefix.
            if position.is_none() && session.searching() {
                if matches!(target, SearchTarget::Folder(_)) {
                    self.search_target = Some(target);
                } else {
                    // Later folders precede direct files. Follow the first tile
                    // until the scan finishes or the user moves.
                    self.search_target = Some(SearchTarget::First);
                }
            }
        } else if let Some(path) = focus {
            if let Some(n) = self.cells.folder_position(&path) {
                self.selected = n;
            } else if session.reordering_matches() {
                // A sort can move this folder beyond the rebuilt prefix.
                // Keep its identity until it returns or the user moves.
                self.search_target = Some(SearchTarget::Folder(path));
            }
        } else if let Some(id) = self.focus
            && let Some(index) = session.position_of(id)
            && let Some(n) = self.cells.position(index)
        {
            self.selected = n;
        }
        self.selected = self.selected.min(self.cells.len().saturating_sub(1));
        self.version = Some(version);
    }

    fn selected_folder(&self) -> Option<PathBuf> {
        match self.cells.get(self.selected) {
            Some(Cell::Folder(f)) => Some(f.path.clone()),
            _ => None,
        }
    }

    pub(super) fn place(&self) -> Place {
        Place {
            selected: self.selected,
            selection_visible: self.selection_visible,
            offset: self.offset,
            file: self.focus,
            folder: self.selected_folder(),
        }
    }

    pub(super) fn restore(&mut self, place: Place) {
        self.resume = None;
        self.selected = place.selected;
        self.selection_visible = place.selection_visible;
        self.offset = place.offset;
        self.focus = place.file;
        self.restoring = place.folder;
        self.search_target = None;
        self.cells = Listing::default();
        self.version = None;
    }

    fn visit(&mut self, path: PathBuf) {
        self.places.insert(self.here.clone(), self.place());
        self.here = path;
        let saved = self.places.remove(&self.here).unwrap_or_default();
        self.restore(saved);
    }

    // Parent and folder tiles precede the direct files. The latter retain
    // session order, even after filtering, so image steps can use binary search.
    pub(super) fn counter(&self, open_image: Option<usize>) -> (Option<usize>, usize) {
        let files = &self.cells.files;
        let position = open_image
            .or_else(|| self.selected_file())
            .and_then(|index| files.binary_search(&index).ok());
        (position, files.len())
    }

    pub(super) fn len(&self) -> usize {
        self.cells.len()
    }

    pub(super) fn selected_file(&self) -> Option<usize> {
        self.file(self.selected)
    }

    pub(super) fn visible(&self, grid: &Grid) -> (Range<usize>, f32) {
        (grid.rows(self.cells.len(), self.offset), self.offset)
    }

    pub(super) fn file(&self, position: usize) -> Option<usize> {
        self.cells.file(position)
    }

    pub(super) fn file_at(&self, grid: &Grid, pos: Pos2) -> Option<usize> {
        grid.rows(self.cells.len(), self.offset)
            .find(|&n| grid.tile(n, self.offset).contains(pos))
            .and_then(|n| self.file(n))
    }
}

pub(super) fn button(window: Rect) -> Rect {
    Rect::from_center_size(window.right_bottom() - vec2(28., 28.), Vec2::splat(36.))
}

impl Gallery {
    pub fn image_files(&mut self, session: &Session) -> Option<&[usize]> {
        if !self.folders.active {
            return None;
        }
        self.folders.refresh(session, self.saved_filter().cloned());
        Some(&self.folders.cells.files)
    }

    pub(super) fn mode_input(&mut self, ctx: &egui::Context, session: &mut Session, menu: bool) {
        let bounds = button(ctx.content_rect());
        let search = self.search_bounds();
        let mut toggle = false;
        if menu {
            self.folders.pressed = None;
            return;
        }
        ctx.input_mut(|input| {
            input.events.retain(|e| {
                match e {
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        pos,
                        ..
                    } if bounds.contains(*pos) && !search.contains(*pos) => {
                        self.folders.pressed = Some(*pos);
                        self.pressed_cell = None;
                        return false;
                    }
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        pos,
                        ..
                    } if self.folders.pressed.is_some() => {
                        let origin = self.folders.pressed.take().unwrap();
                        toggle = bounds.contains(*pos) && pos.distance(origin) < 10.;
                        return false;
                    }
                    Event::PointerGone | Event::WindowFocused(false) => self.folders.pressed = None,
                    _ => {}
                }
                true
            });
        });
        let command = if ctx.egui_wants_keyboard_input() {
            None
        } else {
            ctx.input(|i| i.events.iter().find_map(history::command))
        };
        if let Some(action @ (Action::GalleryBack | Action::GalleryForward)) = command {
            self.traverse(ctx, session, action);
            return;
        }
        if self.folders.active
            && !ctx.egui_wants_keyboard_input()
            && (command == Some(Action::GalleryUp)
                || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)))
        {
            if self.folders.here != self.folders.root
                && let Some(parent) = self.folders.here.parent()
            {
                let parent = parent.to_owned();
                self.record_visit(session);
                self.folders.visit(parent);
                self.folders.refresh(session, self.saved_filter().cloned());
                self.reveal();
                self.navigated(ctx, session);
            } else {
                toggle = true;
            }
        }
        if toggle || command == Some(Action::ToggleFolderView) {
            self.record_visit(session);
            self.pressed_cell = None;
            self.scrollbar = ScrollState::default();
            self.folders.active = !self.folders.active;
            if self.folders.active && session.len() > 0 {
                self.folders.flat = Some(self.flat_place(session));
            }
            if self.saved_filter().is_some_and(Filter::searches_names) {
                self.update_search(ctx, session, false);
            }
            if self.folders.active
                && let Some(previous) = self.folders.version.take()
                && previous.filter.as_ref() == self.saved_filter()
                && session.searching()
                && self.folders.resume.is_none()
            {
                self.folders.resume = Some(self.folders.place());
            }
            if !self.folders.active
                && let Some(flat) = self.folders.flat.take()
                && let Some(index) = session.position_of(flat.file)
                && session.matches().position(index).is_some()
            {
                self.offset = flat.offset;
                self.anchor = flat.anchor;
                self.follow_top = flat.follow_top;
                session.select(index);
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn draw_folders(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        grid: &Grid,
        tiled: bool,
        draining: bool,
        menu: bool,
    ) {
        let filter = self.saved_filter().cloned();
        let returning = self.folders.cells.len() == 0;
        let previous = self.folders.selected;
        self.folders.refresh(session, filter.clone());
        // Refresh can restore a saved viewport where the selection was offscreen.
        let was_visible = self.folders.selection_visible;
        let count = self.folders.len();
        let activate = self.take_activation(session);
        let mut action = self.folders.navigate(ctx, grid, session, menu, activate);
        action.reveal |= was_visible
            && (previous != self.folders.selected
                || self.viewport != grid.window.size()
                || returning);
        let mut bar = Scrollbar::new(ctx, grid, count);
        let before = self.folders.offset;
        grid.clamp_offset(
            self.folders.selected,
            &mut self.folders.offset,
            action.reveal,
            bar.max_offset,
        );
        let allow_click = !menu && !self.was_empty;
        self.was_empty = count == 0;
        if !allow_click {
            self.pressed_cell = None;
            self.scrollbar.grab = None;
        }
        let input = PointerInput {
            tiled,
            reveal: action.reveal,
            allow_click,
        };
        let mut highlighted = false;
        let offset_before_input = self.folders.offset;
        if let Some((target, click)) = self.pointer_input(ctx, &bar, grid, session, input) {
            highlighted = matches!(click, CellClick::Highlight);
            self.folders.selected = target.position;
            action.navigated = true;
            action.open = matches!(click, CellClick::Open);
        }
        if action.navigated || action.open || self.folders.offset != offset_before_input {
            self.folders.resume = None;
            self.folders.search_target = None;
        }
        self.start_file_drag(ctx, session);
        if action.open
            && let Some(path) = self.folders.destination()
        {
            // The folder or Up tile may have been selected and opened in
            // the same frame, before select_file cleared the previous file.
            self.folders.focus = None;
            self.record_visit(session);
            self.folders.visit(path);
            self.folders.refresh(session, filter);
            self.navigated(ctx, session);
            bar = Scrollbar::new(ctx, grid, self.folders.len());
            grid.clamp_offset(
                self.folders.selected,
                &mut self.folders.offset,
                self.folders.selection_visible,
                bar.max_offset,
            );
            ctx.request_repaint();
        } else {
            self.folders.select_file(session);
            if highlighted {
                self.highlighted_by_click(ctx, session);
            } else if action.navigated {
                self.navigated(ctx, session);
            }
            if action.open && self.can_activate(session) {
                self.activate_thumbnail(ctx, session);
                return;
            }
        }
        let visible = self.folders.visible(grid).0;
        self.folders.selection_visible = visible.contains(&self.folders.selected);
        let b = &self.folders;
        let mut covers = Vec::new();
        for n in visible.clone() {
            match b.cells.get(n).unwrap() {
                Cell::Up => {}
                Cell::Folder(f) => covers.extend(f.covers.iter().map(|&i| session.occurrence(i))),
                Cell::File(i) => covers.push(session.occurrence(i)),
            }
        }
        let len = covers.len();
        self.tiles.set_covers(covers);
        let pixels = ((grid.edge * ctx.pixels_per_point()).ceil().clamp(1., 1024.) as u32)
            .next_multiple_of(32);
        let now = ctx.input(|i| i.time);
        let moved = before != b.offset;
        let scrubbing = self.scrollbar.scrubbing(ctx, moved, now);
        self.tiles
            .update(ctx, session, 0..len, pixels, draining, scrubbing);
        self.update_previews(ctx, session, grid, &bar, menu || scrubbing);
        let painter = self.paint_listing(ctx, grid, session, visible);
        self.scrollbar
            .draw(ctx, &bar, &painter, self.folders.offset, moved, now);
        self.viewport = grid.window.size();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::OpenPaths;
    use pureviewer::discovery::{Depth, Sort};
    use std::{
        fs,
        time::{Duration, UNIX_EPOCH},
    };

    #[test]
    fn folders_precede_files_by_matching_descendant_date_or_natural_name() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let paths = [
            "direct.png",
            "Set 10/deep/a.png",
            "Set 2/z.png",
            "Set 2/b.png",
            "last.png",
        ]
        .map(|p| root.join(p));
        for (path, seconds) in paths.iter().zip([50, 10, 40, 20, 1]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::File::create(path)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
        for (sort, first, direct) in [
            (Sort::Newest, "Set 2", 0),
            (Sort::Oldest, "Set 10", 4),
            (Sort::Name, "Set 2", 0),
        ] {
            let session = OpenPaths::new(paths[0].clone(), paths[1..].to_vec(), Depth::Shallow)
                .sorted(Some(sort))
                .open(&Default::default())
                .unwrap();
            let cells = Listing::new(&session, root, root, root);
            assert_eq!(cells.len(), 4);
            assert!(matches!(cells.get(0).unwrap(), Cell::Folder(f) if f.path.ends_with(first)));
            assert!(matches!(cells.get(1).unwrap(), Cell::Folder(_)));
            assert!(
                matches!(cells.get(2).unwrap(), Cell::File(i) if session.image(i) == paths[direct])
            );
        }
    }

    #[test]
    fn matching_repeats_and_new_arrivals_are_counted_without_opening_a_directory() {
        let mut session = Session::synthetic_paths(
            [
                "Pics/day.png",
                "Pics/A/night.png",
                "Pics/A/night.png",
                "Pics/B/day.png",
            ]
            .into_iter()
            .map(Into::into),
        );
        session.enable_arrivals();
        let mut browser = Browser::default();
        let filter = Filter {
            text: "night".into(),
            ..Default::default()
        };
        session.set_filter(filter.clone());
        while session.searching() {
            session.advance_search();
        }
        browser.refresh(&session, Some(filter.clone()));
        assert!(
            matches!(browser.cells.get(0),Some(Cell::Folder(f)) if f.count==2 && f.covers.len()==2)
        );
        assert_eq!(browser.counter(None), (None, 0));
        session.arrive("Pics/night.png".into());
        while session.searching() {
            session.advance_search();
        }
        browser.refresh(&session, Some(filter));
        assert!(matches!(browser.cells.get(0),Some(Cell::Folder(f)) if f.count==2));
        assert_eq!(browser.counter(None), (None, 1));
    }
}
