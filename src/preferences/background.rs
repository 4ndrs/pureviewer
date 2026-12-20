use super::Store;
use std::io;

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum Background {
    #[default]
    Black,
    White,
    Checkerboard,
    Transparent,
    Custom([u8; 3]),
}

pub fn parse_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

pub fn hex_color([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub(super) fn read(doc: &toml_edit::DocumentMut) -> io::Result<(Background, [u8; 3])> {
    let color = match doc.get("background_color") {
        None => [0; 3],
        Some(value) => value
            .as_str()
            .and_then(parse_color)
            .ok_or_else(|| io::Error::other("expected #RRGGBB background_color"))?,
    };
    let background = match doc.get("background").map(|item| item.as_str()) {
        None | Some(Some("black")) => Background::Black,
        Some(Some("white")) => Background::White,
        Some(Some("checkerboard")) => Background::Checkerboard,
        Some(Some("transparent")) => Background::Transparent,
        Some(Some("custom")) => Background::Custom(color),
        _ => return Err(io::Error::other("unsupported background")),
    };
    Ok((background, color))
}

impl Store {
    pub fn set_background(&self, background: Background) -> io::Result<()> {
        self.update(|doc| {
            doc["background"] = toml_edit::value(match background {
                Background::Black => "black",
                Background::White => "white",
                Background::Checkerboard => "checkerboard",
                Background::Transparent => "transparent",
                Background::Custom(color) => {
                    doc["background_color"] = toml_edit::value(hex_color(color));
                    "custom"
                }
            });
        })
    }
}
