use eframe::egui::{self, Context, RawInput, Ui};

pub fn tab_modifier() -> egui::Modifiers {
    if cfg!(target_os = "macos") {
        egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD
    } else {
        egui::Modifiers::ALT
    }
}

// Tests inspect a frame without a renderer. Keep texture updates available
// for assertions, then explicitly discard them as required by egui.
pub struct TestOutput(egui::FullOutput);

impl TestOutput {
    /// Check both extremes behind translucent controls, including over image pixels.
    pub fn assert_contrast(&self, theme: egui::Theme, labels: &[&str]) {
        use egui::{Color32, Shape, Theme};
        // egui groups a popup with its shadow in a nested shape list.
        fn composite(shape: &Shape, center: egui::Pos2, surface: &mut Color32) -> bool {
            match shape {
                Shape::Vec(group) => group.iter().rev().any(|s| composite(s, center, surface)),
                Shape::Rect(r) if r.rect.contains(center) => {
                    if r.brush.is_some() {
                        return true;
                    }
                    *surface = r.fill.blend(*surface);
                    surface.is_opaque()
                }
                Shape::Mesh(mesh) => mesh.calc_bounds().contains(center),
                _ => false,
            }
        }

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
                if shape.clip_rect.contains(center) && composite(&shape.shape, center, &mut surface)
                {
                    break;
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

pub fn scroll_to_bottom(ctx: &Context, v: &mut crate::Viewer) {
    let scroll = egui::RawInput {
        events: vec![
            egui::Event::PointerMoved(ctx.content_rect().center_bottom() - egui::vec2(0., 8.)),
            egui::Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -500.),
                modifiers: Default::default(),
            },
        ],
        ..Default::default()
    };
    ctx.test_ui(scroll, |ui| v.draw(ui, None));
}
