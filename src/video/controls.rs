mod tracks;
use super::*;
use egui::{
    Align2, Color32, Context, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};
pub(super) use tracks::{TrackList, TrackMenu};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Play,
    Mute,
    Tracks,
    Seek,
    Volume,
    Padding,
}

struct Bar {
    panel: Rect,
    play: Rect,
    mute: Rect,
    tracks: Option<Rect>,
    seek: Rect,
    volume: Rect,
    time: Option<Rect>,
}
impl Bar {
    fn new(bounds: Rect, choices: bool, duration: Option<f64>) -> Self {
        let w = (bounds.width() - 16.).min(480.);
        let y = bounds.bottom() - 32.;
        let panel = Rect::from_center_size(pos2(bounds.center().x, y), vec2(w, 40.));
        let button = |x| Rect::from_center_size(pos2(x, y), vec2(32., 32.));
        let track = |x1, x2| Rect::from_min_max(pos2(x1, y - 12.), pos2(x2, y + 12.));
        let tracks = choices.then(|| button(panel.right() - 20.));
        let right = tracks.map_or(panel.right() - 10., |r| r.left() - 2.);
        let available = right - panel.left() + 10.;
        // Keep mute and a usable seek track when both sliders cannot fit.
        let (mute, volume) = if available < 142. {
            (button(right - 16.), Rect::NOTHING)
        } else {
            let mute = button(right - (available * 0.19).clamp(28., 78.) - 25.);
            (mute, track(mute.right(), right))
        };
        let play = button(panel.left() + 20.);
        // Budget eight points per monospace glyph. Size both clocks from
        // the total so advancing playback never shifts the seek target.
        let space = mute.left() - play.right();
        let digits = duration.map_or(8, |end| clock(end).len()) as f32;
        let both = 10. + (2. * digits + 3.) * 8.;
        let single = 10. + digits * 8.;
        let width = if duration.is_some() && space >= both + 64. {
            both
        } else if space >= single + 32. {
            single
        } else {
            2.
        };
        let seek = track(play.right() + width, mute.left());
        let time = (width > 2.).then(|| track(play.right() + 6., seek.left() - 4.));
        Self {
            panel,
            play,
            mute,
            tracks,
            seek,
            volume,
            time,
        }
    }
    fn hit(&self, p: Pos2, has_audio: bool) -> Option<Target> {
        if self.tracks.is_some_and(|rect| rect.contains(p)) {
            return Some(Target::Tracks);
        }
        for (rect, target) in [
            (self.play, Target::Play),
            (self.mute, Target::Mute),
            (self.seek, Target::Seek),
            (self.volume, Target::Volume),
        ] {
            if rect.contains(p) {
                if !has_audio && matches!(target, Target::Mute | Target::Volume) {
                    return Some(Target::Padding);
                }
                return Some(target);
            }
        }
        self.panel.contains(p).then_some(Target::Padding)
    }
}
fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn fraction(rect: Rect, p: Pos2) -> f64 {
    egui::remap_clamp(p.x, rect.left() + 5.0..=rect.right() - 5., 0.0..=1.0) as f64
}
fn track(
    p: &Painter,
    rect: Rect,
    value: Option<f64>,
    buffered: Option<(f64, f64)>,
    color: Color32,
    hot: bool,
) {
    let a = rect.left_center() + vec2(5., 0.);
    let b = rect.right_center() - vec2(5., 0.);
    let h = if hot { 5. } else { 3. };
    let line =
        |end: Pos2, c| p.rect_filled(Rect::from_two_pos(a, end).expand2(vec2(0., h / 2.)), 3., c);
    let ink = p.ctx().global_style().visuals.strong_text_color();
    line(b, ink.gamma_multiply(0.26));
    if let Some(v) = value {
        let at = |f: f64| a + (b - a) * f.clamp(0., 1.) as f32;
        if let Some((_, end)) = buffered {
            line(at(end), ink.gamma_multiply(0.38));
        }
        let thumb = at(v);
        line(buffered.map_or(thumb, |(start, _)| at(start)), color);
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
            || (self.track_menu.is_none() && ctx.memory(|m| m.top_modal_layer().is_some()))
        {
            self.end_hold();
            self.drag = None;
            self.track_menu = None;
            return false;
        }
        let alpha = if self.track_menu.is_some() {
            1.
        } else {
            idle.controls_alpha(ctx)
        };
        let visible =
            bounds.width() >= 158. && bounds.height() >= 54. && (alpha > 0. || self.drag.is_some());
        if !visible {
            self.drag = None;
        }
        let shortcuts = crate::menu::shortcuts_allowed(ctx);
        let duration = self.timeline.lock().unwrap().duration();
        let bar = Bar::new(bounds, self.tracks.available(), duration);
        if (!self.has_audio && matches!(self.drag, Some(Target::Mute | Target::Volume)))
            || (self.drag == Some(Target::Volume) && !bar.volume.is_positive())
        {
            self.drag = None;
        }
        let hit = pos.and_then(|p| bar.hit(p, self.has_audio));
        let mut captured = self.drag.is_some() || self.track_menu.is_some();
        // Other layers remove their button events before we run. Use only
        // remaining events, including each press/release pair in a busy frame.
        ctx.input(|input| {
            for event in &input.events {
                if self.track_menu.is_some() {
                    break;
                }
                // Read routed keys alongside pointer input, including repeats
                // after a release in this very frame, even when the bar is hidden.
                let (point, released) = match *event {
                    egui::Event::Key {
                        key: key @ (egui::Key::J | egui::Key::L),
                        pressed: true,
                        modifiers,
                        ..
                    } if shortcuts && modifiers.is_none() => {
                        self.timeline.lock().unwrap().step(key == egui::Key::L);
                        continue;
                    }
                    egui::Event::Key { .. } if shortcuts => {
                        if let Some(command) = crate::menu::animation_command(event) {
                            self.playback_command(command);
                        }
                        continue;
                    }
                    _ if !visible => continue,
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        ..
                    } => {
                        if pressed {
                            self.drag = bar.hit(pos, self.has_audio);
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
                            self.timeline
                                .lock()
                                .unwrap()
                                .seek_to(end * fraction(bar.seek, point));
                        }
                    }
                    Target::Volume => {
                        *volume = (100. * fraction(bar.volume, point)).round() as u8;
                        *sound = *volume > 0;
                        self.volume.store(*volume, Ordering::Release);
                        self.sound.store(*sound, Ordering::Release);
                    }
                    _ if released && bar.hit(point, self.has_audio) == Some(target) => match target
                    {
                        Target::Play => {
                            self.playback_command(crate::animation::Command::Toggle);
                        }
                        Target::Mute => self.toggle_sound(sound, volume),
                        Target::Tracks => {
                            self.end_hold();
                            self.track_menu = Some(Default::default());
                        }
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
        if !visible {
            self.track_menu = None;
            return false;
        }
        if captured && self.track_menu.is_none() {
            ctx.set_cursor_icon(if matches!(hit, Some(Target::Padding)) {
                egui::CursorIcon::Default
            } else {
                egui::CursorIcon::PointingHand
            });
        }
        let alpha = if captured { 1. } else { alpha };
        if alpha <= 0. || (pos.is_none() && self.drag.is_none() && self.track_menu.is_none()) {
            return captured;
        }
        let (elapsed, duration, mut buffered, expires) = {
            let mut state = self.timeline.lock().unwrap();
            let duration = state.duration();
            let preview = match (self.drag, pos, duration) {
                (Some(Target::Seek), Some(point), Some(end)) => {
                    Some(end * fraction(bar.seek, point))
                }
                _ => None,
            };
            state.show_buffer =
                duration.is_some() && state.seek.is_none() && state.in_flight.is_none();
            (
                preview.unwrap_or_else(|| state.position()),
                duration,
                state.buffered,
                state.buffer_expires,
            )
        };
        if let Some(deadline) = expires {
            if let Some(delay) = deadline.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(delay);
            } else {
                buffered = None;
            }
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
            let layout = |text| p.layout_no_wrap(text, FontId::monospace(12.), ink);
            let elapsed = clock(elapsed);
            let label = duration
                .map(|end| layout(format!("{elapsed} / {}", clock(end))))
                .filter(|label| label.size().x <= time.width())
                .unwrap_or_else(|| layout(elapsed));
            if label.size().x <= time.width() {
                p.galley(
                    time.left_center() - vec2(0., label.size().y / 2.),
                    label,
                    ink,
                );
            }
        }
        track(
            &p,
            bar.seek,
            duration.map(|d| elapsed / d),
            buffered
                .zip(duration)
                .map(|((start, end), d)| (start / d, end / d)),
            accent,
            hot == Some(Target::Seek),
        );
        if hot == Some(Target::Mute) {
            p.circle_filled(bar.mute.center(), 15., ink.gamma_multiply(0.13));
        }
        speaker(
            &p,
            bar.mute.center(),
            self.has_audio && *sound,
            if self.has_audio {
                ink
            } else {
                v.weak_text_color()
            },
        );
        if bar.volume.is_positive() {
            track(
                &p,
                bar.volume,
                self.has_audio.then_some(*volume as f64 / 100.),
                None,
                if *sound { accent } else { v.weak_text_color() },
                hot == Some(Target::Volume),
            );
        }
        if let Some(button) = bar.tracks {
            let c = button.center();
            if hot == Some(Target::Tracks) || self.track_menu.is_some() {
                p.circle_filled(c, 15., ink.gamma_multiply(0.13));
            }
            let stroke = Stroke::new(1.6, ink);
            p.rect_stroke(
                Rect::from_center_size(c, vec2(18., 14.)),
                3.,
                stroke,
                StrokeKind::Middle,
            );
            for y in [-2., 2.] {
                p.line_segment([c + vec2(-5., y), c + vec2(5., y)], stroke);
            }
            if self.track_menu.is_some() {
                self.show_tracks(ctx, bar.panel.right_top() - vec2(0., 6.));
            }
        } else {
            self.track_menu = None;
        }
        captured
    }
}

#[test]
fn video_drag_keeps_position_while_waiting_for_the_decoder() {
    use crate::test_ui::TestContext;
    let ctx = Context::default();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(512., 128.));
    let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
    clip.timeline.lock().unwrap().timing = [Some(0.), Some(10.)];
    let button = |pressed| egui::Event::PointerButton {
        pos: Bar::new(bounds, false, Some(10.)).seek.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for events in [vec![button(true)], vec![], vec![button(false)], vec![]] {
        if events.is_empty() {
            assert_eq!(clip.timeline.lock().unwrap().dispatch(), Some(5.));
            if clip.drag.is_some() {
                // Playback can resume while the pointer is still held down.
                let mut state = clip.timeline.lock().unwrap();
                state.in_flight = None;
                state.timing[0] = Some(6.);
            } else {
                std::thread::sleep(Duration::from_millis(550));
            }
        }
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| {
                clip.overlay(&ctx, bounds, &mut true, &mut 65, &Default::default());
            },
        );
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="0:05 / 0:10"))
        );
    }
}

#[test]
fn video_seeks_accumulate_in_input_order_before_the_worker_polls() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key};
    let ctx = Context::default();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(512., 128.));
    let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
    clip.timeline.lock().unwrap().timing = [Some(0.), Some(60.)];
    let button = |pressed| Event::PointerButton {
        pos: Bar::new(bounds, false, Some(60.)).seek.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let key = |key| Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
        physical_key: None,
    };
    for (events, expected) in [
        (vec![button(true), button(false)], 30.),
        (vec![key(Key::L)], 35.),
        (
            vec![key(Key::L), key(Key::L), key(Key::L), key(Key::J)],
            45.,
        ),
        (
            vec![key(Key::L), button(true), button(false), key(Key::J)],
            25.,
        ),
    ] {
        let _ = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| {
                clip.controls(&ctx, false, &mut true, &mut 65);
                clip.overlay(&ctx, bounds, &mut true, &mut 65, &Default::default());
            },
        );
        assert_eq!(clip.timeline.lock().unwrap().seek, Some(expected));
        if expected == 35. {
            assert_eq!(clip.timeline.lock().unwrap().dispatch(), Some(expected));
        }
    }
}

#[test]
fn video_paused_seek_track_shows_played_buffered_and_remaining_sections() {
    use crate::test_ui::TestContext;
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let ctx = Context::default();
        ctx.set_theme(theme);
        for width in [210., 512.] {
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 128.));
            let seek = Bar::new(bounds, false, Some(40.)).seek;
            let mut clip = Clip::new("clip.webm".into(), "webm", false, 65);
            clip.paused.store(true, Ordering::Release);
            {
                let mut state = clip.timeline.lock().unwrap();
                state.timing = [Some(10.), Some(40.)];
                state.update_buffer(Some(30.), false);
            }
            let draw = |clip: &mut Clip, events| {
                let out = ctx.test_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        events,
                        ..Default::default()
                    },
                    |_| {
                        assert!(clip.overlay(
                            &ctx,
                            bounds,
                            &mut false,
                            &mut 65,
                            &Default::default()
                        ));
                    },
                );
                let fill_at = |fraction| {
                    let point = seek.shrink(5.).lerp_inside(vec2(fraction, 0.5));
                    out.shapes
                        .iter()
                        .rev()
                        .find_map(|s| match &s.shape {
                            Shape::Rect(r) if r.rect.contains(point) => Some(r.fill),
                            _ => None,
                        })
                        .unwrap()
                };
                [fill_at(0.1), fill_at(0.5), fill_at(0.9)]
            };
            let hover = || vec![egui::Event::PointerMoved(seek.center())];
            let button = |pressed, fraction| {
                vec![egui::Event::PointerButton {
                    pos: seek.shrink(5.).lerp_inside(vec2(fraction, 0.5)),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]
            };
            let original @ [played, buffered, remaining] = draw(&mut clip, hover());
            assert_eq!(played, ctx.global_style().visuals.hyperlink_color);
            assert_ne!(buffered, played);
            assert_ne!(buffered, remaining);
            assert_eq!(draw(&mut clip, button(true, 0.95)), original);
            assert_eq!(draw(&mut clip, button(false, 0.05)), original);
            {
                let mut state = clip.timeline.lock().unwrap();
                state.dispatch();
                state.timing[0] = Some(2.);
                state.update_buffer(None, false);
            }
            assert_eq!(draw(&mut clip, hover()), original);
            {
                let mut state = clip.timeline.lock().unwrap();
                state.in_flight = None;
                state.update_buffer(None, true);
            }
            assert_eq!(draw(&mut clip, hover()), original);
            clip.timeline.lock().unwrap().buffer_expires = Some(Instant::now());
            assert_eq!(draw(&mut clip, hover()), [remaining; 3]);
            // The decoder can catch up while the mouse is still held.
            draw(&mut clip, button(true, 0.05));
            {
                let mut state = clip.timeline.lock().unwrap();
                state.dispatch();
                state.in_flight = None;
                state.update_buffer(Some(50.), true);
            }
            assert_eq!(draw(&mut clip, vec![]), [buffered; 3]);
            draw(&mut clip, button(false, 0.05));
            clip.timeline.lock().unwrap().timing[1] = None;
            assert_eq!(draw(&mut clip, hover()), [remaining; 3]);
        }
    }
}

#[test]
fn video_track_picker_opens_only_for_choices() {
    use crate::test_ui::TestContext;
    let ctx = Context::default();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(512., 340.));
    let mut clip = Clip::new("clip.webm".into(), "webm", false, 65);
    let mut tracks = mpv::Tracks::default();
    for count in 1..=2 {
        tracks.audio.push(mpv::Track {
            id: count,
            language: None,
            title: None,
            selected: count == 1,
        });
        clip.tracks = tracks.clone().into();
        let pos = pos2(472., 308.);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut frame = |events| {
            ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..Default::default()
                },
                |_| {
                    clip.overlay(&ctx, bounds, &mut false, &mut 65, &Default::default());
                },
            )
        };
        let _ = frame(vec![button(true), button(false)]);
        let _ = frame(vec![]);
        let out = frame(vec![]);
        assert_eq!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Audio 2")),
            count == 2
        );
    }
}

#[test]
fn video_track_button_preserves_seek_direction_at_minimum_width() {
    use crate::test_ui::TestContext;
    let ctx = Context::default();
    let mut clip = Clip::new("clip.webm".into(), "webm", false, 65);
    clip.timeline.lock().unwrap().timing = [Some(0.), Some(60.)];
    clip.has_audio = true;
    clip.tracks = mpv::Tracks {
        audio: vec![],
        subtitles: vec![mpv::Track {
            id: 1,
            title: None,
            language: None,
            selected: false,
        }],
    }
    .into();
    for width in [158., 166.] {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 128.));
        let mut previous = 0.;
        let mut sound = false;
        for x in [53., 62., 74.] {
            let events = [true, false].map(|pressed| egui::Event::PointerButton {
                pos: pos2(x, 96.),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            let _ = ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events: events.into(),
                    ..Default::default()
                },
                |_| {
                    clip.overlay(&ctx, bounds, &mut sound, &mut 65, &Default::default());
                },
            );
            let now = clip.timeline.lock().unwrap().position();
            assert!(now > previous && !sound);
            previous = now;
        }
    }
}

#[test]
fn video_clock_leaves_seek_space_with_tracks() {
    use crate::test_ui::TestContext;
    let ctx = Context::default();
    let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
    clip.has_audio = true;
    clip.tracks = mpv::Tracks {
        audio: vec![],
        subtitles: vec![mpv::Track {
            id: 1,
            title: None,
            language: None,
            selected: false,
        }],
    }
    .into();
    let mut frame = |width, elapsed, duration, paused, expected: Option<&str>| {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, 128.));
        clip.paused.store(paused, Ordering::Release);
        clip.timeline.lock().unwrap().timing = [Some(elapsed), duration];
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events: vec![egui::Event::PointerMoved(bounds.center())],
                ..Default::default()
            },
            |_| {
                clip.overlay(&ctx, bounds, &mut true, &mut 65, &Default::default());
            },
        );
        let seek = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.height() <= 5. && r.rect.width() > 10. => Some(r.rect),
                _ => None,
            })
            .unwrap();
        let label = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) => {
                assert!(t.visual_bounding_rect().right() < seek.left());
                Some(t.galley.text())
            }
            _ => None,
        });
        assert_eq!(label, expected);
        seek
    };
    let short = frame(512., 38., Some(168.), false, Some("0:38 / 2:48"));
    assert!(short.width() >= 170.);
    let end = Some(3723.);
    let seek = frame(512., 59., end, false, Some("0:59 / 1:02:03"));
    assert_eq!(frame(512., 60., end, false, Some("1:00 / 1:02:03")), seek);
    assert_eq!(
        frame(512., 3599., end, false, Some("59:59 / 1:02:03")),
        seek
    );
    assert_eq!(
        frame(512., 3600., end, true, Some("1:00:00 / 1:02:03")),
        seek
    );
    frame(512., 38., None, false, Some("0:38"));
    frame(340., 3600., end, true, Some("1:00:00"));
    frame(210., 3600., end, true, None);
}
