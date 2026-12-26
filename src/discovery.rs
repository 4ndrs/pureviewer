use std::{
    collections::HashSet,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Depth {
    #[default]
    Shallow,
    Recursive,
    Limited(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FolderOptions {
    pub depth: Depth,
    #[serde(default)]
    pub include_hidden: bool,
}

impl From<Depth> for FolderOptions {
    fn from(depth: Depth) -> Self {
        Self {
            depth,
            include_hidden: false,
        }
    }
}

impl FolderOptions {
    pub fn includes(self, name: &std::ffi::OsStr) -> bool {
        self.include_hidden || !name.as_encoded_bytes().starts_with(b".")
    }
}

impl Depth {
    /// Each supplied root is at level zero. Its entries are one step deeper.
    pub fn lists_directory(self, level: usize) -> bool {
        match self {
            Self::Shallow => level == 0,
            Self::Recursive => true,
            Self::Limited(limit) => level < limit as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sort {
    #[default]
    Original,
    Name,
    Folder,
    Newest,
    Oldest,
    Shuffle,
}

impl Sort {
    pub fn uses_names(self) -> bool {
        matches!(self, Self::Name | Self::Folder)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Name => "name",
            Self::Folder => "folder",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
            Self::Shuffle => "shuffle",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "original" => Self::Original,
            "name" => Self::Name,
            "folder" => Self::Folder,
            "newest" => Self::Newest,
            "oldest" => Self::Oldest,
            "shuffle" => Self::Shuffle,
            _ => return None,
        })
    }
}

// Compare digit runs by significant length and digits without parsing an integer.
fn parts(name: &[u8]) -> impl Iterator<Item = (u8, usize, &[u8])> {
    name.chunk_by(|a, b| a.is_ascii_digit() && b.is_ascii_digit())
        .map(|part| {
            if part[0].is_ascii_digit() {
                let start = part.iter().position(|b| *b != b'0').unwrap_or(part.len());
                (b'0', part.len() - start, &part[start..])
            } else {
                (part[0], 0, part)
            }
        })
}

fn natural(left: &[u8], right: &[u8]) -> std::cmp::Ordering {
    parts(left).cmp(parts(right)).then_with(|| left.cmp(right))
}

pub fn compare_folder_names(left: &Path, right: &Path, base: &Path) -> std::cmp::Ordering {
    fn folders<'a>(mut parent: &'a Path, mut base: &'a Path) -> (&'a Path, &'a Path) {
        if parent.is_absolute() {
            return (Path::new(""), parent);
        }
        parent = parent.strip_prefix(".").unwrap_or(parent);
        // Only leading parents are safe to resolve. A named component before
        // ".." could be a symlink, so retain the rest of the supplied path.
        if base.is_absolute() {
            while let Ok(rest) = parent.strip_prefix("..") {
                base = base.parent().unwrap_or(base);
                parent = rest;
            }
        }
        (base, parent)
    }
    let a = left.parent().unwrap_or(Path::new(""));
    let b = right.parent().unwrap_or(Path::new(""));
    if a.as_os_str() == b.as_os_str() {
        return compare_names(left, right);
    }
    let (a_base, a) = folders(a, base);
    let (b_base, b) = folders(b, base);
    let mut a = a_base.components().chain(a.components());
    let mut b = b_base.components().chain(b.components());
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (Some(x), Some(y)) => {
                return natural(
                    x.as_os_str().as_encoded_bytes(),
                    y.as_os_str().as_encoded_bytes(),
                );
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => return compare_names(left, right),
        }
    }
}

pub fn compare_names(left: &Path, right: &Path) -> std::cmp::Ordering {
    match (left.file_name(), right.file_name()) {
        (Some(left), Some(right)) => {
            let left = left.as_encoded_bytes();
            let right = right.as_encoded_bytes();
            natural(left, right)
        }
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        _ => std::cmp::Ordering::Equal,
    }
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Discovery cancelled",
        ));
    }
    Ok(())
}

/// Discover candidate images under an explicit root in filesystem order.
/// Recursive discovery visits each ordinary child directory in place and skips
/// unreadable descendants. An unreadable root always returns an error.
pub fn directory_images(
    root: &Path,
    depth: Depth,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> bool,
) -> io::Result<Vec<PathBuf>> {
    let mut images = Vec::new();
    visit_directory_images(root, depth, cancelled, is_candidate, |path| {
        images.push(path)
    })?;
    Ok(images)
}

/// Visit images depth first in filesystem order, without buffering a directory.
pub fn visit_directory_images(
    root: &Path,
    depth: Depth,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> bool,
    visit: impl FnMut(PathBuf),
) -> io::Result<()> {
    walk(
        root,
        depth.into(),
        cancelled,
        |path| Ok(is_candidate(path)),
        visit,
        |path, _| fs::read_dir(path),
        None,
    )
}

#[derive(Default)]
struct Coverage {
    verify: bool,
    visited: Vec<(PathBuf, u64, u64)>,
    incomplete: HashSet<PathBuf>,
}

/// As for initial discovery, but report descendant prefixes that cannot
/// establish additions or removals. The caller verifies the explicit root,
/// which may itself be a symlink.
pub fn revisit_directory_images(
    root: &Path,
    depth: Depth,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> io::Result<bool>,
    visit: impl FnMut(PathBuf),
) -> io::Result<HashSet<PathBuf>> {
    visit_listings(root, depth, cancelled, is_candidate, visit, |_, _| {}, true)
}

/// Register a directory before enumerating its entries. Descendant identities
/// come from the traversal's symlink check. Explicit roots can be symlinks
/// and must be verified by the caller. Refresh rechecks identities before
/// interpreting absent names as removals.
pub fn visit_listings(
    root: &Path,
    options: impl Into<FolderOptions>,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> io::Result<bool>,
    visit: impl FnMut(PathBuf),
    mut before: impl FnMut(&Path, Option<(u64, u64)>),
    verify: bool,
) -> io::Result<HashSet<PathBuf>> {
    let mut coverage = Coverage {
        verify,
        ..Coverage::default()
    };
    walk(
        root,
        options.into(),
        cancelled,
        is_candidate,
        visit,
        |path, identity| {
            before(path, identity);
            check_cancelled(cancelled)?;
            // Native registration can block while a directory is replaced.
            // Revalidate the leaf before following it into a new listing.
            if let Some((device, inode)) = identity {
                let current = fs::symlink_metadata(path)?;
                if !current.is_dir() || current.dev() != device || current.ino() != inode {
                    return Err(io::Error::other("Directory changed during registration"));
                }
            }
            fs::read_dir(path)
        },
        Some(&mut coverage),
    )?;
    for (path, device, inode) in coverage.visited {
        check_cancelled(cancelled)?;
        if !fs::symlink_metadata(&path)
            .is_ok_and(|m| m.is_dir() && m.dev() == device && m.ino() == inode)
        {
            coverage.incomplete.insert(path);
        }
    }
    Ok(coverage.incomplete)
}

fn walk(
    root: &Path,
    options: FolderOptions,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> io::Result<bool>,
    mut visit: impl FnMut(PathBuf),
    mut read_dir: impl FnMut(&Path, Option<(u64, u64)>) -> io::Result<fs::ReadDir>,
    mut coverage: Option<&mut Coverage>,
) -> io::Result<()> {
    check_cancelled(cancelled)?;
    if !options.depth.lists_directory(0) {
        return Ok(());
    }
    let mut directories = vec![(root.to_owned(), read_dir(root, None)?)];
    while let Some((directory, entries)) = directories.last_mut() {
        check_cancelled(cancelled)?;
        let entry = match entries.next() {
            Some(Ok(entry)) => entry,
            Some(Err(error)) => {
                if directory == root {
                    return Err(error);
                }
                if let Some(report) = coverage.as_deref_mut() {
                    report.incomplete.insert(directory.clone());
                }
                directories.pop();
                continue;
            }
            None => {
                directories.pop();
                continue;
            }
        };
        if !options.includes(&entry.file_name()) {
            continue;
        }
        check_cancelled(cancelled)?;
        let path = entry.path();
        let kind = entry.file_type().ok();
        if kind.is_none()
            && let Some(report) = coverage.as_deref_mut()
        {
            report.incomplete.insert(path);
            continue;
        }
        if kind.is_some_and(|kind| kind.is_dir()) {
            // The directory may have been replaced by a symlink since enumeration.
            if !options.depth.lists_directory(directories.len()) {
                continue;
            }
            if let Ok(metadata) = fs::symlink_metadata(&path)
                && metadata.is_dir()
                && let Ok(children) = read_dir(&path, Some((metadata.dev(), metadata.ino())))
            {
                if let Some(report) = coverage.as_deref_mut()
                    && report.verify
                {
                    report
                        .visited
                        .push((path.clone(), metadata.dev(), metadata.ino()));
                }
                directories.push((path, children));
            } else if let Some(report) = coverage.as_deref_mut() {
                report.incomplete.insert(path);
            }
            continue;
        }
        let regular = match kind {
            Some(kind) if !kind.is_symlink() => kind.is_file(),
            _ => match path.metadata() {
                Ok(metadata) => metadata.is_file(),
                Err(error) => {
                    if (kind.is_none() || error.kind() != io::ErrorKind::NotFound)
                        && let Some(report) = coverage.as_deref_mut()
                    {
                        report.incomplete.insert(path);
                    }
                    continue;
                }
            },
        };
        if regular {
            match is_candidate(&path) {
                Ok(true) => {
                    check_cancelled(cancelled)?;
                    visit(path);
                }
                Ok(false) => {}
                Err(error) => {
                    check_cancelled(cancelled)?;
                    let Some(report) = coverage.as_deref_mut() else {
                        return Err(error);
                    };
                    report.incomplete.insert(path);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn registration_cannot_open_a_descendant_replaced_by_a_directory_symlink() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let child = root.path().join("child");
        fs::create_dir(&child).unwrap();
        fs::write(outside.path().join("outside.png"), []).unwrap();
        let mut images = Vec::new();
        let incomplete = visit_listings(
            root.path(),
            Depth::Recursive,
            &AtomicBool::new(false),
            |_| Ok(true),
            |path| images.push(path),
            |directory, _| {
                if directory == child {
                    fs::remove_dir(&child).unwrap();
                    symlink(outside.path(), &child).unwrap();
                }
            },
            false,
        )
        .unwrap();
        assert!(images.is_empty());
        assert_eq!(incomplete, HashSet::from([child]));
    }

    fn children(root: &Path) -> impl Iterator<Item = PathBuf> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
    }

    #[test]
    fn registration_precedes_each_eligible_listing_including_empty_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let album = root.join("album");
        fs::create_dir_all(album.join("day")).unwrap();
        fs::create_dir(root.join(".hidden")).unwrap();
        symlink(&album, root.join("link")).unwrap();
        let mut opened = Vec::new();
        let mut images = Vec::new();
        let incomplete = visit_listings(
            root,
            Depth::Limited(2),
            &AtomicBool::new(false),
            |_| Ok(true),
            |path| images.push(path),
            |directory, _| {
                opened.push(directory.to_owned());
                fs::write(directory.join("during-setup.png"), []).unwrap();
            },
            false,
        )
        .unwrap();
        assert!(incomplete.is_empty());
        assert_eq!(opened, [root, &album]);
        images.sort();
        assert_eq!(
            images,
            [
                album.join("during-setup.png"),
                root.join("during-setup.png")
            ]
        );
    }

    #[test]
    fn max_depth_skips_directory_opens_even_when_the_next_listing_would_stall() {
        use std::{sync::mpsc, time::Duration};
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let album = root.join("album");
        let day = album.join("day");
        fs::create_dir_all(&day).unwrap();
        for folder in [root, &album, &day] {
            fs::write(folder.join("photo.png"), []).unwrap();
        }
        for limit in 0..=3 {
            let (opened, events) = mpsc::channel();
            let (release, stalled) = mpsc::channel();
            std::thread::scope(|scope| {
                let day = day.as_path();
                let worker = scope.spawn(move || {
                    let mut images = Vec::new();
                    walk(
                        root,
                        Depth::Limited(limit).into(),
                        &AtomicBool::new(false),
                        |_| Ok(true),
                        |image| images.push(image),
                        |path, _| {
                            opened.send(path.to_owned()).unwrap();
                            if path == day {
                                stalled.recv_timeout(Duration::from_secs(5)).unwrap();
                            }
                            fs::read_dir(path)
                        },
                        None,
                    )
                    .unwrap();
                    images.sort();
                    images
                });
                let expected = &[root, &album, day][..limit as usize];
                for path in expected {
                    assert_eq!(events.recv_timeout(Duration::from_secs(3)).unwrap(), *path);
                }
                if limit == 3 {
                    assert!(!worker.is_finished());
                    release.send(()).unwrap();
                }
                assert_eq!(
                    events.recv_timeout(Duration::from_secs(3)),
                    Err(mpsc::RecvTimeoutError::Disconnected)
                );
                let mut images: Vec<_> =
                    expected.iter().map(|path| path.join("photo.png")).collect();
                images.sort();
                assert_eq!(worker.join().unwrap(), images);
            });
        }
    }

    #[test]
    fn recursive_discovery_interleaves_files_and_subtrees_in_filesystem_order() {
        let root = tempfile::tempdir().unwrap();
        for directory in ["2", "2/5", "10", ".hidden"] {
            fs::create_dir(root.path().join(directory)).unwrap();
        }
        for file in [
            "1.png",
            "2/3.png",
            "2/5/6.png",
            "2/10.png",
            "10/7.png",
            ".hidden/8.png",
            ".9.png",
            "11.txt",
        ] {
            fs::write(root.path().join(file), []).unwrap();
        }
        symlink(root.path(), root.path().join("2/loop")).unwrap();
        let actual = directory_images(
            root.path(),
            Depth::Recursive,
            &AtomicBool::new(false),
            |path| path.extension().is_some_and(|ext| ext == "png"),
        )
        .unwrap();
        let mut expected = Vec::new();
        for path in children(root.path()) {
            if path.ends_with("2") {
                for child in children(&path) {
                    if child.ends_with("5") {
                        expected.push(child.join("6.png"));
                    } else if child.extension().is_some_and(|ext| ext == "png") {
                        expected.push(child);
                    }
                }
            } else if path.ends_with("10") {
                expected.push(path.join("7.png"));
            } else if path.ends_with("1.png") {
                expected.push(path);
            }
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn cancellation_stops_probing_hidden_cache_entries_before_delivery() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join(".cache");
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join(".entry"), []).unwrap();
        let cancelled = AtomicBool::new(false);
        let result = visit_listings(
            temp.path(),
            FolderOptions {
                depth: Depth::Recursive,
                include_hidden: true,
            },
            &cancelled,
            |_| {
                cancelled.store(true, Ordering::Relaxed);
                Ok(true)
            },
            |_| panic!("published a cancelled image"),
            |_, _| {},
            false,
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn cancellation_during_discovery_discards_partial_images() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("first.png"), []).unwrap();
        let cancelled = AtomicBool::new(false);
        let error = directory_images(root.path(), Depth::Recursive, &cancelled, |_| {
            cancelled.store(true, Ordering::Relaxed);
            true
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn missing_root_errors_but_a_removed_descendant_is_skipped() {
        let root = tempfile::tempdir().unwrap();
        let child = root.path().join("child");
        fs::create_dir(&child).unwrap();

        let image = root.path().join("sibling.png");
        fs::write(&image, []).unwrap();
        let cancelled = AtomicBool::new(false);
        let paths = directory_images(root.path(), Depth::Recursive, &cancelled, |_| {
            fs::remove_dir_all(&child).unwrap();
            true
        })
        .unwrap();
        assert_eq!(paths, [image]);
        let error = directory_images(&child, Depth::Recursive, &cancelled, |_| true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_listed_directory_replaced_by_a_symlink_is_skipped() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        for name in ["1", "2"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        let mut directories = children(root.path());
        let trigger = directories.next().unwrap();
        let replaced = directories.next().unwrap();
        let visible = trigger.join("visible.png");
        fs::write(&visible, []).unwrap();
        fs::write(outside.path().join("outside.png"), []).unwrap();

        let images = directory_images(
            root.path(),
            Depth::Recursive,
            &AtomicBool::new(false),
            |path| {
                if path == visible {
                    fs::remove_dir(&replaced).unwrap();
                    symlink(outside.path(), &replaced).unwrap();
                }
                true
            },
        )
        .unwrap();
        assert_eq!(images, [visible]);
    }

    #[test]
    fn an_unreadable_descendant_leaves_accessible_siblings_in_the_walk() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let blocked = root.path().join("a");
        fs::create_dir(&blocked).unwrap();
        let blocked_image = blocked.join("blocked.png");
        let sibling = root.path().join("b.png");
        fs::write(&blocked_image, []).unwrap();
        fs::write(&sibling, []).unwrap();
        let permissions = fs::metadata(&blocked).unwrap().permissions();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();

        let can_read = fs::read_dir(&blocked).is_ok();
        let images = directory_images(
            root.path(),
            Depth::Recursive,
            &AtomicBool::new(false),
            |_| true,
        );
        fs::set_permissions(&blocked, permissions).unwrap();

        // Elevated test environments can list a mode-000 directory.
        let mut expected = if can_read {
            vec![blocked_image, sibling]
        } else {
            vec![sibling]
        };
        let mut images = images.unwrap();
        images.sort();
        expected.sort();
        assert_eq!(images, expected);
    }

    #[test]
    fn first_image_is_available_while_a_later_candidate_in_the_same_directory_blocks() {
        let root = tempfile::tempdir().unwrap();
        for name in ["10.png", "2.png"] {
            fs::write(root.path().join(name), []).unwrap();
        }
        let mut files = children(root.path());
        let first = files.next().unwrap();
        let last = files.next().unwrap();
        drop(files);
        let later = last.clone();
        let (sender, received) = std::sync::mpsc::channel();
        let (blocked, waiting) = std::sync::mpsc::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            visit_directory_images(
                root.path(),
                Depth::Shallow,
                &AtomicBool::new(false),
                |path| {
                    if path == later {
                        blocked.send(()).unwrap();
                        stalled.recv().unwrap();
                    }
                    true
                },
                |path| sender.send(path).unwrap(),
            )
            .unwrap();
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        assert_eq!(
            received
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap(),
            first
        );
        release.send(()).unwrap();
        assert_eq!(
            received
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap(),
            last
        );
        worker.join().unwrap();
    }
}
