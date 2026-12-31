use crate::{
    loading::LoadError,
    session::{Batches, SelectionBatch, Session, SortWorkers},
};
use eframe::egui;
use pureviewer::discovery::Sort;
use std::{
    ffi::OsString,
    io::{self, BufRead},
    os::unix::ffi::OsStringExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Instant,
};

const MAX_PENDING_BATCHES: usize = 128;
const PATHS_PER_FRAME: usize = 128;

pub struct PathStream {
    records: mpsc::Receiver<Message>,
    cancelled: Arc<AtomicBool>,
    started_at: Instant,
    finished: bool,
    sort: Sort,
    buffered: Result<Option<Session>, LoadError>,
}

enum Message {
    Entries(SelectionBatch),
    End(io::Result<()>),
}

impl PathStream {
    pub fn from_stdin(ctx: &egui::Context, separator: u8) -> Self {
        Self::start(ctx, separator, || io::stdin().lock())
    }

    pub(super) fn start<R: BufRead>(
        ctx: &egui::Context,
        separator: u8,
        reader: impl FnOnce() -> R + Send + 'static,
    ) -> Self {
        let (sender, records) = mpsc::sync_channel(MAX_PENDING_BATCHES);
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let repaint = crate::window::Repaint::current(ctx);
        std::thread::spawn(move || {
            let publish = |message| {
                let sent = sender.send(message).is_ok();
                if sent {
                    repaint.request();
                }
                sent
            };
            let end = read_paths(reader(), separator, &worker_cancelled, |entries| {
                if !publish(Message::Entries(entries)) {
                    worker_cancelled.store(true, Ordering::Relaxed);
                }
            });
            if !worker_cancelled.load(Ordering::Relaxed) {
                publish(Message::End(end));
            }
        });
        Self {
            records,
            cancelled,
            started_at: Instant::now(),
            finished: false,
            sort: Sort::Original,
            buffered: Ok(None),
        }
    }

    pub fn sorted(mut self, sort: Sort) -> Self {
        self.sort = sort;
        self
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
        workers: &SortWorkers,
        gallery: bool,
    ) -> bool {
        if self.sort == Sort::Original {
            return self.receive(ctx, session);
        }
        if gallery && self.sort != Sort::Shuffle {
            let progress = self.receive(ctx, session);
            if let Ok(Some(current)) = session {
                current.start_progressive(self.sort);
                self.sort = Sort::Original;
            }
            return progress;
        }
        let mut buffered = std::mem::replace(&mut self.buffered, Ok(None));
        let progress = !self.finished && self.receive(ctx, &mut buffered);
        if self.finished {
            if let Ok(Some(current)) = &mut buffered {
                if current.pending_since().is_none() {
                    current.request_sort(self.sort);
                }
                current.poll_initial_sort(ctx, workers);
                if current.pending_since().is_some() {
                    self.buffered = buffered;
                    return progress;
                }
            }
            *session = buffered;
            return true;
        }
        self.buffered = buffered;
        progress
    }

    fn receive(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
    ) -> bool {
        let mut appended = false;
        let mut received = 0;
        // Finish the last batch, then give input and rendering a turn.
        let started = Instant::now();
        let limit = match session {
            Ok(Some(current)) => current.receive_budget(),
            _ => PATHS_PER_FRAME,
        };
        while received < limit && started.elapsed() < std::time::Duration::from_millis(1) {
            let end = match self.records.try_recv() {
                Ok(Message::Entries(entries)) => {
                    let entries = entries.take();
                    received += entries.len();
                    if let Ok(current) = session {
                        if let Some(current) = current {
                            current.append(entries);
                        } else {
                            *current = entries.into_session();
                        }
                        appended = true;
                    }
                    continue;
                }
                Ok(Message::End(end)) => end,
                Err(TryRecvError::Empty) => return appended,
                Err(TryRecvError::Disconnected) => Err(io::Error::other("stdin reader stopped")),
            };
            self.finished = true;
            let source = Path::new("standard input");
            if let Err(error) = end {
                eprintln!("Cannot read PureViewer paths from standard input: {error}");
                if matches!(session, Ok(None)) {
                    *session = Err(LoadError::new(
                        source,
                        "Could not read paths from standard input",
                    ));
                }
            } else if matches!(session, Ok(None)) {
                let reason = if crate::video::enabled() {
                    "No files in standard input"
                } else {
                    "No images in standard input"
                };
                *session = Err(LoadError::new(source, reason));
            }
            return appended;
        }
        ctx.request_repaint();
        appended
    }

    pub fn buffered_images(&self) -> usize {
        match &self.buffered {
            Ok(Some(session)) => session.discovered_len(),
            _ => 0,
        }
    }

    pub fn finished(&self) -> bool {
        self.finished && matches!(self.buffered, Ok(None))
    }

    pub fn started_at(&self) -> Instant {
        self.started_at
    }
}

impl Drop for PathStream {
    fn drop(&mut self) {
        // A pipe or mount may be blocked in the kernel. Discard its receiver
        // immediately and leave the detached worker to drain without the UI.
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn read_paths(
    mut reader: impl BufRead,
    separator: u8,
    cancelled: &AtomicBool,
    mut publish: impl FnMut(SelectionBatch),
) -> io::Result<()> {
    let mut batches = Batches::default();
    while !cancelled.load(Ordering::Relaxed) {
        let mut record = Vec::new();
        if reader.read_until(separator, &mut record)? == 0 || cancelled.load(Ordering::Relaxed) {
            break;
        }
        if record.last() == Some(&separator) {
            record.pop();
        }
        if record.is_empty() {
            continue;
        }
        let path = OsString::from_vec(record).into();
        if batches.expand(path, cancelled, &mut publish).is_err() {
            break; // The selection was cancelled.
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use crate::test_ui::TestContext;
    use std::{io::Cursor, path::PathBuf, time::Duration};

    fn receive(
        stream: &mut PathStream,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let workers = SortWorkers::default();
        while !stream.update(ctx, session, &workers, false) && !stream.finished() {
            assert!(
                Instant::now() < deadline,
                "stdin worker did not report progress"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn lf_stream_keeps_original_path_bytes_and_final_record() {
        let ctx = egui::Context::default();
        let mut stream = PathStream::start(&ctx, b'\n', || {
            Cursor::new(b"\n   a\t'\\\xff.jpg\n\n-last[0].png")
        });
        let mut session = Ok(None);
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut session = session.unwrap().unwrap();
        assert_eq!(
            session.current().as_os_str().as_encoded_bytes(),
            b"   a\t'\\\xff.jpg"
        );
        assert!(advance(&ctx, &mut session));
        assert_eq!(session.current(), Path::new("-last[0].png"));
    }

    #[test]
    fn stdin_nul_mode_appends_after_a_paused_producer_and_preserves_selection() {
        use std::{
            io::{BufReader, Write},
            os::unix::net::UnixStream,
        };
        let (reader, mut producer) = UnixStream::pair().unwrap();
        let ctx = egui::Context::default();
        let mut stream = PathStream::start(&ctx, 0, move || BufReader::new(reader));
        let mut session = Ok(None);

        producer.write_all(b"z-last.png\0").unwrap();
        receive(&mut stream, &ctx, &mut session);
        assert!(!stream.finished());
        assert_eq!(
            session.as_ref().unwrap().as_ref().unwrap().current(),
            Path::new("z-last.png")
        );

        producer.write_all(b"a\nfirst.png\0").unwrap();
        receive(&mut stream, &ctx, &mut session);
        assert!(advance(&ctx, session.as_mut().unwrap().as_mut().unwrap()));
        assert!(!stream.finished());

        producer.write_all(b"z-last.png\0").unwrap();
        drop(producer);
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut session = session.unwrap().unwrap();
        assert_eq!(session.current(), Path::new("a\nfirst.png"));
        assert!(advance(&ctx, &mut session));
        assert_eq!(session.current(), Path::new("z-last.png"));
        assert!(advance(&ctx, &mut session));
        assert_eq!(session.current(), Path::new("z-last.png"));
        assert!(advance(&ctx, &mut session));
        assert_eq!(session.current(), Path::new("a\nfirst.png"));
    }

    #[test]
    fn large_stream_retains_every_record_in_producer_order() {
        let ctx = egui::Context::default();
        let names = (0..4096)
            .rev()
            .map(|number| format!("img{number}.png"))
            .collect::<Vec<_>>();
        let bytes = names.join("\n").into_bytes();
        let mut stream = PathStream::start(&ctx, b'\n', move || Cursor::new(bytes));
        let mut session = Ok(None);
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut session = session.unwrap().unwrap();
        for name in &names {
            assert_eq!(session.current(), Path::new(name));
            assert!(advance(&ctx, &mut session));
        }
        assert_eq!(session.current(), Path::new(&names[0]));
    }

    #[test]
    fn large_directory_record_is_delivered_progressively_in_filesystem_order() {
        let ctx = egui::Context::default();
        let directory = tempfile::tempdir().unwrap();
        let images = (0..256)
            .map(|number| directory.path().join(format!("image{number}.png")))
            .collect::<Vec<_>>();
        for path in images.iter().rev() {
            std::fs::write(path, b"corrupt").unwrap();
        }
        let images = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        let record = directory.path().as_os_str().as_encoded_bytes().to_vec();
        let mut stream = PathStream::start(&ctx, b'\n', move || Cursor::new(record));
        let mut session = Ok(None);
        while session
            .as_ref()
            .unwrap()
            .as_ref()
            .is_none_or(|s: &Session| s.len() < 2)
        {
            receive(&mut stream, &ctx, &mut session);
            assert!(!stream.finished());
        }
        let viewing = session.as_mut().unwrap().as_mut().unwrap();
        assert_eq!(viewing.current(), images[0]);
        assert_ne!(viewing.neighbors(1, 0), vec![images[255].clone()]);
        assert!(advance(&ctx, viewing));
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut viewing = session.unwrap().unwrap();
        for path in &images[1..] {
            assert_eq!(viewing.current(), path);
            assert!(advance(&ctx, &mut viewing));
        }
        assert_eq!(viewing.current(), images[0]);
    }

    fn advance(ctx: &egui::Context, session: &mut Session) -> bool {
        let mut changed = false;
        let _ = ctx.test_pass(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| changed = session.handle_navigation(ctx),
        );
        changed
    }

    #[test]
    fn folder_records_expand_in_place_and_empty_input_has_an_explanation() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("z10.png"), b"corrupt").unwrap();
        std::fs::write(dir.path().join("z2.png"), b"corrupt").unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("nested/skip.png"), b"corrupt").unwrap();
        let mut bytes = b"before.png\n".to_vec();
        bytes.extend(dir.path().as_os_str().as_encoded_bytes());
        bytes.extend(b"\nafter.png");
        let mut stream = PathStream::start(&ctx, b'\n', move || Cursor::new(bytes));
        let mut session = Ok(None);
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut session = session.unwrap().unwrap();
        let mut files = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.is_file());
        for path in [
            PathBuf::from("before.png"),
            files.next().unwrap(),
            files.next().unwrap(),
            PathBuf::from("after.png"),
        ] {
            assert_eq!(session.current(), path);
            assert!(advance(&ctx, &mut session));
        }
        let mut stream = PathStream::start(&ctx, b'\n', || Cursor::new(b"\n\n"));
        let mut empty = Ok(None);
        receive(&mut stream, &ctx, &mut empty);
        assert!(stream.finished());
        assert!(matches!(empty, Err(error) if error.reason == "No images in standard input"));
    }

    #[test]
    fn dropping_a_paused_stream_returns_before_its_pending_read_finishes() {
        use std::{
            io::{BufReader, Read, Write},
            os::unix::net::UnixStream,
        };
        struct PausedInput {
            socket: UnixStream,
            reading: mpsc::Sender<()>,
        }

        impl Read for PausedInput {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.reading.send(()).unwrap();
                self.socket.read(buf)
            }
        }

        let (socket, mut producer) = UnixStream::pair().unwrap();
        // macOS can reject timeout setup with EINVAL once the worker closes its end.
        let timeout = Duration::from_secs(5);
        producer.set_read_timeout(Some(timeout)).unwrap();
        let ctx = egui::Context::default();
        let (reading, paused) = mpsc::channel();
        let mut stream = PathStream::start(&ctx, b'\n', move || {
            let input = Cursor::new(b"initial.png\n").chain(PausedInput { socket, reading });
            BufReader::new(input)
        });
        let mut initial = Ok(None);
        receive(&mut stream, &ctx, &mut initial);
        assert_eq!(
            initial.unwrap().unwrap().current(),
            Path::new("initial.png")
        );
        // Cancellation before the second read can leave unread data and reset the socket on Linux.
        paused
            .recv_timeout(timeout)
            .expect("waiting for second read");

        let (dropped, done) = mpsc::channel();
        std::thread::spawn(move || {
            drop(stream);
            dropped.send(()).unwrap();
        });
        done.recv_timeout(timeout).expect("drop waited for input");
        // Finish the pending read. The worker must close without asking for more.
        producer.write_all(b"late.png\n").unwrap();
        let mut eof = [0];
        assert_eq!(producer.read(&mut eof).unwrap(), 0);
    }

    #[test]
    fn large_sorted_gallery_stream_inserts_late_ties_and_drains_at_eof() {
        use std::{
            io::{BufReader, Write},
            os::unix::net::UnixStream,
        };
        let (reader, mut producer) = UnixStream::pair().unwrap();
        let ctx = egui::Context::default();
        let workers = SortWorkers::new(|_| panic!("Name does not need modification times"));
        let mut stream =
            PathStream::start(&ctx, 0, move || BufReader::new(reader)).sorted(Sort::Name);
        let mut session = Ok(None);
        let mut wait = |session: &mut Result<Option<Session>, LoadError>, count, eof| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if !stream.finished() {
                    stream.update(&ctx, session, &workers, true);
                }
                if let Ok(Some(current)) = session {
                    current.poll_order(&ctx, !stream.finished(), &workers, false);
                    if current.len() == count && stream.finished() == eof {
                        break;
                    }
                }
                assert!(
                    Instant::now() < deadline,
                    "waiting for {count} sorted occurrences"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        // Several worker messages, then one item while the pipe stays open.
        let writer = std::thread::spawn(move || {
            let names = (0..8192)
                .map(|i| format!("img{}.png\0", i % 13))
                .collect::<String>();
            producer.write_all(names.as_bytes()).unwrap();
            producer
        });
        wait(&mut session, 8192, false);
        let mut producer = writer.join().unwrap();
        let current = session.as_mut().unwrap().as_mut().unwrap();
        current.select(8000);
        let selected = current.current_occurrence();
        producer.write_all(b"img2.png\0").unwrap();
        wait(&mut session, 8193, false);
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().index(), 8001);
        producer.write_all(b"img1.png\0").unwrap();
        drop(producer);
        wait(&mut session, 8194, true);
        let mut current = session.unwrap().unwrap();
        let mut expected = Vec::new();
        for number in 0..13 {
            expected.extend((number..8192).step_by(13));
            match number {
                1 => expected.push(8193),
                2 => expected.push(8192),
                _ => {}
            }
        }
        assert_eq!(
            (0..current.len())
                .map(|i| current.occurrence(i).1)
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(current.current_occurrence(), selected);
        current.request_sort(Sort::Original);
        assert!(current.update_sort(&ctx, false, &workers));
        assert_eq!(current.index(), selected.1);
        assert_eq!(current.image(8193), Path::new("img1.png"));
    }

    #[test]
    fn direct_image_name_order_waits_for_eof_from_a_paused_producer() {
        use std::{
            io::{BufReader, Write},
            os::unix::net::UnixStream,
        };
        let (reader, mut producer) = UnixStream::pair().unwrap();
        let ctx = egui::Context::default();
        let mut stream =
            PathStream::start(&ctx, 0, move || BufReader::new(reader)).sorted(Sort::Name);
        let mut session = Ok(None);
        producer.write_all(b"z.png\0").unwrap();
        receive(&mut stream, &ctx, &mut session);
        assert!(matches!(session, Ok(None)));
        producer.write_all(b"a.png\0").unwrap();
        drop(producer);
        while !stream.finished() {
            receive(&mut stream, &ctx, &mut session);
        }
        let mut session = session.unwrap().unwrap();
        assert_eq!(session.current(), Path::new("a.png"));
        session.request_sort(Sort::Original);
        assert!(session.update_sort(&ctx, false, &SortWorkers::default()));
        assert_eq!(session.index(), 1);
    }
}
