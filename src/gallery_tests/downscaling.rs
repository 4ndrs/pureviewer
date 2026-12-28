// Exercise the complete image-view paint path without a window or display.
use super::rotation_probe::phase;
use super::*;
use eframe::{
    egui_glow::Painter,
    glow::{self, HasContext},
};
use std::{ptr::null_mut, sync::Arc};

fn offscreen(test: impl FnOnce(&mut Painter)) {
    // SAFETY: this test owns a CGL context and its framebuffer on this thread.
    unsafe {
        phase("choose pixel format");
        let attributes = [cgl::kCGLPFAOpenGLProfile, 0x3200, 0]; // 3.2 core
        let mut format = null_mut();
        let mut count = 0;
        assert_eq!(
            cgl::CGLChoosePixelFormat(attributes.as_ptr(), &mut format, &mut count),
            0
        );
        phase("create context");
        let mut context = null_mut();
        assert_eq!(cgl::CGLCreateContext(format, null_mut(), &mut context), 0);
        cgl::CGLReleasePixelFormat(format);
        let previous = cgl::CGLGetCurrentContext();
        phase("bind context");
        assert_eq!(cgl::CGLSetCurrentContext(context), 0);
        phase("load GL");
        let gl = Arc::new(glow::Context::from_loader_function_cstr(|name| {
            libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()).cast_const()
        }));
        phase("framebuffer");
        let buffer = gl.create_renderbuffer().unwrap();
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, 512, 512);
        let framebuffer = gl.create_framebuffer().unwrap();
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.framebuffer_renderbuffer(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::RENDERBUFFER,
            Some(buffer),
        );
        assert_eq!(
            gl.check_framebuffer_status(glow::FRAMEBUFFER),
            glow::FRAMEBUFFER_COMPLETE
        );
        phase("create painter");
        let mut painter = Painter::new(gl.clone(), "", None, true).unwrap();
        phase("fixture");
        test(&mut painter);
        phase("destroy painter");
        painter.destroy();
        phase("delete buffers");
        gl.delete_framebuffer(framebuffer);
        gl.delete_renderbuffer(buffer);
        phase("restore context");
        assert_eq!(cgl::CGLSetCurrentContext(previous), 0);
        phase("destroy context");
        assert_eq!(cgl::CGLDestroyContext(context), 0);
        phase("context gone");
    }
}

fn paint(
    ctx: &egui::Context,
    viewer: &mut Viewer,
    painter: &mut Painter,
    side: u32,
) -> egui::ColorImage {
    paint_key(ctx, viewer, painter, side, None)
}

fn paint_key(
    ctx: &egui::Context,
    viewer: &mut Viewer,
    painter: &mut Painter,
    side: u32,
    key: Option<Key>,
) -> egui::ColorImage {
    let events = key
        .into_iter()
        .flat_map(|key| {
            [true, false].map(|pressed| Event::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: Default::default(),
            })
        })
        .collect();
    // A logical half-size target is actual size on this display.
    let size = egui::vec2(side as f32, side as f32) / 2.;
    let mut input = egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(2.);
    phase("draw");
    let mut output = ctx.run_ui(input, |ui| viewer.draw(ui, None));
    assert_eq!(output.pixels_per_point, 2.);
    phase("tessellate");
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    phase("paint");
    painter.clear([side; 2], [0.; 4]);
    painter.paint_and_update_textures(
        [side; 2],
        output.pixels_per_point,
        &primitives,
        &mut output.textures_delta,
    );
    phase("readback");
    let frame = painter.read_screen_rgba([side; 2]);
    phase("frame ready");
    frame
}

#[test]
fn fine_stripes_average_when_shrunk_and_return_intact_at_actual_size() {
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.filter = crate::downscale::Filter::new(painter.gl());
        let stripes = egui::ColorImage::new(
            [256; 2],
            [
                Color32::WHITE,
                Color32::BLACK,
                Color32::BLACK,
                Color32::BLACK,
            ]
            .repeat(256 * 64),
        );
        let budget = memory::Budget::new(4 << 20);
        v.loader = loader::immediate(Ok((
            stripes.clone(),
            budget.reserve(256 * 256 * 16).unwrap(),
            Default::default(),
        )));
        let small = paint(&ctx, &mut v, painter, 64);
        // Every four-pixel span is one quarter white. A single bilinear
        // sample sees only the middle two black pixels.
        assert!(
            (63..=65).contains(&small[(32, 32)].r()),
            "{:?}",
            small[(32, 32)]
        );
        let full = paint_key(&ctx, &mut v, painter, 256, Some(Key::Num1));
        assert_eq!(
            &full.pixels()[256 * 128..256 * 129],
            &stripes.pixels()[256 * 128..256 * 129]
        );
        eframe::App::on_exit(&mut v, Some(painter.gl()));
    });
}

#[test]
fn eighth_size_preserves_foreground_headroom_and_retires_mips_with_the_texture() {
    offscreen(|painter| {
        const DECODE: u64 = 256 * 256 * 16;
        const DISPLAY: u64 = 256 * 256 * 8;
        const MIPS: u64 = 87380; // RGBA levels from 128² down to 1²
        for (extra, expected, charge) in [(MIPS, 32, MIPS), (MIPS - 1, 0, 0)] {
            let ctx = egui::Context::default();
            let mut v = viewer(&ctx, None);
            v.filter = crate::downscale::Filter::new(painter.gl());
            let mut pixels = vec![Color32::BLACK; 256 * 256];
            for pixel in pixels.iter_mut().step_by(8) {
                *pixel = Color32::WHITE;
            }
            let budget = memory::Budget::new(DISPLAY + DECODE + extra);
            let used = || budget.try_reserve(budget.limit()).err().unwrap_or_default();
            v.loader = loader::immediate(Ok((
                egui::ColorImage::new([256; 2], pixels),
                budget.reserve(DECODE).unwrap(),
                Default::default(),
            )));
            paint(&ctx, &mut v, painter, 128);
            assert_eq!(used(), DISPLAY);
            for _ in 0..2 {
                let small = paint(&ctx, &mut v, painter, 32);
                assert_eq!(used(), DISPLAY + charge);
                assert!(small[(16, 16)].r().abs_diff(expected) <= 1);
            }
            paint(&ctx, &mut v, painter, 256);
            assert_eq!(used(), DISPLAY + charge);
            v.loader.clear(&ctx);
            paint(&ctx, &mut v, painter, 256);
            assert_eq!(used(), DISPLAY + charge);
            paint(&ctx, &mut v, painter, 256);
            assert_eq!(used(), 0);
            eframe::App::on_exit(&mut v, Some(painter.gl()));
        }
    });
}

#[test]
fn rapid_navigation_shows_only_the_current_still_without_more_decodes() {
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = OpenPaths::new("one".into(), vec!["two".into()], Depth::Shallow)
            .open(&Default::default())
            .map(Some);
        v.prefetch = [1, 1];
        v.filter = crate::downscale::Filter::new(painter.gl());
        let (loader, requests) = loader::controlled_neighbors();
        v.loader = loader;
        let budget = memory::Budget::new(4 << 20);
        paint(&ctx, &mut v, painter, 32);
        for (path, color) in [("one", Color32::BLUE), ("two", Color32::RED)] {
            let (request, _, send) = requests.try_recv().unwrap();
            assert_eq!(request, PathBuf::from(path));
            let mut pixels = vec![Color32::BLACK; 256 * 256];
            for pixel in pixels.iter_mut().step_by(8) {
                *pixel = color;
            }
            send.send(Ok((
                egui::ColorImage::new([256; 2], pixels),
                budget.reserve(256 * 256 * 16).unwrap(),
                Default::default(),
            )))
            .unwrap();
            paint(&ctx, &mut v, painter, 32);
        }
        let mut peak = 0;
        for _ in 0..8 {
            for (key, channel) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 2)] {
                let frame = paint_key(&ctx, &mut v, painter, 32, Some(key));
                let pixel = frame[(16, 16)].to_array();
                assert!(pixel[channel].abs_diff(32) <= 1, "{pixel:?}");
                assert_eq!(pixel[2 - channel], 0);
                assert!(requests.try_recv().is_err());
                peak = peak.max(budget.try_reserve(budget.limit()).err().unwrap());
            }
        }
        // Exactly two decoded images, two textures and their mip chains
        // overlap until each frame's texture frees have been processed.
        assert_eq!(peak, 2 * (256 * 256 * 8 + 87380));
        eframe::App::on_exit(&mut v, Some(painter.gl()));
    });
}

#[test]
fn rotated_translucent_still_keeps_its_colors_and_fitted_bounds() {
    let _watch = rotation_probe::watch_rotation();
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.filter = crate::downscale::Filter::new(painter.gl());
        v.background = background::Canvas::new(
            true,
            pureviewer::preferences::Background::Transparent,
            [0; 3],
            None,
        );
        let red = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
        let mut pixels = vec![red; 256 * 128];
        pixels[256 * 64..].fill(Color32::BLUE);
        let budget = memory::Budget::new(4 << 20);
        v.loader = loader::immediate(Ok((
            egui::ColorImage::new([256, 128], pixels),
            budget.reserve(256 * 128 * 16).unwrap(),
            Default::default(),
        )));
        phase("landscape");
        let landscape = paint(&ctx, &mut v, painter, 64);
        assert_eq!(landscape[(32, 8)], Color32::TRANSPARENT);
        assert_eq!(landscape[(32, 24)], red);
        phase("portrait");
        let portrait = paint_key(&ctx, &mut v, painter, 64, Some(Key::R));
        assert_eq!(portrait[(8, 32)], Color32::TRANSPARENT);
        assert_eq!(portrait[(24, 32)], Color32::BLUE);
        assert_eq!(portrait[(40, 32)], red);
        assert_eq!(portrait[(56, 32)], Color32::TRANSPARENT);
        phase("exit viewer");
        eframe::App::on_exit(&mut v, Some(painter.gl()));
    });
    phase("rotation done");
}

#[test]
fn gallery_clips_all_four_corners_at_retina_scale_without_insetting_tiles() {
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let image = paint_key(&ctx, &mut v, painter, 256, Some(Key::G));
        for x in [0, 255] {
            for y in [0, 255] {
                assert_eq!(image[(x, y)].a(), 0, "corner at {x},{y}");
            }
            assert_eq!(image[(x, 128)].a(), 255);
            assert_eq!(image[(128, x)].a(), 255);
        }
        // 14 points = 28 physical pixels. The diagonal crosses the arc at 8.2.
        assert_eq!(image[(6, 6)].a(), 0);
        assert_eq!(image[(11, 11)].a(), 255);
    });
}

#[test]
fn full_window_tile_keeps_only_the_gallery_frame_at_retina_scale() {
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let image = paint_key(&ctx, &mut v, painter, 256, Some(Key::G));
        for x in [3, 252] {
            assert_eq!(image[(x, 128)], image[(128, 112)]);
            assert_eq!(image[(128, x)], image[(128, 112)]);
        }
        assert_ne!(image[(0, 128)], image[(3, 128)]);
    });
}

#[test]
fn top_left_highlight_keeps_both_interior_edges_and_their_contrast_at_retina_scale() {
    offscreen(|painter| {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.apply_thumbnail_size(128);
        let image = paint_key(&ctx, &mut v, painter, 512, Some(Key::G));
        // Two 126-point squares and a 4-point gap span the window.
        let fill = image[(80, 80)];
        for horizontal in [false, true] {
            let at = |i| {
                if horizontal {
                    image[(i, 80)]
                } else {
                    image[(80, i)]
                }
            };
            assert_eq!(at(3), fill);
            assert_eq!(at(5), fill);
            assert_eq!(at(246), ctx.global_style().visuals.extreme_bg_color);
            assert_eq!(at(250), Color32::LIGHT_GRAY);
            assert_eq!(at(254), Color32::BLACK);
        }
    });
}
