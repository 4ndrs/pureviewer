use eframe::egui::{self, Context, RawInput, Ui};

// Tests inspect a frame without a renderer. Keep texture updates available
// for assertions, then explicitly discard them as required by egui.
pub struct TestOutput(egui::FullOutput);

impl TestOutput {
    /// Check both extremes behind translucent controls, including over image pixels.
    pub fn assert_contrast(&self, theme: egui::Theme, labels: &[&str]) {
        use egui::{Color32, Shape, Theme};
        for &label in labels {
            let (index, text) = self
                .shapes
                .iter()
                .enumerate()
                .find_map(|(i, s)| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => Some((i, t)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            let center = text.visual_bounding_rect().center();
            let color = text.galley.job.sections[0].format.color;
            let ink = text
                .override_text_color
                .unwrap_or(if color == Color32::PLACEHOLDER {
                    text.fallback_color
                } else {
                    color
                })
                .gamma_multiply(text.opacity_factor);
            // Composite translucent widgets over their panel. Stop at image
            // content or the canvas so we can vary the pixels beneath it.
            let mut surface = Color32::TRANSPARENT;
            for shape in self.shapes[..index].iter().rev() {
                if !shape.clip_rect.contains(center) {
                    continue;
                }
                match &shape.shape {
                    Shape::Rect(r) if r.rect.contains(center) => {
                        if r.brush.is_some() {
                            break;
                        }
                        surface = r.fill.blend(surface);
                        if surface.is_opaque() {
                            break;
                        }
                    }
                    Shape::Mesh(mesh) if mesh.calc_bounds().contains(center) => break,
                    _ => {}
                }
            }
            for background in [Color32::WHITE, Color32::BLACK] {
                let bg = background.blend(surface);
                let fg = bg.blend(ink);
                let luminance = |c| {
                    let c = egui::Rgba::from(c);
                    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
                };
                let ratio = match theme {
                    Theme::Dark => luminance(fg) / luminance(bg),
                    Theme::Light => luminance(bg) / luminance(fg),
                };
                assert!(
                    ratio >= 4.5,
                    "{theme:?} {label}: {ink:?} on {bg:?} has {ratio} contrast"
                );
            }
        }
    }

    pub fn uploads(&self) -> impl Iterator<Item = (egui::TextureId, &egui::epaint::ImageDelta)> {
        self.textures_delta
            .set
            .iter()
            .flat_map(|(&id, deltas)| deltas.iter().map(move |delta| (id, delta)))
    }
}

impl std::ops::Deref for TestOutput {
    type Target = egui::FullOutput;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TestOutput {
    fn drop(&mut self) {
        self.0.textures_delta.clear();
    }
}

pub trait TestContext {
    fn test_ui(&self, input: RawInput, draw: impl FnMut(&mut Ui)) -> TestOutput;
    fn test_pass(&self, input: RawInput, draw: impl FnMut(&Context)) -> TestOutput;
}

impl TestContext for Context {
    fn test_ui(&self, input: RawInput, draw: impl FnMut(&mut Ui)) -> TestOutput {
        TestOutput(self.run_ui(input, draw))
    }

    fn test_pass(&self, input: RawInput, draw: impl FnMut(&Context)) -> TestOutput {
        TestOutput(self.run_pass(input, draw))
    }
}
