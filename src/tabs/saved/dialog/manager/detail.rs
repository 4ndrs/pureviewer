use super::*;
impl Manager {
    pub(super) fn edit_fields(edit: &mut Ui, e: &mut editor::Editor) -> Step {
        let ctx = edit.ctx().clone();
        let id = egui::Id::unique("manager edit name").with(ctx.viewport_id());
        let enter = ctx.input(|i| i.key_pressed(Key::Enter)) && ctx.memory(|m| m.has_focus(id));
        edit.strong("Tab name");
        edit.add_space(3.);
        edit.spacing_mut().item_spacing.y = 10.;
        e.basic(edit, id);
        edit.add_space(3.);
        edit.allocate_ui_with_layout(
            vec2(edit.available_width(), 31.),
            Layout::right_to_left(Align::Center),
            |ui| {
                let valid = !e.name.trim().is_empty();
                if ui
                    .add_enabled(
                        valid,
                        Role::Primary.button(Button::new("Save").min_size(vec2(70., 30.))),
                    )
                    .clicked()
                    || enter && valid
                {
                    Step::CommitEdit
                } else if action(ui, "Cancel", Role::Secondary) {
                    Step::Form(Action::Cancel)
                } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
                    Step::Back
                } else {
                    Step::Wait
                }
            },
        )
        .inner
    }
    fn gallery_rows(ui: &mut Ui, group: &PreviousTabs, height: f32) {
        let colors = Colors::new(ui.visuals().dark_mode);
        egui::Frame::new()
            .fill(colors.surface)
            .stroke((1., colors.line))
            .corner_radius(10)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (n, t) in group.tabs.iter().enumerate() {
                    if n > 0 {
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = height;
                        let c = t
                            .color
                            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                            .unwrap_or(editor::COLORS[0].1);
                        let (r, _) = ui.allocate_exact_size(vec2(15., height), Sense::hover());
                        ui.painter()
                            .circle_filled(r.center(), 5., editor::marker(c, ui.visuals()));
                        ui.add(egui::Label::new(tab_label(t)).truncate())
                            .on_hover_ui(|ui| {
                                for path in t.inputs.input_paths() {
                                    ui.label(path.to_string_lossy().as_ref());
                                }
                            });
                    });
                }
            });
    }
    pub(super) fn gallery_form(ui: &mut Ui, rect: Rect, d: &mut Dialog) -> Step {
        let mut out = Step::Wait;
        let footer = rect.with_min_y(rect.bottom() - 56.);
        let mut body = area(
            ui,
            rect.with_max_y(footer.top()).shrink2(vec2(22., 14.)),
            false,
        );
        egui::ScrollArea::vertical()
            .id_salt("gallery form")
            .show_styled(&mut body, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                if matches!(d.page, Page::Save(_) | Page::Rename(_)) {
                    ui.strong("Gallery name");
                    if let Some(a) = d.name_field(ui) {
                        out = Step::Form(a);
                    }
                }
                let items = &d.library.as_ref().unwrap().items;
                if let Page::Update(i, _) | Page::Delete(i) = d.page {
                    ui.add(egui::Label::new(RichText::new(&items[i].name).size(20.)).truncate())
                        .on_hover_text(&items[i].name);
                }
                match &d.page {
                    Page::Save(group) | Page::Update(_, group) => {
                        let count = tab_count(group.tabs.len());
                        if let Page::Update(i, _) = d.page {
                            let old = tab_count(items[i].group.tabs.len());
                            ui.label(format!("Replace {old} with {count} from this window?"));
                        } else {
                            ui.label(format!("{count} from this window"));
                        }
                        if group.skipped > 0 {
                            ui.weak(format!("Skipped {} · Empty, piped or unsupported inputs", tab_count(group.skipped)));
                        }
                        ui.add_space(3.);
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.;
                            egui::ScrollArea::vertical()
                                .id_salt("included")
                                .max_height((ui.available_height() - 83.).max(95.))
                                .show_styled(ui, |ui| Self::gallery_rows(ui, group, 25.));
                        });
                        ui.add_space(2.);
                        dialog::switch(ui, &mut d.remember, "Remember current image");
                        ui.weak("All reusable tabs are included, even those opened separately.")
                            .on_hover_text("Saves paths, names, colors, search and sort. Folders reopen with their current contents.");
                    }
                    Page::Delete(i) => {
                        ui.label(format!("Delete this saved gallery ({})?", tab_count(items[*i].group.tabs.len())));
                        ui.weak("Open tabs, files and previous window recovery stay unchanged.");
                    }
                    _ => {}
                }
                if let Some(err) = &d.error {
                    ui.colored_label(ui.visuals().error_fg_color, err).scroll_to_me(None);
                }
            });
        line(ui, footer);
        let mut foot = area(ui, footer.shrink2(vec2(22., 12.)), false);
        if let Some(a) = d.form_buttons(&mut foot) {
            out = Step::Form(a);
        }
        out
    }
    pub(super) fn inspector(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        narrow: bool,
        d: &Dialog,
        v: &Viewer,
    ) -> Step {
        let mut step = Step::Wait;
        let i = self.index[self.saved as usize];
        let colors = Colors::new(ui.visuals().dark_mode);
        let footer = rect.with_min_y(rect.bottom() - 56.);
        let mut body = area(
            ui,
            (if self.edit.is_some() {
                rect
            } else {
                rect.with_max_y(footer.top())
            })
            .shrink2(vec2(22., 14.)),
            false,
        );
        if narrow && self.edit.is_none() && body.button("‹  Back").clicked() {
            return Step::Back;
        }
        let group = if self.saved {
            d.library.as_ref().ok().and_then(|l| l.items.get(i))
        } else {
            None
        };
        if self.saved && group.is_none() {
            return Step::Back;
        }
        let row = (!self.saved).then(|| v.tab_row(i));
        let name = if let Some(g) = group {
            g.name.clone()
        } else {
            row.as_ref().unwrap().name.clone()
        };
        if self.edit.is_none() {
            body.horizontal(|ui| {
                if let Some(t) = &row {
                    let (r, _) = ui.allocate_exact_size(vec2(15., 30.), Sense::hover());
                    ui.painter().circle_filled(
                        r.center(),
                        6.,
                        editor::marker(t.marker, ui.visuals()),
                    );
                }
                let title: egui::WidgetText = if self.saved {
                    RichText::new(name).size(20.).into()
                } else {
                    locations::marked(
                        &name,
                        &self.filter[0].trim().to_lowercase(),
                        FontId::proportional(20.),
                        ui.visuals().text_color(),
                    )
                    .into()
                };
                ui.add_sized(
                    vec2((ui.available_width() - 49.).max(40.), 32.),
                    egui::Label::new(title).halign(Align::Min).truncate(),
                );
                if ui
                    .add(Role::Secondary.button(Button::new("•••").min_size(vec2(36., 28.))))
                    .on_hover_text("More actions")
                    .clicked()
                {
                    self.actions(ui, d, v);
                }
            });
            body.add_space(12.);
        }
        egui::ScrollArea::vertical()
            .id_salt((
                "inspector",
                self.saved,
                i,
                self.edit.is_some(),
                (!self.saved).then_some(&self.filter[0]),
            ))
            .show_styled(&mut body, |ui| {
                if let Some(g) = group {
                    ui.weak(tab_count(g.group.tabs.len()));
                    ui.add_space(8.);
                    Self::gallery_rows(ui, &g.group, 34.);
                    ui.add_space(12.);
                    ui.weak(
                        "Opening adds these tabs to this window. Existing collections stay open.",
                    );
                } else if let Some(row) = &row {
                    let previews = &row.previews;
                    let w = (ui.available_width() - 8.) / 3.;
                    if !previews.is_empty()
                        && (self.edit.is_none() || ui.available_height() > w + 195.)
                    {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            for id in previews.iter().take(3) {
                                ui.add(egui::Image::new((*id, vec2(w, w))).corner_radius(8));
                            }
                        });
                        ui.add_space(14.);
                    } else if self.edit.is_none() {
                        ui.weak("Previews appear after you browse this tab.");
                        ui.add_space(12.);
                    }
                    if let Some(e) = &mut self.edit {
                        ui.set_width(ui.available_width());
                        step = Self::edit_fields(ui, e);
                        return;
                    }
                    self.locations[i].show(ui);
                    let position = format!(
                        "{} of {}{}",
                        i + 1,
                        v.tab_count(),
                        if row.active { "  ·  Current tab" } else { "" }
                    );
                    let count = row.contents();
                    egui::Frame::new()
                        .fill(colors.surface)
                        .stroke((1., colors.line))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for (label, val) in [("Contents", count), ("Position", position)] {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        vec2(84., 20.),
                                        egui::Label::new(RichText::new(label).weak())
                                            .halign(Align::Min),
                                    );
                                    ui.label(val);
                                });
                            }
                        });
                }
            });
        if self.edit.is_some() {
            return step;
        }
        line(ui, footer);
        let mut foot = area(ui, footer.shrink2(vec2(20., 0.)), true);
        if self.saved {
            if foot
                .add_enabled(
                    d.can_save,
                    Role::Secondary.button(Button::new("Update…").min_size(vec2(89., 31.))),
                )
                .clicked()
            {
                step = Step::Form(Action::Update(i));
            }
        } else if action(&mut foot, "Edit Tab…", Role::Secondary) {
            step = Step::Edit(i);
        }
        foot.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if action(
                ui,
                if self.saved {
                    "Open Gallery"
                } else if v.active_tab() == i {
                    "Show Tab"
                } else {
                    "Switch to Tab"
                },
                Role::Primary,
            ) {
                step = Step::Open;
            }
        });
        step
    }
}
