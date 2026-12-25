use eframe::egui::{
    self, Context, FontFamily,
    epaint::text::{FallbackRequest, FontProvider},
};
use egui_system_font_provider::SystemFontProvider;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

// One per egui context. Provider callbacks hold the context lock, so only
// record demand there and start the lookup outside layout.
#[derive(Default)]
pub struct Fallback {
    requested: Arc<AtomicBool>,
    started: bool,
    waiting: Option<egui::ViewportIdSet>,
}

impl egui::Plugin for Fallback {
    fn debug_name(&self) -> &'static str {
        "System fonts"
    }

    fn setup(&mut self, ctx: &Context) {
        let requested = self.requested.clone();
        ctx.add_font_provider(Arc::new(move |_: &FallbackRequest<'_>| {
            requested.store(true, Ordering::Relaxed);
            None
        }));
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if let Some(waiting) = &mut self.waiting {
            waiting.insert(ui.ctx().viewport_id());
        }
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        if self.started || !self.requested.load(Ordering::Relaxed) {
            return;
        }
        self.started = true;
        let ctx = ui.ctx().clone();
        self.waiting = Some([ctx.viewport_id()].into_iter().collect());
        std::thread::spawn(move || {
            // The first query waits for system enumeration. Any earlier
            // fallback could also cover shared Han characters, so request
            // a Japanese face before discovering any other system font.
            let provider = SystemFontProvider::new().with_locale(Some("ja"));
            if let Some(mut font) = provider.font_for(&FallbackRequest {
                cluster: "あ",
                family: &FontFamily::Proportional,
            }) {
                font.families.push(egui::epaint::text::InsertFontFamily {
                    family: FontFamily::Monospace,
                    priority: egui::epaint::text::FontPriority::Lowest,
                });
                ctx.add_font(font);
            }
            // Adding a provider invalidates cached misses for the next pass.
            ctx.add_font_provider(Arc::new(provider));
            // The root input can predate a deferred Finder window.
            let waiting = ctx.plugin::<Fallback>().lock().waiting.take().unwrap();
            for id in waiting {
                ctx.request_repaint_of(id);
            }
        });
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::FontId;

    #[test]
    fn child_window_redraws_when_its_missing_glyph_is_ready() {
        let ctx = Context::default();
        ctx.plugin_or_default::<Fallback>();
        ctx.set_embed_viewports(false);
        let child = egui::ViewportId::from_hash_of("child");
        let root = ctx.test_ui(Default::default(), |ui| {
            ui.ctx()
                .show_viewport_deferred(child, Default::default(), |ui, _| {
                    ui.label("猫");
                });
        });
        let render = root.viewport_output[&child]
            .viewport_ui_cb
            .as_ref()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let mut input = egui::RawInput {
                viewport_id: child,
                ..Default::default()
            };
            input.viewports.entry(child).or_default();
            let frame = ctx.test_ui(input, |ui| render(ui));
            let font = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "猫" => {
                        Some(&t.galley.job.sections[0].format.font_id)
                    }
                    _ => None,
                })
                .unwrap();
            if ctx.fonts_mut(|f| f.has_glyph(font, '猫')) {
                return;
            }
            while !ctx.has_requested_repaint_for(&child) {
                assert!(
                    std::time::Instant::now() < deadline,
                    "child never woke for font fallback"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(std::time::Instant::now() < deadline, "missing child glyph");
        }
    }

    #[test]
    fn japanese_glyphs_align_with_the_latin_body_in_a_mixed_path() {
        let ctx = Context::default();
        ctx.add_font_provider(Arc::new(SystemFontProvider::new().with_locale(Some("ja"))));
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
}
