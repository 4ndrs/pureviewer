use crate::loading::LoadError;
use crate::rotation::{Rotation, Turn};
use eframe::egui::{self, Key};
use pureviewer::discovery::{Depth, FolderOptions, Sort};
use pureviewer::preferences::Store;
use std::sync::{Arc, Mutex};
mod order;
mod search;
use order::Order;
pub use order::{SortProgress, SortUpdate, SortWorkers};
pub use search::{FileType, Filter, SearchSelection};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub const SORTED_PATHS_PER_FRAME: usize = 4096;

static NEXT_ORDER: AtomicU64 = AtomicU64::new(0);

pub fn empty_directory_error(path: &Path) -> LoadError {
    let reason = if crate::video::enabled() {
        "No supported files in directory"
    } else {
        "No supported images in directory"
    };
    LoadError::new(path, reason)
}

fn check_discovery(path: &Path, cancelled: &AtomicBool) -> Result<(), LoadError> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(LoadError::new(path, "Selection cancelled"));
    }
    Ok(())
}

pub struct Arrival {
    pub occurrence: (u64, usize),
    pub added: bool,
}

pub struct Removal {
    pub occurrence: (u64, usize),
    pub current: bool,
    pub neighbor: Option<(u64, usize)>,
}

// Directory arguments keep their input positions, including repeated and empty roots.
pub type Roots = Arc<RootSet>;

pub enum KnownDate {
    Unread,
    Reading,
    Read(Result<std::time::SystemTime, ()>),
}

pub struct KnownImage {
    pub source: usize,
    pub name: OsString,
    pub time: KnownDate,
}

#[derive(Debug, Default, PartialEq)]
pub struct RootSet {
    pub(crate) devices: HashMap<PathBuf, u64>,
    pub options: FolderOptions,
    folders: BTreeMap<usize, PathBuf>,
    by_parent: HashMap<PathBuf, Vec<usize>>,
    base: PathBuf,
}

impl RootSet {
    fn new(folders: BTreeMap<usize, PathBuf>, base: PathBuf) -> Self {
        let mut by_parent = HashMap::<_, Vec<_>>::new();
        for (&segment, root) in &folders {
            by_parent.entry(root.clone()).or_default().push(segment);
        }
        Self {
            devices: HashMap::new(),
            options: FolderOptions::default(),
            folders,
            by_parent,
            base,
        }
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.folders
            .iter()
            .filter(|(index, path)| self.at(path).first() == Some(*index))
            .map(|(_, path)| path.clone())
            .collect()
    }

    pub fn file_key(&self, path: &Path) -> PathBuf {
        self.base.join(path)
    }

    fn segments(&self, path: &Path) -> &[usize] {
        path.parent().map_or(&[], |root| self.at(root))
    }

    pub fn folder_inputs(&self) -> impl Iterator<Item = (usize, &Path)> {
        self.folders
            .iter()
            .map(|(&input, root)| (input, root.as_path()))
    }

    pub fn at(&self, root: &Path) -> &[usize] {
        self.by_parent.get(root).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
impl<const N: usize> From<[(usize, PathBuf); N]> for RootSet {
    fn from(folders: [(usize, PathBuf); N]) -> Self {
        Self::new(folders.into(), std::env::current_dir().unwrap())
    }
}

struct Live {
    roots: Roots,
    first_added: Option<usize>,
    absolute_roots: HashMap<PathBuf, Vec<usize>>,
    // Keep paths relative to their argument in each directory index. An explicit file
    // can share pixels and invalidations without joining that index.
    names: BTreeMap<usize, BTreeMap<OsString, usize>>,
    fixed: HashMap<PathBuf, Vec<usize>>,
}

impl Live {
    fn add(&mut self, segment: usize, path: &Path, source: usize) {
        if let Some(root) = self.roots.folders.get(&segment)
            && let Ok(relative) = path.strip_prefix(root)
        {
            self.names
                .entry(segment)
                .or_default()
                .insert(relative.as_os_str().to_owned(), source);
        } else {
            self.fixed
                .entry(self.roots.base.join(path))
                .or_default()
                .push(source);
        }
    }

    fn fixed_sources(&self, path: &Path) -> Vec<usize> {
        if self.fixed.is_empty() {
            return Vec::new();
        }
        self.fixed
            .get(&self.roots.base.join(path))
            .cloned()
            .unwrap_or_default()
    }

    fn index_roots(&mut self) {
        self.absolute_roots.clear();
        for (segment, root) in self.roots.folder_inputs() {
            self.absolute_roots
                .entry(self.roots.file_key(root))
                .or_default()
                .push(segment);
        }
    }

    fn group(&self, roots: &Roots) -> Roots {
        if roots.folders.is_empty() {
            self.roots.clone()
        } else {
            roots.clone()
        }
    }

    fn folder_sources<'a>(
        &'a self,
        path: &'a Path,
        absolute: bool,
    ) -> impl Iterator<Item = usize> + 'a {
        path.ancestors()
            .skip(1)
            .enumerate()
            .take_while(|(level, _)| {
                self.first_added.is_some() || self.roots.options.depth.lists_directory(*level)
            })
            .flat_map(move |(_, root)| {
                let segments = if absolute {
                    self.absolute_roots.get(root).map_or(&[][..], Vec::as_slice)
                } else {
                    self.roots.at(root)
                };
                segments.iter().filter_map(move |i| {
                    self.names
                        .get(i)?
                        .get(path.strip_prefix(root).ok()?.as_os_str())
                        .copied()
                })
            })
    }

    // Use the existing per-folder name indexes, including entries not yet
    // published by the current sort. Avoid copying an index of all filenames.
    fn contains_added_path(&self, path: &Path) -> bool {
        let key = self.roots.file_key(path);
        self.fixed.contains_key(&key)
            || !self.names.is_empty() && self.folder_sources(&key, true).next().is_some()
    }

    fn sources(&self, path: &Path) -> Vec<usize> {
        let mut sources = self.fixed_sources(path);
        if self.first_added.is_some() {
            sources.extend(self.folder_sources(&self.roots.file_key(path), true));
        } else {
            sources.extend(self.folder_sources(path, false));
        }
        sources
    }
}

pub struct Session {
    search: Option<search::Search>,
    images: Arc<Vec<PathBuf>>,
    live: Option<Live>,
    original: order::Original,
    segments: Vec<(usize, usize)>,
    removed: order::Gaps,
    order: Order,
    directory: bool,
    pending: Option<order::Pending>,
    index: usize,
    pub session_id: u64,
    path_revision: usize,
    pub order_id: u64,
    pub view: crate::view::View,
    rotations: HashMap<PathBuf, Rotation>,
    // Appended in source order so prefix counts need only a binary search.
    unreadable_directories: Vec<(usize, LoadError)>,
}

/// A group of paths expanded in place, with errors tied to individual occurrences.
#[derive(Default)]
pub struct SelectionEntries {
    items: Vec<(PathBuf, Option<LoadError>)>,
    segments: Vec<usize>,
    directory: bool,
    sort: Sort,
}

/// A queued batch is available immediately. The worker can add more paths
/// until the viewer takes it. Neither side holds the lock during I/O or send.
pub struct SelectionBatch(Arc<Mutex<SelectionEntries>>);

impl SelectionBatch {
    pub fn take(self) -> SelectionEntries {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[derive(Default)]
pub struct Batches {
    sort: Sort,
    pending: Option<Arc<Mutex<SelectionEntries>>>,
}

impl Batches {
    fn push(
        &mut self,
        entry: (PathBuf, Option<LoadError>),
        directory: bool,
        segment: Option<usize>,
        publish: &mut dyn FnMut(SelectionBatch),
    ) {
        if let Some(pending) = &self.pending {
            let mut batch = pending.lock().unwrap();
            let limit = if self.sort == Sort::Original { 32 } else { 256 };
            if !batch.items.is_empty() && batch.len() < limit {
                batch.segments.extend(segment);
                batch.items.push(entry);
                return;
            }
        }
        let batch = Arc::new(Mutex::new(SelectionEntries {
            items: vec![entry],
            segments: segment.into_iter().collect(),
            directory,
            sort: self.sort,
        }));
        self.pending = Some(batch.clone());
        publish(SelectionBatch(batch));
    }

    pub fn expand(
        &mut self,
        path: PathBuf,
        cancelled: &AtomicBool,
        mut publish: impl FnMut(SelectionBatch),
    ) -> Result<(), LoadError> {
        check_discovery(&path, cancelled)?;
        let mut add = |entry| self.push(entry, false, None, &mut publish);
        if path.is_dir() {
            SelectionEntries::visit_directory(
                path,
                FolderOptions::default(),
                true,
                cancelled,
                None,
                add,
            )
        } else {
            add((path, None));
            Ok(())
        }
    }
}

impl SelectionEntries {
    fn visit_directory(
        path: PathBuf,
        options: FolderOptions,
        keep_directory_errors: bool,
        cancelled: &AtomicBool,
        client: Option<&crate::watch::recursive::Client>,
        mut visit: impl FnMut((PathBuf, Option<LoadError>)),
    ) -> Result<(), LoadError> {
        let mut found = false;
        let mut pass = client.map(|c| c.begin(&path, cancelled));
        let discovery = pureviewer::discovery::visit_listings(
            &path,
            options,
            cancelled,
            |file| Ok(crate::loading::is_candidate(file, cancelled)),
            |image| {
                found = true;
                visit((image, None));
            },
            |dir, id| {
                if let Some(pass) = &mut pass {
                    pass.before(dir, id)
                }
            },
            false,
        );
        if let Some(pass) = pass {
            pass.discovered(discovery.as_ref().ok().map(HashSet::is_empty));
        }
        check_discovery(&path, cancelled)?;
        if discovery.is_err() {
            let error = LoadError::new(&path, "Could not read directory");
            if !keep_directory_errors && !found {
                return Err(error);
            }
            visit((path, Some(error)));
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn into_session(self) -> Option<Session> {
        let sort = self.sort;
        let mut session = self.new_session()?;
        session.append(self);
        if sort != Sort::Original {
            session.start_progressive(sort);
        }
        Some(session)
    }

    // On replay, earlier groups may now be empty. Index the active roots
    // before inserting the first addition so overlaps are still suppressed.
    pub fn into_added_session(
        self,
        sort: Sort,
        first_offset: usize,
        groups: impl IntoIterator<Item = Roots>,
    ) -> Option<Session> {
        let mut session = self.new_session()?;
        session.begin_addition(first_offset);
        for roots in groups {
            session.enable_roots(roots);
        }
        session.append_addition(self);
        if sort != Sort::Original {
            session.start_progressive(sort);
        }
        Some(session)
    }

    fn new_session(&self) -> Option<Session> {
        if self.items.is_empty() {
            return None;
        }
        let session_id = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
        Some(Session {
            search: None,
            images: Arc::new(Vec::with_capacity(self.items.len())),
            live: None,
            original: Default::default(),
            segments: Vec::new(),
            removed: Default::default(),
            order: Order::default(),
            directory: self.directory,
            pending: None,
            index: 0,
            session_id,
            path_revision: 0,
            order_id: session_id,
            view: Default::default(),
            rotations: HashMap::new(),
            unreadable_directories: Vec::new(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OpenPaths {
    pub first: PathBuf,
    remaining: Vec<PathBuf>,
    #[serde(flatten)]
    options: FolderOptions,
    sort: Option<Sort>,
    pub gallery: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    additions: Vec<Addition>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Addition {
    paths: Vec<PathBuf>,
    #[serde(flatten)]
    options: FolderOptions,
}

#[derive(Debug, PartialEq)]
pub enum DiscoveryProgress {
    Unavailable(PathBuf, Vec<usize>),
    DepthZero(usize, Vec<bool>),
    Folder,
    Watch(Roots),
    EmptyFolder(Sort),
    BufferedImage,
}

// egui-winit's native file handle is private. Feed Wayland drops through the
// same input path as the files that winit supplies on macOS.
#[cfg(any(target_os = "linux", test))]
pub fn dropped(path: PathBuf) -> egui::DroppedFileHandle {
    #[derive(Debug)]
    struct NativeFile(PathBuf);

    impl egui::DroppedFile for NativeFile {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|error| error.to_string())
        }
    }

    Arc::new(NativeFile(path))
}

impl OpenPaths {
    pub fn new(first: PathBuf, remaining: Vec<PathBuf>, options: impl Into<FolderOptions>) -> Self {
        Self {
            first,
            remaining,
            options: options.into(),
            sort: None,
            gallery: false,
            additions: Vec::new(),
        }
    }

    pub fn add(&mut self, added: OpenPaths, session: Option<&Session>) -> Option<(usize, Self)> {
        let options = added.options;
        let base = std::env::current_dir().unwrap_or_default();
        // Keep the original arguments intact. An identical folder with
        // different options can contribute more images and needs its own scan.
        let mut seen = HashSet::new();
        if self.options == options {
            seen.extend(
                std::iter::once(&self.first)
                    .chain(&self.remaining)
                    .map(|p| base.join(p)),
            );
        }
        for group in &self.additions {
            if group.options == options {
                seen.extend(group.paths.iter().map(|p| base.join(p)));
            }
        }
        let live = session.and_then(|session| session.live.as_ref());
        let mut paths = std::iter::once(added.first)
            .chain(added.remaining)
            .filter(|path| {
                seen.insert(base.join(path))
                    && !live.is_some_and(|live| live.contains_added_path(path))
            });
        let group = Self::new(paths.next()?, paths.collect(), options);
        let offset = self.input_paths().count();
        self.additions.push(Addition {
            paths: group.input_paths().cloned().collect(),
            options,
        });
        Some((offset, group))
    }

    pub fn take_additions(&mut self) -> Vec<Self> {
        std::mem::take(&mut self.additions)
            .into_iter()
            .filter_map(|group| {
                let mut paths = group.paths.into_iter();
                Some(Self::new(paths.next()?, paths.collect(), group.options))
            })
            .collect()
    }

    pub fn absolute(&self, base: &Path) -> Self {
        let mut inputs = self.clone();
        for path in std::iter::once(&mut inputs.first)
            .chain(&mut inputs.remaining)
            .chain(
                inputs
                    .additions
                    .iter_mut()
                    .flat_map(|group| &mut group.paths),
            )
        {
            *path = base.join(&*path);
        }
        inputs
    }

    pub fn input_paths(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.first)
            .chain(&self.remaining)
            .chain(self.additions.iter().flat_map(|group| &group.paths))
    }

    pub fn utf8_paths(&self) -> bool {
        self.input_paths().all(|path| path.to_str().is_some())
    }

    pub fn absolute_paths(&self) -> bool {
        self.input_paths().all(|path| path.is_absolute())
    }

    // Adding more inputs leaves the original tab title in place.
    pub fn initial_path(&self) -> Option<&Path> {
        self.remaining.is_empty().then_some(&self.first)
    }

    pub fn single_path(&self) -> Option<(&Path, Depth)> {
        (self.remaining.is_empty() && self.additions.is_empty())
            .then_some((&self.first, self.options.depth))
    }

    pub fn streams_gallery(&self) -> bool {
        self.gallery && self.sort != Some(Sort::Shuffle)
    }

    pub fn sort(&self) -> Sort {
        self.sort.unwrap_or_default()
    }

    pub fn sorted(mut self, sort: Option<Sort>) -> Self {
        self.sort = sort;
        self
    }

    pub fn for_gallery(mut self, gallery: bool) -> Self {
        self.gallery = gallery;
        self
    }

    pub fn from_drop(files: &[egui::DroppedFileHandle]) -> Option<Self> {
        let mut paths = files.iter().map(|file| file.path().to_owned());
        let first = paths.next()?;
        let remaining = paths.collect();
        Some(Self::new(first, remaining, Depth::Shallow))
    }

    #[cfg(test)]
    pub fn open(self, cancelled: &AtomicBool) -> Result<Session, LoadError> {
        self.open_with_store(cancelled, None)
    }

    #[cfg(test)]
    fn open_with_store(
        self,
        cancelled: &AtomicBool,
        store: Option<&Store>,
    ) -> Result<Session, LoadError> {
        self.discover(cancelled, store, None, |_| {})
            .map(Option::unwrap)
    }

    /// A single directory opens in the gallery, so its order can grow as we walk.
    #[cfg(test)]
    pub fn discover(
        self,
        cancelled: &AtomicBool,
        store: Option<&Store>,
        publish: Option<&mut dyn FnMut(SelectionBatch)>,
        mut progress: impl FnMut(DiscoveryProgress),
    ) -> Result<Option<Session>, LoadError> {
        self.discover_watched(cancelled, store, false, publish, |p| {
            progress(p);
            None
        })
    }

    pub fn discover_watched(
        self,
        cancelled: &AtomicBool,
        store: Option<&Store>,
        report_missing_root: bool,
        publish: Option<&mut dyn FnMut(SelectionBatch)>,
        progress: impl FnMut(DiscoveryProgress) -> Option<crate::watch::recursive::Client>,
    ) -> Result<Option<Session>, LoadError> {
        self.discover_group(0, cancelled, store, report_missing_root, publish, progress)
    }

    pub fn discover_addition(
        self,
        offset: usize,
        cancelled: &AtomicBool,
        publish: &mut dyn FnMut(SelectionBatch),
        progress: impl FnMut(DiscoveryProgress) -> Option<crate::watch::recursive::Client>,
    ) -> Result<(), LoadError> {
        self.sorted(None)
            .discover_group(offset, cancelled, None, false, Some(publish), progress)
            .map(|_| ())
    }

    fn discover_group(
        self,
        offset: usize,
        cancelled: &AtomicBool,
        store: Option<&Store>,
        report_missing_root: bool,
        mut publish: Option<&mut dyn FnMut(SelectionBatch)>,
        mut progress: impl FnMut(DiscoveryProgress) -> Option<crate::watch::recursive::Client>,
    ) -> Result<Option<Session>, LoadError> {
        let mut client = None;
        let selection = offset > 0 || !self.remaining.is_empty();
        let mut entries = SelectionEntries::default();
        let mut sort = self.sort();
        let mut batches = Batches::default();
        let mut roots: Option<Roots> = None;
        // Only repeated roots need a replay buffer. Keep relative paths
        // from their first walk, including any directory error at its end.
        let mut repeated: HashMap<PathBuf, Option<Vec<Option<OsString>>>> = HashMap::new();
        // A missing input in a mixed selection may be hidden by a filter.
        // Reuse the directory probes and report the first failure per group.
        let mut unavailable = None;
        let mut unknown = Vec::new();
        let mut depth_zero = Vec::new();
        let mut probe = |index, path: &Path| {
            crate::watch::try_directory_identity(path).unwrap_or_else(|_| {
                unknown.push(index);
                unavailable.get_or_insert_with(|| path.to_owned());
                None
            })
        };
        let mut inputs = (offset..).zip(std::iter::once(&self.first).chain(&self.remaining));
        while let Some((index, path)) = inputs.next() {
            check_discovery(path, cancelled)?;
            let identity = if report_missing_root && !selection {
                // A missing root would otherwise become a file entry which a
                // restored search could hide. Reuse the normal metadata probe.
                crate::watch::try_directory_identity(path).map_err(|error| {
                    let reason = match error.kind() {
                        std::io::ErrorKind::NotFound => "File not found",
                        std::io::ErrorKind::PermissionDenied => "Permission denied",
                        _ => "Could not open path",
                    };
                    LoadError::new(path, reason)
                })?
            } else {
                roots.is_none().then(|| probe(index, path)).flatten()
            };
            let directory = roots
                .as_ref()
                .map_or(identity.is_some(), |r| r.folders.contains_key(&index));
            // Depth zero creates no watch roots and skips directories in
            // the image order. Keep the existing probe results in input order.
            if !self.options.depth.lists_directory(0) {
                depth_zero.push(directory);
            }
            if directory && !selection {
                progress(DiscoveryProgress::Folder);
                entries.directory = true;
                if self.sort.is_none()
                    && let Some(prefs) = store.and_then(|store| store.read().ok())
                {
                    sort = prefs.directory_sort;
                }
            }
            if directory && self.options.depth.lists_directory(0) && roots.is_none() {
                // Register as a set before the first enumeration. Leading file
                // arguments have already been published in streaming modes.
                let mut folders = BTreeMap::from([(index, path.clone())]);
                // Remember the original device even without native notifications.
                let mut devices = HashMap::from([(path.clone(), identity.unwrap().0)]);
                for (i, candidate) in inputs.clone() {
                    check_discovery(candidate, cancelled)?;
                    if devices.contains_key(candidate) {
                        repeated.insert(candidate.clone(), None);
                        folders.insert(i, candidate.clone());
                    } else if let Some((device, _)) = probe(i, candidate) {
                        devices.insert(candidate.clone(), device);
                        folders.insert(i, candidate.clone());
                    }
                }
                // Capture the working directory on the discovery thread.
                // Joining inputs to it preserves '..' without following symlinks.
                let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                let mut set = RootSet::new(folders, base);
                set.devices = devices;
                set.options = self.options;
                let folders = Arc::new(set);
                client = progress(DiscoveryProgress::Watch(folders.clone()));
                roots = Some(folders);
            }
            let segment = (offset > 0 || selection && roots.is_some()).then_some(index);
            let mut add = |entry| {
                if (sort == Sort::Original
                    || (entries.directory || self.gallery) && sort != Sort::Shuffle)
                    && let Some(send) = &mut publish
                {
                    batches.sort = sort;
                    batches.push(entry, entries.directory, segment, send);
                } else {
                    if entry.1.is_none() {
                        progress(DiscoveryProgress::BufferedImage);
                    }
                    entries.segments.extend(segment);
                    entries.items.push(entry);
                }
            };
            if let Some(replay) = repeated.get_mut(path) {
                if let Some(names) = replay {
                    for name in names {
                        check_discovery(path, cancelled)?;
                        match name {
                            Some(name) => add((path.join(name), None)),
                            None => add((
                                path.clone(),
                                Some(LoadError::new(path, "Could not read directory")),
                            )),
                        }
                    }
                } else {
                    let mut names = Vec::new();
                    SelectionEntries::visit_directory(
                        path.clone(),
                        self.options,
                        selection,
                        cancelled,
                        client.as_ref(),
                        |entry| {
                            names.push(entry.1.is_none().then(|| {
                                entry.0.strip_prefix(path).unwrap().as_os_str().to_owned()
                            }));
                            add(entry);
                        },
                    )?;
                    *replay = Some(names);
                }
            } else if directory {
                SelectionEntries::visit_directory(
                    path.clone(),
                    self.options,
                    selection,
                    cancelled,
                    client.as_ref(),
                    add,
                )
                .inspect_err(|_| {
                    // A directory can disappear between classification
                    // and read_dir. Keep the known root available for retry.
                    if roots.is_some() && !selection && !cancelled.load(Ordering::Relaxed) {
                        progress(DiscoveryProgress::EmptyFolder(sort));
                    }
                })?;
            } else {
                add((path.clone(), None));
            }
        }
        if !depth_zero.is_empty() {
            progress(DiscoveryProgress::DepthZero(offset, depth_zero));
        }
        if let Some(path) = unavailable {
            progress(DiscoveryProgress::Unavailable(path, unknown));
        }
        if batches.pending.is_some() {
            return Ok(None);
        }
        if (entries.directory || roots.is_some()) && entries.items.is_empty() {
            progress(DiscoveryProgress::EmptyFolder(sort));
        }
        // An empty addition still contributes its watched roots, and must
        // not interrupt replay of subsequent groups.
        if offset > 0 {
            return Ok(None);
        }
        let mut session = entries
            .into_session()
            .ok_or_else(|| empty_directory_error(&self.first))?;
        session.order = Order::build(&session.images, sort, cancelled)
            .ok_or_else(|| LoadError::new(&self.first, "Selection cancelled"))?;
        Ok(Some(session))
    }
}

#[cfg(test)]
fn replace_from_drop(
    session: &mut Result<Option<Session>, LoadError>,
    files: &[egui::DroppedFileHandle],
) -> bool {
    let Some(paths) = OpenPaths::from_drop(files) else {
        return false;
    };
    *session = paths.open(&AtomicBool::new(false)).map(Some);
    true
}

impl Session {
    #[cfg(test)]
    pub fn synthetic_paths(paths: impl Iterator<Item = PathBuf>) -> Self {
        SelectionEntries {
            items: paths.map(|path| (path, None)).collect(),
            ..Default::default()
        }
        .into_session()
        .unwrap()
    }

    #[cfg(test)]
    pub fn open(path: PathBuf) -> Result<Self, LoadError> {
        OpenPaths::new(path, Vec::new(), Depth::Shallow).open(&AtomicBool::new(false))
    }

    #[cfg(test)]
    pub fn first_arrival(path: PathBuf, sort: Sort) -> Self {
        Self::from_empty(path, sort, Roots::default()).unwrap()
    }

    #[cfg(test)]
    pub fn from_empty(path: PathBuf, sort: Sort, roots: Roots) -> Option<Self> {
        Self::from_empty_in(&path, sort, roots, path.parent()?)
    }

    pub fn from_empty_in(path: &Path, sort: Sort, roots: Roots, root: &Path) -> Option<Self> {
        let segments = roots.at(root);
        if !roots.folders.is_empty() && segments.is_empty() {
            return None;
        }
        let directory = roots.folders.is_empty() || roots.folders.len() == 1 && segments == [0];
        let mut session = SelectionEntries {
            items: (0..segments.len().max(1))
                .map(|_| (path.to_owned(), None))
                .collect(),
            segments: if directory {
                Vec::new()
            } else {
                segments.to_vec()
            },
            directory,
            sort,
        }
        .into_session()?;
        if roots.folders.is_empty() {
            session.enable_arrivals();
        } else {
            session.enable_roots(roots);
        }
        Some(session)
    }

    pub fn accepts_arrivals(&self) -> bool {
        // A shuffle worker may still own the source vector, even after
        // a different sort was requested. Its drop wakes the viewer.
        Arc::strong_count(&self.images) == 1
            && !self.keys_backlogged()
            // A segmented insertion could move the selected item past the
            // frozen Original prefix while the requested sort is pending.
            && !(self.pending.is_some() && self.segmented_original(self.order.sort))
            && !(self.pending.is_some() && self.sort() == Sort::Shuffle)
    }

    // Called on the first streamed batch or on the worker for buffered input.
    pub fn enable_arrivals(&mut self) {
        let root = self.images[0].parent().unwrap().to_owned();
        self.enable_roots(Arc::new(RootSet::new([(0, root)].into(), PathBuf::new())));
    }

    pub fn enable_roots(&mut self, roots: Roots) {
        if let Some(live) = &mut self.live
            && live.first_added.is_some()
        {
            let mut folders = live.roots.folders.clone();
            folders.extend(roots.folders.clone());
            live.roots = Arc::new(RootSet::new(folders, live.roots.base.clone()));
            live.index_roots();
            return;
        }
        if !self.directory && self.segments.is_empty() {
            self.track_leading_files(self.images.len());
        }
        let mut live = Live {
            roots,
            first_added: None,
            absolute_roots: Default::default(),
            names: Default::default(),
            fixed: Default::default(),
        };
        for (source, path) in self.images.iter().enumerate() {
            if self.directory_error(source).is_none() {
                live.add(
                    self.segments.get(source).map_or(0, |key| key.0),
                    path,
                    source,
                );
            }
        }
        live.index_roots();
        self.live = Some(live);
        if self.pending.is_none()
            && matches!(
                self.sort(),
                Sort::Name | Sort::Folder | Sort::Newest | Sort::Oldest
            )
        {
            self.queue_sort(self.sort(), None);
        }
    }

    pub fn refresh_names_in_group(
        &self,
        root: &Path,
        after: Option<&OsString>,
        limit: usize,
        roots: &Roots,
    ) -> Option<Vec<KnownImage>> {
        use std::ops::Bound::{Excluded, Unbounded};
        let Some(live) = &self.live else {
            return Some(Vec::new());
        };
        let Some(names) = roots
            .by_parent
            .get(root)
            .and_then(|segments| segments.first())
            .and_then(|segment| live.names.get(segment))
        else {
            return Some(Vec::new());
        };
        let date = self.refresh_dates()?;
        Some(
            names
                .range::<OsString, _>((after.map_or(Unbounded, Excluded), Unbounded))
                .take(limit)
                .map(|(name, &source)| KnownImage {
                    source,
                    name: name.clone(),
                    time: date(source),
                })
                .collect(),
        )
    }

    pub fn live_indices(&self, path: &Path) -> impl Iterator<Item = usize> + '_ {
        self.live
            .as_ref()
            .map(|live| live.sources(path))
            .into_iter()
            .flatten()
            .filter_map(|source| self.position_of((self.session_id, source)))
    }

    fn take_folder_source(&mut self, path: &Path, root: &Path, roots: &Roots) -> Option<usize> {
        let live = self.live.as_mut()?;
        roots.at(root).iter().find_map(|i| {
            live.names
                .get_mut(i)?
                .remove(path.strip_prefix(root).ok()?.as_os_str())
        })
    }

    #[cfg(test)]
    pub fn arrive(&mut self, path: PathBuf) -> Arrival {
        self.arrive_all(&path).pop().unwrap()
    }

    #[cfg(test)]
    pub fn arrive_all(&mut self, path: &Path) -> Vec<Arrival> {
        let roots = self.live.as_ref().unwrap().roots.clone();
        self.arrive_in_group(path, path.parent().unwrap(), &roots)
    }

    pub fn skipped_overlap(&self, path: &Path, root: &Path, roots: &Roots) -> bool {
        let Some(live) = &self.live else {
            return false;
        };
        let Some(first) = live.first_added else {
            return false;
        };
        if roots
            .at(root)
            .first()
            .is_some_and(|&segment| segment >= first)
        {
            live.contains_added_path(path)
        } else {
            live.sources(path)
                .iter()
                .any(|&source| self.segments[source].0 >= first)
        }
    }

    pub fn arrive_in_group(&mut self, path: &Path, root: &Path, roots: &Roots) -> Vec<Arrival> {
        let live = self.live.as_ref().unwrap();
        let roots = live.group(roots);
        let mut segments = roots.at(root);
        if let Some(first) = live.first_added {
            let added = segments.first().is_some_and(|&segment| segment >= first);
            let sources = live.sources(path);
            // The original arguments still own their intentional repeats.
            // No added group may create a second occurrence for the same path.
            if !sources.is_empty()
                && (added
                    || sources
                        .iter()
                        .any(|&source| self.segments[source].0 >= first))
            {
                return sources
                    .into_iter()
                    .map(|source| {
                        if matches!(self.sort(), Sort::Newest | Sort::Oldest) {
                            self.refresh_key(source);
                        }
                        Arrival {
                            occurrence: (self.session_id, source),
                            added: false,
                        }
                    })
                    .collect();
            }
            if added {
                segments = &segments[..1];
            }
        }
        let selected = self.current_occurrence();
        let mut arrivals: Vec<_> = self
            .fixed_occurrences(path)
            .into_iter()
            .map(|occurrence| Arrival {
                occurrence,
                added: false,
            })
            .collect();
        for &segment in segments {
            if let Some(&source) = self
                .live
                .as_ref()
                .unwrap()
                .names
                .get(&segment)
                .and_then(|names| names.get(path.strip_prefix(root).ok()?.as_os_str()))
            {
                if matches!(self.sort(), Sort::Newest | Sort::Oldest) {
                    self.refresh_key(source);
                }
                arrivals.push(Arrival {
                    occurrence: (self.session_id, source),
                    added: false,
                });
                continue;
            }
            let images = Arc::get_mut(&mut self.images).unwrap();
            let source = images.len();
            self.live.as_mut().unwrap().add(segment, path, source);
            if !self.segments.is_empty() {
                self.segments.push(
                    self.original
                        .insert_arrival(segment, source, segments.len()),
                );
            }
            if self.pending.is_none() {
                self.order.append_shuffled(source);
            }
            images.push(path.to_owned());
            arrivals.push(Arrival {
                occurrence: (self.session_id, source),
                added: true,
            });
        }
        self.index = self.position_of(selected).unwrap();
        if !self.segments.is_empty() && arrivals.iter().any(|a| a.added) {
            self.reorder_matches();
        }
        arrivals
    }

    pub fn is_file_input(&self, index: usize, path: &Path) -> bool {
        if let Some(live) = &self.live {
            live.fixed.contains_key(&live.roots.file_key(path))
        } else {
            !self.directory && self.images.get(index).is_some_and(|image| image == path)
        }
    }

    pub fn fixed_occurrences(&mut self, path: &Path) -> Vec<(u64, usize)> {
        let sources = self
            .live
            .as_ref()
            .map(|live| live.fixed_sources(path))
            .unwrap_or_default();
        sources
            .into_iter()
            .map(|source| {
                if matches!(self.sort(), Sort::Newest | Sort::Oldest) {
                    self.refresh_key(source);
                }
                (self.session_id, source)
            })
            .collect()
    }

    pub fn can_pair(&self, from: &Path, to: &Path) -> bool {
        // A destination can already belong to a fixed input or another scan.
        // Let normal removal and arrival keep its existing occurrence.
        if let Some(live) = &self.live
            && live.first_added.is_some()
            && live.contains_added_path(to)
        {
            return false;
        }
        from.parent() == to.parent()
            || self.live.as_ref().is_some_and(|live| {
                live.roots.segments(from).len() == 1 && live.roots.segments(to).len() == 1
            })
    }

    pub fn rename(&mut self, from: &Path, to: &Path) -> Option<((u64, usize), Option<Removal>)> {
        if from == to {
            return None;
        }
        let roots = self.live.as_ref()?.roots.clone();
        let source = self.take_folder_source(from, from.parent()?, &roots)?;
        let live = self.live.as_mut()?;
        let old = self.segments.get(source).map_or(0, |key| key.0);
        let destination = if from.parent() == to.parent() {
            old
        } else {
            live.roots.segments(to)[0]
        };
        let displaced = live
            .names
            .get_mut(&destination)
            .and_then(|names| names.remove(to.file_name()?));
        live.add(destination, to, source);
        let displaced = displaced.map(|id| self.remove_source(to, id));
        if old != destination {
            let selected = self.current_occurrence();
            self.segments[source] =
                self.original
                    .transfer(self.segments[source], destination, source);
            self.index = self.position_of(selected).unwrap();
        }
        self.path_revision += 1;
        Arc::get_mut(&mut self.images).unwrap()[source] = to.to_owned();
        if let Some(rotation) = self.rotations.remove(from) {
            self.rotations.insert(to.to_owned(), rotation);
        }
        self.refresh_key(source);
        if let Some(flag) = self
            .search
            .as_mut()
            .and_then(|s| s.by_source.get_mut(source))
        {
            *flag = None;
        }
        self.reorder_matches();
        Some(((self.session_id, source), displaced))
    }

    #[cfg(test)]
    pub fn remove(&mut self, path: &Path) -> Option<Removal> {
        let roots = self.live.as_ref()?.roots.clone();
        self.remove_in_group(path, path.parent()?, &roots)
    }

    pub fn remove_in_group(&mut self, path: &Path, root: &Path, roots: &Roots) -> Option<Removal> {
        let roots = self.live.as_ref()?.group(roots);
        let source = self.take_folder_source(path, root, &roots)?;
        Some(self.remove_source(path, source))
    }

    pub fn has_directory_errors(&self) -> bool {
        !self.unreadable_directories.is_empty()
    }

    pub fn retire_directory_error(&mut self, root: &Path) -> Option<Removal> {
        let index = self
            .unreadable_directories
            .iter()
            .position(|(source, _)| self.images[*source] == root)?;
        let (source, _) = self.unreadable_directories.remove(index);
        Some(self.remove_source(root, source))
    }

    fn remove_source(&mut self, path: &Path, source: usize) -> Removal {
        let occurrence = (self.session_id, source);
        let position = self.position_of(occurrence);
        let current = position == Some(self.index);
        self.rotations.remove(path);
        self.path_revision += 1;
        Arc::get_mut(&mut self.images).unwrap()[source] = PathBuf::new();
        self.hide(source);
        self.reorder_matches();
        if current {
            self.view.reset_for_image_change();
        }
        let neighbor = position.filter(|_| self.len() > 0).map(|pos| {
            let next = pos.min(self.len() - 1);
            if current {
                self.index = next;
            } else if pos < self.index {
                self.index -= 1;
            }
            self.occurrence(next)
        });
        Removal {
            occurrence,
            current,
            neighbor,
        }
    }

    // A file-only list needs no segment index. If a folder follows,
    // preceding files form one fixed prefix in the original order.
    fn track_leading_files(&mut self, count: usize) {
        self.segments
            .extend((0..count).map(|source| self.original.insert(0, source)));
    }

    pub fn begin_addition(&mut self, offset: usize) {
        self.directory = false;
        if self.live.is_none() {
            let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            self.enable_roots(Arc::new(RootSet::new(BTreeMap::new(), base)));
        }
        if self.segments.is_empty() {
            self.track_leading_files(self.images.len());
            self.original.hidden = self.removed.clone();
        }
        self.live
            .as_mut()
            .unwrap()
            .first_added
            .get_or_insert(offset);
    }

    // Buffered replay resolves the saved selection only after every group
    // has contributed to the same order. No sort worker has started yet.
    pub fn finish_replay(&mut self, sort: Sort, cancelled: &AtomicBool) -> bool {
        let Some(order) = Order::build(&self.images, sort, cancelled) else {
            return false;
        };
        self.pending = None;
        self.order = order;
        if !matches!(sort, Sort::Original | Sort::Shuffle) {
            self.queue_sort(sort, None);
        }
        true
    }

    pub fn append_addition(&mut self, entries: SelectionEntries) -> usize {
        let images = Arc::get_mut(&mut self.images).expect("no shuffle during additions");
        let before = images.len();
        let live = self.live.as_mut().unwrap();
        for (segment, (path, error)) in entries.segments.into_iter().zip(entries.items) {
            let source = images.len();
            if let Some(error) = error {
                self.unreadable_directories.push((source, error));
            } else {
                if live.contains_added_path(&path) {
                    continue;
                }
                live.add(segment, &path, source);
            }
            self.segments.push(self.original.insert(segment, source));
            self.order.append_shuffled(source);
            images.push(path);
        }
        images.len() - before
    }

    pub fn append(&mut self, entries: SelectionEntries) {
        if self.segments.is_empty() && !entries.segments.is_empty() {
            self.track_leading_files(self.images.len() + entries.len() - entries.segments.len());
        }
        let images = Arc::get_mut(&mut self.images).expect("no sort during discovery");
        for segment in entries.segments {
            self.segments
                .push(self.original.insert(segment, self.segments.len()));
        }
        images.reserve(entries.items.len());
        for (path, error) in entries.items {
            if let Some(live) = &mut self.live
                && error.is_none()
            {
                live.add(
                    self.segments.get(images.len()).map_or(0, |key| key.0),
                    &path,
                    images.len(),
                );
            }
            if let Some(error) = error {
                self.unreadable_directories.push((images.len(), error));
            }
            images.push(path);
        }
    }

    pub fn all_entries_published(&self) -> bool {
        // Include directory errors, which also occupy source positions.
        self.raw_len() == self.images.len()
    }

    pub fn find_appended_path(&self, path: &Path, count: usize) -> Option<usize> {
        // A replay's first batch can include paths skipped as duplicates.
        let start = self.images.len().saturating_sub(count);
        self.images[start..]
            .iter()
            .position(|p| p == path)
            .map(|offset| start + offset)
    }

    // Discovery appends in source order. A removal or rename changes the
    // already inspected prefix, while sorting and gallery filters leave it intact.
    pub fn path_revision(&self) -> usize {
        self.path_revision
    }

    pub fn discovered_paths(&self, from: usize) -> impl Iterator<Item = (usize, &Path)> {
        self.images[from..]
            .iter()
            .enumerate()
            .filter_map(move |(offset, path)| {
                let source = from + offset;
                (!path.as_os_str().is_empty() && self.directory_error(source).is_none()).then(
                    || {
                        (
                            self.segments.get(source).map_or(0, |key| key.0),
                            path.as_path(),
                        )
                    },
                )
            })
    }

    pub fn source_count(&self) -> usize {
        self.images.len()
    }

    pub fn discovered_len(&self) -> usize {
        self.images.len() - self.removed.len() - self.unreadable_directories.len()
    }

    pub fn published_images(&self) -> usize {
        // The raw prefix includes slots retired by later notifications.
        let end = self.raw_len();
        self.len()
            - self
                .unreadable_directories
                .partition_point(|(source, _)| *source < end)
    }

    fn directory_error(&self, source: usize) -> Option<&LoadError> {
        let index = self
            .unreadable_directories
            .binary_search_by_key(&source, |(index, _)| *index)
            .ok()?;
        Some(&self.unreadable_directories[index].1)
    }

    pub fn receive_budget(&self) -> usize {
        if self.order.sort == Sort::Original {
            128
        } else {
            SORTED_PATHS_PER_FRAME
        }
    }
    pub fn image(&self, index: usize) -> &Path {
        &self.images[self.source(index)]
    }

    // A changed occurrence can still be waiting for its sorted position.
    pub fn occurrence_path(&self, (session, source): (u64, usize)) -> &Path {
        debug_assert_eq!(session, self.session_id);
        &self.images[source]
    }

    pub fn drag_file(&self, index: usize) -> Option<&Path> {
        let source = self.source(index);
        self.directory_error(source)
            .is_none()
            .then(|| self.images[source].as_path())
    }

    pub fn index(&self) -> usize {
        self.index
    }
    pub fn select(&mut self, index: usize) {
        if self.index != index {
            self.index = index;
            self.view.reset_for_image_change();
        }
    }

    /// Stable across sorting, even when the same path occurs more than once.
    pub fn occurrence(&self, index: usize) -> (u64, usize) {
        (self.session_id, self.source(index))
    }

    pub fn current_occurrence(&self) -> (u64, usize) {
        self.occurrence(self.index)
    }

    pub fn current(&self) -> &Path {
        self.image(self.index)
    }
    pub fn current_open_error(&self) -> Option<&LoadError> {
        self.directory_error(self.source(self.index))
    }

    pub fn single_file(path: PathBuf) -> Self {
        let session_id = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
        Self {
            search: None,
            images: Arc::new(vec![path]),
            original: Default::default(),
            live: None,
            segments: Vec::new(),
            removed: Default::default(),
            order: Order::default(),
            directory: false,
            pending: None,
            index: 0,
            session_id,
            path_revision: 0,
            order_id: session_id,
            view: Default::default(),
            rotations: HashMap::new(),
            unreadable_directories: Vec::new(),
        }
    }

    pub fn rotation(&self) -> Rotation {
        self.rotations
            .get(self.current())
            .copied()
            .unwrap_or_default()
    }

    pub fn turn(&mut self, turn: Turn) {
        self.view.turn(turn);
        self.rotations
            .entry(self.current().to_owned())
            .or_default()
            .turn(turn);
    }

    pub fn handle_turns(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return;
        }
        ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::Key {
                    key: Key::R,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = event
                {
                    match *modifiers {
                        egui::Modifiers::NONE => self.turn(Turn::Right),
                        egui::Modifiers::SHIFT => self.turn(Turn::Left),
                        _ => {}
                    }
                }
            }
        });
    }

    pub fn opened_folders(&self) -> impl Iterator<Item = &Path> {
        self.live
            .iter()
            .flat_map(|live| live.roots.folder_inputs().map(|(_, root)| root))
    }

    #[cfg(test)]
    pub fn neighbors(&self, backward: usize, forward: usize) -> Vec<PathBuf> {
        self.neighbors_in(None, backward, forward)
    }

    /// Return nearest neighbors first, with forward winning a distance tie.
    pub fn neighbors_in(
        &self,
        files: Option<&[usize]>,
        backward: usize,
        forward: usize,
    ) -> Vec<PathBuf> {
        let matches = self.navigation_matches(files);
        let count = matches.len();
        let Some(mut indices) = matches.adjacent(self.index) else {
            return Vec::new();
        };
        if (count == 1 && matches.position(self.index).is_some()) || (backward == 0 && forward == 0)
        {
            return Vec::new();
        }
        let mut remaining = [forward, backward];
        let mut seen = [self.current()].into_iter().collect::<HashSet<_>>();
        let mut paths = Vec::new();
        for _ in 0..count {
            if remaining == [0, 0] {
                break;
            }
            for (position, available) in indices.into_iter().zip(&mut remaining) {
                let index = matches.session_index(position);
                let path = self.image(index);
                if *available > 0
                    && self.directory_error(self.source(index)).is_none()
                    && seen.insert(path)
                {
                    paths.push(path.to_owned());
                    *available -= 1;
                }
            }
            indices = [(indices[0] + 1) % count, (indices[1] + count - 1) % count];
        }
        paths
    }

    #[cfg(test)]
    pub fn handle_navigation(&mut self, ctx: &egui::Context) -> bool {
        self.handle_navigation_in(ctx, None)
    }

    pub fn handle_navigation_in(&mut self, ctx: &egui::Context, files: Option<&[usize]>) -> bool {
        if ctx.egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return false;
        }
        let pending = self.search.as_mut().and_then(|s| s.pending_step.take());
        let mut changed = pending.is_some_and(|key| self.navigate_in(key, files));
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    changed |= self.navigate_in(*key, files);
                }
            }
        });
        changed
    }
    #[cfg(test)]
    fn navigate(&mut self, key: Key) -> bool {
        self.navigate_in(key, None)
    }

    fn navigate_in(&mut self, key: Key, files: Option<&[usize]>) -> bool {
        // A selected occurrence beyond the scanned prefix has provisional
        // neighbors. Keep the latest request until its true neighbors are known.
        if matches!(key, Key::ArrowRight | Key::ArrowLeft | Key::Enter) && self.reordering_matches()
        {
            if let Some(search) = &mut self.search {
                search.pending_step = Some(key);
            }
            return false;
        }
        let matches = self.navigation_matches(files);
        let Some([next, previous]) = matches.adjacent(self.index) else {
            return false;
        };
        let position = match key {
            Key::ArrowRight | Key::Enter => next,
            Key::ArrowLeft => previous,
            _ => return false,
        };
        let index = matches.session_index(position);
        if index == self.index {
            return false;
        }
        self.select(index);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use std::fs;

    #[test]
    fn addition_skips_identical_inputs_but_keeps_wider_options_and_original_repeats() {
        let root = PathBuf::from("album");
        let file = root.join("first.png");
        let mut inputs = OpenPaths::new(file.clone(), vec![file.clone()], Depth::Shallow);
        let same = OpenPaths::new(
            root.clone(),
            vec![root.clone(), file.clone()],
            Depth::Shallow,
        );
        inputs.add(same.clone(), None).unwrap();
        assert!(inputs.add(same, None).is_none());
        inputs
            .add(OpenPaths::new(root.clone(), vec![], Depth::Recursive), None)
            .unwrap();
        assert_eq!(
            inputs.input_paths().collect::<Vec<_>>(),
            [&file, &file, &root, &root]
        );
        assert_eq!(
            inputs.take_additions(),
            [
                OpenPaths::new(root.clone(), vec![], Depth::Shallow),
                OpenPaths::new(root, vec![], Depth::Recursive),
            ]
        );
    }

    #[test]
    fn addition_does_not_save_an_explicit_copy_of_a_folder_image() {
        let root = PathBuf::from("album");
        let file = std::env::current_dir()
            .unwrap()
            .join(root.join("photo.png"));
        let session = Session::from_empty(
            root.join("photo.png"),
            Sort::Original,
            Arc::new([(0, root.clone())].into()),
        )
        .unwrap();
        let mut inputs = OpenPaths::new(root.clone(), Vec::new(), Depth::Shallow);
        assert!(
            inputs
                .add(
                    OpenPaths::new(file, Vec::new(), Depth::Shallow),
                    Some(&session)
                )
                .is_none()
        );
        assert_eq!(inputs.single_path(), Some((root.as_path(), Depth::Shallow)));
    }

    #[test]
    fn addition_inputs_survive_saved_paths_without_changing_original_repeats() {
        let saved = r#"{
            "first":"one.png","remaining":["one.png"],"depth":"Shallow","gallery":true,
            "additions":[{"paths":["two.png","three.png"],"depth":"Recursive","include_hidden":true}]
        }"#;
        let inputs: OpenPaths = serde_json::from_str(saved).unwrap();
        assert!(inputs.single_path().is_none());
        assert!(!inputs.absolute_paths());
        let absolute = inputs.absolute(Path::new("/test"));
        let restored: OpenPaths =
            serde_json::from_slice(&serde_json::to_vec(&absolute).unwrap()).unwrap();
        assert_eq!(restored, absolute);
        assert!(restored.absolute_paths());
        assert_eq!(
            restored.input_paths().cloned().collect::<Vec<_>>(),
            [
                "/test/one.png",
                "/test/one.png",
                "/test/two.png",
                "/test/three.png"
            ]
            .map(PathBuf::from)
        );
    }

    fn extend(session: &mut Session, paths: OpenPaths, offset: usize) -> Option<Roots> {
        let mut roots = None;
        let mut entries = Vec::new();
        paths
            .discover_addition(
                offset,
                &AtomicBool::new(false),
                &mut |batch| entries.push(batch),
                |progress| {
                    if let DiscoveryProgress::Watch(group) = progress {
                        roots = Some(group);
                    }
                    None
                },
            )
            .unwrap();
        session.begin_addition(offset);
        if let Some(group) = &roots {
            session.enable_roots(group.clone());
        }
        for batch in entries {
            session.append_addition(batch.take());
        }
        roots
    }

    #[test]
    fn addition_preserves_the_selected_repeat_and_extends_search_in_original_order() {
        let mut inputs = OpenPaths::new("one.png".into(), vec!["one.png".into()], Depth::Shallow);
        let mut session = inputs.clone().open(&AtomicBool::new(false)).unwrap();
        session.select(1);
        let selected = session.current_occurrence();
        session.set_filter(Filter {
            text: ".png".into(),
            ..Default::default()
        });
        session.advance_search();
        let same = std::env::current_dir().unwrap().join("one.png");
        let (offset, added) = inputs
            .add(
                OpenPaths::new(
                    "z.jpg".into(),
                    vec![same, "a.png".into(), "z.jpg".into()],
                    Depth::Shallow,
                ),
                Some(&session),
            )
            .unwrap();
        assert_eq!(offset, 2);
        extend(&mut session, added, offset);
        session.advance_search();
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.len(), 4);
        assert_eq!(session.image(2), Path::new("z.jpg"));
        assert_eq!(session.image(3), Path::new("a.png"));
        assert_eq!(session.matches().len(), 3);
        assert_eq!(session.matches().session_index(2), 3);
    }

    #[test]
    fn addition_keeps_live_folder_holes_and_indexes_overlapping_scans_separately() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let nested = root.join("child");
        fs::create_dir(&nested).unwrap();
        let top = root.join("top.png");
        let retired = root.join("gone.png");
        let deep = nested.join("deep.png");
        for file in [&top, &retired, &deep] {
            fs::write(file, b"").unwrap();
        }
        let mut original = None;
        let mut session = OpenPaths::new(root.into(), vec![], Depth::Shallow)
            .discover(&AtomicBool::new(false), None, None, |progress| {
                if let DiscoveryProgress::Watch(group) = progress {
                    original = Some(group);
                }
            })
            .unwrap()
            .unwrap();
        let original = original.unwrap();
        session.enable_roots(original.clone());
        fs::remove_file(&retired).unwrap();
        session.remove(&retired).unwrap();
        let selected = session.current_occurrence();
        let added = extend(
            &mut session,
            OpenPaths::new(root.into(), vec![], Depth::Recursive),
            1,
        )
        .unwrap();
        assert_eq!(session.len(), 2);
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.image(0), top);
        assert_eq!(session.image(1), deep);
        assert_eq!(session.live_indices(&deep).collect::<Vec<_>>(), [1]);
        assert!(session.skipped_overlap(&top, root, &added));
        assert!(!session.skipped_overlap(&top, root, &original));
        let nested_group = extend(
            &mut session,
            OpenPaths::new(nested.clone(), vec![], Depth::Shallow),
            2,
        )
        .unwrap();
        assert_eq!(session.len(), 2);
        let fresh = nested.join("fresh.png");
        session.arrive_in_group(&fresh, &nested, &nested_group);
        session.arrive_in_group(&fresh, root, &added);
        assert_eq!(session.len(), 3);
        assert_eq!(
            session
                .refresh_names_in_group(root, None, 10, &original)
                .unwrap()[0]
                .name,
            "top.png"
        );
        assert_eq!(
            session
                .refresh_names_in_group(root, None, 10, &added)
                .unwrap()[0]
                .name,
            "child/deep.png"
        );
        assert!(session.remove_in_group(&deep, root, &original).is_none());
        assert!(session.remove_in_group(&deep, root, &added).is_some());
        assert_eq!(session.len(), 2);
        assert_eq!(session.image(1), fresh);
    }

    #[test]
    fn addition_does_not_duplicate_a_fixed_image_when_a_folder_file_is_renamed_onto_it() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let fixed = root.join("fixed.png");
        let from = root.join("before.png");
        for file in [&fixed, &from] {
            fs::write(file, b"").unwrap();
        }
        let mut session = Session::single_file(fixed.clone());
        let group = extend(
            &mut session,
            OpenPaths::new(root.into(), vec![], Depth::Shallow),
            1,
        )
        .unwrap();
        assert_eq!(session.len(), 2);
        let selected = session.current_occurrence();
        if session.can_pair(&from, &fixed) {
            session.rename(&from, &fixed);
        } else {
            session.remove_in_group(&from, root, &group);
        }
        session.arrive_in_group(&fixed, root, &group);
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.len(), 1);
    }

    #[test]
    fn addition_after_an_empty_original_sorts_once_and_skips_unpublished_duplicates() {
        let added = OpenPaths::new(
            "z.jpg".into(),
            vec!["a.png".into(), "z.jpg".into()],
            Depth::Shallow,
        );
        let mut batches = vec![];
        added
            .discover_addition(
                1,
                &AtomicBool::new(false),
                &mut |batch| batches.push(batch),
                |_| None,
            )
            .unwrap();
        let mut session = batches
            .pop()
            .unwrap()
            .take()
            .into_added_session(Sort::Name, 1, [])
            .unwrap();
        assert_eq!(session.find_appended_path(Path::new("a.png"), 3), Some(1));
        extend(
            &mut session,
            OpenPaths::new("a.png".into(), vec!["m.png".into()], Depth::Shallow),
            4,
        );
        let selected = session.current_occurrence();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        while !session.all_entries_published() {
            session.update_sort(&ctx, false, &workers);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(session.len(), 3);
        assert_eq!(session.image(0), Path::new("a.png"));
        assert_eq!(session.image(1), Path::new("m.png"));
        assert_eq!(session.image(2), Path::new("z.jpg"));
        assert_eq!(session.current_occurrence(), selected);
    }

    #[test]
    fn addition_extends_each_sort_without_losing_the_selected_occurrence_or_rereading_dates() {
        use std::time::{Duration, Instant, UNIX_EPOCH};

        let temp = tempfile::tempdir().unwrap();
        let [a, b, c] = ["z/a.png", "x/b.png", "y/c.png"].map(|name| temp.path().join(name));
        for (file, seconds) in [(&a, 30), (&b, 10), (&c, 20)] {
            fs::create_dir(file.parent().unwrap()).unwrap();
            fs::File::create(file)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
        let ctx = egui::Context::default();
        for sort in [
            Sort::Shuffle,
            Sort::Name,
            Sort::Folder,
            Sort::Newest,
            Sort::Oldest,
        ] {
            let mut session = OpenPaths::new(b.clone(), vec![a.clone()], Depth::Shallow)
                .sorted(Some(sort))
                .open(&AtomicBool::new(false))
                .unwrap();
            session.select(1);
            let selected = session.current_occurrence();
            let previous = [session.image(0).to_owned(), session.image(1).to_owned()];
            extend(
                &mut session,
                OpenPaths::new(c.clone(), vec![a.clone()], Depth::Shallow),
                2,
            );
            let added = c.clone();
            let workers = SortWorkers::new(move |path| {
                (path == added).then(|| UNIX_EPOCH + Duration::from_secs(20))
            });
            let deadline = Instant::now() + Duration::from_secs(3);
            while !session.all_entries_published() {
                session.update_sort(&ctx, false, &workers);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(session.current_occurrence(), selected);
            let expected = match sort {
                Sort::Shuffle => [&previous[0], &previous[1], &c],
                Sort::Name => [&a, &b, &c],
                Sort::Folder | Sort::Oldest => [&b, &c, &a],
                Sort::Newest => [&a, &c, &b],
                Sort::Original => unreachable!(),
            };
            assert_eq!(
                (0..session.len())
                    .map(|i| session.image(i))
                    .collect::<Vec<_>>(),
                expected,
                "{sort:?}"
            );
        }
    }

    #[test]
    fn a_waiting_viewer_can_take_partial_batches_before_the_next_path() {
        let dir = Directory::new(&["a.png", "b.png", "c.png"]);
        let cancelled = AtomicBool::new(false);
        let mut lengths = vec![];
        let result = OpenPaths::new(dir.0.clone(), vec![], Depth::Shallow).discover(
            &cancelled,
            None,
            Some(&mut |batch| {
                lengths.push(batch.take().len());
                if lengths.len() == 2 {
                    cancelled.store(true, Ordering::Relaxed);
                }
            }),
            |_| {},
        );
        assert_eq!(lengths, [1, 1]);
        assert!(result.is_err());
    }

    #[test]
    fn prefetch_neighbors_follow_both_directions_and_wrap_without_duplicates() {
        let dir = Directory::new(&["img3.png", "img15.png", "img2.png", "img11.png"]);
        let mut session = dir.by_name();
        let paths = |names: &[&str]| {
            names
                .iter()
                .map(|name| dir.0.join(name))
                .collect::<Vec<_>>()
        };
        assert_eq!(session.neighbors(0, 0), paths(&[]));
        assert_eq!(session.neighbors(2, 0), paths(&["img15.png", "img11.png"]));
        assert_eq!(
            session.neighbors(usize::MAX, usize::MAX),
            paths(&["img3.png", "img15.png", "img11.png"])
        );
        assert!(session.navigate(Key::ArrowLeft));
        assert_eq!(session.neighbors(0, 2), paths(&["img2.png", "img3.png"]));
        let single = Session::open(dir.0.join("img2.png")).unwrap();
        assert!(single.neighbors(5, 5).is_empty());
        assert_ne!(
            session.order_id,
            Session::open(dir.0.clone()).unwrap().order_id
        );
    }

    #[test]
    fn only_plain_enter_without_keyboard_focus_advances() {
        use egui::{Context, Event, Modifiers, RawInput};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        for (modifiers, focused, advances) in [
            (Modifiers::SHIFT, false, false),
            (Modifiers::ALT, false, false),
            (Modifiers::CTRL, false, false),
            (Modifiers::COMMAND, false, false),
            (Modifiers::NONE, true, false),
            (Modifiers::NONE, false, true),
        ] {
            let ctx = Context::default();
            let input = RawInput {
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.test_pass(input, |ctx| {
                if focused {
                    ctx.memory_mut(|m| m.request_focus(egui::Id::unique("control")));
                }
                assert_eq!(session.handle_navigation(ctx), advances);
            });
        }
    }

    struct Directory(PathBuf);
    impl Directory {
        fn by_name(&self) -> Session {
            OpenPaths::new(self.0.clone(), vec![], Depth::Shallow)
                .sorted(Some(Sort::Name))
                .open(&AtomicBool::new(false))
                .unwrap()
        }

        fn new(names: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "pureviewer-{}-{}",
                std::process::id(),
                std::thread::current().name().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            for name in names {
                fs::write(path.join(name), b"bad").unwrap();
            }
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn opens_by_content_even_when_the_filename_is_misleading() {
        let dir = Directory::new(&[]);
        for name in ["--help", "photo.jpg", "photo.heic"] {
            let path = dir.0.join(name);
            fs::copy("tests/images/red.png", &path).unwrap();
            let session = Session::open(path).unwrap();
            assert_eq!(
                crate::loading::load(session.current(), 8192)
                    .unwrap()
                    .dimensions(),
                (4, 4)
            );
            assert_eq!(
                crate::loading::display_dimensions(
                    session.current(),
                    &crate::memory::Budget::new(crate::loading::BUDGET)
                ),
                Some([4., 4.])
            );
        }
    }

    #[test]
    fn older_saved_inputs_keep_skipping_hidden_descendants() {
        let dir = Directory::new(&["visible.png", ".hidden.png"]);
        let paths: OpenPaths = serde_json::from_value(serde_json::json!({
            "first":dir.0, "remaining":[], "depth":"Recursive", "sort":null, "gallery":true
        }))
        .unwrap();
        let session = paths.open(&Default::default()).unwrap();
        assert_eq!(session.len(), 1);
        assert_eq!(session.current(), dir.0.join("visible.png"));
    }

    #[test]
    fn folder_browsing_skips_appledouble_names_but_keeps_explicit_files_and_hidden_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("._album")).unwrap();
        for name in ["._photo.jpg", "._album/._entry", "._album/.hidden.png"] {
            fs::copy("tests/images/red.png", root.join(name)).unwrap();
        }
        let explicit = root.join("._photo.jpg");
        let session = OpenPaths::new(
            explicit.clone(),
            vec![root.into()],
            FolderOptions {
                depth: Depth::Recursive,
                include_hidden: true,
            },
        )
        .open(&Default::default())
        .unwrap();
        assert_eq!(session.len(), 2);
        assert_eq!(session.image(0), explicit);
        assert_eq!(session.image(1), root.join("._album/.hidden.png"));
    }

    #[test]
    fn include_hidden_respects_each_root_depth_and_image_headers() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join(".cache/.nested")).unwrap();
        fs::write(root.join(".broken.png"), []).unwrap();
        fs::write(root.join(".other"), b"plain text").unwrap();
        for name in [".entry", ".cache/.entry", ".cache/.nested/image"] {
            fs::copy("tests/images/red.png", root.join(name)).unwrap();
        }
        std::os::unix::fs::symlink(root, root.join(".loop")).unwrap();
        for (depth, count) in [
            (Depth::Limited(0), 0),
            (Depth::Shallow, 2),
            (Depth::Limited(2), 3),
            (Depth::Recursive, 4),
        ] {
            let session = OpenPaths::new(
                root.into(),
                vec![root.join(".entry"), root.into()],
                FolderOptions {
                    depth,
                    include_hidden: true,
                },
            )
            .open(&Default::default())
            .unwrap();
            assert_eq!(session.len(), count * 2 + 1);
            assert_eq!(session.image(count), root.join(".entry"));
            for index in 0..count {
                assert_ne!(session.image(index), root.join(".other"));
                assert_eq!(session.image(index), session.image(index + count + 1));
            }
        }
    }

    #[cfg(not(heic_decoder))]
    #[test]
    fn disabled_heic_is_skipped_in_directories_even_when_renamed() {
        let dir = Directory::new(&["a.HEIF", "b.HeIc", "photo.png"]);
        fs::copy("tests/heic/split.heic", dir.0.join("c.data")).unwrap();
        let session = dir.by_name();
        assert_eq!(session.len(), 1);
        assert_eq!(session.current(), dir.0.join("photo.png"));
    }

    #[cfg(not(heic_decoder))]
    #[test]
    fn disabled_heic_extensions_group_disguised_pngs_under_other() {
        let dir = Directory::new(&["normal.png"]);
        for name in ["photo.HEIC", "photo.heif"] {
            fs::copy("tests/images/red.png", dir.0.join(name)).unwrap();
        }
        let mut session = dir.by_name();
        assert_eq!(session.len(), 3);
        session.set_filter(Filter {
            types: vec![FileType::Other],
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        assert_eq!(session.matches().len(), 2);
    }

    #[cfg(not(heic_decoder))]
    #[test]
    fn disabled_heic_explicit_selection_keeps_errors_and_other_files() {
        let dir = Directory::new(&[]);
        let renamed = dir.0.join("photo.jpg");
        fs::copy("tests/heic/split.heic", &renamed).unwrap();
        let mut session = OpenPaths::new(
            "tests/heic/split.heic".into(),
            vec![renamed, "tests/images/red.png".into()],
            Depth::Shallow,
        )
        .open(&false.into())
        .unwrap();
        for _ in 0..2 {
            let path = session.current();
            assert_eq!(
                crate::loading::load(path, 8192).unwrap_err().reason,
                "HEIC support is disabled in this build. Install a build with HEIC enabled."
            );
            let budget = crate::memory::Budget::new(crate::loading::BUDGET);
            assert_eq!(crate::loading::display_dimensions(path, &budget), None);
            assert_eq!(
                crate::loading::load_thumbnail(path, 128, 8192, &budget, &false.into())
                    .err()
                    .unwrap()
                    .reason,
                "HEIC support is disabled in this build. Install a build with HEIC enabled."
            );
            assert!(session.navigate(Key::ArrowRight));
        }
        assert!(crate::loading::load(session.current(), 8192).is_ok());
    }

    #[test]
    fn discovers_images_by_content_and_skips_hidden_files() {
        let dir = Directory::new(&["a.txt"]);
        for name in [".hidden", "--help"] {
            fs::copy("tests/images/red.png", dir.0.join(name)).unwrap();
        }
        fs::copy("tests/heic/split.heic", dir.0.join("b.data")).unwrap();
        let mut session = dir.by_name();
        assert_eq!(session.current(), dir.0.join("--help"));
        if !cfg!(heic_decoder) {
            assert_eq!(session.len(), 1);
            return;
        }
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), dir.0.join("b.data"));
        assert_eq!(
            crate::loading::load(session.current(), 8192)
                .unwrap()
                .dimensions(),
            (96, 64)
        );
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), dir.0.join("--help"));
    }

    #[test]
    fn opens_first_visible_supported_file_in_natural_order() {
        let dir = Directory::new(&[".hidden.png", "a.txt", "photo10.png", "photo2.JPG"]);
        fs::create_dir(dir.0.join("album.png")).unwrap();
        fs::write(dir.0.join("album.png/a.png"), []).unwrap();
        let session = dir.by_name();
        assert_eq!(session.current(), dir.0.join("photo2.JPG"));
    }
    #[cfg(heic_decoder)]
    #[test]
    fn heic_drops_and_directories_keep_corrupt_entries_navigable() {
        let dir = Directory::new(&["a.HEIF", "b.HeIc"]);
        let file = dir.0.join("b.HeIc");
        fs::copy("tests/heic/split.heic", &file).unwrap();
        let mut session = dir.by_name();
        assert_eq!(session.current(), dir.0.join("a.HEIF"));
        assert!(crate::loading::load(session.current(), 8192).is_err());
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), file);
        let mut session = Ok(Some(session));
        assert!(replace_from_drop(&mut session, &[dropped(file)]));
        let mut single = session.unwrap().unwrap();
        assert!(!single.navigate(Key::ArrowRight));
        assert_eq!(
            crate::loading::load(single.current(), 8192)
                .unwrap()
                .dimensions(),
            (96, 64)
        );
    }

    #[test]
    fn empty_directory_reports_a_reason() {
        let dir = Directory::new(&["ignore.txt"]);
        let error = Session::open(dir.0.clone()).err().unwrap();
        assert_eq!(error.reason, "No supported images in directory");
    }
    #[test]
    fn all_corrupt_images_remain_navigable_and_wrap_both_ways() {
        let dir = Directory::new(&["img12.jpg", "img1.jpg", "img2.png"]);
        let mut session = dir.by_name();
        assert!(!session.navigate(Key::Space));
        assert!(!session.navigate(Key::Backspace));
        for (key, name) in [
            (Key::ArrowLeft, "img12.jpg"),
            (Key::Enter, "img1.jpg"),
            (Key::ArrowRight, "img2.png"),
            (Key::ArrowLeft, "img1.jpg"),
        ] {
            assert!(session.navigate(key));
            assert_eq!(session.current(), dir.0.join(name));
            assert!(crate::loading::load(session.current(), 8192).is_err());
        }
    }
    #[test]
    fn explicit_hidden_file_ignores_neighbors_and_one_image_directory_stays_put() {
        let dir = Directory::new(&[".private.png", "photo.png"]);
        let hidden = dir.0.join(".private.png");
        for (path, expected) in [
            (hidden.clone(), hidden),
            (dir.0.clone(), dir.0.join("photo.png")),
        ] {
            let mut session = Session::open(path).unwrap();
            assert!(!session.navigate(Key::Enter));
            assert!(!session.navigate(Key::ArrowLeft));
            assert_eq!(session.current(), expected);
        }
    }
    #[test]
    fn navigation_keeps_the_chosen_mode_but_discards_temporary_zoom() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        let show = |s: &mut Session, image| s.view.update(image, window, 2., &[]);
        let portrait = vec2(20., 40.);
        let landscape = vec2(40., 20.);
        session.view.actual_size();
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(
            show(&mut session, portrait),
            Rect::from_center_size(window.center(), vec2(10., 20.))
        );
        session
            .view
            .update(portrait, window, 2., &[Event::Zoom(2.)]);
        assert!(session.navigate(Key::ArrowLeft));
        assert_eq!(show(&mut session, landscape).size(), vec2(20., 10.));
        session.view.fit_to_window();
        assert!(session.navigate(Key::Enter));
        assert_eq!(show(&mut session, portrait).size(), vec2(50., 100.));
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(show(&mut session, landscape).size(), vec2(100., 50.));
    }

    #[test]
    fn changing_images_resets_zoom_and_pan() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        let image = vec2(200., 200.);
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        let target = session.view.update(
            image,
            window,
            1.,
            &[Event::PointerMoved(pos2(25., 25.)), Event::Zoom(2.)],
        );
        assert_ne!(target.center(), window.center());
        assert!(session.navigate(Key::Enter));
        assert_eq!(session.view.update(image, window, 1., &[]), window);
    }

    #[test]
    fn dropping_a_directory_enables_navigation_and_a_file_restores_single_image_mode() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let file = dir.0.join("b.png");
        let mut session = Ok(None);
        assert!(replace_from_drop(&mut session, &[dropped(dir.0.clone())]));
        let directory = session.as_mut().unwrap().as_mut().unwrap();
        let first = fs::read_dir(&dir.0)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(directory.current(), first);
        assert!(directory.navigate(Key::Enter));

        let image = vec2(200., 200.);
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        directory.view.actual_size();
        let zoomed = directory.view.update(
            image,
            window,
            1.,
            &[Event::PointerMoved(pos2(25., 25.)), Event::Zoom(2.)],
        );
        assert_ne!(zoomed.center(), window.center());
        assert!(replace_from_drop(&mut session, &[dropped(file.clone())]));
        let mut single = session.unwrap().unwrap();
        assert_eq!(single.current(), file);
        assert!(!single.navigate(Key::Enter));
        assert_eq!(single.view.update(image, window, 1., &[]), window);
    }

    #[test]
    fn dropping_a_mixed_selection_replaces_the_view_and_preserves_occurrences() {
        use egui::{Event, Rect, pos2, vec2};

        let dir = Directory::new(&["favorite image.png", "neighbor.png"]);
        let favorite = dir.0.join("favorite image.png");
        let cats = dir.0.join("cats");
        let dogs = dir.0.join("dogs");
        let empty = dir.0.join("empty");
        fs::create_dir_all(cats.join("nested")).unwrap();
        fs::create_dir(&dogs).unwrap();
        fs::create_dir(&empty).unwrap();
        for path in [
            cats.join("cat10.png"),
            cats.join("cat2.png"),
            cats.join("nested/skip.png"),
            dogs.join("dog.png"),
        ] {
            fs::write(path, b"bad").unwrap();
        }

        let mut original = Session::open(dir.0.clone()).unwrap();
        let image = vec2(200., 200.);
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        assert_ne!(
            original.view.update(image, window, 1., &[Event::Zoom(2.)]),
            window
        );
        let old_order = original.order_id;
        let mut session = Ok(Some(original));
        let files = [
            dropped(cats.clone()),
            dropped(favorite.clone()),
            dropped(empty),
            dropped(dogs.clone()),
            dropped(favorite.clone()),
        ];
        assert!(replace_from_drop(&mut session, &files));
        let mut selected = session.unwrap().unwrap();
        assert_ne!(selected.order_id, old_order);
        assert_eq!(selected.view.update(image, window, 1., &[]), window);
        let mut files = fs::read_dir(&cats)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.is_file());
        let first = files.next().unwrap();
        let second = files.next().unwrap();
        assert_eq!(selected.current(), first);
        assert_eq!(
            selected.neighbors(10, 10),
            [second.clone(), favorite.clone(), dogs.join("dog.png")]
        );
        for (key, path) in [
            (Key::ArrowLeft, favorite.clone()),
            (Key::Enter, first.clone()),
            (Key::ArrowRight, second),
            (Key::ArrowRight, favorite.clone()),
            (Key::ArrowRight, dogs.join("dog.png")),
            (Key::ArrowRight, favorite),
            (Key::ArrowRight, first),
        ] {
            assert!(selected.navigate(key));
            assert_eq!(selected.current(), path);
        }
    }

    #[test]
    fn mixed_selection_keeps_missing_and_corrupt_files_and_skips_empty_directories() {
        let dir = Directory::new(&["corrupt.png", "valid.png"]);
        let empty = dir.0.join("empty");
        let also_empty = dir.0.join("also empty");
        let missing = dir.0.join("unavailable mount");
        let corrupt = dir.0.join("corrupt.png");
        let valid = dir.0.join("valid.png");
        fs::create_dir(&empty).unwrap();
        fs::create_dir(&also_empty).unwrap();
        fs::copy("tests/images/red.png", &valid).unwrap();

        let error = OpenPaths::new(empty.clone(), vec![also_empty], Depth::Shallow)
            .open(&AtomicBool::new(false))
            .err()
            .unwrap();
        assert_eq!(error.reason, "No supported images in directory");

        let mut session = OpenPaths::new(
            empty,
            vec![missing.clone(), corrupt.clone(), valid.clone()],
            Depth::Shallow,
        )
        .open(&AtomicBool::new(false))
        .unwrap();
        assert_eq!(session.current(), missing);
        assert_eq!(
            crate::loading::load(session.current(), 8192)
                .unwrap_err()
                .reason,
            "File not found"
        );
        assert!(session.navigate(Key::Enter));
        assert_eq!(session.current(), corrupt);
        assert!(crate::loading::load(session.current(), 8192).is_err());
        assert!(session.navigate(Key::Enter));
        assert_eq!(session.current(), valid);
        assert!(crate::loading::load(session.current(), 8192).is_ok());
    }

    #[test]
    fn recursive_selection_expands_each_root_in_place_and_keeps_explicit_files() {
        let dir = Directory::new(&[]);
        let a = dir.0.join("a");
        let b = dir.0.join("b");
        let empty = dir.0.join("empty");
        for folder in [&a, &b, &empty] {
            fs::create_dir(folder).unwrap();
        }
        let nested = a.join("2");
        fs::create_dir(&nested).unwrap();
        let explicit = dir.0.join(".explicit.png");
        let a_nested = nested.join("3.png");
        let a_shallow = a.join("10.png");
        let b_image = b.join("1.png");
        for image in [&a_nested, &a_shallow, &b_image, &explicit] {
            fs::copy("tests/images/red.png", image).unwrap();
        }

        let paths = OpenPaths::new(
            a.clone(),
            vec![explicit.clone(), empty, b, explicit.clone()],
            Depth::Recursive,
        );
        let mut session = paths.open(&AtomicBool::new(false)).unwrap();
        let (first, second) = if fs::read_dir(&a).unwrap().next().unwrap().unwrap().path() == nested
        {
            (&a_nested, &a_shallow)
        } else {
            (&a_shallow, &a_nested)
        };
        for path in [first, second, &explicit, &b_image, &explicit, first] {
            assert_eq!(session.current(), path);
            assert!(session.navigate(Key::ArrowRight));
        }

        let mut shallow = Session::open(a).unwrap();
        assert_eq!(shallow.current(), a_shallow);
        assert!(!shallow.navigate(Key::ArrowRight));
        let mut one_image = OpenPaths::new(explicit.clone(), vec![], Depth::Recursive)
            .open(&AtomicBool::new(false))
            .unwrap();
        assert_eq!(one_image.current(), explicit);
        assert!(!one_image.navigate(Key::ArrowRight));
    }

    #[test]
    fn recursive_selection_reports_empty_when_no_eligible_images_are_found() {
        let dir = Directory::new(&[]);
        let nested = dir.0.join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("notes.txt"), "not an image").unwrap();
        fs::copy("tests/images/red.png", nested.join(".hidden.png")).unwrap();

        let result =
            OpenPaths::new(dir.0.clone(), vec![], Depth::Recursive).open(&AtomicBool::new(false));
        assert_eq!(
            result.err().unwrap().reason,
            "No supported images in directory"
        );
    }

    #[test]
    #[ignore = "local 800,000-name progress benchmark, run in release mode"]
    fn measure_name_progress() {
        use std::time::{Duration, Instant};
        const COUNT: usize = 800_000;
        let mut session = Session::synthetic_paths((0..COUNT).map(|id| {
            let n = id * 479_927 % COUNT;
            PathBuf::from(format!(
                "album{}/scan{}-img{}.png",
                n / 3200,
                n % 731,
                n / 731
            ))
        }));
        let ctx = egui::Context::default();
        let workers = SortWorkers::new(|_| panic!("Name requested a date read"));
        let start = Instant::now();
        session.request_sort(Sort::Name);
        let mut previous = (0, 0);
        let mut last = None;
        let mut longest = Duration::ZERO;
        while !session.update_sort(&ctx, false, &workers) {
            let elapsed = start.elapsed();
            assert!(elapsed < Duration::from_secs(120));
            if elapsed >= Duration::from_millis(150) {
                let input = egui::RawInput {
                    time: Some(elapsed.as_secs_f64()),
                    ..Default::default()
                };
                ctx.test_pass(input, |ctx| {
                    let (stage, done, total) = match session.sort_progress(ctx) {
                        Some(SortProgress::SortingNames(done, total)) => (0, done, total),
                        Some(SortProgress::Merging(done, total)) => (1, done, total),
                        Some(SortProgress::Sorting) => return,
                        _ => panic!("unexpected sort cue"),
                    };
                    assert_eq!(total, COUNT);
                    assert!(done < total && previous <= (stage, done));
                    if previous != (stage, done) {
                        if let Some(at) = last {
                            longest = longest.max(elapsed - at);
                        } else {
                            eprintln!("first visible change at {elapsed:?}");
                        }
                        previous = (stage, done);
                        last = Some(elapsed);
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        eprintln!("longest gap {longest:?}, total {:?}", start.elapsed());
        assert!(last.is_some());
        assert_eq!(session.len(), COUNT);
        assert!(session.sort_progress(&ctx).is_none());
        assert_eq!(session.image(0), Path::new("album0/scan0-img0.png"));
    }

    #[test]
    fn sorting_progress_excludes_directory_errors_on_both_sides_of_the_published_prefix() {
        let missing = Path::new("unreadable");
        let error = || {
            (
                missing.to_owned(),
                Some(LoadError::new(missing, "Could not read directory")),
            )
        };
        let mut session = SelectionEntries {
            items: vec![
                error(),
                ("one.png".into(), None),
                error(),
                ("two.png".into(), None),
            ],
            sort: Sort::Name,
            ..Default::default()
        }
        .into_session()
        .unwrap();
        assert_eq!(session.discovered_len(), 2);
        assert!(session.current_open_error().is_some());
        let ctx = egui::Context::default();
        let mut gallery = crate::gallery::Gallery::new(None, crate::memory::Budget::new(32 << 20));
        gallery.visible = true;
        let frame = ctx.test_pass(Default::default(), |ctx| {
            gallery.draw(ctx, false, &mut session, false, false, false)
        });
        assert!(
            frame.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Sorting… 0 / 2")
            )
        );
    }

    #[test]
    fn unreadable_directory_keeps_its_position_and_has_a_directory_error() {
        use std::os::unix::fs::PermissionsExt;

        let dir = Directory::new(&["next.png"]);
        let blocked = dir.0.join("unreadable");
        fs::create_dir(&blocked).unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
        let next = dir.0.join("next.png");
        let result = OpenPaths::new(blocked.clone(), vec![next.clone()], Depth::Shallow)
            .open(&AtomicBool::new(false));
        let can_read = fs::read_dir(&blocked).is_ok();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700)).unwrap();
        let mut session = result.unwrap();
        if can_read {
            // Privileged runs can read the empty directory despite its mode.
            assert_eq!(session.current(), next);
            return;
        }
        assert_eq!(session.current(), blocked);
        assert!(session.drag_file(0).is_none());
        assert_eq!(session.drag_file(1), Some(next.as_path()));
        assert_eq!(
            session.current_open_error().unwrap().reason,
            "Could not read directory"
        );
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), next);
        assert!(session.neighbors(10, 10).is_empty());
    }

    #[test]
    fn returning_restores_a_turn_only_in_the_original_session() {
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        session.turn(Turn::Right);
        let turned = session.rotation();
        assert_ne!(turned, Rotation::default());
        assert!(session.navigate(Key::Enter));
        assert_eq!(session.rotation(), Rotation::default());
        session.turn(Turn::Left);
        assert!(session.navigate(Key::ArrowLeft));
        assert_eq!(session.rotation(), turned);
        assert_eq!(
            Session::open(dir.0.clone()).unwrap().rotation(),
            Rotation::default()
        );
        let mut session = Ok(Some(session));
        assert!(replace_from_drop(&mut session, &[dropped(dir.0.clone())]));
        assert_eq!(session.unwrap().unwrap().rotation(), Rotation::default());
    }
    #[test]
    fn turning_refits_or_preserves_actual_size_and_manual_pan_at_the_center() {
        use egui::{Event, Rect, pos2, vec2};
        let window = Rect::from_min_size(pos2(0., 0.), vec2(400., 300.));
        let mut session = Session::open("image.png".into()).unwrap();
        let display = |s: &mut Session, events: &[Event]| {
            s.view
                .update(s.rotation().size(vec2(800., 400.)), window, 1., events)
        };
        session.turn(Turn::Right);
        assert_eq!(display(&mut session, &[]).size(), vec2(150., 300.));
        session.view.actual_size();
        session.turn(Turn::Left);
        assert_eq!(display(&mut session, &[]).size(), vec2(800., 400.));
        let before = display(
            &mut session,
            &[
                Event::Zoom(2.),
                Event::PointerButton {
                    pos: window.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                Event::PointerMoved(pos2(220., 120.)),
            ],
        );
        assert_eq!(before.center(), pos2(220., 120.));
        session.turn(Turn::Right);
        let after = display(&mut session, &[]);
        assert_eq!(after.size(), vec2(800., 1600.));
        assert_eq!(after.center(), pos2(230., 170.));
        session.turn(Turn::Left);
        assert_eq!(display(&mut session, &[]), before);
    }
    #[test]
    fn rotation_shortcuts_respect_modifiers_and_accumulate_within_a_frame() {
        use egui::{Event, Modifiers, RawInput};
        let key = |pressed, modifiers| Event::Key {
            key: Key::R,
            pressed,
            modifiers,
            repeat: false,
            physical_key: None,
        };
        let mut right = Rotation::default();
        right.turn(Turn::Right);
        let mut left = Rotation::default();
        left.turn(Turn::Left);
        for (keys, expected) in [
            (vec![Modifiers::NONE], right),
            (vec![Modifiers::SHIFT], left),
            (vec![Modifiers::NONE, Modifiers::SHIFT], Rotation::default()),
            (vec![Modifiers::ALT], Rotation::default()),
            (vec![Modifiers::COMMAND], Rotation::default()),
        ] {
            let mut session = Session::open("image.png".into()).unwrap();
            let ctx = egui::Context::default();
            let events = keys
                .into_iter()
                .flat_map(|m| [key(true, m), key(false, m)])
                .collect();
            let _ = ctx.test_pass(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| session.handle_turns(ctx),
            );
            assert_eq!(session.rotation(), expected);
        }
    }
}

#[cfg(test)]
mod sort_tests {
    use super::*;
    use crate::test_ui::TestContext;
    use pureviewer::discovery::Sort;

    #[test]
    fn a_rewrite_updates_every_spelling_of_the_file_in_date_order() {
        use std::time::{Duration, Instant, UNIX_EPOCH};
        let dir = tempfile::tempdir_in(".").unwrap();
        let absolute = dir.path().join("photo.png");
        let cwd = std::env::current_dir().unwrap();
        let relative = absolute.strip_prefix(&cwd).unwrap().to_owned();
        let root = Path::new(".").join(relative.parent().unwrap());
        let watched = root.join("photo.png");
        std::fs::write(&absolute, []).unwrap();
        let paths = OpenPaths::new(
            root,
            vec!["other.png".into(), relative.clone(), absolute.clone()],
            Depth::Shallow,
        );
        let mut roots = None;
        let mut s = paths
            .discover(&Default::default(), None, None, |progress| {
                if let DiscoveryProgress::Watch(folders) = progress {
                    roots = Some(folders);
                }
            })
            .unwrap()
            .unwrap();
        s.enable_roots(roots.unwrap());
        s.select(3);
        let selected = s.current_occurrence();
        let saved = Arc::new(AtomicBool::new(false));
        let updated = saved.clone();
        let workers = SortWorkers::new(move |path| {
            let time = if path.ends_with("other.png") {
                2
            } else if updated.load(Ordering::Relaxed) {
                3
            } else {
                1
            };
            Some(UNIX_EPOCH + Duration::from_secs(time))
        });
        let ctx = egui::Context::default();
        let wait = |s: &mut Session| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !s.update_sort(&ctx, false, &workers) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        s.request_sort(Sort::Newest);
        wait(&mut s);
        assert_eq!(s.image(0), Path::new("other.png"));
        saved.store(true, Ordering::Relaxed);
        s.arrive_all(&watched);
        wait(&mut s);
        assert_eq!(s.image(0).as_os_str(), watched.as_os_str());
        assert_eq!(s.image(1).as_os_str(), relative.as_os_str());
        assert_eq!(s.image(2).as_os_str(), absolute.as_os_str());
        assert_eq!(s.current_occurrence(), selected);
        assert_eq!(s.index(), 2);
        assert_eq!(s.len(), 4);
    }

    #[test]
    fn late_folder_ties_keep_argument_order_across_global_sorts_and_shuffle() {
        use std::time::{Duration, Instant, UNIX_EPOCH};
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let a = first.join("same.png");
        let b = second.join("same.png");
        std::fs::write(&b, []).unwrap();
        std::fs::File::open(&b)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        for sort in [Sort::Name, Sort::Folder, Sort::Newest, Sort::Oldest] {
            let paths = OpenPaths::new(
                first.clone(),
                vec![second.clone(), first.clone(), a.clone()],
                Depth::Shallow,
            )
            .sorted(Some(sort));
            let mut roots = None;
            let mut s = paths
                .discover(&Default::default(), None, None, |progress| {
                    if let DiscoveryProgress::Watch(folders) = progress {
                        roots = Some(folders);
                    }
                })
                .unwrap()
                .unwrap();
            s.enable_roots(roots.unwrap());
            let selected = s.current_occurrence();
            s.arrive_all(&a);
            s.arrive_all(&a);
            let ctx = egui::Context::default();
            let workers = SortWorkers::new(|_| Some(UNIX_EPOCH));
            let deadline = Instant::now() + Duration::from_secs(2);
            while s.len() != 4 {
                s.update_sort(&ctx, false, &workers);
                assert!(Instant::now() < deadline, "stalled {sort:?} image view");
                std::thread::sleep(Duration::from_millis(1));
            }
            let ids = |s: &Session| (0..s.len()).map(|i| s.occurrence(i).1).collect::<Vec<_>>();
            if sort == Sort::Folder {
                assert_eq!(ids(&s), [2, 3, 1, 0]);
            } else {
                assert_eq!(ids(&s), [2, 0, 3, 1]);
            }
            assert_eq!(s.current_occurrence(), selected);
            settle(&mut s, Sort::Shuffle);
            let before = ids(&s);
            let deadline = Instant::now() + Duration::from_secs(2);
            while !s.accepts_arrivals() {
                assert!(Instant::now() < deadline, "arrivals stalled after shuffle");
                std::thread::yield_now();
            }
            s.arrive_all(&second.join("extra.png"));
            assert_eq!(&ids(&s)[..4], &before);
            settle(&mut s, Sort::Original);
            assert_eq!(ids(&s), [2, 0, 4, 3, 1]);
            assert_eq!(s.current_occurrence(), selected);
        }
    }
    #[test]
    fn global_name_order_is_natural_stable_and_restores_the_selected_duplicate() {
        let paths = ["z/2.png", "b/10.png", "a/2.png", "z/2.png"].map(PathBuf::from);
        let mut session = OpenPaths::new(paths[0].clone(), paths[1..].to_vec(), Depth::Shallow)
            .sorted(Some(Sort::Name))
            .open(&Default::default())
            .unwrap();
        assert_eq!(session.current(), paths[0]);
        session.select(1);
        assert_eq!(session.current(), paths[2]);
        session.select(2);
        let duplicate = session.current_occurrence();
        assert_eq!(session.position_of(duplicate), Some(2));
        assert_eq!(session.current(), paths[3]);
        assert_eq!(session.neighbors(0, 1), vec![paths[1].clone()]);
        settle(&mut session, Sort::Original);
        assert_eq!(session.position_of(duplicate), Some(3));
        assert_eq!(session.index(), 3);
        assert_eq!(session.current(), paths[3]);
        assert_eq!(session.neighbors(1, 0), vec![paths[2].clone()]);
    }

    #[test]
    fn modification_times_keep_equal_and_unavailable_keys_in_source_order() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["missing", "old", "new", "gone", "same"].map(|name| dir.path().join(name));
        for (index, seconds) in [(1, 1000), (2, 2000), (4, 1000)] {
            std::fs::File::create(&paths[index])
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
                .unwrap();
        }
        for (sort, expected) in [
            (Sort::Newest, [2, 1, 4, 0, 3]),
            (Sort::Oldest, [1, 4, 2, 0, 3]),
        ] {
            let session = OpenPaths::new(paths[0].clone(), paths[1..].to_vec(), Depth::Shallow)
                .sorted(Some(sort))
                .open(&Default::default())
                .unwrap();
            for (index, original) in expected.into_iter().enumerate() {
                assert_eq!(session.image(index), paths[original]);
            }
        }
    }

    #[test]
    fn newest_publishes_before_eof_then_extends_without_rereading_or_losing_duplicates() {
        use std::{
            sync::atomic::AtomicUsize,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let reads = calls.clone();
        let workers = SortWorkers::new(move |path| {
            reads.fetch_add(1, Ordering::Relaxed);
            match path.to_str().unwrap() {
                "early" => Some(UNIX_EPOCH),
                "late" => Some(UNIX_EPOCH + Duration::from_secs(60)),
                _ => None,
            }
        });
        let entries = |paths: &[&str]| SelectionEntries {
            items: paths
                .iter()
                .map(|name| (PathBuf::from(name), None))
                .collect(),
            ..Default::default()
        };
        let mut session = entries(&["missing", "early", "early"])
            .into_session()
            .unwrap();
        session.select(2);
        let selected = session.current_occurrence();
        session.request_sort(Sort::Newest);
        let wait = |session: &mut Session, discovering| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !session.update_sort(&ctx, discovering, &workers) {
                assert!(Instant::now() < deadline, "sorted results stalled");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        wait(&mut session, true);
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.index(), 1);
        session.append(entries(&["late", "missing", "early"]));
        assert_eq!(session.len(), 3);
        assert_eq!(session.position_of((session.session_id, 3)), None);
        wait(&mut session, false);
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.index(), 2);
        assert_eq!(
            (0..session.len())
                .map(|i| session.occurrence(i).1)
                .collect::<Vec<_>>(),
            [3, 1, 2, 5, 0, 4]
        );
        assert_eq!(calls.load(Ordering::Relaxed), 6);
        settle(&mut session, Sort::Original);
        assert_eq!(
            (0..session.len())
                .map(|i| session.occurrence(i).1)
                .collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn switching_tabs_keeps_dates_between_publications_and_the_read_in_flight() {
        use std::{
            sync::{atomic::AtomicUsize, mpsc},
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let reads = calls.clone();
        let (entered, waiting) = mpsc::channel();
        let (release, stalled) = mpsc::channel();
        let stalled = Mutex::new(stalled);
        let workers = SortWorkers::new(move |_| {
            if reads.fetch_add(1, Ordering::Relaxed) == 6 {
                entered.send(()).unwrap();
                stalled
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
            Some(UNIX_EPOCH)
        });
        let mut session = Session::synthetic_paths((0..10).map(|i| format!("{i}.png").into()));
        session.enable_arrivals();
        session.request_sort(Sort::Newest);
        session.update_sort(&ctx, false, &workers);
        waiting.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(
            session.sort_progress(&ctx),
            Some(SortProgress::ReadingDates(6, 10))
        ));
        session.suspend_sort();
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !session.update_sort(&ctx, false, &workers) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(calls.load(Ordering::Relaxed), 10);
    }

    #[test]
    fn idle_live_orders_leave_capacity_for_a_third_tab() {
        use std::time::{Duration, Instant, UNIX_EPOCH};
        let ctx = egui::Context::default();
        let workers = SortWorkers::new(|_| Some(UNIX_EPOCH));
        let mut tabs = Vec::new();
        for tab in 0..3 {
            let mut session = Session::first_arrival("a.png".into(), Sort::Original);
            session.arrive("b.png".into());
            session.request_sort(Sort::Newest);
            let deadline = Instant::now() + Duration::from_secs(3);
            while !session.update_sort(&ctx, false, &workers) {
                assert!(Instant::now() < deadline, "tab {tab} stalled");
                std::thread::sleep(Duration::from_millis(1));
            }
            session.suspend_sort();
            tabs.push(session);
        }
    }

    #[test]
    fn active_tab_gets_the_next_read_when_two_background_sorts_are_stalled() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        for progressive in [true, false] {
            let ctx = egui::Context::default();
            let (entered, waiting) = mpsc::channel();
            let workers = SortWorkers::new(move |path| {
                let (release, stalled) = mpsc::channel::<()>();
                entered.send((path.to_owned(), release)).ok()?;
                let _ = stalled.recv_timeout(Duration::from_secs(5));
                Some(UNIX_EPOCH)
            });
            let start = |name: &str| {
                let mut s = Session::synthetic_paths(
                    [PathBuf::from(name), format!("next-{name}").into()].into_iter(),
                );
                if progressive {
                    s.start_progressive(Sort::Newest);
                } else {
                    s.request_sort(Sort::Oldest);
                }
                s.update_sort(&ctx, progressive, &workers);
                s
            };
            let timeout = Duration::from_secs(3);
            let mut a = start("a.png");
            let (_, first) = waiting.recv_timeout(timeout).unwrap();
            a.suspend_sort();
            let mut b = start("b.png");
            let (_, second) = waiting.recv_timeout(timeout).unwrap();
            b.suspend_sort();
            let mut active = start("c.png");
            assert!(waiting.recv_timeout(Duration::from_millis(50)).is_err());
            second.send(()).unwrap();
            let next = |active: &mut Session, expected: &str| {
                let deadline = Instant::now() + timeout;
                loop {
                    active.update_sort(&ctx, progressive, &workers);
                    if let Ok((path, release)) = waiting.try_recv() {
                        assert_eq!(path, Path::new(expected));
                        release.send(()).unwrap();
                        break;
                    }
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            next(&mut active, "c.png");
            next(&mut active, "next-c.png");
            next(&mut b, "next-b.png");
            first.send(()).unwrap();
            next(&mut a, "next-a.png");
        }
    }

    #[test]
    fn cancelled_stalled_request_does_not_let_a_hidden_sort_overtake_the_active_one() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let (entered, waiting) = mpsc::channel();
        let workers = SortWorkers::new(move |path| {
            let (release, stalled) = mpsc::channel::<()>();
            entered.send((path.to_owned(), release)).ok()?;
            let _ = stalled.recv_timeout(Duration::from_secs(5));
            Some(UNIX_EPOCH)
        });
        let start = |name: &str| {
            let mut s = Session::first_arrival(name.into(), Sort::Newest);
            s.arrive(format!("next-{name}").into());
            s.update_sort(&ctx, false, &workers);
            s
        };
        let timeout = Duration::from_secs(3);
        let mut hidden = start("hidden.png");
        let (_, background) = waiting.recv_timeout(timeout).unwrap();
        hidden.suspend_sort();
        let old = start("old.png");
        let (_, stale) = waiting.recv_timeout(timeout).unwrap();
        drop(old);
        let mut active = start("active.png");
        background.send(()).unwrap();
        let deadline = Instant::now() + timeout;
        loop {
            hidden.update_sort(&ctx, false, &workers.background());
            active.update_sort(&ctx, false, &workers);
            if let Ok((path, _)) = waiting.try_recv() {
                assert_eq!(path, Path::new("active.png"));
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        stale.send(()).unwrap();
    }

    #[test]
    fn paused_save_updates_only_its_rank_and_preserves_the_selected_occurrence() {
        use std::time::{Duration, Instant, UNIX_EPOCH};

        for sort in [Sort::Newest, Sort::Oldest] {
            let ctx = egui::Context::default();
            let finished = Arc::new(AtomicBool::new(false));
            let complete = finished.clone();
            let workers = SortWorkers::new(move |path| {
                let seconds = if path == Path::new("b.png") {
                    2
                } else if complete.load(Ordering::Relaxed) {
                    3
                } else {
                    1
                };
                Some(UNIX_EPOCH + Duration::from_secs(seconds))
            });
            let mut session = Session::first_arrival("a.png".into(), sort);
            let selected = session.current_occurrence();
            let wait = |session: &mut Session, rank| {
                let deadline = Instant::now() + Duration::from_secs(2);
                while session.len() != 2 || session.index() != rank {
                    session.update_sort(&ctx, false, &workers);
                    assert!(Instant::now() < deadline, "wrong final rank in {sort:?}");
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(session.current_occurrence(), selected);
            };
            session.arrive("b.png".into());
            let first = usize::from(sort == Sort::Newest);
            wait(&mut session, first);
            finished.store(true, Ordering::Relaxed);
            session.arrive("a.png".into());
            session.arrive("a.png".into());
            wait(&mut session, 1 - first);
        }
    }

    #[test]
    fn deleting_the_only_published_image_during_a_read_never_revives_its_occurrence() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let (entered, waiting) = mpsc::channel();
        let (release, stalled) = mpsc::channel();
        let stalled = Mutex::new(Some(stalled));
        let workers = SortWorkers::new(move |_| {
            if let Some(first) = stalled.lock().unwrap().take() {
                entered.send(()).unwrap();
                first.recv_timeout(Duration::from_secs(3)).unwrap();
            }
            Some(UNIX_EPOCH)
        });
        let mut s = Session::first_arrival("a.png".into(), Sort::Newest);
        let deleted = s.current_occurrence();
        let survivor = s.arrive("b.png".into()).occurrence;
        s.update_sort(&ctx, false, &workers);
        waiting.recv_timeout(Duration::from_secs(3)).unwrap();
        s.remove(Path::new("a.png")).unwrap();
        assert_eq!(s.current_occurrence(), survivor);
        let replacement = s.arrive("a.png".into()).occurrence;
        assert_ne!(replacement, deleted);
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while s.extending() || s.pending_since().is_some() {
            s.update_sort(&ctx, false, &workers);
            assert!(s.position_of(deleted).is_none());
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        // Both keys tie, so their order must reflect the new occurrence.
        assert_eq!(s.occurrence(0), survivor);
        assert_eq!(s.occurrence(1), replacement);
        for sort in [Sort::Shuffle, Sort::Original, Sort::Name, Sort::Oldest] {
            settle(&mut s, sort);
            assert_eq!(s.len(), 2);
            assert_eq!(s.current_occurrence(), survivor);
            assert_eq!(s.position_of(deleted), None);
            assert_eq!(s.position_of(replacement), Some(1 - s.index()));
        }
    }

    #[test]
    fn live_newest_adds_each_name_once_without_rereading_the_folder() {
        use std::{
            sync::atomic::AtomicUsize,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let reads = calls.clone();
        let workers = SortWorkers::new(move |path| {
            reads.fetch_add(1, Ordering::Relaxed);
            match path.to_str().unwrap() {
                "early.png" => Some(UNIX_EPOCH),
                "Late.PNG" => Some(UNIX_EPOCH + Duration::from_secs(60)),
                _ => None,
            }
        });
        let mut session = SelectionEntries {
            items: vec![("missing.png".into(), None), ("early.png".into(), None)],
            directory: true,
            sort: Sort::Newest,
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.enable_arrivals();
        let wait = |session: &mut Session, count| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while session.len() < count {
                session.update_sort(&ctx, false, &workers);
                assert!(Instant::now() < deadline, "sorted results stalled");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        wait(&mut session, 2);
        session.select(0);
        let selected = session.current_occurrence();
        session.arrive("early.png".into());
        session.arrive("Late.PNG".into());
        session.arrive("Late.PNG".into());
        session.arrive("late.png".into());
        wait(&mut session, 4);
        assert_eq!(session.discovered_len(), 4);
        assert_eq!(session.image(0), Path::new("Late.PNG"));
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.index(), 1);
        assert_eq!(session.image(2), Path::new("missing.png"));
        assert_eq!(session.image(3), Path::new("late.png"));
        // The repeat of early.png is a possible rewrite. Late.PNG is
        // still waiting for its first read, so its duplicate folds into it.
        assert_eq!(calls.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn holding_an_up_to_date_live_order_needs_no_repaint_timer() {
        use std::time::Duration;
        let mut session = Session::first_arrival("z.png".into(), Sort::Original);
        settle(&mut session, Sort::Name);
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        for _ in 0..3 {
            let _ = ctx.test_pass(Default::default(), |_| {});
        }
        let held_frame = |session: &mut Session| {
            let frame = ctx.test_pass(Default::default(), |ctx| {
                assert!(session.poll_order(ctx, false, &workers, true).is_none());
            });
            frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        assert_eq!(held_frame(&mut session), Duration::MAX);
        session.arrive("a.png".into());
        assert_ne!(held_frame(&mut session), Duration::MAX);
        assert_eq!(session.len(), 1);
    }

    #[test]
    fn live_shuffle_keeps_every_existing_position_then_original_appends_in_arrival_order() {
        let mut session = SelectionEntries {
            items: (0..80_000)
                .map(|i| (format!("image{i}.png").into(), None))
                .collect(),
            directory: true,
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.enable_arrivals();
        settle(&mut session, Sort::Shuffle);
        let before: Vec<_> = (0..session.len()).map(|i| session.occurrence(i)).collect();
        let order = session.order_id;
        session.arrive("new.png".into());
        session.arrive("second.png".into());
        assert_eq!(session.len(), 80_002);
        assert_eq!(session.order_id, order);
        assert!(
            before
                .iter()
                .enumerate()
                .all(|(i, &id)| session.occurrence(i) == id)
        );
        settle(&mut session, Sort::Original);
        assert_eq!(session.image(80_000), Path::new("new.png"));
        assert_eq!(session.image(80_001), Path::new("second.png"));
    }

    #[test]
    fn switching_back_during_a_hold_still_releases_the_final_sorted_batch() {
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        let paths = |names: &[&str]| SelectionEntries {
            items: names
                .iter()
                .map(|name| (PathBuf::from(name), None))
                .collect(),
            ..Default::default()
        };
        let mut session = paths(&["10.png"]).into_session().unwrap();
        session.start_progressive(Sort::Name);
        session.update_sort(&ctx, true, &workers);
        session.append(paths(&["2.png", "10.png"]));
        let current = session.current_occurrence();
        session.request_sort(Sort::Shuffle);
        session.request_sort(Sort::Name);
        assert!(session.poll_order(&ctx, false, &workers, true).is_none());
        assert_eq!(session.len(), 1);
        assert_eq!(session.discovered_len(), 3);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while session.extending() {
            session.update_sort(&ctx, false, &workers);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(session.image(0), Path::new("2.png"));
        assert_eq!(session.index(), 1);
        assert_eq!(session.current_occurrence(), current);
    }

    #[test]
    fn oldest_opens_a_sorted_pair_while_the_next_metadata_read_is_stalled() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant, UNIX_EPOCH},
        };
        let ctx = egui::Context::default();
        let (blocked, started) = mpsc::channel();
        let workers = SortWorkers::new(move |path| match path.to_str().unwrap() {
            "early" => Some(UNIX_EPOCH),
            "late" => Some(UNIX_EPOCH + Duration::from_secs(60)),
            _ => {
                let (release, wait) = mpsc::channel::<()>();
                blocked.send(release).unwrap();
                let _ = wait.recv_timeout(Duration::from_secs(5));
                None
            }
        });
        let mut session = SelectionEntries {
            items: ["late", "early", "stalled"]
                .map(|p| (p.into(), None))
                .into(),
            sort: Sort::Oldest,
            ..Default::default()
        }
        .into_session()
        .unwrap();
        assert_eq!(session.current(), Path::new("late"));
        session.update_sort(&ctx, true, &workers);
        let release = started.recv_timeout(Duration::from_secs(3)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while session.len() < 2 {
            session.update_sort(&ctx, true, &workers);
            assert!(
                Instant::now() < deadline,
                "the stalled read hid usable images"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(session.image(0), Path::new("early"));
        assert_eq!(session.current(), Path::new("late"));
        session.request_sort(Sort::Original);
        assert!(session.update_sort(&ctx, true, &workers));
        assert_eq!(session.len(), 3);
        assert_eq!(session.index(), 0);
        release.send(()).unwrap();
    }

    #[test]
    fn switching_from_original_applies_even_when_more_paths_arrive_before_every_poll() {
        use std::time::{Duration, Instant};
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        let paths = |names: &[&str]| SelectionEntries {
            items: names
                .iter()
                .map(|name| (PathBuf::from(name), None))
                .collect(),
            ..Default::default()
        };
        let mut session = paths(&["z", "a"]).into_session().unwrap();
        let selected = session.current_occurrence();
        session.request_sort(Sort::Name);
        assert!(!session.update_sort(&ctx, true, &workers));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            std::thread::sleep(Duration::from_millis(1));
            session.append(paths(&["b"]));
            if session.update_sort(&ctx, true, &workers) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "a continuous producer starved the sort"
            );
        }
        assert_eq!(session.image(0), Path::new("a"));
        assert_eq!(session.current_occurrence(), selected);
        assert_eq!(session.index(), session.len() - 1);
        session.request_sort(Sort::Original);
        assert!(session.update_sort(&ctx, true, &workers));
        assert_eq!(session.index(), 0);
        assert_eq!(session.len(), session.discovered_len());
        for sort in [Sort::Newest, Sort::Oldest] {
            let count = session.len();
            session.request_sort(sort);
            session.append(paths(&["late"]));
            assert_eq!(session.len(), count);
            session.request_sort(Sort::Original);
            assert_eq!(session.len(), count + 1);
            assert_eq!(session.image(count), Path::new("late"));
        }
        session.request_sort(Sort::Shuffle);
        session.append(paths(&["last"]));
        assert!(!session.update_sort(&ctx, true, &workers));
        assert_eq!(session.len(), session.discovered_len());
        assert_eq!(session.image(session.len() - 1), Path::new("last"));
    }

    fn settle(session: &mut Session, sort: Sort) {
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        session.request_sort(sort);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !session.update_sort(&ctx, false, &workers) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn bulk_refresh_keeps_the_selected_repeat_and_search_across_orders() {
        let root = Path::new("album");
        let roots = Arc::new([(0, root.into()), (1, root.into()), (2, root.into())].into());
        let anchor = root.join("keep.png");
        let mut session = Session::from_empty(anchor.clone(), Sort::Original, roots).unwrap();
        let initial: Vec<_> = (0..3).map(|i| session.occurrence(i)).collect();
        session.select(1);
        session.set_filter(Filter {
            text: "keep".into(),
            ..Default::default()
        });
        session.advance_search();
        for i in 0..1024 {
            session.arrive_all(&root.join(format!("{i}.png")));
        }
        let retired = session.occurrence(1);
        for i in (0..1024).rev() {
            for _ in 0..3 {
                session.remove(&root.join(format!("{i}.png"))).unwrap();
            }
            if i % 128 == 0 {
                session.arrive_all(&root.join(format!("keep{i}.png")));
            }
        }
        session.arrive_all(&root.join("other.png"));
        for sort in [Sort::Original, Sort::Shuffle, Sort::Name, Sort::Original] {
            if sort != session.sort() {
                settle(&mut session, sort);
            }
            while session.searching() {
                session.advance_search();
            }
            assert_eq!(session.len(), 30);
            assert_eq!(session.current_occurrence(), initial[1]);
            assert_eq!(session.position_of(retired), None);
            assert_eq!(session.matches().len(), 27);
            for i in 0..27 {
                let index = session.matches().session_index(i);
                assert_ne!(session.image(index), root.join("other.png"));
                assert_eq!(
                    session.match_position_of(session.occurrence(index)),
                    Some(i)
                );
            }
            if sort == Sort::Original {
                for (j, &id) in initial.iter().enumerate() {
                    assert_eq!(session.occurrence(10 * j), id);
                    assert_eq!(session.image(10 * j + 1), root.join("keep896.png"));
                    assert_eq!(session.image(10 * j + 8), root.join("keep0.png"));
                }
            }
            let rank = session.match_position_of(initial[1]).unwrap();
            let next = session.occurrence(session.matches().session_index((rank + 1) % 27));
            assert!(super::search_tests::navigate(
                &mut session,
                Some(Key::ArrowRight)
            ));
            assert_eq!(session.current_occurrence(), next);
            assert!(super::search_tests::navigate(
                &mut session,
                Some(Key::ArrowLeft)
            ));
            assert_eq!(session.current_occurrence(), initial[1]);
        }
    }

    #[test]
    fn max_depth_restarts_for_hidden_repeated_overlapping_and_aliased_roots() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".root");
        let album = root.join("album");
        let alias = root.join("alias");
        fs::create_dir_all(&album).unwrap();
        std::os::unix::fs::symlink(&album, &alias).unwrap();
        std::os::unix::fs::symlink(&root, album.join("loop")).unwrap();
        let direct = root.join("10.png");
        let nested = album.join("2.png");
        let explicit = root.join(".explicit.png");
        let missing = root.join("missing.png");
        for file in [&direct, &nested, &explicit] {
            fs::copy("tests/images/red.png", file).unwrap();
        }
        let open = |limit| {
            OpenPaths::new(
                root.clone(),
                vec![
                    explicit.clone(),
                    album.clone(),
                    root.clone(),
                    alias.clone(),
                    missing.clone(),
                    explicit.clone(),
                ],
                Depth::Limited(limit),
            )
            .open(&Default::default())
            .unwrap()
        };
        let zero = open(0);
        assert_eq!(zero.len(), 3);
        assert_eq!(zero.image(0), explicit);
        assert_eq!(zero.image(1), missing);
        assert_eq!(zero.image(2), explicit);
        let mut one = open(1);
        let aliased = alias.join("2.png");
        let expected = [
            &direct, &explicit, &nested, &direct, &aliased, &missing, &explicit,
        ];
        assert_eq!(one.len(), expected.len());
        for (index, image) in expected.iter().enumerate() {
            assert_eq!(one.image(index), *image);
        }
        one.select(3);
        let selected = one.current_occurrence();
        fs::remove_file(&direct).unwrap();
        settle(&mut one, Sort::Name);
        assert_eq!(one.current_occurrence(), selected);
        settle(&mut one, Sort::Original);
        assert_eq!(one.index(), 3);
        assert_eq!(one.current(), direct);
        let empty = OpenPaths::new(root, vec![], Depth::Limited(0)).open(&Default::default());
        assert_eq!(
            empty.err().unwrap().reason,
            "No supported images in directory"
        );
    }

    #[test]
    fn folder_order_groups_relative_and_absolute_files_with_the_same_parent() {
        let cwd = std::env::current_dir().unwrap();
        let paths = [
            PathBuf::from("./pages/10.png"),
            cwd.join("pages/2.png"),
            PathBuf::from("pages/1.png"),
        ];
        let session = OpenPaths::new(paths[0].clone(), paths[1..].to_vec(), Depth::Shallow)
            .sorted(Some(Sort::Folder))
            .open(&Default::default())
            .unwrap();
        for (index, source) in [2, 1, 0].into_iter().enumerate() {
            assert_eq!(session.image(index), paths[source]);
        }
    }

    #[test]
    fn folder_order_resolves_leading_parents_and_preserves_input_spelling() {
        let cwd = std::env::current_dir().unwrap();
        let name = cwd.file_name().unwrap();
        let grandparent = cwd.ancestors().nth(2).unwrap_or(Path::new("/"));
        let paths = [
            PathBuf::from("./page10.png"),
            Path::new("..").join(name).join("page2.png"),
            cwd.join("page4.png"),
            Path::new("./../..")
                .join(cwd.strip_prefix(grandparent).unwrap())
                .join("page3.png"),
            PathBuf::from("./../cover.png"),
        ];
        let mut session = Session::synthetic_paths(paths.iter().cloned());
        settle(&mut session, Sort::Folder);
        for (index, source) in [4, 1, 3, 2, 0].into_iter().enumerate() {
            assert_eq!(session.image(index).as_os_str(), paths[source].as_os_str());
        }
    }

    #[test]
    fn folder_order_groups_mixed_roots_and_keeps_the_selected_duplicate() {
        let root = tempfile::tempdir().unwrap();
        let paths = [
            "Album 10/page10.png",
            "Album 2/Extras 10/page1.png",
            "Album 2/page10.png",
            "Album 2/page2.png",
            "Album 2/Extras 3/page1.png",
            "cover.png",
            "Album 10/page2.png",
        ]
        .map(|name| root.path().join(name));
        for path in &paths {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
        }
        let mut session = OpenPaths::new(
            root.path().join("Album 10"),
            vec![
                paths[3].clone(),
                root.path().join("Album 2"),
                paths[5].clone(),
            ],
            Depth::Recursive,
        )
        .open(&Default::default())
        .unwrap();
        session.select(2);
        let selected = session.current_occurrence();
        settle(&mut session, Sort::Folder);
        for (index, source) in [5, 3, 3, 2, 4, 1, 6, 0].into_iter().enumerate() {
            assert_eq!(session.image(index), paths[source]);
        }
        assert_eq!(session.index(), 1);
        assert_eq!(session.current_occurrence(), selected);
        settle(&mut session, Sort::Original);
        assert_eq!(session.index(), 2);
    }

    #[test]
    fn shuffle_keeps_current_duplicate_and_navigation_uses_one_permutation() {
        let paths = ["z", "b", "a", "z", "c"].map(PathBuf::from);
        let mut session = OpenPaths::new(paths[0].clone(), paths[1..].to_vec(), Depth::Shallow)
            .open(&Default::default())
            .unwrap();
        session.select(3);
        for _ in 0..2 {
            settle(&mut session, Sort::Shuffle);
            assert_eq!(session.index(), 0);
            assert_eq!(session.current(), paths[3]);
            let mut observed = vec![];
            for _ in 0..paths.len() {
                observed.push(session.current().to_owned());
                session.navigate(Key::ArrowRight);
            }
            assert_eq!(session.index(), 0);
            session.navigate(Key::ArrowLeft);
            assert_eq!(session.current(), observed.last().unwrap());
            session.navigate(Key::ArrowRight);
            assert_eq!(session.index(), 0);
            observed.sort();
            assert_eq!(observed, ["a", "b", "c", "z", "z"].map(PathBuf::from));
        }
        settle(&mut session, Sort::Name);
        assert_eq!(session.index(), 4);
        settle(&mut session, Sort::Original);
        assert_eq!(session.index(), 3);
    }

    #[test]
    fn only_a_single_directory_uses_the_saved_order_and_cli_overrides_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("b");
        std::fs::create_dir(&folder).unwrap();
        let z = folder.join("z.png");
        let a = dir.path().join("c.png");
        for file in [&z, &a] {
            std::fs::write(file, b"failed").unwrap();
        }
        let store = pureviewer::preferences::Store::new(dir.path().join("prefs.toml"));
        store.set_directory_sort(Sort::Name).unwrap();
        let open = |remaining, sort| {
            OpenPaths::new(dir.path().into(), remaining, Depth::Recursive)
                .sorted(sort)
                .open_with_store(&Default::default(), Some(&store))
                .unwrap()
        };
        assert_eq!(open(vec![], None).current(), a);
        assert_eq!(open(vec![], Some(Sort::Original)).sort(), Sort::Original);
        assert_eq!(open(vec![folder.clone()], None).sort(), Sort::Original);
        assert_eq!(open(vec![folder], Some(Sort::Name)).current(), a);
        assert_eq!(store.read().unwrap().directory_sort, Sort::Name);
        store.set_directory_sort(Sort::Folder).unwrap();
        assert_eq!(open(vec![], Some(Sort::Name)).sort(), Sort::Name);
        assert_eq!(open(vec![], None).sort(), Sort::Folder);
    }

    #[test]
    fn cancelling_a_pending_sort_keeps_the_current_original_order_and_caches() {
        let ctx = egui::Context::default();
        let mut session = OpenPaths::new("z".into(), vec!["a".into()], Depth::Shallow)
            .open(&Default::default())
            .unwrap();
        let original = session.order_id;
        let workers = SortWorkers::default();
        for discovering in [true, false] {
            session.request_sort(Sort::Name);
            assert!(!session.update_sort(&ctx, discovering, &workers));
            session.request_sort(Sort::Original);
            assert!(!session.update_sort(&ctx, discovering, &workers));
            assert_eq!(session.order_id, original);
            assert!(session.pending_since().is_none());
        }
    }

    #[test]
    fn large_interleaved_name_groups_keep_source_order_across_the_whole_selection() {
        let paths = (0..4097)
            .map(|i| PathBuf::from(format!("{i}/photo{}.png", i % 13)))
            .collect::<Vec<_>>();
        let mut session = SelectionEntries {
            items: paths.iter().map(|p| (p.clone(), None)).collect(),
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.select(4096);
        settle(&mut session, Sort::Name);
        for (index, source) in (0..13).flat_map(|i| (i..4097).step_by(13)).enumerate() {
            assert_eq!(session.image(index), paths[source]);
        }
        assert_eq!(session.current(), paths[4096]);
        settle(&mut session, Sort::Original);
        assert_eq!(session.index(), 4096);
    }

    #[test]
    fn two_stalled_metadata_reads_hold_only_the_latest_request_and_wake_it_on_release() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant},
        };
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.test_pass(Default::default(), |_| {});
        }
        let (wake, repaint) = mpsc::channel();
        ctx.set_request_repaint_callback(move |_| {
            let _ = wake.send(());
        });
        let (started, requests) = mpsc::channel();
        let workers = SortWorkers::new(move |_| {
            let (release, wait) = mpsc::channel::<()>();
            started.send(release).unwrap();
            let _ = wait.recv_timeout(Duration::from_secs(5));
            None
        });
        let open = || {
            OpenPaths::new("z".into(), vec!["a".into()], Depth::Shallow)
                .open(&Default::default())
                .unwrap()
        };
        let mut session = open();
        let timeout = Duration::from_secs(3);
        session.request_sort(Sort::Newest);
        assert!(!session.update_sort(&ctx, false, &workers));
        let first = requests.recv_timeout(timeout).unwrap();
        session.request_sort(Sort::Oldest);
        assert!(!session.update_sort(&ctx, false, &workers));
        let second = requests.recv_timeout(timeout).unwrap();

        // Dropping the old session must not reset the window's worker budget.
        session = open();
        for sort in [
            Sort::Name,
            Sort::Newest,
            Sort::Oldest,
            Sort::Shuffle,
            Sort::Original,
            Sort::Newest,
            Sort::Name,
        ] {
            session.request_sort(sort);
            assert!(!session.update_sort(&ctx, false, &workers));
            if sort == Sort::Original {
                assert!(session.pending_since().is_none());
            }
        }
        assert!(requests.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(repaint.try_recv().is_err());
        first.send(()).unwrap();
        repaint
            .recv_timeout(timeout)
            .expect("a cancelled worker must wake the next sort");
        let deadline = Instant::now() + timeout;
        while !session.update_sort(&ctx, false, &workers) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(session.sort(), Sort::Name);
        assert_eq!(session.index(), 1);
        assert_eq!(session.current(), Path::new("z"));
        second.send(()).unwrap();
        assert!(requests.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(!session.update_sort(&ctx, false, &workers));
        assert_eq!(session.sort(), Sort::Name);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::test_ui::TestContext;

    pub(super) fn navigate(session: &mut Session, key: Option<Key>) -> bool {
        let input = egui::RawInput {
            events: key
                .map(|key| egui::Event::Key {
                    key,
                    modifiers: Default::default(),
                    pressed: true,
                    repeat: false,
                    physical_key: None,
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let mut changed = false;
        egui::Context::default().test_pass(input, |ctx| changed = session.handle_navigation(ctx));
        changed
    }
    #[test]
    fn search_keeps_duplicates_in_published_order() {
        let mut session = SelectionEntries {
            items: [
                "b/Ångström.jpg",
                "Ångström/other.png",
                "a/ångström.jpg",
                "b/Ångström.jpg",
            ]
            .into_iter()
            .map(|p| (p.into(), None))
            .collect(),
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.set_filter(Filter {
            text: "ång".into(),
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        let matches = session.matches();
        assert_eq!(matches.len(), 3);
        assert_eq!(matches.session_index(0), 0);
        assert_eq!(matches.session_index(1), 2);
        assert_eq!(matches.session_index(2), 3);
    }

    #[test]
    fn search_types_can_stand_alone_or_narrow_an_exact_path() {
        let mut session = SelectionEntries {
            items: [
                "A/p.JPEG", "a/q.Jpg", "A/r.heif", "A/s.apng", "A/t.xyz", "A/u", "A/v.HEIC",
                "A/w.jfif",
            ]
            .into_iter()
            .map(|p| (p.into(), None))
            .collect(),
            ..Default::default()
        }
        .into_session()
        .unwrap();
        let mut filter = Filter {
            types: vec![FileType::Jpeg, FileType::Other],
            ..Default::default()
        };
        let mut results = |query: Filter| {
            session.set_filter(query);
            while session.searching() {
                session.advance_search();
            }
            let matches = session.matches();
            (0..matches.len())
                .map(|i| matches.session_index(i))
                .collect::<Vec<_>>()
        };
        if cfg!(heic_decoder) {
            assert_eq!(results(filter.clone()), [0, 1, 4, 5, 7]);
        } else {
            assert_eq!(results(filter.clone()), [0, 1, 2, 4, 5, 6, 7]);
        }
        filter.types = vec![FileType::Png, FileType::Heic, FileType::Jpeg];
        filter.text = "A/".into();
        filter.path = true;
        filter.case = true;
        if cfg!(not(heic_decoder)) {
            assert_eq!(results(filter), [0, 3, 7]);
            let saved =
                serde_json::from_str(r#"{"text":"","types":["Heic"],"path":false,"case":false}"#)
                    .unwrap();
            assert_eq!(results(saved), [0, 1, 2, 3, 4, 5, 6, 7]);
        } else {
            assert_eq!(results(filter), [0, 2, 3, 6, 7]);
        }
        assert_eq!(results(Filter::default()), [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn search_follows_live_occurrences_as_a_sorted_folder_grows_and_changes() {
        let mut session = Session::first_arrival("root/b.png".into(), Sort::Original);
        let b = session.current_occurrence();
        session.set_filter(Filter {
            text: ".png".into(),
            ..Default::default()
        });
        let results = |session: &mut Session| {
            while session.searching() {
                session.advance_search();
            }
            let hits = session.matches();
            (0..hits.len())
                .map(|i| session.occurrence(hits.session_index(i)))
                .collect::<Vec<_>>()
        };
        assert_eq!(results(&mut session), [b]);
        session.arrive("root/a.jpg".into());
        let c = session.arrive("root/c.png".into()).occurrence;
        assert_eq!(results(&mut session), [b, c]);
        let ctx = egui::Context::default();
        let workers = SortWorkers::default();
        let wait = |session: &mut Session| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while !session.update_sort(&ctx, false, &workers) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        session.request_sort(Sort::Name);
        wait(&mut session);
        assert_eq!(results(&mut session), [b, c]);
        let a = session.arrive("root/a.png".into()).occurrence;
        wait(&mut session);
        assert_eq!(results(&mut session), [a, b, c]);
        session
            .rename(Path::new("root/b.png"), Path::new("root/b.jpg"))
            .unwrap();
        assert_eq!(results(&mut session), [a, c]);
        session.remove(Path::new("root/a.png")).unwrap();
        assert_eq!(results(&mut session), [c]);
    }

    #[test]
    fn search_publishes_partial_results_and_replaces_outdated_work() {
        let mut session = SelectionEntries {
            items: (0..80_000)
                .map(|_| (PathBuf::from("first.jpg"), None))
                .collect(),
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.set_filter(Filter {
            text: "first".into(),
            ..Default::default()
        });
        session.advance_search();
        assert!(session.searching());
        assert!((1..80_000).contains(&session.matches().len()));
        session.set_filter(Filter {
            text: "second".into(),
            ..Default::default()
        });
        session.append(SelectionEntries {
            items: vec![("second.jpg".into(), None)],
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        assert_eq!(session.matches().len(), 1);
        assert_eq!(session.matches().session_index(0), 80_000);
        session.set_filter(Filter::default());
        assert!(!session.searching());
        assert_eq!(session.matches().len(), 80_001);
    }

    #[test]
    fn search_browses_and_prefetches_matches_from_a_renamed_image() {
        let mut session = Session::first_arrival("root/a.png".into(), Sort::Original);
        let b = session.arrive("root/b.png".into()).occurrence;
        session.arrive("root/c.jpg".into());
        let d = session.arrive("root/d.png".into()).occurrence;
        session.set_filter(Filter {
            text: ".png".into(),
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        assert!(navigate(&mut session, Some(Key::ArrowRight)));
        assert_eq!(session.current_occurrence(), b);
        assert!(navigate(&mut session, Some(Key::ArrowRight)));
        assert_eq!(session.current_occurrence(), d);
        assert!(navigate(&mut session, Some(Key::ArrowLeft)));
        session
            .rename(Path::new("root/b.png"), Path::new("root/b.jpg"))
            .unwrap();
        while session.searching() {
            session.advance_search();
        }
        assert_eq!(session.current_occurrence(), b);
        assert_eq!(
            session.neighbors(1, 1),
            [PathBuf::from("root/d.png"), PathBuf::from("root/a.png")]
        );
        assert!(navigate(&mut session, Some(Key::ArrowRight)));
        assert_eq!(session.current_occurrence(), d);
        assert!(navigate(&mut session, Some(Key::Enter)));
        assert_eq!(session.current(), Path::new("root/a.png"));
        session.set_filter(Filter {
            text: "none".into(),
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        assert!(!navigate(&mut session, Some(Key::ArrowRight)));
        assert!(session.neighbors(1, 1).is_empty());
    }

    #[test]
    fn search_keeps_a_late_selected_match_during_incremental_reordering() {
        let mut session = SelectionEntries {
            items: (0..80_000)
                .map(|i| (PathBuf::from(format!("root/{i}.jpg")), None))
                .collect(),
            directory: true,
            ..Default::default()
        }
        .into_session()
        .unwrap();
        session.enable_arrivals();
        session.set_filter(Filter {
            text: ".jpg".into(),
            ..Default::default()
        });
        while session.searching() {
            session.advance_search();
        }
        session.select(79_999);
        let last = session.current_occurrence();
        session.remove(Path::new("root/0.jpg")).unwrap();
        session.advance_search();
        assert!(session.searching());
        assert_eq!(session.current_occurrence(), last);
        let matches = session.matches();
        assert_eq!(matches.position(session.index()), Some(matches.len() - 1));
        navigate(&mut session, Some(Key::ArrowLeft));
        while session.searching() {
            session.advance_search();
            navigate(&mut session, None);
        }
        assert_eq!(session.matches().len(), 79_999);
        assert_eq!(session.current(), Path::new("root/79998.jpg"));
        assert_eq!(session.matches().position(session.index()), Some(79_997));
    }
}
