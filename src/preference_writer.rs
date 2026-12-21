use pureviewer::preferences::Store;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

/// A window keeps only the latest pending choice while another process
/// holds the preferences lock. Replacing a session never joins the writer.
pub struct PreferenceWriter<T> {
    store: Option<Store>,
    write: fn(&Store, T) -> std::io::Result<()>,
    latest: Arc<Mutex<Option<T>>>,
    notify: Option<mpsc::SyncSender<()>>,
    done: Option<mpsc::Receiver<()>>,
    cancelled: Arc<AtomicBool>,
}

impl<T: Copy + Send + 'static> PreferenceWriter<T> {
    pub fn new(store: Option<Store>, write: fn(&Store, T) -> std::io::Result<()>) -> Self {
        Self {
            store,
            write,
            latest: Arc::default(),
            notify: None,
            done: None,
            cancelled: Arc::default(),
        }
    }

    pub fn save(&mut self, value: T) {
        if let Some(store) = self.store.take() {
            let (notify, requests) = mpsc::sync_channel(1);
            let latest = self.latest.clone();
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
                        let Some(value) = latest.lock().unwrap().take() else {
                            break;
                        };
                        match write(&store, value) {
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                                // A more recent request takes precedence on retry.
                                latest.lock().unwrap().get_or_insert(value);
                                std::thread::sleep(Duration::from_millis(10));
                            }
                            Err(error) => {
                                eprintln!("Cannot save PureViewer preference: {error}");
                                break;
                            }
                            Ok(()) => break,
                        }
                    }
                }
                let _ = finished.send(());
            });
        }
        if let Some(notify) = &self.notify {
            *self.latest.lock().unwrap() = Some(value);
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
