use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Shallow,
    Recursive,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Original,
    Name,
    Newest,
    Oldest,
    Shuffle,
}

impl Sort {
    pub fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Name => "name",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
            Self::Shuffle => "shuffle",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "original" => Self::Original,
            "name" => Self::Name,
            "newest" => Self::Newest,
            "oldest" => Self::Oldest,
            "shuffle" => Self::Shuffle,
            _ => return None,
        })
    }
}

enum Entry {
    Image(PathBuf),
    Directory(PathBuf),
}

impl Entry {
    fn path(&self) -> &Path {
        match self {
            Self::Image(path) | Self::Directory(path) => path,
        }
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

pub fn compare_names(left: &Path, right: &Path) -> std::cmp::Ordering {
    match (left.file_name(), right.file_name()) {
        (Some(left), Some(right)) => {
            let left = left.as_encoded_bytes();
            let right = right.as_encoded_bytes();
            parts(left).cmp(parts(right)).then_with(|| left.cmp(right))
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

fn read_entries(
    path: &Path,
    depth: Depth,
    cancelled: &AtomicBool,
    is_candidate: &impl Fn(&Path) -> bool,
) -> io::Result<Vec<Entry>> {
    check_cancelled(cancelled)?;
    let mut entries = fs::read_dir(path)?;
    let mut found = Vec::new();
    loop {
        check_cancelled(cancelled)?;
        let Some(entry) = entries.next() else {
            break;
        };
        let entry = entry?;
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        if depth == Depth::Recursive && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            found.push(Entry::Directory(path));
        } else if path.is_file() && is_candidate(&path) {
            found.push(Entry::Image(path));
        }
    }
    found.sort_unstable_by(|a, b| compare_names(a.path(), b.path()));
    check_cancelled(cancelled)?;
    Ok(found)
}

/// Discover candidate images under an explicit root in natural order.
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

/// Visit images as each naturally ordered directory becomes available.
pub fn visit_directory_images(
    root: &Path,
    depth: Depth,
    cancelled: &AtomicBool,
    is_candidate: impl Fn(&Path) -> bool,
    mut visit: impl FnMut(PathBuf),
) -> io::Result<()> {
    let mut directories = vec![read_entries(root, depth, cancelled, &is_candidate)?.into_iter()];
    while let Some(entries) = directories.last_mut() {
        check_cancelled(cancelled)?;
        match entries.next() {
            Some(Entry::Image(path)) => visit(path),
            Some(Entry::Directory(path)) => {
                // Recheck because a listed directory can be replaced before descent.
                if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir())
                    && let Ok(entries) = read_entries(&path, depth, cancelled, &is_candidate)
                {
                    directories.push(entries.into_iter());
                }
            }
            None => {
                directories.pop();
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
    fn recursive_discovery_interleaves_files_and_subtrees_in_natural_order() {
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
        let expected = ["1.png", "2/3.png", "2/5/6.png", "2/10.png", "10/7.png"]
            .map(|file| root.path().join(file));
        assert_eq!(actual, expected);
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
        fs::write(child.join("nested.png"), []).unwrap();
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
        let trigger = root.path().join("1");
        let replaced = root.path().join("2");
        fs::create_dir(&trigger).unwrap();
        fs::create_dir(&replaced).unwrap();
        let visible = trigger.join("visible.png");
        fs::write(&visible, []).unwrap();
        fs::write(outside.path().join("outside.png"), []).unwrap();

        let images = directory_images(
            root.path(),
            Depth::Recursive,
            &AtomicBool::new(false),
            |path| {
                if path == visible {
                    // Both children have already been classified in the root listing.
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
        let expected = if can_read {
            vec![blocked_image, sibling]
        } else {
            vec![sibling]
        };
        assert_eq!(images.unwrap(), expected);
    }

    #[test]
    fn original_order_can_display_the_first_image_before_a_slow_subtree() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("1.png");
        let later = root.path().join("2");
        fs::create_dir(&later).unwrap();
        let last = later.join("3.png");
        fs::write(&first, []).unwrap();
        fs::write(&last, []).unwrap();
        let (sender, received) = std::sync::mpsc::channel();
        let (release, stalled) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            visit_directory_images(
                root.path(),
                Depth::Recursive,
                &AtomicBool::new(false),
                |path| {
                    if path.starts_with(&later) {
                        stalled.recv().unwrap();
                    }
                    true
                },
                |path| sender.send(path).unwrap(),
            )
            .unwrap();
        });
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
