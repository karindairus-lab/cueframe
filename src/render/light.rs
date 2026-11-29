use super::{optics, v, Color32, Projection, Stage, Surface, V};
use std::sync::OnceLock;

pub(super) struct Housing {pub base:V, pub drop:f32, pub head_radius:f32, pub length:f32, pub lens:f32}
impl Housing {
    pub fn for_profile(kind: optics::Kind, name:&str)->Self {
        use optics::Kind::*;
        let name=name.to_ascii_lowercase();
        let words:Vec<_>=name.split(|c:char|!c.is_ascii_alphanumeric()).filter(|w|!w.is_empty()).collect();
        let wattage=|sizes:&[&str]|words.iter().enumerate().any(|(i,word)|
            word.strip_suffix('w').is_some_and(|n|sizes.contains(&n)) ||
            sizes.contains(word)&&words.get(i+1)==Some(&"w"));
        let small=["mini","pocket","jajaluya"].iter().any(|w|name.contains(w)) || wattage(&["10","15","25","30","40"]);
        let (base,arm,head_radius,length,lens)=match kind {
            Moving|Beam if small => (v(0.17,0.06,0.15),0.13,0.055,0.12,0.035),
            Beam if name.contains("b420") || wattage(&["420"]) => (v(0.42,0.14,0.28),0.45,0.14,0.42,0.0725),
            Beam if words.iter().any(|w|["9r","10r","12r","17r","19r"].contains(w)) || wattage(&["260","280","295","350","380"]) =>
                (v(0.34,0.12,0.27),0.34,0.11,0.34,0.065),
            Beam => (v(0.33,0.11,0.28),0.30,0.10,0.30,0.06),
            Moving => (v(0.30,0.10,0.24),0.26,0.10,0.22,0.075),
            _ => {let length=if kind==ParCan {0.45}else{0.12};
                return Self{base:V::default(), drop:0.115*1.2+length/2.-0.06,head_radius:0.115,length,lens:0.115*0.88};}
        };
        Self{base,drop:base.y+arm*0.85,head_radius,length,lens}
    }
}

#[derive(Clone, Copy)]
struct BvhNode {
    lo: V,
    hi: V,
    first: u32,
    count: u32,
    left: u32,
    right: u32,
}

#[derive(Default)]
pub(super) struct Solid {
    pub faces: Vec<[V; 3]>,
    pub(super) bounds: Option<(V, V)>,
    bvh: Vec<BvhNode>,
}
impl Solid {
    pub fn push(&mut self, a: V, b: V, c: V) {
        let (min, max) = self.bounds.get_or_insert((a, a));
        for p in [a, b, c] {
            *min = v(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            *max = v(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
        self.faces.push([a, b, c]);
    }
    pub fn finish(&mut self) {
        self.bvh.clear();
        if self.faces.len() > 16 {
            let n = self.faces.len();
            build_bvh(&mut self.faces, &mut self.bvh, 0, n);
        }
    }
    fn intersect(&self, p: V, d: V, far: &mut f32) -> Option<Hit> {
        let Some((lo, hi)) = self.bounds else { return None };
        if slab(p, d, lo, hi).is_none_or(|h| h.distance > *far) { return None; }
        let mut hit = None;
        if self.bvh.is_empty() {
            for &[a, b, c] in &self.faces {
                if let Some(h) = tri_hit(p, d, a, b, c, *far) {
                    *far = h.distance;
                    hit = Some(h);
                }
            }
            return hit;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = self.bvh[stack[sp] as usize];
            if node.count > 0 {
                let start = node.first as usize;
                let end = start + node.count as usize;
                for &[a, b, c] in &self.faces[start..end] {
                    if let Some(h) = tri_hit(p, d, a, b, c, *far) {
                        *far = h.distance;
                        hit = Some(h);
                    }
                }
                continue;
            }
            let ln = self.bvh[node.left as usize];
            let rn = self.bvh[node.right as usize];
            let lh = slab(p, d, ln.lo, ln.hi).filter(|h| h.distance <= *far).map(|h| h.distance);
            let rh = slab(p, d, rn.lo, rn.hi).filter(|h| h.distance <= *far).map(|h| h.distance);
            match (lh, rh) {
                (Some(ld), Some(rd)) => {
                    if ld < rd {
                        if sp + 2 <= stack.len() { stack[sp] = node.right; stack[sp + 1] = node.left; sp += 2; }
                    } else if sp + 2 <= stack.len() {
                        stack[sp] = node.left; stack[sp + 1] = node.right; sp += 2;
                    }
                }
                (Some(_), None) => if sp < stack.len() { stack[sp] = node.left; sp += 1; },
                (None, Some(_)) => if sp < stack.len() { stack[sp] = node.right; sp += 1; },
                (None, None) => {}
            }
        }
        hit
    }
}

#[inline]
fn tri_hit(p: V, d: V, a: V, b: V, c: V, far: f32) -> Option<Hit> {
    let e = b - a;
    let f = c - a;
    let cross = d.cross(f);
    let det = e.dot(cross);
    if det.abs() < 1e-7 { return None; }
    let inv_det = 1.0 / det;
    let delta = p - a;
    let u = delta.dot(cross) * inv_det;
    if !(0.0..=1.0).contains(&u) { return None; }
    let q = delta.cross(e);
    let w = d.dot(q) * inv_det;
    if w < 0.0 || u + w > 1.0 { return None; }
    let t = f.dot(q) * inv_det;
    if t > 0.08 && t < far {
        let n = e.cross(f).unit();
        Some(Hit { distance: t, normal: if n.dot(d) > 0.0 { n * (-1.0) } else { n } })
    } else {
        None
    }
}

fn build_bvh(faces: &mut [[V; 3]], bvh: &mut Vec<BvhNode>, start: usize, end: usize) -> u32 {
    let mut lo = faces[start][0];
    let mut hi = lo;
    for &[a, b, c] in &faces[start..end] {
        for p in [a, b, c] {
            lo = v(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = v(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    let count = end - start;
    let idx = bvh.len() as u32;
    if count <= 8 {
        bvh.push(BvhNode { lo, hi, first: start as u32, count: count as u32, left: 0, right: 0 });
        return idx;
    }
    let ext = hi - lo;
    let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
    let coord = |t: &[V; 3]| {
        let s = match axis {
            0 => t[0].x + t[1].x + t[2].x,
            1 => t[0].y + t[1].y + t[2].y,
            _ => t[0].z + t[1].z + t[2].z,
        };
        s * (1.0 / 3.0)
    };
    let mid_val = match axis {
        0 => (lo.x + hi.x) * 0.5,
        1 => (lo.y + hi.y) * 0.5,
        _ => (lo.z + hi.z) * 0.5,
    };
    let mut split = start;
    for i in start..end {
        if coord(&faces[i]) < mid_val {
            faces.swap(i, split);
            split += 1;
        }
    }
    if split == start || split == end {
        split = start + count / 2;
    }
    bvh.push(BvhNode { lo, hi, first: 0, count: 0, left: 0, right: 0 });
    let left = build_bvh(faces, bvh, start, split);
    let right = build_bvh(faces, bvh, split, end);
    bvh[idx as usize].left = left;
    bvh[idx as usize].right = right;
    idx
}

#[derive(Clone, Copy, Debug)]
struct Hit { distance: f32, normal: V }
#[inline]
fn slab(origin: V, axis: V, min: V, max: V) -> Option<Hit> {
    let mut entry = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = V::default();
    for (p, d, lo, hi, n) in [
        (origin.x, axis.x, min.x, max.x, v(1., 0., 0.)),
        (origin.y, axis.y, min.y, max.y, v(0., 1., 0.)),
        (origin.z, axis.z, min.z, max.z, v(0., 0., 1.)),
    ] {
        if d.abs() < 1e-9 {
            if p < lo || p > hi { return None; }
            continue;
        }
        let inv = 1.0 / d;
        let a = (lo - p) * inv;
        let b = (hi - p) * inv;
        let (t0, t1) = if a < b { (a, b) } else { (b, a) };
        if t0 > entry {
            entry = t0;
            normal = n * (-d.signum());
        }
        exit = exit.min(t1);
        if exit < entry { return None; }
    }
    (exit > 0.).then_some(Hit { distance: entry, normal })
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct Beam {
    pub origin: V, pub axis: V, pub right: V, pub near: f32, pub slope: f32,
    pub color: [u8; 3], pub transmission: f32, pub haze: f32, pub core: bool, pub frost: f32,
    pub gobo: Option<usize>, pub angle: f32, pub pool_gain: f32,
    #[serde(skip)] pub custom: Option<std::sync::Arc<optics::GoboImage>>,
}
impl Beam {
    pub fn mask(&self) -> Option<&optics::Mask> {
        self.gobo.map(|g| self.custom.as_ref().and_then(|i| i.mask()).unwrap_or_else(|| optics::mask(g)))
    }
    pub fn facet(&self, angle: f32, tilt: f32) -> Self {
        let front = self.axis.cross(self.right);
        let (s, c) = angle.sin_cos();
        let (ts, tc) = tilt.sin_cos();
        Self {
            axis: self.axis * tc - (self.right * s + front * c) * ts,
            right: self.right * c - front * s,
            pool_gain: self.pool_gain * 0.6,
            ..self.clone()
        }
    }
    fn gobo_quad(&self, end: V, normal: V, radius: f32) -> [V; 4] {
        let front = self.axis.cross(self.right);
        let incidence = self.axis.dot(normal);
        let corners = square(V::default(), self.right * radius, front * radius);
        if corners.iter().all(|d| incidence + self.slope * d.dot(normal) / radius < -0.001) {
            corners.map(|d| end + d - (self.axis + d * (self.slope / radius)) *
                (d.dot(normal) / (incidence + self.slope * d.dot(normal) / radius)))
        } else {
            let tangent = (self.axis - normal * incidence).unit();
            square(end, tangent * 64., normal.cross(tangent) * 64.)
        }
    }
    fn hit(&self, r: &Surface, stage: &Stage) -> Option<Hit> {
        let (p, d) = (self.origin, self.axis);
        let mut hit = None;
        if d.y < -0.0001 {
            let t = -p.y / d.y;
            if t > 0.02 && t < 30. { hit = Some(Hit { distance: t, normal: v(0., 1., 0.) }); }
        }
        if stage.platform && stage.height > 0. {
            let extent = v(stage.width * 0.5, 0., stage.depth * 0.5);
            if let Some(h) = slab(p, d, extent * (-1.), extent + v(0., stage.height, 0.)) {
                if h.distance > 0.02 && hit.is_none_or(|old| h.distance < old.distance) { hit = Some(h); }
            }
        }
        let mut far = hit.map_or(30., |h| h.distance);
        for solid in &r.solids {
            if let Some(h) = solid.intersect(p, d, &mut far) {
                hit = Some(h);
            }
        }
        hit
    }
}

fn pool_axes(b: &Beam, normal: V, span: f32) -> (V, V) {
    let front = b.axis.cross(b.right);
    let (s, c) = b.angle.sin_cos();
    let incidence = b.axis.dot(normal);
    // shortcut: cap the footprint at grazing angles, until light is traced per receiver polygon.
    let limit = incidence.min(-0.35);
    let tangent = b.axis - normal * incidence;
    let project = |d: V| {
        let height = d.dot(normal);
        (d - normal * height - tangent * (height / limit)) * (span * (-limit).sqrt())
    };
    (project(b.right * c - front * s), project(front * c + b.right * s))
}

#[cfg(test)]
#[inline]
fn gobo_uv(right: V, front: V, offset: V, radius: f32, sin: f32, cos: f32) -> (f32, f32) {
    let (u, v) = (offset.dot(right), offset.dot(front));
    let scale = 0.5 / radius;
    ((u * cos - v * sin) * scale, (v * cos + u * sin) * scale)
}

#[derive(Clone)]
struct RowSpans {
    y0: usize,
    ranges: Vec<(u16, u16)>,
}
impl RowSpans {
    fn is_empty(&self) -> bool { self.ranges.is_empty() }
    fn y1(&self) -> usize { self.y0 + self.ranges.len() }
}

fn spans_compact(p: Projection, corners: &[V], edges: &[(usize, usize)]) -> RowSpans {
    let depth = |v: V| (v - p.eye).dot(p.fwd);
    let project = |v: V, z: f32| {
        let d = v - p.eye;
        let f = p.focal / z;
        (p.w as f32 * 0.5 + d.dot(p.right) * f, p.h as f32 * 0.5 - d.dot(p.up) * f)
    };
    const NEAR: f32 = 0.1;
    if corners.iter().all(|&v| depth(v) <= NEAR) {
        return RowSpans { y0: 0, ranges: Vec::new() };
    }
    if corners.iter().any(|&v| depth(v) <= NEAR) {
        let mut lo = (f32::INFINITY, f32::INFINITY);
        let mut hi = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut include = |(x, y): (f32, f32)| {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        };
        for &v in corners {
            let z = depth(v);
            if z > NEAR { include(project(v, z)); }
        }
        for &(i, j) in edges {
            let (a, b) = (corners[i], corners[j]);
            let (za, zb) = (depth(a), depth(b));
            if (za > NEAR) != (zb > NEAR) {
                include(project(a + (b - a) * ((NEAR - za) / (zb - za)), NEAR));
            }
        }
        let x0 = lo.0.floor().clamp(0., p.w as f32).min(u16::MAX as f32) as u16;
        let x1 = hi.0.ceil().clamp(0., p.w as f32).min(u16::MAX as f32) as u16;
        let y0 = lo.1.floor().clamp(0., p.h as f32) as usize;
        let y1 = hi.1.ceil().clamp(0., p.h as f32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return RowSpans { y0: 0, ranges: Vec::new() };
        }
        return RowSpans { y0, ranges: vec![(x0, x1); y1 - y0] };
    }
    let mut points = [(0.0f32, 0.0f32); 8];
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    for (idx, &v) in corners.iter().enumerate() {
        let pt = project(v, depth(v));
        points[idx] = pt;
        min_x = min_x.min(pt.0);
        max_x = max_x.max(pt.0);
        min_y = min_y.min(pt.1);
        max_y = max_y.max(pt.1);
    }
    if max_x <= 0.0 || min_x >= p.w as f32 || max_y <= 0.0 || min_y >= p.h as f32 {
        return RowSpans { y0: 0, ranges: Vec::new() };
    }
    let y0 = (min_y - 0.5).ceil().clamp(0., p.h as f32) as usize;
    let y1 = (max_y - 0.5).ceil().clamp(0., p.h as f32) as usize;
    if y0 >= y1 {
        return RowSpans { y0: 0, ranges: Vec::new() };
    }
    let pw = p.w.min(u16::MAX as usize) as u16;
    let mut ranges = vec![(pw, 0u16); y1 - y0];
    for &(i, j) in edges {
        let (mut a, mut b) = (points[i], points[j]);
        if a.1 > b.1 { std::mem::swap(&mut a, &mut b); }
        if b.1 - a.1 < 1e-5 { continue; }
        let lo = (a.1 - 0.5).ceil().clamp(y0 as f32, y1 as f32) as usize;
        let hi = (b.1 - 0.5).ceil().clamp(y0 as f32, y1 as f32) as usize;
        if lo >= hi { continue; }
        let slope = (b.0 - a.0) / (b.1 - a.1);
        for (k, range) in ranges[(lo - y0)..(hi - y0)].iter_mut().enumerate() {
            let x = a.0 + (lo as f32 + k as f32 + 0.5 - a.1) * slope;
            range.0 = range.0.min(x.floor().clamp(0., pw as f32) as u16);
            range.1 = range.1.max(x.ceil().clamp(0., pw as f32) as u16);
        }
    }
    RowSpans { y0, ranges }
}

// Kept for existing unit tests verifying scanline span clipping.
#[cfg(test)]
fn spans(p: Projection, corners: &[V], edges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = vec![(p.w, 0); p.h];
    let compact = spans_compact(p, corners, edges);
    for (k, &(lo, hi)) in compact.ranges.iter().enumerate() {
        out[compact.y0 + k] = (lo as usize, hi as usize);
    }
    out
}

const LUT: usize = 1024;
struct Curves {
    along_sq: [[f32; LUT + 1]; 2],
    display: Vec<u8>,
    inverse: [f32; 256],
}
impl Curves {
    fn get() -> &'static Self {
        static CURVES: OnceLock<Curves> = OnceLock::new();
        CURVES.get_or_init(|| {
            let tab_sq = |f: fn(f32) -> f32| -> [f32; LUT + 1] {
                std::array::from_fn(|i| {
                    let v = f(i as f32 / LUT as f32);
                    v * v
                })
            };
            let display: Vec<u8> = (0..=8192).map(|i| {
                let x = i as f32 / 2048.;
                let mapped = (x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14)).min(1.);
                let srgb = if mapped < 0.0031308 { 12.92 * mapped } else { 1.055 * mapped.powf(1. / 2.4) - 0.055 };
                (255. * srgb).round() as u8
            }).collect();
            let inverse = std::array::from_fn(|i| display.partition_point(|x| usize::from(*x) < i) as f32 / 2048.);
            Self {
                along_sq: [
                    tab_sq(|t| (1. - t).powf(1.6) + 0.35 * (1. - t).powi(12)),
                    tab_sq(|t| 0.6 + 0.4 * (1. - t).powf(0.7) + 0.8 * (1. - t).powi(25)),
                ],
                display,
                inverse,
            }
        })
    }
    #[inline]
    fn to_display(&self, x: f32) -> u8 {
        self.display[((x * 2048.) as usize).min(self.display.len() - 1)]
    }
    #[cfg(test)]
    #[inline]
    fn add(&self, pixel: &mut Color32, color: [f32; 3], energy: f32) {
        let base = pixel.to_array();
        *pixel = Color32::from_rgb(
            self.to_display(self.inverse[base[0] as usize] + energy * color[0]),
            self.to_display(self.inverse[base[1] as usize] + energy * color[1]),
            self.to_display(self.inverse[base[2] as usize] + energy * color[2]),
        );
    }
}

#[inline]
fn pool_light(mask: Option<&optics::Mask>, _curves: &Curves, u: f32, v: f32, frost: f32) -> f32 {
    let radius2 = 4. * (u * u + v * v);
    let wash = (1. - radius2).max(0.).powi(3) * 0.55;
    let sharp = if let Some(mask) = mask {
        let center = mask.sample_linear(0.5 + u, 0.5 + v);
        if frost > 0. {
            let d = 0.12 * frost;
            (4. * center
                + mask.sample_linear(0.5 + u + d, 0.5 + v)
                + mask.sample_linear(0.5 + u - d, 0.5 + v)
                + mask.sample_linear(0.5 + u, 0.5 + v + d)
                + mask.sample_linear(0.5 + u, 0.5 + v - d)) * 0.125
        } else {
            center
        }
    } else {
        let d = radius2.sqrt();
        if d < 0.55 { 1. - d * 0.45 / 0.55 } else { ((1. - d) * 0.55 / 0.45).max(0.) }
    };
    let pattern = (1. - frost).powi(2);
    sharp * pattern + wash * (1. - pattern)
}

const QUAD: [(usize, usize); 4] = [(0, 1), (1, 2), (2, 3), (3, 0)];
const BOX: [(usize, usize); 12] = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
fn square(center: V, u: V, w: V) -> [V; 4] { [center - u - w, center + u - w, center + u + w, center - u + w] }

#[derive(Clone, Copy)]
pub(super) struct LensGlow {
    pub cx: f32,
    pub cy: f32,
    pub z: f32,
    pub radius_px: f32,
    pub color: [f32; 3],
    pub energy: f32,
}

#[derive(Clone, Copy)]
pub(super) struct LaserRay {
    pub a: V,
    pub b: V,
    pub core_r: f32,
    pub glow_r: f32,
    pub color: [f32; 3],
    pub energy: f32,
}

#[derive(Clone, Copy)]
pub(super) struct VolPuff {
    pub cx: f32,
    pub cy: f32,
    pub z: f32,
    pub radius_px: f32,
    pub color: [f32; 3],
    pub alpha: f32,
    pub additive: bool,
}

#[derive(Clone)]
pub struct GpuBeam {
    pub origin: V,
    pub axis: V,
    pub right: V,
    pub front: V,
    pub end: V,
    pub len: f32,
    pub near: f32,
    pub slope: f32,
    pub color: [f32; 3],
    pub haze_gain: f32,
    pub core: bool,
    pub frost: f32,
    pub gobo_id: Option<usize>,
    pub custom: Option<std::sync::Arc<optics::GoboImage>>,
    pub angle: f32,
    pub has_hit: bool,
    pub pool_normal: V,
    pub pool_energy: f32,
    pub pool_quad: [V; 4],
    pub inv_u: V,
    pub inv_w: V,
    pub box_corners: [V; 8],
}

#[derive(Clone, Copy)]
pub struct GpuSprite {
    pub pos: V,
    pub radius: f32,
    pub color: [f32; 3],
    pub alpha: f32,
    pub additive: bool,
    pub kind: u8,
    pub seed: f32,
}

#[derive(Clone, Copy)]
pub struct GpuLaser {
    pub a: V,
    pub b: V,
    pub c: V,
    pub glow_r: f32,
    pub color: [f32; 3],
    pub energy: f32,
    pub sheet: bool,
    pub seed: f32,
}

pub(super) fn prepare_gpu_beams(r: &Surface, rays: &[Beam], stage: &Stage) -> Vec<GpuBeam> {
    let mut out = Vec::with_capacity(rays.len());
    for b in rays {
        let hit = b.hit(r, stage);
        let max_len = (stage.rig * 4.5).max(30.);
        let len = hit.map_or(max_len, |h| h.distance);
        let end = b.origin + b.axis * len;
        let far_radius = b.near + b.slope * len;
        let peak = b.color.into_iter().max().unwrap_or(1).max(1) as f32;
        let color = b.color.map(|c| c as f32 / peak);
        let intensity = peak / 255. * b.transmission;
        let front = b.axis.cross(b.right);
        let haze_gain = if b.haze > 0.0 && intensity > 0.002 {
            intensity.powi(2) * b.haze * if b.core { 1.15 } else { 0.5 }
        } else {
            0.0
        };
        let near_sq = square(b.origin, b.right * b.near, front * b.near);
        let far_sq = square(end, b.right * far_radius, front * far_radius);
        let box_corners = [near_sq[0], near_sq[1], near_sq[2], near_sq[3], far_sq[0], far_sq[1], far_sq[2], far_sq[3]];

        let mut has_hit = false;
        let mut pool_normal = V::default();
        let mut pool_energy = 0.0;
        let mut pool_quad = [V::default(); 4];
        let mut inv_u = V::default();
        let mut inv_w = V::default();
        if let Some(h) = hit {
            let span = far_radius * (if b.gobo.is_some() { 2.05 } else if b.core { 1.7 } else { 2.4 })
                / b.axis.dot(h.normal).abs().max(0.35).sqrt();
            let gobo_quad = b.gobo.is_some().then(|| b.gobo_quad(end, h.normal, far_radius));
            let (u, w) = pool_axes(b, h.normal, span);
            pool_quad = gobo_quad.unwrap_or_else(|| square(end, u * 0.5, w * 0.5));
            let area = u.cross(w).dot(h.normal);
            if area.abs() > 1e-7 {
                has_hit = true;
                pool_normal = h.normal;
                inv_u = w.cross(h.normal) * (1. / area);
                inv_w = h.normal.cross(u) * (1. / area);
                pool_energy = intensity * b.pool_gain;
            }
        }
        if haze_gain > 0.0001 || (has_hit && pool_energy > 0.0001) {
            out.push(GpuBeam {
                origin: b.origin,
                axis: b.axis,
                right: b.right,
                front,
                end,
                len,
                near: b.near,
                slope: b.slope,
                color,
                haze_gain,
                core: b.core,
                frost: b.frost,
                gobo_id: b.gobo,
                custom: b.custom.clone(),
                angle: b.angle,
                has_hit,
                pool_normal,
                pool_energy,
                pool_quad,
                inv_u,
                inv_w,
                box_corners,
            });
        }
    }
    out
}

struct PreparedLaser {
    ax: f32, ay: f32, inv_za: f32,
    inv_zb: f32,
    dx: f32, dy: f32, inv_len2: f32,
    core_px: f32, glow_px: f32,
    color: [f32; 3], energy: f32,
    x0: usize, x1: usize, y0: usize, y1: usize,
}

struct PreparedPuff {
    cx: f32, cy: f32, z: f32,
    inv_r2: f32,
    color: [f32; 3],
    alpha: f32,
    additive: bool,
    x0: usize, x1: usize, y0: usize, y1: usize,
}

struct PreparedBeam<'a> {
    beam: &'a Beam,
    color: [f32; 3],
    // Haze data
    has_haze: bool,
    haze_spans: RowSpans,
    len: f32,
    inv_len: f32,
    z0: f32,
    r0: f32,
    c: f32,
    ou: f32,
    ov: f32,
    sharp: f32,
    gain: f32,
    core_idx: usize,
    mask: Option<&'a optics::Mask>,
    dx_axis: f32,
    dx_offset: f32,
    dx_u: f32,
    dx_v: f32,
    offset: V,
    u_axis: V,
    v_axis: V,
    haze_samples: usize,
    // Pool data
    has_pool: bool,
    pool_spans: RowSpans,
    pool_normal: V,
    pool_side: f32,
    pool_energy: f32,
    sin: f32,
    cos: f32,
    dx_normal: f32,
    dx_iu: f32,
    dx_iw: f32,
    inv_u: V,
    inv_w: V,
    pe_c_iu: f32,
    pe_c_iw: f32,
    pe_orig_axis: f32,
    pe_orig_r: f32,
    pe_orig_f: f32,
    dx_r: f32,
    dx_f: f32,
    front: V,
}

impl Surface {
    #[cfg(test)]
    pub(super) fn light(&mut self, b: &Beam, stage: &Stage) {
        if self.drawing.is_some() {
            let hit = b.hit(self, stage);
            let len = hit.map_or(30., |h| h.distance);
            let end = b.origin + b.axis * len;
            let radius = b.near + b.slope * len;
            let span = hit.map_or(0., |h| radius * (if b.gobo.is_some() { 2.05 } else if b.core { 1.7 } else { 2.4 })
                / b.axis.dot(h.normal).abs().max(0.35).sqrt());
            let gobo_quad = hit.filter(|_| b.gobo.is_some()).map(|h| b.gobo_quad(end, h.normal, radius));
            if let Some(d) = &mut self.drawing {
                d.optical_beam(b, end, radius, hit.map(|h| h.normal), span, gobo_quad);
            }
            return;
        }
        self.render_lights(std::slice::from_ref(b), &[], &[], &[], stage, false);
    }

    pub(super) fn render_lights(
        &mut self,
        rays: &[Beam],
        glows: &[LensGlow],
        lasers: &[LaserRay],
        puffs: &[VolPuff],
        stage: &Stage,
        fast_haze: bool,
    ) {
        if self.drawing.is_some() {
            for b in rays {
                let hit = b.hit(self, stage);
                let len = hit.map_or(30., |h| h.distance);
                let end = b.origin + b.axis * len;
                let radius = b.near + b.slope * len;
                let span = hit.map_or(0., |h| radius * (if b.gobo.is_some() { 2.05 } else if b.core { 1.7 } else { 2.4 })
                    / b.axis.dot(h.normal).abs().max(0.35).sqrt());
                let gobo_quad = hit.filter(|_| b.gobo.is_some()).map(|h| b.gobo_quad(end, h.normal, radius));
                if let Some(d) = &mut self.drawing {
                    d.optical_beam(b, end, radius, hit.map(|h| h.normal), span, gobo_quad);
                }
            }
            return;
        }

        let p = self.pj;
        let inv_focal = 1.0 / p.focal;
        let dx = p.right * inv_focal;

        let mut prepared_beams = Vec::with_capacity(rays.len());
        let mut min_y = p.h;
        let mut max_y = 0usize;
        let mut total_work = 0usize;

        for b in rays {
            let hit = b.hit(self, stage);
            let len = hit.map_or(30., |h| h.distance);
            let end = b.origin + b.axis * len;
            let far_radius = b.near + b.slope * len;
            let peak = b.color.into_iter().max().unwrap_or(1).max(1) as f32;
            let color = b.color.map(|c| c as f32 / peak);
            let intensity = peak / 255. * b.transmission;

            let front = b.axis.cross(b.right);
            let (sin, cos) = b.angle.sin_cos();

            // Prepare haze
            let mut has_haze = false;
            let mut haze_spans = RowSpans { y0: 0, ranges: Vec::new() };
            let mut z0 = 0.0;
            let mut r0 = 0.0;
            let mut c = 0.0;
            let mut offset = V::default();
            let mut u_axis = V::default();
            let mut v_axis = V::default();
            let mut ou = 0.0;
            let mut ov = 0.0;
            let mut sharp = 0.0;
            let mut gain = 0.0;
            let mut dx_axis = 0.0;
            let mut dx_offset = 0.0;
            let mut dx_u = 0.0;
            let mut dx_v = 0.0;
            let mut haze_samples = 6usize;
            let mask = b.mask();

            if b.haze > 0.0 && intensity > 0.002 {
                let near = square(b.origin, b.right * b.near, front * b.near);
                let far = square(end, b.right * far_radius, front * far_radius);
                let corners = [near[0], near[1], near[2], near[3], far[0], far[1], far[2], far[3]];
                haze_spans = spans_compact(p, &corners, &BOX);
                if !haze_spans.is_empty() {
                    let row_work: usize = haze_spans.ranges.iter().map(|&(a, b)| b.saturating_sub(a) as usize).sum();
                    if row_work > 0 {
                        has_haze = true;
                        total_work += row_work;
                        min_y = min_y.min(haze_spans.y0);
                        max_y = max_y.max(haze_spans.y1());
                        let delta = p.eye - b.origin;
                        z0 = delta.dot(b.axis);
                        offset = delta - b.axis * z0;
                        r0 = b.near + b.slope * z0;
                        c = offset.dot(offset) - r0 * r0;
                        u_axis = b.right * cos - front * sin;
                        v_axis = front * cos + b.right * sin;
                        ou = offset.dot(u_axis);
                        ov = offset.dot(v_axis);
                        sharp = (1. - b.frost).powi(2);
                        gain = intensity.powi(2) * b.haze * if b.core { 1.15 } else { 0.5 };
                        dx_axis = dx.dot(b.axis);
                        dx_offset = dx.dot(offset);
                        dx_u = dx.dot(u_axis);
                        dx_v = dx.dot(v_axis);
                        haze_samples = if fast_haze || row_work < 6_000 { 4 } else { 6 };
                    }
                }
            }

            // Prepare pool
            let mut has_pool = false;
            let mut pool_spans = RowSpans { y0: 0, ranges: Vec::new() };
            let mut pool_normal = V::default();
            let mut pool_side = 0.0;
            let mut inv_u = V::default();
            let mut inv_w = V::default();
            let mut dx_normal = 0.0;
            let mut dx_iu = 0.0;
            let mut dx_iw = 0.0;
            let mut pe_c_iu = 0.0;
            let mut pe_c_iw = 0.0;
            let mut pe_orig_axis = 0.0;
            let mut pe_orig_r = 0.0;
            let mut pe_orig_f = 0.0;
            let mut dx_r = 0.0;
            let mut dx_f = 0.0;
            let mut pool_energy = 0.0;

            if let Some(h) = hit {
                let side = (end - p.eye).dot(h.normal);
                if side < 0.0 {
                    let span = far_radius * (if b.gobo.is_some() { 2.05 } else if b.core { 1.7 } else { 2.4 })
                        / b.axis.dot(h.normal).abs().max(0.35).sqrt();
                    let gobo_quad = b.gobo.is_some().then(|| b.gobo_quad(end, h.normal, far_radius));
                    let (u, w) = pool_axes(b, h.normal, span);
                    let quad = gobo_quad.unwrap_or_else(|| square(end, u * 0.5, w * 0.5));
                    let area = u.cross(w).dot(h.normal);
                    if area.abs() > 1e-7 {
                        pool_spans = spans_compact(p, &quad, &QUAD);
                        let row_work: usize = pool_spans.ranges.iter().map(|&(a, b)| b.saturating_sub(a) as usize).sum();
                        if row_work > 0 {
                            has_pool = true;
                            total_work += row_work;
                            min_y = min_y.min(pool_spans.y0);
                            max_y = max_y.max(pool_spans.y1());
                            pool_normal = h.normal;
                            pool_side = side;
                            inv_u = w.cross(h.normal) * (1. / area);
                            inv_w = h.normal.cross(u) * (1. / area);
                            dx_normal = dx.dot(h.normal);
                            dx_iu = dx.dot(inv_u);
                            dx_iw = dx.dot(inv_w);
                            let pe_center = p.eye - end;
                            pe_c_iu = pe_center.dot(inv_u);
                            pe_c_iw = pe_center.dot(inv_w);
                            let pe_orig = p.eye - b.origin;
                            pe_orig_axis = pe_orig.dot(b.axis);
                            pe_orig_r = pe_orig.dot(b.right);
                            pe_orig_f = pe_orig.dot(front);
                            if !has_haze { dx_axis = dx.dot(b.axis); }
                            dx_r = dx.dot(b.right);
                            dx_f = dx.dot(front);
                            pool_energy = intensity * b.pool_gain;
                        }
                    }
                }
            }

            if has_haze || has_pool {
                prepared_beams.push(PreparedBeam {
                    beam: b,
                    color,
                    has_haze,
                    haze_spans,
                    len,
                    inv_len: 1.0 / len,
                    z0,
                    r0,
                    c,
                    ou,
                    ov,
                    sharp,
                    gain,
                    core_idx: usize::from(b.core),
                    mask,
                    dx_axis,
                    dx_offset,
                    dx_u,
                    dx_v,
                    offset,
                    u_axis,
                    v_axis,
                    haze_samples,
                    has_pool,
                    pool_spans,
                    pool_normal,
                    pool_side,
                    pool_energy,
                    sin,
                    cos,
                    dx_normal,
                    dx_iu,
                    dx_iw,
                    inv_u,
                    inv_w,
                    pe_c_iu,
                    pe_c_iw,
                    pe_orig_axis,
                    pe_orig_r,
                    pe_orig_f,
                    dx_r,
                    dx_f,
                    front,
                });
            }
        }

        // Prepare lens glows
        let mut prepared_glows = Vec::with_capacity(glows.len());
        for g in glows {
            let r = g.radius_px;
            let x0 = (g.cx - r).floor().clamp(0., p.w as f32) as usize;
            let x1 = (g.cx + r + 1.).ceil().clamp(0., p.w as f32) as usize;
            let y0 = (g.cy - r).floor().clamp(0., p.h as f32) as usize;
            let y1 = (g.cy + r + 1.).ceil().clamp(0., p.h as f32) as usize;
            if x0 < x1 && y0 < y1 {
                min_y = min_y.min(y0);
                max_y = max_y.max(y1);
                total_work += (x1 - x0) * (y1 - y0);
                prepared_glows.push(*g);
            }
        }

        // Prepare laser rays
        let mut prepared_lasers = Vec::with_capacity(lasers.len());
        for l in lasers {
            let mut a = l.a;
            let mut b = l.b;
            let za = (a - p.eye).dot(p.fwd);
            let zb = (b - p.eye).dot(p.fwd);
            const NEAR: f32 = 0.101;
            if za <= NEAR && zb <= NEAR { continue; }
            if za <= NEAR {
                let t = (NEAR - za) / (zb - za);
                a = a + (b - a) * t.clamp(0., 1.);
            } else if zb <= NEAR {
                let t = (NEAR - zb) / (za - zb);
                b = b + (a - b) * t.clamp(0., 1.);
            }
            let (Some(pa), Some(pb)) = (p.project(a), p.project(b)) else { continue };
            let core_px = (l.core_r * p.focal / pa.z.min(pb.z)).clamp(0.75, 4.0);
            let glow_px = (l.glow_r * p.focal / pa.z.min(pb.z)).clamp(2.5, 16.0);
            let pad = glow_px + 1.0;
            let x0 = (pa.x.min(pb.x) - pad).floor().clamp(0., p.w as f32) as usize;
            let x1 = (pa.x.max(pb.x) + pad).ceil().clamp(0., p.w as f32) as usize;
            let y0 = (pa.y.min(pb.y) - pad).floor().clamp(0., p.h as f32) as usize;
            let y1 = (pa.y.max(pb.y) + pad).ceil().clamp(0., p.h as f32) as usize;
            if x0 >= x1 || y0 >= y1 { continue; }
            let dx_l = pb.x - pa.x;
            let dy_l = pb.y - pa.y;
            let len2 = dx_l * dx_l + dy_l * dy_l;
            min_y = min_y.min(y0);
            max_y = max_y.max(y1);
            total_work += (x1 - x0) * (y1 - y0);
            prepared_lasers.push(PreparedLaser {
                ax: pa.x, ay: pa.y, inv_za: 1.0 / pa.z,
                inv_zb: 1.0 / pb.z,
                dx: dx_l, dy: dy_l,
                inv_len2: if len2 > 1e-6 { 1.0 / len2 } else { 0.0 },
                core_px, glow_px,
                color: l.color, energy: l.energy,
                x0, x1, y0, y1,
            });
        }

        // Prepare volumetric puffs (fog, hazer, CO2, flames)
        let mut prepared_puffs = Vec::with_capacity(puffs.len());
        for pf in puffs {
            let r = pf.radius_px;
            if r < 0.5 { continue; }
            let x0 = (pf.cx - r).floor().clamp(0., p.w as f32) as usize;
            let x1 = (pf.cx + r + 1.).ceil().clamp(0., p.w as f32) as usize;
            let y0 = (pf.cy - r).floor().clamp(0., p.h as f32) as usize;
            let y1 = (pf.cy + r + 1.).ceil().clamp(0., p.h as f32) as usize;
            if x0 < x1 && y0 < y1 {
                min_y = min_y.min(y0);
                max_y = max_y.max(y1);
                total_work += (x1 - x0) * (y1 - y0);
                prepared_puffs.push(PreparedPuff {
                    cx: pf.cx, cy: pf.cy, z: pf.z,
                    inv_r2: 1.0 / (r * r),
                    color: pf.color,
                    alpha: pf.alpha,
                    additive: pf.additive,
                    x0, x1, y0, y1,
                });
            }
        }

        if min_y >= max_y { return; }

        let curves = Curves::get();
        let depth = &self.depth;
        let beams_ref = &prepared_beams;
        let glows_ref = &prepared_glows;
        let lasers_ref = &prepared_lasers;
        let puffs_ref = &prepared_puffs;

        let process_band = |top: usize, rows: &mut [Color32]| {
            let band_rows = rows.len() / p.w;
            let bot = top + band_rows;

            // 1. Alpha-blended volumetric smoke/CO2 puffs (drawn before additive HDR lights)
            for pf in puffs_ref.iter().filter(|pf| !pf.additive) {
                let py0 = pf.y0.max(top);
                let py1 = pf.y1.min(bot);
                if py0 >= py1 { continue; }
                let col_u8 = [
                    (pf.color[0] * 255.).clamp(0., 255.),
                    (pf.color[1] * 255.).clamp(0., 255.),
                    (pf.color[2] * 255.).clamp(0., 255.),
                ];
                for y in py0..py1 {
                    let dy = (y as f32 + 0.5) - pf.cy;
                    let dy2 = dy * dy;
                    let row = &mut rows[(y - top) * p.w..(y - top + 1) * p.w];
                    let drow = &depth[y * p.w..(y + 1) * p.w];
                    for x in pf.x0..pf.x1 {
                        if pf.z >= drow[x] + 0.12 { continue; }
                        let dx_p = (x as f32 + 0.5) - pf.cx;
                        let r2 = (dx_p * dx_p + dy2) * pf.inv_r2;
                        if r2 >= 1.0 { continue; }
                        let fall = 1.0 - r2;
                        let a = (fall * fall * pf.alpha).min(0.85);
                        if a <= 0.004 { continue; }
                        let old = row[x].to_array();
                        row[x] = Color32::from_rgb(
                            (old[0] as f32 + (col_u8[0] - old[0] as f32) * a) as u8,
                            (old[1] as f32 + (col_u8[1] - old[1] as f32) * a) as u8,
                            (old[2] as f32 + (col_u8[2] - old[2] as f32) * a) as u8,
                        );
                    }
                }
            }

            let mut accum = vec![[0.0f32; 3]; band_rows * p.w];
            let mut dirty = vec![(p.w, 0usize); band_rows];

            // 2. Accumulate beam haze & floor pools into band-local linear HDR buffer
            for pb in beams_ref {
                let b = pb.beam;
                if pb.has_haze {
                    let hy0 = pb.haze_spans.y0.max(top);
                    let hy1 = pb.haze_spans.y1().min(bot);
                    let has_frost = b.frost > 0.0;
                    for y in hy0..hy1 {
                        let (lo_u, hi_u) = pb.haze_spans.ranges[y - pb.haze_spans.y0];
                        let lo = lo_u as usize;
                        let hi = hi_u as usize;
                        if lo >= hi { continue; }
                        let local_y = y - top;
                        let acc_row = &mut accum[local_y * p.w..(local_y + 1) * p.w];
                        let drow = &depth[y * p.w..(y + 1) * p.w];
                        let sy = (p.h as f32 * 0.5 - (y as f32 + 0.5)) * inv_focal;
                        let one_plus_sy2 = 1.0 + sy * sy;
                        let mut sx = (lo as f32 + 0.5 - p.w as f32 * 0.5) * inv_focal;
                        let first = p.fwd + p.right * sx + p.up * sy;
                        let mut dz = first.dot(b.axis);
                        let mut ro = first.dot(pb.offset);
                        let mut ru = first.dot(pb.u_axis);
                        let mut rv = first.dot(pb.v_axis);
                        let bayer = [0.125f32, 0.625, 0.875, 0.375][(y & 1) * 2];
                        let bayer_odd = [0.125f32, 0.625, 0.875, 0.375][(y & 1) * 2 + 1];
                        let mut row_lo = p.w;
                        let mut row_hi = 0usize;

                        for x in lo..hi {
                            let ray2 = one_plus_sy2 + sx * sx;
                            let side2 = (ray2 - dz * dz).max(0.0);
                            let a = side2 - (b.slope * dz) * (b.slope * dz);
                            let h = ro - pb.r0 * b.slope * dz;
                            let mut start = 0.1_f32;
                            let mut stop = drow[x];
                            let mut valid = true;
                            if dz.abs() > 1e-6 {
                                let inv_dz = 1.0 / dz;
                                let t0 = -pb.z0 * inv_dz;
                                let t1 = (pb.len - pb.z0) * inv_dz;
                                start = start.max(t0.min(t1));
                                stop = stop.min(t0.max(t1));
                            } else if !(0.0..=pb.len).contains(&pb.z0) {
                                valid = false;
                            }
                            if valid && stop > start {
                                let disc = h * h - a * pb.c;
                                if a.abs() < 1e-8 {
                                    if h > 0.0 { stop = stop.min(-pb.c / (2.0 * h)); }
                                    else if h < 0.0 { start = start.max(-pb.c / (2.0 * h)); }
                                    else if pb.c >= 0.0 { valid = false; }
                                } else if disc > 0.0 {
                                    let q = -h - disc.sqrt().copysign(h);
                                    let t_a = q / a;
                                    let t_b = pb.c / q;
                                    let (r_lo, r_hi) = if t_a < t_b { (t_a, t_b) } else { (t_b, t_a) };
                                    if a > 0.0 {
                                        start = start.max(r_lo);
                                        stop = stop.min(r_hi);
                                    } else if start < r_lo {
                                        stop = stop.min(r_lo);
                                    } else {
                                        start = start.max(r_hi);
                                    }
                                } else if a >= 0.0 {
                                    valid = false;
                                }

                                if valid && stop > start {
                                    let step = stop - start;
                                    let mid = (start + stop) * 0.5;
                                    let z_mid = pb.z0 + dz * mid;
                                    let radius_mid = b.near + b.slope * z_mid;
                                    let path = (step * ray2.sqrt() / (2.0 * radius_mid)).min(2.0);
                                    let mut core_white = 0.0f32;
                                    let light = if let Some(mask) = pb.mask {
                                        let samples = pb.haze_samples;
                                        let inv_s = 1.0 / samples as f32;
                                        let dt = step * inv_s;
                                        let jitter_off = if samples <= 4 {
                                            if x & 1 == 0 { bayer } else { bayer_odd }
                                        } else { 0.5 };
                                        let t0 = start + dt * jitter_off;
                                        let mut wu = pb.ou + ru * t0;
                                        let mut wv = pb.ov + rv * t0;
                                        let mut z = pb.z0 + dz * t0;
                                        let mut r = b.near + b.slope * z;
                                        let step_wu = ru * dt;
                                        let step_wv = rv * dt;
                                        let step_z = dz * dt;
                                        let step_r = b.slope * step_z;
                                        let mut sum = 0.0f32;
                                        for _ in 0..samples {
                                            let inv_r = 1.0 / r.max(1e-4);
                                            let scale = 0.5 * inv_r;
                                            let pass = mask.sample_haze(0.5 + wu * scale, 0.5 + wv * scale);
                                            let scatter = if has_frost {
                                                let radial = (1.0 - (wu * wu + wv * wv) * (inv_r * inv_r)).max(0.0);
                                                (1.0 - pb.sharp) * radial * radial * 0.65
                                            } else { 0.0 };
                                            let fi = ((z * pb.inv_len).clamp(0.0, 1.0) * LUT as f32) as usize;
                                            sum += (pb.sharp * pass + scatter) * curves.along_sq[pb.core_idx][fi];
                                            wu += step_wu;
                                            wv += step_wv;
                                            z += step_z;
                                            r += step_r;
                                        }
                                        sum * inv_s
                                    } else {
                                        let wu = pb.ou + ru * mid;
                                        let wv = pb.ov + rv * mid;
                                        let radius2 = radius_mid * radius_mid;
                                        let radial = (1.0 - (wu * wu + wv * wv + side2 * step * step * (1.0 / 12.0)) / radius2).clamp(0.0, 1.0);
                                        let fi = ((z_mid * pb.inv_len).clamp(0.0, 1.0) * LUT as f32) as usize;
                                        let fall = curves.along_sq[pb.core_idx][fi];
                                        if b.core && b.frost < 0.6 {
                                            let r2 = radial * radial;
                                            core_white = r2 * r2 * r2 * 0.20 * (1.0 - b.frost) * fall;
                                        }
                                        (pb.sharp * radial + (1.0 - pb.sharp) * radial * radial * 0.65) * fall
                                    };
                                    let energy = pb.gain * path * light;
                                    if energy > 0.0001 {
                                        let w_boost = pb.gain * path * core_white;
                                        acc_row[x][0] += energy * pb.color[0] + w_boost;
                                        acc_row[x][1] += energy * pb.color[1] + w_boost;
                                        acc_row[x][2] += energy * pb.color[2] + w_boost;
                                        row_lo = row_lo.min(x);
                                        row_hi = row_hi.max(x + 1);
                                    }
                                }
                            }
                            sx += inv_focal;
                            dz += pb.dx_axis;
                            ro += pb.dx_offset;
                            ru += pb.dx_u;
                            rv += pb.dx_v;
                        }
                        if row_lo < row_hi {
                            dirty[local_y].0 = dirty[local_y].0.min(row_lo);
                            dirty[local_y].1 = dirty[local_y].1.max(row_hi);
                        }
                    }
                }

                if pb.has_pool {
                    let py0 = pb.pool_spans.y0.max(top);
                    let py1 = pb.pool_spans.y1().min(bot);
                    for y in py0..py1 {
                        let (lo_u, hi_u) = pb.pool_spans.ranges[y - pb.pool_spans.y0];
                        let lo = lo_u as usize;
                        let hi = hi_u as usize;
                        if lo >= hi { continue; }
                        let local_y = y - top;
                        let acc_row = &mut accum[local_y * p.w..(local_y + 1) * p.w];
                        let drow = &depth[y * p.w..(y + 1) * p.w];
                        let first = p.ray(lo as f32 + 0.5, y as f32 + 0.5);
                        let mut rn = first.dot(pb.pool_normal);
                        let mut row_lo = p.w;
                        let mut row_hi = 0usize;
                        if pb.mask.is_some() {
                            let mut dz = first.dot(b.axis);
                            let mut rr = first.dot(b.right);
                            let mut rf = first.dot(pb.front);
                            for x in lo..hi {
                                let t = pb.pool_side / rn;
                                if t > 0.1 && (t - drow[x]).abs() <= 0.035 {
                                    let z = pb.pe_orig_axis + dz * t;
                                    if (0.0..=30.0).contains(&z) {
                                        let u = pb.pe_orig_r + rr * t;
                                        let v = pb.pe_orig_f + rf * t;
                                        let scale = 0.5 / (b.near + b.slope * z);
                                        let a = (u * pb.cos - v * pb.sin) * scale;
                                        let c = (v * pb.cos + u * pb.sin) * scale;
                                        if a * a + c * c <= 0.25 {
                                            let level = pool_light(pb.mask, curves, a, c, b.frost);
                                            if level > 0.0002 {
                                                let energy = level * pb.pool_energy;
                                                acc_row[x][0] += energy * pb.color[0];
                                                acc_row[x][1] += energy * pb.color[1];
                                                acc_row[x][2] += energy * pb.color[2];
                                                row_lo = row_lo.min(x);
                                                row_hi = row_hi.max(x + 1);
                                            }
                                        }
                                    }
                                }
                                rn += pb.dx_normal;
                                dz += pb.dx_axis;
                                rr += pb.dx_r;
                                rf += pb.dx_f;
                            }
                        } else {
                            let mut riu = first.dot(pb.inv_u);
                            let mut riw = first.dot(pb.inv_w);
                            for x in lo..hi {
                                let t = pb.pool_side / rn;
                                if t > 0.1 && (t - drow[x]).abs() <= 0.035 {
                                    let a = pb.pe_c_iu + riu * t;
                                    let c = pb.pe_c_iw + riw * t;
                                    if a * a + c * c <= 0.25 {
                                        let level = pool_light(None, curves, a, c, b.frost);
                                        if level > 0.0002 {
                                            let energy = level * pb.pool_energy;
                                            acc_row[x][0] += energy * pb.color[0];
                                            acc_row[x][1] += energy * pb.color[1];
                                            acc_row[x][2] += energy * pb.color[2];
                                            row_lo = row_lo.min(x);
                                            row_hi = row_hi.max(x + 1);
                                        }
                                    }
                                }
                                rn += pb.dx_normal;
                                riu += pb.dx_iu;
                                riw += pb.dx_iw;
                            }
                        }
                        if row_lo < row_hi {
                            dirty[local_y].0 = dirty[local_y].0.min(row_lo);
                            dirty[local_y].1 = dirty[local_y].1.max(row_hi);
                        }
                    }
                }
            }

            // 3. Lens bloom glows
            for g in glows_ref {
                let r = g.radius_px;
                let gy0 = ((g.cy - r).floor().clamp(0., p.h as f32) as usize).max(top);
                let gy1 = ((g.cy + r + 1.).ceil().clamp(0., p.h as f32) as usize).min(bot);
                if gy0 >= gy1 { continue; }
                let gx0 = (g.cx - r).floor().clamp(0., p.w as f32) as usize;
                let gx1 = (g.cx + r + 1.).ceil().clamp(0., p.w as f32) as usize;
                let inv_r = 1.0 / r.max(1.0);
                for y in gy0..gy1 {
                    let local_y = y - top;
                    let dy = (y as f32 + 0.5) - g.cy;
                    let acc_row = &mut accum[local_y * p.w..(local_y + 1) * p.w];
                    let drow = &depth[y * p.w..(y + 1) * p.w];
                    let mut row_lo = p.w;
                    let mut row_hi = 0usize;
                    for x in gx0..gx1 {
                        if g.z > drow[x] + 0.16 { continue; }
                        let dx_g = (x as f32 + 0.5) - g.cx;
                        let q = (dx_g * dx_g + dy * dy).sqrt() * inv_r;
                        if q >= 1.0 { continue; }
                        let f = 1.0 - q;
                        let e = f * f * f * g.energy;
                        if e > 0.0005 {
                            acc_row[x][0] += e * g.color[0];
                            acc_row[x][1] += e * g.color[1];
                            acc_row[x][2] += e * g.color[2];
                            row_lo = row_lo.min(x);
                            row_hi = row_hi.max(x + 1);
                        }
                    }
                    if row_lo < row_hi {
                        dirty[local_y].0 = dirty[local_y].0.min(row_lo);
                        dirty[local_y].1 = dirty[local_y].1.max(row_hi);
                    }
                }
            }

            // 4. Additive volumetric laser & spark rays
            for l in lasers_ref {
                let ly0 = l.y0.max(top);
                let ly1 = l.y1.min(bot);
                if ly0 >= ly1 { continue; }
                let glow_r2 = l.glow_px * l.glow_px;
                let inv_glow = 1.0 / l.glow_px.max(0.5);
                let inv_core = 1.0 / l.core_px.max(0.5);
                for y in ly0..ly1 {
                    let local_y = y - top;
                    let py = y as f32 + 0.5 - l.ay;
                    let acc_row = &mut accum[local_y * p.w..(local_y + 1) * p.w];
                    let drow = &depth[y * p.w..(y + 1) * p.w];
                    let mut row_lo = p.w;
                    let mut row_hi = 0usize;
                    for x in l.x0..l.x1 {
                        let px = x as f32 + 0.5 - l.ax;
                        let t = ((px * l.dx + py * l.dy) * l.inv_len2).clamp(0.0, 1.0);
                        let ex = px - l.dx * t;
                        let ey = py - l.dy * t;
                        let d2 = ex * ex + ey * ey;
                        if d2 >= glow_r2 { continue; }
                        let z = 1.0 / (l.inv_za + (l.inv_zb - l.inv_za) * t);
                        if z > drow[x] + 0.04 { continue; }
                        let d = d2.sqrt();
                        let core = (1.0 - d * inv_core).max(0.0);
                        let halo = (1.0 - d * inv_glow).max(0.0);
                        let e_halo = halo * halo * 0.45 * l.energy;
                        let e_core = core * core * 1.45 * l.energy;
                        let total = e_halo + e_core;
                        if total > 0.0005 {
                            acc_row[x][0] += e_halo * l.color[0] + e_core * (l.color[0] * 0.7 + 0.3);
                            acc_row[x][1] += e_halo * l.color[1] + e_core * (l.color[1] * 0.7 + 0.3);
                            acc_row[x][2] += e_halo * l.color[2] + e_core * (l.color[2] * 0.7 + 0.3);
                            row_lo = row_lo.min(x);
                            row_hi = row_hi.max(x + 1);
                        }
                    }
                    if row_lo < row_hi {
                        dirty[local_y].0 = dirty[local_y].0.min(row_lo);
                        dirty[local_y].1 = dirty[local_y].1.max(row_hi);
                    }
                }
            }

            // 5. Additive volumetric flame/ember puffs
            for pf in puffs_ref.iter().filter(|pf| pf.additive) {
                let py0 = pf.y0.max(top);
                let py1 = pf.y1.min(bot);
                if py0 >= py1 { continue; }
                for y in py0..py1 {
                    let local_y = y - top;
                    let dy = (y as f32 + 0.5) - pf.cy;
                    let dy2 = dy * dy;
                    let acc_row = &mut accum[local_y * p.w..(local_y + 1) * p.w];
                    let drow = &depth[y * p.w..(y + 1) * p.w];
                    let mut row_lo = p.w;
                    let mut row_hi = 0usize;
                    for x in pf.x0..pf.x1 {
                        if pf.z > drow[x] + 0.14 { continue; }
                        let dx_p = (x as f32 + 0.5) - pf.cx;
                        let r2 = (dx_p * dx_p + dy2) * pf.inv_r2;
                        if r2 >= 1.0 { continue; }
                        let fall = 1.0 - r2;
                        let e = fall * fall * pf.alpha;
                        if e > 0.0005 {
                            acc_row[x][0] += e * pf.color[0];
                            acc_row[x][1] += e * pf.color[1];
                            acc_row[x][2] += e * pf.color[2];
                            row_lo = row_lo.min(x);
                            row_hi = row_hi.max(x + 1);
                        }
                    }
                    if row_lo < row_hi {
                        dirty[local_y].0 = dirty[local_y].0.min(row_lo);
                        dirty[local_y].1 = dirty[local_y].1.max(row_hi);
                    }
                }
            }

            // 6. Single-pass ACES + sRGB resolve on touched pixels only
            for local_y in 0..band_rows {
                let (d_lo, d_hi) = dirty[local_y];
                if d_lo >= d_hi { continue; }
                let px_row = &mut rows[local_y * p.w..(local_y + 1) * p.w];
                let acc_row = &accum[local_y * p.w..(local_y + 1) * p.w];
                for x in d_lo..d_hi {
                    let a = acc_row[x];
                    if a[0] + a[1] + a[2] <= 0.0001 { continue; }
                    let base = px_row[x].to_array();
                    px_row[x] = Color32::from_rgb(
                        curves.to_display(curves.inverse[base[0] as usize] + a[0]),
                        curves.to_display(curves.inverse[base[1] as usize] + a[1]),
                        curves.to_display(curves.inverse[base[2] as usize] + a[2]),
                    );
                }
            }
        };

        static CORES: OnceLock<usize> = OnceLock::new();
        let max_threads = *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get().min(8)));
        let active_rows = max_y - min_y;
        let threads = if active_rows < 32 || total_work < 24_000 {
            1
        } else {
            total_work.div_ceil(24_000).clamp(1, max_threads).min(active_rows / 8)
        };

        let pixels = &mut self.px[min_y * p.w..max_y * p.w];
        if threads <= 1 {
            process_band(min_y, pixels);
        } else {
            let band = active_rows.div_ceil(threads);
            std::thread::scope(|scope| {
                let mut chunks = pixels.chunks_mut(band * p.w).enumerate();
                let (_, first) = chunks.next().unwrap();
                for (i, part) in chunks {
                    let worker = &process_band;
                    scope.spawn(move || worker(min_y + i * band, part));
                }
                process_band(min_y, first);
            });
        }
    }

    // Kept for existing unit tests calling `surface.haze(...)` directly.
    #[cfg(test)]
    fn haze(&mut self, b: &Beam, len: f32, _end: V, _far_radius: f32, color: [f32; 3], intensity: f32) {
        let p = self.pj;
        let front = b.axis.cross(b.right);
        let far_radius = b.near + b.slope * len;
        let near = square(b.origin, b.right * b.near, front * b.near);
        let far = square(b.origin + b.axis * len, b.right * far_radius, front * far_radius);
        let corners = [near[0], near[1], near[2], near[3], far[0], far[1], far[2], far[3]];
        let bounds = spans_compact(p, &corners, &BOX);
        if bounds.is_empty() { return; }
        let delta = p.eye - b.origin;
        let z0 = delta.dot(b.axis);
        let offset = delta - b.axis * z0;
        let r0 = b.near + b.slope * z0;
        let c = offset.dot(offset) - r0 * r0;
        let curves = Curves::get();
        let core = usize::from(b.core);
        let mask = b.mask();
        let sharp = (1. - b.frost).powi(2);
        let (sin, cos) = b.angle.sin_cos();
        let u_axis = b.right * cos - front * sin;
        let v_axis = front * cos + b.right * sin;
        let gain = intensity.powi(2) * b.haze * if b.core { 1.15 } else { 0.5 };
        let dx = p.right * (1. / p.focal);
        let inv_len = 1. / len;
        for (k, &(lo_u, hi_u)) in bounds.ranges.iter().enumerate() {
            let y = bounds.y0 + k;
            let (lo, hi) = (lo_u as usize, hi_u as usize);
            if lo >= hi { continue; }
            let first = p.ray(lo as f32 + 0.5, y as f32 + 0.5);
            for x in lo..hi {
                let i = y * p.w + x;
                let ray = first + dx * (x - lo) as f32;
                let dz = ray.dot(b.axis);
                let ray2 = ray.dot(ray);
                let side2 = (ray2 - dz * dz).max(0.);
                let a = side2 - (b.slope * dz).powi(2);
                let h = ray.dot(offset) - r0 * b.slope * dz;
                let mut start = 0.1_f32;
                let mut stop = self.depth[i];
                if dz.abs() > 1e-6 {
                    let (near_t, far_t) = (-z0 / dz, (len - z0) / dz);
                    start = start.max(near_t.min(far_t));
                    stop = stop.min(near_t.max(far_t));
                } else if !(0.0..=len).contains(&z0) { continue; }
                if stop <= start { continue; }
                let disc = h * h - a * c;
                if a.abs() < 1e-8 {
                    if h > 0. { stop = stop.min(-c / (2. * h)); }
                    else if h < 0. { start = start.max(-c / (2. * h)); }
                    else if c >= 0. { continue; }
                } else if disc > 0. {
                    let q = -h - disc.sqrt().copysign(h);
                    let (first_r, second_r) = (q / a, c / q);
                    let (r_lo, r_hi) = (first_r.min(second_r), first_r.max(second_r));
                    if a > 0. { start = start.max(r_lo); stop = stop.min(r_hi); }
                    else if start < r_lo { stop = stop.min(r_lo); }
                    else { start = start.max(r_hi); }
                } else if a >= 0. { continue; }
                if stop <= start { continue; }
                let step = stop - start;
                let mid = (start + stop) * 0.5;
                let z = z0 + dz * mid;
                let radius = b.near + b.slope * z;
                let path = (step * ray2.sqrt() / (2. * radius)).min(2.);
                let transverse = ray - b.axis * dz;
                let light = if let Some(mask) = mask {
                    const SAMPLES: usize = 8;
                    let mut sum = 0.;
                    for j in 0..SAMPLES {
                        let t = start + step * (j as f32 + 0.5) / SAMPLES as f32;
                        let z = z0 + dz * t;
                        let world = offset + transverse * t;
                        let radius = b.near + b.slope * z;
                        let scale = 0.5 / radius;
                        let pass = mask.sample_haze(0.5 + world.dot(u_axis) * scale, 0.5 + world.dot(v_axis) * scale);
                        let scatter = if b.frost > 0. {
                            let radial = (1. - world.dot(world) / (radius * radius)).max(0.);
                            (1. - sharp) * radial * radial * 0.65
                        } else { 0. };
                        let fi = ((z * inv_len).clamp(0., 1.) * LUT as f32) as usize;
                        sum += (sharp * pass + scatter) * curves.along_sq[core][fi];
                    }
                    sum / SAMPLES as f32
                } else {
                    let world = offset + transverse * mid;
                    let radius2 = radius * radius;
                    let radial = (1. - (world.dot(world) + side2 * step * step / 12.) / radius2).clamp(0., 1.);
                    let fi = ((z * inv_len).clamp(0., 1.) * LUT as f32) as usize;
                    (sharp * radial + (1. - sharp) * radial * radial * 0.65) * curves.along_sq[core][fi]
                };
                let energy = gain * path * light;
                if energy > 0.0001 { curves.add(&mut self.px[i], color, energy); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Looks,Profile,Program,Show};

    fn fixture(gobo:u8,frost:u8,prism:u8)->Show {
        let mut show=Show::default();show.stage.haze=0.6;
        let mut profile=Profile::new("Moving beam 7R 230 W","Beam","dimmer gobo frost prism prismRotation goboRotation");
        profile.gobos=vec![optics::GoboSlot{from:8,to:255,gobo:"flower".into(),shake:false,image:None}];
        let index=show.profiles.len();show.profiles.push(profile);
        show.patch(index,"Optical test",1,1,1,false).unwrap();
        let f=&mut show.fixtures[0];f.pos=v(0.,6.,0.);f.rot=V::default();
        f.home=Program{gobo,frost,prism,prism_rot:102,..Default::default()};show
    }

    #[test]
    fn haze_shows_an_axial_beam_and_respects_obstructions() {
        let mut show=fixture(0,0,0);
        show.stage.haze=0.;
        let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&Default::default());
        let mut beam=drawing.rays[0].0.clone();
        assert_eq!(beam.haze,0.);
        assert!(drawing.rays[0].3.is_some(), "the surface still receives light without haze");
        let camera=super::super::Camera::default();
        let p=Projection::new(&camera,101,101,&show.stage);
        beam.origin=p.eye+p.fwd*2.;beam.axis=p.fwd;beam.right=p.right;
        beam.color=[255,0,0];beam.haze=0.4;
        let render=|depth|{
            let mut surface=Surface::new(p,false);
            surface.px.fill(Color32::BLACK);
            surface.depth.fill(depth);
            surface.haze(&beam,4.,beam.origin+beam.axis*4.,beam.near+beam.slope*4.,[1.,0.,0.],1.);
            surface.px[50*p.w+50]
        };
        assert!(render(p.far).r()>40);
        assert_eq!(render(1.),Color32::BLACK);
        let near=p.eye+p.fwd*0.09;let far=p.eye+p.fwd*2.;
        let rings=[near,far].map(|center|square(center,p.right*0.01,p.up*0.01));
        let corners=[rings[0],rings[1]].concat();
        let bounds=spans(p,&corners,&BOX);
        assert!(bounds[50].0<=50 && bounds[50].1>50);
        assert!(bounds[0].0>=bounds[0].1);
    }

    #[test]
    fn frost_fills_gobo_shadows_and_softens_the_pool_edge() {
        let ring=Some(optics::mask(optics::gobo_index("ring").unwrap()));
        let curves=Curves::get();
        let sample=|u,frost|pool_light(ring,curves,u,0.,frost);
        assert!(sample(0.38,0.)>0.4 && sample(0.,0.)<0.01);
        assert!(sample(0.,0.5)>0.3 && sample(0.,0.5)<sample(0.,1.));
        assert!(sample(0.38,1.)<sample(0.38,0.) && sample(0.49,1.)<0.001);
        assert_eq!(sample(0.,1.),pool_light(None,curves,0.,0.,1.));
    }

    #[test]
    fn measured_optics_and_nearest_visible_receiver() {
        for (g,f,p,count,span,power) in [(0,0,0,1,0.25814,1.),(66,0,0,1,0.31129,0.85),
            (66,255,0,1,1.32088,0.4675),(66,0,200,3,0.31265,0.85),(66,160,200,3,0.94762,0.61)] {
            let show=fixture(g,f,p);let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&Default::default());
            let d=serde_json::to_value(&drawing).unwrap();let rays=d["rays"].as_array().unwrap();
            assert_eq!(rays.len(),count);
            for r in rays {
                assert!((r[4].as_f64().unwrap()-span).abs()<0.001);
                assert!((r[0]["transmission"].as_f64().unwrap()-power).abs()<0.001);
                assert_eq!(r[3]["y"],1.);
                assert!((r[0]["near"].as_f64().unwrap()-0.054).abs()<1e-5);
            }
        }
        let mut show=fixture(66,0,0);
        let wall=show.add_object(crate::model::OBJECTS.iter().position(|o|o.0=="Wall").unwrap()).unwrap();
        let o=show.stage.objects.iter_mut().find(|o|o.id==wall).unwrap();
        o.pos=v(0.,4.,-2.);o.size=v(5.,5.,0.12);
        show.fixtures[0].home.tilt=-45.;
        let test=|cutaway|{
            let pj=super::super::Projection::new(&super::super::Camera::default(),8,8,&show.stage);
            let mut surface=Surface::new(pj,false);surface.drawing=Some(Default::default());
            super::super::scenery(&mut surface,&show,cutaway);
            super::super::lighting(&mut surface,&show,&Looks::new(),true,0.,&Default::default(),None,None,false);
            serde_json::to_value(surface.drawing.unwrap()).unwrap()["rays"][0].clone()
        };
        assert_eq!(test(false)[3]["z"],1.);
        assert_eq!(test(true)[3]["y"],1.);
    }

    #[test]
    fn custom_prism_layout_keeps_gobo_on_every_ray_without_changing_dmx() {
        let mut show=fixture(66,80,200);
        let dmx=crate::output::frames(&show,&Looks::new(),0.);
        let f=&mut show.fixtures[0];
        f.home.prism_rays=Some(12);
        f.home.prism_spread=Some(18.);
        f.home.prism_angle=Some(27.);
        let old=serde_json::from_str::<Program>(r#"{"prism":200}"#).unwrap();
        assert_eq!((old.prism_rays,old.prism_spread,old.prism_angle),(None,None,None));
        let show:Show=serde_json::from_str(&serde_json::to_string(&show).unwrap()).unwrap();
        assert_eq!(dmx,crate::output::frames(&show,&Looks::new(),0.));

        let f=&show.fixtures[0];
        let phases=optics::Phases::from([(f.id,optics::Phase{prism:2.,gobo:0.7})]);
        let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&phases);
        assert_eq!(drawing.rays.len(),12);
        let open=super::super::client_geometry(&show,&Looks::from([(f.id,Program{prism:0,..f.home})]),0.,&phases);
        assert_eq!(open.rays.len(),1);
        for (i,(beam,end,radius,normal,_,quad)) in drawing.rays.iter().enumerate() {
            let facet=27f32.to_radians()+i as f32*std::f32::consts::TAU/12.;
            let (s,c)=facet.sin_cos();
            assert!((beam.axis-v(-s*18f32.to_radians().sin(),-18f32.to_radians().cos(),-c*18f32.to_radians().sin())).len()<1e-5);
            assert_eq!(normal.unwrap().y,1.);
            assert!((end.y-1.).abs()<1e-5);
            assert_eq!(beam.gobo,optics::gobo_index("flower"));
            assert!((beam.frost-80./255.).abs()<1e-5 && (beam.angle-0.7).abs()<1e-5);
            let front=beam.axis.cross(beam.right);
            let (sin,cos)=beam.angle.sin_cos();
            let uv=gobo_uv(beam.right,front,*end-beam.origin,*radius,sin,cos);
            assert!(uv.0.abs()<1e-5 && uv.1.abs()<1e-5);
            for (&corner,(u,v)) in quad.unwrap().iter().zip([(-0.5,-0.5),(0.5,-0.5),(0.5,0.5),(-0.5,0.5)]) {
                assert!((corner.y-1.).abs()<1e-5);
                let offset=corner-beam.origin;
                let r=beam.near+beam.slope*offset.dot(beam.axis);
                let actual=gobo_uv(beam.right,front,offset,r,sin,cos);
                assert!((actual.0-(u*cos-v*sin)).abs()<1e-5 && (actual.1-(v*cos+u*sin)).abs()<1e-5);
            }
        }
    }

    #[test]
    fn dmx_tilt_and_click_aim_match_the_reference_direction() {
        let mut show=fixture(66,0,0);
        let profile=show.fixtures[0].profile;
        show.profiles[profile].channels.extend(["pan","panFine","tilt","tiltFine"].map(String::from));
        let input=|attr:&str|match attr{"pan"=>Some(146),"tilt"=>Some(176),_=>None};
        let f=&mut show.fixtures[0];
        f.home=show.profiles[profile].look(input,255);
        let axis=v(0.47564973,-0.63435507,0.60938573);
        assert!((crate::model::direction(f,f.home)-axis).len()<1e-5);
        let (pan,tilt)=crate::model::aim(f.pos,f.pos+axis*5.,f.rot,540.,270.,f.home.pan,f.home.tilt);
        assert!((pan-f.home.pan).abs()<1e-4 && (tilt-f.home.tilt).abs()<1e-4);
        let frames=crate::output::frames(&show,&Looks::new(),0.);
        assert_eq!(&frames[&1][6..10],&[146,0,176,0]);
    }

    #[test]
    fn wheel_phase_matches_stop_reverse_blackout_and_resume() {
        let show=fixture(66,0,200);let f=&show.fixtures[0];let pf=&show.profiles[f.profile];
        let mut phase=optics::Phase::default();
        for (dt,gr,pr,speed,lit,g,p) in [(0.,255,200,255,true,0.,0.),
            (0.05,255,200,255,true,0.157080,0.235619),(0.05,0,0,0,true,0.157080,0.235619),
            (0.05,0,200,255,false,0.157080,0.235619),(0.75,10,200,100,true,-0.134816,0.420419)] {
            let o=optics::optics(pf,&Program{gobo_rot:gr,prism:pr,prism_rot:speed,..f.home});
            phase.advance(o,dt,lit);
            assert!((phase.gobo.sin()-f32::sin(g)).abs()<1e-5 && (phase.prism-p).abs()<1e-5);
        }
    }

    #[test]
    #[ignore="writes isolated optical passes for paired reference review"]
    fn capture_optical_passes() {
        let dir=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/optics-review");
        std::fs::create_dir_all(&dir).unwrap();
        for (label,g,f,p) in [("open",0,0,0),("flower",66,0,0),("frost",66,255,0),
            ("prism",66,0,200),("combined",66,160,200),("prism-12",66,24,200)] {
            let mut show=fixture(g,f,p);
            if label=="prism-12"{
                let home=&mut show.fixtures[0].home;
                home.prism_rays=Some(12);home.prism_spread=Some(19.);home.prism_angle=Some(15.);
            }
            let lamp=&show.fixtures[0];
            let o=optics::optics(&show.profiles[lamp.profile],&lamp.home);let mut phase=optics::Phase::default();
            for _ in 0..10 {phase.advance(o,0.025,true);}
            let phases=optics::Phases::from([(lamp.id,phase)]);
            let d=super::super::client_geometry(&show,&Looks::new(),0.25,&phases);
            let mut evidence=Vec::new();
            for (view,eye,target) in [("side",v(-3.4,4.,7.),v(0.,3.2,0.)),("top",v(0.,8.,0.02),v(0.,1.,0.))] {
                let mut camera=super::super::Camera::default(); camera.target=target;camera.eye_at(eye);
                let pj=Projection::new(&camera,480,360,&show.stage);
                let mut surface=Surface::new(pj,false);
                surface.px.fill(Color32::BLACK);
                for y in 0..pj.h {let ray=pj.ray(0.5,y as f32+0.5);let depth=(1.-pj.eye.y)/ray.y;
                    surface.depth[y*pj.w..(y+1)*pj.w].fill(if depth>0.1{depth}else{pj.far});}
                for (beam,end,radius,normal,span,_) in &d.rays {
                    if view=="side" {evidence.push(serde_json::json!({"origin":beam.origin,"axis":beam.axis,
                        "end":end,"radius":radius,"normal":normal,"span":span,"transmission":beam.transmission}));}
                    surface.light(beam,&show.stage);
                }
                crate::desk::save_image(&dir.join(format!("cue-{label}-{view}.png")),
                    &super::super::ColorImage{size:[480,360],pixels:surface.px}).unwrap();
            }
            std::fs::write(dir.join(format!("cue-{label}.json")),serde_json::to_vec(&evidence).unwrap()).unwrap();
        }
    }
}
