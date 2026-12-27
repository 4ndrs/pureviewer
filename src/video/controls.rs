use super::*;
use egui::{
    Align2, Color32, Context, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Play,
    Mute,
    Seek,
    Volume,
    Padding,
}

struct Bar {
    panel: Rect,
    play: Rect,
    mute: Rect,
    seek: Rect,
    volume: Rect,
    time: Option<Pos2>,
}
impl Bar {
    fn new(bounds: Rect) -> Self {
        let w = (bounds.width() - 16.).min(480.);
        let y = bounds.bottom() - 32.;
        let panel = Rect::from_center_size(pos2(bounds.center().x, y), vec2(w, 40.));
        let button = |x| Rect::from_center_size(pos2(x, y), vec2(32., 32.));
        let track = |x1, x2| Rect::from_min_max(pos2(x1, y - 12.), pos2(x2, y + 12.));
        let vol_w = (w * 0.19).clamp(28., 78.);
        let mute = button(panel.right() - vol_w - 35.);
        let volume = track(mute.right(), panel.right() - 10.);
        let play = button(panel.left() + 20.);
        let time = (w >= 240.).then(|| pos2(play.right() + 6., y));
        let seek = track(
            play.right() + if time.is_some() { 72. } else { 2. },
            mute.left(),
        );
        Self {
            panel,
            play,
            mute,
            seek,
            volume,
            time,
        }
    }
    fn hit(&self, p: Pos2) -> Option<Target> {
        for (rect, target) in [
            (self.play, Target::Play),
            (self.mute, Target::Mute),
            (self.seek, Target::Seek),
            (self.volume, Target::Volume),
        ] {
            if rect.contains(p) {
                return Some(target);
            }
        }
        self.panel.contains(p).then_some(Target::Padding)
    }
}
fn fraction(rect: Rect, p: Pos2) -> f64 {
    egui::remap_clamp(p.x, rect.left() + 5.0..=rect.right() - 5., 0.0..=1.0) as f64
}
fn track(p: &Painter, rect: Rect, value: Option<f64>, color: Color32, hot: bool) {
    let a = rect.left_center() + vec2(5., 0.);
    let b = rect.right_center() - vec2(5., 0.);
    let h = if hot { 5. } else { 3. };
    let line =
        |end: Pos2, c| p.rect_filled(Rect::from_two_pos(a, end).expand2(vec2(0., h / 2.)), 3., c);
    line(
        b,
        p.ctx()
            .global_style()
            .visuals
            .strong_text_color()
            .gamma_multiply(0.26),
    );
    if let Some(v) = value {
        let thumb = a + (b - a) * v.clamp(0., 1.) as f32;
        line(thumb, color);
        p.circle_filled(thumb, if hot { 6. } else { 4.5 }, color);
    }
}
fn speaker(p: &Painter, c: Pos2, on: bool, ink: Color32) {
    let at = |x, y| c + vec2(x, y);
    p.rect_filled(Rect::from_two_pos(at(-9., -3.5), at(-4., 3.5)), 1., ink);
    p.add(Shape::convex_polygon(
        vec![at(-6., -3.), at(0., -8.), at(0., 8.), at(-6., 3.)],
        ink,
        Stroke::NONE,
    ));
    let stroke = Stroke::new(1.7, ink);
    if on {
        for r in [5., 9.] {
            p.add(Shape::line(
                (0..=10)
                    .map(|i| {
                        let a = (i as f32 - 5.) * 0.15;
                        at(r * a.cos(), r * a.sin())
                    })
                    .collect(),
                stroke,
            ));
        }
    } else {
        for dy in [-3., 3.] {
            p.line_segment([at(3., dy), at(9., -dy)], stroke);
        }
    }
}
impl Clip {
    pub(super) fn toggle_sound(&self, sound: &mut bool, volume: &mut u8) {
        *sound = !*sound;
        if *sound && *volume == 0 {
            *volume = 65;
            self.volume.store(*volume, Ordering::Release);
        }
        self.sound.store(*sound, Ordering::Release);
    }

    pub fn overlay(
        &mut self,
        ctx: &Context,
        bounds: Rect,
        sound: &mut bool,
        volume: &mut u8,
        idle: &crate::idle_pointer::IdlePointer,
    ) -> bool {
        let (focused, pos, down) = ctx.input(|i| {
            (
                i.focused
                    && i.viewport().focused != Some(false)
                    && !i.events.contains(&egui::Event::WindowFocused(false)),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
            )
        });
        if !focused
            || ctx.text_edit_focused()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || bounds.width() < 158.
            || bounds.height() < 54.
        {
            self.drag = None;
            return false;
        }
        let alpha = idle.controls_alpha(ctx);
        if alpha <= 0. && self.drag.is_none() {
            return false;
        }
        let bar = Bar::new(bounds);
        let hit = pos.and_then(|p| bar.hit(p));
        let [position, duration] = self.timeline.lock().unwrap().timing;
        let duration = duration.filter(|v| *v > 0.);
        let mut elapsed = position.unwrap_or_default();
        let mut captured = self.drag.is_some();
        // Other layers remove their button events before we run. Use only
        // remaining events, including each press/release pair in a busy frame.
        ctx.input(|input| {
            for event in &input.events {
                let (point, released) = match *event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        ..
                    } => {
                        if pressed {
                            self.drag = bar.hit(pos);
                        }
                        (pos, !pressed)
                    }
                    // A release supplies the final position. Ignore trailing motion
                    // if the release was taken by an overlapping control.
                    egui::Event::PointerMoved(pos) if down => (pos, false),
                    _ => continue,
                };
                let Some(target) = self.drag else {
                    continue;
                };
                captured = true;
                if released {
                    self.drag = None;
                }
                match target {
                    Target::Seek => {
                        if let Some(end) = duration {
                            elapsed = (end * fraction(bar.seek, point)).min((end - 0.04).max(0.));
                            self.timeline.lock().unwrap().seek = Some(elapsed);
                        }
                    }
                    Target::Volume => {
                        *volume = (100. * fraction(bar.volume, point)).round() as u8;
                        *sound = *volume > 0;
                        self.volume.store(*volume, Ordering::Release);
                        self.sound.store(*sound, Ordering::Release);
                    }
                    _ if released && bar.hit(point) == Some(target) => match target {
                        Target::Play => {
                            self.paused.fetch_xor(true, Ordering::Release);
                        }
                        Target::Mute => self.toggle_sound(sound, volume),
                        _ => {}
                    },
                    _ => {}
                }
            }
            // A release consumed by another layer ends the gesture silently.
            if !down {
                self.drag = None;
                captured |= hit.is_some() && !input.pointer.primary_released();
            }
        });
        if captured {
            ctx.set_cursor_icon(if matches!(hit, Some(Target::Padding)) {
                egui::CursorIcon::Default
            } else {
                egui::CursorIcon::PointingHand
            });
        }
        let alpha = if captured { 1. } else { alpha };
        if alpha <= 0. || (pos.is_none() && self.drag.is_none()) {
            return captured;
        }
        let mut p = ctx.layer_painter(egui::LayerId::background());
        p.set_opacity(alpha);
        let v = &ctx.global_style().visuals;
        let ink = v.strong_text_color();
        let accent = v.hyperlink_color;
        let rect = bar.panel;
        p.rect_filled(
            rect.translate(vec2(0., 2.)).expand(1.),
            21.,
            Color32::from_black_alpha(48),
        );
        p.rect(
            rect,
            20.,
            crate::appearance::overlay(v).fill,
            v.window_stroke,
            StrokeKind::Inside,
        );
        let hot = self.drag.or(hit);
        let c = bar.play.center();
        p.circle_filled(c, if hot == Some(Target::Play) { 16. } else { 14. }, accent);
        if self.paused.load(Ordering::Acquire) {
            p.add(Shape::convex_polygon(
                vec![c + vec2(-4., -7.), c + vec2(7., 0.), c + vec2(-4., 7.)],
                v.window_fill,
                Stroke::NONE,
            ));
        } else {
            for x in [-3., 3.] {
                p.rect_filled(
                    Rect::from_center_size(c + vec2(x, 0.), vec2(3.5, 12.)),
                    1.,
                    v.window_fill,
                );
            }
        }
        if let Some(time) = bar.time {
            let s = elapsed as u64;
            let text = if s >= 3600 {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            } else {
                format!("{}:{:02}", s / 60, s % 60)
            };
            p.text(time, Align2::LEFT_CENTER, text, FontId::monospace(12.), ink);
        }
        track(
            &p,
            bar.seek,
            duration.map(|d| elapsed / d),
            accent,
            hot == Some(Target::Seek),
        );
        if hot == Some(Target::Mute) {
            p.circle_filled(bar.mute.center(), 15., ink.gamma_multiply(0.13));
        }
        speaker(&p, bar.mute.center(), *sound, ink);
        track(
            &p,
            bar.volume,
            Some(*volume as f64 / 100.),
            if *sound { accent } else { v.weak_text_color() },
            hot == Some(Target::Volume),
        );
        captured
    }
}
