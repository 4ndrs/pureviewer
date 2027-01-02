use super::{Appearance, Command, TabDetails, Viewer};
use crate::{OpenPaths, opening::LoadTiming};
use eframe::egui;
use pureviewer::preferences::{PreviousTabsWrite, Store};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Collection {
    pub(super) inputs: OpenPaths,
    // Preserve a derived filename without storing it as a permanent custom name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) single_image_title: Option<String>,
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

impl TabDetails<'_> {
    fn selection(&self) -> Option<(usize, &Path)> {
        self.opening
            .selection
            .as_ref()
            .map(|(i, path)| (*i, path.as_path()))
            .or_else(|| {
                self.session
                    .map(|s| (s.current_occurrence().1, s.current()))
            })
    }

    fn reusable_inputs(&self, base: &Path) -> Option<&OpenPaths> {
        let opening = self.opening;
        let inputs = opening.inputs.as_ref()?;
        if !opening.inputs_are_utf8
            || (self.session.is_none()
                && opening.started_at().is_none()
                && opening.restored.is_none())
        {
            return None;
        }
        // Only relative paths inherit bytes from the working directory.
        let utf8_base = base.to_str().is_some();
        if (!utf8_base && !inputs.absolute_paths())
            || self
                .selection()
                .is_some_and(|(_, p)| p.to_str().is_none() || (!utf8_base && p.is_relative()))
        {
            return None;
        }
        Some(inputs)
    }

    fn describe(&self, base: &Path) -> Option<Collection> {
        let mut inputs = self
            .reusable_inputs(base)?
            .absolute(base)
            .for_gallery(self.gallery);
        if let Some(session) = self.session {
            inputs = inputs.sorted(Some(session.sort()));
        }
        let selected = self
            .selection()
            .map(|(index, path)| (index, base.join(path)));
        Some(Collection {
            single_image_title: self.single_image_title(),
            updates_paused: self.opening.updates_paused,
            image_view: !self.gallery
                && (self.session.is_some() || self.opening.restore_image_view),
            inputs,
            selected,
            name: self.appearance.name.clone(),
            filter: self.filter.cloned(),
            color: self
                .appearance
                .color
                .map(|color| color.to_srgba_unmultiplied()[..3].try_into().unwrap()),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RecoveryOutcome {
    NoCandidate,
    Write(PreviousTabsWrite),
    Failed,
}

impl Viewer {
    pub(crate) fn can_save_tabs(&self) -> bool {
        std::env::current_dir().is_ok_and(|base| {
            (0..self.tab_count()).any(|i| self.tab_details(i).reusable_inputs(&base).is_some())
        })
    }

    fn recovery_candidate(&self) -> Option<(&Store, i64, PreviousTabs)> {
        let generation = self.recovery_generation?;
        if self.tabs.inactive.is_empty() {
            return None;
        }
        let record = self
            .describe_tabs()
            .filter(|record| record.tabs.len() >= 2)?;
        Some((self.store.as_ref()?, generation, record))
    }

    pub(super) fn describe_tabs(&self) -> Option<PreviousTabs> {
        let base = std::env::current_dir().ok()?;
        let mut tabs = vec![];
        let mut active = 0;
        let mut id = None;
        for i in 0..self.tab_count() {
            if i == self.tabs.active {
                active = tabs.len();
            }
            let tab = self.tab_details(i);
            if let Some(item) = tab.describe(&base) {
                // Only retained collections participate in the group identity.
                // Keep it when another window closes a copy of the same group.
                if tabs.is_empty() {
                    id = tab.opening.restored;
                } else if id != tab.opening.restored {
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
            skipped: self.tab_count() - tabs.len(),
            tabs,
        })
    }

    // Windows arrive in focus order. Once chosen, even a rejected write
    // must not let an older window replace the previous record.
    pub(crate) fn save_recovery_on_exit<'a>(
        windows: impl IntoIterator<Item = &'a Viewer>,
    ) -> RecoveryOutcome {
        let Some((store, generation, record)) =
            windows.into_iter().find_map(Self::recovery_candidate)
        else {
            return RecoveryOutcome::NoCandidate;
        };
        match serde_json::to_vec(&record)
            .map_err(std::io::Error::other)
            .and_then(|bytes| store.save_previous_tabs(generation, &bytes))
        {
            Ok(outcome) => RecoveryOutcome::Write(outcome),
            Err(_) => {
                eprintln!("Cannot save previous tabs");
                RecoveryOutcome::Failed
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn save_recovery(&self) -> bool {
        Self::save_recovery_on_exit([self]) == RecoveryOutcome::Write(PreviousTabsWrite::Saved)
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
            self.tabs.notice = Some((
                ctx.input(|i| i.time) + 4.,
                format!("Restored previous tabs · Skipped {}", record.skipped),
            ));
        }
        let background = if self.load_restored_tabs_on_selection {
            LoadTiming::OnSelection
        } else {
            LoadTiming::Now
        };
        self.reopen_tabs(ctx, record, background);
    }

    pub(super) fn add_saved(&mut self, ctx: &egui::Context, mut record: PreviousTabs) {
        // Each explicit opening starts a separate recovery group.
        record.id = fastrand::u64(..);
        if !self.empty_prompt() || self.startup.is_some() {
            self.apply_tab_command(ctx, Command::New);
        }
        self.reopen_tabs(ctx, record, LoadTiming::Now);
    }

    pub(super) fn reopen_inputs(
        &mut self,
        inputs: OpenPaths,
        group: u64,
        selected: Option<(usize, PathBuf)>,
        filter: Option<crate::session::Filter>,
        timing: LoadTiming,
    ) {
        self.gallery.visible = inputs.gallery;
        self.gallery.restore_filter(filter);
        if selected.is_some() && !inputs.streams_gallery() {
            self.gallery.preserve_selection();
        }
        self.opening.reopen(inputs, group, selected, timing);
    }

    fn reopen_tabs(&mut self, ctx: &egui::Context, record: PreviousTabs, background: LoadTiming) {
        let first = self.tabs.active;
        let append = self.tabs.inactive.len() + 1;
        for (i, item) in record.tabs.into_iter().enumerate() {
            if i > 0 {
                self.apply_tab_command(ctx, Command::New);
            }
            self.tabs.appearance = Appearance {
                single_image_title: item.single_image_title,
                name: item.name,
                color: item.color.map(|[r, g, b]| egui::Color32::from_rgb(r, g, b)),
            };
            let timing = if i == record.active {
                LoadTiming::Now
            } else {
                background
            };
            self.reopen_inputs(item.inputs, record.id, item.selected, item.filter, timing);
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
