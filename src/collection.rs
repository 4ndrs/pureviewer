//! Publish changes to the active tab before the viewer handles its input.
use crate::{Viewer, opening, session::SortUpdate};
use eframe::egui;
use pureviewer::discovery::Sort;

pub(super) enum Update {
    Unchanged,
    Changed,
    ImageRemoved,
}

impl Viewer {
    pub(super) fn receiving(&self) -> bool {
        self.stdin.is_some() || self.opening.started_at().is_some()
    }

    pub(super) fn update_collection(
        &mut self,
        ctx: &egui::Context,
        interaction_held: bool,
    ) -> Update {
        // A rebuild holds the order it is scanning, but must keep advancing.
        // Only an interaction with the displayed results holds search too.
        let current = self.session.as_ref().ok().and_then(Option::as_ref);
        let hold_order = interaction_held || current.is_some_and(|s| s.reordering_matches());
        // Start the progress delay only for a new backlog, never for each arrival.
        let was_extending = current.is_some_and(|s| s.extending());
        let viewing_image = !self.gallery.visible;
        let arrived = self.apply_arrivals(ctx, hold_order);
        let receiving = self.receiving();
        let Ok(Some(session)) = &mut self.session else {
            return Update::Unchanged;
        };
        if viewing_image && self.gallery.visible {
            return Update::ImageRemoved;
        }
        if arrived && session.sort() == Sort::Original {
            // Earlier folders can grow above the current viewport.
            self.gallery.order_extended(session, false);
        }
        let mut changed = arrived;
        if !self.opening.settling()
            && let Some(update) = session.poll_order(ctx, receiving, &self.sort_workers, hold_order)
        {
            match update {
                SortUpdate::Changed => self.gallery.order_changed(session),
                SortUpdate::Extended => self.gallery.order_extended(session, true),
                SortUpdate::Reordered => self.gallery.order_extended(session, false),
            }
            changed = true;
        }
        changed |= self.gallery.update_search(ctx, session, interaction_held);
        if self.gallery.visible && self.opening.restore_gallery_selection(session) {
            self.gallery.preserve_selection();
            self.gallery.reveal();
        }
        if self.opening.closed_view.is_some()
            && self.opening.selection.is_none()
            && (!self.gallery.visible
                || (!receiving
                    && !session.searching()
                    && session.pending_since().is_none()
                    && session.all_entries_published()))
            && let Some(view) = self.opening.closed_view.take()
        {
            view.restore(ctx, &mut self.tabs, &mut self.gallery, session);
        }
        if !self.gallery.restoring_image() {
            self.gallery
                .update_arrival_progress(ctx, session, arrived && !was_extending);
        }
        if changed {
            Update::Changed
        } else {
            Update::Unchanged
        }
    }

    fn apply_arrivals(&mut self, ctx: &egui::Context, hold_order: bool) -> bool {
        self.opening.prepare_refresh(
            self.session.as_ref().ok().and_then(Option::as_ref),
            &self.gallery,
            &self.loader,
        );
        if self.opening.refreshing()
            && let Ok(Some(session)) = &self.session
        {
            self.gallery.refresh_filmstrip(ctx, session);
        }
        let arrived = self.opening.receive_arrivals(
            ctx,
            &mut self.session,
            hold_order,
            |update, path, session| {
                self.copy.invalidate(path);
                match update {
                    opening::FileUpdate::Deferred { gone } => {
                        for index in session.live_indices(path) {
                            self.copy.invalidate(session.image(index));
                            if self.gallery.visible {
                                self.gallery.hold_cell(index, gone);
                            }
                        }
                    }
                    opening::FileUpdate::Present(occurrence) => {
                        self.loader.invalidate(path);
                        self.gallery.arrived(ctx, occurrence);
                        if session.current_occurrence() == occurrence && !self.gallery.visible {
                            self.initial_load = true;
                        }
                    }
                    opening::FileUpdate::Removed(removal) => {
                        self.loader.invalidate(path);
                        if removal.current && !self.gallery.visible {
                            self.loader.clear(ctx);
                            self.recent.no_current_image();
                            self.initial_load = true;
                            self.gallery.visible = true;
                            self.gallery.reveal();
                        }
                        self.gallery.removed(ctx, session, removal);
                    }
                }
            },
        );
        // A full deferred queue may hide a change to the pressed file.
        // Discard pending file actions until we can check their targets.
        if self.opening.changes_full() {
            self.copy.cancel();
            self.gallery.hold_all_cells();
        }

        arrived
    }
}
