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
    #[allow(dead_code)]
    pub fn from_uri(uri: String) -> Self {
        Self {
            uri,
            mask: OnceLock::new(),
            key: OnceLock::new(),
        }
    }
    #[allow(dead_code)]
    pub fn from_png_bytes(bytes: &[u8]) -> Self {
        const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut uri = String::with_capacity(22 + bytes.len().div_ceil(3) * 4);
        uri.push_str("data:image/png;base64,");
        let mut i = 0;
        while i + 3 <= bytes.len() {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
            uri.push(TBL[((n >> 18) & 63) as usize] as char);
            uri.push(TBL[((n >> 12) & 63) as usize] as char);
            uri.push(TBL[((n >> 6) & 63) as usize] as char);
            uri.push(TBL[(n & 63) as usize] as char);
            i += 3;
        }
        match bytes.len() - i {
            1 => {
                let n = (bytes[i] as u32) << 16;
                uri.push(TBL[((n >> 18) & 63) as usize] as char);
                uri.push(TBL[((n >> 12) & 63) as usize] as char);
                uri.push('=');
                uri.push('=');
            }
            2 => {
                let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
                uri.push(TBL[((n >> 18) & 63) as usize] as char);
                uri.push(TBL[((n >> 12) & 63) as usize] as char);
                uri.push(TBL[((n >> 6) & 63) as usize] as char);
                uri.push('=');
            }
            _ => {}
        }
        Self::from_uri(uri)
    }
    #[allow(dead_code)]
    pub fn uri(&self) -> &str {
        &self.uri
    }
    #[allow(dead_code)]
    pub fn png_bytes(&self) -> Option<Vec<u8>> {
        if let Some(b64) = self.uri.strip_prefix("data:image/png;base64,") {
            if b64.len() <= 5_600_000 {
                let mut bytes = Vec::with_capacity(b64.len() / 4 * 3);
                let mut bits = 0u8;
                let mut acc = 0u32;
                let mut valid = true;
                for b in b64.bytes() {
                    let n = match b {
                        b'A'..=b'Z' => b - b'A',
                        b'a'..=b'z' => 26 + b - b'a',
                        b'0'..=b'9' => 52 + b - b'0',
                        b'+' => 62,
                        b'/' => 63,
                        b'=' => break,
                        b if b.is_ascii_whitespace() => continue,
                        _ => {
                            valid = false;
                            break;
                        }
                    };
                    acc = (acc << 6) | (n as u32);
                    bits += 6;
                    if bits >= 8 {
                        bits -= 8;
                        bytes.push((acc >> bits) as u8);
                    }
                }
                if valid && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Some(bytes);
                }
            }
        }
        let rgba = crate::legacy::embedded_image(&self.uri).ok()?.into_rgba8();
        let mut out = Vec::new();
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8)
            .ok()?;
        Some(out)
    }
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
    pub iris: f32,
    pub focus: f32,
    pub cto: f32,
    pub beam_deg: f32,
    pub field_deg: f32,
    pub lumens: f32,
    pub color_split: f32,
    pub color_secondary: Option<[u8; 3]>,
    pub shutter_blades: [f32; 4],
    pub shutter_rot: f32,
}
impl Optics {
    pub fn angle(&self, phase: Phase, time: f32) -> f32 {
        phase.gobo + if self.shake { (time * 14.).sin() * 0.35 } else { 0. }
    }
    /// The gobo shown now, resolving the scrolling slot (1.5 gobos per second).
    pub fn shape(&self, time: f32) -> Option<usize> { self.gobo.map(|g| if g == usize::MAX { 1 + (time * 1.5).floor() as usize % (GOBOS.len() - 1) } else { g }) }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Phase { pub gobo: f32, pub prism: f32, pub animation:f32 }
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
    let prism = has("prism") && if let Some(mix)=p.prism_mix {mix>0.}else if profile.prism_on.is_empty() { p.prism > 20 } else { profile.prism_on.iter().any(|r| (r[0]..=r[1]).contains(&p.prism)) };
    let prism_angle=p.prism_angle.filter(|v|v.is_finite()).map(|v|v.rem_euclid(360.).to_radians());
    let prism_spin = if prism_angle.is_some() { 0. } else if !has("prismRotation") || p.prism_rot < 10 { if prism { 0.15 } else { 0. } } else if profile.physics.bidirectional_prism { (p.prism_rot as f32 - 128.) / 127. * 1.5 }else{p.prism_rot as f32/255.*1.5};
    let gobo_spin = if profile.physics.index_gobo || !has("goboRotation") || p.gobo_rot < 10 { 0. } else { (p.gobo_rot as f32 - 128.) / 127. };
    let frost = if has("frost") {
        match profile.frost_range {
            Some([from, to]) if from <= to => {
                if p.frost < from || p.frost > to { 0. }
                else if from == to { 1. }
                else { (p.frost - from) as f32 / (to - from) as f32 }
            }
            _ => p.frost as f32 / 255.,
        }
    } else { 0. };
    let zoom = has("zoom").then_some(p.zoom);
    let iris = (0.15 + 0.85 * (p.iris as f32 / 255.0)).clamp(0.15, 1.0);
    let focus = (p.focus as f32 / 255.0).clamp(0.0, 1.0);
    let cto = (p.cto as f32-p.ctb as f32)/255.;
    let lumens = profile.effective_lumens();
    let (eff_beam, eff_field) = profile.effective_beam_field_deg();
    let (beam_deg, field_deg) = if has("zoom") && profile.zoom_min_deg > 0.0 && profile.zoom_max_deg > profile.zoom_min_deg {
        let z = p.zoom.clamp(0.0, 1.0);
        let z_deg = profile.zoom_min_deg + (profile.zoom_max_deg - profile.zoom_min_deg) * z;
        let ratio = if profile.beam_angle_deg > 0.0 && profile.field_angle_deg > profile.beam_angle_deg {
            (profile.field_angle_deg / profile.beam_angle_deg).clamp(1.0, 2.5)
        } else {
            1.0
        };
        (z_deg, z_deg * ratio)
    } else if profile.field_angle_deg > 0.0 || profile.beam_angle_deg > 0.0 {
        (eff_beam, eff_field)
    } else if matches!(profile.kind.as_str(),"Wash"|"Spot"|"Profile"){
        let scale=zoom.map_or(1.,|z|0.5+z.clamp(0.,1.));
        (eff_beam*scale,eff_field*scale)
    } else {
        // Default profile with unset field_angle_deg == 0.0: preserve legacy Kind spread rules.
        (eff_beam, 0.0)
    };
    let shutter_blades = [
        p.shutter_blades[0] as f32 / 255.0,
        p.shutter_blades[1] as f32 / 255.0,
        p.shutter_blades[2] as f32 / 255.0,
        p.shutter_blades[3] as f32 / 255.0,
    ];
    let shutter_rot = ((p.shutter_rot as f32 - 128.0) / 127.0) * (PI * 0.5);
    Optics {
        gobo, shake, gobo_spin, prism, prism_spin, prism_angle,
        prism_rays: p.prism_rays.unwrap_or(profile.physics.facets).clamp(2, 16),
        prism_spread: p.prism_spread.filter(|v| v.is_finite()).map_or_else(|| prism_tilt(kind(profile)), |v| v.clamp(0.5, 30.).to_radians()),
        frost, zoom, iris, focus, cto, beam_deg, field_deg, lumens,
        color_split: p.color_split.clamp(0.0, 1.0),
        color_secondary: p.color_secondary,
        shutter_blades,
        shutter_rot,
    }
}

/// Planckian correlated color temperature approximation in linear RGB space.
fn kelvin_linear_rgb(kelvin: f32) -> [f32; 3] {
    let t = kelvin.clamp(1500.0, 15000.0) / 100.0;
    let r = if t <= 66.0 {
        1.0
    } else {
        (1.2929362 * (t - 60.0).powf(-0.13320476)).clamp(0.0, 1.0)
    };
    let g = if t <= 66.0 {
        (0.39008158 * t.ln() - 0.63184144).clamp(0.0, 1.0)
    } else {
        (1.1298909 * (t - 60.0).powf(-0.07551485)).clamp(0.0, 1.0)
    };
    let b = if t >= 66.0 {
        1.0
    } else if t <= 19.0 {
        0.0
    } else {
        (0.54320679 * (t - 10.0).ln() - 1.1962541).clamp(0.0, 1.0)
    };
    let to_lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    [to_lin(r), to_lin(g), to_lin(b)]
}

/// Relative to the hot filament, so a profile's nominal CCT and dimmer are applied only once.
pub fn apply_tungsten_amber_drift(rgb: [u8; 3], dim: f32) -> [u8; 3] {
    if dim <= 0.0 { return [0; 3]; }
    if dim >= 0.65 { return rgb; }
    let t = dim / 0.65;
    let warm = kelvin_linear_rgb(1800.0 + 1400.0 * t * t * (3.0 - 2.0 * t));
    let hot = kelvin_linear_rgb(3200.0);
    std::array::from_fn(|i| (rgb[i] as f32 * warm[i] / hot[i]).round() as u8)
}

/// Applies Planckian color temperature & warm CTO gel filtering in linear RGB space.
#[allow(dead_code)]
pub fn apply_cto_linear(rgb: [f32; 3], cto: f32, color_temp_k: f32) -> [f32; 3] {
    let cto = cto.clamp(-1.0, 1.0);
    let base_k = if color_temp_k > 1000.0 { color_temp_k.clamp(2000.0, 12000.0) } else { 6500.0 };
    if cto == 0.0 && (base_k - 6500.0).abs() < 1.0 {
        return rgb;
    }
    let gel_k=if cto<0.{10000.}else{2700.};
    let target_k = (base_k + (gel_k - base_k) * cto.abs()).clamp(1800.0, 12000.0);
    let w = kelvin_linear_rgb(target_k);
    let d65 = kelvin_linear_rgb(6500.0);
    let ratio = [
        w[0] / d65[0].max(1e-4),
        w[1] / d65[1].max(1e-4),
        w[2] / d65[2].max(1e-4),
    ];
    let peak = ratio[0].max(ratio[1]).max(ratio[2]).max(1e-4);
    [
        rgb[0] * (ratio[0] / peak),
        rgb[1] * (ratio[1] / peak),
        rgb[2] * (ratio[2] / peak),
    ]
}

/// Computes normalized gobo/beam edge blur in `0.0..=1.0` from normalized focus (`2.0m..45.0m` focal plane),
/// hit distance in meters, and frost amount.
#[allow(dead_code)]
pub fn focus_blur_amount(focus_norm: f32, hit_distance_m: f32, frost: f32) -> f32 {
    let focal_dist = 2.0 + focus_norm.clamp(0.0, 1.0) * 43.0;
    let dist_err = (hit_distance_m.max(0.0) - focal_dist).abs();
    let defocus = (dist_err / (focal_dist * 0.65 + 4.0)).clamp(0.0, 1.0);
    let fr = frost.clamp(0.0, 1.0);
    (1.0 - (1.0 - defocus * 0.85) * (1.0 - fr)).clamp(0.0, 1.0)
}

/// Beam kind used by the renderer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Par, ParCan, Moving, Beam, Scanner }
pub fn is_scanner(profile: &Profile) -> bool {
    profile.kind.eq_ignore_ascii_case("Scanner") || profile.name.to_ascii_lowercase().contains("scanner")
}
pub fn kind(profile: &Profile) -> Kind {
    if is_scanner(profile) { return Kind::Scanner; }
    match profile.kind.as_str() { "Beam" => Kind::Beam, "Moving head" | "Profile" => Kind::Moving, "Wash" | "Spot" if profile.channels.iter().any(|a|a=="pan") => Kind::Moving, "Spot" => Kind::ParCan, _ => Kind::Par }
}
/// Full cone angle in radians: honors `o.field_deg` when > 0.0, otherwise the type's default,
/// scaled by `o.iris` (0.15..1.0) and widened by frost.
pub fn profile_power(o:&Optics)->f32{
    // Fit I(r)=10^(-r^n) at the beam (50%) and field (10%) radii.
    if o.field_deg<=0. {return 2.}
    let ratio=((o.beam_deg.to_radians()*0.5).tan()/(o.field_deg.to_radians()*0.5).tan()).clamp(0.01,0.99);
    (0.30103_f32.ln()/ratio.ln()).clamp(0.25,64.)
}
pub fn spread(k: Kind, o: &Optics) -> f32 {
    let beam = k == Kind::Beam;
    let base_deg = if o.field_deg > 0.0 {
        o.field_deg
    } else {
        match o.zoom {
            None => match k {
                Kind::Par => 25.,
                Kind::ParCan => 30.,
                Kind::Moving => 14.,
                Kind::Beam => 2.5,
                Kind::Scanner => 8.0,
            },
            Some(z) => if beam { 1.5 + z * 10.5 } else if k == Kind::Scanner { 4.0 + z * 14.0 } else { 8. + z * 32. },
        }
    };
    let iris = o.iris.clamp(0.15, 1.0);
    (base_deg * iris * (1. + o.frost * if beam { 5. } else { 1.5 })).min(175.) * PI / 180.
}
/// Default prism tilt away from the axis.
fn prism_tilt(k: Kind) -> f32 { (match k { Kind::Beam => 5., Kind::Scanner => 6., _ => 9. } as f32).to_radians() }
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

/// (group, model) for the patch dialog, built into Lumora profiles.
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
    let mut out: Vec<(&'static str, Profile)> = list.into_iter().filter_map(|(group, v)| crate::catalog::read_profile(&v).map(|p| (group, p))).collect();

    // Built-in Mirror scanner · 8 (170° pan, 95° tilt)
    let mut scanner = Profile::new(
        "Mirror scanner · 8",
        "Scanner",
        "pan tilt dimmer strobe colorWheel gobo goboRotation prism",
    );
    scanner.pan = 170.;
    scanner.tilt = 95.;
    scanner.defaults = vec![128, 128, 0, 0, 0, 0, 0, 0];
    scanner.labels = vec![
        "Pan (170°)".into(), "Tilt (95°)".into(), "Dimmer".into(), "Strobe".into(),
        "Color wheel".into(), "Gobo".into(), "Gobo rotation".into(), "Prism".into(),
    ];
    scanner.wheel = SIX.iter().enumerate().filter_map(|(i, hex)| {
        let rgb = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
        Some(((i * 32 + 16).min(255) as u8, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]))
    }).collect();
    scanner.gobos = wheel(&SPOT_WHEEL, 8);
    scanner.prism_on = vec![[128, 255]];
    out.push(("Generic", scanner));

    // Built-in Beam LED-Ring 230W · 20 (with 16 LED ring animations)
    let mut beam_ring = Profile::new(
        "Beam LED-Ring 230W · 20",
        "Beam",
        "colorWheel strobe dimmer gobo prism prismRotation frost focus pan panFine tilt tiltFine ptSpeed other other other other other other other",
    );
    beam_ring.defaults = vec![0, 0, 0, 0, 0, 0, 0, 128, 128, 0, 128, 0, 0, 0, 0, 0, 255, 255, 255, 0];
    beam_ring.labels = vec![
        "Color wheel".into(), "Strobe".into(), "Dimmer".into(), "Gobo".into(),
        "Prism".into(), "Prism rotation".into(), "Frost".into(), "Focus".into(),
        "Pan".into(), "Pan fine".into(), "Tilt".into(), "Tilt fine".into(),
        "PT speed".into(), "Reset / functions".into(), "Lamp".into(), "Macros".into(),
        "Ring Red".into(), "Ring Green".into(), "Ring Blue".into(), "Ring Effect".into(),
    ];
    beam_ring.wheel = FOURTEEN.iter().enumerate().filter_map(|(i, hex)| {
        let rgb = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
        Some(((i * 8 + 4).min(255) as u8, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]))
    }).collect();
    beam_ring.gobos = wheel(&BEAM_WHEEL, 8);
    beam_ring.prism_on = vec![[128, 255]];
    const RING_FX_NAMES: [&str; 16] = [
        "Chase", "Double chase", "Comet", "Bounce", "Fill", "Center-out", "Edges-in", "Odd-even",
        "Rainbow spin", "Wave", "Halves", "Sparkle", "Breath", "Fade", "Strobe", "Audio VU",
    ];
    beam_ring.ring_slots = RING_FX_NAMES.iter().enumerate().map(|(i, name)| ((i * 16) as u8, (*name).to_string())).collect();
    out.push(("Generic", beam_ring));

    // Built-in Strobe Strip RGBW · 12 (white strobe strip + RGB segments + 10 auto-line modes)
    let mut strobe_strip = Profile::new(
        "Strobe Strip RGBW · 12",
        "Strobe",
        "dimmer strobe white red green blue red green blue other other other",
    );
    strobe_strip.defaults = vec![0, 0, 255, 255, 255, 255, 255, 255, 255, 0, 128, 0];
    strobe_strip.labels = vec![
        "Dimmer".into(), "Strobe".into(), "White strip".into(),
        "Red 1".into(), "Green 1".into(), "Blue 1".into(),
        "Red 2".into(), "Green 2".into(), "Blue 2".into(),
        "White line FX".into(), "Line FX speed".into(), "Auto program".into(),
    ];
    strobe_strip.auto_programs = (0..10u8).map(|i| (i * 25 + 1, ((i + 1) * 25).min(255))).collect();
    out.push(("Lasers, LED bars and blinders", strobe_strip));

    // Built-in Pattern Laser 15 · 9 (15 geometric patterns + 52 color presets)
    let mut pattern_laser = Profile::new(
        "Pattern Laser 15 · 9",
        "Laser",
        "laserMode pattern size rotation pan tilt speed colorWheel strobe",
    );
    pattern_laser.pan = 120.;
    pattern_laser.tilt = 120.;
    pattern_laser.defaults = vec![0, 0, 128, 0, 128, 128, 128, 0, 0];
    pattern_laser.labels = vec![
        "Laser mode".into(), "Pattern (15)".into(), "Size".into(), "Rotation".into(),
        "Pan / X axis".into(), "Tilt / Y axis".into(), "Speed".into(), "Color (52)".into(), "Strobe".into(),
    ];
    out.push(("Lasers, LED bars and blinders", pattern_laser));

    out
}

// ---- Phase 5 Optics & FX Helpers (LED Ring 16, Strobe Strip 10, Laser 15×52, Device Macros) ----

fn hsv_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0).clamp(0.0, 255.0) as u8, (g * 255.0).clamp(0.0, 255.0) as u8, (b * 255.0).clamp(0.0, 255.0) as u8]
}

fn scale_rgb(rgb: [u8; 3], k: f32) -> [u8; 3] {
    let k = k.clamp(0.0, 1.0);
    [
        (rgb[0] as f32 * k).round() as u8,
        (rgb[1] as f32 * k).round() as u8,
        (rgb[2] as f32 * k).round() as u8,
    ]
}

fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Evaluates all 16 LED Ring animations for a circular array of `num_leds` pixels.
/// 0: chase, 1: double-chase, 2: comet, 3: bounce, 4: fill, 5: center-out, 6: edges-in,
/// 7: odd-even, 8: rainbow-spin, 9: wave, 10: halves, 11: sparkle, 12: breath, 13: fade,
/// 14: strobe, 15: audio-vu.
pub fn led_ring_colors(effect_idx: usize, num_leds: usize, time: f32, base_rgb: [u8; 3], vu: f32) -> Vec<[u8; 3]> {
    if num_leds == 0 { return Vec::new(); }
    let n = num_leds as f32;
    let vu = vu.clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(num_leds);
    for i in 0..num_leds {
        let frac = i as f32 / n;
        let col = match effect_idx % 16 {
            // 0: chase
            0 => {
                let head = (time * 1.4).rem_euclid(1.0);
                let d = (head - frac).rem_euclid(1.0);
                scale_rgb(base_rgb, if d < 0.22 { (1.0 - d / 0.22).powf(1.6) } else { 0.06 })
            }
            // 1: double-chase
            1 => {
                let h1 = (time * 1.2).rem_euclid(1.0);
                let h2 = (h1 + 0.5).rem_euclid(1.0);
                let d = (h1 - frac).rem_euclid(1.0).min((h2 - frac).rem_euclid(1.0));
                scale_rgb(base_rgb, if d < 0.18 { (1.0 - d / 0.18).powf(1.5) } else { 0.05 })
            }
            // 2: comet
            2 => {
                let head = (time * 1.1).rem_euclid(1.0);
                let d = (head - frac).rem_euclid(1.0);
                scale_rgb(base_rgb, (1.0 - d).powf(3.2).max(0.04))
            }
            // 3: bounce
            3 => {
                let p = (time * 1.3).rem_euclid(2.0);
                let head = if p <= 1.0 { p } else { 2.0 - p };
                let d = (frac - head).abs();
                scale_rgb(base_rgb, (1.0 - d * 4.5).clamp(0.05, 1.0))
            }
            // 4: fill
            4 => {
                let p = (time * 0.7).rem_euclid(1.25);
                let k = if p <= 1.0 {
                    if frac <= p { 1.0 } else { 0.05 }
                } else {
                    1.0 - (p - 1.0) / 0.25
                };
                scale_rgb(base_rgb, k)
            }
            // 5: center-out
            5 => {
                let dist = (frac - 0.5).abs() * 2.0;
                let wave = (time * 1.2).rem_euclid(1.0);
                let k = if dist <= wave { 1.0 - (wave - dist) * 0.65 } else { 0.05 };
                scale_rgb(base_rgb, k.clamp(0.05, 1.0))
            }
            // 6: edges-in
            6 => {
                let dist = 1.0 - (frac - 0.5).abs() * 2.0;
                let wave = (time * 1.2).rem_euclid(1.0);
                let k = if dist <= wave { 1.0 - (wave - dist) * 0.65 } else { 0.05 };
                scale_rgb(base_rgb, k.clamp(0.05, 1.0))
            }
            // 7: odd-even
            7 => {
                let phase = ((time * 3.0).floor() as usize) & 1;
                scale_rgb(base_rgb, if (i & 1) == phase { 1.0 } else { 0.08 })
            }
            // 8: rainbow-spin
            8 => hsv_rgb(frac + time * 0.35, 1.0, 1.0),
            // 9: wave
            9 => {
                let k = 0.5 + 0.5 * (frac * TAU * 2.0 - time * 4.2).sin();
                scale_rgb(base_rgb, 0.1 + 0.9 * k)
            }
            // 10: halves
            10 => {
                let phase = ((time * 2.4).floor() as usize) & 1;
                let half = usize::from(i >= num_leds / 2);
                scale_rgb(base_rgb, if half == phase { 1.0 } else { 0.08 })
            }
            // 11: sparkle
            11 => {
                let tick = (time * 12.0).floor() as u32;
                let h = hash01(tick.wrapping_mul(31) ^ (i as u32).wrapping_mul(131));
                if h > 0.78 { [255, 255, 255] } else { scale_rgb(base_rgb, 0.12 + 0.45 * h) }
            }
            // 12: breath
            12 => {
                let k = 0.12 + 0.88 * (0.5 + 0.5 * (time * 2.2).sin());
                scale_rgb(base_rgb, k)
            }
            // 13: fade
            13 => hsv_rgb(time * 0.14 + frac * 0.08, 0.92, 0.95),
            // 14: strobe
            14 => {
                let on = (time * 14.0).fract() < 0.35;
                if on { base_rgb } else { [0, 0, 0] }
            }
            // 15: audio-vu
            _ => {
                let sym = (frac - 0.5).abs() * 2.0;
                if sym <= vu {
                    if sym > 0.82 { [255, 40, 30] } else if sym > 0.58 { [255, 200, 30] } else { base_rgb }
                } else {
                    scale_rgb(base_rgb, 0.05)
                }
            }
        };
        out.push(col);
    }
    out
}

/// Evaluates all 10 Strobe Strip white-line effects, returning per-cell brightness in `0.0..=1.0`.
/// 0: sweep, 1: comet, 2: bounce, 3: dual-sweep, 4: center-out, 5: edges-in,
/// 6: odd-even, 7: sparkle, 8: strobe, 9: audio-vu.
pub fn strobe_strip_cells(effect_idx: usize, num_cells: usize, time: f32, vu: f32) -> Vec<f32> {
    if num_cells == 0 { return Vec::new(); }
    let n = (num_cells.saturating_sub(1)).max(1) as f32;
    let vu = vu.clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(num_cells);
    for i in 0..num_cells {
        let frac = if num_cells == 1 { 0.5 } else { i as f32 / n };
        let val = match effect_idx % 10 {
            // 0: sweep
            0 => {
                let head = (time * 1.8).rem_euclid(1.0);
                (1.0 - (frac - head).abs() * 5.0).clamp(0.0, 1.0)
            }
            // 1: comet
            1 => {
                let head = (time * 1.5).rem_euclid(1.0);
                let d = (head - frac).rem_euclid(1.0);
                (1.0 - d).powf(3.5)
            }
            // 2: bounce
            2 => {
                let p = (time * 2.0).rem_euclid(2.0);
                let head = if p <= 1.0 { p } else { 2.0 - p };
                (1.0 - (frac - head).abs() * 5.5).clamp(0.0, 1.0)
            }
            // 3: dual-sweep
            3 => {
                let h1 = (time * 1.6).rem_euclid(1.0);
                let h2 = 1.0 - h1;
                let d = (frac - h1).abs().min((frac - h2).abs());
                (1.0 - d * 5.5).clamp(0.0, 1.0)
            }
            // 4: center-out
            4 => {
                let dist = (frac - 0.5).abs() * 2.0;
                let wave = (time * 1.8).rem_euclid(1.0);
                (1.0 - (dist - wave).abs() * 4.5).clamp(0.0, 1.0)
            }
            // 5: edges-in
            5 => {
                let dist = 1.0 - (frac - 0.5).abs() * 2.0;
                let wave = (time * 1.8).rem_euclid(1.0);
                (1.0 - (dist - wave).abs() * 4.5).clamp(0.0, 1.0)
            }
            // 6: odd-even
            6 => {
                let phase = ((time * 5.0).floor() as usize) & 1;
                if (i & 1) == phase { 1.0 } else { 0.0 }
            }
            // 7: sparkle
            7 => {
                let tick = (time * 18.0).floor() as u32;
                let h = hash01(tick.wrapping_mul(53) ^ (i as u32).wrapping_mul(97));
                if h > 0.72 { 1.0 } else { h * 0.25 }
            }
            // 8: strobe
            8 => if (time * 16.0).fract() < 0.3 { 1.0 } else { 0.0 },
            // 9: audio-vu
            _ => {
                let dist = (frac - 0.5).abs() * 2.0;
                if dist <= vu { 1.0 } else { 0.0 }
            }
        };
        out.push(val.clamp(0.0, 1.0));
    }
    out
}

/// Names of all 15 geometric laser patterns.
pub const LASER_PATTERNS: [&str; 15] = [
    "Fan",
    "Tunnel Circle",
    "Wave",
    "Double Wave",
    "Square",
    "Triangle",
    "Star",
    "Cross",
    "Spiral",
    "Dot Grid",
    "Dual Cones",
    "V-Wings",
    "Horizon Line",
    "Hourglass",
    "Starburst",
];

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

/// Evaluates one of 52 laser color presets at normalized position `frac` (`0.0..=1.0`) and `time`.
pub fn laser_color_preset(color_idx: usize, frac: f32, time: f32) -> [u8; 3] {
    const SINGLES: [[u8; 3]; 12] = [
        [40, 255, 90],   // 0: Laser Green
        [255, 32, 48],   // 1: Pure Red
        [40, 110, 255],  // 2: Electric Blue
        [0, 240, 255],   // 3: Cyan
        [255, 30, 220],  // 4: Magenta
        [255, 235, 30],  // 5: Yellow
        [255, 120, 20],  // 6: Orange
        [255, 60, 150],  // 7: Hot Pink
        [160, 255, 30],  // 8: Lime
        [150, 50, 255],  // 9: Violet
        [240, 248, 255], // 10: Ice White
        [255, 200, 80],  // 11: Warm Gold
    ];
    const PAIRS: [([u8; 3], [u8; 3]); 18] = [
        ([255, 32, 48], [40, 255, 90]),    // 12: Red / Green
        ([0, 240, 255], [255, 30, 220]),   // 13: Cyan / Magenta
        ([40, 110, 255], [255, 235, 30]),  // 14: Blue / Yellow
        ([255, 32, 48], [40, 110, 255]),   // 15: Red / Blue
        ([40, 255, 90], [0, 240, 255]),    // 16: Green / Cyan
        ([255, 120, 20], [40, 110, 255]),  // 17: Orange / Blue
        ([255, 60, 150], [0, 240, 255]),   // 18: Pink / Cyan
        ([255, 200, 80], [150, 50, 255]),  // 19: Gold / Violet
        ([255, 32, 48], [255, 235, 30]),   // 20: Red / Yellow
        ([160, 255, 30], [255, 30, 220]),  // 21: Lime / Magenta
        ([240, 248, 255], [0, 240, 255]),  // 22: White / Cyan
        ([240, 248, 255], [255, 32, 48]),  // 23: White / Red
        ([240, 248, 255], [40, 255, 90]),  // 24: White / Green
        ([240, 248, 255], [150, 50, 255]), // 25: White / Violet
        ([255, 120, 20], [255, 30, 220]),  // 26: Orange / Magenta
        ([40, 255, 90], [255, 235, 30]),   // 27: Green / Yellow
        ([40, 110, 255], [150, 50, 255]),  // 28: Blue / Violet
        ([255, 60, 150], [255, 200, 80]),  // 29: Pink / Gold
    ];
    const TRIOS: [[[u8; 3]; 3]; 12] = [
        [[255, 32, 48], [40, 255, 90], [40, 110, 255]],    // 30: RGB
        [[0, 240, 255], [255, 30, 220], [255, 235, 30]],   // 31: CMY
        [[255, 32, 20], [255, 130, 20], [255, 235, 60]],   // 32: Fire
        [[20, 60, 255], [0, 210, 255], [160, 255, 240]],   // 33: Ocean
        [[255, 30, 180], [130, 40, 255], [0, 240, 255]],   // 34: Synthwave
        [[0, 255, 140], [0, 210, 255], [255, 30, 220]],    // 35: Cyber
        [[255, 80, 40], [255, 220, 30], [40, 255, 120]],   // 36: Tropical
        [[40, 255, 130], [0, 220, 255], [160, 60, 255]],   // 37: Aurora
        [[255, 40, 80], [255, 140, 40], [180, 40, 255]],   // 38: Sunset
        [[180, 255, 20], [40, 255, 90], [255, 230, 20]],   // 39: Acid
        [[255, 140, 200], [140, 230, 255], [255, 235, 140]], // 40: Pastel
        [[255, 50, 140], [255, 245, 255], [60, 220, 255]], // 41: Candy
    ];
    let idx = color_idx % 52;
    let f = frac.clamp(0.0, 1.0);
    if idx < 12 {
        SINGLES[idx]
    } else if idx < 30 {
        let (a, b) = PAIRS[idx - 12];
        lerp_rgb(a, b, f)
    } else if idx < 42 {
        let tri = TRIOS[idx - 30];
        if f < 0.5 { lerp_rgb(tri[0], tri[1], f * 2.0) } else { lerp_rgb(tri[1], tri[2], (f - 0.5) * 2.0) }
    } else {
        match idx - 42 {
            0 => hsv_rgb(f + time * 0.25, 1.0, 1.0),                      // 42: Rainbow Spin
            1 => hsv_rgb(f * 2.0 + time * 0.75, 1.0, 1.0),                // 43: Fast Rainbow
            2 => hsv_rgb((time * 2.5).floor() * 0.17 + f * 0.3, 1.0, 1.0), // 44: Step Rainbow
            3 => lerp_rgb([0, 240, 255], [255, 30, 220], 0.5 + 0.5 * (time * 2.4 + f * TAU).sin()), // 45: Pulse Cyan/Mag
            4 => lerp_rgb([255, 32, 48], [255, 210, 40], 0.5 + 0.5 * (time * 2.8 + f * TAU).sin()), // 46: Pulse Red/Gold
            5 => scale_rgb([40, 255, 100], 0.55 + 0.45 * (time * 4.0 + f * 9.0).sin().abs()),       // 47: Matrix Green
            6 => hsv_rgb(0.55 + 0.35 * (f * 3.0 + time * 1.1).sin(), 1.0, 1.0),                     // 48: Plasma
            7 => SINGLES[((time * 6.0 + f * 8.0) as usize) % 12],         // 49: Disco
            8 => if ((time * 5.0 + f * 2.0).floor() as usize) & 1 == 0 { [255, 24, 40] } else { [30, 100, 255] }, // 50: Police
            _ => hsv_rgb((f + time * 0.45).rem_euclid(1.0), 0.85, 1.0),   // 51: Prism Full
        }
    }
}

/// Generates 2D angular offsets `([x, y], rgb)` for all 15 geometric laser patterns and 52 color presets.
pub fn laser_pattern_rays(
    pattern_idx: usize,
    color_idx: usize,
    size: f32,
    rot_x: f32,
    rot_y: f32,
    wave: f32,
    time: f32,
) -> Vec<([f32; 2], [u8; 3])> {
    let sc = size.clamp(0.15, 2.0);
    let w_amp = wave.clamp(0.0, 1.0);
    let mut raw: Vec<[f32; 2]> = Vec::with_capacity(24);
    match pattern_idx % 15 {
        // 0: Fan
        0 => {
            let n = 19usize;
            for i in 0..n {
                let u = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
                let y = (time * 2.0 + u * 3.5).sin() * 0.12 * w_amp;
                raw.push([u, y]);
            }
        }
        // 1: Tunnel Circle
        1 => {
            let n = 20usize;
            for i in 0..=n {
                let a = i as f32 * TAU / n as f32 + time * 0.6;
                let r = 0.72 + (a * 3.0 + time * 2.0).sin() * 0.08 * w_amp;
                raw.push([a.cos() * r, a.sin() * r]);
            }
        }
        // 2: Wave
        2 => {
            let n = 21usize;
            for i in 0..n {
                let u = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
                let y = (u * PI * 2.0 + time * 3.2).sin() * (0.35 + 0.25 * w_amp);
                raw.push([u, y]);
            }
        }
        // 3: Double Wave
        3 => {
            let n = 22usize;
            for i in 0..n {
                let u = (i / 2) as f32 / ((n / 2 - 1) as f32) * 2.0 - 1.0;
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                let y = sign * (u * PI * 2.0 + time * 3.0).sin() * (0.38 + 0.2 * w_amp);
                raw.push([u, y]);
            }
        }
        // 4: Square
        4 => {
            let corners = [[-0.68, -0.68], [0.68, -0.68], [0.68, 0.68], [-0.68, 0.68]];
            let per_edge = 4usize;
            for e in 0..4 {
                let a = corners[e];
                let b = corners[(e + 1) % 4];
                for s in 0..per_edge {
                    let t = s as f32 / per_edge as f32;
                    raw.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
            raw.push(corners[0]);
        }
        // 5: Triangle
        5 => {
            let corners = [[0.0, 0.78], [0.72, -0.56], [-0.72, -0.56]];
            let per_edge = 5usize;
            for e in 0..3 {
                let a = corners[e];
                let b = corners[(e + 1) % 3];
                for s in 0..per_edge {
                    let t = s as f32 / per_edge as f32;
                    raw.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
            raw.push(corners[0]);
        }
        // 6: Star
        6 => {
            let pts = 10usize;
            for i in 0..=pts {
                let a = -PI * 0.5 + i as f32 * TAU / pts as f32 + time * 0.5;
                let r = if i % 2 == 0 { 0.82 } else { 0.34 };
                raw.push([a.cos() * r, a.sin() * r]);
            }
        }
        // 7: Cross
        7 => {
            for i in 0..9 {
                let u = i as f32 / 8.0 * 1.6 - 0.8;
                raw.push([u, 0.0]);
            }
            for i in 0..9 {
                let v = i as f32 / 8.0 * 1.6 - 0.8;
                raw.push([0.0, v]);
            }
        }
        // 8: Spiral
        8 => {
            let n = 24usize;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                let a = t * TAU * 2.2 + time * 1.6;
                let r = 0.08 + t * 0.76;
                raw.push([a.cos() * r, a.sin() * r]);
            }
        }
        // 9: Dot Grid
        9 => {
            for gy in 0..4 {
                for gx in 0..4 {
                    let x = (gx as f32 / 3.0 - 0.5) * 1.45;
                    let y = (gy as f32 / 3.0 - 0.5) * 1.15;
                    raw.push([x, y]);
                }
            }
        }
        // 10: Dual Cones
        10 => {
            let n = 10usize;
            for side in [-0.52f32, 0.52f32] {
                for i in 0..=n {
                    let a = i as f32 * TAU / n as f32 + time * side.signum();
                    raw.push([side + a.cos() * 0.34, a.sin() * 0.34]);
                }
            }
        }
        // 11: V-Wings
        11 => {
            let n = 17usize;
            for i in 0..n {
                let u = i as f32 / (n - 1) as f32 * 2.0 - 1.0;
                let y = u.abs() * 0.65 - 0.25 + (time * 2.2 + u.abs() * 4.0).sin() * 0.08 * w_amp;
                raw.push([u, y]);
            }
        }
        // 12: Horizon Line
        12 => {
            let n = 19usize;
            for i in 0..n {
                let u = i as f32 / (n - 1) as f32 * 2.2 - 1.1;
                raw.push([u, (time * 1.5).sin() * 0.06 * w_amp]);
            }
        }
        // 13: Hourglass
        13 => {
            let corners = [[-0.68, 0.68], [0.68, 0.68], [-0.68, -0.68], [0.68, -0.68]];
            let per_edge = 4usize;
            for e in 0..4 {
                let a = corners[e];
                let b = corners[(e + 1) % 4];
                for s in 0..per_edge {
                    let t = s as f32 / per_edge as f32;
                    raw.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
            raw.push(corners[0]);
        }
        // 14: Starburst
        _ => {
            let spokes = 12usize;
            for i in 0..spokes {
                let a = i as f32 * TAU / spokes as f32 + time * 0.4;
                let r = 0.85 * (0.75 + 0.25 * (time * 3.0 + i as f32).sin());
                raw.push([a.cos() * 0.14, a.sin() * 0.14]);
                raw.push([a.cos() * r, a.sin() * r]);
            }
        }
    }
    let (sr, cr) = rot_x.sin_cos();
    let tilt_scale = rot_y.cos().clamp(0.35, 1.0);
    let total = raw.len().max(1);
    raw.into_iter().enumerate().map(|(i, [x, y])| {
        let rx = (x * cr - y * sr) * sc;
        let ry = (x * sr + y * cr) * sc * tilt_scale;
        let frac = i as f32 / (total.saturating_sub(1)).max(1) as f32;
        ([rx, ry], laser_color_preset(color_idx, frac, time))
    }).collect()
}

/// Evaluates active profile macro / auto-program slots into preview `(pan_deg, tilt_deg, rgb)`.
pub fn eval_device_macro(profile: &Profile, macro_byte: u8, time: f32) -> Option<(f32, f32, [u8; 3])> {
    if macro_byte == 0 { return None; }
    // Check explicit named macro slots first (highest slot <= macro_byte).
    if let Some((slot_idx, (_, name))) = profile.macros.iter().enumerate().filter(|(_, (b, _))| *b <= macro_byte && *b > 0).max_by_key(|(_, (b, _))| *b) {
        let low = name.to_ascii_lowercase();
        let pan_range = (profile.pan * 0.18).min(60.0);
        let tilt_range = (profile.tilt * 0.16).min(38.0);
        let t = time * 1.4;
        let (pan, tilt) = if low.contains("circle") {
            (t.cos() * pan_range, t.sin() * tilt_range)
        } else if low.contains("eight") || low.contains("8") {
            (t.sin() * pan_range, (t * 2.0).sin() * tilt_range * 0.7)
        } else if low.contains("pan") || low.contains("sweep") {
            (t.sin() * pan_range, 0.0)
        } else if low.contains("tilt") || low.contains("wave") {
            (0.0, t.sin() * tilt_range)
        } else {
            let phase = slot_idx as f32 * 0.9;
            ((t + phase).sin() * pan_range * 0.75, (t * 1.3 + phase).cos() * tilt_range * 0.65)
        };
        let rgb = if low.contains("strobe") {
            if (time * 12.0).fract() < 0.35 { [255, 255, 255] } else { [20, 20, 30] }
        } else {
            hsv_rgb((time * 0.18 + slot_idx as f32 * 0.19).rem_euclid(1.0), 0.9, 1.0)
        };
        return Some((pan, tilt, rgb));
    }
    // Fall back to auto_programs ranges `(from, to)`.
    if let Some((prog_idx, _)) = profile.auto_programs.iter().enumerate().find(|(_, (lo, hi))| (*lo..=*hi).contains(&macro_byte)) {
        let pan_range = (profile.pan * 0.16).min(50.0);
        let tilt_range = (profile.tilt * 0.14).min(32.0);
        let speed = 1.0 + (prog_idx % 4) as f32 * 0.35;
        let t = time * speed;
        let pan = match prog_idx % 4 {
            0 => t.sin() * pan_range,
            1 => t.cos() * pan_range,
            2 => (t * 0.8).sin() * pan_range,
            _ => (t * 1.5).sin() * pan_range * 0.6,
        };
        let tilt = match prog_idx % 4 {
            0 => (t * 2.0).sin() * tilt_range * 0.6,
            1 => t.sin() * tilt_range,
            2 => (t * 1.6).cos() * tilt_range * 0.8,
            _ => (t * 0.75).sin() * tilt_range,
        };
        let rgb = hsv_rgb((time * 0.22 + prog_idx as f32 * 0.13).rem_euclid(1.0), 0.95, 1.0);
        return Some((pan, tilt, rgb));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tungsten_amber_drift_warms_at_low_dim_and_preserves_zero_and_full() {
        let rgb = [200, 185, 160];
        assert_eq!(apply_tungsten_amber_drift(rgb, 0.), [0; 3]);
        assert_eq!(apply_tungsten_amber_drift(rgb, 1.), rgb);
        assert_eq!(apply_tungsten_amber_drift(rgb, 0.65), rgb);
        let warm = apply_tungsten_amber_drift(rgb, 0.25);
        assert!(warm[2] > 0 && warm[0] as f32 / warm[2] as f32 > rgb[0] as f32 / rgb[2] as f32);
        assert!(warm[1] < rgb[1] && warm[1] > warm[2]);
        assert_eq!(apply_tungsten_amber_drift([0, 255, 0], 0.25)[0], 0);
    }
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
    #[test]
    fn phase5_templates_and_optics_helpers() {
        let t = templates();
        let (_, scan) = t.iter().find(|(_, p)| p.name == "Mirror scanner · 8").expect("scanner template");
        assert!(is_scanner(scan));
        assert_eq!(kind(scan), Kind::Scanner);
        assert_eq!((scan.pan, scan.tilt), (170., 95.));
        let o = optics(scan, &Program::default());
        assert!((spread(Kind::Scanner, &o).to_degrees() - 8.0).abs() < 1e-4);

        let (_, ring) = t.iter().find(|(_, p)| p.name == "Beam LED-Ring 230W · 20").expect("ring template");
        assert_eq!(ring.ring_slots.len(), 16);
        assert_eq!(ring.channels.len(), 20);

        let (_, strip) = t.iter().find(|(_, p)| p.name == "Strobe Strip RGBW · 12").expect("strobe strip template");
        assert_eq!(strip.kind, "Strobe");
        assert_eq!(strip.channels.len(), 12);
        assert_eq!(strip.auto_programs.len(), 10);

        let (_, laser) = t.iter().find(|(_, p)| p.name == "Pattern Laser 15 · 9").expect("pattern laser template");
        assert_eq!(laser.kind, "Laser");
        assert!(laser.is_pyro());
        assert_eq!(laser.channels.len(), 9);

        for fx in 0..16 {
            let cols = led_ring_colors(fx, 12, 1.25, [0, 220, 255], 0.7);
            assert_eq!(cols.len(), 12);
        }
        for fx in 0..10 {
            let cells = strobe_strip_cells(fx, 10, 1.25, 0.7);
            assert_eq!(cells.len(), 10);
            assert!(cells.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        assert_eq!(LASER_PATTERNS.len(), 15);
        for pat in 0..15 {
            for col in [0, 11, 12, 29, 30, 41, 42, 51] {
                let rays = laser_pattern_rays(pat, col, 1.0, 0.2, 0.1, 0.5, 1.5);
                assert!(!rays.is_empty());
            }
        }
        assert!(eval_device_macro(strip, 0, 1.0).is_none());
        assert!(eval_device_macro(strip, 40, 1.0).is_some());
    }

    #[test]
    fn wave1b_optics_iris_cto_focus_and_field_angle() {
        let mut prof = Profile::new("Custom Spot", "Spot", "dimmer zoom iris focus cto frost");
        prof.field_angle_deg = 32.0;
        prof.beam_angle_deg = 22.0;
        prof.luminous_flux_lm = 24000.0;
        prof.color_temp_k = 6500.0;

        let p_open = Program { iris: 255, focus: 128, cto: 0, ..Default::default() };
        let o_open = optics(&prof, &p_open);
        assert!((o_open.iris - 1.0).abs() < 1e-5);
        assert!((o_open.field_deg - 32.0).abs() < 1e-5);
        assert!((o_open.lumens - 24000.0).abs() < 1e-3);
        assert!((spread(Kind::ParCan, &o_open).to_degrees() - 32.0).abs() < 1e-3);

        let p_closed = Program { iris: 0, ..p_open };
        let o_closed = optics(&prof, &p_closed);
        assert!((o_closed.iris - 0.15).abs() < 1e-5);
        assert!((spread(Kind::ParCan, &o_closed).to_degrees() - 4.8).abs() < 1e-3);

        // CTO warms linear RGB (blue attenuates strongly relative to red)
        let neutral = apply_cto_linear([1.0, 1.0, 1.0], 0.0, 6500.0);
        assert_eq!(neutral, [1.0, 1.0, 1.0]);
        let warm = apply_cto_linear([1.0, 1.0, 1.0], 1.0, 6500.0);
        assert!(warm[0] > warm[1] && warm[1] > warm[2] && warm[2] < 0.25);

        // Focus blur is minimal at focal plane and grows away from it or with frost
        let in_focus = focus_blur_amount(0.5, 23.5, 0.0);
        let out_focus = focus_blur_amount(0.5, 5.0, 0.0);
        let frosted = focus_blur_amount(0.5, 23.5, 0.8);
        assert!(in_focus < 0.01);
        assert!(out_focus > 0.4);
        assert!(frosted >= 0.79);
    }

    #[test]
    fn gobo_image_uri_and_png_bytes_roundtrip() {
        use image::ImageEncoder;
        let mut png = Vec::new();
        let px = [255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&px, 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        let img = GoboImage::from_png_bytes(&png);
        assert!(img.uri().starts_with("data:image/png;base64,"));
        assert_eq!(img.png_bytes().as_deref(), Some(png.as_slice()));
        let img2 = GoboImage::from_uri(img.uri().to_string());
        assert_eq!(img, img2);
        assert!(img2.mask().is_some());
    }

    #[test]
    fn ies_lm63_parser_extracts_beam_field_and_flux() {
        // Synthetic IESNA:LM-63-2002 spotlight: 1000 cd peak at 0 deg, 500 cd at 7 deg (14 deg beam),
        // 100 cd at 12 deg (24 deg field), 0 cd beyond 15 deg.
        let ies = "\
IESNA:LM-63-2002
[TEST] Lumora P5.1 synthetic spotlight
TILT=NONE
1 12000 1.0 7 1 1 2 0.2 0.2 0.2
1.0 1.0 250.0
0 3.5 7 10 12 15 90
0
1000 800 500 250 100 0 0
";
        let lut = parse_ies_lm63(ies).expect("valid IES");
        assert_eq!(lut.samples.len(), PHOTOMETRY_LUT_SAMPLES);
        assert!((lut.samples[0] - 1.0).abs() < 1e-4);
        assert!((lut.beam_angle_deg - 14.0).abs() < 0.2, "beam={}", lut.beam_angle_deg);
        assert!((lut.field_angle_deg - 24.0).abs() < 0.2, "field={}", lut.field_angle_deg);
        assert!((lut.lumens - 12000.0).abs() < 1e-3);
        assert_eq!(lut.source_tag, "IESNA LM-63");
        // At r_norm = 0.5 (half of field half-angle = 6 deg), intensity should be ~580/1000.
        let mid = eval_photometry_lut(&lut.samples, 7.0 / 12.0);
        assert!((mid - 0.5).abs() < 0.08, "mid={mid}");
    }

    #[test]
    fn photometry_synthesis_conserves_flux_across_zoom() {
        let lut = synthesize_photometry(14.0, 24.0, 18000.0, 2.0, None);
        assert_eq!(lut.samples.len(), PHOTOMETRY_LUT_SAMPLES);
        assert_eq!(lut.source_tag, DEFAULT_PHOTOMETRY_SOURCE_TAG);
        assert!((lut.samples[0] - 1.0).abs() < 1e-4);
        // Narrow zoom (12 deg field) vs wide zoom (24 deg field) at equal lumens:
        // solid angle scales by ~4x, so peak candela I_0 ~ 1/Omega scales by ~4x.
        let cd_narrow = zoom_conserved_peak_candela(&lut, 12.0, 18000.0);
        let cd_wide = zoom_conserved_peak_candela(&lut, 24.0, 18000.0);
        let ratio = cd_narrow / cd_wide;
        assert!((ratio - 4.0).abs() < 0.15, "cd_narrow={cd_narrow}, cd_wide={cd_wide}, ratio={ratio}");
    }

    #[test]
    fn photometry_illuminance_lux_at_3_7_15m_matches_inverse_square() {
        let lut = synthesize_photometry(14.0, 24.0, 18000.0, 2.0, None);
        let lx3 = illuminance_lux_at_distance(18000.0, 14.0, 24.0, 3.0, Some(&lut.samples));
        let lx7 = illuminance_lux_at_distance(18000.0, 14.0, 24.0, 7.0, Some(&lut.samples));
        let lx15 = illuminance_lux_at_distance(18000.0, 14.0, 24.0, 15.0, Some(&lut.samples));
        assert!(lx3 > lx7 && lx7 > lx15 && lx15 > 0.0);
        // E = I_0 / d^2 -> E(3m)/E(7m) == (7/3)^2 and E(7m)/E(15m) == (15/7)^2
        assert!((lx3 / lx7 - (7.0 / 3.0_f32).powi(2)).abs() < 1e-3);
        assert!((lx7 / lx15 - (15.0 / 7.0_f32).powi(2)).abs() < 1e-3);
        // Verify exact peak candela formula I_0 = Phi / Omega
        let cd = zoom_conserved_peak_candela(&lut, 24.0, 18000.0);
        assert!((lx3 - cd / 9.0).abs() < 1e-2);
    }
}

pub const PHOTOMETRY_LUT_SAMPLES: usize = 64;
pub const DEFAULT_PHOTOMETRY_SOURCE_TAG: &str = "giá trị giả định — cần đo/kiểm tra với datasheet";

fn lerp_angle_crossing(angles: &[f32], vals: &[f32], threshold: f32) -> Option<f32> {
    for w in 0..angles.len().saturating_sub(1) {
        let a0 = vals[w];
        let a1 = vals[w + 1];
        if a0 >= threshold && a1 <= threshold && (a0 - a1).abs() > 1e-6 {
            let t = ((a0 - threshold) / (a0 - a1)).clamp(0.0, 1.0);
            return Some(angles[w] + (angles[w + 1] - angles[w]) * t);
        }
    }
    None
}

fn integrate_lut_solid_angle(samples: &[f32], field_half_rad: f32) -> f32 {
    if samples.len() < 2 || field_half_rad <= 1e-5 {
        return 2.0 * PI * (1.0 - field_half_rad.max(0.005).cos());
    }
    let steps = samples.len() - 1;
    let dtheta = field_half_rad / steps as f32;
    let mut omega = 0.0f32;
    for i in 0..steps {
        let t0 = i as f32 * dtheta;
        let t1 = (i + 1) as f32 * dtheta;
        let f0 = samples[i].max(0.0) * t0.sin();
        let f1 = samples[i + 1].max(0.0) * t1.sin();
        omega += 0.5 * (f0 + f1) * dtheta;
    }
    (TAU * omega).max(1e-5)
}

/// Pure-Rust IESNA LM-63 ASCII parser producing a 64-sample radial candela LUT.
#[allow(dead_code)]
pub fn parse_ies_lm63(ies_text: &str) -> Result<crate::model::PhotometryLut, String> {
    let mut lines = ies_text.lines();
    let mut tilt_found = false;
    for line in &mut lines {
        let trimmed = line.trim();
        if trimmed.starts_with("TILT=") {
            tilt_found = true;
            if !trimmed.eq_ignore_ascii_case("TILT=NONE") {
                // Skip TILT table lines if TILT=INCLUDE is used (angle count + angles + multipliers).
                let mut skip_tokens = Vec::new();
                for l in &mut lines {
                    skip_tokens.extend(l.split_whitespace().filter_map(|s| s.parse::<f32>().ok()));
                    if skip_tokens.len() >= 2 {
                        let pairs = skip_tokens[1].max(0.0) as usize;
                        while skip_tokens.len() < 2 + pairs * 2 {
                            let Some(nl) = lines.next() else { break };
                            skip_tokens.extend(nl.split_whitespace().filter_map(|s| s.parse::<f32>().ok()));
                        }
                        break;
                    }
                }
            }
            break;
        }
    }
    if !tilt_found {
        return Err("Missing TILT= header in IES file".into());
    }
    let mut nums = Vec::new();
    for line in lines {
        for tok in line.split(|c: char| c.is_whitespace() || c == ',') {
            if !tok.is_empty() {
                if let Ok(v) = tok.parse::<f32>() {
                    nums.push(v);
                }
            }
        }
    }
    if nums.len() < 15 {
        return Err("IES numeric block too short".into());
    }
    let n_lamps = nums[0].max(1.0);
    let lumens_per_lamp = nums[1];
    let mult = nums[2].max(0.0);
    let n_vert = nums[3].round() as usize;
    let n_horiz = nums[4].round() as usize;
    if n_vert < 2 || n_horiz < 1 {
        return Err(format!("Invalid IES angle counts: {n_vert}x{n_horiz}"));
    }
    let header_len = 13;
    let need = header_len + n_vert + n_horiz + n_vert * n_horiz;
    if nums.len() < need {
        return Err(format!("IES data truncated: got {}, need {need}", nums.len()));
    }
    let v_angles = &nums[header_len..header_len + n_vert];
    let cd_start = header_len + n_vert + n_horiz;
    let mut avg_cd = vec![0.0f32; n_vert];
    for h in 0..n_horiz {
        let row = &nums[cd_start + h * n_vert..cd_start + (h + 1) * n_vert];
        for (i, &c) in row.iter().enumerate() {
            avg_cd[i] += c.max(0.0) * mult;
        }
    }
    for c in &mut avg_cd {
        *c /= n_horiz as f32;
    }
    let peak_cd = avg_cd.iter().copied().fold(0.0f32, f32::max);
    if peak_cd <= 1e-5 {
        return Err("IES candela table has zero peak intensity".into());
    }
    let norm_cd: Vec<f32> = avg_cd.iter().map(|&c| (c / peak_cd).clamp(0.0, 1.0)).collect();
    let beam_half = lerp_angle_crossing(v_angles, &norm_cd, 0.5).unwrap_or(10.0).max(0.5);
    let field_half = lerp_angle_crossing(v_angles, &norm_cd, 0.1)
        .unwrap_or((beam_half * 1.45).min(89.0))
        .max(beam_half);

    let mut samples = Vec::with_capacity(PHOTOMETRY_LUT_SAMPLES);
    for i in 0..PHOTOMETRY_LUT_SAMPLES {
        let ang = field_half * (i as f32 / (PHOTOMETRY_LUT_SAMPLES - 1) as f32);
        let mut val = *norm_cd.last().unwrap_or(&0.0);
        if ang <= v_angles[0] {
            val = norm_cd[0];
        } else {
            for w in 0..v_angles.len() - 1 {
                if ang >= v_angles[w] && ang <= v_angles[w + 1] {
                    let span = (v_angles[w + 1] - v_angles[w]).max(1e-5);
                    let t = (ang - v_angles[w]) / span;
                    val = norm_cd[w] + (norm_cd[w + 1] - norm_cd[w]) * t;
                    break;
                }
            }
        }
        samples.push(val.clamp(0.0, 1.0));
    }
    let lumens = if lumens_per_lamp > 0.0 && mult > 0.0 {
        n_lamps * lumens_per_lamp * mult
    } else {
        let omega = integrate_lut_solid_angle(&samples, field_half.to_radians());
        peak_cd * omega
    };
    Ok(crate::model::PhotometryLut {
        samples,
        lumens,
        beam_angle_deg: beam_half * 2.0,
        field_angle_deg: field_half * 2.0,
        source_tag: "IESNA LM-63".to_string(),
    })
}

/// Synthesize a 64-sample normalized radial candela LUT from GDTF Beam/Emitter parameters.
#[allow(dead_code)]
pub fn synthesize_photometry(
    beam_deg: f32,
    field_deg: f32,
    lumens: f32,
    power: f32,
    source_tag: Option<&str>,
) -> crate::model::PhotometryLut {
    let beam = beam_deg.clamp(0.5, 175.0);
    let field = field_deg.max(beam).clamp(beam, 178.0);
    let ratio = (beam / field).clamp(0.15, 0.99);
    // Solve exp(-k * ratio^p) = 0.5 vs exp(-k * 1^p) = 0.1 -> ratio^p = ln(2)/ln(10) ~ 0.30103
    let derived_p = if (field - beam) > 0.25 {
        (0.30103_f32.ln() / ratio.ln()).clamp(1.2, 6.0)
    } else {
        power.clamp(1.2, 6.0)
    };
    let mut samples = Vec::with_capacity(PHOTOMETRY_LUT_SAMPLES);
    for i in 0..PHOTOMETRY_LUT_SAMPLES {
        let r = i as f32 / (PHOTOMETRY_LUT_SAMPLES - 1) as f32;
        let v = (-2.302_585_f32 * r.max(1e-4).powf(derived_p)).exp();
        samples.push(if i == 0 { 1.0 } else { v.clamp(0.0, 1.0) });
    }
    crate::model::PhotometryLut {
        samples,
        lumens: lumens.max(1.0),
        beam_angle_deg: beam,
        field_angle_deg: field,
        source_tag: source_tag.unwrap_or(DEFAULT_PHOTOMETRY_SOURCE_TAG).to_string(),
    }
}

/// Resolve or synthesize a `PhotometryLut` for a fixture `Profile`.
#[allow(dead_code)]
pub fn profile_photometry(
    profile: &Profile,
    beam_deg: f32,
    field_deg: f32,
    lumens: f32,
) -> crate::model::PhotometryLut {
    if let Some(lut) = &profile.photometry {
        if lut.samples.len() >= 2 {
            return lut.clone();
        }
    }
    let tag = if profile.luminous_flux_lm > 0.0 && !profile.gdtf_spec.is_empty() {
        Some("GDTF Beam/Emitter")
    } else {
        None
    };
    synthesize_photometry(beam_deg, field_deg, lumens, 2.0, tag)
}

/// Evaluate normalized radial intensity (`0..=1`) from a 64-sample LUT.
#[allow(dead_code)]
pub fn eval_photometry_lut(samples: &[f32], r_norm: f32) -> f32 {
    if samples.is_empty() || r_norm >= 1.0 {
        return 0.0;
    }
    let r = r_norm.clamp(0.0, 1.0);
    let pos = r * (samples.len() - 1) as f32;
    let i0 = (pos.floor() as usize).min(samples.len() - 1);
    let i1 = (i0 + 1).min(samples.len() - 1);
    let t = pos - i0 as f32;
    samples[i0] + (samples[i1] - samples[i0]) * t
}

/// Flux-conserving peak candela (`I_0 = Phi / Omega`) across zoom changes.
#[allow(dead_code)]
pub fn zoom_conserved_peak_candela(
    lut: &crate::model::PhotometryLut,
    current_field_deg: f32,
    current_lumens: f32,
) -> f32 {
    let half_rad = (current_field_deg * 0.5).clamp(0.25, 89.0).to_radians();
    let omega = integrate_lut_solid_angle(&lut.samples, half_rad);
    current_lumens.max(1.0) / omega
}

/// On-axis illuminance (`lux = I_0 / d^2`) at `distance_m` meters.
#[allow(dead_code)]
pub fn illuminance_lux_at_distance(
    lumens: f32,
    beam_deg: f32,
    field_deg: f32,
    distance_m: f32,
    lut: Option<&[f32]>,
) -> f32 {
    let d = distance_m.max(0.05);
    let half_rad = (field_deg.max(beam_deg) * 0.5).clamp(0.25, 89.0).to_radians();
    let omega = match lut {
        Some(s) if s.len() >= 2 => integrate_lut_solid_angle(s, half_rad),
        _ => 2.0 * PI * (1.0 - half_rad.cos()).max(1e-5),
    };
    let peak_cd = lumens.max(1.0) / omega;
    peak_cd / (d * d)
}
