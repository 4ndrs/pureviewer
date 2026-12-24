use eframe::egui;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Source {
    #[cfg(target_os = "macos")]
    token: u64,
    #[cfg(target_os = "linux")]
    pub wayland: Option<crate::wayland::Outbound>,
    #[cfg(test)]
    pub offered: Vec<PathBuf>,
    #[cfg(test)]
    pub accept: bool,
    #[cfg(all(test, target_os = "macos"))]
    pub preview: Option<egui::ColorImage>,
}

pub struct File {
    pub path: PathBuf,
    token: u64,
}

impl Source {
    pub fn active(&self) -> bool {
        #[cfg(test)]
        if !self.offered.is_empty() {
            return self.accept;
        }
        #[cfg(target_os = "macos")]
        {
            // SAFETY: queried on the main thread, like the drag itself.
            self.token != 0 && unsafe { pureviewer_drag_active(self.token) }
        }
        #[cfg(target_os = "linux")]
        {
            self.wayland.as_ref().is_some_and(|drag| drag.active())
        }
    }

    pub fn press(
        &self,
        path: &Path,
        pos: egui::Pos2,
        viewport: &egui::ViewportInfo,
    ) -> Option<File> {
        #[cfg(target_os = "macos")]
        let token = if cfg!(test) {
            1
        } else {
            let origin = viewport.outer_rect?.min;
            // SAFETY: native UI thread, returning only a generation number.
            unsafe {
                pureviewer_drag_press(pos.x.into(), pos.y.into(), origin.x.into(), origin.y.into())
            }
        };
        #[cfg(target_os = "linux")]
        let token = {
            let _ = viewport;
            if cfg!(test) {
                1
            } else {
                self.wayland.as_ref()?.press(pos)?
            }
        };
        (token != 0).then(|| File {
            path: path.to_owned(),
            token,
        })
    }

    pub fn start(
        &mut self,
        ctx: &egui::Context,
        file: File,
        #[cfg(target_os = "macos")] preview: Option<&egui::ColorImage>,
    ) {
        let Ok(path) = std::path::absolute(file.path) else {
            return;
        };
        // URL receivers can collapse ".." across a symlink and read a
        // different file. Resolving symlinks here could block on a mount.
        if path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return;
        }
        #[cfg(all(test, target_os = "macos"))]
        {
            self.preview = preview.cloned();
        }
        #[cfg(test)]
        self.offered.push(path.clone());
        #[cfg(target_os = "linux")]
        let started = self
            .wayland
            .as_mut()
            .is_some_and(|drag| drag.start(file.token, &path));
        #[cfg(target_os = "macos")]
        let started = if !cfg!(test) {
            use std::{ffi::CString, os::unix::ffi::OsStrExt};
            let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
                return;
            };
            let (rgba, [width, height]) = preview.map_or((std::ptr::null(), [0; 2]), |image| {
                (image.as_raw().as_ptr(), image.resolution())
            });
            // SAFETY: main thread. AppKit copies the path and premultiplied RGBA
            // pixels (width * height * 4 bytes, if present) before returning.
            unsafe { pureviewer_start_drag(file.token, path.as_ptr(), rgba, width, height) }
        } else {
            false
        };
        #[cfg(test)]
        let started = started || self.accept;
        if started {
            #[cfg(target_os = "macos")]
            {
                self.token = file.token;
            }
            // The system can consume mouse-up. Forget the held button without
            // manufacturing a click or release in the gallery.
            ctx.input_mut(|input| input.pointer = Default::default());
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn pureviewer_install_drag();
    fn pureviewer_drag_active(token: u64) -> bool;
    fn pureviewer_drag_press(x: f64, y: f64, left: f64, top: f64) -> u64;
    fn pureviewer_start_drag(
        token: u64,
        path: *const std::ffi::c_char,
        rgba: *const u8,
        width: usize,
        height: usize,
    ) -> bool;
}

#[cfg(target_os = "macos")]
pub fn install() {
    // SAFETY: called once by the native app creator on the main thread.
    unsafe { pureviewer_install_drag() };
}
