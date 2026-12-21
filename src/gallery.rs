use crate::session::Session;
use eframe::egui::{self, Color32, Event, Key, Rect, Vec2};

pub fn toggle(ctx: &egui::Context) -> bool {
    !ctx.wants_keyboard_input() && !egui::Popup::is_any_open(ctx) && !ctx.memory(|m| m.top_modal_layer().is_some()) && ctx.input(|i|i.events.iter().any(|e|matches!(e,Event::Key{key:Key::G,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())))
}

#[derive(Default)]
pub struct Gallery {
    pub visible: bool,
    offset: f32,
    viewport: Vec2,
}

impl Gallery {
    pub fn reveal(&mut self) {
        self.viewport = Vec2::ZERO;
    }
    pub fn draw(&mut self, ctx: &egui::Context, session: &mut Session) {
        let window = ctx.content_rect();
        let edge = window.width().clamp(1., 256.);
        let columns = (window.width() / edge).floor().max(1.) as usize;
        let count = session.images().len();
        let rows = count.div_ceil(columns);
        let left = window.center().x - columns as f32 * edge * 0.5;
        let mut reveal = self.viewport != window.size();
        self.viewport = window.size();
        ctx.input(|i| {
            for event in &i.events {
                if let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    let index = session.index();
                    let next = match key {
                        Key::ArrowLeft => index.saturating_sub(1),
                        Key::ArrowRight => (index + 1).min(count - 1),
                        Key::ArrowUp => index.saturating_sub(columns),
                        Key::ArrowDown => (index + columns).min(count - 1),
                        Key::Enter => {
                            self.visible = false;
                            break;
                        }
                        _ => continue,
                    };
                    session.select(next);
                    reveal = true;
                }
            }
            self.offset -= i.smooth_scroll_delta.y;
        });
        if reveal {
            let top = (session.index() / columns) as f32 * edge;
            self.offset = self
                .offset
                .clamp(top - (window.height() - edge).max(0.), top);
        }
        self.offset = self
            .offset
            .clamp(0., (rows as f32 * edge - window.height()).max(0.));
        let start = (self.offset / edge).floor() as usize * columns;
        let end = (((self.offset + window.height()) / edge).ceil() as usize * columns).min(count);
        let painter = ctx.layer_painter(egui::LayerId::background());
        let click = ctx.input(|i| {
            i.pointer
                .primary_clicked()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        for n in start..end {
            let pos = egui::pos2(
                left + (n % columns) as f32 * edge,
                window.top() + (n / columns) as f32 * edge - self.offset,
            );
            let cell = Rect::from_min_size(pos, Vec2::splat(edge));
            if click.is_some_and(|p| cell.contains(p)) {
                session.select(n);
                self.visible = false;
            }
            painter.rect_filled(cell.shrink(2.), 0., Color32::from_gray(22));
            if session.index() == n {
                painter.rect_stroke(
                    cell.shrink(1.),
                    0.,
                    (2., Color32::LIGHT_GRAY),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if !self.visible {
            ctx.request_repaint();
        }
    }
}
