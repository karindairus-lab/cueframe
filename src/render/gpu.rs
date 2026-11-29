use super::light::{GpuBeam, GpuLaser, GpuSprite};
use super::{optics, Projection, V};
use eframe::glow::{self, HasContext};
use std::collections::HashMap;
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub mat: f32,
}

pub struct GpuArtQuad {
    pub origin: V,
    pub right: V,
    pub down: V,
    pub brightness: f32,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub shape: crate::stage_tools::LedShape,
}

pub struct GpuFrameInput {
    pub pj: Projection,
    pub grid: bool,
    pub time: f32,
    pub static_rev: u64,
    pub static_verts: Arc<Vec<GpuVertex>>,
    pub dynamic_verts: Vec<GpuVertex>,
    pub arts: Vec<GpuArtQuad>,
    pub beams: Vec<GpuBeam>,
    pub sprites: Vec<GpuSprite>,
    pub lasers: Vec<GpuLaser>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PosVertex {
    pos: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ArtVertex {
    pos: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SpriteVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    meta: [f32; 2],
}

pub struct GpuStage {
    gl: Arc<glow::Context>,
    empty_vao: glow::VertexArray,
    mesh_vao: glow::VertexArray,
    static_vbo: glow::Buffer,
    static_count: i32,
    static_rev: u64,
    dyn_vbo: glow::Buffer,
    pos_vao: glow::VertexArray,
    pos_vbo: glow::Buffer,
    art_vao: glow::VertexArray,
    art_vbo: glow::Buffer,
    art_tex: glow::Texture,
    sprite_vao: glow::VertexArray,
    sprite_vbo: glow::Buffer,
    fbo: Option<glow::Framebuffer>,
    color_tex: Option<glow::Texture>,
    depth_tex: Option<glow::Texture>,
    fbo_size: [i32; 2],
    bloom_fbo: [Option<glow::Framebuffer>; 2],
    bloom_tex: [Option<glow::Texture>; 2],
    bloom_size: [i32; 2],
    gobo_textures: [Option<glow::Texture>; 14],
    custom_gobos: HashMap<u64, glow::Texture>,
    prog_ground: glow::Program,
    prog_mesh: glow::Program,
    prog_art: glow::Program,
    prog_beam: glow::Program,
    prog_pool: glow::Program,
    prog_sprite: glow::Program,
    prog_blur: glow::Program,
    prog_resolve: glow::Program,
}

// Safety: GpuStage is only accessed on the GL main thread via eframe PaintCallback.
unsafe impl Send for GpuStage {}
unsafe impl Sync for GpuStage {}

impl GpuStage {
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        unsafe {
            let empty_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let mesh_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let static_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let dyn_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let pos_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let pos_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let art_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let art_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let art_tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(art_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let sprite_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let sprite_vbo = gl.create_buffer().map_err(|e| e.to_string())?;

            let prog_ground = compile_program(&gl, FULLSCREEN_VERT, GROUND_FRAG)?;
            let prog_mesh = compile_program(&gl, MESH_VERT, MESH_FRAG)?;
            let prog_art = compile_program(&gl, ART_VERT, ART_FRAG)?;
            let prog_beam = compile_program(&gl, POS_VERT, BEAM_FRAG)?;
            let prog_pool = compile_program(&gl, POS_VERT, POOL_FRAG)?;
            let prog_sprite = compile_program(&gl, SPRITE_VERT, SPRITE_FRAG)?;
            let prog_blur = compile_program(&gl, FULLSCREEN_VERT, BLUR_FRAG)?;
            let prog_resolve = compile_program(&gl, FULLSCREEN_VERT, RESOLVE_FRAG)?;

            Ok(Self {
                gl,
                empty_vao,
                mesh_vao,
                static_vbo,
                static_count: 0,
                static_rev: u64::MAX,
                dyn_vbo,
                pos_vao,
                pos_vbo,
                art_vao,
                art_vbo,
                art_tex,
                sprite_vao,
                sprite_vbo,
                fbo: None,
                color_tex: None,
                depth_tex: None,
                fbo_size: [0, 0],
                bloom_fbo: [None, None],
                bloom_tex: [None, None],
                bloom_size: [0, 0],
                gobo_textures: [const { None }; 14],
                custom_gobos: HashMap::new(),
                prog_ground,
                prog_mesh,
                prog_art,
                prog_beam,
                prog_pool,
                prog_sprite,
                prog_blur,
                prog_resolve,
            })
        }
    }

    unsafe fn ensure_fbo(&mut self, w: i32, h: i32) {
        let bw = (w / 2).max(1);
        let bh = (h / 2).max(1);
        if self.fbo_size != [w, h] || self.fbo.is_none() {
            let gl = &self.gl;
            if let Some(f) = self.fbo.take() { gl.delete_framebuffer(f); }
            if let Some(t) = self.color_tex.take() { gl.delete_texture(t); }
            if let Some(t) = self.depth_tex.take() { gl.delete_texture(t); }

            let color_tex = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(color_tex));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, w, h, 0, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(None));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let depth_tex = gl.create_texture().unwrap();
            gl.bind_texture(glow::TEXTURE_2D, Some(depth_tex));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, w, h, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let fbo = gl.create_framebuffer().unwrap();
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_tex), 0);
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth_tex), 0);

            self.fbo = Some(fbo);
            self.color_tex = Some(color_tex);
            self.depth_tex = Some(depth_tex);
            self.fbo_size = [w, h];
        }
        if self.bloom_size != [bw, bh] || self.bloom_fbo[0].is_none() {
            let gl = &self.gl;
            for i in 0..2 {
                if let Some(f) = self.bloom_fbo[i].take() { gl.delete_framebuffer(f); }
                if let Some(t) = self.bloom_tex[i].take() { gl.delete_texture(t); }
                let tex = gl.create_texture().unwrap();
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, bw, bh, 0, glow::RGBA, glow::FLOAT, glow::PixelUnpackData::Slice(None));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                let fbo = gl.create_framebuffer().unwrap();
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                self.bloom_fbo[i] = Some(fbo);
                self.bloom_tex[i] = Some(tex);
            }
            self.bloom_size = [bw, bh];
        }
    }

    unsafe fn gobo_texture(&mut self, beam: &GpuBeam) -> Option<glow::Texture> {
        let g = beam.gobo_id?;
        if let Some(custom) = &beam.custom {
            if let Some(mask) = custom.mask() {
                let key = custom.key();
                if let Some(&tex) = self.custom_gobos.get(&key) {
                    return Some(tex);
                }
                let tex = upload_mask_tex(&self.gl, &mask.pixels);
                self.custom_gobos.insert(key, tex);
                return Some(tex);
            }
        }
        let idx = g.min(13);
        if let Some(tex) = self.gobo_textures[idx] {
            return Some(tex);
        }
        let mask = optics::mask(idx);
        let tex = upload_mask_tex(&self.gl, &mask.pixels);
        self.gobo_textures[idx] = Some(tex);
        Some(tex)
    }

    pub fn paint(&mut self, vp_x: i32, vp_y: i32, vp_w: i32, vp_h: i32, frame: &GpuFrameInput) {
        if vp_w <= 0 || vp_h <= 0 { return; }
        unsafe {
            let prev_fbo_raw = self.gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let prev_fbo = std::num::NonZeroU32::new(prev_fbo_raw as u32).map(glow::NativeFramebuffer);
            let was_scissor = self.gl.is_enabled(glow::SCISSOR_TEST);

            self.ensure_fbo(vp_w, vp_h);
            let gl_ctx = self.gl.clone();
            let gl = gl_ctx.as_ref();
            gl.bind_framebuffer(glow::FRAMEBUFFER, self.fbo);
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, vp_w, vp_h);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            let pj = frame.pj;
            let aspect = vp_w as f32 / vp_h as f32;
            let tan_half = (25.0_f32.to_radians()).tan();
            let near = 0.1_f32;
            let far = pj.far;
            let vp_mat = build_view_proj(pj.eye, pj.fwd, pj.right, pj.up, aspect, tan_half, near, far);

            // 1. Ground grid + sky + horizon fog (writes exact perspective depth)
            gl.disable(glow::BLEND);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::ALWAYS);
            gl.disable(glow::CULL_FACE);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.use_program(Some(self.prog_ground));
            u_v3(gl, self.prog_ground, "u_eye", pj.eye);
            u_v3(gl, self.prog_ground, "u_fwd", pj.fwd);
            u_v3(gl, self.prog_ground, "u_right", pj.right);
            u_v3(gl, self.prog_ground, "u_up", pj.up);
            u_f32(gl, self.prog_ground, "u_aspect", aspect);
            u_f32(gl, self.prog_ground, "u_tan_half", tan_half);
            u_f32(gl, self.prog_ground, "u_near", near);
            u_f32(gl, self.prog_ground, "u_far", far);
            u_i32(gl, self.prog_ground, "u_grid", i32::from(frame.grid));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // 2. Static scenery + dynamic fixture meshes
            gl.depth_func(glow::LESS);
            gl.use_program(Some(self.prog_mesh));
            if let Some(loc) = gl.get_uniform_location(self.prog_mesh, "u_vp") {
                gl.uniform_matrix_4_f32_slice(Some(&loc), false, &vp_mat);
            }
            u_v3(gl, self.prog_mesh, "u_eye", pj.eye);
            u_f32(gl, self.prog_mesh, "u_far", far);
            gl.bind_vertex_array(Some(self.mesh_vao));

            if self.static_rev != frame.static_rev {
                self.static_rev = frame.static_rev;
                self.static_count = frame.static_verts.len() as i32;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.static_vbo));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&frame.static_verts), glow::STATIC_DRAW);
            }
            if self.static_count > 0 {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.static_vbo));
                setup_mesh_attribs(gl);
                gl.draw_arrays(glow::TRIANGLES, 0, self.static_count);
            }
            if !frame.dynamic_verts.is_empty() {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.dyn_vbo));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&frame.dynamic_verts), glow::STREAM_DRAW);
                setup_mesh_attribs(gl);
                gl.draw_arrays(glow::TRIANGLES, 0, frame.dynamic_verts.len() as i32);
            }

            // 3. Textured Art Quads (LED walls, LED floors, Floor plans)
            if !frame.arts.is_empty() {
                gl.use_program(Some(self.prog_art));
                if let Some(loc) = gl.get_uniform_location(self.prog_art, "u_vp") {
                    gl.uniform_matrix_4_f32_slice(Some(&loc), false, &vp_mat);
                }
                u_i32(gl, self.prog_art, "u_tex", 0);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.art_tex));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.bind_vertex_array(Some(self.art_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.art_vbo));
                let stride = std::mem::size_of::<ArtVertex>() as i32;
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
                gl.enable_vertex_attrib_array(1);
                gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 12);
                for art in &frame.arts {
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGB8 as i32,
                        art.width as i32,
                        art.height as i32,
                        0,
                        glow::RGB,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(&art.rgb)),
                    );
                    u_f32(gl, self.prog_art, "u_brightness", art.brightness);
                    let uv_tris = art.shape.uv_triangles();
                    let verts: Vec<ArtVertex> = uv_tris
                        .into_iter()
                        .map(|[u, v]| {
                            let pt = art.origin + art.right * u + art.down * v;
                            ArtVertex { pos: [pt.x, pt.y, pt.z], uv: [u, v] }
                        })
                        .collect();
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&verts), glow::STREAM_DRAW);
                    gl.draw_arrays(glow::TRIANGLES, 0, verts.len() as i32);
                }
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            }

            // 4. Translucent smoke / CO2 puffs (alpha blended before additive HDR beams)
            let smoke_sprites: Vec<_> = frame.sprites.iter().filter(|s| !s.additive).copied().collect();
            if !smoke_sprites.is_empty() {
                gl.depth_mask(false);
                gl.enable(glow::DEPTH_TEST);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                draw_sprites(gl, self.prog_sprite, self.sprite_vao, self.sprite_vbo, &vp_mat, pj, frame.time, &smoke_sprites, false);
            }

            // 5. Volumetric Beams & Floor Light Pools (additive linear HDR reading u_depth)
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE);

            if !frame.beams.is_empty() {
                if self.gobo_textures[0].is_none() {
                    let mask = optics::mask(0);
                    self.gobo_textures[0] = Some(upload_mask_tex(&self.gl, &mask.pixels));
                }
                let fallback_gobo = self.gobo_textures[0];
                // Pre-cache gobo textures before binding programs
                let mut gobo_texs = Vec::with_capacity(frame.beams.len());
                for b in &frame.beams {
                    gobo_texs.push(self.gobo_texture(b));
                }

                let gl = &self.gl;
                gl.bind_vertex_array(Some(self.pos_vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.pos_vbo));
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);

                // 5a. Volumetric Cone Haze
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
                gl.use_program(Some(self.prog_beam));
                if let Some(loc) = gl.get_uniform_location(self.prog_beam, "u_vp") {
                    gl.uniform_matrix_4_f32_slice(Some(&loc), false, &vp_mat);
                }
                u_v3(gl, self.prog_beam, "u_eye", pj.eye);
                u_v3(gl, self.prog_beam, "u_fwd", pj.fwd);
                u_v3(gl, self.prog_beam, "u_right", pj.right);
                u_v3(gl, self.prog_beam, "u_up", pj.up);
                u_f32(gl, self.prog_beam, "u_aspect", aspect);
                u_f32(gl, self.prog_beam, "u_tan_half", tan_half);
                u_f32(gl, self.prog_beam, "u_near", near);
                u_f32(gl, self.prog_beam, "u_far", far);
                u_f32(gl, self.prog_beam, "u_time", frame.time);
                u_f32_2(gl, self.prog_beam, "u_vp_size", vp_w as f32, vp_h as f32);
                u_i32(gl, self.prog_beam, "u_depth", 0);
                u_i32(gl, self.prog_beam, "u_gobo", 1);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, self.depth_tex);
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, fallback_gobo);

                for (b, gtex) in frame.beams.iter().zip(&gobo_texs) {
                    if b.haze_gain <= 0.0001 { continue; }
                    let (sin_a, cos_a) = b.angle.sin_cos();
                    let u_axis = b.right * cos_a - b.front * sin_a;
                    let v_axis = b.front * cos_a + b.right * sin_a;
                    let delta = pj.eye - b.origin;
                    let z0 = delta.dot(b.axis);
                    let offset = delta - b.axis * z0;
                    let r0 = b.near + b.slope * z0;
                    let c_val = offset.dot(offset) - r0 * r0;
                    u_v3(gl, self.prog_beam, "u_origin", b.origin);
                    u_v3(gl, self.prog_beam, "u_axis", b.axis);
                    u_v3(gl, self.prog_beam, "u_offset", offset);
                    u_v3(gl, self.prog_beam, "u_u_axis", u_axis);
                    u_v3(gl, self.prog_beam, "u_v_axis", v_axis);
                    u_f32(gl, self.prog_beam, "u_z0", z0);
                    u_f32(gl, self.prog_beam, "u_r0", r0);
                    u_f32(gl, self.prog_beam, "u_c", c_val);
                    u_f32(gl, self.prog_beam, "u_len", b.len);
                    u_f32(gl, self.prog_beam, "u_bnear", b.near);
                    u_f32(gl, self.prog_beam, "u_slope", b.slope);
                    u_v3_arr(gl, self.prog_beam, "u_color", b.color);
                    u_f32(gl, self.prog_beam, "u_gain", b.haze_gain);
                    u_f32(gl, self.prog_beam, "u_frost", b.frost);
                    u_i32(gl, self.prog_beam, "u_core", i32::from(b.core));
                    if let Some(tex) = gtex {
                        u_i32(gl, self.prog_beam, "u_has_gobo", 1);
                        gl.active_texture(glow::TEXTURE1);
                        gl.bind_texture(glow::TEXTURE_2D, Some(*tex));
                    } else {
                        u_i32(gl, self.prog_beam, "u_has_gobo", 0);
                        gl.active_texture(glow::TEXTURE1);
                        gl.bind_texture(glow::TEXTURE_2D, fallback_gobo);
                    }
                    let verts = beam_box_verts(&b.box_corners);
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&verts), glow::STREAM_DRAW);
                    gl.draw_arrays(glow::TRIANGLES, 0, 36);
                }

                // 5b. 3D Projective Spotlight & Scenery Illumination
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
                gl.use_program(Some(self.prog_pool));
                if let Some(loc) = gl.get_uniform_location(self.prog_pool, "u_vp") {
                    gl.uniform_matrix_4_f32_slice(Some(&loc), false, &vp_mat);
                }
                u_v3(gl, self.prog_pool, "u_eye", pj.eye);
                u_v3(gl, self.prog_pool, "u_fwd", pj.fwd);
                u_v3(gl, self.prog_pool, "u_right", pj.right);
                u_v3(gl, self.prog_pool, "u_up", pj.up);
                u_f32(gl, self.prog_pool, "u_aspect", aspect);
                u_f32(gl, self.prog_pool, "u_tan_half", tan_half);
                u_f32(gl, self.prog_pool, "u_near", near);
                u_f32(gl, self.prog_pool, "u_far", far);
                u_f32_2(gl, self.prog_pool, "u_vp_size", vp_w as f32, vp_h as f32);
                u_i32(gl, self.prog_pool, "u_depth", 0);
                u_i32(gl, self.prog_pool, "u_gobo", 1);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, self.depth_tex);
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, fallback_gobo);

                for (b, gtex) in frame.beams.iter().zip(&gobo_texs) {
                    if b.pool_energy <= 0.0005 { continue; }
                    let (sin_a, cos_a) = b.angle.sin_cos();
                    u_v3(gl, self.prog_pool, "u_origin", b.origin);
                    u_v3(gl, self.prog_pool, "u_axis", b.axis);
                    u_v3(gl, self.prog_pool, "u_bright", b.right);
                    u_v3(gl, self.prog_pool, "u_bfront", b.front);
                    u_f32(gl, self.prog_pool, "u_len", b.pool_len);
                    u_f32(gl, self.prog_pool, "u_hit_len", b.len);
                    u_f32(gl, self.prog_pool, "u_bnear", b.near);
                    u_f32(gl, self.prog_pool, "u_slope", b.slope);
                    u_f32(gl, self.prog_pool, "u_sin", sin_a);
                    u_f32(gl, self.prog_pool, "u_cos", cos_a);
                    u_f32(gl, self.prog_pool, "u_frost", b.frost);
                    u_v3_arr(gl, self.prog_pool, "u_color", b.color);
                    u_f32(gl, self.prog_pool, "u_energy", b.pool_energy);
                    if let Some(tex) = gtex {
                        u_i32(gl, self.prog_pool, "u_has_gobo", 1);
                        gl.active_texture(glow::TEXTURE1);
                        gl.bind_texture(glow::TEXTURE_2D, Some(*tex));
                    } else {
                        u_i32(gl, self.prog_pool, "u_has_gobo", 0);
                        gl.active_texture(glow::TEXTURE1);
                        gl.bind_texture(glow::TEXTURE_2D, fallback_gobo);
                    }
                    let verts = beam_box_verts(&b.pool_corners);
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&verts), glow::STREAM_DRAW);
                    gl.draw_arrays(glow::TRIANGLES, 0, 36);
                }
            }

            // 6. Additive volumetric sprites (Lens bloom, Flame plumes) + Laser/Spark streaks
            let add_sprites: Vec<_> = frame.sprites.iter().filter(|s| s.additive).copied().collect();
            if !add_sprites.is_empty() {
                gl.enable(glow::DEPTH_TEST);
                gl.depth_mask(false);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                draw_sprites(gl, self.prog_sprite, self.sprite_vao, self.sprite_vbo, &vp_mat, pj, frame.time, &add_sprites, true);
            }
            if !frame.lasers.is_empty() {
                gl.enable(glow::DEPTH_TEST);
                gl.depth_mask(false);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                draw_lasers(gl, self.prog_sprite, self.sprite_vao, self.sprite_vbo, &vp_mat, pj, frame.time, &frame.lasers);
            }

            // 7a-7b. Half-res Separable Gaussian HDR Bloom
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);
            gl.depth_mask(false);
            gl.bind_vertex_array(Some(self.empty_vao));
            let [bw, bh] = self.bloom_size;
            gl.use_program(Some(self.prog_blur));
            u_i32(gl, self.prog_blur, "u_tex", 0);

            gl.bind_framebuffer(glow::FRAMEBUFFER, self.bloom_fbo[0]);
            gl.viewport(0, 0, bw, bh);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, self.color_tex);
            u_i32(gl, self.prog_blur, "u_extract", 1);
            u_f32_2(gl, self.prog_blur, "u_dir", 1.0 / bw as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_framebuffer(glow::FRAMEBUFFER, self.bloom_fbo[1]);
            gl.viewport(0, 0, bw, bh);
            gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[0]);
            u_i32(gl, self.prog_blur, "u_extract", 0);
            u_f32_2(gl, self.prog_blur, "u_dir", 0.0, 1.0 / bh as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // 7c. Fullscreen HDR Bloom + ACES Tone-Mapping Resolve into egui framebuffer
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fbo);
            if was_scissor { gl.enable(glow::SCISSOR_TEST); }
            gl.viewport(vp_x, vp_y, vp_w, vp_h);
            gl.depth_mask(true);
            gl.use_program(Some(self.prog_resolve));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, self.color_tex);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[1]);
            u_i32(gl, self.prog_resolve, "u_hdr", 0);
            u_i32(gl, self.prog_resolve, "u_bloom", 1);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
}

impl Drop for GpuStage {
    fn drop(&mut self) {
        unsafe {
            let gl = &self.gl;
            gl.delete_vertex_array(self.empty_vao);
            gl.delete_vertex_array(self.mesh_vao);
            gl.delete_buffer(self.static_vbo);
            gl.delete_buffer(self.dyn_vbo);
            gl.delete_vertex_array(self.pos_vao);
            gl.delete_buffer(self.pos_vbo);
            gl.delete_vertex_array(self.art_vao);
            gl.delete_buffer(self.art_vbo);
            gl.delete_texture(self.art_tex);
            gl.delete_vertex_array(self.sprite_vao);
            gl.delete_buffer(self.sprite_vbo);
            if let Some(f) = self.fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.color_tex { gl.delete_texture(t); }
            if let Some(t) = self.depth_tex { gl.delete_texture(t); }
            for f in self.bloom_fbo.into_iter().flatten() { gl.delete_framebuffer(f); }
            for t in self.bloom_tex.into_iter().flatten() { gl.delete_texture(t); }
            for tex in self.gobo_textures.into_iter().flatten() { gl.delete_texture(tex); }
            for tex in self.custom_gobos.values().copied() { gl.delete_texture(tex); }
            for prog in [self.prog_ground, self.prog_mesh, self.prog_art, self.prog_beam, self.prog_pool, self.prog_sprite, self.prog_blur, self.prog_resolve] {
                gl.delete_program(prog);
            }
        }
    }
}

unsafe fn setup_mesh_attribs(gl: &glow::Context) {
    let stride = std::mem::size_of::<GpuVertex>() as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 3, glow::FLOAT, false, stride, 24);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, stride, 36);
}

unsafe fn draw_sprites(
    gl: &glow::Context,
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    vp_mat: &[f32; 16],
    pj: Projection,
    time: f32,
    sprites: &[GpuSprite],
    additive: bool,
) {
    let mut verts = Vec::with_capacity(sprites.len() * 6);
    for s in sprites {
        let u = pj.right * s.radius;
        let w = pj.up * s.radius;
        let p0 = s.pos - u - w;
        let p1 = s.pos + u - w;
        let p2 = s.pos + u + w;
        let p3 = s.pos - u + w;
        let col = [s.color[0], s.color[1], s.color[2], s.alpha];
        let meta = [f32::from(s.kind), s.seed];
        verts.push(SpriteVertex { pos: [p0.x, p0.y, p0.z], uv: [-1., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p1.x, p1.y, p1.z], uv: [1., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p2.x, p2.y, p2.z], uv: [1., 1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p0.x, p0.y, p0.z], uv: [-1., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p2.x, p2.y, p2.z], uv: [1., 1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p3.x, p3.y, p3.z], uv: [-1., 1.], color: col, meta });
    }
    gl.use_program(Some(prog));
    if let Some(loc) = gl.get_uniform_location(prog, "u_vp") {
        gl.uniform_matrix_4_f32_slice(Some(&loc), false, vp_mat);
    }
    u_i32(gl, prog, "u_additive", i32::from(additive));
    u_i32(gl, prog, "u_laser", 0);
    u_f32(gl, prog, "u_time", time);
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    let stride = std::mem::size_of::<SpriteVertex>() as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 20);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 2, glow::FLOAT, false, stride, 36);
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&verts), glow::STREAM_DRAW);
    gl.draw_arrays(glow::TRIANGLES, 0, verts.len() as i32);
}

unsafe fn draw_lasers(
    gl: &glow::Context,
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    vp_mat: &[f32; 16],
    pj: Projection,
    time: f32,
    lasers: &[GpuLaser],
) {
    let mut verts = Vec::with_capacity(lasers.len() * 6);
    for l in lasers {
        let col = [l.color[0], l.color[1], l.color[2], l.energy];
        if l.sheet {
            let meta = [1.0, l.seed];
            verts.push(SpriteVertex { pos: [l.a.x, l.a.y, l.a.z], uv: [0., 0.], color: col, meta });
            verts.push(SpriteVertex { pos: [l.b.x, l.b.y, l.b.z], uv: [1., -1.], color: col, meta });
            verts.push(SpriteVertex { pos: [l.c.x, l.c.y, l.c.z], uv: [1., 1.], color: col, meta });
            continue;
        }
        let dir = (l.b - l.a).unit();
        let mid = (l.a + l.b) * 0.5;
        let to_eye = (pj.eye - mid).unit();
        let side = dir.cross(to_eye).unit() * l.glow_r;
        let p0 = l.a - side;
        let p1 = l.b - side;
        let p2 = l.b + side;
        let p3 = l.a + side;
        let meta = [0.0, l.seed];
        verts.push(SpriteVertex { pos: [p0.x, p0.y, p0.z], uv: [0., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p1.x, p1.y, p1.z], uv: [1., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p2.x, p2.y, p2.z], uv: [1., 1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p0.x, p0.y, p0.z], uv: [0., -1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p2.x, p2.y, p2.z], uv: [1., 1.], color: col, meta });
        verts.push(SpriteVertex { pos: [p3.x, p3.y, p3.z], uv: [0., 1.], color: col, meta });
    }
    gl.use_program(Some(prog));
    if let Some(loc) = gl.get_uniform_location(prog, "u_vp") {
        gl.uniform_matrix_4_f32_slice(Some(&loc), false, vp_mat);
    }
    u_i32(gl, prog, "u_additive", 1);
    u_i32(gl, prog, "u_laser", 1);
    u_f32(gl, prog, "u_time", time);
    gl.bind_vertex_array(Some(vao));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
    let stride = std::mem::size_of::<SpriteVertex>() as i32;
    gl.enable_vertex_attrib_array(0);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
    gl.enable_vertex_attrib_array(1);
    gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 12);
    gl.enable_vertex_attrib_array(2);
    gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 20);
    gl.enable_vertex_attrib_array(3);
    gl.vertex_attrib_pointer_f32(3, 2, glow::FLOAT, false, stride, 36);
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes_of_slice(&verts), glow::STREAM_DRAW);
    gl.draw_arrays(glow::TRIANGLES, 0, verts.len() as i32);
}

fn beam_box_verts(c: &[V; 8]) -> [PosVertex; 36] {
    const IDX: [usize; 36] = [
        0, 2, 1, 0, 3, 2, // near (-axis)
        4, 5, 6, 4, 6, 7, // far (+axis)
        0, 1, 5, 0, 5, 4, // -front
        1, 2, 6, 1, 6, 5, // +right
        2, 3, 7, 2, 7, 6, // +front
        3, 0, 4, 3, 4, 7, // -right
    ];
    std::array::from_fn(|i| {
        let p = c[IDX[i]];
        PosVertex { pos: [p.x, p.y, p.z] }
    })
}

fn build_view_proj(eye: V, fwd: V, right: V, up: V, aspect: f32, tan_half: f32, near: f32, far: f32) -> [f32; 16] {
    let sx = 1.0 / (aspect * tan_half);
    let sy = 1.0 / tan_half;
    let a = (far + near) / (far - near);
    let b = -(2.0 * far * near) / (far - near);
    // Column-major 4x4 matrix
    [
        right.x * sx, up.x * sy, fwd.x * a, fwd.x,
        right.y * sx, up.y * sy, fwd.y * a, fwd.y,
        right.z * sx, up.z * sy, fwd.z * a, fwd.z,
        -eye.dot(right) * sx, -eye.dot(up) * sy, -eye.dot(fwd) * a + b, -eye.dot(fwd),
    ]
}

unsafe fn upload_mask_tex(gl: &glow::Context, pixels: &[u8]) -> glow::Texture {
    let tex = gl.create_texture().unwrap();
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, 256, 256, 0, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels)));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    tex
}

unsafe fn compile_program(gl: &glow::Context, vert_src: &str, frag_src: &str) -> Result<glow::Program, String> {
    let vert = gl.create_shader(glow::VERTEX_SHADER).map_err(|e| e.to_string())?;
    gl.shader_source(vert, vert_src);
    gl.compile_shader(vert);
    if !gl.get_shader_compile_status(vert) {
        let log = gl.get_shader_info_log(vert);
        gl.delete_shader(vert);
        return Err(format!("Vertex shader error: {log}"));
    }
    let frag = gl.create_shader(glow::FRAGMENT_SHADER).map_err(|e| e.to_string())?;
    gl.shader_source(frag, frag_src);
    gl.compile_shader(frag);
    if !gl.get_shader_compile_status(frag) {
        let log = gl.get_shader_info_log(frag);
        gl.delete_shader(vert);
        gl.delete_shader(frag);
        return Err(format!("Fragment shader error: {log}"));
    }
    let prog = gl.create_program().map_err(|e| e.to_string())?;
    gl.attach_shader(prog, vert);
    gl.attach_shader(prog, frag);
    gl.link_program(prog);
    let ok = gl.get_program_link_status(prog);
    let log = gl.get_program_info_log(prog);
    gl.detach_shader(prog, vert);
    gl.detach_shader(prog, frag);
    gl.delete_shader(vert);
    gl.delete_shader(frag);
    if !ok {
        gl.delete_program(prog);
        return Err(format!("Link error: {log}"));
    }
    Ok(prog)
}

unsafe fn bytes_of_slice<T: Copy>(s: &[T]) -> &[u8] {
    std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), std::mem::size_of_val(s))
}

unsafe fn u_i32(gl: &glow::Context, prog: glow::Program, name: &str, v: i32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) { gl.uniform_1_i32(Some(&loc), v); }
}
unsafe fn u_f32(gl: &glow::Context, prog: glow::Program, name: &str, v: f32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) { gl.uniform_1_f32(Some(&loc), v); }
}
unsafe fn u_f32_2(gl: &glow::Context, prog: glow::Program, name: &str, a: f32, b: f32) {
    if let Some(loc) = gl.get_uniform_location(prog, name) { gl.uniform_2_f32(Some(&loc), a, b); }
}
unsafe fn u_v3(gl: &glow::Context, prog: glow::Program, name: &str, v: V) {
    if let Some(loc) = gl.get_uniform_location(prog, name) { gl.uniform_3_f32(Some(&loc), v.x, v.y, v.z); }
}
unsafe fn u_v3_arr(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 3]) {
    if let Some(loc) = gl.get_uniform_location(prog, name) { gl.uniform_3_f32(Some(&loc), v[0], v[1], v[2]); }
}

const FULLSCREEN_VERT: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const GROUND_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform vec3 u_eye, u_fwd, u_right, u_up;
uniform float u_aspect, u_tan_half, u_near, u_far;
uniform int u_grid;

vec3 srgb_to_linear(vec3 c) {
    return pow(max(c, vec3(0.0)), vec3(2.2));
}

void main() {
    vec2 ndc = v_uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    float t = -u_eye.y / ray.y;
    if (!(t > u_near && t < u_far)) {
        float sky = (1.0 - v_uv.y) * 5.0;
        vec3 col = vec3(8.0 + sky, 10.0 + sky, 17.0 + sky) / 255.0;
        frag_color = vec4(srgb_to_linear(col), 1.0);
        gl_FragDepth = 1.0;
        return;
    }
    float a = (u_far + u_near) / (u_far - u_near);
    float b = -(2.0 * u_far * u_near) / (u_far - u_near);
    gl_FragDepth = clamp(((a * t + b) / t) * 0.5 + 0.5, 0.0, 0.99999);
    float fade = exp(-t / max(44.0, u_far * 0.22));
    float l = 0.0;
    if (u_grid != 0) {
        vec3 p = u_eye + ray * t;
        vec2 ddx = max(abs(dFdx(p.xz)), vec2(0.015));
        vec2 ddy = max(abs(dFdy(p.xz)), vec2(0.015));
        vec2 fw = max(ddx, ddy) * 1.35;
        vec2 minor_d = abs(p.xz - round(p.xz));
        vec2 major_d = abs(p.xz * 0.2 - round(p.xz * 0.2)) * 5.0;
        float minor = max(1.0 - minor_d.x / fw.x, 1.0 - minor_d.y / fw.y);
        float major = max(1.0 - major_d.x / (fw.x * 1.5), 1.0 - major_d.y / (fw.y * 1.5));
        l = clamp(major, 0.0, 1.0) * 23.0 + clamp(minor, 0.0, 1.0) * 10.0;
    }
    float bv = (7.0 + (12.0 + l) * fade) / 255.0;
    vec3 col = vec3(bv, bv + 2.0 / 255.0, bv + 8.0 / 255.0);
    frag_color = vec4(srgb_to_linear(col), 1.0);
}
"#;

const MESH_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec3 a_color;
layout(location = 3) in float a_mat;
uniform mat4 u_vp;
out vec3 v_world;
out vec3 v_normal;
out vec3 v_color;
out float v_mat;
void main() {
    v_world = a_pos;
    v_normal = a_normal;
    v_color = a_color;
    v_mat = a_mat;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const MESH_FRAG: &str = r#"#version 330 core
in vec3 v_world;
in vec3 v_normal;
in vec3 v_color;
in float v_mat;
uniform vec3 u_eye;
uniform float u_far;
out vec4 frag_color;
void main() {
    vec3 base = pow(max(v_color, vec3(0.0)), vec3(2.2));
    vec3 n = normalize(v_normal);
    vec3 view_dir = normalize(u_eye - v_world);
    if (v_mat >= 0.95) {
        float facing = 0.78 + 0.42 * max(dot(n, view_dir), 0.0);
        frag_color = vec4(base * (v_mat * 1.45 * facing), 1.0);
        return;
    }
    vec3 key_dir = normalize(vec3(-0.42, 0.78, 0.46));
    vec3 rim_dir = normalize(vec3(0.55, 0.25, -0.78));
    float key = max(dot(n, key_dir), 0.0);
    float rim = max(dot(n, rim_dir), 0.0);
    float hemi = 0.5 + 0.5 * n.y;
    vec3 half_key = normalize(key_dir + view_dir);
    vec3 half_rim = normalize(rim_dir + view_dir);
    float fresnel = pow(clamp(1.0 - max(dot(n, view_dir), 0.0), 0.0, 1.0), 4.0);
    float ndh = max(dot(n, half_key), 0.0);
    float ndh_rim = max(dot(n, half_rim), 0.0);

    vec3 spec_col;
    float shade;
    if (v_mat > 0.50) {
        // Coated optical glass lens & dark front bezel
        shade = 0.26 + 0.28 * hemi + 0.36 * key + 0.14 * rim;
        float glass_spec = pow(ndh, 110.0) * 0.85 + pow(ndh_rim, 72.0) * 0.45;
        vec3 env_tint = vec3(0.16, 0.23, 0.35);
        spec_col = env_tint * (fresnel * 0.55) + vec3(glass_spec);
    } else if (v_mat > 0.30) {
        // Brushed machined aluminum / truss / clamps / reflectors
        shade = 0.34 + 0.34 * hemi + 0.48 * key + 0.20 * rim;
        float metal_hi = pow(ndh, 58.0) * 0.62 + pow(ndh, 14.0) * 0.20 + pow(ndh_rim, 40.0) * 0.24;
        spec_col = (0.35 + 0.65 * base) * metal_hi + vec3(0.12) * fresnel;
    } else if (v_mat > 0.10) {
        // Satin anodized fixture housing
        shade = 0.36 + 0.34 * hemi + 0.46 * key + 0.18 * rim;
        float sat = pow(ndh, 36.0) * 0.32 + pow(ndh_rim, 28.0) * 0.14;
        spec_col = mix(vec3(0.75), base, 0.35) * sat + vec3(0.05) * fresnel;
    } else {
        // Matte stage deck & scenery
        shade = 0.36 + 0.34 * hemi + 0.44 * key + 0.14 * rim;
        spec_col = vec3(pow(ndh, 20.0) * 0.10);
    }

    float dist = length(u_eye - v_world);
    float fog = exp(-dist / max(120.0, u_far * 0.55));
    vec3 col = base * shade + spec_col;
    col = mix(vec3(0.008, 0.010, 0.018), col, fog);
    frag_color = vec4(col, 1.0);
}
"#;

const ART_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
uniform mat4 u_vp;
out vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const ART_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_tex;
uniform float u_brightness;
out vec4 frag_color;
void main() {
    vec3 srgb = texture(u_tex, v_uv).rgb * u_brightness;
    vec3 lin = pow(max(srgb, vec3(0.0)), vec3(2.2));
    frag_color = vec4(lin * 1.15, 1.0);
}
"#;

const POS_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
uniform mat4 u_vp;
void main() {
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const BEAM_FRAG: &str = r#"#version 330 core
out vec4 frag_color;
uniform vec3 u_eye, u_fwd, u_right, u_up;
uniform float u_aspect, u_tan_half, u_near, u_far, u_time;
uniform vec2 u_vp_size;
uniform sampler2D u_depth;
uniform sampler2D u_gobo;

uniform vec3 u_origin, u_axis, u_offset, u_u_axis, u_v_axis;
uniform float u_z0, u_r0, u_c, u_len, u_bnear, u_slope;
uniform vec3 u_color;
uniform float u_gain, u_frost;
uniform int u_core, u_has_gobo;

float hash31(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float haze_noise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float n00 = mix(hash31(i), hash31(i + vec3(1.0, 0.0, 0.0)), f.x);
    float n10 = mix(hash31(i + vec3(0.0, 1.0, 0.0)), hash31(i + vec3(1.0, 1.0, 0.0)), f.x);
    float n01 = mix(hash31(i + vec3(0.0, 0.0, 1.0)), hash31(i + vec3(1.0, 0.0, 1.0)), f.x);
    float n11 = mix(hash31(i + vec3(0.0, 1.0, 1.0)), hash31(i + vec3(1.0, 1.0, 1.0)), f.x);
    return mix(mix(n00, n10, f.y), mix(n01, n11, f.y), f.z);
}

float scene_depth(vec2 uv) {
    float d = texture(u_depth, uv).r;
    if (d >= 0.99999) return u_far;
    float ndc_z = d * 2.0 - 1.0;
    return (2.0 * u_near * u_far) / (u_far + u_near - ndc_z * (u_far - u_near));
}

float falloff_sq(float t) {
    float u = 1.0 - clamp(t, 0.0, 1.0);
    float f = (u_core != 0)
        ? (0.6 + 0.4 * pow(max(u, 1e-4), 0.7) + 0.8 * pow(u, 25.0))
        : (pow(max(u, 1e-4), 1.6) + 0.35 * pow(u, 12.0));
    return f * f;
}

float sample_gobo(vec2 uv) {
    if (uv.x < 0.0 || uv.x >= 1.0 || uv.y < 0.0 || uv.y >= 1.0) return 0.0;
    float s = texture(u_gobo, uv).r;
    return (s < 0.04045) ? (s / 12.92) : pow((s + 0.055) / 1.055, 2.4);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_vp_size;
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    float dz = dot(ray, u_axis);
    float ray2 = dot(ray, ray);
    float side2 = max(ray2 - dz * dz, 0.0);
    float sd = u_slope * dz;
    float a = side2 - sd * sd;
    float h = dot(ray, u_offset) - u_r0 * sd;
    float start = 0.1;
    float stop = scene_depth(uv);
    if (abs(dz) > 1e-6) {
        float t0 = -u_z0 / dz;
        float t1 = (u_len - u_z0) / dz;
        start = max(start, min(t0, t1));
        stop = min(stop, max(t0, t1));
    } else if (u_z0 < 0.0 || u_z0 > u_len) {
        discard;
    }
    if (stop <= start) discard;

    float disc = h * h - a * u_c;
    if (abs(a) < 1e-8) {
        if (h > 0.0) stop = min(stop, -u_c / (2.0 * h));
        else if (h < 0.0) start = max(start, -u_c / (2.0 * h));
        else if (u_c >= 0.0) discard;
    } else if (disc > 0.0) {
        float sdisc = sqrt(disc);
        float q = -h - (h < 0.0 ? -sdisc : sdisc);
        float r0 = q / a;
        float r1 = u_c / q;
        float r_lo = min(r0, r1);
        float r_hi = max(r0, r1);
        if (a > 0.0) {
            start = max(start, r_lo);
            stop = min(stop, r_hi);
        } else if (start < r_lo) {
            stop = min(stop, r_lo);
        } else {
            start = max(start, r_hi);
        }
    } else if (a >= 0.0) {
        discard;
    }
    if (stop <= start) discard;

    float step_len = stop - start;
    float mid = (start + stop) * 0.5;
    float z_mid = u_z0 + dz * mid;
    float radius_mid = u_bnear + u_slope * z_mid;
    float path = min(step_len * sqrt(ray2) / (2.0 * max(radius_mid, 1e-4)), 2.0);
    float sharp = (1.0 - u_frost) * (1.0 - u_frost);
    vec3 transverse = ray - u_axis * dz;
    float inv_len = 1.0 / max(u_len, 1e-4);
    float core_white = 0.0;
    float light = 0.0;

    if (u_has_gobo != 0) {
        const int SAMPLES = 8;
        float sum = 0.0;
        for (int j = 0; j < SAMPLES; ++j) {
            float t = start + step_len * (float(j) + 0.5) / float(SAMPLES);
            float z = u_z0 + dz * t;
            vec3 world = u_offset + transverse * t;
            float r = max(u_bnear + u_slope * z, 1e-4);
            float sc = 0.5 / r;
            float pass_v = sample_gobo(vec2(0.5 + dot(world, u_u_axis) * sc, 0.5 + dot(world, u_v_axis) * sc));
            float scatter = 0.0;
            if (u_frost > 0.0) {
                float rad = max(1.0 - dot(world, world) / (r * r), 0.0);
                scatter = (1.0 - sharp) * rad * rad * 0.65;
            }
            sum += (sharp * pass_v + scatter) * falloff_sq(z * inv_len);
        }
        light = sum / float(SAMPLES);
    } else {
        vec3 world = u_offset + transverse * mid;
        float r2 = max(radius_mid * radius_mid, 1e-6);
        float radial = clamp(1.0 - (dot(world, world) + side2 * step_len * step_len / 12.0) / r2, 0.0, 1.0);
        float fall = falloff_sq(z_mid * inv_len);
        if (u_core != 0 && u_frost < 0.6) {
            float rad2 = radial * radial;
            core_white = rad2 * rad2 * rad2 * 0.22 * (1.0 - u_frost) * fall;
        }
        light = (sharp * radial + (1.0 - sharp) * radial * radial * 0.65) * fall;
    }

    vec3 haze_pos = u_origin + u_axis * z_mid + u_offset + transverse * mid;
    float smoke = 0.84 + 0.28 * haze_noise(haze_pos * 0.36 + vec3(u_time * 0.14, -u_time * 0.18, u_time * 0.08));
    float near_scatter = 1.0 + 0.30 * exp(-max(z_mid, 0.0) * 1.15);
    float air = smoke * near_scatter;
    float energy = u_gain * path * light * air;
    float wb = u_gain * path * core_white * air;
    if (energy + wb <= 0.0001) discard;
    frag_color = vec4(u_color * energy + vec3(wb), 1.0);
}
"#;

const POOL_FRAG: &str = r#"#version 330 core
out vec4 frag_color;
uniform vec3 u_eye, u_fwd, u_right, u_up;
uniform float u_aspect, u_tan_half, u_near, u_far;
uniform vec2 u_vp_size;
uniform sampler2D u_depth;
uniform sampler2D u_gobo;

uniform vec3 u_origin, u_axis, u_bright, u_bfront;
uniform float u_len, u_hit_len, u_bnear, u_slope, u_sin, u_cos, u_frost, u_energy;
uniform vec3 u_color;
uniform int u_has_gobo;

float scene_depth(vec2 uv) {
    float d = texture(u_depth, uv).r;
    if (d >= 0.99999) return u_far;
    float ndc_z = d * 2.0 - 1.0;
    return (2.0 * u_near * u_far) / (u_far + u_near - ndc_z * (u_far - u_near));
}

float sample_gobo(vec2 uv) {
    if (uv.x < 0.0 || uv.x >= 1.0 || uv.y < 0.0 || uv.y >= 1.0) return 0.0;
    float s = texture(u_gobo, uv).r;
    return (s < 0.04045) ? (s / 12.92) : pow((s + 0.055) / 1.055, 2.4);
}

void main() {
    vec2 uv = gl_FragCoord.xy / u_vp_size;
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    float t = scene_depth(uv);
    vec3 world = u_eye + ray * t;
    vec3 dx_w = dFdx(world);
    vec3 dy_w = dFdy(world);
    if (t >= u_far * 0.99) discard;

    vec3 offset = world - u_origin;
    float z = dot(offset, u_axis);
    if (z <= 0.14 || z > u_len) discard;

    float sc = 0.5 / max(u_bnear + u_slope * z, 1e-4);
    float u = dot(offset, u_bright);
    float v = dot(offset, u_bfront);
    float a = (u * u_cos - v * u_sin) * sc;
    float c = (v * u_cos + u * u_sin) * sc;

    float r2 = 4.0 * (a * a + c * c);
    if (r2 > 1.0) discard;

    float jump = max(length(dx_w), length(dy_w));
    vec3 cross_n = cross(dx_w, dy_w);
    float len_n = length(cross_n);
    float ndotl = 0.42;
    if (jump < 0.55 && len_n > 1e-6) {
        vec3 surf_n = cross_n / len_n;
        if (dot(surf_n, ray) > 0.0) surf_n = -surf_n;
        ndotl = max(dot(surf_n, -u_axis), 0.0);
    }
    if (ndotl <= 0.01) discard;

    float w_wash = pow(max(1.0 - r2, 0.0), 3.0) * 0.55;
    float sharp;
    if (u_has_gobo != 0) {
        vec2 g_uv = vec2(0.5 + a, 0.5 + c);
        float center = sample_gobo(g_uv);
        if (u_frost > 0.0) {
            float d = 0.12 * u_frost;
            sharp = (4.0 * center + sample_gobo(g_uv + vec2(d, 0.0)) + sample_gobo(g_uv - vec2(d, 0.0))
                + sample_gobo(g_uv + vec2(0.0, d)) + sample_gobo(g_uv - vec2(0.0, d))) * 0.125;
        } else {
            sharp = center;
        }
    } else {
        float d = sqrt(r2);
        sharp = (d < 0.55) ? (1.0 - d * 0.45 / 0.55) : max((1.0 - d) * 0.55 / 0.45, 0.0);
    }
    float pattern = (1.0 - u_frost) * (1.0 - u_frost);
    float level = sharp * pattern + w_wash * (1.0 - pattern);
    float hit_fade = 1.0 - smoothstep(u_hit_len + 0.15, u_len, z);
    float dist_att = 1.28 / (1.0 + 0.0038 * z * z);
    float final_e = level * u_energy * ndotl * dist_att * hit_fade;
    if (final_e <= 0.0002) discard;
    frag_color = vec4(u_color * final_e, 1.0);
}
"#;

const SPRITE_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_color;
layout(location = 3) in vec2 a_meta;
uniform mat4 u_vp;
out vec2 v_uv;
out vec4 v_color;
out vec2 v_meta;
void main() {
    v_uv = a_uv;
    v_color = a_color;
    v_meta = a_meta;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const SPRITE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
in vec4 v_color;
in vec2 v_meta;
uniform int u_additive;
uniform int u_laser;
uniform float u_time;
out vec4 frag_color;

float hash21(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2(1.0, 0.0)), f.x),
        mix(hash21(i + vec2(0.0, 1.0)), hash21(i + vec2(1.0, 1.0)), f.x),
        f.y
    );
}

float fbm(vec2 p) {
    float v = 0.0;
    float a = 0.55;
    for (int i = 0; i < 3; ++i) {
        v += a * vnoise(p);
        p = p * 2.05 + vec2(17.1, 31.7);
        a *= 0.5;
    }
    return v;
}

void main() {
    if (u_laser != 0) {
        if (v_meta.x > 0.5) {
            // Translucent volumetric laser fan sheet suspended in stage haze
            float edge = clamp(1.0 - abs(v_uv.y) * 0.25, 0.0, 1.0);
            float haze = 0.52 + 0.48 * fbm(vec2(v_uv.x * 4.5 - u_time * 0.6, v_uv.y * 2.8 + v_meta.y));
            float dist_fade = pow(clamp(1.0 - v_uv.x * 0.85, 0.05, 1.0), 1.3);
            frag_color = vec4(v_color.rgb * (edge * haze * dist_fade * v_color.a * 0.055), 1.0);
            return;
        }
        float d = abs(v_uv.y);
        if (d >= 1.0) discard;
        float haze_flicker = 0.78 + 0.36 * vnoise(vec2(v_uv.x * 6.0 - u_time * 1.4, v_meta.y * 9.0));
        float far_fade = clamp(1.05 - v_uv.x * 0.45, 0.3, 1.0);
        float halo = pow(1.0 - d, 2.8) * 0.65;
        float core = pow(max(1.0 - d * 7.2, 0.0), 3.0) * 3.8;
        vec3 col = v_color.rgb * halo + mix(v_color.rgb, vec3(1.0), 0.72) * core;
        frag_color = vec4(col * (v_color.a * haze_flicker * far_fade), 1.0);
        return;
    }

    int kind = int(v_meta.x + 0.5);
    if (kind == 1) {
        // Turbulent pressurized CO2 / Cryo cloud
        float r = length(v_uv);
        if (r >= 1.0) discard;
        float n = fbm(v_uv * 2.3 + vec2(v_meta.y * 7.3, -u_time * 2.2));
        float density = smoothstep(0.06, 0.88, clamp((1.0 - r) * (0.42 + 1.1 * n), 0.0, 1.0));
        if (density <= 0.005) discard;
        vec3 cryo = mix(v_color.rgb * vec3(0.76, 0.90, 1.0), vec3(1.0), density * 0.65);
        vec3 lin = pow(max(cryo, vec3(0.0)), vec3(2.2));
        frag_color = vec4(lin, clamp(density * v_color.a, 0.0, 0.90));
        return;
    }

    if (kind == 2) {
        // Turbulent blackbody Flame tongue
        float h = v_uv.y * 0.5 + 0.5;
        float width_at_h = mix(0.95, 0.30, h);
        float swirl = (fbm(vec2(v_uv.x * 2.4 + v_meta.y * 5.1, h * 3.4 - u_time * 5.6)) - 0.5) * 0.58 * (0.28 + h);
        vec2 q = vec2((v_uv.x + swirl) / max(width_at_h, 0.14), v_uv.y);
        float d = length(q);
        if (d >= 1.0) discard;
        float turb = fbm(vec2(v_uv.x * 3.2 + v_meta.y * 11.7, h * 4.2 - u_time * 7.2));
        float heat = clamp((1.0 - d) * (0.52 + 0.98 * turb) * (1.14 - h * 0.44), 0.0, 1.45);
        if (heat <= 0.05) discard;
        vec3 crimson = vec3(0.95, 0.14, 0.01);
        vec3 orange = vec3(1.0, 0.54, 0.04);
        vec3 white_hot = vec3(1.0, 0.92, 0.58);
        vec3 fire = (heat < 0.55)
            ? mix(crimson, orange, heat / 0.55)
            : mix(orange, white_hot, clamp((heat - 0.55) / 0.65, 0.0, 1.0));
        frag_color = vec4(fire * (heat * v_color.a), 1.0);
        return;
    }

    if (kind == 3) {
        // Physical optical lens glare + star diffraction
        float r2 = dot(v_uv, v_uv);
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float core = exp(-r2 * 22.0) * 2.2;
        float corona = pow(max(1.0 - r, 0.0), 2.5) * 0.48;
        float spike_h = pow(max(1.0 - abs(v_uv.y) * 11.0, 0.0), 3.0) * pow(max(1.0 - r, 0.0), 1.6);
        float spike_v = pow(max(1.0 - abs(v_uv.x) * 11.0, 0.0), 3.0) * pow(max(1.0 - r, 0.0), 1.6);
        float spikes = (spike_h + spike_v) * 0.42;
        vec3 white_core = mix(v_color.rgb, vec3(1.0), 0.72);
        vec3 col = white_core * (core + spikes * 0.55) + v_color.rgb * (corona + spikes * 0.45);
        frag_color = vec4(col * v_color.a, 1.0);
        return;
    }

    float r2 = dot(v_uv, v_uv);
    if (r2 >= 1.0) discard;
    float fall = 1.0 - r2;
    float a = fall * fall * v_color.a;
    if (u_additive != 0) {
        frag_color = vec4(v_color.rgb * a, 1.0);
    } else {
        vec3 lin = pow(max(v_color.rgb, vec3(0.0)), vec3(2.2));
        frag_color = vec4(lin, clamp(a, 0.0, 0.85));
    }
}
"#;

const BLUR_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_dir;
uniform int u_extract;
out vec4 frag_color;

vec3 fetch_hdr(vec2 uv) {
    vec3 c = texture(u_tex, clamp(uv, vec2(0.001), vec2(0.999))).rgb;
    if (u_extract != 0) {
        float peak = max(c.r, max(c.g, c.b));
        float soft = smoothstep(0.62, 1.35, peak);
        float keep = max(peak - 0.72, 0.0) / max(peak, 1e-4);
        return c * max(keep, soft * 0.35);
    }
    return c;
}

void main() {
    const float w0 = 0.227027;
    const float w1 = 0.1945946;
    const float w2 = 0.1216216;
    const float w3 = 0.054054;
    const float w4 = 0.016216;
    vec2 step1 = u_dir * 1.4;
    vec2 step2 = u_dir * 2.8;
    vec2 step3 = u_dir * 4.4;
    vec2 step4 = u_dir * 6.2;
    vec3 acc = fetch_hdr(v_uv) * w0
        + (fetch_hdr(v_uv + step1) + fetch_hdr(v_uv - step1)) * w1
        + (fetch_hdr(v_uv + step2) + fetch_hdr(v_uv - step2)) * w2
        + (fetch_hdr(v_uv + step3) + fetch_hdr(v_uv - step3)) * w3
        + (fetch_hdr(v_uv + step4) + fetch_hdr(v_uv - step4)) * w4;
    frag_color = vec4(acc, 1.0);
}
"#;

const RESOLVE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_hdr;
uniform sampler2D u_bloom;
out vec4 frag_color;

void main() {
    vec3 x = texture(u_hdr, v_uv).rgb;
    vec3 bloom = texture(u_bloom, v_uv).rgb;
    x += bloom * 0.38;
    vec3 mapped = min((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(1.0));
    vec3 lo = 12.92 * mapped;
    vec3 hi = 1.055 * pow(max(mapped, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055;
    vec3 srgb = mix(hi, lo, lessThan(mapped, vec3(0.0031308)));
    frag_color = vec4(srgb, 1.0);
}
"#;
