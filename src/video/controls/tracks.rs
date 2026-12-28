use super::*;
use crate::menu::{self, classic};
use crate::scrollbar::StyledScroll as _;
use egui::{Event, Key};
use mpv::Selection;

struct Row {
    heading: Option<&'static str>,
    name: String,
    selected: bool,
    choice: Selection,
}

#[derive(Default)]
pub(in crate::video) struct TrackList(Vec<Row>);

impl TrackList {
    pub(super) fn available(&self) -> bool {
        !self.0.is_empty()
    }

    pub(in crate::video) fn has_subtitles(&self) -> bool {
        self.0
            .iter()
            .any(|row| matches!(row.choice, Selection::Subtitle(Some(_))))
    }
}

// Resolve labels once per decoder update. Rows keep the decoder ID even when
// titles are duplicated, missing or too wide to display in full.
impl From<mpv::Tracks> for TrackList {
    fn from(tracks: mpv::Tracks) -> Self {
        if tracks.audio.len() < 2 && tracks.subtitles.is_empty() {
            return Self::default();
        }
        let mut rows = Vec::new();
        for (heading, group, audio) in [
            ("Audio", tracks.audio, true),
            ("Subtitles", tracks.subtitles, false),
        ] {
            if group.is_empty() {
                continue;
            }
            if !audio {
                rows.push(Row {
                    heading: Some(heading),
                    name: "Off".into(),
                    selected: !group.iter().any(|t| t.selected),
                    choice: Selection::Subtitle(None),
                });
            }
            let labels: Vec<_> = group.iter().map(label).collect();
            let mut counts = std::collections::HashMap::new();
            for name in &labels {
                *counts.entry(name).or_insert(0) += 1;
            }
            for (i, (track, name)) in group.iter().zip(&labels).enumerate() {
                let name = if name.is_empty() {
                    format!("{heading} {}", i + 1)
                } else if counts[name] > 1 || (!audio && name == "Off") {
                    format!("{} · {name}", i + 1)
                } else {
                    name.clone()
                };
                rows.push(Row {
                    heading: (audio && i == 0).then_some(heading),
                    name,
                    selected: track.selected,
                    choice: if audio {
                        Selection::Audio(track.id)
                    } else {
                        Selection::Subtitle(Some(track.id))
                    },
                });
            }
        }
        Self(rows)
    }
}

#[derive(Default)]
pub(in crate::video) struct TrackMenu {
    focus: Option<usize>,
    activate: bool,
    moved: bool,
    shown: bool,
}

impl Clip {
    // Egui still needs its pointer state and smooth scroll delta to operate the modal.
    // The viewer also reads events directly, including on the dismissal frame.
    pub fn track_input(&mut self, ctx: &Context) {
        let Some(menu) = &mut self.track_menu else {
            return;
        };
        let count = self.tracks.0.len();
        let dismiss = ctx.input_mut(|i| {
            let mut dismiss = !i.focused || i.viewport().focused == Some(false);
            menu.moved = false;
            for e in &i.events {
                match e {
                    Event::Key {
                        key: Key::Escape,
                        pressed: true,
                        ..
                    }
                    | Event::WindowFocused(false) => dismiss = true,
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() && count > 0 => {
                        match key {
                            Key::ArrowDown => {
                                menu.focus = Some(menu.focus.map_or(0, |n| (n + 1) % count))
                            }
                            Key::ArrowUp => {
                                menu.focus = Some((menu.focus.unwrap_or(0) + count - 1) % count)
                            }
                            Key::Enter => menu.activate = true,
                            _ => continue,
                        }
                        menu.moved = true;
                    }
                    Event::PointerMoved(_) => menu.focus = None,
                    _ => {}
                }
            }
            i.events.retain(|e| matches!(e, Event::WindowFocused(_)));
            dismiss
        });
        if dismiss {
            self.track_menu = None;
            ctx.request_repaint();
        }
    }

    pub(super) fn show_tracks(&mut self, ctx: &Context, anchor: Pos2) {
        let Some(menu) = &mut self.track_menu else {
            return;
        };
        let bounds = ctx.content_rect();
        let id = egui::Id::unique(("video tracks", ctx.viewport_id()));
        let mut choice = None;
        let modal = egui::Modal::new(id)
            .area(
                egui::Area::new(id)
                    .order(egui::Order::Foreground)
                    .fade_in(false)
                    .pivot(Align2::RIGHT_BOTTOM)
                    .fixed_pos(anchor),
            )
            .backdrop_color(Color32::TRANSPARENT)
            .frame(menu::surface(ctx.global_style().visuals.dark_mode, true))
            .show(ctx, |ui| {
                ui.set_width((bounds.width() - 24.).min(264.));
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_max_height(
                    (anchor.y - bounds.top() - 16.)
                        .clamp(60., 360.)
                        .min(bounds.height() - 12.),
                );
                let mut area = egui::ScrollArea::vertical().min_scrolled_height(1.);
                if !menu.shown {
                    area = area.vertical_scroll_offset(0.);
                    menu.shown = true;
                }
                area.show_styled(ui, |ui| {
                    for (index, row) in self.tracks.0.iter().enumerate() {
                        if let Some(heading) = row.heading {
                            if index > 0 {
                                menu::separator(ui);
                            }
                            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 21.));
                            ui.painter().text(
                                rect.left_center() + vec2(20., 0.),
                                Align2::LEFT_CENTER,
                                heading,
                                FontId::proportional(12.),
                                classic::Colors::new(ui.visuals().dark_mode).soft,
                            );
                        }
                        if menu.row(ui, row, index) {
                            choice = Some(row.choice);
                        }
                    }
                });
            });
        menu.activate = false;
        if let Some(choice) = choice
            && let Some(sender) = &self.select
        {
            let _ = sender.send(choice);
        }
        if choice.is_some() || modal.should_close() || ctx.input(|i| i.pointer.secondary_pressed())
        {
            self.track_menu = None;
            ctx.request_repaint();
        }
    }
}

fn label(track: &mpv::Track) -> String {
    let code = track.language.as_deref().unwrap_or_default().trim();
    let language = match code.to_ascii_lowercase().as_str() {
        "und" => "",
        "en" | "eng" => "English",
        "ja" | "jpn" => "Japanese",
        "it" | "ita" => "Italian",
        "es" | "spa" => "Spanish",
        "fr" | "fre" | "fra" => "French",
        "de" | "ger" | "deu" => "German",
        "ko" | "kor" => "Korean",
        "zh" | "chi" | "zho" => "Chinese",
        "pt" | "por" => "Portuguese",
        "ru" | "rus" => "Russian",
        "ar" | "ara" => "Arabic",
        "hi" | "hin" => "Hindi",
        _ => code,
    };
    let title = track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (language, title) {
        ("", Some(title)) => title.to_owned(),
        (_, Some(title)) if !language.eq_ignore_ascii_case(title) => {
            format!("{language} · {title}")
        }
        _ => language.to_owned(),
    }
}

impl TrackMenu {
    fn row(&self, ui: &mut egui::Ui, row: &Row, index: usize) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 25.), egui::Sense::click());
        let focused = self.focus == Some(index);
        if focused && self.moved {
            response.scroll_to_me(None);
        }
        if ui.is_rect_visible(rect) {
            let colors = classic::Colors::new(ui.visuals().dark_mode);
            let painter = ui.painter();
            let ink = if focused || (self.focus.is_none() && response.hovered()) {
                painter.rect_filled(rect, 6., colors.blue);
                Color32::WHITE
            } else {
                colors.text
            };
            if row.selected {
                classic::check(painter, rect.left_center() + vec2(6., 0.), ink);
            }
            let mut job =
                egui::text::LayoutJob::simple_singleline(row.name.clone(), classic::font(), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 32.).max(1.));
            let galley = painter.layout_job(job);
            if galley.elided {
                response.clone().on_hover_text(&row.name);
            }
            painter.galley(
                rect.left_center() + vec2(20., -galley.size().y / 2.),
                galley,
                ink,
            );
        }
        response.clicked_by(egui::PointerButton::Primary) || (focused && self.activate)
    }
}
#[test]
fn video_track_picker_routes_input_and_applies_choices_to_this_clip() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key, PointerButton};
    let ctx = Context::default();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(320., 270.));
    let mut clip = Clip::new("clip.mp4".into(), "mp4", false, 65);
    let (sender, commands) = mpsc::channel();
    clip.select = Some(sender);
    let mut content = Content::Waiting(Duration::ZERO);
    clip.worker_started = true;
    clip.updates.lock().unwrap().tracks = Some(mpv::Tracks {
        audio: vec![],
        subtitles: vec![mpv::Track {
            id: 32,
            language: Some("ita".into()),
            title: Some("Commentary".into()),
            selected: false,
        }],
    });
    let click = |pos| {
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .to_vec()
    };
    let key = |key| Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
        physical_key: None,
    };
    let mut frame = |events| {
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| {
                clip.track_input(&ctx);
                clip.poll(&ctx, &mut content, false);
                clip.controls(&ctx, false, &mut false, &mut 65);
                clip.overlay(&ctx, bounds, &mut false, &mut 65, &Default::default());
            },
        )
    };
    let open = || click(pos2(292., 238.));
    let _ = frame(open());
    let _ = frame(vec![]);
    let out = frame(vec![]);
    out.assert_contrast(
        egui::Theme::Dark,
        &["Subtitles", "Off", "Italian · Commentary"],
    );
    let target = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Italian · Commentary" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let _ = frame(click(target));
    assert_eq!(commands.try_recv(), Ok(Selection::Subtitle(Some(32))));
    let _ = frame(vec![]);
    let _ = frame(open());
    let _ = frame(vec![]);
    let _ = frame(vec![
        key(Key::Space),
        key(Key::V),
        key(Key::L),
        key(Key::ArrowDown),
        key(Key::Enter),
    ]);
    assert_eq!(commands.try_recv(), Ok(Selection::Subtitle(None)));
    for dismiss in [
        click(pos2(28., 238.)),
        vec![key(Key::Escape)],
        vec![Event::WindowFocused(false)],
    ] {
        let _ = frame(vec![]);
        let _ = frame(open());
        let _ = frame(vec![]);
        let _ = frame(dismiss);
        let _ = frame(vec![]);
        let out = frame(vec![]);
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="Subtitles"))
        );
    }
    assert!(commands.try_recv().is_err());
    assert!(!clip.paused.load(Ordering::Acquire));
    assert!(clip.timeline.lock().unwrap().seek.is_none());
}

#[test]
fn video_track_picker_keeps_long_lists_inside_a_compact_window() {
    use crate::test_ui::TestContext;
    let ctx = Context::default();
    ctx.set_theme(egui::Theme::Light);
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(210., 180.));
    let mut clip = Clip::new("clip.mp4".into(), "mp4", false, 65);
    let (sender, commands) = mpsc::channel();
    clip.select = Some(sender);
    clip.tracks = mpv::Tracks {
        audio: (1..=35)
            .map(|id| mpv::Track {
                id,
                language: Some("jpn".into()),
                title: Some("A long title".repeat(12)),
                selected: id == 1,
            })
            .collect(),
        subtitles: vec![],
    }
    .into();
    let mut frame = |events| {
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| {
                clip.track_input(&ctx);
                clip.overlay(&ctx, bounds, &mut false, &mut 65, &Default::default());
            },
        )
    };
    let _ = frame(
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: pos2(182., 148.),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .to_vec(),
    );
    let _ = frame(vec![]);
    let out = frame(vec![]);
    let first = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text().starts_with("1 · Japanese") => Some(t),
            _ => None,
        })
        .unwrap();
    assert!(first.galley.elided);
    assert!(bounds.contains_rect(first.visual_bounding_rect()));
    assert!(first.visual_bounding_rect().bottom() < 128.);
    let _ = frame(
        [Key::ArrowUp, Key::Enter]
            .map(|key| Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
                physical_key: None,
            })
            .to_vec(),
    );
    assert_eq!(commands.try_recv(), Ok(Selection::Audio(35)));
}

#[test]
fn video_v_toggles_only_available_subtitles_without_waking_controls() {
    use crate::{idle_pointer::IdlePointer, test_ui::TestContext};
    use egui::{Modifiers, RawInput};
    let ctx = Context::default();
    let mut clip = Clip::new("clip.mkv".into(), "mkv", false, 65);
    let (sender, commands) = mpsc::channel();
    clip.select = Some(sender);
    let mut idle = IdlePointer::default();
    let key = |pressed, modifiers| Event::Key {
        key: Key::V,
        pressed,
        repeat: false,
        physical_key: None,
        modifiers,
    };
    let plain = || key(true, Modifiers::NONE);
    let release = || key(false, Modifiers::NONE);
    let mut frame = |clip: &mut Clip, time, events| {
        ctx.test_ui(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |_| {
                clip.controls(&ctx, false, &mut false, &mut 65);
                clip.overlay(&ctx, ctx.content_rect(), &mut false, &mut 65, &idle);
                idle.on_canvas = true;
                idle.update(&ctx);
            },
        )
    };
    let track = |id| mpv::Track {
        id,
        language: None,
        title: None,
        selected: false,
    };
    clip.tracks = mpv::Tracks {
        audio: vec![track(1), track(2)],
        subtitles: vec![],
    }
    .into();
    let _ = frame(
        &mut clip,
        1.,
        vec![Event::PointerMoved(pos2(40., 40.)), plain(), release()],
    );
    assert!(commands.try_recv().is_err());
    clip.tracks = mpv::Tracks {
        audio: vec![],
        subtitles: vec![track(3)],
    }
    .into();
    let _ = frame(&mut clip, 4., vec![key(true, Modifiers::SHIFT), release()]);
    let _ = frame(
        &mut clip,
        5.,
        vec![Event::WindowFocused(false), plain(), release()],
    );
    assert!(commands.try_recv().is_err());
    let _ = frame(&mut clip, 6., vec![]);
    let out = frame(&mut clip, 9., vec![plain()]);
    assert_eq!(out.platform_output.cursor_icon, egui::CursorIcon::None);
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="0:00"))
    );
    assert_eq!(commands.try_recv(), Ok(Selection::ToggleSubtitles));
    let _ = frame(&mut clip, 10., vec![plain(), release()]);
    assert!(commands.try_recv().is_err());
    // Two distinct taps delivered in a single frame cancel each other.
    let _ = frame(&mut clip, 11., vec![plain(), release(), plain(), release()]);
    assert!(commands.try_recv().is_err());
}
