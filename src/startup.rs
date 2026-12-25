use crate::{StartupSize, loading, memory};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

pub const LIMIT: Duration = Duration::from_millis(150);

type Current = Result<Option<crate::session::Session>, loading::LoadError>;

// Only called while the initial window is hidden.
// Borrow the normal discovery stream, preserving its selection and unread records.
pub fn first_image(
    start: Instant,
    budget: memory::Budget,
    session: &mut Current,
    mut update: impl FnMut(&mut Current),
) -> StartupSize {
    let deadline = start + LIMIT;
    while Instant::now() < deadline {
        update(session);
        match session {
            Ok(Some(current)) => {
                return Probe::file(start, current.current().to_owned(), budget).wait();
            }
            Err(_) => break,
            Ok(None) => {}
        }
        std::thread::sleep(
            Duration::from_millis(1).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
    StartupSize::Gallery
}

#[test]
fn fit_uses_the_sorted_selection_for_arguments_and_streams() {
    use crate::{Depth, OpenPaths, Sort};
    let first = "tests/images/red.png";
    let second = "tests/images/corners-rotate.png";
    for pipe in [false, true] {
        let paths = OpenPaths::new(first.into(), vec![second.into()], Depth::Shallow)
            .sorted(Some(Sort::Name));
        let ctx = eframe::egui::Context::default();
        let budget = memory::Budget::new(loading::BUDGET);
        let mut session = Ok(None);
        let result = if pipe {
            let input = format!("{first}\n{second}\n");
            let mut stream = crate::path_stream::PathStream::start(&ctx, b'\n', move || {
                std::io::Cursor::new(input)
            })
            .sorted(Sort::Name);
            let workers = Default::default();
            first_image(Instant::now(), budget, &mut session, |current| {
                stream.update(&ctx, current, &workers, false);
            })
        } else {
            let mut opening = crate::opening::Opening::default();
            opening.submit(paths, &ctx);
            first_image(Instant::now(), budget, &mut session, |current| {
                opening.update(&ctx, current);
            })
        };
        assert!(matches!(result, StartupSize::Image([2., 3.])));
        assert_eq!(
            session.unwrap().unwrap().current(),
            std::path::Path::new(second)
        );
    }
}

pub struct Probe {
    deadline: Instant,
    result: mpsc::Receiver<StartupSize>,
}

impl Probe {
    #[cfg(target_os = "macos")]
    pub fn poll(&self) -> Option<StartupSize> {
        match self.result.try_recv() {
            Ok(size) => Some(size),
            Err(mpsc::TryRecvError::Empty) if Instant::now() < self.deadline => None,
            Err(_) => Some(StartupSize::Gallery),
        }
    }

    pub fn file(start: Instant, path: PathBuf, budget: memory::Budget) -> Self {
        let deadline = start + LIMIT;
        let (sender, result) = mpsc::channel();
        std::thread::spawn(move || {
            if Instant::now() >= deadline {
                return;
            }
            let size = loading::display_dimensions(&path, &budget)
                .map_or(StartupSize::Gallery, StartupSize::Image);
            if Instant::now() < deadline {
                let _ = sender.send(size);
            }
        });
        Self { deadline, result }
    }

    pub fn wait(self) -> StartupSize {
        self.result
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .unwrap_or(StartupSize::Gallery)
    }
}
