//! A grabbed xdg_popup with a dedicated event queue on the viewer display.
use super::*;
use smithay_client_toolkit::shell::xdg::{XdgSurface as _, window::Window};
use std::{ffi::CString, io::Write, os::fd::AsFd, sync::Arc, time::Duration};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};
use winit::{
    platform::wayland::WindowExtWayland,
    raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
};

const WIDTH: i32 = 258;
const ROW: i32 = 28;
const GAP: i32 = 9;
struct Item {
    entry: Entry,
    name: String,
    hint: String,
    checked: bool,
    separator: bool,
    heading: bool,
}
struct Panel {
    popup: xdg_popup::XdgPopup,
    shell: xdg_surface::XdgSurface,
    surface: wl_surface::WlSurface,
    root: Vec<Item>,
    pages: std::collections::HashMap<Submenu, Vec<Item>>,
    page: Option<Submenu>,
    height: i32,
    scale: i32,
    pin: Option<Pin>,
    selected: Option<usize>,
    ready: bool,
    dirty: bool,
    dark: bool,
    result: Option<Option<Action>>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.popup.destroy();
        self.shell.destroy();
        self.surface.destroy();
    }
}
#[derive(Default)]
struct Input {
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    focus: Option<wl_surface::WlSurface>,
    x: f64,
    y: f64,
    press: Option<(wl_surface::WlSurface, u32, i32, i32)>,
    panel: Option<Panel>,
}
pub(super) struct Bridge {
    queue: EventQueue<Input>,
    input: Input,
    wm: xdg_wm_base::XdgWmBase,
    compositor: wl_compositor::WlCompositor,
    seat: wl_seat::WlSeat,
    shm: wl_shm::WlShm,
    parent: Window,
    conn: Connection,
    owner: Arc<winit::window::Window>,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.input.panel = None;
        if let Some(pointer) = self.input.pointer.take() {
            pointer.release();
        }
        if let Some(keyboard) = self.input.keyboard.take() {
            keyboard.release();
        }
        self.wm.destroy();
        let _ = self.conn.flush();
    }
}

impl Menu {
    pub(crate) fn connect_popup(&mut self, w: &Arc<winit::window::Window>) {
        self.popup = Bridge::new(w);
    }
}
impl Bridge {
    fn new(w: &Arc<winit::window::Window>) -> Option<Self> {
        let RawDisplayHandle::Wayland(raw) = w.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: retain the owning winit window until the foreign connection drops.
        let conn = Connection::from_backend(unsafe {
            Backend::from_foreign_display(raw.display.as_ptr().cast())
        });
        let ptr = w.xdg_toplevel()?;
        // SAFETY: winit supplies a live xdg_toplevel from this display.
        let id = unsafe {
            ObjectId::from_ptr(xdg_toplevel::XdgToplevel::interface(), ptr.as_ptr().cast())
        }
        .ok()?;
        let top = xdg_toplevel::XdgToplevel::from_id(&conn, id).ok()?;
        let parent = Window::from_xdg_toplevel(&top)?;
        let (globals, mut queue) = registry_queue_init::<Input>(&conn).ok()?;
        let q = &queue.handle();
        let wm = globals.bind(q, 1..=1, ()).ok()?;
        let seat = globals.bind(q, 3..=4, ()).ok()?;
        let shm = globals.bind(q, 1..=1, ()).ok()?;
        let compositor = globals.bind(q, 3..=4, ()).ok()?;
        let mut input = Input::default();
        queue.roundtrip(&mut input).ok()?;
        Some(Self {
            conn,
            queue,
            input,
            wm,
            seat,
            shm,
            compositor,
            parent,
            owner: w.clone(),
        })
    }
    pub(super) fn dismiss(mut self) -> Self {
        self.input.panel = None;
        self.input.press = None;
        let _ = self.conn.flush();
        self
    }

    pub fn dispatch(&mut self) {
        // Never reuse a previous right-click serial to grab input.
        self.input.press = None;
        if self.queue.dispatch_pending(&mut self.input).is_err() {
            self.input.panel = None;
        }
    }
    pub fn active(&self) -> bool {
        self.input.panel.is_some()
    }
    pub fn open<'a>(
        &mut self,
        ctx: &Context,
        entries: &[(Entry, &str, &str, bool)],
        choices: impl Fn(Submenu) -> &'a [(Action, &'a str, Option<bool>)],
        bindings: &Bindings,
        pin: Option<Pin>,
    ) -> bool {
        use smithay_client_toolkit::shell::WaylandSurface;
        use xdg_positioner::{Anchor, ConstraintAdjustment as Adjust, Gravity};
        let Some((origin, serial, x, y)) = self.input.press.take() else {
            return false;
        };
        if &origin != self.parent.wl_surface() {
            return false;
        }
        let mut pages = std::collections::HashMap::new();
        let mut root = vec![];
        for &(entry, name, hint, separator) in entries {
            root.push(Item {
                entry,
                name: name.into(),
                hint: hint.into(),
                checked: false,
                separator,
                heading: false,
            });
            if let Entry::Open(sub) = entry {
                let mut rows = vec![Item {
                    entry: Entry::Open(sub),
                    name: format!("‹   {name}"),
                    hint: "Back".into(),
                    checked: false,
                    separator: false,
                    heading: false,
                }];
                for &(action, label, check) in choices(sub) {
                    if matches!(
                        action,
                        Action::SetAppearance {
                            requested: Appearance::Auto,
                            ..
                        }
                    ) {
                        // Disabled rows are skipped by both pointer and keyboard navigation.
                        rows.push(Item {
                            entry: Entry::Disabled,
                            name: "Appearance".into(),
                            hint: String::new(),
                            checked: false,
                            separator: true,
                            heading: true,
                        });
                    }
                    let separator = rows.len() == 1 || action == Action::ToggleHistory;
                    let entry = if action == Action::TogglePin && pin.is_none() {
                        Entry::Disabled
                    } else {
                        Entry::Run(action)
                    };
                    rows.push(Item {
                        entry,
                        name: label.into(),
                        hint: shortcut_hint(bindings, action),
                        checked: check == Some(true),
                        separator,
                        heading: false,
                    });
                }
                pages.insert(sub, rows);
            }
        }
        let height = std::iter::once(&root)
            .chain(pages.values())
            .map(|r| height(r))
            .max()
            .unwrap();
        // Fall back to the scrollable embedded menu on a short display.
        if ctx.input(|i| {
            i.viewport()
                .monitor_size
                .is_some_and(|size| size.x < WIDTH as f32 || size.y < height as f32)
        }) {
            return false;
        }
        let scale = self.owner.scale_factor().ceil().clamp(1., 4.) as i32;
        let q = &self.queue.handle();
        let surface = self.compositor.create_surface(q, ());
        surface.set_buffer_scale(scale);
        let shell = self.wm.get_xdg_surface(&surface, q, ());
        let position = self.wm.create_positioner(q, ());
        position.set_size(WIDTH, height);
        position.set_anchor_rect(x, y, 1, 1);
        position.set_anchor(Anchor::BottomRight);
        position.set_gravity(Gravity::BottomRight);
        position.set_constraint_adjustment(
            Adjust::FlipX | Adjust::FlipY | Adjust::SlideX | Adjust::SlideY,
        );
        let popup = shell.get_popup(Some(self.parent.xdg_surface()), &position, q, ());
        position.destroy();
        popup.grab(&self.seat, serial);
        surface.commit();
        self.input.panel = Some(Panel {
            popup,
            shell,
            surface,
            root,
            pages,
            page: None,
            height,
            scale,
            pin,
            selected: None,
            ready: false,
            dirty: true,
            dark: ctx.global_style().visuals.dark_mode,
            result: None,
        });
        let _ = self.conn.flush();
        ctx.request_repaint();
        true
    }
    pub fn poll(&mut self, ctx: &Context, pin: Option<Pin>) -> Option<Option<Action>> {
        let p = self.input.panel.as_mut()?;
        if p.pin != pin {
            p.pin = None;
            if let Some(rows) = p.pages.get_mut(&Submenu::Options) {
                for row in rows
                    .iter_mut()
                    .filter(|row| matches!(row.entry, Entry::Run(Action::TogglePin)))
                {
                    row.entry = Entry::Disabled;
                    p.dirty = true;
                }
            }
        }
        if p.ready && p.dirty && p.result.is_none() {
            p.dirty = false;
            if let Err(e) = p.paint(&self.shm, &self.queue.handle(), &self.compositor) {
                eprintln!("Popup paint: {e}");
                p.result = Some(None);
            }
        }
        let _ = self.conn.flush();
        if let Some(result) = p.result {
            let result = result.filter(|action| *action != Action::TogglePin || p.pin.is_some());
            self.input.panel = None;
            let _ = self.conn.flush();
            return Some(result);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        None
    }
}
fn height(rows: &[Item]) -> i32 {
    12 + rows
        .iter()
        .map(|r| ROW + GAP * i32::from(r.separator))
        .sum::<i32>()
}
impl Panel {
    fn rows(&self) -> &[Item] {
        self.page.map_or(&self.root, |s| &self.pages[&s])
    }
    fn hover(&mut self, y: i32) {
        let mut top = 6;
        let selected = self.rows().iter().position(|row| {
            if row.separator {
                top += GAP;
            }
            top += ROW;
            (top - ROW..top).contains(&y) && !matches!(row.entry, Entry::Disabled)
        });
        self.dirty |= selected != self.selected;
        self.selected = selected;
    }
    fn choose(&mut self) {
        let Some(i) = self.selected else { return };
        match self.rows()[i].entry {
            Entry::Run(action) => self.result = Some(Some(action)),
            Entry::Open(sub) => {
                self.page = if self.page.is_none() { Some(sub) } else { None };
                self.selected = None;
                self.dirty = true;
            }
            Entry::Disabled => {}
        }
    }
    fn key(&mut self, key: u32) {
        match key {
            // Linux evdev keycodes: Escape, Left, Up/Down, Enter and Right.
            1 if self.page.is_none() => self.result = Some(None),
            1 | 105 => {
                self.page = None;
                self.selected = None;
                self.dirty = true;
            }
            103 | 108 => {
                let n = self.rows().len();
                self.selected = Some(next_enabled(
                    self.selected.unwrap_or(if key == 103 { 0 } else { n - 1 }),
                    if key == 103 {
                        Key::ArrowUp
                    } else {
                        Key::ArrowDown
                    },
                    n,
                    |i| !matches!(self.rows()[i].entry, Entry::Disabled),
                ));
                self.dirty = true;
            }
            28 => self.choose(),
            106 if self.page.is_none()
                && self
                    .selected
                    .is_some_and(|i| matches!(self.root[i].entry, Entry::Open(_))) =>
            {
                self.choose()
            }
            _ => {}
        }
    }
    fn paint(
        &self,
        shm: &wl_shm::WlShm,
        q: &QueueHandle<Input>,
        compositor: &wl_compositor::WlCompositor,
    ) -> std::io::Result<()> {
        let h = height(self.rows());
        let width = WIDTH * self.scale;
        let buffer_height = self.height * self.scale;
        let mut pixels = vec![0u32; (width * buffer_height) as usize];
        let mut top = 6;
        for (i, item) in self.rows().iter().enumerate() {
            let name = CString::new(item.name.as_str()).unwrap();
            let hint = CString::new(item.hint.as_str()).unwrap();
            if item.separator {
                top += GAP;
            }
            let row = PaintRow {
                width: WIDTH,
                height: self.height,
                scale: self.scale,
                page_height: h,
                top,
                row_height: ROW,
                name: name.as_ptr(),
                hint: hint.as_ptr(),
                first: i == 0,
                dark: self.dark,
                selected: self.selected == Some(i),
                disabled: matches!(item.entry, Entry::Disabled),
                arrow: matches!(item.entry, Entry::Open(_)) && self.page.is_none(),
                checked: item.checked,
                separator: item.separator,
                heading: item.heading,
            };
            // SAFETY: both C strings and the scale-adjusted ARGB buffer remain
            // live for the call. The painter never retains their addresses.
            unsafe { pureviewer_paint_row(pixels.as_mut_ptr(), &row) };
            top += ROW;
        }
        let mut file = tempfile::tempfile()?;
        // SAFETY: all pixels are initialized u32, viewed only for this write.
        file.write_all(unsafe {
            std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 4)
        })?;
        let pool = shm.create_pool(file.as_fd(), width * buffer_height * 4, q, ());
        let buf = pool.create_buffer(
            0,
            width,
            buffer_height,
            width * 4,
            wl_shm::Format::Argb8888,
            q,
            (),
        );
        pool.destroy();
        let region = compositor.create_region(q, ());
        region.add(0, 0, WIDTH, h);
        self.surface.set_input_region(Some(&region));
        region.destroy();
        self.surface.attach(Some(&buf), 0, 0);
        self.surface.damage(0, 0, WIDTH, self.height);
        self.surface.commit();
        buf.destroy();
        Ok(())
    }
}
#[repr(C)]
struct PaintRow {
    width: i32,
    height: i32,
    scale: i32,
    page_height: i32,
    top: i32,
    row_height: i32,
    name: *const std::ffi::c_char,
    hint: *const std::ffi::c_char,
    first: bool,
    dark: bool,
    selected: bool,
    disabled: bool,
    arrow: bool,
    checked: bool,
    separator: bool,
    heading: bool,
}
unsafe extern "C" {
    fn pureviewer_paint_row(pixels: *mut u32, row: &PaintRow);
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Input {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
macro_rules! handler {
    ($module:ident, $ty:ident, |$s:ident, $object:ident, $event:ident, $q:ident| $body:block) => {
        impl Dispatch<$module::$ty, ()> for Input {
            fn event($s: &mut Self, $object: &$module::$ty, $event: $module::Event,
                _: &(), _: &Connection, $q: &QueueHandle<Self>) $body
        }
    };
}
handler!(xdg_wm_base, XdgWmBase, |_s, wm, event, _q| {
    if let xdg_wm_base::Event::Ping { serial } = event {
        wm.pong(serial);
    }
});
handler!(xdg_popup, XdgPopup, |s, obj, event, _q| {
    if let Some(p) = &mut s.panel
        && &p.popup == obj
        && matches!(event, xdg_popup::Event::PopupDone)
    {
        p.result = Some(None);
    }
});
handler!(xdg_surface, XdgSurface, |s, obj, event, _q| {
    if let Some(p) = &mut s.panel
        && &p.shell == obj
        && let xdg_surface::Event::Configure { serial } = event
    {
        obj.ack_configure(serial);
        p.ready = true;
        p.dirty = true;
    }
});
handler!(wl_seat, WlSeat, |s, seat, event, q| {
    if let wl_seat::Event::Capabilities {
        capabilities: WEnum::Value(c),
    } = event
    {
        if c.contains(wl_seat::Capability::Pointer) {
            s.pointer.get_or_insert_with(|| seat.get_pointer(q, ()));
        } else if let Some(pointer) = s.pointer.take() {
            pointer.release();
            s.focus = None;
            s.press = None;
        }
        if c.contains(wl_seat::Capability::Keyboard) {
            s.keyboard.get_or_insert_with(|| seat.get_keyboard(q, ()));
        } else if let Some(k) = s.keyboard.take() {
            k.release();
        }
    }
});
handler!(wl_keyboard, WlKeyboard, |s, _obj, event, _q| {
    if let Some(p) = &mut s.panel
        && let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
    {
        p.key(key);
    }
});
handler!(wl_pointer, WlPointer, |s, _obj, event, _q| {
    use wl_pointer::Event::*;
    match event {
        Enter {
            surface,
            surface_x,
            surface_y,
            ..
        } => {
            s.focus = Some(surface);
            s.x = surface_x;
            s.y = surface_y;
        }
        Leave { .. } => {
            s.focus = None;
        }
        Motion {
            surface_x,
            surface_y,
            ..
        } => {
            s.x = surface_x;
            s.y = surface_y;
        }
        Button {
            serial,
            button,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } => {
            if let Some(p) = &mut s.panel {
                if s.focus.as_ref() != Some(&p.surface) {
                    p.result = Some(None);
                } else if button == 0x110 {
                    // Keyboard navigation can leave the pointer over a different row.
                    p.hover(s.y as i32);
                    p.choose();
                }
            } else if button == 0x111
                && let Some(surface) = &s.focus
            {
                s.press = Some((surface.clone(), serial, s.x as i32, s.y as i32));
            }
            return;
        }
        _ => return,
    }
    if let Some(p) = &mut s.panel {
        p.hover(if s.focus.as_ref() == Some(&p.surface) {
            s.y as i32
        } else {
            -1
        });
    }
});
delegate_noop!(Input:ignore wl_compositor::WlCompositor);
delegate_noop!(Input:ignore wl_surface::WlSurface);
delegate_noop!(Input:ignore wl_shm::WlShm);
delegate_noop!(Input:ignore wl_shm_pool::WlShmPool);
delegate_noop!(Input:ignore wl_buffer::WlBuffer);
delegate_noop!(Input:ignore wayland_client::protocol::wl_region::WlRegion);
delegate_noop!(Input:ignore xdg_positioner::XdgPositioner);
