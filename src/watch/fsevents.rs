use super::*;
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::ptr::NonNull;

unsafe extern "C" {
    fn pv_watch(paths: *const *const c_char, count: usize, context: *const c_void) -> *mut c_void;
    fn pv_unwatch(stream: *mut c_void);
}

type Handler = Mutex<Box<dyn FnMut(notify::Result<Event>) + Send>>;

pub(super) struct Stream(NonNull<c_void>);

// The stream is exclusively owned, and only accessed for teardown. FSEvents
// retains its own callback reference until pending callbacks have finished.
unsafe impl Send for Stream {}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { pv_unwatch(self.0.as_ptr()) };
    }
}

pub(super) fn watch(
    paths: &[PathBuf],
    callback: Box<dyn FnMut(notify::Result<Event>) + Send>,
) -> Option<Stream> {
    let roots = paths
        .iter()
        .map(|p| CString::new(p.as_os_str().as_bytes()))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let pointers: Vec<_> = roots.iter().map(|p| p.as_ptr()).collect();
    let handler = Arc::into_raw(Arc::new(Mutex::new(callback)));
    // The paths and initial Arc live through creation. FSEvents copies the
    // path array and calls retain/release for the stream's own Arc reference.
    let stream = unsafe { pv_watch(pointers.as_ptr(), pointers.len(), handler.cast()) };
    unsafe { Arc::decrement_strong_count(handler) };
    NonNull::new(stream).map(Stream)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pv_events_retain(context: *const Handler) -> *const Handler {
    unsafe { Arc::increment_strong_count(context) };
    context
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pv_events_release(context: *const Handler) {
    unsafe { Arc::decrement_strong_count(context) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pv_event(context: *const Handler, path: *const c_char, kind: c_int) {
    use notify::event::*;
    // The callback context and path are borrowed for this invocation.
    let handler = unsafe { &*context };
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
    let event = match kind {
        0 => Event::new(EventKind::Other).set_flag(Flag::Rescan),
        1 => Event::new(EventKind::Other).set_info("mount"),
        2 => Event::new(EventKind::Create(CreateKind::Any)),
        3 => Event::new(EventKind::Remove(RemoveKind::Any)),
        4 => Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Any))),
        5 => Event::new(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any))),
        6 => Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Content))),
        8 => Event::new(EventKind::Other)
            .set_flag(Flag::Rescan)
            .set_info("scan subdirs"),
        9 => Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Content)))
            .set_info("directory modified"),
        _ => Event::new(EventKind::Other).set_info("root changed"),
    };
    // Never unwind through the native dispatch callback.
    let mut handler = handler.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handler(Ok(event.add_path(OsStr::from_bytes(bytes).into())));
    }));
}

// FSEvents can combine a broad hint with file changes. The native callback
// sends each separately so neither a named change nor real loss is filtered.
pub(super) fn for_delivery(
    mut event: notify::Result<Event>,
    skip: &AtomicBool,
    is_shallow_root: impl Fn(&Path) -> bool,
) -> Option<notify::Result<Event>> {
    use notify::event::MetadataKind;
    if let Ok(event) = &mut event
        && skip.load(Ordering::Relaxed)
    {
        match event.info() {
            Some("scan subdirs") => return None,
            // Verify directory identity like metadata changes. A new or
            // replaced directory still needs a walk, an unchanged one doesn't.
            Some("directory modified") => {
                event.kind = EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any))
            }
            // FSEvents doesn't distinguish the source from the destination.
            // Revalidate a renamed shallow root without guessing which end
            // moved. Recursive watches already handle unpaired renames.
            _ if matches!(
                event.kind,
                EventKind::Modify(ModifyKind::Name(RenameMode::Any))
            ) && event.paths.iter().any(|path| is_shallow_root(path)) =>
            {
                event.attrs.set_info("root changed");
            }
            _ => {}
        }
    }
    Some(event)
}

#[cfg(test)]
fn emit(handler: &Handler, path: &Path, flags: u32) {
    unsafe extern "C" {
        fn pv_receive(
            stream: *const c_void,
            context: *const c_void,
            count: usize,
            paths: *const *const c_char,
            flags: *const u32,
            ids: *const u64,
        );
    }
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    // The native callback borrows these arguments synchronously and
    // doesn't read the stream or event IDs.
    unsafe {
        pv_receive(
            std::ptr::null(),
            std::ptr::from_ref(handler).cast(),
            1,
            &path.as_ptr(),
            &flags,
            std::ptr::null(),
        )
    }
}

#[cfg(test)]
impl WatchWorkers {
    fn simulated_stream(&self, root: &Path) -> (Watch, Handler) {
        let mut callback = None;
        let watch = self
            .start_with(
                root,
                Repaint::current(&Default::default()),
                |_, events| {
                    callback = Some(events);
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        (watch, Mutex::new(callback.unwrap()))
    }

    pub fn watch_with_folder_hint(&self, root: &Path) -> Watch {
        let (watch, handler) = self.simulated_stream(root);
        emit(&handler, &root.canonicalize().unwrap(), 0x21001);
        watch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Replay the directory and file flags from one network save.
    fn save(handler: &Handler, root: &Path, file: &Path) {
        for (path, flags) in [
            (root, 0x20401),
            (file, 0x18500),
            (root, 0x21001),
            (file, 0x19500),
            (root, 0x21401),
        ] {
            emit(handler, path, flags);
        }
    }

    #[test]
    fn shallow_saves_follow_the_setting_on_an_existing_watch() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let file = root.join("save.png");
        std::fs::copy("tests/images/red.png", &file).unwrap();
        let workers = WatchWorkers::default();
        let (mut watch, handler) = workers.clone().simulated_stream(&root);
        emit(&handler, &root, 0x20401);
        assert!(watch.take_rescan());
        workers.set_skip_folder_rescans(true);
        save(&handler, &root, &file);
        assert!(!watch.take_rescan());
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(file)
        );
        workers.set_skip_folder_rescans(false);
        emit(&handler, &root, 0x21001);
        assert!(watch.take_rescan());
    }

    #[test]
    fn unpaired_shallow_root_rename_still_recovers_when_skipping_hints() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let workers = WatchWorkers::default();
        workers.set_skip_folder_rescans(true);
        let (mut watch, handler) = workers.simulated_stream(&root);
        emit(&handler, &root.join("child"), 0x20801);
        assert!(!watch.take_rescan());
        emit(&handler, &root, 0x20801);
        assert!(matches!(watch.take_loss(), Loss::Roots(roots) if roots.contains(&root)));
        assert!(!watch.registration().covers(&[root]));
    }

    #[test]
    fn combined_file_writes_and_coverage_loss_survive_skipping_hints() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let file = root.join("save.png");
        std::fs::copy("tests/images/red.png", &file).unwrap();
        let workers = WatchWorkers::default();
        workers.set_skip_folder_rescans(true);
        let (mut watch, handler) = workers.simulated_stream(&root);
        emit(&handler, &file, 0x11001);
        assert!(!watch.take_rescan());
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(file)
        );
        // UserDropped, KernelDropped, EventIdsWrapped, Mount, Unmount.
        for flags in [0x03, 0x05, 0x09, 0x41, 0x81] {
            emit(&handler, &root, flags);
            assert!(matches!(watch.take_loss(), Loss::All), "flags {flags:#x}");
        }
        emit(&handler, &root, 0x21);
        assert!(matches!(watch.take_loss(), Loss::Roots(roots) if roots.contains(&root)));
    }

    #[test]
    fn recursive_saves_skip_both_hints_and_known_directory_writes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let file = root.join("save.png");
        std::fs::copy("tests/images/red.png", &file).unwrap();
        let workers = WatchWorkers::default();
        workers.set_skip_folder_rescans(true);
        let mut roots = crate::session::RootSet::from([(0, root.clone())]);
        roots.options.depth = pureviewer::discovery::Depth::Recursive;
        let watch = workers
            .clone()
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        let mut pass = client.begin(&root, &AtomicBool::new(false));
        pass.before(&root, None);
        assert!(matches!(
            pass.finish(Some(true)),
            crate::opening::Coverage::Watching(_)
        ));
        let handler: Handler = Mutex::new(Box::new(move |event| client.inject(event.unwrap())));
        let updates = watch.trees.as_ref().unwrap();
        emit(&handler, &root, 0x21000);
        assert!(updates.take_dirty().is_empty());
        save(&handler, &root, &file);
        assert_eq!(
            updates
                .arrivals
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .0,
            Change::Upsert(file)
        );
        assert!(updates.take_dirty().is_empty());
        // Combined loss, rename and removal must still request a walk.
        for flags in [0x21005, 0x20801, 0x20201] {
            emit(&handler, &root, flags);
            assert!(updates.take_dirty().contains_key(&root), "flags {flags:#x}");
        }
        workers.set_skip_folder_rescans(false);
        emit(&handler, &root, 0x21000);
        assert!(updates.take_dirty().contains_key(&root));
    }
}
