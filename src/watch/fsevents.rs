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
        _ => Event::new(EventKind::Other).set_info("root changed"),
    };
    // Never unwind through the native dispatch callback.
    let mut handler = handler.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handler(Ok(event.add_path(OsStr::from_bytes(bytes).into())));
    }));
}
