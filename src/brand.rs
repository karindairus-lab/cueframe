//! The Lumora mark (an L casting a fan of beams from one point), drawn in code on a 64 × 64 grid.
//! It follows `03-Brand-Media/lumora-logo/source/mark.py`; change the two together.
use crate::{files, style::{ACCENT_HI, INK}};
use eframe::egui::{vec2, Color32, ColorImage, CornerRadius, IconData, Painter, Pos2, Rect, Shape, Stroke};
use std::path::Path;

const GRID: f32 = 64.;
/// Corner radius of the tile: 185 of its 824 pixels, as on the macOS icon grid.
const TILE_RADIUS: f32 = GRID * 185. / 824.;
/// The tile's vertical gradient, top to bottom.
const TILE_TOP: Color32 = Color32::from_rgb(23, 22, 26);
const TILE_BOTTOM: Color32 = Color32::from_rgb(8, 8, 10);
/// The middle and lower beams. They are only logo colours, so they stay out of the interface palette.
const ORANGE: Color32 = Color32::from_rgb(255, 154, 74);
const EMBER: Color32 = Color32::from_rgb(255, 107, 61);
/// A warm glow centred on the beam source: its opacity there, and its radius (380 of 824 pixels).
const GLOW: f32 = 0.16;
const GLOW_RADIUS: f32 = GRID * 380. / 824.;
/// Tiles narrower than this use the two-beam mark, because three beams merge below about 32 px.
const SMALL_BELOW: f32 = 64.;

/// The letter's outline `[left, top, right, bottom]`, its stroke, and the radius of its outer corners.
const LETTER: [f32; 4] = [8., 8., 52., 56.];
const STROKE: f32 = 13.;
const ROUND: f32 = 1.2;
/// The beams start just off the inner corner and end on one arc, so they read as a single light.
const SOURCE: (f32, f32) = (LETTER[0] + STROKE + 3.2, LETTER[3] - STROKE - 3.2);
const REACH: f32 = 33.5;

/// One beam: its centre and width in degrees, anticlockwise from pointing right.
struct Beam { centre: f32, width: f32, colour: Color32 }

/// A version of the mark, and the share of the tile its longer side takes.
struct Mark { beams: &'static [Beam], share: f32 }

const FULL: Mark = Mark { share: 0.56, beams: &[
    Beam { centre: 76., width: 12., colour: ACCENT_HI },
    Beam { centre: 50., width: 11., colour: ORANGE },
    Beam { centre: 25., width: 10., colour: EMBER },
] };
const SMALL: Mark = Mark { share: 0.62, beams: &[
    Beam { centre: 68., width: 20., colour: ACCENT_HI },
    Beam { centre: 29., width: 18., colour: EMBER },
] };

/// The point `r` along the ray at `degrees` from the beam source.
fn ray(degrees: f32, r: f32) -> (f32, f32) {
    let a = degrees.to_radians();
    (SOURCE.0 + r * a.cos(), SOURCE.1 - r * a.sin())
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let [a, b] = [a, b].map(|c| c.to_array().map(f32::from));
    let c: [u8; 3] = std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * t).round() as u8);
    Color32::from_rgb(c[0], c[1], c[2])
}

fn in_letter(x: f32, y: f32) -> bool {
    let [l, t, r, b] = LETTER;
    let inside = x >= l && y < b && ((x < l + STROKE && y >= t) || (x < r && y >= b - STROKE));
    // Outer corners as (x, y, inward x, inward y). The inner corner stays sharp.
    let corners = [(l, t, 1., 1.), (l + STROKE, t, -1., 1.), (r, b - STROKE, -1., 1.), (r, b, -1., -1.), (l, b, 1., -1.)];
    inside && corners.iter().all(|&(cx, cy, sx, sy): &(f32, f32, f32, f32)| {
        let (ox, oy) = (cx + sx * ROUND, cy + sy * ROUND);
        // Only the small square between a corner and the centre of its arc is trimmed.
        (x - ox) * sx >= 0. || (y - oy) * sy >= 0. || (x - ox).hypot(y - oy) <= ROUND
    })
}

impl Mark {
    /// The colour of one point in mark units, or `None` off the mark.
    fn colour_at(&self, x: f32, y: f32) -> Option<Color32> {
        let (dx, dy) = (x - SOURCE.0, SOURCE.1 - y);
        if dx.hypot(dy) <= REACH {
            let a = dy.atan2(dx).to_degrees();
            if let Some(b) = self.beams.iter().find(|b| (a - b.centre).abs() <= b.width / 2.) { return Some(b.colour); }
        }
        in_letter(x, y).then_some(INK)
    }

    /// Scale and offset that centre the mark on the tile, in tile units.
    fn placement(&self) -> (f32, Pos2) {
        let [l, t, r, b] = LETTER;
        let (mut lo, mut hi) = ((l, t), (r, b));
        // Every beam lies between 0° and 90°, so no arc reaches past its own end points.
        for beam in self.beams {
            for a in [beam.centre - beam.width / 2., beam.centre + beam.width / 2.] {
                let (x, y) = ray(a, REACH);
                (lo, hi) = ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)));
            }
        }
        let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
        let k = self.share * GRID / w.max(h);
        (k, Pos2::new((GRID - w * k) / 2. - lo.0 * k, (GRID - h * k) / 2. - lo.1 * k))
    }
}

fn mark_for(side: f32) -> &'static Mark { if side < SMALL_BELOW { &SMALL } else { &FULL } }

/// Draw the mark on its tile, as large as fits centred in `rect`.
pub fn paint(p: &Painter, rect: Rect) {
    let side = rect.width().min(rect.height());
    let mark = mark_for(side);
    let tile = Rect::from_center_size(rect.center(), vec2(side, side));
    let u = side / GRID;
    p.rect_filled(tile, TILE_RADIUS * u, mix(TILE_TOP, TILE_BOTTOM, 0.5));
    let (k, o) = mark.placement();
    let at = |x: f32, y: f32| tile.min + (o.to_vec2() + vec2(x, y) * k) * u;
    let [l, t, r, b] = LETTER;
    let round = (ROUND * k * u).round() as u8;
    // The foot runs under the stem, so the two boxes meet without a seam.
    p.rect_filled(Rect::from_min_max(at(l, t), at(l + STROKE, b)), CornerRadius { nw: round, ne: round, sw: round, se: 0 }, INK);
    p.rect_filled(Rect::from_min_max(at(l, b - STROKE), at(r, b)), CornerRadius { nw: 0, ne: round, sw: round, se: round }, INK);
    for beam in mark.beams {
        let arc = (0..=8).map(|i| {
            let (x, y) = ray(beam.centre + beam.width * (0.5 - i as f32 / 8.), REACH);
            at(x, y)
        });
        p.add(Shape::convex_polygon(std::iter::once(at(SOURCE.0, SOURCE.1)).chain(arc).collect(), beam.colour, Stroke::NONE));
    }
}

/// The colour of one point on the tile, or `None` outside its rounded corners.
fn tile_at(mark: &Mark, (k, o): (f32, Pos2), x: f32, y: f32) -> Option<Color32> {
    // Signed distance to the rounded square.
    let q = |v: f32| (v - GRID / 2.).abs() - (GRID / 2. - TILE_RADIUS);
    let (qx, qy) = (q(x), q(y));
    if qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) > TILE_RADIUS { return None; }
    if let Some(c) = mark.colour_at((x - o.x) / k, (y - o.y) / k) { return Some(c); }
    let glow = (x - o.x - SOURCE.0 * k).hypot(y - o.y - SOURCE.1 * k) / GLOW_RADIUS;
    Some(mix(mix(TILE_TOP, TILE_BOTTOM, y / GRID), ORANGE, GLOW * (1. - glow).max(0.)))
}

/// The tile as `size × size` straight (unmultiplied) RGBA, anti-aliased by 4 × 4 samples a pixel.
fn raster(size: usize, mark: &Mark) -> Vec<[u8; 4]> {
    const N: usize = 4;
    let step = GRID / (size * N) as f32;
    let place = mark.placement();
    (0..size * size).map(|i| {
        let (px, py) = (i % size, i / size);
        let (mut sum, mut hits) = ([0u32; 3], 0u32);
        for sy in 0..N {
            for sx in 0..N {
                let (x, y) = (((px * N + sx) as f32 + 0.5) * step, ((py * N + sy) as f32 + 0.5) * step);
                let Some(c) = tile_at(mark, place, x, y) else { continue };
                for (total, v) in sum.iter_mut().zip(c.to_array()) { *total += v as u32; }
                hits += 1;
            }
        }
        if hits == 0 { return [0; 4]; }
        let [r, g, b] = sum.map(|v| ((v + hits / 2) / hits) as u8);
        [r, g, b, ((hits * 255 + (N * N) as u32 / 2) / (N * N) as u32) as u8]
    }).collect()
}

/// The mark on its rounded tile, transparent outside the corners.
#[cfg_attr(not(test), allow(dead_code))] // The app itself writes straight alpha through `app_icon`.
pub fn icon_image(size: usize) -> ColorImage {
    let pixels = raster(size, mark_for(size as f32)).into_iter().map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)).collect();
    ColorImage { size: [size, size], pixels }
}

/// App icon bytes: the tile fills 824 of every 1024 pixels, as the macOS icon grid asks.
fn app_icon(canvas: usize, mark: &Mark) -> Vec<u8> {
    let tile = canvas * 824 / 1024;
    let margin = (canvas - tile) / 2;
    let mut bytes = vec![0; canvas * canvas * 4];
    for (y, row) in raster(tile, mark).chunks_exact(tile).enumerate() {
        let start = ((y + margin) * canvas + margin) * 4;
        bytes[start..start + tile * 4].copy_from_slice(row.as_flattened());
    }
    bytes
}

/// The icon of the running window and its Dock tile.
pub fn window_icon() -> IconData {
    IconData { rgba: app_icon(256, &FULL), width: 256, height: 256 }
}

/// Write the 1024 × 1024 app icon, keeping its transparency. `small` draws the two-beam mark,
/// for the icon sizes of 32 px and under once it is scaled down.
pub fn app_icon_png(path: &Path, small: bool) -> Result<(), String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mark = if small { &SMALL } else { &FULL };
    image::write_buffer_with_format(&mut bytes, &app_icon(1024, mark), 1024, 1024, image::ColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    files::atomic(path, bytes.get_ref())
}
