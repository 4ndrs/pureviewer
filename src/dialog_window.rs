//! Immediate desktop viewports share the owning viewer’s dialog state.
use eframe::egui::{self, Context, Ui, ViewportBuilder, ViewportId};

// Keep compositor rules stable when a visible title changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dialog {
    pub title: &'static str,
    app_id: &'static str,
}

pub const MANAGER: Dialog = Dialog {
    title: "Tab Manager",
    app_id: "pureviewer-tab-manager",
};
pub const EDIT_TAB: Dialog = Dialog {
    title: "Edit Tab",
    app_id: "pureviewer-edit-tab",
};
pub const SETTINGS: Dialog = Dialog {
    title: "Settings",
    app_id: "pureviewer-settings",
};
pub const ABOUT: Dialog = Dialog {
    title: "About PureViewer",
    app_id: "pureviewer-about",
};
pub const OPEN_FOLDER: Dialog = Dialog {
    title: "Open Folder",
    app_id: "pureviewer-open-folder",
};
pub const ADD_FOLDERS: Dialog = Dialog {
    title: "Add Folders",
    app_id: "pureviewer-add-folders",
};
pub const CUSTOM_COLOR: Dialog = Dialog {
    title: "Custom Color",
    app_id: "pureviewer-custom-color",
};

pub fn separate(ctx: &Context) -> bool {
    !ctx.embed_viewports()
}

#[cfg(target_os = "macos")]
pub fn appkit(ctx: &Context) -> bool {
    !cfg!(test) && separate(ctx)
}

pub fn unified(ctx: &Context) -> bool {
    cfg!(any(target_os = "macos", target_os = "linux")) && separate(ctx)
}

pub fn window<T>(
    ctx: &Context,
    dialog: Dialog,
    size: [f32; 2],
    resizable: bool,
    mut draw: impl FnMut(&mut Ui) -> T,
) -> Option<T> {
    let Dialog { title, app_id } = dialog;
    let merged = unified(ctx);
    let owner = ctx.viewport_id();
    let id = ViewportId::from_hash_of((owner, "dialog", title, merged));
    #[cfg(target_os = "linux")]
    let (id, size) = present_dialog(ctx, id, size);
    let mut builder = ViewportBuilder::default()
        .with_title(title)
        .with_app_id(app_id)
        .with_decorations(!cfg!(target_os = "linux"))
        .with_active(true)
        .with_inner_size(size)
        .with_resizable(resizable)
        .with_maximize_button(resizable)
        .with_minimize_button(false);
    #[cfg(target_os = "linux")]
    {
        builder = builder.with_transparent(true);
    }
    if merged && cfg!(target_os = "macos") {
        builder = builder
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_titlebar_buttons_shown(true)
            .with_has_shadow(true)
            .with_transparent(false);
    }
    if resizable {
        builder = builder.with_min_inner_size(if dialog == MANAGER {
            [405., 358.]
        } else if merged {
            [624., 410.]
        } else {
            [430., 320.]
        });
    }
    // Center at creation. Subsequent position changes belong to the desktop.
    if !ctx.input(|i| i.raw.viewports.contains_key(&id))
        && let Some(rect) = ctx.input(|i| i.viewport().inner_rect)
    {
        let mut origin = rect.center() - egui::Vec2::from(size) * 0.5;
        origin.y = origin.y.max(38.);
        builder = builder.with_position(origin);
    }
    let refocus = ctx.input(|i| i.pointer.any_pressed());
    let out = ctx.show_viewport_immediate(id, builder, |ui, _| {
        let c = ui.ctx().clone();
        if refocus {
            c.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ui.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        repeat: true,
                        ..
                    }
                )
            })
        });
        if ui.input(|i| i.viewport().close_requested()) {
            return None;
        }
        ui.painter()
            .rect_filled(c.content_rect(), 0., crate::dialog::frame(&c).fill);
        let result = ui.scope_builder(egui::UiBuilder::new().closable(), |ui| draw(ui));
        #[cfg(target_os = "linux")]
        {
            // Keep the entire header draggable, clear of the first input in each panel.
            let height = match dialog {
                MANAGER => 55.,
                SETTINGS | OPEN_FOLDER | ADD_FOLDERS | EDIT_TAB => 46.,
                _ => 36.,
            };
            if linux_header(ui, height, resizable) {
                return None;
            }
        }
        let close_shortcut = !c.text_edit_focused()
            && !c.memory(|m| m.top_modal_layer().is_some())
            && !egui::Popup::is_any_open(&c)
            && c.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key {
                key: egui::Key::W, modifiers, pressed: true, repeat: false, ..
            } if modifiers.matches_exact(egui::Modifiers::COMMAND))
                })
            });
        if result.response.should_close() || close_shortcut {
            None
        } else {
            Some(result.inner)
        }
    });
    if out.is_none() {
        ctx.request_repaint_of(owner);
    }
    out
}

// winit's Wayland focus request is a no-op. On a blocked owner press,
// ask the compositor to present the same dialog draft in a fresh window.
// Keep the original window identity throughout normal child interactions.
#[cfg(any(target_os = "linux", test))]
fn present_dialog(ctx: &Context, base: ViewportId, initial: [f32; 2]) -> (ViewportId, [f32; 2]) {
    let (current, size) = ctx
        .data(|d| d.get_temp::<(ViewportId, [f32; 2])>(base.0))
        .unwrap_or((base, initial));
    let Some(info) = ctx.input(|i| i.raw.viewports.get(&current).cloned()) else {
        return (current, size);
    };
    if info.close_requested() || !ctx.input(|i| i.pointer.any_pressed()) {
        return (current, size);
    }
    let next = (
        ViewportId::from_hash_of((base, ctx.cumulative_frame_nr())),
        info.inner_rect.map_or(size, |rect| rect.size().into()),
    );
    ctx.data_mut(|d| d.insert_temp(base.0, next));
    next
}

#[cfg(any(target_os = "linux", test))]
fn linux_header(ui: &mut Ui, height: f32, resizable: bool) -> bool {
    use egui::{CursorIcon, Rect, Sense, Stroke, ViewportCommand, pos2, vec2};

    let bounds = ui.ctx().content_rect();
    let pressed_inside = ui.input(|input| {
        input.pointer.primary_pressed()
            && input
                .pointer
                .press_origin()
                .is_some_and(|pos| crate::window::border::contains(bounds, pos))
    });
    let center = pos2(bounds.right() - 22., bounds.top() + height * 0.5);
    let button = Rect::from_center_size(center, vec2(32., 32.));
    let strip = Rect::from_min_max(bounds.min, pos2(button.left(), bounds.top() + height));
    let drag = ui
        .interact(strip, ui.scope_id().with("window move"), Sense::drag())
        .on_hover_cursor(CursorIcon::Grab);
    if drag.is_pointer_button_down_on() && pressed_inside {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let close = ui.interact(button, ui.scope_id().with("window close"), Sense::click());
    close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let visuals = ui.visuals();
    let ink = visuals.text_color();
    let paint = ui.painter();
    let alpha = if close.is_pointer_button_down_on() {
        0.25
    } else if close.hovered() || close.has_focus() {
        0.17
    } else {
        0.09
    };
    paint.circle_filled(center, 12., ink.gamma_multiply(alpha));
    for d in [vec2(4., 4.), vec2(4., -4.)] {
        paint.line_segment([center - d, center + d], Stroke::new(1.65, ink));
    }
    if resizable {
        let corner = bounds.right_bottom();
        let grip = ui
            .interact(
                Rect::from_min_max(corner - vec2(15., 15.), corner),
                ui.scope_id().with("resize dialog"),
                Sense::drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeNwSe);
        if grip.is_pointer_button_down_on() && pressed_inside {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(
                egui::ResizeDirection::SouthEast,
            ));
        }
        for d in [9., 13.] {
            paint.line_segment(
                [corner - vec2(d, 5.), corner - vec2(5., d)],
                Stroke::new(1.2, ink.gamma_multiply(0.5)),
            );
        }
    }
    crate::window::border::paint(ui.ctx(), true);
    close.clicked()
        && close
            .interact_pointer_pos()
            .is_none_or(|pos| crate::window::border::contains(bounds, pos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_ui::TestContext;
    use egui::{Event, PointerButton, Rect, ViewportCommand, pos2, vec2};

    #[test]
    fn color_dialog_consumes_a_secondary_press_in_the_blocked_viewer() {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let mut canvas = crate::background::Canvas::new(
            false,
            pureviewer::preferences::Background::Black,
            [0; 3],
            None,
        );
        canvas.open(&ctx);
        let click = Event::PointerButton {
            pos: pos2(12., 16.),
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Default::default(),
        };
        ctx.test_ui(
            egui::RawInput {
                events: vec![click],
                ..Default::default()
            },
            |_| {
                canvas.interact(&ctx);
                assert!(canvas.editing());
                assert!(crate::menu::secondary_press(&ctx).is_none());
            },
        );
    }

    // egui installs this renderer for the lifetime of the calling thread.
    fn close_dialog_on_render() {
        Context::set_immediate_viewport_renderer(|ctx, viewport| {
            let mut input = egui::RawInput {
                viewport_id: viewport.ids.this,
                ..Default::default()
            };
            input
                .viewports
                .entry(viewport.ids.this)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
            ctx.run_ui(input, viewport.viewport_ui_cb)
                .textures_delta
                .clear();
        });
    }

    #[test]
    fn wayland_app_ids_distinguish_the_viewer_and_each_detached_dialog() {
        use crate::{menu::Menu, settings};
        assert_eq!(
            crate::base_viewport().unwrap().app_id.as_deref(),
            Some("pureviewer")
        );

        std::thread::spawn(|| {
            close_dialog_on_render();
            let check = |title: &str, id: &str, show: fn(&Context)| {
                let ctx = Context::default();
                ctx.set_embed_viewports(false);
                let frame = ctx.test_ui(Default::default(), |_| show(&ctx));
                let dialog = frame
                    .viewport_output
                    .values()
                    .find(|v| v.builder.title.as_deref() == Some(title))
                    .unwrap_or_else(|| panic!("missing {title}"));
                assert_eq!(dialog.builder.app_id.as_deref(), Some(id), "{title}");
            };
            check("Settings", "pureviewer-settings", |ctx| {
                settings::Dialog::open(ctx, None).show(
                    ctx,
                    None,
                    settings::Pending {
                        thumbnail: false,
                        sort: false,
                    },
                    || async { None },
                );
            });
            check("About PureViewer", "pureviewer-about", |ctx| {
                let mut menu = Menu::default();
                menu.open_about(ctx);
                menu.show(ctx, false);
            });
            check("Open Folder", "pureviewer-open-folder", |ctx| {
                let mut menu = Menu::default();
                menu.folder_options(ctx);
                menu.show(ctx, false);
            });
            check("Add Folders", "pureviewer-add-folders", |ctx| {
                let mut menu = Menu::default();
                menu.add_folder_options(ctx);
                menu.show(ctx, false);
            });
            check("Custom Color", "pureviewer-custom-color", |ctx| {
                let mut canvas = crate::background::Canvas::new(
                    false,
                    pureviewer::preferences::Background::Black,
                    [0; 3],
                    None,
                );
                canvas.open(ctx);
                canvas.interact(ctx);
            });
        })
        .join()
        .unwrap();
    }

    #[test]
    fn closing_the_about_viewport_releases_its_owner() {
        std::thread::spawn(|| {
            close_dialog_on_render();
            let ctx = Context::default();
            ctx.set_embed_viewports(false);
            let mut menu = crate::menu::Menu::default();
            menu.open_about(&ctx);
            let mut action = None;
            ctx.test_ui(Default::default(), |_| {
                action = action.or_else(|| menu.show(&ctx, false));
            });
            assert_eq!(action, Some(crate::menu::Action::AboutClosed));
            assert!(!menu.is_open());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn only_a_press_in_the_blocked_viewer_reorders_an_existing_dialog() {
        let ctx = Context::default();
        let base = ViewportId::from_hash_of("Settings");
        let initial = [724., 535.];
        let frame = |id, pressed: Option<bool>| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(id).or_default().inner_rect =
                Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(860., 640.)));
            if let Some(pressed) = pressed {
                input.events.push(Event::PointerButton {
                    pos: pos2(20., 25.),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let mut result = None;
            ctx.test_ui(input, |_| {
                let presented = present_dialog(&ctx, base, initial);
                assert_eq!(present_dialog(&ctx, base, initial), presented);
                result = Some(presented);
            });
            result.unwrap()
        };
        assert_eq!(frame(base, None), (base, initial));
        let next = frame(base, Some(true));
        assert_ne!(next.0, base);
        assert_eq!(next.1, [860., 640.]);
        assert_eq!(frame(next.0, Some(false)), next);
        assert_eq!(frame(next.0, None), next);
    }

    #[test]
    fn linux_dialog_outline_matches_the_gallery_in_both_themes() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = Context::default();
            ctx.set_theme(theme);
            let gallery = crate::gallery::Gallery::new(None, crate::memory::Budget::new(1 << 20));
            let outline = |dialog| {
                let out = ctx.test_ui(Default::default(), |ui| {
                    if dialog {
                        linux_header(ui, 40., false);
                    } else {
                        crate::gallery_frame::paint(&ctx, gallery.window_frame(&ctx, true));
                    }
                });
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect == ctx.content_rect() && !r.stroke.is_empty() =>
                        {
                            Some((r.corner_radius, r.stroke, r.stroke_kind))
                        }
                        _ => None,
                    })
                    .expect("window outline")
            };
            assert_eq!(outline(true), outline(false));
        }
    }

    #[test]
    fn header_moves_on_press_but_close_requires_a_click_and_content_is_untouched() {
        let resize = ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast);
        for (pos, moves, closes, resizes) in [
            (pos2(140., 20.), true, false, false),
            (pos2(278., 20.), false, true, false),
            (pos2(140., 55.), false, false, false),
            (pos2(293., 393.), false, false, true),
            (pos2(1., 1.), false, false, false),
            (pos2(299., 399.), false, false, false),
        ] {
            let ctx = Context::default();
            let frame = |pressed: Option<bool>, expected_close| {
                let mut events = vec![Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let out = ctx.test_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300., 400.))),
                        events,
                        ..Default::default()
                    },
                    |ui| assert_eq!(linux_header(ui, 40., true), expected_close),
                );
                let commands = &out.viewport_output[&ViewportId::ROOT].commands;
                assert_eq!(
                    commands.contains(&resize),
                    resizes && pressed == Some(true),
                    "{pos:?}"
                );
                commands.contains(&ViewportCommand::StartDrag)
            };
            assert!(!frame(None, false));
            assert_eq!(frame(Some(true), false), moves);
            assert!(!frame(Some(false), closes));
        }
    }
}
