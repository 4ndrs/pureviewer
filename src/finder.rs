use crate::{Depth, OpenPaths};
use eframe::egui;
use objc2_foundation::NSAppleEventDescriptor as Descriptor;
use std::cell::{OnceCell, RefCell};

thread_local! {
    static PENDING: RefCell<Vec<(std::time::Instant,OpenPaths)>> = const { RefCell::new(Vec::new()) };
    static ROOT: OnceCell<egui::Context> = const { OnceCell::new() };
}

pub fn install() {
    unsafe extern "C" {
        fn pureviewer_install_documents();
    }
    // SAFETY: main thread, before the application finishes launching.
    unsafe { pureviewer_install_documents() };
}

pub fn attach(ctx: &egui::Context) {
    unsafe extern "C" {
        fn pureviewer_install_edit_menu();
    }
    // SAFETY: the root viewer attaches on the main thread after winit
    // creates its application menu. Finder windows share that menu.
    unsafe { pureviewer_install_edit_menu() };
    ROOT.with(|root| {
        let _ = root.set(ctx.clone());
    });
}

fn selection(list: &Descriptor) -> Option<OpenPaths> {
    // Apple event lists are one-based. Keep the entire request together.
    let mut paths = (1..=list.numberOfItems()).map(|index| {
        list.descriptorAtIndex(index)?
            .fileURLValue()?
            .to_file_path()
    });
    Some(OpenPaths::new(
        paths.next()??,
        paths.collect::<Option<_>>()?,
        Depth::Shallow,
    ))
}

pub fn take_requests() -> Vec<(std::time::Instant, OpenPaths)> {
    PENDING.take()
}

// AppKit supplies a non-nil descriptor for the duration of this main-thread call.
#[unsafe(no_mangle)]
extern "C" fn pureviewer_open_documents(list: &Descriptor) -> bool {
    let Some(paths) = selection(list) else {
        return false;
    };
    enqueue(paths);
    true
}

pub(super) fn enqueue(paths: OpenPaths) {
    PENDING.with_borrow_mut(|pending| pending.push((std::time::Instant::now(), paths)));
    ROOT.with(|root| {
        if let Some(ctx) = root.get() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSURL;
    use std::path::PathBuf;

    #[test]
    fn cold_and_running_opens_stay_separate_until_the_ui_drains_them() {
        let send = |name| {
            let list = Descriptor::listDescriptor();
            let url = NSURL::from_file_path(name).unwrap();
            list.insertDescriptor_atIndex(&Descriptor::descriptorWithFileURL(&url), 0);
            assert!(pureviewer_open_documents(&list));
        };
        send("/tmp/A");
        send("/tmp/B");
        let batches = take_requests();
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].1.first, PathBuf::from("/tmp/A"));
        assert_eq!(batches[1].1.first, PathBuf::from("/tmp/B"));

        send("/tmp/C");
        let running = take_requests();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].1.first, PathBuf::from("/tmp/C"));
        assert!(take_requests().is_empty());
    }

    #[test]
    fn one_open_documents_list_preserves_order_and_repeated_occurrences() {
        let list = Descriptor::listDescriptor();
        let names = ["/tmp/photo #2.png", "/tmp/雪.jpg", "/tmp/photo #2.png"];
        for name in names {
            let url = NSURL::from_file_path(name).unwrap();
            list.insertDescriptor_atIndex(&Descriptor::descriptorWithFileURL(&url), 0);
        }

        let paths = selection(&list).unwrap();
        assert_eq!(
            paths,
            OpenPaths::new(
                names[0].into(),
                names[1..].iter().map(PathBuf::from).collect(),
                Depth::Shallow,
            )
        );
    }
}
