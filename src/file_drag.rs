use eframe::egui;
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "linux", test))]
mod icon;
#[cfg(any(target_os = "linux", test))]
pub use icon::Icon;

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
    #[cfg(test)]
    pub preview: Option<egui::ColorImage>,
    #[cfg(test)]
    pub icon: Option<Icon>,
    #[cfg(all(target_os = "macos", test))]
    pub native_tile: Option<NativeTile>,
}

#[derive(Clone, Copy)]
pub struct Preview<'a> {
    pub image: &'a egui::ColorImage,
    pub bounds: egui::Rect,
    pub uv: egui::Rect,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NativeTile {
    pub x: f32,
    pub y: f32,
    pub edge: f32,
    pub u: f32,
    pub v: f32,
    pub du: f32,
    pub dv: f32,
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
        let token = press_token(pos, viewport)?;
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

    pub fn start(&mut self, ctx: &egui::Context, file: File, preview: Option<Preview<'_>>) {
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
        #[cfg(target_os = "macos")]
        let tile = preview.map(|p| NativeTile {
            x: p.bounds.left(),
            y: p.bounds.top(),
            edge: p.bounds.width(),
            u: p.uv.left(),
            v: p.uv.top(),
            du: p.uv.width(),
            dv: p.uv.height(),
        });
        #[cfg(test)]
        {
            #[cfg(target_os = "macos")]
            {
                self.native_tile = tile;
            }
            self.preview = preview.map(|p| p.image.clone());
            self.icon = preview.and_then(Icon::new);
        }
        #[cfg(test)]
        self.offered.push(path.clone());
        #[cfg(target_os = "linux")]
        let started = self
            .wayland
            .as_mut()
            .is_some_and(|drag| drag.start(file.token, &path, preview));
        #[cfg(target_os = "macos")]
        let started = if !cfg!(test) {
            use std::{ffi::CString, os::unix::ffi::OsStrExt};
            let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
                return;
            };
            let (rgba, [width, height]) = preview.map_or((std::ptr::null(), [0; 2]), |p| {
                (p.image.as_raw().as_ptr(), p.image.resolution())
            });
            // SAFETY: main thread. AppKit copies the path and premultiplied RGBA
            // pixels (width * height * 4 bytes, if present) before returning.
            unsafe {
                pureviewer_start_drag(
                    file.token,
                    path.as_ptr(),
                    rgba,
                    width,
                    height,
                    tile.unwrap_or_default(),
                )
            }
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
    fn pureviewer_move_window(token: u64);
    fn pureviewer_drag_active(token: u64) -> bool;
    fn pureviewer_drag_press(x: f64, y: f64, left: f64, top: f64) -> u64;
    fn pureviewer_start_drag(
        token: u64,
        path: *const std::ffi::c_char,
        rgba: *const u8,
        width: usize,
        height: usize,
        tile: NativeTile,
    ) -> bool;
}

#[cfg(target_os = "macos")]
pub fn press_token(pos: egui::Pos2, viewport: &egui::ViewportInfo) -> Option<u64> {
    if cfg!(test) {
        return Some(1);
    }
    let origin = viewport.outer_rect?.min;
    // SAFETY: native UI thread, returning only a generation number.
    let token = unsafe {
        pureviewer_drag_press(pos.x.into(), pos.y.into(), origin.x.into(), origin.y.into())
    };
    (token != 0).then_some(token)
}

#[cfg(target_os = "macos")]
pub fn install(ctx: &egui::Context) {
    // SAFETY: called once by the native app creator on the main thread.
    unsafe { pureviewer_install_drag() };
    crate::macos::window_drag::install(ctx, |token| {
        // SAFETY: eframe processes viewport output on the AppKit thread.
        unsafe { pureviewer_move_window(token) };
    });
}
