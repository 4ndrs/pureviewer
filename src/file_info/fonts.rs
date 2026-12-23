use eframe::egui::{self, Context, FontData, FontFamily, FontId};
use std::{
    io::Read,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};

#[derive(Default)]
pub(super) enum Fallback {
    #[default]
    Unrequested,
    Loading(Receiver<Option<FontData>>),
    Finished,
}

impl Fallback {
    pub(super) fn ensure(&mut self, ctx: &Context, text: &str) {
        match self {
            Self::Unrequested
                if text.chars().any(|character| character >= '\u{2e80}')
                    && !ctx
                        .fonts_mut(|fonts| fonts.has_glyphs(&FontId::proportional(11.), text)) =>
            {
                let (sender, receiver) = mpsc::channel();
                let repaint = crate::window::Repaint::current(ctx);
                std::thread::spawn(move || {
                    if sender.send(load()).is_ok() {
                        repaint.request();
                    }
                });
                *self = Self::Loading(receiver);
            }
            Self::Loading(receiver) => match receiver.try_recv() {
                Ok(data) => {
                    if let Some(data) = data {
                        install(ctx, data);
                        ctx.request_repaint();
                    }
                    *self = Self::Finished;
                }
                Err(mpsc::TryRecvError::Disconnected) => *self = Self::Finished,
                Err(mpsc::TryRecvError::Empty) => {}
            },
            _ => {}
        }
    }
}

fn install(ctx: &Context, data: FontData) {
    ctx.add_font(egui::epaint::text::FontInsert::new(
        "System Japanese",
        data,
        vec![egui::epaint::text::InsertFontFamily {
            family: FontFamily::Proportional,
            priority: egui::epaint::text::FontPriority::Lowest,
        }],
    ));
}

#[cfg(target_os = "macos")]
fn system_font() -> Option<(PathBuf, u32)> {
    Some(("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc".into(), 0))
}

#[cfg(target_os = "linux")]
fn system_font() -> Option<(PathBuf, u32)> {
    let output = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{file}\\n%{index}\\n%{lang}\\n",
            "sans-serif:lang=ja:charset=732b:outline=true",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    let mut lines = text.lines();
    let file = PathBuf::from(lines.next()?);
    let index = lines.next()?.parse().ok()?;
    // Fontconfig can return its default Latin face when Japanese fonts are absent.
    let japanese = lines.next()?.split('|').any(|lang| lang == "ja");
    japanese.then_some((file, index))
}

fn load() -> Option<FontData> {
    const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;
    let (path, index) = system_font()?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_FONT_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return None;
    }
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    #[cfg(target_os = "macos")]
    {
        // At 11 points, Hiragino W3's kana and kanji ink lands 2–3 points
        // above the neighboring Latin body in egui's mixed-font line.
        data.tweak.y_offset_factor = 2.5 / 11.;
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;

    #[cfg(target_os = "macos")]
    #[test]
    fn japanese_glyphs_align_with_the_latin_body_in_a_mixed_path() {
        let ctx = Context::default();
        let mut data = load();
        let _ = ctx.test_pass(Default::default(), |ctx| install(ctx, data.take().unwrap()));
        for pixels_per_point in [1., 2.] {
            ctx.set_pixels_per_point(pixels_per_point);
            let _ = ctx.test_pass(Default::default(), |ctx| {
                let galley = ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(
                        "été/やる気猫.png".into(),
                        FontId::proportional(11.),
                        egui::Color32::WHITE,
                    )
                });
                let row = &galley.rows[0];
                let bottom = |character| {
                    let glyph = row.glyphs.iter().find(|glyph| glyph.chr == character).unwrap();
                    assert!(glyph.uv_rect.size.y > 0.);
                    let quad = &row.visuals.mesh.vertices[glyph.first_vertex as usize..][..4];
                    quad.iter().map(|vertex| vertex.pos.y).fold(f32::NEG_INFINITY, f32::max)
                };
                for character in ['や', 'る', '気', '猫'] {
                    let difference = (bottom(character) - bottom('n')).abs();
                    assert!(difference <= 1.5, "{character} differs from the Latin body by {difference} points at {pixels_per_point}×");
                }
            });
        }
    }

    #[test]
    fn japanese_system_fallback_draws_the_cat_character() {
        let ctx = Context::default();
        let data = load();
        #[cfg(target_os = "macos")]
        assert!(data.is_some(), "macOS Japanese system font unavailable");
        #[cfg(target_os = "linux")]
        if std::env::var_os("PUREVIEWER_REQUIRE_JAPANESE_FONT").is_some() {
            assert!(data.is_some(), "fontconfig did not find a Japanese font");
        }
        if data.is_none() {
            return;
        }
        let mut data = data;
        let _ = ctx.test_pass(Default::default(), |ctx| {
            assert!(!ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::proportional(11.), '猫')));
            install(ctx, data.take().unwrap());
        });
        let _ = ctx.test_pass(Default::default(), |ctx| {
            assert!(ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::proportional(11.), '猫')));
        });
    }
}
