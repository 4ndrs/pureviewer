use eframe::egui::{self, Color32, RichText, Stroke, Ui, vec2};

const BLUE: Color32 = Color32::from_rgb(7, 94, 128);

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
        style.text_styles.insert(key, crate::menu::classic::font());
    }
    style.spacing.interact_size.y = 30.;
    style.spacing.item_spacing = vec2(7., 4.);
    style.spacing.button_padding = vec2(10., 3.);
    let v = &mut style.visuals;
    let dark = v.dark_mode;
    v.disabled_alpha = 0.82;
    let gray = |a, b| Color32::from_gray(if dark { a } else { b });
    v.widgets.noninteractive.fg_stroke.color = gray(228, 39);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., gray(66, 200));
    v.weak_text_color = Some(gray(179, 87));
    v.extreme_bg_color = gray(20, 255);
    v.hyperlink_color = if dark {
        Color32::from_rgb(156, 218, 255)
    } else {
        Color32::from_rgb(0, 91, 133)
    };
    v.selection.bg_fill = BLUE;
    v.selection.stroke = Stroke::new(1., Color32::WHITE);
    let w = &mut v.widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.weak_bg_fill = gray(80, 210);
        state.bg_fill = state.weak_bg_fill;
        state.fg_stroke.color = gray(228, 39);
        state.corner_radius = 5.into();
        state.bg_stroke = Stroke::NONE;
        state.expansion = 0.;
    }
    w.inactive.weak_bg_fill = gray(57, 225);
    w.active.fg_stroke.color = gray(240, 20);
    w.active.bg_stroke = Stroke::new(2., v.hyperlink_color);
}

pub(super) fn primary(title: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(title).color(Color32::WHITE)).fill(BLUE)
}

// The normal light-theme focus color is too close to the blue selection fill.
pub(super) fn blue_focus(ui: &Ui, response: &egui::Response) {
    if !ui.visuals().dark_mode && response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.shrink(1.),
            4.,
            (2., Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    }
}
