use super::*;

fn accent(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(27, 99, 158)
    } else {
        Color32::from_rgb(18, 97, 170)
    }
}

fn fill(ui: &egui::Ui, response: &egui::Response, selected: bool) -> Color32 {
    if selected {
        accent(ui)
    } else if ui.visuals().dark_mode {
        Color32::from_white_alpha(if response.hovered() { 37 } else { 20 })
    } else {
        Color32::from_black_alpha(if response.hovered() { 23 } else { 14 })
    }
}

fn sliders(ui: &egui::Ui, button: &egui::Response, open: bool, count: usize) {
    let rect = button.rect;
    let active = open || count != 0;
    let ink = if active {
        Color32::WHITE
    } else {
        ui.visuals().strong_text_color()
    };
    let p = ui.painter();
    p.rect_filled(rect, 10., fill(ui, button, active));
    let stroke = Stroke::new(1.5, ink);
    for sign in [-1., 1.] {
        let knob = rect.center() + vec2(3., 4.) * sign;
        p.hline(rect.left() + 10. ..=knob.x - 2., knob.y, stroke);
        p.hline(knob.x + 2. ..=rect.right() - 10., knob.y, stroke);
        p.circle_stroke(knob, 2., stroke);
    }
    if !open && count != 0 {
        let badge = rect.right_top() + vec2(-4., 4.);
        p.circle(
            badge,
            if count > 9 { 10. } else { 8. },
            Color32::from_rgb(203, 231, 255),
            (1., Color32::from_rgb(29, 94, 154)),
        );
        p.text(
            badge,
            Align2::CENTER_CENTER,
            count.to_string(),
            FontId::proportional(11.),
            Color32::from_rgb(9, 27, 43),
        );
    }
}

fn animate(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let duration = if crate::placeholder::reduced_motion(ctx) {
        0.
    } else {
        0.15
    };
    ctx.animate_bool_with_time(id, on, duration)
}

fn switch(ui: &mut egui::Ui, height: f32, label: &str, value: &mut bool) -> egui::Response {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    let response = control(ui, rect, label, Some(*value));
    if response.clicked() {
        *value = !*value;
    }
    let p = ui.painter();
    if response.hovered() {
        p.rect_filled(rect, 9., fill(ui, &response, false));
    }
    let text = ui.visuals().strong_text_color();
    let muted = ui.visuals().text_color();
    let compact = rect.width() < 184.;
    if !compact {
        let icon = rect.left_center() + vec2(17., 0.);
        if label == "Path" {
            let path = [
                (-6., -5.),
                (-1., -5.),
                (1., -3.),
                (6., -3.),
                (6., 5.),
                (-6., 5.),
            ];
            p.add(egui::Shape::closed_line(
                path.into_iter().map(|(x, y)| icon + vec2(x, y)).collect(),
                (1.3, muted),
            ));
            p.hline(icon.x - 6. ..=icon.x + 5., icon.y - 2., (1., muted));
        } else {
            p.text(
                icon,
                Align2::CENTER_CENTER,
                "Aa",
                FontId::proportional(14.),
                muted,
            );
        }
    }
    p.text(
        rect.left_center() + vec2(if compact { 4. } else { 35. }, 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(if compact { 13. } else { 14. }),
        text,
    );
    let center = rect.right_center() - vec2(if compact { 20. } else { 24. }, 0.);
    let track = if *value {
        accent(ui)
    } else {
        Color32::from_gray(115)
    };
    p.rect_filled(Rect::from_center_size(center, vec2(32., 19.)), 10., track);
    p.circle_filled(
        center + vec2(13. * animate(ui.ctx(), response.id, *value) - 6.5, 0.),
        7.5,
        Color32::WHITE,
    );
    response
}

fn types(ui: &mut egui::Ui, short: bool, selected: &mut Vec<FileType>) -> bool {
    let width = ui.available_width();
    let (summary, _) = ui.allocate_exact_size(
        vec2(width, if short { 30. } else { 41. }),
        egui::Sense::hover(),
    );
    let p = ui.painter();
    let font = FontId::proportional(12.);
    p.hline(
        summary.x_range().shrink(4.),
        summary.top() + if short { 3. } else { 6. },
        ui.visuals().window_stroke,
    );
    p.text(
        summary.left_center() + vec2(7., 3.),
        Align2::LEFT_CENTER,
        "Type",
        font.clone(),
        ui.visuals().text_color(),
    );
    let mut changed = false;
    let mut focus_first = false;
    if selected.iter().any(FileType::available) {
        let rect = Rect::from_center_size(summary.right_center() + vec2(-36., 3.), vec2(70., 20.));
        let clear = control(ui, rect, "Clear types", None);
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Clear types",
            font.clone(),
            ui.visuals().hyperlink_color,
        );
        if clear.clicked() {
            selected.retain(|kind| !kind.available());
            changed = true;
            focus_first = !clear.clicked_by(egui::PointerButton::Primary);
        }
    }
    let cols = if width >= 200. {
        3
    } else if width >= 116. {
        2
    } else {
        1
    };
    let height = if short { 24. } else { 29. };
    let cell = vec2((width + 4.) / cols as f32 - 4., height);
    let options = TYPES.into_iter().filter(|(kind, _)| kind.available());
    let rows = options.clone().count().div_ceil(cols);
    let (grid, _) = ui.allocate_exact_size(
        vec2(width, rows as f32 * (height + 4.) - 4.),
        egui::Sense::hover(),
    );
    for (i, (kind, label)) in options.enumerate() {
        let at = vec2((i % cols) as f32, (i / cols) as f32) * (cell + Vec2::splat(4.));
        let rect = Rect::from_min_size(grid.min + at, cell);
        let mut on = selected.contains(&kind);
        let button = control(ui, rect, label, Some(on));
        if i == 0 && focus_first {
            button.request_focus();
            button.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
        }
        if button.clicked() {
            if on {
                selected.retain(|t| *t != kind);
            } else {
                selected.push(kind);
            }
            on = !on;
            changed = true;
        }
        let p = ui.painter();
        p.rect_filled(rect, 8., fill(ui, &button, on));
        let mut center = rect.center();
        if on {
            let start = rect.left_center() + vec2(7., 0.);
            p.add(egui::Shape::line(
                vec![start, start + vec2(3., 3.), start + vec2(8., -3.)],
                (1.5, Color32::WHITE),
            ));
            center.x += 7.;
        }
        p.text(
            center,
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            if on {
                Color32::WHITE
            } else {
                ui.visuals().strong_text_color()
            },
        );
    }
    changed
}

impl Bar {
    pub(super) fn controls(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let button = control(ui, rect, "Filters", None);
        let window = ui.ctx().content_rect();
        let short = window.height() < 300.;
        let panel = surface(ui.visuals())
            .corner_radius(17)
            .inner_margin(if short { 7 } else { 9 });
        let width = (window.width() - 16.).clamp(1., 244.);
        let height = (window.bottom() - rect.bottom() - 20. - panel.total_margin().sum().y).max(1.);
        let id = panel_id(ui.ctx());
        let was_open = egui::Popup::is_id_open(ui.ctx(), id);
        let visible = was_open != button.clicked();
        if was_open && !visible {
            egui::Popup::close_id(ui.ctx(), id);
        }
        let progress = animate(ui.ctx(), id, visible);
        let popup = egui::Popup::from_response(&button)
            .id(id)
            .anchor(rect.expand2(vec2(8., 6.)))
            .align(egui::RectAlign::BOTTOM_END)
            .align_alternatives(&[])
            .accessible_name("Search filters")
            .gap(1. + 5. * egui::emath::easing::quadratic_out(progress))
            .frame(egui::Frame::NONE)
            .width(width)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let popup = if visible {
            // The previous panel can still be fading. Treat the new click as
            // an open even if that panel's area was visible one frame ago.
            popup.open_memory(button.clicked().then_some(egui::SetOpenCommand::Bool(true)))
        } else {
            popup.open(progress > 0.).interactable(false)
        };
        let panel_response = popup.show(|ui| {
            if !visible {
                ui.disable();
            }
            ui.set_opacity(progress);
            panel.show(ui, |ui| {
                ui.set_width((width - panel.total_margin().sum().x).max(1.));
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mut scroll = egui::ScrollArea::vertical()
                    .min_scrolled_height(1.)
                    .max_height(height);
                if button.clicked() {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    let row = if short { 28. } else { 34. };
                    let path = switch(ui, row, "Path", &mut self.filter.path);
                    self.dirty |= path.clicked();
                    if button.clicked() && !button.clicked_by(egui::PointerButton::Primary) {
                        path.request_focus();
                    }
                    self.dirty |= switch(ui, row, "Match Case", &mut self.filter.case).clicked();
                    self.dirty |= types(ui, short, &mut self.filter.types);
                });
            });
        });
        let fading_click = !visible
            && ui.is_enabled()
            && ui.input(|input| {
                input.pointer.any_click()
                    && input
                        .pointer
                        .interact_pos()
                        .is_some_and(|p| self.filter_bounds.contains(p))
            });
        self.filter_bounds = panel_response.map_or(Rect::NOTHING, |r| r.response.rect);
        let open = egui::Popup::is_id_open(ui.ctx(), id);
        if open != was_open {
            ui.ctx().request_repaint();
        }
        if fading_click || (was_open && !open) || (open && ui.input(|i| i.pointer.any_click())) {
            self.focus_field(ui.ctx());
        }
        let count = self
            .filter
            .types
            .iter()
            .filter(|kind| kind.available())
            .count()
            + self.filter.path as usize
            + self.filter.case as usize;
        sliders(ui, &button, open, count);
    }
}
