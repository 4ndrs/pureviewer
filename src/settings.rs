use eframe::egui::{self, Align, Color32, Context, Key, Layout, Rect, Ui, vec2};
use pureviewer::{
    discovery::Sort,
    preferences::{Appearance, MIB, Settings, Store, THUMBNAIL_SIZES, THUMBNAIL_SPACINGS, TabDots},
};

pub fn shortcut(ctx: &Context) -> bool {
    let chord = if cfg!(target_os = "macos") {
        egui::Modifiers::MAC_CMD
    } else {
        egui::Modifiers::CTRL
    };
    !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.events.iter().any(|e| {
        matches!(e, egui::Event::Key { key: Key::Comma, pressed: true, repeat: false, modifiers, .. } if modifiers.matches_exact(chord))
    }))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Category {
    Loading,
    Gallery,
    Folders,
    Window,
    Appearance,
}

#[derive(Clone, Copy)]
pub struct Pending {
    pub thumbnail: bool,
    pub sort: bool,
}

pub enum Outcome {
    Open,
    Cancelled,
    Saved(Settings),
}

pub struct Dialog {
    draft: Option<Draft>,
    error: Option<String>,
    category: Category,
    pub previous_focus: Option<egui::Id>,
}

impl Dialog {
    pub fn open(ctx: &Context, store: Option<&Store>) -> Self {
        ctx.request_repaint();
        let draft = store
            .and_then(|s| s.read().ok())
            .map(|p| Draft::new(p.settings()));
        Self {
            draft,
            error: None,
            category: Category::Loading,
            previous_focus: ctx.memory(|m| m.focused()),
        }
    }

    pub fn show(&mut self, ctx: &Context, store: Option<&Store>, pending: Pending) -> Outcome {
        let mut saved = None;
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let viewport = ctx.content_rect().size();
        let too_small = viewport.x < 236. || viewport.y < 128.;
        let short = viewport.y < 200. || too_small;
        let small = short || viewport.x < 300.;
        let margin = if small { 4 } else { 12 };
        let inset = if small { 14. } else { 36. };
        let size = (viewport - egui::Vec2::splat(inset)).clamp(vec2(1., 1.), vec2(534., 484.));
        let frame = crate::appearance::dialog(ctx).inner_margin(margin);
        let response = egui::Modal::new(egui::Id::unique("Settings"))
            .frame(frame)
            .show(ctx, |ui| {
                if too_small {
                    ui.set_width(size.x.min(230.));
                    ui.vertical_centered(|ui| {
                        ui.label("Enlarge window for Settings");
                        ui.weak("Esc to cancel");
                    });
                } else {
                    saved = self.contents(ui, size, store, short, pending);
                }
            });
        let dirty = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.edits().ok() != Some(draft.original));
        if saved.is_some()
            || response.response.should_close()
            || (!response.any_popup_open
                && (escape || (!dirty && response.backdrop_response.clicked())))
        {
            ctx.request_repaint();
            return saved.map_or(Outcome::Cancelled, Outcome::Saved);
        }
        Outcome::Open
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        size: egui::Vec2,
        store: Option<&Store>,
        short: bool,
        pending: Pending,
    ) -> Option<Settings> {
        let mut saved = None;
        for style in [egui::TextStyle::Body, egui::TextStyle::Button] {
            ui.style_mut()
                .text_styles
                .insert(style, egui::FontId::proportional(14.));
        }
        ui.set_min_size(size);
        ui.set_max_size(size);
        let area = ui.min_rect();
        let control = if short { 20. } else { 26. };
        let gap = if short { 4. } else { 10. };
        let row = control + gap;
        let title = Rect::from_min_size(area.min, vec2(area.width(), control));
        let mut header = region(ui, title, Layout::left_to_right(Align::Center));
        header.heading(egui::RichText::new("Settings").strong());
        header.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized(
                    [control, control],
                    egui::Button::new(egui::RichText::new("×").size(18.)).frame(false),
                )
                .clicked()
            {
                ui.close();
            }
        });
        let body = Rect::from_min_max(area.min + vec2(0., row), area.max - vec2(0., row + 2.));
        let categories = [
            (Category::Loading, "Loading"),
            (Category::Gallery, "Gallery"),
            (Category::Folders, "Folders"),
            (Category::Window, "Window"),
            (Category::Appearance, "Appearance"),
        ];
        let count = categories.len() as f32;
        let spacing = 4.;
        let gaps = (count - 1.) * spacing;
        let compact = size.x < 480. || body.height() < count * control + gaps;
        let (nav, content) = if compact {
            let (top, bottom) = body.split_top_bottom_at_y(body.top() + control + 1.);
            (top, bottom.shrink2(vec2(0., gap * 0.6)))
        } else {
            let (left, right) = body.split_left_right_at_x(body.left() + 119.);
            (left, right.shrink2(vec2(10., 0.)))
        };
        for y in [body.top() - gap / 2., body.bottom() + gap / 2.] {
            ui.painter()
                .hline(area.x_range(), y, ui.visuals().window_stroke);
        }
        let mut tabs = region(
            ui,
            nav,
            if compact {
                Layout::left_to_right(Align::Center)
            } else {
                Layout::top_down(Align::Min)
            },
        );
        tabs.spacing_mut().item_spacing = egui::Vec2::splat(spacing);
        let width = if compact {
            (nav.width() - gaps) / count
        } else {
            nav.width()
        };
        let font_size = if width < 50. {
            tabs.spacing_mut().button_padding.x = 1.;
            10.
        } else if width < 65. {
            11.
        } else {
            14.
        };
        for (category, title) in categories {
            let title = if category == Category::Appearance && width < 78. {
                "Theme"
            } else {
                title
            };
            if tabs
                .add_sized(
                    [width, control],
                    egui::Button::new(egui::RichText::new(title).size(font_size))
                        .selected(category == self.category),
                )
                .clicked()
            {
                self.category = category;
            }
        }
        let mut page = region(ui, content, Layout::top_down(Align::Min));
        let scroll = egui::ScrollArea::vertical()
            .id_salt(self.category)
            .min_scrolled_height(1.)
            .show(&mut page, |ui| {
                ui.spacing_mut().item_spacing.y = 9.;
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if let Some(draft) = &mut self.draft {
                    draft.page(ui, self.category);
                } else {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Cannot read preferences.toml. Check the file and reopen Settings.",
                    );
                }
            });
        let footer = Rect::from_min_max(
            egui::pos2(area.left(), area.bottom() - control - 2.),
            area.max,
        );
        let mut actions = region(ui, footer, Layout::right_to_left(Align::Center));
        let edits = self
            .draft
            .as_ref()
            .and_then(|d| d.edits().ok().filter(|e| *e != d.original));
        if actions
            .add_enabled(
                edits.is_some(),
                egui::Button::new("Save").min_size(vec2(65., control + 2.)),
            )
            .clicked()
            && let (Some(store), Some(draft), Some(edits)) = (store, &self.draft, edits)
        {
            let saving_queued_field = pending.thumbnail
                && edits.thumbnail_size != draft.original.thumbnail_size
                || pending.sort && edits.directory_sort != draft.original.directory_sort;
            let result = if saving_queued_field {
                Err(std::io::ErrorKind::WouldBlock.into())
            } else {
                store.save_settings(draft.original, edits)
            };
            match result {
                Ok(prefs) => saved = Some(prefs),
                Err(error) => {
                    // Reveal the wrapped message even when Save was pressed at the bottom.
                    egui::containers::scroll_area::State::default().store(ui.ctx(), scroll.id);
                    ui.ctx().request_repaint();
                    self.error = Some(match error.kind() {
                        std::io::ErrorKind::InvalidData => "Check preferences.toml".into(),
                        std::io::ErrorKind::WouldBlock => "Busy. Retry Save.".into(),
                        std::io::ErrorKind::Other => error.to_string(),
                        _ => "Cannot save preferences.".into(),
                    })
                }
            }
        }
        if actions
            .add_sized([65., control + 2.], egui::Button::new("Cancel"))
            .clicked()
        {
            ui.close();
        }
        saved
    }
}

// Fixed regions keep navigation and actions stationary even when a page scrolls.
fn region(ui: &mut Ui, rect: Rect, layout: Layout) -> Ui {
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
}

struct Draft {
    original: Settings,
    appearance: Appearance,
    remember_picker_locations: bool,
    clear_picker_locations: bool,
    restore_previous_tabs: bool,
    fit_window_to_image: bool,
    gallery_frame: bool,
    tab_dots: TabDots,
    forward: String,
    backward: String,
    budget: String,
    thumbnail_size: u32,
    thumbnail_spacing: u32,
    directory_sort: Sort,
}

impl Draft {
    fn new(original: Settings) -> Self {
        Self {
            appearance: original.appearance,
            remember_picker_locations: original.remember_picker_locations,
            clear_picker_locations: false,
            restore_previous_tabs: original.restore_previous_tabs,
            fit_window_to_image: original.fit_window_to_image,
            gallery_frame: original.gallery_frame,
            tab_dots: original.tab_dots,
            forward: original.forward.to_string(),
            backward: original.backward.to_string(),
            budget: original.budget_mib.to_string(),
            thumbnail_size: original.thumbnail_size,
            thumbnail_spacing: original.thumbnail_spacing,
            directory_sort: original.directory_sort,
            original,
        }
    }

    fn edits(&self) -> Result<Settings, &'static str> {
        let count = |s: &str| {
            s.parse::<usize>()
                .ok()
                .filter(|n| i64::try_from(*n).is_ok())
                .ok_or("Enter a nonnegative whole count.")
        };
        let budget_mib = self
            .budget
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0 && n.checked_mul(MIB).is_some())
            .ok_or("Enter a positive image budget in MiB.")?;
        Ok(Settings {
            appearance: self.appearance,
            restore_previous_tabs: self.restore_previous_tabs,
            remember_picker_locations: self.remember_picker_locations,
            picker_generation: self
                .original
                .picker_generation
                .wrapping_add(i64::from(self.clear_picker_locations)),
            recovery_generation: self.original.recovery_generation,
            fit_window_to_image: self.fit_window_to_image,
            gallery_frame: self.gallery_frame,
            tab_dots: self.tab_dots,
            forward: count(&self.forward)?,
            backward: count(&self.backward)?,
            budget_mib,
            thumbnail_size: self.thumbnail_size,
            thumbnail_spacing: self.thumbnail_spacing,
            directory_sort: self.directory_sort,
        })
    }

    fn page(&mut self, ui: &mut Ui, category: Category) {
        match category {
            Category::Appearance => {
                ui.strong("Interface");
                ui.horizontal_wrapped(|ui| {
                    for (mode, title) in [
                        (Appearance::Auto, "Auto"),
                        (Appearance::Dark, "Dark"),
                        (Appearance::Light, "Light"),
                    ] {
                        ui.radio_value(&mut self.appearance, mode, title);
                    }
                });
                ui.weak("Auto follows the system and uses Dark when the system has no preference.");
                ui.weak("Applies on Save. The image background stays the same.");
            }
            Category::Window => {
                choice(
                    ui,
                    "Open images at",
                    &mut self.fit_window_to_image,
                    [false, true],
                    |fit| {
                        if fit {
                            "Fit window to image"
                        } else {
                            "Gallery size"
                        }
                        .into()
                    },
                );
                ui.weak("Applies to new windows only.");
                ui.weak("Fit window to image waits up to 150 ms for the image dimensions. If the file is slow to open or the dimensions are unavailable, PureViewer opens at gallery size instead. The window keeps that size when the image appears. This applies only to this window. Your saved preference stays unchanged.");
                ui.separator();
                ui.checkbox(&mut self.gallery_frame, "Style gallery window");
                ui.weak("Rounded corners, outline, drag handle and close button.");
                ui.separator();
                choice(ui, "Tab dots", &mut self.tab_dots, TabDots::ALL, |mode| {
                    match mode {
                        TabDots::GalleryAndEmpty => "Gallery and empty tabs",
                        TabDots::Always => "Always",
                        TabDots::AutoHide => "Auto-hide",
                    }
                    .into()
                });
                ui.weak("Applies here on Save. Other windows update when focused.");
                ui.separator();
                ui.checkbox(&mut self.restore_previous_tabs, "Restore previous tabs");
                ui.weak("Keep paths, searches and tab details locally for the last window with two or more collections. Empty tabs and pipes are skipped. Turn off and Save to clear.");
            }
            Category::Loading => self.loading(ui),
            Category::Gallery => {
                choice(
                    ui,
                    "Thumbnail size",
                    &mut self.thumbnail_size,
                    THUMBNAIL_SIZES,
                    |n| format!("{n} pt"),
                );
                choice(
                    ui,
                    "Spacing",
                    &mut self.thumbnail_spacing,
                    THUMBNAIL_SPACINGS.map(|(points, _)| points),
                    |n| match THUMBNAIL_SPACINGS.iter().find(|(points, _)| *points == n) {
                        Some((_, name)) => format!("{name} ({n} pt)"),
                        None => format!("{n} pt"),
                    },
                );
                ui.weak("Applies to this gallery on Save. Other windows update when focused.");
            }
            Category::Folders => {
                let sorts = [
                    Sort::Original,
                    Sort::Name,
                    Sort::Newest,
                    Sort::Oldest,
                    Sort::Shuffle,
                ];
                choice(
                    ui,
                    "Default folder order",
                    &mut self.directory_sort,
                    sorts,
                    |sort| {
                        match sort {
                            Sort::Original => "Original order",
                            Sort::Name => "Name",
                            Sort::Newest => "Newest first",
                            Sort::Oldest => "Oldest first",
                            Sort::Shuffle => "Shuffle",
                        }
                        .into()
                    },
                );
                ui.weak("Applies the next time you open a single folder. An explicit launch order takes priority.");
                ui.separator();
                ui.checkbox(
                    &mut self.remember_picker_locations,
                    "Remember picker locations",
                );
                ui.weak("Save the last Open File and Open Folder directories locally across launches. Turning this off clears both on Save.");
                if ui
                    .add_enabled(
                        self.remember_picker_locations && !self.clear_picker_locations,
                        egui::Button::new("Clear both locations"),
                    )
                    .clicked()
                {
                    self.clear_picker_locations = true;
                }
                if self.clear_picker_locations {
                    ui.weak("Both locations will be cleared on Save.");
                }
            }
        }
    }

    fn loading(&mut self, ui: &mut Ui) {
        let forward = self.forward.parse::<usize>().unwrap_or_default();
        let backward = self.backward.parse::<usize>().unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Load nearby images");
            if forward == 0 && backward == 0 {
                ui.weak("Off (default)");
            } else {
                ui.colored_label(
                    ui.visuals().hyperlink_color,
                    format!("{forward} ahead · {backward} behind"),
                );
            }
        });
        ui.label("Open nearby images faster in folders and selections. Loading ahead uses memory and can increase traffic on network drives.");
        strip(ui, forward, backward);
        stepper(ui, "Forward", &mut self.forward, 0);
        stepper(ui, "Backward", &mut self.backward, 0);
        ui.horizontal_wrapped(|ui| {
            ui.weak("Zero in both directions turns it off.");
            if ui.button("Reset to 0").clicked() {
                self.forward = "0".into();
                self.backward = "0".into();
            }
        });
        ui.separator();
        stepper(ui, "Image memory (MiB)", &mut self.budget, 1);
        ui.weak("Windows in this process share the image budget. Separate launches have their own. Memory changes apply after restart.");
        if let Err(message) = self.edits() {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
    }
}

fn choice<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui,
    title: &str,
    selected: &mut T,
    choices: [T; N],
    label: impl Fn(T) -> String,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        egui::ComboBox::from_id_salt(title)
            .selected_text(label(*selected))
            .width(148.)
            .show_ui(ui, |ui| {
                // Keep a reopened dropdown above the Settings modal.
                ui.ctx().move_to_top(ui.layer_id());
                for value in choices {
                    ui.selectable_value(selected, value, label(value));
                }
            });
    });
}

fn stepper(ui: &mut Ui, title: &str, text: &mut String, min: u64) {
    let mut controls = |ui: &mut Ui| {
        let n = text.parse::<u64>().unwrap_or_default();
        if ui
            .add_enabled(n > min, egui::Button::new("−").min_size(vec2(28., 26.)))
            .clicked()
        {
            *text = (n - 1).to_string();
        }
        ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(60.)
                .align(egui::Align2::CENTER_CENTER),
        );
        if ui.add_sized([28., 26.], egui::Button::new("+")).clicked() {
            *text = n.saturating_add(1).to_string();
        }
    };
    if ui.available_width() < 304. {
        ui.label(title);
        ui.horizontal(controls);
    } else {
        ui.horizontal(|ui| {
            ui.label(title);
            ui.add_space((ui.available_width() - 140.).max(0.));
            controls(ui);
        });
    }
}

// Seven small landscapes are drawn locally, independent of the current files.
fn strip(ui: &mut Ui, forward: usize, backward: usize) {
    let side = ((ui.available_width() - 30.) / 7.).clamp(1., 44.);
    let (area, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), side + 6.), egui::Sense::hover());
    let painter = ui.painter();
    for i in 0..7 {
        let x = area.center().x + (i as f32 - 3.) * (side + 5.);
        let rect = Rect::from_center_size(egui::pos2(x, area.center().y), vec2(side, side));
        let lit = i >= 3usize.saturating_sub(backward) && i <= 3usize.saturating_add(forward);
        let shade = if lit { 1. } else { 0.25 };
        let sky = [(67, 137, 176), (180, 111, 113), (96, 149, 137)][i % 3];
        painter.rect_filled(
            rect,
            3.,
            Color32::from_rgb(sky.0, sky.1, sky.2).gamma_multiply(shade),
        );
        let point = |x, y| rect.min + vec2(x, y) * side;
        painter.circle_filled(
            point(if i % 2 == 0 { 0.3 } else { 0.7 }, 0.3),
            side * 0.13,
            Color32::from_rgb(255, 230, 174).gamma_multiply(shade),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![point(0., 0.94), point(0.55, 0.42), point(1., 0.94)],
            Color32::from_rgb(31, 59, 80).gamma_multiply(shade),
            egui::Stroke::NONE,
        ));
        if i == 3 {
            painter.rect_stroke(
                rect.expand(2.),
                4.,
                (1.5, ui.visuals().strong_text_color()),
                egui::StrokeKind::Inside,
            );
        }
    }
}
