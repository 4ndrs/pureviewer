use pureviewer::preferences::Store;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

pub struct Status {
    pub pending: bool,
    pub conflict: bool,
}

struct Queue<T> {
    saved: T,
    latest: Option<T>,
    conflict: bool,
}

/// A window keeps only the latest pending choice while another process
/// holds the preferences lock. Replacing a session never joins the writer.
pub struct PreferenceWriter<T> {
    store: Option<Store>,
    write: fn(&Store, T, T) -> std::io::Result<T>,
    queue: Arc<Mutex<Queue<T>>>,
    notify: Option<mpsc::SyncSender<()>>,
    done: Option<mpsc::Receiver<()>>,
    cancelled: Arc<AtomicBool>,
}

impl<T: Copy + Eq + Send + 'static> PreferenceWriter<T> {
    pub fn new(
        store: Option<Store>,
        saved: T,
        write: fn(&Store, T, T) -> std::io::Result<T>,
    ) -> Self {
        Self {
            store,
            write,
            queue: Arc::new(Mutex::new(Queue {
                saved,
                latest: None,
                conflict: false,
            })),
            notify: None,
            done: None,
            cancelled: Arc::default(),
        }
    }

    pub fn poll(&mut self) -> Status {
        let mut queue = self.queue.lock().unwrap();
        Status {
            pending: queue.latest.is_some(),
            conflict: std::mem::take(&mut queue.conflict),
        }
    }

    pub fn observe(&mut self, value: T) {
        self.queue.lock().unwrap().saved = value;
    }

    pub fn save(&mut self, value: T) {
        if let Some(store) = self.store.take() {
            let (notify, requests) = mpsc::sync_channel(1);
            let queue = self.queue.clone();
            let write = self.write;
            self.notify = Some(notify);
            let (finished, done) = mpsc::channel();
            let cancelled = self.cancelled.clone();
            self.done = Some(done);
            std::thread::spawn(move || {
                while requests.recv().is_ok() {
                    loop {
                        if cancelled.load(Ordering::Relaxed) {
                            return;
                        }
                        // Release the queue lock before touching the filesystem.
                        let (before, value) = {
                            let queued = queue.lock().unwrap();
                            let Some(value) = queued.latest else {
                                break;
                            };
                            (queued.saved, value)
                        };
                        let result = match write(&store, before, value) {
                            Ok(saved) => Some(saved),
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                std::thread::sleep(Duration::from_millis(10));
                                continue;
                            }
                            Err(error) => {
                                eprintln!("Cannot save PureViewer preference: {error}");
                                None
                            }
                        };
                        let mut queued = queue.lock().unwrap();
                        if let Some(saved) = result {
                            // A second quick change must expect the first one's committed value.
                            queued.saved = saved;
                            if saved != value && queued.latest != Some(saved) {
                                queued.conflict = true;
                                queued.latest = None;
                                break;
                            }
                        }
                        if queued.latest == Some(value) {
                            queued.latest = None;
                            break;
                        }
                    }
                }
                let _ = finished.send(());
            });
        }
        if let Some(notify) = &self.notify {
            self.queue.lock().unwrap().latest = Some(value);
            let _ = notify.try_send(());
        }
    }
}

impl<T> Drop for PreferenceWriter<T> {
    fn drop(&mut self) {
        self.notify.take();
        if let Some(done) = self.done.take()
            && done.recv_timeout(Duration::from_millis(150)).is_err()
        {
            self.cancelled.store(true, Ordering::Relaxed);
            eprintln!("PureViewer preference may not have been saved before closing");
        }
    }
}
