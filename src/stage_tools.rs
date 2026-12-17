use crate::model::{v, Object, Show, Stage, V};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Artwork {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[u8; 3]>,
}

impl Artwork {
    pub fn load(path: &Path) -> Result<Self, String> {
        let img = image::ImageReader::open(path).map_err(|e| e.to_string())?
            .with_guessed_format().map_err(|e| e.to_string())?
            .decode().map_err(|e| e.to_string())?.thumbnail(1024, 1024).into_rgb8();
        Ok(Self { width: img.width() as usize, height: img.height() as usize, rgb: img.pixels().map(|p| p.0).collect() })
    }
    pub fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let ix = ((x.clamp(0., 1.) * self.width as f32) as usize).min(self.width - 1);
        let iy = ((y.clamp(0., 1.) * self.height as f32) as usize).min(self.height - 1);
        self.rgb[iy * self.width + ix]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content { #[default] Animated, Solid, Image, Video, Imag, Syphon, Off }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LedShape {
    #[default]
    Rectangle,
    Diamond,
    Triangle,
    TriangleDown,
    Hexagon,
    Circle,
    Arch,
    Chevron,
    Trapezoid,
}

impl LedShape {
    pub const ALL: [Self; 9] = [
        Self::Rectangle,
        Self::Diamond,
        Self::Triangle,
        Self::TriangleDown,
        Self::Hexagon,
        Self::Circle,
        Self::Arch,
        Self::Chevron,
        Self::Trapezoid,
    ];

    pub fn is_rectangle(&self) -> bool {
        *self == Self::Rectangle
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Diamond => "Diamond",
            Self::Triangle => "Triangle",
            Self::TriangleDown => "Triangle ↓",
            Self::Hexagon => "Hexagon",
            Self::Circle => "Circle",
            Self::Arch => "Arch",
            Self::Chevron => "Chevron",
            Self::Trapezoid => "Trapezoid",
        }
    }

    /// Strictly counter-clockwise normalized outline vertices in `[-0.5, 0.5] × [-0.5, 0.5]`.
    pub fn outline(self) -> Vec<[f32; 2]> {
        match self {
            Self::Rectangle => vec![[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]],
            Self::Diamond => vec![[0.0, -0.5], [0.5, 0.0], [0.0, 0.5], [-0.5, 0.0]],
            Self::Triangle => vec![[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]],
            Self::TriangleDown => vec![[0.0, -0.5], [0.5, 0.5], [-0.5, 0.5]],
            Self::Hexagon => vec![[0.0, -0.5], [0.5, -0.25], [0.5, 0.25], [0.0, 0.5], [-0.5, 0.25], [-0.5, -0.25]],
            Self::Circle => (0..24).map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 24.0;
                [0.5 * a.cos(), 0.5 * a.sin()]
            }).collect(),
            Self::Arch => {
                let mut pts = vec![[-0.5, -0.5], [0.5, -0.5]];
                for k in 0..=16 {
                    let a = k as f32 * std::f32::consts::PI / 16.0;
                    pts.push([0.5 * a.cos(), 0.5 * a.sin()]);
                }
                pts
            }
            Self::Chevron => vec![[-0.5, -0.5], [0.0, -0.08], [0.5, -0.5], [0.5, -0.02], [0.0, 0.5], [-0.5, -0.02]],
            Self::Trapezoid => vec![[-0.32, -0.5], [0.32, -0.5], [0.5, 0.5], [-0.5, 0.5]],
        }
    }

    /// CCW triangle indices referencing `self.outline()`.
    pub fn triangles(self) -> Vec<[usize; 3]> {
        match self {
            Self::Chevron => vec![[0, 1, 4], [0, 4, 5], [1, 2, 3], [1, 3, 4]],
            _ => {
                let n = self.outline().len();
                (1..n.saturating_sub(1)).map(|i| [0, i, i + 1]).collect()
            }
        }
    }

    /// UV triangle vertices (`[u, v]` in `[0, 1] × [0, 1]`, top-left origin) for GPU & WebGL rendering.
    pub fn uv_triangles(self) -> Vec<[f32; 2]> {
        let pts = self.outline();
        let tris = self.triangles();
        let mut out = Vec::with_capacity(tris.len() * 3);
        for [a, b, c] in tris {
            for i in [a, b, c] {
                let [px, py] = pts[i];
                out.push([px + 0.5, 0.5 - py]);
            }
        }
        out
    }

    pub fn contains_uv(self, u: f32, v: f32) -> bool {
        if self == Self::Rectangle {
            return (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
        }
        let px = u - 0.5;
        let py = 0.5 - v;
        let pts = self.outline();
        let edge = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0]);
        self.triangles().into_iter().any(|[i0, i1, i2]| {
            let (a, b, c) = (pts[i0], pts[i1], pts[i2]);
            edge(a, b) >= -1e-5 && edge(b, c) >= -1e-5 && edge(c, a) >= -1e-5
        })
    }

    pub fn clip_vertical(self, x: f32) -> Vec<(f32, f32)> {
        let pts = self.outline();
        let n = pts.len();
        let mut ys = Vec::new();
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if (a[0] <= x && b[0] > x) || (b[0] <= x && a[0] > x) {
                let t = (x - a[0]) / (b[0] - a[0]);
                ys.push(a[1] + t * (b[1] - a[1]));
            }
        }
        ys.sort_by(f32::total_cmp);
        ys.chunks_exact(2).map(|c| (c[0], c[1])).collect()
    }

    pub fn clip_horizontal(self, y: f32) -> Vec<(f32, f32)> {
        let pts = self.outline();
        let n = pts.len();
        let mut xs = Vec::new();
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            if (a[1] <= y && b[1] > y) || (b[1] <= y && a[1] > y) {
                let t = (y - a[1]) / (b[1] - a[1]);
                xs.push(a[0] + t * (b[0] - a[0]));
            }
        }
        xs.sort_by(f32::total_cmp);
        xs.chunks_exact(2).map(|c| (c[0], c[1])).collect()
    }

    pub fn area_fraction(self) -> f32 {
        let pts = self.outline();
        let n = pts.len();
        let mut sum = 0.0_f32;
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            sum += a[0] * b[1] - b[0] * a[1];
        }
        (sum * 0.5).abs()
    }

    pub fn paint_glyph(self, p: &eframe::egui::Painter, r: eframe::egui::Rect, col: eframe::egui::Color32) {
        let side = r.width().min(r.height()) * 0.92;
        let map = |[px, py]: [f32; 2]| eframe::egui::pos2(r.center().x + px * side, r.center().y - py * side);
        let pts: Vec<_> = self.outline().into_iter().map(map).collect();
        let fill = col.gamma_multiply(0.28);
        for [a, b, c] in self.triangles() {
            p.add(eframe::egui::Shape::convex_polygon(vec![pts[a], pts[b], pts[c]], fill, eframe::egui::Stroke::NONE));
        }
        if !pts.is_empty() {
            let mut closed = pts.clone();
            closed.push(pts[0]);
            p.add(eframe::egui::Shape::line(closed, eframe::egui::Stroke::new(1.5_f32, col)));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LedLayoutPreset {
    DiamondCenter,
    TrianglePrism,
    HexHoneycomb,
    CurvedArena,
    MainAndWings,
    EdmChevrons,
    PortalCircle,
    VerticalTotems,
}

impl LedLayoutPreset {
    pub const ALL: [Self; 8] = [
        Self::DiamondCenter,
        Self::TrianglePrism,
        Self::HexHoneycomb,
        Self::CurvedArena,
        Self::MainAndWings,
        Self::EdmChevrons,
        Self::PortalCircle,
        Self::VerticalTotems,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DiamondCenter => "Diamond Center",
            Self::TrianglePrism => "Triangle Prism",
            Self::HexHoneycomb => "Hex Honeycomb",
            Self::CurvedArena => "Curved Arena",
            Self::MainAndWings => "Arch + Wings",
            Self::EdmChevrons => "EDM Chevrons",
            Self::PortalCircle => "Portal + Floor",
            Self::VerticalTotems => "Vertical Totems",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::DiamondCenter => "Large center diamond LED flanked by angled diamond wings",
            Self::TrianglePrism => "Center upright triangle LED with inverted triangle wings",
            Self::HexHoneycomb => "Five interlocking hexagon LED panels across the upstage wall",
            Self::CurvedArena => "Five curved concave arena LED walls wrapping the stage",
            Self::MainAndWings => "Central arched LED wall with angled portrait side IMAG wings",
            Self::EdmChevrons => "Center diamond LED framed by paired angled chevron wings",
            Self::PortalCircle => "Circular centerpiece wall, trapezoid wings, and circular LED floor",
            Self::VerticalTotems => "Five staggered vertical LED totem columns",
        }
    }

    pub fn paint_glyph(self, p: &eframe::egui::Painter, r: eframe::egui::Rect, col: eframe::egui::Color32) {
        use eframe::egui::{pos2, vec2, Rect, Shape, Stroke};
        let fill = col.gamma_multiply(0.24);
        let st = Stroke::new(1.25_f32, col);
        let cx = r.center().x;
        let cy = r.center().y;
        let w = r.width().min(r.height() * 1.9);
        let h = r.height().min(w * 0.65);
        let draw_shape = |shape: LedShape, ox: f32, oy: f32, sx: f32, sy: f32| {
            let pts: Vec<_> = shape.outline().into_iter().map(|[x, y]| {
                pos2(cx + ox * w + x * sx * w, cy - oy * h - y * sy * h)
            }).collect();
            for [a, b, c] in shape.triangles() {
                p.add(Shape::convex_polygon(vec![pts[a], pts[b], pts[c]], fill, Stroke::NONE));
            }
            if !pts.is_empty() {
                let mut closed = pts;
                closed.push(closed[0]);
                p.add(Shape::line(closed, st));
            }
        };
        match self {
            Self::DiamondCenter => {
                draw_shape(LedShape::Diamond, -0.29, 0.0, 0.22, 0.56);
                draw_shape(LedShape::Diamond, 0.0, 0.0, 0.34, 0.84);
                draw_shape(LedShape::Diamond, 0.29, 0.0, 0.22, 0.56);
            }
            Self::TrianglePrism => {
                draw_shape(LedShape::TriangleDown, -0.29, 0.02, 0.24, 0.62);
                draw_shape(LedShape::Triangle, 0.0, 0.0, 0.36, 0.82);
                draw_shape(LedShape::TriangleDown, 0.29, 0.02, 0.24, 0.62);
            }
            Self::HexHoneycomb => {
                for (ox, oy) in [(0.0, 0.0), (-0.19, 0.16), (0.19, 0.16), (-0.34, -0.14), (0.34, -0.14)] {
                    draw_shape(LedShape::Hexagon, ox, oy, 0.20, 0.44);
                }
            }
            Self::CurvedArena => {
                for (ox, oy, sy) in [(-0.34, -0.06, 0.68), (-0.17, 0.0, 0.72), (0.0, 0.03, 0.76), (0.17, 0.0, 0.72), (0.34, -0.06, 0.68)] {
                    draw_shape(LedShape::Rectangle, ox, oy, 0.14, sy);
                }
            }
            Self::MainAndWings => {
                draw_shape(LedShape::Rectangle, -0.32, 0.0, 0.16, 0.72);
                draw_shape(LedShape::Arch, 0.0, 0.0, 0.38, 0.82);
                draw_shape(LedShape::Rectangle, 0.32, 0.0, 0.16, 0.72);
            }
            Self::EdmChevrons => {
                draw_shape(LedShape::Chevron, -0.35, -0.04, 0.18, 0.58);
                draw_shape(LedShape::Chevron, -0.20, 0.02, 0.20, 0.68);
                draw_shape(LedShape::Diamond, 0.0, 0.02, 0.24, 0.72);
                draw_shape(LedShape::Chevron, 0.20, 0.02, 0.20, 0.68);
                draw_shape(LedShape::Chevron, 0.35, -0.04, 0.18, 0.58);
            }
            Self::PortalCircle => {
                draw_shape(LedShape::Trapezoid, -0.30, 0.06, 0.20, 0.58);
                draw_shape(LedShape::Circle, 0.0, 0.10, 0.30, 0.68);
                draw_shape(LedShape::Trapezoid, 0.30, 0.06, 0.20, 0.58);
                let disc = Rect::from_center_size(pos2(cx, cy + h * 0.36), vec2(w * 0.36, h * 0.18));
                p.rect_filled(disc, 6, fill);
                p.rect_stroke(disc, 6, st, eframe::egui::StrokeKind::Inside);
            }
            Self::VerticalTotems => {
                for (ox, sy) in [(-0.34, 0.52), (-0.17, 0.68), (0.0, 0.84), (0.17, 0.68), (0.34, 0.52)] {
                    draw_shape(LedShape::Rectangle, ox, 0.0, 0.11, sy);
                }
            }
        }
    }
}

pub const CABINETS:[(&str,V);5]=[("500 × 500",v(0.5,0.5,0.08)),("500 × 1000",v(0.5,1.,0.08)),("960 × 960",v(0.96,0.96,0.12)),("640 × 480",v(0.64,0.48,0.09)),("600 × 337.5",v(0.6,0.3375,0.07))];
pub const PITCHES:[f32;9]=[1.9,2.6,2.9,3.9,4.8,5.9,6.6,8.,10.];
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub struct LedGrid{pub module:usize,pub cols:u16,pub rows:u16,pub pitch:f32}
impl Default for LedGrid{fn default()->Self{Self{module:0,cols:8,rows:4,pitch:3.9}}}
impl LedGrid {
    pub fn size(self)->V{let m=CABINETS[self.module].1;v(m.x*self.cols as f32,m.y*self.rows as f32,m.z)}
    pub fn resolution(self)->[u32;2]{let size=self.size();[size.x,size.y].map(|n|(n*1000./self.pitch).round() as u32)}
    pub fn valid(self)->bool{self.module<CABINETS.len()&&(1..=80).contains(&self.cols)&&(1..=40).contains(&self.rows)&&PITCHES.contains(&self.pitch)}
}
fn default_true() -> bool { true }
fn is_true(v: &bool) -> bool { *v }
fn default_one_f32() -> f32 { 1.0 }
fn is_one_f32(v: &f32) -> bool { (*v - 1.0).abs() < 1e-6 }
fn default_reflectance() -> f32 { 0.85 }
fn is_default_reflectance(v: &f32) -> bool { (*v - 0.85).abs() < 1e-6 }
fn default_imag_pos() -> [f32; 3] { [0., 2.2, 8.5] }
fn default_imag_target() -> [f32; 3] { [0., 1.8, 0.] }
fn default_imag_fov() -> f32 { 38. }
fn is_default_imag_pos(v: &[f32; 3]) -> bool { *v == default_imag_pos() }
fn is_default_imag_target(v: &[f32; 3]) -> bool { *v == default_imag_target() }
fn is_default_imag_fov(v: &f32) -> bool { *v == default_imag_fov() }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finish {
    pub content: Content,
    pub brightness: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    pub doorway: bool,
    pub rails:usize, pub handrail:bool, pub round:bool,
    pub audience:u16, pub modules:u8, pub splay:f32,
    #[serde(skip_serializing_if="Option::is_none")]pub led:Option<LedGrid>,
    #[serde(default,skip_serializing_if="LedShape::is_rectangle")]pub led_shape:LedShape,
    #[serde(skip_serializing_if="Option::is_none")]
    pub artwork: Option<Arc<Artwork>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub video_path: String,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub video_loop: bool,
    #[serde(default = "default_one_f32", skip_serializing_if = "is_one_f32")]
    pub video_speed: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video_sync_playhead: bool,
    #[serde(default = "default_imag_pos", skip_serializing_if = "is_default_imag_pos")]
    pub imag_cam_pos: [f32; 3],
    #[serde(default = "default_imag_target", skip_serializing_if = "is_default_imag_target")]
    pub imag_cam_target: [f32; 3],
    #[serde(default = "default_imag_fov", skip_serializing_if = "is_default_imag_fov")]
    pub imag_fov_deg: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub syphon_server: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
    #[serde(default = "default_reflectance", skip_serializing_if = "is_default_reflectance")]
    pub reflectance: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub non_occluding: bool,
}
impl Default for Finish {
    fn default() -> Self {
        Self {
            content: Content::Animated,
            brightness: 1.,
            locked: false,
            doorway: false,
            rails: 4,
            handrail: false,
            round: false,
            audience: 36,
            modules: 5,
            splay: 0.,
            led: None,
            led_shape: LedShape::Rectangle,
            artwork: None,
            video_path: String::new(),
            video_loop: true,
            video_speed: 1.0,
            video_sync_playhead: false,
            imag_cam_pos: default_imag_pos(),
            imag_cam_target: default_imag_target(),
            imag_fov_deg: default_imag_fov(),
            syphon_server: String::new(),
            mirror: false,
            reflectance: 0.85,
            group_id: None,
            text: String::new(),
            non_occluding: false,
        }
    }
}
impl Finish {
    pub fn valid(&self) -> bool {
        (0.0..=1.0).contains(&self.brightness)
            && (2..=4).contains(&self.rails)
            && (1..=5000).contains(&self.audience)
            && (1..=24).contains(&self.modules)
            && (0.0..=10.0).contains(&self.splay)
            && self.video_speed.is_finite()
            && (0.0..=8.0).contains(&self.video_speed)
            && self.imag_cam_pos.iter().chain(&self.imag_cam_target).all(|c| c.abs() <= 10000.)
            && (1.0..=179.0).contains(&self.imag_fov_deg)
            && !self.syphon_server.contains('\0')
            && self.reflectance.is_finite()
            && (0.0..=1.0).contains(&self.reflectance)
            && self.text.chars().count() <= 12
            && self.led.is_none_or(|g| g.valid())
            && self.artwork.as_ref().is_none_or(|a| {
                a.width > 0 && a.height > 0 && a.width <= 1024 && a.height <= 1024 && a.width * a.height == a.rgb.len()
            })
    }
}

pub fn is_performer_kind(kind: &str) -> bool {
    matches!(
        kind,
        "Drummer"
            | "Keyboardist"
            | "Guitarist"
            | "Bassist"
            | "Vocalist"
            | "Horn player"
            | "Full band"
            | "DJ booth + DJ"
            | "FOH operator"
    )
}

pub fn place(id: u32, kind: &str, mut size: V, s: &Stage, count: usize) -> Object {
    let n = count as f32;
    let side = if count % 2 == 0 { -1. } else { 1. };
    let pair = (count / 2) as f32;
    let (width, depth, deck) = (s.width, s.depth, s.height);
    let upstage = 1. - depth / 2.;
    let mut pos = match kind {
        "Truss" => v(-width / 2. + (n + 0.5) * size.x, s.rig, upstage),
        "Corner" => v(-(width + size.x) / 2. + n * 0.6, s.rig, upstage),
        "Tower" => v(side * (width / 2. + 0.5), size.y / 2., upstage + pair * 2.),
        "Truss ring" => v(n * (size.x + 1.), s.rig, 0.),
        "Goalpost truss" => v(0., size.y / 2., upstage + n * 2.0),
        "Arched roof truss" | "Gable roof truss" => v(0., size.y / 2., n * (size.z + 1.0)),
        "LED wall" => v(4.5 * n, deck + 1.6 + size.y / 2., 0.2 - depth / 2.),
        "LED floor" => v(0., size.y / 2., depth / 2. + size.z / 2. + 1.),
        "LED dance floor" => v(0., size.y / 2., depth / 2. + size.z / 2. + 1.5 + n * (size.z + 0.5)),
        "Case" => v(side * (width / 2. - 1. - pair * 1.4), deck + size.y / 2., 1.2 - depth / 2.),
        "Riser" => v(n * 2.5, deck + size.y / 2., -1.),
        "Speaker" | "Speaker on stand" | "Wedge monitor" | "Line array" | "Single subwoofer" | "Double subwoofer" =>
            v(side * (width / 2. + 0.6), size.y / 2., depth / 2. - 0.4 + pair * (size.z + 0.2)),
        "Side fill" => v(side * (width / 2. - 0.6), (if s.platform { deck } else { 0. }) + size.y / 2., -0.2 + pair * (size.z + 0.3)),
        "Illuminated letters" => v(0., size.y / 2., depth / 2. + size.z / 2. + 0.5 + n * 0.8),
        "Booth" => v(0., deck + size.y / 2., 0.5),
        "Audience" => v(0., size.y / 2., (depth + size.z) / 2. + 1.5),
        "Scaffold" => v(side * ((width + size.x) / 2. + 1. + pair * (size.x + 1.)), size.y / 2., 0.),
        "Hoist" => v(side * (width / 2. + 1.6), size.y / 2., upstage + pair * 3.),
        "Barrier" => v(0., size.y / 2., depth / 2. + 1.5 + n * 0.8),
        "Platform" => { size.y = deck.max(0.01); v(side * (width / 2. + 3. + pair * 6.), size.y / 2., 0.) }
        "Runway" => { size.y = deck.max(0.01); v(0., size.y / 2., depth / 2. + 4.) }
        "Round stage" => v(n * (size.x + 1.), size.y / 2., (depth + size.z) / 2. + 1.),
        "Floor plan" => v(0., 0.006, depth / 2.),
        "Pool" => v(side * (width / 2. + 8.), -0.7, depth / 2. + 6.),
        "Garden" => v(0., 0.015, depth / 2. + 8.),
        "Stairs" => { size.y = deck.max(0.2); size.z = step_count(size.y) as f32 * 0.28; v(side * (width / 2. - 1.2), size.y / 2., (depth + size.z) / 2.) }
        "L-stairs" => { size.y = deck.max(0.2); size.z = step_count(size.y) as f32 * 0.28 + 0.9; v(side * (width / 2. - 1.2), size.y / 2., (depth + size.z) / 2.) }
        "Double stairs" => { size.y = deck.max(0.2); size.z = step_count(size.y) as f32 * 0.28; v(0., size.y / 2., (depth + size.z) / 2. + n * 0.8) }
        "Pillar" => v(side * (width / 2. + 2. + pair * 4.), size.y / 2., depth / 2. + 2.),
        "Wall" => { size.x = width + 8.; v(0., 2., -depth / 2. - 1. - n * 0.5) }
        "Roof" => { size.x = width + 10.; size.z = depth + 16.; v(0., (s.rig + 1.5).max(5.) + 0.15, depth / 2.) }
        "Floor" => v(0., 0.01, depth / 2. + 5.),
        "Drape" => { size.x = width; v(0., deck + 2., 0.15 - depth / 2. + n * 0.3) }
        "Mirror ball" => v(n * 1.5 - if count == 0 { 0. } else { 0.75 }, (s.rig - 1.).max(2.5), depth / 2. + 3.),
        "Dance floor" => v(0., 0.025, depth / 2. + 4. + 6.5 * n),
        "Drummer" => v(n * 2.0, 0., -depth * 0.25),
        "Keyboardist" => v(side * (width * 0.25 + pair * 0.8), 0., -depth * 0.05),
        "Guitarist" => v(side * (width * 0.22 + pair * 0.8), 0., depth * 0.18),
        "Bassist" => v(-side * (width * 0.22 + pair * 0.8), 0., depth * 0.10),
        "Vocalist" => v(n * 1.2 - if count == 0 { 0. } else { 0.6 }, 0., depth * 0.30),
        "Horn player" => v(side * (width * 0.30 + pair * 0.7), 0., 0.),
        "Full band" => v(n * (size.x + 1.), 0., 0.),
        "DJ booth + DJ" => v(n * (size.x + 1.), 0., 0.5),
        "FOH operator" => v(n * (size.x + 1.), 0., depth / 2. + 6.0),
        _ => v(n * (size.x + 1.), size.y / 2., (depth + size.z) / 2. + 2.),
    };
    if is_performer_kind(kind) {
        let base_y = if s.platform && pos.x.abs() <= width / 2. && pos.z.abs() <= depth / 2. { deck } else { 0. };
        pos.y = base_y + size.y / 2.;
    }
    let color = match kind {
        "Truss" | "Tower" | "Truss ring" | "Corner" | "Goalpost truss" | "Arched roof truss" | "Gable roof truss" => [150, 160, 180],
        "LED wall" | "LED floor" | "LED dance floor" => [130, 72, 231],
        "Illuminated letters" => [245, 200, 96],
        "Wall" | "Roof" | "Floor plan" | "Dance floor" => [180, 185, 198],
        "Garden" => [52, 101, 76], "Pool" => [45, 113, 160],
        k if is_performer_kind(k) => [96, 108, 128],
        _ => [64, 70, 86],
    };
    let mut surface = Finish::default();
    if is_performer_kind(kind) {
        surface.non_occluding = true;
    }
    if kind == "Illuminated letters" {
        surface.text = "LUMORA".into();
    }
    Object {
        mvr_uuid: String::new(),
        mvr_layer: String::new(),
        mvr_class: String::new(),
        id,
        kind: kind.into(),
        name: kind.into(),
        pos,
        size,
        rot: V::default(),
        color,
        triangles: Arc::default(),
        surface,
    }
}

#[allow(dead_code)]
fn is_truss_rig_kind(kind: &str) -> bool {
    matches!(kind, "Truss" | "Goalpost truss" | "Arched roof truss" | "Gable roof truss")
}

#[allow(dead_code)]
fn is_moving_fixture_kind(kind: &str) -> bool {
    let lower = kind.to_ascii_lowercase();
    matches!(lower.as_str(), "beam" | "moving head" | "scanner")
}

/// Automatically rigs `fixture_ids` onto a target truss (or the widest overhead truss, falling back
/// to the stage rig height). Moving lights (`Beam`, `Moving head`, `Scanner`) are distributed along
/// the horizontal top bar; static/aux lights (`Wash`, `Spot`, `PAR`, `Strobe`, `Pixel bar`, etc.)
/// are mounted along the side legs / outer wings at `y >= max(1.2, stage.height + 1.2)`.
#[allow(dead_code)]
pub fn auto_rig_on_truss(show: &mut Show, fixture_ids: &[u32], truss_id: Option<u32>) -> Result<usize, String> {
    if fixture_ids.is_empty() {
        return Ok(0);
    }
    let target = match truss_id {
        Some(tid) => Some(
            show.stage
                .objects
                .iter()
                .find(|o| o.id == tid)
                .ok_or_else(|| format!("Truss object #{tid} not found."))?
                .clone(),
        ),
        None => show
            .stage
            .objects
            .iter()
            .filter(|o| is_truss_rig_kind(&o.kind))
            .max_by(|a, b| {
                let top = |o: &Object| if o.kind == "Truss" { o.pos.y } else { o.pos.y + o.size.y * 0.5 };
                a.size.x.total_cmp(&b.size.x).then_with(|| top(a).total_cmp(&top(b)))
            })
            .cloned(),
    };

    let (cx, cz, span_x, moving_y, yaw) = if let Some(ref obj) = target {
        let truss_y = if obj.kind == "Truss" { obj.pos.y } else { obj.pos.y + obj.size.y * 0.5 };
        (obj.pos.x, obj.pos.z, obj.size.x.max(1.0), truss_y - 0.30, obj.rot.y)
    } else {
        (0.0, 1.0 - show.stage.depth * 0.5, (show.stage.width * 0.85).max(2.0), show.stage.rig - 0.35, 0.0)
    };

    let mut moving_ids = Vec::new();
    let mut aux_ids = Vec::new();
    for &fid in fixture_ids {
        let Some(f) = show.fixtures.iter().find(|f| f.id == fid) else { continue };
        let kind = show.profiles.get(f.profile).map(|p| p.kind.as_str()).unwrap_or("");
        if is_moving_fixture_kind(kind) {
            moving_ids.push(fid);
        } else {
            aux_ids.push(fid);
        }
    }

    let usable_span = if span_x >= 0.6 { span_x - 0.6 } else { span_x * 0.8 };
    let moving_count = moving_ids.len();
    for (i, fid) in moving_ids.iter().enumerate() {
        let lx = if moving_count <= 1 {
            0.0
        } else {
            (i as f32 / (moving_count - 1) as f32 - 0.5) * usable_span
        };
        let offset = v(lx, 0.0, 0.0).rotate(v(0.0, yaw, 0.0));
        if let Some(f) = show.fixtures.iter_mut().find(|f| f.id == *fid) {
            f.pos = v(cx + offset.x, moving_y, cz + offset.z);
            f.rot = v(0.0, yaw, 0.0);
        }
    }

    let min_y = (show.stage.height + 1.2).max(1.2);
    let max_y = (moving_y - 0.35).max(min_y);
    let wing_x = (span_x * 0.5).max(1.0);
    let aux_count = aux_ids.len();
    for (i, fid) in aux_ids.iter().enumerate() {
        let is_right = i % 2 == 1;
        let side = if is_right { 1.0 } else { -1.0 };
        let per_side = if is_right { aux_count / 2 } else { aux_count.div_ceil(2) };
        let slot = i / 2;
        let t = if per_side <= 1 { 0.5 } else { slot as f32 / (per_side - 1) as f32 };
        let y = (min_y + t * (max_y - min_y)).max(min_y);
        let offset = v(side * wing_x, 0.0, 0.0).rotate(v(0.0, yaw, 0.0));
        if let Some(f) = show.fixtures.iter_mut().find(|f| f.id == *fid) {
            f.pos = v(cx + offset.x, y, cz + offset.z);
            f.rot = v(0.0, yaw, 0.0);
        }
    }

    Ok(moving_count + aux_count)
}

#[allow(dead_code)]
fn snap_family(kind: &str) -> Option<u8> {
    match kind {
        "Truss" | "Goalpost truss" => Some(1),
        "Barrier" => Some(2),
        _ => None,
    }
}

#[allow(dead_code)]
fn snap_endpoints(kind: &str, center: V, size: V, rot: V) -> [V; 2] {
    let anchor = if kind == "Goalpost truss" {
        v(center.x, center.y + size.y * 0.5, center.z)
    } else {
        center
    };
    let half = v(size.x * 0.5, 0.0, 0.0).rotate(rot);
    [anchor - half, anchor + half]
}

/// Snaps a dragged `"Truss"`, `"Goalpost truss"`, or `"Barrier"` object's endpoints within `0.35m`
/// to another same-family object's endpoints (supporting both end-to-end and 90° L-junctions).
#[allow(dead_code)]
pub fn magnetic_snap_object(stage: &Stage, obj_id: u32, pos: V) -> V {
    let Some(me) = stage.objects.iter().find(|o| o.id == obj_id) else {
        return pos;
    };
    let Some(fam) = snap_family(&me.kind) else {
        return pos;
    };
    let my_eps = snap_endpoints(&me.kind, pos, me.size, me.rot);
    let mut best_dist = 0.35_f32;
    let mut best_delta: Option<V> = None;

    for other in &stage.objects {
        if other.id == obj_id || snap_family(&other.kind) != Some(fam) {
            continue;
        }
        let other_eps = snap_endpoints(&other.kind, other.pos, other.size, other.rot);
        for &my_ep in &my_eps {
            for &other_ep in &other_eps {
                let delta = other_ep - my_ep;
                let dist = delta.len();
                if dist <= best_dist {
                    best_dist = dist;
                    best_delta = Some(delta);
                }
            }
        }
    }

    match best_delta {
        Some(delta) => pos + delta,
        None => pos,
    }
}

pub fn step_count(height: f32) -> usize { ((height / 0.18 - 0.001).ceil() as usize).clamp(1, 150) }

impl Show {
    pub fn add_hall(&mut self, width: f32, depth: f32, height: f32) -> Result<u32, String> {
        if self.stage.objects.len() + 5 > 300 { return Err("The hall needs five free scenery slots.".into()); }
        if !(4.0..=120.).contains(&width) || !(4.0..=120.).contains(&depth) || !(2.2..=25.).contains(&height) {
            return Err("Choose a hall 4–120 m wide and deep, and 2.2–25 m high.".into());
        }
        let rear = -self.stage.depth / 2. - 1.125;
        let mid = rear + depth / 2.;
        let first = self.next_id;
        for (name, pos, size, yaw) in [
            ("Rear wall", v(0., height/2., rear), v(width+0.25,height,0.25), 0.),
            ("Entrance wall", v(0., height/2., rear+depth), v(width+0.25,height,0.25), 0.),
            ("Left wall", v(-width/2.,height/2.,mid), v(depth,height,0.25), 90.),
            ("Right wall", v(width/2.,height/2.,mid), v(depth,height,0.25), 90.),
            ("Hall ceiling", v(0.,height+0.15,mid), v(width+0.25,0.3,depth+0.25), 0.),
        ] {
            let id = self.id();
            let mut obj = place(id, if name == "Hall ceiling" { "Roof" } else { "Wall" }, size, &self.stage, 0);
            obj.name = name.into(); obj.pos = pos; obj.size = size; obj.rot.y = yaw;
            obj.surface.doorway = name == "Entrance wall";
            self.stage.objects.push(obj);
        }
        Ok(first)
    }

    pub fn add_led_layout(&mut self, layout: LedLayoutPreset, replace_existing: bool) -> Result<Vec<u32>, String> {
        let w = self.stage.width;
        let d = self.stage.depth;
        let deck = self.stage.height;
        let rig = self.stage.rig;
        let avail_h = (rig - deck).max(2.5);
        let upstage_z = -d * 0.5 + 0.55;
        let mid_y = deck + avail_h * 0.52;

        type Spec = (bool, &'static str, V, V, V, [u8; 3], LedShape);
        let cyan = [86, 200, 245];
        let amber = [245, 165, 36];
        let indigo = [110, 92, 235];
        let rose = [240, 95, 190];

        let specs: Vec<Spec> = match layout {
            LedLayoutPreset::DiamondCenter => vec![
                (false, "Center Diamond LED", v(0., mid_y, upstage_z), v(w * 0.36, avail_h * 0.76, 0.12), V::default(), amber, LedShape::Diamond),
                (false, "Wing Diamond LED L", v(-w * 0.31, mid_y, upstage_z + 0.45), v(w * 0.24, avail_h * 0.52, 0.10), v(0., 16., 0.), cyan, LedShape::Diamond),
                (false, "Wing Diamond LED R", v(w * 0.31, mid_y, upstage_z + 0.45), v(w * 0.24, avail_h * 0.52, 0.10), v(0., -16., 0.), cyan, LedShape::Diamond),
            ],
            LedLayoutPreset::TrianglePrism => vec![
                (false, "Center Prism LED", v(0., mid_y, upstage_z), v(w * 0.38, avail_h * 0.74, 0.12), V::default(), cyan, LedShape::Triangle),
                (false, "Wing Prism LED L", v(-w * 0.30, mid_y + avail_h * 0.04, upstage_z + 0.4), v(w * 0.26, avail_h * 0.56, 0.10), v(0., 14., 0.), indigo, LedShape::TriangleDown),
                (false, "Wing Prism LED R", v(w * 0.30, mid_y + avail_h * 0.04, upstage_z + 0.4), v(w * 0.26, avail_h * 0.56, 0.10), v(0., -14., 0.), indigo, LedShape::TriangleDown),
            ],
            LedLayoutPreset::HexHoneycomb => {
                let hex_sz = v(w * 0.20, avail_h * 0.42, 0.10);
                vec![
                    (false, "Hex Center LED", v(0., mid_y, upstage_z), hex_sz, V::default(), amber, LedShape::Hexagon),
                    (false, "Hex Upper L", v(-w * 0.22, mid_y + avail_h * 0.16, upstage_z + 0.18), hex_sz, v(0., 8., 0.), cyan, LedShape::Hexagon),
                    (false, "Hex Upper R", v(w * 0.22, mid_y + avail_h * 0.16, upstage_z + 0.18), hex_sz, v(0., -8., 0.), cyan, LedShape::Hexagon),
                    (false, "Hex Outer L", v(-w * 0.35, mid_y - avail_h * 0.10, upstage_z + 0.48), hex_sz, v(0., 18., 0.), indigo, LedShape::Hexagon),
                    (false, "Hex Outer R", v(w * 0.35, mid_y - avail_h * 0.10, upstage_z + 0.48), hex_sz, v(0., -18., 0.), indigo, LedShape::Hexagon),
                ]
            }
            LedLayoutPreset::CurvedArena => {
                [-30.0_f32, -15., 0., 15., 30.].into_iter().enumerate().map(|(i, deg)| {
                    let frac = (i as f32 - 2.0) / 2.0;
                    let col = if i == 2 { amber } else { cyan };
                    (
                        false,
                        match i { 0 => "Arena LED Far L", 1 => "Arena LED Inner L", 2 => "Arena LED Center", 3 => "Arena LED Inner R", _ => "Arena LED Far R" },
                        v(frac * w * 0.38, mid_y, upstage_z + frac * frac * 0.85),
                        v(w * 0.17, avail_h * 0.72, 0.10),
                        v(0., -deg, 0.),
                        col,
                        LedShape::Rectangle,
                    )
                }).collect()
            }
            LedLayoutPreset::MainAndWings => vec![
                (false, "Main Arch LED", v(0., mid_y, upstage_z), v(w * 0.46, avail_h * 0.78, 0.12), V::default(), indigo, LedShape::Arch),
                (false, "IMAG Wing L", v(-w * 0.35, mid_y, upstage_z + 0.65), v(w * 0.18, avail_h * 0.66, 0.10), v(0., 20., 0.), cyan, LedShape::Rectangle),
                (false, "IMAG Wing R", v(w * 0.35, mid_y, upstage_z + 0.65), v(w * 0.18, avail_h * 0.66, 0.10), v(0., -20., 0.), cyan, LedShape::Rectangle),
            ],
            LedLayoutPreset::EdmChevrons => vec![
                (false, "EDM Center Diamond", v(0., mid_y, upstage_z), v(w * 0.28, avail_h * 0.62, 0.12), V::default(), rose, LedShape::Diamond),
                (false, "EDM Chevron Inner L", v(-w * 0.22, mid_y, upstage_z + 0.25), v(w * 0.20, avail_h * 0.60, 0.10), v(0., 12., 0.), cyan, LedShape::Chevron),
                (false, "EDM Chevron Inner R", v(w * 0.22, mid_y, upstage_z + 0.25), v(w * 0.20, avail_h * 0.60, 0.10), v(0., -12., 0.), cyan, LedShape::Chevron),
                (false, "EDM Chevron Outer L", v(-w * 0.38, mid_y - avail_h * 0.05, upstage_z + 0.60), v(w * 0.18, avail_h * 0.52, 0.10), v(0., 24., 0.), amber, LedShape::Chevron),
                (false, "EDM Chevron Outer R", v(w * 0.38, mid_y - avail_h * 0.05, upstage_z + 0.60), v(w * 0.18, avail_h * 0.52, 0.10), v(0., -24., 0.), amber, LedShape::Chevron),
            ],
            LedLayoutPreset::PortalCircle => {
                let disc = (avail_h * 0.76).min(w * 0.42);
                vec![
                    (false, "Portal Circle LED", v(0., mid_y + avail_h * 0.04, upstage_z), v(disc, disc, 0.12), V::default(), cyan, LedShape::Circle),
                    (false, "Portal Wing L", v(-w * 0.33, mid_y, upstage_z + 0.45), v(w * 0.22, avail_h * 0.62, 0.10), v(0., 16., 0.), indigo, LedShape::Trapezoid),
                    (false, "Portal Wing R", v(w * 0.33, mid_y, upstage_z + 0.45), v(w * 0.22, avail_h * 0.62, 0.10), v(0., -16., 0.), indigo, LedShape::Trapezoid),
                    (true, "Portal Floor Disc", v(0., deck + 0.03, 0.15 * d), v(w * 0.34, 0.06, d * 0.44), V::default(), amber, LedShape::Circle),
                ]
            }
            LedLayoutPreset::VerticalTotems => {
                [(-0.39_f32, 0.52_f32), (-0.20, 0.66), (0.0, 0.80), (0.20, 0.66), (0.39, 0.52)]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (xf, hf))| (
                        false,
                        match i { 0 => "Totem LED 1", 1 => "Totem LED 2", 2 => "Totem LED 3", 3 => "Totem LED 4", _ => "Totem LED 5" },
                        v(xf * w, deck + avail_h * hf * 0.5 + 0.15, upstage_z + (xf.abs() * 0.8)),
                        v(w * 0.11, avail_h * hf, 0.10),
                        v(0., -xf * 24., 0.),
                        if i == 2 { amber } else { cyan },
                        LedShape::Rectangle,
                    ))
                    .collect()
            }
        };

        let kept = if replace_existing {
            self.stage.objects.iter().filter(|o| !matches!(o.kind.as_str(), "LED wall" | "LED floor")).count()
        } else {
            self.stage.objects.len()
        };
        if kept + specs.len() > 300 {
            return Err("Adding that LED layout exceeds the 300 scenery object limit.".into());
        }
        if replace_existing {
            self.stage.objects.retain(|o| !matches!(o.kind.as_str(), "LED wall" | "LED floor"));
        }

        let mut ids = Vec::with_capacity(specs.len());
        for (floor, name, pos, size, rot, color, shape) in specs {
            let id = self.id();
            let kind = if floor { "LED floor" } else { "LED wall" };
            let clamped = v(size.x.max(0.1), size.y.max(0.02), size.z.max(0.04));
            let mut obj = place(id, kind, clamped, &self.stage, 0);
            obj.name = name.into();
            obj.pos = pos;
            obj.size = clamped;
            obj.rot = rot;
            obj.color = color;
            obj.surface.led_shape = shape;
            self.stage.objects.push(obj);
            ids.push(id);
        }
        Ok(ids)
    }
}

use crate::{desk::{Desk, FileAction}, style::{primary, small}, ui_kit};
use eframe::egui::{self, RichText, ScrollArea, Window};

impl Desk {
    pub fn led_layout_picker(&mut self, ui: &mut egui::Ui) {
        ui_kit::switch(ui, &mut self.led_layout_replace, "Replace existing LEDs");
        ui.add_space(4.);
        let avail = ui.available_width().max(150.0);
        let cols = if avail >= 175.0 { 2 } else { 1 };
        let gap = 4.0_f32;
        let tile_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(82.0);
        let tile_size = egui::vec2(tile_w, 48.0);
        let mut chosen = None;
        for row in LedLayoutPreset::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &layout in row {
                    if ui_kit::glyph_tile(ui, tile_size, layout.label(), false, layout.tip(), |p, r, c| layout.paint_glyph(p, r, c)).clicked() {
                        chosen = Some(layout);
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(layout) = chosen {
            match self.show.add_led_layout(layout, self.led_layout_replace) {
                Ok(ids) => {
                    if let Some(&first) = ids.first() {
                        self.select(first, false);
                    }
                    self.geometry_revision = self.geometry_revision.wrapping_add(1);
                    self.force_redraw = true;
                    self.led_layout_open = false;
                    self.notify(format!("Added {} ({} LED panels).", layout.label(), ids.len()), false);
                }
                Err(e) => self.notify(e, true),
            }
        }
    }

    pub fn stage_dialogs(&mut self, ctx: &egui::Context) {
        if self.led_layout_open {
            let mut open = true;
            Window::new("LED stage layouts").open(&mut open).collapsible(false).default_width(360.).show(ctx, |ui| {
                small(ui, "Insert pre-arranged shaped LED screens scaled to your stage.");
                ui.add_space(4.);
                self.led_layout_picker(ui);
            });
            self.led_layout_open &= open;
        }
        if self.hall_open {
            let mut open=true;
            Window::new("Build a venue").open(&mut open).collapsible(false).show(ctx, |ui| {
                for (label, i, range) in [("Width",0,4.0..=120.),("Depth",1,4.0..=120.),("Ceiling height",2,2.2..=25.)] {
                    ui.horizontal(|ui| {ui.label(label);ui.add(egui::DragValue::new(&mut self.hall[i]).range(range).suffix(" m").speed(0.1));});
                }
                if primary(ui,"Add walls and ceiling").clicked() {
                    match self.show.add_hall(self.hall[0],self.hall[1],self.hall[2]) {
                        Ok(id)=>{self.select(id,false);self.hall_open=false;self.cutaway=true;self.notify("Venue added. Use View to show the walls and roof.",false);}
                        Err(e)=>self.notify(e,true),
                    }
                }
            });
            self.hall_open &= open;
        }
        if !self.library_open {return}
        let mut open=true;
        Window::new("Fixture library").open(&mut open).default_size([860.,560.]).min_width(640.).max_height((ctx.screen_rect().height()-60.).clamp(420.,680.)).show(ctx,|ui|{
            let Some(library)=&self.library else{return};
            ui.horizontal(|ui|{ui.label(RichText::new("Fixture library").strong().size(16.));
                small(ui,format!("{} fixtures · {} brands · works offline",library.entries.len(),library.brands));});
            ui.horizontal(|ui|{
                ui.add(egui::TextEdit::singleline(&mut self.library_query).desired_width((ui.available_width()-150.).max(200.)).hint_text("Brand or model: shehds beam, uking par, betopper, chauvet…"));
                ui.label("Channels").on_hover_text("Only fixtures with a mode of exactly this many channels (any = no filter)");
                ui.add(egui::DragValue::new(&mut self.library_channels).range(0..=96).custom_formatter(|n,_|if n==0.{"any".into()}else{format!("{n}")}));
            });
            ui.horizontal_wrapped(|ui|{
                if ui.selectable_label(self.library_kind.is_none(),"All").clicked(){self.library_kind=None;}
                for (id,label) in crate::catalog::TYPES{let on=self.library_kind==Some(id);
                    if ui.selectable_label(on,label).clicked(){self.library_kind=if on{None}else{Some(id)};}}
            });
            let channels=(self.library_channels>0).then_some(self.library_channels as usize);
            let hits=library.search(&self.library_query,self.library_kind,channels);
            let mut chosen=None;let mut use_mode=None;
            ui.separator();
            let body_h=((ctx.screen_rect().height()-60.).clamp(420.,680.)-250.).max(170.);
            ui.horizontal_top(|ui|{
                ui.vertical(|ui|{ui.set_width(330.);
                    small(ui,if hits.len()>300{format!("Showing 300 of {} matches — type more to narrow it down",hits.len())}else{format!("{} matches",hits.len())});
                    let shown=&hits[..hits.len().min(300)];
                    ScrollArea::vertical().id_salt("library_results").max_height(body_h).auto_shrink([false,false]).show_rows(ui,34.,shown.len(),|ui,range|{
                        for row in range{let i=shown[row];let e=&library.entries[i];
                            let modes=e.modes.iter().map(|n|n.to_string()).collect::<Vec<_>>().join(" / ");
                            let text=format!("{} {}\n{} · {} · {} ch",e.brand,e.model,crate::catalog::type_label(&e.kind),crate::catalog::source_label(&e.src),modes);
                            if ui.add_sized([320.,32.],egui::SelectableLabel::new(self.library_pick==Some(i),RichText::new(text).size(12.))).clicked(){chosen=Some(i)}
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui|{
                    match self.library_pick.and_then(|i|library.entries.get(i)){
                        None=>{ui.label(RichText::new("How to find your fixture").strong());
                            ui.label("1. Search for the brand or model written on its label or manual.");
                            ui.label("2. Don't know the brand? Set Channels to the count in the manual (for example 9CH or d-009): every similar fixture appears.");
                            ui.label("3. Compare the channel list with the manual and use the mode that matches.");}
                        Some(e)=>{
                            ui.label(RichText::new(format!("{} {}",e.brand,e.model)).strong().size(15.));
                            small(ui,format!("{} · {}",crate::catalog::type_label(&e.kind),crate::catalog::source_label(&e.src)));
                            ui.label("Pick the same mode your fixture is set to (the channel count on its display).");
                            let text=ui.visuals().text_color();
                            ScrollArea::vertical().id_salt("library_modes").max_height(body_h-60.).auto_shrink([false,false]).show(ui,|ui|for (k,p) in self.library_modes.iter().enumerate(){
                                let matched=channels==Some(p.channels.len());let open_mode=self.library_mode==Some(k);
                                let title=RichText::new(format!("{:>3} ch   {}",p.channels.len(),p.name)).color(if matched&&!open_mode{crate::style::INFO}else{text});
                                if ui.selectable_label(open_mode,title).clicked(){self.library_mode=if open_mode{None}else{Some(k)};}
                                if open_mode{ui.indent(("mode",k),|ui|{
                                    for (n,attr) in p.channels.iter().enumerate(){let label=p.labels.get(n).filter(|l|*l!=attr).cloned().unwrap_or_else(||friendly(attr).to_string());
                                        ui.label(RichText::new(format!("{:>2}. {label}",n+1)).size(12.));}
                                    if primary(ui,"Use this mode").clicked(){use_mode=Some(k)}
                                });}
                            });
                        }
                    }
                });
            });
            ui.separator();
            let sources=library.sources.join(" · ");
            ui.horizontal(|ui|{
                if ui.button("Import file (.gdtf, .qxf, OFL .json)…").on_hover_text("Fixture files from the manufacturer's site (GDTF) or QLC+").clicked(){self.ask_file(FileAction::Import);}
                small(ui,format!("Data: {sources}"));
            });
            if let Some(i)=chosen{self.library_pick=Some(i);self.library_mode=None;
                let library=self.library.as_ref().unwrap();
                match library.modes(i){Ok(m)=>{self.library_mode=channels.and_then(|n|m.iter().position(|p|p.channels.len()==n));self.library_modes=m},Err(e)=>{self.library_modes.clear();self.notify(e,true);}}}
            if let Some(i)=use_mode{let p=self.library_modes[i].clone();self.patch_name=p.kind.clone();
                self.patch_profile=if let Some(k)=self.show.profiles.iter().position(|existing|existing==&p){k}else{self.show.profiles.push(p.clone());self.show.profiles.len()-1};
                self.notify(format!("Added to your profiles: {}",p.name),false);
                self.library_open=false;self.patch_dialog();
            }
        });
        self.library_open &= open;
    }

    pub fn surface_controls(&mut self,ui:&mut egui::Ui,id:u32) {
        let mut open_layouts=false;
        let mut ask_art=false;
        let tr = |key| crate::i18n::tr(self.lang, key);
        let shared_camera = self.show.stage.objects.iter()
            .find(|o| matches!(o.kind.as_str(), "LED wall" | "LED floor")
                && o.surface.content == Content::Imag && o.surface.brightness > 0.)
            .map(|o| (o.surface.imag_cam_pos, o.surface.imag_cam_target, o.surface.imag_fov_deg));
        let mut camera_edit = None;
        {
            let Some(obj)=self.show.stage.objects.iter_mut().find(|o|o.id==id) else{return};
            ui_kit::switch(ui,&mut obj.surface.locked,"Lock position and size");
            if obj.kind=="Wall"{ui_kit::switch(ui,&mut obj.surface.doorway,"Entrance opening");}
            if obj.kind=="Audience"{ui.add(egui::DragValue::new(&mut obj.surface.audience).range(1..=5000).suffix(" people"));}
            if obj.kind=="Line array"{ui.horizontal_wrapped(|ui|{
                ui.add(egui::DragValue::new(&mut obj.surface.modules).range(1..=24).suffix(" cabinets"));
                ui.add(egui::DragValue::new(&mut obj.surface.splay).range(0.0..=10.0).suffix("° splay"));
            });}
            let screen=matches!(obj.kind.as_str(),"LED wall"|"LED floor"|"LED dance floor");
            if matches!(obj.kind.as_str(),"Pool"|"Pillar"){ui_kit::switch(ui,&mut obj.surface.round,"Round footprint");}
            if matches!(obj.kind.as_str(),"Stairs"|"L-stairs"|"Double stairs"){ui_kit::switch(ui,&mut obj.surface.handrail,"Handrails");}
            if is_performer_kind(&obj.kind){ui_kit::switch(ui,&mut obj.surface.non_occluding,"Beams pass through");}
            if obj.kind=="Illuminated letters"{
                ui.horizontal(|ui|{
                    ui.label("Text");
                    if ui.add(egui::TextEdit::singleline(&mut obj.surface.text).char_limit(12).desired_width(140.)).changed() {
                        if obj.surface.text.chars().count()>12{obj.surface.text=obj.surface.text.chars().take(12).collect();}
                    }
                });
                let br_label=format!("{}%",(obj.surface.brightness*100.).round() as i32);
                ui_kit::slider(ui,"Brightness",&mut obj.surface.brightness,0.0..=1.0,&br_label);
            }
            if matches!(obj.kind.as_str(),"Truss"|"Tower"|"Truss ring"|"Corner"|"Goalpost truss"|"Arched roof truss"|"Gable roof truss"){
                ui.add_enabled_ui(!obj.surface.locked,|ui|ui_kit::disclosure(ui,("truss_const",id),"Truss construction",None,false,|ui|{
                    ui_kit::segmented(ui,("truss_rails",id),&mut obj.surface.rails,&[(4,"Square","4-chord box truss"),(3,"Triangular","3-chord triangle truss"),(2,"Ladder","2-chord ladder truss")]);
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui|{ui.label("Section");for section in [0.22,0.29,0.4]{if ui.button(format!("{} cm",(section*100.) as u32)).clicked(){
                        match obj.kind.as_str(){"Truss"=>{obj.size.y=section;obj.size.z=section},"Tower"=>{obj.size.x=section;obj.size.z=section},"Corner"=>obj.size=v(section,section,section),_=>obj.size.y=section}
                    }}});
                    if obj.kind=="Truss"{ui.horizontal_wrapped(|ui|{ui.label("Length");for n in 1..=8{let length=n as f32*0.5;if ui.small_button(format!("{length} m")).clicked(){obj.size.x=length;}}});}
                }));
            }
            if screen {
                ui.add_space(4.);
                ui_kit::section(ui,"LED SHAPE",|ui|{
                    ui.add_enabled_ui(!obj.surface.locked,|ui|{
                        let avail=ui.available_width().max(130.0);
                        let cols=3;
                        let gap=4.0_f32;
                        let tile_w=((avail-gap*(cols-1) as f32)/cols as f32).max(40.0);
                        let tile_size=egui::vec2(tile_w,44.0);
                        for row in LedShape::ALL.chunks(cols){
                            ui.horizontal(|ui|{
                                ui.spacing_mut().item_spacing.x=gap;
                                for &shape in row{
                                    let on=obj.surface.led_shape==shape;
                                    if ui_kit::glyph_tile(ui,tile_size,shape.label(),on,shape.label(),|p,r,c|shape.paint_glyph(p,r,c)).clicked(){
                                        obj.surface.led_shape=shape;
                                    }
                                }
                            });
                            ui.add_space(gap);
                        }
                    });
                });
                ui.add_space(4.);
                ui_kit::section(ui,tr("Display"),|ui|{
                    let options = [
                        (Content::Animated, tr("Animated visual")),
                        (Content::Solid, tr("Solid color")),
                        (Content::Image, tr("Artwork image")),
                        (Content::Video, tr("Video")),
                        (Content::Imag, tr("IMAG camera")),
                        (Content::Syphon, "Syphon"),
                        (Content::Off, tr("Off")),
                    ];
                    let old = obj.surface.content;
                    egui::ComboBox::from_id_salt(("screen_content", id))
                        .width(ui.available_width())
                        .selected_text(options.iter().find(|(value, _)| *value == old).unwrap().1)
                        .show_ui(ui, |ui| {
                            for (value, label) in options {
                                if obj.kind == "LED dance floor" && matches!(value, Content::Imag | Content::Syphon) { continue; }
                                ui.selectable_value(&mut obj.surface.content, value, label);
                            }
                        });
                    ui.add_space(4.);
                    let br_label=format!("{}%",(obj.surface.brightness*100.).round() as i32);
                    ui_kit::slider(ui,tr("Brightness"),&mut obj.surface.brightness,0.0..=1.0,&br_label);
                    if obj.surface.content==Content::Video {
                        ui.add_space(4.);
                        ui.add(egui::TextEdit::singleline(&mut obj.surface.video_path).hint_text(tr("Video/GIF/WebP path…")));
                        ui_kit::switch(ui,&mut obj.surface.video_loop,tr("Loop media"));
                        let spd_label=format!("{:.2}x",obj.surface.video_speed);
                        ui_kit::slider(ui,tr("Speed"),&mut obj.surface.video_speed,0.25..=4.0,&spd_label);
                    }
                    if obj.surface.content == Content::Imag {
                        let s = &obj.surface;
                        let (mut pos, mut target, mut fov) = shared_camera.unwrap_or((s.imag_cam_pos, s.imag_cam_target, s.imag_fov_deg));
                        let mut changed = old != Content::Imag;
                        for (label, xyz) in [(tr("Camera position (m)"), &mut pos), (tr("Target (m)"), &mut target)] {
                            ui.label(label);
                            ui.horizontal_wrapped(|ui| {
                                for (axis, value) in ["X ", "Y ", "Z "].into_iter().zip(xyz) {
                                    changed |= ui.add(egui::DragValue::new(value).prefix(axis).speed(0.05)
                                        .range(-10000.0..=10000.0).max_decimals(2)).changed();
                                }
                            });
                        }
                        let shown = format!("{fov:.1}°");
                        changed |= ui_kit::slider(ui, tr("Vertical FOV"), &mut fov, 1.0..=179.0, &shown);
                        if changed { camera_edit = Some((pos, target, fov)); }
                        small(ui, tr("All IMAG screens share this camera."));
                    } else if obj.surface.content == Content::Syphon {
                        let name = &mut obj.surface.syphon_server;
                        ui.add(egui::TextEdit::singleline(name).hint_text(tr("Server name")).desired_width(ui.available_width()));
                        #[cfg(target_os = "macos")]
                        {
                            let refresh = ui.small_button(tr("Refresh")).clicked();
                            let servers = crate::render::syphon_servers(refresh);
                            egui::ComboBox::from_id_salt(("syphon", id)).width(ui.available_width())
                                .selected_text(tr("Syphon servers")).show_ui(ui, |ui| {
                                    if servers.is_empty() { small(ui, tr("No servers found")); }
                                    for server in servers {
                                        if ui.selectable_label(*name == server, &server).clicked() { *name = server; }
                                    }
                                });
                            small(ui, tr("The first active Syphon screen feeds mapped LED bars."));
                        }
                        #[cfg(not(target_os = "macos"))]
                        small(ui, tr("Syphon requires macOS."));
                    } else {
                        ui.add_space(2.);
                        if ui_kit::button(ui,tr(if obj.surface.artwork.is_some(){"Change image…"}else{"Load image…"}),ui_kit::Prominence::Secondary).clicked(){ask_art=true;}
                    }
                });
                ui.add_space(4.);
                ui_kit::section(ui,"CABINETS",|ui|{
                    ui.add_enabled_ui(!obj.surface.locked,|ui|{
                        let previous_size=obj.surface.led.map(LedGrid::size);
                        let mut on=obj.surface.led.is_some();
                        if ui_kit::switch(ui,&mut on,"Build from LED cabinets").changed(){obj.surface.led=on.then(LedGrid::default);}
                        if let Some(g)=&mut obj.surface.led{
                            ui.add_space(3.);
                            egui::ComboBox::from_id_salt("led_cabinet").selected_text(CABINETS[g.module].0).show_ui(ui,|ui|for(i,(label,_))in CABINETS.iter().enumerate(){ui.selectable_value(&mut g.module,i,*label);});
                            ui.horizontal_wrapped(|ui|{ui.add(egui::DragValue::new(&mut g.cols).range(1..=80).suffix(" cols"));ui.add(egui::DragValue::new(&mut g.rows).range(1..=40).suffix(" rows"));});
                            egui::ComboBox::from_id_salt("led_pitch").selected_text(format!("{} mm pitch",g.pitch)).show_ui(ui,|ui|for p in PITCHES{ui.selectable_value(&mut g.pitch,p,format!("{p} mm"));});
                            let s=g.size();
                            if previous_size!=Some(s){obj.size=if obj.kind=="LED wall"{s}else{v(s.x,s.z,s.y)};}
                            let [w,h]=g.resolution();
                            let total=g.cols as u32*g.rows as u32;
                            if obj.surface.led_shape.is_rectangle(){
                                small(ui,format!("{total} cabinets · {w} × {h} px"));
                            }else{
                                let active=(total as f32*obj.surface.led_shape.area_fraction()).round().max(1.) as u32;
                                small(ui,format!("~{active} active / {total} grid · {w} × {h} px"));
                            }
                        }
                    });
                });
                ui.add_space(4.);
                if ui_kit::button(ui,"LED stage layouts…",ui_kit::Prominence::Secondary).clicked(){open_layouts=true;}
            } else if obj.kind=="Floor plan" {
                let br_label=format!("{}%",(obj.surface.brightness*100.).round() as i32);
                ui_kit::slider(ui,"Brightness",&mut obj.surface.brightness,0.0..=1.0,&br_label);
                if ui_kit::button(ui,if obj.surface.artwork.is_some(){"Change image…"}else{"Load image…"},ui_kit::Prominence::Secondary).clicked(){ask_art=true;}
            }
            if !is_performer_kind(&obj.kind) {
                ui.add_space(4.);
                ui_kit::section(ui,"OPTICAL SURFACE",|ui|{
                    ui_kit::switch(ui,&mut obj.surface.mirror,"Mirror surface (ray bounce)");
                    if obj.surface.mirror {
                        let ref_label=format!("{}%",(obj.surface.reflectance*100.).round() as i32);
                        ui_kit::slider(ui,"Reflectance",&mut obj.surface.reflectance,0.0..=1.0,&ref_label);
                    }
                });
            }
        }
        if let Some((pos, target, fov)) = camera_edit {
            for o in &mut self.show.stage.objects {
                if matches!(o.kind.as_str(), "LED wall" | "LED floor") && o.surface.content == Content::Imag {
                    o.surface.imag_cam_pos = pos;
                    o.surface.imag_cam_target = target;
                    o.surface.imag_fov_deg = fov;
                }
            }
        }
        if ask_art{self.ask_file(FileAction::Artwork);}
        if open_layouts{self.led_layout_open=true;}
    }

    pub fn transform_selection(&mut self,id:u32,value:V,rotate:bool){
        if let Some(obj)=self.show.stage.objects.iter_mut().find(|o|o.id==id) {
            if !obj.surface.locked{if rotate{obj.rot=value}else{obj.pos=value}}
        }else if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){if rotate{f.rot=value}else{f.pos=value}}
    }
}

/// Readable names for channel attributes in the library's channel lists.
fn friendly(attr:&str)->&str{match attr{"dimmer"=>"Dimmer","red"=>"Red","green"=>"Green","blue"=>"Blue","white"=>"White","amber"=>"Amber","uv"=>"UV",
    "cyan"=>"Cyan","magenta"=>"Magenta","yellow"=>"Yellow","strobe"=>"Strobe / shutter","pan"=>"Pan","panFine"=>"Pan fine","tilt"=>"Tilt","tiltFine"=>"Tilt fine",
    "ptSpeed"=>"Pan/tilt speed","zoom"=>"Zoom","focus"=>"Focus","colorWheel"=>"Colour wheel","gobo"=>"Gobo wheel","goboRotation"=>"Gobo rotation",
    "prism"=>"Prism","prismRotation"=>"Prism rotation","frost"=>"Frost","output"=>"Effect output","arm"=>"Safety (arm)","other"=>"Other",a=>a}}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Profile, Show, Stage};

    #[test]
    fn finish_backward_compat_and_validation() {
        let legacy: Finish = serde_json::from_str(r#"{"content":"Animated","brightness":0.8}"#).unwrap();
        assert!(!legacy.locked);
        assert_eq!(legacy.group_id, None);
        assert!(legacy.text.is_empty());
        assert!(!legacy.non_occluding);
        assert!(legacy.video_path.is_empty());
        assert!(legacy.video_loop);
        assert!((legacy.video_speed - 1.0).abs() < 1e-6);
        assert!(!legacy.mirror);
        assert!((legacy.reflectance - 0.85).abs() < 1e-6);
        assert!(legacy.valid());

        let mut too_long = Finish::default();
        too_long.text = "ABCDEFGHIJKLM".into();
        assert!(!too_long.valid());
        too_long.text = "LUMORA 2026!".into();
        assert!(too_long.valid());
    }

    #[test]
    fn place_performers_and_new_scenery() {
        let stage = Stage::default();
        for kind in ["Drummer", "Keyboardist", "Guitarist", "Bassist", "Vocalist", "Horn player", "Full band", "DJ booth + DJ"] {
            assert!(is_performer_kind(kind));
            let obj = place(1, kind, v(0.8, 1.75, 0.8), &stage, 0);
            assert!(obj.surface.non_occluding, "{kind} must be non-occluding");
            assert!((obj.pos.y - (stage.height + 1.75 * 0.5)).abs() < 1e-4, "{kind} should sit on stage deck");
        }
        assert!(is_performer_kind("FOH operator"));
        let foh = place(2, "FOH operator", v(1.0, 1.75, 1.0), &stage, 0);
        assert!(foh.surface.non_occluding);
        assert!((foh.pos.y - 1.75 * 0.5).abs() < 1e-4, "FOH operator sits on floor off-platform");

        assert!(!is_performer_kind("Truss"));
        let letters = place(3, "Illuminated letters", v(3.0, 1.2, 0.3), &stage, 0);
        assert_eq!(letters.surface.text, "LUMORA");
        assert!(letters.surface.valid());
    }

    #[test]
    fn auto_rig_splits_moving_and_aux_fixtures() {
        let mut show = Show::default();
        show.stage.objects.clear();
        let truss_id = show.id();
        let mut truss = place(truss_id, "Goalpost truss", v(8.0, 5.5, 0.29), &show.stage, 0);
        truss.pos = v(0.0, 2.75, -2.0);
        show.stage.objects.push(truss);

        let beam_p = show.profiles.len();
        show.profiles.push(Profile::new("Beam 230", "Beam", "pan tilt dimmer"));
        let wash_p = show.profiles.len();
        show.profiles.push(Profile::new("PAR 18", "PAR", "dimmer red green blue"));

        let b_ids = show.patch(beam_p, "Beam", 1, 1, 3, false).unwrap();
        let w_ids = show.patch(wash_p, "PAR", 1, 50, 4, false).unwrap();
        let all: Vec<u32> = b_ids.iter().chain(&w_ids).copied().collect();

        let rigged = auto_rig_on_truss(&mut show, &all, Some(truss_id)).unwrap();
        assert_eq!(rigged, 7);

        for id in b_ids {
            let f = show.fixture(id).unwrap();
            assert!((f.pos.y - (5.5 - 0.30)).abs() < 1e-4, "moving light on top bar");
            assert!((f.pos.z - (-2.0)).abs() < 1e-4);
        }
        for id in w_ids {
            let f = show.fixture(id).unwrap();
            assert!(f.pos.y >= show.stage.height + 1.2 - 1e-4, "aux light above stage.height + 1.2");
            assert!((f.pos.x.abs() - 4.0).abs() < 1e-4, "aux light on side truss wings");
        }
    }

    #[test]
    fn magnetic_snap_end_to_end_and_l_junction() {
        let mut stage = Stage::default();
        let mut t1 = place(1, "Truss", v(4.0, 0.29, 0.29), &stage, 0);
        t1.pos = v(0.0, 5.0, 0.0);
        let mut t2 = place(2, "Truss", v(4.0, 0.29, 0.29), &stage, 0);
        t2.pos = v(4.2, 5.05, 0.1);
        let mut t3 = place(3, "Truss", v(4.0, 0.29, 0.29), &stage, 0);
        t3.rot = v(0.0, 90.0, 0.0);
        t3.pos = v(2.1, 5.0, 2.15);
        stage.objects = vec![t1, t2];

        // End-to-end snap: t2 left endpoint (2.2, 5.05, 0.1) within 0.35m of t1 right endpoint (2.0, 5.0, 0.0)
        let snapped = magnetic_snap_object(&stage, 2, v(4.2, 5.05, 0.1));
        assert!((snapped.x - 4.0).abs() < 1e-4);
        assert!((snapped.y - 5.0).abs() < 1e-4);
        assert!(snapped.z.abs() < 1e-4);
        stage.objects[1].pos = snapped;

        // 90° L-junction snap: t3 rotated 90° around Y has endpoints along Z at (2.1, 5.0, 0.15) and (2.1, 5.0, 4.15)
        stage.objects.push(t3);
        let snapped_l = magnetic_snap_object(&stage, 3, v(2.1, 5.0, 2.15));
        assert!((snapped_l.x - 2.0).abs() < 1e-4);
        assert!((snapped_l.y - 5.0).abs() < 1e-4);
        assert!((snapped_l.z - 2.0).abs() < 1e-4);

        // Out of snap radius (> 0.35m) stays unchanged
        let far = v(10.0, 5.0, 0.0);
        assert_eq!(magnetic_snap_object(&stage, 2, far), far);
    }
}
