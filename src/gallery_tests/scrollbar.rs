use super::*;

fn button(x: f32, y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: egui::pos2(x, y),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

fn frame(
    ctx: &egui::Context,
    v: &mut Viewer,
    width: f32,
    events: Vec<Event>,
) -> crate::test_ui::TestOutput {
    let input = egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 256.),
        )),
        ..Default::default()
    };
    let out = ctx.test_ui(input, |ui| v.draw(ui, None));
    assert!(
        !out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
    out
}

#[test]
fn adding_a_column_keeps_the_visible_fraction_of_a_clipped_row() {
    // At 639 points, 91.5 of the 321.5-point row remain, including the gap.
    // At 640 the same fraction ends at y=61.1, with the gap centered at 59.1.
    // At 383 points, 143 of 387 points remain, becoming 71.7 at 384.
    for (width, height, count, scroll, x, boundary, index, columns) in [
        (639., 600., 100, 3445., 500., 59., 20, 3),
        (383., 256., 20, 1792., 45., 70., 4, 2),
    ] {
        for (y, expected) in [(boundary - 3., index), (boundary + 3., index + columns)] {
            let ctx = egui::Context::default();
            let mut v = viewer(&ctx, None);
            v.session = OpenPaths::new("one".into(), vec!["one".into(); count - 1], Depth::Shallow)
                .open(&Default::default())
                .map(Some);
            v.gallery.visible = true;
            let input = |w, events| egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(w, height),
                )),
                events,
                ..Default::default()
            };
            let wheel = Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -scroll),
                modifiers: Default::default(),
            };
            let _ = ctx.test_ui(input(width, vec![wheel]), |ui| v.draw(ui, None));
            let _ = ctx.test_ui(input(width + 1., vec![]), |ui| v.draw(ui, None));
            assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
            let clicks = vec![button(x, y, true), button(x, y, false)];
            let _ = ctx.test_ui(input(width + 1., clicks), |ui| v.draw(ui, None));
            assert_eq!(
                v.session.unwrap().unwrap().index(),
                expected,
                "width {width}, y {y}"
            );
        }
    }
}

#[test]
fn gallery_resize_keeps_the_scrolled_occurrence_until_keyboard_navigation() {
    for keyboard in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        if keyboard {
            frame(&ctx, &mut v, 256., vec![button(251., 251., true)]);
            frame(&ctx, &mut v, 256., vec![button(251., 251., false)]);
        } else {
            gallery_page(&ctx, &mut v, -4.);
        }
        // The last occurrence moves into the second column, then back.
        for width in [257., 512., 256.] {
            let out = frame(&ctx, &mut v, width, vec![]);
            assert!(thumb(&out).unwrap().bottom() >= 255., "width {width}");
        }
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
        if keyboard {
            let out = draw_at(&ctx, &mut v, &[Key::ArrowRight], egui::Vec2::splat(256.));
            assert_eq!(outline(&out), ctx.content_rect());
        } else {
            click(&ctx, &mut v, 45.);
            assert_eq!(v.session.unwrap().unwrap().index(), 3);
        }
    }
}

#[test]
fn dragging_to_partial_last_row_preserves_current_image_until_a_cell_opens() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = OpenPaths::new(
        "one".into(),
        vec!["two".into(), "three".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    frame(&ctx, &mut v, 600., vec![button(598., 10., true)]);
    frame(&ctx, &mut v, 600., vec![button(120., 255., false)]);
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    frame(
        &ctx,
        &mut v,
        600.,
        vec![button(120., 120., true), button(120., 120., false)],
    );
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

pub(super) fn thumb(out: &egui::FullOutput) -> Option<egui::Rect> {
    out.shapes.iter().rev().find_map(|s| match &s.shape {
        egui::Shape::Rect(r)
            if r.rect.width() <= 10.
                && r.rect.height() >= 32.
                && r.rect.height() < 256.
                && r.fill != egui::Color32::TRANSPARENT =>
        {
            Some(r.rect)
        }
        _ => None,
    })
}

#[test]
fn a_full_change_queue_keeps_the_scrollbar_drag_until_release() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::first_arrival(
        "one.png".into(),
        Sort::Original,
    )));
    let changes = v.opening.synthetic_arrivals();
    for path in ["two.png", "three.png", "four.png"] {
        changes.send(path.into()).unwrap();
    }
    frame(&ctx, &mut v, 512., vec![]);
    frame(&ctx, &mut v, 512., vec![button(509., 8., true)]);
    for index in 0..256 {
        changes
            .send(PathBuf::from(format!("new{index}.png")).into())
            .unwrap();
    }
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::PointerMoved(egui::pos2(100., 255.))],
    );
    assert_eq!(thumb(&out).unwrap().bottom(), 256.);
    frame(&ctx, &mut v, 512., vec![button(100., 255., false)]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().len(), 4);
    frame(&ctx, &mut v, 512., vec![]);
    assert_eq!(v.session.unwrap().unwrap().len(), 260);
}

#[test]
fn thumb_follows_drag_through_resize_and_discovery() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::PointerMoved(egui::pos2(509., 8.))],
    );
    assert_eq!(thumb(&out).unwrap().top(), 0.);
    frame(&ctx, &mut v, 512., vec![button(509., 8., true)]);
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::PointerMoved(egui::pos2(100., 255.))],
    );
    assert_eq!(thumb(&out).unwrap().bottom(), 256.);
    let session = v.session.as_mut().unwrap().as_mut().unwrap();
    session::Batches::default()
        .expand("five".into(), &Default::default(), |batch| {
            session.append(batch.take())
        })
        .unwrap();
    let out = frame(&ctx, &mut v, 450., vec![]);
    assert_eq!(thumb(&out).unwrap().bottom(), 256.);
    frame(&ctx, &mut v, 450., vec![button(100., 255., false)]);
    frame(
        &ctx,
        &mut v,
        450.,
        vec![button(120., 120., true), button(120., 120., false)],
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 4);
}

#[test]
#[ignore = "local thumbnail scrub benchmark"]
fn measure_scrollbar_scrub() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let path = PathBuf::from("tests/images/corners-rotate.png");
    v.session = OpenPaths::new(path.clone(), vec![path; 79999], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let mut elapsed = std::time::Duration::ZERO;
    let mut uploads = 0;
    for i in 0..=120 {
        let start = Instant::now();
        let event = if i == 0 {
            button(509., 8., true)
        } else {
            Event::PointerMoved(egui::pos2(509., 8. + 1.8 * i as f32))
        };
        let out = frame(&ctx, &mut v, 512., vec![event]);
        elapsed += start.elapsed();
        assert!(
            !v.gallery.draining(),
            "transient rows started thumbnail jobs"
        );
        uploads += out
            .uploads()
            .filter(|(_, d)| d.image.resolution() == [2, 3])
            .count();
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    let start = Instant::now();
    let mut events = vec![button(511., 255., false)];
    loop {
        let out = frame(&ctx, &mut v, 512., std::mem::take(&mut events));
        if out.uploads().any(|(_, d)| d.image.resolution() == [2, 3]) {
            break;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
    }
    eprintln!(
        "mean frame {:?}, transient uploads {uploads}, first upload after release {:?}",
        elapsed / 121,
        start.elapsed()
    );
    assert_eq!(uploads, 0);
    frame(
        &ctx,
        &mut v,
        512.,
        vec![button(490., 120., true), button(490., 120., false)],
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 79999);
}

#[test]
fn release_before_wheel_in_one_frame_ends_drag() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    frame(&ctx, &mut v, 512., vec![button(509., 8., true)]);
    frame(
        &ctx,
        &mut v,
        512.,
        vec![
            button(511., 255., false),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., 64.),
                modifiers: Default::default(),
            },
        ],
    );
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::PointerMoved(egui::pos2(100., 8.))],
    );
    assert_eq!(thumb(&out).unwrap().bottom(), 224.);
}

#[test]
fn thumb_fades_after_wheel_scroll_and_hides_when_rows_fit() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -50.),
            modifiers: Default::default(),
        }],
    );
    let thin = thumb(&out).unwrap();
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![Event::PointerMoved(egui::pos2(509., 8.))],
    );
    assert!(thumb(&out).unwrap().width() > thin.width());
    let out = ctx.test_ui(
        egui::RawInput {
            time: Some(4.),
            events: vec![Event::PointerGone],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(thumb(&out).is_none());
    let out = frame(
        &ctx,
        &mut v,
        1024.,
        vec![Event::PointerMoved(egui::pos2(1023., 8.))],
    );
    assert!(thumb(&out).is_none());
}

#[test]
fn wheel_momentum_does_not_drop_a_scrollbar_press() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let out = frame(
        &ctx,
        &mut v,
        512.,
        vec![
            button(509., 8., true),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -50.),
                modifiers: Default::default(),
            },
            Event::PointerMoved(egui::pos2(100., 140.)),
        ],
    );
    assert_eq!(thumb(&out).unwrap().bottom(), 256.);
}

#[test]
fn wheel_invalidates_a_cell_press_before_release() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    frame(
        &ctx,
        &mut v,
        512.,
        vec![
            button(350., 120., true),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -50.),
                modifiers: Default::default(),
            },
            button(350., 120., false),
        ],
    );
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
}

#[test]
fn plain_thumb_matches_the_tab_strip_and_keeps_its_fill_on_hover() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        let out = frame(
            &ctx,
            &mut v,
            512.,
            vec![Event::PointerMoved(egui::pos2(509., 8.))],
        );
        for (out, expanded) in [
            (out, true),
            (
                frame(
                    &ctx,
                    &mut v,
                    512.,
                    vec![Event::PointerMoved(egui::pos2(100., 8.))],
                ),
                false,
            ),
        ] {
            let handle = thumb(&out).unwrap();
            let plate = |bounds| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.rect == bounds => Some((r.fill, r.stroke)),
                        _ => None,
                    })
                    .expect("floating control")
            };
            let strip = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.left() == 10. && r.rect.width() == 28. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("tab strip");
            if expanded {
                assert_eq!(plate(handle).0, plate(strip).0);
            } else {
                assert_eq!(plate(handle), plate(strip));
            }
            let has_grip = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect != handle && handle.contains_rect(r.rect) && r.rect.center() == handle.center()));
            assert!(!has_grip, "scroll thumb should be plain");
        }
    }
}

#[test]
fn appearance_contrasts_the_highlight_and_scrollbar_against_bright_and_dark_tiles() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        let out = frame(
            &ctx,
            &mut v,
            512.,
            vec![Event::PointerMoved(egui::pos2(509., 8.))],
        );
        let handle = thumb(&out).unwrap();
        let tile = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(254., 254.));
        for rect in [tile, handle] {
            let mut colors = vec![];
            for s in &out.shapes {
                if let egui::Shape::Rect(r) = &s.shape
                    && r.rect.intersect(s.clip_rect) == rect
                {
                    if r.stroke.width > 0. {
                        colors.push(r.stroke.color);
                    }
                    if rect == handle {
                        colors.push(r.fill);
                    }
                }
            }
            for backdrop in [Color32::WHITE, Color32::BLACK] {
                assert!(
                    colors
                        .iter()
                        .any(
                            |&color| (backdrop.blend(color).intensity() - backdrop.intensity())
                                .abs()
                                > 0.65
                        ),
                    "{theme:?} {rect:?} {colors:?}"
                );
            }
        }
    }
}
