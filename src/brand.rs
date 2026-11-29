//! The Lumora mark (L11, an L casting two beams), drawn in code on a 64 × 64 grid.
use crate::{files, style::{ACCENT_HI, BG, INK}};
use eframe::egui::{vec2, Color32, ColorImage, IconData, Painter, Rect, Shape, Stroke};
use std::path::Path;

const GRID: f32 = 64.;
/// Corner radius of the tile behind the mark, in grid units.
const TILE_RADIUS: f32 = 12.;
/// The lower beam. It is only a logo colour, so it stays out of the interface palette.
const EMBER: Color32 = Color32::from_rgb(255, 107, 61);
/// The letter as two boxes, `[left, top, right, bottom]`: the stem, then the foot.
const LETTER: [[f32; 4]; 2] = [[11., 10., 23., 55.], [23., 43., 54., 55.]];
const BEAMS: [(Color32, [(f32, f32); 3]); 2] = [
    (ACCENT_HI, [(25., 41.), (41., 9.), (53., 17.)]),
    (EMBER, [(25., 41.), (55., 24.), (57., 37.)]),
];

/// Draw the mark on its tile, as large as fits centred in `rect`.
pub fn paint(p: &Painter, rect: Rect) {
    let side = rect.width().min(rect.height());
    let k = side / GRID;
    let origin = rect.center() - vec2(side, side) / 2.;
    let at = |x: f32, y: f32| origin + vec2(x, y) * k;
    p.rect_filled(Rect::from_min_size(origin, vec2(side, side)), TILE_RADIUS * k, BG);
    let [stem, foot] = LETTER;
    // On screen the foot starts under the stem, so the two boxes meet without a seam.
    for [l, t, r, b] in [stem, [stem[0], foot[1], foot[2], foot[3]]] {
        p.rect_filled(Rect::from_min_max(at(l, t), at(r, b)), 0., INK);
    }
    for (col, points) in BEAMS {
        p.add(Shape::convex_polygon(points.iter().map(|&(x, y)| at(x, y)).collect(), col, Stroke::NONE));
    }
}

fn in_triangle(x: f32, y: f32, t: [(f32, f32); 3]) -> bool {
    let side = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let s = [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])];
    s.iter().all(|v| *v >= 0.) || s.iter().all(|v| *v <= 0.)
}

/// The colour of one point on the grid, or `None` outside the rounded tile.
fn colour_at(x: f32, y: f32) -> Option<Color32> {
    if let Some((col, _)) = BEAMS.iter().find(|(_, t)| in_triangle(x, y, *t)) { return Some(*col); }
    if LETTER.iter().any(|&[l, t, r, b]| x >= l && x < r && y >= t && y < b) { return Some(INK); }
    // Distance past the box that joins the four corner centres.
    let past = |v: f32| (TILE_RADIUS - v).max(v - (GRID - TILE_RADIUS)).max(0.);
    (past(x).powi(2) + past(y).powi(2) <= TILE_RADIUS * TILE_RADIUS).then_some(BG)
}

/// The mark as `size × size` straight (unmultiplied) RGBA, anti-aliased by 4 × 4 samples a pixel.
fn raster(size: usize) -> Vec<[u8; 4]> {
    const N: usize = 4;
    let step = GRID / (size * N) as f32;
    (0..size * size).map(|i| {
        let (px, py) = (i % size, i / size);
        let (mut sum, mut hits) = ([0u32; 3], 0u32);
        for sy in 0..N {
            for sx in 0..N {
                let Some(c) = colour_at(((px * N + sx) as f32 + 0.5) * step, ((py * N + sy) as f32 + 0.5) * step) else { continue };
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
    let pixels = raster(size).into_iter().map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)).collect();
    ColorImage { size: [size, size], pixels }
}

/// App icon bytes: the tile fills 824 of every 1024 pixels, as the macOS icon grid asks.
fn app_icon(canvas: usize) -> Vec<u8> {
    let tile = canvas * 824 / 1024;
    let margin = (canvas - tile) / 2;
    let mut bytes = vec![0; canvas * canvas * 4];
    for (y, row) in raster(tile).chunks_exact(tile).enumerate() {
        let start = ((y + margin) * canvas + margin) * 4;
        bytes[start..start + tile * 4].copy_from_slice(row.as_flattened());
    }
    bytes
}

/// The icon of the running window and its Dock tile.
pub fn window_icon() -> IconData {
    IconData { rgba: app_icon(256), width: 256, height: 256 }
}

/// Write the 1024 × 1024 app icon, keeping its transparency.
pub fn app_icon_png(path: &Path) -> Result<(), String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut bytes, &app_icon(1024), 1024, 1024, image::ColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    files::atomic(path, bytes.get_ref())
}
