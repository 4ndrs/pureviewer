use super::*;
impl Manager {
    pub(super) fn sidebar(
        &mut self,
        ui: &mut Ui,
        side: Rect,
        d: &Dialog,
        v: &Viewer,
        editing: bool,
    ) -> (Step, bool) {
        let ctx = ui.ctx().clone();
        let narrow = side.width() > 292.;
        let colors = Colors::new(ui.visuals().dark_mode);
        let mut step = Step::Wait;
        let mut sidebar = area(ui, side, false);
        if editing || self.popup.is_some() {
            sidebar.disable();
        }
        let ui = &mut sidebar;
        if narrow {
            ui.painter().rect_filled(
                side,
                0.,
                Color32::from_gray(if ui.visuals().dark_mode { 26 } else { 234 }),
            );
        }
        let list = side.shrink2(vec2(10., 10.));
        let pill = list.with_max_y(list.top() + 33.);
        ui.painter().rect_filled(
            pill,
            9.,
            Color32::from_gray(if ui.visuals().dark_mode { 46 } else { 218 }),
        );
        let count = d.library.as_ref().map_or(0, |l| l.items.len());
        for (saved, text) in [
            (false, format!("Open Tabs  {}", v.tab_count())),
            (true, format!("Saved Galleries  {count}")),
        ] {
            let mid = pill.left() + pill.width() * 0.43;
            let b = if saved {
                pill.with_min_x(mid)
            } else {
                pill.with_max_x(mid)
            }
            .shrink(2.);
            let res = ui.interact(b, ui.scope_id().with(("segment", saved)), Sense::click());
            if res.clicked() {
                self.saved = saved;
                self.reveal = true;
                self.first = true;
                ctx.request_repaint();
            }
            if self.saved == saved {
                ui.painter().rect_filled(
                    b,
                    7.,
                    if ui.visuals().dark_mode {
                        Color32::from_gray(75)
                    } else {
                        Color32::WHITE
                    },
                );
            }
            if res.has_focus() {
                dialog::blue_edge(ui, &res);
            }
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(13.),
                colors.text,
            );
            res.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let s = self.saved as usize;
        let mut search = area(
            ui,
            list.with_min_y(pill.bottom() + 9.)
                .with_max_y(pill.bottom() + 45.),
            false,
        );
        let (up, down, enter) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
            )
        });
        let search_id = search.make_persistent_id(("manager search", s));
        let had_focus = ctx.memory(|m| m.has_focus(search_id));
        let field = search.add(
            egui::TextEdit::singleline(&mut self.filter[s])
                .margin(7)
                .desired_width(f32::INFINITY)
                .hint_text(if self.saved {
                    "Search saved galleries"
                } else {
                    "Search open tabs"
                })
                .id(search_id),
        );
        dialog::field_edge(&search, &field);
        if field.changed() {
            self.reveal = true;
        }
        if self.first && !editing && self.popup.is_none() {
            field.request_focus();
            self.first = false;
        }
        let q = self.filter[s].trim().to_lowercase();
        let entries: Vec<usize> = if self.saved {
            d.library
                .as_ref()
                .map(|l| {
                    l.items
                        .iter()
                        .enumerate()
                        .filter_map(|(i, g)| g.matches(&q).then_some(i))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            for locations in &mut self.locations {
                locations.search(&q);
            }
            (0..v.tab_count())
                .filter(|&i| {
                    v.tab_title(i).to_lowercase().contains(&q) || self.locations[i].matched()
                })
                .collect()
        };
        'rows: {
            let Some(mut pos) = entries
                .iter()
                .position(|&i| i == self.index[s])
                .or_else(|| (!entries.is_empty()).then_some(0))
            else {
                let mut empty = area(ui, list.with_min_y(pill.bottom() + 66.), false);
                empty.label(d.library.as_ref().err().map(String::as_str).unwrap_or(
                    if q.is_empty() {
                        "No saved galleries yet."
                    } else {
                        "No matches."
                    },
                ));
                if editing {
                    break 'rows;
                }
                return (self.save_button(ui, side, d), false);
            };
            if !editing && self.popup.is_none() && had_focus && (up || down) {
                pos = if up {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(entries.len() - 1)
                };
                self.reveal = true;
            }
            if !editing && self.popup.is_none() {
                self.index[s] = entries[pos];
            }
            if !editing && self.popup.is_none() && enter && had_focus {
                if narrow {
                    self.detail = true;
                } else {
                    return (Step::Open, true);
                }
            }
            let mut rows = area(
                ui,
                list.with_min_y(pill.bottom() + 48.)
                    .with_max_y(side.bottom() - 60.),
                false,
            );
            rows.spacing_mut().item_spacing.y = 2.;
            egui::ScrollArea::vertical()
                .id_salt(("split rows", s))
                .auto_shrink([false, false])
                .show_styled(&mut rows, |ui| {
                    for &i in &entries {
                        let selected = i == self.index[s];
                        let (rect, res) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 48.),
                            if !self.saved && q.is_empty() {
                                Sense::click_and_drag()
                            } else {
                                Sense::click()
                            },
                        );
                        if selected && self.reveal {
                            res.scroll_to_me(None);
                            self.reveal = false;
                        }
                        if res.clicked() {
                            self.index[s] = i;
                            self.detail = narrow;
                            ctx.request_repaint();
                        }
                        if res.double_clicked() {
                            self.index[s] = i;
                            step = Step::Open;
                        }
                        if res.drag_started() {
                            self.dragged = Some(i);
                        }
                        if self.dragged.is_some()
                            && self.popup.is_none()
                            && !self.saved
                            && q.is_empty()
                            && ctx
                                .pointer_interact_pos()
                                .is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p))
                        {
                            ui.painter()
                                .hline(rect.x_range(), rect.top(), (2., colors.blue));
                            if ctx.input(|i| i.pointer.any_released())
                                && let Some(from) = self.dragged.take()
                                && from != i
                            {
                                step = Step::Move(from, i);
                            }
                        }
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let (name, description, dot, status, role) = if self.saved {
                            let g = &d.library.as_ref().unwrap().items[i];
                            (
                                g.name.clone(),
                                tab_count(g.group.tabs.len()),
                                None,
                                "",
                                String::new(),
                            )
                        } else {
                            let row = v.tab_row(i);
                            let (label, role) = self.locations[i].summary(&row);
                            let status = if row.active {
                                "Current"
                            } else if row.count.is_none() {
                                "Unloaded"
                            } else {
                                ""
                            };
                            if selected && let Some(e) = &self.edit {
                                (e.name.clone(), label, Some(e.color), status, role)
                            } else {
                                (row.name, label, Some(row.marker), status, role)
                            }
                        };
                        if selected || res.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                9.,
                                if selected { colors.blue } else { colors.line },
                            );
                        }
                        let ink = if selected {
                            Color32::WHITE
                        } else {
                            colors.text
                        };
                        let muted = if selected {
                            Color32::from_gray(230)
                        } else {
                            colors.soft
                        };
                        let point = rect.left_center() + vec2(17., 0.);
                        if let Some(c) = dot {
                            if selected {
                                // A custom color can match the selection background.
                                ui.painter().circle(
                                    point,
                                    5.,
                                    c,
                                    (1., Color32::from_white_alpha(192)),
                                );
                            } else {
                                ui.painter().circle_filled(
                                    point,
                                    5.,
                                    editor::marker(c, ui.visuals()),
                                );
                            }
                        } else {
                            ui.painter().rect_stroke(
                                Rect::from_center_size(point, vec2(15., 11.)),
                                2.,
                                (1.3, ink),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().line_segment(
                                [point + vec2(-7., -7.), point + vec2(-1., -7.)],
                                (1.5, ink),
                            );
                        }
                        let painter = ui.painter().with_clip_rect(rect.shrink(3.));
                        for (text, suffix, y, size, color) in [
                            (name, status, -9., 14., ink),
                            (description, role.as_str(), 9., 12., muted),
                        ] {
                            let mut start = point + vec2(16., y);
                            if self.saved {
                                painter.text(
                                    start,
                                    Align2::LEFT_CENTER,
                                    text,
                                    FontId::proportional(size),
                                    color,
                                );
                                continue;
                            }
                            if y > 0. {
                                start.x += self.locations[i].icon(&painter, start, color);
                            }
                            let mut right = rect.right() - 8.;
                            if !suffix.is_empty() {
                                right = painter
                                    .text(
                                        egui::pos2(right, start.y),
                                        Align2::RIGHT_CENTER,
                                        suffix,
                                        FontId::proportional(12.),
                                        muted,
                                    )
                                    .left()
                                    - 6.;
                            }
                            let mut job =
                                locations::marked(&text, &q, FontId::proportional(size), color);
                            job.break_on_newline = false;
                            let galley = painter.layout_job(job);
                            let overflow = (galley.size().x - (right - start.x)).max(0.);
                            let shift = if let Some(section) = galley.job.sections.get(1) {
                                let index = text[..section.byte_range.start.0].chars().count();
                                (galley
                                    .pos_from_cursor(egui::text::CCursor::new(index))
                                    .left()
                                    - 10.)
                                    .clamp(0., overflow)
                            } else if y > 0. {
                                overflow
                            } else {
                                0.
                            };
                            painter
                                .with_clip_rect(rect.with_min_x(start.x).with_max_x(right))
                                .galley(start - vec2(shift, galley.size().y / 2.), galley, color);
                        }
                        if res.has_focus() {
                            dialog::blue_edge(ui, &res);
                        }
                        if res.secondary_clicked() {
                            self.index[s] = i;
                            self.actions(ui, d, v);
                        }
                        res.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
            if ctx.input(|i| !i.pointer.primary_down()) {
                self.dragged = None;
            }
        }
        if matches!(self.save_button(ui, side, d), Step::SaveAll) {
            step = Step::SaveAll;
        }
        (step, true)
    }
    fn save_button(&self, ui: &mut Ui, r: Rect, d: &Dialog) -> Step {
        let rect = r.with_min_y(r.bottom() - 56.);
        line(ui, rect);
        let mut footer = area(ui, rect, true);
        footer.add_space((rect.width() - 158.) * 0.5);
        if footer
            .add_enabled(
                d.can_save && d.library.is_ok(),
                Role::Secondary.button(Button::new("Save All Tabs…").min_size(vec2(158., 31.))),
            )
            .clicked()
        {
            Step::SaveAll
        } else {
            Step::Wait
        }
    }
}
