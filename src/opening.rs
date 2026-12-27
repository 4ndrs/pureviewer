use crate::watch::{Change, Loss, Watch, WatchWorkers};
use crate::{
    loading::LoadError,
    session::{DiscoveryProgress, OpenPaths, Roots, SelectionBatch, Session},
};
use eframe::egui;
use pureviewer::discovery::Sort;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Instant,
};

const MAX_DISCOVERIES: usize = 2;
const CHANGE_LIMIT: usize = 256;
mod add;
mod listing;
mod refresh;
use pureviewer::preferences::{DirectoryCache, FolderId};

#[derive(Debug, PartialEq)]
pub enum RefreshProgress {
    Initial(usize),
    CatchUp(usize),
    Both(usize, usize),
}

#[derive(Default)]
pub struct Update {
    pub folder: bool,
    pub appended: bool,
}

enum Message {
    CheckingListing(bool),
    Validated(Vec<(u8, crate::loading::SourceVersion)>),
    Listing(FolderId, Box<DirectoryCache>, Option<u64>),
    Folder,
    Adding(usize),
    Watch(Watch, Roots),
    EmptyFolder(Sort),
    Batch(SelectionBatch),
    Done(Result<Option<Box<Session>>, LoadError>),
}

struct Slot {
    active: Arc<AtomicUsize>,
    repaint: crate::window::Repaint,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Relaxed);
        self.repaint.request();
    }
}

impl Slot {
    fn acquire(
        active: &Arc<AtomicUsize>,
        limit: usize,
        repaint: crate::window::Repaint,
    ) -> Option<Self> {
        active
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < limit).then_some(count + 1)
            })
            .ok()?;
        Some(Self {
            active: active.clone(),
            repaint,
        })
    }
}

struct Discovery {
    first: PathBuf,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Message>,
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub enum FileUpdate {
    Deferred { gone: bool },
    Present((u64, usize)),
    Removed(crate::session::Removal),
}

#[derive(Clone, Copy)]
pub enum Coverage {
    Paused,
    Checking,
    Watching(pureviewer::discovery::Depth),
    Snapshot(&'static str),
    Unavailable,
}

#[derive(Default)]
pub struct FolderStatus {
    pub inputs: std::collections::BTreeMap<usize, Coverage>,
    pub affected: usize,
    pub paused: bool,
}

impl FolderStatus {
    fn waiting(roots: &Roots, paused: bool) -> Self {
        let coverage = if paused {
            Coverage::Paused
        } else {
            Coverage::Checking
        };
        Self {
            inputs: roots
                .folder_inputs()
                .map(|(input, _)| (input, coverage))
                .collect(),
            paused,
            affected: 0,
        }
    }

    fn new(roots: &Roots, watch: &Watch) -> Self {
        let mut status = Self::default();
        let registration = watch.registration();
        for (input, root) in roots.folder_inputs() {
            let coverage = if registration.recursive.is_some() {
                Coverage::Checking
            } else if roots.options.depth == pureviewer::discovery::Depth::Shallow
                && registration.registered(root)
            {
                Coverage::Watching(roots.options.depth)
            } else {
                Coverage::Snapshot("Notifications unavailable")
            };
            status.set(input, coverage);
        }
        status
    }

    fn set(&mut self, input: usize, coverage: Coverage) {
        if let Some(old) = self.inputs.insert(input, coverage) {
            self.affected -= usize::from(!matches!(
                old,
                Coverage::Watching(_) | Coverage::Checking | Coverage::Paused
            ));
        }
        self.affected += usize::from(!matches!(
            coverage,
            Coverage::Watching(_) | Coverage::Checking | Coverage::Paused
        ));
    }

    fn scanned(&mut self, roots: &Roots, root: &std::path::Path, coverage: Coverage) {
        for &input in roots.at(root) {
            self.set(input, coverage);
        }
    }
}

struct Arrivals {
    interrupted: std::collections::HashSet<PathBuf>,
    dirty: std::collections::HashMap<PathBuf, Arc<crate::watch::recursive::Scope>>,
    all_roots: bool,
    hard_refresh: bool,
    recovery: refresh::Recovery,
    watch: Watch,
    roots: Roots,
    waiting: std::collections::VecDeque<(Change, Option<Arc<crate::watch::recursive::Scope>>)>,
    refresh: Option<refresh::Run>,
    cached: refresh::Cached,
    refresh_requested: Option<Instant>,
}

impl Arrivals {
    fn new(watch: Watch, roots: Roots, refresh_requested: Option<Instant>) -> Self {
        Self {
            watch,
            roots,
            refresh_requested,
            refresh: None,
            cached: Default::default(),
            interrupted: Default::default(),
            dirty: Default::default(),
            all_roots: false,
            hard_refresh: false,
            recovery: Default::default(),
            waiting: Default::default(),
        }
    }

    fn pause(&self, paused: bool) {
        self.watch.pause(paused);
        if let Some(replacement) = &self.recovery.replacement {
            replacement.pause(paused);
        }
    }

    fn interrupt(&mut self) {
        let mut run = self.refresh.take().unwrap();
        if let Some(requested) = run.requested.take() {
            self.interrupted.extend(requested);
        } else {
            self.all_roots = true;
        }
        self.hard_refresh |= run.hard_refresh;
    }

    fn take_rescan(&mut self) -> bool {
        if let Some(trees) = &self.watch.trees {
            let dirty = trees.take_dirty();
            let requested = !dirty.is_empty();
            self.dirty.extend(dirty);
            requested
        } else {
            match self.watch.take_loss() {
                Loss::None => return false,
                Loss::Roots(roots) => self.interrupted.extend(roots),
                Loss::All => self.all_roots = true,
            }
            true
        }
    }
}

#[derive(Default)]
pub struct Opening {
    listing: listing::State,
    pub inputs: Option<OpenPaths>,
    #[cfg(target_os = "macos")]
    pub reusable_inputs: bool,
    pub restored: Option<u64>,
    pub restore_image_view: bool,
    pub selection: Option<(usize, std::path::PathBuf)>,
    path_match: Option<usize>,
    pub name: Option<String>,
    inactive: bool,
    pub updates_paused: bool,
    retire_discovery_watch: Arc<AtomicBool>,
    resume_at: Option<f64>,
    #[cfg(test)]
    resume_after_folder: Option<mpsc::Receiver<()>>,
    #[cfg(test)]
    resume_after_prefix: Option<(usize, mpsc::Receiver<()>)>,
    refresh_slots: Arc<AtomicUsize>,
    status: FolderStatus,
    empty: Option<Sort>,
    first_added_input: Option<usize>,
    store: Option<pureviewer::preferences::Store>,
    active: Option<Discovery>,
    discovery_slots: Arc<AtomicUsize>,
    // Each picker submission keeps its own traversal options and watch.
    // The groups share one session, worker budgets and folder status panel.
    arrivals: Vec<Arrivals>,
    watch_workers: WatchWorkers,
    latest: Option<OpenPaths>,
    current_addition_offset: Option<usize>,
    buffered_images: Arc<AtomicUsize>,
    started_at: Option<Instant>,
    folder_since: Option<f64>,
}

impl Opening {
    #[cfg(target_os = "macos")]
    pub fn set_skip_folder_rescans(&self, enabled: bool) {
        self.watch_workers.set_skip_folder_rescans(enabled);
    }

    #[cfg(all(test, target_os = "macos"))]
    pub fn folder_hint_requests_rescan(&self) -> bool {
        let temp = tempfile::tempdir().unwrap();
        !matches!(
            self.watch_workers
                .watch_with_folder_hint(temp.path())
                .take_loss(),
            Loss::None
        )
    }

    #[cfg(test)]
    pub fn set_watch_budget(&mut self, limit: usize) {
        self.watch_workers.budget = crate::watch::recursive::Budget::new(limit);
    }

    #[cfg(test)]
    pub fn pause_after_folder(&mut self) -> mpsc::Sender<()> {
        let (resume, wait) = mpsc::channel();
        self.resume_after_folder = Some(wait);
        resume
    }

    #[cfg(test)]
    pub fn pause_after_prefix(&mut self) -> mpsc::Sender<()> {
        self.pause_after_batches(2)
    }

    #[cfg(test)]
    pub fn pause_after_batches(&mut self, count: usize) -> mpsc::Sender<()> {
        let (resume, wait) = mpsc::channel();
        self.resume_after_prefix = Some((count, wait));
        resume
    }

    pub fn new_tab(&self) -> Self {
        Self {
            watch_workers: self.watch_workers.clone(),
            refresh_slots: self.refresh_slots.clone(),
            discovery_slots: self.discovery_slots.clone(),
            ..Self::new(self.store.clone())
        }
    }

    pub fn toggle_live_updates(&mut self, ctx: &egui::Context) {
        self.updates_paused = !self.updates_paused;
        if self.updates_paused {
            // Discovery can still be classifying inputs or registering a stream.
            // Retire that registration without cancelling the walk itself.
            self.retire_discovery_watch.store(true, Ordering::Relaxed);
            self.resume_at = None;
            for arrivals in &mut self.arrivals {
                arrivals.refresh = None;
                arrivals.refresh_requested =
                    self.listing.checking_since.is_some().then(Instant::now);
                arrivals.cached = Default::default();
                arrivals.watch = Watch::inactive();
                arrivals.waiting.clear();
                arrivals.interrupted.clear();
                arrivals.dirty.clear();
                arrivals.hard_refresh = false;
                arrivals.all_roots = self.listing.checking_since.is_some();
                let recovery = &mut arrivals.recovery;
                recovery.replacement = None;
                self.status.paused = true;
                // Keep failed listings actionable until a successful retry.
                for (input, root) in arrivals.roots.folder_inputs() {
                    if !recovery.failed_roots.contains(root) {
                        self.status.set(input, Coverage::Paused);
                    }
                }
            }
        } else {
            let status = &mut self.status;
            status.paused = false;
            for coverage in status.inputs.values_mut() {
                if matches!(coverage, Coverage::Paused) {
                    *coverage = Coverage::Checking;
                }
            }
            self.request_refresh(ctx);
        }
        ctx.request_repaint();
    }

    pub fn suspend(&mut self) {
        self.inactive = true;
        for arrivals in &mut self.arrivals {
            arrivals.pause(true);
            // A cancelled refresh may already have retired a root. Reconcile
            // on return, but keep the other subscriptions and pending changes.
            if arrivals.refresh.is_some() {
                arrivals.refresh_requested.get_or_insert_with(Instant::now);
                arrivals.interrupt();
            }
            arrivals.cached = Default::default();
        }
    }

    pub fn resume(&mut self, ctx: &egui::Context) {
        self.inactive = false;
        for arrivals in &self.arrivals {
            arrivals.pause(false);
        }
        if !self.updates_paused && self.folder_status().is_some() {
            self.resume_at = Some(ctx.input(|i| i.time) + 0.12);
        }
    }

    pub fn settling(&self) -> bool {
        self.resume_at.is_some() && self.started_at.is_none()
    }

    pub fn can_refresh(&self) -> bool {
        !self.arrivals.is_empty()
    }

    pub fn request_refresh(&mut self, ctx: &egui::Context) {
        self.resume_at = None;
        for arrivals in &mut self.arrivals {
            arrivals.recovery.attempts = 0;
            arrivals.all_roots = true;
            arrivals.refresh_requested.get_or_insert_with(Instant::now);
        }
        ctx.request_repaint();
    }

    pub fn request_hard_refresh(&mut self, ctx: &egui::Context) {
        for arrivals in &mut self.arrivals {
            arrivals.hard_refresh = true;
        }
        self.request_refresh(ctx);
    }

    pub fn refreshing_since(&self) -> Option<Instant> {
        self.arrivals
            .iter()
            .filter_map(|a| {
                a.refresh
                    .as_ref()
                    .map(|run| run.started)
                    .or(a.refresh_requested)
            })
            .min()
    }

    pub fn refresh_progress(&self) -> Option<RefreshProgress> {
        let (mut initial, mut catch_up) = (None, None);
        for run in self.arrivals.iter().filter_map(|a| a.refresh.as_ref()) {
            match run.progress() {
                RefreshProgress::Initial(n) => *initial.get_or_insert(0) += n,
                RefreshProgress::CatchUp(n) => *catch_up.get_or_insert(0) += n,
                RefreshProgress::Both(n, m) => {
                    *initial.get_or_insert(0) += n;
                    *catch_up.get_or_insert(0) += m;
                }
            }
        }
        match (initial, catch_up) {
            (Some(n), Some(m)) => Some(RefreshProgress::Both(n, m)),
            (Some(n), None) => Some(RefreshProgress::Initial(n)),
            (None, Some(n)) => Some(RefreshProgress::CatchUp(n)),
            _ => None,
        }
    }

    pub fn folder_status(&self) -> Option<&FolderStatus> {
        (self.status.paused || self.status.affected > 0).then_some(&self.status)
    }

    #[cfg(test)]
    pub fn set_coverage(&mut self, input: usize, coverage: Coverage) {
        self.status.set(input, coverage);
    }

    pub fn refreshing(&self) -> bool {
        self.refreshing_since().is_some()
    }

    pub fn refresh_failed(&self) -> bool {
        self.arrivals
            .iter()
            .any(|a| a.recovery.retry_needed(a.refresh.as_ref()))
    }

    pub fn prepare_refresh(
        &mut self,
        session: Option<&Session>,
        gallery: &crate::gallery::Gallery,
        loader: &crate::loader::Loader,
    ) {
        for arrivals in &mut self.arrivals {
            if arrivals.take_rescan() {
                arrivals.refresh_requested.get_or_insert_with(Instant::now);
            }
            let starting = arrivals.refresh_requested.is_some()
                && arrivals.refresh.is_none()
                && self.started_at.is_none()
                && arrivals.waiting.is_empty();
            if (starting || arrivals.recovery.replacement.is_some())
                && let Some(s) = session
            {
                let mut cached = refresh::Cached::new(
                    arrivals.roots.clone(),
                    gallery
                        .refresh_sources(s)
                        .into_iter()
                        .chain(loader.refresh_sources(s.current()))
                        .chain(self.listing.versions.iter().cloned()),
                );
                cached.restore_original =
                    self.listing.checking_since.is_some() && self.listing.sorted;
                if let Some(run) = &mut arrivals.refresh {
                    run.cached = Arc::new(cached);
                } else {
                    arrivals.cached = cached;
                }
            }
        }
    }

    pub fn new(store: Option<pureviewer::preferences::Store>) -> Self {
        Self {
            store,
            ..Self::default()
        }
    }

    pub fn submit(&mut self, paths: OpenPaths, ctx: &egui::Context) {
        self.submit_to(paths, crate::window::Repaint::current(ctx));
    }

    pub fn submit_to(&mut self, paths: OpenPaths, repaint: crate::window::Repaint) {
        self.queue(paths, None, None);
        self.start_latest(repaint);
    }

    pub fn reopen(
        &mut self,
        paths: OpenPaths,
        id: u64,
        selection: Option<(usize, std::path::PathBuf)>,
    ) {
        self.queue(paths, Some(id), selection);
    }

    pub fn remember_inputs(&mut self, paths: &OpenPaths) {
        // Check a large selection once for menu availability.
        #[cfg(target_os = "macos")]
        {
            self.reusable_inputs = paths.utf8_paths();
        }
        self.inputs = Some(paths.clone());
    }

    fn queue(
        &mut self,
        paths: OpenPaths,
        restored: Option<u64>,
        selection: Option<(usize, std::path::PathBuf)>,
    ) {
        self.listing = Default::default();
        self.remember_inputs(&paths);
        #[cfg(target_os = "macos")]
        self.watch_workers.new_collection();
        self.current_addition_offset = None;
        self.restore_image_view = false;
        self.restored = restored;
        self.selection = selection;
        self.path_match = None;
        self.resume_at = None;
        self.started_at = Some(Instant::now());
        self.arrivals.clear();
        self.status = FolderStatus::default();
        self.empty = None;
        self.first_added_input = None;
        self.folder_since = None;
        // Disconnect blocked sends and release any queued watch immediately.
        // The retiring worker still owns its slot until the thread returns.
        self.active = None;
        // Each request owns its count so cancelled walks cannot affect a replacement.
        self.buffered_images = Arc::default();
        self.name = paths.single_path().map(|(path, _)| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        });
        self.latest = Some(paths);
    }

    pub fn start_latest(&mut self, repaint: crate::window::Repaint) {
        // A tab can close while its thread is in a blocked filesystem call.
        // Count the worker until it returns, independent of its receiver.
        let Some(slot) = Slot::acquire(&self.discovery_slots, MAX_DISCOVERIES, repaint.clone())
        else {
            return;
        };
        let Some(paths) = self.latest.take() else {
            return;
        };
        let (sender, result) = mpsc::sync_channel(16);
        let first = paths.first.clone();
        let addition = self.current_addition_offset;
        let selection = self.selection.clone();
        let allow_listing = selection.is_none() && !self.listing.retrying;
        let open_gallery = (selection.is_none() && !self.restore_image_view) || paths.gallery;
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        self.retire_discovery_watch = Arc::new(AtomicBool::new(self.updates_paused));
        let retired = self.retire_discovery_watch.clone();
        let watch_workers = self.watch_workers.for_discovery();
        let watch_repaint = repaint.clone();
        let store = self.store.clone();
        #[cfg(test)]
        let mut resume_after_folder = self.resume_after_folder.take();
        #[cfg(test)]
        let mut resume_after_prefix = self.resume_after_prefix.take();
        #[cfg(test)]
        let mut batches = 0;
        let buffered_images = self.buffered_images.clone();
        std::thread::spawn(move || {
            let _slot = slot;
            let send = |message| {
                if sender.send(message).is_ok() {
                    repaint.request();
                }
            };
            // Galleries can show a prefix immediately. For image view, resolve
            // the saved occurrence before displaying or recording any image.
            let mut batch = |entries| {
                send(Message::Batch(entries));
                #[cfg(test)]
                {
                    batches += 1;
                    if let Some((_, wait)) =
                        resume_after_prefix.take_if(|(count, _)| batches == *count)
                    {
                        let _ = wait.recv();
                    }
                }
            };
            let progress = |progress| {
                match progress {
                    DiscoveryProgress::Validated(order) => send(Message::Validated(order)),
                    DiscoveryProgress::CheckingListing(sorted) => {
                        send(Message::CheckingListing(sorted))
                    }
                    DiscoveryProgress::Listing(id, config, revision) => {
                        send(Message::Listing(id, config, revision))
                    }
                    DiscoveryProgress::Folder => {
                        if open_gallery {
                            send(Message::Folder);
                        }
                        #[cfg(test)]
                        if let Some(wait) = resume_after_folder.take() {
                            // Dropping the sender also releases discovery on test panic.
                            let _ = wait.recv();
                        }
                    }
                    DiscoveryProgress::Watch(roots) => {
                        let watch = if retired.load(Ordering::Relaxed) {
                            Watch::inactive()
                        } else if roots.options.depth == pureviewer::discovery::Depth::Shallow {
                            watch_workers
                                .start(&roots, watch_repaint.clone(), &worker_cancelled)
                                .unwrap_or_else(Watch::inactive)
                        } else {
                            watch_workers
                                .recursive(roots.clone(), watch_repaint.clone())
                                .unwrap_or_else(Watch::inactive)
                        };
                        let client = watch.registration().recursive;
                        send(Message::Watch(watch, roots));
                        return client;
                    }
                    DiscoveryProgress::EmptyFolder(sort) => send(Message::EmptyFolder(sort)),
                    DiscoveryProgress::BufferedImage => {
                        buffered_images.fetch_add(1, Ordering::Relaxed);
                    }
                }
                None
            };
            if let Some(offset) = addition {
                send(Message::Adding(offset));
                let result =
                    paths.discover_addition(offset, &worker_cancelled, &mut batch, progress);
                send(Message::Done(result.map(|_| None)));
                return;
            }
            let mut opened = add::discover(
                paths,
                &worker_cancelled,
                store.as_ref(),
                allow_listing,
                if open_gallery { Some(&mut batch) } else { None },
                progress,
                |offset| send(Message::Adding(offset)),
            );
            if let Some((source, path)) = selection
                && let Ok(Some(session)) = &mut opened
                && let Some(index) = session
                    .position_of((session.session_id, source))
                    .filter(|&i| session.image(i) == path)
                    .or_else(|| (0..session.len()).find(|&i| session.image(i) == path))
            {
                session.select(index);
            }
            send(Message::Done(opened.map(|s| s.map(Box::new))));
        });
        self.active = Some(Discovery {
            first,
            cancelled,
            result,
        });
    }

    // A repeated path may precede the saved occurrence. Wait for its source
    // to be published or ruled out before falling back to the first path hit.
    pub fn restore_gallery_selection(&mut self, session: &mut Session) -> bool {
        let Some((source, path)) = &self.selection else {
            return false;
        };
        let position = |source| session.position_of((session.session_id, source));
        let finished = self.started_at.is_none()
            && session.pending_since().is_none()
            && session.all_entries_published()
            && !session.searching();
        let target = match position(*source) {
            Some(index) if session.image(index) == path => Some(index),
            None if !finished => return false,
            _ => self
                .path_match
                .and_then(position)
                .filter(|&i| session.image(i) == path),
        };
        if let Some(index) = target.filter(|&i| session.matches().position(i).is_some()) {
            session.select(index);
            self.selection = None;
            return true;
        }
        if finished {
            self.selection = None;
            if session.matches().len() > 0 {
                session.select(session.matches().session_index(0));
            }
        }
        false
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
    ) -> Update {
        let mut update = Update::default();
        self.active = self.active.take().filter(|discovery| {
            // Yield promptly on the first batch. For subsequent sorted batches,
            // cap both the path count and the time spent draining the queue.
            let started = Instant::now();
            let limit = match session {
                Ok(Some(current)) => current.receive_budget(),
                _ => 128,
            };
            let mut received = 0;
            while received < limit && started.elapsed() < std::time::Duration::from_millis(1) {
                match discovery.result.try_recv() {
                    Ok(Message::Validated(order)) => {
                        if let Ok(Some(current)) = session {
                            let mut ranks = Vec::with_capacity(order.len());
                            for (i, (rank, version)) in order.into_iter().enumerate() {
                                ranks.push(rank);
                                let path = current.occurrence_path((current.session_id, i));
                                self.listing.versions.push((path.to_owned(), Some(version)));
                            }
                            current.restore_source_sequence(ranks);
                        }
                    }
                    Ok(Message::CheckingListing(sorted)) => {
                        self.listing.sorted = sorted;
                        self.listing.checking_since = Some(Instant::now());
                        for arrivals in &mut self.arrivals {
                            arrivals.all_roots = true;
                            arrivals.refresh_requested = Some(Instant::now());
                        }
                    }
                    Ok(Message::Listing(id, config, revision)) => {
                        self.listing.folder = Some(id);
                        self.listing.revision = revision;
                        if config.enabled(id) {
                            self.listing.pending = Some(*config);
                        }
                    }
                    Ok(Message::Folder) => update.folder = true,
                    Ok(Message::Adding(offset)) => {
                        self.current_addition_offset = Some(offset);
                        self.first_added_input.get_or_insert(offset);
                        if let Ok(Some(current)) = session {
                            current.begin_addition(offset);
                        }
                    }
                    Ok(Message::Watch(watch, roots)) => {
                        if let Ok(Some(current)) = session {
                            current.enable_roots(roots.clone());
                        }
                        let retired = self.retire_discovery_watch.load(Ordering::Relaxed);
                        let (watch, status) = if retired {
                            (
                                Watch::inactive(),
                                FolderStatus::waiting(&roots, self.updates_paused),
                            )
                        } else {
                            let status = FolderStatus::new(&roots, &watch);
                            (watch, status)
                        };
                        watch.pause(self.inactive);
                        self.status.paused = status.paused;
                        self.status.affected += status.affected;
                        self.status.inputs.extend(status.inputs);
                        self.arrivals.push(Arrivals::new(
                            watch,
                            roots,
                            (retired && !self.updates_paused).then(Instant::now),
                        ));
                    }
                    Ok(Message::EmptyFolder(sort)) => {
                        if !matches!(session, Ok(Some(_))) {
                            self.empty.get_or_insert(sort);
                        }
                    }
                    Ok(Message::Batch(entries)) => {
                        let entries = entries.take();
                        let mut count = entries.len();
                        received += count;
                        match session {
                            Ok(Some(s)) if self.current_addition_offset.is_some() => {
                                count = s.append_addition(entries)
                            }
                            Ok(Some(s)) => s.append(entries),
                            _ => {
                                let first = if let Some(offset) = self.first_added_input {
                                    entries.into_added_session(
                                        self.empty.unwrap_or_default(),
                                        offset,
                                        self.arrivals.iter().map(|a| a.roots.clone()),
                                    )
                                } else {
                                    entries.into_session().map(|mut first| {
                                        if let Some(arrivals) = self.arrivals.first() {
                                            first.enable_roots(arrivals.roots.clone());
                                        }
                                        first
                                    })
                                };
                                if let Some(first) = first {
                                    *session = Ok(Some(first));
                                    self.empty = None;
                                }
                            }
                        }
                        if self.path_match.is_none()
                            && let Some((_, path)) = &self.selection
                            && let Ok(Some(current)) = session
                        {
                            self.path_match = current.find_appended_path(path, count);
                        }
                        update.appended = true;
                    }
                    Ok(Message::Done(result)) => {
                        match result {
                            Ok(Some(complete)) => {
                                // Image view and Shuffle resolved the selection on the worker.
                                self.selection = None;
                                self.empty = None;
                                *session = Ok(Some(*complete));
                            }
                            Err(_) if matches!(session, Ok(Some(_))) => {}
                            Err(error) => {
                                if self.empty.is_none() {
                                    self.arrivals.clear();
                                    self.status = Default::default();
                                }
                                *session = Err(error);
                            }
                            Ok(None) => {}
                        }
                        self.started_at = None;
                        return false;
                    }
                    Err(TryRecvError::Disconnected) if self.current_addition_offset.is_some() => {
                        self.started_at = None;
                        return false;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.arrivals.clear();
                        self.status = Default::default();
                        *session =
                            Err(LoadError::new(&discovery.first, "Could not open selection"));
                        self.started_at = None;
                        return false;
                    }
                    Err(TryRecvError::Empty) => return true,
                }
            }
            ctx.request_repaint();
            true
        });
        for arrivals in &self.arrivals {
            if let Some(trees) = &arrivals.watch.trees {
                for (root, status) in trees.status.try_iter() {
                    self.status.scanned(&arrivals.roots, &root, status);
                }
            }
        }
        if update.folder {
            self.folder_since = Some(ctx.input(|i| i.time));
        }
        if let Some(due) = self.resume_at
            && self.started_at.is_none()
        {
            let wait = due - ctx.input(|i| i.time);
            if wait > 0. {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            } else {
                self.resume_at = None;
                for arrivals in &mut self.arrivals {
                    let recovery = &mut arrivals.recovery;
                    for (input, root) in arrivals.roots.folder_inputs() {
                        if matches!(
                            self.status.inputs.get(&input),
                            Some(Coverage::Snapshot(_) | Coverage::Unavailable)
                        ) {
                            arrivals.interrupted.insert(root.to_owned());
                        }
                    }
                    if !arrivals.interrupted.is_empty() {
                        recovery.attempts = 0;
                        arrivals.refresh_requested.get_or_insert_with(Instant::now);
                        ctx.request_repaint();
                    }
                }
            }
        }
        if self.latest.is_some() && (!self.inactive || self.restored.is_some()) {
            self.start_when_ready(ctx, session);
        }
        update
    }

    #[cfg(test)]
    pub fn synthetic_arrivals(&mut self) -> mpsc::SyncSender<crate::watch::Change> {
        self.silent_folders(Default::default(), None)
    }

    #[cfg(test)]
    pub fn silent_folders(
        &mut self,
        roots: Roots,
        empty: Option<Sort>,
    ) -> mpsc::SyncSender<Change> {
        let (watch, send) = Watch::synthetic();
        self.status = FolderStatus::new(&roots, &watch);
        self.empty = empty;
        self.arrivals = vec![Arrivals::new(watch, roots, None)];
        send
    }

    // Wait for the walk to finish. Its batches have priority for Original
    // order, and a path observed by both producers gets one occurrence.
    pub fn receive_arrivals(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
        hold: bool,
        mut received: impl FnMut(FileUpdate, &std::path::Path, &Session),
    ) -> bool {
        let mut changed = false;
        let mut touched = false;
        for index in 0..self.arrivals.len() {
            changed |=
                self.receive_group(index, ctx, session, hold, &mut |event, path, current| {
                    touched = true;
                    received(event, path, current);
                });
        }
        if touched {
            self.listing.invalidate();
        }
        changed
    }

    fn receive_group(
        &mut self,
        index: usize,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
        hold: bool,
        received: &mut impl FnMut(FileUpdate, &std::path::Path, &Session),
    ) -> bool {
        let (earlier, rest) = self.arrivals.split_at_mut(index);
        let (arrivals, later) = rest.split_first_mut().unwrap();
        if arrivals.recovery.replacement.is_some() {
            let unfinished = arrivals.watch.unfinished_roots();
            if !unfinished.is_empty() {
                arrivals.interrupted.extend(unfinished);
                arrivals.refresh_requested.get_or_insert_with(Instant::now);
            }
        }
        // Drain events that predate a request before collecting its baseline.
        // Only later notifications can supersede a scan result.
        while arrivals.waiting.len() < CHANGE_LIMIT {
            let Some((change, scope)) = arrivals.watch.try_recv() else {
                // Register before listing, drain the previous receiver before
                // switching, then drain events accumulated by the new watch.
                if let Some(replacement) = arrivals.recovery.replacement.take() {
                    if arrivals.take_rescan() {
                        arrivals.refresh_requested.get_or_insert_with(Instant::now);
                    }
                    arrivals.watch = replacement;
                    arrivals.recovery.attempts += 1;
                    continue;
                }
                break;
            };
            if scope.as_ref().is_some_and(|scope| !scope.active()) {
                continue;
            }
            arrivals.recovery.attempts = 0;
            if let Some(run) = &mut arrivals.refresh
                && run.saturated_by(&change, scope.as_ref())
            {
                // An interrupted pass may have detached a root before a
                // blocked listing. Preserve that request alongside newer loss.
                arrivals.interrupt();
                arrivals.refresh_requested.get_or_insert_with(Instant::now);
            }
            arrivals.waiting.push_back((change, scope));
        }
        if self.started_at.is_none()
            && arrivals.refresh.is_none()
            && arrivals.waiting.is_empty()
            && let Some(started) = arrivals.refresh_requested.take()
        {
            if !self.updates_paused
                && arrivals.roots.options.depth != pureviewer::discovery::Depth::Shallow
                && arrivals.watch.trees.is_none()
                && let Some(watch) = self
                    .watch_workers
                    .recursive(arrivals.roots.clone(), crate::window::Repaint::current(ctx))
            {
                arrivals.watch = watch;
            }
            let cached = std::mem::take(&mut arrivals.cached);
            arrivals.refresh = Some(refresh::Run::new(
                started,
                arrivals,
                self.watch_workers.clone(),
                cached,
            ));
            arrivals.hard_refresh = false;
            arrivals.all_roots = false;
            arrivals.dirty.clear();
            arrivals.interrupted.clear();
        }
        if let Some(run) = &mut arrivals.refresh
            && run.poll(
                ctx,
                session.as_ref().ok().and_then(Option::as_ref),
                &self.refresh_slots,
                &mut arrivals.recovery,
                &mut self.status,
                self.updates_paused,
            )
        {
            if let Some(order) = run.traversal.take()
                && let Ok(Some(current)) = session
            {
                order.apply(current);
            }
            arrivals.refresh = None;
            ctx.request_repaint();
        }
        if arrivals.take_rescan() {
            // A signal after prepare_refresh needs a new cache snapshot.
            arrivals.refresh_requested.get_or_insert_with(Instant::now);
            ctx.request_repaint();
        }
        if self.started_at.is_some()
            || hold
            || matches!(session, Ok(Some(s)) if !s.accepts_arrivals())
        {
            // Keep the grid still, but stop pending clipboard and file
            // gestures targeting names that have since been replaced.
            let mut held = arrivals
                .waiting
                .iter()
                .map(|(change, _)| change)
                .chain(arrivals.refresh.iter().flat_map(refresh::Run::changes))
                .peekable();
            if held.peek().is_some()
                || arrivals
                    .refresh
                    .as_ref()
                    .is_some_and(|run| run.recovered.is_some())
            {
                if let Ok(Some(current)) = session {
                    for change in held {
                        let path = match change {
                            Change::Upsert(path) | Change::Remove(path) => path,
                            Change::Rename { from, to } => {
                                received(FileUpdate::Deferred { gone: true }, from, current);
                                to
                            }
                        };
                        received(
                            FileUpdate::Deferred {
                                gone: !matches!(change, Change::Upsert(_)),
                            },
                            path,
                            current,
                        );
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            return false;
        }
        let mut appended = false;
        if let Some(root) = arrivals
            .refresh
            .as_mut()
            .and_then(|run| run.recovered.take())
        {
            if let Ok(Some(current)) = session {
                while let Some(removal) = current.retire_directory_error(&root) {
                    received(FileUpdate::Removed(removal), &root, current);
                    appended = true;
                }
                if current.len() == 0 {
                    self.empty = Some(current.sort());
                }
            }
            if self.empty.is_some() {
                *session = Err(crate::session::empty_directory_error(&root));
            }
            ctx.request_repaint();
        }
        if arrivals.refresh_requested.is_some() && arrivals.refresh.is_none() {
            ctx.request_repaint();
        }
        for _ in 0..CHANGE_LIMIT {
            if arrivals
                .waiting
                .front()
                .is_some_and(|(_, scope)| scope.as_ref().is_some_and(|s| !s.active()))
            {
                arrivals.waiting.pop_front();
                continue;
            }
            let Some((path, root)) = arrivals
                .waiting
                .pop_front()
                .map(|(change, scope)| (change, scope.map(|s| s.root.clone())))
                .or_else(|| arrivals.refresh.as_mut().and_then(refresh::Run::next))
            else {
                return appended;
            };
            // Repeated arguments on either side leave no unique mapping
            // across folders. Retire the old copies and admit the new ones.
            let path = match path {
                Change::Rename { from, to } if matches!(session, Ok(Some(s)) if !s.can_pair(&from, &to)) =>
                {
                    arrivals.waiting.push_front((Change::Upsert(to), None));
                    Change::Remove(from)
                }
                other => other,
            };
            let path = match path {
                Change::Remove(path) => {
                    if let Ok(Some(current)) = session {
                        for id in current.fixed_occurrences(&path) {
                            received(
                                FileUpdate::Present(id),
                                current.occurrence_path(id),
                                current,
                            );
                        }
                        while let Some(removal) = current.remove_in_group(
                            &path,
                            root.as_deref().unwrap_or_else(|| path.parent().unwrap()),
                            &arrivals.roots,
                        ) {
                            received(FileUpdate::Removed(removal), &path, current);
                            appended = true;
                        }
                        if current.len() == 0 {
                            self.empty = Some(current.sort());
                            *session = Err(crate::session::empty_directory_error(
                                path.parent().unwrap(),
                            ));
                        }
                    }
                    continue;
                }
                Change::Rename { from, to } => {
                    if let Ok(Some(current)) = session {
                        for id in current.fixed_occurrences(&from) {
                            received(
                                FileUpdate::Present(id),
                                current.occurrence_path(id),
                                current,
                            );
                        }
                        while let Some((id, displaced)) = current.rename(&from, &to) {
                            if let Some(removal) = displaced {
                                received(FileUpdate::Removed(removal), &to, current);
                            }
                            received(FileUpdate::Present(id), &from, current);
                            appended = true;
                        }
                    }
                    // If the source was a temporary file or discovery only
                    // saw the destination, update that name exactly once.
                    to
                }
                Change::Upsert(to) => to,
            };
            let root = root.as_deref().unwrap_or_else(|| path.parent().unwrap());
            if let Some(sort) = self.empty {
                let Some(mut first) =
                    Session::from_empty_in(&path, sort, arrivals.roots.clone(), root)
                else {
                    continue;
                };
                if let Some(offset) = self.first_added_input {
                    first.begin_addition(offset);
                    for other in earlier.iter().chain(later.iter()) {
                        first.enable_roots(other.roots.clone());
                    }
                }
                self.empty = None;
                for index in 0..first.len() {
                    received(FileUpdate::Present(first.occurrence(index)), &path, &first);
                }
                *session = Ok(Some(first));
                appended = true;
            } else if let Ok(Some(current)) = session {
                for arrival in current.arrive_in_group(&path, root, &arrivals.roots) {
                    received(
                        FileUpdate::Present(arrival.occurrence),
                        current.occurrence_path(arrival.occurrence),
                        current,
                    );
                    appended |= arrival.added;
                }
            }
        }
        ctx.request_repaint();
        appended
    }

    pub fn changes_full(&self) -> bool {
        self.arrivals.iter().any(|a| {
            a.waiting.len() == CHANGE_LIMIT || a.refresh.as_ref().is_some_and(refresh::Run::full)
        })
    }

    pub fn folder_since(&self) -> Option<f64> {
        self.folder_since
    }

    pub fn buffered_images(&self) -> usize {
        self.buffered_images.load(Ordering::Relaxed)
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.started_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn paused_live_updates_keep_manual_refresh_and_replacement_without_watching() {
        use pureviewer::discovery::Depth;
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.toggle_live_updates(&ctx);
        for depth in [Depth::Shallow, Depth::Limited(2), Depth::Recursive] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let second = root.join("second");
            std::fs::create_dir(&second).unwrap();
            std::fs::copy("tests/images/red.png", root.join("one.png")).unwrap();
            opening.submit(
                OpenPaths::new(root.to_owned(), vec![second.clone()], depth),
                &ctx,
            );
            let mut session = Ok(None);
            finish_discovery(&ctx, &mut opening, &mut session);
            let count = |s: &Result<Option<Session>, LoadError>| {
                s.as_ref().unwrap().as_ref().unwrap().len()
            };
            assert_eq!(count(&session), 1);
            assert!(opening.folder_status().unwrap().paused);
            for (i, hard) in [false, true].into_iter().enumerate() {
                std::fs::copy("tests/images/red.png", second.join(format!("{i}.png"))).unwrap();
                if hard {
                    opening.request_hard_refresh(&ctx);
                } else {
                    opening.request_refresh(&ctx);
                }
                finish_refresh(&ctx, &mut opening, &mut session);
                assert_eq!(
                    count(&session),
                    1 + (i + 1) * if depth == Depth::Shallow { 1 } else { 2 }
                );
                assert!(opening.folder_status().unwrap().paused);
                assert!(!opening.refresh_failed());
            }
            opening.toggle_live_updates(&ctx);
            assert!(opening.refreshing());
            assert!(opening.folder_status().is_none());
            finish_refresh(&ctx, &mut opening, &mut session);
            assert!(opening.folder_status().is_none());
            opening.toggle_live_updates(&ctx);
        }
    }

    #[test]
    fn live_updates_resumed_before_registration_discard_late_events_and_catch_up() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let (worker, result) = mpsc::channel();
        let mut opening = Opening {
            active: Some(Discovery {
                first: root.clone(),
                cancelled: Arc::default(),
                result,
            }),
            started_at: Some(Instant::now()),
            ..Default::default()
        };
        let (watch, events) = Watch::synthetic();
        opening.toggle_live_updates(&ctx);
        opening.toggle_live_updates(&ctx);
        let roots = Arc::new([(0, root.clone())].into());
        worker.send(Message::Watch(watch, roots)).unwrap();
        worker.send(Message::EmptyFolder(Sort::Original)).unwrap();
        events.send(Change::Upsert(root.join("stale.png"))).unwrap();
        worker.send(Message::Done(Ok(None))).unwrap();
        let mut session = Ok(None);
        finish_discovery(&ctx, &mut opening, &mut session);
        assert!(opening.refreshing());
        assert!(opening.folder_status().is_none());
        let current = root.join("current.png");
        std::fs::copy("tests/images/red.png", &current).unwrap();
        opening.receive_arrivals(&ctx, &mut session, false, |_, path, _| {
            assert_eq!(path, current)
        });
        finish_refresh(&ctx, &mut opening, &mut session);
        let session = session.unwrap().unwrap();
        assert_eq!(session.len(), 1);
        assert_eq!(session.current(), current);
        assert!(opening.folder_status().is_none());
    }

    #[test]
    fn pausing_live_updates_keeps_listing_errors_until_successful_refresh() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("offline");
        let mut opening = Opening::default();
        opening.silent_folders(Arc::new([(0, root.clone())].into()), Some(Sort::Original));
        let mut session = Ok(None);
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.refresh_failed());
        opening.toggle_live_updates(&ctx);
        assert!(opening.refresh_failed());
        assert!(matches!(
            opening.folder_status().unwrap().inputs[&0],
            Coverage::Unavailable
        ));
        std::fs::create_dir(root).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(!opening.refresh_failed());
        assert!(matches!(
            opening.folder_status().unwrap().inputs[&0],
            Coverage::Paused
        ));
    }

    #[test]
    fn saturated_manual_refresh_still_retries_a_snapshot_alongside_a_newer_dirty_root() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let tree = temp.path().join("tree");
        let active = temp.path().join("active");
        std::fs::create_dir_all(tree.join("too/large")).unwrap();
        std::fs::create_dir(&active).unwrap();
        let file = active.join("photo.png");
        std::fs::copy("tests/images/red.png", &file).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(2);
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(tree.clone(), vec![active.clone()], Depth::Recursive),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        assert_eq!(opening.folder_status().unwrap().affected, 1);
        std::fs::remove_dir_all(tree.join("too")).unwrap();
        let arrivals = &opening.arrivals[0];
        let client = arrivals.watch.registration().recursive.unwrap();
        // Keep the request running behind occupied listing workers.
        opening
            .refresh_slots
            .store(refresh::MAX_WORKERS, Ordering::Relaxed);
        opening.request_refresh(&ctx);
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        opening.arrivals[0].refresh.as_mut().unwrap().touch_limit = 1;
        client.inject(
            notify::Event::new(notify::EventKind::Any).add_path(active.canonicalize().unwrap()),
        );
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        let close = notify::EventKind::Access(notify::event::AccessKind::Close(
            notify::event::AccessMode::Write,
        ));
        client.inject(notify::Event::new(close).add_path(file.canonicalize().unwrap()));
        let deadline = Instant::now() + Duration::from_secs(3);
        while opening.arrivals[0].refresh.is_some() {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        opening.refresh_slots.store(0, Ordering::Relaxed);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.folder_status().is_none());
    }

    #[test]
    fn setup_loss_cannot_readmit_a_root_after_it_falls_back_to_snapshot() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let child = root.join("child");
        std::fs::create_dir(&child).unwrap();
        let mut roots = crate::session::RootSet::from([(0, root.to_owned())]);
        roots.options.depth = Depth::Recursive;
        let roots = Arc::new(roots);
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(1);
        let watch = opening
            .watch_workers
            .recursive(roots.clone(), crate::window::Repaint::current(&ctx))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        let (send, result) = mpsc::channel();
        opening.started_at = Some(Instant::now());
        opening.active = Some(Discovery {
            first: root.to_owned(),
            cancelled: Arc::default(),
            result,
        });
        send.send(Message::Watch(watch, roots)).unwrap();
        send.send(Message::EmptyFolder(Sort::Original)).unwrap();
        let mut session = Ok(None);
        opening.update(&ctx, &mut session);
        let mut pass = client.begin(root, &AtomicBool::new(false));
        pass.before(root, None);
        client.inject(
            notify::Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan),
        );
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        assert!(opening.refreshing());
        pass.before(&child, crate::watch::directory_identity(&child));
        pass.discovered(Some(true));
        std::fs::remove_dir(&child).unwrap();
        std::fs::write(root.join("silent.png"), []).unwrap();
        send.send(Message::Done(Ok(None))).unwrap();
        finish_discovery(&ctx, &mut opening, &mut session);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.folder_status().is_some());
        assert!(matches!(session, Ok(None)));
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.folder_status().is_none());
        assert_eq!(session.unwrap().unwrap().len(), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_stream_limit_counts_distinct_explicit_roots_only() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let roots: Vec<_> = (0..65).map(|i| temp.path().join(i.to_string())).collect();
        for root in &roots {
            std::fs::create_dir_all(root.join("child")).unwrap();
        }
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(&roots[0], &alias).unwrap();
        std::fs::write(roots[64].join("child/photo.png"), []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(OpenPaths::new(alias, roots, Depth::Recursive), &ctx);
        // FSEvents resolves the ancestors of each of the 64 explicit
        // roots for WatchRoot. Allow for those separate native starts.
        finish_discovery_with_timeout(&ctx, &mut opening, &mut session, Duration::from_secs(30));
        let status = opening.folder_status().expect("65th stream must fall back");
        assert_eq!(status.affected, 1);
        assert!(matches!(
            status.inputs[&65],
            Coverage::Snapshot("Folder stream limit reached")
        ));
        assert_eq!(session.unwrap().unwrap().len(), 1);
    }

    #[test]
    fn nested_event_during_refresh_does_not_hide_the_same_path_in_a_snapshot() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let album = root.join("album");
        std::fs::create_dir(&album).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(1);
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(album.clone(), vec![root.into()], Depth::Recursive),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        let image = album.join("photo.png");
        std::fs::copy("tests/images/red.png", &image).unwrap();
        opening.request_refresh(&ctx);
        let deadline = Instant::now() + Duration::from_secs(3);
        let client = opening.arrivals[0].watch.registration().recursive.unwrap();
        loop {
            opening.receive_arrivals(&ctx, &mut session, true, |_, _, _| {});
            let close = notify::EventKind::Access(notify::event::AccessKind::Close(
                notify::event::AccessMode::Write,
            ));
            client.inject(notify::Event::new(close).add_path(image.canonicalize().unwrap()));
            if !opening.arrivals[0].waiting.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        finish_refresh(&ctx, &mut opening, &mut session);
        assert_eq!(session.unwrap().unwrap().len(), 2);
    }

    #[test]
    fn growth_past_the_budget_keeps_incoming_images_and_refresh_can_restore_coverage() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(1);
        let mut session = Ok(None);
        opening.submit(OpenPaths::new(root.into(), vec![], Depth::Limited(2)), &ctx);
        finish_discovery(&ctx, &mut opening, &mut session);
        assert!(opening.folder_status().is_none());
        let client = opening.arrivals[0].watch.registration().recursive.unwrap();
        let added = root.join("incoming");
        let photo = added.join("photo.png");
        std::fs::create_dir_all(added.join("too-deep")).unwrap();
        std::fs::write(&photo, []).unwrap();
        std::fs::write(added.join("too-deep/skip.png"), []).unwrap();
        client.inject(
            notify::Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan),
        );
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        assert!(opening.refreshing());
        finish_refresh(&ctx, &mut opening, &mut session);
        assert_eq!(opening.folder_status().unwrap().affected, 1);
        let current = session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current.current(), photo);
        std::fs::remove_dir_all(added).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(session.is_err());
        assert!(opening.folder_status().is_none());
    }

    #[test]
    fn nested_writes_route_to_live_occurrences_without_refreshing_the_snapshot() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let album = root.join("album");
        std::fs::create_dir(&album).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(1);
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                root.into(),
                vec![album.clone(), album.clone()],
                Depth::Recursive,
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        std::fs::write(root.join("snapshot-only.png"), []).unwrap();
        let image = album.join("photo.png");
        std::fs::copy("tests/images/red.png", &image).unwrap();
        let close = notify::EventKind::Access(notify::event::AccessKind::Close(
            notify::event::AccessMode::Write,
        ));
        let client = opening.arrivals[0].watch.registration().recursive.unwrap();
        // FSEvents can deliver the initial directory creation after startup.
        client.inject(
            notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::Folder))
                .add_path(album.canonicalize().unwrap()),
        );
        client.inject(notify::Event::new(close).add_path(image.canonicalize().unwrap()));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(!opening.refreshing());
            if let Ok(Some(current)) = &session {
                assert_eq!(current.len(), 2);
                assert_eq!(current.image(0), image);
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn hidden_cache_discovery_continues_after_watch_capacity_is_exhausted() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join(".cache");
        std::fs::create_dir(&cache).unwrap();
        for i in 0..1024 {
            std::fs::write(cache.join(format!(".{i}.png")), []).unwrap();
        }
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(1);
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                temp.path().into(),
                vec![],
                crate::FolderOptions {
                    depth: crate::Depth::Recursive,
                    include_hidden: true,
                },
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        assert_eq!(session.unwrap().unwrap().len(), 1024);
        assert_eq!(opening.folder_status().unwrap().affected, 1);
    }

    #[test]
    fn recursive_budget_falls_back_per_input_without_truncating_discovery() {
        use pureviewer::discovery::Depth;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let album = root.join("album");
        std::fs::create_dir_all(album.join("empty")).unwrap();
        std::fs::write(album.join("photo.png"), []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.set_watch_budget(2);
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(root.into(), vec![album.clone(), album], Depth::Recursive),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        assert_eq!(session.unwrap().unwrap().len(), 3);
        let status = opening.folder_status().unwrap();
        assert_eq!(status.affected, 1);
        assert!(matches!(
            status.inputs[&0],
            Coverage::Snapshot("Folder limit reached")
        ));
        assert!(matches!(
            status.inputs[&1],
            Coverage::Watching(Depth::Recursive)
        ));
        assert!(matches!(
            status.inputs[&2],
            Coverage::Watching(Depth::Recursive)
        ));
    }

    fn finish_discovery(
        ctx: &egui::Context,
        opening: &mut Opening,
        session: &mut Result<Option<Session>, LoadError>,
    ) {
        finish_discovery_with_timeout(ctx, opening, session, Duration::from_secs(5));
    }

    fn finish_discovery_with_timeout(
        ctx: &egui::Context,
        opening: &mut Opening,
        session: &mut Result<Option<Session>, LoadError>,
        timeout: Duration,
    ) {
        let deadline = Instant::now() + timeout;
        while opening.started_at().is_some() {
            opening.update(ctx, session);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn finish_refresh(
        ctx: &egui::Context,
        opening: &mut Opening,
        session: &mut Result<Option<Session>, LoadError>,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while opening.refreshing() {
            opening.receive_arrivals(ctx, session, false, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn listing_keeps_the_complete_record_on_failure_and_replays_watched_arrivals_once() {
        use pureviewer::discovery::Depth;
        let ctx = egui::Context::default();
        for fail in [true, false] {
            let profile = tempfile::tempdir().unwrap();
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path().join("root");
            std::fs::create_dir(&root).unwrap();
            std::fs::copy("tests/images/red.png", root.join("frame.png")).unwrap();
            let store =
                pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
            let original = store.read().unwrap().settings();
            let mut draft = original;
            draft
                .directory_cache
                .allow(FolderId::identify(&root).unwrap(), true);
            store.save_settings(original, draft).unwrap();
            let record = store
                .directory_listing(&root, Default::default(), Sort::Original)
                .unwrap();
            record
                .replace(b"frame.png\0gone.png\0", &Default::default())
                .unwrap();
            let mut opening = Opening::new(Some(store));
            opening.submit(OpenPaths::new(root.clone(), vec![], Depth::Shallow), &ctx);
            let mut session = Ok(None);
            finish_discovery(&ctx, &mut opening, &mut session);
            let (watch, events) = Watch::synthetic();
            opening.arrivals[0].watch = watch;
            let (resume, wait) = mpsc::channel();
            opening.arrivals[0].recovery.delay_listing = Some((root.clone(), wait));
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            let detached = folder.path().join("detached");
            if fail {
                std::fs::rename(&root, &detached).unwrap();
            } else {
                let path = root.join("arrival.png");
                std::fs::copy("tests/images/red.png", &path).unwrap();
                events.send(Change::Upsert(path)).unwrap();
                opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            }
            resume.send(()).unwrap();
            finish_refresh(&ctx, &mut opening, &mut session);
            let current = session.unwrap().unwrap();
            opening.record_listing(&ctx, &current);
            if fail {
                assert!(opening.unresolved_listing());
                std::fs::rename(detached, &root).unwrap();
                assert_eq!(
                    record.read().unwrap(),
                    [PathBuf::from("frame.png"), PathBuf::from("gone.png")]
                );
            } else {
                assert!(!opening.unresolved_listing());
                assert_eq!(current.len(), 2);
                assert_eq!(current.image(1), root.join("arrival.png"));
            }
        }
    }

    #[test]
    fn listing_rechecks_images_changed_while_the_first_refresh_is_blocked() {
        let ctx = egui::Context::default();
        let profile = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("frame.png");
        std::fs::copy("tests/images/red.png", &path).unwrap();
        let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
        let original = store.read().unwrap().settings();
        let mut draft = original;
        draft
            .directory_cache
            .allow(FolderId::identify(folder.path()).unwrap(), true);
        store.save_settings(original, draft).unwrap();
        let record = store
            .directory_listing(folder.path(), Default::default(), Sort::Original)
            .unwrap();
        record.replace(b"frame.png\0", &Default::default()).unwrap();
        let mut opening = Opening::new(Some(store));
        opening.toggle_live_updates(&ctx);
        opening.submit(
            OpenPaths::new(
                folder.path().to_owned(),
                vec![],
                pureviewer::discovery::Depth::Shallow,
            ),
            &ctx,
        );
        let mut session = Ok(None);
        finish_discovery(&ctx, &mut opening, &mut session);
        assert!(opening.checking_listing());
        let (resume, wait) = mpsc::channel();
        opening.arrivals[0].recovery.delay_listing = Some((folder.path().to_owned(), wait));
        let budget = crate::memory::Budget::new(1 << 20);
        let gallery = crate::gallery::Gallery::new(None, budget.clone());
        let loader = crate::loader::Loader::new(ctx.clone(), budget);
        opening.prepare_refresh(session.as_ref().unwrap().as_ref(), &gallery, &loader);
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        std::thread::sleep(Duration::from_millis(160));
        assert_eq!(
            gallery.refresh_label(&ctx, &opening, false).as_deref(),
            Some("Checking saved listing…")
        );
        image::RgbImage::new(31, 35).save(&path).unwrap();
        resume.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut changed = 0;
        while opening.refreshing() {
            opening.receive_arrivals(&ctx, &mut session, false, |update, file, _| {
                if matches!(update, FileUpdate::Present(_)) && file == path {
                    changed += 1
                }
            });
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(changed, 1);
        assert_eq!(gallery.refresh_label(&ctx, &opening, false), None);
        assert_eq!(session.unwrap().unwrap().len(), 1);
    }

    #[test]
    fn replacing_a_recursive_collection_discards_held_and_queued_refresh_pages() {
        use pureviewer::discovery::Depth;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("old");
        let nested = root.join("child");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("original.png"), []).unwrap();
        let replacement = dir.path().join("new.png");
        std::fs::write(&replacement, []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(OpenPaths::new(root, vec![], Depth::Recursive), &ctx);
        finish_discovery(&ctx, &mut opening, &mut session);
        for i in 0..1024 {
            std::fs::write(nested.join(format!("{i}.png")), []).unwrap();
        }
        opening.request_refresh(&ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !opening.changes_full() {
            opening.receive_arrivals(&ctx, &mut session, true, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().len(), 1);
        session = Ok(None);
        opening.submit(
            OpenPaths::new(replacement.clone(), vec![], Depth::Recursive),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| panic!("stale update"));
        assert!(!opening.refreshing());
        let current = session.unwrap().unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current.current(), replacement);
    }

    fn with_unreadable_path(path: &std::path::Path, check: impl FnOnce()) {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };
        let metadata = fs::metadata(path).unwrap();
        let readable = || {
            if metadata.is_dir() {
                fs::read_dir(path).is_ok()
            } else {
                fs::File::open(path).is_ok()
            }
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        let bypassed = readable();
        let hidden = path.with_file_name(".saved");
        if bypassed {
            // Privileged runs can bypass mode bits. Force a real lookup error.
            fs::rename(path, &hidden).unwrap();
            symlink(path, path).unwrap();
            assert!(!readable());
        }
        check();
        if bypassed {
            fs::remove_file(path).unwrap();
            fs::rename(hidden, path).unwrap();
        }
        fs::set_permissions(path, metadata.permissions()).unwrap();
    }

    #[test]
    fn recursive_refresh_does_not_remove_an_extensionless_image_on_probe_failure() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("child/photo");
        fs::create_dir(dir.path().join("child")).unwrap();
        fs::copy("tests/images/red.png", &image).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                dir.path().into(),
                vec![],
                pureviewer::discovery::Depth::Recursive,
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        with_unreadable_path(&image, || {
            opening.request_refresh(&ctx);
            finish_refresh(&ctx, &mut opening, &mut session);
        });
        assert!(opening.refresh_failed());
        assert!(matches!(
            opening.folder_status().unwrap().inputs[&0],
            Coverage::Snapshot("Some items could not be checked")
        ));
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().current(), image);
        fs::write(&image, b"text").unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(session.is_err());
    }

    #[test]
    fn refresh_preserves_relative_and_absolute_routes_from_an_empty_gallery() {
        use pureviewer::discovery::Depth;
        for depth in [Depth::Shallow, Depth::Recursive, Depth::Limited(2)] {
            let dir = tempfile::tempdir_in(".").unwrap();
            let cwd = std::env::current_dir().unwrap();
            let relative = std::path::Path::new(".").join(dir.path().strip_prefix(&cwd).unwrap());
            let inner = dir.path().join("child");
            std::fs::create_dir(&inner).unwrap();
            let absolute = if depth == Depth::Shallow {
                dir.path().to_owned()
            } else {
                inner
            };
            let ctx = egui::Context::default();
            let mut opening = Opening::default();
            let mut session = Ok(None);
            opening.submit(
                OpenPaths::new(relative.clone(), vec![absolute.clone()], depth),
                &ctx,
            );
            finish_discovery(&ctx, &mut opening, &mut session);
            let file = absolute.join("photo.png");
            std::fs::write(&file, []).unwrap();
            opening.request_refresh(&ctx);
            finish_refresh(&ctx, &mut opening, &mut session);
            let current = session.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(current.len(), 2);
            assert_eq!(
                current.image(0),
                relative.join(file.strip_prefix(dir.path()).unwrap())
            );
            assert_eq!(current.image(1), file);
            std::fs::remove_file(file).unwrap();
            opening.request_refresh(&ctx);
            finish_refresh(&ctx, &mut opening, &mut session);
            assert!(session.is_err());
        }
    }

    #[test]
    fn hard_refresh_waits_for_nested_listings_before_invalidating_shared_pixels() {
        let parent = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir_in(parent.path()).unwrap();
        let folder = dir.path().join("sub");
        let photo = folder.join("same.png");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&photo, []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                photo.clone(),
                vec![dir.path().to_owned()],
                pureviewer::discovery::Depth::Recursive,
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        let gallery = crate::gallery::Gallery::new(None, crate::memory::Budget::new(1 << 20));
        let (mut loader, _reads) = crate::loader::controlled();
        loader.request_window(&ctx, 1, photo.clone(), vec![], Instant::now());
        let deadline = Instant::now() + Duration::from_secs(5);
        let offline = dir.path().with_extension("offline");
        for online in [false, true] {
            if online {
                std::fs::rename(&offline, dir.path()).unwrap();
            } else {
                std::fs::rename(dir.path(), &offline).unwrap();
            }
            opening.request_hard_refresh(&ctx);
            opening.prepare_refresh(session.as_ref().unwrap().as_ref(), &gallery, &loader);
            let mut updates = Vec::new();
            while opening.refreshing() {
                opening.receive_arrivals(&ctx, &mut session, false, |update, _, _| {
                    if let FileUpdate::Present(id) = update {
                        updates.push(id.1);
                    }
                });
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            if online {
                assert_eq!(updates, [0, 1]);
            } else {
                assert!(updates.is_empty());
            }
        }
    }

    #[test]
    fn recursive_refresh_keeps_a_failed_subtree_until_a_successful_retry() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        let photo = blocked.join("day/photo.png");
        let sibling = dir.path().join("available.png");
        fs::create_dir_all(photo.parent().unwrap()).unwrap();
        fs::write(&photo, []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                dir.path().into(),
                vec![],
                pureviewer::discovery::Depth::Recursive,
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        let selected = session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .current_occurrence();
        fs::write(&sibling, []).unwrap();
        fs::remove_file(&photo).unwrap();
        with_unreadable_path(&blocked, || {
            // Queue loss on the old watch before the listing retires it.
            let arrivals = &opening.arrivals[0];
            let client = arrivals.watch.registration().recursive.unwrap();
            opening
                .refresh_slots
                .store(refresh::MAX_WORKERS, Ordering::Relaxed);
            opening.request_refresh(&ctx);
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            client.inject(
                notify::Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan),
            );
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            opening.refresh_slots.store(0, Ordering::Relaxed);
            finish_refresh(&ctx, &mut opening, &mut session);
        });
        {
            let current = session.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(current.current_occurrence(), selected);
            assert_eq!(current.image(1), sibling);
            assert!(opening.refresh_failed());
            assert!(matches!(
                opening.folder_status().unwrap().inputs[&0],
                Coverage::Snapshot("Some items could not be checked")
            ));
        }
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(!opening.refresh_failed());
        let current = session.unwrap().unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current.current(), sibling);
    }

    #[test]
    fn rescanning_a_healthy_root_keeps_the_retry_warning_for_a_missing_root() {
        use pureviewer::discovery::Depth;
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let healthy = dir.path().join("healthy");
        let missing = dir.path().join("missing");
        fs::create_dir(&healthy).unwrap();
        fs::create_dir(&missing).unwrap();
        let photo = missing.join("photo.png");
        fs::write(&photo, []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(missing.clone(), vec![healthy.clone()], Depth::Recursive),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        fs::rename(&missing, dir.path().join("detached")).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.refresh_failed());

        let added = healthy.join("added.png");
        fs::write(&added, []).unwrap();
        let arrivals = &opening.arrivals[0];
        let client = arrivals.watch.registration().recursive.unwrap();
        client.inject(
            notify::Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan),
        );
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.current(), photo);
        assert_eq!(current.image(1), added);
        assert!(opening.refresh_failed());
    }

    #[test]
    fn repeated_root_arrivals_stay_grouped_across_removal_and_reinsertion() {
        let root = PathBuf::from("photos");
        let roots: Roots =
            Arc::new([(0, root.clone()), (1, root.clone()), (2, root.clone())].into());
        let mut current =
            Session::from_empty(root.join("first.png"), Sort::Original, roots).unwrap();
        current.select(1);
        let selected = current.current_occurrence();
        for n in 0..1024 {
            current.arrive_all(&root.join(format!("{n}.png")));
        }
        let removed = root.join("10.png");
        while current.remove(&removed).is_some() {}
        current.arrive_all(&removed);
        assert_eq!(current.current_occurrence(), selected);
        assert_eq!(current.len(), 3075);
        for start in [0, 1025, 2050] {
            assert_eq!(current.image(start), root.join("first.png"));
            assert_eq!(current.image(start + 11), root.join("11.png"));
            assert_eq!(current.image(start + 1024), removed);
            for index in start..start + 1025 {
                assert_eq!(current.position_of(current.occurrence(index)), Some(index));
            }
        }
    }

    #[test]
    fn refresh_routes_changes_to_repeated_overlapping_roots_and_keeps_fixed_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let inner = root.join("inner");
        std::fs::create_dir_all(inner.join("day")).unwrap();
        let explicit = inner.join("day/explicit.png");
        std::fs::write(&explicit, []).unwrap();
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(
                root.into(),
                vec![explicit.clone(), inner.clone(), root.into()],
                pureviewer::discovery::Depth::Limited(2),
            ),
            &ctx,
        );
        finish_discovery(&ctx, &mut opening, &mut session);
        let selected = session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .current_occurrence();
        let common = inner.join("sun.png");
        let deep = inner.join("day/moon.png");
        std::fs::remove_file(&explicit).unwrap();
        std::fs::write(&common, []).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        std::fs::write(&deep, []).unwrap();
        opening.request_hard_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.current_occurrence(), selected);
        assert_eq!(
            (0..current.len())
                .map(|i| current.image(i))
                .collect::<Vec<_>>(),
            [&common, &explicit, &common, &deep, &common]
        );
    }

    #[test]
    fn refresh_reuses_depth_and_preserves_the_surviving_duplicate_basename() {
        use pureviewer::discovery::Depth;
        for depth in [Depth::Recursive, Depth::Limited(2)] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let a = root.join("a/same.png");
            let b = root.join("b/same.png");
            let deep = root.join("a/deep/new.png");
            std::fs::create_dir_all(deep.parent().unwrap()).unwrap();
            std::fs::create_dir(root.join("b")).unwrap();
            for file in [&a, &b] {
                std::fs::write(file, []).unwrap();
            }
            let ctx = egui::Context::default();
            let mut opening = Opening::default();
            let mut session = Ok(None);
            opening.submit(OpenPaths::new(root.into(), vec![], depth), &ctx);
            finish_discovery(&ctx, &mut opening, &mut session);
            let current = session.as_mut().unwrap().as_mut().unwrap();
            current.select(usize::from(current.current() != b));
            let selected = current.current_occurrence();
            std::fs::remove_file(a).unwrap();
            std::fs::write(&deep, []).unwrap();
            opening.request_refresh(&ctx);
            finish_refresh(&ctx, &mut opening, &mut session);
            let current = session.unwrap().unwrap();
            assert_eq!(current.current_occurrence(), selected);
            assert_eq!(current.current(), b);
            assert_eq!(current.image(0), b);
            if depth == Depth::Recursive {
                assert_eq!(current.image(1), deep);
            } else {
                assert_eq!(current.len(), 1);
            }
        }
    }

    #[test]
    fn a_silent_date_change_reorders_an_offscreen_file_without_reloading_unchanged_files() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let recent = dir.path().join("recent.png");
        let older = dir.path().join("older.png");
        let set_time = |path: &std::path::Path, seconds| {
            std::fs::File::create(path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        };
        set_time(&recent, 200);
        set_time(&older, 100);
        let roots: Roots = Arc::new([(0, dir.path().to_owned())].into());
        let mut current = Session::open(dir.path().to_owned()).unwrap();
        current.enable_roots(roots.clone());
        current.request_sort(Sort::Newest);
        let workers = crate::session::SortWorkers::default();
        let settle = |s: &mut Session| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !s.update_sort(&ctx, false, &workers) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        settle(&mut current);
        current.select(0);
        assert_eq!(current.current(), recent);
        let selected = current.current_occurrence();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let _events = opening.silent_folders(roots, None);
        set_time(&older, 300);
        opening.request_refresh(&ctx);
        let mut updates = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(3);
        while opening.refreshing() {
            opening.receive_arrivals(&ctx, &mut session, false, |_, path, _| {
                updates.push(path.to_owned())
            });
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(updates, std::slice::from_ref(&older));
        let mut current = session.unwrap().unwrap();
        settle(&mut current);
        assert_eq!(current.image(0), older);
        assert_eq!(current.current_occurrence(), selected);
        assert_eq!(current.index(), 1);
    }

    #[test]
    fn a_recovered_empty_folder_retires_its_error_cells_in_a_mixed_selection() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("album");
        let image = dir.path().join("fixed.png");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(&image, []).unwrap();
        let paths = OpenPaths::new(
            root.clone(),
            vec![image.clone(), root.clone()],
            pureviewer::discovery::Depth::Shallow,
        );
        let mut opening = Opening::default();
        let mut current = paths
            .discover(&Default::default(), None, None, |progress| {
                if let DiscoveryProgress::Watch(roots) = progress {
                    opening.silent_folders(roots, None);
                    std::fs::remove_dir(&root).unwrap();
                }
            })
            .unwrap()
            .unwrap();
        current.enable_roots(opening.arrivals[0].roots.clone());
        assert_eq!(current.len(), 3);
        assert_eq!(current.discovered_len(), 1);
        let mut session = Ok(Some(current));
        std::fs::create_dir(&root).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current.discovered_len(), 1);
        assert_eq!(current.current(), image);
    }

    #[test]
    fn a_refresh_requested_during_a_failed_walk_recovers_the_classified_folder() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("album");
        std::fs::create_dir(&root).unwrap();
        let paths = OpenPaths::new(root.clone(), vec![], pureviewer::discovery::Depth::Shallow);
        let (send, result) = mpsc::channel();
        let mut opening = Opening {
            started_at: Some(Instant::now()),
            active: Some(Discovery {
                first: root.clone(),
                cancelled: Arc::default(),
                result,
            }),
            ..Default::default()
        };
        let mut session = Ok(None);
        let discovered =
            paths.discover(&Default::default(), None, None, |progress| match progress {
                DiscoveryProgress::Watch(roots) => {
                    send.send(Message::Watch(Watch::synthetic().0, roots))
                        .unwrap();
                    opening.update(&ctx, &mut session);
                    opening.request_refresh(&ctx);
                    std::fs::remove_dir(&root).unwrap();
                }
                DiscoveryProgress::EmptyFolder(sort) => {
                    send.send(Message::EmptyFolder(sort)).unwrap()
                }
                _ => {}
            });
        assert!(discovered.is_err());
        send.send(Message::Done(discovered.map(|s| s.map(Box::new))))
            .unwrap();
        opening.update(&ctx, &mut session);
        assert!(opening.can_refresh());
        assert!(opening.refreshing());
        std::fs::create_dir(&root).unwrap();
        let image = root.join("restored.png");
        std::fs::write(&image, []).unwrap();
        finish_refresh(&ctx, &mut opening, &mut session);
        assert_eq!(session.unwrap().unwrap().current(), image);
    }

    #[test]
    fn a_new_file_cannot_displace_the_surviving_neighbor_of_a_removed_selection() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        for name in ["first.png", "second.png"] {
            std::fs::write(root.join(name), []).unwrap();
        }
        let roots: Roots = Arc::new([(0, root.clone())].into());
        let mut current = Session::open(root.clone()).unwrap();
        current.enable_roots(roots.clone());
        current.select(1);
        let survivor = current.occurrence(0);
        std::fs::remove_file(current.current()).unwrap();
        std::fs::write(root.join("new.png"), []).unwrap();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        opening.silent_folders(roots, None);
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.len(), 2);
        assert_eq!(current.current_occurrence(), survivor);
    }

    #[test]
    fn another_device_at_the_same_path_cannot_replace_the_gallery_without_native_support() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let file = root.join("mounted.png");
        std::fs::write(&file, []).unwrap();
        let mut current = Session::open(root.clone()).unwrap();
        let sibling = tempfile::tempdir().unwrap();
        let mut roots: Roots = Arc::new([(0, root.clone()), (1, sibling.path().to_owned())].into());
        let different_device = crate::watch::directory_identity(&root)
            .unwrap()
            .0
            .wrapping_add(1);
        Arc::get_mut(&mut roots)
            .unwrap()
            .devices
            .insert(root.clone(), different_device);
        current.enable_roots(roots.clone());
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        opening.silent_folders(roots, None);
        opening.arrivals[0].watch = Watch::inactive();
        std::fs::remove_file(&file).unwrap();
        std::fs::write(root.join("underlying.png"), []).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.refresh_failed());
        let registration = opening.arrivals[0].watch.registration();
        assert!(registration.device(&root).is_none());
        assert!(registration.device(sibling.path()).is_some());
        let status = opening.folder_status().expect("uncovered shallow input");
        assert!(matches!(status.inputs[&0], Coverage::Unavailable));
        assert!(matches!(
            status.inputs[&1],
            Coverage::Watching(pureviewer::discovery::Depth::Shallow)
        ));
        assert_eq!(session.unwrap().unwrap().current(), file);
    }

    #[test]
    fn a_stalled_refresh_yields_to_one_catch_up_after_a_burst_of_distinct_paths() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let roots: Roots = Arc::new([(0, root.clone())].into());
        let mut opening = Opening::default();
        opening.silent_folders(roots, Some(Sort::Original));
        let (_release, stalled) = mpsc::channel();
        let arrivals = &mut opening.arrivals[0];
        arrivals.watch = Watch::inactive();
        arrivals.recovery.delay = Some(stalled);
        let mut session = Ok(None);
        opening.request_refresh(&ctx);
        let deadline = Instant::now() + Duration::from_secs(3);
        while opening.arrivals[0].recovery.delay.is_some() {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        let (watch, events) = Watch::synthetic();
        opening.arrivals[0].watch = watch;
        let silent = root.join("silent.png");
        std::fs::write(&silent, []).unwrap();
        for batch in 0..refresh::MAX_TOUCHED / CHANGE_LIMIT {
            for i in 0..CHANGE_LIMIT {
                events
                    .try_send(Change::Remove(root.join(format!("{batch}-{i}.png"))))
                    .unwrap();
            }
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        }
        assert!(opening.arrivals[0].refresh_requested.is_some());
        finish_refresh(&ctx, &mut opening, &mut session);
        assert_eq!(session.unwrap().unwrap().current(), silent);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn refresh_recovers_an_unnamed_save_after_a_skipped_folder_hint() {
        let ctx = egui::Context::default();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_owned();
        let image = root.join("silent.png");
        std::fs::copy("tests/images/red.png", &image).unwrap();
        let window = Opening::default();
        window.set_skip_folder_rescans(true);
        let mut tab = window.new_tab();
        tab.silent_folders(Arc::new([(0, root.clone())].into()), Some(Sort::Original));
        tab.arrivals[0].watch = tab.watch_workers.watch_with_folder_hint(&root);
        let mut session = Ok(None);
        tab.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        assert!(!tab.refreshing());
        assert!(session.as_ref().unwrap().is_none());
        tab.request_refresh(&ctx);
        finish_refresh(&ctx, &mut tab, &mut session);
        assert_eq!(session.unwrap().unwrap().current(), image);
    }

    #[test]
    fn shallow_root_change_checks_only_the_affected_directory() {
        let ctx = egui::Context::default();
        let moved = tempfile::tempdir().unwrap();
        let quiet = tempfile::tempdir().unwrap();
        let roots: Roots = Arc::new([(0, moved.path().into()), (1, quiet.path().into())].into());
        let mut opening = Opening::default();
        opening.silent_folders(roots.clone(), Some(Sort::Original));
        let path = moved.path().join("moved.png");
        std::fs::write(&path, []).unwrap();
        std::fs::write(quiet.path().join("silent.png"), []).unwrap();
        let arrivals = &mut opening.arrivals[0];
        arrivals.watch = opening
            .watch_workers
            .start_many_with(
                &roots,
                crate::window::Repaint::current(&ctx),
                &AtomicBool::new(false),
                |_, mut event| {
                    event(Ok(notify::Event::new(notify::EventKind::Other)
                        .set_info("root changed")
                        .add_path(moved.path().canonicalize().unwrap())));
                    Some(())
                },
                std::path::Path::metadata,
            )
            .unwrap();
        let mut session = Ok(None);
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        finish_refresh(&ctx, &mut opening, &mut session);
        let session = session.unwrap().unwrap();
        assert_eq!(session.len(), 1);
        assert_eq!(session.current(), path);
    }

    #[test]
    fn partial_watch_recovery_keeps_a_healthy_siblings_unfinished_save() {
        let ctx = egui::Context::default();
        let healthy = tempfile::tempdir().unwrap();
        let sibling = tempfile::tempdir().unwrap();
        let quiet = tempfile::tempdir().unwrap();
        let roots: Roots = Arc::new(
            [
                (0, healthy.path().into()),
                (1, sibling.path().into()),
                (2, quiet.path().into()),
            ]
            .into(),
        );
        let mut opening = Opening::default();
        opening.silent_folders(roots, Some(Sort::Original));
        let (entered, waiting) = mpsc::channel();
        let (_release, stalled) = mpsc::channel::<()>();
        let stalled = std::sync::Mutex::new(stalled);
        let save = healthy.path().join("late.png");
        std::fs::copy("tests/images/red.png", &save).unwrap();
        std::fs::write(quiet.path().join("silent.png"), []).unwrap();
        let arrivals = &mut opening.arrivals[0];
        arrivals.watch = opening
            .watch_workers
            .start_with(
                healthy.path(),
                crate::window::Repaint::current(&ctx),
                |directory, mut event| {
                    let close = notify::EventKind::Access(notify::event::AccessKind::Close(
                        notify::event::AccessMode::Write,
                    ));
                    event(Ok(
                        notify::Event::new(close).add_path(directory.join("late.png"))
                    ));
                    event(Ok(notify::Event::new(notify::EventKind::Any)
                        .add_path(directory.join("pending.png"))));
                    Some(())
                },
                move |path| {
                    entered.send(()).unwrap();
                    let _ = stalled.lock().unwrap().recv();
                    path.metadata()
                },
            )
            .unwrap();
        waiting.recv_timeout(Duration::from_secs(2)).unwrap();
        let pending = healthy.path().join("pending.png");
        std::fs::copy("tests/images/red.png", &pending).unwrap();
        // Recovery of the second folder installs a fresh shallow stream.
        arrivals.recovery.replacement = Some(Watch::synthetic().0);
        let mut session = Ok(None);
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        finish_refresh(&ctx, &mut opening, &mut session);
        let session = session.unwrap().unwrap();
        assert_eq!(session.len(), 2);
        for path in [save, pending] {
            assert!(session.image(0) == path || session.image(1) == path);
        }
    }

    #[test]
    fn catch_up_advances_while_a_sibling_is_still_on_its_first_listing() {
        let ctx = egui::Context::default();
        let healthy = tempfile::tempdir().unwrap();
        let slow = tempfile::tempdir().unwrap();
        let roots: Roots =
            Arc::new([(0, slow.path().to_owned()), (1, healthy.path().to_owned())].into());
        let mut opening = Opening::default();
        opening.silent_folders(roots, Some(Sort::Original));
        let (resume, blocked) = mpsc::channel();
        let (install, registration) = mpsc::channel();
        let arrivals = &mut opening.arrivals[0];
        arrivals.watch = Watch::inactive();
        arrivals.recovery.delay = Some(registration);
        arrivals.recovery.delay_listing = Some((slow.path().to_owned(), blocked));
        let gallery = crate::gallery::Gallery::new(None, crate::memory::Budget::new(4 << 20));
        let mut session = Ok(None);
        std::fs::write(healthy.path().join("first.png"), []).unwrap();
        opening.request_refresh(&ctx);
        let deadline = Instant::now() + Duration::from_secs(3);
        while opening.arrivals[0].recovery.delay.is_some() {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(160));
        assert_eq!(
            gallery.refresh_label(&ctx, &opening, true).as_deref(),
            Some("Refreshing… 1 check")
        );
        std::fs::write(healthy.path().join("second.png"), []).unwrap();
        install.send(Watch::synthetic().0).unwrap();
        while !matches!(&session, Ok(Some(s)) if s.len() == 2) {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            gallery.refresh_label(&ctx, &opening, true).as_deref(),
            Some("Refreshing… 1 check\nCatching up… 2 checks")
        );
        resume.send(()).unwrap();
        finish_refresh(&ctx, &mut opening, &mut session);
    }

    #[test]
    fn a_stalled_watch_registration_cannot_delay_a_healthy_listing_or_lose_a_later_save() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let healthy = dir.path().join("healthy");
        let detached = dir.path().join("detached");
        std::fs::create_dir(&healthy).unwrap();
        let roots: Roots = Arc::new([(0, healthy.clone()), (1, detached)].into());
        let mut opening = Opening::default();
        let _events = opening.silent_folders(roots, Some(Sort::Original));
        let (release, stalled) = mpsc::channel();
        let arrivals = &mut opening.arrivals[0];
        arrivals.watch = Watch::inactive();
        arrivals.recovery.delay = Some(stalled);
        let mut session = Ok(None);
        let first = healthy.join("first.png");
        std::fs::copy("tests/images/red.png", &first).unwrap();
        opening.request_refresh(&ctx);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !matches!(session, Ok(Some(_))) || !opening.refresh_failed() {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(
                Instant::now() < deadline,
                "a stalled registration blocked the healthy folder"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            opening.refresh_progress(),
            Some(RefreshProgress::Initial(1))
        );
        let budget = crate::memory::Budget::new(4 * 1024 * 1024);
        let gallery = crate::gallery::Gallery::new(None, budget.clone());
        let mut loader = crate::loader::Loader::new(ctx.clone(), budget);
        loader.request_window(&ctx, 1, first.clone(), vec![], Instant::now());
        while !loader.showing_image() {
            loader.poll(&ctx, Instant::now());
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        image::RgbImage::new(12, 12).save(&first).unwrap();
        std::fs::write(healthy.join("next.png"), []).unwrap();
        release.send(Watch::synthetic().0).unwrap();
        let mut reloaded = false;
        let mut caught_up = false;
        while opening.refreshing() {
            opening.prepare_refresh(session.as_ref().unwrap().as_ref(), &gallery, &loader);
            opening.receive_arrivals(&ctx, &mut session, false, |update, path, _| {
                reloaded |= path == first && matches!(update, FileUpdate::Present(_));
            });
            caught_up |= opening.refresh_progress() == Some(RefreshProgress::CatchUp(2));
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            caught_up,
            "the second listing should count its own two checks"
        );
        assert_eq!(opening.refresh_progress(), None);
        assert!(
            reloaded,
            "the image opened while the watch was pending was replaced"
        );
        let s = session.unwrap().unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s.current(), healthy.join("first.png"));
        assert!(opening.refresh_failed());
    }

    #[test]
    fn a_relinked_root_refreshes_and_then_delivers_native_saves_again() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        let link = dir.path().join("mounted");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        std::fs::write(first.join("old.png"), []).unwrap();
        std::fs::write(second.join("new.png"), []).unwrap();
        std::os::unix::fs::symlink(&first, &link).unwrap();
        let mut opening = Opening::default();
        let mut session = Ok(None);
        opening.submit(
            OpenPaths::new(link.clone(), vec![], pureviewer::discovery::Depth::Shallow),
            &ctx,
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while opening.started_at().is_some() {
            opening.update(&ctx, &mut session);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        std::fs::remove_file(&link).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(opening.refresh_failed());
        assert_eq!(
            session.as_ref().unwrap().as_ref().unwrap().current(),
            link.join("old.png")
        );
        std::os::unix::fs::symlink(&second, &link).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        assert!(!opening.refresh_failed());
        assert_eq!(
            session.as_ref().unwrap().as_ref().unwrap().current(),
            link.join("new.png")
        );
        std::fs::copy("tests/images/red.png", second.join("next.png")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.as_ref().unwrap().as_ref().unwrap().len() != 2 {
            opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
            assert!(Instant::now() < deadline, "new root was not watched");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_queued_deletion_cannot_mask_a_silent_recreation_before_rescan() {
        let ctx = egui::Context::default();
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("photo.png");
        std::fs::write(&file, []).unwrap();
        let roots: Roots = Arc::new([(0, root.path().to_owned())].into());
        let mut current = Session::open(root.path().to_owned()).unwrap();
        current.enable_roots(roots.clone());
        let old = current.current_occurrence();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let events = opening.silent_folders(roots, None);
        std::fs::remove_file(&file).unwrap();
        events.send(Change::Remove(file.clone())).unwrap();
        opening.receive_arrivals(&ctx, &mut session, true, |_, _, _| {});
        std::fs::write(&file, []).unwrap();
        opening.arrivals[0].watch.request_rescan();
        opening.receive_arrivals(&ctx, &mut session, true, |_, _, _| {});
        assert!(opening.refreshing());
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.current(), file);
        assert_ne!(current.current_occurrence(), old);
    }

    #[test]
    fn a_silent_save_and_removal_reconcile_without_replacing_the_selection() {
        let ctx = egui::Context::default();
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("old.png");
        let keep = root.path().join("keep.png");
        let new = root.path().join("new.png");
        std::fs::write(&old, []).unwrap();
        std::fs::write(&keep, []).unwrap();
        let roots: Roots = Arc::new([(0, root.path().to_owned())].into());
        let mut current = Session::open(root.path().to_owned()).unwrap();
        current.enable_roots(roots.clone());
        current.select(usize::from(current.image(0) == old));
        let selected = current.current_occurrence();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let _events = opening.silent_folders(roots, None);
        std::fs::remove_file(old).unwrap();
        std::fs::write(&new, []).unwrap();
        opening.request_refresh(&ctx);
        finish_refresh(&ctx, &mut opening, &mut session);
        let current = session.unwrap().unwrap();
        assert_eq!(current.current_occurrence(), selected);
        assert_eq!(current.len(), 2);
        assert_eq!(current.image(0), keep);
        assert_eq!(current.image(1), new);
    }

    #[test]
    fn repeated_root_reuses_the_first_walk_while_a_deletion_waits_for_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("gone.png");
        std::fs::write(&file, []).unwrap();
        let root = dir.path().to_owned();
        let paths = OpenPaths::new(
            root.clone(),
            vec![root.clone()],
            pureviewer::discovery::Depth::Shallow,
        );
        let mut opening = Opening {
            started_at: Some(Instant::now()),
            ..Default::default()
        };
        let changes = opening.synthetic_arrivals();
        let mut session: Result<Option<Session>, LoadError> = Ok(None);
        paths
            .discover(
                &Default::default(),
                None,
                Some(&mut |batch| {
                    if let Ok(Some(current)) = &mut session {
                        current.append(batch.take());
                    } else {
                        let mut current = batch.take().into_session().unwrap();
                        current
                            .enable_roots(Arc::new([(0, root.clone()), (1, root.clone())].into()));
                        session = Ok(Some(current));
                        std::fs::remove_file(&file).unwrap();
                        changes.send(Change::Remove(file.clone())).unwrap();
                        assert!(!opening.receive_arrivals(
                            &egui::Context::default(),
                            &mut session,
                            false,
                            |_, _, _| {}
                        ));
                    }
                }),
                |_| {},
            )
            .unwrap();
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().len(), 2);
        opening.started_at = None;
        opening.receive_arrivals(&egui::Context::default(), &mut session, false, |_, _, _| {});
        assert!(session.is_err());
    }

    #[test]
    fn pending_empty_roots_keep_repeated_inputs_after_the_last_image_is_removed() {
        let ctx = egui::Context::default();
        let mut opening = Opening {
            started_at: Some(Instant::now()),
            ..Default::default()
        };
        let changes = opening.synthetic_arrivals();
        let arrivals = &mut opening.arrivals[0];
        arrivals.roots = Arc::new([(0, "a".into()), (1, "b".into()), (2, "a".into())].into());
        opening.empty = Some(Sort::Original);
        let mut session = Ok(None);
        changes.send("a/one.png".into()).unwrap();
        changes.send("a/one.png".into()).unwrap();
        let apply = |opening: &mut Opening, session: &mut _| {
            opening.receive_arrivals(&ctx, session, false, |_, _, _| {})
        };
        assert!(!apply(&mut opening, &mut session));
        opening.started_at = None;
        assert!(apply(&mut opening, &mut session));
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().len(), 2);
        changes.send(Change::Remove("a/one.png".into())).unwrap();
        assert!(apply(&mut opening, &mut session));
        assert!(session.is_err());
        changes.send("b/two.png".into()).unwrap();
        changes.send("a/three.png".into()).unwrap();
        assert!(apply(&mut opening, &mut session));
        let s = session.unwrap().unwrap();
        let paths = (0..s.len())
            .map(|i| s.image(i).to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["a/three.png", "b/two.png", "a/three.png"]);
        assert_eq!(s.index(), 1);
    }

    #[test]
    fn a_repeated_root_follows_each_local_rename_but_never_guesses_a_cross_folder_pair() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let old = a.join("old.png");
        let renamed = a.join("new.png");
        let moved = b.join("new.png");
        std::fs::write(&old, []).unwrap();
        let paths = OpenPaths::new(
            old.clone(),
            vec![a.clone(), b.clone(), a.clone()],
            pureviewer::discovery::Depth::Shallow,
        );
        let mut current = paths.open(&Default::default()).unwrap();
        current.enable_roots(Arc::new([(1, a.clone()), (2, b), (3, a)].into()));
        current.select(2);
        let second = current.current_occurrence();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let send = opening.synthetic_arrivals();
        for _ in 0..2 {
            send.send(Change::Rename {
                from: old.clone(),
                to: renamed.clone(),
            })
            .unwrap();
        }
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        let s = session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(s.current_occurrence(), second);
        assert_eq!(s.image(0), old);
        assert_eq!(s.image(1), renamed);
        assert_eq!(s.image(2), renamed);
        send.send(Change::Rename {
            from: renamed,
            to: moved.clone(),
        })
        .unwrap();
        opening.receive_arrivals(&ctx, &mut session, false, |_, _, _| {});
        let s = session.unwrap().unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s.position_of(second), None);
        assert_eq!(s.current(), old);
        assert_eq!(s.image(1), moved);
    }

    #[test]
    fn paired_moves_keep_the_open_occurrence_and_leave_file_arguments_in_place() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let from = a.join("old.png");
        let to = b.join("new.png");
        let other = b.join("other.png");
        std::fs::write(&from, []).unwrap();
        std::fs::write(&other, []).unwrap();
        let paths = OpenPaths::new(
            a.clone(),
            vec![from.clone(), b.clone()],
            pureviewer::discovery::Depth::Shallow,
        );
        let mut current = paths.open(&AtomicBool::new(false)).unwrap();
        current.enable_roots(Arc::new([(0, a), (2, b)].into()));
        let selected = current.current_occurrence();
        let fixed = current.occurrence(1);
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let changes = opening.synthetic_arrivals();
        changes
            .send(Change::Rename {
                from: from.clone(),
                to: to.clone(),
            })
            .unwrap();
        let mut invalidated = false;
        opening.receive_arrivals(&ctx, &mut session, false, |update, path, _| {
            invalidated |= matches!(update, FileUpdate::Present(id) if id == fixed) && path == from;
        });
        let s = session.unwrap().unwrap();
        assert_eq!(s.current_occurrence(), selected);
        assert_eq!(s.current(), to);
        assert_eq!(s.index(), 2);
        assert_eq!(s.image(0), from);
        assert_eq!(s.image(1), other);
        assert!(invalidated);
    }

    #[test]
    fn removal_affects_every_folder_copy_but_keeps_explicit_inputs_and_other_roots() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        for root in [&a, &b] {
            std::fs::create_dir(root).unwrap();
            std::fs::write(root.join("same.png"), []).unwrap();
        }
        let file = a.join("same.png");
        let paths = OpenPaths::new(
            a.clone(),
            vec![file.clone(), b.clone(), a, file.clone()],
            pureviewer::discovery::Depth::Shallow,
        );
        let mut roots = None;
        let mut current = paths
            .discover(&AtomicBool::new(false), None, None, |progress| {
                if let DiscoveryProgress::Watch(folders) = progress {
                    roots = Some(folders);
                }
            })
            .unwrap()
            .unwrap();
        current.enable_roots(roots.unwrap());
        current.select(4);
        let selected = current.current_occurrence();
        let mut session = Ok(Some(current));
        let mut opening = Opening::default();
        let send = opening.synthetic_arrivals();
        for _ in 0..2 {
            send.send(Change::Remove(file.clone())).unwrap();
        }
        opening.receive_arrivals(&egui::Context::default(), &mut session, false, |_, _, _| {});
        let current = session.unwrap().unwrap();
        assert_eq!(current.len(), 3);
        assert_eq!(current.current_occurrence(), selected);
        assert_eq!(current.index(), 2);
        assert_eq!(current.image(0), file);
        assert_eq!(current.image(1), b.join("same.png"));
        assert_eq!(current.image(2), file);
    }

    #[test]
    fn shuffle_reports_each_image_before_releasing_the_grid() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        for entry in ["z.png", "a.png", "ignored.txt"] {
            std::fs::write(root.path().join(entry), []).unwrap();
        }
        let mut updates = vec![];
        let session = OpenPaths::new(root.path().into(), vec![], Depth::Shallow)
            .sorted(Some(Sort::Shuffle))
            .discover(
                &AtomicBool::new(false),
                None,
                Some(&mut |_| panic!("global sort released a partial grid")),
                |progress| updates.push(progress),
            )
            .unwrap()
            .unwrap();
        use DiscoveryProgress::{BufferedImage, Folder};
        assert!(matches!(
            updates.as_slice(),
            [
                Folder,
                DiscoveryProgress::Watch(_),
                BufferedImage,
                BufferedImage
            ]
        ));
        assert_eq!(session.len(), 2);
        assert_eq!(session.sort(), Sort::Shuffle);
    }

    #[test]
    fn closing_a_window_cancels_outstanding_directory_discovery() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (_worker, result) = mpsc::channel();
        let opening = Opening {
            active: Some(Discovery {
                first: "offline mount".into(),
                cancelled: cancelled.clone(),
                result,
            }),
            ..Opening::default()
        };
        drop(opening);
        assert!(cancelled.load(Ordering::Relaxed));
    }

    #[test]
    fn a_stalled_walk_defers_removal_but_invalidates_the_visible_file_action() {
        let ctx = egui::Context::default();
        let mut opening = Opening {
            started_at: Some(Instant::now()),
            ..Default::default()
        };
        let send = opening.synthetic_arrivals();
        let mut session = Ok(Some(Session::first_arrival(
            "old.png".into(),
            Sort::Original,
        )));
        send.send(Change::Remove("old.png".into())).unwrap();
        let mut cancelled = false;
        opening.receive_arrivals(&ctx, &mut session, true, |update, path, session| {
            cancelled =
                matches!(update, FileUpdate::Deferred { gone: true }) && path == session.current();
        });
        assert!(cancelled);
        assert_eq!(session.unwrap().unwrap().len(), 1);
    }

    #[test]
    fn a_local_drop_can_replace_a_stalled_discovery() {
        let ctx = egui::Context::default();
        let (stalled, result) = mpsc::channel();
        let mut opening = Opening {
            active: Some(Discovery {
                first: "offline mount".into(),
                cancelled: Arc::new(AtomicBool::new(false)),
                result,
            }),
            started_at: Some(Instant::now()),
            ..Opening::default()
        };
        let mut session = Ok(None);
        let (watch, arrivals) = Watch::synthetic();
        stalled
            .send(Message::Watch(watch, Default::default()))
            .unwrap();
        opening.update(&ctx, &mut session);
        arrivals.send("queued.png".into()).unwrap();
        let latest = OpenPaths::new(
            "local.png".into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        );
        let (queued, unclaimed) = Watch::synthetic();
        stalled
            .send(Message::Watch(queued, Default::default()))
            .unwrap();
        opening.submit(latest, &ctx);
        assert!(arrivals.send("late.png".into()).is_err());
        assert!(unclaimed.send("late.png".into()).is_err());

        let deadline = Instant::now() + Duration::from_secs(2);
        let opened = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(
                Instant::now() < deadline,
                "replacement waited for the offline mount"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(opened.current(), std::path::Path::new("local.png"));

        // A watch that only finishes registration after the replacement
        // belongs to the superseded discovery as well.
        let (late_watch, late_arrivals) = Watch::synthetic();
        assert!(
            stalled
                .send(Message::Watch(late_watch, Default::default()))
                .is_err()
        );
        assert!(
            stalled
                .send(Message::Done(Ok(Some(Box::new(Session::single_file(
                    "stale.png".into(),
                ))))))
                .is_err()
        );
        let mut session = Ok(Some(opened));
        opening.update(&ctx, &mut session);
        assert!(late_arrivals.send("stale.png".into()).is_err());
        assert_eq!(
            session.unwrap().unwrap().current(),
            std::path::Path::new("local.png")
        );
    }

    #[test]
    fn one_recursive_root_discovers_its_nested_images_in_the_opening_worker() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let image = nested.join("image.png");
        std::fs::copy("tests/images/red.png", &image).unwrap();

        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.submit(
            OpenPaths::new(
                root.path().to_owned(),
                vec![],
                pureviewer::discovery::Depth::Recursive,
            ),
            &ctx,
        );
        assert!(opening.started_at().is_some());
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut session = Ok(None);
        let selected = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(Instant::now() < deadline, "recursive discovery stalled");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(selected.current(), image);
    }

    #[test]
    fn only_the_newest_drop_replaces_a_selection_while_discovery_is_pending() {
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        for path in ["first.png", "superseded.png", "newest.png"] {
            let paths = OpenPaths::from_drop(&[crate::session::dropped(path.into())]).unwrap();
            opening.submit(paths, &ctx);
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut session = Ok(None);
        let selected = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(Instant::now() < deadline, "selection discovery stalled");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(selected.current(), std::path::Path::new("newest.png"));
        assert!(opening.started_at().is_none());
    }

    #[test]
    fn recursive_folder_publishes_sorted_prefixes_before_the_tree_is_complete() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("b");
        std::fs::create_dir(&nested).unwrap();
        for n in 0..300 {
            std::fs::write(nested.join(format!("z{n}.png")), []).unwrap();
        }
        let last = root.path().join("c.png");
        std::fs::write(&last, []).unwrap();
        for (sort, depth) in [Sort::Original, Sort::Name, Sort::Newest, Sort::Oldest]
            .into_iter()
            .flat_map(|sort| [Depth::Recursive, Depth::Limited(2)].map(|depth| (sort, depth)))
        {
            let ctx = egui::Context::default();
            let mut opening = Opening::default();
            opening.submit(
                OpenPaths::new(root.path().to_owned(), vec![], depth).sorted(Some(sort)),
                &ctx,
            );
            let mut session = Ok(None);
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut selected = None;
            let workers = crate::session::SortWorkers::default();
            loop {
                opening.update(&ctx, &mut session);
                let discovering = opening.started_at().is_some();
                if let Ok(Some(current)) = &mut session {
                    current.update_sort(&ctx, discovering, &workers);
                    assert_eq!(current.sort(), sort);
                    if selected.is_none() && discovering {
                        selected = Some(current.current_occurrence());
                    }
                    if !discovering && current.len() == 301 {
                        break;
                    }
                }
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            let session = session.unwrap().unwrap();
            assert_eq!(session.len(), 301);
            assert_eq!(selected, Some(session.current_occurrence()));
            if sort == Sort::Name {
                assert_eq!(session.image(0), last);
                assert_eq!(session.image(3), nested.join("z2.png"));
            }
        }
    }
}
