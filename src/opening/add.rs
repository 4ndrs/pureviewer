use super::*;
use crate::Viewer;

impl Viewer {
    pub(crate) fn can_add_to_tab(&self) -> bool {
        self.stdin.is_none()
            && self.opening.inputs.is_some()
            && self.opening.started_at().is_none()
            && self.opening.latest.is_none()
            && (matches!(self.session, Ok(Some(_))) || self.opening.empty.is_some())
    }

    pub(crate) fn add_to_tab(&mut self, ctx: &egui::Context, paths: OpenPaths) {
        if !self.can_add_to_tab() {
            return;
        }
        let opening = &mut self.opening;
        let inputs = opening.inputs.as_mut().unwrap();
        let Some((offset, paths)) =
            inputs.add(paths, self.session.as_ref().ok().and_then(Option::as_ref))
        else {
            return;
        };
        #[cfg(target_os = "macos")]
        {
            opening.reusable_inputs &= paths.utf8_paths();
        }
        self.gallery.preserve_selection();
        opening.selection = None;
        opening.current_addition_offset = Some(offset);
        opening.latest = Some(paths);
        opening.start_when_ready(ctx, &self.session);
        ctx.request_repaint();
    }
}

impl Opening {
    pub(super) fn start_when_ready(
        &mut self,
        ctx: &egui::Context,
        session: &Result<Option<Session>, LoadError>,
    ) {
        // A sort can start while the picker is open. Keep the accepted inputs
        // queued until that worker releases the source vector. Marking discovery
        // active too soon would prevent a pending shuffle from completing.
        if self.current_addition_offset.is_some()
            && matches!(session, Ok(Some(s)) if s.pending_since().is_some() || !s.all_entries_published() || !s.accepts_arrivals())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
            return;
        }
        self.started_at.get_or_insert_with(Instant::now);
        self.start_latest(crate::window::Repaint::current(ctx));
    }
}

// Stream additions to an already visible gallery. A restored image or
// shuffled collection must resolve its order and selection before display.
pub(super) fn discover(
    mut paths: OpenPaths,
    cancelled: &AtomicBool,
    store: Option<&pureviewer::preferences::Store>,
    allow_listing: bool,
    mut publish: Option<&mut dyn FnMut(SelectionBatch)>,
    mut progress: impl FnMut(DiscoveryProgress) -> Option<crate::watch::recursive::Client>,
    mut adding: impl FnMut(usize),
) -> Result<Option<Session>, LoadError> {
    let additions = paths.take_additions();
    let first = paths.input_paths().count();
    let mut groups = Vec::new();
    let sort = paths.sort();
    if !additions.is_empty() && (publish.is_none() || sort == Sort::Shuffle) {
        paths = paths.sorted(Some(Sort::Original));
        publish = None;
    }
    let mut opened = paths.discover_watched(
        cancelled,
        store,
        allow_listing && additions.is_empty(),
        publish.as_mut().map(|f| &mut **f as &mut dyn FnMut(_)),
        |event| match event {
            DiscoveryProgress::Watch(roots) => {
                groups.push(roots.clone());
                progress(DiscoveryProgress::Watch(roots))
            }
            DiscoveryProgress::EmptyFolder(_) if !additions.is_empty() => {
                progress(DiscoveryProgress::EmptyFolder(sort))
            }
            other => progress(other),
        },
    );
    if let Some(roots) = groups.first()
        && let Ok(Some(current)) = &mut opened
    {
        current.enable_roots(roots.clone());
    }
    if additions.is_empty() {
        return opened;
    }
    let mut offset = first;
    for group in additions {
        let n = group.input_paths().count();
        adding(offset);
        if matches!(opened, Ok(None)) {
            // An empty folder retains its watch. Only cancellation stops replay
            // of the groups that follow it.
            group.discover_addition(
                offset,
                cancelled,
                publish.as_deref_mut().unwrap(),
                &mut progress,
            )?;
        } else {
            // Buffered replay collects only this group's batches before indexing
            // them. Its roots are identified after any leading explicit files.
            let mut batches = Vec::new();
            let mut roots = None;
            group.discover_addition(
                offset,
                cancelled,
                &mut |batch| batches.push(batch),
                |event| {
                    if let DiscoveryProgress::Watch(set) = &event {
                        roots = Some(set.clone());
                    }
                    progress(event)
                },
            )?;
            if let Ok(Some(s)) = &mut opened {
                s.begin_addition(first);
                if let Some(set) = &roots {
                    s.enable_roots(set.clone());
                }
            }
            groups.extend(roots);
            for batch in batches {
                let entries = batch.take();
                if let Ok(Some(s)) = &mut opened {
                    s.append_addition(entries);
                } else {
                    opened = Ok(entries.into_added_session(sort, first, groups.iter().cloned()));
                }
            }
        }
        offset += n;
    }
    if let Ok(Some(current)) = &mut opened
        && !current.finish_replay(sort, cancelled)
    {
        return Ok(None);
    }
    opened
}
