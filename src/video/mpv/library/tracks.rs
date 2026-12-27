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
pub(super) unsafe fn read(property: &Property) -> Tracks {
    let mut tracks = Tracks::default();
    unsafe {
        if property.format != NODE || property.data.is_null() {
            return tracks;
        }
        let root = &*property.data.cast::<Node>();
        if root.format != ARRAY || root.value.list.is_null() {
            return tracks;
        }
        let list = &*root.value.list;
        if list.values.is_null() {
            return tracks;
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
                    Some(b"sub") => tracks.subtitles.push(track),
                    _ => {}
                }
            }
        }
    }
    tracks
}

// SAFETY: text is a live NUL-terminated string. Track labels come from
// untrusted metadata, so bound the scan as well as the copy.
unsafe fn label(text: Str) -> Option<String> {
    let len = unsafe { libc::strnlen(text, 256) };
    let bytes = unsafe { std::slice::from_raw_parts(text.cast(), len) };
    (!bytes.is_empty()).then(|| String::from_utf8_lossy(bytes).into_owned())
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
        let tracks = unsafe { read(&property) };
        assert_eq!(tracks.audio.len(), usize::from(expected));
        if expected {
            assert_eq!(tracks.audio[0].title, Some("x".repeat(256)));
        }
    }
}
