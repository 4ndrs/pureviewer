use super::{Appearance, Command, Viewer};
use crate::{OpenPaths, opening::Opening, session::Session};
use eframe::egui;
use pureviewer::preferences::Store;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Collection {
    pub(super) inputs: OpenPaths,
    #[serde(default)]
    pub(super) image_view: bool,
    #[serde(default)]
    pub(super) updates_paused: bool,
    pub(super) selected: Option<(usize, PathBuf)>,
    pub(super) name: Option<String>,
    pub(super) filter: Option<crate::session::Filter>,
    pub(super) color: Option<[u8; 3]>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct PreviousTabs {
    pub(super) id: u64,
    pub(super) active: usize,
    pub(super) skipped: usize,
    pub(super) tabs: Vec<Collection>,
}

impl PreviousTabs {
    fn load(store: &Store) -> Option<Self> {
        let bytes = store.previous_tabs().ok()??;
        let record: Self = serde_json::from_slice(&bytes).ok()?;
        (record.tabs.len() >= 2 && record.valid()).then_some(record)
    }

    pub(super) fn valid(&self) -> bool {
        self.active < self.tabs.len()
            && self.tabs.iter().all(|tab| {
                tab.inputs.absolute_paths()
                    && tab
                        .selected
                        .as_ref()
                        .is_none_or(|(_, path)| path.is_absolute())
            })
    }
}

fn describe(
    base: &Path,
    opening: &Opening,
    session: Option<&Session>,
    appearance: &Appearance,
    gallery: bool,
    filter: Option<crate::session::Filter>,
) -> Option<Collection> {
    let inputs = opening.inputs.as_ref()?.absolute(base).for_gallery(gallery);
    let (inputs, selected) = if let Some(session) = session {
        (
            inputs.sorted(Some(session.sort())),
            opening
                .selection
                .clone()
                .or_else(|| Some((session.current_occurrence().1, base.join(session.current())))),
        )
    } else {
        if opening.started_at().is_none() && opening.restored.is_none() {
            return None;
        }
        (inputs, opening.selection.clone())
    };
    Some(Collection {
        updates_paused: opening.updates_paused,
        image_view: !gallery && (session.is_some() || opening.restore_image_view),
        inputs,
        selected,
        name: appearance.name.clone(),
        filter,
        color: appearance
            .color
            .map(|color| color.to_srgba_unmultiplied()[..3].try_into().unwrap()),
    })
}

impl Viewer {
    #[cfg(target_os = "macos")]
    pub(crate) fn can_save_tabs(&self) -> bool {
        (0..self.tab_count()).any(|index| {
            let (opening, session, _) = self.tab_details(index);
            opening.reusable_inputs
                && (session.is_some()
                    || opening.started_at().is_some()
                    || opening.restored.is_some())
                && opening
                    .selection
                    .as_ref()
                    .map(|(_, path)| path.as_path())
                    .or_else(|| session.map(Session::current))
                    .is_none_or(|path| path.to_str().is_some())
        })
    }

    fn previous_tabs(&self) -> Option<PreviousTabs> {
        if self.tabs.inactive.is_empty() || self.recovery_generation.is_none() {
            return None;
        }
        self.describe_tabs().filter(|record| record.tabs.len() >= 2)
    }

    pub(super) fn describe_tabs(&self) -> Option<PreviousTabs> {
        let base = std::env::current_dir().ok()?;
        let mut tabs = vec![];
        let mut active = 0;
        let mut id = None;
        for i in 0..=self.tabs.inactive.len() {
            let (opening, session, appearance, gallery, filter) = if i == self.tabs.active {
                active = tabs.len();
                (
                    &self.opening,
                    &self.session,
                    &self.tabs.appearance,
                    self.gallery.visible,
                    self.gallery.saved_filter(),
                )
            } else {
                let t = &self.tabs.inactive[self.tabs.inactive_slot(i)];
                (
                    &t.opening,
                    &t.session,
                    &t.appearance,
                    t.gallery.visible,
                    t.gallery.saved_filter(),
                )
            };
            if let Some(item) = describe(
                &base,
                opening,
                session.as_ref().ok().and_then(Option::as_ref),
                appearance,
                gallery,
                filter,
            ) && item.inputs.utf8_paths()
                && item
                    .selected
                    .as_ref()
                    .is_none_or(|(_, path)| path.to_str().is_some())
            {
                // Only retained collections participate in the group identity.
                // Keep it when another window closes a copy of the same group.
                if tabs.is_empty() {
                    id = opening.restored;
                } else if id != opening.restored {
                    id = None;
                }
                tabs.push(item);
            }
        }
        if tabs.is_empty() {
            return None;
        }
        Some(PreviousTabs {
            id: id.unwrap_or_else(|| fastrand::u64(..)),
            active: active.min(tabs.len() - 1),
            skipped: self.tabs.inactive.len() + 1 - tabs.len(),
            tabs,
        })
    }

    pub(crate) fn save_recovery(&self) -> bool {
        let Some(record) = self.previous_tabs() else {
            return false;
        };
        if let (Some(store), Some(generation)) = (&self.store, self.recovery_generation)
            && serde_json::to_vec(&record)
                .map_err(std::io::Error::other)
                .and_then(|bytes| store.save_previous_tabs(generation, &bytes))
                .is_err()
        {
            eprintln!("Cannot save previous tabs");
        }
        true
    }

    pub(crate) fn recovery_available(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.tabs.recovery_available = None;
        }
        if self.recovery_generation.is_none() {
            return false;
        }
        *self.tabs.recovery_available.get_or_insert_with(|| {
            self.store
                .as_ref()
                .and_then(PreviousTabs::load)
                .is_some_and(|record| {
                    !self
                        .tabs
                        .inactive
                        .iter()
                        .any(|t| t.opening.restored == Some(record.id))
                })
        })
    }

    pub(crate) fn recovery_button(&mut self, ui: &mut egui::Ui, blocked: bool, scale: f32) -> bool {
        egui::Panel::bottom("restore tabs")
            .show_separator_line(false)
            .resizable(false)
            .exact_size(crate::tabs::RESTORE_HEIGHT)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                crate::empty::reopen_button(
                    ui,
                    blocked,
                    scale,
                    "Restore previous tabs",
                    crate::empty::Icon::Restore,
                )
                .clicked()
            })
            .inner
    }

    pub(crate) fn restore_previous_tabs(&mut self, ctx: &egui::Context) {
        if self.recovery_generation.is_none() || !self.empty_prompt() || self.startup.is_some() {
            return;
        }
        let Some(record) = self.store.as_ref().and_then(PreviousTabs::load) else {
            return;
        };
        if self
            .tabs
            .inactive
            .iter()
            .any(|t| t.opening.restored == Some(record.id))
        {
            return;
        }
        if record.skipped > 0 {
            self.tabs.skipped = Some((ctx.input(|i| i.time) + 4., record.skipped));
        }
        self.reopen_tabs(ctx, record);
    }

    pub(super) fn add_saved(&mut self, ctx: &egui::Context, mut record: PreviousTabs) {
        // Each explicit opening starts a separate recovery group.
        record.id = fastrand::u64(..);
        if !self.empty_prompt() || self.startup.is_some() {
            self.apply_tab_command(ctx, Command::New);
        }
        self.reopen_tabs(ctx, record);
    }

    fn reopen_tabs(&mut self, ctx: &egui::Context, record: PreviousTabs) {
        let first = self.tabs.active;
        let append = self.tabs.inactive.len() + 1;
        for (i, item) in record.tabs.into_iter().enumerate() {
            if i > 0 {
                self.apply_tab_command(ctx, Command::New);
            }
            self.tabs.appearance = Appearance {
                name: item.name,
                color: item.color.map(|[r, g, b]| egui::Color32::from_rgb(r, g, b)),
            };
            self.gallery.visible = item.inputs.gallery;
            self.gallery.restore_filter(item.filter);
            if item.selected.is_some() && !item.inputs.streams_gallery() {
                self.gallery.preserve_selection();
            }
            self.opening.reopen(item.inputs, record.id, item.selected);
            self.opening.updates_paused = item.updates_paused;
            self.opening.restore_image_view = item.image_view;
        }
        self.apply_tab_command(
            ctx,
            Command::Select(if record.active == 0 {
                first
            } else {
                append + record.active - 1
            }),
        );
        // Give the visible collection a slot before any slow inactive folders.
        self.opening
            .start_latest(crate::window::Repaint::current(ctx));
        ctx.request_repaint();
    }
}
