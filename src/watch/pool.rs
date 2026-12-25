use super::*;
use std::collections::VecDeque;
use std::sync::Weak;
use std::thread;

#[derive(Default)]
pub(super) struct Pool {
    pub(super) busy: Arc<AtomicUsize>,
    #[cfg(target_os = "linux")]
    pub(super) native: Arc<inotify::Shared>,
    workers: Mutex<Option<Arc<Workers>>>,
}

impl Pool {
    pub(super) fn workers(&self) -> Option<Arc<Workers>> {
        let mut workers = self.workers.lock().unwrap();
        if workers.is_none() {
            *workers = Workers::start();
        }
        workers.clone()
    }
}

// One wake token per worker avoids taking a scheduler lock from a native
// callback. Paused tabs only coalesce names, never occupying a probe worker.
#[derive(Default)]
pub(super) struct Ready {
    paused: AtomicBool,
    threads: Vec<thread::Thread>,
}

impl Ready {
    pub(super) fn notify_all(&self) {
        if !self.paused.load(Ordering::Acquire) {
            for worker in &self.threads {
                worker.unpark();
            }
        }
    }

    pub(super) fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
        self.notify_all();
    }
}

type Retirement = (Box<dyn Send>, Arc<Slot>);

pub(super) struct Lease {
    workers: Arc<Workers>,
    native: Option<Retirement>,
    pub(super) delivery: Arc<Delivery>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let (native, slot) = self.native.take().unwrap();
        slot.0.fetch_add(1, Ordering::Relaxed);
        let _ = self.workers.retire.send((native, slot));
    }
}

#[derive(Default)]
struct Schedule {
    shutdown: AtomicBool,
    deliveries: Mutex<VecDeque<Weak<Delivery>>>,
}

pub(super) struct Workers {
    threads: Vec<thread::Thread>,
    schedule: Arc<Schedule>,
    retire: mpsc::Sender<Retirement>,
}

impl Workers {
    fn start() -> Option<Arc<Self>> {
        let (retire, retired) = mpsc::channel::<Retirement>();
        thread::Builder::new()
            .spawn(move || {
                for (native, slot) in retired {
                    drop(native);
                    drop(slot);
                }
            })
            .ok()?;
        let mut workers = Self {
            threads: Vec::new(),
            schedule: Arc::default(),
            retire,
        };
        for _ in 0..2 {
            let schedule = workers.schedule.clone();
            let handle = thread::Builder::new().spawn(move || schedule.run()).ok()?;
            workers.threads.push(handle.thread().clone());
        }
        Some(Arc::new(workers))
    }

    pub(super) fn ready(&self, paused: bool) -> Arc<Ready> {
        Arc::new(Ready {
            threads: self.threads.clone(),
            paused: AtomicBool::new(paused),
        })
    }

    pub(super) fn install(
        self: &Arc<Self>,
        native: impl Send + 'static,
        delivery: Delivery,
    ) -> Lease {
        let delivery = Arc::new(delivery);
        let mut subscriptions = self.schedule.deliveries.lock().unwrap();
        subscriptions.retain(|d| d.strong_count() > 0);
        subscriptions.push_back(Arc::downgrade(&delivery));
        drop(subscriptions);
        delivery.ready.notify_all();
        // A healthy registration consumes no setup or retirement slot.
        delivery.slot.0.fetch_sub(1, Ordering::Relaxed);
        Lease {
            workers: self.clone(),
            native: Some((Box::new(native), delivery.slot.clone())),
            delivery,
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.schedule.shutdown.store(true, Ordering::Release);
        for worker in &self.threads {
            worker.unpark();
        }
    }
}

impl Schedule {
    fn run(&self) {
        while !self.shutdown.load(Ordering::Acquire) {
            let mut due = None;
            let mut job = None;
            let mut subscriptions = self.deliveries.lock().unwrap();
            for weak in subscriptions.iter() {
                let Some(delivery) = weak.upgrade() else {
                    continue;
                };
                if delivery.ready.paused.load(Ordering::Acquire)
                    || delivery.cancelled.load(Ordering::Relaxed)
                {
                    continue;
                }
                let mut queue = delivery.pending.lock().unwrap();
                if queue.take_missed() {
                    drop(queue);
                    job = Some((delivery, None));
                    break;
                }
                if let Some((path, check)) = queue.take_due(Instant::now()) {
                    let folders = queue.folders(&path, &check);
                    queue.busy.extend(folders.into_iter().flatten());
                    if check.replaced {
                        queue.probing.insert(path.clone(), check.clone());
                    }
                    drop(queue);
                    job = Some((delivery, Some((path, check, folders))));
                    break;
                }
                if let Some((_, next)) = queue.next() {
                    due = Some(next.min(due.unwrap_or(next)));
                }
            }
            if job.is_some() {
                subscriptions.rotate_left(1);
            }
            drop(subscriptions);
            match job {
                Some((delivery, Some((path, check, folders)))) => {
                    delivery.deliver(path.clone(), check);
                    let mut queue = delivery.pending.lock().unwrap();
                    queue.probing.remove(&path);
                    for folder in folders.into_iter().flatten() {
                        queue.busy.remove(&folder);
                    }
                    drop(queue);
                    delivery.ready.notify_all();
                }
                Some((delivery, None)) => {
                    if let Some(inbox) = &delivery.recursive {
                        inbox.overflow();
                    } else {
                        delivery.rescan.request(&delivery.repaint, Loss::All);
                    }
                }
                None => match due {
                    Some(time) => {
                        thread::park_timeout(time.saturating_duration_since(Instant::now()))
                    }
                    None => thread::park(),
                },
            }
        }
    }
}
