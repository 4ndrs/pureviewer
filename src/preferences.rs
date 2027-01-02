use crate::{discovery::Sort, shortcuts::Bindings};
use std::{io, path::PathBuf};

pub const VIDEO_SUPPORTED: bool = cfg!(any(target_os = "macos", feature = "video"));
pub const DEFAULT_MEMORY_BUDGET_MIB: u64 = 512;
pub const MIB: u64 = 1024 * 1024;

// Keep the original GIF preference names for all animated thumbnails so
// upgrades and older versions share one set of saved choices.
pub const DEFAULT_GIF_WORKERS: u32 = 4;
pub const GIF_WORKERS: [u32; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

pub const THUMBNAIL_SIZES: [u32; 6] = [128, 192, 256, 320, 384, 512];

pub const THUMBNAIL_SPACINGS: [(u32, &str); 3] =
    [(4, "Compact"), (8, "Comfortable"), (16, "Spacious")];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifPreviewLimit {
    Two,
    #[default]
    Four,
    Eight,
    Sixteen,
    All,
}

impl GifPreviewLimit {
    pub const ALL: [Self; 5] = [Self::Two, Self::Four, Self::Eight, Self::Sixteen, Self::All];

    pub fn count(self) -> Option<usize> {
        match self {
            Self::Two => Some(2),
            Self::Four => Some(4),
            Self::Eight => Some(8),
            Self::Sixteen => Some(16),
            Self::All => None,
        }
    }

    fn value(self) -> toml_edit::Value {
        match self.count() {
            Some(n) => (n as i64).into(),
            None => "all".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifThumbnails {
    #[default]
    Still,
    Hover,
    Selected,
    Visible,
}

impl GifThumbnails {
    pub const ALL: [Self; 4] = [Self::Still, Self::Hover, Self::Selected, Self::Visible];

    fn name(self) -> &'static str {
        match self {
            Self::Still => "still",
            Self::Hover => "hover",
            Self::Selected => "selected",
            Self::Visible => "visible",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabDots {
    #[default]
    GalleryAndEmpty,
    Always,
    AutoHide,
}

impl TabDots {
    pub const ALL: [Self; 3] = [Self::GalleryAndEmpty, Self::Always, Self::AutoHide];

    fn name(self) -> &'static str {
        match self {
            Self::GalleryAndEmpty => "gallery-and-empty",
            Self::Always => "always",
            Self::AutoHide => "auto-hide",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Auto,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Dark, Self::Light];

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

pub struct Preferences {
    pub shortcuts: Bindings,
    pub remember_picker_locations: bool,
    pub picker_generation: i64,
    pub restore_previous_tabs: bool,
    pub load_restored_tabs_on_selection: bool,
    pub recovery_generation: i64,
    pub fit_window_to_image: bool,
    pub gallery_frame: bool,
    #[cfg(target_os = "macos")]
    pub image_shadow: bool,
    pub video_playback: bool,
    pub libmpv_path: Option<String>,
    pub limit_video_resolution: bool,
    #[cfg(target_os = "macos")]
    pub skip_folder_rescans: bool,
    pub appearance: Appearance,
    pub gif_thumbnails: GifThumbnails,
    pub gif_preview_limit: GifPreviewLimit,
    pub gif_workers: u32,
    pub limit_large_gifs: bool,
    pub tab_dots: TabDots,
    pub directory_sort: Sort,
    pub show_file_info: bool,
    pub background: Background,
    pub background_color: [u8; 3],
    pub remember_recent_images: bool,
    pub thumbnail_size: u32,
    pub thumbnail_spacing: u32,
    pub gallery_window_size: Option<[u32; 2]>,
    pub memory_budget_mib: u64,
    pub prefetch_backward: usize,
    pub prefetch_forward: usize,
}

/// The subset edited together in Settings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub forward: usize,
    pub backward: usize,
    pub budget_mib: u64,
    pub thumbnail_size: u32,
    pub thumbnail_spacing: u32,
    pub remember_picker_locations: bool,
    pub picker_generation: i64,
    pub restore_previous_tabs: bool,
    pub load_restored_tabs_on_selection: bool,
    pub recovery_generation: i64,
    pub fit_window_to_image: bool,
    pub gallery_frame: bool,
    #[cfg(target_os = "macos")]
    pub image_shadow: bool,
    pub video_playback: bool,
    pub limit_video_resolution: bool,
    #[cfg(target_os = "macos")]
    pub skip_folder_rescans: bool,
    pub appearance: Appearance,
    pub gif_thumbnails: GifThumbnails,
    pub gif_preview_limit: GifPreviewLimit,
    pub gif_workers: u32,
    pub limit_large_gifs: bool,
    pub tab_dots: TabDots,
    pub directory_sort: Sort,
}

impl Settings {
    pub fn shortcut_conflict(
        &self,
        original: &Settings,
        previous: &Bindings,
        shortcuts: &Bindings,
    ) -> Option<String> {
        if VIDEO_SUPPORTED
            && self.video_playback
            && (!original.video_playback || previous != shortcuts)
        {
            shortcuts.video_conflict()
        } else {
            None
        }
    }
}

impl Preferences {
    pub fn settings(&self) -> Settings {
        Settings {
            forward: self.prefetch_forward,
            backward: self.prefetch_backward,
            budget_mib: self.memory_budget_mib,
            thumbnail_size: self.thumbnail_size,
            thumbnail_spacing: self.thumbnail_spacing,
            remember_picker_locations: self.remember_picker_locations,
            picker_generation: self.picker_generation,
            restore_previous_tabs: self.restore_previous_tabs,
            load_restored_tabs_on_selection: self.load_restored_tabs_on_selection,
            recovery_generation: self.recovery_generation,
            fit_window_to_image: self.fit_window_to_image,
            gallery_frame: self.gallery_frame,
            #[cfg(target_os = "macos")]
            image_shadow: self.image_shadow,
            video_playback: self.video_playback,
            limit_video_resolution: self.limit_video_resolution,
            #[cfg(target_os = "macos")]
            skip_folder_rescans: self.skip_folder_rescans,
            appearance: self.appearance,
            gif_thumbnails: self.gif_thumbnails,
            gif_preview_limit: self.gif_preview_limit,
            gif_workers: self.gif_workers,
            limit_large_gifs: self.limit_large_gifs,
            tab_dots: self.tab_dots,
            directory_sort: self.directory_sort,
        }
    }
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
        let choice = |key: &str, default, choices: &[u32]| match doc.get(key) {
            None => Ok(default),
            Some(item) => item
                .as_integer()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| choices.contains(n))
                .ok_or_else(|| io::Error::other(format!("unsupported {key}"))),
        };
        let thumbnail_size = choice("thumbnail_size", 256, &THUMBNAIL_SIZES)?;
        let thumbnail_spacing = choice(
            "thumbnail_spacing",
            4,
            &THUMBNAIL_SPACINGS.map(|(points, _)| points),
        )?;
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
        let fit_window_to_image = match doc.get("fit_window_to_image") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean fit_window_to_image"))?,
        };
        let gallery_frame = match doc.get("gallery_frame") {
            None => true,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean gallery_frame"))?,
        };
        #[cfg(target_os = "macos")]
        let image_shadow = match doc.get("image_shadow") {
            None => true,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean image_shadow"))?,
        };
        let video_playback = match doc.get("video_playback") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean video_playback"))?,
        };
        let limit_video_resolution = match doc.get("limit_video_resolution") {
            None => true,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean limit_video_resolution"))?,
        };
        #[cfg(target_os = "macos")]
        let skip_folder_rescans = match doc.get("skip_folder_rescans") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean skip_folder_rescans"))?,
        };
        let gif_thumbnails = match doc.get("gif_thumbnails") {
            None => GifThumbnails::default(),
            Some(item) => GifThumbnails::ALL
                .into_iter()
                .find(|mode| Some(mode.name()) == item.as_str())
                .ok_or_else(|| io::Error::other("invalid gif_thumbnails"))?,
        };
        let limit_large_gifs = match doc.get("limit_large_gifs") {
            None => true,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean limit_large_gifs"))?,
        };
        let gif_preview_limit = match doc.get("gif_preview_limit") {
            None => GifPreviewLimit::default(),
            Some(item) if item.as_str() == Some("all") => GifPreviewLimit::All,
            Some(item) => item
                .as_integer()
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|n| {
                    GifPreviewLimit::ALL
                        .into_iter()
                        .find(|limit| limit.count() == Some(n))
                })
                .ok_or_else(|| io::Error::other("invalid gif_preview_limit"))?,
        };
        let tab_dots = match doc.get("tab_dots") {
            None => TabDots::default(),
            Some(item) => TabDots::ALL
                .into_iter()
                .find(|mode| Some(mode.name()) == item.as_str())
                .ok_or_else(|| io::Error::other("invalid tab_dots"))?,
        };
        let appearance = match doc.get("appearance") {
            None => Appearance::Auto,
            Some(item) => Appearance::ALL
                .into_iter()
                .find(|mode| Some(mode.name()) == item.as_str())
                .ok_or_else(|| io::Error::other("invalid appearance"))?,
        };
        let load_restored_tabs_on_selection = match doc.get("load_restored_tabs_on_selection") {
            None => true,
            Some(item) => item.as_bool().ok_or_else(|| {
                io::Error::other("expected boolean load_restored_tabs_on_selection")
            })?,
        };
        let restore_previous_tabs = match doc.get("restore_previous_tabs") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean restore_previous_tabs"))?,
        };
        let remember_picker_locations = match doc.get("remember_picker_locations") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| io::Error::other("expected boolean remember_picker_locations"))?,
        };
        Ok(Preferences {
            shortcuts: Bindings::read(doc),
            remember_picker_locations,
            picker_generation: doc
                .get("picker_generation")
                .and_then(|v| v.as_integer())
                .unwrap_or_default(),
            restore_previous_tabs,
            load_restored_tabs_on_selection,
            recovery_generation: doc
                .get("recovery_generation")
                .and_then(|v| v.as_integer())
                .unwrap_or_default(),
            appearance,
            gif_thumbnails,
            gif_preview_limit,
            gif_workers: choice("gif_workers", DEFAULT_GIF_WORKERS, &GIF_WORKERS)?,
            limit_large_gifs,
            tab_dots,
            fit_window_to_image,
            gallery_frame,
            #[cfg(target_os = "macos")]
            image_shadow,
            video_playback,
            libmpv_path: doc
                .get("libmpv_path")
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| io::Error::other("expected string libmpv_path"))
                })
                .transpose()?,
            limit_video_resolution,
            #[cfg(target_os = "macos")]
            skip_folder_rescans,
            directory_sort,
            show_file_info,
            background,
            background_color,
            remember_recent_images,
            thumbnail_size,
            thumbnail_spacing,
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

    pub fn save_settings(&self, original: Settings, draft: Settings) -> io::Result<Settings> {
        let unchanged = Bindings::default();
        self.save_with_shortcuts(original, draft, &unchanged, &unchanged)
            .map(|p| p.settings())
    }

    pub fn save_with_shortcuts(
        &self,
        original: Settings,
        draft: Settings,
        previous: &Bindings,
        shortcuts: &Bindings,
    ) -> io::Result<Preferences> {
        self.save_dialog(original, draft, previous, shortcuts, None, None)
    }

    pub fn save_dialog(
        &self,
        original: Settings,
        draft: Settings,
        previous: &Bindings,
        shortcuts: &Bindings,
        previous_library: Option<&str>,
        library: Option<&str>,
    ) -> io::Result<Preferences> {
        let lock = self.lock_file()?;
        lock.try_lock().map_err(io::Error::from)?;
        let mut doc = self.document().map_err(|error| {
            if error.kind() == io::ErrorKind::Other {
                io::Error::new(io::ErrorKind::InvalidData, error)
            } else {
                error
            }
        })?;
        let saved =
            Self::parse(&doc).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let current = saved.settings();
        fn conflicts<T: Eq>(before: T, now: T, edit: T) -> bool {
            before != edit && before != now && now != edit
        }
        if conflicts(previous, &saved.shortcuts, shortcuts)
            || conflicts(previous_library, saved.libmpv_path.as_deref(), library)
            || conflicts(original.appearance, current.appearance, draft.appearance)
            || conflicts(
                original.gif_thumbnails,
                current.gif_thumbnails,
                draft.gif_thumbnails,
            )
            || conflicts(
                original.gif_preview_limit,
                current.gif_preview_limit,
                draft.gif_preview_limit,
            )
            || conflicts(original.gif_workers, current.gif_workers, draft.gif_workers)
            || conflicts(original.tab_dots, current.tab_dots, draft.tab_dots)
            || conflicts(original.forward, current.forward, draft.forward)
            || conflicts(original.backward, current.backward, draft.backward)
            || conflicts(original.budget_mib, current.budget_mib, draft.budget_mib)
            || conflicts(
                original.thumbnail_size,
                current.thumbnail_size,
                draft.thumbnail_size,
            )
            || conflicts(
                original.thumbnail_spacing,
                current.thumbnail_spacing,
                draft.thumbnail_spacing,
            )
            || conflicts(
                original.directory_sort,
                current.directory_sort,
                draft.directory_sort,
            )
        {
            return Err(io::Error::other(
                "Settings changed elsewhere. Reopen Settings to review.",
            ));
        }
        let clearing = original.restore_previous_tabs && !draft.restore_previous_tabs;
        let rollback = clearing.then(|| doc.clone());
        let mut replace = |key: &str, value: toml_edit::Value| {
            Self::replace_value(&mut doc, key, value);
        };
        if draft.forward != original.forward {
            replace("prefetch_forward", (draft.forward as i64).into());
        }
        if draft.backward != original.backward {
            replace("prefetch_backward", (draft.backward as i64).into());
        }
        if draft.budget_mib != original.budget_mib {
            replace("memory_budget_mib", (draft.budget_mib as i64).into());
        }
        if draft.thumbnail_size != original.thumbnail_size {
            replace("thumbnail_size", i64::from(draft.thumbnail_size).into());
        }
        if draft.thumbnail_spacing != original.thumbnail_spacing {
            replace(
                "thumbnail_spacing",
                i64::from(draft.thumbnail_spacing).into(),
            );
        }
        if draft.load_restored_tabs_on_selection != original.load_restored_tabs_on_selection {
            replace(
                "load_restored_tabs_on_selection",
                draft.load_restored_tabs_on_selection.into(),
            );
        }
        if draft.restore_previous_tabs != original.restore_previous_tabs {
            replace("restore_previous_tabs", draft.restore_previous_tabs.into());
            // Serialize clearing with every exit writer, including other processes.
            if !draft.restore_previous_tabs {
                replace("recovery_generation", fastrand::i64(..).into());
            }
        }
        if draft.fit_window_to_image != original.fit_window_to_image {
            replace("fit_window_to_image", draft.fit_window_to_image.into());
        }
        if draft.gallery_frame != original.gallery_frame {
            replace("gallery_frame", draft.gallery_frame.into());
        }
        #[cfg(target_os = "macos")]
        if draft.image_shadow != original.image_shadow {
            replace("image_shadow", draft.image_shadow.into());
        }
        if draft.limit_video_resolution != original.limit_video_resolution {
            replace(
                "limit_video_resolution",
                draft.limit_video_resolution.into(),
            );
        }
        #[cfg(target_os = "macos")]
        if draft.skip_folder_rescans != original.skip_folder_rescans {
            replace("skip_folder_rescans", draft.skip_folder_rescans.into());
        }
        if draft.video_playback != original.video_playback {
            replace("video_playback", draft.video_playback.into());
        }
        if draft.appearance != original.appearance {
            replace("appearance", draft.appearance.name().into());
        }
        if draft.gif_thumbnails != original.gif_thumbnails {
            replace("gif_thumbnails", draft.gif_thumbnails.name().into());
        }
        if draft.gif_workers != original.gif_workers {
            replace("gif_workers", i64::from(draft.gif_workers).into());
        }
        if draft.limit_large_gifs != original.limit_large_gifs {
            replace("limit_large_gifs", draft.limit_large_gifs.into());
        }
        if draft.gif_preview_limit != original.gif_preview_limit {
            replace("gif_preview_limit", draft.gif_preview_limit.value());
        }
        if draft.tab_dots != original.tab_dots {
            replace("tab_dots", draft.tab_dots.name().into());
        }
        if draft.directory_sort != original.directory_sort {
            replace("directory_sort", draft.directory_sort.name().into());
        }
        if draft.remember_picker_locations != original.remember_picker_locations {
            replace(
                "remember_picker_locations",
                draft.remember_picker_locations.into(),
            );
        }
        if (original.remember_picker_locations && !draft.remember_picker_locations)
            || draft.picker_generation != original.picker_generation
        {
            replace("picker_generation", fastrand::i64(..).into());
            doc.remove("file_picker_directory");
            doc.remove("folder_picker_directory");
        }
        if library != previous_library {
            if let Some(path) = library {
                if !std::path::Path::new(path).is_absolute() || path.contains('\0') {
                    return Err(io::Error::other("Choose an absolute libmpv path."));
                }
                Self::replace_value(&mut doc, "libmpv_path", path.into());
            } else {
                doc.remove("libmpv_path");
            }
        }
        if shortcuts != previous {
            shortcuts.write(previous, &mut doc)?;
        }
        // Validate the effective settings under lock, including edits from other windows.
        let current_keys = saved.shortcuts;
        let saved = Self::parse(&doc)?;
        if let Some(message) =
            saved
                .settings()
                .shortcut_conflict(&current, &current_keys, &saved.shortcuts)
        {
            return Err(io::Error::other(message));
        }
        if shortcuts != previous && &saved.shortcuts != shortcuts {
            return Err(io::Error::other(
                "Check conflicting shortcuts in preferences.toml.",
            ));
        }
        self.write_document(&doc)?;
        // Commit preferences before deleting the last good record. If
        // deletion fails, roll the edit back while still holding the lock.
        if let Some(previous) = rollback
            && let Err(error) = std::fs::remove_file(self.0.with_file_name("previous-tabs.json"))
            && error.kind() != io::ErrorKind::NotFound
        {
            self.write_document(&previous)?;
            return Err(error);
        }
        Ok(saved)
    }

    pub fn set_directory_sort(&self, sort: Sort) -> io::Result<()> {
        self.save("directory_sort", toml_edit::value(sort.name()))
    }

    pub fn try_set_directory_sort(&self, expected: Sort, sort: Sort) -> io::Result<Sort> {
        self.try_set_if_unchanged(
            expected,
            sort,
            |p| p.directory_sort,
            "directory_sort",
            sort.name().into(),
        )
    }

    pub fn try_set_thumbnail_size(&self, expected: u32, size: u32) -> io::Result<u32> {
        self.try_set_if_unchanged(
            expected,
            size,
            |p| p.thumbnail_size,
            "thumbnail_size",
            i64::from(size).into(),
        )
    }

    pub fn try_set_appearance(
        &self,
        expected: Appearance,
        requested: Appearance,
    ) -> io::Result<Appearance> {
        self.try_set_if_unchanged(
            expected,
            requested,
            |p| p.appearance,
            "appearance",
            requested.name().into(),
        )
    }

    /// Check only the edited field, under the same lock as Settings. Return the winning value.
    fn try_set_if_unchanged<T: Eq>(
        &self,
        expected: T,
        requested: T,
        field: fn(&Preferences) -> T,
        key: &str,
        value: toml_edit::Value,
    ) -> io::Result<T> {
        let lock = self.lock_file()?;
        lock.try_lock().map_err(io::Error::from)?;
        let mut doc = self.document()?;
        let current = field(&Self::parse(&doc)?);
        if current != expected || current == requested {
            return Ok(current);
        }
        Self::replace_value(&mut doc, key, value);
        Self::parse(&doc)?;
        self.write_document(&doc)?;
        Ok(requested)
    }

    fn replace_value(doc: &mut toml_edit::DocumentMut, key: &str, mut value: toml_edit::Value) {
        if let Some(old) = doc.get(key).and_then(toml_edit::Item::as_value) {
            *value.decor_mut() = old.decor().clone();
        }
        doc[key] = toml_edit::Item::Value(value);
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
        self.open_lock(".preferences.lock")
    }

    fn open_lock(&self, name: &str) -> io::Result<std::fs::File> {
        use std::fs;
        let dir = self
            .0
            .parent()
            .ok_or_else(|| io::Error::other("missing configuration directory"))?;
        fs::create_dir_all(dir)?;
        fs::File::options()
            .create(true)
            .append(true)
            .open(dir.join(name))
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

mod picker;
pub use picker::PickerKind;

mod history;
pub use history::History;

#[test]
fn previous_tabs_are_private_opt_in_atomic_and_cleared_on_disable() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let saved = dir.path().join("previous-tabs.json");
    let named = dir.path().join("saved-galleries.json");
    fs::write(&named, "named").unwrap();
    let off = store.read().unwrap().settings();
    assert!(!off.restore_previous_tabs);
    assert_eq!(
        store
            .save_previous_tabs(off.recovery_generation, b"ignored")
            .unwrap(),
        PreviousTabsWrite::Disabled
    );
    assert!(!saved.exists());
    let on = store
        .save_settings(
            off,
            Settings {
                restore_previous_tabs: true,
                ..off
            },
        )
        .unwrap();
    store
        .save_previous_tabs(on.recovery_generation, b"good")
        .unwrap();
    assert_eq!(
        fs::metadata(&saved).unwrap().permissions().mode() & 0o077,
        0
    );
    assert!(
        store
            .save_previous_tabs(on.recovery_generation, &vec![0; 2_000_000])
            .is_err()
    );
    assert_eq!(store.previous_tabs().unwrap().unwrap(), b"good");
    store.save_settings(on, off).unwrap();
    assert_eq!(
        store
            .save_previous_tabs(on.recovery_generation, b"late exit")
            .unwrap(),
        PreviousTabsWrite::Disabled
    );
    assert!(!saved.exists());
    let current = store.save_settings(off, on).unwrap();
    let written = store
        .save_previous_tabs(current.recovery_generation, b"current")
        .unwrap();
    let stale = store
        .save_previous_tabs(on.recovery_generation, b"stale")
        .unwrap();
    assert_eq!(written, PreviousTabsWrite::Saved);
    assert_eq!(stale, PreviousTabsWrite::StaleGeneration);
    assert_eq!(store.previous_tabs().unwrap().unwrap(), b"current");
    assert_eq!(fs::read(named).unwrap(), b"named");
}

#[derive(Debug, PartialEq, Eq)]
pub enum PreviousTabsWrite {
    Saved,
    Disabled,
    StaleGeneration,
}

const MAX_GALLERIES_BYTES: usize = 8 << 20;
const MAX_PREVIOUS_TABS_BYTES: usize = 1024 * 1024;
impl Store {
    pub fn previous_tabs(&self) -> io::Result<Option<Vec<u8>>> {
        if !self.read()?.restore_previous_tabs {
            return Ok(None);
        }
        self.read_tabs("previous-tabs.json", MAX_PREVIOUS_TABS_BYTES)
    }

    pub fn saved_galleries(&self) -> io::Result<Vec<u8>> {
        Ok(self
            .read_tabs("saved-galleries.json", MAX_GALLERIES_BYTES)?
            .unwrap_or_else(|| b"[]".to_vec()))
    }

    pub fn save_galleries(&self, original: &[u8], bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        if bytes.len() > MAX_GALLERIES_BYTES {
            return Err(io::Error::other("Saved galleries exceed 8 MiB"));
        }
        // Background history writes must not interrupt an explicit user save.
        let lock = self.open_lock(".saved-galleries.lock")?;
        lock.try_lock().map_err(io::Error::from)?;
        if self.saved_galleries()? != original {
            return Err(io::Error::other(
                "Saved galleries changed. Reopen Saved galleries and try again.",
            ));
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.0.parent().unwrap())?;
        tmp.write_all(bytes)?;
        tmp.persist(self.0.with_file_name("saved-galleries.json"))?;
        Ok(())
    }

    fn read_tabs(&self, name: &str, limit: usize) -> io::Result<Option<Vec<u8>>> {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        let file = match std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(self.0.with_file_name(name))
        {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Expected a regular file"));
        }
        let mut bytes = vec![];
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(io::Error::other("Tab data too large"));
        }
        Ok(Some(bytes))
    }

    pub fn save_previous_tabs(
        &self,
        generation: i64,
        bytes: &[u8],
    ) -> io::Result<PreviousTabsWrite> {
        use std::io::Write;
        if bytes.len() > MAX_PREVIOUS_TABS_BYTES {
            return Err(io::Error::other("Recovery file too large"));
        }
        // Another process can hold the preferences lock throughout
        // shutdown. Give a concurrent exit a chance to finish, then leave
        // the earlier record alone and release the closing window.
        let lock = self.lock_file()?;
        let started = std::time::Instant::now();
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock)
                    if started.elapsed() < std::time::Duration::from_millis(100) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
                Err(error) => return Err(error.into()),
            }
        }
        let current = self.read()?;
        if !current.restore_previous_tabs {
            return Ok(PreviousTabsWrite::Disabled);
        }
        if current.recovery_generation != generation {
            return Ok(PreviousTabsWrite::StaleGeneration);
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.0.parent().unwrap())?;
        tmp.write_all(bytes)?;
        tmp.flush()?;
        tmp.persist(self.0.with_file_name("previous-tabs.json"))?;
        Ok(PreviousTabsWrite::Saved)
    }
}

#[test]
fn failed_clear_reports_the_problem_and_concurrent_exits_keep_a_complete_record() {
    use std::{fs, thread};
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("preferences.toml"));
    let off = store.read().unwrap().settings();
    let on = store
        .save_settings(
            off,
            Settings {
                restore_previous_tabs: true,
                ..off
            },
        )
        .unwrap();
    let path = temp.path().join("previous-tabs.json");
    fs::create_dir(&path).unwrap();
    assert!(store.save_settings(on, off).is_err());
    assert!(store.read().unwrap().restore_previous_tabs);
    fs::remove_dir(&path).unwrap();
    thread::scope(|scope| {
        for byte in [1, 2] {
            let other = store.clone();
            scope.spawn(move || {
                other
                    .save_previous_tabs(on.recovery_generation, &vec![byte; 65536])
                    .unwrap()
            });
        }
    });
    let saved = store.previous_tabs().unwrap().unwrap();
    assert!(saved == vec![1; 65536] || saved == vec![2; 65536]);
}

#[test]
fn busy_preferences_cannot_stall_exit_or_replace_previous_tabs() {
    use std::{sync::mpsc, time::Duration};
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().join("preferences.toml"));
    let off = store.read().unwrap().settings();
    let on = store
        .save_settings(
            off,
            Settings {
                restore_previous_tabs: true,
                ..off
            },
        )
        .unwrap();
    store
        .save_previous_tabs(on.recovery_generation, b"good")
        .unwrap();
    let other = store.clone();
    let (sent, received) = mpsc::channel();
    store
        .with_history_enabled(|| {
            std::thread::spawn(move || {
                let _ = sent.send(other.save_previous_tabs(on.recovery_generation, b"late"));
            });
            assert!(
                received
                    .recv_timeout(Duration::from_secs(2))
                    .expect("window close stalled")
                    .is_err()
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(store.previous_tabs().unwrap().unwrap(), b"good");
}

#[test]
fn saved_galleries_reject_stale_windows_and_failed_writes_without_losing_data() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let first = Store::new(temp.path().join("preferences.toml"));
    let other = first.clone();
    let empty = first.saved_galleries().unwrap();
    let history_write = other.lock().unwrap();
    first.save_galleries(&empty, b"one").unwrap();
    drop(history_write);
    let original = other.saved_galleries().unwrap();
    first.save_galleries(&original, b"two").unwrap();
    assert!(other.save_galleries(&original, b"stale").is_err());
    assert!(first.save_galleries(b"two", &vec![0; 16 << 20]).is_err());
    assert_eq!(other.saved_galleries().unwrap(), b"two");
    assert!(first.previous_tabs().unwrap().is_none());
    assert_eq!(
        temp.path()
            .join("saved-galleries.json")
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o077,
        0
    );
}

#[test]
fn picker_locations_require_opt_in_and_disabling_erases_both() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let off = store.read().unwrap().settings();
    assert!(!off.remember_picker_locations);
    assert!(store.picker_location(PickerKind::File).unwrap().is_none());
    let on = store
        .save_settings(
            off,
            Settings {
                remember_picker_locations: true,
                ..off
            },
        )
        .unwrap();
    for (kind, name) in [(PickerKind::File, "files"), (PickerKind::Folder, "folders")] {
        let location = dir.path().join(name);
        store
            .record_picker_location(kind, on.picker_generation, &location, &mut None)
            .unwrap();
    }
    let reopened = Store::new(path.clone());
    for (kind, name) in [(PickerKind::File, "files"), (PickerKind::Folder, "folders")] {
        assert_eq!(
            reopened.picker_location(kind).unwrap(),
            Some((on.picker_generation, Some(dir.path().join(name))))
        );
    }
    let disabled = reopened.save_settings(on, off).unwrap();
    let enabled = reopened.save_settings(disabled, on).unwrap();
    for kind in [PickerKind::File, PickerKind::Folder] {
        assert_eq!(
            store.picker_location(kind).unwrap(),
            Some((enabled.picker_generation, None))
        );
    }
}

#[test]
fn shortcuts_save_atomically_with_settings_and_protect_concurrent_edits() {
    use crate::shortcuts::{Action, Chord};
    use egui::{Key, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "# keep this\n[shortcuts]\nfuture_action = ['B']").unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap();
    let mut draft = original.shortcuts.clone();
    let extra = Chord::new(Key::N, Modifiers::COMMAND | Modifiers::SHIFT);
    draft.edit(Action::NextImage, None, Some(extra)).unwrap();
    draft.edit(Action::PreviousImage, Some(0), None).unwrap();
    let before = original.settings();
    let mut settings = before;
    settings.thumbnail_spacing = 8;
    store
        .save_with_shortcuts(before, settings, &original.shortcuts, &draft)
        .unwrap();
    let current = Store::new(path.clone()).read().unwrap();
    assert_eq!(current.thumbnail_spacing, 8);
    assert_eq!(current.shortcuts.keys(Action::NextImage).len(), 3);
    assert_eq!(current.shortcuts.keys(Action::NextImage)[2], extra);
    assert!(current.shortcuts.keys(Action::PreviousImage).is_empty());
    let mut stale = original.shortcuts.clone();
    stale.edit(Action::NextImage, Some(0), None).unwrap();
    settings.forward = 1;
    assert!(
        store
            .save_with_shortcuts(before, settings, &original.shortcuts, &stale)
            .is_err()
    );
    assert_eq!(store.read().unwrap().prefetch_forward, 0);
    store
        .save_with_shortcuts(
            current.settings(),
            current.settings(),
            &draft,
            &original.shortcuts,
        )
        .unwrap();
    assert!(store.read().unwrap().shortcuts.is_default());
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("future_action"));
    assert!(text.contains("# keep this"));
}

#[test]
fn shortcut_edits_preserve_comments_and_unrelated_arrays() {
    use crate::shortcuts::{Action, Chord};
    use egui::{Key, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let untouched = "# other action\nprevious_image = [ 'P' ] # keep spacing";
    let header = "# alternatives\nnext_image  =  [";
    std::fs::write(
        &path,
        format!(
            "[shortcuts]\n{untouched}\n{header}\n  'N', # preferred\n  'Enter',\n] # keep this\n"
        ),
    )
    .unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap();
    let mut draft = original.shortcuts.clone();
    draft
        .edit(
            Action::NextImage,
            Some(0),
            Some(Chord::new(Key::J, Modifiers::NONE)),
        )
        .unwrap();
    store
        .save_with_shortcuts(
            original.settings(),
            original.settings(),
            &original.shortcuts,
            &draft,
        )
        .unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains(untouched), "{text}");
    assert!(text.contains(header));
    assert!(text.contains("# preferred"));
    assert!(text.contains("] # keep this"));
    assert_eq!(
        store.read().unwrap().shortcuts.keys(Action::NextImage)[0].key,
        Key::J
    );
}

#[test]
fn restoring_shortcuts_preserves_an_explicit_default_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let explicit = "next_image = ['Right','Enter'] # comment";
    std::fs::write(
        &path,
        format!("[shortcuts]\n{explicit}\nprevious_image = ['P']\n"),
    )
    .unwrap();
    let store = Store::new(path.clone());
    let original = store.read().unwrap();
    store
        .save_with_shortcuts(
            original.settings(),
            original.settings(),
            &original.shortcuts,
            &Bindings::default(),
        )
        .unwrap();
    assert!(store.read().unwrap().shortcuts.is_default());
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains(explicit));
    assert!(!text.contains("previous_image"));
}

#[test]
fn shortcut_symbol_suffixes_must_be_valid_and_leave_legacy_colon_keys_intact() {
    use crate::shortcuts::Action;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    for invalid in ["N:typo", "Backtick:two", "Backtick:", "N:<", "Mod+Slash:>"] {
        std::fs::write(&path, format!("[shortcuts]\nnext_image = ['{invalid}']\nprevious_image = [':', 'Shift+:']\nrotate_left = ['Shift+Backtick::']")).unwrap();
        let keys = store.read().unwrap().shortcuts;
        assert_eq!(keys.hint(Action::NextImage, false), "Right", "{invalid}");
        assert_eq!(
            keys.keys(Action::PreviousImage)
                .iter()
                .map(|k| k.label(false))
                .collect::<Vec<_>>(),
            [":", "Shift+:"]
        );
        assert_eq!(keys.hint(Action::RotateLeft, false), ":");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn skipping_folder_rescans_requires_an_explicit_boolean() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    std::fs::write(&path, "skip_folder_rescans='yes'").unwrap();
    assert!(store.read().is_err());
}

#[test]
fn enabling_video_requires_resolving_a_conflicting_shortcut_before_writing() {
    use crate::shortcuts::{Action, Chord};
    use egui::{Key, Modifiers};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    let store = Store::new(path.clone());
    let original = "[shortcuts]\nnext_image = ['J']\nvideo_mute = ['K']\n";
    std::fs::write(&path, original).unwrap();
    let prefs = store.read().unwrap();
    let mut draft = prefs.settings();
    draft.video_playback = true;
    let saving = store.save_settings(prefs.settings(), draft);
    if !VIDEO_SUPPORTED {
        saving.unwrap();
        return;
    }
    let Err(err) = saving else {
        panic!("video silently took a shortcut")
    };
    let why = err.to_string();
    for label in ["J", "Next Image", "Seek Backward", "Shortcuts"] {
        assert!(why.contains(label), "{why}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    let mut keys = prefs.shortcuts.clone();
    keys.edit(
        Action::NextImage,
        Some(0),
        Some(Chord::new(Key::N, Modifiers::NONE)),
    )
    .unwrap();
    store
        .save_with_shortcuts(prefs.settings(), draft, &prefs.shortcuts, &keys)
        .unwrap();
    let saved = store.read().unwrap();
    assert!(saved.video_playback);
    assert_eq!(saved.shortcuts.keys(Action::NextImage)[0].key, Key::N);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("video_mute = ['K']")
    );
}
