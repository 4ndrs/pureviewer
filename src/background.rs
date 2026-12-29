use eframe::egui::{self, Color32, Shape, TextureHandle};
use pureviewer::preferences::{Background, Store};

#[derive(Clone, Copy, Default)]
pub struct Settings {
    pub current: Background,
    pub custom: [u8; 3],
    pub local: bool,
}

pub struct Canvas {
    settings: Settings,
    store: Option<Store>,
    checker: Option<TextureHandle>,
    alpha: bool,
    menu: Option<ColorEditor>,
}

impl Canvas {
    pub fn new(alpha: bool, current: Background, custom: [u8; 3], store: Option<Store>) -> Self {
        Self {
            settings: Settings {
                current,
                custom,
                local: false,
            },
            store,
            menu: None,
            checker: None,
            alpha,
        }
    }

    pub fn open(&mut self, ctx: &egui::Context) {
        let pos = ctx
            .input(|i| i.pointer.latest_pos())
            .unwrap_or_else(|| ctx.content_rect().center());
        self.menu = Some(ColorEditor::new(pos, self.settings.custom));
        ctx.request_repaint();
    }

    pub fn editing(&self) -> bool {
        self.menu.is_some()
    }

    pub fn dismiss(&mut self) {
        self.menu = None;
    }

    pub fn reload(&mut self, prefs: &pureviewer::preferences::Preferences) {
        if self.settings.local {
            return;
        }
        self.settings.current = prefs.background;
        self.settings.custom = prefs.background_color;
    }

    pub fn interact(&mut self, ctx: &egui::Context) {
        let Some(menu) = &mut self.menu else { return };
        match menu.show(ctx) {
            Decision::Choose(rgb) => return self.apply(ctx, Background::Custom(rgb)),
            Decision::Dismiss => self.dismiss(),
            Decision::Pending => return,
        }
        ctx.request_repaint();
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn for_window(&mut self, choice: Background) {
        self.settings.local = true;
        self.select(choice);
    }

    fn select(&mut self, choice: Background) {
        self.settings.current = choice;
        if let Background::Custom(color) = choice {
            self.settings.custom = color;
        }
    }

    pub fn apply(&mut self, ctx: &egui::Context, choice: Background) {
        self.select(choice);
        if !self.settings.local {
            match &self.store {
                Some(store) => {
                    if let Err(error) = store.set_background(choice) {
                        eprintln!("Cannot save PureViewer background: {error}");
                    }
                }
                None => eprintln!("Cannot save PureViewer background: no configuration directory"),
            }
        }
        self.dismiss();
        ctx.request_repaint();
    }

    pub fn paint(&mut self, ctx: &egui::Context) -> Shape {
        let choice = self
            .menu
            .as_ref()
            .and_then(ColorEditor::preview)
            .map(Background::Custom)
            .unwrap_or(self.settings.current);
        backdrop(ctx, choice, self.alpha, &mut self.checker)
    }
}

pub fn has_alpha(gl: &eframe::glow::Context) -> bool {
    use eframe::glow::{self, HasContext};
    // SAFETY: eframe calls the creator with the window's GL context current.
    // Core desktop GL reports the default color buffer via BACK_LEFT.
    unsafe {
        if gl.version().is_embedded || gl.version().major < 3 {
            gl.get_parameter_i32(glow::ALPHA_BITS) > 0
        } else {
            gl.get_framebuffer_attachment_parameter_i32(
                glow::FRAMEBUFFER,
                glow::BACK_LEFT,
                glow::FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
            ) > 0
        }
    }
}

fn backdrop(
    ctx: &egui::Context,
    choice: Background,
    alpha: bool,
    checker: &mut Option<TextureHandle>,
) -> Shape {
    let rect = ctx.content_rect();
    let fill = match choice {
        Background::Transparent if alpha => return Shape::Noop,
        Background::Black | Background::Transparent => Color32::BLACK,
        Background::White => Color32::WHITE,
        Background::Custom([r, g, b]) => Color32::from_rgb(r, g, b),
        Background::Checkerboard => {
            let tile = checker.get_or_insert_with(|| {
                let dark = Color32::from_gray(150);
                let light = Color32::from_gray(210);
                ctx.load_texture(
                    "checkerboard",
                    egui::ColorImage::new([2, 2], vec![light, dark, dark, light]),
                    egui::TextureOptions::NEAREST_REPEAT,
                )
            });
            let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, rect.size() / 24.);
            return Shape::image(tile.id(), rect, uv, Color32::WHITE);
        }
    };
    Shape::rect_filled(rect, 0., fill)
}
use crate::color_editor::{ColorEditor, Decision};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;

    #[test]
    fn window_background_survives_shared_changes_without_saving_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut shared = Canvas::new(true, Background::Black, [0; 3], Some(store.clone()));
        let mut local = Canvas::new(true, Background::Black, [0; 3], Some(store.clone()));
        shared.apply(&ctx, Background::Custom([1, 2, 3]));
        local.for_window(Background::Custom([4, 5, 6]));
        assert_eq!(local.settings().custom, [4, 5, 6]);
        local.apply(&ctx, Background::Custom([7, 8, 9]));
        local.apply(&ctx, Background::Transparent);

        let prefs = store.read().unwrap();
        assert_eq!(prefs.background, Background::Custom([1, 2, 3]));
        assert_eq!(prefs.background_color, [1, 2, 3]);

        store.set_background(Background::White).unwrap();
        let prefs = store.read().unwrap();
        shared.reload(&prefs);
        local.reload(&prefs);
        assert_eq!(shared.settings().current, Background::White);
        assert_eq!(local.settings().current, Background::Transparent);
        assert_eq!(local.settings().custom, [7, 8, 9]);
    }

    #[test]
    fn unavailable_alpha_uses_black_without_forgetting_transparent() {
        let ctx = eframe::egui::Context::default();
        let choice = Background::Transparent;
        let _ = ctx.test_pass(Default::default(), |ctx| {
            let mut checker = None;
            let mut render = |supported| backdrop(ctx, choice, supported, &mut checker);
            let Shape::Rect(rect) = render(false) else {
                panic!("expected solid black fallback")
            };
            assert_eq!(rect.fill, Color32::BLACK);
            assert_eq!(rect.rect, ctx.content_rect());
            assert!(matches!(render(true), Shape::Noop));
        });
    }
}
