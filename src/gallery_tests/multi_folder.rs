use super::*;
use std::path::Path;
use std::time::Duration;

fn save_image(path: &Path) {
    std::fs::copy("tests/images/red.png", path).unwrap();
}

fn wait_for_position(ctx: &egui::Context, v: &mut Viewer, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = draw_at(ctx, v, &[], egui::vec2(1024., 768.));
        if frame.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == expected),
        ) {
            return;
        }
        assert!(Instant::now() < deadline, "gallery did not show {expected}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn assert_order(v: &Viewer, expected: &[&Path]) {
    let selection = v.session.as_ref().unwrap().as_ref().unwrap();
    let actual: Vec<_> = (0..selection.len())
        .map(|index| selection.image(index))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn live_folders_keep_repeated_segments_and_the_selected_explicit_file() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first");
    let second = directory.path().join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    let repeated = first.join("z.png");
    let middle = second.join("m.png");
    save_image(&repeated);
    save_image(&middle);

    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.show_file_info = true;
    v.startup = Some(OpenPaths::new(
        first.clone(),
        vec![second.clone(), first.clone(), repeated.clone()],
        Depth::Shallow,
    ));
    wait_for_position(&ctx, &mut v, "1 of 4");
    assert_order(&v, &[&repeated, &middle, &repeated, &repeated]);
    draw(&ctx, &mut v, &[Key::End]);
    wait_for_position(&ctx, &mut v, "4 of 4");

    let new_first = first.join("y.png");
    let new_second = second.join("b.png");
    save_image(&new_first);
    save_image(&new_second);
    wait_for_position(&ctx, &mut v, "7 of 7");
    assert_order(
        &v,
        &[
            &repeated,
            &new_first,
            &middle,
            &new_second,
            &repeated,
            &new_first,
            &repeated,
        ],
    );

    gallery_sort(&ctx, &mut v, Sort::Name);
    wait_for_position(&ctx, &mut v, "7 of 7");
    assert_order(
        &v,
        &[
            &new_second,
            &middle,
            &new_first,
            &new_first,
            &repeated,
            &repeated,
            &repeated,
        ],
    );

    std::fs::remove_file(&repeated).unwrap();
    wait_for_position(&ctx, &mut v, "5 of 5");
    assert_order(
        &v,
        &[&new_second, &middle, &new_first, &new_first, &repeated],
    );
}

#[test]
fn an_empty_root_joins_the_live_gallery_before_the_selection_is_replaced() {
    let directory = tempfile::tempdir().unwrap();
    let empty = directory.path().join("empty");
    let healthy = directory.path().join("healthy");
    let replacement = directory.path().join("replacement");
    for root in [&empty, &healthy, &replacement] {
        std::fs::create_dir(root).unwrap();
    }
    let selected = healthy.join("selected.png");
    let next = replacement.join("first.png");
    save_image(&selected);
    save_image(&next);

    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.show_file_info = true;
    v.startup = Some(OpenPaths::new(
        empty.clone(),
        vec![healthy.clone()],
        Depth::Shallow,
    ));
    wait_for_position(&ctx, &mut v, "1 of 1");
    assert_order(&v, &[&selected]);
    draw(&ctx, &mut v, &[Key::End]);

    let arriving = empty.join("arriving.png");
    save_image(&arriving);
    wait_for_position(&ctx, &mut v, "2 of 2");
    assert_order(&v, &[&arriving, &selected]);

    save_image(&healthy.join("before-drop.png"));
    ctx.test_ui(
        egui::RawInput {
            dropped_files: vec![session::dropped(replacement.clone())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    wait_for_position(&ctx, &mut v, "1 of 1");
    assert_order(&v, &[&next]);

    let after_drop = replacement.join("second.png");
    save_image(&after_drop);
    wait_for_position(&ctx, &mut v, "1 of 2");
    assert_order(&v, &[&next, &after_drop]);
}
