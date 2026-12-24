use crate::discovery::Sort;
use std::{io, path::PathBuf};

pub const DEFAULT_MEMORY_BUDGET_MIB: u64 = 512;
pub const MIB: u64 = 1024 * 1024;

pub const THUMBNAIL_SIZES: [u32; 6] = [128, 192, 256, 320, 384, 512];

pub struct Preferences {
    pub directory_sort: Sort,
    pub show_file_info: bool,
    pub background: Background,
    pub background_color: [u8; 3],
    pub remember_recent_images: bool,
    pub thumbnail_size: u32,
    pub gallery_window_size: Option<[u32; 2]>,
    pub memory_budget_mib: u64,
    pub prefetch_backward: usize,
    pub prefetch_forward: usize,
}

#[derive(Clone)]
pub struct Store(PathBuf);

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn document(&self) -> io::Result<toml_edit::DocumentMut> {
        match std::fs::read_to_string(&self.0) {
            Ok(text) => text
                .parse()
                .map_err(|_| io::Error::other("invalid TOML in preferences.toml")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
            Err(e) => Err(e),
        }
    }

    pub fn read(&self) -> io::Result<Preferences> {
        let doc = self.document()?;
        Self::parse(&doc)
    }

    fn parse(doc: &toml_edit::DocumentMut) -> io::Result<Preferences> {
        let (background, background_color) = background::read(doc)?;
        let remember_recent_images = match doc.get("remember_recent_images") {
            None => true,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean remember_recent_images"))?,
        };
        let thumbnail_size = match doc.get("thumbnail_size") {
            None => 256,
            Some(item) => item
                .as_integer()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| THUMBNAIL_SIZES.contains(n))
                .ok_or_else(|| io::Error::other("unsupported thumbnail_size"))?,
        };
        let memory_budget_mib = match doc.get("memory_budget_mib") {
            None => DEFAULT_MEMORY_BUDGET_MIB,
            Some(item) => item
                .as_integer()
                .and_then(|n| u64::try_from(n).ok())
                .filter(|&n| n > 0 && n.checked_mul(MIB).is_some())
                .ok_or_else(|| io::Error::other("invalid memory_budget_mib"))?,
        };
        let prefetch_count = |key| match doc.get(key) {
            None => Ok(0),
            Some(item) => item
                .as_integer()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| io::Error::other(format!("invalid {key}"))),
        };
        let show_file_info = match doc.get("show_file_info") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean show_file_info"))?,
        };
        let directory_sort = match doc.get("directory_sort") {
            None => Sort::Original,
            Some(item) => item
                .as_str()
                .and_then(Sort::parse)
                .ok_or_else(|| io::Error::other("invalid directory_sort"))?,
        };
        Ok(Preferences {
            directory_sort,
            show_file_info,
            background,
            background_color,
            remember_recent_images,
            thumbnail_size,
            gallery_window_size: doc.get("gallery_window_size").and_then(|item| {
                let size = item.as_array()?;
                let dimension = |i| {
                    u32::try_from(size.get(i)?.as_integer()?)
                        .ok()
                        .filter(|&n| n > 0)
                };
                if size.len() != 2 {
                    return None;
                }
                Some([dimension(0)?, dimension(1)?])
            }),
            memory_budget_mib,
            prefetch_backward: prefetch_count("prefetch_backward")?,
            prefetch_forward: prefetch_count("prefetch_forward")?,
        })
    }

    pub fn set_directory_sort(&self, sort: Sort) -> io::Result<()> {
        self.save("directory_sort", toml_edit::value(sort.name()))
    }

    pub fn try_set_directory_sort(&self, sort: Sort) -> io::Result<()> {
        self.try_save("directory_sort", toml_edit::value(sort.name()))
    }

    pub fn try_set_thumbnail_size(&self, size: u32) -> io::Result<()> {
        self.try_save("thumbnail_size", toml_edit::value(i64::from(size)))
    }

    pub fn try_set_gallery_window_size(&self, size: [u32; 2]) -> io::Result<()> {
        if size.contains(&0) {
            return Err(io::Error::other("invalid gallery_window_size"));
        }
        let array = toml_edit::Array::from_iter(size.map(i64::from));
        self.try_save("gallery_window_size", toml_edit::value(array))
    }

    pub fn set_show_file_info(&self, enabled: bool) -> io::Result<()> {
        self.save("show_file_info", toml_edit::value(enabled))
    }

    pub fn set_history(&self, enabled: bool) -> io::Result<()> {
        self.set_history_generation(enabled).map(drop)
    }

    pub fn set_history_generation(&self, enabled: bool) -> io::Result<u128> {
        let _lock = self.lock()?;
        let mut doc = self.document()?;
        let previous = Self::parse(&doc)?.remember_recent_images;
        let generation = if !enabled || !previous {
            self.clear_history_locked()?
        } else {
            self.read_history(true)?.generation
        };
        doc["remember_recent_images"] = toml_edit::value(enabled);
        self.write_document(&doc)?;
        Ok(generation)
    }

    pub fn set_thumbnail_size(&self, size: u32) -> io::Result<()> {
        self.save("thumbnail_size", toml_edit::value(i64::from(size)))
    }

    pub fn set_memory_budget_mib(&self, size: i64) -> io::Result<()> {
        self.save("memory_budget_mib", toml_edit::value(size))
    }

    /// Keep the preference lock through the history write so disabling waits for
    /// any in-flight record. The callback must not re-enter a locking method.
    pub fn with_history_enabled(&self, record: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let _lock = self.lock()?;
        if self.read()?.remember_recent_images {
            record()?;
        }
        Ok(())
    }

    pub fn for_user() -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        let config =
            std::env::home_dir().map(|home| home.join("Library/Application Support/PureViewer"));
        #[cfg(not(target_os = "macos"))]
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
            .map(|dir| dir.join("pureviewer"));
        config
            .map(|dir| Self::new(dir.join("preferences.toml")))
            .ok_or_else(|| io::Error::other("no configuration directory"))
    }

    fn lock_file(&self) -> io::Result<std::fs::File> {
        use std::fs;
        let dir = self
            .0
            .parent()
            .ok_or_else(|| io::Error::other("missing configuration directory"))?;
        fs::create_dir_all(dir)?;
        fs::File::options()
            .create(true)
            .append(true)
            .open(dir.join(".preferences.lock"))
    }

    fn lock(&self) -> io::Result<std::fs::File> {
        let lock = self.lock_file()?;
        lock.lock()?;
        Ok(lock)
    }

    fn save(&self, key: &str, value: toml_edit::Item) -> io::Result<()> {
        self.update(|doc| doc[key] = value)
    }

    fn try_save(&self, key: &str, value: toml_edit::Item) -> io::Result<()> {
        let lock = self.lock_file()?;
        lock.try_lock().map_err(io::Error::from)?;
        self.update_locked(|doc| doc[key] = value)
    }

    fn update(&self, apply: impl FnOnce(&mut toml_edit::DocumentMut)) -> io::Result<()> {
        let _lock = self.lock()?;
        self.update_locked(apply)
    }

    fn update_locked(&self, apply: impl FnOnce(&mut toml_edit::DocumentMut)) -> io::Result<()> {
        let mut doc = self.document()?;
        Self::parse(&doc)?;
        apply(&mut doc);
        Self::parse(&doc)?;
        self.write_document(&doc)
    }

    fn write_document(&self, doc: &toml_edit::DocumentMut) -> io::Result<()> {
        use std::io::Write;
        let dir = self.0.parent().expect("lock requires parent");
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(doc.to_string().as_bytes())?;
        tmp.persist(&self.0)?;
        Ok(())
    }
}

mod background;
pub use background::{Background, hex_color, parse_color};

mod history;
pub use history::History;
