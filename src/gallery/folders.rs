use super::*;
use std::path::{Path, PathBuf};

mod listing;
mod paint;
use crate::session::Filter;
use egui::{Align2, FontId, Pos2, pos2, vec2};
use listing::{Cell, Folder, Listing, common_root};
use pureviewer::discovery::Sort;

type Version = (u64, u64, usize, usize, Sort, Option<Filter>);

#[derive(Default)]
struct Place {
    selected: usize,
    offset: f32,
    file: Option<Occurrence>,
    folder: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) active: bool,
    pub(super) pressed: Option<Pos2>,
    pub(super) new_search: bool,
    root: PathBuf,
    here: PathBuf,
    pub(super) version: Option<Version>,
    cells: Listing,
    base: Option<PathBuf>,
    selected: usize,
    focus: Option<Occurrence>,
    offset: f32,
    places: HashMap<PathBuf, Place>,
    flat: Option<(Occurrence, f32, bool, Option<Anchor>)>,
    pub(super) opened: bool,
}

impl Browser {
    pub(super) fn refresh(&mut self, session: &Session, filter: Option<Filter>) {
        let version = (
            session.session_id,
            session.order_id,
            session.len(),
            session.matches().len(),
            session.sort(),
            filter,
        );
        if self.version.as_ref() == Some(&version) {
            return;
        }
        if session.len() == 0 {
            self.cells = Listing::default();
            self.version = None;
            return;
        }
        let focus = self
            .selected_folder()
            .or_else(|| self.places.remove(&self.here)?.folder);
        let base = self
            .base
            .get_or_insert_with(|| std::env::current_dir().unwrap_or_default());
        let root = common_root(session, base);
        if self.here == self.root || !self.here.starts_with(&root) {
            self.here = root.clone();
        }
        self.root = root;
        self.cells = Listing::new(session, base, &self.root, &self.here);
        if self.new_search {
            self.selected = usize::from(self.here != self.root);
            self.offset = 0.;
            self.focus = None;
            self.new_search = self.cells.len() <= self.selected && session.searching();
        } else if let Some(path) = focus
            && let Some(n) = self.cells.folder_position(&path)
        {
            self.selected = n;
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

    fn visit(&mut self, path: PathBuf) {
        let place = Place {
            selected: self.selected,
            offset: self.offset,
            file: self.focus,
            folder: self.selected_folder(),
        };
        self.places.insert(self.here.clone(), place);
        self.here = path;
        let saved = self.places.get(&self.here);
        self.selected = saved.map_or(0, |p| p.selected);
        self.offset = saved.map_or(0., |p| p.offset);
        self.focus = saved.and_then(|p| p.file);
        self.cells = Listing::default();
        self.version = None;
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
        if self.folders.active
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace))
        {
            if self.folders.here != self.folders.root
                && let Some(parent) = self.folders.here.parent()
            {
                self.folders.visit(parent.to_owned());
            } else {
                toggle = true;
            }
        }
        if toggle {
            self.pressed_cell = None;
            self.scrollbar = ScrollState::default();
            self.folders.active = !self.folders.active;
            if self.folders.active {
                if session.len() > 0 {
                    self.folders.flat = Some((
                        session.current_occurrence(),
                        self.offset,
                        self.follow_top,
                        self.anchor,
                    ));
                }
                self.folders.version = None;
            } else {
                if let Some((id, offset, follow, anchor)) = self.folders.flat.take()
                    && let Some(index) = session.position_of(id)
                    && session.matches().position(index).is_some()
                {
                    self.offset = offset;
                    self.anchor = anchor;
                    self.follow_top = follow;
                    session.select(index);
                }
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn draw_folders(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        grid: &Grid,
        (tiled, draining, menu): (bool, bool, bool),
    ) {
        let mut b = std::mem::take(&mut self.folders);
        b.refresh(session, self.saved_filter().cloned());
        let count = b.cells.len();
        let mut reveal = b.focus.is_some() && self.viewport != grid.window.size();
        let mut open =
            self.take_activation(session) && !matches!(b.cells.get(b.selected), Some(Cell::Up));
        let mut navigated = false;
        if std::mem::take(&mut b.opened)
            && let Some(n) = b.cells.position(session.index())
        {
            b.selected = n;
            reveal = true;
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
                    let Some(next) = grid.step(*key, b.selected, count) else {
                        continue;
                    };
                    b.selected = next;
                    navigated = true;
                    reveal = true;
                }
            });
        }
        let mut bar = Scrollbar::new(ctx, grid, count);
        let before = b.offset;
        grid.clamp_offset(b.selected, &mut b.offset, reveal, bar.max_offset);
        let search = self.search_bounds();
        std::mem::swap(&mut self.offset, &mut b.offset);
        if menu {
            self.pressed_cell = None;
        }
        let hit = self.pointer_input(ctx, &bar, tiled, reveal, !menu, |p, offset| {
            if search.contains(p) || !grid.window.contains(p) {
                return None;
            }
            grid.rows(count, offset).find_map(|n| {
                let tile = grid.tile(n, offset);
                tile.contains(p).then(|| {
                    let image = b.file(n);
                    (
                        CellTarget { position: n, image },
                        tile,
                        image.and_then(|i| session.drag_file(i)),
                    )
                })
            })
        });
        std::mem::swap(&mut self.offset, &mut b.offset);
        self.start_file_drag(ctx, session);
        if let Some((target, click)) = hit {
            navigated = true;
            b.selected = target.position;
            open = matches!(click, CellClick::Open);
        }
        b.focus = b.selected_file().map(|index| session.occurrence(index));
        if let Some(Cell::File(i)) = b.cells.get(b.selected) {
            session.select(i);
            if navigated {
                self.navigated(ctx, session);
            }
            if open && self.can_activate(session) {
                self.folders = b;
                self.activate_thumbnail(ctx, session);
                return;
            }
        } else if open
            && let Some(next) = match b.cells.get(b.selected) {
                Some(Cell::Up) => b.here.parent().map(Path::to_owned),
                Some(Cell::Folder(folder)) => Some(folder.path.clone()),
                _ => None,
            }
        {
            b.visit(next);
            b.refresh(session, self.saved_filter().cloned());
            bar = Scrollbar::new(ctx, grid, b.cells.len());
            grid.clamp_offset(b.selected, &mut b.offset, false, bar.max_offset);
            ctx.request_repaint();
        }
        let visible = grid.rows(b.cells.len(), b.offset);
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
        self.folders = b;
        self.update_gifs(ctx, session, grid, &bar, menu || scrubbing);
        let b = &self.folders;
        let painter = ctx.layer_painter(egui::LayerId::background());
        let style = ctx.global_style();
        for n in visible {
            let rect = grid.tile(n, b.offset);
            let tile_painter = painter.with_clip_rect(rect.intersect(grid.window));
            let highlight =
                (n == b.selected).then(|| grid.highlight(rect, painter.pixels_per_point()));
            match b.cells.get(n).unwrap() {
                Cell::Up => paint::paint_up(&tile_painter, rect, b.here.parent().unwrap()),
                Cell::Folder(f) => {
                    self.paint_folder(&tile_painter, rect, session, f, n % grid.columns == 0)
                }
                Cell::File(i) => {
                    self.tiles.paint(
                        &tile_painter,
                        &style.visuals,
                        rect,
                        (
                            session.occurrence(i),
                            crate::video::format(session.image(i)).is_some(),
                        ),
                        highlight,
                        self.scrollbar.defer_until,
                    );
                    continue;
                }
            }
            if let Some(outer) = highlight {
                tile_painter.rect_stroke(
                    outer,
                    0.,
                    (2., Color32::LIGHT_GRAY),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if b.cells.len() <= usize::from(b.here != b.root) {
            painter.text(
                grid.window.center(),
                Align2::CENTER_CENTER,
                "No matches",
                FontId::proportional(16.),
                style.visuals.text_color(),
            );
        }
        self.scrollbar
            .draw(ctx, &bar, &painter, b.offset, moved, now);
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
