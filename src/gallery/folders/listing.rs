//! One level of the published collection. Paths are grouped lexically, without
//! probing files, following symlinks or reading new directory metadata.
use super::*;
use std::borrow::Cow;

pub(super) struct Folder {
    pub path: PathBuf,
    pub count: usize,
    pub covers: Vec<usize>,
}

pub(super) enum Cell<'a> {
    Up,
    Folder(&'a Folder),
    File(usize),
}

#[derive(Default)]
pub(super) struct Listing {
    parent: bool,
    folders: Vec<Folder>,
    // Session indices in published order, including repeated occurrences.
    pub files: Vec<usize>,
}

pub(super) fn resolved<'a>(base: &Path, path: &'a Path) -> Cow<'a, Path> {
    if path.is_absolute() {
        Cow::Borrowed(path)
    } else {
        Cow::Owned(base.join(path))
    }
}

pub(super) fn common_root(session: &Session, base: &Path) -> PathBuf {
    let path = resolved(base, session.image(0));
    let mut root = path.parent().unwrap_or(&path).to_owned();
    for path in session
        .opened_folders()
        .chain((1..session.len()).map(|i| session.image(i)))
    {
        let path = resolved(base, path);
        while !path.starts_with(&root) {
            if !root.pop() {
                return root;
            }
        }
    }
    root
}

impl Listing {
    pub fn new(session: &Session, base: &Path, root: &Path, here: &Path) -> Self {
        let hits = session.matches();
        let mut groups = HashMap::<std::ffi::OsString, usize>::new();
        let mut result = Listing {
            parent: root != here,
            ..Default::default()
        };
        for pos in 0..hits.len() {
            let index = hits.session_index(pos);
            let path = resolved(base, session.image(index));
            let Ok(relative) = path.strip_prefix(here) else {
                continue;
            };
            let Some(child) = relative.parent().and_then(|p| p.iter().next()) else {
                result.files.push(index);
                continue;
            };
            // The first encounter supplies both rank and lead cover, including
            // the minimum or maximum date among matching descendants.
            let slot = groups.get(child).copied().unwrap_or_else(|| {
                let slot = result.folders.len();
                result.folders.push(Folder {
                    path: here.join(child),
                    count: 0,
                    covers: Vec::with_capacity(3),
                });
                groups.insert(child.to_owned(), slot);
                slot
            });
            let folder = &mut result.folders[slot];
            folder.count += 1;
            if folder.covers.len() < 3 {
                folder.covers.push(index);
            }
        }
        if session.sort().uses_names() {
            result
                .folders
                .sort_by(|a, b| pureviewer::discovery::compare_names(&a.path, &b.path));
        }
        result
    }

    pub fn len(&self) -> usize {
        self.file_start() + self.files.len()
    }
    fn file_start(&self) -> usize {
        usize::from(self.parent) + self.folders.len()
    }
    pub fn position(&self, index: usize) -> Option<usize> {
        self.files
            .binary_search(&index)
            .ok()
            .map(|pos| pos + self.file_start())
    }
    pub fn folder_position(&self, path: &Path) -> Option<usize> {
        self.folders
            .iter()
            .position(|f| f.path == path)
            .map(|pos| pos + usize::from(self.parent))
    }
    pub fn file(&self, n: usize) -> Option<usize> {
        self.files.get(n.checked_sub(self.file_start())?).copied()
    }
    pub fn get(&self, n: usize) -> Option<Cell<'_>> {
        let Some(pos) = n.checked_sub(usize::from(self.parent)) else {
            return Some(Cell::Up);
        };
        if let Some(folder) = self.folders.get(pos) {
            return Some(Cell::Folder(folder));
        }
        self.file(n).map(Cell::File)
    }
}
