use eframe::egui::{Color32, FontId, Painter, Pos2, Shape, vec2};

pub(crate) fn font() -> FontId {
    FontId::proportional(14.)
}

pub(crate) struct Colors {
    pub text: Color32,
    pub soft: Color32,
    pub blue: Color32,
    pub line: Color32,
    pub surface: Color32,
}

impl Colors {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                text: Color32::WHITE,
                soft: Color32::from_gray(196),
                blue: Color32::from_rgb(18, 101, 206),
                line: Color32::from_white_alpha(48),
                surface: Color32::from_rgb(41, 41, 44),
            }
        } else {
            Self {
                text: Color32::from_rgb(32, 32, 35),
                soft: Color32::from_gray(92),
                blue: Color32::from_rgb(8, 103, 220),
                line: Color32::from_black_alpha(40),
                surface: Color32::from_rgb(248, 248, 249),
            }
        }
    }
}

pub(super) fn check(painter: &Painter, start: Pos2, color: Color32) {
    painter.add(Shape::line(
        vec![start, start + vec2(3., 3.), start + vec2(9., -4.)],
        (1.7, color),
    ));
}

pub(super) fn chevron(painter: &Painter, end: Pos2, color: Color32) {
    painter.add(Shape::line(
        vec![end - vec2(4., 4.), end, end + vec2(-4., 4.)],
        (1.5, color),
    ));
}
