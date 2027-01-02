use super::*;

fn primary(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    }
}

fn pointer(ctx: &egui::Context, v: &mut Viewer, size: egui::Vec2, events: Vec<Event>) {
    ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

pub(super) fn click_at(ctx: &egui::Context, v: &mut Viewer, size: egui::Vec2, pos: egui::Pos2) {
    pointer(ctx, v, size, vec![primary(pos, true), primary(pos, false)]);
}

#[test]
fn folder_button_drills_down_steps_within_direct_files_and_returns_to_grid() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        [
            "Set/Kyoto/one.png",
            "root.png",
            "Set/a.png",
            "other.png",
            "Set/b.png",
        ]
        .into_iter()
        .map(Into::into),
    )));
    let size = egui::vec2(512., 256.);
    let press = |v: &mut Viewer, x, y| click_at(&ctx, v, size, egui::pos2(x, y));
    let shows = |v: &mut Viewer, text: &str| {
        draw_at(&ctx, v, &[], size)
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==text))
    };
    v.show_file_info = true;
    let flat = draw_at(&ctx, &mut v, &[Key::G, Key::End], size);
    let previous = outline(&flat);
    press(&mut v, 484., 228.);
    assert!(shows(&mut v, "Set"));
    assert!(shows(&mut v, "2 images"));
    draw(&ctx, &mut v, &[Key::G]);
    assert!(v.gallery.visible, "a selected folder has no image to open");
    press(&mut v, 160., 120.);
    assert!(shows(&mut v, "Kyoto"));
    assert!(shows(&mut v, "2 images"));
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert!(shows(&mut v, "2 images"));
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert!(shows(&mut v, "1 of 2"));
    draw(&ctx, &mut v, &[Key::End, Key::Enter]);
    assert!(shows(&mut v, "2 of 2"));
    assert!(!v.gallery.visible);
    assert!(gallery_session(&v).current().ends_with("b.png"));
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert!(shows(&mut v, "1 of 2"));
    assert!(gallery_session(&v).current().ends_with("a.png"));
    draw(&ctx, &mut v, &[Key::G, Key::Backspace]);
    assert!(shows(&mut v, "Set"));
    press(&mut v, 484., 228.);
    assert!(v.gallery.visible);
    assert!(!shows(&mut v, "Set"));
    assert!(shows(&mut v, "5 of 5"));
    assert_eq!(outline(&draw_at(&ctx, &mut v, &[], size)), previous);
    assert_eq!(gallery_session(&v).index(), 4);
}

#[test]
fn dragging_a_folder_never_offers_its_cover_and_direct_files_drag_normally() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        ["Pics/day.png", "Pics/Set/night.png"]
            .into_iter()
            .map(Into::into),
    )));
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    for x in [100., 350.] {
        let start = egui::pos2(x, 100.);
        pointer(
            &ctx,
            &mut v,
            size,
            vec![
                primary(start, true),
                Event::PointerMoved(start + egui::vec2(40., 0.)),
            ],
        );
        pointer(&ctx, &mut v, size, vec![primary(start, false)]);
    }
    assert_eq!(
        v.gallery.drag.offered,
        [std::path::absolute("Pics/day.png").unwrap()]
    );
    assert!(v.gallery.visible);
}

#[test]
fn sorting_keeps_the_highlight_on_the_same_repeated_picture() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        [
            "Pics/z.png",
            "Pics/Set/nested.png",
            "Pics/z.png",
            "Pics/a.png",
        ]
        .into_iter()
        .map(Into::into),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, egui::vec2(512., 256.), egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::ArrowRight]);
    let selected = gallery_session(&v).current_occurrence();
    assert_eq!(gallery_session(&v).index(), 2);
    gallery_sort(&ctx, &mut v, Sort::Name);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).current_occurrence(), selected);
}

#[test]
fn large_mixed_collection_groups_relative_and_absolute_inputs_without_a_second_walk() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    let absolute = std::env::current_dir().unwrap().join("album");
    let paths = (0..80_000)
        .map(|i| absolute.join(format!("Japan/Kyoto/Evening/{i}.png")))
        .chain([
            "album/Japan/Osaka/Evening/blue.png".into(),
            "album/front.png".into(),
            absolute.join("front.png"),
        ]);
    v.session = Ok(Some(crate::session::Session::synthetic_paths(paths)));
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, egui::vec2(512., 256.), egui::pos2(484., 228.));
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    for label in ["Japan", "80,001", "2 images"] {
        assert!(
            frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label)),
            "missing {label}"
        );
    }
}

#[test]
fn nested_search_enter_opens_the_first_match_and_tab_switch_keeps_the_folder() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        ["Pics/East/a.png", "Pics/East/b.png", "Pics/West/b.png"]
            .into_iter()
            .map(Into::into),
    )));
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::Enter]);
    tabs::shortcut(&ctx, &mut v, tabs::command(), Key::T);
    tabs::shortcut(&ctx, &mut v, egui::Modifiers::CTRL, Key::Tab);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("b.png".into())]);
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert_eq!(
        gallery_session(&v).current(),
        std::path::Path::new("Pics/East/b.png")
    );
}

#[test]
fn returning_after_a_sort_highlights_the_visited_folder_and_shows_arrivals() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut session = crate::session::Session::synthetic_paths(
        ["Pics/West/a.png", "Pics/East/b.png"]
            .into_iter()
            .map(Into::into),
    );
    session.enable_arrivals();
    v.session = Ok(Some(session));
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, egui::vec2(512., 256.), egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::Enter]);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .arrive("Pics/West/new.png".into());
    gallery_sort(&ctx, &mut v, Sort::Name);
    draw(&ctx, &mut v, &[Key::Backspace]);
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::End, Key::Enter]);
    assert!(gallery_session(&v).current().ends_with("West/new.png"));
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert!(gallery_session(&v).current().ends_with("West/a.png"));
}

#[test]
fn compact_folder_counts_and_mixed_labels_render_without_file_info() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    assert!(!v.show_file_info);
    v.gallery.apply_thumbnail_size(128);
    let name =
        if cfg!(target_os = "macos") || std::env::var_os("PUREVIEWER_REQUIRE_CJK_FONT").is_some() {
            "été猫"
        } else {
            "été"
        };
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        [
            format!("Pics/{name}/Day/a.png"),
            format!("Pics/{name}/b.png"),
            "Pics/c.png".into(),
        ]
        .into_iter()
        .map(Into::into),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    click_at(&ctx, &mut v, egui::vec2(512., 256.), egui::pos2(484., 228.));
    tabs::expect_glyphs(&ctx, &mut v, name);
    tabs::expect_glyphs(&ctx, &mut v, "2");
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    tabs::expect_glyphs(&ctx, &mut v, name);
}

fn in_folders(ctx: &egui::Context, paths: impl Iterator<Item = std::path::PathBuf>) -> Viewer {
    let mut v = viewer(ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(paths)));
    draw(ctx, &mut v, &[Key::G]);
    click_at(ctx, &mut v, egui::vec2(512., 256.), egui::pos2(484., 228.));
    v
}

#[test]
fn adding_a_file_above_the_current_folder_keeps_navigation_and_prefetch_local() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["Pics/A/one.png", "Pics/A/two.png"]
            .into_iter()
            .map(Into::into),
    );
    draw(&ctx, &mut v, &[Key::Enter]);
    let session = v.session.as_mut().unwrap().as_mut().unwrap();
    session::Batches::default()
        .expand("Pics/outside.png".into(), &Default::default(), |batch| {
            session.append(batch.take())
        })
        .unwrap();
    assert_eq!(session.len(), 3);
    let files = v.gallery.image_files(session);
    assert_eq!(
        session.neighbors_in(files, 1, 1),
        [std::path::PathBuf::from("Pics/A/two.png")]
    );
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert!(gallery_session(&v).current().ends_with("A/two.png"));
}

#[test]
fn escape_restores_the_original_folder_highlight_and_scroll() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, (0..24).map(|i| format!("Pics/{i}.png").into()));
    let size = egui::vec2(512., 256.);
    let before = outline(&draw_at(&ctx, &mut v, &[Key::End], size));
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("0.png".into())]);
    draw(&ctx, &mut v, &[]);
    assert_eq!(gallery_session(&v).index(), 0);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert_eq!(gallery_session(&v).index(), 23);
    assert_eq!(outline(&draw_at(&ctx, &mut v, &[], size)), before);
}

#[test]
fn live_empty_then_refill_keeps_the_tab_in_folder_view() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, ["Pics/a.png"].into_iter().map(Into::into));
    let session = session::Session::first_arrival("Pics/a.png".into(), Sort::Original);
    v.session = Ok(Some(session));
    let session = v.session.as_mut().unwrap().as_mut().unwrap();
    let removal = session.remove(std::path::Path::new("Pics/a.png")).unwrap();
    v.gallery.removed(&ctx, session, removal);
    v.session = Ok(Some(session::Session::first_arrival(
        "Pics/b.png".into(),
        Sort::Original,
    )));
    draw(&ctx, &mut v, &[]);
    assert_eq!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap()),
        Some(&[0][..])
    );
}

#[test]
fn sorting_a_long_folder_list_reveals_the_moved_highlight() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..20).rev().map(|i| format!("Pics/Set{i}/a.png").into()),
    );
    draw(&ctx, &mut v, &[Key::End]);
    gallery_sort(&ctx, &mut v, Sort::Name);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(outline(&frame).contains(egui::pos2(100., 100.)));
}

#[test]
fn clearing_empty_results_after_switching_views_allows_copy_again() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["tests/images/corners-mirror.png"]
            .into_iter()
            .map(Into::into),
    )));
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("missing".into())]);
    draw(&ctx, &mut v, &[]);
    assert_eq!(gallery_session(&v).matches().len(), 0);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        draw(&ctx, &mut v, &[]);
        if v.gallery
            .copy_index(&ctx, gallery_session(&v), egui::pos2(100., 100.))
            .is_some()
        {
            break;
        }
        assert!(Instant::now() < deadline, "direct image was not copyable");
    }
}

#[test]
fn same_named_folders_keep_independent_selections() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["East/Day/one.png", "East/Day/two.png", "West/Day/three.png"]
            .into_iter()
            .map(Into::into),
    );
    let press = |v: &mut Viewer, keys: &[Key]| draw(&ctx, v, keys);
    press(&mut v, &[Key::Enter]);
    press(&mut v, &[Key::ArrowRight, Key::Enter]);
    press(&mut v, &[Key::End]);
    assert!(gallery_session(&v).current().ends_with("East/Day/two.png"));
    for key in [
        Key::Backspace,
        Key::Backspace,
        Key::ArrowRight,
        Key::Enter,
        Key::ArrowRight,
        Key::Enter,
        Key::End,
    ] {
        press(&mut v, &[key]);
    }
    assert!(
        gallery_session(&v)
            .current()
            .ends_with("West/Day/three.png")
    );
    for key in [
        Key::Backspace,
        Key::Backspace,
        Key::ArrowLeft,
        Key::Enter,
        Key::Enter,
        Key::Enter,
    ] {
        press(&mut v, &[key]);
    }
    assert!(!v.gallery.visible);
    assert!(gallery_session(&v).current().ends_with("East/Day/two.png"));
}

#[test]
fn returning_to_a_reordered_parent_reveals_its_highlight() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..20).rev().map(|i| format!("Pics/Set{i}/a.png").into()),
    );
    draw(&ctx, &mut v, &[Key::End]);
    draw(&ctx, &mut v, &[Key::Enter]);
    gallery_sort(&ctx, &mut v, Sort::Name);
    draw(&ctx, &mut v, &[Key::Backspace]);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(outline(&frame).contains(egui::pos2(100., 100.)));
}

#[test]
fn a_narrower_folder_grid_keeps_the_highlight_visible() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, (0..8).map(|i| format!("Pics/{i}.png").into()));
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(256., 256.));
    assert!(outline(&frame).contains(egui::pos2(100., 100.)));
}

#[test]
fn backspace_during_search_keeps_the_parent_selection_on_escape() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/a.png", "A/b.png", "B/c.png"]
            .into_iter()
            .map(Into::into),
    );
    for key in [
        Key::Enter,
        Key::End,
        Key::Slash,
        Key::ArrowDown,
        Key::Backspace,
        Key::Escape,
        Key::Enter,
        Key::End,
        Key::Enter,
    ] {
        draw(&ctx, &mut v, &[key]);
    }
    assert!(gallery_session(&v).current().ends_with("A/b.png"));
}

#[test]
fn escape_restores_the_last_navigated_file_after_refining_search() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/a.png", "A/b.png", "B/c.png"]
            .into_iter()
            .map(Into::into),
    );
    for key in [Key::Enter, Key::Slash, Key::ArrowDown, Key::End, Key::Slash] {
        draw(&ctx, &mut v, &[key]);
    }
    assert!(gallery_session(&v).current().ends_with("A/b.png"));
    pointer(
        &ctx,
        &mut v,
        egui::vec2(512., 256.),
        vec![Event::Text("a.png".into())],
    );
    draw(&ctx, &mut v, &[]);
    assert!(gallery_session(&v).current().ends_with("A/a.png"));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(gallery_session(&v).current().ends_with("A/b.png"));
}

#[test]
fn closing_search_after_an_image_step_keeps_the_last_seen_picture() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/a.png", "A/b.png", "B/c.png"]
            .into_iter()
            .map(Into::into),
    );
    for key in [
        Key::Enter,
        Key::Slash,
        Key::ArrowDown,
        Key::End,
        Key::Enter,
        Key::ArrowRight,
    ] {
        draw(&ctx, &mut v, &[key]);
    }
    assert!(!v.gallery.visible);
    assert!(gallery_session(&v).current().ends_with("A/a.png"));
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(gallery_session(&v).current().ends_with("A/a.png"));
}

#[test]
fn folder_file_click_keeps_a_later_find_and_restores_the_selection_on_escape() {
    for (key, release, refocus) in [
        (Key::F, true, true),
        (Key::L, true, true),
        (Key::F, true, false),
        (Key::F, false, true),
    ] {
        let ctx = egui::Context::default();
        let mut v = in_folders(&ctx, ["a.png", "b.png"].into_iter().map(Into::into));
        let modifiers = egui::Modifiers::COMMAND;
        if key == Key::L {
            use pureviewer::shortcuts::{Action, Chord};
            v.shortcuts
                .edit(Action::Search, Some(1), Some(Chord::new(key, modifiers)))
                .unwrap();
        }
        draw(&ctx, &mut v, &[Key::Slash]);
        draw(&ctx, &mut v, &[Key::ArrowDown]);
        let find = |pressed| Event::Key {
            key,
            modifiers,
            pressed,
            physical_key: None,
            repeat: false,
        };
        let pos = egui::pos2(350., 120.);
        let mut events = vec![find(true)];
        if release {
            events.push(find(false));
        }
        events.extend([primary(pos, true), primary(pos, false)]);
        if refocus {
            events.extend([find(true), find(false)]);
        }
        let size = egui::vec2(512., 256.);
        pointer(&ctx, &mut v, size, events);
        assert!(v.gallery.visible);
        assert!(gallery_session(&v).current().ends_with("b.png"));
        assert_eq!(ctx.text_edit_focused(), release && refocus);
        if release && refocus {
            pointer(&ctx, &mut v, size, vec![Event::Text("a.png".into())]);
            draw(&ctx, &mut v, &[]);
            assert!(gallery_session(&v).current().ends_with("a.png"));
            draw(&ctx, &mut v, &[Key::Escape]); // Fold the active query.
        }
        draw(&ctx, &mut v, &[Key::Escape]);
        assert!(gallery_session(&v).current().ends_with("b.png"));
    }
}

#[test]
fn find_after_highlighting_a_folder_or_parent_keeps_the_current_directory() {
    for parent in [true, false] {
        let ctx = egui::Context::default();
        let mut v = in_folders(&ctx, ["A/a.png", "B/b.png"].into_iter().map(Into::into));
        if parent {
            draw(&ctx, &mut v, &[Key::Enter]);
            draw(&ctx, &mut v, &[Key::End]);
        }
        draw(&ctx, &mut v, &[Key::Slash]);
        draw(&ctx, &mut v, &[Key::ArrowDown]);
        let find = |pressed| Event::Key {
            key: Key::F,
            modifiers: egui::Modifiers::COMMAND,
            pressed,
            physical_key: None,
            repeat: false,
        };
        let pos = egui::pos2(if parent { 120. } else { 350. }, 120.);
        let size = egui::vec2(512., 256.);
        pointer(
            &ctx,
            &mut v,
            size,
            vec![
                find(true),
                find(false),
                primary(pos, true),
                primary(pos, false),
                find(true),
                find(false),
            ],
        );
        assert!(v.gallery.visible);
        assert!(ctx.text_edit_focused(), "parent={parent}");
        assert!(outline(&draw_at(&ctx, &mut v, &[], size)).contains(pos));
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(
            v.gallery.image_files(session).unwrap().len(),
            usize::from(parent)
        );
    }
}

#[test]
fn folder_search_matches_the_tile_name_and_keeps_its_contents_accessible() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["Series/SUNFLOWERS/01.png", "Series/Roses/02.png"]
            .into_iter()
            .map(Into::into),
    );
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("sun".into())]);
    let frame = draw_at(&ctx, &mut v, &[], size);
    let shows = |name| {
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == name))
    };
    assert!(shows("SUNFLOWERS"), "missing matching folder tile");
    assert!(!shows("Roses"));
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    assert_eq!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .unwrap()
            .len(),
        1
    );
}

fn finish_search(ctx: &egui::Context, v: &mut Viewer) {
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    while gallery_session(v).searching() {
        draw(ctx, v, &[]);
        assert!(Instant::now() < deadline);
    }
}

fn switch_views_and_back(ctx: &egui::Context, v: &mut Viewer, size: egui::Vec2) {
    for _ in 0..2 {
        click_at(ctx, v, size, size.to_pos2() - egui::vec2(28., 28.));
        finish_search(ctx, v);
    }
}

#[test]
fn returning_from_folder_matches_restores_the_highlight_in_filename_results() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..66_000)
            .map(|_| "Blue/01.png".into())
            .chain(["blue2.png".into(), "blue3.png".into()]),
    )));
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("blue".into())]);
    finish_search(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(gallery_session(&v).index(), 66_001);
    switch_views_and_back(&ctx, &mut v, size);
    assert_eq!(gallery_session(&v).index(), 66_001);
}

#[test]
fn returning_to_a_searched_folder_keeps_its_selected_file() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        [
            "Series/SUNFLOWERS/01.png",
            "Series/SUNFLOWERS/02.png",
            "Series/sun.png",
        ]
        .into_iter()
        .map(Into::into),
    );
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("sun".into())]);
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(gallery_session(&v).index(), 1);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    assert_eq!(gallery_session(&v).index(), 2);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    assert_eq!(gallery_session(&v).index(), 1);
}

fn check_folder_return(selection: Key, wheel: f32, expected: &str) {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..66_000)
            .map(|_| "Sun00/01.png".into())
            .chain((1..24).map(|n| format!("Sun{n:02}/01.png").into())),
    );
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(&ctx, &mut v, size, vec![Event::Text("sun".into())]);
    finish_search(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[selection]);
    if wheel != 0. {
        pointer(
            &ctx,
            &mut v,
            size,
            vec![Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Page,
                delta: egui::vec2(0., wheel),
                modifiers: Default::default(),
            }],
        );
    }
    let visible = |v: &mut Viewer| {
        draw_at(&ctx, v, &[], size)
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == expected))
    };
    assert!(visible(&mut v), "before switching");
    switch_views_and_back(&ctx, &mut v, size);
    assert!(visible(&mut v), "after switching");
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    finish_search(&ctx, &mut v);
    assert!(visible(&mut v), "after Back rebuilt a multi-batch search");
    if selection == Key::End {
        draw(&ctx, &mut v, &[Key::Enter]);
        assert_eq!(
            v.gallery
                .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
                .unwrap(),
            &[66_022]
        );
    }
}

#[test]
fn returning_to_folder_search_restores_a_late_folder_tile() {
    check_folder_return(Key::End, 0., "Sun23");
}

#[test]
fn returning_to_folder_search_restores_scrolling_independent_of_selection() {
    check_folder_return(Key::Home, -50., "Sun23");
    check_folder_return(Key::End, 50., "Sun00");
}

fn history_key(ctx: &egui::Context, v: &mut Viewer, key: Key) {
    let modifiers = if cfg!(target_os = "macos") {
        egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND
    } else {
        egui::Modifiers::ALT
    };
    modified_arrow(ctx, v, key, modifiers);
}

fn modified_arrow(ctx: &egui::Context, v: &mut Viewer, key: Key, modifiers: egui::Modifiers) {
    pointer(
        ctx,
        v,
        egui::vec2(512., 256.),
        [true, false]
            .map(|pressed| Event::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers,
            })
            .into(),
    );
}

#[test]
fn gallery_history_returns_to_flat_selection_and_forward_to_folder() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(crate::session::Session::synthetic_paths(
        ["Pics/East/a.png", "Pics/East/b.png", "Pics/root.png"]
            .into_iter()
            .map(Into::into),
    )));
    let size = egui::vec2(512., 256.);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    click_at(&ctx, &mut v, size, egui::pos2(484., 228.));
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(gallery_session(&v).index(), 1);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[2][..]));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert!(direct_files(&mut v).is_none());
    assert_eq!(gallery_session(&v).index(), 2);
    history_key(&ctx, &mut v, Key::ArrowRight);
    history_key(&ctx, &mut v, Key::ArrowRight);
    assert_eq!(gallery_session(&v).index(), 1);
}

#[test]
fn gallery_history_restores_filtered_folder_highlight_and_scroll_after_escape() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..24)
            .map(|i| format!("Pics/Sun{i:02}/a.png").into())
            .chain(["Pics/sun/a.png".into(), "Pics/Sun25/a.jpg".into()]),
    );
    let filter = session::Filter {
        text: "Sun".into(),
        case: true,
        path: true,
        types: vec![session::FileType::Png],
    };
    v.gallery.restore_filter(Some(filter.clone()));
    draw(&ctx, &mut v, &[]);
    let size = egui::vec2(512., 256.);
    let before = outline(&draw_at(&ctx, &mut v, &[Key::End], size));
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(v.gallery.saved_filter().is_none());
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert!(v.gallery.saved_filter() == Some(&filter));
    assert_eq!(gallery_session(&v).matches().len(), 24);
    assert_eq!(outline(&draw_at(&ctx, &mut v, &[], size)), before);
    history_key(&ctx, &mut v, Key::ArrowRight);
    assert!(v.gallery.saved_filter().is_none());
    assert_eq!(direct_files(&mut v), Some(&[23][..]));
}

fn direct_files(v: &mut Viewer) -> Option<&[usize]> {
    v.gallery
        .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
}

#[test]
fn gallery_history_up_visits_parent_and_replaces_the_forward_branch() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/B/b.png", "A/a.png", "root.png"]
            .into_iter()
            .map(Into::into),
    );
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    #[cfg(target_os = "macos")]
    {
        modified_arrow(&ctx, &mut v, Key::ArrowUp, egui::Modifiers::ALT);
        assert_eq!(direct_files(&mut v), Some(&[0][..]));
    }
    history_key(&ctx, &mut v, Key::ArrowUp);
    assert_eq!(direct_files(&mut v), Some(&[1][..]));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    draw(&ctx, &mut v, &[Key::Backspace]);
    history_key(&ctx, &mut v, Key::ArrowRight);
    assert_eq!(direct_files(&mut v), Some(&[2][..]));
    history_key(&ctx, &mut v, Key::ArrowUp);
    assert!(direct_files(&mut v).is_none());
    history_key(&ctx, &mut v, Key::ArrowUp);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[2][..]));
}

#[test]
fn gallery_history_mouse_buttons_respect_editing_image_view_and_tabs() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/a.png", "A/b.png", "root.png"]
            .into_iter()
            .map(Into::into),
    );
    let side = |v: &mut Viewer, button| {
        pointer(
            &ctx,
            v,
            egui::vec2(512., 256.),
            [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: egui::pos2(100., 100.),
                    pressed,
                    button,
                    modifiers: Default::default(),
                })
                .into(),
        )
    };
    use egui::PointerButton::{Extra1, Extra2};
    draw(&ctx, &mut v, &[Key::Enter]);
    open_sort_submenu(&ctx, &mut v);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[0, 1][..]));
    for _ in 0..2 {
        draw(&ctx, &mut v, &[Key::Escape]);
    }
    assert!(!v.menu.is_open());
    draw(&ctx, &mut v, &[Key::Slash]);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    side(&mut v, Extra1);
    assert_eq!(direct_files(&mut v), Some(&[0, 1][..]));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::End, Key::Enter]);
    assert!(!v.gallery.visible);
    side(&mut v, Extra1);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::G]);
    assert_eq!(direct_files(&mut v), Some(&[0, 1][..]));
    tabs::shortcut(&ctx, &mut v, tabs::command(), Key::T);
    tabs::shortcut(&ctx, &mut v, egui::Modifiers::CTRL, Key::Tab);
    side(&mut v, Extra1);
    assert_eq!(direct_files(&mut v), Some(&[2][..]));
    side(&mut v, Extra2);
    assert_eq!(direct_files(&mut v), Some(&[0, 1][..]));
    assert_eq!(gallery_session(&v).index(), 1);
}

#[test]
fn gallery_history_returns_to_the_collection_when_a_folder_disappears() {
    for filtered in [false, true] {
        let ctx = egui::Context::default();
        let mut v = in_folders(
            &ctx,
            ["Pics/A/a.png", "Pics/root.png", "Pics/B/b.jpg"]
                .into_iter()
                .map(Into::into),
        );
        draw(&ctx, &mut v, &[Key::Enter]);
        assert_eq!(direct_files(&mut v), Some(&[0][..]));
        if filtered {
            v.gallery.restore_filter(Some(session::Filter {
                types: vec![session::FileType::Png],
                ..Default::default()
            }));
            draw(&ctx, &mut v, &[]);
        }
        draw(&ctx, &mut v, &[Key::Backspace]);
        let session = v.session.as_mut().unwrap().as_mut().unwrap();
        session.enable_arrivals();
        let removal = session
            .remove(std::path::Path::new("Pics/A/a.png"))
            .unwrap();
        v.gallery.removed(&ctx, session, removal);
        draw(&ctx, &mut v, &[]);
        if filtered {
            draw(&ctx, &mut v, &[Key::Escape]);
        }
        history_key(&ctx, &mut v, Key::ArrowLeft);
        assert_eq!(v.gallery.saved_filter().is_some(), filtered);
        assert_eq!(direct_files(&mut v), Some(&[0][..]));
    }
}

#[test]
fn gallery_history_back_keeps_the_folder_place_for_a_new_visit() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["A/a.png", "A/b.png", "root.png"]
            .into_iter()
            .map(Into::into),
    );
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::End]);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(gallery_session(&v).index(), 2);
    draw(&ctx, &mut v, &[Key::Home, Key::Enter]);
    assert_eq!(direct_files(&mut v), Some(&[0, 1][..]));
    draw(&ctx, &mut v, &[]);
    assert_eq!(gallery_session(&v).index(), 1);
}

#[test]
fn gallery_history_back_to_an_up_tile_keeps_it_highlighted() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, ["A/a.png", "root.png"].into_iter().map(Into::into));
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::End]);
    draw(&ctx, &mut v, &[Key::Home, Key::Enter]);
    assert_eq!(direct_files(&mut v), Some(&[1][..]));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(v.gallery.visible);
    assert_eq!(direct_files(&mut v), Some(&[1][..]));
}

#[test]
fn gallery_history_waits_for_the_native_picker() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, ["A/a.png", "root.png"].into_iter().map(Into::into));
    draw(&ctx, &mut v, &[Key::Enter]);
    let (finish, result) = std::sync::mpsc::channel();
    v.picker.update(&ctx, Some(empty::Action::File), |_| {
        std::future::poll_fn(move |_| match result.try_recv() {
            Ok(paths) => std::task::Poll::Ready(paths),
            Err(_) => std::task::Poll::Pending,
        })
    });
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    pointer(
        &ctx,
        &mut v,
        egui::vec2(512., 256.),
        vec![Event::PointerButton {
            pos: egui::pos2(100., 100.),
            pressed: true,
            button: egui::PointerButton::Extra1,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    finish.send(None).unwrap();
    draw(&ctx, &mut v, &[]);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[1][..]));
}

#[test]
fn gallery_history_keeps_a_folder_hidden_by_its_filter() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, ["A/a.jpg", "root.png"].into_iter().map(Into::into));
    draw(&ctx, &mut v, &[Key::Enter]);
    v.gallery.restore_filter(Some(session::Filter {
        types: vec![session::FileType::Png],
        ..Default::default()
    }));
    draw(&ctx, &mut v, &[]);
    assert_eq!(direct_files(&mut v), Some(&[][..]));
    history_key(&ctx, &mut v, Key::ArrowUp);
    assert_eq!(direct_files(&mut v), Some(&[1][..]));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[][..]));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
}

#[test]
fn gallery_history_reveals_a_visited_folder_moved_by_sorting() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..20).rev().map(|i| format!("Pics/Set{i}/a.png").into()),
    );
    draw(&ctx, &mut v, &[Key::End, Key::Enter]);
    gallery_sort(&ctx, &mut v, Sort::Name);
    history_key(&ctx, &mut v, Key::ArrowLeft);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(outline(&frame).contains(egui::pos2(100., 100.)));
}

#[test]
fn gallery_history_restores_collapsed_and_expanded_visits_with_the_same_filter() {
    let ctx = egui::Context::default();
    let mut v = in_folders(&ctx, ["A/a.png", "root.jpg"].into_iter().map(Into::into));
    v.gallery.restore_filter(Some(session::Filter {
        types: vec![session::FileType::Png],
        ..Default::default()
    }));
    let shows_pill = |v: &mut Viewer| {
        for _ in 0..18 {
            draw(&ctx, v, &[]);
        }
        draw_at(&ctx, v, &[], egui::vec2(512., 256.))
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "PNG"))
    };
    assert!(!shows_pill(&mut v));
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(shows_pill(&mut v));
    draw(&ctx, &mut v, &[Key::Enter]);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    draw(&ctx, &mut v, &[Key::Slash]);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    assert!(!shows_pill(&mut v));
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert!(
        shows_pill(&mut v),
        "Back should restore the folded type filter"
    );
    assert_eq!(direct_files(&mut v), Some(&[][..]));
    history_key(&ctx, &mut v, Key::ArrowRight);
    assert!(!shows_pill(&mut v));
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    assert_eq!(gallery_session(&v).matches().len(), 1);
}

fn directory_key(pressed: bool) -> Event {
    Event::Key {
        key: Key::D,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Default::default(),
    }
}

#[test]
fn folder_view_shortcut_toggles_the_current_tab_and_records_visits() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["Pics/Day/one.png", "Pics/root.png"]
            .into_iter()
            .map(Into::into),
    )));
    draw(&ctx, &mut v, &[Key::D]);
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::G]);
    assert!(direct_files(&mut v).is_none());
    // Two presses before release simulate holding the shortcut.
    for pressed in [true, true, false] {
        pointer(
            &ctx,
            &mut v,
            egui::vec2(512., 256.),
            vec![directory_key(pressed)],
        );
        assert_eq!(direct_files(&mut v), Some(&[1][..]));
    }
    draw(&ctx, &mut v, &[Key::Enter]);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    draw(&ctx, &mut v, &[Key::D]);
    assert!(direct_files(&mut v).is_none());
    history_key(&ctx, &mut v, Key::ArrowLeft);
    assert_eq!(direct_files(&mut v), Some(&[0][..]));
    history_key(&ctx, &mut v, Key::ArrowRight);
    assert!(direct_files(&mut v).is_none());
}

#[test]
fn folder_view_shortcut_respects_search_focus_and_keeps_collapsed_results() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["Pics/Day/one.png", "Pics/root.png"]
            .into_iter()
            .map(Into::into),
    );
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(
        &ctx,
        &mut v,
        egui::vec2(512., 256.),
        vec![
            directory_key(true),
            Event::Text("d".into()),
            directory_key(false),
        ],
    );
    assert_eq!(v.gallery.saved_filter().unwrap().text, "d");
    assert_eq!(direct_files(&mut v), Some(&[][..]));
    assert_eq!(gallery_session(&v).matches().len(), 1);
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::D]);
    assert!(direct_files(&mut v).is_none());
    assert_eq!(gallery_session(&v).matches().len(), 0);
    draw(&ctx, &mut v, &[Key::D]);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    assert_eq!(v.gallery.saved_filter().unwrap().text, "d");
}

#[test]
fn editing_search_follows_the_folder_then_the_selected_file() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..40)
            .map(|i| PathBuf::from(format!("Album{i:02}/one.png")))
            .chain(std::iter::repeat_n(PathBuf::from("Album39/two.png"), 30)),
    );
    let size = egui::vec2(512., 256.);
    for query in ["Album", "png"] {
        for key in [Key::End, Key::Slash] {
            draw_at(&ctx, &mut v, &[key], size);
        }
        pointer(&ctx, &mut v, size, vec![Event::Text(query.into())]);
        let out = draw_at(&ctx, &mut v, &[], size);
        assert!(ctx.content_rect().intersects(outline(&out)));
        if query == "Album" {
            assert!(
                out.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Album39")
                )
            );
            draw_at(&ctx, &mut v, &[Key::ArrowDown, Key::Enter], size);
            draw_at(&ctx, &mut v, &[Key::Escape], size);
            draw_at(&ctx, &mut v, &[Key::Escape], size);
        }
    }
    assert_eq!(gallery_session(&v).index(), 69);
}

#[test]
fn rapid_edits_keep_a_folder_beyond_the_first_search_batch() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..66_000)
            .map(|_| "Sun00/01.png".into())
            .chain((1..24).map(|n| format!("Sun{n:02}/01.png").into())),
    );
    let size = egui::vec2(512., 256.);
    draw_at(&ctx, &mut v, &[Key::End], size);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    for text in ["s", "un"] {
        pointer(&ctx, &mut v, size, vec![Event::Text(text.into())]);
        assert!(gallery_session(&v).searching());
    }
    finish_search(&ctx, &mut v);
    draw_at(&ctx, &mut v, &[Key::ArrowDown, Key::Enter], size);
    assert_eq!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .unwrap(),
        &[66_022]
    );
}

#[test]
fn search_reveals_a_folder_after_an_empty_first_batch() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        (0..65_536)
            .map(|_| "A/no.png".into())
            .chain((0..24).map(|n| format!("Sun{n:02}/01.png").into())),
    );
    let size = egui::vec2(512., 256.);
    draw_at(&ctx, &mut v, &[Key::End], size);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    pointer(&ctx, &mut v, size, vec![Event::Text("sun".into())]);
    assert_eq!(gallery_session(&v).matches().len(), 0);
    finish_search(&ctx, &mut v);
    let out = draw_at(&ctx, &mut v, &[], size);
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Sun23"))
    );
    assert!(ctx.content_rect().intersects(outline(&out)));
}

#[test]
fn excluded_file_falls_back_to_the_first_folder_as_results_arrive() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["hit.png", "other.png"]
            .into_iter()
            .map(PathBuf::from)
            .chain((0..65_536).map(|_| "skip.png".into()))
            .chain(std::iter::once("Album/hit.png".into())),
    );
    draw(&ctx, &mut v, &[Key::End]);
    assert!(gallery_session(&v).current().ends_with("skip.png"));
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(
        &ctx,
        &mut v,
        egui::vec2(512., 256.),
        vec![Event::Text("hit".into())],
    );
    assert_eq!(gallery_session(&v).matches().len(), 1);
    finish_search(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    assert!(v.gallery.visible);
    assert_eq!(
        v.gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .unwrap(),
        &[65_538]
    );
}

#[test]
fn navigating_partial_results_cancels_the_first_folder_fallback() {
    let ctx = egui::Context::default();
    let mut v = in_folders(
        &ctx,
        ["hit1.png", "hit2.png"]
            .into_iter()
            .map(PathBuf::from)
            .chain((0..196_608).map(|_| "skip.png".into()))
            .chain(std::iter::once("Album/hit.png".into())),
    );
    draw(&ctx, &mut v, &[Key::End]);
    draw(&ctx, &mut v, &[Key::Slash]);
    pointer(
        &ctx,
        &mut v,
        egui::vec2(512., 256.),
        vec![Event::Text("hit".into())],
    );
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::End]);
    assert!(gallery_session(&v).searching());
    assert_eq!(gallery_session(&v).index(), 1);
    finish_search(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).index(), 1);
}

#[test]
fn a_sort_rebuilding_search_keeps_the_folder_unless_the_user_moves() {
    for move_away in [false, true] {
        let ctx = egui::Context::default();
        let mut v = in_folders(
            &ctx,
            std::iter::once("A/a.png".into())
                .chain((0..70_000).map(|_| "Z/z.png".into()))
                .chain(std::iter::once("B/b.png".into())),
        );
        gallery_sort(&ctx, &mut v, Sort::Name);
        draw(&ctx, &mut v, &[Key::Home, Key::ArrowRight]);
        draw(&ctx, &mut v, &[Key::Slash]);
        // B is in the first batch by name but last in original order.
        pointer(
            &ctx,
            &mut v,
            egui::vec2(512., 256.),
            vec![Event::Text("png".into())],
        );
        assert!(gallery_session(&v).searching());
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(Sort::Original);
        draw(&ctx, &mut v, &[Key::ArrowDown]);
        assert_eq!(gallery_session(&v).sort(), Sort::Original);
        assert!(gallery_session(&v).searching());
        if move_away {
            draw(&ctx, &mut v, &[Key::ArrowLeft]);
            assert!(gallery_session(&v).searching());
        }
        finish_search(&ctx, &mut v);
        draw(&ctx, &mut v, &[Key::Enter]);
        let files = v
            .gallery
            .image_files(v.session.as_ref().unwrap().as_ref().unwrap())
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], if move_away { 0 } else { 70_001 });
    }
}
