//! Built-in geometric position presets (Cross, Criss-Cross, Fan Out, V-Shape, A-Frame, etc.)
//! computed from each fixture's real 3D stage mounting position and orientation.
use crate::{model::{v, Fixture, Stage, V}, style::*, ui_kit};
use eframe::egui::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PositionPreset {
    Cross,
    CrissCross,
    FanOut,
    FanIn,
    Center,
    Curtain,
    VShape,
    AFrame,
    HighLow,
    Crowd,
    Sky,
    SplitLR,
}

impl PositionPreset {
    pub const ALL: [Self; 12] = [
        Self::Cross,
        Self::CrissCross,
        Self::FanOut,
        Self::FanIn,
        Self::Center,
        Self::Curtain,
        Self::VShape,
        Self::AFrame,
        Self::HighLow,
        Self::Crowd,
        Self::Sky,
        Self::SplitLR,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cross => "Cross",
            Self::CrissCross => "Criss-Cross",
            Self::FanOut => "Fan Out",
            Self::FanIn => "Fan In",
            Self::Center => "Center",
            Self::Curtain => "Curtain",
            Self::VShape => "V-Shape",
            Self::AFrame => "A-Frame",
            Self::HighLow => "High / Low",
            Self::Crowd => "Crowd",
            Self::Sky => "Sky",
            Self::SplitLR => "Split L/R",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Cross => "Left & right sides cross through stage center (X)",
            Self::CrissCross => "Adjacent fixtures cross pairwise in a woven lattice",
            Self::FanOut => "Spread beams wide across the stage or sky",
            Self::FanIn => "Converge beams tightly inward without meeting at one dot",
            Self::Center => "Aim all selected beams onto a single center focus point",
            Self::Curtain => "Straight parallel beam curtain",
            Self::VShape => "Symmetrical V elevation from center outward",
            Self::AFrame => "Symmetrical A-frame pyramid peak at center",
            Self::HighLow => "Alternate odd/even fixtures high and low",
            Self::Crowd => "Sweep beams forward over the audience",
            Self::Sky => "Sweep beams high upward above the rig",
            Self::SplitLR => "Split selection into left and right wing clusters",
        }
    }

    pub fn from_name(raw: &str) -> Option<Self> {
        let key: String = raw
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        Some(match key.as_str() {
            "cross" | "x" | "xcross" => Self::Cross,
            "crisscross" | "weave" | "lattice" => Self::CrissCross,
            "fanout" | "fan" => Self::FanOut,
            "fanin" | "converge" => Self::FanIn,
            "center" | "centre" | "spot" => Self::Center,
            "curtain" | "parallel" | "straight" | "flat" => Self::Curtain,
            "v" | "vshape" => Self::VShape,
            "a" | "aframe" | "pyramid" => Self::AFrame,
            "highlow" | "zigzag" | "alternate" => Self::HighLow,
            "crowd" | "audience" => Self::Crowd,
            "sky" | "fly" | "up" => Self::Sky,
            "split" | "splitlr" => Self::SplitLR,
            _ => return None,
        })
    }

    pub fn is_floor_mounted(f: &Fixture, stage: &Stage) -> bool {
        (f.rot.x.rem_euclid(360.) - 180.).abs() < 60. || f.pos.y <= stage.height + 1.2
    }

    pub fn target_for(self, f: &Fixture, slot: usize, count: usize, cx: f32, span_x: f32, stage: &Stage, spread: f32) -> V {
        let k = spread.clamp(0.4, 1.8);
        let floor = Self::is_floor_mounted(f, stage);
        let deck = stage.height;
        let rig = stage.rig;
        let u = if count <= 1 { 0.0 } else { (slot as f32 / (count - 1) as f32) * 2.0 - 1.0 };
        let abs_u = u.abs();
        let dx = f.pos.x - cx;
        let half_w = (span_x * 0.5).max(stage.width * 0.28).max(1.5);
        let base_z = (f.pos.z + stage.depth * 0.22).clamp(-stage.depth * 0.35, stage.depth * 0.48);

        match self {
            Self::Cross => {
                let tx = if dx.abs() >= 0.1 {
                    cx - dx * (1.15 * k)
                } else if count >= 2 {
                    cx + (if slot < count / 2 { 1. } else { -1. }) * half_w * 0.7 * k
                } else {
                    cx
                };
                if floor { v(tx, rig + 2.6, f.pos.z + stage.depth * 0.18) } else { v(tx, deck, base_z) }
            }
            Self::CrissCross => {
                let dir = if slot % 2 == 0 { 1.0 } else { -1.0 };
                let step = (span_x / count.max(2) as f32).clamp(1.1, 3.8) * 1.55 * k;
                let tx = f.pos.x + dir * step;
                if floor { v(tx, rig + 2.4, f.pos.z + stage.depth * 0.16) } else { v(tx, deck, base_z) }
            }
            Self::FanOut => {
                let tx = f.pos.x + u * half_w * 0.85 * k;
                if floor {
                    v(tx, rig + 3.0, f.pos.z + stage.depth * 0.25)
                } else {
                    v(tx, deck + 0.3, (f.pos.z + stage.depth * 0.34).clamp(-stage.depth * 0.3, stage.depth * 0.6))
                }
            }
            Self::FanIn => {
                let tighten = (1.0 - 0.82 * k.min(1.15)).clamp(0.0, 0.75);
                let tx = cx + dx * tighten;
                if floor {
                    v(tx, rig + 2.2, f.pos.z * 0.3)
                } else {
                    v(tx, deck + 0.6, (stage.depth * 0.12).clamp(-2.0, 3.0))
                }
            }
            Self::Center => {
                if floor { v(cx, rig + 1.5, 0.0) } else { v(cx, deck + 1.1, 0.0) }
            }
            Self::Curtain => {
                if floor { v(f.pos.x, rig + 4.5, f.pos.z) } else { v(f.pos.x, deck, f.pos.z + 0.25 * k) }
            }
            Self::VShape => {
                let tx = f.pos.x + u * half_w * 0.55 * k;
                if floor {
                    v(tx, rig + 1.2 + abs_u * 3.8 * k, f.pos.z + stage.depth * 0.2)
                } else {
                    v(
                        tx,
                        deck + abs_u * (rig - deck).max(2.0) * 0.42 * k,
                        f.pos.z + stage.depth * (0.2 + 0.45 * abs_u * k),
                    )
                }
            }
            Self::AFrame => {
                let tx = cx + dx * (0.55 / k.max(0.5)).clamp(0.15, 0.95);
                if floor {
                    v(tx, rig + 3.8 - abs_u * 1.8 * k, f.pos.z + stage.depth * 0.18)
                } else {
                    v(
                        tx,
                        deck + (1.0 - abs_u) * (rig - deck).max(2.0) * 0.42 * k,
                        f.pos.z + stage.depth * (0.62 - 0.42 * abs_u),
                    )
                }
            }
            Self::HighLow => {
                let high = slot % 2 == 0;
                if floor {
                    if high {
                        v(f.pos.x * 1.1, rig + 4.5, f.pos.z + stage.depth * 0.45 * k)
                    } else {
                        v(f.pos.x * 0.75, rig + 0.8, f.pos.z - 0.8)
                    }
                } else if high {
                    v(f.pos.x, deck + 2.2 * k, stage.depth * 0.5 + 4.5 * k)
                } else {
                    v(f.pos.x, deck, (f.pos.z + 0.4).clamp(-stage.depth * 0.4, 1.0))
                }
            }
            Self::Crowd => {
                let tx = cx + dx * (1.0 + 0.15 * k);
                v(tx, deck + 0.8, stage.depth * 0.5 + 7.5 * k)
            }
            Self::Sky => {
                let tx = cx + dx * (1.0 + 0.25 * k);
                if floor {
                    v(tx, rig + 6.0, f.pos.z + 2.0 * k)
                } else {
                    v(tx, rig + 1.8 * k, stage.depth * 0.5 + 10.0 * k)
                }
            }
            Self::SplitLR => {
                let side = if count <= 1 {
                    if dx < 0. { -1. } else { 1. }
                } else if slot < count / 2 {
                    -1.
                } else {
                    1.
                };
                let wing_x = cx + side * half_w * 0.68 * k;
                if floor {
                    v(wing_x, rig + 2.5, f.pos.z + stage.depth * 0.15)
                } else {
                    v(wing_x, deck + 0.9, stage.depth * 0.1)
                }
            }
        }
    }

    pub fn paint_glyph(self, p: &Painter, r: Rect, col: Color32) {
        let w = r.width().min(r.height() * 1.65);
        let h = r.height().min(w * 0.75);
        let box_r = Rect::from_center_size(r.center(), vec2(w, h));
        let top_y = box_r.top() + 2.0;
        let bot_y = box_r.bottom() - 1.5;
        let mid_y = (top_y + bot_y) * 0.5;
        let x = |f: f32| box_r.left() + f * box_r.width();
        let truss_col = MUTED.gamma_multiply(0.55);
        p.line_segment([pos2(x(0.06), top_y), pos2(x(0.94), top_y)], Stroke::new(1.5_f32, truss_col));

        let st = Stroke::new(1.35_f32, col);
        let srcs = [0.15_f32, 0.38, 0.62, 0.85];
        match self {
            Self::Cross => {
                for (s, e) in srcs.into_iter().zip([0.85, 0.62, 0.38, 0.15]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(e), bot_y)], st);
                }
            }
            Self::CrissCross => {
                for (s, e) in srcs.into_iter().zip([0.42, 0.12, 0.88, 0.58]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(e), bot_y)], st);
                }
            }
            Self::FanOut => {
                for (s, e) in srcs.into_iter().zip([0.02, 0.28, 0.72, 0.98]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(e), bot_y)], st);
                }
            }
            Self::FanIn => {
                for (s, e) in srcs.into_iter().zip([0.36, 0.45, 0.55, 0.64]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(e), bot_y)], st);
                }
            }
            Self::Center => {
                let target = pos2(x(0.5), bot_y - 1.0);
                for s in srcs {
                    p.line_segment([pos2(x(s), top_y), target], st);
                }
                p.circle_filled(target, 2.2, col);
            }
            Self::Curtain => {
                for s in srcs {
                    p.line_segment([pos2(x(s), top_y), pos2(x(s), bot_y)], st);
                }
            }
            Self::VShape => {
                for (s, (ex, ey)) in srcs.into_iter().zip([(0.12, mid_y), (0.38, bot_y), (0.62, bot_y), (0.88, mid_y)]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(ex), ey)], st);
                }
                p.line_segment([pos2(x(0.12), mid_y), pos2(x(0.5), bot_y)], Stroke::new(0.8_f32, col.gamma_multiply(0.45)));
                p.line_segment([pos2(x(0.5), bot_y), pos2(x(0.88), mid_y)], Stroke::new(0.8_f32, col.gamma_multiply(0.45)));
            }
            Self::AFrame => {
                let peak_y = top_y + (bot_y - top_y) * 0.48;
                for (s, (ex, ey)) in srcs.into_iter().zip([(0.14, bot_y), (0.42, peak_y), (0.58, peak_y), (0.86, bot_y)]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(ex), ey)], st);
                }
                p.line_segment([pos2(x(0.14), bot_y), pos2(x(0.5), peak_y)], Stroke::new(0.8_f32, col.gamma_multiply(0.45)));
                p.line_segment([pos2(x(0.5), peak_y), pos2(x(0.86), bot_y)], Stroke::new(0.8_f32, col.gamma_multiply(0.45)));
            }
            Self::HighLow => {
                for (i, s) in srcs.into_iter().enumerate() {
                    let ey = if i % 2 == 0 { mid_y } else { bot_y };
                    p.line_segment([pos2(x(s), top_y), pos2(x(s), ey)], st);
                    p.circle_filled(pos2(x(s), ey), 1.5, col);
                }
            }
            Self::Crowd => {
                for (s, e) in srcs.into_iter().zip([0.12, 0.36, 0.64, 0.88]) {
                    p.line_segment([pos2(x(s), top_y), pos2(x(e), bot_y - 2.0)], st);
                }
                p.add(Shape::line(
                    vec![pos2(x(0.08), bot_y), pos2(x(0.5), bot_y - 3.0), pos2(x(0.92), bot_y)],
                    Stroke::new(1.0_f32, truss_col),
                ));
            }
            Self::Sky => {
                let base_y = bot_y;
                p.line_segment([pos2(x(0.08), base_y), pos2(x(0.92), base_y)], Stroke::new(1.5_f32, truss_col));
                for (s, e) in srcs.into_iter().zip([0.04, 0.30, 0.70, 0.96]) {
                    p.line_segment([pos2(x(s), base_y), pos2(x(e), top_y)], st);
                }
            }
            Self::SplitLR => {
                let left = pos2(x(0.24), bot_y - 1.0);
                let right = pos2(x(0.76), bot_y - 1.0);
                p.line_segment([pos2(x(0.15), top_y), left], st);
                p.line_segment([pos2(x(0.38), top_y), left], st);
                p.line_segment([pos2(x(0.62), top_y), right], st);
                p.line_segment([pos2(x(0.85), top_y), right], st);
            }
        }
    }
}

pub enum PositionPresetAction {
    None,
    Apply(PositionPreset, f32),
    SaveToPool(String),
}

pub fn picker(ui: &mut Ui) -> PositionPresetAction {
    let active_id = ui.id().with("pos_preset_active");
    let spread_id = ui.id().with("pos_preset_spread");
    let mut active: Option<PositionPreset> = ui.data_mut(|d| *d.get_persisted_mut_or(active_id, None));
    let mut spread: f32 = ui.data_mut(|d| *d.get_persisted_mut_or(spread_id, 1.0f32));

    let mut action = PositionPresetAction::None;
    let avail = ui.available_width().max(150.0);
    let cols = if avail >= 300.0 { 4 } else { 3 };
    let gap = 4.0_f32;
    let tile_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(46.0);
    let tile_size = vec2(tile_w, 38.0);

    for row in PositionPreset::ALL.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &pr in row {
                let on = active == Some(pr);
                if ui_kit::glyph_tile(ui, tile_size, pr.label(), on, pr.tip(), |p, r, c| pr.paint_glyph(p, r, c)).clicked() {
                    active = Some(pr);
                    action = PositionPresetAction::Apply(pr, spread);
                }
            }
        });
        ui.add_space(gap);
    }

    let spread_label = format!("{:.0}%", spread * 100.);
    if ui_kit::slider(ui, "Spread", &mut spread, 0.4..=1.8, &spread_label) {
        if let Some(pr) = active {
            action = PositionPresetAction::Apply(pr, spread);
        }
    }
    ui.add_space(3.);
    if ui_kit::button(ui, "+ Save position preset", ui_kit::Prominence::Tonal).clicked() {
        let name = active.map_or_else(|| "Position".to_owned(), |p| p.label().to_owned());
        action = PositionPresetAction::SaveToPool(name);
    }

    ui.data_mut(|d| {
        d.insert_persisted(active_id, active);
        d.insert_persisted(spread_id, spread);
    });
    action
}
