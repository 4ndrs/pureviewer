use crate::loading::LoadError;
use eframe::egui::{self, Key};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_ORDER: AtomicU64 = AtomicU64::new(0);

// Compare digit runs by significant length and digits without parsing an integer.
fn parts(name: &[u8]) -> impl Iterator<Item = (u8, usize, &[u8])> {
    name.chunk_by(|a, b| a.is_ascii_digit() && b.is_ascii_digit())
        .map(|part| {
            if part[0].is_ascii_digit() {
                let start = part.iter().position(|b| *b != b'0').unwrap_or(part.len());
                (b'0', part.len() - start, &part[start..])
            } else {
                (part[0], 0, part)
            }
        })
}

pub struct Session {
    images: Vec<PathBuf>,
    index: usize,
    pub order_id: u64,
    pub view: crate::view::View,
}

pub fn replace_from_drop(
    session: &mut Result<Option<Session>, LoadError>,
    files: &[eframe::egui::DroppedFile],
) -> bool {
    let [
        eframe::egui::DroppedFile {
            path: Some(path), ..
        },
    ] = files
    else {
        return false;
    };
    *session = Session::open(path.clone()).map(Some);
    true
}

impl Session {
    pub fn open(path: PathBuf) -> Result<Self, LoadError> {
        if !path.is_dir() {
            return Ok(Self {
                images: vec![path],
                index: 0,
                order_id: NEXT_ORDER.fetch_add(1, Ordering::Relaxed),
                view: Default::default(),
            });
        }
        let unreadable = |_| LoadError::new(&path, "Could not read directory");
        let mut images = Vec::new();
        for entry in std::fs::read_dir(&path).map_err(unreadable)? {
            let file = entry.map_err(unreadable)?.path();
            if !file
                .file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b".")
                && file.is_file()
                && crate::loading::is_candidate(&file)
            {
                images.push(file);
            }
        }
        if images.is_empty() {
            return Err(LoadError::new(&path, "No supported images in directory"));
        }
        images.sort_unstable_by(|a, b| {
            let left = a.file_name().unwrap().as_encoded_bytes();
            let right = b.file_name().unwrap().as_encoded_bytes();
            parts(left).cmp(parts(right)).then_with(|| left.cmp(right))
        });
        Ok(Self {
            images,
            index: 0,
            order_id: NEXT_ORDER.fetch_add(1, Ordering::Relaxed),
            view: Default::default(),
        })
    }
    pub fn current(&self) -> &Path {
        &self.images[self.index]
    }
    /// Return nearest neighbors first, with forward winning a distance tie.
    pub fn neighbors(&self, backward: usize, forward: usize) -> Vec<PathBuf> {
        let count = self.images.len();
        if count == 1 || (backward == 0 && forward == 0) {
            return Vec::new();
        }
        let mut remaining = [forward, backward];
        let mut indices = [self.index; 2];
        let mut seen = [self.current()].into_iter().collect::<HashSet<_>>();
        let mut paths = Vec::new();
        for _ in 1..count {
            if remaining == [0, 0] {
                break;
            }
            indices = [(indices[0] + 1) % count, (indices[1] + count - 1) % count];
            for (index, available) in indices.into_iter().zip(&mut remaining) {
                let path = self.images[index].as_path();
                if *available > 0 && seen.insert(path) {
                    paths.push(path.to_owned());
                    *available -= 1;
                }
            }
        }
        paths
    }

    pub fn handle_navigation(&mut self, ctx: &egui::Context) -> bool {
        if ctx.wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return false;
        }
        let mut changed = false;
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    changed |= self.navigate(*key);
                }
            }
        });
        changed
    }
    fn navigate(&mut self, key: Key) -> bool {
        let count = self.images.len();
        if count == 1 {
            return false;
        }
        self.index = match key {
            Key::ArrowRight | Key::Enter => (self.index + 1) % count,
            Key::ArrowLeft => (self.index + count - 1) % count,
            _ => return false,
        };
        self.view.reset_for_image_change();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn prefetch_neighbors_follow_both_directions_and_wrap_without_duplicates() {
        let dir = Directory::new(&["img3.png", "img15.png", "img2.png", "img11.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        let paths = |names: &[&str]| {
            names
                .iter()
                .map(|name| dir.0.join(name))
                .collect::<Vec<_>>()
        };
        assert_eq!(session.neighbors(0, 0), paths(&[]));
        assert_eq!(session.neighbors(2, 0), paths(&["img15.png", "img11.png"]));
        assert_eq!(
            session.neighbors(usize::MAX, usize::MAX),
            paths(&["img3.png", "img15.png", "img11.png"])
        );
        assert!(session.navigate(Key::ArrowLeft));
        assert_eq!(session.neighbors(0, 2), paths(&["img2.png", "img3.png"]));
        let single = Session::open(dir.0.join("img2.png")).unwrap();
        assert!(single.neighbors(5, 5).is_empty());
        assert_ne!(
            session.order_id,
            Session::open(dir.0.clone()).unwrap().order_id
        );
    }

    #[test]
    fn only_plain_enter_without_keyboard_focus_advances() {
        use egui::{Context, Event, Modifiers, RawInput};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        for (modifiers, focused, advances) in [
            (Modifiers::SHIFT, false, false),
            (Modifiers::ALT, false, false),
            (Modifiers::CTRL, false, false),
            (Modifiers::COMMAND, false, false),
            (Modifiers::NONE, true, false),
            (Modifiers::NONE, false, true),
        ] {
            let ctx = Context::default();
            let input = RawInput {
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                if focused {
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("control")));
                }
                assert_eq!(session.handle_navigation(ctx), advances);
            });
        }
    }

    struct Directory(PathBuf);
    impl Directory {
        fn new(names: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "pureviewer-{}-{}",
                std::process::id(),
                std::thread::current().name().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            for name in names {
                fs::write(path.join(name), b"bad").unwrap();
            }
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn opens_by_content_even_when_the_filename_is_misleading() {
        let dir = Directory::new(&[]);
        for name in ["--help", "photo.jpg", "photo.heic"] {
            let path = dir.0.join(name);
            fs::copy("tests/images/red.png", &path).unwrap();
            let session = Session::open(path).unwrap();
            assert_eq!(
                crate::loading::load(session.current(), 8192)
                    .unwrap()
                    .dimensions(),
                (4, 4)
            );
            assert_eq!(
                crate::loading::display_dimensions(
                    session.current(),
                    &crate::memory::Budget::new(crate::loading::BUDGET)
                ),
                Some([4., 4.])
            );
        }
    }

    #[test]
    fn discovers_images_by_content_and_skips_hidden_files() {
        let dir = Directory::new(&["a.txt"]);
        for name in [".hidden", "--help"] {
            fs::copy("tests/images/red.png", dir.0.join(name)).unwrap();
        }
        fs::copy("tests/heic/split.heic", dir.0.join("b.data")).unwrap();
        let mut session = Session::open(dir.0.clone()).unwrap();
        assert_eq!(session.current(), dir.0.join("--help"));
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), dir.0.join("b.data"));
        assert_eq!(
            crate::loading::load(session.current(), 8192)
                .unwrap()
                .dimensions(),
            (96, 64)
        );
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), dir.0.join("--help"));
    }

    #[test]
    fn opens_first_visible_supported_file_in_natural_order() {
        let dir = Directory::new(&[".hidden.png", "a.txt", "photo10.png", "photo2.JPG"]);
        fs::create_dir(dir.0.join("album.png")).unwrap();
        fs::write(dir.0.join("album.png/a.png"), []).unwrap();
        let session = Session::open(dir.0.clone()).unwrap();
        assert_eq!(session.current(), dir.0.join("photo2.JPG"));
    }
    #[test]
    fn heic_drops_and_directories_keep_corrupt_entries_navigable() {
        let dir = Directory::new(&["a.HEIF", "b.HeIc"]);
        let file = dir.0.join("b.HeIc");
        fs::copy("tests/heic/split.heic", &file).unwrap();
        let mut session = Session::open(dir.0.clone()).unwrap();
        assert_eq!(session.current(), dir.0.join("a.HEIF"));
        assert!(crate::loading::load(session.current(), 8192).is_err());
        assert!(session.navigate(Key::ArrowRight));
        assert_eq!(session.current(), file);
        let mut session = Ok(Some(session));
        assert!(replace_from_drop(&mut session, &[dropped(file)]));
        let mut single = session.unwrap().unwrap();
        assert!(!single.navigate(Key::ArrowRight));
        assert_eq!(
            crate::loading::load(single.current(), 8192)
                .unwrap()
                .dimensions(),
            (96, 64)
        );
    }

    #[test]
    fn empty_directory_reports_a_reason() {
        let dir = Directory::new(&["ignore.txt"]);
        let error = Session::open(dir.0.clone()).err().unwrap();
        assert_eq!(error.reason, "No supported images in directory");
    }
    #[test]
    fn all_corrupt_images_remain_navigable_and_wrap_both_ways() {
        let dir = Directory::new(&["img12.jpg", "img1.jpg", "img2.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        assert!(!session.navigate(Key::Space));
        assert!(!session.navigate(Key::Backspace));
        for (key, name) in [
            (Key::ArrowLeft, "img12.jpg"),
            (Key::Enter, "img1.jpg"),
            (Key::ArrowRight, "img2.png"),
            (Key::ArrowLeft, "img1.jpg"),
        ] {
            assert!(session.navigate(key));
            assert_eq!(session.current(), dir.0.join(name));
            assert!(crate::loading::load(session.current(), 8192).is_err());
        }
    }
    #[test]
    fn explicit_hidden_file_ignores_neighbors_and_one_image_directory_stays_put() {
        let dir = Directory::new(&[".private.png", "photo.png"]);
        let hidden = dir.0.join(".private.png");
        for (path, expected) in [
            (hidden.clone(), hidden),
            (dir.0.clone(), dir.0.join("photo.png")),
        ] {
            let mut session = Session::open(path).unwrap();
            assert!(!session.navigate(Key::Enter));
            assert!(!session.navigate(Key::ArrowLeft));
            assert_eq!(session.current(), expected);
        }
    }
    #[test]
    fn fit_mode_follows_navigation_in_both_directions() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        let fit = Event::Key {
            key: Key::Num0,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        session.view.update(vec2(20., 10.), window, 1., &[fit]);
        assert!(session.navigate(Key::ArrowRight));
        let portrait = session.view.update(vec2(10., 20.), window, 1., &[]);
        assert_eq!(
            portrait,
            Rect::from_center_size(window.center(), vec2(50., 100.))
        );
        assert!(session.navigate(Key::ArrowLeft));
        let landscape = session.view.update(vec2(20., 10.), window, 1., &[]);
        assert_eq!(
            landscape,
            Rect::from_center_size(window.center(), vec2(100., 50.))
        );
    }

    #[test]
    fn changing_images_resets_zoom_and_pan() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone()).unwrap();
        let image = vec2(200., 200.);
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        let target = session.view.update(
            image,
            window,
            1.,
            &[Event::PointerMoved(pos2(25., 25.)), Event::Zoom(2.)],
        );
        assert_ne!(target.center(), window.center());
        assert!(session.navigate(Key::Enter));
        assert_eq!(session.view.update(image, window, 1., &[]), window);
    }

    fn dropped(path: PathBuf) -> eframe::egui::DroppedFile {
        eframe::egui::DroppedFile {
            path: Some(path),
            ..Default::default()
        }
    }

    #[test]
    fn dropping_a_directory_enables_navigation_and_a_file_restores_single_image_mode() {
        use eframe::egui::{Event, Rect, pos2, vec2};
        let dir = Directory::new(&["a.png", "b.png"]);
        let file = dir.0.join("b.png");
        let mut session = Ok(None);
        assert!(replace_from_drop(&mut session, &[dropped(dir.0.clone())]));
        let directory = session.as_mut().unwrap().as_mut().unwrap();
        assert_eq!(directory.current(), dir.0.join("a.png"));
        assert!(directory.navigate(Key::Enter));

        let image = vec2(200., 200.);
        let window = Rect::from_min_size(pos2(0., 0.), vec2(100., 100.));
        let zoomed = directory.view.update(
            image,
            window,
            1.,
            &[Event::PointerMoved(pos2(25., 25.)), Event::Zoom(2.)],
        );
        assert_ne!(zoomed.center(), window.center());
        assert!(replace_from_drop(&mut session, &[dropped(file.clone())]));
        let mut single = session.unwrap().unwrap();
        assert_eq!(single.current(), file);
        assert!(!single.navigate(Key::Enter));
        assert_eq!(single.view.update(image, window, 1., &[]), window);
    }

    #[test]
    fn dropping_multiple_files_preserves_the_directory_and_current_image() {
        let dir = Directory::new(&["a.png", "b.png"]);
        let mut session = Session::open(dir.0.clone());
        assert!(session.as_mut().unwrap().navigate(Key::Enter));
        let mut session = session.map(Some);
        let files = [dropped(dir.0.join("a.png")), dropped(dir.0.join("b.png"))];
        assert!(!replace_from_drop(&mut session, &files));
        let mut directory = session.unwrap().unwrap();
        assert_eq!(directory.current(), dir.0.join("b.png"));
        assert!(directory.navigate(Key::Enter));
    }
}
