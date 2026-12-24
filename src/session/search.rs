use super::Session;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Jpeg,
    Png,
    Gif,
    Webp,
    Heic,
    Tiff,
    Bmp,
    Ico,
    Other,
}

impl FileType {
    fn of(path: &Path) -> Self {
        use image::ImageFormat;
        let Some(ext) = path.extension() else {
            return Self::Other;
        };
        if ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif") {
            return Self::Heic;
        }
        match ImageFormat::from_extension(ext) {
            Some(ImageFormat::Jpeg) => Self::Jpeg,
            Some(ImageFormat::Png) => Self::Png,
            Some(ImageFormat::Gif) => Self::Gif,
            Some(ImageFormat::WebP) => Self::Webp,
            Some(ImageFormat::Tiff) => Self::Tiff,
            Some(ImageFormat::Bmp) => Self::Bmp,
            Some(ImageFormat::Ico) => Self::Ico,
            _ => Self::Other,
        }
    }
}

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Filter {
    pub text: String,
    pub types: Vec<FileType>,
    pub path: bool,
    pub case: bool,
}

impl Filter {
    fn accepts(&self, path: &Path) -> bool {
        if !self.types.is_empty() && !self.types.contains(&FileType::of(path)) {
            return false;
        }
        if self.text.is_empty() {
            return true;
        }
        let name = if self.path {
            path.as_os_str()
        } else {
            path.file_name().unwrap_or_default()
        }
        .to_string_lossy();
        if self.case {
            name.contains(&self.text)
        } else {
            name.to_lowercase().contains(&self.text)
        }
    }
}

pub(super) struct Search {
    filter: Filter,
    positions: Vec<usize>,
    scanned: usize,
    // Source slots are stable through order publications, including repeated paths.
    pub(super) by_source: Vec<Option<bool>>,
}

/// Published positions in the current order. Without a filter this is the identity map.
#[derive(Clone, Copy)]
pub struct Matches<'a> {
    positions: Option<&'a [usize]>,
    count: usize,
}

impl Matches<'_> {
    pub fn position(self, index: usize) -> Option<usize> {
        self.positions
            .map_or(Some(index), |p| p.binary_search(&index).ok())
    }

    // A rename may leave the current image between two matches.
    pub(super) fn adjacent(self, index: usize) -> Option<[usize; 2]> {
        let count = self.len();
        if count == 0 {
            return None;
        }
        let (next, at) = match self
            .positions
            .map_or(Ok(index), |p| p.binary_search(&index))
        {
            Ok(i) => (i + 1, i),
            Err(i) => (i, i),
        };
        Some([next % count, (at + count - 1) % count])
    }

    pub fn len(self) -> usize {
        self.positions.map_or(self.count, <[usize]>::len)
    }
    pub fn session_index(self, index: usize) -> usize {
        self.positions.map_or(index, |p| p[index])
    }
}

impl Session {
    pub(super) fn reorder_matches(&mut self) {
        if let Some(search) = &mut self.search {
            search.positions.clear();
            search.scanned = 0;
        }
    }

    pub fn matches(&self) -> Matches<'_> {
        Matches {
            positions: self.search.as_ref().map(|s| s.positions.as_slice()),
            count: self.len(),
        }
    }
    pub fn set_filter(&mut self, mut filter: Filter) {
        if !filter.case {
            filter.text = filter.text.to_lowercase();
        }
        self.search = (!filter.text.is_empty() || !filter.types.is_empty()).then(|| Search {
            filter,
            positions: Vec::new(),
            scanned: 0,
            by_source: Vec::new(),
        });
    }
    pub fn searching(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|search| search.scanned < self.len())
    }
    pub fn advance_search(&mut self) {
        use std::time::{Duration, Instant};
        let Some(mut search) = self.search.take() else {
            return;
        };
        let start = Instant::now();
        search.by_source.resize(self.images.len(), None);
        let end = self.len();
        let mut checked = 0;
        while search.scanned < end {
            let index = search.scanned;
            let source = self.source(index);
            let accepted = search.by_source[source].get_or_insert_with(|| {
                checked += 1;
                self.directory_error(source).is_none()
                    && search.filter.accepts(&self.images[source])
            });
            if *accepted {
                search.positions.push(index);
            }
            search.scanned += 1;
            if checked >= 65_536
                || (checked > 0
                    && checked % 256 == 0
                    && start.elapsed() >= Duration::from_millis(4))
            {
                break;
            }
        }
        self.search = Some(search);
    }
}
