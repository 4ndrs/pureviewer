use eframe::egui::{self, Event, Key, MouseWheelUnit, Pos2, Rect, Vec2};

fn fit_scale(image: Vec2, bounds: Vec2) -> f32 {
    (bounds.x / image.x).min(bounds.y / image.y)
}

fn fit(image: [f32; 2], bounds: [f32; 2]) -> [f32; 2] {
    let scale = fit_scale(image.into(), bounds.into()).min(1.);
    image.map(|side| side * scale)
}

pub fn initial_size(image: [f32; 2], pixels_per_point: f32, display: [f32; 2]) -> [f32; 2] {
    let bounds = display.map(|side| side * 0.9);
    let fitted = fit(image.map(|side| side / pixels_per_point), bounds);
    Vec2::from(fitted)
        .max(crate::LOADING_SIZE.into())
        .min(bounds.into())
        .into()
}

#[derive(Default)]
enum Zoom {
    #[default]
    Fit,
    Manual(f32),
}

impl Zoom {
    fn scale(&self, fit: f32) -> f32 {
        match self {
            Self::Fit => fit,
            Self::Manual(scale) => *scale,
        }
    }
}

#[derive(Default)]
pub struct View {
    panning: bool,
    window_drag: Option<egui::Modifiers>,
    pointer: Option<Pos2>,
    zoom: Zoom,
    // Manual magnification is temporary. Only Fit and Actual Size select
    // how the next image opens.
    actual_size_on_navigation: bool,
    raster_edge: Option<f32>,
    // Image center relative to window center, in physical pixels.
    offset: Vec2,
}

impl View {
    pub fn turn(&mut self, turn: crate::rotation::Turn) {
        use crate::rotation::Turn;
        self.offset = match turn {
            Turn::Left => self.offset.rot90(),
            Turn::Right => -self.offset.rot90(),
        };
    }

    pub fn cancel_pan(&mut self) {
        self.panning = false;
    }

    /// Modal controls own button releases but wheel zoom still needs the cursor.
    pub fn suspend_pan(&mut self, cursor: Option<Pos2>) {
        self.cancel_pan();
        self.pointer = cursor;
    }

    #[cfg(target_os = "macos")]
    pub fn zoom_presets(&self) -> (bool, bool) {
        (
            matches!(self.zoom, Zoom::Fit),
            matches!(self.zoom, Zoom::Manual(1.0)),
        )
    }

    pub fn fit_to_window(&mut self) {
        self.actual_size_on_navigation = false;
        self.zoom = Zoom::Fit;
    }

    pub fn actual_size(&mut self) {
        self.actual_size_on_navigation = true;
        self.zoom = Zoom::Manual(1.);
        self.offset = Vec2::ZERO;
    }

    pub fn reset_for_image_change(&mut self) {
        let actual_size = self.actual_size_on_navigation;
        *self = Self::default();
        if actual_size {
            self.actual_size();
        }
    }

    pub fn take_window_drag(&mut self, tiled: bool) -> bool {
        self.window_drag
            .take()
            .is_some_and(|m| !tiled || crate::window::drag_modifier(m))
    }
    pub fn update(&mut self, image: Vec2, window: Rect, dpi: f32, events: &[Event]) -> Rect {
        let viewport = window.size() * dpi;
        let fit_zoom = fit_scale(image, viewport);
        // Only a raster actually shown defines the zoom reference. A gallery
        // round trip can switch between original and reduced in either direction.
        let edge = image.max_elem();
        if let Some(previous) = self.raster_edge.replace(edge)
            && previous != edge
            && let Zoom::Manual(scale) = &mut self.zoom
        {
            *scale *= previous / edge;
        }
        self.constrain(image * self.zoom.scale(fit_zoom), viewport, dpi);
        for event in events {
            let anchor = (self.pointer.unwrap_or(window.center()) - window.center()) * dpi;
            match event {
                Event::Key {
                    key, pressed: true, ..
                } => match key {
                    Key::ArrowUp | Key::Plus => self.magnify(fit_zoom, 1.25, Vec2::ZERO),
                    Key::ArrowDown | Key::Minus => self.magnify(fit_zoom, 0.8, Vec2::ZERO),
                    Key::Num0 => self.fit_to_window(),
                    Key::Num1 => self.actual_size(),
                    _ => {}
                },
                Event::Zoom(factor) => self.magnify(fit_zoom, *factor, anchor),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                } => {
                    self.pointer = Some(*pos);
                    let size = image * self.zoom.scale(fit_zoom);
                    let force_move = crate::window::drag_modifier(*modifiers);
                    let move_window = force_move || self.fits(size, viewport);
                    if *pressed && move_window {
                        self.window_drag = Some(*modifiers);
                    }
                    self.panning = *pressed && !move_window;
                }
                Event::WindowFocused(false) => self.panning = false,
                Event::PointerMoved(pos) => {
                    if self.panning
                        && let Some(last) = self.pointer
                    {
                        self.offset += (*pos - last) * dpi;
                    }
                    self.pointer = Some(*pos);
                }
                Event::PointerGone => self.pointer = None,
                Event::MouseWheel { unit, delta, .. } if delta.y != 0. => {
                    let steps = match unit {
                        MouseWheelUnit::Point => delta.y / 50.,
                        MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,
                    };
                    self.magnify(fit_zoom, 1.25_f32.powf(steps), anchor);
                }
                _ => {}
            }
            self.constrain(image * self.zoom.scale(fit_zoom), viewport, dpi);
        }
        let size = image * self.zoom.scale(fit_zoom);
        Rect::from_center_size(window.center() + self.offset / dpi, size / dpi)
    }

    fn fits(&self, size: Vec2, viewport: Vec2) -> bool {
        !matches!(self.zoom, Zoom::Manual(_)) || (size.x <= viewport.x && size.y <= viewport.y)
    }

    fn constrain(&mut self, size: Vec2, viewport: Vec2, dpi: f32) {
        if self.fits(size, viewport) {
            self.offset = Vec2::ZERO;
        } else {
            // Keep up to 16 points visible along each axis.
            let visible = size.min(viewport).min(Vec2::splat(16. * dpi));
            let limit = (size + viewport) * 0.5 - visible;
            self.offset = self.offset.clamp(-limit, limit);
        }
    }

    fn magnify(&mut self, fit_zoom: f32, factor: f32, anchor: Vec2) {
        let old = self.zoom.scale(fit_zoom);
        // Tiny images can already exceed 64x in fit mode.
        let max_zoom = 64_f32.max(fit_zoom * 2.).max(old);
        let new = (old * factor).clamp(fit_zoom.min(1.) / 64., max_zoom);
        self.offset = anchor + (self.offset - anchor) * (new / old);
        self.zoom = Zoom::Manual(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_fit_keeps_resizing_after_a_reduced_image_replaces_a_preview() {
        let mut view = View::default();
        let original = egui::vec2(768., 384.);
        let reduced = egui::vec2(384., 192.);
        let mut show = |image, width| {
            let window = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, width / 2.));
            view.update(image, window, 1., &[]).size()
        };
        assert_eq!(show(original, 512.), egui::vec2(512., 256.));
        assert_eq!(show(reduced, 512.), egui::vec2(512., 256.));
        assert_eq!(show(reduced, 256.), egui::vec2(256., 128.));
        assert_eq!(show(reduced, 1024.), egui::vec2(1024., 512.));
        assert_eq!(show(original, 1024.), egui::vec2(1024., 512.));
    }

    #[test]
    fn initial_sizing_shrinks_without_enlarging() {
        let image = [800., 400.];
        assert_eq!(fit(image, [400., 600.]), [400., 200.]);
        assert_eq!(fit(image, [600., 100.]), [200., 100.]);
        assert_eq!(fit(image, [1200., 800.]), image);
    }

    #[test]
    fn tiny_images_open_at_a_usable_logical_size() {
        for scale in [1., 2.] {
            for image in [[1., 1.], [3., 2.]] {
                assert_eq!(initial_size(image, scale, [1000., 800.]), [480., 280.]);
            }
        }
    }

    #[test]
    fn minimum_applies_per_axis_within_the_display_limit() {
        for scale in [1., 2.] {
            assert_eq!(initial_size([1., 1.], scale, [400., 300.]), [360., 270.]);
            assert_eq!(
                initial_size([4000., 1.], scale, [1000., 800.]),
                [900., 280.]
            );
            assert_eq!(
                initial_size([1., 4000.], scale, [1000., 800.]),
                [480., 720.]
            );
        }
    }

    #[test]
    fn window_uses_physical_pixels_and_leaves_display_margin() {
        assert_eq!(initial_size([600., 400.], 1., [1000., 800.]), [600., 400.]);
        assert_eq!(initial_size([1200., 800.], 2., [1000., 800.]), [600., 400.]);
        assert_eq!(
            initial_size([4000., 2000.], 2., [1000., 800.]),
            [900., 450.]
        );
    }
}

#[cfg(test)]
mod interaction {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn window() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(400., 300.))
    }

    #[test]
    fn wheel_keeps_the_same_image_point_under_the_cursor() {
        let cursor = pos2(300., 75.);
        let rect = View::default().update(
            vec2(800., 600.),
            window(),
            1.,
            &[
                Event::PointerMoved(cursor),
                Event::MouseWheel {
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0., 1.),
                    modifiers: Default::default(),
                },
            ],
        );
        assert!(rect.width() > 400.);
        assert_eq!(rect.min + rect.size() * vec2(0.75, 0.25), cursor);
    }

    #[test]
    fn pinch_preserves_manual_scale_on_resize_and_recenters_when_it_fits() {
        let mut view = View::default();
        let image = vec2(1600., 1200.);
        let rect = view.update(
            image,
            window(),
            2.,
            &[Event::PointerMoved(pos2(100., 100.)), Event::Zoom(2.)],
        );
        assert_eq!(rect.min, pos2(-100., -100.));
        let larger = Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.));
        let resized = view.update(image, larger, 2., &[]);
        assert_eq!(resized.size(), vec2(800., 600.));
        assert_eq!(resized.center(), larger.center());
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn actual_size_uses_physical_pixels_and_zero_restores_fit() {
        let mut view = View::default();
        let image = vec2(1600., 1200.);
        assert_eq!(
            view.update(image, window(), 2., &[key(Key::Num1)]).size(),
            vec2(800., 600.)
        );
        assert_eq!(view.update(image, window(), 1., &[]).size(), image);
        assert_eq!(
            view.update(image, window(), 1., &[key(Key::Num0)]),
            window()
        );
    }

    #[test]
    fn keyboard_steps_zoom_about_the_center() {
        let image = vec2(800., 600.);
        for (up, down) in [(Key::ArrowUp, Key::ArrowDown), (Key::Plus, Key::Minus)] {
            let mut view = View::default();
            let rect = view.update(image, window(), 1., &[key(up)]);
            assert_eq!(rect.center(), window().center());
            assert!(rect.width() > 400.);
            assert_eq!(view.update(image, window(), 1., &[key(down)]), window());
        }
    }

    #[test]
    fn left_drag_tracks_pointer_then_stops_at_visible_edges() {
        let mut view = View::default();
        let image = vec2(1600., 1200.);
        let button = |pressed| Event::PointerButton {
            pos: pos2(200., 150.),
            button: eframe::egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let rect = view.update(
            image,
            window(),
            2.,
            &[
                key(Key::Num1),
                button(true),
                Event::PointerMoved(pos2(230., 130.)),
            ],
        );
        assert!(!view.take_window_drag(false));
        assert_eq!(rect.center(), pos2(230., 130.));
        let edge = view.update(
            image,
            window(),
            2.,
            &[Event::PointerMoved(pos2(5000., -5000.)), button(false)],
        );
        assert!(edge.intersect(window()).is_positive());
        assert!(edge.left() > 0. && edge.bottom() < 300.);
        assert_eq!(
            view.update(image, window(), 2., &[Event::PointerMoved(Pos2::ZERO)]),
            edge
        );
        assert_eq!(
            view.update(image, window(), 2., &[key(Key::Num0)]),
            window()
        );
    }

    #[test]
    fn fit_clears_pan_before_the_next_zoom_in_the_same_frame() {
        let rect = View::default().update(
            vec2(800., 600.),
            window(),
            1.,
            &[
                Event::PointerMoved(pos2(300., 75.)),
                Event::Zoom(2.),
                key(Key::Num0),
                key(Key::ArrowUp),
            ],
        );
        assert_eq!(rect.center(), window().center());
    }

    fn press(modifiers: egui::Modifiers) -> Event {
        Event::PointerButton {
            pos: window().center(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers,
        }
    }

    #[test]
    fn drag_moves_window_when_manually_zoomed_image_still_fits() {
        let mut view = View::default();
        view.actual_size();
        let image = vec2(200., 120.);
        let rect = view.update(
            image,
            window(),
            2.,
            &[Event::Zoom(2.), press(egui::Modifiers::NONE)],
        );
        assert_eq!(rect.center(), window().center());
        assert!(view.take_window_drag(false));
        assert!(!view.take_window_drag(false));
    }

    #[test]
    fn platform_modifier_drag_moves_window_instead_of_panning_an_overflowing_image() {
        let mut view = View::default();
        let image = vec2(1600., 600.);
        #[cfg(target_os = "macos")]
        let modifier = egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND;
        #[cfg(not(target_os = "macos"))]
        let modifier = egui::Modifiers::ALT;
        let rect = view.update(
            image,
            window(),
            2.,
            &[
                key(Key::Num1),
                press(modifier),
                Event::PointerMoved(pos2(230., 130.)),
            ],
        );
        assert!(view.take_window_drag(true));
        assert_eq!(rect.center(), window().center());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn option_drag_does_not_request_window_movement_when_panning() {
        let mut view = View::default();
        let rect = view.update(
            vec2(1600., 600.),
            window(),
            2.,
            &[
                key(Key::Num1),
                press(egui::Modifiers::ALT),
                Event::PointerMoved(pos2(230., 130.)),
            ],
        );
        assert!(!view.take_window_drag(false));
        assert_eq!(rect.center(), pos2(230., 130.));
    }

    #[test]
    fn default_fit_tracks_resize_until_actual_size_and_zero_restores_fit() {
        let mut view = View::default();
        let image = vec2(200., 100.);
        let actual = Rect::from_center_size(window().center(), vec2(100., 50.));
        let fitted = Rect::from_min_size(pos2(0., 50.), vec2(400., 200.));
        assert_eq!(view.update(image, window(), 2., &[]), fitted);
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(800., 300.));
        assert_eq!(
            view.update(image, wide, 2., &[]),
            Rect::from_min_size(pos2(100., 0.), vec2(600., 300.))
        );
        assert_eq!(view.update(image, window(), 2., &[]), fitted);
        assert_eq!(view.update(image, window(), 2., &[key(Key::Num1)]), actual);
        assert_eq!(view.update(image, wide, 2., &[]).size(), actual.size());
        assert_eq!(view.update(image, window(), 2., &[key(Key::Num0)]), fitted);
    }

    #[test]
    fn zooming_in_from_fit_never_shrinks_a_tiny_image() {
        let mut view = View::default();
        let image = vec2(2., 1.);
        let fitted = view.update(image, window(), 1., &[key(Key::Num0)]);
        let larger = view.update(image, window(), 1., &[key(Key::ArrowUp)]);
        assert!(larger.width() > fitted.width());
    }
}
