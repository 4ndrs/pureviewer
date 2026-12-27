use super::*;

#[derive(Default)]
pub(super) struct State {
    pub checking_since: Option<Instant>,
    pub retrying: bool,
    pub sorted: bool,
    pub revision: Option<u64>,
    writer: Option<Arc<AtomicBool>>,
    pub versions: Vec<(PathBuf, Option<crate::loading::SourceVersion>)>,
    pub folder: Option<FolderId>,
    pub pending: Option<DirectoryCache>,
    capture: Option<Capture>,
}

#[derive(Default)]
struct Capture {
    order: u64,
    count: usize,
    next: usize,
    data: Vec<u8>,
    source: Vec<usize>,
}

impl State {
    pub fn invalidate(&mut self) {
        self.capture = None;
        if let Some(cancelled) = self.writer.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl Opening {
    pub fn listing_folder(&self) -> Option<FolderId> {
        self.inputs.as_ref()?.single_path()?;
        self.listing.folder
    }
    pub fn saved_listing_settings(&mut self, old: DirectoryCache, new: DirectoryCache) {
        if old != new
            && let Some(id) = self.listing_folder()
        {
            self.listing.capture = None;
            self.listing.pending = (!old.enabled(id) && new.enabled(id)).then_some(new);
            if self.listing.pending.is_some() {
                // Revoking consent removed any record observed at open. Only
                // publish if no other window has replaced it since then.
                self.listing.revision = None;
            }
        }
    }
    // A partial scan can't certify every preview. Reopen through ordinary
    // discovery once so inaccessible subtrees don't block readable siblings.
    pub fn retry_listing(&mut self, ctx: &egui::Context, current: Option<&Session>) -> bool {
        if self.listing.checking_since.is_none() || self.refreshing() || !self.refresh_failed() {
            return false;
        }
        let Some(mut paths) = self.inputs.clone() else {
            return false;
        };
        let selection = current.filter(|s| s.len() > 0).map(|s| {
            paths = paths.clone().sorted(Some(s.sort()));
            (s.current_occurrence().1, s.current().to_owned())
        });
        self.queue(paths.for_gallery(true), None, selection);
        self.listing.retrying = true;
        self.start_latest(crate::window::Repaint::current(ctx));
        ctx.request_repaint();
        true
    }

    pub fn unresolved_listing(&self) -> bool {
        self.listing.checking_since.is_some() && (self.refresh_failed() || self.checking_listing())
    }
    pub fn checking_listing(&self) -> bool {
        self.listing.checking_since.is_some() && (self.started_at.is_some() || self.refreshing())
    }

    pub fn listing_notice_due(&self, ctx: &egui::Context, show_info: bool) -> bool {
        self.checking_listing()
            && (show_info
                || self
                    .listing
                    .checking_since
                    .is_some_and(|at| crate::placeholder::progress_due(ctx, at)))
    }

    // Only copy published rows, in the order actually rendered. This avoids
    // duplicating sort keys and metadata reads, including for date sorts.
    pub fn record_listing(&mut self, ctx: &egui::Context, s: &Session) {
        if self.started_at.is_some() || self.refreshing() {
            return;
        }
        if self.listing.checking_since.is_some() && self.refresh_failed() {
            return;
        }
        self.listing.checking_since = None;
        self.listing.versions.clear();
        let (Some(config), Some(id), Some(store)) = (
            self.listing.pending,
            self.listing.folder,
            self.store.as_ref(),
        ) else {
            return;
        };
        if self.refresh_failed()
            || s.has_directory_errors()
            || self.arrivals.len() != 1
            || s.sort() == Sort::Shuffle
        {
            self.listing.pending = None;
            self.listing.capture = None;
            return;
        }
        let group = &self.arrivals[0];
        if s.pending_since().is_some() || !s.all_entries_published() || !group.waiting.is_empty() {
            return;
        }
        let Some((root, _)) = self.inputs.as_ref().and_then(OpenPaths::single_path) else {
            return;
        };
        let capture = self.listing.capture.get_or_insert_with(|| Capture {
            order: s.order_id,
            count: s.len(),
            ..Default::default()
        });
        if capture.order != s.order_id || capture.count != s.len() {
            self.listing.capture = None;
            ctx.request_repaint();
            return;
        }
        let start = Instant::now();
        for _ in 0..2048 {
            if capture.next == s.len() {
                break;
            }
            let Ok(name) = s.image(capture.next).strip_prefix(root) else {
                self.listing.pending = None;
                self.listing.capture = None;
                return;
            };
            let bytes = name.as_os_str().as_encoded_bytes();
            if capture.data.len() + bytes.len() + 1 > config.limit() {
                self.listing.pending = None;
                self.listing.capture = None;
                return;
            }
            if capture.next < pureviewer::preferences::PREVIEW_ROWS {
                capture.source.push(s.source_sequence(capture.next));
            }
            capture.data.extend_from_slice(bytes);
            capture.data.push(0);
            capture.next += 1;
            if start.elapsed() > std::time::Duration::from_micros(500) {
                break;
            }
        }
        if capture.next < s.len() {
            ctx.request_repaint();
            return;
        }
        let Some(slot) = Slot::acquire(
            &self.discovery_slots,
            MAX_DISCOVERIES,
            crate::window::Repaint::current(ctx),
        ) else {
            return;
        };
        let store = store.clone();
        let root = root.to_owned();
        let options = group.roots.options;
        let sort = s.sort();
        let snapshot = self.listing.capture.take().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.listing.writer = Some(cancelled.clone());
        let revision = self.listing.revision;
        self.listing.pending = None;
        let _ = std::thread::Builder::new().spawn(move || {
            let _slot = slot;
            if let Some(record) = store.directory_listing(&root, options, sort)
                && record.matches(id, config)
                && record.revision == revision
            {
                let _ = record.replace_ranked(&snapshot.data, &snapshot.source, &cancelled);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pureviewer::{discovery::Depth, preferences::Store};
    use std::{fs, time::Duration};
    #[test]
    fn rename_between_capture_pages_restarts_the_listing() {
        let ctx = egui::Context::default();
        let profile = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let store = Store::new(profile.path().join("preferences.toml"));
        let before = store.read().unwrap().settings();
        let id = FolderId::identify(root).unwrap();
        let mut draft = before;
        draft.directory_cache.allow(id, true);
        let config = store.save_settings(before, draft).unwrap().directory_cache;
        for i in 0..2100 {
            fs::write(root.join(format!("{i}.png")), []).unwrap();
        }
        let mut opening = Opening::new(Some(store.clone()));
        let mut session = Ok(Some(Session::open(root.to_owned()).unwrap()));
        let roots: Roots = Arc::new([(0, root.to_owned())].into());
        let events = opening.silent_folders(roots.clone(), None);
        opening.remember_inputs(&OpenPaths::new(root.to_owned(), vec![], Depth::Shallow));
        opening.listing.folder = Some(id);
        opening.listing.pending = Some(config);
        let current = session.as_mut().unwrap().as_mut().unwrap();
        current.enable_roots(roots);
        opening.record_listing(&ctx, current);
        let from = current.image(0).to_owned();
        let to = root.join("renamed.png");
        fs::rename(&from, &to).unwrap();
        events.send(Change::Rename { from, to }).unwrap();
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        let deadline = Instant::now() + Duration::from_secs(5);
        let record = store
            .directory_listing(root, Depth::Shallow.into(), Sort::Original)
            .unwrap();
        loop {
            opening.record_listing(&ctx, session.as_ref().unwrap().as_ref().unwrap());
            if let Some(paths) = record.read() {
                assert_eq!(paths[0], PathBuf::from("renamed.png"));
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
