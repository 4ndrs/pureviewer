use super::Session;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FileType {
    Jpeg,
    Png,
    Gif,
    Webp,
    Heic,
    Tiff,
    Bmp,
    Ico,
    Webm,
    Mp4,
    Mov,
    Mkv,
    Other,
}

impl FileType {
    pub fn available(&self) -> bool {
        match self {
            Self::Heic => cfg!(heic_decoder),
            Self::Webm | Self::Mp4 | Self::Mov | Self::Mkv => crate::video::enabled(),
            _ => true,
        }
    }

    fn of(path: &Path) -> Self {
        use image::ImageFormat;
        let Some(ext) = path.extension() else {
            return Self::Other;
        };
        if Self::Heic.available()
            && (ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif"))
        {
            return Self::Heic;
        }
        match crate::video::format(path) {
            Some("webm") => return Self::Webm,
            Some("mp4") => return Self::Mp4,
            Some("mov") => return Self::Mov,
            Some("mkv") => return Self::Mkv,
            _ => {}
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

#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Filter {
    pub text: String,
    pub types: Vec<FileType>,
    pub path: bool,
    pub case: bool,
}

impl Filter {
    pub fn searches_names(&self) -> bool {
        !self.path && !self.text.is_empty()
    }

    fn accepts(&self, path: &Path, folder_match: &impl Fn(&Path, &Filter) -> bool) -> bool {
        if !self.types.is_empty() && !self.types.contains(&FileType::of(path)) {
            return false;
        }
        if self.text.is_empty() {
            return true;
        }
        if self.path {
            return self.matches_name(path.as_os_str());
        }
        self.matches_name(path.file_name().unwrap_or_default()) || folder_match(path, self)
    }

    pub fn matches_name(&self, name: &std::ffi::OsStr) -> bool {
        let name = name.to_string_lossy();
        if self.case {
            name.contains(&self.text)
        } else {
            name.to_lowercase().contains(&self.text)
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum SearchSelection {
    // Text edits leave the published results available for navigation.
    Follow,
    // After an order or view change, wait for the real neighbors.
    Restore,
}

pub(super) struct Search {
    filter: Filter,
    positions: Vec<usize>,
    scanned: usize,
    selection: Option<SearchSelection>,
    pub(super) pending_step: Option<eframe::egui::Key>,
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
            search.selection = Some(SearchSelection::Restore);
        }
    }

    pub fn match_position_of(&self, occurrence: (u64, usize)) -> Option<usize> {
        self.matches().position(self.position_of(occurrence)?)
    }

    pub fn matches(&self) -> Matches<'_> {
        Matches {
            positions: self.search.as_ref().map(|s| s.positions.as_slice()),
            count: self.len(),
        }
    }
    // A folder listing already contains just the direct search matches,
    // in session order. Reuse it for stepping and prefetch, including wrap.
    pub(super) fn navigation_matches<'a>(&'a self, files: Option<&'a [usize]>) -> Matches<'a> {
        match files {
            None => self.matches(),
            Some(files) => Matches {
                positions: Some(files),
                count: files.len(),
            },
        }
    }

    pub fn set_filter(&mut self, mut filter: Filter) {
        // Keep unavailable choices in the saved tab, but never hide results behind an invisible filter.
        filter.types.retain(FileType::available);
        if !filter.case {
            filter.text = filter.text.to_lowercase();
        }
        self.search = (!filter.text.is_empty() || !filter.types.is_empty()).then(|| Search {
            filter,
            positions: Vec::new(),
            scanned: 0,
            selection: None,
            pending_step: None,
            by_source: Vec::new(),
        });
    }
    pub fn keep_search_selection(&mut self, selection: SearchSelection) {
        if let Some(search) = &mut self.search {
            search.selection = Some(selection);
        }
    }

    pub fn cancel_pending_step(&mut self) {
        if let Some(search) = &mut self.search {
            search.pending_step = None;
        }
    }

    pub fn searching(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|search| search.scanned < self.len())
    }
    // Coalesce another sort publication or folder change while rebuilding the
    // last one. Otherwise every incoming batch could restart the scan at zero.
    pub fn reordering_matches(&self) -> bool {
        self.search
            .as_ref()
            .is_some_and(|s| s.selection == Some(SearchSelection::Restore))
            && self.searching()
    }

    pub fn advance_search(&mut self) {
        self.advance_search_with_folders(|_, _| false);
    }

    pub fn advance_search_with_folders(&mut self, folder_match: impl Fn(&Path, &Filter) -> bool) {
        use std::time::{Duration, Instant};
        let Some(mut search) = self.search.take() else {
            return;
        };
        let start = Instant::now();
        search.by_source.resize(self.images.len(), None);
        let count = self.len();
        let end = count.min(search.scanned + 65_536);
        // Keep a known selection past the scanned prefix at the tail until
        // we reach its actual rank, without duplicating it on the next pass.
        if search
            .positions
            .last()
            .is_some_and(|&i| i >= search.scanned)
        {
            search.positions.pop();
        }
        let mut accepts = |index| {
            let source = self.source(index);
            *search.by_source[source].get_or_insert_with(|| {
                self.directory_error(source).is_none()
                    && search.filter.accepts(&self.images[source], &folder_match)
            })
        };
        while search.scanned < end {
            let stop = (search.scanned + 256).min(end);
            for index in search.scanned..stop {
                if accepts(index) {
                    search.positions.push(index);
                }
            }
            search.scanned = stop;
            if start.elapsed() >= Duration::from_millis(4) {
                break;
            }
        }
        if search.selection.is_some()
            && self.index >= search.scanned
            && self.index < count
            && accepts(self.index)
        {
            search.positions.push(self.index);
        }
        if search.scanned == count {
            search.selection = None;
        }
        self.search = Some(search);
    }
}
