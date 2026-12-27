//! Folder consent and private, replaceable directory listings. All root I/O
//! belongs to discovery workers. Never hold the preferences lock across it.
use super::{MIB, Store};
use crate::discovery::{FolderOptions, Sort};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

fn fingerprint(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FolderId {
    path: u64,
    identity: std::num::NonZeroU64,
}

impl FolderId {
    pub fn identify(root: &Path) -> Option<Self> {
        let metadata = root.metadata().ok()?;
        if !metadata.is_dir() {
            return None;
        }
        Self::classified(root, (metadata.dev(), metadata.ino()))
    }
    // Classification already obtained this pair even when the cache is off.
    fn classified(root: &Path, (device, inode): (u64, u64)) -> Option<Self> {
        if device == 0 || inode == 0 {
            return None;
        }
        Some(Self {
            path: fingerprint(std::path::absolute(root).ok()?),
            identity: std::num::NonZeroU64::new(fingerprint((device, inode)))?,
        })
    }
}

#[cfg(target_os = "macos")]
fn filesystem(path: &Path) -> Option<(u64, bool)> {
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: name is terminated and statfs initializes info on success.
    let info = unsafe {
        if libc::statfs(name.as_ptr(), info.as_mut_ptr()) != 0 {
            return None;
        }
        info.assume_init()
    };
    Some((
        fingerprint((info.f_fstypename, info.f_mntfromname)),
        info.f_flags & libc::MNT_LOCAL as u32 != 0,
    ))
}

#[cfg(target_os = "linux")]
fn filesystem(path: &Path) -> Option<(u64, bool)> {
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
    let stat = statx(CWD, path, AtFlags::empty(), StatxFlags::MNT_ID).ok()?;
    if stat.stx_mask & StatxFlags::MNT_ID.bits() == 0 {
        return None;
    }
    let id = stat.stx_mnt_id;
    let mounts = fs::read_to_string("/proc/self/mountinfo").ok()?;
    let line = mounts
        .lines()
        .find(|line| line.starts_with(&format!("{id} ")))?;
    let fields = line.split_once(" - ")?.1;
    let mut words = fields.split_ascii_whitespace();
    let kind = words.next()?;
    Some((
        fingerprint((id, kind, words.next()?)),
        matches!(
            kind,
            "ext2"
                | "ext3"
                | "ext4"
                | "btrfs"
                | "f2fs"
                | "xfs"
                | "tmpfs"
                | "zfs"
                | "overlay"
                | "bcachefs"
        ),
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DirectoryCache {
    folders: [Option<FolderId>; 8],
    pub mib: u32,
    pub days: u32,
    generation: u64,
}

impl Default for DirectoryCache {
    fn default() -> Self {
        Self {
            folders: [None; 8],
            mib: 512,
            days: 30,
            generation: 0,
        }
    }
}

pub const PREVIEW_ROWS: usize = 256;
impl DirectoryCache {
    pub fn limit(self) -> usize {
        (self.mib.min(128) as usize * MIB as usize / 2) - 16 - PREVIEW_ROWS
    }
    pub fn enabled(self, id: FolderId) -> bool {
        self.folders.contains(&Some(id))
    }
    pub fn any(self) -> bool {
        self.folders.iter().any(Option::is_some)
    }
    pub fn full(self) -> bool {
        !self.folders.contains(&None)
    }
    pub fn allow(&mut self, id: FolderId, on: bool) {
        if on
            && !self.enabled(id)
            && let Some(slot) = self.folders.iter_mut().find(|v| v.is_none())
        {
            *slot = Some(id)
        }
        if !on {
            for slot in &mut self.folders {
                if *slot == Some(id) {
                    *slot = None;
                }
            }
        }
    }
    pub fn clearing(self, previous: Self) -> bool {
        self.generation != previous.generation
    }
    pub fn clear(&mut self) {
        self.generation = fastrand::u64(..);
    }
    pub fn forget_all(&mut self) {
        self.folders.fill(None);
        self.clear();
    }
    pub(super) fn parse(doc: &toml_edit::DocumentMut) -> io::Result<Self> {
        let Some(item) = doc.get("directory_cache") else {
            return Ok(Self::default());
        };
        let cache: Self = serde_json::from_str(item.as_str().unwrap_or(""))?;
        if !(1..=4096).contains(&cache.mib) || !(1..=365).contains(&cache.days) {
            return Err(io::Error::other("Invalid directory cache limits"));
        }
        Ok(cache)
    }
    pub(super) fn write(self, doc: &mut toml_edit::DocumentMut) -> io::Result<()> {
        doc["directory_cache"] = toml_edit::value(serde_json::to_string(&self)?);
        Ok(())
    }
}

#[derive(Clone)]
pub struct DirectoryListing {
    pub revision: Option<u64>,
    store: Store,
    config: DirectoryCache,
    root: PathBuf,
    id: FolderId,
    options: FolderOptions,
    key: u64,
    mount: u64,
}

fn path_for(dir: &Path, id: FolderId) -> PathBuf {
    dir.join(format!("{:016x}.list", fingerprint(id)))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

// Verify the consumed page and the complete record length. Unused rows
// never become session inputs. Avoid reading megabytes to show a screen.
fn preview_digest(ranks: &[u8; PREVIEW_ROWS], data: &[u8], length: u64) -> u64 {
    let bytes = data
        .split_inclusive(|b| *b == 0)
        .take(PREVIEW_ROWS)
        .map(<[u8]>::len)
        .sum::<usize>();
    fingerprint((ranks, &data[..bytes], length))
}

impl Store {
    fn listing_dir(&self, create: bool) -> io::Result<PathBuf> {
        let parent = self.0.parent().unwrap();
        if !filesystem(parent).is_some_and(|(_, local)| local) {
            return Err(io::Error::other("Local cache unavailable"));
        }
        let dir = parent.join("directory-cache-v1");
        if create
            && let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        let info = dir.symlink_metadata()?;
        // SAFETY: geteuid has no preconditions.
        if !info.is_dir()
            || info.uid() != unsafe { libc::geteuid() }
            || info.mode() & 0o077 != 0
            || info.dev() != parent.metadata()?.dev()
        {
            return Err(io::Error::other("Unsafe cache directory"));
        }
        Ok(dir)
    }

    pub(super) fn prune_listings(
        &self,
        old: DirectoryCache,
        new: DirectoryCache,
    ) -> io::Result<()> {
        let dir = match self.listing_dir(false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        };
        for id in old.folders.into_iter().flatten() {
            if old.generation != new.generation
                || old.mib != new.mib
                || old.days != new.days
                || !new.enabled(id)
            {
                let file = path_for(&dir, id);
                remove_if_present(&file)?;
                remove_if_present(&file.with_extension("pending"))?;
            }
        }
        Ok(())
    }

    fn retire(&self, config: DirectoryCache, id: FolderId) -> io::Result<()> {
        let _guard = self.lock()?;
        if self.read()?.directory_cache == config {
            let mut next = config;
            next.allow(id, false);
            self.prune_listings(config, next)?;
        }
        Ok(())
    }

    // Skip an obvious profile subtree before offering consent. Avoid probing
    // remote folders while caching is off. Actual reads and writes still
    // check canonical paths, including symlinks, in classified_listing.
    pub fn listing_folder(&self, root: &Path, identity: (u64, u64)) -> Option<FolderId> {
        let root = std::path::absolute(root).ok()?;
        if std::path::absolute(self.0.parent()?)
            .ok()?
            .starts_with(&root)
        {
            return None;
        }
        FolderId::classified(&root, identity)
    }

    pub fn directory_listing(
        &self,
        root: &Path,
        options: FolderOptions,
        sort: Sort,
    ) -> Option<DirectoryListing> {
        let config = self.read().ok()?.directory_cache;
        if sort == Sort::Shuffle || config.folders.iter().all(Option::is_none) {
            return None;
        }
        let id = FolderId::identify(root)?;
        self.classified_listing(root, id, options, sort, config)
    }
    pub fn classified_listing(
        &self,
        root: &Path,
        id: FolderId,
        options: FolderOptions,
        sort: Sort,
        config: DirectoryCache,
    ) -> Option<DirectoryListing> {
        if sort == Sort::Shuffle {
            return None;
        }
        for previous in config
            .folders
            .into_iter()
            .flatten()
            .filter(|p| p.path == id.path && *p != id)
        {
            let _ = self.retire(config, previous);
        }
        if !config.enabled(id) {
            return None;
        }
        let parent = self.0.parent()?.canonicalize().ok()?;
        if parent.starts_with(root.canonicalize().ok()?) {
            return None;
        }
        let (mount, _) = filesystem(root)?;
        let key = fingerprint(serde_json::to_vec(&(id, mount, options, sort)).ok()?);
        let revision = self
            .listing_dir(false)
            .ok()
            .and_then(|dir| revision(&path_for(&dir, id)));
        Some(DirectoryListing {
            revision,
            store: self.clone(),
            config,
            root: root.to_owned(),
            id,
            options,
            key,
            mount,
        })
    }
}

fn revision(path: &Path) -> Option<u64> {
    Some(file_revision(&path.symlink_metadata().ok()?))
}

fn file_revision(m: &fs::Metadata) -> u64 {
    fingerprint((m.dev(), m.ino(), m.ctime(), m.ctime_nsec()))
}

impl DirectoryListing {
    pub fn matches(&self, id: FolderId, config: DirectoryCache) -> bool {
        self.id == id && self.config == config
    }
    fn limit(&self) -> usize {
        self.config.limit()
    }
    pub fn readable_root(&self) -> bool {
        fs::File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(&self.root)
            .is_ok_and(|dir| {
                dir.metadata().is_ok_and(|m| {
                    FolderId::classified(&self.root, (m.dev(), m.ino())) == Some(self.id)
                }) && filesystem(&self.root).is_some_and(|(mount, _)| mount == self.mount)
            })
    }
    fn current(&self) -> bool {
        if FolderId::identify(&self.root) != Some(self.id)
            || !filesystem(&self.root).is_some_and(|(mount, _)| mount == self.mount)
        {
            let _ = self.store.retire(self.config, self.id);
            return false;
        }
        self.store
            .read()
            .is_ok_and(|prefs| prefs.directory_cache == self.config)
    }
    pub fn read(&self) -> Option<Vec<PathBuf>> {
        self.clone().preview().map(|(names, _)| names)
    }
    pub fn preview(&mut self) -> Option<(Vec<PathBuf>, [u8; PREVIEW_ROWS])> {
        let dir = self.store.listing_dir(false).ok()?;
        let path = path_for(&dir, self.id);
        let mut file = fs::File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&path)
            .ok()?;
        let info = file.metadata().ok()?;
        if !info.is_file()
            || info.mode() & 0o077 != 0
            || info.len() > self.limit() as u64 + 16 + PREVIEW_ROWS as u64
        {
            return None;
        }
        if info.modified().ok()?.elapsed().ok()?.as_secs() >= u64::from(self.config.days) * 86400 {
            let _guard = self.store.lock().ok()?;
            let expired = file_revision(&info);
            if revision(&path) == Some(expired) {
                fs::remove_file(path).ok()?;
                // Only this scan's own eviction changes its expected revision.
                if self.revision == Some(expired) {
                    self.revision = None;
                }
            }
            return None;
        }
        let mut header = [0; 16];
        file.read_exact(&mut header).ok()?;
        if header[..8] != self.key.to_le_bytes() {
            return None;
        }
        let mut ranks = [0; PREVIEW_ROWS];
        file.read_exact(&mut ranks).ok()?;
        let mut data = Vec::new();
        file.take((PREVIEW_ROWS * 4097) as u64)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() > self.limit()
            || header[8..] != preview_digest(&ranks, &data, info.len()).to_le_bytes()
            || data.is_empty()
        {
            return None;
        }
        let mut paths = Vec::new();
        for row in data.split_inclusive(|b| *b == 0).take(PREVIEW_ROWS) {
            let bytes = row.strip_suffix(&[0])?;
            let path = Path::new(std::ffi::OsStr::from_bytes(bytes));
            if bytes.is_empty()
                || bytes.len() > 4096
                || !path
                    .components()
                    .all(|c| matches!(c,Component::Normal(name) if self.options.includes(name)))
                || !self
                    .options
                    .depth
                    .lists_directory(path.components().count().saturating_sub(1))
            {
                return None;
            }
            paths.push(path.to_owned());
        }
        self.current().then_some((paths, ranks))
    }
    pub fn replace(&self, data: &[u8], cancelled: &AtomicBool) -> io::Result<()> {
        self.publish(
            data,
            &[],
            cancelled,
            self.store
                .listing_dir(false)
                .ok()
                .and_then(|dir| revision(&path_for(&dir, self.id))),
        )
    }
    pub fn replace_ranked(
        &self,
        data: &[u8],
        source: &[usize],
        cancelled: &AtomicBool,
    ) -> io::Result<()> {
        self.publish(data, source, cancelled, self.revision)
    }
    fn publish(
        &self,
        data: &[u8],
        source: &[usize],
        cancelled: &AtomicBool,
        expected: Option<u64>,
    ) -> io::Result<()> {
        let stale = || io::Error::other("Directory listing no longer eligible");
        if data.len() > self.limit() || !self.current() {
            return Err(stale());
        }
        let mut ranks = std::array::from_fn::<_, PREVIEW_ROWS, _>(|i| i as u8);
        let mut order: Vec<_> = (0..source.len().min(PREVIEW_ROWS)).collect();
        order.sort_unstable_by_key(|i| source[*i]);
        for (rank, i) in order.into_iter().enumerate() {
            ranks[i] = rank as u8;
        }
        let needed = 16 + PREVIEW_ROWS as u64 + data.len() as u64;
        let digest = preview_digest(&ranks, data, needed);
        // Serialize quota reservations separately from preference changes.
        // Clear can win during an expensive write. Recheck under the settings
        // lock before the final atomic rename.
        let dir = self.store.listing_dir(true)?;
        let writer = self.store.open_lock(".directory-cache.lock")?;
        writer.try_lock().map_err(io::Error::from)?;
        if self.store.read()?.directory_cache != self.config || cancelled.load(Ordering::Relaxed) {
            return Err(stale());
        }
        let staging = path_for(&dir, self.id).with_extension("pending");
        remove_if_present(&staging)?;
        let mut total = needed;
        for entry in fs::read_dir(&dir)? {
            total = total.saturating_add(entry?.metadata()?.len());
            if total > u64::from(self.config.mib) * MIB {
                return Err(stale());
            }
        }
        let mut temp = {
            let _guard = self.store.lock()?;
            if self.store.read()?.directory_cache != self.config {
                return Err(stale());
            }
            tempfile::Builder::new()
                .prefix(staging.file_name().unwrap())
                .rand_bytes(0)
                .tempfile_in(&dir)?
        };
        temp.write_all(&self.key.to_le_bytes())?;
        temp.write_all(&digest.to_le_bytes())?;
        temp.write_all(&ranks)?;
        temp.write_all(data)?;
        let _guard = self.store.lock()?;
        if self.store.read()?.directory_cache != self.config || cancelled.load(Ordering::Relaxed) {
            return Err(stale());
        }
        let target = path_for(&dir, self.id);
        if revision(&target) != expected {
            return Err(stale());
        }
        temp.persist(target)?;
        Ok(())
    }
}
