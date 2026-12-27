use crate::menu::classic;
use eframe::egui::{self, Color32, Stroke, Ui, class::HasClasses as _, vec2};

pub(super) fn frame(ctx: &egui::Context) -> egui::Frame {
    let dark = ctx.global_style().visuals.dark_mode;
    egui::Frame::new()
        .fill(Color32::from_gray(if dark { 32 } else { 246 }))
        .stroke((1., Color32::from_gray(if dark { 73 } else { 186 })))
        .corner_radius(11)
        .shadow(ctx.global_style().visuals.window_shadow)
}

// Scope the Settings palette to the modal so changing pages never restyles the viewer.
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
    v.disabled_alpha = 0.78;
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

pub(super) fn primary(title: &str) -> egui::Button<'_> {
    // Use the theme’s selection colors without announcing an action as a toggle.
    egui::Button::new(title).with_class(egui::Button::CLASS_SELECTED)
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
