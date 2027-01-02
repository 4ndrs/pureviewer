mod shortcuts;
use crate::dialog::{
    self as style,
    Action::{Risk, Secondary},
};
use crate::scrollbar::StyledScroll as _;
use std::{
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Poll, Waker},
};

use eframe::egui::{self, Align, Color32, Context, Key, Layout, Rect, Ui, vec2};
use egui::{AtomExt as _, RichText};
use pureviewer::{
    discovery::Sort,
    preferences::{
        Appearance, GIF_WORKERS, GifPreviewLimit, GifThumbnails, MIB, Settings, Store,
        THUMBNAIL_SIZES, THUMBNAIL_SPACINGS, TabDots, VIDEO_SUPPORTED,
    },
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
    Shortcuts,
    Experimental,
}

#[derive(Clone, Copy)]
pub struct Pending {
    pub thumbnail: bool,
    pub sort: bool,
}

pub enum Outcome {
    Open,
    Cancelled,
    Saved(Settings, pureviewer::shortcuts::Bindings),
}

type LibraryPicker = Pin<Box<dyn Future<Output = Option<PathBuf>> + Send>>;

pub struct Dialog {
    picker: Option<LibraryPicker>,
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
            .map(|p| Draft::new(p.settings(), p.shortcuts, p.libmpv_path));
        Self {
            draft,
            picker: None,
            error: None,
            category: Category::Loading,
            previous_focus: ctx.memory(|m| m.focused()),
        }
    }

    pub fn show<F>(
        &mut self,
        ctx: &Context,
        store: Option<&Store>,
        pending: Pending,
        pick: impl FnOnce() -> F,
    ) -> Outcome
    where
        F: Future<Output = Option<PathBuf>> + Send + 'static,
    {
        if crate::dialog_window::separate(ctx) {
            let mut pick = Some(pick);
            let result = crate::dialog_window::window(
                ctx,
                crate::dialog_window::SETTINGS,
                [724., 535.],
                true,
                |ui| self.present(&ui.ctx().clone(), Some(ui), store, pending, &mut pick),
            )
            .unwrap_or(Outcome::Cancelled);
            if !matches!(result, Outcome::Open) {
                ctx.request_repaint();
            }
            return result;
        }
        self.present(ctx, None, store, pending, &mut Some(pick))
    }

    fn present<F>(
        &mut self,
        ctx: &Context,
        parent: Option<&mut Ui>,
        store: Option<&Store>,
        pending: Pending,
        pick: &mut Option<impl FnOnce() -> F>,
    ) -> Outcome
    where
        F: Future<Output = Option<PathBuf>> + Send + 'static,
    {
        let picking = self.picker.is_some();
        let mut saved = None;
        let capturing = self.draft.as_ref().is_some_and(|d| d.shortcuts.capturing());
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let viewport = ctx.content_rect().size();
        let too_small = viewport.x < 236. || viewport.y < 128.;
        let short = viewport.y < 200. || too_small;
        let size = style::available(viewport, short).min(vec2(723., 576.));
        let (close, popup, backdrop) = if let Some(ui) = parent {
            if capturing || picking {
                ui.disable();
            }
            let popup_open = egui::Popup::is_any_open(ctx);
            saved = self.contents(ui, viewport, store, short, pending);
            (false, popup_open || egui::Popup::is_any_open(ctx), false)
        } else {
            let response = style::modal(ctx, egui::Id::unique("Settings")).show(ctx, |ui| {
                if capturing || picking {
                    ui.disable();
                }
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
            (
                response.response.should_close(),
                response.any_popup_open,
                response.backdrop_response.clicked(),
            )
        };
        if let Some(draft) = &mut self.draft {
            if std::mem::take(&mut draft.choose_library)
                && let Some(pick) = pick.take()
            {
                self.picker = Some(Box::pin(pick()));
            }
            if let Some(picker) = &mut self.picker {
                let waker = Waker::from(Arc::new(crate::window::Repaint::current(ctx)));
                if let Poll::Ready(choice) = picker
                    .as_mut()
                    .poll(&mut std::task::Context::from_waker(&waker))
                {
                    self.picker = None;
                    if let Some(path) = choice {
                        draft.invalid_library = true;
                        if let Some(path) = path
                            .to_str()
                            .filter(|s| path.is_absolute() && !s.contains('\0'))
                        {
                            draft.library = Some(path.to_owned());
                            draft.invalid_library = false;
                        }
                    }
                    ctx.request_repaint();
                }
                return Outcome::Open;
            }
        }
        if capturing {
            if let Some(draft) = &mut self.draft {
                draft.shortcuts.dialog(ctx, draft.video_shortcuts());
            }
            return Outcome::Open;
        }
        let dirty = self.draft.as_ref().is_some_and(|draft| {
            draft.edits().ok() != Some(draft.original) || draft.extra_changes() != 0
        });
        if saved.is_some() || close || (!popup && (escape || (!dirty && backdrop))) {
            ctx.request_repaint();
            return saved.unwrap_or(Outcome::Cancelled);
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
    ) -> Option<Outcome> {
        let mut saved = None;
        style::apply(ui);
        ui.set_min_size(size);
        ui.set_max_size(size);
        let area = ui.min_rect();
        let invalid = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.edits().is_err());
        let categories = [
            (Category::Appearance, "Appearance"),
            (
                Category::Loading,
                if invalid { "Loading !" } else { "Loading" },
            ),
            (Category::Gallery, "Gallery"),
            (Category::Folders, "Folders"),
            (Category::Window, "Window"),
            (Category::Shortcuts, "Shortcuts"),
            (Category::Experimental, "Experimental"),
        ];
        let compact = size.x <= 583. || size.y < categories.len() as f32 * 34. + 130.;
        let (padding, bar) = style::spacing(size.x, short, compact);
        let native = crate::dialog_window::separate(ui.ctx());
        let integrated = crate::dialog_window::unified(ui.ctx()) && !compact;
        let sidebar = if integrated { 160. } else { 135. };
        let mut body = area.shrink2(vec2(0., bar));
        if native && !compact && !integrated {
            body.min.y = area.top() + 12.;
        }
        let title =
            Rect::from_min_size(area.min, vec2(area.width(), bar)).shrink2(vec2(padding, 0.));
        let heading = if integrated {
            title.with_min_x(title.left() + sidebar)
        } else {
            title
        };
        let mut header = region(ui, heading, Layout::left_to_right(Align::Center));
        if short {
            ui.spacing_mut().interact_size.y = 22.;
            header.spacing_mut().interact_size.y = 22.;
        }
        let current = categories
            .iter()
            .find(|(c, _)| *c == self.category)
            .unwrap()
            .1;
        if !native || integrated {
            style::heading(&mut header, "Settings", compact);
        }
        if compact {
            header.spacing_mut().button_padding = vec2(4., 2.);
            header.spacing_mut().item_spacing.x = 4.;
            let picker = egui::ComboBox::from_id_salt("Settings category")
                .selected_text(RichText::new(current).size(13.))
                .width(110.);
            let height = (ui.ctx().content_rect().height() - bar - 26.).max(40.);
            dropdown(&mut header, picker, height, |ui| {
                ui.spacing_mut().interact_size.y = 22.;
                for (category, title) in categories {
                    let item = ui.selectable_value(&mut self.category, category, title);
                    if category == self.category {
                        style::blue_edge(ui, &item);
                    }
                    if item.gained_focus() {
                        item.scroll_to_me(None);
                    }
                }
            })
            .on_hover_text("Settings category");
        } else if !native || integrated {
            header.label(RichText::new(format!("›  {current}")).size(15.).weak());
        }
        if !native {
            header.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        Secondary.button(
                            egui::Button::new(RichText::new("×").size(19.))
                                .frame_when_inactive(false)
                                .min_size(vec2(26., ui.spacing().interact_size.y)),
                        ),
                    )
                    .on_hover_text("Close without saving")
                    .clicked()
                {
                    ui.close();
                }
            });
        }
        let content = if compact {
            body
        } else {
            let (nav, right) = body.split_left_right_at_x(body.left() + sidebar);
            let backdrop = if integrated {
                Rect::from_min_max(area.min, egui::pos2(nav.right(), area.bottom()))
            } else {
                nav
            };
            ui.painter().rect_filled(
                backdrop,
                0.,
                if integrated {
                    if ui.visuals().dark_mode {
                        Color32::from_rgb(39, 39, 42)
                    } else {
                        Color32::from_rgb(234, 235, 239)
                    }
                } else {
                    Color32::from_gray(if ui.visuals().dark_mode { 25 } else { 233 })
                },
            );
            if integrated {
                ui.painter().vline(
                    nav.right(),
                    area.y_range(),
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
            }
            let menu_rect = if integrated {
                nav.with_min_y(area.top() + 39.).with_max_y(area.bottom())
            } else {
                nav
            };
            let mut tabs = region(ui, menu_rect.shrink(10.), Layout::top_down(Align::Min));
            style::choices(&mut tabs);
            for (category, title) in categories {
                let text = title.atom_grow(true).atom_align(egui::Align2::LEFT_CENTER);
                let tab = tabs.add(
                    egui::Button::selectable(category == self.category, text)
                        .min_size(vec2(sidebar - 20., 30.)),
                );
                if category == self.category {
                    style::blue_edge(&tabs, &tab);
                }
                if tab.clicked() {
                    self.category = category;
                }
            }
            right
        }
        .shrink2(vec2(padding, 0.));
        for y in [body.top(), body.bottom()] {
            if native && !compact && y == body.top() {
                continue;
            }
            ui.painter().hline(
                if integrated {
                    content.x_range()
                } else {
                    area.x_range()
                },
                y,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
        let mut page = region(ui, content, Layout::top_down(Align::Min));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(self.category)
            .min_scrolled_height(1.);
        if self.category == Category::Shortcuts
            && let Some(draft) = &mut self.draft
            && draft.shortcuts.tools(&mut page)
        {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let scroll = scroll.show_styled(&mut page, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().interact_size.y = 30.;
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
        let mut footer = title.translate(vec2(0., area.height() - bar));
        if integrated {
            footer.min.x = content.left();
        }
        let mut actions = region(ui, footer, Layout::right_to_left(Align::Center));
        let (edits, status) = match &self.draft {
            Some(draft) => match draft.edits() {
                Err(_) => (None, Some("Check Loading".to_owned())),
                Ok(edits) if edits != draft.original || draft.extra_changes() != 0 => {
                    let status = (!compact).then(|| {
                        format!("{} edited", draft.edit_count(edits) + draft.extra_changes())
                    });
                    (Some(edits), status)
                }
                Ok(_) => (None, None),
            },
            None => (None, None),
        };
        let conflict = self.draft.as_ref().zip(edits).is_some_and(|(d, edits)| {
            edits
                .shortcut_conflict(&d.original, &d.shortcuts.original, &d.shortcuts.draft)
                .is_some()
        });
        let status = if conflict {
            Some("Check Shortcuts".to_owned())
        } else {
            status
        };
        let save = if edits.is_some() && !conflict {
            style::Save::Edited
        } else {
            style::Save::Disabled
        };
        if style::save_cancel(&mut actions, size.x < 260., save)
            && let (Some(store), Some(draft), Some(edits)) = (store, &self.draft, edits)
        {
            let saving_queued_field = pending.thumbnail
                && edits.thumbnail_size != draft.original.thumbnail_size
                || pending.sort && edits.directory_sort != draft.original.directory_sort;
            let result = if saving_queued_field {
                Err(std::io::ErrorKind::WouldBlock.into())
            } else {
                store.save_dialog(
                    draft.original,
                    edits,
                    &draft.shortcuts.original,
                    &draft.shortcuts.draft,
                    draft.original_library.as_deref(),
                    draft.library.as_deref(),
                )
            };
            match result {
                Ok(prefs) => saved = Some(Outcome::Saved(prefs.settings(), prefs.shortcuts)),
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
        if self.category == Category::Shortcuts
            && let Some(draft) = &mut self.draft
        {
            draft
                .shortcuts
                .restore(&mut actions, draft.video_shortcuts());
        }
        if let Some(status) = status {
            actions.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    RichText::new(status)
                        .size(12.)
                        .color(ui.visuals().hyperlink_color),
                );
            });
        }
        saved
    }
}

// Fixed regions keep navigation and actions stationary even when a page scrolls.
fn region(ui: &mut Ui, rect: Rect, layout: Layout) -> Ui {
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
}

struct Draft {
    shortcuts: shortcuts::Editor,
    original: Settings,
    appearance: Appearance,
    remember_picker_locations: bool,
    clear_picker_locations: bool,
    restore_previous_tabs: bool,
    load_restored_tabs_on_selection: bool,
    fit_window_to_image: bool,
    gallery_frame: bool,
    #[cfg(target_os = "macos")]
    image_shadow: bool,
    video_playback: bool,
    original_library: Option<String>,
    library: Option<String>,
    choose_library: bool,
    invalid_library: bool,
    limit_video_resolution: bool,
    #[cfg(target_os = "macos")]
    skip_folder_rescans: bool,
    gif_thumbnails: GifThumbnails,
    gif_preview_limit: GifPreviewLimit,
    gif_workers: u32,
    limit_large_gifs: bool,
    tab_dots: TabDots,
    forward: String,
    backward: String,
    budget: String,
    thumbnail_size: u32,
    thumbnail_spacing: u32,
    directory_sort: Sort,
}

impl Draft {
    fn new(
        original: Settings,
        bindings: pureviewer::shortcuts::Bindings,
        library: Option<String>,
    ) -> Self {
        Self {
            shortcuts: shortcuts::Editor::new(bindings),
            appearance: original.appearance,
            remember_picker_locations: original.remember_picker_locations,
            clear_picker_locations: false,
            restore_previous_tabs: original.restore_previous_tabs,
            load_restored_tabs_on_selection: original.load_restored_tabs_on_selection,
            fit_window_to_image: original.fit_window_to_image,
            gallery_frame: original.gallery_frame,
            #[cfg(target_os = "macos")]
            image_shadow: original.image_shadow,
            video_playback: original.video_playback,
            original_library: library.clone(),
            library,
            choose_library: false,
            invalid_library: false,
            limit_video_resolution: original.limit_video_resolution,
            #[cfg(target_os = "macos")]
            skip_folder_rescans: original.skip_folder_rescans,
            gif_thumbnails: original.gif_thumbnails,
            gif_preview_limit: original.gif_preview_limit,
            gif_workers: original.gif_workers,
            limit_large_gifs: original.limit_large_gifs,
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

    fn extra_changes(&self) -> usize {
        self.shortcuts.changes() + usize::from(self.library != self.original_library)
    }

    fn edit_count(&self, edits: Settings) -> usize {
        let saved = self.original;
        [
            saved.appearance != edits.appearance,
            saved.restore_previous_tabs != edits.restore_previous_tabs,
            saved.load_restored_tabs_on_selection != edits.load_restored_tabs_on_selection,
            saved.remember_picker_locations != edits.remember_picker_locations,
            saved.picker_generation != edits.picker_generation,
            saved.fit_window_to_image != edits.fit_window_to_image,
            saved.gallery_frame != edits.gallery_frame,
            #[cfg(target_os = "macos")]
            {
                saved.image_shadow != edits.image_shadow
            },
            saved.video_playback != edits.video_playback,
            saved.limit_video_resolution != edits.limit_video_resolution,
            #[cfg(target_os = "macos")]
            {
                saved.skip_folder_rescans != edits.skip_folder_rescans
            },
            saved.gif_thumbnails != edits.gif_thumbnails,
            saved.gif_preview_limit != edits.gif_preview_limit,
            saved.gif_workers != edits.gif_workers,
            saved.limit_large_gifs != edits.limit_large_gifs,
            saved.tab_dots != edits.tab_dots,
            saved.forward != edits.forward,
            saved.backward != edits.backward,
            saved.budget_mib != edits.budget_mib,
            saved.thumbnail_size != edits.thumbnail_size,
            saved.thumbnail_spacing != edits.thumbnail_spacing,
            saved.directory_sort != edits.directory_sort,
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count()
    }

    fn edits(&self) -> Result<Settings, &'static str> {
        let budget_mib = budget(&self.budget)?;
        Ok(Settings {
            appearance: self.appearance,
            restore_previous_tabs: self.restore_previous_tabs,
            load_restored_tabs_on_selection: self.load_restored_tabs_on_selection,
            remember_picker_locations: self.remember_picker_locations,
            picker_generation: self
                .original
                .picker_generation
                .wrapping_add(i64::from(self.clear_picker_locations)),
            recovery_generation: self.original.recovery_generation,
            fit_window_to_image: self.fit_window_to_image,
            gallery_frame: self.gallery_frame,
            #[cfg(target_os = "macos")]
            image_shadow: self.image_shadow,
            video_playback: self.video_playback,
            limit_video_resolution: self.limit_video_resolution,
            #[cfg(target_os = "macos")]
            skip_folder_rescans: self.skip_folder_rescans,
            gif_thumbnails: self.gif_thumbnails,
            gif_preview_limit: self.gif_preview_limit,
            gif_workers: self.gif_workers,
            limit_large_gifs: self.limit_large_gifs,
            tab_dots: self.tab_dots,
            forward: count(&self.forward)?,
            backward: count(&self.backward)?,
            budget_mib,
            thumbnail_size: self.thumbnail_size,
            thumbnail_spacing: self.thumbnail_spacing,
            directory_sort: self.directory_sort,
        })
    }

    fn video_shortcuts(&self) -> bool {
        VIDEO_SUPPORTED && self.video_playback
    }

    fn page(&mut self, ui: &mut Ui, category: Category) {
        if matches!(category, Category::Shortcuts | Category::Experimental)
            && self.video_shortcuts()
            && let Some(message) = self.shortcuts.draft.video_conflict()
        {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        match category {
            Category::Shortcuts => self.shortcuts.rows(ui, self.video_shortcuts()),
            Category::Experimental => {
                ui.add_space(14.);
                if VIDEO_SUPPORTED {
                    style::switch(ui, &mut self.video_playback, "Video playback");
                    ui.add_space(9.);
                    video_notice(ui);
                    ui.add_space(4.);
                    note(ui, "Requires mpv to be installed.");
                    ui.add_space(14.);
                    ui.add_enabled_ui(self.video_playback, |ui| {
                        style::switch(
                            ui,
                            &mut self.limit_video_resolution,
                            "Limit video resolution to 1,280 px",
                        );
                    });
                    note(
                        ui,
                        "Turn off to request the original size after restart. Larger frames use more CPU, memory and GPU upload bandwidth.",
                    );
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(Secondary.button(egui::Button::new("Choose libmpv…")))
                            .clicked()
                        {
                            self.choose_library = true;
                        }
                        if self.library.is_some()
                            && ui
                                .add(Secondary.button(egui::Button::new("Use automatic lookup")))
                                .clicked()
                        {
                            self.library = None;
                            self.invalid_library = false;
                        }
                    });
                    ui.add_space(5.);
                    note(
                        ui,
                        "Only choose a trusted library. It runs code inside PureViewer.",
                    );
                    if self.invalid_library {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            "Choose a library with an absolute UTF-8 path.",
                        );
                    }
                    ui.add(
                        egui::Label::new(self.library.as_deref().unwrap_or("Automatic lookup"))
                            .wrap(),
                    );
                    ui.add_space(8.);
                    if std::env::var_os("PUREVIEWER_LIBMPV").is_some() {
                        note(
                            ui,
                            "PUREVIEWER_LIBMPV overrides this setting. Unset it and restart to use your selection.",
                        );
                    }
                } else {
                    note(
                        ui,
                        "Video playback is unavailable in this build. Build with the video feature to enable it.",
                    );
                }
                #[cfg(target_os = "macos")]
                {
                    ui.separator();
                    ui.add_space(8.);
                    let switch = style::switch(
                        ui,
                        &mut self.skip_folder_rescans,
                        "Skip automatic folder rescans",
                    );
                    ui.add_space(5.);
                    let warning = ui.label(RichText::new("Network folders can request a full rescan on every save. Files macOS reports by name still update. If it reports only the folder, you may miss changes until Refresh (F5).").size(13.));
                    ui.add_space(8.);
                    if switch.gained_focus() {
                        ui.scroll_to_rect(switch.rect.union(warning.rect), None);
                        return;
                    }
                }
            }
            Category::Appearance => {
                group(ui, "Interface", None);
                action_row(ui, "Theme", 204., |ui, _| {
                    style::choices(ui);
                    ui.spacing_mut().item_spacing.x = 4.;
                    let width = (ui.available_width() - 8.) / 3.;
                    for (mode, title) in crate::appearance::CHOICES {
                        let theme = ui.add(
                            egui::Button::new(title)
                                .selected(self.appearance == mode)
                                .min_size(vec2(width, 30.)),
                        );
                        if self.appearance == mode {
                            style::blue_edge(ui, &theme);
                        }
                        if theme.clicked() {
                            self.appearance = mode;
                        }
                    }
                });
                note(
                    ui,
                    "Auto follows the system and uses Dark when the system has no preference.",
                );
                note(ui, "Applies on Save. The image background stays the same.");
            }
            Category::Window => {
                group(ui, "New windows", None);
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
                note(
                    ui,
                    "If image dimensions take over 150 ms to load, use gallery size for this window.",
                );
                group(ui, "Window frame", None);
                style::switch(ui, &mut self.gallery_frame, "Show rounded window frame");
                note(
                    ui,
                    "In image view, the drag handle and close button hide with the pointer.",
                );
                #[cfg(target_os = "macos")]
                {
                    style::switch(ui, &mut self.image_shadow, "Show shadow in image view");
                    note(
                        ui,
                        "Off in fullscreen and when the background is Transparent.",
                    );
                }
                group(ui, "Collection tabs", None);
                choice(ui, "Tab dots", &mut self.tab_dots, TabDots::ALL, |mode| {
                    match mode {
                        TabDots::GalleryAndEmpty => "Gallery and empty tabs",
                        TabDots::Always => "Always",
                        TabDots::AutoHide => "Auto-hide",
                    }
                    .into()
                });
                note(
                    ui,
                    "Applies here on Save. Other windows update when focused.",
                );
                style::switch(ui, &mut self.restore_previous_tabs, "Restore previous tabs");
                note(
                    ui,
                    "Keep paths, searches and tab details locally for the last window with two or more collections. Empty tabs and pipes are skipped. Turn off and Save to clear.",
                );
            }
            Category::Loading => self.loading(ui),
            Category::Gallery => {
                group(ui, "Thumbnails", None);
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
                choice(
                    ui,
                    "Animated thumbnails",
                    &mut self.gif_thumbnails,
                    GifThumbnails::ALL,
                    |mode| {
                        match mode {
                            GifThumbnails::Still => "Still",
                            GifThumbnails::Hover => "Hover",
                            GifThumbnails::Selected => "Selected",
                            GifThumbnails::Visible => "Visible",
                        }
                        .into()
                    },
                );
                note(ui, "Applies to GIF, animated WebP and APNG files.");
                if self.gif_thumbnails == GifThumbnails::Visible {
                    choice(
                        ui,
                        "Preview limit",
                        &mut self.gif_preview_limit,
                        GifPreviewLimit::ALL,
                        |limit| {
                            limit
                                .count()
                                .map_or_else(|| "All".into(), |n| n.to_string())
                        },
                    );
                    choice(
                        ui,
                        "Parallel decoding",
                        &mut self.gif_workers,
                        GIF_WORKERS,
                        |n| {
                            if n == 1 {
                                "1 worker".into()
                            } else {
                                format!("{n} workers")
                            }
                        },
                    );
                    note(
                        ui,
                        "Each worker prepares one preview at a time. More workers can increase CPU, memory and network use. Playing many previews uses CPU and memory even with one worker.",
                    );
                }
                if self.gif_thumbnails != GifThumbnails::Still {
                    ui.add_space(6.);
                    style::switch(ui, &mut self.limit_large_gifs, "Limit large animations");
                    note(
                        ui,
                        if self.limit_large_gifs {
                            "Keep thumbnails still for animations over 8 MiB, 1,024 px on either side, 64 frames or about 25 million pixels across frames."
                        } else {
                            "Larger animations may use more CPU and delay other previews. Thumbnails stay still if a preview exceeds the memory budget."
                        },
                    );
                    note(
                        ui,
                        "Previews use up to half the image memory set in Loading.",
                    );
                }
                note(
                    ui,
                    "Applies to this gallery on Save. Other windows update when focused.",
                );
            }
            Category::Folders => {
                group(ui, "Sorting", None);
                choice(
                    ui,
                    "Default folder order",
                    &mut self.directory_sort,
                    crate::menu::SORTS,
                    |sort| crate::menu::sort_label(sort).into(),
                );
                note(
                    ui,
                    "Applies the next time you open a single folder. An explicit launch order takes priority.",
                );
                group(ui, "File and folder pickers", None);
                style::switch(
                    ui,
                    &mut self.remember_picker_locations,
                    "Remember picker locations",
                );
                note(
                    ui,
                    "Save the last Open File and Open Folder directories locally across launches. Turning this off clears both on Save.",
                );
                let can_clear = self.remember_picker_locations && !self.clear_picker_locations;
                let role = if can_clear { Risk } else { Secondary };
                if ui
                    .add_enabled(
                        can_clear,
                        role.button(egui::Button::new("Clear both locations")),
                    )
                    .clicked()
                {
                    self.clear_picker_locations = true;
                }
                if self.clear_picker_locations {
                    note(ui, "Both locations will be cleared on Save.");
                }
            }
        }
        style::reveal_focus(ui);
    }

    fn loading(&mut self, ui: &mut Ui) {
        let forward = self.forward.parse::<usize>().unwrap_or_default();
        let backward = self.backward.parse::<usize>().unwrap_or_default();
        let status = if forward == 0 && backward == 0 {
            RichText::new("Off (default)").weak()
        } else {
            RichText::new(format!("{forward} ahead · {backward} behind"))
                .color(ui.visuals().hyperlink_color)
        };
        group(ui, "Load nearby images", Some(status));
        note(
            ui,
            "Open nearby images faster in folders and selections. Loading ahead uses memory and can increase traffic on network drives.",
        );
        ui.add_space(6.);
        strip(ui, forward, backward);
        ui.add_space(9.);
        stepper(ui, "Forward", &mut self.forward, 0, count);
        stepper(ui, "Backward", &mut self.backward, 0, count);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Zero in both directions turns it off.")
                    .size(13.)
                    .weak(),
            );
            let reset = RichText::new("Reset to 0").size(13.);
            ui.add_space((ui.available_size_before_wrap().x - 84.).max(0.));
            if ui
                .add(Secondary.button(egui::Button::new(reset).frame_when_inactive(false)))
                .clicked()
            {
                self.forward = "0".into();
                self.backward = "0".into();
            }
        });
        group(
            ui,
            "Memory",
            Some(RichText::new("Applies after restart").weak()),
        );
        stepper(ui, "Image memory (MiB)", &mut self.budget, 1, budget);
        note(
            ui,
            "Windows in this process share the image budget. Separate launches have their own.",
        );
        if let Err(message) = self.edits() {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        ui.add_space(6.);
        ui.separator();
        style::switch(
            ui,
            &mut self.load_restored_tabs_on_selection,
            "Load restored tabs on selection",
        );
        note(ui, "Only the active tab loads when you restore a window.");
    }
}

fn video_notice(ui: &mut Ui) {
    let rgb = Color32::from_rgb;
    let (fill, edge, ink, accent) = if ui.visuals().dark_mode {
        (
            rgb(57, 48, 28),
            rgb(116, 92, 40),
            rgb(255, 232, 175),
            rgb(255, 201, 72),
        )
    } else {
        (
            rgb(255, 248, 224),
            rgb(226, 198, 121),
            rgb(91, 61, 8),
            rgb(164, 103, 0),
        )
    };
    egui::Frame::new()
        .fill(fill)
        .stroke((1., edge))
        .corner_radius(8)
        .inner_margin(egui::Margin { left: 36, right: 12, top: 10, bottom: 11 })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = ui.label(RichText::new("Applies after restart").size(14.).strong().color(ink));
            let center = title.rect.left_center() - vec2(16., 0.);
            let painter = ui.painter();
            painter.add(egui::Shape::closed_line(
                vec![center + vec2(0., -7.), center + vec2(8., 7.), center + vec2(-8., 7.)],
                (1.5, accent),
            ));
            painter.line_segment([center - vec2(0., 2.), center + vec2(0., 2.)], (1.6, accent));
            painter.circle_filled(center + vec2(0., 4.5), 1., accent);
            ui.add_space(4.);
            ui.label(RichText::new("Video playback and thumbnails can use extra CPU and exceed the image memory budget.").color(ink).size(13.));
        });
}

fn note(ui: &mut Ui, message: &str) {
    ui.add_space(5.);
    ui.label(RichText::new(message).weak().size(13.));
    ui.add_space(8.);
}

fn group(ui: &mut Ui, title: &str, hint: Option<RichText>) {
    ui.add_space(14.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        ui.label(
            RichText::new(title)
                .strong()
                .color(ui.visuals().text_color()),
        );
        if let Some(hint) = hint {
            let hint = hint.size(13.);
            let width = ui
                .painter()
                .layout_no_wrap(
                    hint.text().into(),
                    egui::FontId::proportional(13.),
                    Color32::WHITE,
                )
                .size()
                .x;
            ui.add_space((ui.available_size_before_wrap().x - width - 1.).max(0.));
            ui.label(hint);
        }
    });
    ui.add_space(7.);
    ui.add(egui::Separator::default().spacing(1.));
    ui.add_space(4.);
}

fn action_row(ui: &mut Ui, title: &str, width: f32, controls: impl FnOnce(&mut Ui, egui::Id)) {
    let width = width.min(ui.available_width());
    let label_width = ui
        .painter()
        .layout_no_wrap(title.into(), crate::menu::classic::font(), Color32::WHITE)
        .size()
        .x;
    let stacked = ui.available_width() < (label_width + width + 12.).max(330.);
    ui.add_space(6.);
    if stacked {
        let label = ui.label(title);
        ui.add_space(5.);
        ui.horizontal(|ui| controls(ui, label.id));
    } else {
        ui.horizontal(|ui| {
            let label = ui.label(title);
            ui.add_space(ui.available_width() - width);
            controls(ui, label.id);
        });
    }
    ui.add_space(6.);
}

fn dropdown(
    ui: &mut Ui,
    picker: egui::ComboBox<'_>,
    height: f32,
    choices: impl FnOnce(&mut Ui),
) -> egui::Response {
    // Let the styled list own the height limit so the ComboBox's built-in
    // scroll area fits the list and never needs a second scrollbar.
    picker
        .height(f32::INFINITY)
        .show_ui(ui, |ui| {
            ui.ctx().move_to_top(ui.layer_id());
            style::apply(ui);
            style::choices(ui);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(1.)
                .show_styled(ui, choices);
        })
        .response
}

fn choice<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui,
    title: &str,
    selected: &mut T,
    choices: [T; N],
    label: impl Fn(T) -> String,
) {
    action_row(ui, title, 204., |ui, label_id| {
        let picker = egui::ComboBox::from_id_salt(title)
            .selected_text(label(*selected))
            .width(ui.available_width());
        dropdown(ui, picker, ui.spacing().combo_height, |ui| {
            for value in choices {
                let item = ui.selectable_value(selected, value, label(value));
                if *selected == value {
                    style::blue_edge(ui, &item);
                }
                if item.gained_focus() {
                    item.scroll_to_me(None);
                }
            }
        })
        .labelled_by(label_id);
    });
}

fn count(text: &str) -> Result<usize, &'static str> {
    text.parse::<usize>()
        .ok()
        .filter(|n| i64::try_from(*n).is_ok())
        .ok_or("Enter a nonnegative whole count.")
}

fn budget(text: &str) -> Result<u64, &'static str> {
    text.parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && n.checked_mul(MIB).is_some())
        .ok_or("Enter a positive image budget in MiB.")
}

fn stepper<T>(
    ui: &mut Ui,
    title: &str,
    text: &mut String,
    min: u64,
    parse: fn(&str) -> Result<T, &'static str>,
) {
    action_row(ui, title, 145., |ui, label| {
        ui.spacing_mut().item_spacing.x = 5.;
        let n = text.parse::<u64>().unwrap_or_default();
        let button = |symbol| {
            Secondary
                .button(egui::Button::new(RichText::new(symbol).size(18.)).min_size(vec2(32., 30.)))
        };
        if ui
            .add_enabled(n > min, button("−"))
            .on_hover_text(format!("Decrease {title}"))
            .clicked()
        {
            *text = (n - 1).to_string();
        }
        let field = ui
            .add(
                egui::TextEdit::singleline(text)
                    .desired_width(71.)
                    .margin(egui::Margin::symmetric(4, 5))
                    .min_size(vec2(0., 30.))
                    .align(egui::Align2::CENTER_CENTER),
            )
            .labelled_by(label);
        style::field_edge(ui, &field);
        if parse(text).is_err() {
            ui.painter().rect_stroke(
                field.rect.shrink(2.),
                3.,
                (2., ui.visuals().error_fg_color),
                egui::StrokeKind::Inside,
            );
        }
        if ui
            .add(button("+"))
            .on_hover_text(format!("Increase {title}"))
            .clicked()
        {
            *text = n.saturating_add(1).to_string();
        }
    });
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
                (1.5, ui.visuals().text_color()),
                egui::StrokeKind::Inside,
            );
        }
    }
}
