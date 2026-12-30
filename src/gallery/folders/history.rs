//! Per-tab visits retain positions and filters, never listings, search results or previews.
use super::*;
use pureviewer::shortcuts::{Action, Chord};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct History {
    back: VecDeque<Location>,
    forward: Vec<Location>,
}

struct Location {
    view: View,
    search: Option<search::SavedSearch>,
}

enum View {
    Grid(FlatPlace),
    Folder(PathBuf, Place),
}

pub(super) fn command(event: &Event) -> Option<Action> {
    use egui::PointerButton::{Extra1, Extra2};
    match event {
        Event::PointerButton {
            button: Extra1,
            pressed: true,
            ..
        } => Some(Action::GalleryBack),
        Event::PointerButton {
            button: Extra2,
            pressed: true,
            ..
        } => Some(Action::GalleryForward),
        // The shortcut router has already translated custom bindings.
        Event::Key {
            key: Key::D,
            modifiers,
            pressed: true,
            repeat: false,
            ..
        } if modifiers.is_none() => Some(Action::ToggleFolderView),
        Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } => {
            let chord = Chord::new(*key, *modifiers);
            [
                Action::GalleryBack,
                Action::GalleryForward,
                Action::GalleryUp,
            ]
            .into_iter()
            .find(|action| action.defaults().contains(&chord))
        }
        _ => None,
    }
}

impl Gallery {
    pub(super) fn flat_place(&self, session: &Session) -> FlatPlace {
        FlatPlace {
            file: session.current_occurrence(),
            offset: self.offset,
            follow_top: self.follow_top,
            anchor: self.anchor,
        }
    }

    fn location(&self, session: &Session) -> Location {
        let view = if self.folders.active {
            View::Folder(
                self.folders.here.clone(),
                self.folders
                    .resume
                    .clone()
                    .unwrap_or_else(|| self.folders.place()),
            )
        } else {
            View::Grid(self.flat_place(session))
        };
        Location {
            view,
            search: self.save_search(),
        }
    }

    pub(super) fn record_visit(&mut self, session: &Session) {
        let source = self.location(session);
        let history = &mut self.folders.history;
        history.forward.clear();
        const MAX_VISITS: usize = 100;
        if history.back.len() == MAX_VISITS {
            history.back.pop_front();
        }
        history.back.push_back(source);
    }

    pub(super) fn traverse(&mut self, ctx: &egui::Context, session: &mut Session, command: Action) {
        let source = self.location(session);
        let flat = match source.view {
            View::Grid(place) => Some(place),
            _ => None,
        };
        let history = &mut self.folders.history;
        let destination = if command == Action::GalleryForward {
            let Some(next) = history.forward.pop() else {
                return;
            };
            history.back.push_back(source);
            next
        } else {
            let Some(next) = history.back.pop_back() else {
                return;
            };
            history.forward.push(source);
            next
        };
        self.pressed_cell = None;
        self.scrollbar = ScrollState::default();
        self.folders.opened = false;
        self.folders.pressed = None;
        match destination.view {
            View::Grid(flat) => {
                self.folders.active = false;
                self.folders.flat = Some(flat);
                self.follow_top = false;
                if let Some(index) = session.position_of(flat.file) {
                    session.select(index);
                }
                self.revisit_search(ctx, session, destination.search);
                self.folders.flat = None;
                self.offset = flat.offset;
                self.anchor = flat.anchor;
                self.follow_top = flat.follow_top;
                self.restore_anchor(session);
            }
            View::Folder(path, place) => {
                self.folders.active = true;
                if flat.is_some() {
                    self.folders.flat = flat;
                } else {
                    self.folders
                        .places
                        .insert(self.folders.here.clone(), self.folders.place());
                }
                self.folders.here = path;
                self.folders.focus = place.file;
                self.revisit_search(ctx, session, destination.search);
                let resume = session.searching().then(|| place.clone());
                let previous = place.selected;
                self.folders.restore(place);
                self.folders.resume = resume;
                self.folders.refresh(session, self.saved_filter().cloned());
                // A lone Up tile can mean a missing folder or just a filter
                // with no hits yet. Only consult already loaded paths.
                let folder = &mut self.folders;
                if folder.here != folder.root
                    && folder.cells.len() == 1
                    && (session.matches().len() == session.len()
                        || !(0..session.len()).any(|i| {
                            listing::resolved(folder.base(), session.image(i))
                                .parent()
                                .is_some_and(|parent| parent.starts_with(&folder.here))
                        }))
                {
                    folder.here.clone_from(&folder.root);
                    folder.restore(Place::default());
                } else if folder.selection_visible && previous != folder.selected {
                    // Sorting or arrivals can move the saved highlight offscreen.
                    self.reveal();
                }
            }
        }
        ctx.request_repaint();
    }
}
