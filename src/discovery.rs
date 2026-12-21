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
    found.sort_unstable_by(|a, b| {
        let left = a.path().file_name().unwrap().as_encoded_bytes();
        let right = b.path().file_name().unwrap().as_encoded_bytes();
        parts(left).cmp(parts(right)).then_with(|| left.cmp(right))
    });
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
    let mut directories = vec![read_entries(root, depth, cancelled, &is_candidate)?.into_iter()];
    let mut images = Vec::new();
    while let Some(entries) = directories.last_mut() {
        check_cancelled(cancelled)?;
        match entries.next() {
            Some(Entry::Image(path)) => images.push(path),
            Some(Entry::Directory(path)) => {
                if let Ok(entries) = read_entries(&path, depth, cancelled, &is_candidate) {
                    directories.push(entries.into_iter());
                }
            }
            None => {
                directories.pop();
            }
        }
    }
    Ok(images)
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
}
