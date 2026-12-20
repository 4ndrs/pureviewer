use eframe::egui::{self, Color32, Shape, TextureHandle};
use pureviewer::preferences::{Background, Store};

pub struct Canvas {
    current: Background,
    checker: Option<TextureHandle>,
    alpha: bool,
    custom: [u8; 3],
    menu: Option<Choices>,
}

impl Canvas {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (current, custom) = Store::for_user()
            .and_then(|store| store.read())
            .map(|p| (p.background, p.background_color))
            .unwrap_or_default();
        Self {
            current,
            custom,
            menu: None,
            checker: None,
            alpha: cc.gl.as_deref().is_some_and(has_alpha),
        }
    }

    pub fn open(&mut self, ctx: &egui::Context) {
        let pos = ctx
            .input(|i| i.pointer.latest_pos())
            .unwrap_or_else(|| ctx.content_rect().center());
        self.menu = Some(Choices::new(pos, self.custom));
        ctx.request_repaint();
    }

    pub fn dismiss(&mut self) {
        self.menu = None;
    }

    pub fn interact(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)))
            && let Ok(p) = Store::for_user().and_then(|store| store.read())
        {
            self.current = p.background;
            self.custom = p.background_color;
        }
        let Some(menu) = &mut self.menu else { return };
        match menu.show(ctx, self.current) {
            Decision::Choose(choice) => {
                self.current = choice;
                if let Background::Custom(color) = choice {
                    self.custom = color;
                }
                if let Err(error) = Store::for_user().and_then(|store| store.set_background(choice))
                {
                    eprintln!("Cannot save PureViewer background: {error}");
                }
                self.dismiss();
            }
            Decision::Dismiss => self.dismiss(),
            Decision::Pending => return,
        }
        ctx.request_repaint();
    }

    pub fn paint(&mut self, ctx: &egui::Context) -> Shape {
        backdrop(ctx, self.current, self.alpha, &mut self.checker)
    }
}

fn has_alpha(gl: &eframe::glow::Context) -> bool {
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
mod choices;
use choices::{Choices, Decision};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_alpha_uses_black_without_forgetting_transparent() {
        let ctx = eframe::egui::Context::default();
        let choice = Background::Transparent;
        let _ = ctx.run(Default::default(), |ctx| {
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
