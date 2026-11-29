use crate::model::*;
use crate::optics;
use crate::{client::Drawing, stage_tools::{Artwork, Content}};
use eframe::egui::{Color32, ColorImage};
use std::sync::{Arc, OnceLock};
pub mod gpu;
pub(crate) mod light;
use gpu::{GpuArtQuad, GpuFrameInput, GpuVertex};
use light::{prepare_gpu_beams, Beam, GpuBeam, GpuLaser, GpuSprite, LaserRay, LensGlow, Solid, VolPuff};
use std::f32::consts::{PI, TAU};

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
            _ => v(-9. * k, 9. * k, 14. * k),
        });
        self.preset = preset;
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
    receiver: Option<Solid>,
    gpu_verts: Option<Vec<GpuVertex>>,
    gpu_arts: Option<Vec<GpuArtQuad>>,
    gpu_mat: f32,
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

fn led_visual(time: f32, accent: [u8; 3]) -> Artwork {
    let mut art = Artwork::default();
    fill_led_visual(&mut art, time, accent);
    art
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
            receiver: None,
            gpu_verts: Some(Vec::with_capacity(4096)),
            gpu_arts: Some(Vec::new()),
            gpu_mat: 0.0,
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
            let n = (b - a).cross(c - a).unit();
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
            receiver: None,
            gpu_verts: None,
            gpu_arts: None,
            gpu_mat: 0.0,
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
        let cells = ((b - a).len() / (section * 1.65)).ceil().clamp(1., 60.) as usize;
        for k in 0..n {
            self.rod(a + corners[k], b + corners[k], if (section - 0.22).abs() < 0.001 { 0.0175 } else { 0.025 }, col, id);
            if n == 2 && k == 1 { break; }
            for j in 0..cells {
                let s = j as f32 / cells as f32;
                let t = (j + 1) as f32 / cells as f32;
                let (m, n_idx) = if j % 2 == 0 { (k, (k + 1) % n) } else { ((k + 1) % n, k) };
                self.rod(a + (b - a) * s + corners[m], a + (b - a) * t + corners[n_idx], 0.014, shade(col, 0.85), id);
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
            arts.push(GpuArtQuad { origin, right, down, brightness, width: img.width, height: img.height, rgb, shape });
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
                        Content::Off => return,
                        Content::Solid => {
                            if self.gpu_verts.is_some() { self.gpu_mat = 1.0; }
                            self.quad([top_left, top_left + right, top_left + right + down, top_left + down], shade(c, o.surface.brightness), id);
                            self.gpu_mat = 0.0;
                        }
                        Content::Image => if let Some(art) = &o.surface.artwork { self.art(top_left, right, down, art, o.surface.brightness, id); },
                        Content::Animated => {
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
                        Content::Off => return,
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
                        Content::Animated => {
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
                self.box3(p, s, r, c, id);
                let count = 8;
                for row in 0..count {
                    for col in 0..count {
                        if (row + col) % 2 == 0 { continue; }
                        let at = |dx: f32, dz: f32| tr(v(((col as f32 + dx) / count as f32 - 0.5) * s.x, s.y * 0.5 + 0.003, ((row as f32 + dz) / count as f32 - 0.5) * s.z));
                        self.quad([at(0., 0.), at(1., 0.), at(1., 1.), at(0., 1.)], [39, 41, 52], id);
                    }
                }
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
                let rad = s.x.min(s.z) * 0.5;
                let rings = if o.kind == "Mirror ball" { 8 } else { 1 };
                for i in 0..rings {
                    let k = i as f32 / rings as f32;
                    let k1 = (i + 1) as f32 / rings as f32;
                    self.tube(tr(v(0., (k - 0.5) * s.y, 0.)), tr(v(0., (k1 - 0.5) * s.y, 0.)), if rings == 1 { rad } else { (k * PI).sin() * rad }, if rings == 1 { rad } else { (k1 * PI).sin() * rad }, c, shade(c, 1.15), id, 20);
                }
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
            "Mesh" => for t in o.triangles.iter() {
                let w = t.map(|q| tr(v(q.x * s.x, q.y * s.y, q.z * s.z)));
                let n = (w[1] - w[0]).cross(w[2] - w[0]).unit();
                self.tri(w[0], w[1], w[2], shade(c, 0.5 + 0.5 * n.dot(v(-0.4, 0.7, 0.5)).abs()), id);
            },
            _ => self.box3(p, s, r, c, id),
        }
    }

    fn scenery_object(&mut self, o: &Object, time: f32, led_buf: Option<&mut Artwork>) {
        if matches!(
            o.kind.as_str(),
            "LED wall" | "LED floor" | "Case" | "Riser" | "Speaker" | "Line array"
                | "Round stage" | "Drape" | "Pool" | "Stairs" | "Pillar" | "Wall" | "Roof"
                | "Runway" | "Booth" | "Platform" | "Floor" | "Mesh" | "Dance floor"
                | "Pagoda tent" | "Frame tent" | "Round tent" | "Stretch tent"
        ) {
            self.receiver = Some(Solid::default());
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
        self.gpu_verts = None;
        self.gpu_arts = None;
        self.gpu_mat = 0.0;
        self.pick_boxes.clear();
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
    let projection = Projection::new(&Camera::default(), 1, 1, &show.stage);
    let mut r = Surface::new(projection, false);
    r.drawing = Some(Drawing::default());
    scenery(&mut r, show, false);
    lighting(&mut r, show, looks, true, time, phases, None, None, false);
    r.drawing.unwrap()
}

struct ProfileMeta {
    kind: optics::Kind,
    moving: bool,
    core: bool,
    is_effect: bool,
    has_red: bool,
    cells: usize,
    shape: Shape,
    generated: bool,
    housing: light::Housing,
}

impl ProfileMeta {
    fn from_profile(pf: &Profile) -> Self {
        let kind = optics::kind(pf);
        let moving = matches!(kind, optics::Kind::Moving | optics::Kind::Beam);
        let core = kind == optics::Kind::Beam;
        let is_effect = pf.is_effect();
        let has_red = pf.channels.iter().any(|c| c == "red");
        let cells = pf.channels.iter().filter(|c| *c == "red").count();
        let shape = fixture_shape(pf, kind, moving);
        let generated = pf.name.contains(" ch (") && pf.name.contains('·');
        let housing = light::Housing::for_profile(kind, &pf.name);
        Self { kind, moving, core, is_effect, has_red, cells, shape, generated, housing }
    }
}

struct GpuStaticCache {
    key: u64,
    rev: u64,
    verts: Arc<Vec<GpuVertex>>,
    solids: Vec<Arc<Solid>>,
    arts: Vec<GpuArtQuad>,
    pick_boxes: Vec<(u32, V, V)>,
}

#[derive(Default)]
pub struct StageCache {
    base: Option<(u64, Surface)>,
    gpu_static: Option<GpuStaticCache>,
    gpu_rev: u64,
    work_px: Vec<Color32>,
    work_depth: Vec<f32>,
    work_ids: Vec<u32>,
    led_buf: Artwork,
    meta_key: Option<(u64, usize)>,
    meta: Vec<ProfileMeta>,
}

impl StageCache {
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

    #[allow(clippy::too_many_arguments)]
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
        if self.base.as_ref().map(|v| v.0) != Some(key) {
            let mut surface = Surface::new(Projection::new(camera, width, height, &show.stage), grid);
            scenery(&mut surface, show, cutaway);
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
            receiver: None,
            gpu_verts: None,
            gpu_arts: None,
            gpu_mat: 0.0,
            pick_boxes: Vec::new(),
        };
        r.reset_from(base);
        lighting(&mut r, show, looks, beams, time, phases, Some(&self.meta), Some(&mut self.led_buf), fast_haze);
        let pixels = Arc::new(ColorImage { size: [width, height], pixels: std::mem::take(&mut r.px) });
        // Keep depth & ids allocations across frames so zero heap allocations occur in the steady state.
        self.work_px.clear();
        self.work_depth = r.depth;
        self.work_ids = Vec::new();
        let ids = r.ids;
        Frame { pixels, ids, projection: r.pj, pick_boxes: Vec::new() }
    }

    #[allow(clippy::too_many_arguments)]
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
        let pj = Projection::new(camera, width, height, &show.stage);
        if self.gpu_static.as_ref().map(|v| v.key) != Some(static_key) {
            let mut s = Surface::new_gpu_collector(pj);
            scenery(&mut s, show, cutaway);
            self.gpu_rev = self.gpu_rev.wrapping_add(1).max(1);
            self.gpu_static = Some(GpuStaticCache {
                key: static_key,
                rev: self.gpu_rev,
                verts: Arc::new(s.gpu_verts.take().unwrap_or_default()),
                solids: s.solids,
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
        r.solids.clone_from(&st.solids);
        let gpu_out = lighting(&mut r, show, looks, beams, time, phases, Some(&self.meta), Some(&mut self.led_buf), false);
        let (gpu_beams, gpu_sprites, gpu_lasers) = gpu_out.unwrap_or_default();
        let mut arts = st.arts.iter().map(|a| GpuArtQuad {
            origin: a.origin,
            right: a.right,
            down: a.down,
            brightness: a.brightness,
            width: a.width,
            height: a.height,
            rgb: a.rgb.clone(),
            shape: a.shape,
        }).collect::<Vec<_>>();
        arts.extend(r.gpu_arts.take().unwrap_or_default());
        let mut pick_boxes = st.pick_boxes.clone();
        pick_boxes.extend(r.pick_boxes);
        let input = Arc::new(GpuFrameInput {
            pj,
            grid,
            time,
            static_rev: st.rev,
            static_verts: st.verts.clone(),
            dynamic_verts: r.gpu_verts.take().unwrap_or_default(),
            arts,
            beams: gpu_beams,
            sprites: gpu_sprites,
            lasers: gpu_lasers,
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

fn animated_screen(o: &Object) -> bool {
    matches!(o.kind.as_str(), "LED wall" | "LED floor") && o.surface.content == Content::Animated
}

fn scenery(r: &mut Surface, show: &Show, cutaway: bool) {
    let s = &show.stage;
    if s.platform && s.height > 0. {
        r.box3(v(0., s.height * 0.5, 0.), v(s.width, s.height, s.depth), V::default(), [16, 17, 20], 0);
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
        r.box3(v(0., (s.rig + s.height) * 0.5, -s.depth * 0.5), v(s.width, s.rig - s.height, 0.12), V::default(), [16, 16, 20], 0);
    }
    for o in &s.objects {
        let shell = matches!(o.kind.as_str(), "Wall" | "Roof");
        if cutaway && shell || o.kind == "Floor plan" && r.drawing.is_some() { continue; }
        if let Some(d) = &mut r.drawing { d.shell = shell; }
        if !animated_screen(o) { r.scenery_object(o, 0., None); }
    }
    if let Some(d) = &mut r.drawing { d.shell = false; }
}

#[allow(clippy::too_many_arguments)]
fn lighting(
    r: &mut Surface,
    show: &Show,
    looks: &Looks,
    beams: bool,
    time: f32,
    phases: &optics::Phases,
    meta: Option<&[ProfileMeta]>,
    mut led_buf: Option<&mut Artwork>,
    fast_haze: bool,
) -> Option<(Vec<GpuBeam>, Vec<GpuSprite>, Vec<GpuLaser>)> {
    let s = &show.stage;
    for o in s.objects.iter().filter(|o| animated_screen(o)) {
        r.scenery_object(o, time, led_buf.as_deref_mut());
    }
    let is_gpu = r.gpu_verts.is_some();
    let mut rays = Vec::with_capacity(show.fixtures.len());
    let mut glows = Vec::with_capacity(show.fixtures.len());
    let mut lasers = Vec::new();
    let mut puffs = Vec::new();
    let mut gpu_lasers = Vec::new();
    let mut gpu_sprites = Vec::new();

    // Fog machines and hazers thicken the room's haze while they run.
    let fog = show.fixtures.iter()
        .filter(|f| show.profiles.get(f.profile).is_some_and(|p| matches!(p.kind.as_str(), "Fog machine" | "Hazer")))
        .map(|f| looks.get(&f.id).map_or(f.home.dim, |l| l.dim))
        .fold(0f32, f32::max);
    let hz = if beams { (s.haze + fog * (1. - s.haze) * 0.8).clamp(0., 1.) * 0.68 } else { 0. };

    for f in &show.fixtures {
        let Some(pf) = show.profiles.get(f.profile) else { continue };
        let mut l = looks.get(&f.id).copied().unwrap_or(f.home);
        let dir = direction(f, l);
        let is_effect = meta.and_then(|m| m.get(f.profile)).map_or_else(|| pf.is_effect(), |m| m.is_effect);
        if is_effect {
            let on = if pf.shutter_lit(l.strobe, time) { l.dim.clamp(0., 1.) } else { 0. };
            if r.drawing.is_some() {
                r.box3(f.pos, v(0.46, 0.26, 0.38), f.rot, [50, 52, 62], f.id);
            } else {
                r.effect_body(pf.kind.as_str(), f.pos, f.rot, l.rgb, on > 0.004, f.id);
            }
            if on > 0.004 {
                effect(
                    r,
                    s,
                    pf.kind.as_str(),
                    f.pos,
                    dir,
                    f.rot,
                    l.rgb,
                    on,
                    time,
                    f.id,
                    &mut lasers,
                    &mut puffs,
                    is_gpu.then_some(&mut gpu_lasers),
                    is_gpu.then_some(&mut gpu_sprites),
                );
            }
            continue;
        }

        let (kind, moving, core, has_red, cells, shape, generated, body_cached) = if let Some(m) = meta.and_then(|ms| ms.get(f.profile)) {
            (m.kind, m.moving, m.core, m.has_red, m.cells, m.shape, m.generated, Some(&m.housing))
        } else {
            let k = optics::kind(pf);
            let mv = matches!(k, optics::Kind::Moving | optics::Kind::Beam);
            (
                k,
                mv,
                k == optics::Kind::Beam,
                pf.channels.iter().any(|c| c == "red"),
                pf.channels.iter().filter(|c| *c == "red").count(),
                fixture_shape(pf, k, mv),
                pf.name.contains(" ch (") && pf.name.contains('·'),
                None,
            )
        };

        let o = optics::optics(pf, &l);
        if !pf.shutter_lit(l.strobe, time) { l.dim = 0.; }
        let col = if pf.kind == "Spot" && !has_red { shade([255, 214, 160], l.dim) } else { l.rendered_rgb() };
        let body_owned;
        let body = if !generated {
            if let Some(b) = body_cached {
                b
            } else {
                body_owned = light::Housing::for_profile(kind, &pf.name);
                &body_owned
            }
        } else {
            body_owned = light::Housing::for_profile(kind, &f.name);
            &body_owned
        };

        let head = f.pos + v(0., -body.drop, 0.).rotate(f.rot);
        let pan = if f.invert_pan { -l.pan } else { l.pan };
        let (sn, cs) = pan.to_radians().sin_cos();
        let right = v(cs, 0., -sn).rotate(f.rot);
        let origin = head + dir * (body.length / 2. + 0.001);
        let emitted = col.iter().copied().max().unwrap_or(0) as f32 / 255.;
        let lens_color = shade(col, if core { 2.2 } else { 1.5 }).map(|x| x.max(24));

        r.fixture_body(&FixtureBody { shape, body, pos: f.pos, rot: f.rot, head, dir, right, lens: lens_color, cells, id: f.id, lit: emitted > 0.03, fx: l.fx, time });
        if emitted <= 0.01 { continue; }

        // Add lens flare / glare when lit fixture faces camera
        if emitted > 0.03 {
            let to_eye = r.pj.eye - origin;
            let dist_eye = to_eye.len().max(0.1);
            let facing = (to_eye * (1.0 / dist_eye)).dot(dir);
            if facing > 0.02 {
                let peak = col.into_iter().max().unwrap_or(1).max(1) as f32;
                let c_norm = col.map(|c| c as f32 / peak);
                if is_gpu {
                    if matches!(shape, Shape::Mover { .. } | Shape::Par | Shape::Can | Shape::Panel { .. } | Shape::Bar) {
                        let glare = emitted * (0.18 + 0.92 * facing.powf(if core { 2.8 } else { 1.5 })) * if core { 1.35 } else { 0.78 };
                        gpu_sprites.push(GpuSprite {
                            pos: origin + dir * 0.016,
                            radius: (body.lens * if core { 5.2 } else { 3.6 }).clamp(0.16, 0.90),
                            color: c_norm,
                            alpha: glare,
                            additive: true,
                            kind: 3,
                            seed: (f.id % 97) as f32 * 0.31,
                        });
                    }
                } else if r.drawing.is_none() && matches!(shape, Shape::Mover { .. } | Shape::Par | Shape::Can) {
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
        }

        let phase = phases.get(&f.id).copied().unwrap_or_default();
        let beam = Beam {
            origin,
            axis: dir,
            right,
            near: body.lens * 0.9,
            slope: (optics::spread(kind, &o) * 0.5).tan(),
            color: col,
            transmission: optics::transmission(&o),
            haze: hz,
            core,
            frost: o.frost,
            gobo: o.shape(time),
            angle: o.angle(phase, time),
            custom: optics::slot_image(pf, l.gobo).cloned(),
            pool_gain: if core { 1.4 } else { 0.9 },
        };
        if o.prism && moving {
            let count = f32::from(o.prism_rays);
            for facet in 0..o.prism_rays {
                let mut ray = beam.facet(o.prism_angle.unwrap_or(phase.prism) + f32::from(facet) * TAU / count, o.prism_spread);
                ray.transmission *= (3. / count).min(1.);
                rays.push(ray);
            }
        } else {
            rays.push(beam);
        }
    }

    if is_gpu {
        let gpu_beams = prepare_gpu_beams(r, &rays, s);
        return Some((gpu_beams, gpu_sprites, gpu_lasers));
    }
    r.render_lights(&rays, &glows, &lasers, &puffs, s, fast_haze);
    None
}

fn jitter(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.
}

/// Draws what an effect machine emits: laser fans, fog and haze clouds, CO2 columns, confetti, spark fountains, flames.
#[allow(clippy::too_many_arguments)]
fn effect(
    r: &mut Surface,
    stage: &Stage,
    kind: &str,
    pos: V,
    dir: V,
    rot: V,
    rgb: [u8; 3],
    on: f32,
    time: f32,
    id: u32,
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
            let colour = if rgb == [255; 3] || rgb.iter().all(|c| *c < 24) { [40, 255, 90] } else { rgb };
            let _ = dir;
            let dir = (v(0., 0., 1.).rotate(rot) + up * 0.48).unit();
            let side = dir.cross(up).unit();
            let lift = side.cross(dir).unit();
            let spin = time * 1.1;
            let c_norm = colour.map(|x| x as f32 / 255.);
            if gpu_lasers.is_some() {
                let reach = (stage.rig * 4.2).max(16.0) * on.max(0.45);
                let rays = 19usize;
                let mut tips = Vec::with_capacity(rays);
                for i in 0..rays {
                    let frac = i as f32 / (rays - 1) as f32 - 0.5;
                    let fan = frac * 1.15;
                    let wave = (spin + i as f32 * 0.45).sin() * 0.09;
                    let lift_wave = (spin * 1.4 + frac * 5.0 + jitter(id.wrapping_add(i as u32)) * 0.5).cos() * 0.12;
                    let ray = (dir + side * (fan + wave) + lift * lift_wave).unit();
                    let end = nozzle + ray * reach;
                    tips.push(end);
                }
                if let Some(gl) = gpu_lasers.as_deref_mut() {
                    let seed = (id % 97) as f32 * 0.37;
                    for pair in tips.windows(2) {
                        gl.push(GpuLaser {
                            a: nozzle,
                            b: pair[0],
                            c: pair[1],
                            glow_r: 0.01,
                            color: c_norm,
                            energy: (0.65 + 0.55 * on) * 0.85,
                            sheet: true,
                            seed,
                        });
                    }
                    for (i, &end) in tips.iter().enumerate() {
                        gl.push(GpuLaser {
                            a: nozzle,
                            b: end,
                            c: end,
                            glow_r: (0.042 * rig_scale.sqrt()).clamp(0.04, 0.085),
                            color: c_norm,
                            energy: 0.85 + 0.85 * on,
                            sheet: false,
                            seed: seed + i as f32 * 0.21,
                        });
                    }
                }
                if let Some(gs) = gpu_sprites.as_deref_mut() {
                    gs.push(GpuSprite {
                        pos: nozzle,
                        radius: 0.35 * rig_scale.sqrt(),
                        color: c_norm,
                        alpha: 0.85 * on,
                        additive: true,
                        kind: 0,
                        seed: 0.0,
                    });
                }
            } else {
                for i in 0..9 {
                    let a = (i as f32 / 8. - 0.5) * 0.9;
                    let wob = (spin + i as f32 * 0.7).sin() * 0.12;
                    let ray = (dir + side * (a + wob) + lift * ((spin * 1.3 + i as f32).cos() * 0.15)).unit();
                    let end = nozzle + ray * (10. * on.max(0.4));
                    if volumetric {
                        lasers.push(LaserRay {
                            a: nozzle,
                            b: end,
                            core_r: 0.011,
                            glow_r: 0.048,
                            color: c_norm,
                            energy: 0.6 + 0.55 * on,
                        });
                    } else {
                        r.rod(nozzle, end, 0.012, mix(colour, 0.6 + 0.4 * on), id);
                    }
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
            let is_gpu = gpu_lasers.is_some();
            if let Some(gs) = gpu_sprites.as_deref_mut() {
                gs.push(GpuSprite {
                    pos: nozzle + up * 0.25,
                    radius: 0.55 * rig_scale.sqrt(),
                    color: [1.0, 0.72, 0.18],
                    alpha: 0.9 * on,
                    additive: true,
                    kind: 0,
                    seed: 0.0,
                });
            }
            for i in 0..if is_gpu { 56u32 } else { 40u32 } {
                let t = (jitter(i ^ id) + time * 1.75) % 1.;
                let ang = jitter(i + 77) * TAU;
                let lean = jitter(i + 55) * 0.30;
                let a = nozzle + up * (h * t) + v(ang.cos(), 0., ang.sin()) * (lean * t * h * 0.32);
                let b = a + up * (0.20 * rig_scale.sqrt());
                if let Some(gl) = gpu_lasers.as_deref_mut() {
                    gl.push(GpuLaser {
                        a,
                        b,
                        c: b,
                        glow_r: 0.036 * rig_scale.sqrt(),
                        color: [1.0, (0.76 + 0.18 * (1. - t)), 0.05],
                        energy: 1.8 * (1. - t * 0.35) * on,
                        sheet: false,
                        seed: i as f32 * 0.3,
                    });
                } else if volumetric {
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
#[derive(Clone, Copy, PartialEq)]
enum Shape { Mover { wash: bool, beam: bool }, Par, Can, Bar, Panel { cells: usize }, Tile }
fn fixture_shape(pf: &Profile, kind: optics::Kind, moving: bool) -> Shape {
    let name = pf.name.to_ascii_lowercase();
    if moving {
        let wash = pf.channels.iter().any(|c| c == "red") && !pf.channels.iter().any(|c| c == "gobo" || c == "colorWheel");
        return Shape::Mover { wash, beam: kind == optics::Kind::Beam };
    }
    if name.contains("floor") { return Shape::Tile; }
    if pf.kind == "Pixel bar" || name.contains(" bar") || name.contains("tube") { return Shape::Bar; }
    if name.contains("brute") || name.contains("blinder") || name.contains("cob") {
        let cells = if name.contains("brute") { pf.channels.len().clamp(2, 8) } else { 2 };
        return Shape::Panel { cells };
    }
    if name.contains("strobe") && !pf.channels.iter().any(|c| c == "red") { return Shape::Panel { cells: 0 }; }
    if kind == optics::Kind::ParCan { Shape::Can } else { Shape::Par }
}

struct FixtureBody<'a> {
    shape: Shape,
    body: &'a light::Housing,
    pos: V,
    rot: V,
    head: V,
    dir: V,
    right: V,
    lens: [u8; 3],
    cells: usize,
    id: u32,
    lit: bool,
    fx: usize,
    time: f32,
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
        let prev = self.set_mat(if lit { em } else { 0.6 });
        self.disc(c, dir, radius, if lit { col } else { UNLIT_GLASS }, id, n);
        self.gpu_mat = prev;
    }

    /// Detailed touring FX unit housings (lasers, flames, CO2 jets, sparkulars, foggers).
    fn effect_body(&mut self, kind: &str, pos: V, rot: V, rgb: [u8; 3], active: bool, id: u32) {
        let up = v(0., 1., 0.).rotate(rot);
        let right = v(1., 0., 0.).rotate(rot);
        let front = v(0., 0., 1.).rotate(rot);
        let prev = self.gpu_mat;
        match kind {
            "Laser" => {
                self.set_mat(0.2);
                self.box3(pos, v(0.42, 0.18, 0.34), rot, [28, 30, 38], id);
                self.set_mat(0.4);
                self.frame_box(pos + up * 0.12, right, up, v(0.24, 0.012, 0.03), METAL, id);
                for s in [-1., 1.] {
                    self.frame_box(pos + up * 0.06 + right * (s * 0.22), right, up, v(0.01, 0.07, 0.03), METAL, id);
                }
                self.set_mat(0.6);
                self.frame_box(pos + front * 0.172, right, up, v(0.11, 0.045, 0.006), [12, 16, 20], id);
                let dot_col = if active { if rgb == [255; 3] { [40, 255, 100] } else { rgb } } else { [35, 95, 50] };
                self.set_mat(if active { 2.0 } else { 0.6 });
                self.frame_box(pos + front * 0.174 + right * 0.15, right, up, v(0.012, 0.012, 0.004), dot_col, id);
            }
            "Flame machine" => {
                self.set_mat(0.2);
                self.box3(pos - up * 0.02, v(0.38, 0.24, 0.38), rot, [34, 35, 42], id);
                self.set_mat(0.4);
                self.tube(pos + up * 0.10, pos + up * 0.22, 0.065, 0.050, [146, 112, 62], [180, 140, 75], id, 12);
                for s in [-1., 1.] {
                    self.rod(pos + up * 0.10 + right * (s * 0.13), pos + up * 0.24 + right * (s * 0.13), 0.010, METAL, id);
                }
                self.set_mat(if active { 2.2 } else { 1.1 });
                self.box3(pos + front * 0.192, v(0.04, 0.025, 0.008), rot, if active { [255, 110, 25] } else { [220, 140, 30] }, id);
            }
            "CO2 jet" => {
                self.set_mat(0.2);
                self.box3(pos - up * 0.03, v(0.26, 0.14, 0.28), rot, [32, 34, 42], id);
                self.set_mat(0.4);
                self.tube(pos + up * 0.04, pos + up * 0.26, 0.052, 0.068, METAL, [130, 142, 158], id, 12);
                self.tube_open(pos + up * 0.04, pos + up * 0.09, 0.072, 0.072, [160, 128, 68], id, 10);
            }
            "Spark machine" => {
                self.set_mat(0.2);
                self.box3(pos - up * 0.02, v(0.28, 0.24, 0.28), rot, [36, 38, 46], id);
                self.set_mat(0.4);
                self.tube(pos + up * 0.10, pos + up * 0.15, 0.065, 0.072, METAL, [155, 160, 170], id, 12);
                self.set_mat(if active { 2.0 } else { 0.6 });
                self.box3(pos + front * 0.142, v(0.06, 0.024, 0.006), rot, if active { [255, 200, 60] } else { [60, 90, 110] }, id);
            }
            _ => {
                self.set_mat(0.2);
                self.box3(pos, v(0.42, 0.24, 0.34), rot, [46, 48, 58], id);
                self.set_mat(0.4);
                self.tube(pos + front * 0.17, pos + front * 0.24, 0.05, 0.075, METAL, [90, 95, 108], id, 10);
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
        self.frame_box(pos + up * 0.04, right, up, v(0.035, 0.035, 0.04), [96, 99, 112], id);
        if lod >= 2 {
            self.tube(pos + up * 0.075, pos + up * 0.105, 0.016, 0.016, METAL, METAL, id, 8);
        }
        self.gpu_mat = prev_mat;
    }

    fn fixture_body(&mut self, f: &FixtureBody) {
        let FixtureBody { shape, body: b, pos, rot, head, dir, right, lens, id, lit, fx, time, .. } = *f;
        let lod = if self.drawing.is_some() {
            2u8
        } else {
            let d = head - self.pj.eye;
            let z = d.dot(self.pj.fwd);
            let bound_r = (b.length + b.drop + b.head_radius).max(0.65);
            if z + bound_r <= 0.1 || z - bound_r > self.pj.far { return; }
            let inv_f = z.max(0.1) / self.pj.focal;
            let half_w = self.pj.w as f32 * 0.5 * inv_f + bound_r;
            let half_h = self.pj.h as f32 * 0.5 * inv_f + bound_r;
            if d.dot(self.pj.right).abs() > half_w || d.dot(self.pj.up).abs() > half_h { return; }
            let px_r = b.head_radius * self.pj.focal / z.max(0.2);
            if px_r >= 14.0 { 2 } else if px_r >= 6.5 { 1 } else { 0 }
        };

        let prev_mat = self.set_mat(0.2);
        let up = v(0., 1., 0.).rotate(rot);
        let len = b.length;
        let r = b.head_radius;
        let (u, w) = {
            let u = dir.cross(if dir.y.abs() > 0.9 { v(1., 0., 0.) } else { v(0., 1., 0.) }).unit();
            (u, dir.cross(u))
        };
        let glow = lens.map(|x| (x as u16 * 5 / 4).min(255) as u8);
        let head_segs = match lod { 2 => 20, 1 => 12, _ => 8 };

        match shape {
            Shape::Mover { wash, beam } => {
                let base = b.base;
                // Omega truss clamps on base top + sculpted touring base + glowing OLED display
                self.set_mat(0.2);
                self.box3(pos - up * (base.y * 0.55), v(base.x, base.y * 0.9, base.z), rot, SHELL, id);
                if lod >= 1 {
                    self.set_mat(0.4);
                    self.box3(pos - up * (base.y * 0.06), v(base.x * 0.9, base.y * 0.12, base.z * 0.9), rot, METAL, id);
                    let side = v(1., 0., 0.).rotate(rot);
                    for s in [-1., 1.] {
                        self.box3(pos + up * 0.022 + side * (s * base.x * 0.27), v(0.038, 0.044, 0.042), rot, METAL, id);
                    }
                    let front = v(0., 0., 1.).rotate(rot);
                    self.set_mat(0.6);
                    self.box3(pos - up * (base.y * 0.55) + front * (base.z * 0.5 + 0.003), v(base.x * 0.40, base.y * 0.52, 0.006), rot, [14, 16, 22], id);
                    self.set_mat(1.45);
                    self.box3(pos - up * (base.y * 0.55) + front * (base.z * 0.5 + 0.007) - side * (base.x * 0.05), v(base.x * 0.21, base.y * 0.28, 0.004), rot, [58, 175, 250], id);
                    self.set_mat(1.65);
                    self.box3(pos - up * (base.y * 0.55) + front * (base.z * 0.5 + 0.007) + side * (base.x * 0.11), v(base.x * 0.04, base.y * 0.10, 0.004), rot, [245, 165, 36], id);
                }
                if lod >= 2 {
                    let side = v(1., 0., 0.).rotate(rot);
                    self.set_mat(0.4);
                    for s in [-1., 1.] {
                        self.box3(pos - up * (base.y * 0.5) + side * (s * (base.x * 0.5 + 0.012)), v(0.016, base.y * 0.35, base.z * 0.45), rot, METAL, id);
                    }
                }
                // Pan bearing, yoke crossbar and dual arms down to machined tilt hubs.
                let under = pos - up * base.y;
                if lod >= 1 {
                    self.set_mat(0.4);
                    self.tube_open(under, under - up * 0.022, base.x * 0.2, base.x * 0.22, METAL, id, if lod >= 2 { 16 } else { 8 });
                }
                let bar = under - up * 0.04;
                self.set_mat(0.2);
                self.frame_box(bar, right, up, v(r + 0.065, 0.018, r * 0.55), SHELL, id);
                for s in [-1., 1.] {
                    let off = right * (s * (r + 0.045));
                    let top = bar + off;
                    let pivot = head + off;
                    let h = (top - pivot).len() * 0.5 + 0.03;
                    self.set_mat(0.2);
                    self.frame_box((top + pivot) * 0.5 - up * 0.015, right, up, v(0.017, h, r * 0.6), SHELL, id);
                    if lod >= 1 {
                        self.set_mat(0.4);
                        self.tube(head + right * (s * (r + 0.004)), head + right * (s * (r + 0.03)), 0.045, 0.045, METAL, [104, 108, 122], id, if lod >= 2 { 16 } else { 8 });
                    }
                }
                // Head: rear cooling fins, satin optical barrel, focus/zoom collar, front bezel.
                if lod == 0 {
                    self.set_mat(0.2);
                    self.tube(head - dir * (len * 0.45), head + dir * (len * 0.5), r * 0.82, r * 1.02, SHELL, BEZEL, id, head_segs);
                } else {
                    self.set_mat(0.2);
                    self.tube(head - dir * (len * 0.5), head - dir * (len * 0.22), r * 0.55, r * 0.96, SHELL, SHELL, id, head_segs);
                    self.tube_open(head - dir * (len * 0.22), head + dir * (len * 0.32), r * 0.96, r, SHELL, id, head_segs);
                    if lod >= 2 {
                        self.set_mat(0.4);
                        for k in 0..3 {
                            let z = -len * 0.20 + k as f32 * 0.024;
                            self.tube_open(head + dir * z, head + dir * (z + 0.012), r * 1.02, r * 1.02, [46, 48, 56], id, head_segs);
                        }
                        self.set_mat(0.2);
                        self.tube_open(head + dir * (len * 0.04), head + dir * (len * 0.12), r * 1.02, r * 1.02, [30, 32, 40], id, head_segs);
                    }
                    self.set_mat(0.6);
                    self.tube(head + dir * (len * 0.32), head + dir * (len * 0.5), r * 1.0, r * 1.04, BEZEL, BEZEL, id, head_segs);
                    self.tube_open(head + dir * (len * 0.45), head + dir * (len * 0.502), b.lens * 1.02, r * 1.01, [14, 15, 20], id, head_segs);
                }
                let face = head + dir * (len * 0.5 + 0.001);
                if lod == 0 {
                    self.lit_disc_mat(face + dir * 0.001, dir, b.lens, glow, id, 8, lit, 2.2);
                } else if wash {
                    self.set_mat(0.6);
                    self.disc(face, dir, b.lens, [24, 26, 32], id, head_segs);
                    let cell_segs = if lod >= 2 { 10 } else { 6 };
                    self.lit_disc_mat(face + dir * 0.002, dir, b.lens * 0.27, glow, id, cell_segs, lit, 2.4);
                    for k in 0..6 {
                        let a = k as f32 * TAU / 6.;
                        self.lit_disc_mat(face + dir * 0.002 + (u * a.cos() + w * a.sin()) * (b.lens * 0.62), dir, b.lens * 0.27, glow, id, cell_segs, lit, 2.4);
                    }
                } else {
                    self.lit_disc_mat(face, dir, b.lens, lens, id, head_segs, lit, 1.8);
                    let hotspot = if lit { glow } else { [34, 46, 66] };
                    self.lit_disc_mat(face + dir * 0.002, dir, b.lens * if beam { 0.38 } else { 0.55 }, hotspot, id, if lod >= 2 { 14 } else { 8 }, lit, if beam { 3.1 } else { 2.5 });
                }
            }
            Shape::Par | Shape::Can => {
                let can = shape == Shape::Can;
                let front = len * 0.5;
                let back = if can { front } else { 0.13 };
                self.bracket(pos, head, up, right, r, id, lod);
                if lod == 0 {
                    self.set_mat(0.2);
                    self.tube(head - dir * back, head + dir * front, r * 0.94, r * 1.03, SHELL, BEZEL, id, head_segs);
                } else {
                    self.set_mat(0.2);
                    self.tube(head - dir * (back + 0.04), head - dir * back, r * 0.45, r * 0.92, SHELL, SHELL, id, head_segs);
                    if !can && lod >= 2 {
                        self.set_mat(0.4);
                        for k in 0..4 {
                            let z = back - 0.012 - k as f32 * 0.022;
                            self.tube_open(head - dir * z, head - dir * (z - 0.01), r * 1.06, r * 1.06, METAL, id, head_segs);
                        }
                    }
                    self.set_mat(0.2);
                    self.tube_open(head - dir * back, head + dir * (front - 0.014), r * 0.94, r, SHELL, id, head_segs);
                    self.set_mat(0.6);
                    self.tube(head + dir * (front - 0.014), head + dir * front, r * 1.05, r * 1.03, BEZEL, BEZEL, id, head_segs);
                }
                let face = head + dir * (front + 0.001);
                if can {
                    self.set_mat(0.2);
                    self.frame_box(head + dir * (front - 0.004), u, dir, v(r * 1.12, 0.004, r * 1.12), [26, 26, 32], id);
                    if lod >= 1 && self.drawing.is_none() {
                        // 4-leaf matte black barndoor flaps
                        for (ax_side, ax_perp) in [(u, w), (w, u)] {
                            for s in [-1., 1.] {
                                let hinge = head + dir * (front + 0.002) + ax_side * (s * r * 1.02);
                                let leaf_dir = (dir * 0.84 + ax_side * (s * 0.54)).unit();
                                let leaf_norm = ax_perp.cross(leaf_dir).unit();
                                self.frame_box(hinge + leaf_dir * (r * 0.45), ax_perp, leaf_dir, v(r * 0.95, r * 0.45, 0.003), [20, 21, 26], id);
                                let _ = leaf_norm;
                            }
                        }
                    }
                    self.lit_disc_mat(face + dir * 0.004, dir, b.lens, lens, id, head_segs, lit, 1.8);
                    if lod >= 1 {
                        self.lit_disc_mat(face + dir * 0.006, dir, b.lens * 0.4, glow, id, if lod >= 2 { 12 } else { 8 }, lit, 2.7);
                    }
                } else if lod == 0 {
                    self.lit_disc_mat(face + dir * 0.001, dir, b.lens * 0.9, glow, id, 6, lit, 2.2);
                } else {
                    self.set_mat(0.6);
                    self.disc(face, dir, b.lens, [24, 26, 32], id, head_segs);
                    self.lit_disc_mat(face + dir * 0.002, dir, b.lens * 0.13, glow, id, 8, lit, 2.4);
                    let rings: &[(f32, usize)] = if lod >= 2 { &[(0.42, 6), (0.8, 12)] } else { &[(0.62, 6)] };
                    for &(ring, count) in rings {
                        for k in 0..count {
                            let a = k as f32 * TAU / count as f32 + ring;
                            self.lit_disc_mat(face + dir * 0.002 + (u * a.cos() + w * a.sin()) * (b.lens * ring), dir, b.lens * if lod >= 2 { 0.12 } else { 0.17 }, glow, id, 6, lit, 2.4);
                        }
                    }
                }
            }
            Shape::Bar | Shape::Tile => {
                let tile = shape == Shape::Tile;
                let x = v(1., 0., 0.).rotate(rot);
                let long = (x - dir * x.dot(dir)).unit();
                let third = long.cross(dir).unit();
                let (hx, hz) = if tile { (0.3, 0.3) } else { (0.5, 0.065) };
                self.set_mat(0.2);
                self.frame_box(head, long, dir, v(hx, 0.045, hz), SHELL, id);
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
                        let n = n.min(24);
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
                        self.frame_box(pos + at + up * 0.03, long, up, v(0.03, 0.03, 0.035), [96, 99, 112], id);
                    }
                }
                let _ = w;
            }
            Shape::Panel { cells } => {
                let x = v(1., 0., 0.).rotate(rot);
                let long = (x - dir * x.dot(dir)).unit();
                let third = long.cross(dir).unit();
                let cols = if cells == 0 { 1 } else { cells.min(4) };
                let rows = if cells == 0 { 1 } else { cells.div_ceil(cols) };
                let (hx, hz) = if cells == 0 { (0.22, 0.11) } else { (0.065 * cols as f32 + 0.025, 0.065 * rows as f32 + 0.025) };
                self.bracket(pos, head, up, long, hx, id, lod);
                self.set_mat(0.2);
                self.frame_box(head - dir * 0.01, long, dir, v(hx, 0.055, hz), SHELL, id);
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
