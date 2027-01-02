use egui::{Key, Modifiers};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chord {
    pub key: Key,
    pub modifiers: Modifiers,
    // Presentation only. Dispatch and conflicts use the original key and modifiers.
    symbol: Option<char>,
}

impl Chord {
    pub const fn new(key: Key, modifiers: Modifiers) -> Self {
        let mut modifiers = modifiers;
        // A plus may require Shift, depending on keyboard layout.
        if matches!(key, Key::Plus) {
            modifiers.shift = false;
        }
        // A physical Ctrl+Tab may also carry the logical command flag.
        if matches!(key, Key::Tab) && modifiers.ctrl && !modifiers.mac_cmd {
            modifiers.command = false;
        }
        modifiers.command |= if cfg!(target_os = "macos") {
            modifiers.mac_cmd
        } else {
            modifiers.ctrl
        };
        modifiers.mac_cmd = false;
        if !cfg!(target_os = "macos") {
            modifiers.ctrl = false;
        }
        Self {
            key,
            modifiers,
            symbol: None,
        }
    }

    fn same_input(self, other: Self) -> bool {
        self.key == other.key && self.modifiers == other.modifiers
    }

    pub fn with_punctuation(mut self, text: &str) -> Self {
        let fallback = self.key.symbol_or_name();
        if (self.modifiers.is_none() || self.modifiers == Modifiers::SHIFT)
            && (matches!(self.key, Key::IntlBackslash | Key::Minus | Key::Quote)
                || (fallback.len() == 1 && fallback.as_bytes()[0].is_ascii_punctuation()))
            && let [symbol] = text.as_bytes()
            && symbol.is_ascii_punctuation()
            && text != fallback
            && !(self.key == Key::Minus && text == "-")
        {
            self.symbol = Some(char::from(*symbol));
        }
        self
    }

    fn parse(value: &str) -> Option<Self> {
        // A literal colon can itself be the key in older preferences.
        let (value, symbol) = value
            .split_once(':')
            .filter(|(key, _)| !key.is_empty() && !key.ends_with('+'))
            .map_or((value, None), |(key, symbol)| (key, Some(symbol)));
        let mut modifiers = Modifiers::NONE;
        let mut parts = value.split('+');
        let key = Key::from_name(parts.next_back()?)?;
        for part in parts {
            modifiers |= match part {
                "Shift" => Modifiers::SHIFT,
                "Mod" => Modifiers::COMMAND,
                "Alt" => Modifiers::ALT,
                "Ctrl" => Modifiers::CTRL,
                _ => return None,
            };
        }
        let chord = Self::new(key, modifiers);
        let Some(symbol) = symbol else {
            return Some(chord);
        };
        let labeled = chord.with_punctuation(symbol);
        labeled.symbol.is_some().then_some(labeled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Image,
    Gallery,
    Both,
    Video,
}

impl Scope {
    // Video uses image navigation, but its playback keys never apply to a still or GIF.
    pub fn accepts(self, action: Self) -> bool {
        match self {
            Self::Video => action != Self::Gallery,
            Self::Both => action != Self::Video,
            Self::Gallery | Self::Image => action == self || action == Self::Both,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Image => "Image view",
            Self::Gallery => "Gallery",
            Self::Both => "Both views",
            Self::Video => "Video",
        }
    }
}

const fn plain(key: Key) -> Chord {
    Chord {
        key,
        modifiers: Modifiers::NONE,
        symbol: None,
    }
}
const fn navigation(key: Key) -> Chord {
    if cfg!(target_os = "macos") {
        primary(key)
    } else {
        Chord {
            modifiers: Modifiers::ALT,
            ..plain(key)
        }
    }
}

const fn primary(key: Key) -> Chord {
    Chord {
        key,
        modifiers: Modifiers::COMMAND,
        symbol: None,
    }
}

const fn ctrl_tab(shift: bool) -> Chord {
    Chord::new(
        Key::Tab,
        Modifiers {
            shift,
            ..Modifiers::CTRL
        },
    )
}

macro_rules! actions {
    ($($action:ident, $scope:ident, $id:literal, $name:literal, [$($key:expr),+];)+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, Hash)]
        pub enum Action { $($action),+ }

        impl Action {
            pub const ALL: &'static [Self] = &[$(Self::$action),+];
            pub fn defaults(self) -> &'static [Chord] {
                match self { $(Self::$action => const { &[$($key),+] }),+ }
            }
            pub fn scope(self) -> Scope {
                match self { $(Self::$action => Scope::$scope),+ }
            }
            pub fn name(self) -> &'static str {
                match self { $(Self::$action => $name),+ }
            }
            fn id(self) -> &'static str {
                match self { $(Self::$action => $id),+ }
            }
        }
    }
}

actions! {
    NextImage, Image, "next_image", "Next Image", [plain(Key::ArrowRight), plain(Key::Enter)];
    PreviousImage, Image, "previous_image", "Previous Image", [plain(Key::ArrowLeft)];
    RotateRight, Image, "rotate_right", "Rotate Right", [plain(Key::R)];
    RotateLeft, Image, "rotate_left", "Rotate Left", [Chord { modifiers: Modifiers::SHIFT, ..plain(Key::R) }];
    Fit, Image, "fit", "Fit to Window", [plain(Key::Num0)];
    Actual, Image, "actual", "Actual Size", [plain(Key::Num1)];
    ZoomIn, Image, "zoom_in", "Zoom In", [plain(Key::ArrowUp), plain(Key::Plus)];
    ZoomOut, Image, "zoom_out", "Zoom Out", [plain(Key::ArrowDown), plain(Key::Minus)];
    OpenThumbnail, Gallery, "open_thumbnail", "Open Highlighted Thumbnail", [plain(Key::Enter)];
    Right, Gallery, "move_right", "Move Right", [plain(Key::ArrowRight)];
    Left, Gallery, "move_left", "Move Left", [plain(Key::ArrowLeft)];
    Up, Gallery, "move_up", "Move Up", [plain(Key::ArrowUp)];
    Down, Gallery, "move_down", "Move Down", [plain(Key::ArrowDown)];
    ToggleFolderView, Gallery, "toggle_folder_view", "Toggle Folder View", [plain(Key::D)];
    GalleryBack, Gallery, "gallery_back", "Back", [navigation(Key::ArrowLeft)];
    GalleryForward, Gallery, "gallery_forward", "Forward", [navigation(Key::ArrowRight)];
    GalleryUp, Gallery, "gallery_up", "Up", [navigation(Key::ArrowUp)];
    Search, Gallery, "search_gallery", "Search Gallery", [plain(Key::Slash), primary(Key::F)];
    FileInfo, Both, "file_info", "Show File Info", [plain(Key::I)];
    Gallery, Both, "toggle_gallery", "Toggle Gallery", [plain(Key::G)];
    OpenFile, Both, "open_file", "Open File", [primary(Key::O)];
    OpenFolder, Both, "open_folder", "Open Folder", [Chord { modifiers: Modifiers::COMMAND.plus(Modifiers::SHIFT), ..plain(Key::O) }];
    NewTab, Both, "new_tab", "New Tab", [primary(Key::T)];
    ReopenClosedTab, Both, "reopen_closed_tab", "Reopen Closed Tab", [Chord { modifiers: Modifiers::COMMAND.plus(Modifiers::SHIFT), ..plain(Key::T) }];
    NextTab, Both, "next_tab", "Next Tab", [ctrl_tab(false)];
    PreviousTab, Both, "previous_tab", "Previous Tab", [ctrl_tab(true)];
    CloseTab, Both, "close_tab", "Close Tab", [primary(Key::W)];
    Tab1, Both, "tab_1", "Switch to Tab 1", [navigation(Key::Num1)];
    Tab2, Both, "tab_2", "Switch to Tab 2", [navigation(Key::Num2)];
    Tab3, Both, "tab_3", "Switch to Tab 3", [navigation(Key::Num3)];
    Tab4, Both, "tab_4", "Switch to Tab 4", [navigation(Key::Num4)];
    Tab5, Both, "tab_5", "Switch to Tab 5", [navigation(Key::Num5)];
    Tab6, Both, "tab_6", "Switch to Tab 6", [navigation(Key::Num6)];
    Tab7, Both, "tab_7", "Switch to Tab 7", [navigation(Key::Num7)];
    Tab8, Both, "tab_8", "Switch to Tab 8", [navigation(Key::Num8)];
    LastTab, Both, "last_tab", "Switch to Last Tab", [navigation(Key::Num9)];
    Settings, Both, "settings", "Settings…", [primary(Key::Comma)];
    Refresh, Both, "refresh", "Refresh", [plain(Key::F5)];
    VideoPlayPause, Video, "video_play_pause", "Play/Pause", [plain(Key::Space)];
    VideoSeekBack, Video, "video_seek_backward", "Seek Backward 5 Seconds", [plain(Key::J)];
    VideoSeekForward, Video, "video_seek_forward", "Seek Forward 5 Seconds", [plain(Key::L)];
    VideoPreviousFrame, Video, "video_previous_frame", "Previous Frame", [plain(Key::Comma)];
    VideoNextFrame, Video, "video_next_frame", "Next Frame", [plain(Key::Period)];
    VideoMute, Video, "video_mute", "Mute", [plain(Key::M)];
    VideoSubtitles, Video, "video_subtitles", "Toggle Subtitles", [plain(Key::V)];
}

impl Action {
    pub const NUMBERED_TABS: [Self; 8] = [
        Self::Tab1,
        Self::Tab2,
        Self::Tab3,
        Self::Tab4,
        Self::Tab5,
        Self::Tab6,
        Self::Tab7,
        Self::Tab8,
    ];
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Bindings(Arc<BTreeMap<Action, Vec<Chord>>>);

impl Bindings {
    pub(crate) fn read(doc: &toml_edit::DocumentMut) -> Self {
        let mut result = Self::default();
        for &action in Action::ALL {
            if let Some(keys) = doc
                .get("shortcuts")
                .and_then(|t| t.get(action.id()))
                .and_then(|v| v.as_array())
                && let Some(chords) = keys
                    .iter()
                    .map(|k| Chord::parse(k.as_str()?))
                    .collect::<Option<Vec<_>>>()
                && chords != action.defaults()
            {
                Arc::make_mut(&mut result.0).insert(action, chords);
            }
        }
        // Validate the completed set so swaps are independent of file order.
        // Check defaults too: an earlier override can shadow a later default.
        if result.is_default() {
            return result;
        }
        // An older binding can already own a new default.
        // Leave only that new default unassigned, preserving the user's keys.
        for action in [
            Action::ToggleFolderView,
            Action::GalleryBack,
            Action::GalleryForward,
            Action::GalleryUp,
            Action::ReopenClosedTab,
            Action::LastTab,
        ]
        .into_iter()
        .chain(Action::NUMBERED_TABS)
        {
            if doc["shortcuts"].get(action.id()).is_none()
                && result.0.iter().any(|(other, keys)| {
                    (action.scope() == Scope::Both || action.scope().accepts(other.scope()))
                        && keys.iter().any(|key| key.same_input(action.defaults()[0]))
                })
            {
                Arc::make_mut(&mut result.0).insert(action, Vec::new());
            }
        }
        for &action in Action::ALL {
            let keys = result.keys(action);
            for (index, &key) in keys.iter().enumerate() {
                let owner = if action.scope() == Scope::Video {
                    result.video_action(key)
                } else {
                    result.resolve(action.scope(), key)
                };
                if key.reserved(action.scope()).is_some()
                    || keys[..index].iter().any(|other| other.same_input(key))
                    || owner != Some(action)
                {
                    return Self::default();
                }
            }
        }
        result
    }

    pub fn is_default(&self) -> bool {
        self.0.is_empty()
    }

    pub fn restored(&self, video: bool) -> Self {
        if video {
            return Self::default();
        }
        let mut reset = self.clone();
        Arc::make_mut(&mut reset.0).retain(|a, _| a.scope() == Scope::Video);
        reset
    }

    pub fn keys(&self, action: Action) -> &[Chord] {
        self.0.get(&action).map_or(action.defaults(), Vec::as_slice)
    }

    // Read video bindings independently so an inactive shortcut or an older
    // image binding cannot make the rest of the user's preferences disappear.
    fn video_action(&self, chord: Chord) -> Option<Action> {
        self.find_action(chord, |scope| scope == Scope::Video)
    }

    pub fn video_conflict(&self) -> Option<String> {
        if self.is_default() {
            return None;
        }
        for &action in Action::ALL {
            if action.scope() != Scope::Video {
                continue;
            }
            for &key in self.keys(action) {
                if let Some(other) = self.resolve(Scope::Image, key) {
                    return Some(format!(
                        "{} is assigned to {} and {}. Change one in Shortcuts before saving.",
                        key.label(false),
                        other.name(),
                        action.name()
                    ));
                }
            }
        }
        None
    }

    pub fn resolve(&self, scope: Scope, chord: Chord) -> Option<Action> {
        self.find_action(chord, |candidate| scope.accepts(candidate))
    }

    fn find_action(&self, chord: Chord, accepts: impl Fn(Scope) -> bool) -> Option<Action> {
        Action::ALL.iter().copied().find(|&action| {
            accepts(action.scope()) && self.keys(action).iter().any(|key| key.same_input(chord))
        })
    }
}

impl Chord {
    pub fn label(self, native: bool) -> String {
        if let Some(symbol) = self.symbol {
            return symbol.to_string();
        }
        let mac = cfg!(target_os = "macos");
        let mut label = String::new();
        if self.modifiers.ctrl {
            label.push_str(if native { "⌃" } else { "Ctrl+" });
        }
        if self.modifiers.alt {
            label.push_str(if native {
                "⌥"
            } else if mac {
                "Option+"
            } else {
                "Alt+"
            });
        }
        if self.modifiers.command && !mac {
            label.push_str("Ctrl+");
        }
        if self.modifiers.shift {
            label.push_str(if native { "⇧" } else { "Shift+" });
        }
        if self.modifiers.command && mac {
            label.push('⌘');
        }
        label.push_str(match self.key {
            Key::Tab if native => "⇥",
            Key::ArrowUp if native => "↑",
            Key::ArrowDown if native => "↓",
            Key::ArrowLeft if native => "←",
            Key::ArrowRight if native => "→",
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => self.key.name(),
            _ => self.key.symbol_or_name(),
        });
        label
    }
}

impl Bindings {
    pub fn hint(&self, action: Action, native: bool) -> String {
        let keys = self.keys(action);
        let preferred = if matches!(action, Action::ZoomIn | Action::ZoomOut | Action::Search) {
            keys.get(1).filter(|key| **key == action.defaults()[1])
        } else {
            None
        };
        preferred
            .or_else(|| keys.first())
            .map_or_else(String::new, |key| key.label(native))
    }
}

impl Chord {
    pub fn modifier_only(self) -> bool {
        use Key::*;
        matches!(
            self.key,
            ShiftLeft
                | ShiftRight
                | ControlLeft
                | ControlRight
                | AltLeft
                | AltRight
                | SuperLeft
                | SuperRight
        )
    }

    pub fn reserved(self, scope: Scope) -> Option<&'static str> {
        use Key::*;
        let m = self.modifiers;
        let mac = cfg!(target_os = "macos");
        match self.key {
            _ if self.modifier_only() => Some("combining with another key"),
            Tab if m == ctrl_tab(m.shift).modifiers => None,
            Escape | Tab | F6 => Some("navigation and focus"),
            Copy | Paste | Cut => Some("text editing"),
            A | C | V | X | Y | Z if m.command => Some("text editing"),
            K if scope == Scope::Video && m == Modifiers::COMMAND.plus(Modifiers::SHIFT) => {
                Some("Tab Manager")
            }
            K if m == Modifiers::COMMAND => Some("saved galleries"),
            T if m == Modifiers::SHIFT => Some("window pinning"),
            F | Q if m.is_none() => Some("window controls"),
            Q | M | H | Backtick | Space if mac && m.command => Some("macOS"),
            F4 if !mac && m.alt => Some("window controls"),
            R if mac && m == Modifiers::COMMAND.plus(Modifiers::SHIFT) => Some("Hard Refresh"),
            F5 if !mac && m == Modifiers::COMMAND => Some("Hard Refresh"),
            Home if m.is_none() => Some("playback or gallery navigation"),
            Space | Comma | Period
                if matches!(scope, Scope::Image | Scope::Both) && m.is_none() =>
            {
                Some("playback")
            }
            End | PageUp | PageDown if scope.accepts(Scope::Gallery) && m.is_none() => {
                Some("gallery navigation")
            }
            Minus | Plus | Equals if scope.accepts(Scope::Gallery) => Some("thumbnail size"),
            _ => None,
        }
    }
}

impl Chord {
    fn storage(self) -> String {
        let mut text = String::new();
        for (on, name) in [
            (self.modifiers.command, "Mod+"),
            (self.modifiers.ctrl, "Ctrl+"),
            (self.modifiers.alt, "Alt+"),
            (self.modifiers.shift, "Shift+"),
        ] {
            if on {
                text.push_str(name);
            }
        }
        text.push_str(self.key.name());
        if let Some(symbol) = self.symbol {
            text.push(':');
            text.push(symbol);
        }
        text
    }
}

impl Bindings {
    pub fn check(&self, action: Action, slot: Option<usize>, key: Chord) -> Result<(), String> {
        self.check_for(action, slot, key, false)
    }

    pub fn check_for(
        &self,
        action: Action,
        slot: Option<usize>,
        key: Chord,
        video: bool,
    ) -> Result<(), String> {
        // Re-recording an existing shortcut can update its layout symbol.
        if let Some(old) = slot.and_then(|index| self.keys(action).get(index))
            && old.same_input(key)
            && *old != key
        {
            return Ok(());
        }
        if let Some(reason) = key.reserved(action.scope()) {
            return Err(format!("{} is reserved for {reason}.", key.label(false)));
        }
        let conflict = self.resolve(action.scope(), key).or_else(|| {
            if video && action.scope() != Scope::Gallery {
                self.video_action(key)
            } else {
                None
            }
        });
        if let Some(other) = conflict {
            return Err(format!(
                "{} is already assigned to {} in {}.",
                key.label(false),
                other.name(),
                other.scope().name().to_lowercase()
            ));
        }
        Ok(())
    }

    pub fn edit(
        &mut self,
        action: Action,
        slot: Option<usize>,
        key: Option<Chord>,
    ) -> Result<(), String> {
        if let Some(key) = key {
            self.check(action, slot, key)?;
        }
        let mut keys = self.keys(action).to_vec();
        if let Some(index) = slot {
            if index >= keys.len() {
                return Err("This shortcut has changed.".into());
            }
            keys.remove(index);
        }
        if let Some(key) = key {
            keys.insert(slot.unwrap_or(keys.len()), key);
        }
        let overrides = Arc::make_mut(&mut self.0);
        if keys == action.defaults() {
            overrides.remove(&action);
        } else {
            overrides.insert(action, keys);
        }
        Ok(())
    }

    pub(crate) fn write(
        &self,
        previous: &Self,
        doc: &mut toml_edit::DocumentMut,
    ) -> std::io::Result<()> {
        if !doc.contains_key("shortcuts") {
            doc["shortcuts"] = toml_edit::Item::Table(Default::default());
        }
        let table = doc["shortcuts"]
            .as_table_like_mut()
            .ok_or_else(|| std::io::Error::other("expected shortcuts table"))?;
        for &action in Action::ALL {
            // Persist an implicit migration even if only its former owner
            // changed. Otherwise the newly freed default returns on reload.
            let implicit = self.0.contains_key(&action) && !table.contains_key(action.id());
            if !implicit && self.keys(action) == previous.keys(action) {
                continue;
            }
            // An explicitly restored default may overlap a hidden video
            // key. Keep it explicit so migration won't unassign it again.
            let keys = self.keys(action);
            if keys == action.defaults()
                && !(action.scope() == Scope::Both
                    && keys.iter().any(|&key| self.video_action(key).is_some()))
            {
                table.remove(action.id());
                continue;
            }
            // Edit existing arrays in place. Replacing the whole table entry
            // discards both the key's leading comments and the array's suffix.
            let Some(array) = table
                .get_mut(action.id())
                .and_then(|item| item.as_array_mut())
            else {
                let array = toml_edit::Array::from_iter(keys.iter().copied().map(Chord::storage));
                table.insert(action.id(), toml_edit::value(array));
                continue;
            };
            while array.len() > keys.len() {
                array.remove(array.len() - 1);
            }
            for (index, &key) in keys.iter().enumerate() {
                if index == array.len() {
                    array.push(key.storage());
                } else if array
                    .get(index)
                    .and_then(|v| v.as_str())
                    .and_then(Chord::parse)
                    != Some(key)
                {
                    array.replace(index, key.storage());
                }
            }
        }
        if table.is_empty() {
            doc.remove("shortcuts");
        }
        Ok(())
    }
}

#[test]
fn video_keys_overlap_image_and_shared_actions_but_can_be_reused_in_the_gallery() {
    let mut keys = Bindings::default();
    let k = plain(Key::K);
    assert!(
        keys.check(Action::VideoMute, None, primary(Key::K))
            .is_err()
    );
    keys.edit(Action::VideoMute, Some(0), Some(k)).unwrap();
    for action in [Action::NextImage, Action::FileInfo] {
        assert!(keys.check_for(action, None, k, true).is_err());
        assert!(keys.check_for(action, None, k, false).is_ok());
        assert!(
            keys.check(Action::VideoMute, None, action.defaults()[0])
                .is_err()
        );
    }
    keys.edit(Action::Left, None, Some(k)).unwrap();
    assert_eq!(keys.resolve(Scope::Gallery, k), Some(Action::Left));
    assert_eq!(keys.resolve(Scope::Video, k), Some(Action::VideoMute));
    assert_eq!(keys.resolve(Scope::Image, k), None);
    let restored = keys.restored(false);
    assert_eq!(restored.resolve(Scope::Gallery, k), None);
    assert_eq!(restored.resolve(Scope::Video, k), Some(Action::VideoMute));
    assert!(restored.restored(true).is_default());
}

#[test]
fn older_shortcuts_take_priority_over_new_gallery_history_defaults() {
    let modifier = if cfg!(target_os = "macos") {
        "Mod"
    } else {
        "Alt"
    };
    let doc = format!(
        r#"
[shortcuts]
move_left = ["{modifier}+ArrowLeft"]
file_info = ["{modifier}+ArrowUp"]
rotate_right = ["{modifier}+ArrowRight"]
rotate_left = ["B"]
"#
    )
    .parse()
    .unwrap();
    let keys = Bindings::read(&doc);
    assert_eq!(
        keys.resolve(Scope::Gallery, navigation(Key::ArrowLeft)),
        Some(Action::Left)
    );
    assert_eq!(
        keys.resolve(Scope::Gallery, navigation(Key::ArrowUp)),
        Some(Action::FileInfo)
    );
    assert!(keys.keys(Action::GalleryBack).is_empty());
    assert!(keys.keys(Action::GalleryUp).is_empty());
    assert_eq!(
        keys.resolve(Scope::Gallery, navigation(Key::ArrowRight)),
        Some(Action::GalleryForward)
    );
    assert_eq!(
        keys.resolve(Scope::Image, plain(Key::B)),
        Some(Action::RotateLeft)
    );
}

#[test]
fn freeing_an_old_gallery_shortcut_preserves_an_unassigned_history_action() {
    let key = navigation(Key::ArrowLeft).storage();
    let mut doc = format!("[shortcuts]\nmove_left = ['{key}']")
        .parse()
        .unwrap();
    let previous = Bindings::read(&doc);
    let mut keys = previous.clone();
    keys.edit(Action::Left, Some(0), Some(plain(Key::ArrowLeft)))
        .unwrap();
    keys.write(&previous, &mut doc).unwrap();
    let reloaded = Bindings::read(&doc);
    assert!(reloaded.keys(Action::GalleryBack).is_empty());
    assert!(keys == reloaded);
}

#[test]
fn existing_gallery_shortcuts_keep_d_when_folder_view_is_added() {
    let doc = "[shortcuts]\nfile_info = [\"D\"]\nrotate_left = [\"B\"]"
        .parse()
        .unwrap();
    let keys = Bindings::read(&doc);
    assert_eq!(
        keys.resolve(Scope::Gallery, plain(Key::D)),
        Some(Action::FileInfo)
    );
    assert!(keys.keys(Action::ToggleFolderView).is_empty());
    assert_eq!(
        keys.resolve(Scope::Image, plain(Key::B)),
        Some(Action::RotateLeft)
    );
}

#[test]
fn existing_shortcuts_keep_their_keys_when_tab_numbers_are_added() {
    let (modifier, keys_down) = if cfg!(target_os = "macos") {
        ("Mod", Modifiers::COMMAND)
    } else {
        ("Alt", Modifiers::ALT)
    };
    let mut doc = format!(
        "[shortcuts]\nrotate_left = ['{modifier}+1']\nmove_down = ['{modifier}+2']\nvideo_mute = ['{modifier}+3']\nfile_info = ['{modifier}+9']"
    ).parse().unwrap();
    let keys = Bindings::read(&doc);
    for (scope, key, owner) in [
        (Scope::Image, Key::Num1, Action::RotateLeft),
        (Scope::Gallery, Key::Num2, Action::Down),
        (Scope::Video, Key::Num3, Action::VideoMute),
        (Scope::Both, Key::Num9, Action::FileInfo),
        (Scope::Both, Key::Num4, Action::Tab4),
    ] {
        assert_eq!(keys.resolve(scope, Chord::new(key, keys_down)), Some(owner));
    }
    for action in [Action::Tab1, Action::Tab2, Action::Tab3, Action::LastTab] {
        assert!(keys.keys(action).is_empty());
    }
    let mut edited = keys.clone();
    edited
        .edit(Action::Down, Some(0), Some(plain(Key::ArrowDown)))
        .unwrap();
    edited.write(&keys, &mut doc).unwrap();
    assert!(Bindings::read(&doc).keys(Action::Tab2).is_empty());
}

#[test]
fn restoring_tab_defaults_with_video_disabled_keeps_hidden_shortcuts() {
    let key = navigation(Key::Num1).storage();
    let mut doc = format!("[shortcuts]\nvideo_mute = ['{key}']")
        .parse()
        .unwrap();
    let previous = Bindings::read(&doc);
    let restored = previous.restored(false);
    restored.write(&previous, &mut doc).unwrap();
    let saved = Bindings::read(&doc);
    assert_eq!(saved.keys(Action::Tab1), Action::Tab1.defaults());
    assert_eq!(saved.keys(Action::VideoMute), &[navigation(Key::Num1)]);
    assert!(saved.video_conflict().is_some());
}

#[test]
fn existing_assignment_wins_over_reopen_closed_tab() {
    let doc = "[shortcuts]\nfile_info=['Mod+Shift+T']".parse().unwrap();
    let bindings = Bindings::read(&doc);
    assert_eq!(
        bindings.resolve(
            Scope::Image,
            Chord::new(Key::T, Modifiers::COMMAND | Modifiers::SHIFT)
        ),
        Some(Action::FileInfo)
    );
    assert!(bindings.keys(Action::ReopenClosedTab).is_empty());
}
