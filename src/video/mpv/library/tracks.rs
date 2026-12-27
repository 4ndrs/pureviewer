//! Copy only the display fields needed from libmpv's borrowed track-list.
use super::super::{Track, Tracks};
use super::{INT64, Property, STRING, Str};
use std::ffi::{CStr, c_int};

pub(super) const NODE: c_int = 6;
const ARRAY: c_int = 7;
const MAP: c_int = 8;
const FLAG: c_int = 3;

// mpv_node, mpv_node_list and the union members used here (client.h).
#[repr(C)]
struct Node {
    value: Value,
    format: c_int,
}

#[repr(C)]
union Value {
    string: Str,
    flag: c_int,
    int: i64,
    double: f64,
    list: *const List,
}

#[repr(C)]
struct List {
    count: c_int,
    values: *const Node,
    keys: *const Str,
}

// SAFETY: property must be a live mpv track-list event. Read only the active
// union member. Nonempty lists provide count values and, for maps, count
// corresponding keys. No pointers survive the next wait_event.
pub(super) unsafe fn read(property: &Property) -> (Tracks, Option<i64>) {
    let mut tracks = Tracks::default();
    let mut default_subtitle = None;
    unsafe {
        if property.format != NODE || property.data.is_null() {
            return (tracks, None);
        }
        let root = &*property.data.cast::<Node>();
        if root.format != ARRAY || root.value.list.is_null() {
            return (tracks, None);
        }
        let list = &*root.value.list;
        if list.values.is_null() {
            return (tracks, None);
        }
        for i in 0..list.count.min(256) {
            let item = &*list.values.add(i as usize);
            if item.format != MAP || item.value.list.is_null() {
                continue;
            }
            let map = &*item.value.list;
            if map.keys.is_null() || map.values.is_null() {
                continue;
            }
            let mut track = Track {
                id: 0,
                language: None,
                title: None,
                selected: false,
            };
            let mut kind = None;
            let mut embedded = false;
            let mut default = false;
            for k in 0..map.count.min(128) {
                let key = *map.keys.add(k as usize);
                if key.is_null() {
                    continue;
                }
                let key = CStr::from_ptr(key).to_bytes();
                let node = &*map.values.add(k as usize);
                if node.format == STRING && node.value.string.is_null() {
                    continue;
                }
                match (key, node.format) {
                    (b"id", INT64) => track.id = node.value.int,
                    (b"default", FLAG) => default = node.value.flag != 0,
                    (b"selected", FLAG) => track.selected = node.value.flag != 0,
                    (b"external", FLAG) => embedded = node.value.flag == 0,
                    (b"type", STRING) => kind = Some(CStr::from_ptr(node.value.string).to_bytes()),
                    (b"lang", STRING) => track.language = label(node.value.string),
                    (b"title", STRING) => track.title = label(node.value.string),
                    _ => {}
                }
            }
            if embedded && track.id > 0 {
                match kind {
                    Some(b"audio") => tracks.audio.push(track),
                    Some(b"sub") => {
                        if default {
                            default_subtitle.get_or_insert(track.id);
                        }
                        tracks.subtitles.push(track);
                    }
                    _ => {}
                }
            }
        }
    }
    (tracks, default_subtitle)
}

// SAFETY: text is a live NUL-terminated string. Track labels come from
// untrusted metadata, so bound the scan as well as the copy.
unsafe fn label(text: Str) -> Option<String> {
    let len = unsafe { libc::strnlen(text, 256) };
    let bytes = unsafe { std::slice::from_raw_parts(text.cast(), len) };
    (!bytes.is_empty()).then(|| String::from_utf8_lossy(bytes).into_owned())
}

#[derive(Default)]
pub(super) struct Subtitles {
    initialized: bool,
    visible: bool,
    requested: Option<i64>,
    confirmed: Option<i64>,
}

impl Subtitles {
    pub(super) fn observe(&mut self, subs: &[Track], default: Option<i64>) -> Option<i64> {
        if let Some(track) = subs.iter().find(|t| t.selected) {
            self.confirmed = Some(track.id);
        }
        // Audio can be discovered before subtitles. Apply defaults once.
        if subs.is_empty() || self.initialized {
            return None;
        }
        self.initialized = true;
        default
    }

    pub(super) fn request(&mut self, id: Option<i64>) {
        self.initialized = true;
        self.requested = id.or(self.requested);
        self.visible = id.is_some();
    }

    pub(super) fn reject(&mut self, subs: &[Track]) {
        self.visible = subs.iter().any(|t| t.selected);
        self.requested = self.confirmed;
    }

    pub(super) fn toggle(&self, subs: &[Track]) -> Option<i64> {
        if self.visible {
            return None;
        }
        self.requested
            .filter(|id| subs.iter().any(|t| t.id == *id))
            .or_else(|| subs.first().map(|t| t.id))
    }
}

#[test]
fn only_explicitly_embedded_tracks_with_valid_ids_get_bounded_labels() {
    let title = std::ffi::CString::new("x".repeat(512)).unwrap();
    for (external, id_format, expected) in [
        (Some(0), INT64, true),
        (Some(1), INT64, false),
        (None, INT64, false),
        (Some(0), FLAG, false),
    ] {
        let keys = [c"type", c"id", c"title", c"external"].map(CStr::as_ptr);
        let fields = [
            Node {
                format: STRING,
                value: Value {
                    string: c"audio".as_ptr(),
                },
            },
            Node {
                format: id_format,
                value: Value { int: 1 },
            },
            Node {
                format: STRING,
                value: Value {
                    string: title.as_ptr(),
                },
            },
            Node {
                format: FLAG,
                value: Value {
                    flag: external.unwrap_or_default(),
                },
            },
        ];
        let map = List {
            count: if external.is_some() { 4 } else { 3 },
            keys: keys.as_ptr(),
            values: fields.as_ptr(),
        };
        let item = Node {
            format: MAP,
            value: Value { list: &map },
        };
        let list = List {
            count: 1,
            keys: std::ptr::null(),
            values: &item,
        };
        let root = Node {
            format: ARRAY,
            value: Value { list: &list },
        };
        let property = Property {
            name: c"track-list".as_ptr(),
            format: NODE,
            data: std::ptr::from_ref(&root).cast_mut().cast(),
        };
        // SAFETY: all arrays and strings above live through the synchronous read.
        let (tracks, _) = unsafe { read(&property) };
        assert_eq!(tracks.audio.len(), usize::from(expected));
        if expected {
            assert_eq!(tracks.audio[0].title, Some("x".repeat(256)));
        }
    }
}

#[cfg(test)]
fn subtitle(id: i64, selected: bool) -> Track {
    Track {
        id,
        selected,
        title: None,
        language: None,
    }
}

#[test]
fn subtitles_wait_for_discovery_and_respect_off() {
    let mut state = Subtitles::default();
    let subs = [subtitle(2, false)];
    assert_eq!(state.observe(&[], None), None);
    assert_eq!(state.observe(&subs, Some(2)), Some(2));
    state.request(None);
    assert_eq!(state.observe(&subs, Some(2)), None);
}

#[test]
fn subtitles_restore_the_last_confirmed_track_after_rejection() {
    let mut state = Subtitles::default();
    let mut subs = [subtitle(1, false), subtitle(2, true)];
    state.request(Some(2));
    state.observe(&subs, None);
    state.request(None);
    subs[1].selected = false;
    state.observe(&subs, None);
    state.request(Some(1));
    state.reject(&subs);
    assert_eq!(state.toggle(&subs), Some(2));
}
