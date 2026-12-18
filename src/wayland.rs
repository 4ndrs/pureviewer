use eframe::egui;
use guth_wayland_dnd::{DndEvent, DropAction};

#[test]
fn wayland_drop_keeps_all_paths_together_for_session_validation() {
    let mut input = egui::RawInput::default();
    let paths = vec!["one image.png".into(), "album".into()];
    let event = DndEvent::Dropped {
        paths: paths.clone(),
        x: 0.,
        y: 0.,
        action: DropAction::Copy,
        completion_id: None,
        actions: Default::default(),
    };
    forward_drop(event, &mut input);
    let received: Vec<_> = input
        .dropped_files
        .into_iter()
        .map(|file| file.path.unwrap())
        .collect();
    assert_eq!(received, paths);
}

pub fn forward_drop(event: DndEvent, input: &mut egui::RawInput) {
    if let DndEvent::Dropped {
        paths,
        action: DropAction::Copy,
        ..
    } = event
    {
        input
            .dropped_files
            .extend(paths.into_iter().map(|path| egui::DroppedFile {
                path: Some(path),
                ..Default::default()
            }));
    }
}
