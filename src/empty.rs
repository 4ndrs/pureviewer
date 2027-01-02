use crate::menu::classic;
use eframe::egui::{self, emath::GuiRounding};
use pureviewer::preferences::{PickerKind, Store};
use std::time::{Duration, Instant};
use std::{
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Poll, Waker},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    File,
    Folder(crate::FolderOptions),
    AddFiles,
    AddFolders(crate::FolderOptions),
}

#[derive(Debug, PartialEq)]
pub enum Choice {
    Open(crate::OpenPaths),
    Add(crate::OpenPaths),
}

impl Action {
    pub fn adds(self) -> bool {
        matches!(self, Self::AddFiles | Self::AddFolders(_))
    }

    fn kind(self) -> PickerKind {
        match self {
            Self::File | Self::AddFiles => PickerKind::File,
            Self::Folder(_) | Self::AddFolders(_) => PickerKind::Folder,
        }
    }

    fn paths(self, paths: Vec<PathBuf>) -> Option<crate::OpenPaths> {
        // rfd can split blank Zenity output into one empty path.
        let mut paths = paths
            .into_iter()
            .filter(|path| !path.as_os_str().is_empty());
        let options = match self {
            Self::File | Self::AddFiles => Default::default(),
            Self::Folder(options) | Self::AddFolders(options) => options,
        };
        Some(
            crate::OpenPaths::new(paths.next()?, paths.collect(), options)
                .for_gallery(matches!(self, Self::Folder(_))),
        )
    }

    pub async fn pick(self, dialog: rfd::AsyncFileDialog) -> Option<Vec<PathBuf>> {
        let selected = match self.kind() {
            PickerKind::File => dialog.pick_files().await,
            PickerKind::Folder => dialog.pick_folders().await,
        };
        selected.map(|files| {
            files
                .into_iter()
                .map(|file| file.path().to_owned())
                .collect()
        })
    }
}

type Dialog = Pin<Box<dyn Future<Output = Option<crate::OpenPaths>> + Send>>;

pub struct PromptBounds {
    pub bottom: f32,
    pub controls: egui::Rect,
}

struct Probe {
    result: std::sync::mpsc::Receiver<Option<PathBuf>>,
    deadline: Instant,
}

impl Probe {
    fn start(path: PathBuf, slot: &Arc<()>) -> Option<Self> {
        // A disconnected share can outlive the timeout. Bound stuck workers
        // to one per picker kind so a bad folder doesn't disable file hints.
        if Arc::strong_count(slot) > 1 {
            return None;
        }
        let guard = slot.clone();
        let (send, result) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let readable = std::fs::read_dir(path.join(".")).is_ok();
                drop(guard);
                let _ = send.send(readable.then_some(path));
            })
            .ok()?;
        Some(Self {
            result,
            deadline: Instant::now() + Duration::from_millis(150),
        })
    }

    fn poll(&self, ctx: &egui::Context) -> Poll<Option<PathBuf>> {
        if Instant::now() >= self.deadline {
            return Poll::Ready(None);
        }
        match self.result.try_recv() {
            Ok(path) => Poll::Ready(path),
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(10));
                Poll::Pending
            }
            Err(_) => Poll::Ready(None),
        }
    }
}

// Linux builds use Wayland exclusively. Keep the focus policy testable on macOS.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
enum PickerFocus {
    #[default]
    Idle,
    Opened(u64),
    Away,
    Returned(f64),
}

#[derive(Default)]
pub struct Picker {
    store: Option<Store>,
    generation: Option<i64>,
    probe: Option<Probe>,
    slots: [Arc<()>; 2],
    pending: Option<Dialog>,
    #[cfg(any(target_os = "linux", test))]
    focus: PickerFocus,
    #[cfg(any(target_os = "linux", test))]
    last_pending_pass: u64,
    retry_until: Option<Instant>,
    write_revision: Option<i64>,
    pub prompt_bounds: Option<PromptBounds>,
    action: Option<Action>,
    superseded_frame: Option<u64>,
}

impl Picker {
    pub fn new(store: Option<Store>) -> Self {
        Self {
            store,
            ..Default::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.pending.is_some() || self.probe.is_some()
    }

    #[cfg(any(target_os = "linux", test))]
    pub fn observe_focus(&mut self, ctx: &egui::Context) {
        if matches!(self.focus, PickerFocus::Idle) || self.action.is_none() {
            return;
        }
        let frame = ctx.cumulative_frame_nr();
        ctx.input(|i| {
            // Focus can leave and return between paints. Events on the
            // launch frame predate the dialog, even on a second pass.
            if !i.focused {
                self.focus = PickerFocus::Away;
            } else if matches!(self.focus, PickerFocus::Away)
                || (!matches!(self.focus, PickerFocus::Opened(n) if n == frame)
                    && i.events.contains(&egui::Event::WindowFocused(false)))
            {
                self.focus = PickerFocus::Returned(i.time);
            }
        });
    }

    #[cfg(any(target_os = "linux", test))]
    pub fn recovery_hint(&self, ctx: &egui::Context) -> Option<&'static str> {
        let PickerFocus::Returned(start) = self.focus else {
            return None;
        };
        // Menus and other overlays can defer polling an already completed dialog.
        if self.last_pending_pass != ctx.cumulative_pass_nr() {
            return None;
        }
        let elapsed = ctx.input(|i| i.focused.then_some(i.time))? - start;
        // The desktop can restore focus just before the portal sends its reply.
        if elapsed < 0.25 {
            ctx.request_repaint_after(Duration::from_secs_f64(0.25 - elapsed));
            return None;
        }
        if elapsed >= 3. {
            return None;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(3. - elapsed));
        Some(match self.action?.kind() {
            PickerKind::File => "Use your window switcher to return to the file picker.",
            PickerKind::Folder => "Use your window switcher to return to the folder picker.",
        })
    }

    // A native sheet may outlive a drop. Drain it before accepting another request.
    pub fn supersede(&mut self, ctx: &egui::Context) {
        self.superseded_frame = Some(ctx.cumulative_frame_nr());
        self.action = None;
        self.probe = None;
    }

    pub fn show<F>(
        &mut self,
        ui: &mut egui::Ui,
        menu: &mut crate::menu::Menu,
        menu_active: bool,
        tiled: bool,
        pick: impl FnOnce((Action, Option<PathBuf>)) -> F,
    ) -> Option<crate::OpenPaths>
    where
        F: Future<Output = Option<Vec<PathBuf>>> + Send + 'static,
    {
        let request = prompt(ui, menu, menu_active, tiled, &mut self.prompt_bounds);
        match self.update(ui.ctx(), request, pick)? {
            Choice::Open(paths) => Some(paths),
            Choice::Add(_) => None,
        }
    }

    pub fn update<F>(
        &mut self,
        ctx: &egui::Context,
        request: Option<Action>,
        pick: impl FnOnce((Action, Option<PathBuf>)) -> F,
    ) -> Option<Choice>
    where
        F: Future<Output = Option<Vec<PathBuf>>> + Send + 'static,
    {
        if !self.is_open()
            && self.superseded_frame != Some(ctx.cumulative_frame_nr())
            && let Some(action) = request.or_else(|| crate::menu::open_shortcut(ctx))
        {
            self.action = Some(action);
            self.generation = None;
            if let Some((generation, directory)) = self
                .store
                .as_ref()
                .and_then(|store| store.picker_location(action.kind()).ok().flatten())
            {
                self.generation = Some(generation);
                let slot = &self.slots[action.kind() as usize];
                self.probe = directory.and_then(|path| Probe::start(path, slot));
                if self.probe.is_some() {
                    ctx.request_repaint();
                    return None;
                }
            }
        }
        if self.pending.is_none() {
            let action = self.action?;
            let directory = match self.probe.as_ref().map(|probe| probe.poll(ctx)) {
                Some(Poll::Pending) => return None,
                // Another window may have cleared or replaced the location
                // while this request waited for a filesystem check.
                Some(Poll::Ready(directory)) => directory.filter(|path| {
                    let current = self.store.as_ref().and_then(|store| store.picker_location(action.kind()).ok().flatten());
                    matches!(current, Some((generation, Some(saved))) if Some(generation) == self.generation && saved == *path)
                }),
                None => None,
            };
            self.probe = None;
            let dialog = pick((action, directory));
            #[cfg(any(target_os = "linux", test))]
            {
                self.focus = if ctx.input(|i| i.focused) {
                    PickerFocus::Opened(ctx.cumulative_frame_nr())
                } else {
                    PickerFocus::Away
                };
            }
            self.retry_until = None;
            self.write_revision = None;
            self.pending = Some(Box::pin(async move { action.paths(dialog.await?) }));
        }
        let pending = self.pending.as_mut()?;
        let waker = Waker::from(Arc::new(crate::window::Repaint::current(ctx)));
        match pending
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
        {
            Poll::Pending => {
                #[cfg(any(target_os = "linux", test))]
                {
                    self.last_pending_pass = ctx.cumulative_pass_nr();
                }
                None
            }
            Poll::Ready(paths) => {
                #[cfg(any(target_os = "linux", test))]
                {
                    self.focus = PickerFocus::Idle;
                }
                self.pending = None;
                let action = self.action.take()?;
                let paths = paths?;
                let directory = match action.kind() {
                    PickerKind::File => paths.first.parent(),
                    PickerKind::Folder => Some(paths.first.as_path()),
                };
                if let (Some(store), Some(generation), Some(directory)) =
                    (&self.store, self.generation, directory)
                    && let Err(error) = store.record_picker_location(
                        action.kind(),
                        generation,
                        directory,
                        &mut self.write_revision,
                    )
                {
                    // A recent-image write can briefly hold the same lock.
                    // Retry next frame without blocking or reordering replies.
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now()
                            < *self
                                .retry_until
                                .get_or_insert_with(|| Instant::now() + Duration::from_millis(150))
                    {
                        self.action = Some(action);
                        self.pending = Some(Box::pin(std::future::ready(Some(paths))));
                        ctx.request_repaint_after(Duration::from_millis(10));
                        return None;
                    }
                    eprintln!("Cannot save picker location: {error}");
                }
                Some(if action.adds() {
                    Choice::Add(paths)
                } else {
                    Choice::Open(paths)
                })
            }
        }
    }
}

pub(crate) const BUTTON_HEIGHT: f32 = 32.;

pub(crate) fn prompt_scale(size: egui::Vec2) -> f32 {
    (size.x / 236.).min(size.y / 112.).min(1.)
}

pub(crate) enum Icon {
    File,
    Folder,
    Saved,
    Restore,
}

impl Icon {
    fn paint(self, painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
        use egui::{Shape, vec2};
        let stroke = (1.35, color);
        let point = |x, y| center + vec2(x, y);
        match self {
            Self::File => {
                painter.add(Shape::closed_line(
                    vec![
                        point(-5., -7.),
                        point(1., -7.),
                        point(5., -3.),
                        point(5., 7.),
                        point(-5., 7.),
                    ],
                    stroke,
                ));
                painter.add(Shape::line(
                    vec![point(1., -7.), point(1., -3.), point(5., -3.)],
                    stroke,
                ));
            }
            Self::Folder => {
                painter.add(Shape::closed_line(
                    vec![
                        point(-7., -5.),
                        point(-2., -5.),
                        point(0., -3.),
                        point(7., -3.),
                        point(7., 5.),
                        point(-7., 5.),
                    ],
                    stroke,
                ));
                painter.line_segment([point(-7., -1.), point(7., -1.)], stroke);
            }
            Self::Saved => {
                for x in [-3.5, 3.5] {
                    for y in [-3.5, 3.5] {
                        painter.rect_stroke(
                            egui::Rect::from_center_size(point(x, y), vec2(5., 5.)),
                            1.,
                            stroke,
                            egui::StrokeKind::Middle,
                        );
                    }
                }
            }
            Self::Restore => {
                painter.circle_stroke(center, 6.5, stroke);
                painter.add(Shape::line(
                    vec![point(0., -4.), center, point(3., 1.)],
                    stroke,
                ));
            }
        }
    }
}

fn action_button(ui: &egui::Ui, rect: egui::Rect, label: &str, icon: Icon) -> egui::Response {
    let response = ui
        .interact(rect, ui.make_persistent_id(label), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let style = crate::dialog::Action::Secondary.style(ui, Some(&response));
    let painter = ui.painter();
    painter.rect(
        rect,
        6.,
        style.fill,
        style.border(&response),
        egui::StrokeKind::Inside,
    );
    let text = style.ink;

    // Keep the normal type size as long as possible. Let the icons go first.
    let mut font = classic::font();
    let mut title = painter.layout_no_wrap(label.into(), font.clone(), text);
    let available = (rect.width() - 6.).max(1.);
    if title.size().x > available || title.size().y > rect.height() {
        font.size *= (available / title.size().x).min(rect.height() / title.size().y);
        title = painter.layout_no_wrap(label.into(), font, text);
    }
    let mut pos = rect.center() - title.size() * 0.5;
    if rect.width() >= title.size().x + 36. && rect.height() >= 22. {
        pos.x += 11.;
        icon.paint(painter, egui::pos2(pos.x - 15., rect.center().y), text);
    }
    painter.galley(pos, title, text);
    response
}

pub(crate) fn reopen_button(
    ui: &mut egui::Ui,
    blocked: bool,
    scale: f32,
    label: &str,
    icon: Icon,
) -> egui::Response {
    if blocked {
        ui.disable();
    }
    let area = ui.available_rect_before_wrap();
    let title =
        ui.painter()
            .layout_no_wrap(label.into(), classic::font(), egui::Color32::PLACEHOLDER);
    // Match the Open row's 22-point icon slot and 12-point padding on each side.
    let width = (title.size().x + 22. + 2. * 12.).min((area.width() - 16.).max(1.));
    let size = egui::vec2(width, BUTTON_HEIGHT * scale);
    let rect = egui::Rect::from_center_size(area.center(), size)
        .round_to_pixels(ui.ctx().pixels_per_point());
    action_button(ui, rect, label, icon)
}

fn prompt(
    ui: &mut egui::Ui,
    menu: &mut crate::menu::Menu,
    menu_active: bool,
    tiled: bool,
    layout: &mut Option<PromptBounds>,
) -> Option<Action> {
    let mut open = None;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let bounds = ui.max_rect();
            if !bounds.is_positive() {
                return;
            }
            // Preserve room beside the prompt for the active tab marker when
            // Recent images leaves only a shallow strip for the whole prompt.
            let width = bounds.width().min(236.).min(2.7 * bounds.height());
            let scale = prompt_scale(bounds.size());
            let center = bounds.center();
            let prompt = egui::Rect::from_center_size(center, egui::vec2(width, 112. * scale));
            let hint = prompt.with_max_y(center.y + 20. * scale);
            let response = ui
                .interact(hint, ui.make_persistent_id("open"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if !menu_active && response.clicked() {
                open = Some(Action::File);
            }
            if !menu_active && ui.rect_contains_pointer(bounds) && !ui.rect_contains_pointer(prompt)
            {
                crate::placeholder::drag_window(ui.ctx(), tiled);
            }
            let painter = ui.painter();
            let muted = if response.hovered() || response.has_focus() {
                ui.visuals().strong_text_color()
            } else {
                ui.visuals().weak_text_color()
            };
            let icon = egui::Rect::from_center_size(
                center - egui::vec2(0., 29.) * scale,
                egui::vec2(40., 31.) * scale,
            );
            let stroke = egui::Stroke::new(1.6 * scale, muted);
            painter.rect_stroke(icon, 4., stroke, egui::StrokeKind::Inside);
            for axis in [egui::Vec2::X, egui::Vec2::Y] {
                painter.line_segment(
                    [
                        icon.center() - axis * 8. * scale,
                        icon.center() + axis * 8. * scale,
                    ],
                    stroke,
                );
            }
            let controls = painter.text(
                center + egui::vec2(0., 4.) * scale,
                egui::Align2::CENTER_CENTER,
                if crate::video::enabled() {
                    "Drop files or folders"
                } else {
                    "Drop images or folders"
                },
                egui::FontId::proportional(
                    (18. * scale)
                        .max(13.)
                        .min(width / 11.)
                        .min(bounds.height() / 5.),
                ),
                ui.visuals().strong_text_color(),
            );
            let density = ui.ctx().pixels_per_point();
            let row = egui::Rect::from_min_size(
                egui::pos2(prompt.left(), center.y + 22. * scale),
                egui::vec2(prompt.width(), BUTTON_HEIGHT * scale),
            )
            .round_to_pixels(density);
            let file = row
                .with_max_x(row.left() + 105. * width / 236.)
                .round_to_pixels(density);
            let folder = row
                .with_min_x(file.right() + 8. * scale)
                .round_to_pixels(density);
            if action_button(ui, file, "Open File", Icon::File).clicked() && !menu_active {
                open = Some(Action::File);
            }
            if action_button(ui, folder, "Open Folder", Icon::Folder).clicked() && !menu_active {
                menu.folder_options(ui.ctx());
            }
            *layout = Some(PromptBounds {
                bottom: bounds.bottom(),
                controls: controls.union(row),
            });
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Depth;
    use crate::test_ui::TestContext;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};
    use std::time::{Duration, Instant};

    #[test]
    fn opening_actions_stay_neutral_and_enter_follows_focus_over_hover() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            let mut menu = crate::menu::Menu::default();
            let mut action = None;
            let mut draw = |events| {
                ctx.test_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(180., 120.))),
                        events,
                        ..Default::default()
                    },
                    |ui| action = prompt(ui, &mut menu, false, false, &mut None),
                )
            };
            let idle = draw(vec![]);
            let center = |label| {
                idle.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(t.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let button = |frame: &crate::test_ui::TestOutput, label| {
                frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect.contains(center(label)) && r.rect.height() <= 32. =>
                        {
                            Some((r.fill, r.stroke.width))
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            for label in ["Open File", "Open Folder"] {
                let hover = draw(vec![Event::PointerMoved(center(label))]);
                let fill = button(&hover, label).0;
                assert_ne!(fill, button(&idle, label).0);
                assert!(fill.r().abs_diff(fill.b()) < 10, "{fill:?}");
                hover.assert_contrast(theme, &[label]);
            }
            // Leave the pointer parked on Open Folder as the keyboard takes over.
            let key = |key| {
                [true, false]
                    .map(|pressed| Event::Key {
                        key,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                        physical_key: None,
                    })
                    .into()
            };
            draw(key(Key::Tab)); // Drop hint
            let file = draw(key(Key::Tab));
            assert!(button(&file, "Open File").1 >= 2.);
            assert!(button(&file, "Open Folder").1 < 2.);
            assert_eq!(button(&file, "Open File").0, button(&idle, "Open File").0);
            draw(key(Key::Enter));
            assert_eq!(action, Some(Action::File));
            assert!(!menu.is_open());
        }
    }

    #[test]
    fn open_buttons_keep_a_single_row_at_retina_and_narrow_sizes() {
        for density in [2., 1.] {
            for size in [vec2(512., 300.), vec2(160., 220.), vec2(320., 64.)] {
                let ctx = egui::Context::default();
                ctx.plugin_or_default::<crate::fonts::Fallback>();
                let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut input = RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let output = ctx.test_ui(input, |ui| {
                    Picker::default().show(ui, &mut Default::default(), false, false, |_| {
                        std::future::ready(None)
                    });
                });
                assert_eq!(output.pixels_per_point, density);
                let buttons: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.rect.top() > screen.center().y => Some(r),
                        _ => None,
                    })
                    .collect();
                let [file, folder] = buttons.as_slice() else {
                    panic!("missing button frames")
                };
                for (button, label) in [(file, "Open File"), (folder, "Open Folder")] {
                    let text = output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                            _ => None,
                        })
                        .unwrap();
                    let font = &text.galley.job.sections[0].format.font_id;
                    assert!(font.size >= 12., "{label} too small at {size:?}: {font:?}");
                    assert_eq!(text.galley.rows.len(), 1, "{label} at {density}x {size:?}");
                    assert!(ctx.fonts_mut(|f| {
                        f.has_glyphs(&text.galley.job.sections[0].format.font_id, label)
                    }));
                    assert!(button.rect.contains_rect(text.visual_bounding_rect()));
                    assert!(
                        (text.pos.y + text.galley.size().y / 2. - button.rect.center().y).abs()
                            <= 1.
                    );
                }
                for button in [file, folder] {
                    assert!(screen.contains_rect(button.rect));
                    assert_eq!(button.rect.y_range(), file.rect.y_range());
                }
                assert_eq!(folder.corner_radius, file.corner_radius);
                if size.x == 512. {
                    assert_eq!(file.rect.size(), vec2(105., 32.));
                    assert_eq!(folder.rect.size(), vec2(123., 32.));
                    assert_eq!(folder.rect.left() - file.rect.right(), 8.);
                }
            }
        }
    }

    #[test]
    fn small_window_shows_both_open_actions_below_the_drop_hint() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let output = ctx.test_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                Picker::default().show(ui, &mut Default::default(), false, false, |_| {
                    std::future::ready(None)
                });
            },
        );
        let label = |name| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let hint = label("Drop images or folders");
        let file = label("Open File");
        let folder = label("Open Folder");
        assert!(file.top() > hint.bottom() && folder.top() > hint.bottom());
        assert!(file.right() < folder.left());
        assert!(screen.contains_rect(file.union(folder)));
    }

    #[test]
    fn narrow_prompt_folder_button_opens_depth_and_escape_returns_to_prompt() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut viewer = crate::ViewerConfig {
            store: None,
            budget: crate::memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(&ctx, egui::ViewportId::ROOT);
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 240.));
        let mut draw = |events| {
            ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| viewer.draw(ui, None),
            )
        };
        let label = |frame: &crate::test_ui::TestOutput, name: &str| {
            frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => Some(t.visual_bounding_rect()),
                _ => None,
            })
        };
        let frame = draw(vec![]);
        let nodes = &frame
            .platform_output
            .accesskit_update
            .as_ref()
            .unwrap()
            .nodes;
        assert!(
            nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Open Folder"))
        );
        assert!(
            !nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Folder options"))
        );
        let pos = label(&frame, "Open Folder").unwrap().center();
        for pressed in [true, false] {
            draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        draw(vec![]);
        let options = draw(vec![]);
        for name in [
            "Include hidden files and folders",
            "Max depth",
            "All subfolders",
            "1",
        ] {
            assert!(screen.contains_rect(label(&options, name).unwrap()));
        }
        draw(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(label(&draw(vec![]), "Max depth").is_none());
        assert!(!viewer.picker.is_open());
    }

    #[test]
    fn tab_reaches_open_folder_and_keyboard_selection_requests_two_levels_down() {
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let mut menu = crate::menu::Menu::default();
        let mut requests = Vec::new();
        for key in [
            None,
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Enter),
            None,
            None,
            Some(Key::Tab),
            Some(Key::Space),
            Some(Key::Space),
            Some(Key::Tab),
            Some(Key::Tab),
            Some(Key::Enter),
        ] {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| Event::Key {
                        key,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                        physical_key: None,
                    })
                })
                .collect();
            ctx.test_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let active = menu.is_open();
                    if let Some(crate::menu::Action::Pick(action)) = menu.show(ui.ctx(), false) {
                        requests.push(action);
                    }
                    picker.show(ui, &mut menu, active, false, |(action, _)| {
                        requests.push(action);
                        std::future::ready(None)
                    });
                },
            );
        }
        assert_eq!(requests, [Action::Folder(Depth::Limited(3).into())]);
    }

    fn shortcut(modifiers: Modifiers) -> Event {
        Event::Key {
            key: Key::O,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn shortcuts_and_file_button_open_directly_while_folder_button_waits_for_options() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let mut picker = Picker::default();
        let mut requests = Vec::new();
        let mut send = |event| {
            let _ = ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: vec![event],
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(
                        picker.show(ui, &mut Default::default(), false, false, |(action, _)| {
                            requests.push(action);
                            std::future::ready(None)
                        }),
                        None
                    );
                },
            );
        };
        send(shortcut(Modifiers::COMMAND));
        let mut release = shortcut(Modifiers::COMMAND);
        if let Event::Key { pressed, .. } = &mut release {
            *pressed = false;
        }
        send(release);
        send(shortcut(Modifiers::COMMAND | Modifiers::SHIFT));
        for pos in [pos2(45., 75.), pos2(135., 75.)] {
            send(Event::PointerMoved(pos));
            for pressed in [true, false] {
                send(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        assert_eq!(
            requests,
            [
                Action::File,
                Action::Folder(Depth::Shallow.into()),
                Action::File,
            ]
        );
    }

    #[test]
    fn cancel_then_click_in_a_small_window_still_opens_the_selection() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(180., 90.));
        let press = |pressed| Event::PointerButton {
            pos: screen.center(),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let shortcut = shortcut(Modifiers::COMMAND);
        let mut picker = Picker::default();
        let mut calls = 0;
        let mut path = None;
        for event in [
            shortcut.clone(),
            shortcut,
            Event::PointerMoved(screen.center()),
            press(true),
            press(false),
        ] {
            let _ = ctx.test_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events: vec![event],
                    ..Default::default()
                },
                |ui| {
                    path = picker.show(ui, &mut Default::default(), false, false, |_| {
                        calls += 1;
                        let mut pending = calls == 1;
                        let selected = calls == 2;
                        std::future::poll_fn(move |cx| {
                            if std::mem::take(&mut pending) {
                                cx.waker().wake_by_ref();
                                return std::task::Poll::Pending;
                            }
                            std::task::Poll::Ready(
                                selected.then(|| vec![PathBuf::from("chosen.png")]),
                            )
                        })
                    });
                },
            );
        }
        assert_eq!(calls, 2);
        assert_eq!(
            path,
            Some(crate::OpenPaths::new(
                "chosen.png".into(),
                vec![],
                Depth::Shallow
            ))
        );
    }

    #[test]
    fn picker_locations_follow_first_confirmed_items_across_launches() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let off = store.read().unwrap().settings();
        store
            .save_settings(
                off,
                pureviewer::preferences::Settings {
                    remember_picker_locations: true,
                    ..off
                },
            )
            .unwrap();
        let files = dir.path().join("files");
        let folder = dir.path().join("folder");
        std::fs::create_dir(&files).unwrap();
        std::fs::create_dir(&folder).unwrap();
        let first = files.join("photo.png");
        std::fs::write(&first, []).unwrap();
        let ctx = egui::Context::default();
        let pick = |action, reply: Option<Vec<PathBuf>>| {
            let mut picker = Picker::new(Some(store.clone()));
            let mut hint = None;
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut request = Some(action);
            while hint.is_none() {
                let _ = ctx.test_pass(Default::default(), |ctx| {
                    picker.update(ctx, request.take(), |(actual, directory)| {
                        assert_eq!(action, actual);
                        hint = Some(directory);
                        std::future::ready(reply.clone())
                    });
                });
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            hint.unwrap()
        };
        assert_eq!(
            pick(
                Action::File,
                Some(vec![first, dir.path().join("other.png")])
            ),
            None
        );
        assert_eq!(
            pick(
                Action::Folder(crate::FolderOptions {
                    depth: Depth::Recursive,
                    include_hidden: true
                }),
                Some(vec![folder.clone(), files.clone()])
            ),
            None
        );
        assert_eq!(pick(Action::AddFiles, None), Some(files.clone()));
        assert_eq!(
            pick(Action::AddFolders(Depth::Recursive.into()), None),
            Some(folder.clone())
        );
        assert_eq!(pick(Action::File, None), Some(files.clone()));
        assert_eq!(
            pick(
                Action::Folder(Depth::Shallow.into()),
                Some(vec![PathBuf::new()])
            ),
            Some(folder.clone())
        );
        assert_eq!(
            pick(Action::Folder(Depth::Limited(2).into()), None),
            Some(folder.clone())
        );
        assert_eq!(pick(Action::File, None), Some(files));
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(pick(Action::Folder(Depth::Shallow.into()), None), None);
    }

    #[test]
    fn clearing_during_a_directory_check_withholds_the_hint_and_rejects_the_reply() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let off = store.read().unwrap().settings();
        let on = store
            .save_settings(
                off,
                pureviewer::preferences::Settings {
                    remember_picker_locations: true,
                    ..off
                },
            )
            .unwrap();
        store
            .record_picker_location(
                PickerKind::Folder,
                on.picker_generation,
                dir.path(),
                &mut None,
            )
            .unwrap();
        let mut picker = Picker::new(Some(store.clone()));
        let ctx = egui::Context::default();
        let _ = ctx.test_pass(Default::default(), |ctx| {
            picker.update(
                ctx,
                Some(Action::Folder(Depth::Shallow.into())),
                |_| -> std::future::Ready<Option<Vec<PathBuf>>> {
                    panic!("dialog opened before directory check")
                },
            );
        });
        store.save_settings(on, off).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while picker.is_open() {
            let _ = ctx.test_pass(Default::default(), |ctx| {
                picker.update(ctx, None, |(_, hint)| {
                    assert!(hint.is_none());
                    std::future::ready(Some(vec![dir.path().to_owned()]))
                });
            });
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(store.picker_location(PickerKind::Folder).unwrap().is_none());
    }

    #[test]
    fn retrying_a_busy_picker_write_preserves_a_newer_choice_of_the_same_kind() {
        for other in [
            None,
            Some(Action::File),
            Some(Action::Folder(Depth::Recursive.into())),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("preferences.toml"));
            let off = store.read().unwrap().settings();
            store
                .save_settings(
                    off,
                    pureviewer::preferences::Settings {
                        remember_picker_locations: true,
                        ..off
                    },
                )
                .unwrap();
            let mut picker = Picker::new(Some(store.clone()));
            let ctx = egui::Context::default();
            let lock = std::fs::File::open(dir.path().join(".preferences.lock")).unwrap();
            lock.lock().unwrap();
            let mut opened = None;
            let _ = ctx.test_pass(Default::default(), |ctx| {
                opened = picker.update(ctx, Some(Action::Folder(Depth::Shallow.into())), |_| {
                    std::future::ready(Some(vec![dir.path().to_owned()]))
                });
            });
            drop(lock);
            let newer = dir.path().join("newer");
            std::fs::create_dir(&newer).unwrap();
            if let Some(action) = other {
                let mut second = Picker::new(Some(store.clone()));
                let _ = ctx.test_pass(Default::default(), |ctx| {
                    let chosen = if action == Action::File {
                        newer.join("photo.png")
                    } else {
                        newer.clone()
                    };
                    assert!(
                        second
                            .update(ctx, Some(action), |_| std::future::ready(Some(vec![
                                chosen
                            ])))
                            .is_some()
                    );
                });
            }
            let _ = ctx.test_pass(Default::default(), |ctx| {
                if opened.is_none() {
                    opened = picker.update(ctx, None, |_| std::future::ready(None));
                }
            });
            assert!(matches!(opened, Some(Choice::Open(paths)) if paths.first == dir.path()));
            assert_eq!(
                store
                    .picker_location(PickerKind::Folder)
                    .unwrap()
                    .unwrap()
                    .1,
                Some(if matches!(other, Some(Action::Folder(_))) {
                    newer
                } else {
                    dir.path().to_owned()
                })
            );
        }
    }

    fn waiting_viewer(
        ctx: &egui::Context,
        store: Option<pureviewer::preferences::Store>,
        request: Action,
    ) -> (crate::Viewer, std::sync::mpsc::Sender<Vec<PathBuf>>) {
        let mut viewer = crate::ViewerConfig {
            store,
            budget: crate::memory::Budget::new(32 << 20),
            prefetch: [0; 2],
            alpha: false,
        }
        .viewer(ctx, egui::ViewportId::ROOT);
        let (send, receive) = std::sync::mpsc::channel();
        let mut receive = Some(receive);
        let _ = ctx.test_pass(Default::default(), |ctx| {
            viewer.picker.update(ctx, Some(request), |_| {
                let receive = receive.take().unwrap();
                std::future::poll_fn(move |_| match receive.try_recv() {
                    Ok(path) => Poll::Ready(Some(path)),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Poll::Ready(None),
                    Err(std::sync::mpsc::TryRecvError::Empty) => Poll::Pending,
                })
            });
        });
        (viewer, send)
    }

    #[test]
    fn picker_hint_handles_focus_round_trip_only_after_launch() {
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let mut frame = |time, request, events| {
            let mut hint = None;
            ctx.test_pass(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    picker.observe_focus(ctx);
                    picker.update(ctx, request, |_| std::future::pending());
                    hint = picker.recovery_hint(ctx);
                },
            );
            hint
        };
        let round_trip = || vec![Event::WindowFocused(false), Event::WindowFocused(true)];
        assert_eq!(frame(1., Some(Action::File), round_trip()), None);
        assert_eq!(frame(1.5, None, vec![]), None);
        assert_eq!(frame(2., None, round_trip()), None);
        assert!(frame(2.5, None, vec![]).is_some());
    }

    #[test]
    fn picker_hint_only_appears_briefly_after_returning_to_the_waiting_viewer() {
        for (theme, action) in [
            (egui::Theme::Light, Action::File),
            (egui::Theme::Dark, Action::AddFiles),
        ] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            let (mut viewer, sender) = waiting_viewer(&ctx, None, action);
            if action.adds() {
                install_file(&mut viewer, std::path::Path::new("tests/images/red.png"));
            }
            viewer.show_file_info = false;
            let mut draw = |time, focused| {
                ctx.test_ui(
                    RawInput {
                        time: Some(time),
                        focused,
                        events: vec![Event::WindowFocused(focused)],
                        ..Default::default()
                    },
                    |ui| viewer.draw(ui, None),
                )
            };
            let hint = "Use your window switcher to return to the file picker.";
            let absent =
                |out: crate::test_ui::TestOutput| {
                    assert!(!out.shapes.iter().any(
                        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == hint)
                    ));
                };
            absent(draw(1., true));
            absent(draw(2., false));
            absent(draw(3., true));
            draw(3.5, true).assert_contrast(theme, &[hint]);
            absent(draw(4., false));
            absent(draw(4.5, true));
            draw(5., true).assert_contrast(theme, &[hint]);
            absent(draw(7.9, true));
            absent(draw(8., false));
            absent(draw(9., true));
            drop(sender);
            absent(draw(9.5, true));
            assert!(!viewer.picker.is_open());
        }
    }

    fn picker_frame(
        ctx: &egui::Context,
        viewer: &mut crate::Viewer,
        time: f64,
        focused: bool,
        events: Vec<Event>,
    ) -> crate::test_ui::TestOutput {
        ctx.test_ui(
            RawInput {
                time: Some(time),
                focused,
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1024., 768.))),
                ..Default::default()
            },
            |ui| viewer.draw(ui, None),
        )
    }

    fn open_picker_context_menu(ctx: &egui::Context, viewer: &mut crate::Viewer) {
        let pos = pos2(200., 100.);
        let secondary = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Modifiers::NONE,
        };
        picker_frame(
            ctx,
            viewer,
            2.05,
            true,
            vec![Event::PointerMoved(pos), secondary(true)],
        );
        picker_frame(ctx, viewer, 2.1, true, vec![secondary(false)]);
        assert!(viewer.menu.is_open());
    }

    fn has_file_hint(out: &crate::test_ui::TestOutput) -> bool {
        let hint = "Use your window switcher to return to the file picker.";
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == hint))
    }

    #[test]
    fn empty_viewer_hides_the_file_picker_hint_during_folder_options() {
        let ctx = egui::Context::default();
        let (mut viewer, _sender) = waiting_viewer(&ctx, None, Action::File);
        picker_frame(&ctx, &mut viewer, 1., false, vec![]);
        picker_frame(&ctx, &mut viewer, 2., true, vec![]);
        open_picker_context_menu(&ctx, &mut viewer);
        let tap = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .into()
        };
        for (time, key) in [
            (2.2, Key::ArrowRight),
            (2.3, Key::ArrowDown),
            (2.4, Key::Enter),
        ] {
            picker_frame(&ctx, &mut viewer, time, true, tap(key));
        }
        picker_frame(&ctx, &mut viewer, 2.5, true, vec![]);
        let options = picker_frame(&ctx, &mut viewer, 2.6, true, vec![]);
        assert!(options.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Choose Folder…")
        ));
        assert!(viewer.picker.is_open());
        assert!(!has_file_hint(&options));
        let dismiss = picker_frame(&ctx, &mut viewer, 2.7, true, tap(Key::Escape));
        assert!(!has_file_hint(&dismiss));
        let resumed = picker_frame(&ctx, &mut viewer, 3., true, vec![]);
        assert!(has_file_hint(&resumed));
    }

    #[test]
    fn picker_hint_restarts_when_a_focus_round_trip_dismisses_the_menu() {
        for (returned, batched) in [(3., true), (6., true), (6., false)] {
            let ctx = egui::Context::default();
            let (mut viewer, _sender) = waiting_viewer(&ctx, None, Action::File);
            install_file(&mut viewer, "tests/images/red.png".as_ref());
            viewer.gallery.visible = true;
            picker_frame(&ctx, &mut viewer, 1., false, vec![]);
            picker_frame(&ctx, &mut viewer, 2., true, vec![]);
            open_picker_context_menu(&ctx, &mut viewer);
            let mut events = vec![Event::WindowFocused(false)];
            if batched {
                events.push(Event::WindowFocused(true));
            }
            let loss = if batched { returned } else { returned - 0.35 };
            let dismissed = picker_frame(&ctx, &mut viewer, loss, batched, events);
            assert!(!viewer.menu.is_open());
            assert!(viewer.picker.is_open());
            assert!(!has_file_hint(&dismissed));
            if !batched {
                picker_frame(
                    &ctx,
                    &mut viewer,
                    returned,
                    true,
                    vec![Event::WindowFocused(true)],
                );
            }
            let mut hint_at = |elapsed| {
                has_file_hint(&picker_frame(
                    &ctx,
                    &mut viewer,
                    returned + elapsed,
                    true,
                    vec![],
                ))
            };
            assert!(!hint_at(0.1), "new return needs a grace period");
            assert!(hint_at(0.5), "new return should show the hint");
            assert!(hint_at(2.9));
            assert!(!hint_at(3.1));
        }
    }

    #[test]
    fn picker_hint_stays_hidden_while_a_context_menu_defers_the_reply() {
        for gallery in [false, true] {
            let ctx = egui::Context::default();
            let (mut viewer, sender) = waiting_viewer(&ctx, None, Action::File);
            install_file(&mut viewer, "tests/images/red.png".as_ref());
            viewer.gallery.visible = gallery;
            let deadline = Instant::now() + Duration::from_secs(3);
            while !gallery && !viewer.loader.showing_image() {
                picker_frame(&ctx, &mut viewer, 0.5, true, vec![]);
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
            picker_frame(&ctx, &mut viewer, 1., false, vec![]);
            picker_frame(&ctx, &mut viewer, 2., true, vec![]);
            open_picker_context_menu(&ctx, &mut viewer);
            if gallery {
                sender.send(vec!["tests/images/red.png".into()]).unwrap();
            }
            drop(sender);
            let out = picker_frame(&ctx, &mut viewer, 2.5, true, vec![]);
            assert!(viewer.picker.is_open());
            assert!(!has_file_hint(&out));
        }
    }

    #[test]
    fn folder_picker_hint_yields_to_notices_and_clears_on_selection() {
        let ctx = egui::Context::default();
        let (mut viewer, sender) =
            waiting_viewer(&ctx, None, Action::AddFolders(Default::default()));
        install_file(&mut viewer, std::path::Path::new("tests/images/red.png"));
        viewer.gallery.visible = true;
        viewer.show_file_info = false;
        viewer.preference_notice = Some((2., "Cannot save appearance."));
        let mut draw = |time, focused| {
            ctx.test_ui(
                RawInput {
                    time: Some(time),
                    focused,
                    ..Default::default()
                },
                |ui| viewer.draw(ui, None),
            )
        };
        let hint = "Use your window switcher to return to the folder picker.";
        let has_hint = |out: &crate::test_ui::TestOutput| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == hint))
        };
        draw(0.5, false);
        draw(1., true);
        assert!(!has_hint(&draw(1.5, true)));
        assert!(has_hint(&draw(2.5, true)));
        let dir = tempfile::tempdir().unwrap();
        sender.send(vec![dir.path().to_owned()]).unwrap();
        assert!(!has_hint(&draw(3., true)));
        assert!(!viewer.picker.is_open());
    }

    #[test]
    fn picker_hint_fits_above_open_and_decode_errors_or_yields_in_short_windows() {
        for decode in [false, true] {
            let ctx = egui::Context::default();
            let (mut viewer, _sender) = waiting_viewer(&ctx, None, Action::File);
            let dir = tempfile::tempdir().unwrap();
            let name = if decode {
                install_file(&mut viewer, "tests/images/corrupt.png".as_ref());
                "corrupt.png"
            } else {
                viewer.session = crate::session::Session::open(dir.path().into()).map(Some);
                dir.path().file_name().unwrap().to_str().unwrap()
            };
            viewer.show_file_info = decode;
            let mut draw = |time, focused, height| {
                ctx.test_ui(
                    RawInput {
                        time: Some(time),
                        focused,
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(640., height),
                        )),
                        ..Default::default()
                    },
                    |ui| viewer.draw(ui, None),
                )
            };
            let text = |out: &crate::test_ui::TestOutput, label: &str| {
                out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
            };
            let deadline = Instant::now() + Duration::from_secs(3);
            while text(&draw(1., false, 480.), name).is_none() {
                assert!(Instant::now() < deadline, "missing error for {name}");
                std::thread::sleep(Duration::from_millis(2));
            }
            draw(2., true, 480.);
            let hint = "Use your window switcher to return to the file picker.";
            let tall = draw(2.5, true, 480.);
            let bounds = text(&tall, hint).expect("room above the error");
            assert!(bounds.bottom() < text(&tall, name).unwrap().top());
            let short = draw(3., true, 160.);
            assert!(text(&short, name).is_some());
            assert!(text(&short, hint).is_none());
        }
    }

    fn install_file(viewer: &mut crate::Viewer, path: &std::path::Path) {
        viewer
            .opening
            .remember_inputs(crate::OpenPaths::new(path.into(), vec![], Depth::Shallow));
        viewer.session = Ok(Some(crate::session::Session::single_file(path.into())));
    }

    #[test]
    fn add_picker_keeps_the_current_image_and_appends_every_chosen_file() {
        let dir = tempfile::tempdir().unwrap();
        let [original, first, second] = ["original.png", "z.png", "a.png"].map(|name| {
            let path = dir.path().join(name);
            std::fs::copy("tests/images/red.png", &path).unwrap();
            path
        });
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::AddFiles);
        install_file(&mut viewer, &original);
        selection.send(vec![first.clone(), second.clone()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert_eq!(session.current(), original);
        assert_eq!(session.len(), 3);
        assert_eq!(session.image(1), first);
        assert_eq!(session.image(2), second);
        assert!(!viewer.gallery.visible);
    }

    #[test]
    fn add_folders_keeps_gallery_and_applies_options_to_all_chosen_folders() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.png");
        std::fs::copy("tests/images/red.png", &original).unwrap();
        let folders = ["z", "a"].map(|name| dir.path().join(name));
        for root in &folders {
            std::fs::create_dir_all(root.join(".hidden/deep")).unwrap();
            std::fs::copy(&original, root.join(".hidden/included.png")).unwrap();
            std::fs::copy(&original, root.join(".hidden/deep/excluded.png")).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(
            &ctx,
            None,
            Action::AddFolders(crate::FolderOptions {
                depth: Depth::Limited(2),
                include_hidden: true,
            }),
        );
        install_file(&mut viewer, &original);
        viewer.gallery.visible = true;
        selection.send(folders.to_vec()).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.current(), original);
        assert_eq!(session.len(), 3);
        assert_eq!(session.image(1), folders[0].join(".hidden/included.png"));
        assert_eq!(session.image(2), folders[1].join(".hidden/included.png"));
    }

    #[test]
    fn picked_folders_share_one_gallery_and_depth_in_picker_order() {
        let dir = tempfile::tempdir().unwrap();
        let roots = ["z", "a"].map(|name| dir.path().join(name));
        for root in &roots {
            std::fs::create_dir_all(root.join("b/c/d/e")).unwrap();
            for level in ["", "b", "b/c", "b/c/d", "b/c/d/e"] {
                std::fs::write(root.join(level).join("photo.png"), []).unwrap();
            }
        }
        for (depth, count) in [
            (Depth::Shallow, 1),
            (Depth::Limited(2), 2),
            (Depth::Limited(3), 3),
            (Depth::Limited(4), 4),
            (Depth::Recursive, 5),
        ] {
            let ctx = egui::Context::default();
            let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
            store.set_directory_sort(crate::Sort::Name).unwrap();
            let (mut viewer, selection) =
                waiting_viewer(&ctx, Some(store), Action::Folder(depth.into()));
            if count > 1 {
                viewer.session = Ok(Some(crate::session::Session::single_file(
                    "original.png".into(),
                )));
            }
            selection.send(roots.to_vec()).unwrap();
            finish_opening(&ctx, &mut viewer);
            let session = opened_session(&viewer);
            assert!(viewer.gallery.visible);
            assert_eq!(session.sort(), crate::Sort::Original);
            assert_eq!(session.len(), count * 2);
            for (i, root) in roots.iter().enumerate() {
                assert!(
                    (0..count).all(|offset| session.image(i * count + offset).starts_with(root))
                );
            }
        }
    }

    #[test]
    fn chosen_folder_opens_a_shallow_gallery_in_the_saved_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.set_directory_sort(crate::Sort::Name).unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        for path in ["10.png", "2.png", "nested/1.png"] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, Some(store), Action::Folder(Depth::Shallow.into()));
        selection.send(vec![dir.path().into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 2);
        assert_eq!(session.image(0), dir.path().join("2.png"));
        assert_eq!(session.image(1), dir.path().join("10.png"));
    }

    #[test]
    fn recursive_picker_replaces_the_collection_with_a_sorted_nested_gallery() {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.set_directory_sort(crate::Sort::Name).unwrap();
        std::fs::create_dir_all(dir.path().join("nested/deep")).unwrap();
        for path in ["10.png", "nested/deep/2.png", "nested/.hidden.png"] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        for n in 11..=512 {
            std::fs::write(dir.path().join(format!("nested/{n}.png")), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, Some(store), Action::Folder(Depth::Recursive.into()));
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        selection.send(vec![dir.path().into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.sort(), crate::Sort::Name);
        assert_eq!(session.len(), 504);
        assert_eq!(session.image(0), dir.path().join("nested/deep/2.png"));
        assert_eq!(session.image(1), dir.path().join("10.png"));
    }

    #[test]
    fn one_level_down_replaces_the_collection_and_stops_before_grandchildren() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("child/grandchild")).unwrap();
        for path in [
            "root.png",
            "child/included.png",
            "child/grandchild/excluded.png",
        ] {
            std::fs::write(dir.path().join(path), []).unwrap();
        }
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, None, Action::Folder(Depth::Limited(2).into()));
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        selection.send(vec![dir.path().into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        let session = opened_session(&viewer);
        assert!(viewer.gallery.visible);
        assert_eq!(session.len(), 2);
        assert!((0..2).any(|i| session.image(i) == dir.path().join("child/included.png")));
    }

    fn opened_session(viewer: &crate::Viewer) -> &crate::session::Session {
        viewer.session.as_ref().unwrap().as_ref().unwrap()
    }

    fn finish_opening(ctx: &egui::Context, viewer: &mut crate::Viewer) {
        let mut frame = eframe::Frame::_new_kittest();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
            if let Some(session) = viewer.session.as_ref().unwrap()
                && viewer.opening.started_at().is_none()
                && !session.extending()
            {
                return;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn dropping_a_file_discards_a_late_picker_result() {
        for request in [
            Action::AddFiles,
            Action::AddFolders(Depth::Recursive.into()),
            Action::Folder(Depth::Shallow.into()),
            Action::Folder(Depth::Recursive.into()),
            Action::Folder(Depth::Limited(3).into()),
        ] {
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(dir.path().join("preferences.toml"));
            let off = store.read().unwrap().settings();
            let on = store
                .save_settings(
                    off,
                    pureviewer::preferences::Settings {
                        remember_picker_locations: true,
                        ..off
                    },
                )
                .unwrap();
            let (mut viewer, selection) = waiting_viewer(&ctx, Some(store.clone()), request);
            let dropped = dir.path().join("newer.png");
            let _ = ctx.test_ui(
                RawInput {
                    dropped_files: vec![crate::session::dropped(dropped.clone())],
                    ..Default::default()
                },
                |ui| viewer.draw(ui, None),
            );
            assert!(
                viewer.picker.is_open(),
                "a second dialog must wait until the first closes"
            );
            selection
                .send(vec![
                    dir.path().to_owned(),
                    dir.path().join("another-folder"),
                ])
                .unwrap();
            finish_opening(&ctx, &mut viewer);
            assert_eq!(opened_session(&viewer).current(), dropped);
            let mut frame = eframe::Frame::_new_kittest();
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
            assert_eq!(opened_session(&viewer).current(), dropped);
            for kind in [PickerKind::File, PickerKind::Folder] {
                assert_eq!(
                    store.picker_location(kind).unwrap(),
                    Some((on.picker_generation, None))
                );
            }
        }
    }

    #[test]
    fn switching_tabs_discards_a_late_add_reply() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::AddFiles);
        let original = std::path::Path::new("tests/images/red.png");
        let next = std::path::Path::new("tests/images/corners-rotate.png");
        install_file(&mut viewer, original);
        ctx.test_pass(Default::default(), |ctx| {
            viewer.apply_tab_command(ctx, crate::tabs::Command::New);
        });
        assert!(viewer.empty_prompt());
        install_file(&mut viewer, next);
        selection.send(vec![original.into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert!(!viewer.picker.is_open());
        assert_eq!(opened_session(&viewer).current(), next);
        assert_eq!(opened_session(&viewer).len(), 1);
    }

    #[test]
    fn new_tab_shortcut_preserves_the_pending_selection() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        let mut new_tab = shortcut(Modifiers::COMMAND);
        if let Event::Key { key, .. } = &mut new_tab {
            *key = Key::T;
        }
        ctx.test_ui(
            RawInput {
                events: vec![new_tab],
                ..Default::default()
            },
            |ui| viewer.draw(ui, None),
        );
        selection
            .send(vec!["late.png".into(), "later.png".into()])
            .unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(opened_session(&viewer).len(), 2);
        assert_eq!(opened_session(&viewer).current(), PathBuf::from("late.png"));
    }

    #[test]
    fn closing_the_window_discards_a_recursive_picker_reply() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) =
            waiting_viewer(&ctx, None, Action::Folder(Depth::Recursive.into()));
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        selection
            .send(vec!["late-folder".into(), "another-folder".into()])
            .unwrap();
        let _ = ctx.test_ui(input, |ui| viewer.draw(ui, None));
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("original.png")
        );
    }

    #[test]
    fn a_drop_or_close_supersedes_even_a_shortcut_in_the_same_frame() {
        let ctx = egui::Context::default();
        let mut picker = Picker::default();
        let _ = ctx.test_pass(
            RawInput {
                events: vec![shortcut(Modifiers::COMMAND)],
                ..Default::default()
            },
            |ctx| {
                picker.supersede(ctx);
                let choice = picker.update(ctx, None, |_| {
                    std::future::ready(Some(vec!["late.png".into(), "later.png".into()]))
                });
                assert_eq!(choice, None);
            },
        );
    }

    #[test]
    fn collection_shortcuts_request_once_and_respect_text_focus() {
        for (modifiers, expected) in [
            (Modifiers::COMMAND, Action::File),
            (
                Modifiers::COMMAND | Modifiers::SHIFT,
                Action::Folder(Depth::Shallow.into()),
            ),
        ] {
            let ctx = egui::Context::default();
            let mut picker = Picker::default();
            let mut requests = Vec::new();
            let mut release = shortcut(modifiers);
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            for focused in [true, false, false] {
                let _ = ctx.test_pass(
                    RawInput {
                        events: if focused {
                            vec![shortcut(modifiers), release.clone()]
                        } else {
                            vec![shortcut(modifiers)]
                        },
                        ..Default::default()
                    },
                    |ctx| {
                        let field = egui::Id::unique("text");
                        ctx.memory_mut(|m| {
                            if focused {
                                m.request_focus(field)
                            } else {
                                m.surrender_focus(field)
                            }
                        });
                        assert_eq!(
                            picker.update(ctx, None, |(action, _)| {
                                requests.push(action);
                                std::future::ready(None)
                            }),
                            None
                        );
                    },
                );
                assert_eq!(requests.len(), usize::from(!focused));
            }
            assert_eq!(requests, [expected]);
        }
    }

    #[test]
    fn cancelled_or_empty_replies_keep_the_gallery_and_its_current_image() {
        for (request, reply) in [
            (Action::AddFiles, None),
            (Action::AddFolders(Depth::Recursive.into()), None),
            (Action::AddFiles, Some(vec![PathBuf::new()])),
            (Action::File, None),
            (Action::File, Some(vec![])),
            (Action::File, Some(vec![PathBuf::new()])),
            (Action::Folder(Depth::Shallow.into()), None),
            (Action::Folder(Depth::Recursive.into()), None),
            (Action::Folder(Depth::Limited(3).into()), None),
            (Action::Folder(Depth::Limited(4).into()), Some(vec![])),
            (
                Action::Folder(Depth::Shallow.into()),
                Some(vec![PathBuf::new()]),
            ),
        ] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, request);
            install_file(&mut viewer, std::path::Path::new("original.png"));
            viewer.gallery.visible = true;
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
            assert!(viewer.gallery.visible);
            if let Some(paths) = reply {
                selection.send(paths).unwrap();
            }
            drop(selection);
            let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, None));
            assert!(!viewer.picker.is_open());
            assert!(viewer.gallery.visible);
            assert_eq!(
                opened_session(&viewer).current(),
                std::path::Path::new("original.png")
            );
        }
    }

    #[test]
    fn a_picker_can_replace_an_empty_folder_error() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        let dir = tempfile::tempdir().unwrap();
        viewer.session = crate::session::Session::open(dir.path().into()).map(Some);
        assert!(viewer.session.is_err());
        selection.send(vec!["chosen.png".into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("chosen.png")
        );
    }

    #[test]
    fn choosing_a_file_replaces_the_gallery_in_the_same_window() {
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        viewer.session = Ok(Some(crate::session::Session::single_file(
            "original.png".into(),
        )));
        viewer.gallery.visible = true;
        selection.send(vec!["chosen.png".into()]).unwrap();
        finish_opening(&ctx, &mut viewer);
        assert_eq!(
            opened_session(&viewer).current(),
            std::path::Path::new("chosen.png")
        );
        assert!(!viewer.gallery.visible);
    }

    #[test]
    fn picked_files_open_in_image_view_and_navigate_in_returned_order() {
        for loaded in [false, true] {
            let ctx = egui::Context::default();
            let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
            if loaded {
                viewer.session = Ok(Some(crate::session::Session::single_file(
                    "original.png".into(),
                )));
                viewer.gallery.visible = true;
            }
            selection
                .send(vec!["z.png".into(), "a.png".into(), "b.png".into()])
                .unwrap();
            finish_opening(&ctx, &mut viewer);
            assert!(!viewer.gallery.visible);
            assert_eq!(opened_session(&viewer).len(), 3);
            assert_eq!(
                opened_session(&viewer).current(),
                std::path::Path::new("z.png")
            );
            for next in ["a.png", "b.png"] {
                let input = RawInput {
                    events: vec![Event::Key {
                        key: Key::ArrowRight,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                ctx.test_ui(input, |ui| viewer.draw(ui, None));
                assert_eq!(
                    opened_session(&viewer).current(),
                    std::path::Path::new(next)
                );
            }
        }
    }

    #[test]
    fn chosen_file_opens_without_its_neighbors() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("chosen.png");
        std::fs::write(&image, []).unwrap();
        std::fs::write(dir.path().join("neighbor.png"), []).unwrap();
        let ctx = egui::Context::default();
        let (mut viewer, selection) = waiting_viewer(&ctx, None, Action::File);
        selection.send(vec![image.clone()]).unwrap();
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.test_ui(Default::default(), |ui| viewer.draw(ui, Some(&mut frame)));
        let session = opened_session(&viewer);
        assert!(!viewer.gallery.visible);
        assert_eq!(session.current(), image);
        assert_eq!(session.len(), 1);
    }
}
