//! Remember how to open a tab without retaining its workers, watches or image list.
use super::{Appearance, Command, Tab, Tabs, Viewer};
use crate::{OpenPaths, opening::LoadTiming, session::Filter};
use eframe::egui;
use std::path::PathBuf;

const LIMIT: usize = 10;

pub(super) struct ClosedTab {
    index: usize,
    appearance: Appearance,
    inputs: Option<OpenPaths>,
    group: Option<u64>,
    selected: Option<(usize, PathBuf)>,
    filter: Option<Filter>,
    image_view: bool,
    updates_paused: bool,
    view: ClosedView,
}

pub(crate) struct ClosedView {
    path: Option<PathBuf>,
    pub(crate) unavailable: Option<PathBuf>,
    pub(crate) scroll: Option<crate::gallery::ClosedScroll>,
    image: Option<(crate::rotation::Rotation, crate::view::View)>,
}

impl ClosedView {
    pub(crate) fn restore(
        self,
        ctx: &egui::Context,
        tabs: &mut Tabs,
        gallery: &mut crate::gallery::Gallery,
        session: &mut crate::session::Session,
    ) {
        let missing = self.path.filter(|path| path != session.current());
        if let Some(path) = self.unavailable.as_ref().or(missing.as_ref()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            tabs.notice = Some((
                ctx.input(|i| i.time) + 4.,
                format!("Could not restore {name}"),
            ));
            ctx.request_repaint();
        }
        if let Some((rotation, view)) = self.image
            && missing.is_none()
        {
            for _ in 0..rotation.clockwise_turns() {
                session.turn(crate::rotation::Turn::Right);
            }
            session.view = view;
        } else if let Some(scroll) = self.scroll {
            gallery.restore_scroll(session, scroll);
        }
    }
}

impl Tabs {
    pub(super) fn remember_closed(&mut self, index: usize, tab: Tab) {
        let inputs = tab.opening.inputs.or(tab.startup);
        if tab.stdin.is_some() || (inputs.is_none() && !matches!(tab.session, Ok(None))) {
            return;
        }
        let session = tab.session.ok().flatten();
        let inputs = inputs.map(|paths| {
            let paths = paths.for_gallery(tab.gallery.visible);
            if let Some(s) = &session {
                paths.sorted(Some(s.sort()))
            } else {
                paths
            }
        });
        let selected = tab.opening.selection.or_else(|| {
            session
                .as_ref()
                .map(|s| (s.current_occurrence().1, s.current().to_owned()))
        });
        if self.closed.len() == LIMIT {
            self.closed.pop_front();
        }
        self.closed.push_back(ClosedTab {
            index,
            appearance: tab.appearance,
            inputs,
            group: tab.opening.restored,
            filter: tab.gallery.saved_filter().cloned(),
            image_view: !tab.gallery.visible
                && (session.is_some() || tab.opening.restore_image_view),
            view: tab.opening.closed_view.unwrap_or_else(|| ClosedView {
                path: selected.as_ref().map(|(_, path)| path.clone()),
                unavailable: None,
                scroll: session.as_ref().and_then(|s| tab.gallery.closed_scroll(s)),
                image: session
                    .filter(|_| !tab.gallery.visible)
                    .map(|s| (s.rotation(), s.view)),
            }),
            selected,
            updates_paused: tab.opening.updates_paused,
        });
    }
}

impl Viewer {
    pub(crate) fn can_reopen_tab(&self) -> bool {
        !self.picker.is_open() && !self.tabs.closed.is_empty()
    }

    pub(super) fn reopen_closed(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.closed.pop_back() else {
            return;
        };
        self.apply_tab_command(ctx, Command::New);
        let last = self.active_tab();
        let index = tab.index.min(last);
        self.apply_tab_command(ctx, Command::Move(last, index));
        self.tabs.panel.selected(index);
        self.tabs.appearance = tab.appearance;
        if let Some(inputs) = tab.inputs {
            self.reopen_inputs(
                inputs,
                tab.group.unwrap_or_else(|| fastrand::u64(..)),
                tab.selected,
                tab.filter,
                LoadTiming::Now,
            );
            self.opening.updates_paused = tab.updates_paused;
            self.opening.restore_image_view = tab.image_view;
            self.opening.closed_view = Some(tab.view);
            self.opening
                .start_latest(crate::window::Repaint::current(ctx));
        }
    }
}
