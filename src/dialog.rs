use crate::menu::classic;
use eframe::egui::{self, Color32, Stroke, Ui, vec2};

pub(super) const DISABLED_ALPHA: f32 = 0.78;

pub(super) fn frame(ctx: &egui::Context) -> egui::Frame {
    let dark = ctx.global_style().visuals.dark_mode;
    egui::Frame::new()
        .fill(Color32::from_gray(if dark { 32 } else { 246 }))
        .stroke((1., Color32::from_gray(if dark { 73 } else { 186 })))
        .corner_radius(11)
        .shadow(ctx.global_style().visuals.window_shadow)
}

// Scope the palette to the modal so changing pages never restyles the viewer.
pub(super) fn apply(ui: &mut Ui) {
    let style = ui.style_mut();
    for key in [egui::TextStyle::Body, egui::TextStyle::Button] {
        style.text_styles.insert(key, classic::font());
    }
    style.spacing.interact_size.y = 30.;
    style.spacing.item_spacing = vec2(7., 4.);
    style.spacing.button_padding = vec2(10., 3.);
    let v = &mut style.visuals;
    let dark = v.dark_mode;
    let colors = classic::Colors::new(dark);
    v.disabled_alpha = DISABLED_ALPHA;
    v.widgets.noninteractive.fg_stroke.color = colors.text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., colors.line);
    v.weak_text_color = Some(colors.soft);
    v.extreme_bg_color = if dark {
        Color32::from_gray(20)
    } else {
        Color32::WHITE
    };
    v.selection.bg_fill = colors.blue;
    v.selection.stroke = Stroke::new(1., Color32::WHITE);
    let w = &mut v.widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.weak_bg_fill = colors.blue;
        state.bg_fill = colors.blue;
        state.fg_stroke.color = Color32::WHITE;
        state.corner_radius = 5.into();
        state.bg_stroke = Stroke::NONE;
        state.expansion = 0.;
    }
    w.inactive.weak_bg_fill = colors.surface;
    w.inactive.bg_fill = colors.surface;
    w.inactive.fg_stroke.color = colors.text;
    w.inactive.bg_stroke = Stroke::new(1., colors.line);
    w.active.bg_stroke = Stroke::new(2., Color32::WHITE);
}

pub(super) fn switch_accent(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(27, 99, 158)
    } else {
        Color32::from_rgb(18, 97, 170)
    }
}

pub(super) fn animate(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let duration = if crate::placeholder::reduced_motion(ctx) {
        0.
    } else {
        0.15
    };
    ctx.animate_bool_with_time(id, on, duration)
}

pub(super) fn paint_switch(ui: &Ui, id: egui::Id, center: egui::Pos2, value: bool) {
    let id = id.with(ui.ctx().viewport_id());
    let p = ui.painter();
    let track = if value {
        switch_accent(ui)
    } else {
        Color32::from_gray(115)
    };
    p.rect_filled(
        egui::Rect::from_center_size(center, vec2(32., 19.)),
        10.,
        track,
    );
    p.circle_filled(
        center + vec2(13. * animate(ui.ctx(), id, value) - 6.5, 0.),
        7.5,
        Color32::WHITE,
    );
}

pub(super) fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> egui::Response {
    let width = ui.available_width();
    let ink = ui.visuals().text_color();
    let text = ui.painter().layout(
        label.to_owned(),
        classic::font(),
        ink,
        (width - 48.).max(1.),
    );
    let height = (text.size().y + 8.).max(30.);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *value, label)
    });
    let p = ui.painter();
    if response.hovered() {
        p.rect_filled(
            rect,
            5.,
            if ui.visuals().dark_mode {
                Color32::from_white_alpha(37)
            } else {
                Color32::from_black_alpha(23)
            },
        );
    }
    if response.has_focus() {
        p.rect_stroke(
            rect,
            5.,
            (2., ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    p.galley(
        rect.left_center() + vec2(4., -0.5 * text.size().y),
        text,
        ink,
    );
    paint_switch(ui, response.id, rect.right_center() - vec2(20., 0.), *value);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) enum Action {
    Primary,
    Secondary,
    Risk,
    ConfirmDelete,
}

pub(super) struct ActionStyle {
    pub fill: Color32,
    pub ink: Color32,
    border: Stroke,
    focus: Stroke,
}

impl ActionStyle {
    pub(super) fn border(&self, response: &egui::Response) -> Stroke {
        if response.has_focus() {
            self.focus
        } else {
            self.border
        }
    }
}

impl Action {
    pub(super) fn style(self, ui: &Ui, response: Option<&egui::Response>) -> ActionStyle {
        let role = if ui.is_enabled() {
            self
        } else {
            Self::Secondary
        };
        let response = response.filter(|_| ui.is_enabled());
        let pressed = response.is_some_and(egui::Response::is_pointer_button_down_on);
        let over = pressed || response.is_some_and(egui::Response::hovered);
        let dark = ui.visuals().dark_mode;
        let rgb = |dark_color, light_color| {
            let [r, g, b] = if dark { dark_color } else { light_color };
            Color32::from_rgb(r, g, b)
        };
        let palette = classic::Colors::new(dark);
        let warning = rgb([255, 157, 152], [172, 39, 36]);
        let (mut fill, ink, edge) = match (&role, over) {
            (Self::Risk, false) => (Color32::TRANSPARENT, warning, warning),
            (Self::ConfirmDelete, true) => (
                Color32::from_rgb(169, 34, 38),
                Color32::WHITE,
                Color32::WHITE,
            ),
            (Self::Risk, true) | (Self::ConfirmDelete, false) => (
                rgb([191, 52, 53], [189, 48, 45]),
                Color32::WHITE,
                Color32::WHITE,
            ),
            (Self::Primary, true) => (
                rgb([21, 109, 215], [0, 90, 197]),
                Color32::WHITE,
                Color32::WHITE,
            ),
            (Self::Primary, false) => (palette.blue, Color32::WHITE, Color32::WHITE),
            (Self::Secondary, _) => (
                if over {
                    rgb([64, 64, 68], [230, 230, 233])
                } else {
                    palette.surface
                },
                palette.text,
                rgb([130, 195, 255], [0, 95, 190]),
            ),
        };
        if pressed {
            fill = fill.lerp_to_gamma(Color32::BLACK, 0.12);
        }
        let border = if matches!(role, Self::Secondary) {
            Stroke::new(1., palette.line)
        } else {
            Stroke::NONE
        };
        ActionStyle {
            fill,
            ink,
            border,
            focus: Stroke::new(2., edge),
        }
    }

    pub(super) fn button(self, button: egui::Button<'_>) -> impl egui::Widget + '_ {
        move |ui: &mut Ui| {
            // egui styles focus and press alike. Read the same response as Button
            // to keep keyboard focus independent of the pointer treatment.
            let previous = ui.ctx().read_response(ui.next_auto_id());
            let style = self.style(ui, previous.as_ref());
            let original = ui.visuals().widgets.clone();
            let w = &mut ui.visuals_mut().widgets;
            for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                state.weak_bg_fill = style.fill;
                state.fg_stroke.color = style.ink;
                state.bg_stroke = style.border;
            }
            let response = ui.add(button);
            let radius = original.active.corner_radius;
            ui.visuals_mut().widgets = original;
            // Tab can transfer focus when the button registers in this pass.
            if response.has_focus() {
                ui.painter().rect_stroke(
                    response.rect,
                    radius,
                    style.focus,
                    egui::StrokeKind::Inside,
                );
            }
            response
        }
    }
}

// Within a choice group, reserve solid blue for the selected value.
pub(super) fn choices(ui: &mut Ui) {
    let v = ui.visuals_mut();
    let w = &mut v.widgets;
    w.hovered = w.inactive;
    w.active = w.inactive;
    w.hovered.bg_stroke = Stroke::new(1., v.selection.bg_fill);
    w.active.bg_stroke = Stroke::new(2., v.selection.bg_fill);
}

// A blue outline disappears into an already blue selection.
pub(super) fn blue_edge(ui: &Ui, response: &egui::Response) {
    if response.hovered() || response.has_focus() {
        let width = if response.has_focus() { 2. } else { 1. };
        ui.painter().rect_stroke(
            response.rect.shrink(1.),
            4.,
            (width, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
}

pub(super) fn field_edge(ui: &Ui, field: &egui::Response) {
    // TextEdit defaults to the white selection foreground for its focus ring,
    // which disappears on the light input surface.
    let stroke = if field.has_focus() {
        Stroke::new(2., ui.visuals().hyperlink_color)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    ui.painter()
        .rect_stroke(field.rect, 5., stroke, egui::StrokeKind::Inside);
}

pub(super) fn reveal_focus(ui: &Ui) {
    if let Some(control) = ui
        .memory(|m| m.focused())
        .and_then(|id| ui.ctx().read_response(id))
        && control.layer_id == ui.layer_id()
        && control.gained_focus()
        && ui.min_rect().contains(control.rect.center())
    {
        control.scroll_to_me(None);
    }
}

pub(super) fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    egui::Modal::new(id)
        .frame(frame(ctx))
        .backdrop_color(Color32::from_black_alpha(153))
}

pub(super) fn available(viewport: egui::Vec2, short: bool) -> egui::Vec2 {
    let inset = if short || viewport.x < 300. { 10. } else { 26. };
    (viewport - egui::Vec2::splat(inset)).max(vec2(1., 1.))
}

pub(super) fn spacing(width: f32, short: bool, compact: bool) -> (f32, f32) {
    let padding = if short || width < 260. {
        4.
    } else if compact {
        10.
    } else {
        16.
    };
    let bar = if short {
        29.
    } else if compact {
        47.
    } else {
        55.
    };

    (padding, bar)
}

pub(super) fn heading(ui: &mut Ui, title: &str, compact: bool) {
    ui.heading(
        egui::RichText::new(title)
            .size(if compact { 15. } else { 17. })
            .strong()
            .color(ui.visuals().text_color()),
    );
}

pub(super) enum Save {
    Disabled,
    Unchanged,
    Edited,
}

// Lay out the footer from the right. Cancel dismisses the modal.
pub(super) fn save_cancel(actions: &mut Ui, narrow: bool, state: Save) -> bool {
    let button_width = if narrow {
        actions.spacing_mut().button_padding.x = 4.;
        actions.spacing_mut().item_spacing.x = 4.;
        52.
    } else {
        65.
    };
    let role = if matches!(state, Save::Edited) {
        Action::Primary
    } else {
        Action::Secondary
    };
    let button = |label| egui::Button::new(label).min_size(vec2(button_width, 0.));
    let save = actions.add_enabled(
        !matches!(state, Save::Disabled),
        role.button(button("Save")),
    );
    if actions
        .add(Action::Secondary.button(button("Cancel")))
        .clicked()
    {
        actions.close();
    }

    save.clicked()
}
