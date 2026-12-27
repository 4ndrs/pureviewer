use eframe::egui::{self, Color32, ThemePreference, Visuals};
use pureviewer::preferences::Appearance;

pub const CHOICES: [(Appearance, &str); 3] = [
    (Appearance::Auto, "Auto"),
    (Appearance::Dark, "Dark"),
    (Appearance::Light, "Light"),
];

pub fn current(ctx: &egui::Context) -> Appearance {
    match ctx.options(|opt| opt.theme_preference) {
        ThemePreference::System => Appearance::Auto,
        ThemePreference::Dark => Appearance::Dark,
        ThemePreference::Light => Appearance::Light,
    }
}

pub fn set_preference(ctx: &egui::Context, appearance: Appearance) {
    let preference = match appearance {
        Appearance::Auto => ThemePreference::System,
        Appearance::Dark => ThemePreference::Dark,
        Appearance::Light => ThemePreference::Light,
    };
    if ctx.options(|opt| opt.theme_preference != preference) {
        ctx.set_theme(preference);
        ctx.request_repaint();
    }
}

pub fn apply_during_frame(ctx: &egui::Context, mode: Appearance) {
    let previous_theme = ctx.theme();
    set_preference(ctx, mode);
    if ctx.theme() != previous_theme {
        // The root Ui and any controls already painted still use the old style.
        ctx.request_discard("appearance changed");
    }
}

pub fn configure(ctx: &egui::Context) {
    ctx.options_mut(|opt| opt.fallback_theme = egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.widgets.noninteractive.fg_stroke.color =
            Color32::from_gray(if v.dark_mode { 215 } else { 48 });
        v.disabled_alpha = 0.78;
        v.hyperlink_color = if v.dark_mode {
            Color32::from_rgb(149, 207, 255)
        } else {
            Color32::from_rgb(0, 76, 141)
        };
        v.error_fg_color = if v.dark_mode {
            Color32::from_rgb(255, 166, 149)
        } else {
            Color32::from_rgb(158, 36, 24)
        };
        v.weak_text_color = Some(Color32::from_gray(if v.dark_mode { 178 } else { 88 }));
    });
}

pub fn overlay(v: &Visuals) -> egui::Frame {
    egui::Frame::new()
        .fill(v.window_fill.gamma_multiply(0.94))
        .stroke(v.window_stroke)
        .corner_radius(6)
}

pub fn notice(painter: &egui::Painter, message: &str) {
    let ctx = painter.ctx();
    let v = &ctx.global_style().visuals;
    let galley = painter.layout_no_wrap(
        message.into(),
        egui::FontId::proportional(14.),
        v.strong_text_color(),
    );
    let rect = egui::Align2::CENTER_TOP.anchor_size(
        ctx.content_rect().center_top() + egui::vec2(0., 10.),
        galley.size(),
    );
    painter.rect_filled(rect.expand(5.), 4., overlay(v).fill);
    painter.galley(rect.min, galley, v.strong_text_color());
}

pub fn dialog(ctx: &egui::Context) -> egui::Frame {
    let v = &ctx.global_style().visuals;
    egui::Frame::new()
        .fill(v.window_fill)
        .stroke(v.window_stroke)
        .corner_radius(12)
}
