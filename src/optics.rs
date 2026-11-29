//! Beam optics: gobo shapes, gobo wheels, prism and beam spread rules .
use crate::model::{Profile, Program};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

/// Gobo ids in wheel order, with the names shown in the programmer.
pub const GOBOS: [(&str, &str); 14] = [
    ("open", "Open"), ("dots", "Dots"), ("ring", "Ring"), ("star", "Star"), ("triangle", "Triangle"),
    ("cross", "Cross"), ("lines", "Bars"), ("sun", "Sun rays"), ("flower", "Flower"), ("spiral", "Spiral"),
    ("squares", "Squares"), ("breakup", "Leaves"), ("galaxy", "Galaxy"), ("heart", "Heart"),
];
/// Order used for a gobo channel that has no wheel description: values from 8 in slots of 16.
const GENERIC_ORDER: [&str; 15] = ["dots", "star", "triangle", "flower", "spiral", "breakup", "lines", "ring", "sun", "cross", "squares", "galaxy", "heart", "dots", "star"];
/// Mini-spot wheel and the full 13-gobo beam wheel of the built-in models.
const SPOT_WHEEL: [&str; 7] = ["dots", "star", "triangle", "flower", "spiral", "breakup", "lines"];
const BEAM_WHEEL: [&str; 13] = ["dots", "ring", "star", "triangle", "cross", "lines", "sun", "flower", "spiral", "squares", "breakup", "galaxy", "heart"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoboSlot {
    pub from:u8, pub to:u8, pub gobo:String, #[serde(default)] pub shake:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] pub image:Option<Arc<GoboImage>>,
}

#[derive(Serialize,Deserialize,Debug)]
#[serde(transparent)]
pub struct GoboImage {
    uri:String,
    #[serde(skip)] mask:OnceLock<Option<Mask>>,
    #[serde(skip)] key:OnceLock<u64>,
}
impl PartialEq for GoboImage {fn eq(&self,other:&Self)->bool {self.uri==other.uri}}
impl GoboImage {
    pub fn key(&self)->u64 {
        use std::hash::{Hash,Hasher,DefaultHasher};
        *self.key.get_or_init(||{let mut h=DefaultHasher::new();self.uri.hash(&mut h);h.finish()})
    }
    pub fn mask(&self)->Option<&Mask> {
        self.mask.get_or_init(||{
            let rgba=crate::legacy::embedded_image(&self.uri).ok()?.resize_exact(N as u32,N as u32,image::imageops::FilterType::Triangle).into_rgba8();
            let disk=image::GrayImage::from_fn(N as u32,N as u32,|x,y|{
                let [r,g,b,a]=rgba.get_pixel(x,y).0;
                let light=(0.2126*r as f32+0.7152*g as f32+0.0722*b as f32)*a as f32/255.;
                image::Luma([light.round() as u8])
            });
            let mut blurred=image::imageops::blur(&disk,1.5);
            for (x,y,p) in blurred.enumerate_pixels_mut() {
                let u=(x as f32+0.5)/N as f32-0.5;let v=(y as f32+0.5)/N as f32-0.5;
                if u*u+v*v>0.49*0.49 {p.0[0]=0;}
            }
            Some(Mask::from_disk(blurred))
        }).as_ref()
    }
}
pub fn slot_image(profile:&Profile,value:u8)->Option<&Arc<GoboImage>> {
    profile.gobos.iter().find(|s|(s.from..=s.to).contains(&value)).and_then(|s|s.image.as_ref())
}

pub fn gobo_index(id: &str) -> Option<usize> { GOBOS.iter().position(|(g, _)| *g == id) }

/// A wheel: open, each gobo, each gobo shaking, then scrolling through all of them.
pub fn wheel(gobos: &[&str], step: u16) -> Vec<GoboSlot> {
    let mut out = vec![(0u16, step - 1, "open".to_string(), false)];
    for (i, g) in gobos.iter().enumerate() { out.push(((i as u16 + 1) * step, (i as u16 + 2) * step - 1, g.to_string(), false)); }
    let mut at = (gobos.len() as u16 + 1) * step;
    for g in gobos { out.push((at, at + step - 1, g.to_string(), true)); at += step; }
    if at < 256 { out.push((at, 255, "scroll".into(), false)); } else if let Some(last) = out.last_mut() { last.1 = 255; }
    out.into_iter().filter(|s| s.0 <= 255).map(|(f, t, gobo, shake)| GoboSlot { from: f as u8, to: t.min(255) as u8, gobo, shake, image:None }).collect()
}

/// What a fixture's optics do right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Optics {
    /// Index into GOBOS (never "open"), or None for an open beam.
    pub gobo: Option<usize>,
    pub shake: bool,
    pub gobo_spin: f32,
    pub prism: bool,
    pub prism_rays: u8,
    pub prism_spread: f32,
    pub prism_angle: Option<f32>,
    pub prism_spin: f32,
    pub frost: f32,
    pub zoom: Option<f32>,
}
impl Optics {
    pub fn angle(&self, phase: Phase, time: f32) -> f32 {
        phase.gobo + if self.shake { (time * 14.).sin() * 0.35 } else { 0. }
    }
    /// The gobo shown now, resolving the scrolling slot (1.5 gobos per second).
    pub fn shape(&self, time: f32) -> Option<usize> { self.gobo.map(|g| if g == usize::MAX { 1 + (time * 1.5).floor() as usize % (GOBOS.len() - 1) } else { g }) }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Phase { pub gobo: f32, pub prism: f32 }
pub type Phases = std::collections::BTreeMap<u32, Phase>;
impl Phase {
    pub fn advance(&mut self, o: Optics, dt: f32, lit: bool) {
        let step = dt.clamp(0., 0.1) * PI;
        self.gobo = (self.gobo + o.gobo_spin * step).rem_euclid(TAU);
        if o.prism && lit { self.prism = o.prism_angle.unwrap_or_else(||(self.prism + o.prism_spin * step).rem_euclid(TAU)); }
    }
}

pub fn optics(profile: &Profile, p: &Program) -> Optics {
    let has = |a: &str| profile.channels.iter().any(|c| c == a);
    let mut gobo = None; let mut shake = false;
    if has("gobo") {
        let v = p.gobo;
        if !profile.gobos.is_empty() {
            if let Some(slot) = profile.gobos.iter().find(|s| (s.from..=s.to).contains(&v)) {
                if slot.gobo == "scroll" { gobo = Some(usize::MAX); }
                else if slot.gobo != "open" { gobo = gobo_index(&slot.gobo).or(Some(1)); shake = slot.shake; }
            }
        } else if v > 7 {
            gobo = gobo_index(GENERIC_ORDER[((v as usize - 8) / 16).min(GENERIC_ORDER.len() - 1)]);
        }
    }
    let prism = has("prism") && if profile.prism_on.is_empty() { p.prism > 20 } else { profile.prism_on.iter().any(|r| (r[0]..=r[1]).contains(&p.prism)) };
    let prism_angle=p.prism_angle.filter(|v|v.is_finite()).map(|v|v.rem_euclid(360.).to_radians());
    let prism_spin = if prism_angle.is_some() { 0. } else if !has("prismRotation") || p.prism_rot < 10 { if prism { 0.15 } else { 0. } } else { p.prism_rot as f32 / 255. * 1.5 };
    let gobo_spin = if !has("goboRotation") || p.gobo_rot < 10 { 0. } else { (p.gobo_rot as f32 - 128.) / 127. };
    Optics { gobo, shake, gobo_spin, prism, prism_spin, prism_angle,
        prism_rays:p.prism_rays.unwrap_or(3).clamp(2,16),
        prism_spread:p.prism_spread.filter(|v|v.is_finite()).map_or_else(||prism_tilt(kind(profile)),|v|v.clamp(0.5,30.).to_radians()),
        frost: if has("frost") { p.frost as f32 / 255. } else { 0. }, zoom: has("zoom").then_some(p.zoom) }
}

/// Beam kind used by the renderer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Par, ParCan, Moving, Beam }
pub fn kind(profile: &Profile) -> Kind {
    match profile.kind.as_str() { "Beam" => Kind::Beam, "Moving head" => Kind::Moving, "Spot" => Kind::ParCan, _ => Kind::Par }
}
/// Full cone angle in radians: the type's default without a zoom channel, then widened by frost.
pub fn spread(k: Kind, o: &Optics) -> f32 {
    let beam = k == Kind::Beam;
    let deg = match o.zoom { None => match k { Kind::Par => 25., Kind::ParCan => 30., Kind::Moving => 14., Kind::Beam => 2.5 }, Some(z) => if beam { 1.5 + z * 10.5 } else { 8. + z * 32. } };
    deg * (1. + o.frost * if beam { 5. } else { 1.5 }) * PI / 180.
}
/// Default prism tilt away from the axis.
fn prism_tilt(k: Kind) -> f32 { (if k == Kind::Beam { 5. } else { 9f32 }).to_radians() }
/// Beam brightness after frost and gobo losses.
pub fn transmission(o: &Optics) -> f32 { (1. - o.frost * 0.45) * if o.gobo.is_some() { 0.85 } else { 1. } }

const N: usize = 256;
const MIP_N: usize = 64;
#[derive(Debug)]
pub struct Mask {
    pub pixels: Vec<u8>,
    linear: Vec<f32>,
    mip64: Vec<f32>,
}
impl Mask {
    fn new(g: usize) -> Self {
        let shape = Shape::new(g);
        let disk = image::GrayImage::from_fn(N as u32, N as u32, |x,y| {
            let (u,v) = ((x as f32+0.5)/N as f32, (y as f32+0.5)/N as f32);
            image::Luma([if (u-0.5).hypot(v-0.5)<=0.49 && shape.inside(u,v) {255} else {0}])
        });
        Self::from_disk(image::imageops::blur(&disk,2.))
    }
    fn from_disk(disk:image::GrayImage)->Self {
        let mut pixels = disk.into_raw();
        let mut linear = Vec::with_capacity(N * N);
        for (i,p) in pixels.iter_mut().enumerate() {
            let x = ((i % N) as f32+0.5)*2./N as f32-1.;
            let y = ((i / N) as f32+0.5)*2./N as f32-1.;
            let r = x.hypot(y);
            let vignette = if r<0.75 {1.-r*(68./255./0.75)} else {(1.-r).max(0.)*(187./255./0.25)};
            *p = (*p as f32 * vignette).round() as u8;
            let s = *p as f32 / 255.;
            linear.push(if s < 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) });
        }
        let mut mip64 = vec![0.0f32; MIP_N * MIP_N];
        for my in 0..MIP_N {
            for mx in 0..MIP_N {
                let mut sum = 0.0;
                let base_y = my * 4;
                let base_x = mx * 4;
                for dy in 0..4 {
                    let row = (base_y + dy) * N + base_x;
                    sum += linear[row] + linear[row + 1] + linear[row + 2] + linear[row + 3];
                }
                mip64[my * MIP_N + mx] = sum * (1.0 / 16.0);
            }
        }
        Self { pixels, linear, mip64 }
    }
    pub fn sample(&self, u:f32, v:f32)->f32 {
        if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {return 0.}
        let x=(u*N as f32-0.5).clamp(0.,(N-1) as f32); let y=(v*N as f32-0.5).clamp(0.,(N-1) as f32);
        let (i,j)=(x as usize,y as usize); let (dx,dy)=(x-i as f32,y-j as f32);
        let row=|j:usize| {let p=j*N+i; self.pixels[p] as f32*(1.-dx)+self.pixels[j*N+(i+1).min(N-1)] as f32*dx};
        (row(j)*(1.-dy)+row((j+1).min(N-1))*dy)/255.
    }
    #[inline]
    pub fn sample_linear(&self, u: f32, v: f32) -> f32 {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { return 0.0; }
        let x = (u * N as f32 - 0.5).clamp(0.0, (N - 1) as f32);
        let y = (v * N as f32 - 0.5).clamp(0.0, (N - 1) as f32);
        let (i, j) = (x as usize, y as usize);
        let (dx, dy) = (x - i as f32, y - j as f32);
        let i1 = (i + 1).min(N - 1);
        let j1 = (j + 1).min(N - 1);
        let r0 = self.linear[j * N + i] * (1.0 - dx) + self.linear[j * N + i1] * dx;
        let r1 = self.linear[j1 * N + i] * (1.0 - dx) + self.linear[j1 * N + i1] * dx;
        r0 * (1.0 - dy) + r1 * dy
    }
    #[inline]
    pub fn sample_haze(&self, u: f32, v: f32) -> f32 {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { return 0.0; }
        let x = (u * MIP_N as f32 - 0.5).clamp(0.0, (MIP_N - 1) as f32);
        let y = (v * MIP_N as f32 - 0.5).clamp(0.0, (MIP_N - 1) as f32);
        let (i, j) = (x as usize, y as usize);
        let (dx, dy) = (x - i as f32, y - j as f32);
        let i1 = (i + 1).min(MIP_N - 1);
        let j1 = (j + 1).min(MIP_N - 1);
        let r0 = self.mip64[j * MIP_N + i] * (1.0 - dx) + self.mip64[j * MIP_N + i1] * dx;
        let r1 = self.mip64[j1 * MIP_N + i] * (1.0 - dx) + self.mip64[j1 * MIP_N + i1] * dx;
        r0 * (1.0 - dy) + r1 * dy
    }
}
pub fn mask(g:usize)->&'static Mask {
    static MASKS: [OnceLock<Mask>;14] = [const {OnceLock::new()};14];
    let g=g.min(MASKS.len()-1);
    MASKS[g].get_or_init(||Mask::new(g))
}
pub fn preview(g: usize, size: usize) -> Vec<f32> {
    let shape = Shape::new(g);
    (0..size*size).map(|i| {
        let mut hits = 0;
        for (dx, dy) in [(0.25,0.25),(0.75,0.25),(0.25,0.75),(0.75,0.75)] {
            let u=((i%size) as f32+dx)/size as f32;
            let v=((i/size) as f32+dy)/size as f32;
            hits += ((u-0.5).hypot(v-0.5)<=0.49 && shape.inside(u,v)) as u8;
        }
        hits as f32/4.
    }).collect()
}

enum Part { Circle(f32, f32, f32), Ellipse(f32, f32, f32, f32, f32), Poly(Vec<(f32, f32)>), Rect(f32, f32, f32, f32), Ring(f32, f32) }
struct Shape(Vec<Part>);
fn seeded(seed: u64) -> impl FnMut() -> f32 { let mut m = seed; move || { m = m * 16807 % 2147483647; (m - 1) as f32 / 2147483646. } }
fn bezier(out: &mut Vec<(f32, f32)>, p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p3: (f32, f32)) {
    for i in 1..=24 { let t = i as f32 / 24.; let s = 1. - t;
        out.push((s * s * s * p0.0 + 3. * s * s * t * c1.0 + 3. * s * t * t * c2.0 + t * t * t * p3.0, s * s * s * p0.1 + 3. * s * s * t * c1.1 + 3. * s * t * t * c2.1 + t * t * t * p3.1)); }
}
impl Shape {
    fn new(g: usize) -> Self {
        use Part::*;
        let ring = |r: f32, a: f32, c: (f32, f32)| (c.0 + a.cos() * r, c.1 + a.sin() * r);
        Shape(match GOBOS[g].0 {
            "open" => vec![Circle(0.5, 0.5, 0.48)],
            "dots" => { let mut v = vec![Circle(0.5, 0.5, 0.09)]; for i in 0..6 { let (x, y) = ring(0.3, i as f32 * TAU / 6., (0.5, 0.5)); v.push(Circle(x, y, 0.09)); } v }
            "ring" => vec![Ring(0.3, 0.45)],
            "star" => vec![Poly((0..10).map(|i| ring(if i % 2 == 1 { 0.19 } else { 0.46 }, -PI / 2. + i as f32 * TAU / 10., (0.5, 0.5))).collect())],
            "triangle" => vec![Poly((0..3).map(|i| ring(0.45, -PI / 2. + i as f32 * TAU / 3., (0.5, 0.53))).collect())],
            "cross" => vec![Rect(0.4, 0.06, 0.2, 0.88), Rect(0.06, 0.4, 0.88, 0.2)],
            "lines" => (0..5).map(|i| Rect(0.12 + i as f32 * 0.165, 0.08, 0.09, 0.84)).collect(),
            "sun" => { let mut v: Vec<Part> = (0..12).map(|i| { let e = i as f32 * TAU / 12.; let (a, b) = (e - TAU / 40., e + TAU / 40.);
                    Poly(vec![ring(0.12, a, (0.5, 0.5)), ring(0.47, a, (0.5, 0.5)), ring(0.47, b, (0.5, 0.5)), ring(0.12, b, (0.5, 0.5))]) }).collect();
                v.push(Circle(0.5, 0.5, 0.07)); v }
            "flower" => (0..8).map(|i| { let e = i as f32 * TAU / 8.; let (x, y) = ring(0.26, e, (0.5, 0.5)); Ellipse(x, y, 0.19, 0.075, e) }).collect(),
            "spiral" => { let mut v = vec![]; for arm in 0..3 { let mut e = 0f32; while e < 1. { let t = arm as f32 * TAU / 3. + e * TAU * 0.9; let (x, y) = ring(e * 0.42, t, (0.5, 0.5)); v.push(Circle(x, y, 0.02 + e * 0.045)); e += 0.02; } } v }
            "squares" => [(0.18, 0.18), (0.54, 0.18), (0.18, 0.54), (0.54, 0.54)].iter().map(|&(x, y)| Rect(x, y, 0.28, 0.28)).collect(),
            "breakup" => { let mut r = seeded(7); (0..26).map(|_| { let o = r() * TAU; let j = r().sqrt() * 0.4; let (x, y) = ring(j, o, (0.5, 0.5)); let rx = 0.035 + r() * 0.05; let ry = 0.02 + r() * 0.03; Ellipse(x, y, rx, ry, r() * PI) }).collect() }
            "galaxy" => { let mut r = seeded(31); (0..70).map(|_| { let o = r() * TAU; let j = r().sqrt() * 0.45; let (x, y) = ring(j, o, (0.5, 0.5)); Circle(x, y, 0.008 + r() * 0.022) }).collect() }
            _ => { let mut p = vec![(0.5, 0.86)]; bezier(&mut p, (0.5, 0.86), (0.08, 0.58), (0.1, 0.18), (0.5, 0.32)); bezier(&mut p, (0.5, 0.32), (0.9, 0.18), (0.92, 0.58), (0.5, 0.86)); vec![Poly(p)] }
        })
    }
    fn inside(&self, x: f32, y: f32) -> bool {
        self.0.iter().any(|p| match p {
            Part::Circle(cx, cy, r) => (x - cx).hypot(y - cy) <= *r,
            Part::Ring(a, b) => { let d = (x - 0.5).hypot(y - 0.5); d >= *a && d <= *b }
            Part::Rect(rx, ry, w, h) => x >= *rx && x <= rx + w && y >= *ry && y <= ry + h,
            Part::Ellipse(cx, cy, a, b, rot) => { let (s, c) = rot.sin_cos(); let (dx, dy) = (x - cx, y - cy); let (u, v) = (dx * c + dy * s, -dx * s + dy * c); (u / a).powi(2) + (v / b).powi(2) <= 1. }
            Part::Poly(pts) => { let mut inside = false; let mut j = pts.len() - 1;
                for i in 0..pts.len() { let (xi, yi) = pts[i]; let (xj, yj) = pts[j];
                    if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi { inside = !inside; } j = i; }
                inside }
        })
    }
}

// ---- Built-in fixture models (basic and generic groups of the original's template list). ----
const SIX: [&str; 8] = ["#ffffff", "#ff0000", "#ff8a00", "#ffe600", "#00d23c", "#0050ff", "#00d8ff", "#ff00c8"];
const FOURTEEN: [&str; 14] = ["#ffffff", "#ff0000", "#ff7a00", "#ffd400", "#7dff00", "#00c853", "#00e5ff", "#0066ff", "#2a00ff", "#a000ff", "#ff00d0", "#ff4d6d", "#ffc28a", "#b0e0ff"];
fn colors(list: &[&str], step: u16) -> Value {
    json!({"attr":"colorWheel","colors":list.iter().enumerate().map(|(i,c)|json!({"from":i as u16*step,"to":if i==list.len()-1{255}else{i as u16*step+step-1},"color":c})).collect::<Vec<_>>()})
}
fn gobo_channel(list: &[&str]) -> Value { json!({"attr":"gobo","gobos":wheel(list,8)}) }
fn prism_channel() -> Value { json!({"attr":"prism","ranges":[{"from":0,"to":127,"kind":"off"},{"from":128,"to":255,"kind":"on"}]}) }
fn other(label: &str) -> Value { json!({"attr":"other","label":label}) }
fn a(attr: &str) -> Value { json!(attr) }

/// (group, model) for the patch dialog, built into Cueframe profiles.
pub fn templates() -> Vec<(&'static str, Profile)> {
    let basic = |name: &str, ch: &str| json!({"name":name,"channels":ch.split_whitespace().collect::<Vec<_>>()});
    let mut list: Vec<(&str, Value)> = vec![
        ("Basic", basic("Dimmer (1 channel)", "dimmer")),
        ("Basic", basic("LED PAR RGB (3 channels)", "red green blue")),
        ("Basic", basic("LED PAR dimmer + RGB (4 channels)", "dimmer red green blue")),
        ("Basic", basic("LED PAR RGBW (4 channels)", "red green blue white")),
        ("Basic", basic("LED PAR dimmer + RGBW + strobe (6 channels)", "dimmer red green blue white strobe")),
        ("Basic", basic("LED PAR RGBWA+UV (6 channels)", "red green blue white amber uv")),
        ("Basic", json!({"name":"Moving wash RGBW (11 channels)","visual":"moving","channels":["pan","panFine","tilt","tiltFine","ptSpeed","dimmer","strobe","red","green","blue","white"]})),
    ];
    let g = |name: &str, visual: Option<&str>, ch: Vec<Value>| { let mut v = json!({"name":name,"channels":ch}); if let Some(k) = visual { v["visual"] = json!(k); } v };
    let generic: Vec<Value> = vec![
        g("LED PAR 54×3 W / 18×12 W RGBW (8 channels)", None, vec![a("dimmer"), a("red"), a("green"), a("blue"), a("white"), a("strobe"), other("Programs"), other("Program speed")]),
        g("PAR 18 LED RGBW 120 W (7 channels)", None, vec![a("dimmer"), a("red"), a("green"), a("blue"), a("white"), a("strobe"), other("Programs / sound")]),
        g("PAR 18 LED RGBW 120 W (4 channels)", None, vec![a("red"), a("green"), a("blue"), a("white")]),
        g("LED PAR RGB 36×3 W / 54×3 W (7 channels)", None, vec![a("dimmer"), a("red"), a("green"), a("blue"), a("strobe"), other("Programs"), other("Program speed")]),
        g("LED PAR 18× RGBWA+UV (10 channels)", None, vec![a("dimmer"), a("red"), a("green"), a("blue"), a("white"), a("amber"), a("uv"), a("strobe"), other("Programs"), other("Program speed")]),
        g("Mini moving spot 30–60 W (9 channels)", Some("moving"), vec![a("pan"), a("tilt"), colors(&SIX, 10), gobo_channel(&SPOT_WHEEL), a("strobe"), a("dimmer"), a("ptSpeed"), other("Auto"), other("Reset")]),
        g("Mini moving spot 30–60 W (11 channels)", Some("moving"), vec![a("pan"), a("panFine"), a("tilt"), a("tiltFine"), colors(&SIX, 10), gobo_channel(&SPOT_WHEEL), a("strobe"), a("dimmer"), a("ptSpeed"), other("Auto"), other("Reset")]),
        g("Moving beam 7R 230 W (16 channels)", Some("beam"), vec![colors(&FOURTEEN, 8), a("strobe"), a("dimmer"), gobo_channel(&BEAM_WHEEL), prism_channel(), a("prismRotation"), a("frost"), a("focus"), a("pan"), a("panFine"), a("tilt"), a("tiltFine"), a("ptSpeed"), other("Reset / functions"), other("Lamp"), other("Macros")]),
        g("Moving beam 9R 260 W (16 channels)", Some("beam"), vec![colors(&FOURTEEN, 8), a("strobe"), a("dimmer"), gobo_channel(&BEAM_WHEEL), prism_channel(), a("prismRotation"), a("frost"), a("focus"), a("pan"), a("panFine"), a("tilt"), a("tiltFine"), a("ptSpeed"), other("Reset / functions"), other("Lamp"), other("Macros")]),
        g("Moving beam LED 100–150 W (14 channels)", Some("beam"), vec![a("pan"), a("panFine"), a("tilt"), a("tiltFine"), a("ptSpeed"), a("dimmer"), a("strobe"), colors(&FOURTEEN, 8), gobo_channel(&BEAM_WHEEL[..10]), prism_channel(), a("prismRotation"), a("focus"), other("Auto"), other("Reset")]),
        g("Moving wash 7×10 W RGBW (9 channels)", Some("moving"), vec![a("pan"), a("tilt"), a("ptSpeed"), a("dimmer"), a("strobe"), a("red"), a("green"), a("blue"), a("white")]),
        g("Moving wash 7×12 W RGBW (14 channels)", Some("moving"), vec![a("pan"), a("panFine"), a("tilt"), a("tiltFine"), a("ptSpeed"), a("dimmer"), a("strobe"), a("red"), a("green"), a("blue"), a("white"), other("Color macros"), other("Auto"), other("Reset")]),
        g("LED strobe (2 channels)", None, vec![a("dimmer"), a("strobe")]),
        g("Moving spot with gobo and prism rotation (18 channels)", Some("moving"), vec![a("pan"), a("panFine"), a("tilt"), a("tiltFine"), a("ptSpeed"), a("dimmer"), a("strobe"), colors(&FOURTEEN, 8), gobo_channel(&BEAM_WHEEL), a("goboRotation"), prism_channel(), a("prismRotation"), a("zoom"), a("focus"), a("frost"), other("Auto"), other("Reset"), other("Lamp")]),
    ];
    list.extend(generic.into_iter().map(|v| ("Generic", v)));
    // Other built-in groups: own equipment, bars, floors, blinders.
    let bundled: std::collections::BTreeMap<String, Value> = serde_json::from_str(include_str!("builtin_modes.json")).unwrap_or_default();
    for (id, v) in &bundled {
        let group = if id.starts_with("own-") { "My equipment" } else if ["g-bar", "g-tube", "g-brute", "g-blinder", "g-floor"].iter().any(|p| id.starts_with(p)) { "Lasers, LED bars and blinders" } else { continue };
        list.push((group, v.clone()));
    }
    let fx = |name: &str, visual: &str, ch: Vec<Value>| json!({"name":name,"visual":visual,"channels":ch});
    let labelled = |attr: &str, label: &str, home: u8| json!({"attr":attr,"label":label,"default":home});
    list.push(("Lasers, LED bars and blinders", fx("RGB animation laser (9 channels)", "laser", vec![
        labelled("laserMode", "Mode (0–49 off · 50–99 auto · 100–149 sound · 150–255 DMX)", 0), other("Pattern"), labelled("other", "Size", 128),
        other("Rotation"), labelled("other", "X axis", 128), labelled("other", "Y axis", 128), labelled("other", "Speed", 128), other("Colour"), a("strobe")])));
    let effects = [
        fx("DMX fog machine (1 channel)", "fog", vec![labelled("output", "Fog output", 0)]),
        fx("Hazer / fine mist (2 channels)", "hazer", vec![labelled("output", "Haze output", 0), labelled("other", "Fan", 128)]),
        fx("DMX confetti launcher (1 channel)", "confetti", vec![labelled("output", "Fire", 0)]),
        fx("CO2 jet (1 channel)", "co2", vec![labelled("output", "Fire", 0)]),
        fx("Cold spark machine 600–750 W (2 channels)", "spark", vec![labelled("output", "Spark height", 0), labelled("other", "Preheat", 255)]),
        fx("DMX flame machine (1 channel)", "flame", vec![labelled("output", "Fire", 0)]),
        fx("DMX flame machine with safety (2 channels)", "flame", vec![labelled("arm", "Safety (arm)", 0), labelled("output", "Fire", 0)]),
    ];
    list.extend(effects.into_iter().map(|v| ("Special effects", v)));
    list.into_iter().filter_map(|(group, v)| crate::catalog::read_profile(&v).map(|p| (group, p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheels_match_original_layout() {
        let w = wheel(&BEAM_WHEEL, 8);
        assert_eq!((w[0].from, w[0].to, w[0].gobo.as_str()), (0, 7, "open"));
        assert_eq!((w[1].from, w[1].gobo.as_str()), (8, "dots"));
        assert!(w[14].shake && w[14].from == 112);
        assert_eq!((w.last().unwrap().from, w.last().unwrap().gobo.as_str()), (216, "scroll"));
    }
    #[test]
    fn gobo_masks_have_light_and_shadow() {
        for g in 0..GOBOS.len() { let p = preview(g, 32); let lit = p.iter().sum::<f32>() / p.len() as f32; assert!(lit > 0.02 && lit < 0.8, "{} {lit}", GOBOS[g].0); }
    }
    #[test]
    fn templates_resolve_optics() {
        let t = templates();
        let (_, beam) = t.iter().find(|(_, p)| p.name.starts_with("Moving beam 7R")).unwrap();
        assert_eq!(beam.kind, "Beam");
        let p = Program { gobo: 8 * 8 + 2, prism: 200, prism_rot: 0, ..Default::default() };
        let o = optics(beam, &p);
        assert_eq!(o.gobo, gobo_index("flower")); assert!(o.prism); assert!((o.prism_spin - 0.15).abs() < 1e-6);
        assert!((spread(Kind::Beam, &Optics { zoom: None, frost: 0., ..o }).to_degrees() - 2.5).abs() < 1e-4);
    }
}
