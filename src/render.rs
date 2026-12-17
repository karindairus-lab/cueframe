use crate::model::*;
use crate::optics;
use crate::{client::Drawing, stage_tools::{Artwork, Content, Finish}};
use eframe::egui::{Color32, ColorImage};
use std::sync::{Arc, OnceLock};
pub mod gpu;
pub(crate) mod light;
use gpu::{GpuArtQuad, GpuFrameInput, GpuVertex};
use light::{prepare_gpu_beams, Beam, GpuBeam, GpuLaser, GpuSprite, LaserRay, LensGlow, Solid, SolidTlas, VolPuff};
use std::f32::consts::{PI, TAU};

pub const PREVIEW_WIDTH:[usize;4]=[850,1050,1440,2400];
pub fn preview_size(w:usize,h:usize,quality:usize)->(usize,usize){
    let width=w.min(PREVIEW_WIDTH[quality.min(3)]);
    (width,((h*width+w/2)/w.max(1)).max(1))
}

#[allow(dead_code)]
#[derive(Clone, Copy, Default)]
pub(crate) struct CpuSubTimings {
    pub led_art_ms: f64,
    pub fixtures_tess_ms: f64,
    pub raycast_shadow_ms: f64,
}

static CPU_SUB_TIMING_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static CPU_SUB_TIMING_LAST: std::cell::Cell<CpuSubTimings> = const {
        std::cell::Cell::new(CpuSubTimings {
            led_art_ms: 0.0,
            fixtures_tess_ms: 0.0,
            raycast_shadow_ms: 0.0,
        })
    };
}

#[allow(dead_code)]
pub(crate) fn set_cpu_sub_timing(enabled: bool) {
    CPU_SUB_TIMING_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

#[allow(dead_code)]
pub(crate) fn take_cpu_sub_timing() -> CpuSubTimings {
    CPU_SUB_TIMING_LAST.with(|c| c.replace(CpuSubTimings::default()))
}

#[derive(Clone, Copy, Debug)]
pub struct Camera { pub target: V, pub yaw: f32, pub pitch: f32, pub distance: f32, pub preset: usize }
impl Default for Camera {
    fn default() -> Self {
        let mut c = Self { target: v(0., 2.5, 0.), yaw: 0., pitch: 0., distance: 1., preset: 0 };
        c.eye_at(v(-6., 7., 16.));
        c
    }
}
impl Camera {
    pub fn audience(stage: &Stage) -> Self {
        let mut camera = Self::default();
        let distance = (stage.width * 0.97).max(stage.rig * 2.15).max(stage.depth * 0.8 + 4.);
        camera.target = v(0., stage.height + stage.rig * 0.38, 0.);
        camera.eye_at(v(0., stage.height + stage.rig * 0.24, distance));
        camera
    }
    pub fn eye(&self) -> V {
        let (s, c) = self.yaw.sin_cos();
        let (p, q) = self.pitch.sin_cos();
        self.target + v(s * q, p, c * q) * self.distance
    }
    pub fn eye_at(&mut self, eye: V) {
        let d = eye - self.target;
        self.distance = d.len();
        self.yaw = d.x.atan2(d.z);
        self.pitch = (d.y / self.distance).asin();
    }
    pub fn view(&mut self, preset: usize, s: &Stage) {
        let k = scale(s);
        self.target = v(0., if preset == 2 { 0. } else { 2.5 * (k * 0.7).max(1.) }, 0.);
        self.eye_at(match preset {
            1 => v(0., s.rig * 0.9, s.depth / 2. + 12. * k),
            2 => v(0., 22. * k, 0.01),
            3 => v(s.width / 2. + 12. * k, 5. * k, 2.),
            4 => v(0., s.rig * 0.85, -(s.depth / 2. + 10. * k)),
            _ => v(-9. * k, 9. * k, 14. * k),
        });
        self.preset = preset;
    }
    /// Smoothly damps camera towards `goal`. Returns `true` once snapped to target.
    pub fn step_toward(&mut self, goal: &Camera, dt: f32) -> bool {
        let t = 1.0 - (-12.0 * dt.clamp(0.0, 0.1)).exp();
        let dyaw = (goal.yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.target = self.target + (goal.target - self.target) * t;
        self.yaw += dyaw * t;
        self.pitch += (goal.pitch - self.pitch) * t;
        self.distance += (goal.distance - self.distance) * t;
        self.preset = goal.preset;
        if (self.target - goal.target).len() < 1e-3
            && dyaw.abs() < 1e-3
            && (self.pitch - goal.pitch).abs() < 1e-3
            && (self.distance - goal.distance).abs() < 1e-3
        {
            *self = *goal;
            true
        } else {
            false
        }
    }
    pub fn fit_growth(&mut self, old: &Stage, new: &Stage) {
        if scale(new) > scale(old) * 1.3 { self.view(0, new); }
    }
    pub fn orbit(&mut self, x: f32, y: f32) {
        self.yaw -= x * 0.008;
        self.pitch = (self.pitch + y * 0.008).clamp(PI * (0.5 - 0.495), PI * 0.4999);
        self.preset = 0;
    }
    pub fn pan(&mut self, x: f32, y: f32, height: f32) {
        let f = (self.target - self.eye()).unit();
        let right = f.cross(v(0., 1., 0.)).unit();
        let up = right.cross(f);
        let k = self.distance * 2. * (25f32.to_radians()).tan() / height.max(1.);
        self.target = self.target + right * (-x * k) + up * (y * k);
    }
    pub fn zoom(&mut self, delta: f32, s: &Stage) {
        self.distance = (self.distance * (-delta * 0.002).exp()).clamp(0.5, 80. * scale(s));
    }
    /// Frames the bounding box `[lo, hi]` cleanly in view for fixture inspection.
    pub fn focus_bounds(&mut self, lo: V, hi: V, s: &Stage) {
        let center = (lo + hi) * 0.5;
        let span = (hi - lo).len().max(0.8);
        self.target = center;
        self.distance = (span * 1.85).clamp(1.8, 36.0 * scale(s));
        self.preset = 0;
    }
}
fn scale(s: &Stage) -> f32 { 1f32.max(s.width / 14.).max(s.depth / 10.).max(s.rig / 7.) }

#[derive(Clone, Copy)]
pub struct Projection { eye: V, fwd: V, right: V, up: V, focal: f32, w: usize, h: usize, far: f32 }
#[derive(Clone, Copy)]
struct Point { x: f32, y: f32, z: f32 }
impl Projection {
    fn imag(s: &Finish, far: f32) -> Self {
        let [x, y, z] = s.imag_cam_pos;
        let eye = v(x, y, z);
        let [x, y, z] = s.imag_cam_target;
        let delta = v(x, y, z) - eye;
        let fwd = if delta.len() < 1e-5 { v(0., 0., -1.) } else { delta.unit() };
        let vertical = if fwd.y.abs() > 0.9999 { v(0., 0., -fwd.y.signum()) } else { v(0., 1., 0.) };
        let right = fwd.cross(vertical).unit();
        let (w, h) = (512, 288);
        let focal = h as f32 / (2. * (0.5 * s.imag_fov_deg).to_radians().tan());
        Self { eye, fwd, right, up: right.cross(fwd), focal, w, h, far }
    }

    pub fn new(c: &Camera, w: usize, h: usize, s: &Stage) -> Self {
        let eye = c.eye();
        let fwd = (c.target - eye).unit();
        let right = fwd.cross(v(0., 1., 0.)).unit();
        let up = right.cross(fwd);
        Self { eye, fwd, right, up, focal: h as f32 / (2. * 25f32.to_radians().tan()), w, h, far: 200. * scale(s) }
    }
    #[inline]
    fn project(&self, p: V) -> Option<Point> {
        let d = p - self.eye;
        let z = d.dot(self.fwd);
        if z <= 0.1 || z > self.far { return None; }
        let inv_z = self.focal / z;
        Some(Point {
            x: self.w as f32 * 0.5 + d.dot(self.right) * inv_z,
            y: self.h as f32 * 0.5 - d.dot(self.up) * inv_z,
            z,
        })
    }
    pub fn screen(&self, p: V) -> Option<[f32; 2]> {
        self.project(p).map(|s| [s.x / self.w as f32, s.y / self.h as f32])
    }
    #[inline]
    fn ray(&self, x: f32, y: f32) -> V {
        self.fwd + self.right * ((x - self.w as f32 * 0.5) / self.focal) + self.up * ((self.h as f32 * 0.5 - y) / self.focal)
    }
    pub fn plane(&self, x: f32, y: f32, height: f32) -> Option<V> {
        let r = self.ray(x * self.w as f32, y * self.h as f32);
        if r.y.abs() < 0.0001 { return None; }
        let t = (height - self.eye.y) / r.y;
        (t > 0.1 && t < self.far).then_some(self.eye + r * t)
    }
    pub fn aim_point(&self, x: f32, y: f32, stage: &Stage) -> Option<V> {
        if stage.platform {
            if let Some(p) = self.plane(x, y, stage.height) {
                if p.x.abs() <= stage.width * 0.5 && p.z.abs() <= stage.depth * 0.5 { return Some(p); }
            }
        }
        self.plane(x, y, 0.)
    }
}

struct Surface {
    pj: Projection,
    px: Vec<Color32>,
    depth: Vec<f32>,
    ids: Vec<u32>,
    drawing: Option<Drawing>,
    solids: Vec<Arc<Solid>>,
    solid_tlas: Option<Arc<SolidTlas>>,
    receiver: Option<Solid>,
    shadow_cache: light::ShadowCache,
    gpu_verts: Option<Vec<GpuVertex>>,
    gpu_arts: Option<Vec<GpuArtQuad>>,
    imag_camera: Option<Projection>,
    gpu_mat: f32,
    lens_flare: f32,
    pick_boxes: Vec<(u32, V, V)>,
}

#[inline]
fn shade(rgb: [u8; 3], k: f32) -> [u8; 3] {
    rgb.map(|a| (a as f32 * k).clamp(0., 255.) as u8)
}

#[inline]
fn directional_shade(col: [u8; 3], normal: V) -> [u8; 3] {
    let n = normal.unit();
    let key = n.dot(v(-0.42, 0.78, 0.46)).max(0.0);
    let rim = n.dot(v(0.55, 0.25, -0.78)).max(0.0);
    let hemi = 0.5 + 0.5 * n.y;
    let k = 0.42 + 0.32 * hemi + 0.42 * key + 0.14 * rim;
    shade(col, k)
}

fn fill_led_visual(buf: &mut Artwork, time: f32, accent: [u8; 3]) {
    let (width, height) = (128usize, 72usize);
    if buf.width != width || buf.height != height || buf.rgb.len() != width * height {
        buf.width = width;
        buf.height = height;
        buf.rgb.resize(width * height, [0; 3]);
    }
    let mut bars = [0.0f32; 128];
    let mut hues = [0.0f32; 128];
    for x in 0..width {
        let band = (x / 8) as f32;
        bars[x] = 0.44 + 0.24 * (time * 1.7 + band * 0.76).sin() + 0.13 * (time - band * 0.48).cos();
        hues[x] = 0.07 + time * 0.045 + (x as f32 / width as f32) * 0.26;
    }
    for y in 0..height {
        let v = 1. - y as f32 / height as f32;
        let lit_col = shade(accent, 0.76 + v * 0.24);
        let bg_scale = 0.53 + v * 0.23;
        let hue_off = (1. - v) * 0.08;
        let row = &mut buf.rgb[y * width..(y + 1) * width];
        for x in 0..width {
            row[x] = if x % 8 < 6 && v < bars[x] {
                lit_col
            } else {
                shade(hsv(hues[x] + hue_off), bg_scale)
            };
        }
    }
}

pub fn fill_led_visual_bytes_with_spectrum(
    rgb: &mut Vec<u8>,
    time: f32,
    accent: [u8; 3],
    spectrum: Option<&[f32; 16]>,
) -> (usize, usize) {
    let (width, height) = (128usize, 72usize);
    rgb.clear();
    rgb.reserve(width * height * 3);
    let mut bars = [0.0f32; 128];
    let mut hues = [0.0f32; 128];
    for x in 0..width {
        let band_idx = (x / 8).min(15);
        bars[x] = if let Some(spec) = spectrum {
            (0.08 + spec[band_idx].clamp(0.0, 1.0) * 0.88).clamp(0.05, 0.98)
        } else {
            let band = band_idx as f32;
            0.44 + 0.24 * (time * 1.7 + band * 0.76).sin() + 0.13 * (time - band * 0.48).cos()
        };
        hues[x] = 0.07 + time * 0.045 + (x as f32 / width as f32) * 0.26;
    }
    for y in 0..height {
        let v = 1. - y as f32 / height as f32;
        let lit_col = shade(accent, 0.76 + v * 0.24);
        let bg_scale = 0.53 + v * 0.23;
        let hue_off = (1. - v) * 0.08;
        for x in 0..width {
            let px = if x % 8 < 6 && v < bars[x] {
                lit_col
            } else {
                shade(hsv(hues[x] + hue_off), bg_scale)
            };
            rgb.extend_from_slice(&px);
        }
    }
    (width, height)
}

fn fill_led_visual_bytes(rgb: &mut Vec<u8>, time: f32, accent: [u8; 3]) -> (usize, usize) {
    fill_led_visual_bytes_with_spectrum(rgb, time, accent, None)
}

fn led_visual(time: f32, accent: [u8; 3]) -> Artwork {
    let mut art = Artwork::default();
    fill_led_visual(&mut art, time, accent);
    art
}

#[cfg(target_os = "macos")]
extern "C" {
    fn lumora_video_open(
        path: *const std::os::raw::c_char,
        max_w: i32,
        max_h: i32,
        out_w: *mut i32,
        out_h: *mut i32,
        out_duration: *mut f64,
    ) -> *mut std::ffi::c_void;
    fn lumora_video_sample(
        opaque: *mut std::ffi::c_void,
        time_s: f64,
        loop_flag: i32,
        out_gen: *mut u64,
    ) -> *const u8;
    fn lumora_video_close(opaque: *mut std::ffi::c_void);
    fn lumora_anim_image_load(
        path: *const std::os::raw::c_char,
        max_w: i32,
        max_h: i32,
        out_w: *mut i32,
        out_h: *mut i32,
        out_count: *mut i32,
    ) -> *mut std::ffi::c_void;
    fn lumora_anim_image_frame(
        opaque: *mut std::ffi::c_void,
        time_s: f64,
        loop_flag: i32,
        out_idx: *mut u64,
    ) -> *const u8;
    fn lumora_anim_image_free(opaque: *mut std::ffi::c_void);
    fn lumora_syphon_list_servers(
        refresh: i32,
        callback: extern "C" fn(*mut std::ffi::c_void, *const std::ffi::c_char),
        context: *mut std::ffi::c_void,
    );
    fn lumora_syphon_open(name: *const std::ffi::c_char) -> *mut std::ffi::c_void;
    fn lumora_syphon_sample_rgb(
        handle: *mut std::ffi::c_void, max_w: i32, max_h: i32,
        out_w: *mut i32, out_h: *mut i32, out_gen: *mut u64,
    ) -> *const u8;
    fn lumora_syphon_close(handle: *mut std::ffi::c_void);
}

#[cfg(target_os = "macos")]
pub fn syphon_servers(refresh: bool) -> Vec<String> {
    extern "C" fn collect(context: *mut std::ffi::c_void, name: *const std::ffi::c_char) {
        // The native directory calls back synchronously while the UTF-8 label is alive.
        unsafe {
            let names = &mut *context.cast::<Vec<String>>();
            names.push(std::ffi::CStr::from_ptr(name).to_string_lossy().into_owned());
        }
    }
    let mut names = Vec::<String>::new();
    unsafe { lumora_syphon_list_servers(refresh.into(), collect, std::ptr::from_mut(&mut names).cast()); }
    names.sort();
    names
}

#[allow(dead_code)]
enum MediaHandle {
    #[cfg(target_os = "macos")]
    Video(*mut std::ffi::c_void),
    #[cfg(target_os = "macos")]
    AnimImage(*mut std::ffi::c_void),
    #[cfg(target_os = "macos")]
    Syphon(*mut std::ffi::c_void),
    None,
}

pub(crate) struct MediaSlot {
    path: String,
    content: Content,
    handle: MediaHandle,
    pub last_gen: u64,
    pub rgb_bytes: Arc<Vec<u8>>,
    pub mirror_128x72: Vec<u8>,
    pub art: Artwork,
}

impl Drop for MediaSlot {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            match self.handle {
                MediaHandle::Video(ptr) if !ptr.is_null() => lumora_video_close(ptr),
                MediaHandle::AnimImage(ptr) if !ptr.is_null() => lumora_anim_image_free(ptr),
                MediaHandle::Syphon(ptr) if !ptr.is_null() => lumora_syphon_close(ptr),
                _ => {}
            }
        }
    }
}

#[derive(Default)]
pub struct MediaCache {
    slots: Vec<MediaSlot>,
}

fn downsample_rgb_128x72(src: &[u8], sw: usize, sh: usize, dst: &mut Vec<u8>) {
    dst.clear();
    if sw == 0 || sh == 0 || src.len() < sw * sh * 3 {
        dst.resize(128 * 72 * 3, 0);
        return;
    }
    dst.reserve(128 * 72 * 3);
    for y in 0..72 {
        let sy = (y * sh) / 72;
        for x in 0..128 {
            let sx = (x * sw) / 128;
            let idx = (sy * sw + sx) * 3;
            dst.extend_from_slice(&src[idx..idx + 3]);
        }
    }
}

fn is_anim_image_ext(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".gif") || lower.ends_with(".webp") || lower.ends_with(".apng") || lower.ends_with(".png")
}

impl MediaCache {
    pub(crate) fn retain_syphon_sources(&mut self, show: &Show) {
        self.slots.retain(|slot| slot.content != Content::Syphon || show.stage.objects.iter().any(|o| {
            o.surface.content == Content::Syphon && animated_screen(o) && o.surface.syphon_server.trim() == slot.path
        }));
    }

    pub(crate) fn sample(&mut self, source: &Finish, time: f32) -> Option<&MediaSlot> {
        let path = match source.content {
            Content::Video => source.video_path.as_str(),
            Content::Syphon if source.brightness > 0. => source.syphon_server.trim(),
            _ => return None,
        };
        if path.trim().is_empty() {
            return None;
        }
        let pos = if let Some(i) = self.slots.iter().position(|s| s.content == source.content && s.path == path) {
            i
        } else {
            if self.slots.len() >= 4 {
                self.slots.remove(0);
            }
            let slot = Self::open_slot(path, source.content)?;
            self.slots.push(slot);
            self.slots.len() - 1
        };
        let slot = &mut self.slots[pos];
        let t = f64::from(time.max(0.0) * source.video_speed.clamp(0.0, 8.0));
        let loop_flag = i32::from(source.video_loop);
        #[cfg(target_os = "macos")]
        unsafe {
            let mut gen = slot.last_gen;
            let ptr = match slot.handle {
                MediaHandle::Video(h) if !h.is_null() => lumora_video_sample(h, t, loop_flag, &mut gen),
                MediaHandle::AnimImage(h) if !h.is_null() => lumora_anim_image_frame(h, t, loop_flag, &mut gen),
                MediaHandle::Syphon(handle) => {
                    let (mut w, mut h) = (0, 0);
                    let ptr = lumora_syphon_sample_rgb(handle, 512, 288, &mut w, &mut h, &mut gen);
                    if !(1..=512).contains(&w) || !(1..=288).contains(&h) { return None; }
                    slot.art.width = w as usize;
                    slot.art.height = h as usize;
                    ptr
                }
                _ => std::ptr::null(),
            };
            if ptr.is_null() {
                return None;
            }
            if gen != slot.last_gen || slot.rgb_bytes.is_empty() {
                let len = slot.art.width * slot.art.height * 3;
                let slice = std::slice::from_raw_parts(ptr, len);
                slot.rgb_bytes = Arc::new(slice.to_vec());
                downsample_rgb_128x72(slice, slot.art.width, slot.art.height, &mut slot.mirror_128x72);
                slot.art.rgb.clear();
                slot.art.rgb.extend(slice.chunks_exact(3).map(|c| [c[0], c[1], c[2]]));
                slot.last_gen = gen;
            }
            return Some(slot);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (t, loop_flag, slot);
            None
        }
    }

    fn open_slot(path: &str, content: Content) -> Option<MediaSlot> {
        #[cfg(target_os = "macos")]
        {
            let cpath = std::ffi::CString::new(path).ok()?;
            let mut w = 0i32;
            let mut h = 0i32;
            let handle = if content == Content::Syphon {
                let handle = unsafe { lumora_syphon_open(cpath.as_ptr()) };
                if handle.is_null() { return None; }
                MediaHandle::Syphon(handle)
            } else if is_anim_image_ext(path) {
                let mut count = 0i32;
                let handle = unsafe { lumora_anim_image_load(cpath.as_ptr(), 512, 288, &mut w, &mut h, &mut count) };
                if handle.is_null() { return None; }
                MediaHandle::AnimImage(handle)
            } else {
                let mut dur = 0.0f64;
                let handle = unsafe { lumora_video_open(cpath.as_ptr(), 512, 288, &mut w, &mut h, &mut dur) };
                if handle.is_null() { return None; }
                MediaHandle::Video(handle)
            };
            let slot = MediaSlot {
                path: path.to_string(), content, handle,
                last_gen: u64::MAX,
                rgb_bytes: Arc::default(),
                mirror_128x72: Vec::new(),
                art: Artwork { width: w as usize, height: h as usize, ..Default::default() },
            };
            if content != Content::Syphon && (w <= 0 || h <= 0) {
                return None;
            }
            Some(slot)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, content);
            None
        }
    }
}

/// Projects each P1.2 `GeometryCell` world position onto active LED screen `(u, v)` and samples
/// a `128x72` RGB24 CPU buffer (used for both 3D cell rendering and DMX `CellLooks` pixel mapping).
pub fn pixel_map_cells_from_rgb(
    show: &Show,
    screen: &Object,
    mirror_128x72: &[u8],
    out: &mut CellLooks,
) {
    if mirror_128x72.len() < 128 * 72 * 3 || !matches!(screen.kind.as_str(), "LED wall" | "LED floor") {
        return;
    }
    let floor = screen.kind == "LED floor";
    let s = screen.size;
    for f in &show.fixtures {
        let Some(pf) = show.profiles.get(f.profile) else { continue };
        if show.is_pyro(f) || pf.is_effect() || pf.unverified {
            continue;
        }
        if screen.surface.content == Content::Syphon
            && !matches!(pf.kind.as_str(), "Pixel bar" | "LED bar") {
            continue;
        }
        let specs = pf.cells();
        if specs.is_empty() { continue; }
        let cells = out.entry(f.id).or_default();
        cells.resize(specs.len(), crate::model::CellState::default());
        for (idx, gc) in specs.iter().enumerate() {
            let local_cell = gc.local_pos.rotate(f.rot);
            let world = f.pos + local_cell;
            let rel = (world - screen.pos).unrotate(screen.rot);
            let u = (rel.x / s.x.max(0.01) + 0.5).clamp(0.0, 1.0);
            let v_coord = if floor {
                (0.5 + rel.z / s.z.max(0.01)).clamp(0.0, 1.0)
            } else {
                (0.5 - rel.y / s.y.max(0.01)).clamp(0.0, 1.0)
            };
            let px = ((u * 127.0).round() as usize).min(127);
            let py = ((v_coord * 71.0).round() as usize).min(71);
            let off = (py * 128 + px) * 3;
            let rgb = [
                (mirror_128x72[off] as f32 * screen.surface.brightness).round().clamp(0.0, 255.0) as u8,
                (mirror_128x72[off + 1] as f32 * screen.surface.brightness).round().clamp(0.0, 255.0) as u8,
                (mirror_128x72[off + 2] as f32 * screen.surface.brightness).round().clamp(0.0, 255.0) as u8,
            ];
            cells[idx].dim = 1.0;
            cells[idx].rgb = rgb;
        }
    }
}

#[allow(dead_code)]
pub fn sample_active_led_visual(
    show: &Show,
    time: f32,
    playhead: Option<f32>,
    spectrum: Option<&[f32; 16]>,
    media: &mut MediaCache,
    analyzer: &mut crate::visual_sync::VisualAnalyzer,
    mut out_cells: Option<&mut CellLooks>,
) -> crate::visual_sync::VisualFrameFeatures {
    let Some(screen) = show.stage.objects.iter().filter(|o| {
        matches!(o.kind.as_str(), "LED wall" | "LED floor")
            && matches!(
                o.surface.content,
                Content::Animated | Content::Video | Content::Image | Content::Syphon
            )
            && (o.surface.content == Content::Syphon || o.surface.brightness > 0.)
    }).min_by_key(|o| (o.surface.content != Content::Syphon, o.surface.brightness <= 0.)) else {
        return crate::visual_sync::VisualFrameFeatures::default();
    };

    let sample_time = if screen.surface.video_sync_playhead {
        playhead.unwrap_or(time).max(0.0)
    } else {
        time
    };

    if matches!(screen.surface.content, Content::Video | Content::Syphon) {
        if let Some(slot) = media.sample(&screen.surface, sample_time) {
            let feat = analyzer.analyze_rgb(&slot.mirror_128x72, 128, 72, 1.0 / 30.0);
            if let Some(cells) = out_cells.as_deref_mut() {
                pixel_map_cells_from_rgb(show, screen, &slot.mirror_128x72, cells);
            }
            return feat;
        }
        if screen.surface.content == Content::Syphon {
            static BLACK: [u8; 128 * 72 * 3] = [0; 128 * 72 * 3];
            if let Some(cells) = out_cells.as_deref_mut() {
                pixel_map_cells_from_rgb(show, screen, &BLACK, cells);
            }
            return crate::visual_sync::VisualFrameFeatures::default();
        }
    }

    if screen.surface.content == Content::Image {
        if let Some(art) = &screen.surface.artwork {
            if art.width > 0 && art.height > 0 && !art.rgb.is_empty() {
                let mut bytes = Vec::with_capacity(128 * 72 * 3);
                for y in 0..72 {
                    let sy = (y * art.height) / 72;
                    for x in 0..128 {
                        let sx = (x * art.width) / 128;
                        let px = art.rgb[sy * art.width + sx];
                        bytes.extend_from_slice(&px);
                    }
                }
                let feat = analyzer.analyze_rgb(&bytes, 128, 72, 1.0 / 30.0);
                if let Some(cells) = out_cells.as_deref_mut() {
                    pixel_map_cells_from_rgb(show, screen, &bytes, cells);
                }
                return feat;
            }
        }
    }

    let mut bytes = Vec::with_capacity(128 * 72 * 3);
    fill_led_visual_bytes_with_spectrum(&mut bytes, sample_time, screen.color, spectrum);
    let feat = analyzer.analyze_rgb(&bytes, 128, 72, 1.0 / 30.0);
    if let Some(cells) = out_cells {
        pixel_map_cells_from_rgb(show, screen, &bytes, cells);
    }
    feat
}

pub fn sample_video_pixel_map(show: &Show, time: f32, media: &mut MediaCache, out: &mut CellLooks) {
    // Keep dimmed live sources mapped to black instead of flashing the underlying cue.
    let Some(screen) = show.stage.objects.iter().filter(|o| {
        animated_screen(o) && o.surface.content != Content::Imag
            && (o.surface.content == Content::Syphon || o.surface.brightness > 0.)
    }).min_by_key(|o| (o.surface.content != Content::Syphon, o.surface.brightness <= 0.)) else { return; };
    if let Some(slot) = media.sample(&screen.surface, time) {
        pixel_map_cells_from_rgb(show, screen, &slot.mirror_128x72, out);
        return;
    }
    if screen.surface.content == Content::Syphon {
        // A missing live source must never substitute the animated demo on real cells.
        static BLACK: [u8; 128 * 72 * 3] = [0; 128 * 72 * 3];
        pixel_map_cells_from_rgb(show, screen, &BLACK, out);
        return;
    }
    let mut bytes = Vec::with_capacity(128 * 72 * 3);
    fill_led_visual_bytes(&mut bytes, time, screen.color);
    pixel_map_cells_from_rgb(show, screen, &bytes, out);
}

impl Surface {
    fn new_gpu_collector(pj: Projection) -> Self {
        Self {
            pj,
            px: Vec::new(),
            depth: Vec::new(),
            ids: Vec::new(),
            drawing: None,
            solids: Vec::new(),
            solid_tlas: None,
            receiver: None,
            shadow_cache: Default::default(),
            gpu_verts: Some(Vec::with_capacity(4096)),
            gpu_arts: Some(Vec::new()),
            imag_camera: None,
            gpu_mat: 0.0,
            lens_flare: 0.65,
            pick_boxes: Vec::new(),
        }
    }

    #[inline]
    fn surface_shade(&self, col: [u8; 3], normal: V) -> [u8; 3] {
        if self.gpu_verts.is_some() { col } else { directional_shade(col, normal) }
    }

    #[inline]
    fn push_gpu_tri(&mut self, a: V, b: V, c: V, col: [u8; 3]) {
        if let Some(verts) = &mut self.gpu_verts {
            // Small bevels and screws can be below V::unit's length floor.
            let n = (b - a).cross(c - a);
            let area = n.len();
            if !area.is_finite() || area <= 0. { return; }
            let n = n * area.recip();
            let normal = [n.x, n.y, n.z];
            let color = [col[0] as f32 / 255., col[1] as f32 / 255., col[2] as f32 / 255.];
            let mat = self.gpu_mat;
            verts.push(GpuVertex { pos: [a.x, a.y, a.z], normal, color, mat });
            verts.push(GpuVertex { pos: [b.x, b.y, b.z], normal, color, mat });
            verts.push(GpuVertex { pos: [c.x, c.y, c.z], normal, color, mat });
        }
    }

    #[inline]
    fn push_gpu_tri_smooth(&mut self, a: V, b: V, c: V, na: V, nb: V, nc: V, col: [u8; 3]) {
        if let Some(verts) = &mut self.gpu_verts {
            let color = [col[0] as f32 / 255., col[1] as f32 / 255., col[2] as f32 / 255.];
            let mat = self.gpu_mat;
            verts.push(GpuVertex { pos: [a.x, a.y, a.z], normal: [na.x, na.y, na.z], color, mat });
            verts.push(GpuVertex { pos: [b.x, b.y, b.z], normal: [nb.x, nb.y, nb.z], color, mat });
            verts.push(GpuVertex { pos: [c.x, c.y, c.z], normal: [nc.x, nc.y, nc.z], color, mat });
        }
    }

    fn new(pj: Projection, grid: bool) -> Self {
        let n = pj.w * pj.h;
        let mut s = Self {
            pj,
            px: vec![Color32::BLACK; n],
            depth: vec![pj.far; n],
            ids: vec![0; n],
            drawing: None,
            solids: vec![],
            solid_tlas: None,
            receiver: None,
            shadow_cache: Default::default(),
            gpu_verts: None,
            gpu_arts: None,
            imag_camera: None,
            gpu_mat: 0.0,
            lens_flare: 0.65,
            pick_boxes: Vec::new(),
        };
        let render_rows = |y_start: usize, px_slice: &mut [Color32], depth_slice: &mut [f32]| {
            let rows = px_slice.len() / pj.w;
            for local_y in 0..rows {
                let y = y_start + local_y;
                let ray = pj.ray(0.5, y as f32 + 0.5);
                let px_row = &mut px_slice[local_y * pj.w..(local_y + 1) * pj.w];
                let d_row = &mut depth_slice[local_y * pj.w..(local_y + 1) * pj.w];
                // Orbit has no roll, so the ground depth and fog are constant across a scanline.
                let t = -pj.eye.y / ray.y;
                if !(t > 0.1 && t < pj.far) {
                    let sky = (y as f32 / pj.h as f32 * 5.) as u8;
                    px_row.fill(Color32::from_rgb(8 + sky, 10 + sky, 17 + sky));
                    continue;
                }
                d_row.fill(t);
                let fade = (-t / 44.).exp();
                if !grid {
                    let b = (7. + 12. * fade) as u8;
                    px_row.fill(Color32::from_rgb(b, b + 2, b + 8));
                    continue;
                }
                let first = pj.eye + ray * t;
                let step = pj.right * (t / pj.focal);
                let edge = (0.018 + t / pj.focal * 0.5).max(0.02);
                let inv_major = 1.0 / (edge * 1.5);
                let inv_minor = 1.0 / edge;
                let mut px_x = first.x;
                let mut px_z = first.z;
                for pixel in px_row.iter_mut() {
                    let line = |val: f32| (val - val.round()).abs();
                    let major = line(px_x * 0.2).min(line(px_z * 0.2)) * 5.;
                    let minor = line(px_x).min(line(px_z));
                    let l = (1. - major * inv_major).clamp(0., 1.) * 23. + (1. - minor * inv_minor).clamp(0., 1.) * 10.;
                    let b = (7. + (12. + l) * fade) as u8;
                    *pixel = Color32::from_rgb(b, b + 2, b + 8);
                    px_x += step.x;
                    px_z += step.z;
                }
            }
        };
        if grid && pj.w * pj.h >= 120_000 {
            static CORES: OnceLock<usize> = OnceLock::new();
            let threads = *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)));
            if threads > 1 {
                let band = pj.h.div_ceil(threads);
                std::thread::scope(|scope| {
                    let mut px_chunks = s.px.chunks_mut(band * pj.w).enumerate();
                    let mut d_chunks = s.depth.chunks_mut(band * pj.w);
                    let (_, first_px) = px_chunks.next().unwrap();
                    let first_d = d_chunks.next().unwrap();
                    for ((i, px_part), d_part) in px_chunks.zip(d_chunks) {
                        let work = &render_rows;
                        scope.spawn(move || work(i * band, px_part, d_part));
                    }
                    render_rows(0, first_px, first_d);
                });
                return s;
            }
        }
        render_rows(0, &mut s.px, &mut s.depth);
        s
    }

    #[inline]
    fn tri(&mut self, a: V, b: V, c: V, col: [u8; 3], id: u32) {
        if let Some(solid) = &mut self.receiver { solid.push(a, b, c); }
        if let Some(drawing) = &mut self.drawing { drawing.face(a, b, c, col); return; }
        if self.gpu_verts.is_some() { self.push_gpu_tri(a, b, c, col); return; }
        self.raster_tri(a, b, c, col, id);
    }

    #[inline]
    fn tri_culled(&mut self, a: V, b: V, c: V, col: [u8; 3], id: u32) {
        if let Some(solid) = &mut self.receiver { solid.push(a, b, c); }
        if let Some(drawing) = &mut self.drawing { drawing.face(a, b, c, col); return; }
        if self.gpu_verts.is_some() { self.push_gpu_tri(a, b, c, col); return; }
        let n = (b - a).cross(c - a);
        if (a - self.pj.eye).dot(n) >= 0.0 { return; }
        self.raster_tri(a, b, c, col, id);
    }

    #[inline]
    fn raster_tri(&mut self, a: V, b: V, c: V, col: [u8; 3], id: u32) {
        let z = [a, b, c].map(|pt| (pt - self.pj.eye).dot(self.pj.fwd));
        if z.iter().any(|d| *d <= 0.1) {
            if z.iter().all(|d| *d <= 0.1) { return; }
            let mut poly = [a; 4];
            let mut n = 0;
            let points = [a, b, c];
            for i in 0..3 {
                let j = (i + 1) % 3;
                if z[i] > 0.1 { poly[n] = points[i]; n += 1; }
                if (z[i] > 0.1) != (z[j] > 0.1) {
                    let t = (0.101 - z[i]) / (z[j] - z[i]);
                    poly[n] = points[i] + (points[j] - points[i]) * t.clamp(0., 1.);
                    n += 1;
                }
            }
            for i in 1..n - 1 { self.projected_triangle(poly[0], poly[i], poly[i + 1], col, id); }
        } else {
            self.projected_triangle(a, b, c, col, id);
        }
    }

    fn projected_triangle(&mut self, a: V, b: V, c: V, col: [u8; 3], id: u32) {
        let (Some(a), Some(b), Some(c)) = (self.pj.project(a), self.pj.project(b), self.pj.project(c)) else { return };
        let ab = (b.x - a.x, b.y - a.y);
        let ac = (c.x - a.x, c.y - a.y);
        let area = ab.0 * ac.1 - ab.1 * ac.0;
        if area.abs() < 0.001 { return; }
        let y0 = (a.y.min(b.y).min(c.y) - 0.5).ceil().clamp(0., self.pj.h as f32) as usize;
        let y1 = (a.y.max(b.y).max(c.y) - 0.5).ceil().clamp(0., self.pj.h as f32) as usize;
        if y0 >= y1 { return; }
        let (za, zb, zc) = (1. / a.z, 1. / b.z, 1. / c.z);
        let inv_area = 1.0 / area;
        let grad_x = ((zb - za) * ac.1 - (zc - za) * ab.1) * inv_area;
        let grad_y = ((zc - za) * ab.0 - (zb - za) * ac.0) * inv_area;
        let edges = [(a, b), (b, c), (c, a)].map(|(p, q)| {
            let (p, q) = if p.y < q.y { (p, q) } else { (q, p) };
            (p, q.y, if p.y < q.y { (q.x - p.x) / (q.y - p.y) } else { 0. })
        });
        let color = Color32::from_rgb(col[0], col[1], col[2]);
        let w = self.pj.w;
        for y in y0..y1 {
            let yy = y as f32 + 0.5;
            let mut left = f32::INFINITY;
            let mut right = f32::NEG_INFINITY;
            for (p, bottom, slope) in edges {
                if yy >= p.y && yy < bottom {
                    let x = p.x + (yy - p.y) * slope;
                    left = left.min(x);
                    right = right.max(x);
                }
            }
            let x0 = (left - 0.5).ceil().clamp(0., w as f32) as usize;
            let x1 = (right - 0.5).ceil().clamp(0., w as f32) as usize;
            if x0 >= x1 { continue; }
            let mut inv_z = za + grad_x * (x0 as f32 + 0.5 - a.x) + grad_y * (yy - a.y);
            let row_off = y * w;
            for x in x0..x1 {
                let i = row_off + x;
                if inv_z > 0.0 && inv_z * self.depth[i] > 1.0 {
                    self.depth[i] = 1.0 / inv_z;
                    self.px[i] = color;
                    self.ids[i] = id;
                }
                inv_z += grad_x;
            }
        }
    }

    #[inline]
    fn quad(&mut self, p: [V; 4], col: [u8; 3], id: u32) {
        self.tri(p[0], p[1], p[2], col, id);
        self.tri(p[0], p[2], p[3], col, id);
    }

    #[inline]
    fn quad_culled(&mut self, p: [V; 4], col: [u8; 3], id: u32) {
        if let Some(solid) = &mut self.receiver {
            solid.push(p[0], p[1], p[2]);
            solid.push(p[0], p[2], p[3]);
        }
        if let Some(drawing) = &mut self.drawing {
            drawing.face(p[0], p[1], p[2], col);
            drawing.face(p[0], p[2], p[3], col);
            return;
        }
        if self.gpu_verts.is_some() {
            self.push_gpu_tri(p[0], p[1], p[2], col);
            self.push_gpu_tri(p[0], p[2], p[3], col);
            return;
        }
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        if (p[0] - self.pj.eye).dot(n) >= 0.0 { return; }
        self.raster_tri(p[0], p[1], p[2], col, id);
        self.raster_tri(p[0], p[2], p[3], col, id);
    }

    #[inline]
    fn rod(&mut self, a: V, b: V, r: f32, col: [u8; 3], id: u32) {
        self.rod_depth(a, b, r, col, id, true);
    }

    fn rod_depth(&mut self, a: V, b: V, r: f32, col: [u8; 3], id: u32, write_depth: bool) {
        if let Some(drawing) = &mut self.drawing { drawing.rod(a, b, r, col); return; }
        if self.gpu_verts.is_some() {
            if !write_depth { return; }
            let rad = r.max(0.008);
            let axis = (b - a).unit();
            let u = axis.cross(if axis.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
            let w = axis.cross(u);
            let ring = |i: usize| { let t = i as f32 * TAU / 6.; u * t.cos() + w * t.sin() };
            let mut n0 = ring(0);
            for i in 0..6 {
                let n1 = ring(i + 1);
                let (p0, p1, p2, p3) = (a + n0 * rad, a + n1 * rad, b + n1 * rad, b + n0 * rad);
                self.push_gpu_tri_smooth(p0, p1, p2, n0, n1, n1, col);
                self.push_gpu_tri_smooth(p0, p2, p3, n0, n1, n0, col);
                n0 = n1;
            }
            return;
        }
        let za = (a - self.pj.eye).dot(self.pj.fwd);
        let zb = (b - self.pj.eye).dot(self.pj.fwd);
        const NEAR: f32 = 0.101;
        if za <= NEAR && zb <= NEAR { return; }
        let a = if za <= NEAR { a + (b - a) * ((NEAR - za) / (zb - za)).clamp(0., 1.) } else { a };
        let b = if zb <= NEAR { b + (a - b) * ((NEAR - zb) / (za - zb)).clamp(0., 1.) } else { b };
        let (Some(pa), Some(pb)) = (self.pj.project(a), self.pj.project(b)) else { return };
        let ra = (r * self.pj.focal / pa.z).clamp(0.53, 18.);
        let rb = (r * self.pj.focal / pb.z).clamp(0.53, 18.);
        let max_r = ra.max(rb) + 0.35;
        let x0 = (pa.x.min(pb.x) - max_r).floor().clamp(0., self.pj.w as f32) as usize;
        let x1 = (pa.x.max(pb.x) + max_r + 1.).ceil().clamp(0., self.pj.w as f32) as usize;
        let y0 = (pa.y.min(pb.y) - max_r).floor().clamp(0., self.pj.h as f32) as usize;
        let y1 = (pa.y.max(pb.y) + max_r + 1.).ceil().clamp(0., self.pj.h as f32) as usize;
        if x0 >= x1 || y0 >= y1 { return; }
        let dx = pb.x - pa.x;
        let dy = pb.y - pa.y;
        let len2 = dx * dx + dy * dy;
        let inv_len2 = if len2 > 1e-6 { 1.0 / len2 } else { 0.0 };
        let inv_za = 1.0 / pa.z;
        let inv_zb = 1.0 / pb.z;
        let bias = if write_depth { 0.014 } else { 0.025 };
        let w = self.pj.w;
        for yy in y0..y1 {
            let py = yy as f32 + 0.5 - pa.y;
            let row_off = yy * w;
            for xx in x0..x1 {
                let px = xx as f32 + 0.5 - pa.x;
                let t = ((px * dx + py * dy) * inv_len2).clamp(0., 1.);
                let ex = px - dx * t;
                let ey = py - dy * t;
                let d2 = ex * ex + ey * ey;
                let limit = ra + (rb - ra) * t + 0.28;
                if d2 > limit * limit { continue; }
                let z = 1.0 / (inv_za + (inv_zb - inv_za) * t);
                let i = row_off + xx;
                if z - bias < self.depth[i] {
                    if write_depth {
                        self.depth[i] = self.depth[i].min(z);
                        self.ids[i] = id;
                    }
                    let alpha = (limit - d2.sqrt()).min(1.);
                    let old = self.px[i].to_array();
                    self.px[i] = Color32::from_rgb(
                        (old[0] as f32 + (col[0] as f32 - old[0] as f32) * alpha) as u8,
                        (old[1] as f32 + (col[1] as f32 - old[1] as f32) * alpha) as u8,
                        (old[2] as f32 + (col[2] as f32 - old[2] as f32) * alpha) as u8,
                    );
                }
            }
        }
    }

    fn box3(&mut self, p: V, size: V, r: V, col: [u8; 3], id: u32) {
        let pts: [V; 8] = std::array::from_fn(|i| {
            p + v(
                if i & 1 == 0 { -size.x } else { size.x },
                if i & 2 == 0 { -size.y } else { size.y },
                if i & 4 == 0 { -size.z } else { size.z },
            ).rotate(r) * 0.5
        });
        for idx in [[0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6], [0, 4, 6, 2], [1, 3, 7, 5]] {
            let n = (pts[idx[1]] - pts[idx[0]]).cross(pts[idx[2]] - pts[idx[0]]);
            self.quad_culled(idx.map(|i| pts[i]), self.surface_shade(col, n), id);
        }
    }

    fn tube(&mut self, a: V, b: V, ra: f32, rb: f32, color: [u8; 3], cap: [u8; 3], id: u32, n: usize) {
        let len = (b - a).len().max(1e-4);
        let axis = (b - a) * (1.0 / len);
        let slope = (ra - rb) / len;
        let u = axis.cross(if axis.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
        let w = axis.cross(u);
        let ring = |i: usize| { let t = i as f32 * TAU / n as f32; u * t.cos() + w * t.sin() };
        let cap_col = self.surface_shade(cap, axis);
        let bot_col = self.surface_shade(color, axis * (-1.0));
        let mut n0 = ring(0);
        for i in 0..n {
            let n1 = ring(i + 1);
            if self.gpu_verts.is_some() {
                let sn0 = (n0 + axis * slope).unit();
                let sn1 = (n1 + axis * slope).unit();
                let (p0, p1, p2, p3) = (a + n0 * ra, a + n1 * ra, b + n1 * rb, b + n0 * rb);
                self.push_gpu_tri_smooth(p0, p1, p2, sn0, sn1, sn1, color);
                self.push_gpu_tri_smooth(p0, p2, p3, sn0, sn1, sn0, color);
            } else {
                let side_col = self.surface_shade(color, n0 + n1);
                self.quad_culled([a + n0 * ra, a + n1 * ra, b + n1 * rb, b + n0 * rb], side_col, id);
            }
            self.tri_culled(b, b + n0 * rb, b + n1 * rb, cap_col, id);
            self.tri_culled(a, a + n1 * ra, a + n0 * ra, bot_col, id);
            n0 = n1;
        }
    }

    fn tube_open(&mut self, a: V, b: V, ra: f32, rb: f32, color: [u8; 3], id: u32, n: usize) {
        let len = (b - a).len().max(1e-4);
        let axis = (b - a) * (1.0 / len);
        let slope = (ra - rb) / len;
        let u = axis.cross(if axis.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
        let w = axis.cross(u);
        let ring = |i: usize| { let t = i as f32 * TAU / n as f32; u * t.cos() + w * t.sin() };
        let mut n0 = ring(0);
        for i in 0..n {
            let n1 = ring(i + 1);
            if self.gpu_verts.is_some() {
                let sn0 = (n0 + axis * slope).unit();
                let sn1 = (n1 + axis * slope).unit();
                let (p0, p1, p2, p3) = (a + n0 * ra, a + n1 * ra, b + n1 * rb, b + n0 * rb);
                self.push_gpu_tri_smooth(p0, p1, p2, sn0, sn1, sn1, color);
                self.push_gpu_tri_smooth(p0, p2, p3, sn0, sn1, sn0, color);
            } else {
                let side_col = self.surface_shade(color, n0 + n1);
                self.quad_culled([a + n0 * ra, a + n1 * ra, b + n1 * rb, b + n0 * rb], side_col, id);
            }
            n0 = n1;
        }
    }

    fn disc_face(&mut self, c: V, dir: V, radius: f32, col: [u8; 3], id: u32, n: usize) {
        let u = dir.cross(if dir.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
        let w = dir.cross(u);
        let ring = |i: usize| { let t = i as f32 * TAU / n as f32; (u * t.cos() + w * t.sin()) * radius };
        let mut r0 = ring(0);
        for i in 0..n {
            let r1 = ring(i + 1);
            self.tri_culled(c, c + r0, c + r1, col, id);
            r0 = r1;
        }
    }

    fn truss(&mut self, a: V, b: V, section: f32, rails: usize, col: [u8; 3], id: u32) {
        let prev_mat = self.gpu_mat;
        if self.gpu_verts.is_some() { self.gpu_mat = 0.4; }
        let axis = (b - a).unit();
        let u = axis.cross(if axis.y.abs() > 0.9 { v(0., 0., 1.) } else { v(0., 1., 0.) }).unit() * section * 0.5;
        let w = axis.cross(u);
        let corners = match rails {
            2 => vec![u, u * -1.],
            3 => vec![u - w, (u + w) * -1., w],
            _ => vec![u + w, u - w, (u + w) * -1., w - u],
        };
        let n = corners.len();
        let chord_r = if (section - 0.22).abs() < 0.001 { 0.0175 } else { (section * 0.082).clamp(0.025, 0.065) };
        let brace_r = (section * 0.046).clamp(0.014, 0.036);
        let cells = ((b - a).len() / (section * 1.65)).ceil().clamp(1., 60.) as usize;
        for k in 0..n {
            self.rod(a + corners[k], b + corners[k], chord_r, col, id);
            if n == 2 && k == 1 { break; }
            for j in 0..cells {
                let s = j as f32 / cells as f32;
                let t = (j + 1) as f32 / cells as f32;
                let (m, n_idx) = if j % 2 == 0 { (k, (k + 1) % n) } else { ((k + 1) % n, k) };
                self.rod(a + (b - a) * s + corners[m], a + (b - a) * t + corners[n_idx], brace_r, shade(col, 0.85), id);
            }
        }
        if n >= 3 {
            let end_col = shade(col, 0.9);
            for k in 0..n {
                let next = (k + 1) % n;
                self.rod(a + corners[k], a + corners[next], brace_r, end_col, id);
                self.rod(b + corners[k], b + corners[next], brace_r, end_col, id);
            }
        }
        if let Some(solid) = &mut self.receiver {
            let c0 = u + w;
            let c1 = u - w;
            let c2 = (u + w) * -1.;
            let c3 = w - u;
            let ring_a = [a + c0, a + c1, a + c2, a + c3];
            let ring_b = [b + c0, b + c1, b + c2, b + c3];
            for k in 0..4 {
                let next = (k + 1) % 4;
                solid.push(ring_a[k], ring_a[next], ring_b[next]);
                solid.push(ring_a[k], ring_b[next], ring_b[k]);
            }
        }
        self.gpu_mat = prev_mat;
    }

    fn art(&mut self, origin: V, right: V, down: V, img: &Artwork, brightness: f32, id: u32) {
        self.art_shaped(origin, right, down, img, brightness, id, crate::stage_tools::LedShape::Rectangle);
    }

    fn art_shaped(&mut self, origin: V, right: V, down: V, img: &Artwork, brightness: f32, id: u32, shape: crate::stage_tools::LedShape) {
        if let Some(d) = &mut self.drawing { d.art_shaped(origin, right, down, img, brightness, shape); return; }
        if let Some(arts) = &mut self.gpu_arts {
            let mut rgb = Vec::with_capacity(img.rgb.len() * 3);
            for p in &img.rgb { rgb.extend_from_slice(p); }
            arts.push(GpuArtQuad { origin, right, down, brightness, width: img.width, height: img.height, rgb: Arc::new(rgb), shape, imag: false });
            return;
        }
        let pj = self.pj;
        let normal = right.cross(down).unit();
        let nr = (origin - pj.eye).dot(normal);
        let du = right * (1. / right.dot(right).max(0.000001));
        let dv = down * (1. / down.dot(down).max(0.000001));
        let corners = [origin, origin + right, origin + down, origin + right + down].map(|q| pj.project(q));
        let (mut x0, mut x1, mut y0, mut y1) = (0, pj.w, 0, pj.h);
        if corners.iter().all(Option::is_some) {
            let pts = corners.map(Option::unwrap);
            x0 = pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min).floor().max(0.) as usize;
            x1 = pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max).ceil().clamp(0., pj.w as f32) as usize;
            y0 = pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min).floor().max(0.) as usize;
            y1 = pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max).ceil().clamp(0., pj.h as f32) as usize;
        }
        if x0 >= x1 || y0 >= y1 { return; }
        let dx = pj.right * (1. / pj.focal);
        let dn_dx = dx.dot(normal);
        let du_dx = dx.dot(du);
        let dv_dx = dx.dot(dv);
        let eye_off = pj.eye - origin;
        let eo_u = eye_off.dot(du);
        let eo_v = eye_off.dot(dv);
        for y in y0..y1 {
            let first = pj.ray(x0 as f32 + 0.5, y as f32 + 0.5);
            let mut rn = first.dot(normal);
            let mut ru = first.dot(du);
            let mut rv = first.dot(dv);
            let row_off = y * pj.w;
            for x in x0..x1 {
                let t = nr / rn;
                let at = row_off + x;
                if t > 0.1 && t < self.depth[at] + 0.001 {
                    let u = eo_u + ru * t;
                    let w = eo_v + rv * t;
                    if (0.0..=1.).contains(&u) && (0.0..=1.).contains(&w) && shape.contains_uv(u, w) {
                        self.depth[at] = t;
                        self.ids[at] = id;
                        let [r, g, b] = shade(img.at(u, w), brightness);
                        self.px[at] = Color32::from_rgb(r, g, b);
                    }
                }
                rn += dn_dx;
                ru += du_dx;
                rv += dv_dx;
            }
        }
    }

    fn object(&mut self, o: &Object, time: f32, led_buf: Option<&mut Artwork>) {
        let (p, s, r, c, id) = (o.pos, o.size, o.rot, o.color, o.id);
        let tr = |q: V| p + q.rotate(r);
        match o.kind.as_str() {
            "Truss" | "Tower" => {
                let axis = if o.kind == "Tower" { v(0., s.y * 0.5, 0.) } else { v(s.x * 0.5, 0., 0.) };
                self.truss(tr(axis * -1.), tr(axis), if o.kind == "Tower" { s.x } else { s.y }, o.surface.rails, c, id);
            }
            "Truss ring" => {
                let segs = if self.drawing.is_some() { 32 } else { 20 };
                for i in 0..segs {
                    let pt = |j| {
                        let a = TAU * j as f32 / segs as f32;
                        tr(v(s.x * a.cos() * 0.5, 0., s.z * a.sin() * 0.5))
                    };
                    self.truss(pt(i), pt(i + 1), s.y, o.surface.rails, c, id);
                }
            }
            "Floor plan" => {
                let start = tr(v(-s.x / 2., s.y / 2., -s.z / 2.));
                if let Some(art) = &o.surface.artwork {
                    self.art(start, v(s.x, 0., 0.).rotate(r), v(0., 0., s.z).rotate(r), art, o.surface.brightness, id);
                } else {
                    self.box3(p, s, r, c, id);
                }
            }
            "LED wall" | "LED floor" => {
                let floor = o.kind == "LED floor";
                let shape = o.surface.led_shape;
                if shape.is_rectangle() {
                    self.box3(p, s, r, [23, 21, 41], id);
                    let pt = |x: f32, y: f32| if floor { tr(v(x * s.x, s.y / 2. + 0.005, -y * s.z)) } else { tr(v(x * s.x, y * s.y, s.z / 2. + 0.025)) };
                    let top_left = pt(-0.495, 0.495);
                    let right = pt(0.495, 0.495) - top_left;
                    let down = pt(-0.495, -0.495) - top_left;
                    match o.surface.content {
                        Content::Off | Content::Imag | Content::Syphon => return,
                        Content::Solid => {
                            if self.gpu_verts.is_some() { self.gpu_mat = 1.0; }
                            self.quad([top_left, top_left + right, top_left + right + down, top_left + down], shade(c, o.surface.brightness), id);
                            self.gpu_mat = 0.0;
                        }
                        Content::Image => if let Some(art) = &o.surface.artwork { self.art(top_left, right, down, art, o.surface.brightness, id); },
                        Content::Video | Content::Animated => {
                            if let Some(buf) = led_buf {
                                fill_led_visual(buf, time, c);
                                self.art(top_left, right, down, buf, o.surface.brightness, id);
                            } else {
                                self.art(top_left, right, down, &led_visual(time, c), o.surface.brightness, id);
                            }
                        }
                    }
                    if let Some(grid) = o.surface.led {
                        let seam = shade(c, 0.12 * o.surface.brightness);
                        for col in 1..grid.cols {
                            let edge = top_left + right * (f32::from(col) / f32::from(grid.cols));
                            self.rod(edge, edge + down, 0.004, seam, id);
                        }
                        for row in 1..grid.rows {
                            let edge = top_left + down * (f32::from(row) / f32::from(grid.rows));
                            self.rod(edge, edge + right, 0.004, seam, id);
                        }
                    }
                } else {
                    let chassis = [23, 21, 41];
                    let thick = if floor { s.y } else { s.z };
                    let z_back = -thick * 0.5;
                    let z_front = thick * 0.5;
                    let z_face = if floor { thick * 0.5 + 0.005 } else { thick * 0.5 + 0.025 };
                    let map = |x: f32, y: f32, d: f32| {
                        if floor { tr(v(x * s.x, d, -y * s.z)) } else { tr(v(x * s.x, y * s.y, d)) }
                    };
                    let outline = shape.outline();
                    let tris = shape.triangles();
                    let front_pts: Vec<V> = outline.iter().map(|&[x, y]| map(x, y, z_front)).collect();
                    let back_pts: Vec<V> = outline.iter().map(|&[x, y]| map(x, y, z_back)).collect();
                    for &[i0, i1, i2] in &tris {
                        let fn_vec = (front_pts[i1] - front_pts[i0]).cross(front_pts[i2] - front_pts[i0]);
                        self.tri_culled(front_pts[i0], front_pts[i1], front_pts[i2], self.surface_shade(chassis, fn_vec), id);
                        let bn_vec = (back_pts[i2] - back_pts[i0]).cross(back_pts[i1] - back_pts[i0]);
                        self.tri_culled(back_pts[i0], back_pts[i2], back_pts[i1], self.surface_shade(chassis, bn_vec), id);
                    }
                    let n = outline.len();
                    for i in 0..n {
                        let j = (i + 1) % n;
                        let quad = [front_pts[i], back_pts[i], back_pts[j], front_pts[j]];
                        let sn = (quad[1] - quad[0]).cross(quad[2] - quad[0]);
                        self.quad_culled(quad, self.surface_shade(chassis, sn), id);
                    }

                    let top_left = map(-0.485, 0.485, z_face);
                    let right = map(0.485, 0.485, z_face) - top_left;
                    let down = map(-0.485, -0.485, z_face) - top_left;
                    match o.surface.content {
                        Content::Off | Content::Imag | Content::Syphon => return,
                        Content::Solid => {
                            if self.gpu_verts.is_some() { self.gpu_mat = 1.0; }
                            let solid_col = shade(c, o.surface.brightness);
                            for &[i0, i1, i2] in &tris {
                                let a = map(outline[i0][0] * 0.97, outline[i0][1] * 0.97, z_face);
                                let b = map(outline[i1][0] * 0.97, outline[i1][1] * 0.97, z_face);
                                let d = map(outline[i2][0] * 0.97, outline[i2][1] * 0.97, z_face);
                                self.tri(a, b, d, solid_col, id);
                            }
                            self.gpu_mat = 0.0;
                        }
                        Content::Image => if let Some(art) = &o.surface.artwork {
                            self.art_shaped(top_left, right, down, art, o.surface.brightness, id, shape);
                        },
                        Content::Video | Content::Animated => {
                            if let Some(buf) = led_buf {
                                fill_led_visual(buf, time, c);
                                self.art_shaped(top_left, right, down, buf, o.surface.brightness, id, shape);
                            } else {
                                self.art_shaped(top_left, right, down, &led_visual(time, c), o.surface.brightness, id, shape);
                            }
                        }
                    }
                    if let Some(grid) = o.surface.led {
                        let seam = shade(c, 0.12 * o.surface.brightness);
                        for col in 1..grid.cols {
                            let lx = f32::from(col) / f32::from(grid.cols) - 0.5;
                            for (y0, y1) in shape.clip_vertical(lx) {
                                self.rod(map(lx * 0.97, y0 * 0.97, z_face + 0.002), map(lx * 0.97, y1 * 0.97, z_face + 0.002), 0.004, seam, id);
                            }
                        }
                        for row in 1..grid.rows {
                            let ly = 0.5 - f32::from(row) / f32::from(grid.rows);
                            for (x0, x1) in shape.clip_horizontal(ly) {
                                self.rod(map(x0 * 0.97, ly * 0.97, z_face + 0.002), map(x1 * 0.97, ly * 0.97, z_face + 0.002), 0.004, seam, id);
                            }
                        }
                    }
                }
            }
            "Pillar" if o.surface.round => self.tube(tr(v(0., -s.y / 2., 0.)), tr(v(0., s.y / 2., 0.)), s.x.min(s.z) / 2., s.x.min(s.z) / 2., c, c, id, 20),
            "Pool" => {
                let z = s.y / 2. + 0.012;
                let water = shade(c, 1.35);
                if o.surface.round {
                    self.tube(tr(v(0., z - 0.02, 0.)), tr(v(0., z, 0.)), s.x.min(s.z) / 2., s.x.min(s.z) / 2., c, water, id, 28);
                } else {
                    self.box3(tr(v(0., z, 0.)), v(s.x, 0.02, s.z), r, water, id);
                    for x in [-0.5, 0.5] { self.box3(tr(v(s.x * x, z + 0.01, 0.)), v(0.14, 0.06, s.z), r, [121, 132, 148], id); }
                    for zz in [-0.5, 0.5] { self.box3(tr(v(0., z + 0.01, s.z * zz)), v(s.x, 0.06, 0.14), r, [121, 132, 148], id); }
                }
            }
            "Drape" => {
                for i in 0..32 {
                    let x = i as f32 / 32. - 0.5;
                    let z = if i % 2 == 0 { 0. } else { s.z.max(0.13) };
                    let nz = if i % 2 == 0 { s.z.max(0.13) } else { 0. };
                    self.quad([tr(v(x * s.x, -s.y / 2., z)), tr(v((x + 1. / 32.) * s.x, -s.y / 2., nz)), tr(v((x + 1. / 32.) * s.x, s.y / 2., nz)), tr(v(x * s.x, s.y / 2., z))], shade(c, if i % 2 == 0 { 0.8 } else { 1.1 }), id);
                }
            }
            "Stairs" => {
                if o.surface.handrail {
                    for side in [-1., 1.] {
                        let x = side * s.x / 2.;
                        let lo = tr(v(x, -s.y / 2., s.z / 2.));
                        let hi = tr(v(x, s.y / 2., -s.z / 2.));
                        let up = v(0., 0.9, 0.).rotate(r);
                        self.rod(lo, lo + up, 0.025, c, id);
                        self.rod(hi, hi + up, 0.025, c, id);
                        self.rod(lo + up, hi + up, 0.025, c, id);
                    }
                }
                let n = crate::stage_tools::step_count(s.y);
                for i in 0..n {
                    let h = s.y * (1. - i as f32 / n as f32);
                    self.box3(tr(v(0., (h - s.y) * 0.5, ((i as f32 + 0.5) / n as f32 - 0.5) * s.z)), v(s.x, h, s.z / n as f32), r, c, id);
                }
            }
            "Dance floor" => {
                let prev_mat = self.gpu_mat;
                if self.gpu_verts.is_some() { self.gpu_mat = 0.07; }
                self.box3(p, s, r, c, id);
                let count = 8;
                for row in 0..count {
                    for col in 0..count {
                        if (row + col) % 2 == 0 { continue; }
                        let at = |dx: f32, dz: f32| tr(v(((col as f32 + dx) / count as f32 - 0.5) * s.x, s.y * 0.5 + 0.003, ((row as f32 + dz) / count as f32 - 0.5) * s.z));
                        self.quad([at(0., 0.), at(1., 0.), at(1., 1.), at(0., 1.)], [39, 41, 52], id);
                    }
                }
                self.gpu_mat = prev_mat;
            }
            "Wall" if o.surface.doorway => {
                let dw = (s.x * 0.34).min(2.4);
                let dh = (s.y * 0.85).min(2.3);
                let wing = (s.x - dw) * 0.5;
                for side in [-1., 1.] { self.box3(tr(v(side * (dw + wing) / 2., 0., 0.)), v(wing, s.y, s.z), r, c, id); }
                self.box3(tr(v(0., dh / 2., 0.)), v(dw, s.y - dh, s.z), r, c, id);
            }
            "Line array" | "Speaker" if o.kind == "Line array" || s.y > s.x * 2. => {
                let height = s.y / o.surface.modules as f32;
                let mut top = v(0., s.y * 0.5, 0.);
                for i in 0..o.surface.modules {
                    let tilt = v(i as f32 * o.surface.splay, 0., 0.);
                    let step = v(0., -height, 0.).rotate(tilt);
                    let center = top + step * 0.5;
                    self.box3(tr(center), v(s.x, height * 0.925, s.z), r + tilt, c, id);
                    let grille = |x| tr(center + v(x, 0., s.z * 0.505).rotate(tilt));
                    self.rod(grille(-s.x * 0.4), grille(s.x * 0.4), 0.015, shade(c, 1.6), id);
                    top = top + step;
                }
            }
            "Speaker" | "Single subwoofer" | "Double subwoofer" | "Wedge monitor" | "Speaker on stand" => {
                let stand = o.kind == "Speaker on stand";
                let height = if stand { s.y * 0.43 } else { s.y };
                let y = (s.y - height) / 2.;
                if stand {
                    let base = tr(v(0., -s.y / 2. + 0.22, 0.));
                    self.rod(base, tr(v(0., y, 0.)), 0.035, c, id);
                    for j in 0..3 {
                        let a = TAU * j as f32 / 3.;
                        self.rod(base, tr(v(a.sin() * s.x / 2., -s.y / 2., a.cos() * s.z / 2.)), 0.026, c, id);
                    }
                }
                self.box3(tr(v(0., y, 0.)), v(s.x, height, s.z), r, c, id);
                let count = if o.kind == "Double subwoofer" { 2 } else { 1 };
                for j in 0..count {
                    let x = ((j as f32 + 0.5) / count as f32 - 0.5) * s.x;
                    let a = tr(v(x, y, s.z * 0.501));
                    let rad = (s.x / count as f32).min(height) * 0.40;
                    self.tube(a, a + v(0., 0., 0.012).rotate(r), rad, rad, [30, 31, 40], [49, 50, 60], id, 12);
                }
            }
            "Round stage" | "Mirror ball" => {
                let prev_mat = self.gpu_mat;
                if self.gpu_verts.is_some() && o.kind == "Round stage" { self.gpu_mat = 0.07; }
                let rad = s.x.min(s.z) * 0.5;
                let rings = if o.kind == "Mirror ball" { 8 } else { 1 };
                for i in 0..rings {
                    let k = i as f32 / rings as f32;
                    let k1 = (i + 1) as f32 / rings as f32;
                    self.tube(tr(v(0., (k - 0.5) * s.y, 0.)), tr(v(0., (k1 - 0.5) * s.y, 0.)), if rings == 1 { rad } else { (k * PI).sin() * rad }, if rings == 1 { rad } else { (k1 * PI).sin() * rad }, c, shade(c, 1.15), id, 20);
                }
                self.gpu_mat = prev_mat;
            }
            "Hoist" | "Scaffold" | "Barrier" => {
                for x in [-0.5, 0.5] {
                    for z in [-0.5, 0.5] {
                        self.truss(tr(v(s.x * x, -s.y / 2., s.z * z)), tr(v(s.x * x, s.y / 2., s.z * z)), 0.13, 4, c, id);
                    }
                }
                for y in [-0.30, 0.0, 0.48] {
                    self.rod(tr(v(-s.x / 2., s.y * y, s.z / 2.)), tr(v(s.x / 2., s.y * y, s.z / 2.)), 0.055, c, id);
                }
            }
            "Pagoda tent" | "Frame tent" | "Round tent" | "Stretch tent" => {
                let mut edge = vec![];
                for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                    let q = tr(v(x * s.x, s.y * 0.08, z * s.z));
                    self.rod(tr(v(x * s.x, -s.y * 0.5, z * s.z)), q, 0.05, c, id);
                    edge.push(q);
                }
                for i in 0..4 { self.tri(edge[i], edge[(i + 1) % 4], tr(v(0., s.y * 0.5, 0.)), shade(c, 0.8 + i as f32 * 0.12), id); }
            }
            "Audience" => {
                let count = o.surface.audience as usize;
                let cols = ((count as f32 * s.x / s.z).sqrt().ceil() as usize).clamp(1, count);
                let rows = count.div_ceil(cols);
                let segs = if self.drawing.is_some() { 6 } else { 5 };
                for i in 0..count {
                    let x = (((i % cols) as f32 + 0.35 + 0.3 * (i * 47 % 101) as f32 / 101.) / cols as f32 - 0.5) * s.x;
                    let z = (((i / cols) as f32 + 0.35 + 0.3 * (i * 71 % 97) as f32 / 97.) / rows as f32 - 0.5) * s.z;
                    let shirt = shade(c, 0.38 + 0.35 * (i * 17 % 11) as f32 / 10.);
                    let skin = [[94, 62, 48], [108, 79, 60], [77, 51, 42], [121, 91, 73]][i % 4];
                    if self.drawing.is_some() {
                        self.tube(tr(v(x, -s.y * 0.48, z)), tr(v(x, s.y * 0.21, z)), 0.13, 0.17, shirt, shirt, id, segs);
                        self.tube(tr(v(x, s.y * 0.22, z)), tr(v(x, s.y * 0.37, z)), 0.09, 0.10, skin, skin, id, segs);
                    } else {
                        self.tube_open(tr(v(x, -s.y * 0.48, z)), tr(v(x, s.y * 0.21, z)), 0.13, 0.17, shirt, id, segs);
                        self.tube_open(tr(v(x, s.y * 0.22, z)), tr(v(x, s.y * 0.37, z)), 0.09, 0.10, skin, id, segs);
                        self.disc_face(tr(v(x, s.y * 0.37, z)), v(0., 1., 0.).rotate(r), 0.10, directional_shade(skin, v(0., 1., 0.).rotate(r)), id, segs);
                    }
                }
            }
            "Goalpost truss" => {
                let sec = s.z.clamp(0.24, 0.65);
                let hx = (s.x * 0.5 - sec * 0.5).max(sec * 0.6);
                let bot_y = -s.y * 0.5;
                let top_y = s.y * 0.5 - sec * 0.5;
                self.truss(tr(v(-hx, bot_y, 0.)), tr(v(-hx, top_y, 0.)), sec, o.surface.rails, c, id);
                self.truss(tr(v(hx, bot_y, 0.)), tr(v(hx, top_y, 0.)), sec, o.surface.rails, c, id);
                self.truss(tr(v(-hx - sec * 0.5, top_y, 0.)), tr(v(hx + sec * 0.5, top_y, 0.)), sec, o.surface.rails, c, id);
                let base_col = shade(c, 0.55);
                self.box3(tr(v(-hx, bot_y + 0.025, 0.)), v(sec * 1.45, 0.05, sec * 1.45), r, base_col, id);
                self.box3(tr(v(hx, bot_y + 0.025, 0.)), v(sec * 1.45, 0.05, sec * 1.45), r, base_col, id);
            }
            "Arched roof truss" => {
                let sec = s.z.min(0.48).clamp(0.24, 0.48);
                let hx = (s.x * 0.5 - sec * 0.5).max(sec);
                let hz = if s.z > 1.2 { s.z * 0.5 - sec * 0.5 } else { (s.x * 0.25).clamp(0.8, 3.0) };
                let bot_y = -s.y * 0.5;
                let eave_y = s.y * 0.18;
                let peak_y = s.y * 0.5 - sec * 0.5;
                for &sx in &[-hx, hx] {
                    for &sz in &[-hz, hz] {
                        self.truss(tr(v(sx, bot_y, sz)), tr(v(sx, eave_y, sz)), sec, o.surface.rails, c, id);
                    }
                    self.truss(tr(v(sx, eave_y, -hz)), tr(v(sx, eave_y, hz)), sec, o.surface.rails, c, id);
                }
                let segs = 6usize;
                let arch_pt = |i: usize, z: f32| {
                    let t = i as f32 / segs as f32;
                    let x = -hx + 2.0 * hx * t;
                    let y = eave_y + (peak_y - eave_y) * (t * PI).sin();
                    tr(v(x, y, z))
                };
                for &sz in &[-hz, hz] {
                    for i in 0..segs {
                        self.truss(arch_pt(i, sz), arch_pt(i + 1, sz), sec * 0.92, o.surface.rails, c, id);
                    }
                }
                for i in 1..segs {
                    self.rod(arch_pt(i, -hz), arch_pt(i, hz), (sec * 0.08).clamp(0.022, 0.042), shade(c, 0.88), id);
                }
            }
            "Gable roof truss" => {
                let sec = s.z.min(0.48).clamp(0.24, 0.48);
                let hx = (s.x * 0.5 - sec * 0.5).max(sec);
                let hz = if s.z > 1.2 { s.z * 0.5 - sec * 0.5 } else { (s.x * 0.25).clamp(0.8, 3.0) };
                let bot_y = -s.y * 0.5;
                let eave_y = s.y * 0.16;
                let peak_y = s.y * 0.5 - sec * 0.5;
                for &sx in &[-hx, hx] {
                    for &sz in &[-hz, hz] {
                        self.truss(tr(v(sx, bot_y, sz)), tr(v(sx, eave_y, sz)), sec, o.surface.rails, c, id);
                    }
                    self.truss(tr(v(sx, eave_y, -hz)), tr(v(sx, eave_y, hz)), sec, o.surface.rails, c, id);
                }
                for &sz in &[-hz, hz] {
                    self.truss(tr(v(-hx, eave_y, sz)), tr(v(0., peak_y, sz)), sec * 0.94, o.surface.rails, c, id);
                    self.truss(tr(v(0., peak_y, sz)), tr(v(hx, eave_y, sz)), sec * 0.94, o.surface.rails, c, id);
                    self.rod(tr(v(-hx, eave_y, sz)), tr(v(hx, eave_y, sz)), (sec * 0.075).clamp(0.02, 0.038), shade(c, 0.82), id);
                }
                self.truss(tr(v(0., peak_y, -hz)), tr(v(0., peak_y, hz)), sec * 0.9, o.surface.rails, c, id);
                let mid_y = (eave_y + peak_y) * 0.5;
                for &sx in &[-hx * 0.5, hx * 0.5] {
                    self.rod(tr(v(sx, mid_y, -hz)), tr(v(sx, mid_y, hz)), (sec * 0.075).clamp(0.02, 0.038), shade(c, 0.86), id);
                }
            }
            "L-stairs" => {
                let n = crate::stage_tools::step_count(s.y).max(2);
                let n1 = (n / 2).max(1);
                let n2 = (n - n1).max(1);
                let mid_h = s.y * (n1 as f32 / n as f32);
                let land_x = s.x * 0.44;
                let land_z = s.z * 0.44;
                let run_z = (s.z - land_z).max(0.2);
                let run_x = (s.x - land_x).max(0.2);
                // Mid landing at back-right corner (+x, -z)
                self.box3(tr(v(s.x * 0.5 - land_x * 0.5, -s.y * 0.5 + mid_h * 0.5, -s.z * 0.5 + land_z * 0.5)), v(land_x, mid_h, land_z), r, c, id);
                // Lower flight climbing from +z toward landing
                for i in 0..n1 {
                    let h = mid_h * ((i + 1) as f32 / n1 as f32);
                    let cz = s.z * 0.5 - (i as f32 + 0.5) * (run_z / n1 as f32);
                    self.box3(tr(v(s.x * 0.5 - land_x * 0.5, -s.y * 0.5 + h * 0.5, cz)), v(land_x, h, run_z / n1 as f32), r, c, id);
                }
                // Upper flight climbing along -x from landing to top
                for i in 0..n2 {
                    let h = mid_h + (s.y - mid_h) * ((i + 1) as f32 / n2 as f32);
                    let cx = (s.x * 0.5 - land_x) - (i as f32 + 0.5) * (run_x / n2 as f32);
                    self.box3(tr(v(cx, -s.y * 0.5 + h * 0.5, -s.z * 0.5 + land_z * 0.5)), v(run_x / n2 as f32, h, land_z), r, c, id);
                }
                if o.surface.handrail {
                    let up = v(0., 0.9, 0.).rotate(r);
                    let p0 = tr(v(s.x * 0.5, -s.y * 0.5, s.z * 0.5));
                    let p1 = tr(v(s.x * 0.5, -s.y * 0.5 + mid_h, -s.z * 0.5));
                    let p2 = tr(v(-s.x * 0.5, s.y * 0.5, -s.z * 0.5));
                    for pt in [p0, p1, p2] { self.rod(pt, pt + up, 0.024, c, id); }
                    self.rod(p0 + up, p1 + up, 0.024, c, id);
                    self.rod(p1 + up, p2 + up, 0.024, c, id);
                }
            }
            "Double stairs" => {
                let n = crate::stage_tools::step_count(s.y).max(2);
                let land_w = (s.x * 0.34).clamp(0.5, s.x * 0.5);
                let side_w = ((s.x - land_w) * 0.5).max(0.2);
                // Center top landing
                self.box3(tr(v(0., 0., 0.)), v(land_w, s.y, s.z), r, c, id);
                // Symmetric left & right flights
                let step_w = side_w / n as f32;
                for side in [-1.0_f32, 1.0_f32] {
                    for i in 0..n {
                        let h = s.y * (1.0 - (i as f32 + 0.5) / n as f32);
                        let cx = side * (land_w * 0.5 + (i as f32 + 0.5) * step_w);
                        self.box3(tr(v(cx, -s.y * 0.5 + h * 0.5, 0.)), v(step_w, h, s.z), r, c, id);
                    }
                    if o.surface.handrail {
                        let up = v(0., 0.9, 0.).rotate(r);
                        let hi = tr(v(side * land_w * 0.5, s.y * 0.5, s.z * 0.5));
                        let lo = tr(v(side * s.x * 0.5, -s.y * 0.5, s.z * 0.5));
                        self.rod(hi, hi + up, 0.024, c, id);
                        self.rod(lo, lo + up, 0.024, c, id);
                        self.rod(hi + up, lo + up, 0.024, c, id);
                    }
                }
            }
            "Side fill" => {
                let sub_h = s.y * 0.52;
                let top_h = s.y * 0.45;
                let sub_y = -s.y * 0.5 + sub_h * 0.5;
                let top_y = s.y * 0.5 - top_h * 0.5;
                let body_col = shade(c, 0.85);
                // Double-18 sub base
                self.box3(tr(v(0., sub_y, 0.)), v(s.x, sub_h, s.z), r, body_col, id);
                let cone_r = (s.x * 0.42).min(sub_h * 0.22);
                for &dy in &[-sub_h * 0.23, sub_h * 0.23] {
                    let a = tr(v(0., sub_y + dy, s.z * 0.502));
                    self.tube(a, a + v(0., 0., 0.014).rotate(r), cone_r, cone_r * 0.82, [24, 26, 34], [46, 48, 58], id, 12);
                }
                // Upper mid-high horn cabinet + grille bars
                self.box3(tr(v(0., top_y, 0.)), v(s.x * 0.94, top_h, s.z * 0.94), r, c, id);
                self.box3(tr(v(0., top_y + top_h * 0.14, s.z * 0.475)), v(s.x * 0.62, top_h * 0.34, 0.02), r, [18, 20, 26], id);
                for k in 0..4 {
                    let gy = top_y - top_h * 0.35 + k as f32 * (top_h * 0.23);
                    let zf = s.z * 0.485;
                    self.rod(tr(v(-s.x * 0.42, gy, zf)), tr(v(s.x * 0.42, gy, zf)), 0.012, shade(c, 1.55), id);
                }
            }
            "LED dance floor" => {
                self.box3(p, s, r, [20, 22, 28], id);
                let prev_mat = self.set_mat(1.0);
                let grid = 6usize;
                let y_top = s.y * 0.5 + 0.004;
                let margin = 0.055;
                for row in 0..grid {
                    for col in 0..grid {
                        let u0 = (col as f32 + margin) / grid as f32 - 0.5;
                        let u1 = (col as f32 + 1.0 - margin) / grid as f32 - 0.5;
                        let v0 = (row as f32 + margin) / grid as f32 - 0.5;
                        let v1 = (row as f32 + 1.0 - margin) / grid as f32 - 0.5;
                        let lum = o.surface.brightness * if (row + col) % 2 == 0 { 1.0 } else { 0.82 };
                        let tile_col = shade(c, lum);
                        self.quad(
                            [tr(v(u0 * s.x, y_top, v0 * s.z)), tr(v(u1 * s.x, y_top, v0 * s.z)), tr(v(u1 * s.x, y_top, v1 * s.z)), tr(v(u0 * s.x, y_top, v1 * s.z))],
                            tile_col,
                            id,
                        );
                    }
                }
                self.gpu_mat = prev_mat;
            }
            "Illuminated letters" => {
                let plinth_h = (s.y * 0.14).clamp(0.06, 0.22);
                self.box3(tr(v(0., -s.y * 0.5 + plinth_h * 0.5, 0.)), v(s.x, plinth_h, s.z * 1.12), r, [26, 28, 36], id);
                let text = if o.surface.text.trim().is_empty() { "LUMORA" } else { o.surface.text.trim() };
                let chars: Vec<char> = text.chars().take(12).collect();
                let count = chars.len().max(1);
                let usable_w = s.x * 0.92;
                let usable_h = (s.y - plinth_h) * 0.88;
                let char_pitch = usable_w / count as f32;
                let char_w = char_pitch * 0.82;
                let px_w = char_w / 5.0;
                let px_h = usable_h / 7.0;
                let depth = (s.z * 0.72).max(0.06);
                let y_base = -s.y * 0.5 + plinth_h + (s.y - plinth_h - usable_h) * 0.5;
                let lit_col = shade(c, o.surface.brightness.max(0.25));
                let body_col = [30, 33, 42];
                for (ci, ch) in chars.iter().enumerate() {
                    let glyph = glyph_5x7(*ch);
                    let cx0 = -usable_w * 0.5 + ci as f32 * char_pitch + (char_pitch - char_w) * 0.5;
                    for (row, &bits) in glyph.iter().enumerate() {
                        for col in 0..5usize {
                            if (bits >> (4 - col)) & 1 == 0 { continue; }
                            let bx = cx0 + (col as f32 + 0.5) * px_w;
                            let by = y_base + (6 - row) as f32 * px_h + px_h * 0.5;
                            self.box3(tr(v(bx, by, -depth * 0.08)), v(px_w * 0.96, px_h * 0.96, depth * 0.84), r, body_col, id);
                            let prev_mat = self.set_mat(1.0);
                            self.box3(tr(v(bx, by, depth * 0.38)), v(px_w * 0.92, px_h * 0.92, depth * 0.14), r, lit_col, id);
                            self.gpu_mat = prev_mat;
                        }
                    }
                }
            }
            "DJ booth + DJ" => {
                let bot = -s.y * 0.5;
                let desk_h = (s.y * 0.58).clamp(0.85, 1.15);
                let desk_d = (s.z * 0.48).clamp(0.45, 0.85);
                let desk_z = s.z * 0.18;
                // Modern dark angled DJ facade + table top
                self.box3(tr(v(0., bot + desk_h * 0.5, desk_z)), v(s.x * 0.88, desk_h, desk_d), r, [26, 28, 36], id);
                for side in [-1.0_f32, 1.0_f32] {
                    self.box3(tr(v(side * s.x * 0.45, bot + desk_h * 0.48, desk_z - desk_d * 0.2)), v(0.08, desk_h * 0.96, desk_d * 1.15), r + v(0., side * 14., 0.), [32, 35, 46], id);
                }
                // Glowing front accent LED strip & center emblem
                let prev_mat = self.set_mat(1.25);
                let accent = if c == [110, 118, 134] { [64, 210, 255] } else { c };
                self.box3(tr(v(0., bot + desk_h * 0.84, desk_z + desk_d * 0.505)), v(s.x * 0.82, 0.055, 0.016), r, accent, id);
                self.box3(tr(v(0., bot + desk_h * 0.16, desk_z + desk_d * 0.505)), v(s.x * 0.72, 0.035, 0.016), r, shade(accent, 0.75), id);
                self.gpu_mat = prev_mat;
                // CDJs (2 platters) + center mixer + laptop
                let deck_y = bot + desk_h + 0.04;
                self.box3(tr(v(0., deck_y, desk_z)), v(0.42, 0.08, 0.34), r, [38, 42, 52], id);
                for side in [-1.0_f32, 1.0_f32] {
                    let cx = side * (s.x * 0.22).min(0.55);
                    self.box3(tr(v(cx, deck_y, desk_z)), v(0.32, 0.07, 0.34), r, [34, 38, 48], id);
                    self.tube(tr(v(cx, deck_y + 0.035, desk_z + 0.02)), tr(v(cx, deck_y + 0.055, desk_z + 0.02)), 0.105, 0.10, [56, 62, 74], [110, 120, 138], id, 12);
                }
                // DJ standing behind decks
                self.performer_figure(&tr, r, v(0., bot, desk_z - desk_d * 0.72), s.y.min(1.78), [48, 54, 68], false, id);
            }
            "FOH operator" => {
                let bot = -s.y * 0.5;
                let desk_h = 0.92;
                let desk_z = s.z * 0.18;
                self.box3(tr(v(0., bot + desk_h * 0.5, desk_z)), v(s.x * 0.92, desk_h, 0.62), r, [30, 33, 42], id);
                self.box3(tr(v(0., bot + desk_h + 0.06, desk_z + 0.04)), v(s.x * 0.84, 0.12, 0.46), r + v(10., 0., 0.), [44, 48, 60], id);
                // Dual glowing console screens
                for side in [-0.28_f32, 0.28_f32] {
                    let sx = side * s.x * 0.75;
                    self.box3(tr(v(sx, bot + desk_h + 0.28, desk_z + 0.18)), v(0.42, 0.26, 0.03), r + v(-14., 0., 0.), [24, 26, 34], id);
                    let prev_mat = self.set_mat(1.15);
                    self.box3(tr(v(sx, bot + desk_h + 0.28, desk_z + 0.16)), v(0.38, 0.22, 0.01), r + v(-14., 0., 0.), [72, 182, 245], id);
                    self.gpu_mat = prev_mat;
                }
                self.performer_figure(&tr, r, v(0., bot, desk_z - 0.52), s.y.min(1.74), c, false, id);
            }
            "Drummer" => {
                let bot = -s.y * 0.5;
                let kit_col = shade(c, 0.9);
                let metal = [148, 156, 172];
                let brass = [194, 162, 82];
                // Kick drum (horizontal along z)
                self.tube(tr(v(0., bot + 0.34, 0.02)), tr(v(0., bot + 0.34, 0.44)), 0.30, 0.30, kit_col, [215, 212, 200], id, 14);
                // Snare, rack toms, floor tom
                self.tube(tr(v(-0.34, bot + 0.62, -0.05)), tr(v(-0.34, bot + 0.76, -0.05)), 0.18, 0.18, metal, [218, 218, 214], id, 12);
                self.tube(tr(v(-0.18, bot + 0.80, 0.22)), tr(v(-0.18, bot + 0.96, 0.22)), 0.14, 0.14, kit_col, [215, 215, 210], id, 10);
                self.tube(tr(v(0.18, bot + 0.80, 0.22)), tr(v(0.18, bot + 0.96, 0.22)), 0.16, 0.16, kit_col, [215, 215, 210], id, 10);
                self.tube(tr(v(0.46, bot + 0.22, -0.04)), tr(v(0.46, bot + 0.68, -0.04)), 0.21, 0.21, kit_col, [215, 215, 210], id, 12);
                // 3 cymbals on stands (hi-hat, crash, ride)
                for (cx, cy, cz, cr) in [(-0.56, 1.02, 0.08, 0.18), (-0.42, 1.32, 0.36, 0.23), (0.56, 1.24, 0.28, 0.26)] {
                    self.rod(tr(v(cx, bot, cz)), tr(v(cx, bot + cy, cz)), 0.012, metal, id);
                    self.disc_face(tr(v(cx, bot + cy, cz)), v(0., 1., 0.).rotate(r), cr, brass, id, 14);
                }
                // Stool + seated drummer
                self.rod(tr(v(0., bot, -0.36)), tr(v(0., bot + 0.52, -0.36)), 0.025, metal, id);
                self.tube(tr(v(0., bot + 0.50, -0.36)), tr(v(0., bot + 0.56, -0.36)), 0.16, 0.16, [28, 30, 38], [36, 38, 46], id, 10);
                self.performer_figure(&tr, r, v(0., bot + 0.14, -0.36), s.y * 0.86, c, true, id);
            }
            "Keyboardist" => {
                let bot = -s.y * 0.5;
                let ky = bot + 0.84;
                // X-stand
                self.rod(tr(v(-0.42, bot, 0.16)), tr(v(0.42, ky, 0.16)), 0.018, [88, 94, 108], id);
                self.rod(tr(v(0.42, bot, 0.16)), tr(v(-0.42, ky, 0.16)), 0.018, [88, 94, 108], id);
                // Keyboard body + white keybed
                self.box3(tr(v(0., ky + 0.05, 0.16)), v(s.x.min(1.25), 0.10, 0.34), r, [28, 30, 38], id);
                self.box3(tr(v(0., ky + 0.105, 0.10)), v(s.x.min(1.16), 0.02, 0.16), r, [224, 226, 232], id);
                self.performer_figure(&tr, r, v(0., bot, -0.22), s.y.min(1.74), c, false, id);
            }
            "Guitarist" | "Bassist" => {
                let bot = -s.y * 0.5;
                let bass = o.kind == "Bassist";
                self.performer_figure(&tr, r, v(-0.08, bot, 0.), s.y.min(1.76), c, false, id);
                // Angled guitar/bass body + neck
                let g_col = if bass { [146, 52, 46] } else { [186, 128, 52] };
                self.box3(tr(v(-0.04, bot + 0.96, 0.17)), v(0.32, 0.22, 0.055), r + v(0., 0., 18.), g_col, id);
                let neck_len = if bass { 0.72 } else { 0.56 };
                self.rod(tr(v(0.08, bot + 1.00, 0.18)), tr(v(0.08 + neck_len * 0.85, bot + 1.00 + neck_len * 0.34, 0.18)), 0.02, [196, 174, 134], id);
                // Combo amp beside player
                self.box3(tr(v(0.34, bot + 0.26, -0.18)), v(0.46, 0.52, 0.28), r, [30, 32, 40], id);
                let cone = tr(v(0.34, bot + 0.26, -0.038));
                self.tube(cone, cone + v(0., 0., 0.01).rotate(r), 0.14, 0.13, [20, 22, 28], [46, 48, 56], id, 10);
            }
            "Vocalist" => {
                let bot = -s.y * 0.5;
                self.performer_figure(&tr, r, v(0., bot, -0.06), s.y.min(1.74), c, false, id);
                // Mic stand + boom + mic
                self.tube(tr(v(0., bot, 0.22)), tr(v(0., bot + 0.03, 0.22)), 0.15, 0.12, [42, 46, 56], [54, 58, 70], id, 10);
                self.rod(tr(v(0., bot + 0.03, 0.22)), tr(v(0., bot + 1.38, 0.22)), 0.012, [132, 138, 152], id);
                self.rod(tr(v(0., bot + 1.38, 0.22)), tr(v(0., bot + 1.46, 0.06)), 0.010, [132, 138, 152], id);
                self.tube(tr(v(0., bot + 1.46, 0.06)), tr(v(0., bot + 1.48, 0.01)), 0.022, 0.026, [52, 56, 66], [164, 170, 182], id, 8);
            }
            "Horn player" => {
                let bot = -s.y * 0.5;
                self.performer_figure(&tr, r, v(0., bot, -0.05), s.y.min(1.75), c, false, id);
                let brass = [204, 168, 76];
                self.tube(tr(v(0., bot + 1.42, 0.12)), tr(v(0., bot + 1.34, 0.44)), 0.02, 0.11, brass, shade(brass, 0.7), id, 12);
            }
            "Full band" => {
                let bot = -s.y * 0.5;
                let metal = [148, 156, 172];
                let brass = [194, 162, 82];
                // Upstage center drummer + compact kit
                let dz = -s.z * 0.24;
                self.tube(tr(v(0., bot + 0.32, dz + 0.14)), tr(v(0., bot + 0.32, dz + 0.52)), 0.28, 0.28, shade(c, 0.9), [214, 210, 198], id, 12);
                for (cx, cy, cz, cr) in [(-0.44, 1.24, dz + 0.32, 0.22), (0.48, 1.18, dz + 0.26, 0.24)] {
                    self.rod(tr(v(cx, bot, cz)), tr(v(cx, bot + cy, cz)), 0.012, metal, id);
                    self.disc_face(tr(v(cx, bot + cy, cz)), v(0., 1., 0.).rotate(r), cr, brass, id, 12);
                }
                self.performer_figure(&tr, r, v(0., bot + 0.12, dz - 0.26), 1.52, c, true, id);
                // Downstage center vocalist + mic
                let vz = s.z * 0.24;
                self.performer_figure(&tr, r, v(0., bot, vz), 1.72, shade(c, 1.1), false, id);
                self.rod(tr(v(0., bot, vz + 0.26)), tr(v(0., bot + 1.42, vz + 0.24)), 0.012, metal, id);
                // Stage-left guitarist
                let gx = -s.x * 0.32;
                self.performer_figure(&tr, r, v(gx, bot, 0.1), 1.72, shade(c, 0.92), false, id);
                self.box3(tr(v(gx + 0.04, bot + 0.95, 0.26)), v(0.30, 0.20, 0.05), r + v(0., 0., 18.), [186, 128, 52], id);
                // Stage-right keyboardist/bassist
                let kx = s.x * 0.32;
                self.performer_figure(&tr, r, v(kx, bot, -0.05), 1.72, shade(c, 0.96), false, id);
                self.box3(tr(v(kx, bot + 0.88, 0.22)), v(1.10, 0.09, 0.32), r, [28, 30, 38], id);
                self.box3(tr(v(kx, bot + 0.93, 0.16)), v(1.02, 0.02, 0.14), r, [224, 226, 232], id);
            }
            "Mesh" => for t in o.triangles.iter() {
                let w = t.map(|q| tr(v(q.x * s.x, q.y * s.y, q.z * s.z)));
                let n = (w[1] - w[0]).cross(w[2] - w[0]).unit();
                self.tri(w[0], w[1], w[2], shade(c, 0.5 + 0.5 * n.dot(v(-0.4, 0.7, 0.5)).abs()), id);
            },
            _ => {
                let prev_mat = self.gpu_mat;
                if self.gpu_verts.is_some() && matches!(o.kind.as_str(), "Runway" | "Platform" | "Floor" | "Dance floor" | "Riser") {
                    self.gpu_mat = 0.07;
                }
                self.box3(p, s, r, c, id);
                self.gpu_mat = prev_mat;
            }
        }
    }

    fn performer_figure(&mut self, tr: &dyn Fn(V) -> V, r: V, base: V, height: f32, col: [u8; 3], seated: bool, id: u32) {
        let h = height.clamp(1.2, 2.0);
        let k = h / 1.74;
        let pants = shade(col, 0.52);
        let torso = shade(col, 0.78);
        let skin = [112, 84, 66];
        let leg_top = base.y + (if seated { 0.56 } else { 0.84 }) * k;
        for side in [-1.0_f32, 1.0_f32] {
            let lx = base.x + side * 0.10 * k;
            let foot_z = base.z + if seated { 0.18 * k } else { 0.0 };
            self.tube(tr(v(lx, base.y, foot_z)), tr(v(lx, leg_top, base.z)), 0.055 * k, 0.072 * k, pants, pants, id, 8);
        }
        let shoulder_y = leg_top + 0.54 * k;
        self.tube(tr(v(base.x, leg_top, base.z)), tr(v(base.x, shoulder_y, base.z)), 0.14 * k, 0.19 * k, torso, torso, id, 10);
        for side in [-1.0_f32, 1.0_f32] {
            let sh = tr(v(base.x + side * 0.21 * k, shoulder_y - 0.04 * k, base.z));
            let hand = tr(v(base.x + side * 0.19 * k, leg_top + 0.16 * k, base.z + 0.22 * k));
            self.rod(sh, hand, 0.042 * k, torso, id);
        }
        let head_lo = shoulder_y + 0.04 * k;
        let head_hi = shoulder_y + 0.28 * k;
        self.tube(tr(v(base.x, head_lo, base.z)), tr(v(base.x, head_hi, base.z)), 0.095 * k, 0.10 * k, skin, shade(skin, 0.65), id, 10);
        let _ = r;
    }

    fn object_led_chassis(&mut self, o: &Object) {
        let (p, s, r, c, id) = (o.pos, o.size, o.rot, o.color, o.id);
        let tr = |q: V| p + q.rotate(r);
        let floor = o.kind == "LED floor";
        let shape = o.surface.led_shape;
        if shape.is_rectangle() {
            self.box3(p, s, r, [23, 21, 41], id);
            let pt = |x: f32, y: f32| if floor { tr(v(x * s.x, s.y / 2. + 0.005, -y * s.z)) } else { tr(v(x * s.x, y * s.y, s.z / 2. + 0.025)) };
            let top_left = pt(-0.495, 0.495);
            let right = pt(0.495, 0.495) - top_left;
            let down = pt(-0.495, -0.495) - top_left;
            if let Some(grid) = o.surface.led {
                let seam = shade(c, 0.12 * o.surface.brightness);
                for col in 1..grid.cols {
                    let edge = top_left + right * (f32::from(col) / f32::from(grid.cols));
                    self.rod(edge, edge + down, 0.004, seam, id);
                }
                for row in 1..grid.rows {
                    let edge = top_left + down * (f32::from(row) / f32::from(grid.rows));
                    self.rod(edge, edge + right, 0.004, seam, id);
                }
            }
        } else {
            let chassis = [23, 21, 41];
            let thick = if floor { s.y } else { s.z };
            let z_back = -thick * 0.5;
            let z_front = thick * 0.5;
            let z_face = if floor { thick * 0.5 + 0.005 } else { thick * 0.5 + 0.025 };
            let map = |x: f32, y: f32, d: f32| {
                if floor { tr(v(x * s.x, d, -y * s.z)) } else { tr(v(x * s.x, y * s.y, d)) }
            };
            let outline = shape.outline();
            let tris = shape.triangles();
            let front_pts: Vec<V> = outline.iter().map(|&[x, y]| map(x, y, z_front)).collect();
            let back_pts: Vec<V> = outline.iter().map(|&[x, y]| map(x, y, z_back)).collect();
            for &[i0, i1, i2] in &tris {
                let fn_vec = (front_pts[i1] - front_pts[i0]).cross(front_pts[i2] - front_pts[i0]);
                self.tri_culled(front_pts[i0], front_pts[i1], front_pts[i2], self.surface_shade(chassis, fn_vec), id);
                let bn_vec = (back_pts[i2] - back_pts[i0]).cross(back_pts[i1] - back_pts[i0]);
                self.tri_culled(back_pts[i0], back_pts[i2], back_pts[i1], self.surface_shade(chassis, bn_vec), id);
            }
            let n = outline.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let quad = [front_pts[i], back_pts[i], back_pts[j], front_pts[j]];
                let sn = (quad[1] - quad[0]).cross(quad[2] - quad[0]);
                self.quad_culled(quad, self.surface_shade(chassis, sn), id);
            }
            if let Some(grid) = o.surface.led {
                let seam = shade(c, 0.12 * o.surface.brightness);
                for col in 1..grid.cols {
                    let lx = f32::from(col) / f32::from(grid.cols) - 0.5;
                    for (y0, y1) in shape.clip_vertical(lx) {
                        self.rod(map(lx * 0.97, y0 * 0.97, z_face + 0.002), map(lx * 0.97, y1 * 0.97, z_face + 0.002), 0.004, seam, id);
                    }
                }
                for row in 1..grid.rows {
                    let ly = 0.5 - f32::from(row) / f32::from(grid.rows);
                    for (x0, x1) in shape.clip_horizontal(ly) {
                        self.rod(map(x0 * 0.97, ly * 0.97, z_face + 0.002), map(x1 * 0.97, ly * 0.97, z_face + 0.002), 0.004, seam, id);
                    }
                }
            }
        }
    }

    fn scenery_animated_led_chassis(&mut self, o: &Object) {
        if !o.surface.non_occluding || o.surface.mirror {
            let mut solid = Solid::default();
            solid.mirror = o.surface.mirror;
            solid.reflectance = o.surface.reflectance.clamp(0.0, 1.0);
            self.receiver = Some(solid);
        }
        let gpu_start = self.gpu_verts.as_ref().map(Vec::len);
        self.object_led_chassis(o);
        let solid_bounds = if let Some(mut s) = self.receiver.take() {
            let bounds = s.bounds;
            if !s.faces.is_empty() {
                s.finish();
                self.solids.push(Arc::new(s));
            }
            bounds
        } else {
            None
        };
        if o.id != 0 {
            if let (Some(start), Some(verts)) = (gpu_start, &self.gpu_verts) {
                let bounds = if verts.len() > start {
                    let first = verts[start].pos;
                    let mut lo = v(first[0], first[1], first[2]);
                    let mut hi = lo;
                    for vx in &verts[start + 1..] {
                        lo = v(lo.x.min(vx.pos[0]), lo.y.min(vx.pos[1]), lo.z.min(vx.pos[2]));
                        hi = v(hi.x.max(vx.pos[0]), hi.y.max(vx.pos[1]), hi.z.max(vx.pos[2]));
                    }
                    Some((lo, hi))
                } else {
                    solid_bounds.or_else(|| {
                        let hs = v(o.size.x.abs(), o.size.y.abs(), o.size.z.abs()) * 0.5;
                        Some((o.pos - hs, o.pos + hs))
                    })
                };
                if let Some((lo, hi)) = bounds {
                    self.pick_boxes.push((o.id, lo, hi));
                }
            }
        }
    }

    fn animated_led_face(
        &mut self,
        o: &Object,
        time: f32,
        led_buf: Option<&mut Artwork>,
        media: Option<&mut MediaCache>,
        gpu_cache: &mut Vec<([u8; 3], Arc<Vec<u8>>)>,
    ) {
        let (p, s, r, c, id) = (o.pos, o.size, o.rot, o.color, o.id);
        let tr = |q: V| p + q.rotate(r);
        let floor = o.kind == "LED floor";
        let shape = o.surface.led_shape;
        let (top_left, right, down) = if shape.is_rectangle() {
            let pt = |x: f32, y: f32| if floor { tr(v(x * s.x, s.y / 2. + 0.005, -y * s.z)) } else { tr(v(x * s.x, y * s.y, s.z / 2. + 0.025)) };
            let tl = pt(-0.495, 0.495);
            (tl, pt(0.495, 0.495) - tl, pt(-0.495, -0.495) - tl)
        } else {
            let thick = if floor { s.y } else { s.z };
            let z_face = if floor { thick * 0.5 + 0.005 } else { thick * 0.5 + 0.025 };
            let map = |x: f32, y: f32, d: f32| {
                if floor { tr(v(x * s.x, d, -y * s.z)) } else { tr(v(x * s.x, y * s.y, d)) }
            };
            let tl = map(-0.485, 0.485, z_face);
            (tl, map(0.485, 0.485, z_face) - tl, map(-0.485, -0.485, z_face) - tl)
        };
        if o.surface.content == Content::Imag {
            if let Some(arts) = &mut self.gpu_arts {
                if o.surface.brightness > 0. {
                    let cam = self.imag_camera.get_or_insert_with(|| Projection::imag(&o.surface, self.pj.far));
                    arts.push(GpuArtQuad {
                        origin: top_left, right, down, brightness: o.surface.brightness, shape,
                        width: cam.w, height: cam.h, rgb: Arc::default(), imag: true,
                    });
                }
            }
            return;
        }
        if matches!(o.surface.content, Content::Video | Content::Syphon) {
            if let Some(slot) = media.and_then(|mc| mc.sample(&o.surface, time)) {
                if let Some(arts) = &mut self.gpu_arts {
                    arts.push(GpuArtQuad {
                        origin: top_left, right, down, brightness: o.surface.brightness, shape,
                        width: slot.art.width, height: slot.art.height, rgb: slot.rgb_bytes.clone(), imag: false,
                    });
                } else {
                    self.art_shaped(top_left, right, down, &slot.art, o.surface.brightness, id, shape);
                }
                return;
            }
            if o.surface.content == Content::Syphon { return; }
            if let Some(art) = &o.surface.artwork {
                self.art_shaped(top_left, right, down, art, o.surface.brightness, id, shape);
                return;
            }
        }
        if let Some(arts) = &mut self.gpu_arts {
            let rgb = if let Some((_, cached)) = gpu_cache.iter().find(|(col, _)| *col == c) {
                cached.clone()
            } else {
                let mut bytes = Vec::with_capacity(128 * 72 * 3);
                fill_led_visual_bytes(&mut bytes, time, c);
                let bytes = Arc::new(bytes);
                gpu_cache.push((c, bytes.clone()));
                bytes
            };
            arts.push(GpuArtQuad {
                origin: top_left,
                right,
                down,
                brightness: o.surface.brightness,
                width: 128,
                height: 72,
                rgb,
                shape,
                imag: false,
            });
            return;
        }
        if let Some(buf) = led_buf {
            fill_led_visual(buf, time, c);
            self.art_shaped(top_left, right, down, buf, o.surface.brightness, id, shape);
        } else {
            self.art_shaped(top_left, right, down, &led_visual(time, c), o.surface.brightness, id, shape);
        }
    }

    fn scenery_object(&mut self, o: &Object, time: f32, led_buf: Option<&mut Artwork>) {
        if o.surface.mirror || (!o.surface.non_occluding && (crate::stage_tools::is_performer_kind(o.kind.as_str()) || matches!(
                o.kind.as_str(),
                "Truss" | "Tower" | "Truss ring" | "Corner" | "Hoist" | "Scaffold" | "Barrier"
                    | "Goalpost truss" | "Arched roof truss" | "Gable roof truss"
                    | "LED wall" | "LED floor" | "LED dance floor" | "Illuminated letters"
                    | "Case" | "Riser" | "Speaker" | "Line array" | "Side fill"
                    | "Single subwoofer" | "Double subwoofer" | "Speaker on stand" | "Wedge monitor"
                    | "Round stage" | "Drape" | "Pool" | "Stairs" | "L-stairs" | "Double stairs"
                    | "Pillar" | "Wall" | "Roof" | "Runway" | "Booth" | "Platform" | "Floor"
                    | "Mesh" | "Dance floor" | "Pagoda tent" | "Frame tent" | "Round tent" | "Stretch tent"
            )))
        {
            let mut solid=Solid::default();
            solid.detailed = !o.surface.mirror && (crate::stage_tools::is_performer_kind(&o.kind)
                || matches!(o.kind.as_str(), "Mesh" | "Wall" | "Truss" | "Tower" | "Truss ring"
                    | "Goalpost truss" | "Arched roof truss" | "Gable roof truss"));
            solid.mirror = o.surface.mirror;
            solid.reflectance = o.surface.reflectance.clamp(0.0, 1.0);
            self.receiver=Some(solid);
        }
        let gpu_start = self.gpu_verts.as_ref().map(Vec::len);
        self.object(o, time, led_buf);
        let solid_bounds = if let Some(mut s) = self.receiver.take() {
            let bounds = s.bounds;
            if !s.faces.is_empty() {
                s.finish();
                self.solids.push(Arc::new(s));
            }
            bounds
        } else {
            None
        };
        if o.id != 0 {
            if let (Some(start), Some(verts)) = (gpu_start, &self.gpu_verts) {
                let bounds = if verts.len() > start {
                    let first = verts[start].pos;
                    let mut lo = v(first[0], first[1], first[2]);
                    let mut hi = lo;
                    for vx in &verts[start + 1..] {
                        lo = v(lo.x.min(vx.pos[0]), lo.y.min(vx.pos[1]), lo.z.min(vx.pos[2]));
                        hi = v(hi.x.max(vx.pos[0]), hi.y.max(vx.pos[1]), hi.z.max(vx.pos[2]));
                    }
                    Some((lo, hi))
                } else {
                    solid_bounds.or_else(|| {
                        let hs = v(o.size.x.abs(), o.size.y.abs(), o.size.z.abs()) * 0.5;
                        Some((o.pos - hs, o.pos + hs))
                    })
                };
                if let Some((lo, hi)) = bounds {
                    self.pick_boxes.push((o.id, lo, hi));
                }
            }
        }
    }

    fn reset_from(&mut self, base: &Self) {
        self.pj = base.pj;
        self.drawing = None;
        self.receiver = None;
        let n = base.px.len();
        self.px.resize(n, Color32::BLACK);
        self.px.copy_from_slice(&base.px);
        self.depth.resize(n, base.pj.far);
        self.depth.copy_from_slice(&base.depth);
        self.ids.resize(n, 0);
        self.ids.copy_from_slice(&base.ids);
        self.solids.clone_from(&base.solids);
        self.solid_tlas = base.solid_tlas.clone();
        self.gpu_verts = None;
        self.gpu_arts = None;
        self.imag_camera = None;
        self.gpu_mat = 0.0;
        self.pick_boxes.clear();
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

fn ray_aabb(origin: V, dir: V, lo: V, hi: V) -> Option<f32> {
    let mut tmin = 0.1f32;
    let mut tmax = f32::INFINITY;
    for (o, d, b0, b1) in [(origin.x, dir.x, lo.x, hi.x), (origin.y, dir.y, lo.y, hi.y), (origin.z, dir.z, lo.z, hi.z)] {
        if d.abs() < 1e-6 {
            if o < b0 || o > b1 { return None; }
        } else {
            let inv = 1.0 / d;
            let (t0, t1) = ((b0 - o) * inv, (b1 - o) * inv);
            let (a, b) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
            tmin = tmin.max(a);
            tmax = tmax.min(b);
            if tmax < tmin { return None; }
        }
    }
    Some(tmin)
}

pub struct Frame {
    pub pixels: Arc<ColorImage>,
    pub ids: Vec<u32>,
    pub projection: Projection,
    pub pick_boxes: Vec<(u32, V, V)>,
}
impl Frame {
    pub fn pick(&self, x: f32, y: f32, fixtures: &[Fixture]) -> Option<u32> {
        let w = self.projection.w;
        let h = self.projection.h;
        let at = (y * h as f32).clamp(0., (h - 1) as f32) as usize * w + (x * w as f32).clamp(0., (w - 1) as f32) as usize;
        let point = fixtures.iter().filter_map(|f| {
            let p = self.projection.screen(f.pos)?;
            let d = ((p[0] - x) * w as f32).hypot((p[1] - y) * h as f32);
            (d < 10.).then_some((d, f.id))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = point { return Some(id); }
        if !self.ids.is_empty() {
            return self.ids.get(at).copied().filter(|i| *i != 0);
        }
        let ray = self.projection.ray(x * w as f32, y * h as f32).unit();
        self.pick_boxes
            .iter()
            .filter_map(|&(id, lo, hi)| ray_aabb(self.projection.eye, ray, lo, hi).map(|t| (t, id)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }
}

pub fn client_geometry(show: &Show, looks: &Looks, time: f32, phases: &optics::Phases) -> Drawing {
    client_geometry_with_cells(show, looks, None, time, phases)
}

#[allow(dead_code)]
pub fn client_geometry_with_cells(
    show: &Show,
    looks: &Looks,
    cell_looks: Option<&CellLooks>,
    time: f32,
    phases: &optics::Phases,
) -> Drawing {
    let projection = Projection::new(&Camera::default(), 1, 1, &show.stage);
    let mut r = Surface::new(projection, false);
    r.drawing = Some(Drawing::default());
    scenery(&mut r, show, false);
    // Client export uses the simplified housing but shares the stage's emitter pivots.
    let meta = show.profiles.iter().any(|pf| !pf.models.is_empty())
        .then(|| show.profiles.iter().map(ProfileMeta::from_profile).collect::<Vec<_>>());
    lighting_with_cells(&mut r, show, looks, cell_looks, true, time, phases, meta.as_deref(), None, None, None, false);
    r.drawing.unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Joint {
    Base,
    Yoke { pan: V },
    Head { pan: V, tilt: V },
}

#[derive(Clone, Copy)]
struct MeshPose {
    origin: V,
    x: V,
    y: V,
    z: V,
}

impl MeshPose {
    fn base(origin: V, rot: V) -> Self {
        Self {
            origin,
            x: v(1., 0., 0.).rotate(rot),
            y: v(0., 1., 0.).rotate(rot),
            z: v(0., 0., 1.).rotate(rot),
        }
    }

    #[inline]
    fn vector(self, p: V) -> V { self.x * p.x + self.y * p.y + self.z * p.z }

    #[inline]
    fn point(self, p: V) -> V { self.origin + self.vector(p) }

    fn at_angles(self, joint: Joint, (pan, tilt): (f32, f32)) -> Self {
        self.articulated(joint,
            self.vector(rot_pan_tilt(v(1., 0., 0.), pan, tilt)),
            self.vector(rot_pan_tilt(v(0., -1., 0.), pan, tilt)))
    }

    // Each pivot stays fixed in its parent's frame, including offset pan bearings.
    fn articulated(self, joint: Joint, right: V, dir: V) -> Self {
        let pan = match joint {
            Joint::Base => return self,
            Joint::Yoke { pan } | Joint::Head { pan, .. } => pan,
        };
        let mut yoke = Self { x: right, z: right.cross(self.y), ..self };
        yoke.origin = self.point(pan) - yoke.vector(pan);
        if let Joint::Head { tilt, .. } = joint {
            let mut head = Self { y: dir * -1., z: dir.cross(right), ..yoke };
            head.origin = yoke.point(tilt) - head.vector(tilt);
            head
        } else {
            yoke
        }
    }
}

struct MeshPart {
    joint: Joint,
    sub_head: Option<usize>,
    triangles: Vec<[(V, V); 3]>,
}

#[derive(Default)]
struct FixtureMeshes {
    parts: Vec<MeshPart>,
    emitters: Vec<Joint>,
    radius: f32,
}

impl FixtureMeshes {
    fn from_profile(pf: &Profile) -> (Vec<CellSpec>, Self) {
        if pf.models.is_empty() { return (pf.cells(), Self::default()); }
        let mut meshes = Self::default();
        let mut ancestry = vec![Joint::Base];
        let mut beams = Vec::new();
        let mut count = 0;
        let mut cells = pf.geometry_cells(&mut |g, m, depth| {
            ancestry.truncate(depth + 1);
            let parent = ancestry[depth];
            let frame = MeshPose {
                origin: v(m[3], m[7], m[11]),
                x: v(m[0], m[4], m[8]), y: v(m[1], m[5], m[9]), z: v(m[2], m[6], m[10]),
            };
            let pivot = frame.origin;
            let joint = match g.kind {
                GeometryKind::Axis | GeometryKind::Head if !matches!(parent, Joint::Head { .. }) => {
                    if let Joint::Yoke { pan } = parent {
                        Joint::Head { pan, tilt: pivot }
                    } else if g.kind == GeometryKind::Head || g.name.to_ascii_lowercase().contains("tilt")
                        || g.name.eq_ignore_ascii_case("head")
                        || pf.channel_functions.iter().any(|cf| cf.geometry == g.name && cf.attribute.eq_ignore_ascii_case("tilt"))
                    {
                        Joint::Head { pan: pivot, tilt: pivot }
                    } else {
                        Joint::Yoke { pan: pivot }
                    }
                }
                _ => parent,
            };
            ancestry.push(joint);
            if g.kind == GeometryKind::Beam { beams.push(joint); }
            if g.model.is_empty() { return; }
            let Some(model) = pf.models.iter().find(|p| p.name == g.model) else { return };
            count += model.tris.len();
            if count > MAX_GDTF_PROFILE_TRIS { return; }

            // Bake the full static affine transform before welding and smoothing. A
            // reflection reverses winding, and nonuniform scale changes the normals.
            let mirrored = frame.x.cross(frame.y).dot(frame.z) < 0.;
            let key = |p: V| [p.x, p.y, p.z].map(|x| if x == 0. { 0 } else { x.to_bits() });
            let mut normals = std::collections::HashMap::new();
            let mut triangles = Vec::with_capacity(model.tris.len());
            for tri in &model.tris {
                let mut points = tri.map(|[x, y, z]| frame.point(v(x, y, z)));
                if mirrored { points.swap(1, 2); }
                let [a, b, c] = points;
                let n = (b - a).cross(c - a);
                let area = n.len();
                if !area.is_finite() || area <= 0. { continue; }
                let face = n * area.recip();
                triangles.push(points.map(|p| {
                    meshes.radius = meshes.radius.max(p.len());
                    let sum = normals.entry(key(p)).or_insert(V::default());
                    *sum = *sum + face;
                    (p, face)
                }));
            }
            for (p, normal) in triangles.iter_mut().flatten() {
                let sum = normals[&key(*p)];
                if sum.len() < 1e-5 { continue; }
                let smooth = sum.unit();
                if smooth.dot(*normal) > 0.72 { *normal = smooth; }
            }
            if !triangles.is_empty() { meshes.parts.push(MeshPart { joint, sub_head: None, triangles }); }
        });
        if count > MAX_GDTF_PROFILE_TRIS { meshes = Self::default(); }
        if !pf.cells.is_empty() {
            cells = pf.cells();
        } else {
            for (i, cell) in cells.iter_mut().enumerate() {
                if !meshes.parts.is_empty() { meshes.emitters.push(beams[cell.order as usize]); }
                cell.order = i as u16;
            }
            // Repeated GDTF heads can have independent pan/tilt channels in DMX order.
            for part in &mut meshes.parts {
                part.sub_head = meshes.emitters.iter().zip(&cells).position(|(&joint, cell)| {
                    cell.mount == CellMount::SubHead && match (part.joint, joint) {
                        (Joint::Base, _) => false,
                        (Joint::Yoke { pan }, Joint::Head { pan: p, .. }) => pan == p,
                        _ => part.joint == joint,
                    }
                });
            }
        }
        (cells, meshes)
    }
}

struct ProfileMeta {
    kind: optics::Kind,
    moving: bool,
    core: bool,
    is_effect: bool,
    is_fog_or_hazer: bool,
    has_red: bool,
    has_ring: bool,
    has_gobo: bool,
    has_prism: bool,
    has_prism_rot: bool,
    has_gobo_rot: bool,
    has_frost: bool,
    has_zoom: bool,
    has_zoom_range: bool,
    has_explicit_angles: bool,
    is_wash_spot_profile: bool,
    eff_lumens: f32,
    eff_beam: f32,
    eff_field: f32,
    zoom_field_ratio: f32,
    default_prism_spread: f32,
    gobo_lut: [(Option<usize>, bool); 256],
    gobo_slot_idx: [u16; 256],
    prism_on_lut: [bool; 256],
    cells: usize,
    cell_specs: Vec<CellSpec>,
    meshes: FixtureMeshes,
    shape: Shape,
    generated: bool,
    housing: light::Housing,
}

impl ProfileMeta {
    fn from_profile(pf: &Profile) -> Self {
        let kind = optics::kind(pf);
        let moving = matches!(kind, optics::Kind::Moving | optics::Kind::Beam | optics::Kind::Scanner);
        let core = kind == optics::Kind::Beam;
        let is_effect = pf.is_effect();
        let is_fog_or_hazer = matches!(pf.kind.as_str(), "Fog machine" | "Hazer");
        let mut has_red = false;
        let mut has_gobo = false;
        let mut has_prism = false;
        let mut has_prism_rot = false;
        let mut has_gobo_rot = false;
        let mut has_frost = false;
        let mut has_zoom = false;
        let mut red_count = 0usize;
        for ch in &pf.channels {
            match ch.as_str() {
                "red" => { has_red = true; red_count += 1; }
                "gobo" => has_gobo = true,
                "prism" => has_prism = true,
                "prismRotation" => has_prism_rot = true,
                "goboRotation" => has_gobo_rot = true,
                "frost" => has_frost = true,
                "zoom" => has_zoom = true,
                _ => {}
            }
        }
        let has_ring = !pf.ring_slots.is_empty() || pf.name.to_ascii_lowercase().contains("ring");
        let (cell_specs, meshes) = FixtureMeshes::from_profile(pf);
        let cells = if !cell_specs.is_empty() { cell_specs.len() } else { red_count };
        let shape = fixture_shape(pf, kind, moving);
        let generated = pf.name.contains(" ch (") && pf.name.contains('·');
        let housing = light::Housing::for_profile(kind, &pf.name, shape);
        let eff_lumens = pf.effective_lumens();
        let (eff_beam, eff_field) = pf.effective_beam_field_deg();
        let has_zoom_range = has_zoom && pf.zoom_min_deg > 0.0 && pf.zoom_max_deg > pf.zoom_min_deg;
        let zoom_field_ratio = if pf.beam_angle_deg > 0.0 && pf.field_angle_deg > pf.beam_angle_deg {
            (pf.field_angle_deg / pf.beam_angle_deg).clamp(1.0, 2.5)
        } else {
            1.0
        };
        let has_explicit_angles = pf.field_angle_deg > 0.0 || pf.beam_angle_deg > 0.0;
        let is_wash_spot_profile = matches!(pf.kind.as_str(), "Wash" | "Spot" | "Profile");
        let default_prism_spread = (match kind {
            optics::Kind::Beam => 5.0_f32,
            optics::Kind::Scanner => 6.0_f32,
            _ => 9.0_f32,
        })
        .to_radians();

        let mut gobo_lut = [(None, false); 256];
        let mut gobo_slot_idx = [u16::MAX; 256];
        if !pf.gobos.is_empty() {
            for b in 0..=255u8 {
                if let Some((idx, slot)) = pf.gobos.iter().enumerate().find(|(_, s)| (s.from..=s.to).contains(&b)) {
                    gobo_slot_idx[b as usize] = idx as u16;
                    if has_gobo {
                        if slot.gobo == "scroll" {
                            gobo_lut[b as usize] = (Some(usize::MAX), false);
                        } else if slot.gobo != "open" {
                            gobo_lut[b as usize] = (optics::gobo_index(&slot.gobo).or(Some(1)), slot.shake);
                        }
                    }
                }
            }
        } else if has_gobo {
            let mut bucket = [None; 15];
            for (i, slot) in bucket.iter_mut().enumerate() {
                let sample_byte = (8 + i * 16).min(255) as u8;
                *slot = optics::optics(pf, &Program { gobo: sample_byte, ..Default::default() }).gobo;
            }
            for b in 8..=255usize {
                gobo_lut[b] = (bucket[((b - 8) / 16).min(14)], false);
            }
        }

        let mut prism_on_lut = [false; 256];
        if pf.prism_on.is_empty() {
            for b in 21..=255usize {
                prism_on_lut[b] = true;
            }
        } else {
            for b in 0..=255u8 {
                prism_on_lut[b as usize] = pf.prism_on.iter().any(|r| (r[0]..=r[1]).contains(&b));
            }
        }

        Self {
            kind,
            moving,
            core,
            is_effect,
            is_fog_or_hazer,
            has_red,
            has_ring,
            has_gobo,
            has_prism,
            has_prism_rot,
            has_gobo_rot,
            has_frost,
            has_zoom,
            has_zoom_range,
            has_explicit_angles,
            is_wash_spot_profile,
            eff_lumens,
            eff_beam,
            eff_field,
            zoom_field_ratio,
            default_prism_spread,
            gobo_lut,
            gobo_slot_idx,
            prism_on_lut,
            cells,
            cell_specs,
            meshes,
            shape,
            generated,
            housing,
        }
    }

    #[inline]
    fn slot_image<'a>(&self, pf: &'a Profile, value: u8) -> Option<&'a Arc<optics::GoboImage>> {
        let idx = self.gobo_slot_idx[value as usize];
        if idx == u16::MAX {
            None
        } else {
            pf.gobos.get(idx as usize).and_then(|s| s.image.as_ref())
        }
    }

    #[inline]
    fn optics(&self, pf: &Profile, p: &Program) -> optics::Optics {
        let (gobo, shake) = if self.has_gobo {
            self.gobo_lut[p.gobo as usize]
        } else {
            (None, false)
        };
        let prism = self.has_prism
            && if let Some(mix) = p.prism_mix {
                mix > 0.
            } else {
                self.prism_on_lut[p.prism as usize]
            };
        let prism_angle = p
            .prism_angle
            .filter(|v| v.is_finite())
            .map(|v| v.rem_euclid(360.).to_radians());
        let prism_spin = if prism_angle.is_some() {
            0.
        } else if !self.has_prism_rot || p.prism_rot < 10 {
            if prism { 0.15 } else { 0. }
        } else if pf.physics.bidirectional_prism {
            (p.prism_rot as f32 - 128.) / 127. * 1.5
        } else {
            p.prism_rot as f32 / 255. * 1.5
        };
        let gobo_spin = if pf.physics.index_gobo || !self.has_gobo_rot || p.gobo_rot < 10 {
            0.
        } else {
            (p.gobo_rot as f32 - 128.) / 127.
        };
        let frost = if self.has_frost {
            match pf.frost_range {
                Some([from, to]) if from <= to => {
                    if p.frost < from || p.frost > to {
                        0.
                    } else if from == to {
                        1.
                    } else {
                        (p.frost - from) as f32 / (to - from) as f32
                    }
                }
                _ => p.frost as f32 / 255.,
            }
        } else {
            0.
        };
        let zoom = self.has_zoom.then_some(p.zoom);
        let iris = (0.15 + 0.85 * (p.iris as f32 / 255.0)).clamp(0.15, 1.0);
        let focus = (p.focus as f32 / 255.0).clamp(0.0, 1.0);
        let cto = (p.cto as f32 - p.ctb as f32) / 255.;
        let (beam_deg, field_deg) = if self.has_zoom_range {
            let z = p.zoom.clamp(0.0, 1.0);
            let z_deg = pf.zoom_min_deg + (pf.zoom_max_deg - pf.zoom_min_deg) * z;
            (z_deg, z_deg * self.zoom_field_ratio)
        } else if self.has_explicit_angles {
            (self.eff_beam, self.eff_field)
        } else if self.is_wash_spot_profile {
            let scale = zoom.map_or(1., |z| 0.5 + z.clamp(0., 1.));
            (self.eff_beam * scale, self.eff_field * scale)
        } else {
            (self.eff_beam, 0.0)
        };
        let shutter_blades = [
            p.shutter_blades[0] as f32 / 255.0,
            p.shutter_blades[1] as f32 / 255.0,
            p.shutter_blades[2] as f32 / 255.0,
            p.shutter_blades[3] as f32 / 255.0,
        ];
        let shutter_rot = ((p.shutter_rot as f32 - 128.0) / 127.0) * (PI * 0.5);
        optics::Optics {
            gobo,
            shake,
            gobo_spin,
            prism,
            prism_spin,
            prism_angle,
            prism_rays: p.prism_rays.unwrap_or(pf.physics.facets).clamp(2, 16),
            prism_spread: p
                .prism_spread
                .filter(|v| v.is_finite())
                .map_or(self.default_prism_spread, |v| v.clamp(0.5, 30.).to_radians()),
            frost,
            zoom,
            iris,
            focus,
            cto,
            beam_deg,
            field_deg,
            lumens: self.eff_lumens,
            color_split: p.color_split.clamp(0.0, 1.0),
            color_secondary: p.color_secondary,
            shutter_blades,
            shutter_rot,
        }
    }
}

const MAX_VOLUMETRIC_CELL_CONES: usize = 16;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResolvedCell {
    motor_angles: (f32, f32),
    pub order: u16,
    pub world_pos: V,
    pub world_dir: V,
    pub world_right: V,
    pub radius: f32,
    pub mount: CellMount,
    pub rgb: [u8; 3],
    pub dim: f32,
    pub lit: bool,
    pub zoom_override: Option<f32>,
}

/// Applies Lumora's mechanical pan/tilt convention `R_y(pan) * R_x(-tilt)` in fixture-local Y-up space,
/// mapping `(0, -1, 0)` to `direction()` and `(1, 0, 0)` to `right`.
#[inline]
fn rot_pan_tilt(local: V, pan_deg: f32, tilt_deg: f32) -> V {
    let (sa, ca) = pan_deg.to_radians().sin_cos();
    let (sb, cb) = tilt_deg.to_radians().sin_cos();
    let y1 = local.y * cb + local.z * sb;
    let z1 = -local.y * sb + local.z * cb;
    v(local.x * ca + z1 * sa, y1, -local.x * sa + z1 * ca)
}

#[allow(clippy::too_many_arguments)]
fn resolve_fixture_cells(
    pf: &Profile,
    f: &Fixture,
    l: Program,
    base_col: [u8; 3],
    has_red: bool,
    time: f32,
    cell_specs: &[CellSpec],
    cell_states: Option<&[CellState]>,
    emitters: &[Joint],
) -> Vec<ResolvedCell> {
    if cell_specs.is_empty() {
        return Vec::new();
    }
    let n = cell_specs.len();
    let inv_n = 1.0 / n as f32;
    let mut centroid_local = V::default();
    for cs in cell_specs {
        centroid_local = centroid_local + cs.local_pos * inv_n;
    }
    let (base_pan, base_tilt) = mechanical_angles(f, l);
    let mount_pose = (!emitters.is_empty()).then(|| MeshPose::base(f.pos, f.rot));
    let base_lit = base_col.iter().copied().max().unwrap_or(0) > 7;
    let mut out = Vec::with_capacity(n);

    for (idx, cs) in cell_specs.iter().enumerate() {
        let (col, dim, sub_pan, sub_tilt, zoom_override) =
            if let Some(st) = cell_states.and_then(|s| s.get(idx)) {
                let d = st.dim.clamp(0.0, 1.0);
                let c = if pf.kind == "Spot"
                    && !has_red
                    && st.rgb == [255, 255, 255]
                    && st.white == 0
                    && st.amber == 0
                    && st.uv == 0
                {
                    shade([255, 214, 160], d)
                } else {
                    st.rendered_rgb()
                };
                (c, d, st.pan, st.tilt, st.zoom)
            } else {
                let d = l.dim.clamp(0.0, 1.0);
                let c = if base_lit && n > 1 && matches!(l.fx, 6 | 7 | 12 | 13) {
                    let frac = cs.order as f32 / n as f32;
                    let lum = base_col.iter().copied().max().unwrap_or(200) as f32 / 255.0;
                    shade(
                        hsv((frac * if l.fx == 7 { 0.35 } else { 1.0 } + time * 0.25).rem_euclid(1.0)),
                        lum * 1.15,
                    )
                } else {
                    base_col
                };
                (c, d, None, None, None)
            };

        let local_dir = if cs.local_dir.len() > 1e-5 {
            cs.local_dir.unit()
        } else {
            v(0., -1., 0.)
        };
        let motor_angles = if cs.mount == CellMount::SubHead {
            mechanical_angles(f, Program { pan: sub_pan.unwrap_or(l.pan), tilt: sub_tilt.unwrap_or(l.tilt), ..l })
        } else { (base_pan, base_tilt) };
        let (world_pos, world_dir, raw_right) = match cs.mount {
            _ if idx < emitters.len() => {
                let pose = mount_pose.unwrap().at_angles(emitters[idx], motor_angles);
                (pose.point(cs.local_pos), pose.vector(local_dir).unit(), pose.x)
            }
            CellMount::SubHead => {
                let (c_pan, c_tilt) = motor_angles;
                (
                    f.pos + cs.local_pos.rotate(f.rot),
                    rot_pan_tilt(local_dir, c_pan, c_tilt).rotate(f.rot).unit(),
                    rot_pan_tilt(v(1., 0., 0.), c_pan, c_tilt).rotate(f.rot).unit(),
                )
            }
            CellMount::MovingHead => {
                let rel = cs.local_pos - centroid_local;
                let pos_local = centroid_local + rot_pan_tilt(rel, base_pan, base_tilt);
                (
                    f.pos + pos_local.rotate(f.rot),
                    rot_pan_tilt(local_dir, base_pan, base_tilt).rotate(f.rot).unit(),
                    rot_pan_tilt(v(1., 0., 0.), base_pan, base_tilt).rotate(f.rot).unit(),
                )
            }
            CellMount::Static => {
                if base_pan.abs() < 1e-4 && base_tilt.abs() < 1e-4 {
                    (
                        f.pos + cs.local_pos.rotate(f.rot),
                        local_dir.rotate(f.rot).unit(),
                        v(1., 0., 0.).rotate(f.rot).unit(),
                    )
                } else {
                    let rel = cs.local_pos - centroid_local;
                    let pos_local = centroid_local + rot_pan_tilt(rel, base_pan, base_tilt);
                    (
                        f.pos + pos_local.rotate(f.rot),
                        rot_pan_tilt(local_dir, base_pan, base_tilt).rotate(f.rot).unit(),
                        rot_pan_tilt(v(1., 0., 0.), base_pan, base_tilt).rotate(f.rot).unit(),
                    )
                }
            }
        };
        let ortho = raw_right - world_dir * raw_right.dot(world_dir);
        let world_right = if ortho.len() > 1e-4 {
            ortho.unit()
        } else {
            world_dir
                .cross(if world_dir.y.abs() > 0.9 {
                    v(1., 0., 0.)
                } else {
                    v(0., 1., 0.)
                })
                .unit()
        };
        let emitted = col.iter().copied().max().unwrap_or(0) as f32 / 255.0;
        out.push(ResolvedCell {
            motor_angles,
            order: cs.order,
            world_pos,
            world_dir,
            world_right,
            radius: if cs.radius.is_finite() && cs.radius > 0.0 {
                cs.radius.clamp(0.008, 0.35)
            } else {
                0.03
            },
            mount: cs.mount,
            rgb: col,
            dim,
            lit: emitted > 0.03,
            zoom_override,
        });
    }
    out
}

struct GpuStaticCache {
    key: u64,
    rev: u64,
    verts: Arc<Vec<GpuVertex>>,
    solid_tlas: Arc<SolidTlas>,
    arts: Vec<GpuArtQuad>,
    pick_boxes: Vec<(u32, V, V)>,
}

static LUX_HEATMAP_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAST_LUX_BEAMS: std::sync::OnceLock<std::sync::Mutex<Vec<GpuBeam>>> = std::sync::OnceLock::new();

pub fn lux_heatmap_enabled() -> bool {
    LUX_HEATMAP_ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_lux_heatmap_enabled(on: bool) {
    LUX_HEATMAP_ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn eval_hover_lux(pos: V, normal: V) -> f32 {
    let lock = LAST_LUX_BEAMS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let beams = lock.lock().unwrap_or_else(|e| e.into_inner());
    gpu::eval_lux_at_point(&beams, [pos.x, pos.y, pos.z], [normal.x, normal.y, normal.z])
}

#[derive(Default)]
pub struct StageCache {
    base: Option<(u64, Surface)>,
    gpu_static: Option<GpuStaticCache>,
    shadows: light::ShadowCache,

    work_px: Vec<Color32>,
    work_depth: Vec<f32>,
    work_ids: Vec<u32>,
    led_buf: Artwork,
    pub(crate) media: MediaCache,
    pub lux_heatmap: bool,
    pub lux_heatmap_cfg: gpu::LuxHeatmapConfig,
    meta_key: Option<(u64, usize)>,
    meta: Vec<ProfileMeta>,
    light_candidates: Vec<StageLight>,
}

impl StageCache {
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        key: u64,
        show: &Show,
        looks: &Looks,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
    ) -> Frame {
        self.draw_with_options(key, show, looks, camera, width, height, grid, beams, time, cutaway, phases, false)
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_with_options(
        &mut self,
        key: u64,
        show: &Show,
        looks: &Looks,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
        fast_haze: bool,
    ) -> Frame {
        self.draw_with_cells(key, show, looks, None, camera, width, height, grid, beams, time, cutaway, phases, fast_haze)
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn draw_with_cells(
        &mut self,
        key: u64,
        show: &Show,
        looks: &Looks,
        cell_looks: Option<&CellLooks>,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
        fast_haze: bool,
    ) -> Frame {
        if self.base.as_ref().map(|v| v.0) != Some(key) {
            let mut surface = Surface::new(Projection::new(camera, width, height, &show.stage), grid);
            scenery(&mut surface, show, cutaway);
            surface.solid_tlas = Some(Arc::new(SolidTlas::build(&surface.solids)));
            surface.solids.clear();
            self.base = Some((key, surface));
        }
        if self.meta_key != Some((key, show.profiles.len())) {
            self.meta.clear();
            self.meta.extend(show.profiles.iter().map(ProfileMeta::from_profile));
            self.meta_key = Some((key, show.profiles.len()));
        }
        let base = &self.base.as_ref().unwrap().1;
        let mut r = Surface {
            pj: base.pj,
            px: std::mem::take(&mut self.work_px),
            depth: std::mem::take(&mut self.work_depth),
            ids: std::mem::take(&mut self.work_ids),
            drawing: None,
            solids: Vec::new(),
            solid_tlas: None,
            receiver: None,
            shadow_cache: Default::default(),
            gpu_verts: None,
            gpu_arts: None,
            imag_camera: None,
            gpu_mat: 0.0,
            lens_flare: 0.65,
            pick_boxes: Vec::new(),
        };
        r.reset_from(base);
        lighting_with_cells(&mut r, show, looks, cell_looks, beams, time, phases, Some(&self.meta), Some(&mut self.led_buf), Some(&mut self.media), None, fast_haze);
        let pixels = Arc::new(ColorImage { size: [width, height], pixels: std::mem::take(&mut r.px) });
        // Keep depth & ids allocations across frames so zero heap allocations occur in the steady state.
        self.work_px.clear();
        self.work_depth = r.depth;
        self.work_ids = Vec::new();
        let ids = r.ids;
        Frame { pixels, ids, projection: r.pj, pick_boxes: Vec::new() }
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn prepare_gpu_frame(
        &mut self,
        static_key: u64,
        show: &Show,
        looks: &Looks,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
    ) -> (Arc<GpuFrameInput>, Frame) {
        self.prepare_gpu_frame_ex(static_key, show, looks, camera, width, height, grid, beams, time, cutaway, phases, 0.0, 0.42, show.stage.floor_gloss, show.stage.lens_flare)
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn prepare_gpu_frame_ex(
        &mut self,
        static_key: u64,
        show: &Show,
        looks: &Looks,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
        work_light: f32,
        bloom_strength: f32,
        floor_gloss: f32,
        lens_flare: f32,
    ) -> (Arc<GpuFrameInput>, Frame) {
        self.prepare_gpu_frame_with_cells(
            static_key,
            show,
            looks,
            None,
            camera,
            width,
            height,
            grid,
            beams,
            time,
            cutaway,
            phases,
            work_light,
            bloom_strength,
            floor_gloss,
            lens_flare,
            true,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn prepare_gpu_frame_with_cells(
        &mut self,
        static_key: u64,
        show: &Show,
        looks: &Looks,
        cell_looks: Option<&CellLooks>,
        camera: &Camera,
        width: usize,
        height: usize,
        grid: bool,
        beams: bool,
        time: f32,
        cutaway: bool,
        phases: &optics::Phases,
        work_light: f32,
        bloom_strength: f32,
        floor_gloss: f32,
        lens_flare: f32,
        preview: bool,
    ) -> (Arc<GpuFrameInput>, Frame) {
        let pj = Projection::new(camera, width, height, &show.stage);
        if self.gpu_static.as_ref().map(|v| v.key) != Some(static_key) {
            let mut s = Surface::new_gpu_collector(pj);
            scenery(&mut s, show, cutaway);
            // The timeline worker and desk use one VBO with independent geometry caches.
            static GPU_REV:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
            self.shadows.clear();
            let solid_tlas = Arc::new(SolidTlas::build(&s.solids));
            self.gpu_static = Some(GpuStaticCache {
                key: static_key,
                rev: GPU_REV.fetch_add(1,std::sync::atomic::Ordering::Relaxed),
                verts: Arc::new(s.gpu_verts.take().unwrap_or_default()),
                solid_tlas,
                arts: s.gpu_arts.take().unwrap_or_default(),
                pick_boxes: s.pick_boxes,
            });
        }
        if self.meta_key != Some((static_key, show.profiles.len())) {
            self.meta.clear();
            self.meta.extend(show.profiles.iter().map(ProfileMeta::from_profile));
            self.meta_key = Some((static_key, show.profiles.len()));
        }
        let st = self.gpu_static.as_ref().unwrap();
        let mut r = Surface::new_gpu_collector(pj);
        r.lens_flare = lens_flare.clamp(0.0, 1.5);
        r.solid_tlas = Some(st.solid_tlas.clone());
        r.shadow_cache=std::mem::take(&mut self.shadows);
        let dense_preview = preview && show.fixtures.len() > 40;
        self.light_candidates.clear();
        let gpu_out = lighting_with_cells(
            &mut r, show, looks, cell_looks, beams, time, phases, Some(&self.meta),
            Some(&mut self.led_buf), Some(&mut self.media), Some(&mut self.light_candidates), dense_preview,
        );
        self.shadows=r.shadow_cache;
        let (gpu_beams, gpu_sprites, gpu_lasers) = gpu_out.unwrap_or_default();
        let mut arts = st.arts.clone();
        arts.extend(r.gpu_arts.take().unwrap_or_default());
        let mut pick_boxes = st.pick_boxes.clone();
        pick_boxes.extend(r.pick_boxes);

        // Only the dynamic tail contains live screens. Static quads can also be floor plans.
        let (stage_lights_pos, stage_lights_col, imag_light_mask) = collect_stage_lights(
            &show.stage, &arts[st.arts.len()..], &mut self.light_candidates,
        );
        let lux_on = self.lux_heatmap || lux_heatmap_enabled();
        if lux_on {
            let lock = LAST_LUX_BEAMS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
            if let Ok(mut guard) = lock.lock() {
                guard.clone_from(&gpu_beams);
            }
        }

        let input = Arc::new(GpuFrameInput {
            fixture_count:show.fixtures.len(),
            pj,
            grid,
            time,
            static_rev: st.rev,
            static_verts: st.verts.clone(),
            dynamic_verts: r.gpu_verts.take().unwrap_or_default(),
            imag_camera: r.imag_camera,
            arts,
            beams: gpu_beams,
            sprites: gpu_sprites,
            lasers: gpu_lasers,
            work_light: work_light.clamp(0.0, 1.0),
            bloom_strength: bloom_strength.clamp(0.0, 1.5),
            exposure: show.stage.exposure,
            tone_map: show.stage.tone_map,
            stage_half_size: [show.stage.width * 0.5, show.stage.depth * 0.5],
            haze: show.stage.haze.clamp(0.0, 1.0),
            haze_turbulence: show.stage.haze_turbulence.clamp(0.0, 1.5),
            shadow_size: light::shadow_budget(show.stage.shadow_quality, dense_preview).0,
            floor_gloss: floor_gloss.clamp(0.0, 1.0),
            lens_flare: lens_flare.clamp(0.0, 1.5),
            refl_plane_y: if show.stage.platform { show.stage.height } else { 0.0 },
            stage_lights_pos,
            stage_lights_col,
            imag_light_mask,
            lux_heatmap: lux_on.then(|| gpu::LuxHeatmapConfig { enabled: true, ..self.lux_heatmap_cfg }),
            photometry_luts: Vec::new(),
        });
        let frame = Frame {
            pixels: Arc::new(ColorImage::default()),
            ids: Vec::new(),
            projection: pj,
            pick_boxes,
        };
        (input, frame)
    }
}

fn linear_rgb(rgb: [u8; 3]) -> [f32; 3] {
    static LINEAR: OnceLock<[f32; 256]> = OnceLock::new();
    let table = LINEAR.get_or_init(|| std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    }));
    rgb.map(|c| table[c as usize])
}

pub(crate) fn sample_art_average_linear(rgb: &[u8], w: usize, h: usize) -> [f32; 3] {
    if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > rgb.len() / 3) {
        return [0.; 3];
    }
    let (cols, rows) = (w.min(8), h.min(4));
    let mut sum = [0.; 3];
    for y in 0..rows {
        for x in 0..cols {
            // Stagger the grid to avoid sampling the same stripe of every repeating LED bar.
            let row = (y * 128 + (x * 90 + y * 88) % 128 + 1) * h / (128 * rows);
            let col = (x * 128 + (x * 48 + y * 58) % 128 + 1) * w / (128 * cols);
            let i = (row * w + col) * 3;
            let pixel = linear_rgb([rgb[i], rgb[i + 1], rgb[i + 2]]);
            for k in 0..3 { sum[k] += pixel[k]; }
        }
    }
    sum.map(|x| x / (cols * rows) as f32)
}

struct StageLight {
    pos: V,
    rgb: Option<[f32; 3]>, // IMAG stays on the GPU and resolves after the camera pass.
    weight: f32,
    flux: f32,
    separation: f32,
}

fn light_brightness([r, g, b]: [f32; 3]) -> f32 {
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // Keep saturated blue and red represented even next to white spotlights.
    0.65 * luma + 0.35 * r.max(g).max(b)
}

fn collect_stage_lights(
    stage: &Stage,
    live_screens: &[GpuArtQuad],
    candidates: &mut Vec<StageLight>,
) -> ([[f32; 4]; 16], [[f32; 4]; 16], u16) {
    let mut screen = |pos, area: f32, brightness: f32, rgb: Option<[f32; 3]>| {
        let gain = brightness.powf(2.2);
        let energy = gain * rgb.map_or(1., light_brightness);
        if energy <= 0.001 { return; }
        // Screen area approximates relative flux where there is no fixture photometry.
        candidates.push(StageLight {
            pos, rgb, weight: gain * (0.35 * area.sqrt()).clamp(0.5, 1.8),
            flux: 6500. * area.clamp(1., 32.) * energy, separation: 1.,
        });
    };
    for art in live_screens {
        if art.brightness <= 0. { continue; }
        let normal = art.down.cross(art.right);
        let center = art.origin + (art.right + art.down) * 0.5;
        let color = (!art.imag).then(|| sample_art_average_linear(&art.rgb, art.width, art.height));
        screen(center + normal.unit() * 1.2, normal.len(), art.brightness, color);
    }
    for o in &stage.objects {
        if !matches!(o.kind.as_str(), "LED wall" | "LED floor") || o.surface.brightness <= 0. { continue; }
        let color = match o.surface.content {
            Content::Solid => linear_rgb(o.color),
            Content::Image => {
                let Some(art) = &o.surface.artwork else { continue };
                sample_art_average_linear(art.rgb.as_flattened(), art.width, art.height)
            }
            _ => continue,
        };
        let (axis, area) = if o.kind == "LED floor" {
            (v(0., 1., 0.), o.size.x * o.size.z)
        } else {
            (v(0., 0., 1.), o.size.x * o.size.y)
        };
        screen(o.pos + axis.rotate(o.rot) * 1.2, area, o.surface.brightness, Some(color));
    }

    let mut pos = [[0.; 4]; 16];
    let mut col = [[0.; 4]; 16];
    let mut imag_mask = 0;
    let range = (stage.width.max(stage.depth) * 0.72).max(9.);
    let spacing_sq = (range * 0.22).powi(2);
    // Greedy farthest sampling weighted by flux, updating only the nearest distance.
    for i in 0..candidates.len().min(16) {
        let mut best = 0;
        for j in 1..candidates.len() {
            let a = &candidates[j];
            let b = &candidates[best];
            if a.flux * a.separation > b.flux * b.separation { best = j; }
        }
        let light = candidates.swap_remove(best);
        let p = light.pos;
        pos[i] = [p.x, p.y, p.z, range];
        if light.rgb.is_none() { imag_mask |= 1 << i; }
        let [r, g, b] = light.rgb.unwrap_or_default();
        col[i] = [r, g, b, light.weight];
        for c in candidates.iter_mut() {
            let d = c.pos - p;
            c.separation = c.separation.min(0.04 + 0.96 * d.dot(d) / spacing_sq);
        }
    }
    (pos, col, imag_mask)
}

pub(crate) fn animated_screen(o: &Object) -> bool {
    matches!(o.kind.as_str(), "LED wall" | "LED floor")
        && matches!(o.surface.content, Content::Animated | Content::Video | Content::Imag | Content::Syphon)
}

fn scenery(r: &mut Surface, show: &Show, cutaway: bool) {
    let s = &show.stage;
    if s.platform && s.height > 0. {
        let prev_mat = r.gpu_mat;
        if r.gpu_verts.is_some() { r.gpu_mat = 0.07; }
        r.box3(v(0., s.height * 0.5, 0.), v(s.width, s.height, s.depth), V::default(), [16, 17, 20], 0);
        r.gpu_mat = prev_mat;
        let h = s.height + 0.001;
        let (hw, hd) = (s.width * 0.5, s.depth * 0.5);
        for i in 0..s.width.ceil() as i32 {
            let x = i as f32 - hw;
            r.rod_depth(v(x, h, -hd), v(x, h, hd), 0.009, [27, 28, 32], 0, false);
        }
        for j in 0..s.depth.ceil() as i32 {
            let z = j as f32 - hd;
            r.rod_depth(v(-hw, h, z), v(hw, h, z), 0.009, [27, 28, 32], 0, false);
        }
        r.rod(v(-hw, h, hd), v(hw, h, hd), 0.026, [62, 67, 77], 0);
        for i in 0..s.width.ceil() as i32 {
            let x = i as f32 - hw;
            r.rod(v(x, 0.04, hd + 0.01), v(x, s.height - 0.03, hd + 0.01), 0.012, [33, 35, 42], 0);
        }
    }
    if s.backdrop {
        r.receiver = Some(Solid::default());
        r.box3(v(0., (s.rig + s.height) * 0.5, -s.depth * 0.5), v(s.width, s.rig - s.height, 0.12), V::default(), [16, 16, 20], 0);
        if let Some(solid) = r.receiver.take() { r.solids.push(Arc::new(solid)); }
    }
    for o in &s.objects {
        let shell = matches!(o.kind.as_str(), "Wall" | "Roof");
        if cutaway && shell || o.kind == "Floor plan" && r.drawing.is_some() { continue; }
        if let Some(d) = &mut r.drawing { d.shell = shell; }
        if animated_screen(o) {
            r.scenery_animated_led_chassis(o);
        } else {
            r.scenery_object(o, 0., None);
        }
    }
    if let Some(d) = &mut r.drawing { d.shell = false; }
}

#[allow(dead_code, clippy::too_many_arguments)]
fn lighting(
    r: &mut Surface,
    show: &Show,
    looks: &Looks,
    beams: bool,
    time: f32,
    phases: &optics::Phases,
    meta: Option<&[ProfileMeta]>,
    led_buf: Option<&mut Artwork>,
    fast_haze: bool,
) -> Option<(Vec<GpuBeam>, Vec<GpuSprite>, Vec<GpuLaser>)> {
    lighting_with_cells(r, show, looks, None, beams, time, phases, meta, led_buf, None, None, fast_haze)
}

#[allow(clippy::too_many_arguments)]
fn lighting_with_cells(
    r: &mut Surface,
    show: &Show,
    looks: &Looks,
    cell_looks: Option<&CellLooks>,
    beams: bool,
    time: f32,
    phases: &optics::Phases,
    meta: Option<&[ProfileMeta]>,
    mut led_buf: Option<&mut Artwork>,
    mut media: Option<&mut MediaCache>,
    mut light_candidates: Option<&mut Vec<StageLight>>,
    reduced_quality: bool,
) -> Option<(Vec<GpuBeam>, Vec<GpuSprite>, Vec<GpuLaser>)> {
    let s = &show.stage;
    let cpu_timing = CPU_SUB_TIMING_ENABLED.load(std::sync::atomic::Ordering::Relaxed);
    let t_led0 = cpu_timing.then(std::time::Instant::now);
    let mut led_gpu_cache = Vec::new();
    for o in s.objects.iter().filter(|o| animated_screen(o)) {
        r.animated_led_face(o, time, led_buf.as_deref_mut(), media.as_deref_mut(), &mut led_gpu_cache);
    }
    let t_fix0 = cpu_timing.then(std::time::Instant::now);
    let is_gpu = r.gpu_verts.is_some();
    let mut rays = Vec::with_capacity(show.fixtures.len());
    let mut glows = Vec::with_capacity(show.fixtures.len());
    let mut lasers = Vec::new();
    let mut puffs = Vec::new();
    let mut gpu_lasers = Vec::new();
    let mut gpu_sprites = Vec::new();

    // Fog machines and hazers thicken the room's haze while they run.
    let fog = show.fixtures.iter()
        .filter(|f| {
            meta.and_then(|ms| ms.get(f.profile))
                .map_or_else(
                    || show.profiles.get(f.profile).is_some_and(|p| matches!(p.kind.as_str(), "Fog machine" | "Hazer")),
                    |m| m.is_fog_or_hazer,
                )
        })
        .map(|f| looks.get(&f.id).map_or(f.home.dim, |l| l.dim))
        .fold(0f32, f32::max);
    // Visibility scales only the in-air contribution, never the projected pool or DMX.
    let hz = if beams && s.haze > 0. { (s.haze + fog * (1. - s.haze) * 0.8).clamp(0., 1.) * s.beam_visibility } else { 0. };

    for f in &show.fixtures {
        let Some(pf) = show.profiles.get(f.profile) else { continue };
        let l = looks.get(&f.id).copied().unwrap_or(f.home);
        let dir = direction(f, l);
        let is_effect = meta.and_then(|m| m.get(f.profile)).map_or_else(|| pf.is_effect(), |m| m.is_effect);
        if is_effect {
            let on = l.dim.clamp(0., 1.);
            if r.drawing.is_some() {
                r.box3(f.pos, v(0.46, 0.26, 0.38), f.rot, [50, 52, 62], f.id);
            } else {
                r.effect_body(pf.kind.as_str(), f.pos, f.rot, l.rgb, on > 0.004, f.id);
            }
            if on > 0.004 {
                let laser_cfg = extract_laser_params(pf, f, &l);
                effect(
                    r,
                    s,
                    pf.kind.as_str(),
                    f.pos,
                    f.rot,
                    l.rgb,
                    on,
                    time,
                    f.id,
                    laser_cfg,
                    &mut lasers,
                    &mut puffs,
                    is_gpu.then_some(&mut gpu_lasers),
                    is_gpu.then_some(&mut gpu_sprites),
                );
            }
            continue;
        }

        let pmeta = meta.and_then(|ms| ms.get(f.profile));
        let cell_specs_owned;
        let (kind, moving, core, has_red, has_ring, cells, cell_specs, shape, generated, body_cached) = if let Some(m) = pmeta {
            (m.kind, m.moving, m.core, m.has_red, m.has_ring, m.cells, m.cell_specs.as_slice(), m.shape, m.generated, Some(&m.housing))
        } else {
            let k = optics::kind(pf);
            let mv = matches!(k, optics::Kind::Moving | optics::Kind::Beam | optics::Kind::Scanner);
            cell_specs_owned = pf.cells();
            let c_count = if !cell_specs_owned.is_empty() {
                cell_specs_owned.len()
            } else {
                pf.channels.iter().filter(|c| *c == "red").count()
            };
            (
                k,
                mv,
                k == optics::Kind::Beam,
                pf.channels.iter().any(|c| c == "red"),
                !pf.ring_slots.is_empty() || pf.name.to_ascii_lowercase().contains("ring"),
                c_count,
                cell_specs_owned.as_slice(),
                fixture_shape(pf, k, mv),
                pf.name.contains(" ch (") && pf.name.contains('·'),
                None,
            )
        };

        let mut o = pmeta.map_or_else(|| optics::optics(pf, &l), |m| m.optics(pf, &l));

        let tungsten = matches!(shape, Shape::Can | Shape::Blinder { .. })
            || (!has_red && pf.color_temp_k > 0. && pf.color_temp_k <= 3400.);
        let base_col = if pf.kind == "Spot" && !has_red { shade([255, 214, 160], l.dim) } else { l.rendered_rgb() };
        let col = if tungsten {
            o.color_secondary = o.color_secondary.map(|c| optics::apply_tungsten_amber_drift(c, l.dim));
            optics::apply_tungsten_amber_drift(base_col, l.dim)
        } else { base_col };
        let flare_kind = match shape {
            Shape::Mover { wash: false, .. } | Shape::Scanner => 3,
            Shape::Blinder { .. } | Shape::Can | Shape::Followspot => 5,
            _ => 6,
        };
        let body_owned;
        let body = if !generated {
            if let Some(b) = body_cached {
                b
            } else {
                body_owned = light::Housing::for_profile(kind, &pf.name, shape);
                &body_owned
            }
        } else {
            body_owned = light::Housing::for_profile(kind, &f.name, shape);
            &body_owned
        };

        let head = f.pos + v(0., -body.drop, 0.).rotate(f.rot);
        let pan = mechanical_angles(f, l).0;
        let (sn, cs) = pan.to_radians().sin_cos();
        let right = v(cs, 0., -sn).rotate(f.rot);
        let origin = head + dir * (body.length / 2. + 0.001);
        let emitted = col.iter().copied().max().unwrap_or(0) as f32 / 255.;
        let lens_color = shade(col, if core { 2.2 } else { 1.5 });
        let lens_color = if tungsten && emitted > 0.03 { lens_color } else { lens_color.map(|x| x.max(24)) };
        let (ring_fx, ring_rgb) = if has_ring { extract_ring_params(pf, f, &l, col) } else { (0, col) };
        let strip_fx = if shape == Shape::StrobeStrip { extract_strip_fx(pf, f, &l) } else { 0 };
        let vu = ((0.35 + 0.65 * (time * 3.2).sin().abs()) * l.dim).clamp(0.0, 1.0);
        let mut resolved_cells = if !cell_specs.is_empty() {
            resolve_fixture_cells(
                pf,
                f,
                l,
                base_col,
                has_red,
                time,
                cell_specs,
                cell_looks.and_then(|m| m.get(&f.id)).map(|v| v.as_slice()),
                pmeta.map_or(&[], |m| m.meshes.emitters.as_slice()),
            )
        } else {
            Vec::new()
        };

        if tungsten {
            for cell in &mut resolved_cells {
                cell.rgb = optics::apply_tungsten_amber_drift(cell.rgb, cell.dim);
                cell.lit = cell.rgb.iter().any(|&c| c > 7);
            }
        }
        r.fixture_body(&FixtureBody {
            shape, body, pos: f.pos, rot: f.rot, head, dir, right, lens: lens_color,
            meshes: pmeta.map(|m| &m.meshes).filter(|m| !m.parts.is_empty()),
            cells, cell_specs, resolved_cells: &resolved_cells,
            id: f.id, lit: emitted > 0.03, fx: l.fx, time,
            has_ring, ring_fx, ring_rgb, strip_fx, vu,
        });

        let phase = phases.get(&f.id).copied().unwrap_or_default();
        let spread_rad = optics::spread(kind, &o);
        let base_transmission = optics::transmission(&o);
        if let Some(lights) = light_candidates.as_deref_mut() {
            // Reuse the emitted colour after dimming, tungsten drift and per-cell effects.
            let rgb = if resolved_cells.is_empty() {
                linear_rgb(col)
            } else {
                let mut sum = [0.; 3];
                for cell in &resolved_cells {
                    let c = linear_rgb(cell.rgb);
                    for k in 0..3 { sum[k] += c[k]; }
                }
                sum.map(|x| x / resolved_cells.len() as f32)
            };
            let rgb = optics::apply_cto_linear(rgb, o.cto, pf.color_temp_k);
            let lumens = o.lumens * base_transmission;
            let energy = light_brightness(rgb);
            if energy > 0.001 {
                let mut pos = f.pos + dir * 1.4;
                pos.y = pos.y.max(s.height + 0.45);
                lights.push(StageLight {
                    pos, rgb: Some(rgb), weight: (lumens / 18000.).sqrt().clamp(0.25, 1.4),
                    flux: lumens * energy, separation: 1.,
                });
            }
        }

        if !resolved_cells.is_empty() {
            let any_cell_emits = resolved_cells
                .iter()
                .any(|c| c.rgb.iter().copied().max().unwrap_or(0) > 2);
            if !any_cell_emits {
                continue;
            }
            let n_cells = resolved_cells.len();
            let has_sub_head = resolved_cells.iter().any(|c| c.mount == CellMount::SubHead);
            let mut cell_beams: Vec<(V, V, V, f32, [u8; 3], f32, f32, f32)> = Vec::new();
            if n_cells <= MAX_VOLUMETRIC_CELL_CONES || has_sub_head {
                let cap = if has_sub_head { n_cells.min(32) } else { n_cells };
                let cone_scale = if cap > 1 {
                    1.0 / (cap as f32).powf(0.35)
                } else {
                    1.0
                };
                for c in resolved_cells.iter().take(cap) {
                    if c.rgb.iter().copied().max().unwrap_or(0) <= 2 {
                        continue;
                    }
                    let c_spread = if let Some(z) = c.zoom_override {
                        let sub_l = Program { zoom: z, ..l };
                        let co = pmeta.map_or_else(|| optics::optics(pf, &sub_l), |m| m.optics(pf, &sub_l));
                        optics::spread(kind, &co)
                    } else {
                        spread_rad
                    };
                    cell_beams.push((
                        c.world_pos + c.world_dir * 0.002,
                        c.world_dir,
                        c.world_right,
                        c.radius * 0.9,
                        c.rgb,
                        o.lumens / n_cells as f32,
                        base_transmission * cone_scale,
                        c_spread,
                    ));
                }
            } else {
                // High-density bar/wash (> 16 cells): render all N emissive cells on the body
                // while grouping volumetric cones <= 16 to protect the P4 GPU budget.
                let cone_scale = 1.0 / (MAX_VOLUMETRIC_CELL_CONES as f32).powf(0.35);
                for g in 0..MAX_VOLUMETRIC_CELL_CONES {
                    let s0 = g * n_cells / MAX_VOLUMETRIC_CELL_CONES;
                    let s1 = (g + 1) * n_cells / MAX_VOLUMETRIC_CELL_CONES;
                    if s0 >= s1 {
                        continue;
                    }
                    let slice = &resolved_cells[s0..s1];
                    let mut w_sum = 0.0f32;
                    let mut pos_sum = V::default();
                    let mut dir_sum = V::default();
                    let mut right_sum = V::default();
                    let mut rgb_sum = [0.0f32; 3];
                    let mut max_r = 0.0f32;
                    for c in slice {
                        let pk = c.rgb.iter().copied().max().unwrap_or(0) as f32 / 255.0;
                        if pk <= 0.01 {
                            continue;
                        }
                        w_sum += pk;
                        pos_sum = pos_sum + c.world_pos * pk;
                        dir_sum = dir_sum + c.world_dir * pk;
                        right_sum = right_sum + c.world_right * pk;
                        for ch in 0..3 {
                            rgb_sum[ch] += c.rgb[ch] as f32;
                        }
                        max_r = max_r.max(c.radius);
                    }
                    if w_sum <= 0.01 {
                        continue;
                    }
                    let count = slice.len() as f32;
                    let g_origin = pos_sum * (1.0 / w_sum);
                    let g_axis = if dir_sum.len() > 1e-4 {
                        dir_sum.unit()
                    } else {
                        slice[0].world_dir
                    };
                    let g_right_raw = if right_sum.len() > 1e-4 {
                        right_sum.unit()
                    } else {
                        slice[0].world_right
                    };
                    let ortho = g_right_raw - g_axis * g_right_raw.dot(g_axis);
                    let g_right = if ortho.len() > 1e-4 {
                        ortho.unit()
                    } else {
                        slice[0].world_right
                    };
                    let span = (slice.last().unwrap().world_pos - slice[0].world_pos).len();
                    let g_near = (max_r * 0.9).max(span * 0.35);
                    let g_col = rgb_sum.map(|x| (x / count).clamp(0.0, 255.0) as u8);
                    if g_col.iter().copied().max().unwrap_or(0) <= 2 {
                        continue;
                    }
                    cell_beams.push((
                        g_origin + g_axis * 0.002,
                        g_axis,
                        g_right,
                        g_near,
                        g_col,
                        o.lumens * (count / n_cells as f32),
                        base_transmission * cone_scale,
                        spread_rad,
                    ));
                }
            }

            let flare_scale = 1.0 / (cell_beams.len().max(1) as f32).sqrt();
            let first_ray = rays.len();
            for (c_origin, c_dir, c_right, c_near, c_col, c_lumens, c_trans, c_spread) in cell_beams {
                let c_emitted = c_col.iter().copied().max().unwrap_or(0) as f32 / 255.0;
                if c_emitted > 0.03 {
                    let to_eye = r.pj.eye - c_origin;
                    let dist_eye = to_eye.len().max(0.1);
                    let facing = (to_eye * (1.0 / dist_eye)).dot(c_dir);
                    if is_gpu && facing > -0.15 && r.lens_flare > 0.01 {
                        let peak = c_col.into_iter().max().unwrap_or(1).max(1) as f32;
                        let c_norm = c_col.map(|x| x as f32 / peak);
                        let f_clamped = facing.clamp(0.0, 1.0);
                        let side_halo = (facing + 0.15).clamp(0.0, 1.0) * 0.24;
                        let direct_glare = f_clamped.powf(if core { 2.2 } else { 1.4 })
                            * if core { 1.45 } else { 0.85 };
                        let glare = c_emitted * (side_halo + direct_glare) * r.lens_flare * flare_scale;
                        let haze_scale = 0.78 + 0.58 * show.stage.haze;
                        let facing_scale = 0.86 + 0.34 * f_clamped;
                        gpu_sprites.push(GpuSprite {
                            pos: c_origin + c_dir * 0.02,
                            radius: (c_near * if core { 6.5 } else { 4.2 } * haze_scale * facing_scale)
                                .clamp(0.14, 1.45),
                            color: c_norm,
                            alpha: glare,
                            additive: true,
                            kind: flare_kind,
                            seed: f_clamped,
                        });
                    }
                }
                let beam = Beam {
                    origin: c_origin,
                    axis: c_dir,
                    right: c_right,
                    near: c_near,
                    slope: (c_spread * 0.5).tan(),
                    color: c_col,
                    transmission: c_trans,
                    haze: hz,
                    core,
                    frost: o.frost,
                    gobo: o.shape(time),
                    gobo_shift: 0.,
                    angle: o.angle(phase, time),
                    custom: pmeta.map_or_else(|| optics::slot_image(pf, l.gobo), |m| m.slot_image(pf, l.gobo)).cloned(),
                    pool_gain: if core { 1.4 } else { 0.9 },
                    lumens: c_lumens,
                    spread_rad: c_spread,
                    focus: o.focus,
                    cto: o.cto,
                    color_temp_k: pf.color_temp_k,
                    profile_power: optics::profile_power(&o),
                    animation: if l.animation == 0 { -1. } else { phase.animation },
                    color_split: o.color_split,
                    color_secondary: o.color_secondary,
                    shutter_blades: o.shutter_blades,
                    shutter_rot: o.shutter_rot,
                };
                if o.prism && moving && n_cells <= 4 {
                    if let Some(amount) = l.prism_mix.filter(|v| *v < 1.) {
                        let mut direct = beam.clone();
                        direct.transmission *= 1. - amount;
                        rays.push(direct);
                    }
                    let count = f32::from(o.prism_rays);
                    for facet in 0..o.prism_rays {
                        let a = o.prism_angle.unwrap_or(phase.prism);
                        let mut ray = if pf.physics.linear_prism {
                            beam.facet(a, (2. * f32::from(facet) / (count - 1.) - 1.) * o.prism_spread)
                        } else {
                            beam.facet(a + f32::from(facet) * TAU / count, o.prism_spread)
                        };
                        ray.transmission *= l.prism_mix.unwrap_or(1.) / count;
                        rays.push(ray);
                    }
                } else {
                    rays.push(beam);
                }
            }
            if let Some((left, right_s, t)) = l.gobo_transit.filter(|_| is_gpu) {
                let set_slot = |ray: &mut Beam, byte, shift| {
                    let sub_l = Program { gobo: byte, ..l };
                    let slot = pmeta.map_or_else(|| optics::optics(pf, &sub_l), |m| m.optics(pf, &sub_l));
                    ray.gobo = slot.shape(time);
                    ray.custom = pmeta.map_or_else(|| optics::slot_image(pf, byte), |m| m.slot_image(pf, byte)).cloned();
                    ray.gobo_shift = shift;
                    ray.transmission *= optics::transmission(&slot) / base_transmission.max(1e-4);
                };
                for i in first_ray..rays.len() {
                    let mut next = rays[i].clone();
                    set_slot(&mut rays[i], left, t);
                    set_slot(&mut next, right_s, t - 1.);
                    rays.push(next);
                }
            }
            continue;
        }

        if emitted <= 0.01 { continue; }

        // Add lens flare / glare when lit fixture faces camera
        if emitted > 0.03 {
            let to_eye = r.pj.eye - origin;
            let dist_eye = to_eye.len().max(0.1);
            let facing = (to_eye * (1.0 / dist_eye)).dot(dir);
            if is_gpu {
                if facing > -0.15 && r.lens_flare > 0.01 {
                    let peak = col.into_iter().max().unwrap_or(1).max(1) as f32;
                    let c_norm = col.map(|c| c as f32 / peak);
                    let f_clamped = facing.clamp(0.0, 1.0);
                    let side_halo = (facing + 0.15).clamp(0.0, 1.0) * 0.24;
                    let direct_glare = f_clamped.powf(if core { 2.2 } else { 1.4 }) * if core { 1.45 } else { 0.85 };
                    let glare = emitted * (side_halo + direct_glare) * r.lens_flare;
                    let haze_scale = 0.78 + 0.58 * show.stage.haze;
                    let facing_scale = 0.86 + 0.34 * f_clamped;
                    gpu_sprites.push(GpuSprite {
                        pos: origin + dir * 0.02,
                        radius: (body.lens * if core { 7.4 } else { 5.0 } * haze_scale * facing_scale).clamp(0.22, 1.65),
                        color: c_norm,
                        alpha: glare,
                        additive: true,
                        kind: flare_kind,
                        seed: f_clamped,
                    });
                }
            } else if facing > 0.02 && r.drawing.is_none() && matches!(shape, Shape::Mover { .. } | Shape::Par | Shape::Can | Shape::Followspot | Shape::Blinder { .. }) {
                let peak = col.into_iter().max().unwrap_or(1).max(1) as f32;
                let c_norm = col.map(|c| c as f32 / peak);
                if let Some(pt) = r.pj.project(origin) {
                    let radius_px = (body.lens * r.pj.focal / pt.z * 2.8).clamp(3.0, 38.0);
                    glows.push(LensGlow {
                        cx: pt.x,
                        cy: pt.y,
                        z: pt.z,
                        radius_px,
                        color: c_norm,
                        energy: emitted * if core { 0.48 } else { 0.28 },
                    });
                }
            }
        }

        let beam = Beam {
            origin,
            axis: dir,
            right,
            near: body.lens * 0.9,
            slope: (spread_rad * 0.5).tan(),
            color: col,
            transmission: base_transmission,
            haze: hz,
            core,
            frost: o.frost,
            gobo: o.shape(time),
            gobo_shift: 0.,
            angle: o.angle(phase, time),
            custom: pmeta.map_or_else(|| optics::slot_image(pf, l.gobo), |m| m.slot_image(pf, l.gobo)).cloned(),
            pool_gain: if core { 1.4 } else { 0.9 },
            lumens: o.lumens,
            spread_rad,
            focus: o.focus,
            cto: o.cto,
            color_temp_k: pf.color_temp_k,
            profile_power:optics::profile_power(&o),
            animation:if l.animation==0{-1.}else{phase.animation},
            color_split: o.color_split,
            color_secondary: o.color_secondary,
            shutter_blades: o.shutter_blades,
            shutter_rot: o.shutter_rot,
        };
        let first_ray=rays.len();
        if o.prism && moving {
            if let Some(amount)=l.prism_mix.filter(|v|*v<1.){
                let mut direct=beam.clone();
                direct.transmission*=1.-amount;
                rays.push(direct);
            }
            let count = f32::from(o.prism_rays);
            for facet in 0..o.prism_rays {
                let a=o.prism_angle.unwrap_or(phase.prism);
                let mut ray=if pf.physics.linear_prism{
                    beam.facet(a,(2.*f32::from(facet)/(count-1.)-1.)*o.prism_spread)
                }else{beam.facet(a+f32::from(facet)*TAU/count,o.prism_spread)};
                ray.transmission*=l.prism_mix.unwrap_or(1.)/count;
                rays.push(ray);
            }
        } else {
            rays.push(beam);
        }
        if let Some((left,right,t))=l.gobo_transit.filter(|_|is_gpu){
            let set_slot=|ray:&mut Beam,byte,shift|{
                let sub_l = Program { gobo: byte, ..l };
                let slot=pmeta.map_or_else(|| optics::optics(pf, &sub_l), |m| m.optics(pf, &sub_l));
                ray.gobo=slot.shape(time);
                ray.custom=pmeta.map_or_else(|| optics::slot_image(pf, byte), |m| m.slot_image(pf, byte)).cloned();
                ray.gobo_shift=shift;
                ray.transmission*=optics::transmission(&slot)/optics::transmission(&o);
            };
            for i in first_ray..rays.len(){
                let mut next=rays[i].clone();
                set_slot(&mut rays[i],left,t);
                set_slot(&mut next,right,t-1.);
                rays.push(next);
            }
        }
    }

    if is_gpu {
        let t_ray0 = cpu_timing.then(std::time::Instant::now);
        let gpu_beams = prepare_gpu_beams(r, &rays, s, light::shadow_budget(s.shadow_quality, reduced_quality));
        if let (Some(t0), Some(t1), Some(t2)) = (t_led0, t_fix0, t_ray0) {
            let t3 = std::time::Instant::now();
            CPU_SUB_TIMING_LAST.with(|c| {
                c.set(CpuSubTimings {
                    led_art_ms: t1.duration_since(t0).as_secs_f64() * 1000.0,
                    fixtures_tess_ms: t2.duration_since(t1).as_secs_f64() * 1000.0,
                    raycast_shadow_ms: t3.duration_since(t2).as_secs_f64() * 1000.0,
                });
            });
        }
        return Some((gpu_beams, gpu_sprites, gpu_lasers));
    }
    r.render_lights(&rays, &glows, &lasers, &puffs, s, reduced_quality);
    None
}

fn jitter(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.
}

#[derive(Clone, Copy)]
struct LaserParams {
    pattern_idx: usize,
    color_idx: usize,
    has_color_override: bool,
    size: f32,
    rot_x: f32,
    rot_y: f32,
    wave: f32,
}

fn find_chan_byte(pf: &Profile, f: &Fixture, attr: &str, label_sub: &str) -> Option<u8> {
    for (i, ch) in pf.channels.iter().enumerate() {
        let lbl = pf.labels.get(i).map(String::as_str).unwrap_or("");
        if ch.eq_ignore_ascii_case(attr) || (!label_sub.is_empty() && lbl.to_ascii_lowercase().contains(label_sub)) {
            if let Some(&v) = f.channels.get(&i) {
                return Some(v);
            }
        }
    }
    None
}

fn extract_laser_params(pf: &Profile, f: &Fixture, l: &Program) -> LaserParams {
    let pat_byte = find_chan_byte(pf, f, "pattern", "pattern");
    let pattern_idx = pat_byte.map_or(l.gobo as usize % optics::LASER_PATTERNS.len(), |b| (b as usize * optics::LASER_PATTERNS.len()) / 256);
    let col_byte = find_chan_byte(pf, f, "colorWheel", "color").or_else(|| find_chan_byte(pf, f, "", "colour"));
    let (color_idx, has_color_override) = match col_byte {
        Some(b) => ((b as usize * 52) / 256, true),
        None => (l.fx % 52, false),
    };
    let size = find_chan_byte(pf, f, "size", "size").map_or((0.7 + l.zoom * 0.9).clamp(0.3, 1.8), |b| (b as f32 / 128.0).clamp(0.2, 2.0));
    let rot_x = find_chan_byte(pf, f, "rotation", "rotation").map_or(l.gobo_rot as f32 / 255.0 * TAU, |b| b as f32 / 255.0 * TAU) + l.pan.to_radians() * 0.5;
    let rot_y = l.tilt.to_radians() * 0.5;
    let wave = find_chan_byte(pf, f, "speed", "speed").map_or(l.size.clamp(0.1, 1.0), |b| b as f32 / 255.0);
    LaserParams { pattern_idx, color_idx, has_color_override, size, rot_x, rot_y, wave }
}

fn extract_ring_params(pf: &Profile, f: &Fixture, l: &Program, fallback_col: [u8; 3]) -> (usize, [u8; 3]) {
    let mut ring_fx = l.fx % 16;
    if let Some(b) = find_chan_byte(pf, f, "ringEffect", "ring effect").or_else(|| find_chan_byte(pf, f, "", "ring fx")) {
        if !pf.ring_slots.is_empty() {
            if let Some((idx, _)) = pf.ring_slots.iter().enumerate().filter(|(_, (v, _))| *v <= b).max_by_key(|(_, (v, _))| *v) {
                ring_fx = idx % 16;
            }
        } else {
            ring_fx = (b as usize / 16) % 16;
        }
    }
    let rr = find_chan_byte(pf, f, "ringRed", "ring red");
    let rg = find_chan_byte(pf, f, "ringGreen", "ring green");
    let rb = find_chan_byte(pf, f, "ringBlue", "ring blue");
    let ring_rgb = match (rr, rg, rb) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => if fallback_col == [0, 0, 0] { l.rgb } else { fallback_col },
    };
    (ring_fx, ring_rgb)
}

fn extract_strip_fx(pf: &Profile, f: &Fixture, l: &Program) -> usize {
    if let Some(b) = find_chan_byte(pf, f, "lineFx", "white line").or_else(|| find_chan_byte(pf, f, "", "line fx")) {
        return (b as usize * 10) / 256;
    }
    l.fx % 10
}

/// Draws what an effect machine emits: laser fans, fog and haze clouds, CO2 columns, confetti, spark fountains, flames.
#[allow(clippy::too_many_arguments)]
fn effect(
    r: &mut Surface,
    stage: &Stage,
    kind: &str,
    pos: V,
    rot: V,
    rgb: [u8; 3],
    on: f32,
    time: f32,
    id: u32,
    laser_cfg: LaserParams,
    lasers: &mut Vec<LaserRay>,
    puffs: &mut Vec<VolPuff>,
    mut gpu_lasers: Option<&mut Vec<GpuLaser>>,
    mut gpu_sprites: Option<&mut Vec<GpuSprite>>,
) {
    let up = v(0., 1., 0.);
    let nozzle = pos + v(0., 0.14, 0.);
    let mix = |c: [u8; 3], k: f32| c.map(|x| (x as f32 * k).min(255.) as u8);
    let volumetric = r.drawing.is_none();
    let rig_scale = (stage.rig / 6.5).clamp(1.0, 2.8);

    match kind {
        "Laser" => {
            if volumetric && gpu_lasers.is_none() && stage.haze <= 0. { return; }
            let dir = (v(0., 0., 1.).rotate(rot) + up * 0.48).unit();
            let side = dir.cross(up).unit();
            let lift = side.cross(dir).unit();
            let pattern_rays = optics::laser_pattern_rays(
                laser_cfg.pattern_idx,
                laser_cfg.color_idx,
                laser_cfg.size,
                laser_cfg.rot_x,
                laser_cfg.rot_y,
                laser_cfg.wave,
                time,
            );
            let use_user_rgb = !laser_cfg.has_color_override && laser_cfg.color_idx == 0 && rgb != [255; 3] && rgb.iter().any(|c| *c >= 24);
            let reach = if gpu_lasers.is_some() { (stage.rig * 4.2).max(16.0) * on.max(0.45) } else { 10.0 * on.max(0.4) };
            let gpu = gpu_lasers.is_some();
            let seed = (id % 97) as f32 * 0.37;
            let air = (stage.haze * 2.).clamp(0., 1.);
            let mut previous: Option<([f32; 2], V, [f32; 3])> = None;
            for (i, (pt, pat_col)) in pattern_rays.into_iter().enumerate() {
                let colour = if use_user_rgb { rgb } else { pat_col };
                let color = colour.map(|x| x as f32 / 255.);
                let mut ray = (dir + side * (pt[0] * 0.72) + lift * (pt[1] * 0.52)).unit();
                let mut origin = nozzle;
                let mut remaining = reach;
                let mut energy = if gpu { 0.85 + 0.85 * on } else { 0.6 + 0.55 * on };
                for bounce in 0..=8 {
                    let hit = light::intersect_laser(r, stage, origin, ray, remaining);
                    let end = origin + ray * hit.map_or(remaining, |h| h.0);
                    if let Some(gl) = gpu_lasers.as_deref_mut() {
                        if bounce == 0 {
                            if let Some((prev, tip, tint)) = previous {
                                if air > 0. && (pt[0] - prev[0]).hypot(pt[1] - prev[1]) < 0.65 {
                                    gl.push(GpuLaser {
                                        a: nozzle, b: tip, c: end, glow_r: 0.01, color: tint,
                                        energy: (0.65 + 0.55 * on) * 0.85 * air, sheet: true, seed,
                                    });
                                }
                            } else if let Some(gs) = gpu_sprites.as_deref_mut() {
                                gs.push(GpuSprite {
                                    pos: nozzle, radius: 0.35 * rig_scale.sqrt(), color,
                                    alpha: 0.85 * on, additive: true, kind: 0, seed: 0.,
                                });
                            }
                            previous = Some((pt, end, color));
                        }
                        if air > 0. {
                            gl.push(GpuLaser {
                                a: origin, b: end, c: end, glow_r: (0.042 * rig_scale.sqrt()).clamp(0.04, 0.085),
                                color, energy: energy * air, sheet: false,
                                seed: seed + i as f32 * 0.21 + bounce as f32 * 0.07,
                            });
                        }
                    } else if volumetric {
                        lasers.push(LaserRay { a: origin, b: end, core_r: 0.011, glow_r: 0.048, color, energy });
                    } else {
                        r.rod(origin, end, 0.012, mix(colour, energy.min(1.)), id);
                    }
                    let Some((dist, normal, reflectance)) = hit else { break };
                    // Offset toward the incident side so depth testing keeps the contact visible.
                    let contact = end + normal * 0.01;
                    if let Some(gs) = gpu_sprites.as_deref_mut() {
                        let pixel = (r.pj.eye - end).len() / r.pj.focal;
                        gs.push(GpuSprite {
                            pos: contact, radius: (1.6 * pixel).clamp(0.035, 0.085), color,
                            alpha: 4.2 * on * energy, additive: true, kind: 0, seed: 0.,
                        });
                    }
                    remaining -= dist;
                    energy *= reflectance;
                    if reflectance <= 0.01 || energy < 0.03 || remaining < 0.02 { break; }
                    ray = (ray - normal * (2. * ray.dot(normal))).unit();
                    origin = contact;
                }
            }
        }
        "Fog machine" | "Hazer" => {
            let reach = if kind == "Hazer" { 1.4 } else { 2.8 } * rig_scale.min(2.0) * on;
            let ahead = v(0., 0., 1.).rotate(rot);
            let right = v(1., 0., 0.).rotate(rot);
            for i in 0..18u32 {
                let t = ((i as f32 + jitter(i) * 0.8) / 18. + time * 0.08) % 1.;
                let side = (jitter(i + 31) - 0.5) * 1.4 * t;
                let c = nozzle + ahead * (t * reach) + up * (t * 0.6 * rig_scale.sqrt() + (jitter(i + 7) - 0.3) * 0.3 * t) + right * side;
                let rad = (0.10 + t * 0.38) * rig_scale.sqrt() * on.max(0.3);
                if let Some(gs) = gpu_sprites.as_deref_mut() {
                    let lum = (0.74 + jitter(i + 3) * 0.16 - t * 0.12).clamp(0.4, 0.92);
                    gs.push(GpuSprite {
                        pos: c,
                        radius: rad * 1.75,
                        color: [lum, lum, (lum + 0.04).min(1.0)],
                        alpha: 0.34 * (1.0 - t * 0.55) * on.max(0.35),
                        additive: false,
                        kind: 1,
                        seed: jitter(id.wrapping_add(i)) * 12.0,
                    });
                } else if volumetric {
                    if let Some(pt) = r.pj.project(c) {
                        let radius_px = (rad * 1.55 * r.pj.focal / pt.z).clamp(2.0, 140.0);
                        let lum = (0.72 + jitter(i + 3) * 0.16 - t * 0.12).clamp(0.4, 0.92);
                        puffs.push(VolPuff {
                            cx: pt.x,
                            cy: pt.y,
                            z: pt.z,
                            radius_px,
                            color: [lum, lum, (lum + 0.04).min(1.0)],
                            alpha: 0.36 * (1.0 - t * 0.55) * on.max(0.35),
                            additive: false,
                        });
                    }
                } else {
                    let g = (170. + jitter(i + 3) * 50. - t * 30.) as u8;
                    r.tube(c - up * rad * 0.6, c + up * rad * 0.6, rad * 0.7, rad, [g, g, g.saturating_add(8)], [g, g, g.saturating_add(8)], id, 8);
                }
            }
        }
        "CO2 jet" => {
            if let Some(gs) = gpu_sprites.as_deref_mut() {
                let h = 5.5 * rig_scale * on;
                for i in 0..26u32 {
                    let t = (i as f32 + 0.45) / 26.0;
                    let jet_stream = ((time * 18.0 + i as f32 * 1.9).sin()) * 0.06 * rig_scale * t;
                    let drift = (jitter(id ^ i.wrapping_mul(31)) - 0.5) * 0.35 * rig_scale * t * t;
                    let c = nozzle + up * (h * t) + v(jet_stream + drift, 0., jet_stream * 0.7 - drift * 0.6);
                    let rad = (0.12 + t * (0.62 * on + 0.14)) * rig_scale.powf(0.8);
                    gs.push(GpuSprite {
                        pos: c,
                        radius: rad * 1.65,
                        color: [0.90, 0.95, 1.0],
                        alpha: (0.68 - t * 0.42).clamp(0.14, 0.78),
                        additive: false,
                        kind: 1,
                        seed: (i as f32) * 0.73 + jitter(id) * 5.0,
                    });
                }
            } else if volumetric {
                let h = 5.5 * on;
                for i in 0..14u32 {
                    let t = (i as f32 + 0.5) / 14.0;
                    let wobble = ((time * 18.0 + i as f32 * 1.7).sin()) * 0.04 * t;
                    let c = nozzle + up * (h * t) + v(wobble, 0., wobble * 0.7);
                    let rad = 0.11 + t * (0.48 * on + 0.08);
                    if let Some(pt) = r.pj.project(c) {
                        let radius_px = (rad * 1.45 * r.pj.focal / pt.z).clamp(2.0, 180.0);
                        puffs.push(VolPuff {
                            cx: pt.x,
                            cy: pt.y,
                            z: pt.z,
                            radius_px,
                            color: [0.92, 0.95, 1.0],
                            alpha: 0.52 * (1.0 - t * 0.55),
                            additive: false,
                        });
                    }
                }
            } else {
                let h = 5.5 * on;
                r.tube(nozzle, nozzle + up * h, 0.08, 0.55 * on + 0.1, [232, 238, 246], [246, 248, 252], id, 12);
            }
        }
        "Confetti" => {
            let h = 6. * rig_scale.min(2.0) * on;
            for i in 0..60u32 {
                let t = (jitter(i) + time * 0.25) % 1.;
                let ang = jitter(i + 999) * TAU;
                let spread = t * 1.8 * rig_scale.min(2.0);
                let p = nozzle + up * (h * (1. - (1. - t) * (1. - t))) + v(ang.cos() * spread, 0., ang.sin() * spread);
                let c = [[255, 64, 96], [255, 214, 40], [60, 180, 255], [120, 255, 120], [255, 255, 255]][(i % 5) as usize];
                if volumetric {
                    let r_rot = v(time * 3. + i as f32, i as f32, 0.);
                    let sc = 0.032 * rig_scale.sqrt();
                    let u = v(sc, 0., 0.).rotate(r_rot);
                    let w = v(0., sc, 0.).rotate(r_rot);
                    r.quad([p - u - w, p + u - w, p + u + w, p - u + w], c, id);
                } else {
                    r.box3(p, v(0.05, 0.05, 0.012), v(time * 3. + i as f32, i as f32, 0.), c, id);
                }
            }
        }
        "Spark machine" => {
            let h = 5.0 * rig_scale.min(2.1) * on;
            if let Some(gs) = gpu_sprites.as_deref_mut() {
                gs.push(GpuSprite {
                    pos: nozzle + up * 0.10,
                    radius: 0.32 * rig_scale.sqrt(),
                    color: [1.0, 0.72, 0.18],
                    alpha: 0.42 * on,
                    additive: true,
                    kind: 0,
                    seed: 0.0,
                });
                for i in 0..72u32 {
                    let peak = h * (0.38 + 0.62 * jitter(i + 11));
                    let speed = (2. * 9.81 * peak).sqrt();
                    let flight = 2. * speed / 9.81;
                    let t = (jitter(i ^ id) + time / flight).rem_euclid(1.);
                    let (sn, cs) = (jitter(i + 77) * TAU).sin_cos();
                    let drift = v(cs, 0., sn) * (speed * (0.025 + 0.085 * jitter(i + 55)));
                    let velocity = drift + up * (speed * (1. - 2. * t));
                    let vx = velocity.dot(r.pj.right);
                    let vy = velocity.dot(r.pj.up);
                    gs.push(GpuSprite {
                        pos: nozzle + drift * (flight * t) + up * (4. * peak * t * (1. - t)),
                        radius: 0.035 + 0.011 * vx.hypot(vy),
                        color: [1., 1. - 0.5 * t, (1. - t) * (1. - t)],
                        alpha: 3.2 * on * (1. - t * t * t),
                        additive: true,
                        kind: 4,
                        seed: vy.atan2(vx),
                    });
                }
                return;
            }
            for i in 0..40u32 {
                let t = (jitter(i ^ id) + time * 1.75) % 1.;
                let ang = jitter(i + 77) * TAU;
                let lean = jitter(i + 55) * 0.30;
                let a = nozzle + up * (h * t) + v(ang.cos(), 0., ang.sin()) * (lean * t * h * 0.32);
                let b = a + up * (0.20 * rig_scale.sqrt());
                if volumetric {
                    lasers.push(LaserRay {
                        a,
                        b,
                        core_r: 0.010,
                        glow_r: 0.030,
                        color: [1.0, (0.72 + 0.18 * (1. - t)), 0.02],
                        energy: 1.4 * (1. - t * 0.35),
                    });
                } else {
                    r.rod(a, b, 0.012, [255, (200. + 55. * (1. - t)) as u8, (120. * (1. - t)) as u8], id);
                }
            }
        }
        "Flame machine" => {
            if gpu_sprites.is_some() {
                let h = 3.6 * rig_scale * on * (0.86 + 0.14 * (time * 21.).sin());
                if let Some(gs) = gpu_sprites.as_deref_mut() {
                    // Warm ground & nozzle light bounce
                    gs.push(GpuSprite {
                        pos: nozzle + up * (0.25 * rig_scale),
                        radius: 1.35 * rig_scale * on.sqrt(),
                        color: [1.0, 0.42, 0.06],
                        alpha: 0.72 * on,
                        additive: true,
                        kind: 0,
                        seed: 0.0,
                    });
                    // Multi-layered turbulent flame tongues
                    for i in 0..22u32 {
                        let t = (i as f32 + 0.4) / 22.0;
                        let sway_x = (time * 14.0 + i as f32 * 1.1 + jitter(id)).sin() * 0.14 * rig_scale * t;
                        let sway_z = (time * 11.0 + i as f32 * 1.7).cos() * 0.10 * rig_scale * t;
                        let c = nozzle + up * (h * t) + v(sway_x, 0., sway_z);
                        let envelope = (1.0 - (t - 0.36).abs() * 1.15).clamp(0.28, 1.0);
                        let rad = (0.24 + 0.38 * envelope) * rig_scale * on.max(0.35);
                        gs.push(GpuSprite {
                            pos: c,
                            radius: rad * 1.4,
                            color: [1.0, (0.68 - t * 0.35).max(0.22), 0.04],
                            alpha: (1.55 - t * 0.65) * on,
                            additive: true,
                            kind: 2,
                            seed: jitter(id.wrapping_add(i)) * 10.0 + i as f32 * 0.41,
                        });
                    }
                }
                if let Some(gl) = gpu_lasers.as_deref_mut() {
                    for i in 0..14u32 {
                        let t = (jitter(i + 200 ^ id) + time * 1.35) % 1.0;
                        let ang = jitter(i + 333) * TAU;
                        let drift = 0.45 * rig_scale * t;
                        let a = nozzle + up * (h * (0.35 + t * 0.95)) + v(ang.cos() * drift, 0., ang.sin() * drift);
                        let b = a + up * (0.14 * rig_scale.sqrt());
                        gl.push(GpuLaser {
                            a,
                            b,
                            c: b,
                            glow_r: 0.028 * rig_scale.sqrt(),
                            color: [1.0, 0.55, 0.08],
                            energy: 1.5 * (1.0 - t) * on,
                            sheet: false,
                            seed: i as f32,
                        });
                    }
                }
            } else {
                let h = 3.2 * on * (0.85 + 0.15 * (time * 23.).sin());
                if volumetric {
                    for i in 0..10u32 {
                        let t = (i as f32 + 0.5) / 10.0;
                        let sway = (time * 16.0 + i as f32 * 1.1).sin() * 0.05 * t;
                        let c = nozzle + up * (h * t) + v(sway, 0., sway * 0.5);
                        let envelope = (1.0 - (t - 0.32).abs() * 1.25).clamp(0.25, 1.0);
                        let rad = (0.16 + 0.20 * envelope) * on.max(0.3);
                        if let Some(pt) = r.pj.project(c) {
                            let radius_px = (rad * 1.5 * r.pj.focal / pt.z).clamp(3.0, 140.0);
                            puffs.push(VolPuff {
                                cx: pt.x,
                                cy: pt.y,
                                z: pt.z,
                                radius_px,
                                color: [1.0, (0.58 - t * 0.36).max(0.18), 0.01],
                                alpha: 1.45 * (1.0 - t * 0.45),
                                additive: true,
                            });
                        }
                    }
                } else {
                    r.tube(nozzle, nozzle + up * (h * 0.6), 0.12, 0.28, [255, 120, 20], [255, 200, 60], id, 12);
                    r.tube(nozzle + up * (h * 0.6), nozzle + up * h, 0.28, 0.03, [255, 176, 40], [255, 236, 140], id, 12);
                }
            }
        }
        _ => {}
    }
}

/// What a fixture's housing looks like on stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Mover { wash: bool, beam: bool, profile: bool },
    Followspot,
    Blinder { cells: usize },
    LedTube,
    Scanner,
    StrobeStrip,
    Par,
    Can,
    Bar,
    Panel { cells: usize },
    Tile,
}
fn fixture_shape(pf: &Profile, kind: optics::Kind, moving: bool) -> Shape {
    let name = pf.name.to_ascii_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|s| name.contains(s) || pf.kind.eq_ignore_ascii_case(s));
    if kind == optics::Kind::Scanner {
        return Shape::Scanner;
    }
    let ellipsoidal = has(&["ellipsoidal", "leko", "source four", "source 4", "sourcefour"]);
    if has(&["followspot", "follow spot"]) || (ellipsoidal && !pf.channels.iter().any(|c| c == "pan")) {
        return Shape::Followspot;
    }
    if has(&["blinder", "molefay", "mole fay", "brute", "2-lite", "4-lite", "8-lite"]) {
        let cells = name.split(|c: char| !c.is_ascii_alphanumeric()).find_map(|word| match word {
            "8" | "8lite" => Some(8), "4" | "4lite" => Some(4), "2" | "2lite" => Some(2), _ => None,
        }).unwrap_or_else(|| pf.channels.iter().filter(|c| *c == "dimmer").count().clamp(2, 8));
        return Shape::Blinder { cells };
    }
    if !moving && has(&["tube", "led tube", "pixel tube", "astera", "titan"]) { return Shape::LedTube; }
    if pf.kind.eq_ignore_ascii_case("Strobe")
        || (name.contains("strobe") && (name.contains("strip") || (pf.channels.iter().any(|c| c == "white") && pf.channels.iter().any(|c| c == "red"))))
    {
        return Shape::StrobeStrip;
    }
    if moving {
        let profile = ellipsoidal || has(&["profile", "framing"]);
        let beam = !profile && (kind == optics::Kind::Beam || has(&["sharpy", "megapointe", "beam"]));
        let wash = !profile && !beam && (has(&["wash", "aura", "bee-eye", "b-eye"])
            || (!has(&["spot"]) && pf.channels.iter().any(|c| c == "red")
                && !pf.channels.iter().any(|c| c == "gobo" || c == "colorWheel")));
        return Shape::Mover { wash, beam, profile };
    }
    if name.contains("floor") { return Shape::Tile; }
    if pf.kind == "Pixel bar" || name.contains(" bar") { return Shape::Bar; }
    if name.contains("cob") { return Shape::Panel { cells: 2 }; }
    if name.contains("strobe") && !pf.channels.iter().any(|c| c == "red") { return Shape::Panel { cells: 0 }; }
    if kind == optics::Kind::ParCan { Shape::Can } else { Shape::Par }
}

struct FixtureBody<'a> {
    shape: Shape,
    meshes: Option<&'a FixtureMeshes>,
    body: &'a light::Housing,
    pos: V,
    rot: V,
    head: V,
    dir: V,
    right: V,
    lens: [u8; 3],
    cells: usize,
    cell_specs: &'a [CellSpec],
    resolved_cells: &'a [ResolvedCell],
    id: u32,
    lit: bool,
    fx: usize,
    time: f32,
    has_ring: bool,
    ring_fx: usize,
    ring_rgb: [u8; 3],
    strip_fx: usize,
    vu: f32,
}
const SHELL: [u8; 3] = [40, 42, 52];
const METAL: [u8; 3] = [84, 88, 102];
const BEZEL: [u8; 3] = [20, 22, 27];
const UNLIT_GLASS: [u8; 3] = [18, 26, 40];

impl Surface {
    fn set_mat(&mut self, mat: f32) -> f32 {
        let prev = self.gpu_mat;
        if self.gpu_verts.is_some() { self.gpu_mat = mat; }
        prev
    }

    /// A box with its own axes: `a` and `b` are unit axes (the third follows), `h` the half sizes along them.
    fn frame_box(&mut self, c: V, a: V, b: V, h: V, col: [u8; 3], id: u32) {
        let w = a.cross(b);
        let pts: [V; 8] = std::array::from_fn(|i| {
            c + a * (if i & 1 == 0 { -h.x } else { h.x })
                + b * (if i & 2 == 0 { -h.y } else { h.y })
                + w * (if i & 4 == 0 { -h.z } else { h.z })
        });
        for idx in [[0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6], [0, 4, 6, 2], [1, 3, 7, 5]] {
            let n = (pts[idx[1]] - pts[idx[0]]).cross(pts[idx[2]] - pts[idx[0]]);
            self.quad_culled(idx.map(|i| pts[i]), self.surface_shade(col, n), id);
        }
    }

    fn lit_panel_mat(&mut self, c: V, a: V, b: V, h: V, col: [u8; 3], id: u32, lit: bool, em: f32) {
        let prev = self.set_mat(if lit { em } else { 0.6 });
        self.frame_box(c, a, b, h, if lit { col } else { UNLIT_GLASS }, id);
        self.gpu_mat = prev;
    }

    /// A flat round lens or LED facing `dir` at `c`.
    fn disc(&mut self, c: V, dir: V, radius: f32, col: [u8; 3], id: u32, n: usize) {
        if self.drawing.is_some() {
            self.tube(c - dir * 0.004, c + dir * 0.001, radius, radius, BEZEL, col, id, n);
        } else {
            self.disc_face(c + dir * 0.001, dir, radius, col, id, n);
        }
    }

    fn lit_disc_mat(&mut self, c: V, dir: V, radius: f32, col: [u8; 3], id: u32, n: usize, lit: bool, em: f32) {
        let prev = self.set_mat(if lit { em } else { 0.62 });
        self.disc(c, dir, radius, if lit { col } else { UNLIT_GLASS }, id, n);
        self.gpu_mat = prev;
    }

    #[inline]
    fn smooth_face(&mut self, [a, b, c]: [V; 3], [na, nb, nc]: [V; 3], col: [u8; 3], id: u32) {
        if self.gpu_verts.is_some() {
            self.push_gpu_tri_smooth(a, b, c, na, nb, nc, col);
        } else {
            self.tri_culled(a, b, c, directional_shade(col, na + nb + nc), id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn chamfer_box(&mut self, c: V, x: V, y: V, h: V, bevel: f32, col: [u8; 3], id: u32, lod: u8) {
        let d = bevel.min(h.x.min(h.y).min(h.z) * 0.8);
        if lod == 0 || d <= 0. || self.drawing.is_some() {
            self.frame_box(c, x, y, h, col, id);
            return;
        }
        let axes = [x, y, x.cross(y)];
        let mut points = [[V::default(); 3]; 8];
        let mut normals = points;
        for i in 0..8usize {
            let [a, b, e] = std::array::from_fn(|k| axes[k] * if i & (1 << k) != 0 { 1. } else { -1. });
            let inner = c + a * (h.x - d) + b * (h.y - d) + e * (h.z - d);
            points[i] = [a, b, e].map(|n| inner + n * d);
            normals[i] = [a, b, e].map(|n| (n + (a + b + e) * 0.24).unit());
            let order = if i.count_ones() % 2 == 0 { [0, 2, 1] } else { [0, 1, 2] };
            self.smooth_face(order.map(|k| points[i][k]), order.map(|k| normals[i][k]), col, id);
        }
        for (axis, faces) in [
            [[0, 4, 6, 2], [1, 3, 7, 5]],
            [[0, 1, 5, 4], [2, 6, 7, 3]],
            [[0, 2, 3, 1], [4, 5, 7, 6]],
        ].into_iter().enumerate() {
            for (sign, face) in faces.into_iter().enumerate() {
                let n = axes[axis] * if sign == 0 { -1. } else { 1. };
                self.quad_culled(face.map(|i| points[i][axis]), self.surface_shade(col, n), id);
            }
            // Along a positive axis the two remaining signs determine edge orientation.
            for i in faces[0] {
                let end = i | (1 << axis);
                let (mut j, mut k) = ((axis + 1) % 3, (axis + 2) % 3);
                if i.count_ones() % 2 != 0 { std::mem::swap(&mut j, &mut k); }
                for tri in [[(i,j), (i,k), (end,k)], [(i,j), (end,k), (end,j)]] {
                    self.smooth_face(tri.map(|(a,b)| points[a][b]), tri.map(|(a,b)| normals[a][b]), col, id);
                }
            }
        }
    }

    /// Trace (axial offset, radius) from back to front on the outside, then
    /// back down the inside. A zero radius closes the surface with a fan.
    fn lathe_profile(&mut self, center: V, axis: V, profile: &[(f32, f32)], col: [u8; 3], id: u32, segs: usize) {
        if profile.len() < 2 || axis.len() < 1e-5 { return; }
        let axis = axis.unit();
        let u = axis.cross(if axis.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
        let w = axis.cross(u);
        let n = segs.clamp(3, 32);
        let mut ring = [V::default(); 33];
        for (i, r) in ring[..n].iter_mut().enumerate() {
            let (s, c) = (i as f32 * TAU / n as f32).sin_cos();
            *r = u * c + w * s;
        }
        ring[n] = ring[0];
        let slope = |i: usize| {
            let (z, r) = profile[i];
            let (z1, r1) = profile[i + 1];
            v(z1 - z, r - r1, 0.).unit()
        };
        for (i, pair) in profile.windows(2).enumerate() {
            let ((z0, r0), (z1, r1)) = (pair[0], pair[1]);
            if (r0 == 0. && r1 == 0.) || pair[0] == pair[1] { continue; }
            let face = slope(i);
            let blend = |neighbor: V, radius: f32| {
                if radius == 0. { v(0., face.y.signum(), 0.) }
                else if face.dot(neighbor) > 0.55 { (face + neighbor).unit() }
                else { face }
            };
            let a = blend(slope(i.saturating_sub(1)), r0);
            let b = blend(slope((i + 1).min(profile.len() - 2)), r1);
            let (p, q) = (center + axis * z0, center + axis * z1);
            for arc in ring[..=n].windows(2) {
                let (l, r) = (arc[0], arc[1]);
                let (pl, pr, ql, qr) = (p + l * r0, p + r * r0, q + l * r1, q + r * r1);
                let (nl, nr) = (l * a.x + axis * a.y, r * a.x + axis * a.y);
                let (ml, mr) = (l * b.x + axis * b.y, r * b.x + axis * b.y);
                if r0 > 0. { self.smooth_face([pl, pr, qr], [nl, nr, mr], col, id); }
                if r1 > 0. { self.smooth_face([pl, qr, ql], [nl, mr, ml], col, id); }
            }
        }
    }

    // The two section half-axes cross in the direction of the sweep.
    fn swept_band(&mut self, steps: usize, section: impl Fn(usize) -> (V, V, V), col: [u8; 3], id: u32) {
        let at = |i| {
            let (c, a, b) = section(i);
            let (x, y) = (a.unit(), b.unit());
            ([c - a - b, c + a - b, c + a + b, c - a + b], [y * -1., x, y, x * -1.])
        };
        let (mut start, mut ns) = at(0);
        self.quad_culled([start[3], start[2], start[1], start[0]], col, id);
        for i in 1..=steps {
            let (end, ne) = at(i);
            for j in 0..4 {
                let k = (j + 1) % 4;
                self.smooth_face([start[j], start[k], end[k]], [ns[j], ns[j], ne[j]], col, id);
                self.smooth_face([start[j], end[k], end[j]], [ns[j], ne[j], ne[j]], col, id);
            }
            (start, ns) = (end, ne);
        }
        self.quad_culled(start, col, id);
    }

    #[allow(clippy::too_many_arguments)]
    fn curved_yoke_arm(&mut self, top: V, pivot: V, side: V, width: f32, thickness: f32, id: u32, lod: u8) {
        let down = (pivot - top).unit();
        let depth = down.cross(side).unit();
        if depth.len() < 0.99 { return; }
        let out = depth.cross(down);
        let prev = self.set_mat(0.2);
        let section = |i: usize| {
            let (t, bend, taper) = [(0., 0., 0.93), (0.23, 0.5, 1.), (0.68, 0.8, 0.72), (1., 0., 0.80)][i];
            let c = top + (pivot - top) * t + out * (bend * thickness) - depth * (bend * width * 0.35);
            (c, out * thickness, depth * (width * taper))
        };
        if lod == 0 {
            self.frame_box((top + pivot) * 0.5, out, down, v(thickness, (pivot - top).len() * 0.5, width), SHELL, id);
        } else {
            self.swept_band(3, section, SHELL, id);
            self.set_mat(0.4);
            if lod >= 2 {
                self.swept_band(3, |i| {
                    let (c, a, b) = section(i);
                    (c + a * 0.99 - b * 0.40, a * 0.09, b * 0.14)
                }, METAL, id);
            }
            let n = if lod >= 2 { 16 } else { 8 };
            self.tube(pivot - side * (thickness * 2.8), pivot + side * (thickness * 1.3),
                width * 0.83, width * 0.83, METAL, [106, 112, 128], id, n);
            if lod >= 2 {
                self.tube(pivot + side * thickness, pivot + side * (thickness * 1.62),
                    width * 0.69, width * 0.62, BEZEL, SHELL, id, n);
                self.disc(pivot + side * (thickness * 1.62), side, width * 0.22, METAL, id, 6);
            }
        }
        self.gpu_mat = prev;
    }

    #[allow(clippy::too_many_arguments)]
    fn convex_lens(&mut self, apex: V, dir: V, radius: f32, depth: f32, col: [u8; 3], id: u32, n: usize, lit: bool, em: f32) {
        if self.drawing.is_some() {
            self.lit_disc_mat(apex - dir * 0.001, dir, radius, col, id, n, lit, em);
            return;
        }
        let prev = self.set_mat(0.2);
        self.lathe_profile(apex, dir, &[(-1.25 * depth, radius * 1.10), (-0.5 * depth, radius * 1.07),
            (-depth, radius)], BEZEL, id, n);
        self.set_mat(if lit { em * 0.66 } else { 0.62 });
        self.lathe_profile(apex, dir, &[(-depth, radius), (-0.36 * depth, radius * 0.60)],
            if lit { shade(col, 0.84) } else { UNLIT_GLASS }, id, n);
        self.set_mat(if lit { em * 1.20 } else { 0.62 });
        self.lathe_profile(apex, dir, &[(-0.36 * depth, radius * 0.60), (-0.09 * depth, radius * 0.30), (0., 0.)],
            if lit { col } else { [28, 47, 64] }, id, n);
        self.gpu_mat = prev;
    }

    fn omega_clamp(&mut self, pos: V, side: V, up: V, span: f32, id: u32, lod: u8) {
        if lod == 0 { return; }
        let prev = self.set_mat(0.4);
        self.frame_box(pos + up * 0.007, side, up, v(span, 0.007, 0.021), METAL, id);
        let front = side.cross(up);
        let center = pos + up * 0.049;
        let steps = if lod >= 2 { 12 } else { 6 };
        self.swept_band(steps, |i| {
            let (s, c) = (-1.94 + 5.37 * i as f32 / steps as f32).sin_cos();
            let radial = up * c + front * s;
            (center + radial * 0.0295, side * 0.018, radial * 0.0045)
        }, [126, 133, 148], id);
        if lod >= 2 {
            for s in [-1., 1.] {
                let p = pos + side * (s * span * 0.78);
                self.tube(p + up * 0.014, p + up * 0.023, 0.009, 0.009, METAL, [146, 150, 162], id, 6);
            }
            let bolt = center - front * 0.034;
            self.tube(bolt - up * 0.024, bolt + up * 0.021, 0.005, 0.005, METAL, METAL, id, 6);
        }
        self.gpu_mat = prev;
    }

    fn fixture_lod(&self, center: V, radius: f32, bound: f32) -> Option<u8> {
        if self.drawing.is_some() { return Some(1); }
        let d = center - self.pj.eye;
        let z = d.dot(self.pj.fwd);
        if z + bound <= 0.1 || z - bound > self.pj.far { return None; }
        let inv_f = z.max(0.1) / self.pj.focal;
        if d.dot(self.pj.right).abs() > self.pj.w as f32 * 0.5 * inv_f + bound
            || d.dot(self.pj.up).abs() > self.pj.h as f32 * 0.5 * inv_f + bound
        { return None; }
        let px = radius * self.pj.focal / z.max(0.2);
        Some(if px >= 14. { 2 } else if px >= 6.5 { 1 } else { 0 })
    }

    fn effect_body(&mut self, kind: &str, pos: V, rot: V, rgb: [u8; 3], active: bool, id: u32) {
        let Some(lod) = self.fixture_lod(pos, 0.13, 0.54) else { return };
        let MeshPose { x: right, y: up, z: front, .. } = MeshPose::base(pos, rot);
        let (h, offset, mouth, lip) = match kind {
            "Laser" => (v(0.21, 0.09, 0.17), 0., 0., 0.),
            "Flame machine" => (v(0.19, 0.12, 0.19), -0.02, 0.12, 0.050),
            "CO2 jet" => (v(0.13, 0.07, 0.14), -0.03, 0.22, 0.068),
            "Spark machine" => (v(0.14, 0.12, 0.14), -0.02, 0.05, 0.061),
            "Confetti" => (v(0.16, 0.09, 0.16), 0., 0.24, 0.095),
            "Hazer" => (v(0.24, 0.155, 0.22), 0., 0.065, 0.081),
            _ => (v(0.21, 0.12, 0.17), 0., 0.07, 0.053),
        };
        let c = pos + up * offset;
        let face = c + front * h.z;
        let prev = self.set_mat(0.2);
        let n = [6, 10, 18][lod as usize];
        self.chamfer_box(c, right, up, h, 0.016, [36, 38, 46], id, lod);
        self.set_mat(0.4);
        if kind == "Laser" {
            for s in [-1., 1.] {
                self.frame_box(pos + up * 0.06 + right * (s * 0.22), right, up, v(0.01, 0.07, 0.03), METAL, id);
            }
            self.frame_box(pos + up * 0.12, right, up, v(0.23, 0.012, 0.03), METAL, id);
            self.omega_clamp(pos + up * 0.13, right, up, 0.08, id, lod);
            self.chamfer_box(face, right, up, v(0.125, 0.059, 0.012), 0.009, METAL, id, lod);
            self.set_mat(0.62);
            self.frame_box(face + front * 0.012, right, up, v(0.112, 0.048, 0.002), [12, 16, 20], id);
            let light = if rgb == [255; 3] { [40, 255, 100] } else { rgb };
            self.lit_disc_mat(face + front * 0.014, front, 0.021, light, id, n, active, 2.2);
            if lod == 2 {
                self.set_mat(0.2);
                self.frame_box(face + front * 0.018 + up * 0.038, right, up, v(0.116, 0.012, 0.006), SHELL, id);
            }
        } else {
            let forward = matches!(kind, "Fog machine" | "Hazer");
            let (port, axis, lateral) = if forward { (face, front, up) } else { (c + up * h.y, up, front) };
            let metal = if kind == "Flame machine" { [154, 117, 64] } else { [106, 115, 130] };
            if lod == 0 {
                self.tube(port, port + axis * mouth, 0.055, lip, metal, BEZEL, id, n);
            } else {
                self.lathe_profile(port, axis, &[(0., 0.071), (0.022, 0.071), (0.027, 0.049),
                    (mouth - 0.009, lip), (mouth, lip), (mouth, lip * 0.78), (0.02, 0.034)], metal, id, n);
                self.disc(port + axis * 0.02, axis, 0.034, BEZEL, id, n);
                self.omega_clamp(c + up * h.y - front * (h.z - 0.031), right, up, h.x * 0.56, id, lod);
                if lod == 2 {
                    let r = lip + 0.035;
                    for s in [-1., 1.] {
                        for t in [-1., 1.] {
                            let p = port + (right * s + lateral * t) * (r * 0.7);
                            self.tube(p, p + axis * (mouth + 0.007), 0.005, 0.005, METAL, METAL, id, 6);
                        }
                    }
                    self.lathe_profile(port + axis * mouth, axis, &[(0., r), (0.01, r),
                        (0.01, r - 0.009), (0., r - 0.009), (0., r)], METAL, id, n);
                }
            }
        }
        if lod > 0 {
            self.set_mat(0.2);
            let bars = if lod == 2 { 9 } else { 4 };
            for s in [-1., 1.] {
                let vent = c + right * (s * (h.x + 0.001));
                self.frame_box(vent, front, up, v(h.z * 0.60, h.y * 0.60, 0.002), BEZEL, id);
                for i in 0..bars {
                    let z = h.z * ((i as f32 + 0.5) / bars as f32 - 0.5) * 1.2;
                    self.frame_box(vent + front * z + right * (s * 0.003), front, up, v(0.004, h.y * 0.55, 0.003), METAL, id);
                }
            }
            let led = face + right * (h.x - 0.035) - up * (h.y * 0.48);
            self.lit_disc_mat(led, front, 0.009, [255, 123, 29], id, n, active, 1.6);
            if lod == 2 {
                self.disc(led - right * 0.025, front, 0.007, [39, 108, 89], id, 8);
                for s in [-1., 1.] {
                    self.frame_box(c - up * h.y + right * (s * h.x * 0.76), front, up, v(h.z * 0.93, 0.012, 0.017), BEZEL, id);
                }
            }
        }
        self.gpu_mat = prev;
    }

    /// U-shaped hanging bracket from the clamp point down to the tilt pivots either side of the head, plus the clamp.
    fn bracket(&mut self, pos: V, head: V, up: V, right: V, half_width: f32, id: u32, lod: u8) {
        let prev_mat = self.set_mat(0.4);
        let pivot_segs = if lod >= 2 { 12 } else { 6 };
        for s in [-1., 1.] {
            let off = right * (s * (half_width + 0.02));
            let c = (pos + head) * 0.5 + off;
            let h = (pos - head).len() * 0.5 + 0.02;
            self.frame_box(c - up * 0.01, right, up, v(0.006, h, 0.028), METAL, id);
            if lod >= 1 {
                self.tube(head + off, head + off + right * (s * 0.03), 0.032, 0.028, METAL, [110, 114, 128], id, pivot_segs);
            }
        }
        self.frame_box(pos, right, up, v(half_width + 0.026, 0.007, 0.03), METAL, id);
        self.omega_clamp(pos + up * 0.007, right, up, half_width.min(0.09), id, lod);
        self.gpu_mat = prev_mat;
    }

    fn render_gdtf_fixture_meshes(&mut self, f: &FixtureBody, meshes: &FixtureMeshes, n: usize) {
        let base = MeshPose::base(f.pos, f.rot);
        for part in &meshes.parts {
            let pose = match part.sub_head.and_then(|i| f.resolved_cells.get(i)) {
                Some(c) => base.at_angles(part.joint, c.motor_angles),
                None => base.articulated(part.joint, f.right, f.dir),
            };
            let (mat, color) = if matches!(part.joint, Joint::Yoke { .. }) { (0.36, [61, 65, 76]) } else { (0.2, SHELL) };
            self.set_mat(mat);
            for tri in &part.triangles {
                self.smooth_face(tri.map(|(p, _)| pose.point(p)), tri.map(|(_, n)| pose.vector(n)), color, f.id);
            }
        }
        if f.resolved_cells.is_empty() {
            let apex = f.head + f.dir * (f.body.length * 0.5 + 0.001);
            self.convex_lens(apex, f.dir, f.body.lens, f.body.lens * 0.18, f.lens, f.id, n, f.lit, 2.4);
        } else {
            for c in f.resolved_cells {
                self.convex_lens(c.world_pos + c.world_dir * 0.002, c.world_dir, c.radius, c.radius * 0.18,
                    shade(c.rgb, 1.4), f.id, if f.cells > 8 { 8 } else { n }, c.lit, 2.4);
            }
        }
    }

    fn mover_base(&mut self, f: &FixtureBody, size: V, pivot: V, r: f32, lod: u8) {
        let MeshPose { x: side, y: up, z: front, .. } = MeshPose::base(f.pos, f.rot);
        let (id, pos, right) = (f.id, f.pos, f.right);
        let c = pos - up * (size.y * 0.55);
        self.set_mat(0.2);
        self.chamfer_box(c, side, up, v(size.x * 0.5, size.y * 0.45, size.z * 0.5), 0.021, SHELL, id, lod);
        if lod > 0 {
            self.set_mat(0.4);
            self.frame_box(pos - up * (size.y * 0.06), side, up, v(size.x * 0.45, size.y * 0.06, size.z * 0.45), METAL, id);
            for s in [-1., 1.] {
                self.omega_clamp(pos + side * (s * size.x * 0.27), side, up, size.x * 0.16, id, lod);
                if lod == 2 {
                    let grip = c + side * (s * (size.x * 0.50 + 0.036));
                    let reach = front * (size.z * 0.25);
                    self.tube(grip - reach, grip + reach, 0.011, 0.011, BEZEL, METAL, id, 8);
                    for t in [-1., 1.] {
                        self.frame_box(grip + reach * t - side * (s * 0.02), side, up, v(0.025, 0.012, 0.012), METAL, id);
                        let port = c - front * (size.z * 0.5) + side * (size.x * s * (0.19 + t * 0.069));
                        self.tube(port, port - front * 0.006, size.y * 0.15, size.y * 0.15, METAL, BEZEL, id, 10);
                        self.disc(port - front * 0.006, front * -1., size.y * 0.092, [12, 14, 17], id, 8);
                    }
                }
            }
            let panel = c + front * (size.z * 0.5);
            self.set_mat(0.2);
            self.chamfer_box(panel, side, up, v(size.x * 0.23, size.y * 0.28, 0.006), 0.004, BEZEL, id, lod);
            let screen = panel + front * 0.006 - side * (size.x * 0.05);
            self.lit_panel_mat(screen, side, up, v(size.x * 0.10, size.y * 0.14, 0.001), [6, 35, 55], id, true, 1.);
            if lod == 2 {
                self.set_mat(1.15);
                for (y, width) in [(0.08, 0.16), (0., 0.095), (-0.08, 0.13)] {
                    let p = screen + front * 0.002 - side * (size.x * 0.08) + up * (size.y * y);
                    let (x, h) = (side * (size.x * width), up * (size.y * 0.015));
                    self.quad_culled([p-h, p+x-h, p+x+h, p+h], [52, 152, 194], id);
                }
                self.set_mat(0.2);
                for k in 0..3 {
                    let btn = panel + front * 0.006 + side * (size.x * (0.09 + 0.04 * k as f32));
                    self.disc(btn, front, size.x * 0.014, if k == 2 { [207, 135, 42] } else { METAL }, id, 8);
                }
            }
        }
        let under = pos - up * size.y;
        self.set_mat(0.4);
        self.tube(under, under - up * 0.028, size.x * 0.21, size.x * 0.23, METAL, BEZEL, id, if lod == 2 { 16 } else { 8 });
        let bar = under - up * 0.042;
        self.set_mat(0.2);
        self.chamfer_box(bar, right, up, v(r + 0.064, 0.024, r * 0.55), 0.012, SHELL, id, lod);
        for s in [-1., 1.] {
            let off = right * (s * (r + 0.04));
            self.curved_yoke_arm(bar + off, pivot + off, right * s, r * 0.55, 0.018, id, lod);
        }
    }

    fn lens_array(&mut self, f: &FixtureBody, face: V, radius: f32, lod: u8) {
        let (dir, u) = (f.dir, f.right);
        let w = dir.cross(u);
        let high = lod == 2;
        let r = radius * if high { 0.155 } else { 0.255 };
        let lens = |s: &mut Self, p| {
            s.convex_lens(p, dir, r, r * 0.32, f.lens, f.id, if high { 10 } else { 6 }, f.lit, 2.35);
        };
        lens(self, face);
        for k in 0..6 {
            let angle = k as f32 * TAU / 6.;
            let spoke = u * angle.cos() + w * angle.sin();
            let step = spoke * (r * 2.36);
            lens(self, face + step);
            if high {
                lens(self, face + step * 2.);
                lens(self, face + step * 1.5 + dir.cross(step) * 0.8660254);
            }
        }
    }

    fn led_tube(&mut self, f: &FixtureBody, lod: u8) {
        let cells = f.resolved_cells;
        let (r, id) = (f.body.head_radius, f.id);
        let n = [6, 10, 18][lod as usize];
        let mut axis = f.right;
        let mut center = f.head;
        let mut length = f.body.base.x;
        if !cells.is_empty() {
            center = cells.iter().fold(V::default(), |p, c| p + c.world_pos) * (1. / cells.len() as f32);
            // Manufacturer order may run in either direction or interleave pixels.
            let extreme = cells.iter().map(|c| c.world_pos - center).max_by(|a,b| a.dot(*a).total_cmp(&b.dot(*b))).unwrap();
            if cells.len() > 1 && extreme.len() > 0.001 {
                axis = extreme.unit();
                let mut lo = 0.0f32;
                let mut hi = 0.0f32;
                for c in cells {
                    let t = (c.world_pos - center).dot(axis);
                    lo = lo.min(t);
                    hi = hi.max(t);
                }
                center = center + axis * ((lo + hi) * 0.5);
                length = (hi - lo) * cells.len() as f32 / (cells.len() - 1) as f32;
            }
        }
        let count = if cells.is_empty() { f.cells.clamp(1, 170) } else { cells.len() };
        let pitch = length / count as f32;
        for i in 0..count {
            let phase = (i as f32 + 0.5) / count as f32;
            let (p, lit, rgb) = if let Some(c) = cells.get(i) {
                (c.world_pos, c.lit, c.rgb)
            } else {
                let color = if count > 1 && matches!(f.fx, 6 | 7 | 12 | 13) {
                    let lum = f.lens.into_iter().max().unwrap_or(0) as f32 / 255.;
                    shade(hsv((phase + f.time * 0.25).rem_euclid(1.)), lum)
                } else { f.lens };
                (center + axis * ((phase - 0.5) * length), f.lit, color)
            };
            self.set_mat(if lit { 2.15 } else { 0.62 });
            let half = axis * (pitch * 0.5);
            self.tube_open(p - half, p + half, r, r, if lit { rgb } else { [167, 179, 190] }, id, n);
        }
        let up = v(0., 1., 0.).rotate(f.rot);
        let up = if up.dot(axis).abs() < 0.99 { (up - axis * up.dot(axis)).unit() }
            else { axis.cross(v(0., 0., 1.).rotate(f.rot)).unit() };
        let front = axis.cross(up);
        self.set_mat(0.4);
        for s in [-1., 1.] {
            let p = center + axis * (s * length * 0.5);
            self.tube(p, p + axis * (s * 0.042), r * 1.07, r * 1.07, [127, 137, 151], METAL, id, n);
            if lod > 0 {
                let mount = p + axis * (s * 0.024);
                self.tube(mount + up * r, mount + up * 0.038, 0.005, 0.005, METAL, METAL, id, 6);
                self.swept_band(n, |k| {
                    let (sin, cos) = (TAU * (0.53 + 0.94 * k as f32 / n as f32)).sin_cos();
                    let radial = up * cos - axis * sin;
                    (mount + up * 0.049 + radial * 0.014, front * 0.003, radial * 0.003)
                }, METAL, id);
            }
            if lod == 2 {
                self.tube_open(p, p + axis * (s * 0.008), r * 1.1, r * 1.1, BEZEL, id, n);
                self.disc(p + axis * (s * 0.042), axis * s, r * 0.6, BEZEL, id, n);
            }
        }
    }

    fn reflector(&mut self, apex: V, dir: V, r: f32, col: [u8; 3], lit: bool, id: u32, lod: u8) {
        if lod == 0 {
            self.lit_disc_mat(apex - dir * 0.001, dir, r * 0.83, col, id, 6, lit, 2.1);
            return;
        }
        let n = if lod == 2 { 20 } else { 10 };
        self.set_mat(0.2);
        self.lathe_profile(apex, dir, &[(-0.3*r, r), (0.18*r, r), (0.22*r, 0.96*r),
            (0.22*r, 0.91*r), (0.15*r, 0.90*r)], BEZEL, id, n);
        self.set_mat(0.4);
        let silver = if lit { col.map(|x| (x / 2).saturating_add(78)) } else { [154, 159, 170] };
        self.lathe_profile(apex, dir, &[(0.19*r, 0.91*r), (0.08*r, 0.76*r),
            (-0.05*r, 0.53*r), (-0.14*r, 0.24*r)], silver, id, n);
        self.convex_lens(apex, dir, r * 0.28, r * 0.13, col, id, n, lit, 3.);
    }

    fn multi_cell_fixture_body(&mut self, f: &FixtureBody, lod: u8, head_segs: usize) {
        let FixtureBody { shape, body: b, pos, rot, dir, id, has_ring, ring_fx, ring_rgb, time, vu, .. } = *f;
        let specs = f.cell_specs;
        let cells = f.resolved_cells;
        if cells.is_empty() || specs.is_empty() {
            return;
        }
        let up = v(0., 1., 0.).rotate(rot);
        let mut bb_min = specs[0].local_pos;
        let mut bb_max = specs[0].local_pos;
        let mut max_r = cells[0].radius;
        for (cs, rc) in specs.iter().zip(cells.iter()) {
            bb_min = v(bb_min.x.min(cs.local_pos.x), bb_min.y.min(cs.local_pos.y), bb_min.z.min(cs.local_pos.z));
            bb_max = v(bb_max.x.max(cs.local_pos.x), bb_max.y.max(cs.local_pos.y), bb_max.z.max(cs.local_pos.z));
            max_r = max_r.max(rc.radius);
        }
        let centroid_local = (bb_min + bb_max) * 0.5;
        let span = bb_max - bb_min;
        let has_sub_head = cells.iter().any(|c| c.mount == CellMount::SubHead);
        let has_moving_head = cells.iter().any(|c| c.mount == CellMount::MovingHead);
        let cell_segs = if cells.len() > 24 { 6 } else if lod >= 2 { 10 } else { 6 };
        let emit = |s: &mut Self, c: &ResolvedCell| {
            let color = shade(c.rgb, 1.4).map(|x| x.max(24));
            let apex = c.world_pos + c.world_dir * 0.002;
            if matches!(shape, Shape::Blinder { .. }) {
                s.reflector(apex, c.world_dir, c.radius, color, c.lit, id, lod);
            } else if lod == 2 || (lod == 1 && cells.len() <= 16) {
                s.convex_lens(apex, c.world_dir, c.radius, c.radius * 0.14, color, id, cell_segs, c.lit, 2.4);
            } else {
                s.lit_disc_mat(c.world_pos + c.world_dir * 0.001, c.world_dir, c.radius, color, id, cell_segs, c.lit, 2.4);
            }
        };
        let side = v(1., 0., 0.).rotate(rot);

        if has_sub_head {
            // Multi-head moving bar / rail: shared base sized from cell AABB + individual yoked sub-heads.
            let hx = (span.x * 0.5 + max_r + 0.05).max(0.18);
            let hz = (span.z * 0.5 + max_r + 0.05).max(0.10);
            let bar_h = 0.09f32;
            let base_center = pos + v(centroid_local.x, -bar_h * 0.5, centroid_local.z).rotate(rot);
            self.set_mat(0.2);
            self.chamfer_box(base_center, side, up, v(hx, bar_h * 0.5, hz), 0.012, SHELL, id, lod);
            self.set_mat(0.4);
            if hx > 0.25 {
                for s in [-1., 1.] {
                    let at = side * (s * hx * 0.72);
                    self.omega_clamp(pos + at, side, up, 0.055, id, lod);
                }
            } else {
                self.omega_clamp(pos, side, up, 0.055, id, lod);
            }
            let base_bottom = base_center - up * (bar_h * 0.5);
            for c in cells {
                let hr = (c.radius * 1.18).clamp(0.035, 0.16);
                let hlen = (hr * 1.8).clamp(0.08, 0.28);
                let barrel_mid = c.world_pos - c.world_dir * (hlen * 0.5);
                let mount_pt = base_bottom + side * ((c.world_pos - base_bottom).dot(side));
                self.set_mat(0.2);
                for s in [-1., 1.] {
                    let off = c.world_right * (s * (hr + 0.018));
                    self.curved_yoke_arm(mount_pt + off, barrel_mid + off, c.world_right * s, hr * 0.45, 0.009, id, lod);
                }
                self.tube(c.world_pos - c.world_dir * hlen, c.world_pos - c.world_dir * (c.radius * 0.14), hr * 0.85, hr, SHELL, BEZEL, id, head_segs.min(12));
                emit(self, c);
            }
        } else if has_moving_head || matches!(shape, Shape::Mover { .. }) {
            // Single-yoke moving head sized from the cells' local bounding box.
            let cell_extent = specs
                .iter()
                .zip(cells.iter())
                .map(|(cs, rc)| (cs.local_pos - centroid_local).len() + rc.radius)
                .fold(0.0f32, f32::max);
            let hr = cell_extent.max(b.head_radius).clamp(0.08, 0.45);
            let hlen = b.length.max(hr * 1.35);
            let base = v((hr * 2.05).max(b.base.x), b.base.y.max(0.06), (hr * 1.8).max(b.base.z));
            let mean_wpos = cells
                .iter()
                .fold(V::default(), |acc, c| acc + c.world_pos)
                * (1.0 / cells.len() as f32);
            let head_center = mean_wpos - dir * (hlen * 0.45);

            self.mover_base(f, base, head_center, hr, lod);
            self.lathe_profile(mean_wpos, dir, &[(-hlen, 0.), (-hlen, hr * 0.68), (-hlen * 0.75, hr * 0.93),
                (-hlen * 0.15, hr * 1.02), (-max_r * 0.14, hr), (-max_r * 0.14, 0.)], SHELL, id, head_segs);
            for c in cells { emit(self, c); }
            if has_ring {
                let ring_segs = if lod >= 2 { 16 } else if lod == 1 { 12 } else { 8 };
                let ring_cols = optics::led_ring_colors(ring_fx, ring_segs, time, ring_rgb, vu);
                let ring_rad = (hr * 0.92).max(cell_extent + 0.01);
                let dot_r = (ring_rad * TAU / ring_segs as f32 * 0.34).clamp(0.008, 0.018);
                let u = dir.cross(if dir.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
                let w = dir.cross(u);
                for (k, rcol) in ring_cols.into_iter().enumerate() {
                    let a = k as f32 * TAU / ring_segs as f32;
                    let p_led = mean_wpos + dir * 0.003 + (u * a.cos() + w * a.sin()) * ring_rad;
                    let seg_lit = f.lit || rcol.iter().any(|&c| c > 12);
                    self.lit_disc_mat(p_led, dir, dot_r, rcol, id, 6, seg_lit, 2.4);
                }
            }
        } else {
            // Static multi-cell bar / matrix / panel / 1-cell LED bar sized from cells AABB.
            let hx = (span.x * 0.5 + max_r + 0.025).max(0.06);
            let hz = (span.z * 0.5 + max_r + 0.025).max(0.055);
            let hy = (span.y * 0.5 + 0.045).max(0.045);
            let avg_dir_raw = cells.iter().fold(V::default(), |acc, c| acc + c.world_dir);
            let avg_dir = if avg_dir_raw.len() > 1e-4 { avg_dir_raw.unit() } else { dir };
            let mean_wpos = cells
                .iter()
                .fold(V::default(), |acc, c| acc + c.world_pos)
                * (1.0 / cells.len() as f32);
            let x_ax = v(1., 0., 0.).rotate(rot);
            let long_raw = x_ax - avg_dir * x_ax.dot(avg_dir);
            let long = if long_raw.len() > 1e-4 {
                long_raw.unit()
            } else {
                avg_dir.cross(if avg_dir.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit()
            };
            let inset = if matches!(shape, Shape::Blinder { .. }) { max_r * 0.25 } else { (max_r * 0.14).max(0.004) };
            let body_center = mean_wpos - avg_dir * (hy + inset);
            self.set_mat(0.2);
            self.chamfer_box(body_center, long, avg_dir, v(hx, hy, hz), 0.01, SHELL, id, lod);
            if lod >= 1 {
                self.frame_box(mean_wpos - avg_dir * inset, long, avg_dir, v(hx - 0.01, 0.001, hz - 0.01), BEZEL, id);
            }
            // Render EVERY cell in exact manufacturer DMX order with zero cap.
            for c in cells { emit(self, c); }
            self.set_mat(0.4);
            if hx > 0.22 {
                for s in [-1., 1.] {
                    if lod >= 1 {
                        self.frame_box(body_center + long * (s * (hx + 0.006)), long, avg_dir, v(0.01, hy + 0.004, hz + 0.005), METAL, id);
                    }
                    let at = long * (s * (hx * 0.72));
                    self.omega_clamp(body_center + at + up * hy, side, up, 0.054, id, lod);
                }
            } else {
                self.omega_clamp(body_center + up * hy, side, up, hx.min(0.06), id, lod);
            }
        }
    }

    fn fixture_body(&mut self, f: &FixtureBody) {
        let FixtureBody { shape, body: b, pos, rot, head, dir, right, lens, id, lit, fx, time, has_ring, ring_fx, ring_rgb, strip_fx, vu, .. } = *f;
        let cell_bound = f.cell_specs.iter().fold(0.0f32, |acc, c| acc.max(c.local_pos.len() + c.radius));
        let bound = (b.length + b.drop + b.head_radius).max(cell_bound + 0.25)
            .max(f.meshes.map_or(0., |m| m.radius + b.drop)).max(0.65);
        let detail = if shape == Shape::LedTube { 0.10 } else { b.head_radius };
        let Some(lod) = self.fixture_lod(head, detail, bound) else { return };
        let prev_mat = self.set_mat(0.2);
        let head_segs = [8, 12, 24][lod as usize];
        if let Some(meshes) = f.meshes.filter(|_| lod > 0 && self.drawing.is_none()) {
            self.render_gdtf_fixture_meshes(f, meshes, head_segs);
            self.gpu_mat = prev_mat;
            return;
        }
        if !f.resolved_cells.is_empty() && shape != Shape::LedTube {
            self.multi_cell_fixture_body(f, lod, head_segs);
            self.gpu_mat = prev_mat;
            return;
        }
        let up = v(0., 1., 0.).rotate(rot);
        let len = b.length;
        let r = b.head_radius;
        let (u, w) = (right, dir.cross(right));
        let glow = lens.map(|x| (x as u16 * 5 / 4).min(255) as u8);
        let face = head + dir * (len * 0.5 + 0.001);
        match shape {
            Shape::LedTube => self.led_tube(f, lod),
            Shape::Followspot => {
                self.bracket(pos, head, up, right, r, id, lod);
                self.set_mat(0.2);
                if lod == 0 {
                    self.tube(head - dir * 0.34, head + dir * 0.34, r, 0.095, SHELL, BEZEL, id, 8);
                    self.lit_disc_mat(face - dir * 0.001, dir, b.lens, lens, id, 8, lit, 2.4);
                } else {
                    self.lathe_profile(head, dir, &[(-0.34, 0.), (-0.34, 0.08), (-0.25, 0.13),
                        (-0.08, r), (0.05, 0.113), (0.10, 0.086), (0.28, 0.092), (0.33, 0.105),
                        (0.33, 0.091), (0.31, 0.078), (0.31, 0.)], SHELL, id, head_segs);
                    self.set_mat(0.4);
                    for z in [0.045, 0.074, 0.255] {
                        let rad = if z > 0.1 { 0.098 } else { 0.126 };
                        self.tube_open(head + dir * z, head + dir * (z + 0.014), rad, rad, METAL, id, head_segs);
                    }
                    for ax in [u, w, u * -1., w * -1.] {
                        self.frame_box(head + dir * 0.06 + ax * 0.143, ax, dir, v(0.044, 0.004, 0.026), BEZEL, id);
                    }
                    if lod == 2 {
                        let grip = head - dir * 0.40;
                        for s in [-1., 1.] {
                            let p = grip + u * (s * 0.068);
                            self.tube(p, p + dir * 0.078, 0.009, 0.009, METAL, METAL, id, 8);
                        }
                        self.tube(grip - u * 0.078, grip + u * 0.078, 0.014, 0.014, BEZEL, METAL, id, 10);
                        for k in 0..5 {
                            let p = head - dir * (0.228 - 0.024 * k as f32);
                            self.tube_open(p, p + dir * 0.01, 0.139, 0.139, [54, 57, 66], id, 18);
                        }
                    }
                    self.convex_lens(face, dir, b.lens, 0.017, lens, id, head_segs, lit, 2.35);
                }
            }
            Shape::Blinder { cells } => {
                let cols = if cells > 4 { 4 } else { 2 };
                let rows = cells.div_ceil(cols);
                let hx = cols as f32 * 0.10 + 0.021;
                let hz = rows as f32 * 0.10 + 0.018;
                self.bracket(pos, head, up, right, hx, id, lod);
                self.set_mat(0.2);
                self.chamfer_box(head - dir * 0.007, u, dir, v(hx, 0.098, hz), 0.018, SHELL, id, lod);
                if lod > 0 {
                    for col in 0..=cols {
                        let p = face + u * (col as f32 * 0.2 - (hx - 0.021));
                        self.frame_box(p, u, dir, v(0.006, 0.02, hz - 0.012), BEZEL, id);
                    }
                    for row in 0..=rows {
                        let p = face + w * (row as f32 * 0.2 - (hz - 0.018));
                        self.frame_box(p, u, dir, v(hx - 0.014, 0.019, 0.006), BEZEL, id);
                    }
                }
                for i in 0..cells {
                    let x = (i % cols) as f32 + 0.5 - cols as f32 * 0.5;
                    let z = (i / cols) as f32 + 0.5 - rows as f32 * 0.5;
                    self.reflector(face + u * (x * 0.2) + w * (z * 0.2), dir, b.lens, glow, lit, id, lod);
                }
                if lod > 0 {
                    self.set_mat(0.4);
                    for s in [-1., 1.] {
                        let p = head + u * (s * hx) + dir * 0.027;
                        self.tube(p - w * (hz * 0.68), p + w * (hz * 0.68), 0.014, 0.014, METAL, METAL, id, 8);
                        if lod == 2 {
                            self.chamfer_box(p + u * (s * 0.024), u, dir, v(0.026, 0.046, hz * 0.32), 0.007, SHELL, id, lod);
                        }
                    }
                }
            }
            Shape::Mover { wash, beam, profile } => {
                if lod == 0 {
                    self.box3(pos - up * (b.base.y * 0.5), b.base, rot, SHELL, id);
                    self.frame_box(head, right, dir, v(r, len * 0.5, r), SHELL, id);
                    self.lit_disc_mat(face - dir * 0.001, dir, b.lens, lens, id, 8, lit, 2.5);
                } else {
                    self.mover_base(f, b.base, head, r, lod);
                    let depth = b.lens * if wash { 0.09 } else if beam { 0.24 } else { 0.17 };
                    let nose = if profile { r * 0.74 } else if wash { r * 1.05 } else { r };
                    let front = len * 0.5 - depth;
                    self.set_mat(0.2);
                    self.lathe_profile(head, dir, &[
                        (-0.50 * len, 0.), (-0.50 * len, r * 0.56), (-0.43 * len, r * 0.82),
                        (-0.28 * len, r * 0.98), (0.04 * len, r), (0.24 * len, nose * 0.94),
                        (front - 0.008, nose), (front, nose * 0.96), (front, 0.),
                    ], SHELL, id, head_segs);
                    if profile {
                        self.chamfer_box(head + dir * (len * 0.10), right, dir,
                            v(r * 0.97, len * 0.112, r * 0.91), 0.025, [33, 35, 43], id, lod);
                        for ax in [u, w, u * -1., w * -1.] {
                            self.frame_box(head + dir * (len * 0.12) + ax * (r * 0.95), ax, dir,
                                v(0.009, 0.019, r * 0.31), METAL, id);
                        }
                    }
                    self.set_mat(0.4);
                    let fins = if lod == 2 { 5 } else { 2 };
                    for k in 0..fins {
                        let z = (-0.32 + 0.23 * k as f32 / fins as f32) * len;
                        self.lathe_profile(head + dir * z, dir, &[(0., r * 0.94), (0., r * 1.045),
                            (len * 0.022, r * 1.045), (len * 0.022, r * 0.94)], [58, 61, 71], id, head_segs);
                    }
                    if lod == 2 {
                        for z in [0.28, 0.34] {
                            self.tube_open(head + dir * (z * len), head + dir * ((z + 0.032) * len),
                                nose * 1.022, nose * 1.022, METAL, id, head_segs);
                        }
                        self.disc(head - dir * (len * 0.50), dir * -1., r * 0.48, BEZEL, id, head_segs);
                        for k in -2..=2 {
                            let p = head - dir * (len * 0.50 + 0.002) + w * (k as f32 * r * 0.145);
                            self.frame_box(p, right, dir, v(r * 0.37, 0.002, r * 0.022), METAL, id);
                        }
                    }
                    self.set_mat(0.2);
                    self.lathe_profile(face, dir, &[(-depth - 0.014, nose * 1.025), (-0.45 * depth, nose * 1.025),
                        (-0.28 * depth, nose * 0.97), (-0.28 * depth, b.lens * 1.10), (-depth, b.lens)], BEZEL, id, head_segs);
                    if wash {
                        self.lens_array(f, face, b.lens, lod);
                    } else {
                        self.convex_lens(face, dir, b.lens, depth, lens, id, head_segs, lit, if beam { 2.8 } else { 2.25 });
                    }
                }
                if has_ring {
                    let ring_segs = if lod >= 2 { 16 } else if lod == 1 { 12 } else { 8 };
                    let ring_cols = optics::led_ring_colors(ring_fx, ring_segs, time, ring_rgb, vu);
                    let ring_rad = (r * 0.88).max(b.lens * 1.16);
                    let dot_r = (ring_rad * TAU / ring_segs as f32 * 0.34).clamp(0.008, 0.018);
                    for (k, rcol) in ring_cols.into_iter().enumerate() {
                        let a = k as f32 * TAU / ring_segs as f32;
                        let p_led = face + dir * 0.003 + (u * a.cos() + w * a.sin()) * ring_rad;
                        let seg_lit = lit || rcol.iter().any(|&c| c > 12);
                        self.lit_disc_mat(p_led, dir, dot_r, rcol, id, 6, seg_lit, 2.4);
                    }
                }
            }
            Shape::Scanner => {
                // Tall upright scanner chassis with hanging yoke and tilting/panning mirror plate at top/head.
                let body_center = pos - up * (b.base.y * 0.42);
                let side_ax = v(1., 0., 0.).rotate(rot);
                let front_ax = v(0., 0., 1.).rotate(rot);
                // Top mounting clamp
                self.set_mat(0.4);
                self.omega_clamp(pos, side_ax, up, 0.08, id, lod);
                self.frame_box(pos - up * 0.01, side_ax, up, v(b.base.x * 0.55, 0.012, 0.03), METAL, id);
                // Upright scanner body
                self.set_mat(0.2);
                self.chamfer_box(body_center, side_ax, up, v(b.base.x * 0.5, b.base.y * 0.38, b.base.z * 0.5), 0.017, SHELL, id, lod);
                if lod >= 1 {
                    self.set_mat(0.4);
                    for k in 0..3 {
                        let vy = -b.base.y * (0.20 + k as f32 * 0.14);
                        self.frame_box(pos + up * vy + front_ax * (b.base.z * 0.5 + 0.003), side_ax, up, v(b.base.x * 0.34, 0.01, 0.003), METAL, id);
                    }
                }
                // Optical emitter nose pointing down (-up) onto the mirror plate
                let nose = pos - up * (b.base.y * 0.82);
                self.set_mat(0.6);
                self.tube(nose + up * 0.04, nose - up * 0.02, b.lens * 1.15, b.lens * 1.05, BEZEL, BEZEL, id, head_segs);
                self.lit_disc_mat(nose - up * 0.022, up * -1., b.lens * 0.92, glow, id, head_segs, lit, 2.5);
                // Mirror yoke arms down to mirror pivot (`head`)
                self.set_mat(0.4);
                for s in [-1., 1.] {
                    let arm_off = side_ax * (s * (b.base.x * 0.44));
                    let a0 = nose + arm_off;
                    let a1 = head + arm_off;
                    let mid = (a0 + a1) * 0.5;
                    let half_len = (a1 - a0).len() * 0.5 + 0.015;
                    self.frame_box(mid, side_ax, up, v(0.008, half_len, 0.022), METAL, id);
                }
                // Tilting / panning mirror plate angled along half-vector between incoming (-up) and reflected (`dir`)
                let m_norm = if (dir + up).len() > 1e-4 { (dir + up).unit() } else { front_ax };
                let m_u = m_norm.cross(if m_norm.dot(up).abs() > 0.9 { front_ax } else { up }).unit();
                let m_v = m_norm.cross(m_u).unit();
                self.set_mat(0.4);
                self.chamfer_box(head - m_norm * 0.005, m_u, m_v, v(0.082, 0.064, 0.006), 0.004, METAL, id, lod);
                let mirror_col = if lit { shade(glow, 0.85) } else { [168, 184, 206] };
                self.set_mat(if lit { 2.0 } else { 0.45 });
                self.frame_box(head + m_norm * 0.001, m_u, m_v, v(0.074, 0.056, 0.003), mirror_col, id);
            }
            Shape::StrobeStrip => {
                // Wide linear white strobe bar + outer RGB aura segments.
                let long = right;
                let third = long.cross(dir);
                let (hx, hz) = (0.50, 0.085);
                self.set_mat(0.2);
                self.chamfer_box(head, long, dir, v(hx, 0.048, hz), 0.01, SHELL, id, lod);
                if lod >= 1 {
                    self.set_mat(0.6);
                    self.frame_box(head + dir * 0.049, long, dir, v(hx - 0.012, 0.002, hz - 0.01), BEZEL, id);
                    self.set_mat(0.4);
                    self.frame_box(head + dir * 0.051, long, dir, v(hx - 0.015, 0.001, 0.025), [156, 165, 180], id);
                    if lod == 2 {
                        for k in -3..=3 {
                            self.frame_box(head - dir * 0.05 + third * (k as f32 * 0.019), long, dir,
                                v(hx - 0.022, 0.008, 0.003), METAL, id);
                        }
                    }
                }
                // Outer RGB aura segments (top & bottom rows along the strip)
                let rgb_segs = if lod >= 1 { 8usize } else { 1usize };
                let rgb_pitch = (hx * 1.92) / rgb_segs as f32;
                for row_sign in [-1.0f32, 1.0f32] {
                    let row_off = third * (row_sign * 0.052);
                    for i in 0..rgb_segs {
                        let cx = -hx * 0.96 + (i as f32 + 0.5) * rgb_pitch;
                        let seg_col = if lit && rgb_segs > 1 && matches!(fx, 6 | 7 | 12 | 13) {
                            let frac = i as f32 / rgb_segs as f32;
                            let lum = glow.iter().copied().max().unwrap_or(200) as f32 / 255.0;
                            shade(hsv((frac + time * 0.25).rem_euclid(1.0)), lum * 1.15)
                        } else {
                            glow
                        };
                        self.lit_panel_mat(
                            head + dir * 0.052 + long * cx + row_off,
                            long,
                            dir,
                            v(rgb_pitch * 0.43, 0.003, 0.020),
                            seg_col,
                            id,
                            lit,
                            2.3,
                        );
                    }
                }
                // Center white strobe line animated by optics::strobe_strip_cells
                let white_cells = if lod >= 1 { 12usize } else { 4usize };
                let cell_vals = optics::strobe_strip_cells(strip_fx, white_cells, time, vu);
                let w_pitch = (hx * 1.92) / white_cells as f32;
                for (i, &val) in cell_vals.iter().enumerate() {
                    let cx = -hx * 0.96 + (i as f32 + 0.5) * w_pitch;
                    let w_col = shade([255, 255, 255], val);
                    self.lit_panel_mat(
                        head + dir * 0.054 + long * cx,
                        long,
                        dir,
                        v(w_pitch * 0.44, 0.004, 0.017),
                        w_col,
                        id,
                        lit && val > 0.05,
                        3.2,
                    );
                }
                // End caps & mounting brackets
                self.set_mat(0.4);
                for s in [-1., 1.] {
                    if lod >= 1 {
                        self.frame_box(head + long * (s * (hx + 0.008)), long, dir, v(0.012, 0.052, hz + 0.006), METAL, id);
                    }
                    let at = long * (s * 0.36);
                    self.frame_box((pos + head) * 0.5 + at, long, up, v(0.02, (pos - head).len() * 0.5 + 0.01, 0.006), METAL, id);
                    self.omega_clamp(pos + at, long, up, 0.06, id, lod);
                }
            }
            Shape::Par | Shape::Can => {
                let can = shape == Shape::Can;
                let front = len * 0.5;
                let back = if can { front } else { 0.13 };
                self.bracket(pos, head, up, right, r, id, lod);
                self.set_mat(0.2);
                if lod == 0 {
                    self.tube(head - dir * back, head + dir * front, r * 0.94, r * 1.03, SHELL, BEZEL, id, head_segs);
                    self.lit_disc_mat(face - dir * 0.001, dir, b.lens, glow, id, 8, lit, 2.2);
                } else {
                    let inset = if can { 0.020 } else { 0.009 };
                    self.lathe_profile(head, dir, &[(-back - 0.04, 0.), (-back - 0.04, r * 0.55),
                        (-back, r * 0.95), (front - 0.03, r), (front - 0.025, r * 1.07),
                        (front, r * 1.07), (front, r * 0.96), (front - inset, r * 0.92), (front - inset, 0.)],
                        SHELL, id, head_segs);
                    self.set_mat(0.4);
                    self.lathe_profile(face, dir, &[(-0.001, r * 0.96), (-inset, r * 0.88),
                        (-inset, r * 0.62)], [136, 140, 151], id, head_segs);
                    if can {
                        self.convex_lens(face, dir, b.lens, 0.018, lens, id, head_segs, lit, 2.35);
                    } else {
                        self.lens_array(f, face, b.lens, lod);
                        if lod == 2 {
                            for k in 0..4 {
                                let z = back - 0.012 - k as f32 * 0.022;
                                self.tube_open(head - dir * z, head - dir * (z - 0.01), r * 1.06, r * 1.06, METAL, id, head_segs);
                            }
                        }
                    }
                    if can || lod == 2 {
                        self.set_mat(0.2);
                        for ax in [u, w, u * -1., w * -1.] {
                            let leaf = (dir * 0.84 + ax * 0.54).unit();
                            let hinge = face + ax * (r * 1.04);
                            let half = r * if can { 0.46 } else { 0.28 };
                            self.chamfer_box(hinge + leaf * half, dir.cross(ax), leaf, v(r * 0.94, half, 0.003),
                                0.002, [24, 25, 30], id, lod);
                        }
                    }
                }
                if has_ring {
                    let ring_segs = if lod >= 2 { 16 } else if lod == 1 { 12 } else { 8 };
                    let ring_cols = optics::led_ring_colors(ring_fx, ring_segs, time, ring_rgb, vu);
                    let ring_rad = r * 0.94;
                    let dot_r = (ring_rad * TAU / ring_segs as f32 * 0.32).clamp(0.008, 0.018);
                    for (k, rcol) in ring_cols.into_iter().enumerate() {
                        let a = k as f32 * TAU / ring_segs as f32;
                        let p_led = face + dir * 0.004 + (u * a.cos() + w * a.sin()) * ring_rad;
                        let seg_lit = lit || rcol.iter().any(|&c| c > 12);
                        self.lit_disc_mat(p_led, dir, dot_r, rcol, id, 6, seg_lit, 2.4);
                    }
                }
            }
            Shape::Bar | Shape::Tile => {
                let tile = shape == Shape::Tile;
                let long = right;
                let third = long.cross(dir);
                let (hx, hz) = if tile { (0.3, 0.3) } else { (0.5, 0.065) };
                self.set_mat(0.2);
                self.chamfer_box(head, long, dir, v(hx, 0.045, hz), 0.009, SHELL, id, lod);
                if lod >= 1 {
                    self.set_mat(0.6);
                    self.frame_box(head + dir * 0.046, long, dir, v(hx - 0.01, 0.002, hz - 0.01), BEZEL, id);
                }
                let n = f.cells.clamp(1, 64);
                let cell_color = |i: usize, total: usize| -> [u8; 3] {
                    if !lit { return glow; }
                    if matches!(fx, 6 | 7 | 12 | 13) && total > 1 {
                        let frac = i as f32 / total as f32;
                        let lum = glow.iter().copied().max().unwrap_or(200) as f32 / 255.0;
                        shade(hsv((frac * if fx == 7 { 0.35 } else { 1.0 } + time * 0.25).rem_euclid(1.0)), lum * 1.15)
                    } else {
                        glow
                    }
                };
                if tile {
                    if lod == 0 {
                        self.lit_panel_mat(head + dir * 0.049, long, dir, v(0.25, 0.003, 0.25), glow, id, lit, 2.1);
                    } else {
                        let side = (n as f32).sqrt().ceil().max(1.) as usize;
                        let pitch = 0.56 / side as f32;
                        let dot_segs = if lod >= 2 { 8 } else { 6 };
                        let total = side * side;
                        for i in 0..total {
                            let (cx, cz) = ((i % side) as f32, (i / side) as f32);
                            let c = head + dir * 0.049 + long * (-0.28 + (cx + 0.5) * pitch) + third * (-0.28 + (cz + 0.5) * pitch);
                            self.lit_disc_mat(c, dir, pitch * 0.28, cell_color(i, total), id, dot_segs, lit, 2.2);
                        }
                    }
                } else {
                    if lod == 0 {
                        self.lit_panel_mat(head + dir * 0.049, long, dir, v(0.46, 0.003, 0.042), glow, id, lit, 2.2);
                    } else {
                        let pitch = 0.96 / n as f32;
                        for i in 0..n {
                            let c = head + dir * 0.049 + long * (-0.48 + (i as f32 + 0.5) * pitch);
                            self.lit_panel_mat(c, long, dir, v(pitch * 0.4, 0.003, 0.042), cell_color(i, n), id, lit, 2.3);
                        }
                    }
                    self.set_mat(0.4);
                    for s in [-1., 1.] {
                        if lod >= 1 {
                            self.frame_box(head + long * (s * 0.505), long, dir, v(0.012, 0.05, 0.072), METAL, id);
                        }
                        let at = long * (s * 0.36);
                        self.frame_box((pos + head) * 0.5 + at, long, up, v(0.02, (pos - head).len() * 0.5 + 0.01, 0.006), METAL, id);
                        self.omega_clamp(pos + at, long, up, 0.054, id, lod);
                    }
                }
            }
            Shape::Panel { cells } => {
                let long = right;
                let third = long.cross(dir);
                let cols = if cells == 0 { 1 } else { cells.min(4) };
                let rows = if cells == 0 { 1 } else { cells.div_ceil(cols) };
                let (hx, hz) = if cells == 0 { (0.22, 0.11) } else { (0.065 * cols as f32 + 0.025, 0.065 * rows as f32 + 0.025) };
                self.bracket(pos, head, up, long, hx, id, lod);
                self.set_mat(0.2);
                self.chamfer_box(head - dir * 0.01, long, dir, v(hx, 0.055, hz), 0.012, SHELL, id, lod);
                if lod >= 2 {
                    self.set_mat(0.4);
                    for k in 0..3 {
                        self.frame_box(head - dir * 0.07, long, dir, v(hx * 0.9, 0.006, hz * (0.3 + 0.25 * k as f32)), METAL, id);
                    }
                }
                self.set_mat(0.4);
                self.frame_box(head + dir * 0.046, long, dir, v(hx - 0.012, 0.002, hz - 0.012), [72, 74, 82], id);
                if cells == 0 {
                    self.lit_panel_mat(head + dir * 0.05, long, dir, v(hx * 0.82, 0.004, 0.028), glow, id, lit, 3.2);
                } else {
                    let cell_segs = if lod >= 2 { 14 } else if lod == 1 { 8 } else { 6 };
                    for i in 0..cells {
                        let (cx, cz) = ((i % cols) as f32, (i / cols) as f32);
                        let c = head + dir * 0.049 + long * ((cx - (cols as f32 - 1.) * 0.5) * 0.13) + third * ((cz - (rows as f32 - 1.) * 0.5) * 0.13);
                        if lod >= 1 {
                            self.set_mat(0.4);
                            self.tube_open(c - dir * 0.003, c + dir * 0.012, 0.058, 0.055, [92, 96, 108], id, cell_segs);
                        }
                        self.lit_disc_mat(c + dir * 0.013, dir, 0.046, glow, id, cell_segs, lit, 2.9);
                    }
                }
            }
        }
        self.gpu_mat = prev_mat;
    }
}

#[cfg(test)]
mod multi_cell_render_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn aperture_glare_and_tungsten_match_the_beam_even_with_zero_room_haze() {
        let camera = Camera { target: v(0., 3., 0.), distance: 10., yaw: 0., pitch: 0., preset: 0 };
        for (kind, attrs, kelvin, flare, warm) in [
            ("Beam", "dimmer", 0., 3, false), ("Spot", "dimmer pan red", 0., 3, false),
            ("Profile", "dimmer", 3200., 3, true), ("Scanner", "dimmer", 0., 3, false),
            ("Spot", "dimmer", 0., 5, true), ("Blinder", "dimmer", 0., 5, true),
            ("Followspot", "dimmer", 0., 5, false), ("Wash", "dimmer pan red", 0., 6, false),
            ("Par", "dimmer red", 0., 6, false), ("Pixel bar", "dimmer red", 0., 6, false),
            ("LED tube", "dimmer red", 0., 6, false), ("Strobe", "dimmer", 0., 6, false),
        ] {
            let mut show = Show::default();
            show.stage.haze = 0.;
            show.stage.lens_flare = 1.;
            let mut profile = Profile::new(kind, kind, attrs);
            profile.color_temp_k = kelvin;
            show.profiles.push(profile);
            show.patch(show.profiles.len() - 1, kind, 1, 1, 1, false).unwrap();
            show.fixtures[0].pos = camera.target;
            show.fixtures[0].home = Program { dim: 0.25, tilt: 90., ..Default::default() };
            show.profiles.push(Profile::new("Hazer", "Hazer", "dimmer"));
            show.patch(show.profiles.len() - 1, "Hazer", 1, 10, 1, false).unwrap();
            show.fixtures[1].home.dim = 1.;
            let (frame, _) = StageCache::default().prepare_gpu_frame(
                1, &show, &Looks::new(), &camera, 640, 360, false, true, 0., false, &Default::default(),
            );
            let lens = frame.sprites.iter().find(|s| s.kind == flare).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(lens.color[0] > 1.5 * lens.color[2], warm, "{kind}");
            let beam = &frame.beams[0];
            assert_eq!(beam.color[0] > 1.5 * beam.color[2], warm, "{kind}");
            if warm {
                assert!(frame.dynamic_verts.iter().any(|v| v.mat > 1. && v.color[0] > 1.5 * v.color[2]), "{kind}");
            }
            assert!(beam.haze_gain == 0. && beam.pool_energy > 0., "{kind}");
        }
    }

    fn test_projection(distance: f32) -> Projection {
        let camera = Camera { target: v(0., 3., 0.), distance, yaw: 0., pitch: 0., preset: 0 };
        Projection::new(&camera, 1600, 900, &Stage::default())
    }

    fn xyz([x, y, z]: [f32; 3]) -> V { v(x, y, z) }

    fn check_triangles(name: &str, vertices: &[GpuVertex]) {
        assert!(!vertices.is_empty() && vertices.len() % 3 == 0, "{name}");
        for (i, tri) in vertices.chunks_exact(3).enumerate() {
            let [a,b,c] = [0,1,2].map(|k| xyz(tri[k].pos));
            let face = (b - a).cross(c - a);
            assert!(face.finite() && face.len() > 0., "{name} degenerate triangle {i}: {a:?} {b:?} {c:?}");
            for vertex in tri {
                let n = xyz(vertex.normal);
                assert!(xyz(vertex.pos).finite() && (n.len()-1.).abs() < 0.001, "{name} invalid normal {i}: {n:?}");
                assert!(face.dot(n) > 0., "{name} reversed triangle {i}: {a:?} {b:?} {c:?}, {n:?}");
                assert!(vertex.color.iter().all(|c| (0.0..=1.).contains(c)));
                assert!([0.2, 0.36, 0.4, 0.45, 0.6, 0.62].contains(&vertex.mat)
                    || (0.95..=3.61).contains(&vertex.mat), "{name} material {}", vertex.mat);
            }
        }
    }

    fn check_closed(name: &str, vertices: &[GpuVertex], center: V) {
        check_triangles(name, vertices);
        let mut edges = BTreeMap::new();
        for t in vertices.chunks_exact(3) {
            let [a,b,c] = [0,1,2].map(|k| xyz(t[k].pos));
            assert!((b-a).cross(c-a).dot(a-center) > 0., "{name}: inward face");
            for i in 0..3 {
                let key = |k: usize| t[k].pos.map(|x| (x * 1e6).round() as i32);
                let (p,q) = (key(i), key((i+1)%3));
                let e = edges.entry((p.min(q),p.max(q))).or_insert([0,0]);
                e[usize::from(p < q)] += 1;
            }
        }
        assert!(edges.values().all(|e| *e == [1,1]), "{name}: open seam or inconsistent winding");
    }

    #[test]
    fn touring_fixture_shapes_emit_valid_ccw_geometry_across_lods() {
        let pos = v(0., 3., 0.);
        let rot = v(17., -33., 11.);
        let base = MeshPose::base(pos, rot);
        for lod in 0..=2 {
            let mut r = Surface::new_gpu_collector(test_projection(3.));
            r.set_mat(0.2);
            r.chamfer_box(pos, base.x, base.y, v(0.23, 0.17, 0.12), 0.015, SHELL, 1, lod);
            let verts = r.gpu_verts.as_mut().unwrap();
            assert_eq!(verts.len(), if lod == 0 { 36 } else { 132 });
            check_closed("bevel", verts, pos);
            verts.clear();
            r.lathe_profile(pos, base.z, &[(-0.2,0.),(-0.2,0.08),(-0.1,0.12),(0.2,0.1),(0.2,0.)], METAL, 1, 16);
            check_closed("barrel", r.gpu_verts.as_ref().unwrap(), pos);
        }
        use Shape::*;
        let moving = "dimmer pan tilt";
        let spot = Mover { wash: false, beam: false, profile: false };
        let framing = Mover { profile: true, wash: false, beam: false };
        for (name, kind, channels, expected) in [
            ("Beam 7R", "Beam", moving, Mover { wash: false, beam: true, profile: false }),
            ("Spot", "Spot", moving, spot),
            ("Framing Spot", "Spot", moving, framing),
            ("Ellipsoidal", "Moving head", moving, framing),
            ("Bee-Eye", "Wash", moving, Mover { wash: true, beam: false, profile: false }),
            ("Followspot", "Spot", "dimmer", Followspot),
            ("Source Four", "Spot", "dimmer", Followspot),
            ("Molefay 2-lite", "Spot", "dimmer", Blinder { cells: 2 }),
            ("Mini Brute 4-lite", "Strobe", "dimmer", Blinder { cells: 4 }),
            ("8-lite", "Blinder", "dimmer", Blinder { cells: 8 }),
            ("Astera Titan", "Pixel bar", "red red red red", LedTube),
            ("Scanner", "Scanner", moving, Scanner),
            ("RGB Strobe Strip", "Strobe", "red white", StrobeStrip),
            ("PAR", "Wash", "red", Par),
            ("PAR Can", "Spot", "dimmer", Can),
            ("Pixel bar", "Pixel bar", "red red red", Bar),
            ("COB panel", "Wash", "red", Panel { cells: 2 }),
            ("Strobe", "Spot", "dimmer", Panel { cells: 0 }),
            ("LED floor", "Wash", "red red red red", Tile),
        ] {
            let pf = Profile::new(name, kind, channels);
            let meta = ProfileMeta::from_profile(&pf);
            assert_eq!(meta.shape, expected, "{name}");
            let old_optics = match expected {
                Mover { beam: true, .. } => Some([0.365, 0.30, 0.060]),
                Mover { profile: false, .. } => Some([0.321, 0.22, 0.075]),
                Scanner => Some([0.48, 0.16, 0.052]),
                Par => Some([0.138, 0.12, 0.1012]),
                Can => Some([0.303, 0.45, 0.1012]),
                _ => None,
            };
            if let Some([drop, length, lens]) = old_optics {
                let b = &meta.housing;
                assert!((b.drop-drop).abs() + (b.length-length).abs() + (b.lens-lens).abs() < 1e-6, "{name}");
            }
            let mut last = 0;
            for (lod, distance) in [40.,12.,3.].into_iter().enumerate() {
                for (pan, tilt) in [(0.,0.), (31.,57.), (90.,90.)] {
                    let mut r = Surface::new_gpu_collector(test_projection(distance));
                    let f = FixtureBody {
                        shape: meta.shape, body: &meta.housing, meshes: None, pos, rot,
                        head: pos - base.y * meta.housing.drop, id: 7,
                        dir: rot_pan_tilt(v(0., -1., 0.), pan, tilt).rotate(rot),
                        right: rot_pan_tilt(v(1., 0., 0.), pan, tilt).rotate(rot),
                        lens: [220, 135, 72], lit: tilt != 0., cells: meta.cells,
                        cell_specs: &[], resolved_cells: &[], fx: 6, time: 1., has_ring: false,
                        ring_fx: 0, ring_rgb: [0; 3], strip_fx: 0, vu: 1.,
                    };
                    r.fixture_body(&f);
                    assert_eq!(r.gpu_mat, 0.);
                    let vertices = r.gpu_verts.unwrap();
                    check_triangles(name, &vertices);
                    if tilt == 0. {
                        assert!(vertices.len() > last, "{name} lod {lod}: {} <= {last}", vertices.len());
                        last = vertices.len();
                        if lod > 0 && matches!(expected, Mover { .. } | Followspot | Par | Can | LedTube | Blinder { .. }) {
                            assert!(vertices.iter().any(|p| p.mat == 0.62), "{name}: unlit glass");
                        }
                    } else {
                        assert!(vertices.iter().any(|p| p.mat > 1.5), "{name}: missing emitter");
                    }
                }
            }
        }
        for kind in ["Laser", "Flame machine", "CO2 jet", "Spark machine", "Fog machine", "Hazer", "Confetti"] {
            let mut last = 0;
            for distance in [40., 12., 3.] {
                for active in [false, true] {
                    let mut r = Surface::new_gpu_collector(test_projection(distance));
                    r.effect_body(kind, pos, rot, [255; 3], active, 1);
                    assert_eq!(r.gpu_mat, 0.);
                    let vertices = r.gpu_verts.unwrap();
                    check_triangles(kind, &vertices);
                    if !active {
                        assert!(vertices.iter().all(|p| p.mat < 0.95), "{kind} inactive");
                        assert!(vertices.len() > last, "{kind}: LODs");
                        last = vertices.len();
                    } else if distance < 40. {
                        assert!(vertices.iter().any(|p| p.mat >= 0.95), "{kind} active");
                    }
                }
            }
        }
        // Tubes follow each physical cell even when the fixture numbers them right to left.
        let (mut show, looks, states) = make_bar_show(10, true, 0.9);
        show.profiles[0].name = "Titan Pixel Tube".into();
        let mut cache = StageCache::default();
        for distance in [40., 12., 3.] {
            let cam = Camera { target: show.fixtures[0].pos, distance, yaw: 0., pitch: 0., preset: 0 };
            let (frame, _) = cache.prepare_gpu_frame_with_cells(1, &show, &looks, Some(&states),
                &cam, 1600, 900, false, true, 0., false, &optics::Phases::new(), 0., 0.4, 0.5, 0.5, true);
            check_triangles("pixel tube", &frame.dynamic_verts);
            let lit: Vec<_> = frame.dynamic_verts.iter().filter(|p| p.mat > 1.).collect();
            assert!(!lit.is_empty() && lit.len() % 10 == 0);
            for (i, section) in lit.chunks_exact(lit.len() / 10).enumerate() {
                let x = section.iter().map(|p| p.pos[0]).sum::<f32>() / section.len() as f32;
                assert!((x - (0.45 - 0.1 * i as f32)).abs() < 1e-5);
                assert!(section.iter().all(|p| p.color[i % 3] > 0.9));
            }
        }
    }

    fn make_fixture(id: u32, name: &str, profile: usize, address: u16, pos: V, home: Program) -> Fixture {
        Fixture {
            mvr_uuid: String::new(),
            id,
            name: name.into(),
            profile,
            universe: 1,
            address,
            pos,
            rot: v(0.0, 0.0, 0.0),
            home,
            invert_pan: false,
            invert_tilt: false,
            channels: BTreeMap::new(),
            blackout_color_jump: false,
            blackout_gobo_jump: false,
            front_display: None,
            swap_pan_tilt: false,
            pan_offset: 0.0,
            tilt_offset: 0.0,
            pan_limit: None,
            tilt_limit: None,
            dimmer_curve: DimmerCurve::Linear,
            fixture_id: String::new(),
            mvr_layer: String::new(),
            mvr_class: String::new(),
        }
    }

    #[test]
    fn gdtf_3ds_models_import_normalize_and_articulate_pan_tilt() {
        fn chunk(kind: u16, data: &[u8]) -> Vec<u8> {
            let mut out = kind.to_le_bytes().to_vec();
            out.extend_from_slice(&(6 + data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
            out
        }
        fn mesh(n: usize) -> Vec<u8> {
            let mut verts = 8u16.to_le_bytes().to_vec();
            for k in 0..8 {
                for (axis, span) in [110., 190., 270.].into_iter().enumerate() {
                    let coord: f32 = 15. + if k & (1 << axis) != 0 { span } else { 0. };
                    verts.extend_from_slice(&coord.to_le_bytes());
                }
            }
            let mut faces = (n as u16).to_le_bytes().to_vec();
            // Deliberately reverse all but one face to exercise both winding repairs.
            let quads = [[0u16,1,5,4], [2,6,7,3], [0,2,3,1], [4,5,7,6], [0,4,6,2], [1,3,7,5]];
            for i in 0..n {
                let [a,b,c,d] = quads[(i / 2) % 6];
                let tri = if i == 5 { [a,c,d] } else if i % 2 == 0 { [a,c,b] } else { [a,d,c] };
                for index in tri { faces.extend_from_slice(&index.to_le_bytes()); }
                faces.extend_from_slice(&7u16.to_le_bytes());
            }
            let mut data = chunk(0x4110, &verts);
            data.extend(chunk(0x4120, &faces));
            let mut obj = b"test\0".to_vec();
            obj.extend(chunk(0x4100, &data));
            chunk(0x4d4d, &chunk(0x3d3d, &chunk(0x4000, &obj)))
        }
        let xml = r#"<GDTF DataVersion="1.2"><FixtureType Name="Touring Spot">
            <Models>
              <Model Name="Foot" File="body.3DS" Length="0.4" Width="0.28" Height="0.12"/>
              <Model Name="Fork" File="fork" Length="0.32" Width="0.09" Height="0.25"/>
              <Model Name="Case" File="head" Length="0.21" Width="0.18" Height="0.30"/>
              <Model Name="Glass" PrimitiveType="Cylinder" File=""/>
            </Models>
            <Geometries>
              <Geometry Name="Base" Model="Foot">
                <Axis Name="Pan" Model="Fork" Position="{1,0,0,0.02}{0,1,0,0.01}{0,0,1,-0.1}{0,0,0,1}">
                  <Axis Name="Tilt" Position="{1,0,0,0}{0,1,0,0}{0,0,1,-0.24}{0,0,0,1}">
                    <Geometry Name="Housing" Model="Case" Position="{-1,0,0,0}{0,1,0,0}{0,0,1,0}{0,0,0,1}"/>
                    <Beam Name="Lens" Model="Glass" BeamRadius="0.058" Position="{1,0,0,0}{0,1,0,0}{0,0,1,-0.16}{0,0,0,1}"/>
                  </Axis>
                </Axis>
              </Geometry>
            </Geometries>
            <DMXModes><DMXMode Name="Standard" Geometry="Base"><DMXChannels>
              <DMXChannel Offset="1" Geometry="Pan"><LogicalChannel Attribute="Pan"><ChannelFunction Attribute="Pan" DMXFrom="0/1" PhysicalFrom="-270" PhysicalTo="270"/></LogicalChannel></DMXChannel>
              <DMXChannel Offset="2" Geometry="Tilt"><LogicalChannel Attribute="Tilt"><ChannelFunction Attribute="Tilt" DMXFrom="0/1" PhysicalFrom="-135" PhysicalTo="135"/></LogicalChannel></DMXChannel>
              <DMXChannel Offset="3" Geometry="Lens"><LogicalChannel Attribute="Dimmer"><ChannelFunction Attribute="Dimmer" DMXFrom="0/1" PhysicalFrom="0" PhysicalTo="1"/></LogicalChannel></DMXChannel>
            </DMXChannels></DMXMode></DMXModes>
        </FixtureType></GDTF>"#;
        let imported = |head: &[u8]| {
            let mut zip = crate::zip_io::ZipWriter::new();
            zip.add_stored("description.xml", xml.as_bytes()).unwrap();
            zip.add_stored("MODELS/3Ds_Low/BODY.3dS", &mesh(12)).unwrap();
            zip.add_stored("models/3ds_default/body.3ds", &mesh(1)).unwrap();
            zip.add_stored("models/3ds_default/Fork.3DS", &mesh(12)).unwrap();
            zip.add_stored("models/3ds/fork.3ds", &mesh(1)).unwrap();
            if !head.is_empty() { zip.add_stored("models/3ds/head.3ds", head).unwrap(); }
            let (_, value) = crate::interchange::parse_gdtf(&zip.finish()).unwrap().pop().unwrap();
            if value.get("models").is_none() {
                assert!(value["warning"].as_str().unwrap().contains("procedural housing"));
            }
            serde_json::from_value::<Profile>(value).unwrap()
        };
        let pf = imported(&mesh(12));
        assert_eq!(pf.models.len(), 3);
        assert_eq!(pf.geometries[0].model, "Foot");
        assert_eq!(pf.geometries[4].model, "Glass");
        assert!(pf.geometries[2].model.is_empty());
        assert_eq!(pf.cells()[0].radius, 0.058);
        assert!(pf.validate_extensions().is_ok());
        let reloaded: Profile = serde_json::from_slice(&serde_json::to_vec(&pf).unwrap()).unwrap();
        assert_eq!(reloaded.models, pf.models);
        assert_eq!(reloaded.geometries, pf.geometries);
        for (m, dims) in pf.models.iter().zip([[0.4,0.12,0.28], [0.32,0.25,0.09], [0.21,0.30,0.18]]) {
            assert_eq!(m.tris.len(), 12);
            assert_eq!(m.dims, dims);
            for tri in &m.tris {
                let [a,b,c] = tri.map(xyz);
                assert!((b-a).cross(c-a).dot(a) > 0.);
                for p in tri {
                    for k in 0..3 { assert!((p[k].abs() * 2. - dims[k]).abs() < 1e-6); }
                }
            }
        }
        let full = imported(&mesh(MAX_GDTF_PROFILE_TRIS - 24));
        assert_eq!(full.models.iter().map(|m| m.tris.len()).sum::<usize>(), MAX_GDTF_PROFILE_TRIS);
        assert!(full.validate_extensions().is_ok());
        let mut excess = pf.clone();
        excess.models[0].tris.resize(MAX_GDTF_PROFILE_TRIS, [[0.; 3]; 3]);
        assert!(excess.validate_extensions().is_err());
        for bad in [vec![], b"broken".to_vec(), mesh(MAX_GDTF_PROFILE_TRIS - 23)] {
            let fallback = imported(&bad);
            assert!(fallback.models.is_empty());
            assert_eq!(fallback.channels, pf.channels);
            assert_eq!(fallback.cells(), pf.cells());
            assert_eq!(fallback.unverified, pf.unverified);
        }

        let pos = v(0., 3.4, 0.);
        let rot = v(7., -23., 12.);
        let mut show = Show { profiles: vec![pf], ..Show::default() };
        let mut fixture = make_fixture(1, "Test", 0, 1, pos, Program::default());
        fixture.rot = rot;
        show.fixtures.push(fixture);
        show.next_id = 2;
        let mut cache = StageCache::default();
        let frame = |cache: &mut StageCache, pan, tilt, distance| {
            let camera = Camera { target: v(0., 3., 0.), yaw: 0., pitch: 0., distance, preset: 0 };
            let looks = Looks::from([(1, Program { dim: 1., rgb: [255; 3], pan, tilt, ..Default::default() })]);
            cache.prepare_gpu_frame(1, &show, &looks, &camera, 1600, 900, false, true, 0., false, &optics::Phases::new()).0
        };
        let rest = frame(&mut cache, 0., 0., 3.);
        let parts = cache.meta[0].meshes.parts.as_ptr();
        let panned = frame(&mut cache, 60., 0., 3.);
        let tilted = frame(&mut cache, 60., 45., 3.);
        assert_eq!(parts, cache.meta[0].meshes.parts.as_ptr());
        let pan_pivot = v(0.02, -0.1, -0.01);
        let tilt_pivot = pan_pivot + v(0., -0.24, 0.);
        for (input, pan, tilt) in [(&rest, 0., 0.), (&panned, 60., 0.), (&tilted, 60., 45.)] {
            check_triangles("GDTF", &input.dynamic_verts);
            let world = |local: V| pos + local.rotate(rot);
            let head_rot = v(-tilt, pan, 0.);
            for (i, pivot) in [V::default(), pan_pivot, tilt_pivot].into_iter().enumerate() {
                let part = &input.dynamic_verts[i*36..(i+1)*36];
                check_closed("3DS part", part, world(pivot));
                for (k, vertex) in part.iter().enumerate() {
                    let local = (xyz(rest.dynamic_verts[i*36+k].pos) - pos).unrotate(rot);
                    let rotation = [V::default(), v(0., pan, 0.), head_rot][i];
                    assert!((xyz(vertex.pos) - world(pivot + (local-pivot).rotate(rotation))).len() < 1e-5);
                }
            }
            assert_eq!(input.beams.len(), 1);
            let beam = &input.beams[0];
            let axis = v(0., -1., 0.).rotate(head_rot).rotate(rot);
            assert!((beam.axis-axis).len() < 1e-5);
            assert!((beam.origin - (world(tilt_pivot) + axis * 0.162)).len() < 1e-5);
            assert!(input.dynamic_verts.iter().any(|p| p.mat >= 2. && (xyz(p.pos)-beam.origin).len() < 1e-5));
        }
        let far = frame(&mut cache, 60., 45., 40.);
        assert!(!far.dynamic_verts.is_empty() && far.dynamic_verts.len() < tilted.dynamic_verts.len());
        assert!((far.beams[0].origin - tilted.beams[0].origin).len() < 1e-5);
        let looks = Looks::from([(1, Program { dim: 1., rgb: [255; 3], pan: 60., tilt: 45., ..Default::default() })]);
        let client = client_geometry(&show, &looks, 0., &optics::Phases::new());
        assert_eq!(client.rays.len(), 1);
        assert!((client.rays[0].0.origin - tilted.beams[0].origin).len() < 1e-5);

        // Two references to the same geometry, each driven by its own cell motors.
        for x in [-0.4, 0.4] {
            let mut reference = GeometryNode {
                kind: GeometryKind::Reference, ref_geometry: "Base".into(), ..Default::default()
            };
            reference.matrix[3] = x;
            show.profiles[0].geometries.push(reference);
        }
        let states = CellLooks::from([(1, [(0., 0.), (60., 45.)].map(|(pan, tilt)| CellState {
            pan: Some(pan), tilt: Some(tilt), dim: 1., rgb: [255; 3], ..Default::default()
        }).to_vec())]);
        let camera = Camera { target: pos, yaw: 0., pitch: 0., distance: 3., preset: 0 };
        let (pair, _) = cache.prepare_gpu_frame_with_cells(2, &show, &looks, Some(&states),
            &camera, 1600, 900, false, true, 0., false, &optics::Phases::new(), 0., 0.4, 0.5, 0.5, true);
        assert_eq!(pair.beams.len(), 2);
        for (i, reference) in [&rest, &tilted].into_iter().enumerate() {
            let offset = v([-0.4, 0.4][i], 0., 0.).rotate(rot);
            assert!((pair.beams[i].origin - reference.beams[0].origin - offset).len() < 1e-5);
            for k in 0..108 {
                let actual = xyz(pair.dynamic_verts[i * 108 + k].pos);
                assert!((actual - xyz(reference.dynamic_verts[k].pos) - offset).len() < 1e-5);
            }
        }
    }

    fn make_bar_show(n_cells: usize, reverse_dmx_order: bool, bar_width: f32) -> (Show, Looks, CellLooks) {
        let mut channels = Vec::with_capacity(n_cells * 3);
        let mut cells = Vec::with_capacity(n_cells);
        for i in 0..n_cells {
            channels.extend(["red".to_string(), "green".to_string(), "blue".to_string()]);
            // Place cells across [-bar_width/2, +bar_width/2], optionally reversing DMX order right-to-left
            // to prove manufacturer DMX chart order (not left-to-right heuristics) drives rendering.
            let phys_idx = if reverse_dmx_order { n_cells - 1 - i } else { i };
            let x = if n_cells == 1 {
                0.0
            } else {
                -bar_width * 0.5 + bar_width * (phys_idx as f32 / (n_cells - 1) as f32)
            };
            let mut ch = CellChannels::default();
            ch.red = Some((i * 3) as u16);
            ch.green = Some((i * 3 + 1) as u16);
            ch.blue = Some((i * 3 + 2) as u16);
            cells.push(GeometryCell {
                name: format!("Pixel {}", i + 1),
                order: i as u16,
                local_pos: v(x, 0.0, 0.0),
                local_dir: v(0.0, -1.0, 0.0),
                radius: (bar_width / (n_cells.max(1) as f32 * 2.6)).clamp(0.012, 0.045),
                mount: CellMount::Static,
                dmx_break: 1,
                channel_offsets: ch,
            });
        }
        // Shuffle stored order so Profile::cells() sorting by `order` is also exercised.
        cells.reverse();
        let pf = Profile {
            name: format!("Test Bar {n_cells}px"),
            kind: "Pixel bar".into(),
            channels,
            cells,
            ..Profile::new("Test Bar", "Pixel bar", "")
        };
        let mut show = Show::default();
        show.profiles.clear();
        show.stage.haze = 0.5;
        show.profiles.push(pf);
        let home = Program { dim: 1.0, rgb: [255, 255, 255], ..Program::default() };
        show.fixtures.push(make_fixture(101, "Bar 1", 0, 1, v(0.0, 4.0, 0.0), home));
        let mut looks = Looks::new();
        looks.insert(101, home);

        let mut states = Vec::with_capacity(n_cells);
        for i in 0..n_cells {
            let rgb = match i % 3 {
                0 => [255, 16, 16],
                1 => [16, 255, 16],
                _ => [16, 16, 255],
            };
            states.push(CellState { rgb, dim: 1.0, ..CellState::default() });
        }
        let mut cell_looks = CellLooks::new();
        cell_looks.insert(101, states);
        (show, looks, cell_looks)
    }

    #[test]
    fn one_ten_and_sixteen_cell_bars_render_in_exact_dmx_order_and_positions() {
        let cam = Camera::default();
        let phases = optics::Phases::new();
        for (n_cells, reverse_dmx, width) in [(1usize, false, 0.2), (10, true, 1.0), (16, true, 1.5)] {
            let (show, looks, cell_looks) = make_bar_show(n_cells, reverse_dmx, width);
            let specs = show.profiles[0].cells();
            assert_eq!(specs.len(), n_cells);
            for (idx, s) in specs.iter().enumerate() {
                assert_eq!(s.order as usize, idx, "cells() must sort by manufacturer DMX order");
            }

            let mut cache = StageCache::default();
            let (gpu_in, _) = cache.prepare_gpu_frame_with_cells(
                1,
                &show,
                &looks,
                Some(&cell_looks),
                &cam,
                640,
                360,
                false,
                true,
                0.0,
                false,
                &phases,
                0.0,
                0.4,
                0.5,
                0.5,
                true,
            );
            assert_eq!(
                gpu_in.beams.len(),
                n_cells,
                "{n_cells}-cell bar must emit exactly {n_cells} per-cell volumetric beams"
            );

            for (idx, (beam, spec)) in gpu_in.beams.iter().zip(specs.iter()).enumerate() {
                let expected_pos = show.fixtures[0].pos + spec.local_pos + v(0.0, -0.002, 0.0);
                assert!(
                    (beam.origin - expected_pos).len() < 1e-3,
                    "cell {idx} ({n_cells}px): expected origin {:?}, got {:?}",
                    expected_pos,
                    beam.origin
                );
                // Verify exact DMX order color assignment (R, G, B cycling by order).
                let c = beam.color;
                match idx % 3 {
                    0 => assert!(c[0] > c[1] && c[0] > c[2], "cell {idx} expected red-dominant, got {c:?}"),
                    1 => assert!(c[1] > c[0] && c[1] > c[2], "cell {idx} expected green-dominant, got {c:?}"),
                    _ => assert!(c[2] > c[0] && c[2] > c[1], "cell {idx} expected blue-dominant, got {c:?}"),
                }
            }

            // Verify housing bounding box spans the full cell array width.
            let min_x = gpu_in.dynamic_verts.iter().map(|vtx| vtx.pos[0]).fold(f32::INFINITY, f32::min);
            let max_x = gpu_in.dynamic_verts.iter().map(|vtx| vtx.pos[0]).fold(f32::NEG_INFINITY, f32::max);
            if n_cells > 1 {
                assert!(
                    max_x - min_x >= width,
                    "{n_cells}px bar housing span {:.3}m must cover cell span {width:.3}m",
                    max_x - min_x
                );
            }
        }

        // Verify FX fallback phase (`cell.order / N`) when CellLooks is None on a 10-cell bar.
        let (show, mut looks, _) = make_bar_show(10, true, 1.0);
        looks.get_mut(&101).unwrap().fx = 6;
        let resolved = resolve_fixture_cells(
            &show.profiles[0],
            &show.fixtures[0],
            looks[&101],
            [255, 255, 255],
            true,
            0.0,
            &show.profiles[0].cells(),
            None,
            &[],
        );
        assert_eq!(resolved.len(), 10);
        assert_ne!(resolved[0].rgb, resolved[5].rgb);
        assert!(resolved[0].world_pos.x > resolved[9].world_pos.x, "reversed DMX order places cell 0 on +X");
    }

    #[test]
    fn high_density_32_cell_bar_renders_all_emissive_cells_and_caps_volumetric_cones_at_16() {
        let (show, looks, cell_looks) = make_bar_show(32, false, 2.0);
        let cam = Camera::default();
        let phases = optics::Phases::new();
        let mut cache = StageCache::default();
        let (gpu_in, _) = cache.prepare_gpu_frame_with_cells(
            1,
            &show,
            &looks,
            Some(&cell_looks),
            &cam,
            640,
            360,
            false,
            true,
            0.0,
            false,
            &phases,
            0.0,
            0.4,
            0.5,
            0.5,
            true,
        );
        // Volumetric cones grouped <= 16 to protect P4 GPU budget.
        assert_eq!(gpu_in.beams.len(), MAX_VOLUMETRIC_CELL_CONES);
        // Every one of the 32 emissive LED cells must appear in dynamic_verts (no legacy 24-cell cap).
        let specs = show.profiles[0].cells();
        let emissive_xs: Vec<f32> = gpu_in
            .dynamic_verts
            .iter()
            .filter(|vtx| vtx.mat >= 2.0)
            .map(|vtx| vtx.pos[0])
            .collect();
        for (idx, s) in specs.iter().enumerate() {
            let ex = show.fixtures[0].pos.x + s.local_pos.x;
            assert!(
                emissive_xs.iter().any(|&x| (x - ex).abs() < 0.01),
                "cell {idx} at x={ex:.3} missing emissive geometry (24-cell cap regression)"
            );
        }
        // Grouped cones cover the full bar length from left to right in order.
        assert!(gpu_in.beams.first().unwrap().origin.x < -0.8);
        assert!(gpu_in.beams.last().unwrap().origin.x > 0.8);
        for w in gpu_in.beams.windows(2) {
            assert!(w[0].origin.x < w[1].origin.x);
        }
    }

    #[test]
    fn multi_head_subhead_and_moving_head_cells_transform_accurately() {
        // 1. 4-sub-head moving bar with independent per-head pan/tilt & RGB.
        let sub_xs = [-0.45f32, -0.15, 0.15, 0.45];
        let sub_cells: Vec<GeometryCell> = sub_xs
            .iter()
            .enumerate()
            .map(|(i, &x)| GeometryCell {
                name: format!("Head {}", i + 1),
                order: i as u16,
                local_pos: v(x, -0.22, 0.0),
                local_dir: v(0.0, -1.0, 0.0),
                radius: 0.055,
                mount: CellMount::SubHead,
                dmx_break: 1,
                channel_offsets: CellChannels::default(),
            })
            .collect();
        let sub_pf = Profile {
            name: "Quad Moving Bar".into(),
            kind: "Moving head".into(),
            channels: vec!["pan".into(), "tilt".into(), "dimmer".into(), "red".into(), "green".into(), "blue".into()],
            cells: sub_cells,
            ..Profile::new("Quad Moving Bar", "Moving head", "")
        };

        // 2. 7-cell MovingHead wash built via GeometryReference tree expansion.
        let mut geoms = vec![
            GeometryNode {
                name: "Head".into(),
                kind: GeometryKind::Head,
                parent: None,
                matrix: [1., 0., 0., 0., 0., 1., 0., -0.35, 0., 0., 1., 0.],
                ..GeometryNode::default()
            },
            GeometryNode {
                name: "PixelTemplate".into(),
                kind: GeometryKind::Beam,
                parent: None,
                matrix: IDENTITY_MAT3X4,
                beam: Some(BeamMeta { beam_radius_m: 0.032, ..BeamMeta::default() }),
                ..GeometryNode::default()
            },
        ];
        for k in 0..7usize {
            let (ox, oz) = if k == 0 {
                (0.0, 0.0)
            } else {
                let a = (k - 1) as f32 * TAU / 6.0;
                (a.cos() * 0.09, a.sin() * 0.09)
            };
            geoms.push(GeometryNode {
                name: format!("Cell{}", k + 1),
                kind: GeometryKind::Reference,
                parent: Some(0),
                matrix: [1., 0., 0., ox, 0., 1., 0., 0., 0., 0., 1., oz],
                ref_geometry: "PixelTemplate".into(),
                breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: (1 + k * 3) as u16 }],
                ..GeometryNode::default()
            });
        }
        let wash_pf = Profile {
            name: "7-Cell Wash".into(),
            kind: "Moving head".into(),
            channels: vec!["pan".into(), "tilt".into(), "dimmer".into(), "red".into(), "green".into(), "blue".into()],
            geometries: geoms,
            ..Profile::new("7-Cell Wash", "Moving head", "")
        };
        assert_eq!(wash_pf.cells().len(), 7);
        assert!(wash_pf.cells().iter().all(|c| c.mount == CellMount::MovingHead));

        let mut show = Show::default();
        show.profiles.clear();
        show.stage.haze = 0.5;
        show.profiles.push(sub_pf);
        show.profiles.push(wash_pf);
        let quad_home = Program { dim: 1.0, rgb: [255, 255, 255], ..Program::default() };
        let wash_home = Program { dim: 1.0, pan: 35.0, tilt: 28.0, rgb: [255, 255, 255], ..Program::default() };
        show.fixtures.push(make_fixture(201, "QuadBar", 0, 1, v(-2.0, 4.5, 0.0), quad_home));
        show.fixtures.push(make_fixture(202, "Wash7", 1, 40, v(2.0, 4.5, 0.0), wash_home));

        let mut looks = Looks::new();
        looks.insert(201, quad_home);
        looks.insert(202, wash_home);

        let mut cell_looks: CellLooks = BTreeMap::new();
        cell_looks.insert(
            201,
            vec![
                CellState { rgb: [255, 0, 0], dim: 1.0, pan: Some(0.0), tilt: Some(0.0), ..CellState::default() },
                CellState { rgb: [0, 255, 0], dim: 1.0, pan: Some(0.0), tilt: Some(30.0), ..CellState::default() },
                CellState { rgb: [0, 0, 255], dim: 1.0, pan: Some(90.0), tilt: Some(45.0), ..CellState::default() },
                CellState { rgb: [255, 255, 0], dim: 1.0, pan: Some(-45.0), tilt: Some(25.0), ..CellState::default() },
            ],
        );

        let cam = Camera::default();
        let phases = optics::Phases::new();
        let mut cache = StageCache::default();
        let (gpu_in, _) = cache.prepare_gpu_frame_with_cells(
            2,
            &show,
            &looks,
            Some(&cell_looks),
            &cam,
            640,
            360,
            false,
            true,
            0.0,
            false,
            &phases,
            0.0,
            0.4,
            0.5,
            0.5,
            true,
        );
        // 4 sub-head beams + 7 moving-head wash beams = 11 beams.
        assert_eq!(gpu_in.beams.len(), 11);

        // Verify the 4 sub-heads sit at exact mount X positions and steer along independent pan/tilt axes.
        let expected_angles = [(0.0f32, 0.0f32), (0.0, 30.0), (90.0, 45.0), (-45.0, 25.0)];
        for i in 0..4 {
            let b = &gpu_in.beams[i];
            let (pan, tilt) = expected_angles[i];
            let exp_dir = rot_pan_tilt(v(0.0, -1.0, 0.0), pan, tilt).unit();
            assert!(
                (b.axis - exp_dir).len() < 1e-3,
                "sub-head {i} expected axis {:?}, got {:?}",
                exp_dir,
                b.axis
            );
            let exp_origin = v(-2.0 + sub_xs[i], 4.5 - 0.22, 0.0) + exp_dir * 0.002;
            assert!(
                (b.origin - exp_origin).len() < 1e-3,
                "sub-head {i} expected origin {:?}, got {:?}",
                exp_origin,
                b.origin
            );
        }

        // Verify all 7 MovingHead wash cells face the shared fixture pan=35°, tilt=28° direction.
        let exp_wash_dir = rot_pan_tilt(v(0.0, -1.0, 0.0), 35.0, 28.0).unit();
        for k in 0..7 {
            let b = &gpu_in.beams[4 + k];
            assert!(
                (b.axis - exp_wash_dir).len() < 1e-3,
                "wash cell {k} expected axis {:?}, got {:?}",
                exp_wash_dir,
                b.axis
            );
        }
    }

    #[test]
    fn legacy_profile_without_cells_preserves_single_beam_fallback() {
        let mut show = Show::demo();
        show.fixtures.truncate(1);
        assert!(show.profiles[show.fixtures[0].profile].cells().is_empty());
        let mut looks = Looks::new();
        looks.insert(show.fixtures[0].id, Program { dim: 1.0, rgb: [255, 200, 120], ..Program::default() });
        let cam = Camera::default();
        let phases = optics::Phases::new();
        let mut cache = StageCache::default();
        let (gpu_in, _) = cache.prepare_gpu_frame_ex(
            3, &show, &looks, &cam, 640, 360, false, true, 0.0, false, &phases, 0.0, 0.4, 0.5, 0.5,
        );
        assert_eq!(gpu_in.beams.len(), 1);
        assert!(!gpu_in.dynamic_verts.is_empty());
    }

    #[test]
    fn profile_meta_optics_lut_matches_optics_exactly() {
        for (_, pf) in optics::templates() {
            let meta = ProfileMeta::from_profile(&pf);
            for sample in 0..8u8 {
                let p = Program {
                    gobo: sample.wrapping_mul(37),
                    prism: sample.wrapping_mul(41),
                    prism_rot: sample.wrapping_mul(31),
                    gobo_rot: sample.wrapping_mul(29),
                    frost: sample.wrapping_mul(35),
                    zoom: sample as f32 / 7.0,
                    iris: sample.wrapping_mul(33),
                    focus: sample.wrapping_mul(27),
                    cto: sample.wrapping_mul(19),
                    ctb: sample.wrapping_mul(17),
                    ..Default::default()
                };
                assert_eq!(meta.optics(&pf, &p), optics::optics(&pf, &p), "optics mismatch for {}", pf.name);
                assert_eq!(
                    meta.slot_image(&pf, p.gobo).map(|a| a.key()),
                    optics::slot_image(&pf, p.gobo).map(|a| a.key()),
                    "slot_image mismatch for {}",
                    pf.name
                );
            }
        }
    }

    #[test]
    fn dynamic_led_wall_bounce_samples_live_artwork_and_prefers_high_flux_lights() {
        assert_eq!(sample_art_average_linear(&[255, 0, 0, 0, 0, 255], 2, 1), [0.5, 0., 0.5]);
        assert!((sample_art_average_linear(&[128; 3], 1, 1)[0] - 0.21586).abs() < 1e-5);
        for (w, h) in [(128, 72), (512, 288)] {
            let stripes = [[255; 3], [0; 3]].as_flattened().repeat(w * h / 2);
            let bars = [[255; 12], [0; 12]].as_flattened().repeat(w * h / 8);
            assert_eq!(sample_art_average_linear(&stripes, w, h), [0.5; 3]);
            assert_eq!(sample_art_average_linear(&bars, w, h), [0.5; 3]);
        }
        for (w, h) in [(0, 3), (8, 4), (usize::MAX, 2)] {
            assert_eq!(sample_art_average_linear(&[255; 3], w, h), [0.; 3]);
        }

        let mut show = Show::default();
        let mut wall = crate::stage_tools::place(100, "LED wall", v(6., 3., 0.2), &show.stage, 0);
        wall.pos = v(0., 3., -3.);
        wall.color = [255, 0, 0];
        show.stage.objects.push(wall);
        let mut cache = StageCache::default();
        let mut frame = |key, show: &Show, time| cache.prepare_gpu_frame(
            key, show, &Looks::new(), &Camera::default(), 320, 180, false, true, time, false, &Default::default(),
        ).0;
        let a = frame(1, &show, 0.);
        let b = frame(1, &show, 4.);
        assert_eq!(a.static_rev, b.static_rev);
        assert_ne!(a.stage_lights_col, b.stage_lights_col);
        for input in [a, b] {
            let art = &input.arts[0];
            let rgb = sample_art_average_linear(&art.rgb, art.width, art.height);
            assert_eq!(input.stage_lights_col[0][..3], rgb);
            assert!(rgb[1] > 0.01, "expected green from the animation, got {rgb:?}");
        }

        // An unavailable live feed must not steal the next screen's pixels or light up red.
        let mut floor = crate::stage_tools::place(101, "LED floor", v(4., 0.1, 2.), &show.stage, 0);
        floor.pos = v(0., 1., 3.);
        floor.surface.content = Content::Video;
        floor.surface.artwork = Some(Arc::new(Artwork { width: 1, height: 1, rgb: vec![[0, 255, 255]] }));
        show.stage.objects.push(floor);
        show.stage.objects[0].surface.content = Content::Syphon;
        let video = frame(2, &show, 0.);
        assert_eq!(video.stage_lights_col[0][..3], [0., 1., 1.]);
        assert!(video.stage_lights_pos[0][1] > 2.);
        assert_eq!(video.stage_lights_col[1][3], 0.);

        // Strong lamps sharing one bar should leave room for dimmer lights across the stage.
        let profile = show.profiles.len();
        show.profiles.push(Profile::new("Wash", "Wash", "dimmer red green blue"));
        show.patch(profile, "Wash", 1, 1, 28, false).unwrap();
        for f in &mut show.fixtures {
            f.pos = v(-5., 6., -2.);
            f.home = Program::default();
        }
        for (f, (x, z)) in show.fixtures.iter_mut().zip([(5., 3.), (5., -3.), (0., 0.)]) {
            f.pos = v(x, 6., z);
            f.home.dim = 0.5;
        }
        show.fixtures[3].pos = v(-4., 5., 3.);
        show.fixtures[3].home.dim = 0.07;
        let mut strong = show.profiles[profile].clone();
        strong.luminous_flux_lm = 100_000.;
        show.profiles.push(strong);
        show.fixtures[9].profile = profile + 1;
        show.fixtures[9].home.rgb = [0, 0, 255];
        let full = frame(3, &show, 0.);
        assert_eq!(full.stage_lights_col[0][..3], [0., 1., 1.]);
        assert_eq!(full.stage_lights_col[1][..3], [0., 0., 1.]);
        assert!(full.stage_lights_col.iter().all(|c| c[3] > 0.));
        let chosen = |x, z| full.stage_lights_pos.iter().any(|p| p[0] == x && p[2] == z);
        assert!(chosen(5., 3.) && chosen(5., -3.) && chosen(0., 0.));
        assert!(!chosen(-4., 3.));
    }

    #[test]
    fn animated_led_wall_builds_static_solid_once_and_emits_zero_dynamic_solids() {
        let mut show = Show::demo();
        show.stage.objects.retain(|o| !matches!(o.kind.as_str(), "LED wall" | "LED floor"));
        let led_idx = OBJECTS.iter().position(|(k, _)| *k == "LED wall").unwrap();
        let led_id = show.add_object(led_idx).unwrap();
        show.stage.objects.iter_mut().find(|o| o.id == led_id).unwrap().surface.content = Content::Animated;
        let cam = Camera::default();
        let phases = optics::Phases::new();
        let mut cache = StageCache::default();
        let (f1, _) = cache.prepare_gpu_frame(10, &show, &Looks::new(), &cam, 640, 360, false, true, 0.25, false, &phases);
        let (f2, _) = cache.prepare_gpu_frame(10, &show, &Looks::new(), &cam, 640, 360, false, true, 0.50, false, &phases);
        assert_eq!(f1.static_rev, f2.static_rev);
        assert_eq!(f1.arts.len(), f2.arts.len());
        assert!(!f1.arts.is_empty());
        assert_ne!(f1.arts[0].rgb, f2.arts[0].rgb, "animated LED art must update with time");
    }

    #[test]
    fn video_and_animated_led_drive_pixel_map_and_exclude_pyro() {
        let mut show = Show::demo();
        show.stage.objects.retain(|o| !matches!(o.kind.as_str(), "LED wall" | "LED floor"));
        let led_idx = OBJECTS.iter().position(|(k, _)| *k == "LED wall").unwrap();
        let led_id = show.add_object(led_idx).unwrap();
        {
            let led = show.stage.objects.iter_mut().find(|o| o.id == led_id).unwrap();
            led.surface.content = Content::Animated;
            led.surface.brightness = 1.0;
            led.color = [255, 60, 20];
        }

        let make_cells = |n: usize| -> Vec<GeometryCell> {
            (0..n)
                .map(|i| GeometryCell {
                    name: format!("Cell {}", i + 1),
                    order: i as u16,
                    local_pos: v(i as f32 * 0.25, 0.0, 0.0),
                    local_dir: v(0.0, -1.0, 0.0),
                    radius: 0.03,
                    mount: CellMount::Static,
                    dmx_break: 1,
                    channel_offsets: CellChannels::default(),
                })
                .collect()
        };

        // Add a multi-cell LED bar profile & fixture
        let mut bar_pf = Profile::new("Test LED Bar", "LED bar", "red green blue");
        bar_pf.cells = make_cells(4);
        let bar_idx = show.profiles.len();
        show.profiles.push(bar_pf);
        let bar_fid = show.id();
        show.fixtures.push(make_fixture(bar_fid, "PixelBar", bar_idx, 1, v(0., 2., 0.), Program::default()));

        // Add a pyro fixture with cells (must NEVER be driven by pixel mapping)
        let mut pyro_pf = Profile::new("Test Flame", "Pyro", "arm");
        pyro_pf.cells = make_cells(2);
        let pyro_idx = show.profiles.len();
        show.profiles.push(pyro_pf);
        let pyro_fid = show.id();
        show.fixtures.push(make_fixture(pyro_fid, "PyroJet", pyro_idx, 20, v(0., 2., 0.), Program::default()));

        // Also add an unverified fixture with cells (must NEVER be driven by pixel mapping)
        let mut unv_pf = Profile::new("Unverified Bar", "LED bar", "red green blue");
        unv_pf.cells = make_cells(2);
        unv_pf.unverified = true;
        let unv_idx = show.profiles.len();
        show.profiles.push(unv_pf);
        let unv_fid = show.id();
        show.fixtures.push(make_fixture(unv_fid, "UnverifiedBar", unv_idx, 30, v(0., 2., 0.), Program::default()));

        let mut media = MediaCache::default();
        let mut analyzer = crate::visual_sync::VisualAnalyzer::new();
        let mut cells = CellLooks::new();
        let spec = [0.95f32; 16];
        let feat = sample_active_led_visual(&show, 0.5, None, Some(&spec), &mut media, &mut analyzer, Some(&mut cells));

        assert!(feat.active);
        assert!(cells.contains_key(&bar_fid), "LED bar must be pixel mapped");
        assert!(!cells.contains_key(&pyro_fid), "Pyro fixture must NEVER be pixel mapped");
        assert!(!cells.contains_key(&unv_fid), "Unverified fixture must NEVER be pixel mapped");
    }

    #[test]
    fn playhead_locked_video_samples_at_playhead_time() {
        let mut show = Show::demo();
        show.stage.objects.retain(|o| !matches!(o.kind.as_str(), "LED wall" | "LED floor"));
        let led_idx = OBJECTS.iter().position(|(k, _)| *k == "LED wall").unwrap();
        let led_id = show.add_object(led_idx).unwrap();
        {
            let led = show.stage.objects.iter_mut().find(|o| o.id == led_id).unwrap();
            led.surface.content = Content::Animated;
            led.surface.brightness = 1.0;
            led.surface.video_sync_playhead = true;
        }

        let mut media = MediaCache::default();
        let mut a1 = crate::visual_sync::VisualAnalyzer::new();
        let mut a2 = crate::visual_sync::VisualAnalyzer::new();

        // Different wall-clock `time` (0.1 vs 99.0), same `playhead` (1.25) -> identical features
        let f_a = sample_active_led_visual(&show, 0.1, Some(1.25), None, &mut media, &mut a1, None);
        let f_b = sample_active_led_visual(&show, 99.0, Some(1.25), None, &mut media, &mut a2, None);
        assert_eq!(f_a.zones_4x3, f_b.zones_4x3);
        assert_eq!(f_a.primary_rgb, f_b.primary_rgb);

        // Different `playhead` -> different animated output
        let mut a3 = crate::visual_sync::VisualAnalyzer::new();
        let f_c = sample_active_led_visual(&show, 0.1, Some(2.75), None, &mut media, &mut a3, None);
        assert_ne!(f_a.zones_4x3, f_c.zones_4x3);
    }
}
