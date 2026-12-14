use super::light::{GpuBeam, GpuLaser, GpuSprite};
use super::{optics, Projection, V};
use crate::model::ToneMapMode;
use eframe::glow::{self, HasContext};
use std::collections::HashMap;
use std::sync::Arc;

/// OpenGL returns the bottom scanline first. An odd middle row stays in place.
pub(crate) fn flip_rgba_rows<T>(pixels: &mut [T], width: usize) {
    let stride = width * 4;
    let (top, bottom) = pixels.split_at_mut(pixels.len() / 2);
    for (a, b) in top.chunks_exact_mut(stride).zip(bottom.rchunks_exact_mut(stride)) {
        a.swap_with_slice(b);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub mat: f32,
}

#[derive(Clone)]
pub struct GpuArtQuad {
    pub origin: V,
    pub right: V,
    pub down: V,
    pub brightness: f32,
    pub width: usize,
    pub height: usize,
    pub rgb: Arc<Vec<u8>>,
    pub imag: bool,
    pub shape: crate::stage_tools::LedShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuxHeatmapConfig {
    pub enabled: bool,
    pub half_extent_m: f32,
    pub center_x: f32,
    pub center_z: f32,
    pub max_lux: f32,
    pub contour_step_lux: f32,
}
impl Default for LuxHeatmapConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            half_extent_m: 18.0,
            center_x: 0.0,
            center_z: 0.0,
            max_lux: 2000.0,
            contour_step_lux: 250.0,
        }
    }
}

pub struct GpuFrameInput {
    pub fixture_count:usize,
    pub pj: Projection,
    pub imag_camera: Option<Projection>,
    pub grid: bool,
    pub time: f32,
    pub static_rev: u64,
    pub static_verts: Arc<Vec<GpuVertex>>,
    pub dynamic_verts: Vec<GpuVertex>,
    pub arts: Vec<GpuArtQuad>,
    pub beams: Vec<GpuBeam>,
    pub sprites: Vec<GpuSprite>,
    pub lasers: Vec<GpuLaser>,
    pub work_light: f32,
    pub bloom_strength: f32,
    pub exposure: f32,
    pub tone_map: ToneMapMode,
    pub stage_half_size: [f32; 2],
    pub haze: f32,
    pub haze_turbulence: f32,
    pub shadow_size: usize,
    pub floor_gloss: f32,
    pub lens_flare: f32,
    pub refl_plane_y: f32,
    pub stage_lights_pos: [[f32; 4]; 16],
    pub stage_lights_col: [[f32; 4]; 16],
    pub imag_light_mask: u16,
    pub lux_heatmap: Option<LuxHeatmapConfig>,
    pub photometry_luts: Vec<[f32; 64]>,
}

/// Zero-stall CPU physical illuminance (lux) evaluation at world point `pos` with surface `normal`.
/// Never calls `glReadPixels` and never reads tone-mapped/clipped pixels.
#[allow(dead_code)]
pub fn eval_lux_at_point(beams: &[GpuBeam], pos: [f32; 3], normal: [f32; 3]) -> f32 {
    eval_lux_at_point_with_luts(beams, &[], pos, normal)
}

#[allow(dead_code)]
pub fn eval_lux_at_point_with_luts(
    beams: &[GpuBeam],
    luts: &[[f32; 64]],
    pos: [f32; 3],
    normal: [f32; 3],
) -> f32 {
    let n_len = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    let (nx, ny, nz) = if n_len > 1e-5 {
        (normal[0] / n_len, normal[1] / n_len, normal[2] / n_len)
    } else {
        (0.0, 1.0, 0.0)
    };
    let mut total_lux = 0.0f32;
    for (idx, b) in beams.iter().enumerate() {
        if b.pool_energy <= 0.0005 {
            continue;
        }
        let dx = pos[0] - b.origin.x;
        let dy = pos[1] - b.origin.y;
        let dz = pos[2] - b.origin.z;
        let z = dx * b.axis.x + dy * b.axis.y + dz * b.axis.z;
        if z <= 0.14 || z > b.pool_len {
            continue;
        }
        let ndotl = -(nx * b.axis.x + ny * b.axis.y + nz * b.axis.z);
        if ndotl <= 0.01 {
            continue;
        }
        let r_cone = (b.near + b.slope * z).max(1e-4);
        let u = dx * b.right.x + dy * b.right.y + dz * b.right.z;
        let v = dx * b.front.x + dy * b.front.y + dz * b.front.z;
        let r_norm = (u * u + v * v).sqrt() / r_cone;
        if r_norm >= 1.0 {
            continue;
        }
        let radial = if let Some(lut) = luts.get(idx) {
            optics::eval_photometry_lut(lut, r_norm)
        } else {
            (-2.302_585_f32 * r_norm.max(1e-4).powf(b.profile_power)).exp()
        };
        let half_rad = b.slope.atan().clamp(0.005, 1.54);
        let omega = (std::f32::consts::TAU * (1.0 - half_rad.cos())).max(1e-4);
        let est_lumens = 12_000.0 * b.pool_energy;
        let peak_cd = est_lumens / omega;
        let d2 = (dx * dx + dy * dy + dz * dz).max(0.25);
        total_lux += (peak_cd * radial * ndotl) / d2;
    }
    total_lux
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

pub struct Exposure{
    gl:Arc<glow::Context>,
    framebuffer:glow::Framebuffer,
    texture:glow::Texture,
    program:glow::Program,
    pub sample:usize,
    pub count:usize,
}
impl Exposure{
    pub fn new(gl:Arc<glow::Context>,w:i32,h:i32,count:usize)->Result<Self,String>{
        unsafe{
            let previous=std::num::NonZeroU32::new(gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) as u32).map(glow::NativeFramebuffer);
            let program=compile_program(&gl,FULLSCREEN_VERT,r#"#version 330 core
in vec2 v_uv;
uniform sampler2D image;
uniform float weight;
out vec4 frag_color;
void main(){frag_color=texture(image,v_uv)*weight;}
"#)?;
            let texture=gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D,Some(texture));
            gl.tex_image_2d(glow::TEXTURE_2D,0,glow::RGBA16F as i32,w,h,0,glow::RGBA,glow::FLOAT,glow::PixelUnpackData::Slice(None));
            for key in [glow::TEXTURE_MIN_FILTER,glow::TEXTURE_MAG_FILTER]{
                gl.tex_parameter_i32(glow::TEXTURE_2D,key,glow::LINEAR as i32);
            }
            for key in [glow::TEXTURE_WRAP_S,glow::TEXTURE_WRAP_T]{
                gl.tex_parameter_i32(glow::TEXTURE_2D,key,glow::CLAMP_TO_EDGE as i32);
            }
            let framebuffer=gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER,Some(framebuffer));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER,glow::COLOR_ATTACHMENT0,glow::TEXTURE_2D,Some(texture),0);
            let status=gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER,previous);
            if status!=glow::FRAMEBUFFER_COMPLETE{return Err(format!("Exposure target failed: {status}"))}
            Ok(Self{gl,framebuffer,texture,program,sample:0,count})
        }
    }
}
impl Drop for Exposure{
    fn drop(&mut self){unsafe{
        self.gl.delete_texture(self.texture);self.gl.delete_framebuffer(self.framebuffer);
        self.gl.delete_program(self.program);
    }}
}

#[allow(dead_code)]
pub const GPU_PASS_COUNT: usize = 11;
#[allow(dead_code)]
pub const GPU_PASS_RING: usize = 4;
#[allow(dead_code)]
pub const GPU_PASS_NAMES: [&str; GPU_PASS_COUNT] = [
    "upload",
    "reflection",
    "ground",
    "scene_mesh",
    "art_quads",
    "smoke",
    "haze",
    "pools",
    "flares_lasers",
    "bloom",
    "resolve",
];

/// Pipelined 4x11 ring buffer of `GL_TIME_ELAPSED` queries + CPU sub-timers.
/// Zero overhead when `Option<&mut PassTimings>` is `None` in `GpuStage::paint_sample`,
/// and zero inter-pass `glFinish()` calls when active.
#[allow(dead_code)]
pub struct PassTimings {
    gl: Arc<glow::Context>,
    queries: Option<[[glow::Query; GPU_PASS_COUNT]; GPU_PASS_RING]>,
    active: [[bool; GPU_PASS_COUNT]; GPU_PASS_RING],
    fences: [Option<glow::Fence>; GPU_PASS_RING],
    slot_frame: [Option<usize>; GPU_PASS_RING],
    slot: usize,
    open_pass: Option<usize>,
    pub timer_supported: bool,
    pub gpu_ms: [Vec<f64>; GPU_PASS_COUNT],
    pub gpu_sum_ms: Vec<f64>,
    pub gpu_frame_idx: Vec<usize>,
    pub gpu_wait_ms: Vec<f64>,
    pub cpu_sim_ticks_ms: Vec<f64>,
    pub cpu_led_art_ms: Vec<f64>,
    pub cpu_fixtures_tess_ms: Vec<f64>,
    pub cpu_raycast_shadow_ms: Vec<f64>,
    pub cpu_prep_other_ms: Vec<f64>,
    pub cpu_gl_submit_ms: Vec<f64>,
    pub cpu_total_ms: Vec<f64>,
    pub frame_wall_ms: Vec<f64>,
}

#[allow(dead_code)]
impl PassTimings {
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        let timer_supported =
            gl.version().major >= 4 || gl.supported_extensions().contains("GL_ARB_timer_query");
        let queries = if timer_supported {
            let mut ring: [[Option<glow::Query>; GPU_PASS_COUNT]; GPU_PASS_RING] =
                [[None; GPU_PASS_COUNT]; GPU_PASS_RING];
            for slot in &mut ring {
                for q in slot.iter_mut() {
                    *q = Some(unsafe { gl.create_query()? });
                }
            }
            Some(ring.map(|s| s.map(Option::unwrap)))
        } else {
            None
        };
        Ok(Self {
            gl,
            queries,
            active: [[false; GPU_PASS_COUNT]; GPU_PASS_RING],
            fences: [None; GPU_PASS_RING],
            slot_frame: [None; GPU_PASS_RING],
            slot: 0,
            open_pass: None,
            timer_supported,
            gpu_ms: std::array::from_fn(|_| Vec::new()),
            gpu_sum_ms: Vec::new(),
            gpu_frame_idx: Vec::new(),
            gpu_wait_ms: Vec::new(),
            cpu_sim_ticks_ms: Vec::new(),
            cpu_led_art_ms: Vec::new(),
            cpu_fixtures_tess_ms: Vec::new(),
            cpu_raycast_shadow_ms: Vec::new(),
            cpu_prep_other_ms: Vec::new(),
            cpu_gl_submit_ms: Vec::new(),
            cpu_total_ms: Vec::new(),
            frame_wall_ms: Vec::new(),
        })
    }

    pub fn begin_frame(&mut self, frame_idx: usize) {
        let slot = self.slot;
        if self.slot_frame[slot].is_some() {
            unsafe { self.harvest_slot(slot, true) };
        }
        self.active[slot] = [false; GPU_PASS_COUNT];
        self.slot_frame[slot] = Some(frame_idx);
        self.open_pass = None;
    }

    #[inline]
    unsafe fn begin_pass(&mut self, pass: usize) {
        if let Some(queries) = &self.queries {
            debug_assert!(self.open_pass.is_none());
            self.active[self.slot][pass] = true;
            self.open_pass = Some(pass);
            self.gl.begin_query(glow::TIME_ELAPSED, queries[self.slot][pass]);
        }
    }

    #[inline]
    unsafe fn end_pass(&mut self, pass: usize) {
        if self.queries.is_some() && self.open_pass == Some(pass) {
            self.gl.end_query(glow::TIME_ELAPSED);
            self.open_pass = None;
        }
    }

    pub fn end_frame(&mut self) {
        unsafe {
            if self.open_pass.is_some() {
                self.gl.end_query(glow::TIME_ELAPSED);
                self.open_pass = None;
            }
            if let Some(old) = self.fences[self.slot].take() {
                self.gl.delete_sync(old);
            }
            self.fences[self.slot] = self
                .gl
                .fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0)
                .ok();
            self.gl.flush();
        }
        self.slot = (self.slot + 1) % GPU_PASS_RING;
    }

    pub fn finish(&mut self) {
        unsafe {
            self.gl.finish();
            for step in 0..GPU_PASS_RING {
                let s = (self.slot + step) % GPU_PASS_RING;
                if self.slot_frame[s].is_some() {
                    self.harvest_slot(s, false);
                }
            }
        }
    }

    unsafe fn harvest_slot(&mut self, slot: usize, wait_fence: bool) {
        let Some(frame_idx) = self.slot_frame[slot].take() else {
            return;
        };
        if let Some(fence) = self.fences[slot].take() {
            if wait_fence {
                loop {
                    let status = self.gl.client_wait_sync(
                        fence,
                        glow::SYNC_FLUSH_COMMANDS_BIT,
                        100_000_000,
                    );
                    if status == glow::ALREADY_SIGNALED
                        || status == glow::CONDITION_SATISFIED
                        || status == glow::WAIT_FAILED
                    {
                        break;
                    }
                }
            }
            self.gl.delete_sync(fence);
        }
        if let Some(queries) = &self.queries {
            let mut sum = 0.0f64;
            for pass in 0..GPU_PASS_COUNT {
                let ms = if self.active[slot][pass] {
                    let ns = self
                        .gl
                        .get_query_parameter_u32(queries[slot][pass], glow::QUERY_RESULT);
                    if ns == u32::MAX {
                        0.0
                    } else {
                        ns as f64 / 1e6
                    }
                } else {
                    0.0
                };
                self.gpu_ms[pass].push(ms);
                sum += ms;
            }
            self.gpu_sum_ms.push(sum);
            self.gpu_frame_idx.push(frame_idx);
        }
        self.active[slot] = [false; GPU_PASS_COUNT];
    }
}

impl Drop for PassTimings {
    fn drop(&mut self) {
        unsafe {
            for f in self.fences.iter_mut() {
                if let Some(fence) = f.take() {
                    self.gl.delete_sync(fence);
                }
            }
            if let Some(queries) = self.queries.take() {
                for slot in queries {
                    for q in slot {
                        self.gl.delete_query(q);
                    }
                }
            }
        }
    }
}
const BEAM_TEX_STRIDE_VEC4: usize = 12;
const GOBO_RES: i32 = 256;
const NOISE3D_RES: usize = 32;
const IES_LUT_RES: i32 = 64;
const LUX_MAP_RES: i32 = 256;

struct ArtSlotTex {
    tex: glow::Texture,
    w: i32,
    h: i32,
    hash: u64,
}

#[derive(Clone, Copy, Default)]
struct DrawRange {
    first: i32,
    count: i32,
}

struct ArtRange {
    first: i32,
    count: i32,
    brightness: f32,
    // None samples the live camera and is omitted while drawing the camera itself.
    texture: Option<glow::Texture>,
}

pub struct GpuStage {
    gl: Arc<glow::Context>,
    empty_vao: glow::VertexArray,
    mesh_vao: glow::VertexArray,
    static_vbo: glow::Buffer,
    static_count: i32,
    static_rev: u64,
    dyn_vbo: glow::Buffer,
    unit_box_vao: glow::VertexArray,
    unit_box_vbo: glow::Buffer,
    beam_data_tex: glow::Texture,
    beam_data_cap: i32,
    beam_data: Vec<[f32; 4]>,
    ies_lut_tex: glow::Texture,
    ies_lut_cap: i32,
    ies_lut_scratch: Vec<f32>,
    lux_fbo: Option<glow::Framebuffer>,
    lux_tex: Option<glow::Texture>,
    uniform_locs: HashMap<(glow::Program, &'static str), Option<glow::UniformLocation>>,
    art_vao: glow::VertexArray,
    art_vbo: glow::Buffer,
    art_textures: Vec<ArtSlotTex>,
    art_rgba: Vec<u8>,
    art_verts: Vec<ArtVertex>,
    art_ranges: Vec<ArtRange>,
    shadow_atlas: glow::Texture,
    shadow_atlas_size: [i32; 2],
    shadow_atlas_is_empty: bool,
    shadow_atlas_hash: u64,
    shadow_scratch: Vec<f32>,
    noise3d_tex: glow::Texture,
    sprite_vao: glow::VertexArray,
    sprite_vbo: glow::Buffer,
    sprite_verts: Vec<SpriteVertex>,
    fbo: Option<glow::Framebuffer>,
    color_only_fbo: Option<glow::Framebuffer>,
    color_tex: Option<glow::Texture>,
    depth_tex: Option<glow::Texture>,
    fbo_size: [i32; 2],
    imag_fbo: Option<glow::Framebuffer>,
    imag_color_only_fbo: Option<glow::Framebuffer>,
    imag_tex: Option<glow::Texture>,
    imag_depth: Option<glow::Texture>,
    haze_fbo: Option<glow::Framebuffer>,
    haze_tex: Option<glow::Texture>,
    haze_size: [i32; 2],
    msaa_fbo: Option<glow::Framebuffer>,
    msaa_color: Option<glow::Renderbuffer>,
    msaa_depth: Option<glow::Renderbuffer>,
    msaa_samples: i32,
    bloom_fbo: [Option<glow::Framebuffer>; 4],
    bloom_tex: [Option<glow::Texture>; 4],
    bloom_size: [[i32; 2]; 4],
    refl_fbo: Option<glow::Framebuffer>,
    refl_color_only_fbo: Option<glow::Framebuffer>,
    refl_tex: Option<glow::Texture>,
    refl_depth: Option<glow::Texture>,
    refl_size: [i32; 2],
    gobo_array: glow::Texture,
    gobo_cap: i32,
    gobo_count: i32,
    gobo_layers: [Option<i32>; 14],
    custom_gobo_layers: HashMap<u64, i32>,
    gobo_cache_linear: Vec<Vec<f32>>,
    prog_ground: glow::Program,
    prog_mesh: glow::Program,
    prog_art: glow::Program,
    prog_beam: glow::Program,
    prog_pool: glow::Program,
    prog_haze_upsample: glow::Program,
    prog_sprite: glow::Program,
    prog_imag_average: glow::Program,
    prog_bloom_down: glow::Program,
    prog_bloom_up: glow::Program,
    prog_resolve: glow::Program,
    prog_lux_accum: glow::Program,
}

// Safety: all painting and on-demand readback run on the thread owning the current GL context.
unsafe impl Send for GpuStage {}
unsafe impl Sync for GpuStage {}

impl GpuStage {
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        unsafe {
            let empty_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let mesh_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let static_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let dyn_vbo = gl.create_buffer().map_err(|e| e.to_string())?;

            // Static 36-vertex unit frustum box [-1,+1]^2 x [0,1] for instanced beams & pools.
            let unit_box_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let unit_box_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let unit_verts = unit_box_verts();
            gl.bind_vertex_array(Some(unit_box_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(unit_box_vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                bytes_of_slice(&unit_verts),
                glow::STATIC_DRAW,
            );
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 12, 0);

            let beam_data_tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(beam_data_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let art_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let art_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(art_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(art_vbo));
            let art_stride = std::mem::size_of::<ArtVertex>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, art_stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, art_stride, 12);

            let sprite_vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let sprite_vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(sprite_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(sprite_vbo));
            let sp_stride = std::mem::size_of::<SpriteVertex>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, sp_stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, sp_stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, sp_stride, 20);
            gl.enable_vertex_attrib_array(3);
            gl.vertex_attrib_pointer_f32(3, 2, glow::FLOAT, false, sp_stride, 36);

            let shadow_atlas = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(shadow_atlas));
            let zero_f = [0.0f32];
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R32F as i32,
                1,
                1,
                0,
                glow::RED,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(bytes_of_slice(&zero_f))),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);

            // One trilinear sample returns both cloud and billow densities.
            let noise3d_tex = create_noise3d_tex(&gl)?;

            // Linear R16F mipmapped 2D texture array for all built-in + custom gobos.
            let gobo_cap = 32;
            let gobo_array = alloc_gobo_array(&gl, gobo_cap)?;

            let ies_lut_tex = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(ies_lut_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            let prog_ground = compile_program(&gl, FULLSCREEN_VERT, &[STAGE_LIGHTS, SURFACE_GLSL, GROUND_FRAG].concat())?;
            let prog_mesh = compile_program(&gl, MESH_VERT, &[STAGE_LIGHTS, SURFACE_GLSL, MESH_FRAG].concat())?;
            let prog_art = compile_program(&gl, ART_VERT, ART_FRAG)?;
            let prog_beam = compile_program(&gl, BEAM_VERT, BEAM_FRAG)?;
            let prog_pool = compile_program(&gl, POOL_VERT, POOL_FRAG)?;
            let prog_haze_upsample = compile_program(&gl, FULLSCREEN_VERT, HAZE_UPSAMPLE_FRAG)?;
            let prog_sprite = compile_program(&gl, SPRITE_VERT, &[STAGE_LIGHTS, SPRITE_FRAG].concat())?;
            let prog_imag_average = compile_program(&gl, FULLSCREEN_VERT, IMAG_AVERAGE_FRAG)?;
            let prog_bloom_down = compile_program(&gl, FULLSCREEN_VERT, BLOOM_DOWN_FRAG)?;
            let prog_bloom_up = compile_program(&gl, FULLSCREEN_VERT, BLOOM_UP_FRAG)?;
            let prog_resolve = compile_program(&gl, FULLSCREEN_VERT, RESOLVE_FRAG)?;
            let prog_lux_accum = compile_program(&gl, LUX_ACCUM_VERT, LUX_ACCUM_FRAG)?;

            Ok(Self {
                gl: gl.clone(),
                empty_vao,
                mesh_vao,
                static_vbo,
                static_count: 0,
                static_rev: u64::MAX,
                dyn_vbo,
                unit_box_vao,
                unit_box_vbo,
                beam_data_tex,
                beam_data_cap: 0,
                beam_data: Vec::new(),
                ies_lut_tex,
                ies_lut_cap: 0,
                ies_lut_scratch: Vec::new(),
                lux_fbo: None,
                lux_tex: None,
                uniform_locs: HashMap::new(),
                art_vao,
                art_vbo,
                art_textures: Vec::new(),
                art_rgba: Vec::new(),
                art_verts: Vec::new(),
                art_ranges: Vec::new(),
                shadow_atlas,
                shadow_atlas_size: [1, 1],
                shadow_atlas_is_empty: true,
                shadow_atlas_hash: 0,
                shadow_scratch: Vec::new(),
                noise3d_tex,
                sprite_vao,
                sprite_vbo,
                sprite_verts: Vec::new(),
                fbo: None,
                color_only_fbo: None,
                color_tex: None,
                depth_tex: None,
                fbo_size: [0, 0],
                imag_fbo: None,
                imag_color_only_fbo: None,
                imag_tex: None,
                imag_depth: None,
                haze_fbo: None,
                haze_tex: None,
                haze_size: [0, 0],
                msaa_fbo: None,
                msaa_color: None,
                msaa_depth: None,
                msaa_samples: 1,
                bloom_fbo: [None; 4],
                bloom_tex: [None; 4],
                bloom_size: [[0, 0]; 4],
                refl_fbo: None,
                refl_color_only_fbo: None,
                refl_tex: None,
                refl_depth: None,
                refl_size: [0, 0],
                gobo_array,
                gobo_cap,
                gobo_count: 0,
                gobo_layers: [None; 14],
                custom_gobo_layers: HashMap::new(),
                gobo_cache_linear: Vec::new(),
                prog_ground,
                prog_mesh,
                prog_art,
                prog_beam,
                prog_pool,
                prog_haze_upsample,
                prog_sprite,
                prog_imag_average,
                prog_bloom_down,
                prog_bloom_up,
                prog_resolve,
                prog_lux_accum,
            })
        }
    }

    #[allow(dead_code)]
    pub fn set_liquid_glass_hud(
        &mut self,
        _mode: u8,
        _rects_uv: &[[f32; 4]],
        _radii_uv: &[f32],
        _pointer_uv: [f32; 2],
    ) {}

    unsafe fn ensure_fbo(&mut self, w: i32, h: i32) {
        let bw = (w / 2).max(1);
        let bh = (h / 2).max(1);
        if self.fbo_size != [w, h] || self.fbo.is_none() {
            let gl = &self.gl;
            if let Some(f) = self.fbo.take() { gl.delete_framebuffer(f); }
            if let Some(f) = self.color_only_fbo.take() { gl.delete_framebuffer(f); }
            if let Some(t) = self.color_tex.take() { gl.delete_texture(t); }
            if let Some(t) = self.depth_tex.take() { gl.delete_texture(t); }
            if let Some(f) = self.msaa_fbo.take() { gl.delete_framebuffer(f); }
            if let Some(r) = self.msaa_color.take() { gl.delete_renderbuffer(r); }
            if let Some(r) = self.msaa_depth.take() { gl.delete_renderbuffer(r); }
            self.msaa_samples = 1;

            let (fbo, color_only_fbo, color_tex, depth_tex) = scene_target(gl, w, h, glow::RGBA16F);
            self.fbo = Some(fbo);
            self.color_only_fbo = Some(color_only_fbo);
            self.color_tex = Some(color_tex);
            self.depth_tex = Some(depth_tex);
            self.fbo_size = [w, h];

            let max_s = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(1, 4);
            if max_s > 1 {
                if let (Ok(mfbo), Ok(mcol), Ok(mdep)) = (
                    gl.create_framebuffer(),
                    gl.create_renderbuffer(),
                    gl.create_renderbuffer(),
                ) {
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(mcol));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, max_s, glow::RGBA16F, w, h);
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(mdep));
                    gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, max_s, glow::DEPTH_COMPONENT24, w, h);
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(mfbo));
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(mcol));
                    gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(mdep));
                    gl.bind_renderbuffer(glow::RENDERBUFFER, None);
                    if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                        self.msaa_fbo = Some(mfbo);
                        self.msaa_color = Some(mcol);
                        self.msaa_depth = Some(mdep);
                        self.msaa_samples = max_s;
                    } else {
                        gl.delete_framebuffer(mfbo);
                        gl.delete_renderbuffer(mcol);
                        gl.delete_renderbuffer(mdep);
                    }
                }
            }
        }
        if self.haze_size != [bw, bh] || self.haze_fbo.is_none() {
            let gl = &self.gl;
            if let Some(f) = self.haze_fbo.take() { gl.delete_framebuffer(f); }
            if let Some(t) = self.haze_tex.take() { gl.delete_texture(t); }
            let (fbo, tex) = color_target(gl, bw, bh, glow::RGBA16F);
            self.haze_fbo = Some(fbo);
            self.haze_tex = Some(tex);
            self.haze_size = [bw, bh];
        }
        for i in 0..self.bloom_size.len() {
            let size = [(w >> (i + 1)).max(1), (h >> (i + 1)).max(1)];
            if self.bloom_size[i] == size { continue; }
            let gl = &self.gl;
            if let Some(f) = self.bloom_fbo[i].take() { gl.delete_framebuffer(f); }
            if let Some(t) = self.bloom_tex[i].take() { gl.delete_texture(t); }
            let (fbo, tex) = color_target(gl, size[0], size[1], glow::RGBA16F);
            self.bloom_fbo[i] = Some(fbo);
            self.bloom_tex[i] = Some(tex);
            self.bloom_size[i] = size;
        }
        if self.refl_size != [bw, bh] || self.refl_fbo.is_none() {
            let gl = &self.gl;
            if let Some(f) = self.refl_fbo.take() { gl.delete_framebuffer(f); }
            if let Some(f) = self.refl_color_only_fbo.take() { gl.delete_framebuffer(f); }
            if let Some(t) = self.refl_tex.take() { gl.delete_texture(t); }
            if let Some(t) = self.refl_depth.take() { gl.delete_texture(t); }

            let (refl_fbo, refl_color_only_fbo, refl_tex, refl_depth) = scene_target(gl, bw, bh, glow::RGBA16F);

            self.refl_fbo = Some(refl_fbo);
            self.refl_color_only_fbo = Some(refl_color_only_fbo);
            self.refl_tex = Some(refl_tex);
            self.refl_depth = Some(refl_depth);
            self.refl_size = [bw, bh];
        }
    }

    unsafe fn push_gobo_layer(&mut self, pixels: &[u8]) -> i32 {
        let mut linear = Vec::with_capacity(pixels.len());
        for &b in pixels {
            let s = b as f32 / 255.0;
            let lin = if s < 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            };
            linear.push(lin);
        }
        let layer = self.gobo_count;
        if layer >= self.gobo_cap {
            let new_cap = (self.gobo_cap * 2).max(layer + 1);
            if let Ok(new_arr) = alloc_gobo_array(&self.gl, new_cap) {
                self.gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(new_arr));
                for (i, cached) in self.gobo_cache_linear.iter().enumerate() {
                    self.gl.tex_sub_image_3d(
                        glow::TEXTURE_2D_ARRAY,
                        0,
                        0,
                        0,
                        i as i32,
                        GOBO_RES,
                        GOBO_RES,
                        1,
                        glow::RED,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(Some(bytes_of_slice(cached))),
                    );
                }
                self.gl.delete_texture(self.gobo_array);
                self.gobo_array = new_arr;
                self.gobo_cap = new_cap;
            }
        }
        self.gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.gobo_array));
        self.gl.tex_sub_image_3d(
            glow::TEXTURE_2D_ARRAY,
            0,
            0,
            0,
            layer,
            GOBO_RES,
            GOBO_RES,
            1,
            glow::RED,
            glow::FLOAT,
            glow::PixelUnpackData::Slice(Some(bytes_of_slice(&linear))),
        );
        self.gobo_cache_linear.push(linear);
        self.gobo_count += 1;
        layer
    }

    unsafe fn gobo_layer(&mut self, beam: &GpuBeam, dirty: &mut bool) -> i32 {
        let Some(g) = beam.gobo_id else {
            return -1;
        };
        if let Some(custom) = &beam.custom {
            if let Some(mask) = custom.mask() {
                let key = custom.key();
                if let Some(&layer) = self.custom_gobo_layers.get(&key) {
                    return layer;
                }
                let layer = self.push_gobo_layer(&mask.pixels);
                self.custom_gobo_layers.insert(key, layer);
                *dirty = true;
                return layer;
            }
        }
        let idx = g.min(13);
        if let Some(layer) = self.gobo_layers[idx] {
            return layer;
        }
        let mask = optics::mask(idx);
        let layer = self.push_gobo_layer(&mask.pixels);
        self.gobo_layers[idx] = Some(layer);
        *dirty = true;
        layer
    }

    pub fn paint(&mut self, vp_x: i32, vp_y: i32, vp_w: i32, vp_h: i32, frame: &GpuFrameInput) {
        self.paint_sample(vp_x, vp_y, vp_w, vp_h, frame, None, None)
    }

    pub fn hdr_size(&self) -> Option<(usize, usize)> {
        self.fbo.map(|_| (self.fbo_size[0] as usize, self.fbo_size[1] as usize))
    }

    /// Render a fresh frame without touching the display or applying bloom and ACES.
    pub fn read_hdr_linear_f32(&mut self, frame: &GpuFrameInput, preview: bool) -> Result<Vec<f32>, String> {
        let (w, h) = (frame.pj.w, frame.pj.h);
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            return Err("Invalid HDR frame dimensions.".into());
        }
        let mut pixels = vec![0f32; 4 * w * h];
        unsafe {
            let gl = self.gl.clone();
            let draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            let pack = gl.get_parameter_buffer(glow::PIXEL_PACK_BUFFER_BINDING);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let mut viewport = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);

            self.draw_linear_scene(w as i32, h as i32, frame, preview, None);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.fbo);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            // Keep foreign pixel-store state from offsetting or striding past the client slice.
            let stores = [glow::PACK_ROW_LENGTH, glow::PACK_SKIP_PIXELS, glow::PACK_SKIP_ROWS, glow::PACK_SWAP_BYTES]
                .map(|key| (key, gl.get_parameter_i32(key)));
            for (key, _) in stores { gl.pixel_store_i32(key, 0); }
            let bytes = std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), pixels.len() * 4);
            gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(bytes)));
            for (key, value) in stores { gl.pixel_store_i32(key, value); }
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, pack);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
            gl.depth_mask(true);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            if scissor { gl.enable(glow::SCISSOR_TEST); }
            let error = gl.get_error();
            if error != glow::NO_ERROR {
                return Err(format!("OpenGL HDR readback error 0x{error:x}"));
            }
        }
        flip_rgba_rows(&mut pixels, w);
        Ok(pixels)
    }

    fn draw_linear_scene(
        &mut self,
        vp_w: i32,
        vp_h: i32,
        frame: &GpuFrameInput,
        preview: bool,
        mut timings: Option<&mut PassTimings>,
    ) {
        unsafe {
            let pj = frame.pj;
            let has_refl = frame.floor_gloss > 0.02 && pj.eye.y > frame.refl_plane_y + 0.05;

            let smoke_sprites: Vec<_> = frame.sprites.iter().filter(|s| !s.additive).copied().collect();
            let add_sprites: Vec<_> = frame.sprites.iter().filter(|s| s.additive).copied().collect();

            // Pass 0 (timer): ALL resource uploads BEFORE entering any render pass!
            // Zero mid-pass glTexImage2D / glBufferData calls => preserves Apple TBDR tile residency.
            if let Some(t) = timings.as_deref_mut() { t.begin_pass(0); }
            self.ensure_fbo(vp_w, vp_h);

            // 0.1 Lazy-upload new linear gobos into R16F mipmapped 2D texture array.
            let mut gobo_dirty = false;
            let mut gobo_layers_for_beams = Vec::with_capacity(frame.beams.len());
            for b in &frame.beams {
                gobo_layers_for_beams.push(self.gobo_layer(b, &mut gobo_dirty));
            }
            if gobo_dirty {
                self.gl.active_texture(glow::TEXTURE1);
                self.gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.gobo_array));
                self.gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
            }

            let gl_ctx = self.gl.clone();
            let gl = gl_ctx.as_ref();

            // 0.2 Shadow atlas: skip upload when empty or unchanged; tex_sub_image_2d when dirty.
            let side = frame.shadow_size.max(1) as i32;
            self.shadow_scratch.clear();
            let mut any_shadow_updated = false;
            let mut rows = Vec::with_capacity(frame.beams.len());
            for b in &frame.beams {
                if b.shadow.is_empty() {
                    rows.push(-1i32);
                } else {
                    debug_assert_eq!(b.shadow.len(), frame.shadow_size * frame.shadow_size);
                    let row = self.shadow_scratch.len() as i32 / side;
                    self.shadow_scratch.extend_from_slice(&b.shadow);
                    any_shadow_updated |= b.shadow_updated;
                    rows.push(row);
                }
            }
            gl.active_texture(glow::TEXTURE4);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_atlas));
            if self.shadow_scratch.is_empty() {
                if !self.shadow_atlas_is_empty {
                    let zero_f = [0.0f32];
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::R32F as i32,
                        1,
                        1,
                        0,
                        glow::RED,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(Some(bytes_of_slice(&zero_f))),
                    );
                    self.shadow_atlas_size = [1, 1];
                    self.shadow_atlas_is_empty = true;
                    self.shadow_atlas_hash = 0;
                }
            } else {
                let sw = side;
                let sh = self.shadow_scratch.len() as i32 / side;
                let shash = fast_hash_bytes(bytes_of_slice(&self.shadow_scratch));
                if self.shadow_atlas_size != [sw, sh] || self.shadow_atlas_is_empty {
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::R32F as i32,
                        sw,
                        sh,
                        0,
                        glow::RED,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(Some(bytes_of_slice(&self.shadow_scratch))),
                    );
                    self.shadow_atlas_size = [sw, sh];
                    self.shadow_atlas_is_empty = false;
                    self.shadow_atlas_hash = shash;
                } else if any_shadow_updated || shash != self.shadow_atlas_hash {
                    gl.tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        0,
                        0,
                        sw,
                        sh,
                        glow::RED,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(Some(bytes_of_slice(&self.shadow_scratch))),
                    );
                    self.shadow_atlas_hash = shash;
                }
            }

            // 0.3 Pack all beam & pool parameters into 12 x N RGBA32F data texture (uploaded once/frame).
            let beam_count = frame.beams.len() as i32;
            if beam_count > 0 {
                self.beam_data.clear();
                self.beam_data.reserve(frame.beams.len() * BEAM_TEX_STRIDE_VEC4);
                for (idx, b) in frame.beams.iter().enumerate() {
                    let (sin_a, cos_a) = b.angle.sin_cos();
                    let u_axis = b.right * cos_a - b.front * sin_a;
                    let v_axis = b.front * cos_a + b.right * sin_a;
                    self.beam_data.push([b.origin.x, b.origin.y, b.origin.z, b.near]);
                    self.beam_data.push([b.axis.x, b.axis.y, b.axis.z, b.slope]);
                    self.beam_data.push([b.right.x, b.right.y, b.right.z, b.len]);
                    self.beam_data.push([b.front.x, b.front.y, b.front.z, b.pool_len]);
                    self.beam_data.push([u_axis.x, u_axis.y, u_axis.z, cos_a]);
                    self.beam_data.push([v_axis.x, v_axis.y, v_axis.z, sin_a]);
                    self.beam_data.push([b.color[0], b.color[1], b.color[2], b.haze_gain]);
                    self.beam_data.push([b.color2[0], b.color2[1], b.color2[2], b.color_split]);
                    self.beam_data.push(b.shutter_blades);
                    self.beam_data.push([b.shutter_rot, b.frost, b.profile_power, b.animation]);
                    self.beam_data.push([
                        b.gobo_shift,
                        b.focus_blur,
                        b.pool_energy,
                        gobo_layers_for_beams[idx] as f32,
                    ]);
                    self.beam_data.push([
                        rows[idx] as f32,
                        if b.core { 1.0 } else { 0.0 },
                        0.0,
                        0.0,
                    ]);
                }
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.beam_data_tex));
                if beam_count > self.beam_data_cap {
                    let new_cap = (beam_count as usize).next_power_of_two().max(64) as i32;
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA32F as i32,
                        BEAM_TEX_STRIDE_VEC4 as i32,
                        new_cap,
                        0,
                        glow::RGBA,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(None),
                    );
                    self.beam_data_cap = new_cap;
                }
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    BEAM_TEX_STRIDE_VEC4 as i32,
                    beam_count,
                    glow::RGBA,
                    glow::FLOAT,
                    glow::PixelUnpackData::Slice(Some(bytes_of_slice(&self.beam_data))),
                );

                // 0.3b Upload 64xN R32F IES/photometric radial LUT rows on TEXTURE6.
                self.ies_lut_scratch.clear();
                self.ies_lut_scratch
                    .reserve(frame.beams.len() * IES_LUT_RES as usize);
                for (idx, b) in frame.beams.iter().enumerate() {
                    if let Some(lut) = frame.photometry_luts.get(idx) {
                        self.ies_lut_scratch.extend_from_slice(lut);
                    } else {
                        for s in 0..IES_LUT_RES {
                            let r = s as f32 / (IES_LUT_RES - 1) as f32;
                            let v = (-2.302_585_f32 * r.max(1e-4).powf(b.profile_power)).exp();
                            self.ies_lut_scratch
                                .push(if s == 0 { 1.0 } else { v.clamp(0.0, 1.0) });
                        }
                    }
                }
                gl.active_texture(glow::TEXTURE6);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.ies_lut_tex));
                if beam_count > self.ies_lut_cap {
                    let new_cap = (beam_count as usize).next_power_of_two().max(64) as i32;
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::R32F as i32,
                        IES_LUT_RES,
                        new_cap,
                        0,
                        glow::RED,
                        glow::FLOAT,
                        glow::PixelUnpackData::Slice(None),
                    );
                    self.ies_lut_cap = new_cap;
                }
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    IES_LUT_RES,
                    beam_count,
                    glow::RED,
                    glow::FLOAT,
                    glow::PixelUnpackData::Slice(Some(bytes_of_slice(&self.ies_lut_scratch))),
                );
            }

            // 0.4 Per-LED persistent RGBA8 textures + single batched art_vbo upload BEFORE any render pass!
            // Eliminates the #1 P0 bottleneck (7x/14x mid-pass glTexImage2D render-pass splits).
            self.art_verts.clear();
            self.art_ranges.clear();
            if !frame.arts.is_empty() {
                gl.active_texture(glow::TEXTURE0);
                let mut slot_index = 0;
                for art in &frame.arts {
                    let first = self.art_verts.len() as i32;
                    for [u, v] in art.shape.uv_triangles() {
                        let pt = art.origin + art.right * u + art.down * v;
                        self.art_verts.push(ArtVertex {
                            pos: [pt.x, pt.y, pt.z],
                            uv: [u, if art.imag { 1. - v } else { v }],
                        });
                    }
                    let count = self.art_verts.len() as i32 - first;
                    let brightness = art.brightness;
                    if art.imag {
                        self.art_ranges.push(ArtRange { first, count, brightness, texture: None });
                        continue;
                    }
                    if self.art_textures.len() == slot_index {
                        let tex = gl.create_texture().unwrap();
                        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                        self.art_textures.push(ArtSlotTex { tex, w: 0, h: 0, hash: 0 });
                    }
                    let aw = art.width as i32;
                    let ah = art.height as i32;
                    let h = fast_hash_bytes(&art.rgb)
                        ^ ((aw as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                        ^ ((ah as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
                    let slot = &mut self.art_textures[slot_index];
                    slot_index += 1;
                    if slot.w != aw || slot.h != ah || slot.hash != h {
                        let px_count = (art.width * art.height).min(art.rgb.len() / 3);
                        self.art_rgba.resize(art.width * art.height * 4, 255);
                        let src = &art.rgb;
                        let dst = &mut self.art_rgba;
                        for p in 0..px_count {
                            let si = p * 3;
                            let di = p * 4;
                            dst[di] = src[si];
                            dst[di + 1] = src[si + 1];
                            dst[di + 2] = src[si + 2];
                            dst[di + 3] = 255;
                        }
                        gl.bind_texture(glow::TEXTURE_2D, Some(slot.tex));
                        if slot.w != aw || slot.h != ah {
                            gl.tex_image_2d(
                                glow::TEXTURE_2D,
                                0,
                                glow::RGBA8 as i32,
                                aw,
                                ah,
                                0,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                glow::PixelUnpackData::Slice(Some(&self.art_rgba)),
                            );
                            slot.w = aw;
                            slot.h = ah;
                        } else {
                            gl.tex_sub_image_2d(
                                glow::TEXTURE_2D,
                                0,
                                0,
                                0,
                                aw,
                                ah,
                                glow::RGBA,
                                glow::UNSIGNED_BYTE,
                                glow::PixelUnpackData::Slice(Some(&self.art_rgba)),
                            );
                        }
                        slot.hash = h;
                    }
                    self.art_ranges.push(ArtRange { first, count, brightness, texture: Some(slot.tex) });
                }
                if !self.art_verts.is_empty() {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.art_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        bytes_of_slice(&self.art_verts),
                        glow::STREAM_DRAW,
                    );
                }
            }

            // 0.5 Batch ALL smoke/flare/laser vertices (main + optional reflection) into sprite_vbo pre-pass.
            self.sprite_verts.clear();
            let mut view = |camera| (camera, [
                append_sprite_verts(&mut self.sprite_verts, camera, &smoke_sprites),
                append_sprite_verts(&mut self.sprite_verts, camera, &add_sprites),
                append_laser_verts(&mut self.sprite_verts, camera, &frame.lasers),
            ]);
            let main = view(pj);
            let reflection = has_refl.then(|| view(reflect_projection(pj, frame.refl_plane_y)));
            let imag = frame.imag_camera.map(view);
            if !self.sprite_verts.is_empty() {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.sprite_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    bytes_of_slice(&self.sprite_verts),
                    glow::STREAM_DRAW,
                );
            }

            // 0.6 Upload static & dynamic mesh buffers once for both reflection and main passes.
            if self.static_rev != frame.static_rev {
                self.static_rev = frame.static_rev;
                self.static_count = frame.static_verts.len() as i32;
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.static_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    bytes_of_slice(&frame.static_verts),
                    glow::STATIC_DRAW,
                );
            }
            if !frame.dynamic_verts.is_empty() {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.dyn_vbo));
                gl.buffer_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    bytes_of_slice(&frame.dynamic_verts),
                    glow::STREAM_DRAW,
                );
            }
            gl.active_texture(glow::TEXTURE0);

            // 0.7 Allocate optional targets before either camera starts drawing.
            if let Some(camera) = frame.imag_camera.filter(|_| self.imag_fbo.is_none()) {
                let (fbo, color_only, tex, depth) = scene_target(gl, camera.w as i32, camera.h as i32, glow::RGBA8);
                self.imag_fbo = Some(fbo);
                self.imag_color_only_fbo = Some(color_only);
                self.imag_tex = Some(tex);
                self.imag_depth = Some(depth);
            }
            if self.lux_fbo.is_none() && frame.lux_heatmap.is_some_and(|c| c.enabled) {
                let ltex = gl.create_texture().unwrap();
                gl.active_texture(glow::TEXTURE7);
                gl.bind_texture(glow::TEXTURE_2D, Some(ltex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::R32F as i32,
                    LUX_MAP_RES,
                    LUX_MAP_RES,
                    0,
                    glow::RED,
                    glow::FLOAT,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                let lfbo = gl.create_framebuffer().unwrap();
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(lfbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(ltex),
                    0,
                );
                self.lux_tex = Some(ltex);
                self.lux_fbo = Some(lfbo);
            }
            gl.active_texture(glow::TEXTURE0);
            if let Some(t) = timings.as_deref_mut() { t.end_pass(0); }

            if let Some(camera) = imag {
                let size = [camera.0.w as i32, camera.0.h as i32];
                self.draw_view(frame, camera, None, size, false, true, None);
                if frame.imag_light_mask != 0 {
                    // Use one idle bloom texel until resolve, with no camera readback or self-lighting.
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.bloom_fbo[3]);
                    gl.viewport(0, 0, 1, 1);
                    gl.disable(glow::BLEND);
                    gl.disable(glow::DEPTH_TEST);
                    gl.disable(glow::CULL_FACE);
                    gl.bind_vertex_array(Some(self.empty_vao));
                    gl.use_program(Some(self.prog_imag_average));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, self.imag_tex);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                }
            }
            self.draw_view(frame, main, reflection, [vp_w, vp_h], preview, false, timings);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_view(
        &mut self,
        frame: &GpuFrameInput,
        (pj, [main_smoke_range, main_add_range, main_laser_range]): (Projection, [DrawRange; 3]),
        reflection: Option<(Projection, [DrawRange; 3])>,
        [vp_w, vp_h]: [i32; 2],
        preview: bool,
        imag: bool,
        mut timings: Option<&mut PassTimings>,
    ) {
        unsafe {
            let gl = self.gl.as_ref();
            let has_refl = reflection.is_some();
            let dense = frame.fixture_count > 40 && preview;
            let beam_count = frame.beams.len() as i32;
            let aspect = vp_w as f32 / vp_h as f32;
            let tan_half = pj.h as f32 / (2. * pj.focal);
            let far = pj.far;
            let near = (far * 0.0004).clamp(0.1, 0.38);
            let vp_mat = build_view_proj(pj.eye, pj.fwd, pj.right, pj.up, aspect, tan_half, near, far);
            let rig_height = estimate_rig_height(frame);

            let light_count = frame.stage_lights_col.iter()
                .rposition(|c| c[3] > 0.001)
                .map_or(0, |i| i as i32 + 1);

            let locs = &mut self.uniform_locs;
            let mut loc = |prog: glow::Program, name: &'static str| {
                locs.entry((prog, name))
                    .or_insert_with(|| gl.get_uniform_location(prog, name))
                    .clone()
            };

            gl.active_texture(glow::TEXTURE8);
            gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[3]);
            for prog in [self.prog_ground, self.prog_mesh, self.prog_sprite] {
                if prog == self.prog_sprite && main_smoke_range.count == 0 { continue; }
                gl.use_program(Some(prog));
                gl.uniform_1_i32(loc(prog, "u_light_count").as_ref(), light_count);
                gl.uniform_4_f32_slice(loc(prog, "u_light_pos").as_ref(), flat_v4(&frame.stage_lights_pos));
                gl.uniform_4_f32_slice(loc(prog, "u_light_col").as_ref(), flat_v4(&frame.stage_lights_col));
                gl.uniform_1_i32(loc(prog, "u_imag_average").as_ref(), 8);
                gl.uniform_1_i32(loc(prog, "u_imag_mask").as_ref(), if imag { 0 } else { i32::from(frame.imag_light_mask) });
                gl.uniform_1_f32(loc(prog, "u_work_light").as_ref(), frame.work_light);
                if prog != self.prog_sprite {
                    gl.uniform_2_f32(loc(prog, "u_stage_half_size").as_ref(), frame.stage_half_size[0], frame.stage_half_size[1]);
                    gl.uniform_1_f32(loc(prog, "u_near").as_ref(), near);
                    gl.uniform_1_f32(loc(prog, "u_far").as_ref(), far);
                    gl.uniform_1_f32(loc(prog, "u_haze").as_ref(), frame.haze);
                    gl.uniform_1_f32(loc(prog, "u_floor_gloss").as_ref(), frame.floor_gloss);
                    gl.uniform_1_f32(loc(prog, "u_refl_plane_y").as_ref(), frame.refl_plane_y);
                    gl.uniform_1_f32(loc(prog, "u_rig_height").as_ref(), rig_height);
                    gl.uniform_1_i32(loc(prog, "u_refl").as_ref(), 3);
                    gl.uniform_3_f32(loc(prog, "u_fwd").as_ref(), pj.fwd.x, pj.fwd.y, pj.fwd.z);
                }
            }

            // Bind persistent shared textures once (ies_lut on 6, noise3d on 5, gobo_array on 1, beam_data on 2, shadow on 4).
            gl.active_texture(glow::TEXTURE6);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.ies_lut_tex));
            gl.active_texture(glow::TEXTURE5);
            gl.bind_texture(glow::TEXTURE_3D, Some(self.noise3d_tex));
            gl.active_texture(glow::TEXTURE4);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.shadow_atlas));
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.beam_data_tex));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.gobo_array));
            gl.active_texture(glow::TEXTURE0);

            // Optional 256x256 R32F orthographic Lux Heatmap accumulation pass (0.00 ms when disabled).
            let lux_cfg = frame.lux_heatmap.filter(|c| c.enabled && !imag);
            if let Some(cfg) = lux_cfg {
                gl.bind_framebuffer(glow::FRAMEBUFFER, self.lux_fbo);
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::CULL_FACE);
                gl.depth_mask(false);
                gl.viewport(0, 0, LUX_MAP_RES, LUX_MAP_RES);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                if beam_count > 0 {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::ONE, glow::ONE);
                    gl.bind_vertex_array(Some(self.empty_vao));
                    gl.use_program(Some(self.prog_lux_accum));
                    gl.uniform_1_i32(loc(self.prog_lux_accum, "u_beam_data").as_ref(), 2);
                    gl.uniform_1_i32(loc(self.prog_lux_accum, "u_ies_lut").as_ref(), 6);
                    gl.uniform_2_f32(loc(self.prog_lux_accum, "u_lux_center").as_ref(), cfg.center_x, cfg.center_z);
                    gl.uniform_1_f32(loc(self.prog_lux_accum, "u_lux_half_extent").as_ref(), cfg.half_extent_m.max(1.0));
                    gl.uniform_1_f32(loc(self.prog_lux_accum, "u_floor_y").as_ref(), frame.refl_plane_y);
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 3, beam_count);
                }
                gl.active_texture(glow::TEXTURE7);
                gl.bind_texture(glow::TEXTURE_2D, self.lux_tex);
                gl.active_texture(glow::TEXTURE0);
            }

            // 0. Half-res Real-Time Planar Mirror Reflection Pass (across y = frame.refl_plane_y)
            if let Some((pj_r, [refl_smoke_range, refl_add_range, refl_laser_range])) = reflection {
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(1); }
                let [rw, rh] = self.refl_size;
                let vp_refl = build_view_proj(pj_r.eye, pj_r.fwd, pj_r.right, pj_r.up, aspect, tan_half, near, far);
                // Clip just above the mirror plane (+1.2cm) so the stage/catwalk top deck and flat LED floors
                // lying at y == refl_plane_y do not self-occlude the reflected scene with CULL_FACE disabled.
                let refl_clip_y = frame.refl_plane_y + 0.012;

                gl.bind_framebuffer(glow::FRAMEBUFFER, self.refl_fbo);
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, rw, rh);
                gl.color_mask(true, true, true, true);
                gl.depth_mask(true);
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
                gl.active_texture(glow::TEXTURE3);
                gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[0]);

                // 0a. Reflected static + dynamic meshes
                gl.disable(glow::BLEND);
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LESS);
                gl.disable(glow::CULL_FACE);
                gl.use_program(Some(self.prog_mesh));
                gl.uniform_matrix_4_f32_slice(loc(self.prog_mesh, "u_vp").as_ref(), false, &vp_refl);
                gl.uniform_3_f32(loc(self.prog_mesh, "u_eye").as_ref(), pj_r.eye.x, pj_r.eye.y, pj_r.eye.z);
                gl.uniform_1_f32(loc(self.prog_mesh, "u_clip_y").as_ref(), refl_clip_y);
                gl.uniform_1_i32(loc(self.prog_mesh, "u_has_refl").as_ref(), 0);
                gl.uniform_1_i32(loc(self.prog_mesh, "u_refl_depth").as_ref(), 3);
                gl.uniform_1_i32(loc(self.prog_mesh, "u_lux_map").as_ref(), 3);
                gl.uniform_1_i32(loc(self.prog_mesh, "u_lux_enabled").as_ref(), 0);
                gl.bind_vertex_array(Some(self.mesh_vao));
                if self.static_count > 0 {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.static_vbo));
                    setup_mesh_attribs(gl);
                    gl.draw_arrays(glow::TRIANGLES, 0, self.static_count);
                }
                if !frame.dynamic_verts.is_empty() {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.dyn_vbo));
                    setup_mesh_attribs(gl);
                    gl.draw_arrays(glow::TRIANGLES, 0, frame.dynamic_verts.len() as i32);
                }

                // 0b. Reflected LED artwork quads (zero texture/VBO uploads!)
                if !self.art_ranges.is_empty() {
                    draw_art_quads_batched(
                        gl,
                        self.prog_art,
                        self.art_vao,
                        self.imag_tex,
                        &self.art_ranges,
                        &vp_refl,
                        refl_clip_y,
                        &mut loc,
                    );
                }

                // 0c. Reflected translucent CO2 / smoke sprites
                if refl_smoke_range.count > 0 {
                    gl.depth_mask(false);
                    gl.enable(glow::DEPTH_TEST);
                    gl.enable(glow::BLEND);
                    gl.use_program(Some(self.prog_sprite));
                    gl.uniform_3_f32(loc(self.prog_sprite, "u_eye").as_ref(), pj_r.eye.x, pj_r.eye.y, pj_r.eye.z);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                    draw_sprite_range(
                        gl,
                        self.prog_sprite,
                        self.sprite_vao,
                        &vp_refl,
                        frame.time,
                        false,
                        false,
                        frame.lens_flare,
                        refl_clip_y,
                        refl_smoke_range,
                        &mut loc,
                    );
                }

                // 0d. Reflected additive lens/flame sprites + lasers (drawn while refl_depth is still attached!)
                if refl_add_range.count > 0 {
                    gl.enable(glow::DEPTH_TEST);
                    gl.depth_mask(false);
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::ONE, glow::ONE);
                    draw_sprite_range(
                        gl,
                        self.prog_sprite,
                        self.sprite_vao,
                        &vp_refl,
                        frame.time,
                        true,
                        false,
                        frame.lens_flare * 0.88,
                        refl_clip_y,
                        refl_add_range,
                        &mut loc,
                    );
                }
                if refl_laser_range.count > 0 {
                    gl.enable(glow::DEPTH_TEST);
                    gl.depth_mask(false);
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::ONE, glow::ONE);
                    draw_sprite_range(
                        gl,
                        self.prog_sprite,
                        self.sprite_vao,
                        &vp_refl,
                        frame.time,
                        true,
                        true,
                        1.0,
                        refl_clip_y,
                        refl_laser_range,
                        &mut loc,
                    );
                }

                // 0e. Reflected instanced volumetric beams into static refl_color_only_fbo (zero depth detach!)
                if beam_count > 0 {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.refl_color_only_fbo);
                    gl.viewport(0, 0, rw, rh);
                    gl.disable(glow::DEPTH_TEST);
                    gl.depth_mask(false);
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::ONE, glow::ONE);
                    gl.enable(glow::CULL_FACE);
                    gl.cull_face(glow::FRONT);
                    gl.bind_vertex_array(Some(self.unit_box_vao));
                    gl.use_program(Some(self.prog_beam));
                    gl.uniform_matrix_4_f32_slice(loc(self.prog_beam, "u_vp").as_ref(), false, &vp_refl);
                    gl.uniform_3_f32(loc(self.prog_beam, "u_eye").as_ref(), pj_r.eye.x, pj_r.eye.y, pj_r.eye.z);
                    gl.uniform_3_f32(loc(self.prog_beam, "u_fwd").as_ref(), pj_r.fwd.x, pj_r.fwd.y, pj_r.fwd.z);
                    gl.uniform_3_f32(loc(self.prog_beam, "u_right").as_ref(), pj_r.right.x, pj_r.right.y, pj_r.right.z);
                    gl.uniform_3_f32(loc(self.prog_beam, "u_up").as_ref(), pj_r.up.x, pj_r.up.y, pj_r.up.z);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_aspect").as_ref(), aspect);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_tan_half").as_ref(), tan_half);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_near").as_ref(), near);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_far").as_ref(), far);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_time").as_ref(), frame.time);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_haze").as_ref(), frame.haze);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_haze_turbulence").as_ref(), frame.haze_turbulence);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_clip_y").as_ref(), frame.refl_plane_y);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_refl_plane_y").as_ref(), frame.refl_plane_y);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_rig_height").as_ref(), rig_height);
                    gl.uniform_2_f32(loc(self.prog_beam, "u_vp_size").as_ref(), rw as f32, rh as f32);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_samples").as_ref(), if dense { 4 } else { 8 });
                    gl.uniform_1_f32(loc(self.prog_beam, "u_gain_scale").as_ref(), 0.85);
                    gl.uniform_1_f32(loc(self.prog_beam, "u_min_gain").as_ref(), 0.002);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_depth").as_ref(), 0);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_gobo_array").as_ref(), 1);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_beam_data").as_ref(), 2);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_shadow").as_ref(), 4);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_noise3d").as_ref(), 5);
                    gl.uniform_1_i32(loc(self.prog_beam, "u_ies_lut").as_ref(), 6);
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, self.refl_depth);
                    gl.draw_arrays_instanced(glow::TRIANGLES, 0, 36, beam_count);
                    gl.disable(glow::CULL_FACE);
                }

                if let Some(t) = timings.as_deref_mut() { t.end_pass(1); }
            }

            // Main Scene FBO setup (renders into 4x MSAA FBO when available and !dense)
            let multisample = !imag && !dense && self.msaa_samples > 1 && self.msaa_fbo.is_some();
            let (scene_fbo, main_vol_fbo, depth) = if imag {
                (self.imag_fbo, self.imag_color_only_fbo, self.imag_depth)
            } else if multisample {
                (self.msaa_fbo, self.msaa_fbo, self.depth_tex)
            } else {
                (self.fbo, self.color_only_fbo, self.depth_tex)
            };

            // Passes 1, 2, 3, 4, 6 execute in ONE unbroken Apple TBDR render pass on scene_fbo!
            if let Some(t) = timings.as_deref_mut() { t.begin_pass(2); }
            gl.bind_framebuffer(glow::FRAMEBUFFER, scene_fbo);
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, vp_w, vp_h);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.active_texture(glow::TEXTURE3);
            gl.bind_texture(glow::TEXTURE_2D, self.refl_tex);
            gl.active_texture(glow::TEXTURE9);
            gl.bind_texture(glow::TEXTURE_2D, self.refl_depth);
            for prog in [self.prog_mesh, self.prog_ground] {
                gl.use_program(Some(prog));
                gl.uniform_3_f32(loc(prog, "u_eye").as_ref(), pj.eye.x, pj.eye.y, pj.eye.z);
                gl.uniform_2_f32(loc(prog, "u_vp_size").as_ref(), vp_w as f32, vp_h as f32);
                gl.uniform_1_i32(loc(prog, "u_has_refl").as_ref(), i32::from(has_refl));
                gl.uniform_1_i32(loc(prog, "u_refl_depth").as_ref(), 9);
                gl.uniform_1_i32(loc(prog, "u_lux_enabled").as_ref(), i32::from(lux_cfg.is_some()));
                // Even a disabled sampler must point at a complete texture on macOS.
                gl.uniform_1_i32(loc(prog, "u_lux_map").as_ref(), if lux_cfg.is_some() { 7 } else { 3 });
                if let Some(lc) = lux_cfg {
                    gl.uniform_2_f32(loc(prog, "u_lux_center").as_ref(), lc.center_x, lc.center_z);
                    gl.uniform_1_f32(loc(prog, "u_lux_half_extent").as_ref(), lc.half_extent_m.max(1.0));
                    gl.uniform_1_f32(loc(prog, "u_lux_max").as_ref(), lc.max_lux.max(10.0));
                    gl.uniform_1_f32(loc(prog, "u_lux_step").as_ref(), lc.contour_step_lux.max(10.0));
                }
            }

            // 1. Ground grid + sky + horizon fog + planar reflection (writes exact perspective depth)
            gl.disable(glow::BLEND);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::ALWAYS);
            gl.disable(glow::CULL_FACE);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.use_program(Some(self.prog_ground));
            gl.uniform_3_f32(loc(self.prog_ground, "u_right").as_ref(), pj.right.x, pj.right.y, pj.right.z);
            gl.uniform_3_f32(loc(self.prog_ground, "u_up").as_ref(), pj.up.x, pj.up.y, pj.up.z);
            gl.uniform_1_f32(loc(self.prog_ground, "u_aspect").as_ref(), aspect);
            gl.uniform_1_f32(loc(self.prog_ground, "u_tan_half").as_ref(), tan_half);
            gl.uniform_1_i32(loc(self.prog_ground, "u_grid").as_ref(), i32::from(frame.grid && !imag));
            gl.uniform_1_f32(loc(self.prog_ground, "u_haze_turbulence").as_ref(), frame.haze_turbulence);
            gl.uniform_1_f32(loc(self.prog_ground, "u_time").as_ref(), frame.time);
            gl.uniform_1_i32(loc(self.prog_ground, "u_noise3d").as_ref(), 5);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            if let Some(t) = timings.as_deref_mut() { t.end_pass(2); }

            // 2. Static scenery (double-sided for drapes/OBJ/3DS) + dynamic fixture meshes (closed CCW -> CULL_FACE BACK)
            if let Some(t) = timings.as_deref_mut() { t.begin_pass(3); }
            gl.depth_func(glow::LESS);
            gl.use_program(Some(self.prog_mesh));
            gl.uniform_matrix_4_f32_slice(loc(self.prog_mesh, "u_vp").as_ref(), false, &vp_mat);
            gl.uniform_1_f32(loc(self.prog_mesh, "u_clip_y").as_ref(), -1e6);
            gl.bind_vertex_array(Some(self.mesh_vao));

            if self.static_count > 0 {
                gl.disable(glow::CULL_FACE);
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.static_vbo));
                setup_mesh_attribs(gl);
                gl.draw_arrays(glow::TRIANGLES, 0, self.static_count);
            }
            if !frame.dynamic_verts.is_empty() {
                // Procedural fixture housings (box3/frame_box/tube/disc_face) have consistent outward CCW winding.
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::BACK);
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.dyn_vbo));
                setup_mesh_attribs(gl);
                gl.draw_arrays(glow::TRIANGLES, 0, frame.dynamic_verts.len() as i32);
                gl.disable(glow::CULL_FACE);
            }
            if let Some(t) = timings.as_deref_mut() { t.end_pass(3); }

            // 3. Textured Art Quads (LED walls, LED floors, Floor plans) — ZERO mid-pass uploads!
            if !self.art_ranges.is_empty() {
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(4); }
                draw_art_quads_batched(
                    gl,
                    self.prog_art,
                    self.art_vao,
                    if imag { None } else { self.imag_tex },
                    &self.art_ranges,
                    &vp_mat,
                    -1e6,
                    &mut loc,
                );
                if let Some(t) = timings.as_deref_mut() { t.end_pass(4); }
            }

            // 4. Translucent smoke / CO2 puffs (alpha blended before additive HDR sprites/beams)
            if main_smoke_range.count > 0 {
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(5); }
                gl.depth_mask(false);
                gl.enable(glow::DEPTH_TEST);
                gl.enable(glow::BLEND);
                gl.use_program(Some(self.prog_sprite));
                gl.uniform_3_f32(loc(self.prog_sprite, "u_eye").as_ref(), pj.eye.x, pj.eye.y, pj.eye.z);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                draw_sprite_range(
                    gl,
                    self.prog_sprite,
                    self.sprite_vao,
                    &vp_mat,
                    frame.time,
                    false,
                    false,
                    frame.lens_flare,
                    -1e6,
                    main_smoke_range,
                    &mut loc,
                );
                if let Some(t) = timings.as_deref_mut() { t.end_pass(5); }
            }

            // 6 (ordered before Pass 5 while depth is still attached!):
            // Additive volumetric sprites (Lens bloom, Flame plumes) + Laser/Spark streaks.
            // Additive blending (ONE, ONE) commutes with Pass 5 haze & pools, eliminating depth detach/reattach!
            if main_add_range.count > 0 || main_laser_range.count > 0 {
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(8); }
                gl.enable(glow::DEPTH_TEST);
                gl.depth_mask(false);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                if main_add_range.count > 0 {
                    draw_sprite_range(
                        gl,
                        self.prog_sprite,
                        self.sprite_vao,
                        &vp_mat,
                        frame.time,
                        true,
                        false,
                        frame.lens_flare,
                        -1e6,
                        main_add_range,
                        &mut loc,
                    );
                }
                if main_laser_range.count > 0 {
                    draw_sprite_range(
                        gl,
                        self.prog_sprite,
                        self.sprite_vao,
                        &vp_mat,
                        frame.time,
                        true,
                        true,
                        1.0,
                        -1e6,
                        main_laser_range,
                        &mut loc,
                    );
                }
                if let Some(t) = timings.as_deref_mut() { t.end_pass(8); }
            }

            // 5. Instanced Volumetric Beams (half-res + bilateral upsample in realtime) & Floor Light Pools
            if beam_count > 0 {
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(6); }
                if multisample {
                    // Resolve multisample depth into self.depth_tex so volumetric beams & pools occlude accurately.
                    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.msaa_fbo);
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.fbo);
                    gl.blit_framebuffer(0, 0, vp_w, vp_h, 0, 0, vp_w, vp_h, glow::DEPTH_BUFFER_BIT, glow::NEAREST);
                }

                let half_res_haze = preview;
                let (hz_w, hz_h) = if half_res_haze {
                    (self.haze_size[0], self.haze_size[1])
                } else {
                    (vp_w, vp_h)
                };
                if half_res_haze {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.haze_fbo);
                    gl.viewport(0, 0, hz_w, hz_h);
                    gl.clear_color(0.0, 0.0, 0.0, 0.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                } else {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, main_vol_fbo);
                    gl.viewport(0, 0, vp_w, vp_h);
                }

                // 5a. Volumetric Cone Haze — 1 single instanced draw call!
                gl.disable(glow::DEPTH_TEST);
                gl.depth_mask(false);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
                gl.bind_vertex_array(Some(self.unit_box_vao));
                gl.use_program(Some(self.prog_beam));
                gl.uniform_matrix_4_f32_slice(loc(self.prog_beam, "u_vp").as_ref(), false, &vp_mat);
                gl.uniform_3_f32(loc(self.prog_beam, "u_eye").as_ref(), pj.eye.x, pj.eye.y, pj.eye.z);
                gl.uniform_3_f32(loc(self.prog_beam, "u_fwd").as_ref(), pj.fwd.x, pj.fwd.y, pj.fwd.z);
                gl.uniform_3_f32(loc(self.prog_beam, "u_right").as_ref(), pj.right.x, pj.right.y, pj.right.z);
                gl.uniform_3_f32(loc(self.prog_beam, "u_up").as_ref(), pj.up.x, pj.up.y, pj.up.z);
                gl.uniform_1_f32(loc(self.prog_beam, "u_aspect").as_ref(), aspect);
                gl.uniform_1_f32(loc(self.prog_beam, "u_tan_half").as_ref(), tan_half);
                gl.uniform_1_f32(loc(self.prog_beam, "u_near").as_ref(), near);
                gl.uniform_1_f32(loc(self.prog_beam, "u_far").as_ref(), far);
                gl.uniform_1_f32(loc(self.prog_beam, "u_time").as_ref(), frame.time);
                gl.uniform_1_f32(loc(self.prog_beam, "u_haze").as_ref(), frame.haze);
                gl.uniform_1_f32(loc(self.prog_beam, "u_haze_turbulence").as_ref(), frame.haze_turbulence);
                gl.uniform_1_f32(loc(self.prog_beam, "u_clip_y").as_ref(), -1e6);
                gl.uniform_1_f32(loc(self.prog_beam, "u_refl_plane_y").as_ref(), frame.refl_plane_y);
                gl.uniform_1_f32(loc(self.prog_beam, "u_rig_height").as_ref(), rig_height);
                gl.uniform_2_f32(loc(self.prog_beam, "u_vp_size").as_ref(), hz_w as f32, hz_h as f32);
                gl.uniform_1_i32(loc(self.prog_beam, "u_samples").as_ref(), if dense { 4 } else { 8 });
                gl.uniform_1_f32(loc(self.prog_beam, "u_gain_scale").as_ref(), 1.0);
                gl.uniform_1_f32(loc(self.prog_beam, "u_min_gain").as_ref(), 0.0001);
                gl.uniform_1_i32(loc(self.prog_beam, "u_depth").as_ref(), 0);
                gl.uniform_1_i32(loc(self.prog_beam, "u_gobo_array").as_ref(), 1);
                gl.uniform_1_i32(loc(self.prog_beam, "u_beam_data").as_ref(), 2);
                gl.uniform_1_i32(loc(self.prog_beam, "u_shadow").as_ref(), 4);
                gl.uniform_1_i32(loc(self.prog_beam, "u_noise3d").as_ref(), 5);
                gl.uniform_1_i32(loc(self.prog_beam, "u_ies_lut").as_ref(), 6);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, depth);
                gl.draw_arrays_instanced(glow::TRIANGLES, 0, 36, beam_count);

                if half_res_haze {
                    // Depth-aware 4-tap bilateral upsample of half-res haze onto main HDR target.
                    gl.bind_framebuffer(glow::FRAMEBUFFER, main_vol_fbo);
                    gl.viewport(0, 0, vp_w, vp_h);
                    gl.disable(glow::CULL_FACE);
                    gl.bind_vertex_array(Some(self.empty_vao));
                    gl.use_program(Some(self.prog_haze_upsample));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, depth);
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D, self.haze_tex);
                    gl.uniform_1_i32(loc(self.prog_haze_upsample, "u_depth").as_ref(), 0);
                    gl.uniform_1_i32(loc(self.prog_haze_upsample, "u_haze").as_ref(), 1);
                    gl.uniform_2_f32(loc(self.prog_haze_upsample, "u_haze_size").as_ref(), hz_w as f32, hz_h as f32);
                    gl.uniform_1_f32(loc(self.prog_haze_upsample, "u_near").as_ref(), near);
                    gl.uniform_1_f32(loc(self.prog_haze_upsample, "u_far").as_ref(), far);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    // Restore gobo_array on TEXTURE1 for Pass 5b pools.
                    gl.active_texture(glow::TEXTURE1);
                    gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(self.gobo_array));
                }
                if let Some(t) = timings.as_deref_mut() { t.end_pass(6); }

                // 5b. 3D Projective Spotlight & Scenery Illumination — 1 single instanced draw call!
                if let Some(t) = timings.as_deref_mut() { t.begin_pass(7); }
                gl.enable(glow::CULL_FACE);
                gl.cull_face(glow::FRONT);
                gl.bind_vertex_array(Some(self.unit_box_vao));
                gl.use_program(Some(self.prog_pool));
                gl.uniform_matrix_4_f32_slice(loc(self.prog_pool, "u_vp").as_ref(), false, &vp_mat);
                gl.uniform_3_f32(loc(self.prog_pool, "u_eye").as_ref(), pj.eye.x, pj.eye.y, pj.eye.z);
                gl.uniform_3_f32(loc(self.prog_pool, "u_fwd").as_ref(), pj.fwd.x, pj.fwd.y, pj.fwd.z);
                gl.uniform_3_f32(loc(self.prog_pool, "u_right").as_ref(), pj.right.x, pj.right.y, pj.right.z);
                gl.uniform_3_f32(loc(self.prog_pool, "u_up").as_ref(), pj.up.x, pj.up.y, pj.up.z);
                gl.uniform_1_f32(loc(self.prog_pool, "u_aspect").as_ref(), aspect);
                gl.uniform_1_f32(loc(self.prog_pool, "u_tan_half").as_ref(), tan_half);
                gl.uniform_1_f32(loc(self.prog_pool, "u_near").as_ref(), near);
                gl.uniform_1_f32(loc(self.prog_pool, "u_far").as_ref(), far);
                gl.uniform_1_f32(loc(self.prog_pool, "u_floor_gloss").as_ref(), frame.floor_gloss);
                gl.uniform_1_f32(loc(self.prog_pool, "u_density").as_ref(), frame.haze);
                gl.uniform_2_f32(loc(self.prog_pool, "u_vp_size").as_ref(), vp_w as f32, vp_h as f32);
                gl.uniform_1_i32(loc(self.prog_pool, "u_depth").as_ref(), 0);
                gl.uniform_1_i32(loc(self.prog_pool, "u_gobo_array").as_ref(), 1);
                gl.uniform_1_i32(loc(self.prog_pool, "u_beam_data").as_ref(), 2);
                gl.uniform_1_i32(loc(self.prog_pool, "u_shadow").as_ref(), 4);
                gl.uniform_1_i32(loc(self.prog_pool, "u_ies_lut").as_ref(), 6);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, depth);
                gl.draw_arrays_instanced(glow::TRIANGLES, 0, 36, beam_count);
                gl.disable(glow::CULL_FACE);
                if let Some(t) = timings.as_deref_mut() { t.end_pass(7); }
            }

            // Resolve 4x MSAA HDR scene buffer into single-sample self.color_tex before Bloom & Resolve
            if let Some(t) = timings.as_deref_mut() { t.begin_pass(9); }
            if multisample {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, self.msaa_fbo);
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, self.fbo);
                gl.blit_framebuffer(0, 0, vp_w, vp_h, 0, 0, vp_w, vp_h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            }
        }
    }

    pub fn paint_sample(
        &mut self,
        vp_x: i32,
        vp_y: i32,
        output_w: i32,
        output_h: i32,
        frame: &GpuFrameInput,
        exposure: Option<&Exposure>,
        mut timings: Option<&mut PassTimings>,
    ) {
        if output_w <= 0 || output_h <= 0 { return; }
        unsafe {
            let prev_fbo = self.gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let was_scissor = self.gl.is_enabled(glow::SCISSOR_TEST);
            let (vp_w, vp_h) = if exposure.is_none() {
                (output_w.min(frame.pj.w as i32), output_h.min(frame.pj.h as i32))
            } else {
                (output_w, output_h)
            };
            self.draw_linear_scene(vp_w, vp_h, frame, exposure.is_none(), timings.as_deref_mut());
            let gl = &*self.gl;
            let mut loc = |prog, name: &'static str| {
                *self.uniform_locs.entry((prog, name)).or_insert_with(|| gl.get_uniform_location(prog, name))
            };

            // Accumulate in linear HDR before bloom and camera response.
            let hdr = if let Some(e) = exposure {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(e.framebuffer));
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::CULL_FACE);
                gl.viewport(0, 0, vp_w, vp_h);
                if e.sample == 0 {
                    gl.disable(glow::BLEND);
                } else {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::ONE, glow::ONE);
                }
                gl.bind_vertex_array(Some(self.empty_vao));
                gl.use_program(Some(e.program));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, self.color_tex);
                u_i32(gl, e.program, "image", 0);
                u_f32(gl, e.program, "weight", 1. / e.count as f32);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                if e.sample + 1 < e.count {
                    if let Some(t) = timings.as_deref_mut() { t.end_pass(9); }
                    gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fbo);
                    gl.depth_mask(true);
                    if was_scissor { gl.enable(glow::SCISSOR_TEST); }
                    return;
                }
                Some(e.texture)
            } else {
                self.color_tex
            };

            // Build the pyramid only after all shutter samples have accumulated in linear HDR.
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.active_texture(glow::TEXTURE0);
            if frame.bloom_strength > 0. {
                gl.depth_mask(false);
                let down = self.prog_bloom_down;
                gl.use_program(Some(down));
                gl.uniform_1_i32(loc(down, "u_tex").as_ref(), 0);
                let mut source = hdr;
                let mut size = [vp_w, vp_h];
                for (i, &[w, h]) in self.bloom_size.iter().enumerate() {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.bloom_fbo[i]);
                    gl.viewport(0, 0, w, h);
                    gl.bind_texture(glow::TEXTURE_2D, source);
                    gl.uniform_2_f32(loc(down, "u_texel").as_ref(), 1. / size[0] as f32, 1. / size[1] as f32);
                    gl.uniform_1_i32(loc(down, "u_first_pass").as_ref(), i32::from(i == 0));
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    source = self.bloom_tex[i];
                    size = [w, h];
                }
                let up = self.prog_bloom_up;
                gl.use_program(Some(up));
                gl.uniform_1_i32(loc(up, "u_tex").as_ref(), 0);
                gl.uniform_1_f32(loc(up, "u_radius").as_ref(), 1.);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE);
                for i in (1..self.bloom_size.len()).rev() {
                    let [sw, sh] = self.bloom_size[i];
                    let [w, h] = self.bloom_size[i - 1];
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.bloom_fbo[i - 1]);
                    gl.viewport(0, 0, w, h);
                    gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[i]);
                    gl.uniform_2_f32(loc(up, "u_texel").as_ref(), 1. / sw as f32, 1. / sh as f32);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                }
                gl.disable(glow::BLEND);
            }
            if let Some(t) = timings.as_deref_mut() { t.end_pass(9); }

            // Resolve display colour only. The linear scene target stays intact.
            if let Some(t) = timings.as_deref_mut() { t.begin_pass(10); }
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fbo);
            if was_scissor { gl.enable(glow::SCISSOR_TEST); }
            gl.viewport(vp_x, vp_y, output_w, output_h);
            gl.depth_mask(true);
            gl.use_program(Some(self.prog_resolve));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, hdr);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, self.bloom_tex[0]);
            gl.uniform_1_i32(loc(self.prog_resolve, "u_hdr").as_ref(), 0);
            gl.uniform_1_i32(loc(self.prog_resolve, "u_bloom").as_ref(), 1);
            gl.uniform_1_f32(loc(self.prog_resolve, "u_bloom_strength").as_ref(), frame.bloom_strength);
            gl.uniform_1_f32(loc(self.prog_resolve, "u_exposure").as_ref(), frame.exposure);
            gl.uniform_1_i32(loc(self.prog_resolve, "u_tone_map").as_ref(), i32::from(frame.tone_map == ToneMapMode::Aces));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            if let Some(t) = timings.as_deref_mut() { t.end_pass(10); }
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
            gl.delete_vertex_array(self.unit_box_vao);
            gl.delete_buffer(self.unit_box_vbo);
            gl.delete_texture(self.beam_data_tex);
            gl.delete_texture(self.ies_lut_tex);
            if let Some(f) = self.lux_fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.lux_tex { gl.delete_texture(t); }
            gl.delete_vertex_array(self.art_vao);
            gl.delete_buffer(self.art_vbo);
            for slot in self.art_textures.drain(..) {
                gl.delete_texture(slot.tex);
            }
            gl.delete_texture(self.shadow_atlas);
            gl.delete_texture(self.noise3d_tex);
            gl.delete_texture(self.gobo_array);
            gl.delete_vertex_array(self.sprite_vao);
            gl.delete_buffer(self.sprite_vbo);
            if let Some(f) = self.fbo { gl.delete_framebuffer(f); }
            if let Some(f) = self.color_only_fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.color_tex { gl.delete_texture(t); }
            if let Some(t) = self.depth_tex { gl.delete_texture(t); }
            if let Some(f) = self.imag_fbo { gl.delete_framebuffer(f); }
            if let Some(f) = self.imag_color_only_fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.imag_tex { gl.delete_texture(t); }
            if let Some(t) = self.imag_depth { gl.delete_texture(t); }
            if let Some(f) = self.haze_fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.haze_tex { gl.delete_texture(t); }
            if let Some(f) = self.msaa_fbo { gl.delete_framebuffer(f); }
            if let Some(r) = self.msaa_color { gl.delete_renderbuffer(r); }
            if let Some(r) = self.msaa_depth { gl.delete_renderbuffer(r); }
            for f in self.bloom_fbo.into_iter().flatten() { gl.delete_framebuffer(f); }
            for t in self.bloom_tex.into_iter().flatten() { gl.delete_texture(t); }
            if let Some(f) = self.refl_fbo { gl.delete_framebuffer(f); }
            if let Some(f) = self.refl_color_only_fbo { gl.delete_framebuffer(f); }
            if let Some(t) = self.refl_tex { gl.delete_texture(t); }
            if let Some(t) = self.refl_depth { gl.delete_texture(t); }
            for prog in [
                self.prog_ground,
                self.prog_mesh,
                self.prog_art,
                self.prog_beam,
                self.prog_pool,
                self.prog_haze_upsample,
                self.prog_sprite,
                self.prog_imag_average,
                self.prog_bloom_down,
                self.prog_bloom_up,
                self.prog_resolve,
                self.prog_lux_accum,
            ] {
                gl.delete_program(prog);
            }
        }
    }
}

#[inline]
fn flat_v4(arr: &[[f32; 4]]) -> &[f32] {
    unsafe { std::slice::from_raw_parts(arr.as_ptr().cast::<f32>(), arr.len() * 4) }
}

#[inline]
fn fast_hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let word = u64::from_le_bytes(c.try_into().unwrap());
        h ^= word;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    for &b in chunks.remainder() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

unsafe fn color_target(gl: &glow::Context, w: i32, h: i32, format: u32) -> (glow::Framebuffer, glow::Texture) {
    let tex = gl.create_texture().unwrap();
    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
    let pixel_type = if format == glow::RGBA8 { glow::UNSIGNED_BYTE } else { glow::FLOAT };
    gl.tex_image_2d(glow::TEXTURE_2D, 0, format as i32, w, h, 0, glow::RGBA, pixel_type, glow::PixelUnpackData::Slice(None));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    let fbo = gl.create_framebuffer().unwrap();
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    debug_assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
    (fbo, tex)
}

unsafe fn scene_target(
    gl: &glow::Context, w: i32, h: i32, format: u32,
) -> (glow::Framebuffer, glow::Framebuffer, glow::Texture, glow::Texture) {
    // Share colour while sampling depth without detaching it mid-pass.
    let (color_only_fbo, color_tex) = color_target(gl, w, h, format);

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

    debug_assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
    (fbo, color_only_fbo, color_tex, depth_tex)
}

unsafe fn alloc_gobo_array(gl: &glow::Context, layers: i32) -> Result<glow::Texture, String> {
    let tex = gl.create_texture().map_err(|e| e.to_string())?;
    gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(tex));
    gl.tex_image_3d(
        glow::TEXTURE_2D_ARRAY,
        0,
        glow::R16F as i32,
        GOBO_RES,
        GOBO_RES,
        layers,
        0,
        glow::RED,
        glow::FLOAT,
        glow::PixelUnpackData::Slice(None),
    );
    gl.tex_parameter_i32(
        glow::TEXTURE_2D_ARRAY,
        glow::TEXTURE_MIN_FILTER,
        glow::LINEAR_MIPMAP_LINEAR as i32,
    );
    gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D_ARRAY, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
    Ok(tex)
}

fn haze_texel(p: [f32; 3]) -> [u8; 2] {
    // Wrap the lattice, not the displacement from each corner or feature point.
    let hash = |cell: [i32; 3], period: i32| {
        let [x, y, z] = cell.map(|i| i.rem_euclid(period) as u32);
        let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ z.wrapping_mul(2_147_483_647);
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^ (h >> 16)
    };
    let gradient = |period: i32| {
        let q = p.map(|x| x * period as f32);
        let base = q.map(|x| x.floor() as i32);
        let f = q.map(|x| x - x.floor());
        let fade = f.map(|t| t * t * t * (t * (t * 6. - 15.) + 10.));
        let mut sum = 0.;
        for corner in 0..8 {
            let offset = [corner & 1, (corner >> 1) & 1, corner >> 2];
            let h = hash(std::array::from_fn(|i| base[i] + offset[i]), period);
            let a = (h % 3) as usize;
            let b = (a + 1) % 3;
            let dot = (f[a] - offset[a] as f32) * if h & 4 == 0 { 1. } else { -1. }
                + (f[b] - offset[b] as f32) * if h & 8 == 0 { 1. } else { -1. };
            let w = |i: usize| if offset[i] == 0 { 1. - fade[i] } else { fade[i] };
            sum += dot * w(0) * w(1) * w(2);
        }
        sum
    };
    let cloud = 0.5 + 0.65 * gradient(3) + 0.325 * gradient(6) + 0.1625 * gradient(12);
    let [x, y, z] = p.map(|v| v * 10.);
    let [cx, cy, cz] = [x, y, z].map(|v| v.floor() as i32);
    let mut nearest = 1.0f32;
    for k in cz - 1..=cz + 1 {
        for j in cy - 1..=cy + 1 {
            for i in cx - 1..=cx + 1 {
                let h = hash([i, j, k], 10);
                let point = |bits: u32| 0.1 + 0.8 * (bits & 255) as f32 / 255.;
                let dx = x - i as f32 - point(h);
                let dy = y - j as f32 - point(h >> 8);
                let dz = z - k as f32 - point(h >> 16);
                nearest = nearest.min(dx * dx + dy * dy + dz * dz);
            }
        }
    }
    [cloud, 1. - nearest.sqrt()].map(|v| (255. * v.clamp(0., 1.)).round() as u8)
}

#[test]
fn both_haze_channels_vary_and_repeat_on_every_axis() {
    let mut range = [[255, 0]; 2];
    for i in 0..NOISE3D_RES {
        let p = [(i as f32 + 0.5) / NOISE3D_RES as f32, 0.125, 0.375];
        let texel = haze_texel(p);
        for axis in 0..3 {
            let mut q = p;
            q[axis] -= 1.;
            assert_eq!(texel, haze_texel(q));
        }
        for c in 0..2 {
            range[c] = [range[c][0].min(texel[c]), range[c][1].max(texel[c])];
        }
    }
    assert!(range.iter().all(|[lo, hi]| hi - lo > 50));
}

unsafe fn create_noise3d_tex(gl: &glow::Context) -> Result<glow::Texture, String> {
    static NOISE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let data = NOISE.get_or_init(|| {
        let mut data = Vec::with_capacity(2 * NOISE3D_RES.pow(3));
        for z in 0..NOISE3D_RES {
            for y in 0..NOISE3D_RES {
                for x in 0..NOISE3D_RES {
                    let p = [x, y, z].map(|i| (i as f32 + 0.5) / NOISE3D_RES as f32);
                    data.extend(haze_texel(p));
                }
            }
        }
        data
    });
    let tex = gl.create_texture().map_err(|e| e.to_string())?;
    gl.bind_texture(glow::TEXTURE_3D, Some(tex));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_image_3d(
        glow::TEXTURE_3D,
        0,
        glow::RG8 as i32,
        NOISE3D_RES as i32,
        NOISE3D_RES as i32,
        NOISE3D_RES as i32,
        0,
        glow::RG,
        glow::UNSIGNED_BYTE,
        glow::PixelUnpackData::Slice(Some(data)),
    );
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    gl.tex_parameter_i32(glow::TEXTURE_3D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_3D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_3D, glow::TEXTURE_WRAP_S, glow::REPEAT as i32);
    gl.tex_parameter_i32(glow::TEXTURE_3D, glow::TEXTURE_WRAP_T, glow::REPEAT as i32);
    gl.tex_parameter_i32(glow::TEXTURE_3D, glow::TEXTURE_WRAP_R, glow::REPEAT as i32);
    Ok(tex)
}

fn unit_box_verts() -> [PosVertex; 36] {
    const CORNERS: [[f32; 3]; 8] = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    const IDX: [usize; 36] = [
        0, 2, 1, 0, 3, 2, // near (-axis)
        4, 5, 6, 4, 6, 7, // far (+axis)
        0, 1, 5, 0, 5, 4, // -front
        1, 2, 6, 1, 6, 5, // +right
        2, 3, 7, 2, 7, 6, // +front
        3, 0, 4, 3, 4, 7, // -right
    ];
    std::array::from_fn(|i| PosVertex { pos: CORNERS[IDX[i]] })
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

fn reflect_projection(pj: Projection, plane_y: f32) -> Projection {
    let eye = V { x: pj.eye.x, y: 2.0 * plane_y - pj.eye.y, z: pj.eye.z };
    let fwd = V { x: pj.fwd.x, y: -pj.fwd.y, z: pj.fwd.z };
    let right = V { x: pj.right.x, y: -pj.right.y, z: pj.right.z };
    // Preserve right-handed basis (right_r x fwd_r = -R_dir(up)) so winding & sprite orientation remain upright
    // and reflection UV maps cleanly as (screen_uv.x, 1.0 - screen_uv.y) with zero horizontal flip or offset.
    let up = V { x: -pj.up.x, y: pj.up.y, z: -pj.up.z };
    Projection { eye, fwd, right, up, ..pj }
}

fn estimate_rig_height(frame: &GpuFrameInput) -> f32 {
    let mut rig_h = (frame.refl_plane_y + 6.5).max(7.0);
    for (p, c) in frame.stage_lights_pos.iter().zip(&frame.stage_lights_col) {
        if c[3] > 0.001 {
            rig_h = rig_h.max(p[1] + 1.5);
        }
    }
    rig_h
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_art_quads_batched<F>(
    gl: &glow::Context,
    prog_art: glow::Program,
    art_vao: glow::VertexArray,
    imag_tex: Option<glow::Texture>,
    art_ranges: &[ArtRange],
    vp_mat: &[f32; 16],
    clip_y: f32,
    loc: &mut F,
) where
    F: FnMut(glow::Program, &'static str) -> Option<glow::UniformLocation>,
{
    gl.use_program(Some(prog_art));
    gl.uniform_matrix_4_f32_slice(loc(prog_art, "u_vp").as_ref(), false, vp_mat);
    gl.uniform_1_i32(loc(prog_art, "u_tex").as_ref(), 0);
    gl.uniform_1_f32(loc(prog_art, "u_clip_y").as_ref(), clip_y);
    gl.active_texture(glow::TEXTURE0);
    gl.bind_vertex_array(Some(art_vao));
    let u_bright = loc(prog_art, "u_brightness");
    for &ArtRange { first, count, brightness, texture } in art_ranges {
        let Some(tex) = texture.or(imag_tex) else { continue; };
        if count <= 0 {
            continue;
        }
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        // Camera pixels are already linear. Uploaded artwork is sRGB.
        gl.uniform_2_f32(u_bright.as_ref(), brightness.powf(2.2), if texture.is_none() { 0. } else { 1. });
        gl.draw_arrays(glow::TRIANGLES, first, count);
    }
}

fn append_sprite_verts(
    verts: &mut Vec<SpriteVertex>,
    pj: Projection,
    sprites: &[GpuSprite],
) -> DrawRange {
    let first = verts.len() as i32;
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
    DrawRange {
        first,
        count: verts.len() as i32 - first,
    }
}

fn append_laser_verts(
    verts: &mut Vec<SpriteVertex>,
    pj: Projection,
    lasers: &[GpuLaser],
) -> DrawRange {
    let first = verts.len() as i32;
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
    DrawRange {
        first,
        count: verts.len() as i32 - first,
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_sprite_range<F>(
    gl: &glow::Context,
    prog: glow::Program,
    vao: glow::VertexArray,
    vp_mat: &[f32; 16],
    time: f32,
    additive: bool,
    laser: bool,
    flare_strength: f32,
    clip_y: f32,
    range: DrawRange,
    loc: &mut F,
) where
    F: FnMut(glow::Program, &'static str) -> Option<glow::UniformLocation>,
{
    gl.use_program(Some(prog));
    gl.uniform_matrix_4_f32_slice(loc(prog, "u_vp").as_ref(), false, vp_mat);
    gl.uniform_1_i32(loc(prog, "u_additive").as_ref(), i32::from(additive));
    gl.uniform_1_i32(loc(prog, "u_laser").as_ref(), i32::from(laser));
    gl.uniform_1_f32(loc(prog, "u_time").as_ref(), time);
    gl.uniform_1_f32(loc(prog, "u_flare_strength").as_ref(), flare_strength);
    gl.uniform_1_f32(loc(prog, "u_clip_y").as_ref(), clip_y);
    gl.bind_vertex_array(Some(vao));
    gl.draw_arrays(glow::TRIANGLES, range.first, range.count);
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

const FULLSCREEN_VERT: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const STAGE_LIGHTS: &str = r#"#version 330 core
uniform vec4 u_light_pos[16], u_light_col[16];
uniform int u_light_count, u_imag_mask;
uniform sampler2D u_imag_average;
uniform float u_work_light;

vec3 light_rgb(int i) {
    if ((u_imag_mask & (1 << i)) != 0) return texelFetch(u_imag_average, ivec2(0), 0).rgb;
    return u_light_col[i].rgb;
}
"#;

const SURFACE_GLSL: &str = r#"
uniform vec3 u_eye, u_fwd;
uniform float u_near, u_far, u_haze, u_floor_gloss, u_refl_plane_y, u_rig_height;
uniform vec2 u_vp_size, u_stage_half_size;
uniform int u_has_refl, u_lux_enabled;
uniform sampler2D u_refl, u_refl_depth, u_lux_map;
uniform vec2 u_lux_center;
uniform float u_lux_half_extent, u_lux_max, u_lux_step;

const float INV_PI = 0.318309886;
struct Material {
    vec3 diffuse;
    vec3 F0;
    float alpha2;
    float k;
};

Material material(vec3 albedo, float roughness, float metallic) {
    float alpha = roughness * roughness;
    float k = (roughness + 1.0) * (roughness + 1.0) * 0.125;
    vec3 F0 = mix(vec3(0.04), albedo, metallic);
    return Material(albedo * ((1.0 - metallic) * INV_PI), F0, alpha * alpha, k);
}

float D_GGX(float nh, float alpha2) {
    float d = 1.0 + nh * nh * (alpha2 - 1.0);
    return INV_PI * alpha2 / (d * d);
}

// Smith G / (4 NoL NoV), cancelling both cosines before division at grazing angles.
float G_SmithSchlickGGX(float nl, float nv, float k) {
    return 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
}

vec3 F_Schlick(vec3 F0, float vh) {
    float f = 1.0 - clamp(vh, 0.0, 1.0);
    float f2 = f * f;
    return F0 + (1.0 - F0) * (f2 * f2 * f);
}

vec3 cook_torrance(Material m, vec3 n, vec3 view, float nv, vec3 light) {
    float nl = max(dot(n, light), 0.0);
    if (nl <= 0.0) return vec3(0.0);
    vec3 h = view + light;
    h *= inversesqrt(max(dot(h, h), 1e-7));
    vec3 F = F_Schlick(m.F0, dot(view, h));
    float D = D_GGX(clamp(dot(n, h), 0.0, 1.0), m.alpha2);
    float visibility = G_SmithSchlickGGX(nl, nv, m.k);
    return nl * ((1.0 - F) * m.diffuse + F * (D * visibility));
}

float floor_hash(vec2 id) {
    vec3 p = fract(id.xyx * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float marley_roughness(vec2 xz, vec2 footprint) {
    float tile = floor_hash(floor(xz)) - 0.5;
    float scuff = floor_hash(floor(xz * vec2(5.0, 48.0))) - 0.5;
    scuff *= 1.0 - smoothstep(0.008, 0.05, max(footprint.x, footprint.y));
    return mix(0.54, 0.14, u_floor_gloss) + 0.052 * tile + 0.038 * scuff;
}

float panel_seam(vec2 xz, vec2 footprint) {
    vec2 d = abs(xz - round(xz)) / max(footprint, vec2(0.012));
    return max(1.0 - min(d.x, d.y), 0.0);
}

float stage_contact(vec3 p, float ny) {
    vec2 outside = max(abs(p.xz) - u_stage_half_size, vec2(0.0));
    float nearDeck = 1.0 - smoothstep(0.0, 0.32, length(outside));
    float floorAO = 1.0 - smoothstep(0.0, 0.32, abs(p.y));
    float deckAO = nearDeck * (1.0 - smoothstep(0.0, 0.32, abs(p.y - u_refl_plane_y)));
    float perimeter = nearDeck * floorAO * smoothstep(0.0, 0.18, u_refl_plane_y);
    float side = 1.0 - smoothstep(-1.0, 0.8, ny);
    return (1.0 - 0.42 * side * max(floorAO, deckAO)) * (1.0 - 0.31 * perimeter);
}

vec3 planar_reflection(vec3 world, float roughness, float dist) {
    vec2 uv = gl_FragCoord.xy / u_vp_size;
    uv.y = 1.0 - uv.y;
    float z = texture(u_refl_depth, uv).r;
    float hit = u_near * u_far / (u_far - z * (u_far - u_near));
    float proj = max(dot(world - u_eye, u_fwd), u_near);
    // Reconstruct height above the deck along the mirrored camera ray.
    float rise = max((u_eye.y - world.y) * hit / proj - (u_eye.y - u_refl_plane_y), 0.0);
    float spread = (1.0 - exp(-0.46 * rise)) * (0.55 + 0.45 * smoothstep(1.0, 32.0, dist));
    float radius = 0.25 + spread * roughness * (2.4 + 3.2 * (1.0 - u_floor_gloss));
    vec2 d = radius * vec2(0.78, 1.12) / u_vp_size;
    // 4-tap rotated bilinear box (hardware-interpolated over pre-blurred half-res u_refl).
    vec2 a = d * vec2(0.45, 0.89), b = d * vec2(0.89, -0.45);
    return 0.25 * (
        texture(u_refl, uv + a).rgb + texture(u_refl, uv - a).rgb
        + texture(u_refl, uv + b).rgb + texture(u_refl, uv - b).rgb
    );
}

vec3 lux_heatmap_overlay(vec2 xz) {
    vec2 luv = (xz - u_lux_center) / (2.0 * max(u_lux_half_extent, 1.0)) + 0.5;
    if (luv.x < 0.0 || luv.x > 1.0 || luv.y < 0.0 || luv.y > 1.0) return vec3(0.0);
    float lx = texture(u_lux_map, luv).r;
    float t = clamp(lx / max(u_lux_max, 10.0), 0.0, 1.0);
    vec3 c0 = vec3(0.02, 0.10, 0.18);
    vec3 c1 = vec3(0.04, 0.62, 0.72);
    vec3 c2 = vec3(0.14, 0.78, 0.34);
    vec3 c3 = vec3(0.96, 0.74, 0.12);
    vec3 c4 = vec3(0.95, 0.22, 0.08);
    vec3 ramp = (t < 0.25) ? mix(c0, c1, t * 4.0)
        : (t < 0.50) ? mix(c1, c2, (t - 0.25) * 4.0)
        : (t < 0.75) ? mix(c2, c3, (t - 0.50) * 4.0)
        : mix(c3, c4, (t - 0.75) * 4.0);
    float phase = fract(lx / max(u_lux_step, 10.0));
    float fw = max(fwidth(lx / max(u_lux_step, 10.0)), 0.02);
    float contour = 1.0 - smoothstep(0.0, fw * 1.5, min(phase, 1.0 - phase));
    return mix(ramp, vec3(1.0, 0.96, 0.85), contour * 0.65 * step(5.0, lx));
}

vec3 srgb_to_linear(vec3 c) {
    return pow(max(c, vec3(0.0)), vec3(2.2));
}

"#;

const GROUND_FRAG: &str = r#"
in vec2 v_uv;
out vec4 frag_color;
uniform vec3 u_right, u_up;
uniform float u_aspect, u_tan_half, u_time, u_haze_turbulence;
uniform int u_grid;
uniform sampler3D u_noise3d;

vec2 haze_noise_rg(vec3 p) {
    return texture(u_noise3d, p * (1.0 / 32.0)).rg;
}

float haze_strata(float y) {
    float span = max(u_rig_height - u_refl_plane_y, 5.0);
    float low_pool = exp(-max(y - u_refl_plane_y, 0.0) / (span * 0.42));
    float dy = (y - (u_refl_plane_y + span * 0.62)) / (span * 0.52);
    float truss_band = exp(-dy * dy);
    float upper_taper = 1.0 - smoothstep(u_rig_height * 0.92, u_rig_height * 1.85, y);
    return clamp((0.32 + 0.58 * low_pool + 0.44 * truss_band) * (0.22 + 0.78 * upper_taper), 0.12, 1.35);
}

void main() {
    vec2 ndc = v_uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    vec3 ray_dir = normalize(ray);
    float t = abs(ray.y) < 1e-6 ? u_far : -u_eye.y / ray.y;
    float sky_mix = t > u_near ? smoothstep(u_far * 0.68, u_far, t) : 1.0;
    vec3 sky_color = vec3(0.0);
    if (sky_mix > 0.001) {
        float horizon = pow(clamp(1.0 - abs(v_uv.y - 0.42) * 1.6, 0.0, 1.0), 2.0);
        float sky = (1.0 - v_uv.y) * 5.0;
        vec3 col = (vec3(7.0 + sky, 9.0 + sky, 16.0 + sky) + vec3(4.0, 5.0, 9.0) * horizon + vec3(10.0, 10.0, 12.0) * u_work_light) / 255.0;
        vec3 lin = srgb_to_linear(col);
        vec3 halo = vec3(0.0);
        vec3 atmo_sum = vec3(0.0);
        float haze_amt = 1.29 * u_haze;
        vec3 drift_off = vec3(u_time * 0.05, -u_time * 0.035, u_time * 0.02);
        for (int i = 0; i < u_light_count && u_haze > 0.0; ++i) {
            float w = u_light_col[i].w;
            if (w <= 0.001) continue;
            vec3 to_l = u_light_pos[i].xyz - u_eye;
            float proj = max(dot(to_l, ray_dir), 0.0);
            vec3 closest = u_eye + ray_dir * proj;
            vec3 diff = closest - u_light_pos[i].xyz;
            float d2 = dot(diff, diff);
            float rng = max(u_light_pos[i].w, 4.0);
            float core_glow = w / (1.0 + d2 / (rng * rng * 0.036));
            float broad_glow = w / (1.0 + d2 / (rng * rng * 0.24));
            float strata = haze_strata(closest.y);
            vec2 nr = haze_noise_rg(closest * 0.095 + drift_off);
            float drift = 1.0 + u_haze_turbulence * 0.68 * (0.65 * nr.x + 0.35 * nr.y - 0.5);
            vec3 radiance = light_rgb(i);
            halo += radiance * ((core_glow * 0.017 + broad_glow * 0.025) * strata * drift * haze_amt);
            atmo_sum += radiance * (w * 0.0045);
        }
        float band_y = clamp(1.0 - max(ray_dir.y, 0.0) * 3.8, 0.0, 1.0);
        vec3 horizon_veil = atmo_sum * (band_y * band_y * (0.58 * u_haze));
        sky_color = lin + halo * 0.68 + horizon_veil;
        if (sky_mix >= 0.999) {
            frag_color = vec4(sky_color, 1.0);
            gl_FragDepth = 1.0;
            return;
        }
    }
    float a = (u_far + u_near) / (u_far - u_near);
    float b = -(2.0 * u_far * u_near) / (u_far - u_near);
    gl_FragDepth = clamp(((a * t + b) / t) * 0.5 + 0.5, 0.0, 0.99999);
    float fade = exp(-t / max(44.0, u_far * 0.22));
    vec3 p = u_eye + ray * t;
    vec2 ddx = max(abs(dFdx(p.xz)), vec2(0.015));
    vec2 ddy = max(abs(dFdy(p.xz)), vec2(0.015));
    vec2 fw = max(ddx, ddy) * 1.35;
    float l = 0.0;
    vec3 axis_tint = vec3(0.0);
    if (u_grid != 0) {
        vec2 minor_d = abs(p.xz - round(p.xz));
        vec2 major_d = abs(p.xz * 0.2 - round(p.xz * 0.2)) * 5.0;
        float minor = max(1.0 - minor_d.x / fw.x, 1.0 - minor_d.y / fw.y);
        float major = max(1.0 - major_d.x / (fw.x * 1.5), 1.0 - major_d.y / (fw.y * 1.5));
        l = clamp(major, 0.0, 1.0) * 24.0 + clamp(minor, 0.0, 1.0) * 10.0;
        float x_axis = clamp(1.0 - abs(p.z) / (fw.y * 1.8), 0.0, 1.0) * fade;
        float z_axis = clamp(1.0 - abs(p.x) / (fw.x * 1.8), 0.0, 1.0) * fade;
        axis_tint = vec3(0.040, 0.012, 0.008) * x_axis + vec3(0.006, 0.024, 0.036) * z_axis;
    }
    float bv = (7.0 + (12.0 + l) * fade + u_work_light * 16.0 * fade) / 255.0;
    vec3 col = srgb_to_linear(vec3(bv, bv + 2.0 / 255.0, bv + 8.0 / 255.0)) + axis_tint;

    float view_dist = t * length(ray);
    vec3 view_dir = -ray_dir;
    float nv = clamp(view_dir.y, 0.0, 1.0);
    float roughness = marley_roughness(p.xz, fw);
    Material floor_mat = material(vec3(0.105, 0.110, 0.125), roughness, 0.02);
    col *= stage_contact(p, 1.0);
    vec3 bounce = vec3(0.0);
    vec3 air_scatter = vec3(0.0);
    float haze_path = (1.0 - exp(-view_dist / max(32.0, u_far * 0.20))) * (1.03 * u_haze);
    for (int i = 0; i < u_light_count; ++i) {
        float w = u_light_col[i].w;
        if (w <= 0.001) continue;
        vec3 to_l = u_light_pos[i].xyz - p;
        float dist2 = dot(to_l, to_l);
        float rng = max(u_light_pos[i].w, 1.0);
        float att = w / (1.0 + dist2 / (rng * rng * 0.28));
        vec3 ldir = to_l * inversesqrt(max(dist2, 1e-4));
        vec3 radiance = light_rgb(i);
        vec3 brdf = cook_torrance(floor_mat, vec3(0.0, 1.0, 0.0), view_dir, nv, ldir);
        bounce += radiance * (att * 0.48) * brdf;

        // Foreground height-stratified volumetric haze in-scattering along camera-to-floor ray
        vec3 to_l_eye = u_light_pos[i].xyz - u_eye;
        float proj = clamp(dot(to_l_eye, ray_dir), 0.0, view_dist);
        vec3 closest = u_eye + ray_dir * proj;
        vec3 diff = closest - u_light_pos[i].xyz;
        float hd2 = dot(diff, diff);
        float h_glow = w / (1.0 + hd2 / (rng * rng * 0.22));
        float strata = haze_strata(closest.y);
        air_scatter += radiance * (h_glow * strata * 0.011);
    }

    vec3 planar_refl = vec3(0.0);
    if (u_has_refl != 0 && fade > 0.04) {
        vec3 refl_col = planar_reflection(p, roughness, view_dist);
        float seam_mask = 1.0 - 0.35 * panel_seam(p.xz, fw);
        float schlick = F_Schlick(vec3(0.10), nv).r;
        float elev_atten = mix(1.0, 0.44, clamp(u_refl_plane_y * 0.35, 0.0, 1.0));
        float near_stage = exp(-dot(p.xz, p.xz) / max(u_far * u_far * 0.06, 900.0));
        float refl_w = clamp(schlick * u_floor_gloss * 1.10 * elev_atten, 0.0, 0.76) * seam_mask * mix(0.32, 1.0, near_stage);
        planar_refl = refl_col * refl_w;
    }

    vec3 out_col = col + (bounce + planar_refl) * fade + air_scatter * haze_path;
    if (u_lux_enabled != 0) {
        vec3 hm = lux_heatmap_overlay(p.xz);
        out_col = mix(out_col, hm, 0.78);
    }
    frag_color = vec4(mix(out_col, sky_color, sky_mix), 1.0);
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

const MESH_FRAG: &str = r#"
in vec3 v_world;
in vec3 v_normal;
in vec3 v_color;
in float v_mat;
uniform float u_clip_y;
out vec4 frag_color;

void main() {
    if (v_world.y < u_clip_y) discard;
    vec3 base = srgb_to_linear(v_color);
    vec3 n = normalize(v_normal);
    vec3 view_vec = u_eye - v_world;
    float dist = length(view_vec);
    vec3 view_dir = view_vec / max(dist, 1e-4);
    float nv = clamp(dot(n, view_dir), 0.0, 1.0);
    if (v_mat >= 0.95) {
        frag_color = vec4(base * (v_mat * 1.45 * (0.86 + 0.34 * nv)), 1.0);
        return;
    }

    float roughness = 0.64;
    float metallic = 0.0;
    float rim = F_Schlick(vec3(0.0), nv).r;
    vec3 sheen = vec3(0.0);
    vec3 planar = vec3(0.0);
    if (v_mat > 0.50) {
        roughness = 0.08;
        metallic = 0.05;
        sheen = vec3(0.014, 0.120, 0.136) * (0.08 + rim);
    } else if (v_mat > 0.30) {
        roughness = 0.25;
        metallic = 0.88;
        vec3 reflected = reflect(-view_dir, n);
        float brush = 1.0 / (1.0 + 28.0 * reflected.y * reflected.y);
        sheen = vec3(0.82, 0.91, 1.0) * (0.065 * brush + 0.095 * rim);
    } else if (v_mat > 0.10) {
        roughness = 0.42;
        metallic = 0.18;
        sheen = vec3(0.048, 0.058, 0.075) * rim;
    } else if (v_mat > 0.04) {
        metallic = 0.02;
        vec2 fw = fwidth(v_world.xz);
        roughness = marley_roughness(v_world.xz, fw);
        if (n.y > 0.85) {
            float seam = panel_seam(v_world.xz, fw);
            base *= 1.0 - 0.18 * seam;
            if (u_has_refl != 0) {
                float weight = F_Schlick(vec3(0.14), nv).r * u_floor_gloss * 1.45;
                weight *= exp(-abs(v_world.y - u_refl_plane_y) * 1.4) * (1.0 - 0.58 * seam);
                planar = planar_reflection(v_world, roughness, dist) * min(weight, 0.92);
            }
        }
    }

    Material m = material(base, roughness, metallic);
    float hemi = 0.5 + 0.5 * n.y;
    float ambient = 0.16 + 0.20 * hemi + u_work_light * (0.48 + 0.34 * hemi);
    vec3 col = planar;
    col += cook_torrance(m, n, view_dir, nv, normalize(vec3(-0.42, 0.78, 0.46))) * (0.18 + u_work_light);
    col += cook_torrance(m, n, view_dir, nv, normalize(vec3(0.55, 0.25, -0.78))) * (0.10 + 0.45 * u_work_light);

    vec3 atmo = vec3(0.0);
    vec3 fill = vec3(0.0);
    for (int i = 0; i < u_light_count; ++i) {
        float w = u_light_col[i].w;
        if (w <= 0.001) continue;
        vec3 radiance = light_rgb(i);
        vec3 to_l = u_light_pos[i].xyz - v_world;
        float dist2 = dot(to_l, to_l);
        float rng = max(u_light_pos[i].w, 1.0);
        float att = w / (1.0 + dist2 / (rng * rng * 0.24));
        vec3 ldir = to_l * inversesqrt(max(dist2, 1e-4));
        vec3 incident = radiance * att;
        col += incident * 1.15 * cook_torrance(m, n, view_dir, nv, ldir);
        fill += incident;

        vec3 to_l_eye = u_light_pos[i].xyz - u_eye;
        float proj = clamp(dot(to_l_eye, -view_dir), 0.0, dist);
        vec3 diff_h = to_l_eye + view_dir * proj;
        float cluster_halo = w / (1.0 + dot(diff_h, diff_h) / (rng * rng * 0.16));
        atmo += radiance * (w * 0.009 + cluster_halo * 0.016);
    }

    // Broad indirect light also tints brushed metal away from the narrow GGX highlights.
    fill /= 1.0 + max(fill.r, max(fill.g, fill.b));
    vec3 indirect = base * (ambient * (1.0 - 0.44 * metallic)) + sheen;
    indirect += (m.diffuse + m.F0 * 0.76) * fill * (0.55 + 0.45 * hemi);
    col += indirect * stage_contact(v_world, n.y);

    // Height-stratified arena haze: denser creamy haze across stage/truss zone, tapering smoothly upward
    float span = max(u_rig_height - u_refl_plane_y, 5.0);
    float strata_y = mix(u_eye.y, v_world.y, 0.65);
    float low_pool = exp(-max(strata_y - u_refl_plane_y, 0.0) / (span * 0.46));
    float dy = (strata_y - (u_refl_plane_y + span * 0.62)) / (span * 0.55);
    float truss_band = exp(-dy * dy);
    float upper_taper = 1.0 - smoothstep(u_rig_height * 0.92, u_rig_height * 1.85, strata_y);
    float strata = clamp((0.35 + 0.55 * low_pool + 0.42 * truss_band) * (0.25 + 0.75 * upper_taper), 0.15, 1.35);

    float haze_density = (1.45 * u_haze) * strata;
    float fog = exp(-dist * haze_density / max(98.0, u_far * 0.48));
    vec3 fog_col = vec3(0.008, 0.010, 0.018) + atmo * (0.24 + 0.92 * u_haze) * strata;
    if (u_lux_enabled != 0 && n.y > 0.65 && v_mat <= 0.10) {
        vec3 hm = lux_heatmap_overlay(v_world.xz);
        col = mix(col, hm, 0.78);
    }
    col = mix(fog_col, col, fog);
    frag_color = vec4(col, 1.0);
}
"#;

const ART_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
uniform mat4 u_vp;
out vec2 v_uv;
out vec3 v_world;
void main() {
    v_uv = a_uv;
    v_world = a_pos;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const ART_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
in vec3 v_world;
uniform sampler2D u_tex;
uniform vec2 u_brightness;
uniform float u_clip_y;
out vec4 frag_color;
void main() {
    if (v_world.y < u_clip_y) discard;
    vec3 lin = texture(u_tex, v_uv).rgb;
    if (u_brightness.y > 0.0) {
        lin = mix(pow((lin + 0.055) / 1.055, vec3(2.4)), lin / 12.92, lessThanEqual(lin, vec3(0.04045)));
    }
    lin *= u_brightness.x;
    vec2 cell = fract(v_uv * vec2(128.0, 72.0));
    float fw = max(length(dFdx(v_uv)), length(dFdy(v_uv))) * 128.0;
    float pitch_fade = 1.0 - smoothstep(0.35, 1.15, fw);
    float diode = smoothstep(0.05, 0.18, cell.x) * smoothstep(0.05, 0.18, cell.y)
        * smoothstep(0.05, 0.18, 1.0 - cell.x) * smoothstep(0.05, 0.18, 1.0 - cell.y);
    float mask = mix(1.0, 0.86 + 0.18 * diode, pitch_fade);
    float edge_x = smoothstep(0.0, 0.012, v_uv.x) * smoothstep(0.0, 0.012, 1.0 - v_uv.x);
    float edge_y = smoothstep(0.0, 0.012, v_uv.y) * smoothstep(0.0, 0.012, 1.0 - v_uv.y);
    frag_color = vec4(lin * (1.16 * mask * (0.78 + 0.22 * edge_x * edge_y)), 1.0);
}
"#;

const BEAM_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_box;
uniform mat4 u_vp;
uniform vec3 u_eye;
uniform float u_min_gain;
uniform sampler2D u_beam_data;
flat out int v_id;
flat out vec3 v_offset;
flat out vec3 v_z0_r0_c;
void main() {
    int id = gl_InstanceID;
    vec4 t6 = texelFetch(u_beam_data, ivec2(6, id), 0);
    if (t6.w <= u_min_gain) {
        v_id = -1;
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        return;
    }
    vec4 t0 = texelFetch(u_beam_data, ivec2(0, id), 0);
    vec4 t1 = texelFetch(u_beam_data, ivec2(1, id), 0);
    vec4 t2 = texelFetch(u_beam_data, ivec2(2, id), 0);
    vec4 t3 = texelFetch(u_beam_data, ivec2(3, id), 0);
    vec3 origin = t0.xyz;
    float bnear = t0.w;
    vec3 axis = t1.xyz;
    float slope = t1.w;
    vec3 right = t2.xyz;
    float len = t2.w;
    vec3 front = t3.xyz;
    float r = mix(bnear, bnear + slope * len, a_box.z);
    vec3 world = origin + axis * (a_box.z * len) + right * (a_box.x * r) + front * (a_box.y * r);
    vec3 delta = u_eye - origin;
    float z0 = dot(delta, axis);
    vec3 offset = delta - axis * z0;
    float r0 = bnear + slope * z0;
    float c_val = dot(offset, offset) - r0 * r0;
    v_id = id;
    v_offset = offset;
    v_z0_r0_c = vec3(z0, r0, c_val);
    gl_Position = u_vp * vec4(world, 1.0);
}
"#;

const BEAM_FRAG: &str = r#"#version 330 core
flat in int v_id;
flat in vec3 v_offset;
flat in vec3 v_z0_r0_c;
out vec4 frag_color;
uniform vec3 u_eye, u_fwd, u_right, u_up;
uniform float u_aspect, u_tan_half, u_near, u_far, u_time, u_haze, u_haze_turbulence;
uniform float u_clip_y, u_refl_plane_y, u_rig_height, u_gain_scale;
uniform vec2 u_vp_size;
uniform int u_samples;
uniform sampler2D u_depth;
uniform sampler2DArray u_gobo_array;
uniform sampler2D u_beam_data;
uniform sampler2D u_shadow;
uniform sampler3D u_noise3d;
uniform sampler2D u_ies_lut;

float visibility(vec2 xy, float z, int row) {
    if (row < 0) return 1.0;
    int side = textureSize(u_shadow, 0).x;
    vec2 p = (xy * 0.5 + 0.5) * float(side);
    float d = z - max(0.025, z * 0.003);
    const vec2 taps[5] = vec2[5](vec2(0.0), vec2(0.94, 0.39), vec2(-0.39, 0.94),
                                 vec2(-0.94, -0.39), vec2(0.39, -0.94));
    float lit = 0.0;
    for (int i = 0; i < 5; ++i) {
        ivec2 ij = clamp(ivec2(p + taps[i]), ivec2(0), ivec2(side - 1));
        lit += step(d, texelFetch(u_shadow, ij + ivec2(0, row), 0).r);
    }
    return lit * 0.2;
}
float wheel(vec2 xy, float anim) {
    if (anim < 0.0) return 1.0;
    vec2 p = xy + vec2(1.3, 0.0);
    float a = atan(p.y, p.x) + anim;
    return 0.2 + 0.8 * smoothstep(-0.4, 0.4, sin(14.0 * a + sin(length(p) * 8.0)));
}
float profile_at_lut(float r, int beam_id) {
    float pos = clamp(r, 0.0, 1.0) * 63.0;
    int i0 = int(pos);
    int i1 = min(i0 + 1, 63);
    float t = pos - float(i0);
    return mix(texelFetch(u_ies_lut, ivec2(i0, beam_id), 0).r, texelFetch(u_ies_lut, ivec2(i1, beam_id), 0).r, t);
}
float shutter_mask_beam(vec2 xy, vec4 blades, float rot) {
    if (blades.x <= 0.001 && blades.y <= 0.001 && blades.z <= 0.001 && blades.w <= 0.001) return 1.0;
    float s = sin(rot);
    float c = cos(rot);
    vec2 p = vec2(xy.x * c - xy.y * s, xy.y * c + xy.x * s);
    float edge = 0.045;
    float m = 1.0;
    if (blades.x > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.x * 1.85) - p.y);
    if (blades.y > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.y * 1.85) + p.y);
    if (blades.z > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.z * 1.85) + p.x);
    if (blades.w > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.w * 1.85) - p.x);
    return m;
}
float hg(float cosine, float g) {
    float g2 = g * g;
    float q = max(1.0 + g2 - 2.0 * g * cosine, 0.01);
    return (1.0 - g2) * 0.07957747 * inversesqrt(q) / q;
}
float haze_density(vec3 pos, float inv_span) {
    vec3 uvw = pos * vec3(0.095, 0.17, 0.11) + u_time * vec3(0.023, -0.034, 0.016);
    vec2 noise_rg = textureLod(u_noise3d, uvw, 0.0).rg;
    float wisps = dot(noise_rg - 0.5, vec2(1.18, 0.72));
    float smoke = max(0.08, 1.0 + u_haze_turbulence * wisps);
    float height = (pos.y - u_refl_plane_y) * inv_span;
    float low = exp(-max(height, 0.0) / 0.48);
    float band = (height - 0.58) / 0.55;
    float upper = smoothstep(0.95 * u_rig_height, 1.85 * u_rig_height, pos.y);
    float strata = (0.52 + 0.42 * low + 0.34 * exp(-band * band)) * (1.0 - 0.65 * upper);
    return smoke * (0.84 + 0.34 * u_haze) * clamp(strata, 0.28, 1.32);
}
float scene_depth(vec2 uv) {
    float d = texture(u_depth, uv).r;
    if (d >= 0.99999) return u_far;
    float ndc_z = d * 2.0 - 1.0;
    return (2.0 * u_near * u_far) / (u_far + u_near - ndc_z * (u_far - u_near));
}
float sample_gobo_lod(vec2 uv, float layer, float lod) {
    if (uv.x < 0.0 || uv.x >= 1.0 || uv.y < 0.0 || uv.y >= 1.0) return 0.0;
    return textureLod(u_gobo_array, vec3(uv, layer), lod).r;
}

void main() {
    if (v_id < 0 || u_haze <= 0.0) discard;
    vec4 t0 = texelFetch(u_beam_data, ivec2(0, v_id), 0);
    vec4 t1 = texelFetch(u_beam_data, ivec2(1, v_id), 0);
    vec4 t2 = texelFetch(u_beam_data, ivec2(2, v_id), 0);
    vec4 t4 = texelFetch(u_beam_data, ivec2(4, v_id), 0);
    vec4 t5 = texelFetch(u_beam_data, ivec2(5, v_id), 0);
    vec4 t6 = texelFetch(u_beam_data, ivec2(6, v_id), 0);
    vec4 t7 = texelFetch(u_beam_data, ivec2(7, v_id), 0);
    vec4 t8 = texelFetch(u_beam_data, ivec2(8, v_id), 0);
    vec4 t9 = texelFetch(u_beam_data, ivec2(9, v_id), 0);
    vec4 t10 = texelFetch(u_beam_data, ivec2(10, v_id), 0);
    vec4 t11 = texelFetch(u_beam_data, ivec2(11, v_id), 0);

    float b_near = t0.w;
    vec3 b_axis = t1.xyz;
    float b_slope = t1.w;
    vec3 b_shadow_right = t2.xyz;
    float b_len = t2.w;
    vec3 b_u_axis = t4.xyz;
    vec3 b_v_axis = t5.xyz;
    vec3 b_color = t6.rgb;
    float b_gain = t6.w * u_gain_scale;
    vec3 b_color2 = t7.rgb;
    float b_color_split = t7.w;
    vec4 b_shutter_blades = t8;
    float b_shutter_rot = t9.x;
    float b_frost = t9.y;
    float b_animation = t9.w;
    float b_shift = t10.x;
    float b_focus = t10.y;
    float b_gobo_layer = t10.w;
    int b_row = int(floor(t11.x + 0.5));
    int b_core = int(t11.y > 0.5);

    float b_z0 = v_z0_r0_c.x;
    float b_r0 = v_z0_r0_c.y;
    float b_c = v_z0_r0_c.z;

    vec2 uv = gl_FragCoord.xy / u_vp_size;
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    float dz = dot(ray, b_axis);
    float ray2 = dot(ray, ray);
    float side2 = max(ray2 - dz * dz, 0.0);
    float sd = b_slope * dz;
    float a = side2 - sd * sd;
    float h = dot(ray, v_offset) - b_r0 * sd;
    float start = 0.1;
    float stop = scene_depth(uv);
    if (u_clip_y > -1e5) {
        if (ray.y > 1e-5) {
            start = max(start, (u_clip_y - u_eye.y) / ray.y);
        } else if (u_eye.y < u_clip_y) {
            discard;
        }
    }
    if (abs(dz) > 1e-6) {
        float t0_p = -b_z0 / dz;
        float t1_p = (b_len - b_z0) / dz;
        start = max(start, min(t0_p, t1_p));
        stop = min(stop, max(t0_p, t1_p));
    } else if (b_z0 < 0.0 || b_z0 > b_len) {
        discard;
    }
    if (stop <= start) discard;

    float disc = h * h - a * b_c;
    if (abs(a) < 1e-8) {
        if (h > 0.0) stop = min(stop, -b_c / (2.0 * h));
        else if (h < 0.0) start = max(start, -b_c / (2.0 * h));
        else if (b_c >= 0.0) discard;
    } else if (disc > 0.0) {
        float sdisc = sqrt(disc);
        float q = -h - (h < 0.0 ? -sdisc : sdisc);
        float r0 = q / a;
        float r1 = b_c / q;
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

    float ray_len = sqrt(ray2);
    float mid_radius = b_near + b_slope * (b_z0 + dz * (start + stop) * 0.5);
    float path = min((stop - start) * ray_len / (2.0 * max(mid_radius, 1e-4)), 2.0);
    float sharp = (1.0 - b_frost) * (1.0 - b_frost);
    vec3 transverse = ray - b_axis * dz;
    vec3 shadow_up = cross(b_axis, b_shadow_right);
    bool has_gobo = b_gobo_layer >= -0.5;
    bool detailed = has_gobo || b_row >= 0 || b_shift != 0.0;
    int samples = detailed ? u_samples : u_samples / 2;
    float stride = (stop - start) / float(samples);
    float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    // Band-limit the gobo to a march interval without softening its surface projection.
    float footprint = 128.0 * stride * sqrt(side2) / max(mid_radius, 1e-4);
    float gobo_lod = clamp(max(b_focus * 4.5, log2(max(1.0, footprint * 0.50))), 0.0, 6.0);
    float inv_span = 1.0 / max(u_rig_height - u_refl_plane_y, 5.0);
    float near_z = b_near / max(b_slope, 0.001);
    float scale2 = 64.0 + 2.0 * near_z * near_z;
    float cosine = clamp(-dz / ray_len, -1.0, 1.0);
    float phase = 0.55 + 3.8 * mix(hg(cosine, 0.76), hg(cosine, -0.18), 0.32);
    // Preserve side-view photometry and compress only the very narrow forward peak.
    phase = 2.35 * phase / (1.0 + 0.14 * phase);
    vec3 edge_axis = cross(ray, b_axis) * inversesqrt(max(side2, 1e-5));
    float dispersion = (has_gobo || b_core != 0) ? 1.0 - smoothstep(0.0, 0.25, b_frost) : 0.0;
    vec3 sum = vec3(0.0);
    for (int j = 0; j < samples; ++j) {
        float t = start + (float(j) + jitter) * stride;
        float z = max(b_z0 + dz * t, 0.0);
        vec3 offset = (v_offset + transverse * t) / max(b_near + b_slope * z, 1e-4);
        vec2 xy = vec2(dot(offset, b_u_axis), dot(offset, b_v_axis));
        float r2 = dot(offset, offset);
        float radial = max(1.0 - r2, 0.0);
        float pass_v = profile_at_lut(sqrt(r2), v_id);
        if (has_gobo || b_shift != 0.0) {
            vec2 guv = vec2(0.5 + b_shift, 0.5) + 0.5 * xy;
            if (b_shift != 0.0 && length(guv - 0.5) > 0.49) continue;
            if (has_gobo) pass_v *= sample_gobo_lod(guv, b_gobo_layer, gobo_lod);
        }
        float mask = shutter_mask_beam(xy, b_shutter_blades, b_shutter_rot) * wheel(xy, b_animation);
        if (b_row >= 0) {
            vec2 sxy = vec2(dot(offset, b_shadow_right), dot(offset, shadow_up));
            mask *= visibility(sxy, z, b_row);
        }
        vec3 tint = b_color;
        if (b_color_split > 0.001) {
            float split_x = (0.5 - b_color_split) * 1.6;
            tint = mix(tint, b_color2, smoothstep(-0.14, 0.14, xy.x - split_x));
        }
        float edge = dispersion * dot(offset, edge_axis) * smoothstep(0.42, 0.98, r2);
        tint *= vec3(1.0) + edge * vec3(0.085, -0.014, -0.095);
        float radial2 = radial * radial;
        vec3 light = tint * (sharp * pass_v + (1.0 - sharp) * radial2 * 0.65);
        if (b_core != 0 && !has_gobo && b_frost < 0.6) {
            light += vec3(radial2 * radial2 * radial2 * 0.13 * (1.0 - b_frost));
        }
        float density = haze_density(u_eye + ray * t, inv_span);
        float transmission = exp(-0.025 * u_haze * density * (z + t * ray_len));
        float falloff = scale2 / (scale2 + z * z);
        float mouth = smoothstep(0.0, max(b_near * 0.9, 0.06), z);
        float lens = 1.0 + 2.2 / (1.0 + 1.35 * z * z);
        sum += light * (density * transmission * mask * falloff * mouth * lens);
    }
    vec3 energy = sum * (b_gain * path * phase / float(samples));
    if (max(max(energy.r, energy.g), energy.b) <= 0.0001) discard;
    frag_color = vec4(energy, 1.0);
}
"#;

const HAZE_UPSAMPLE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 frag_color;
uniform sampler2D u_depth;
uniform sampler2D u_haze;
uniform vec2 u_haze_size;
uniform float u_near, u_far;

float linear_depth(vec2 uv) {
    float d = texture(u_depth, uv).r;
    if (d >= 0.99999) return u_far;
    float ndc_z = d * 2.0 - 1.0;
    return (2.0 * u_near * u_far) / (u_far + u_near - ndc_z * (u_far - u_near));
}

void main() {
    vec2 texel = 1.0 / max(u_haze_size, vec2(1.0));
    vec2 f = v_uv * u_haze_size - 0.5;
    vec2 base_i = floor(f);
    vec2 frac = clamp(f - base_i, vec2(0.0), vec2(1.0));
    vec2 lo = texel * 0.5;
    vec2 hi = vec2(1.0) - lo;
    vec2 uv00 = clamp((base_i + 0.5) * texel, lo, hi);
    vec2 uv10 = clamp(uv00 + vec2(texel.x, 0.0), lo, hi);
    vec2 uv01 = clamp(uv00 + vec2(0.0, texel.y), lo, hi);
    vec2 uv11 = clamp(uv00 + texel, lo, hi);

    float zc = linear_depth(v_uv);
    float inv_sigma = 1.0 / max(0.45, zc * 0.14);
    float w00 = (1.0 - frac.x) * (1.0 - frac.y) * exp(-abs(zc - linear_depth(uv00)) * inv_sigma);
    float w10 = frac.x * (1.0 - frac.y) * exp(-abs(zc - linear_depth(uv10)) * inv_sigma);
    float w01 = (1.0 - frac.x) * frac.y * exp(-abs(zc - linear_depth(uv01)) * inv_sigma);
    float w11 = frac.x * frac.y * exp(-abs(zc - linear_depth(uv11)) * inv_sigma);

    float wsum = w00 + w10 + w01 + w11;
    vec3 col;
    if (wsum > 1e-4) {
        col = (texture(u_haze, uv00).rgb * w00
             + texture(u_haze, uv10).rgb * w10
             + texture(u_haze, uv01).rgb * w01
             + texture(u_haze, uv11).rgb * w11) / wsum;
    } else {
        col = texture(u_haze, v_uv).rgb;
    }
    frag_color = vec4(col, 1.0);
}
"#;

const POOL_VERT: &str = r#"#version 330 core
layout(location = 0) in vec3 a_box;
uniform mat4 u_vp;
uniform sampler2D u_beam_data;
flat out int v_id;
void main() {
    int id = gl_InstanceID;
    vec4 t10 = texelFetch(u_beam_data, ivec2(10, id), 0);
    if (t10.z <= 0.0005) {
        v_id = -1;
        gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
        return;
    }
    vec4 t0 = texelFetch(u_beam_data, ivec2(0, id), 0);
    vec4 t1 = texelFetch(u_beam_data, ivec2(1, id), 0);
    vec4 t2 = texelFetch(u_beam_data, ivec2(2, id), 0);
    vec4 t3 = texelFetch(u_beam_data, ivec2(3, id), 0);
    vec3 origin = t0.xyz;
    float bnear = t0.w;
    vec3 axis = t1.xyz;
    float slope = t1.w;
    vec3 right = t2.xyz;
    vec3 front = t3.xyz;
    float pool_len = t3.w;
    float far_r = (bnear + slope * pool_len) * 1.15;
    float r = mix(bnear, far_r, a_box.z);
    vec3 world = origin + axis * (a_box.z * pool_len) + right * (a_box.x * r) + front * (a_box.y * r);
    v_id = id;
    gl_Position = u_vp * vec4(world, 1.0);
}
"#;

const POOL_FRAG: &str = r#"#version 330 core
flat in int v_id;
out vec4 frag_color;
uniform vec3 u_eye, u_fwd, u_right, u_up;
uniform float u_aspect, u_tan_half, u_near, u_far, u_floor_gloss, u_density;
uniform vec2 u_vp_size;
uniform sampler2D u_depth;
uniform sampler2DArray u_gobo_array;
uniform sampler2D u_beam_data;
uniform sampler2D u_shadow;
uniform sampler2D u_ies_lut;

float visibility(vec2 xy, float z, int row) {
    if (row < 0) return 1.0;
    int side = textureSize(u_shadow, 0).x;
    vec2 p = (xy * 0.5 + 0.5) * float(side);
    ivec2 center = ivec2(floor(p));
    vec2 f = fract(p) - 0.5;
    // Quadratic weights keep the penumbra continuous as the footprint crosses a texel.
    vec2 w[3];
    w[0] = 0.5 * (0.5 - f) * (0.5 - f);
    w[1] = 0.75 - f * f;
    w[2] = 0.5 * (0.5 + f) * (0.5 + f);
    float d = z - max(0.025, z * 0.003);
    float lit = 0.0;
    for (int y = 0; y < 3; ++y) {
        for (int x = 0; x < 3; ++x) {
            ivec2 ij = clamp(center + ivec2(x - 1, y - 1), ivec2(0), ivec2(side - 1));
            float depth = texelFetch(u_shadow, ij + ivec2(0, row), 0).r;
            lit += w[x].x * w[y].y * step(d, depth);
        }
    }
    return lit;
}
float D_GGX(float nh, float roughness) {
    float a = roughness * roughness;
    float q = nh * nh * (a * a - 1.0) + 1.0;
    return a * a / (3.14159265 * q * q);
}
float F_Schlick(float vh) {
    float m = clamp(1.0 - vh, 0.0, 1.0);
    return 0.04 + 0.96 * m * m * m * m * m;
}
float wheel(vec2 xy, float anim) {
    if (anim < 0.0) return 1.0;
    vec2 p = xy + vec2(1.3, 0.0);
    float a = atan(p.y, p.x) + anim;
    return 0.2 + 0.8 * smoothstep(-0.4, 0.4, sin(14.0 * a + sin(length(p) * 8.0)));
}
float profile_at_lut(float r, int beam_id) {
    float pos = clamp(r, 0.0, 1.0) * 63.0;
    int i0 = int(pos);
    int i1 = min(i0 + 1, 63);
    float t = pos - float(i0);
    return mix(texelFetch(u_ies_lut, ivec2(i0, beam_id), 0).r, texelFetch(u_ies_lut, ivec2(i1, beam_id), 0).r, t);
}
float shutter_mask_pool(vec2 xy, vec4 blades, float rot) {
    if (blades.x <= 0.001 && blades.y <= 0.001 && blades.z <= 0.001 && blades.w <= 0.001) return 1.0;
    float s = sin(rot);
    float c = cos(rot);
    vec2 p = vec2(xy.x * c - xy.y * s, xy.y * c + xy.x * s);
    float edge = 0.04;
    float m = 1.0;
    if (blades.x > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.x * 1.85) - p.y);
    if (blades.y > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.y * 1.85) + p.y);
    if (blades.z > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.z * 1.85) + p.x);
    if (blades.w > 0.001) m *= smoothstep(-edge, edge, (1.0 - blades.w * 1.85) - p.x);
    return m;
}
float scene_depth(vec2 uv) {
    float d = texture(u_depth, uv).r;
    if (d >= 0.99999) return u_far;
    float ndc_z = d * 2.0 - 1.0;
    return (2.0 * u_near * u_far) / (u_far + u_near - ndc_z * (u_far - u_near));
}
float sample_gobo_lod(vec2 uv, float layer, float lod) {
    if (uv.x < 0.0 || uv.x >= 1.0 || uv.y < 0.0 || uv.y >= 1.0) return 0.0;
    return textureLod(u_gobo_array, vec3(uv, layer), lod).r;
}

void main() {
    if (v_id < 0) discard;
    vec2 uv = gl_FragCoord.xy / u_vp_size;
    vec2 ndc = uv * 2.0 - 1.0;
    vec3 ray = u_fwd + u_right * (ndc.x * u_aspect * u_tan_half) + u_up * (ndc.y * u_tan_half);
    float t = scene_depth(uv);
    vec3 world = u_eye + ray * t;
    vec3 dx_w = dFdx(world);
    vec3 dy_w = dFdy(world);
    if (t >= u_far * 0.99) discard;

    vec4 t0 = texelFetch(u_beam_data, ivec2(0, v_id), 0);
    vec4 t1 = texelFetch(u_beam_data, ivec2(1, v_id), 0);
    vec4 t2 = texelFetch(u_beam_data, ivec2(2, v_id), 0);
    vec4 t3 = texelFetch(u_beam_data, ivec2(3, v_id), 0);
    vec4 t4 = texelFetch(u_beam_data, ivec2(4, v_id), 0);
    vec4 t5 = texelFetch(u_beam_data, ivec2(5, v_id), 0);

    vec3 b_origin = t0.xyz;
    float b_near = t0.w;
    vec3 b_axis = t1.xyz;
    float b_slope = t1.w;
    vec3 b_bright = t2.xyz;
    float b_hit_len = t2.w;
    vec3 b_bfront = t3.xyz;
    float b_len = t3.w;
    float b_cos = t4.w;
    float b_sin = t5.w;

    vec3 offset = world - b_origin;
    float z = dot(offset, b_axis);
    if (z <= 0.14 || z > b_len) discard;

    float sc = 0.5 / max(b_near + b_slope * z, 1e-4);
    float u = dot(offset, b_bright);
    float v = dot(offset, b_bfront);
    float a = (u * b_cos - v * b_sin) * sc;
    float c = (v * b_cos + u * b_sin) * sc;

    float r2 = 4.0 * (a * a + c * c);
    if (r2 > 1.0) discard;

    float jump = max(length(dx_w), length(dy_w));
    vec3 cross_n = cross(dx_w, dy_w);
    float len_n = length(cross_n);
    vec3 surf_n = cross_n / max(len_n, 1e-8);
    if (dot(surf_n, ray) > 0.0) surf_n = -surf_n;
    float footprint = max(0.03, 2.0 * t * u_tan_half / u_vp_size.y);
    float reliable = (1.0 - smoothstep(5.0 * footprint, 14.0 * footprint, jump))
        * smoothstep(1e-8, 1e-6, len_n);
    float ndotl = mix(0.42, max(dot(surf_n, -b_axis), 0.0), reliable);
    if (ndotl <= 0.01) discard;

    vec4 t6 = texelFetch(u_beam_data, ivec2(6, v_id), 0);
    vec4 t7 = texelFetch(u_beam_data, ivec2(7, v_id), 0);
    vec4 t8 = texelFetch(u_beam_data, ivec2(8, v_id), 0);
    vec4 t9 = texelFetch(u_beam_data, ivec2(9, v_id), 0);
    vec4 t10 = texelFetch(u_beam_data, ivec2(10, v_id), 0);
    vec4 t11 = texelFetch(u_beam_data, ivec2(11, v_id), 0);

    vec3 b_color = t6.rgb;
    vec3 b_color2 = t7.rgb;
    float b_color_split = t7.w;
    vec4 b_shutter_blades = t8;
    float b_shutter_rot = t9.x;
    float b_frost = t9.y;
    float b_power = t9.z;
    float b_animation = t9.w;
    float b_shift = t10.x;
    float b_focus_blur = t10.y;
    float b_energy = t10.z;
    float b_gobo_layer = t10.w;
    int b_row = int(floor(t11.x + 0.5));

    if (b_shift != 0.0 && length(vec2(a + b_shift, c)) > 0.49) discard;
    float w_wash = pow(max(1.0 - r2, 0.0), 2.6) * 0.58;
    float blur = clamp(max(b_frost, b_focus_blur * 0.55), 0.0, 1.0);
    float sharp;
    if (b_gobo_layer >= -0.5) {
        vec2 g_uv = vec2(0.5 + a + b_shift, 0.5 + c);
        float gobo_lod = clamp(blur * 5.5, 0.0, 6.5);
        sharp = sample_gobo_lod(g_uv, b_gobo_layer, gobo_lod) * profile_at_lut(sqrt(r2), v_id);
    } else {
        sharp = profile_at_lut(sqrt(r2), v_id);
    }
    vec2 beam_xy = vec2(2.0 * a, 2.0 * c);
    float smask = shutter_mask_pool(beam_xy, b_shutter_blades, b_shutter_rot) * wheel(beam_xy, b_animation);
    vec3 pool_col = b_color;
    if (b_color_split > 0.001) {
        float split_x = (0.5 - b_color_split) * 1.6;
        float mt = smoothstep(-0.14, 0.14, beam_xy.x - split_x);
        pool_col = mix(b_color, b_color2, mt);
    }
    float pattern = (1.0 - b_frost) * (1.0 - b_frost);
    float level = (sharp * pattern + w_wash * (1.0 - pattern)) * smask;
    float hit_fade = 1.0 - smoothstep(b_hit_len + 0.15, b_len, z);
    float near_z = max(b_near / max(b_slope, 0.001), 0.5);
    float dist_att = (near_z * near_z + 25.0) / (near_z * near_z + z * z)
        * exp(-0.025 * u_density * (z + distance(u_eye, world)));
    vec3 view_dir = -normalize(ray);
    vec3 h = view_dir - b_axis;
    h *= inversesqrt(max(dot(h, h), 1e-6));
    float nv = clamp(dot(surf_n, view_dir), 0.001, 1.0);
    float nh = clamp(dot(surf_n, h), 0.0, 1.0);
    float rough = mix(0.64, 0.24, u_floor_gloss * smoothstep(0.35, 0.95, surf_n.y));
    float k = (rough + 1.0) * (rough + 1.0) * 0.125;
    float geometry = ndotl / (mix(ndotl, 1.0, k) * mix(nv, 1.0, k));
    float floor_spec = reliable * D_GGX(nh, rough) * F_Schlick(dot(view_dir, h)) * geometry * 0.25;
    float final_e = level * b_energy * (ndotl + floor_spec) * dist_att * hit_fade
        * visibility(vec2(u, v) * 2.0 * sc, z, b_row);
    if (final_e <= 0.0002) discard;
    frag_color = vec4(pool_col * final_e, 1.0);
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
out vec3 v_world;
void main() {
    v_uv = a_uv;
    v_color = a_color;
    v_meta = a_meta;
    v_world = a_pos;
    gl_Position = u_vp * vec4(a_pos, 1.0);
}
"#;

const SPRITE_FRAG: &str = r#"
in vec2 v_uv;
in vec4 v_color;
in vec2 v_meta;
in vec3 v_world;
uniform int u_additive;
uniform int u_laser;
uniform float u_time;
uniform float u_flare_strength;
uniform float u_clip_y;
uniform vec3 u_eye;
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
    if (v_world.y < u_clip_y) discard;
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
        vec3 view = normalize(u_eye - v_world);
        vec3 illumination = vec3(0.085 + 0.7 * u_work_light);
        for (int i = 0; i < u_light_count; ++i) {
            vec3 delta = v_world - u_light_pos[i].xyz;
            float d2 = dot(delta, delta);
            float reach = clamp(0.30 * u_light_pos[i].w, 2.0, 5.0);
            float att = u_light_col[i].w / (1.0 + d2 / (reach * reach));
            float forward = max(dot(view, delta) * inversesqrt(max(d2, 1e-4)), 0.0);
            illumination += light_rgb(i) * (att * (0.84 + 0.42 * forward * forward));
        }
        vec3 albedo = mix(v_color.rgb, vec3(1.0), density * 0.55);
        vec3 lin = albedo * albedo * illumination;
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

    if (kind == 4) {
        vec2 dir = vec2(cos(v_meta.y), sin(v_meta.y));
        float along = dot(v_uv, dir);
        float across = dot(v_uv, vec2(-dir.y, dir.x));
        float width = clamp(0.55 * fwidth(across), 0.075, 0.38);
        float heat = smoothstep(-0.96, 0.50, along);
        float envelope = smoothstep(-1.0, -0.44, along) * (1.0 - smoothstep(0.48, 0.85, along));
        float line = exp(-across * across / (width * width)) * envelope;
        vec3 hot = mix(vec3(0.52, 0.015, 0.002), vec3(1.0, 0.25, 0.012), smoothstep(0.0, 0.48, heat));
        hot = mix(hot, vec3(1.0, 0.68, 0.095), smoothstep(0.42, 0.83, heat));
        hot = mix(hot, vec3(1.0, 0.97, 0.84), smoothstep(0.80, 1.0, heat));
        frag_color = vec4(hot * v_color.rgb * (line * v_color.a * (0.28 + 0.72 * heat)), 1.0);
        return;
    }

    if (kind == 3 || kind == 5 || kind == 6) {
        float r2 = dot(v_uv, v_uv);
        if (r2 >= 1.0) discard;
        float r = sqrt(r2);
        float facing = clamp(v_meta.y, 0.0, 1.0);
        float gain = v_color.a * u_flare_strength * (1.0 - smoothstep(0.70, 1.0, r));
        vec3 tint = v_color.rgb;
        if (kind == 6) {
            // Diffusers retain the cell color without hard diffraction spikes.
            vec3 aura = tint * (0.56 * exp(-3.8 * r2) + 0.64 * exp(-10.0 * r2));
            aura += mix(tint, vec3(1.0), 0.18) * (1.15 * exp(-26.0 * r2));
            frag_color = vec4(aura * gain, 1.0);
            return;
        }
        vec3 axes = vec3(v_uv.y, 0.5 * v_uv.y + 0.8660254 * v_uv.x, 0.5 * v_uv.y - 0.8660254 * v_uv.x);
        float star = dot(exp(-abs(axes) * 37.0), vec3(1.0)) * (1.0 - r) * (0.21 + 0.65 * facing);
        vec3 col = tint * (0.46 * exp(-7.5 * r2) + 0.20 * exp(-3.6 * r2));
        if (kind == 5) {
            vec3 amber = tint * vec3(1.0, 0.81, 0.55);
            col += mix(amber, vec3(1.0, 0.84, 0.60), 0.36) * (1.28 * star + 2.1 * exp(-29.0 * r2));
        } else {
            float streak = (1.1 * exp(-abs(v_uv.y) * 62.0) + 0.29 * exp(-abs(v_uv.y) * 19.0))
                * (1.0 - abs(v_uv.x)) * facing * facing;
            vec3 ring = (r - vec3(0.455, 0.425, 0.395)) * 12.0;
            col += mix(tint, vec3(1.0), 0.66) * (2.55 * exp(-42.0 * r2) + star);
            col += mix(tint, vec3(0.55, 0.82, 1.0), 0.28) * streak;
            col += exp(-ring * ring) * mix(vec3(1.0), tint, 0.55) * (0.14 * facing * facing);
        }
        frag_color = vec4(col * gain, 1.0);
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

const IMAG_AVERAGE_FRAG: &str = r#"#version 330 core
uniform sampler2D u_tex;
out vec4 frag_color;
void main() {
    vec3 sum = vec3(0.0);
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 8; ++x) {
            vec2 cell = vec2(x, y);
            vec2 offset = fract((mat2(48., 90., 58., 88.) * cell + 1.) / 128.);
            sum += texture(u_tex, (cell + offset) / vec2(8.0, 4.0)).rgb;
        }
    frag_color = vec4(sum / 32.0, 1.0);
}
"#;

const BLOOM_DOWN_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_texel;
uniform int u_first_pass;
out vec4 frag_color;

void main() {
    // Jimenez 13-tap footprint: four overlapping outer quads and a half-weight centre.
    vec3 a = textureOffset(u_tex, v_uv, ivec2(-2, 2)).rgb;
    vec3 b = textureOffset(u_tex, v_uv, ivec2( 0, 2)).rgb;
    vec3 c = textureOffset(u_tex, v_uv, ivec2( 2, 2)).rgb;
    vec3 d = textureOffset(u_tex, v_uv, ivec2(-2, 0)).rgb;
    vec3 e = texture(u_tex, v_uv).rgb;
    vec3 f = textureOffset(u_tex, v_uv, ivec2( 2, 0)).rgb;
    vec3 g = textureOffset(u_tex, v_uv, ivec2(-2,-2)).rgb;
    vec3 h = textureOffset(u_tex, v_uv, ivec2( 0,-2)).rgb;
    vec3 i = textureOffset(u_tex, v_uv, ivec2( 2,-2)).rgb;
    vec2 diag = u_texel * vec2(1., -1.);
    vec3 mid = (texture(u_tex, v_uv + u_texel).rgb + texture(u_tex, v_uv - u_texel).rgb
              + texture(u_tex, v_uv + diag).rgb + texture(u_tex, v_uv - diag).rgb) * 0.25;
    vec3 top = b + e, bottom = e + h;
    vec3 q0 = (a + d + top) * 0.25, q1 = (c + f + top) * 0.25;
    vec3 q2 = (d + g + bottom) * 0.25, q3 = (bottom + f + i) * 0.25;
    vec3 rgb;
    if (u_first_pass != 0) {
        // Karis weights suppress isolated HDR spikes without attenuating a uniform source.
        const vec3 luma = vec3(0.2126, 0.7152, 0.0722);
        mat4x3 quads = mat4x3(q0, q1, q2, q3);
        vec4 weights = 1.0 / (1.0 + luma * quads);
        float center = 4.0 / (1.0 + dot(mid, luma));
        rgb = (quads * weights + mid * center) / (dot(weights, vec4(1.0)) + center);
        float peak = max(rgb.r, max(rgb.g, rgb.b));
        float knee = clamp(peak - 0.25, 0.0, 0.7);
        float highlight = max(peak - 0.6, knee * knee / 1.4);
        rgb *= 0.48 * highlight / max(peak, 1e-5);
    } else {
        rgb = (q0 + q1 + q2 + q3) * 0.125 + mid * 0.5;
    }
    frag_color = vec4(rgb, 1.0);
}
"#;

const BLOOM_UP_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_texel;
uniform float u_radius;
out vec4 frag_color;

void main() {
    // Collapse each [1 2 1] axis of the 9-tap tent into two bilinear samples, including odd sizes.
    vec2 f = fract(v_uv / u_texel - 0.5);
    vec2 hi = 1.0 + 2.0 * f, lo = 4.0 - hi;
    vec2 a = v_uv - (f + (1.0 - f) / lo) * u_texel * u_radius;
    vec2 b = v_uv + (1.0 - f + f / hi) * u_texel * u_radius;
    vec3 low = mix(texture(u_tex, a).rgb, texture(u_tex, vec2(b.x, a.y)).rgb, hi.x * 0.25);
    vec3 high = mix(texture(u_tex, vec2(a.x, b.y)).rgb, texture(u_tex, b).rgb, hi.x * 0.25);
    vec3 tent = mix(low, high, hi.y * 0.25);
    frag_color = vec4(0.72 * tent, 0.0);
}
"#;

const RESOLVE_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
uniform sampler2D u_hdr, u_bloom;
uniform float u_bloom_strength, u_exposure;
uniform int u_tone_map;
out vec4 frag_color;

vec3 agxDefaultContrastApprox(vec3 t) {
    return (((((15.5 * t - 40.14) * t + 31.96) * t - 6.868) * t + 0.4298) * t + 0.1191) * t - 0.00232;
}

vec3 agx(vec3 x) {
    // AgX uses Rec.2020 primaries. Both the scene and the sRGB transfer use Rec.709.
    const mat3 to2020 = mat3(0.6274, 0.0691, 0.0164, 0.3293, 0.9195, 0.0880, 0.0433, 0.0114, 0.8956);
    const mat3 inset = mat3(
        0.85662715, 0.13731897, 0.11189821,
        0.09512124, 0.76124199, 0.07679942,
        0.04825161, 0.10143904, 0.81130237);
    const mat3 outset = mat3(
         1.12710058, -0.14132976, -0.14132976,
        -0.11060664,  1.15782370, -0.11060664,
        -0.01649394, -0.01649394,  1.25193641);
    const mat3 to709 = mat3(1.6605, -0.1246, -0.0182, -0.5876, 1.1329, -0.1006, -0.0729, -0.0083, 1.1188);
    const float minEV = -12.47393, maxEV = 4.026069;
    vec3 ev = log2(max((inset * to2020) * x, vec3(1e-10)));
    vec3 t = clamp((ev - minEV) / (maxEV - minEV), 0.0, 1.0);
    vec3 encoded = outset * agxDefaultContrastApprox(t);
    // Punchy concert look: anchors dark arena blacks cleanly while keeping LED chroma vivid.
    encoded = pow(max(encoded, vec3(0.0)), vec3(1.32));
    float gray = dot(encoded, vec3(0.2627, 0.6780, 0.0593));
    encoded = mix(vec3(gray), encoded, 1.24);
    return clamp(to709 * pow(max(encoded, vec3(0.0)), vec3(2.2)), 0.0, 1.0);
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

float dither(vec2 p) {
    // Two fixed, decorrelated uniforms give triangular noise without frame-to-frame crawl.
    vec2 seed = fract(mat2(0.06711056, 0.00583715, 0.00583715, -0.06711056) * p);
    vec2 noise = fract(seed * vec2(52.9829189, 63.7264));
    return (noise.x - noise.y) * (0.5 / 255.0);
}

void main() {
    vec3 x = texture(u_hdr, v_uv).rgb;
    if (u_bloom_strength > 0.0) x += texture(u_bloom, v_uv).rgb * u_bloom_strength;
    x *= exp2(clamp(u_exposure, -4.0, 4.0));
    vec2 q = v_uv * 2.0 - 1.0;
    x *= 1.0 - 0.08 * dot(q, q);
    vec3 mapped = u_tone_map == 0 ? agx(x) : aces(x);
    vec3 lo = 12.92 * mapped;
    vec3 hi = 1.055 * pow(mapped, vec3(1.0 / 2.4)) - 0.055;
    vec3 srgb = mix(hi, lo, lessThan(mapped, vec3(0.0031308)));
    frag_color = vec4(clamp(srgb + dither(gl_FragCoord.xy), 0.0, 1.0), 1.0);
}
"#;

const LUX_ACCUM_VERT: &str = r#"#version 330 core
out vec2 v_uv;
flat out int v_id;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_uv = pos * 0.5 + 0.5;
    v_id = gl_InstanceID;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const LUX_ACCUM_FRAG: &str = r#"#version 330 core
in vec2 v_uv;
flat in int v_id;
uniform sampler2D u_beam_data;
uniform sampler2D u_ies_lut;
uniform vec2 u_lux_center;
uniform float u_lux_half_extent;
uniform float u_floor_y;
out float frag_lux;

float profile_at_lut(float r, int beam_id) {
    float pos = clamp(r, 0.0, 1.0) * 63.0;
    int i0 = int(pos);
    int i1 = min(i0 + 1, 63);
    float t = pos - float(i0);
    return mix(texelFetch(u_ies_lut, ivec2(i0, beam_id), 0).r, texelFetch(u_ies_lut, ivec2(i1, beam_id), 0).r, t);
}

void main() {
    int id = v_id;
    vec4 t10 = texelFetch(u_beam_data, ivec2(10, id), 0);
    float pool_energy = t10.z;
    if (pool_energy <= 0.0005) discard;
    vec4 t0 = texelFetch(u_beam_data, ivec2(0, id), 0);
    vec4 t1 = texelFetch(u_beam_data, ivec2(1, id), 0);
    vec4 t2 = texelFetch(u_beam_data, ivec2(2, id), 0);
    vec4 t3 = texelFetch(u_beam_data, ivec2(3, id), 0);
    vec3 origin = t0.xyz;
    float bnear = t0.w;
    vec3 axis = t1.xyz;
    float slope = t1.w;
    vec3 right = t2.xyz;
    vec3 front = t3.xyz;
    float pool_len = t3.w;

    float ndotl = -axis.y;
    if (ndotl <= 0.01) discard;

    vec2 xz = u_lux_center + (v_uv - 0.5) * (2.0 * u_lux_half_extent);
    vec3 world = vec3(xz.x, u_floor_y, xz.y);
    vec3 delta = world - origin;
    float z = dot(delta, axis);
    if (z <= 0.14 || z > pool_len) discard;

    float r_cone = max(bnear + slope * z, 1e-4);
    float u = dot(delta, right);
    float v = dot(delta, front);
    float r_norm = sqrt(u * u + v * v) / r_cone;
    if (r_norm >= 1.0) discard;

    float radial = profile_at_lut(r_norm, id);
    float half_rad = clamp(atan(slope), 0.005, 1.54);
    float omega = max(6.2831853 * (1.0 - cos(half_rad)), 1e-4);
    float est_lumens = 12000.0 * pool_energy;
    float peak_cd = est_lumens / omega;
    float d2 = max(dot(delta, delta), 0.25);
    frag_lux = (peak_cd * radial * ndotl) / d2;
}
"#;
