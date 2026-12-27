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
    pub fn new(key: Key, modifiers: Modifiers) -> Self {
        let mut modifiers = modifiers;
        // A plus may require Shift, depending on keyboard layout.
        if key == Key::Plus {
            modifiers.shift = false;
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
}

impl Scope {
    pub fn overlaps(self, other: Self) -> bool {
        self == other || self == Self::Both || other == Self::Both
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Image => "Image view",
            Self::Gallery => "Gallery",
            Self::Both => "Both views",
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
const fn primary(key: Key) -> Chord {
    Chord {
        key,
        modifiers: Modifiers::COMMAND,
        symbol: None,
    }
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
    Search, Gallery, "search_gallery", "Search Gallery", [plain(Key::Slash), primary(Key::F)];
    FileInfo, Both, "file_info", "Show File Info", [plain(Key::I)];
    Gallery, Both, "toggle_gallery", "Toggle Gallery", [plain(Key::G)];
    OpenFile, Both, "open_file", "Open File", [primary(Key::O)];
    OpenFolder, Both, "open_folder", "Open Folder", [Chord { modifiers: Modifiers::COMMAND.plus(Modifiers::SHIFT), ..plain(Key::O) }];
    Settings, Both, "settings", "Settings…", [primary(Key::Comma)];
    Refresh, Both, "refresh", "Refresh", [plain(Key::F5)];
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
        for &action in Action::ALL {
            let keys = result.keys(action);
            for (index, &key) in keys.iter().enumerate() {
                if key.reserved(action.scope()).is_some()
                    || keys[..index].iter().any(|other| other.same_input(key))
                    || result.resolve(action.scope(), key) != Some(action)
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

    pub fn keys(&self, action: Action) -> &[Chord] {
        self.0.get(&action).map_or(action.defaults(), Vec::as_slice)
    }

    pub fn resolve(&self, scope: Scope, chord: Chord) -> Option<Action> {
        Action::ALL.iter().copied().find(|&action| {
            scope.overlaps(action.scope())
                && self.keys(action).iter().any(|key| key.same_input(chord))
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
            Escape | Tab | F6 => Some("navigation and focus"),
            Copy | Paste | Cut => Some("text editing"),
            A | C | V | X | Y | Z if m.command => Some("text editing"),
            K | T | W if m == Modifiers::COMMAND => Some("tabs and saved galleries"),
            T if m == Modifiers::SHIFT => Some("window pinning"),
            F | Q if m.is_none() => Some("window controls"),
            Q | M | H | Backtick | Space if mac && m.command => Some("macOS"),
            F4 if !mac && m.alt => Some("window controls"),
            R if mac && m == Modifiers::COMMAND.plus(Modifiers::SHIFT) => Some("Hard Refresh"),
            F5 if !mac && m == Modifiers::COMMAND => Some("Hard Refresh"),
            Home if m.is_none() => Some("playback or gallery navigation"),
            Space | Comma | Period if scope.overlaps(Scope::Image) && m.is_none() => {
                Some("playback")
            }
            End | PageUp | PageDown if scope.overlaps(Scope::Gallery) && m.is_none() => {
                Some("gallery navigation")
            }
            Minus | Plus | Equals if scope.overlaps(Scope::Gallery) => Some("thumbnail size"),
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
        if let Some(other) = self.resolve(action.scope(), key) {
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
            if self.keys(action) == previous.keys(action) {
                continue;
            }
            let Some(keys) = self.0.get(&action) else {
                table.remove(action.id());
                continue;
            };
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
