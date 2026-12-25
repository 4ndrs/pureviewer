//! Draw a reduced still from its existing egui texture.
use crate::memory::{Budget, Reservation};
use eframe::{
    egui, egui_glow,
    glow::{self, HasContext},
};
use std::sync::{Arc, OnceLock};

pub struct Mipmaps {
    pub hold: Reservation,
    generated: Arc<OnceLock<bool>>,
}

pub struct Sampling {
    tap: f32,
    mipmaps: Option<Arc<OnceLock<bool>>>,
}

impl Sampling {
    pub fn new(
        scale: f32,
        [mut width, mut height]: [usize; 2],
        budget: &Budget,
        headroom: u64,
        levels: &mut Option<Mipmaps>,
    ) -> Option<Self> {
        // A discarded pass may have reserved levels but never drawn them.
        if scale >= 0.5 && levels.as_ref().is_some_and(|m| m.generated.get().is_none()) {
            *levels = None;
        }
        if scale >= 0.8 {
            return None;
        }
        let mut mipmaps = None;
        if scale < 0.5 {
            if levels.is_none() {
                let mut bytes = 0;
                while width > 1 || height > 1 {
                    width = (width / 2).max(1);
                    height = (height / 2).max(1);
                    bytes += (width * height) as u64 * 4;
                }
                *levels = Some(Mipmaps {
                    hold: budget.with_headroom(headroom).try_reserve(bytes).ok()?,
                    generated: Arc::default(),
                });
            }
            let generated = &levels.as_ref()?.generated;
            if generated.get() == Some(&false) {
                return None;
            }
            mipmaps = Some(generated.clone());
        }
        // Taper the sample offsets to zero before switching back to egui.
        let fade = ((0.8 - scale) / 0.1).clamp(0., 1.);
        Some(Self {
            tap: ((1. - scale) * 0.5).min(0.25) * fade,
            mipmaps,
        })
    }
}

// One painter and GL context serve all eframe viewports.
#[derive(Clone, Copy)]
pub struct Filter {
    program: glow::Program,
    vao: glow::VertexArray,
    corners: glow::UniformLocation,
    tap: glow::UniformLocation,
}

impl Filter {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return None;
        }
        // SAFETY: eframe makes the painter's context current for creation.
        unsafe {
            let program = gl.create_program().ok()?;
            let result = (|| {
                for (kind, source) in [
                    (glow::VERTEX_SHADER, include_str!("downscale/vertex.glsl")),
                    (
                        glow::FRAGMENT_SHADER,
                        include_str!("downscale/fragment.glsl"),
                    ),
                ] {
                    let shader = gl.create_shader(kind).ok()?;
                    gl.shader_source(
                        shader,
                        &format!("{}{source}", version.version_declaration()),
                    );
                    gl.compile_shader(shader);
                    gl.attach_shader(program, shader);
                    gl.delete_shader(shader);
                    if !gl.get_shader_compile_status(shader) {
                        return None;
                    }
                }
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    return None;
                }
                Some(Self {
                    program,
                    corners: gl.get_uniform_location(program, "corners[0]")?,
                    tap: gl.get_uniform_location(program, "tap")?,
                    vao: gl.create_vertex_array().ok()?,
                })
            })();
            if result.is_none() {
                gl.delete_program(program);
            }
            result
        }
    }

    pub fn destroy(self, gl: &glow::Context) {
        // SAFETY: called once on application exit with the same context.
        unsafe {
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.program);
        }
    }

    pub fn paint(self, ctx: &egui::Context, mesh: egui::Mesh, sampling: Sampling) -> egui::Shape {
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            let Some(texture) = painter.texture(mesh.texture_id) else {
                return;
            };
            // Use the entire viewport so panning never stretches the clipped
            // portion of the image. Keep egui's scissor and alpha blending.
            let mut corners = [[0.; 4]; 4];
            for (dst, vertex) in corners.iter_mut().zip(&mesh.vertices) {
                let pos = (vertex.pos - info.viewport.min) / info.viewport.size();
                *dst = [pos.x * 2. - 1., 1. - pos.y * 2., vertex.uv.x, vertex.uv.y];
            }
            let gl = painter.gl();
            // SAFETY: the painter owns this texture through the callback and
            // restores its program and VAO afterwards. Its active unit is 0.
            unsafe {
                let previous = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                let mut tap = sampling.tap;
                if let Some(generated) = &sampling.mipmaps {
                    // A discarded egui pass need never reach the renderer.
                    // Generate once, only after this texture has been uploaded.
                    if *generated.get_or_init(|| {
                        gl.generate_mipmap(glow::TEXTURE_2D);
                        gl.get_error() == glow::NO_ERROR
                    }) {
                        gl.tex_parameter_i32(
                            glow::TEXTURE_2D,
                            glow::TEXTURE_MIN_FILTER,
                            glow::LINEAR_MIPMAP_LINEAR as i32,
                        );
                    } else {
                        // Draw this frame linearly. Keep the reservation until
                        // retirement in case the driver allocated partial levels.
                        tap = 0.;
                    }
                }
                gl.use_program(Some(self.program));
                gl.bind_vertex_array(Some(self.vao));
                gl.uniform_4_f32_slice(Some(&self.corners), corners.as_flattened());
                gl.uniform_1_f32(Some(&self.tap), tap);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                if sampling.mipmaps.is_some() {
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR as i32,
                    );
                }
                gl.bind_texture(glow::TEXTURE_2D, previous);
            }
        });
        egui::PaintCallback {
            rect: ctx.viewport_rect(),
            callback: Arc::new(callback),
        }
        .into()
    }
}
