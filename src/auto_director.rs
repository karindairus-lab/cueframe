//! Autonomous AI Show Director: Vibe Brief parser, multi-lane timeline orchestrator,
//! live audio+LED reactive engine, auto-haze controller, and setlist manager.
//!
//! Safety invariant: `show.is_pyro(f) || profile.is_effect() || profile.unverified`
//! is NEVER touched by `orchestrate_auto_show` or `LiveAutoDirector` — even if a
//! Vibe Brief mentions "laser", "pyro", "fire", or "lửa". Auto Haze ONLY drives
//! `"Fog machine" | "Hazer"` profiles with bounded burst <= 3.5s and cooldown >= 18s,
//! cutting immediately to 0 on blackout.

#![allow(dead_code)]

use crate::{
    audio_in::{AudioAnalyzer, LiveMusicalState, TrackRecognizer},
    auto_show::{ensure_auto_page, generate_ai_show, AiShowConfig, AiStyle},
    model::{hsv, mechanical_angles, Fixture, CellLooks, CellState, Cue, CueAction, FxDir, Looks, MergeMode, Profile, Program, Scene, Show, SpreadMode},
    music::{SectionKind, Track, TrackSection},
    playback::{Chase, Step},
    position_presets::PositionPreset,
    rig_topology::{FixtureRole, RigTopology},
    visual_sync::{sample_zone_uv, LedSyncMode, VisualFrameFeatures},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

mod geometry;
mod motion;
use geometry::Formation;
pub use geometry::{BeamCombo, FanWidth, HitRate, PrismMode};
use motion::Pose;
pub use motion::MotionGenre;

pub const AUTO_CUE_PREFIX: &str = "[AI] ";
pub const MOTION_TRACK: &str = "Beams & Movers";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VibePreset {
    #[default]
    EdmFestival,
    WarmMoodyDrop,
    GalaLuxury,
    BalladIntimate,
    CyberpunkLedSync,
    ConcertRock,
}

impl VibePreset {
    pub const ALL: [Self; 6] = [
        Self::EdmFestival,
        Self::WarmMoodyDrop,
        Self::GalaLuxury,
        Self::BalladIntimate,
        Self::CyberpunkLedSync,
        Self::ConcertRock,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::EdmFestival => "EDM Festival",
            Self::WarmMoodyDrop => "Warm Moody Drop",
            Self::GalaLuxury => "Gala Luxury",
            Self::BalladIntimate => "Ballad Intimate",
            Self::CyberpunkLedSync => "Cyberpunk LED Sync",
            Self::ConcertRock => "Concert Rock",
        }
    }

    pub fn brief(self) -> &'static str {
        match self {
            Self::EdmFestival => {
                "High energy EDM festival, cool cyan & electric blue, aggressive beams, blackout before drop, strobe & blinder on drops"
            }
            Self::WarmMoodyDrop => {
                "Tối ấm, vàng hổ phách, chuyển động chậm mượt, giữ blackout trước drop, không strobe quá gắt"
            }
            Self::GalaLuxury => {
                "Gala luxury champagne gold & warm white, slow elegant sweep, no strobe, gentle blinders"
            }
            Self::BalladIntimate => {
                "Ballad nhẹ nhàng tình cảm, tông ấm dịu, chuyển động chậm, không strobe, không blinder"
            }
            Self::CyberpunkLedSync => {
                "Cyberpunk neon magenta & cyan, full LED video sync, dynamic beams, punchy drops"
            }
            Self::ConcertRock => {
                "Concert rock mạnh mẽ, đỏ trắng tương phản, audience blinders, dynamic sweep, strobe on drops"
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaletteFamily {
    #[default]
    Auto,
    WarmAmber,
    CoolCyan,
    CyberNeon,
    GalaChampagne,
    RockRedWhite,
    Pastel,
}

impl PaletteFamily {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::WarmAmber,
        Self::CoolCyan,
        Self::CyberNeon,
        Self::GalaChampagne,
        Self::RockRedWhite,
        Self::Pastel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::WarmAmber => "Warm Amber",
            Self::CoolCyan => "Cool Cyan",
            Self::CyberNeon => "Cyber Neon",
            Self::GalaChampagne => "Gala Champagne",
            Self::RockRedWhite => "Rock Red/White",
            Self::Pastel => "Pastel",
        }
    }

    pub fn swatches(self) -> [[u8; 3]; 3] {
        let (a, b, c) = palette_colors(self, 0);
        [a, b, c]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MovementStyle {
    #[default]
    Auto,
    Static,
    SlowSweep,
    Dynamic,
    Aggressive,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AimFocus {
    #[default]
    Auto,
    Stage,
    Audience,
    Sky,
    Cross,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShowDirective {
    pub palette_family: PaletteFamily,
    pub energy_bias: f32,
    pub movement_style: MovementStyle,
    #[serde(default)] pub motion_genre: MotionGenre,
    pub blackout_before_drop: bool,
    pub allow_strobe: bool,
    pub allow_blinder: bool,
    pub drop_intensity: f32,
    pub aim_focus: AimFocus,
    pub led_color_weight: f32,
    pub symmetry: bool,
    pub auto_haze: bool,
}

impl Default for ShowDirective {
    fn default() -> Self {
        Self {
            palette_family: PaletteFamily::Auto,
            energy_bias: 0.55,
            movement_style: MovementStyle::Auto,
            motion_genre: MotionGenre::Auto,
            blackout_before_drop: true,
            allow_strobe: true,
            allow_blinder: true,
            drop_intensity: 0.85,
            aim_focus: AimFocus::Auto,
            led_color_weight: 0.45,
            symmetry: true,
            auto_haze: false,
        }
    }
}

/// Folds Vietnamese diacritics and uppercase letters to plain ASCII lowercase
/// so keyword matching works identically with or without Vietnamese accents.
fn fold_vi_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let folded = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ'
            | 'ắ' | 'ặ' | 'ẳ' | 'ẵ' | 'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ'
            | 'Ậ' | 'Ẩ' | 'Ẫ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ặ' | 'Ẳ' | 'Ẵ' => 'a',
            'đ' | 'Đ' => 'd',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' | 'È' | 'É'
            | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => 'e',
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' | 'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ'
            | 'ớ' | 'ợ' | 'ở' | 'ỡ' | 'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố'
            | 'Ộ' | 'Ổ' | 'Ỗ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ợ' | 'Ở' | 'Ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' | 'Ù' | 'Ú'
            | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => 'u',
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' | 'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'y',
            other => other.to_ascii_lowercase(),
        };
        out.push(folded);
    }
    out
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

impl ShowDirective {
    pub(crate) fn uses_formation(&self) -> bool {
        self.symmetry && self.aim_focus == AimFocus::Auto && self.motion_genre != MotionGenre::Still
    }

    pub fn from_brief(text: &str) -> Self {
        let mut d = Self::default();
        let norm = fold_vi_ascii(text);
        if norm.trim().is_empty() {
            return d;
        }

        d.motion_genre = MotionGenre::from_words(&norm);

        // Palette family
        if contains_any(
            &norm,
            &[
                "cyberpunk",
                "neon",
                "synthwave",
                "magenta",
                "tim",
                "purple",
            ],
        ) {
            d.palette_family = PaletteFamily::CyberNeon;
        } else if contains_any(
            &norm,
            &["gala", "luxury", "champagne", "sang trong", "lich su", "tiec"],
        ) {
            d.palette_family = PaletteFamily::GalaChampagne;
        } else if contains_any(
            &norm,
            &[
                "warm",
                "amber",
                "sunset",
                "ho phach",
                "toi am",
                "tong am",
                "vang am",
                "am ap",
            ],
        ) {
            d.palette_family = PaletteFamily::WarmAmber;
        } else if contains_any(
            &norm,
            &["cool", "cyan", "ice", "xanh duong", "lanh", "electric blue"],
        ) {
            d.palette_family = PaletteFamily::CoolCyan;
        } else if contains_any(&norm, &["rock", "metal", "do trang", "red", "concert"]) {
            d.palette_family = PaletteFamily::RockRedWhite;
        } else if contains_any(&norm, &["pastel", "nhe nhang", "diu mat"]) {
            d.palette_family = PaletteFamily::Pastel;
        }

        // Energy & movement
        if contains_any(
            &norm,
            &[
                "ballad",
                "intimate",
                "calm",
                "moody",
                "tinh cam",
                "nhe nhang",
                "cham",
                "muot",
                "toi am",
            ],
        ) {
            d.energy_bias = 0.28;
            d.movement_style = MovementStyle::SlowSweep;
            d.drop_intensity = 0.60;
        }
        if contains_any(
            &norm,
            &[
                "edm",
                "festival",
                "rave",
                "bung no",
                "soi dong",
                "high energy",
                "manh me",
                "aggressive",
                "punchy",
            ],
        ) {
            d.energy_bias = 0.90;
            d.movement_style = MovementStyle::Aggressive;
            d.drop_intensity = 0.95;
        } else if contains_any(&norm, &["dynamic", "nang dong", "linh hoat"]) {
            d.energy_bias = d.energy_bias.max(0.72);
            d.movement_style = MovementStyle::Dynamic;
        }

        if contains_any(&norm, &["static", "dung yen", "co dinh", "no move"]) {
            d.movement_style = MovementStyle::Static;
            d.energy_bias = d.energy_bias.min(0.35);
        }

        // Blackout before drop
        if contains_any(
            &norm,
            &[
                "no blackout",
                "khong blackout",
                "bo blackout",
                "without blackout",
            ],
        ) {
            d.blackout_before_drop = false;
        } else if contains_any(&norm, &["blackout", "cat toi", "ngat truoc drop"]) {
            d.blackout_before_drop = true;
        }

        // Strobe
        if contains_any(
            &norm,
            &[
                "no strobe",
                "khong strobe",
                "tat strobe",
                "khong nhay",
                "han che strobe",
                "without strobe",
            ],
        ) {
            d.allow_strobe = false;
        } else if contains_any(&norm, &["strobe", "nhay manh", "chop"]) {
            d.allow_strobe = true;
        } else if d.palette_family == PaletteFamily::GalaChampagne || d.energy_bias <= 0.30 {
            d.allow_strobe = false;
        }

        // Blinder
        if contains_any(
            &norm,
            &["no blinder", "khong blinder", "tat blinder", "without blinder"],
        ) {
            d.allow_blinder = false;
        } else if contains_any(&norm, &["blinder", "audience"]) {
            d.allow_blinder = true;
        } else if d.energy_bias <= 0.30 {
            d.allow_blinder = false;
        }

        // Whole words distinguish “trần” from “trắng” after folding Vietnamese accents.
        let aim = norm.replace("audience blinders", "");
        let word = |terms: &[&str]| aim.split(|c: char| !c.is_ascii_alphanumeric()).any(|s| terms.contains(&s));
        if word(&["audience", "crowd"]) || aim.contains("khan gia") {
            d.aim_focus = AimFocus::Audience;
        } else if word(&["sky", "troi", "tran"]) {
            d.aim_focus = AimFocus::Sky;
        } else if word(&["cross", "cheo"]) {
            d.aim_focus = AimFocus::Cross;
        } else if word(&["stage"]) || aim.contains("san khau") {
            d.aim_focus = AimFocus::Stage;
        }

        // LED sync weight
        if contains_any(&norm, &["no led", "khong led", "ignore led"]) {
            d.led_color_weight = 0.0;
        } else if contains_any(&norm, &["led sync", "video sync", "man hinh", "full led"]) {
            d.led_color_weight = 0.80;
        }

        // Symmetry
        if contains_any(&norm, &["asym", "bat doi xung", "random"]) {
            d.symmetry = false;
        }

        // Auto haze (strictly non-pyro Hazer/Fog only)
        if contains_any(&norm, &["no haze", "khong khoi", "tat khoi"]) {
            d.auto_haze = false;
        } else if contains_any(&norm, &["haze", "hazer", "fog", "khoi", "suong"]) {
            d.auto_haze = true;
        }

        d
    }

    pub fn from_preset(preset: VibePreset) -> Self {
        Self::from_brief(preset.brief())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoProgramOptions {
    #[serde(default)] pub locked: std::collections::BTreeSet<usize>,
    pub replace_auto_cues: bool,
    pub regenerate_lane: Option<usize>,
    pub sync_led_video: bool,
    pub auto_haze: bool,
    pub active_layout: usize,
}

impl Default for AutoProgramOptions {
    fn default() -> Self {
        Self {
            locked:Default::default(),
            replace_auto_cues: true,
            regenerate_lane: None,
            sync_led_video: true,
            auto_haze: false,
            active_layout: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoProgramReport {
    pub cues_created: usize,
    pub scenes_created: usize,
    pub lanes_used: Vec<String>,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LaneRole {
    BeamsMovers,
    WashPars,
    PixelBars,
    StrobeBlinder,
    Accents,
}

impl LaneRole {
    fn name(self) -> &'static str {
        match self {
            Self::BeamsMovers => MOTION_TRACK,
            Self::WashPars => "Wash & Pars",
            Self::PixelBars => "Pixel & Bars",
            Self::StrobeBlinder => "Strobe & Blinder",
            Self::Accents => "Accents",
        }
    }

    fn from_fixture_role(role: FixtureRole) -> Self {
        match role {
            FixtureRole::Beam | FixtureRole::Spot | FixtureRole::Scanner => Self::BeamsMovers,
            FixtureRole::MovingWash | FixtureRole::StaticWash => Self::WashPars,
            FixtureRole::PixelBar => Self::PixelBars,
            FixtureRole::Strobe | FixtureRole::Blinder => Self::StrobeBlinder,
        }
    }
}

fn ensure_track_lane(show: &mut Show, name: &str) -> usize {
    if let Some(idx) = show.tracks.iter().position(|t| t == name) {
        idx
    } else {
        show.tracks.push(name.to_string());
        show.tracks.len() - 1
    }
}

fn palette_colors(family: PaletteFamily, idx: usize) -> ([u8; 3], [u8; 3], [u8; 3]) {
    match family {
        PaletteFamily::WarmAmber => match idx % 5 {
            0 => ([255, 162, 42], [255, 210, 130], [255, 96, 36]),
            1 => ([255, 124, 34], [240, 184, 96], [255, 232, 185]),
            2 => ([235, 145, 55], [190, 72, 28], [255, 214, 150]),
            3 => ([255, 194, 138], [255, 90, 20], [255, 245, 224]),
            _ => ([255, 140, 0], [255, 225, 160], [200, 52, 24]),
        },
        PaletteFamily::CoolCyan => match idx % 5 {
            0 => ([24, 210, 255], [32, 82, 245], [220, 245, 255]),
            1 => ([18, 145, 255], [64, 238, 210], [255, 255, 255]),
            2 => ([42, 95, 240], [16, 195, 230], [180, 235, 255]),
            3 => ([0, 229, 255], [0, 102, 255], [255, 255, 255]),
            _ => ([105, 225, 255], [28, 180, 140], [225, 248, 255]),
        },
        PaletteFamily::CyberNeon => match idx % 5 {
            0 => ([245, 42, 195], [30, 225, 255], [255, 255, 255]),
            1 => ([158, 48, 255], [0, 235, 200], [255, 88, 168]),
            2 => ([255, 56, 142], [58, 120, 255], [240, 220, 255]),
            3 => ([0, 245, 195], [255, 0, 180], [255, 245, 255]),
            _ => ([120, 58, 255], [0, 210, 255], [255, 110, 210]),
        },
        PaletteFamily::GalaChampagne => match idx % 5 {
            0 => ([255, 214, 148], [255, 242, 220], [228, 168, 92]),
            1 => ([248, 198, 130], [255, 236, 208], [212, 112, 148]),
            2 => ([255, 228, 180], [190, 220, 255], [255, 194, 138]),
            3 => ([255, 198, 120], [255, 150, 168], [255, 246, 232]),
            _ => ([240, 210, 165], [148, 185, 255], [255, 250, 240]),
        },
        PaletteFamily::RockRedWhite => match idx % 5 {
            0 => ([245, 32, 32], [255, 244, 230], [255, 128, 24]),
            1 => ([255, 255, 255], [225, 24, 42], [255, 175, 40]),
            2 => ([215, 28, 36], [42, 92, 240], [255, 245, 235]),
            3 => ([255, 108, 24], [255, 255, 255], [235, 22, 36]),
            _ => ([255, 0, 48], [255, 210, 64], [255, 255, 255]),
        },
        PaletteFamily::Pastel => match idx % 5 {
            0 => ([255, 170, 205], [148, 222, 255], [255, 238, 200]),
            1 => ([165, 242, 215], [225, 185, 255], [255, 220, 190]),
            2 => ([255, 205, 165], [175, 230, 255], [255, 240, 245]),
            3 => ([190, 210, 255], [255, 182, 212], [215, 255, 232]),
            _ => ([255, 228, 175], [200, 180, 255], [170, 245, 230]),
        },
        PaletteFamily::Auto => match idx % 8 {
            0 => ([0, 229, 255], [255, 145, 42], [255, 255, 255]),
            1 => ([255, 77, 109], [44, 112, 255], [255, 232, 210]),
            2 => ([0, 200, 140], [160, 42, 255], [255, 255, 255]),
            3 => ([255, 194, 138], [0, 102, 255], [255, 244, 226]),
            4 => ([255, 255, 255], [255, 0, 0], [255, 194, 138]),
            5 => ([176, 224, 255], [0, 102, 255], [255, 255, 255]),
            6 => ([255, 0, 208], [0, 229, 255], [255, 255, 255]),
            _ => ([255, 212, 0], [42, 0, 255], [255, 194, 138]),
        },
    }
}

fn track_variation_salt(track: &Track, seed: u64) -> u64 {
    if track.path.is_empty() && seed <= 1 {
        return 0;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed.max(1);
    let mix_byte = |h: &mut u64, byte: u8| {
        *h ^= u64::from(byte);
        *h = h.wrapping_mul(0x1000_0000_01b3);
    };
    if let Some(stem) = Path::new(&track.path).file_stem().and_then(|s| s.to_str()) {
        for b in stem.bytes() {
            mix_byte(&mut h, b.to_ascii_lowercase());
        }
    }
    for &val in &[
        (track.bpm * 2.0).round() as u64,
        track.duration.round() as u64,
        track.drops.len() as u64,
    ] {
        for b in val.to_le_bytes() {
            mix_byte(&mut h, b);
        }
    }
    if !track.bands4.is_empty() {
        let step = (track.bands4.len() / 16).max(1);
        let mut sums = [0u64; 4];
        let mut cnt = 0u64;
        for f in track.bands4.iter().step_by(step) {
            for k in 0..4 {
                sums[k] += u64::from(f[k]);
            }
            cnt += 1;
        }
        for s in sums {
            mix_byte(&mut h, (s / cnt.max(1)) as u8);
        }
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    if h == 0 { 1 } else { h }
}

fn section_kind_slot(kind: SectionKind) -> usize {
    match kind {
        SectionKind::Intro => 0,
        SectionKind::Verse => 1,
        SectionKind::Build => 2,
        SectionKind::Drop => 3,
        SectionKind::Chorus => 4,
        SectionKind::Breakdown => 5,
        SectionKind::Bridge => 6,
        SectionKind::Outro => 7,
    }
}

fn rgb_distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (a[0] as i32 - b[0] as i32).abs()
        + (a[1] as i32 - b[1] as i32).abs()
        + (a[2] as i32 - b[2] as i32).abs()
}

#[inline]
fn blend_rgb(a: [u8; 3], b: [u8; 3], w: f32) -> [u8; 3] {
    let t = w.clamp(0.0, 1.0);
    [
        (a[0] as f32 * (1.0 - t) + b[0] as f32 * t).round().clamp(0.0, 255.0) as u8,
        (a[1] as f32 * (1.0 - t) + b[1] as f32 * t).round().clamp(0.0, 255.0) as u8,
        (a[2] as f32 * (1.0 - t) + b[2] as f32 * t).round().clamp(0.0, 255.0) as u8,
    ]
}

fn resolved_sections(track: &Track) -> Vec<TrackSection> {
    if !track.labeled_sections.is_empty() {
        return track.labeled_sections.clone();
    }
    let dur = track.duration.max(0.0);
    if dur <= 0.1 {
        return vec![];
    }
    let mut cuts: Vec<f32> = track
        .sections
        .iter()
        .copied()
        .filter(|&t| t.is_finite() && t > 1.0 && t < dur - 1.0)
        .collect();
    cuts.sort_by(f32::total_cmp);
    let mut bounds = vec![0.0f32];
    for c in cuts {
        if c - *bounds.last().unwrap() >= 2.0 {
            bounds.push(c);
        }
    }
    if bounds.len() == 1 {
        let step = (240.0 / track.bpm.clamp(40.0, 240.0) * 8.0).clamp(6.0, 32.0);
        let mut t = step;
        while t < dur - 2.0 {
            bounds.push(t);
            t += step;
        }
    }
    bounds.push(dur);

    let mut out = Vec::with_capacity(bounds.len() - 1);
    for (i, w) in bounds.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let energy = if !track.waveform.is_empty() {
            let n = track.waveform.len();
            let ia = ((a / dur) * n as f32).floor().clamp(0.0, (n - 1) as f32) as usize;
            let ib = ((b / dur) * n as f32).ceil().clamp((ia + 1) as f32, n as f32) as usize;
            let sl = &track.waveform[ia..ib];
            (sl.iter().map(|&x| x * x).sum::<f32>() / sl.len().max(1) as f32)
                .sqrt()
                .clamp(0.0, 1.0)
        } else {
            0.5
        };
        let has_drop = track.drops.iter().any(|&d| (d - a).abs() < 1.5);
        let kind = if i == 0 && energy < 0.45 {
            SectionKind::Intro
        } else if i + 2 == bounds.len() && energy < 0.45 {
            SectionKind::Outro
        } else if has_drop || energy >= 0.72 {
            SectionKind::Drop
        } else if energy >= 0.48 {
            SectionKind::Build
        } else {
            SectionKind::Verse
        };
        out.push(TrackSection {
            start_s: a,
            end_s: b,
            kind,
            energy,
        });
    }
    out
}

fn preset_for_section(kind: SectionKind, focus: AimFocus) -> PositionPreset {
    match focus {
        AimFocus::Audience => PositionPreset::Crowd,
        AimFocus::Sky => PositionPreset::Sky,
        AimFocus::Cross => PositionPreset::Cross,
        AimFocus::Stage => PositionPreset::Center,
        AimFocus::Auto => match kind {
            SectionKind::Intro | SectionKind::Outro | SectionKind::Breakdown => PositionPreset::FanIn,
            SectionKind::Verse | SectionKind::Bridge => PositionPreset::VShape,
            SectionKind::Build => PositionPreset::AFrame,
            SectionKind::Drop | SectionKind::Chorus => PositionPreset::FanOut,
        }
    }
}

// Bound a smoothstep by the profile's peak velocity and acceleration. Scale
// both axes together so that a tight deadline shortens the move, not the beat.
fn motion_scale(f:&Fixture,pf:&Profile,from:Program,to:Program,seconds:f32)->f32{
    let c=&pf.physics;
    let available=(seconds-c.latency_ms*0.001-0.035).max(0.);
    let (old_pan,old_tilt)=mechanical_angles(f,from);
    let (pan,tilt)=mechanical_angles(f,to);
    let fit=|dist:f32,speed:f32,ramp:f32|{
        if dist<0.001{return 1.;}
        let velocity=speed*available/1.5;
        let accel=speed/ramp.max(0.001)*c.brake_ratio.min(1.)*available*available/6.;
        (velocity.min(accel)/dist).clamp(0.,1.)
    };
    fit((pan-old_pan).abs(),c.axis_speed(to.pt_speed,pf.effective_pan_speed(),pf.pan),c.pan_ramp_s)
        .min(fit((tilt-old_tilt).abs(),c.axis_speed(to.pt_speed,pf.effective_tilt_speed(),pf.tilt),c.tilt_ramp_s))
}

fn limit_motion(f:&Fixture,pf:&Profile,from:Program,to:&mut Program,seconds:f32){
    let scale=motion_scale(f,pf,from,*to,seconds);
    to.pan=from.pan+(to.pan-from.pan)*scale;
    to.tilt=from.tilt+(to.tilt-from.tilt)*scale;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GoboMood {
    Atmospheric,
    Geometric,
    Impact,
}

fn pick_gobo_for_mood(pf: &Profile, mood: GoboMood, seed: usize) -> u8 {
    let non_open: Vec<_> = pf.gobos.iter().filter(|g| g.gobo != "open").collect();
    if !non_open.is_empty() {
        let preferred: Vec<_> = non_open
            .iter()
            .copied()
            .filter(|g| {
                let k = g.gobo.as_str();
                match mood {
                    GoboMood::Atmospheric => {
                        matches!(k, "breakup" | "galaxy" | "flower" | "sun")
                    }
                    GoboMood::Geometric => {
                        matches!(k, "dots" | "ring" | "lines" | "squares")
                    }
                    GoboMood::Impact => {
                        matches!(k, "star" | "triangle" | "cross" | "sun")
                    }
                }
            })
            .collect();
        let pool = if preferred.is_empty() {
            &non_open
        } else {
            &preferred
        };
        let g = pool[seed % pool.len()];
        return ((g.from as u16 + g.to as u16) / 2) as u8;
    }
    if pf.channels.iter().any(|c| c == "gobo") {
        const ATMOS: [u8; 3] = [40, 72, 88];
        const GEOM: [u8; 3] = [24, 56, 72];
        const IMPACT: [u8; 3] = [32, 48, 80];
        let arr = match mood {
            GoboMood::Atmospheric => &ATMOS,
            GoboMood::Geometric => &GEOM,
            GoboMood::Impact => &IMPACT,
        };
        return arr[seed % arr.len()];
    }
    0
}

fn pick_prism_byte(pf: &Profile) -> u8 {
    if let Some(range) = pf.prism_on.first() {
        return ((range[0] as u16 + range[1] as u16) / 2) as u8;
    }
    if pf.channels.iter().any(|c| c == "prism") {
        return 200;
    }
    0
}

fn pick_frost_byte(pf: &Profile, level: f32) -> u8 {
    let t = level.clamp(0.0, 1.0);
    if let Some([lo, hi]) = pf.frost_range {
        return (lo as f32 + (hi as f32 - lo as f32) * t).round().clamp(0.0, 255.0) as u8;
    }
    if pf.channels.iter().any(|c| c == "frost") {
        return (200.0 * t).round().clamp(0.0, 255.0) as u8;
    }
    0
}

pub fn gc_orphaned_auto_scenes(show: &mut Show) {
    let mut used: std::collections::BTreeSet<u32> = show.cues.iter().map(|c| c.scene).collect();
    for slot in &show.media_slots {
        for c in &slot.cues {
            used.insert(c.scene);
        }
    }
    show.scenes.retain(|s| {
        if s.name.starts_with(AUTO_CUE_PREFIX) || s.name.starts_with("AI ") {
            used.contains(&s.id) || show.on_air.contains(&s.id)
        } else {
            true
        }
    });
    let valid_ids: std::collections::BTreeSet<u32> = show.scenes.iter().map(|s| s.id).collect();
    show.on_air.retain(|id| valid_ids.contains(id));
}

type LaneColors = ([u8;3],[u8;3],[u8;3]);

#[allow(clippy::too_many_arguments)]
fn lane_palette(
    section: SectionKind,
    directive: &ShowDirective,
    lane: LaneRole,
    combo: BeamCombo,
    led_palette: Option<LaneColors>,
    led_weight: f32,
    sec_occ: usize,
    salt: u64,
    prev_beam_primary: Option<[u8; 3]>,
) -> (usize, LaneColors) {
    // Recurring sections keep their colour identity, independent of the cue index.
    let motif = match section {
        SectionKind::Intro | SectionKind::Outro | SectionKind::Breakdown => 0,
        SectionKind::Verse | SectionKind::Bridge => 1,
        SectionKind::Build => 2,
        SectionKind::Drop | SectionKind::Chorus => 3,
    };
    let (base_p, base_s, base_a) = if salt == 0 {
        // Keep explicitly chosen palettes and video sync. Otherwise separate shafts from the wash.
        match (directive.palette_family, combo, lane) {
            (PaletteFamily::Auto, BeamCombo::Prism, LaneRole::BeamsMovers) => {
                let rgb = match section {
                    SectionKind::Drop => [255; 3],
                    SectionKind::Chorus | SectionKind::Bridge => [255, 194, 138],
                    SectionKind::Build => [0, 229, 255],
                    _ => [176, 224, 255],
                };
                (rgb, rgb, [255; 3])
            }
            (PaletteFamily::Auto, BeamCombo::Prism, _) => match section {
                SectionKind::Drop => ([32, 76, 220], [0, 206, 255], [255; 3]),
                SectionKind::Chorus | SectionKind::Bridge => ([176, 25, 68], [255, 111, 47], [255; 3]),
                _ => ([18, 55, 122], [89, 150, 255], [255; 3]),
            },
            (PaletteFamily::Auto, BeamCombo::Sweep, LaneRole::BeamsMovers) => {
                ([255; 3], [245, 32, 32], [255; 3])
            }
            (PaletteFamily::Auto, BeamCombo::Hourglass, LaneRole::BeamsMovers) => {
                ([255; 3], [185, 221, 255], [255; 3])
            }
            (PaletteFamily::Auto, BeamCombo::Sweep, _) => {
                palette_colors(PaletteFamily::RockRedWhite, 0)
            }
            (PaletteFamily::Auto, BeamCombo::Hourglass, _) => {
                ([19, 70, 159], [215, 236, 255], [235, 250, 255])
            }
            _ => palette_colors(directive.palette_family, motif),
        }
    } else {
        let mut theme_idx = (salt as usize)
            .wrapping_add(sec_occ.wrapping_mul(3))
            .wrapping_add(motif);
        if matches!(section, SectionKind::Drop | SectionKind::Chorus) {
            if let Some(prev_rgb) = prev_beam_primary {
                for _ in 0..4 {
                    let (cand, _, _) = palette_colors(directive.palette_family, theme_idx);
                    if rgb_distance(cand, prev_rgb) >= 160 {
                        break;
                    }
                    theme_idx = theme_idx.wrapping_add(1);
                }
            }
        }
        let (p, s, a) = palette_colors(directive.palette_family, theme_idx);
        match (directive.palette_family, combo, lane) {
            (PaletteFamily::Auto, BeamCombo::Prism, LaneRole::BeamsMovers) => {
                let beam = match (salt as usize + sec_occ) % 4 {
                    0 => [255, 255, 255],
                    1 => [255, 194, 138],
                    2 => [176, 224, 255],
                    _ => [0, 229, 255],
                };
                (beam, p, a)
            }
            (PaletteFamily::Auto, _, LaneRole::BeamsMovers) => {
                if matches!(section, SectionKind::Drop | SectionKind::Chorus)
                    && (sec_occ + salt as usize) % 3 == 1
                {
                    ([255, 255, 255], p, s)
                } else {
                    (p, s, a)
                }
            }
            (PaletteFamily::Auto, _, _) => (s, p, a),
            (_, _, LaneRole::BeamsMovers) => (p, s, a),
            _ => (s, p, a),
        }
    };
    let colors = if let Some((lp, ls, la)) = led_palette {
        (
            blend_rgb(base_p, lp, led_weight),
            blend_rgb(base_s, ls, led_weight),
            blend_rgb(base_a, la, led_weight),
        )
    } else {
        (base_p, base_s, base_a)
    };
    (motif, colors)
}

#[allow(clippy::too_many_arguments)]
fn build_lane_scene(
    show: &mut Show,
    topo: &RigTopology,
    node_indices: &[usize],
    lane: LaneRole,
    sec: &TrackSection,
    sec_idx: usize,
    sec_occ: usize,
    salt: u64,
    directive: &ShowDirective,
    motif: usize,
    (c_primary,c_secondary,c_accent): LaneColors,
    previous: &Looks,
    move_s: f32,
    formation: Option<&Formation>,
    combo: BeamCombo,
    cfg: &AiShowConfig,
    rotation: Option<crate::model::PrismSync>,
) -> u32 {
    let energy = (sec.energy * 0.65 + directive.energy_bias * 0.35).clamp(0.1, 1.0);
    let is_peak = matches!(sec.kind, SectionKind::Drop | SectionKind::Chorus);
    let is_calm = matches!(
        sec.kind,
        SectionKind::Intro | SectionKind::Breakdown | SectionKind::Outro
    );

    let mix = cfg.beam_combo == BeamCombo::Mix;
    let step_count = if !mix && combo==BeamCombo::Off && is_peak && lane==LaneRole::BeamsMovers && directive.motion_genre!=MotionGenre::Ballad {4}else{1};

    let spread = (0.7 + energy * 0.7).clamp(0.6, 1.5);
    let front_bias = match directive.aim_focus {
        AimFocus::Audience => 0.9,
        AimFocus::Stage => 0.2,
        _ => 0.55,
    };

    let mut steps = Vec::with_capacity(step_count);
    let preset = directive.motion_genre.opening(sec.kind, directive.aim_focus);
    let opening=match combo {
        BeamCombo::Prism=>Pose::Prism(false),
        BeamCombo::Fans=>Pose::Fans(true),
        BeamCombo::Spiral=>Pose::Spiral(0),
        BeamCombo::Hourglass=>Pose::Hourglass(true),
        BeamCombo::Sweep if mix=>Pose::Fans(false),
        BeamCombo::Sweep=>Pose::Sweep(0),
        BeamCombo::Flyout=>Pose::FlyoutBase,
        BeamCombo::DepthWave=>Pose::DepthWave(0),
        _=>Pose::Aim(preset),
    };
    let positions = formation.filter(|_|lane==LaneRole::BeamsMovers).map(|g|g.positions(show,topo,node_indices,previous,opening,
        move_s,directive.motion_genre==MotionGenre::Ballad));
    for s_idx in 0..step_count {
        let mut looks = Looks::new();

        for &nidx in node_indices {
            let node = &topo.nodes[nidx];
            let f = &show.fixtures[node.fixture_idx];
            let pf = &show.profiles[f.profile];
            // Defense-in-depth Pyro Safe check
            if show.is_pyro(f) || pf.is_effect() || pf.unverified {
                continue;
            }

            let column=formation.map(|g|g.columns[nidx]);
            let pos_i=if let Some(col)=column { col.index } else if directive.symmetry {
                (2*node.slot_in_cluster).abs_diff(node.cluster_len.saturating_sub(1))/2
            }else{node.slot_in_cluster};
            let from=previous.get(&f.id).copied().unwrap_or(f.home);
            let mut p = Program{pan:from.pan,tilt:from.tilt,pt_speed:f.home.pt_speed,..Default::default()};
            if let Some(angles)=&positions {
                if let Some(&pt)=angles.get(&f.id) {(p.pan,p.tilt)=pt;}
            }else if node.caps.has_pan_tilt && lane==LaneRole::BeamsMovers
                && directive.motion_genre!=MotionGenre::Still && (!is_calm || previous.is_empty()) {
                (p.pan,p.tilt)=topo.aim_from(show,nidx,preset,spread,front_bias,from);
                limit_motion(f,pf,from,&mut p,move_s);
            }
            let slot_color = if pos_i%2==0 || is_calm {c_primary}else{c_secondary};

            match lane {
                LaneRole::BeamsMovers if combo == BeamCombo::Prism => {
                    p.rgb = c_primary;
                    p.dim = 0.;
                    if let Some(col) = column.filter(|c| c.count > 0) {
                        geometry::split_beam(&mut p, pf, cfg.prism_rays, 18., rotation);
                        p.dim = if is_peak { 1. } else if col.index > 0 { 0. }
                            else if is_calm { 0.62 } else { 0.88 };
                    }
                }
                LaneRole::BeamsMovers => {
                    p.rgb = slot_color;
                    p.dim = if is_calm {
                        0.48 + 0.22 * energy
                    } else if is_peak {
                        (0.85 + 0.15 * directive.drop_intensity).clamp(0.0, 1.0)
                    } else {
                        0.74
                    };

                    // A prism multiplies every line. Reserve it for an explicitly requested edge accent.
                    let accent=column.is_some_and(|c|c.index+1==c.count && is_peak
                        && directive.movement_style==MovementStyle::Aggressive);
                    match node.role {
                        _ if mix || (column.is_some() && !accent) => {
                            p.zoom=0.035;
                            p.focus=220;
                        }
                        FixtureRole::Beam => match sec.kind {
                            SectionKind::Intro | SectionKind::Outro => {
                                p.zoom = 0.08;
                                if node.caps.has_gobo && pos_i % 2 == 0 {
                                    p.gobo = pick_gobo_for_mood(pf, GoboMood::Geometric, motif + pos_i);
                                    p.gobo_rot = 18;
                                }
                            }
                            SectionKind::Verse | SectionKind::Bridge => {
                                p.zoom = 0.13;
                                p.focus = 188;
                                if node.caps.has_gobo {
                                    p.gobo = pick_gobo_for_mood(pf, GoboMood::Geometric, motif);
                                    p.gobo_rot = 26;
                                }
                            }
                            SectionKind::Build => {
                                // Razor-sharp open beam building tension before Drop
                                p.zoom = 0.04;
                                p.focus = 220;
                                p.gobo = 0;
                                p.prism = 0;
                            }
                            SectionKind::Drop | SectionKind::Chorus => {
                                // Keep gobo and prism steady throughout the dimmer chase.
                                if directive.movement_style==MovementStyle::Aggressive || sec.kind==SectionKind::Drop {
                                    p.zoom = 0.28;
                                    p.focus = 200;
                                    if node.caps.has_gobo {
                                        p.gobo = pick_gobo_for_mood(pf, GoboMood::Impact, motif);
                                        p.gobo_rot = 48;
                                    }
                                    if node.caps.has_prism {
                                        p.prism = pick_prism_byte(pf);
                                        p.prism_rot = 64;
                                    }
                                } else {
                                    p.zoom = 0.06;
                                    p.focus = 220;
                                }
                            }
                            SectionKind::Breakdown => {
                                p.zoom = 0.26;
                                if node.caps.has_gobo {
                                    p.gobo = pick_gobo_for_mood(pf, GoboMood::Atmospheric, motif);
                                    p.gobo_rot = 16;
                                }
                                if node.caps.has_prism {
                                    p.prism = pick_prism_byte(pf);
                                    p.prism_rot = 22;
                                }
                                if node.caps.has_frost {
                                    p.frost = pick_frost_byte(pf, 0.35);
                                }
                            }
                        },
                        FixtureRole::Spot => match sec.kind {
                            SectionKind::Intro | SectionKind::Breakdown | SectionKind::Outro => {
                                p.zoom = 0.44;
                                if node.caps.has_gobo {
                                    p.gobo = pick_gobo_for_mood(pf, GoboMood::Atmospheric, motif);
                                    p.gobo_rot = 20;
                                }
                                if node.caps.has_frost {
                                    p.frost = pick_frost_byte(pf, 0.40);
                                }
                            }
                            SectionKind::Build => {
                                p.zoom = 0.20;
                                p.iris = 180;
                                p.focus = 210;
                            }
                            _ => {
                                p.zoom = 0.34;
                                p.iris = 255;
                                p.focus = 205;
                                if node.caps.has_gobo {
                                    p.gobo = pick_gobo_for_mood(pf, GoboMood::Geometric, motif);
                                    p.gobo_rot = 36;
                                }
                                if is_peak && node.caps.has_prism {
                                    p.prism = pick_prism_byte(pf);
                                    p.prism_rot = 52;
                                }
                            }
                        },
                        _ => {
                            p.zoom = if is_peak { 0.14 } else { 0.26 };
                        }
                    }

                    if let (Some(g),Some(col))=(formation,column) {
                        let (secondary,level)=g.level_for(col,sec.kind,sec_occ,s_idx,sec.energy,salt);
                        let echo=mix && combo==BeamCombo::Sweep && col.index/3%2==1;
                        p.rgb=if secondary || echo {c_secondary}else{c_primary};
                        p.dim*=level;
                        if matches!(combo,BeamCombo::Hourglass|BeamCombo::Sweep) && !secondary {
                            p.dim*=0.78;
                        }
                        if let Some(level)=g.extra_level(col,opening,sec.kind,sec.energy) {p.dim=level;}
                    }else{
                        if node.cluster_len>=8 && ((is_calm && pos_i%3!=0)
                            || (matches!(sec.kind,SectionKind::Verse|SectionKind::Bridge) && pos_i%2!=0)) {
                            p.dim=0.;
                        }
                        if is_peak && s_idx>0 && (pos_i + 4 - s_idx)%3!=0 {p.dim*=0.30;}
                    }
                }
                LaneRole::WashPars => {
                    let wash_var = (sec_idx + salt as usize) % 4;
                    p.rgb = if salt == 0 && !mix {
                        c_primary
                    } else {
                        match wash_var {
                            1 => if f.pos.z < 0.0 { c_primary } else { c_secondary },
                            2 => if pos_i % 3 == 0 { c_secondary } else { c_primary },
                            3 => if pos_i % 2 == 0 { c_primary } else { c_secondary },
                            _ => c_primary,
                        }
                    };
                    p.dim = if is_calm {
                        0.38
                    } else if is_peak {
                        0.90
                    } else {
                        0.66
                    };
                    if is_calm {
                        p.rgb = blend_rgb(p.rgb, [255, 214, 165], 0.35);
                        if node.caps.has_amber {
                            p.amber = 120;
                        }
                    }
                    if node.role == FixtureRole::MovingWash {
                        if directive.uses_formation() && node.caps.has_pan_tilt {
                            let wash_preset = if salt == 0 && !mix {
                                PositionPreset::Curtain
                            } else {
                                match (sec_idx + salt as usize) % 4 {
                                    1 => PositionPreset::FanIn,
                                    2 => PositionPreset::VShape,
                                    3 => PositionPreset::AFrame,
                                    _ => PositionPreset::Curtain,
                                }
                            };
                            // Keep the wash behind the beam pattern, even if home points across the stage.
                            (p.pan,p.tilt)=topo.aim_from(show,nidx,wash_preset,0.85,0.15,from);
                            limit_motion(f,pf,from,&mut p,move_s);
                            p.dim*=0.54;
                            p.zoom=if wash_preset==PositionPreset::Curtain {0.80} else {0.70};
                        } else {
                            p.zoom = if is_calm {
                                0.85
                            } else if sec.kind == SectionKind::Build {
                                0.38
                            } else if is_peak {
                                0.20
                            } else {
                                0.58
                            };
                        }
                        if is_calm && node.caps.has_frost {
                            p.frost = pick_frost_byte(pf, 0.55);
                        }
                    }
                    if mix && !is_calm && matches!(sec.kind, SectionKind::Build | SectionKind::Drop)
                        && (sec_idx + salt as usize) % 2 == 1
                    {
                        p.fx = 9;
                        p.size = 0.28;
                        p.beats = 4.0;
                        p.fx_slot = Some((pos_i as f32 * 0.25).rem_euclid(1.0));
                    }
                }
                LaneRole::PixelBars => {
                    p.rgb = slot_color;
                    p.color_secondary = Some(c_secondary);
                    p.dim = if is_calm { 0.45 } else { 0.90 };
                    let px_var = (sec_idx + salt as usize) % 4;
                    match sec.kind {
                        SectionKind::Intro | SectionKind::Breakdown | SectionKind::Outro => {
                            match px_var {
                                1 if mix => {
                                    p.fx = 9;
                                    p.beats = 8.0;
                                    p.size = 0.42;
                                    p.fx_spread_mode = SpreadMode::CenterOut;
                                }
                                2 if mix => {
                                    p.fx = 12;
                                    p.beats = 8.0;
                                    p.spread = 0.5;
                                    p.fx_spread_mode = SpreadMode::Linear;
                                }
                                _ => {
                                    p.fx = 0;
                                }
                            }
                            if mix { p.dim *= 0.65; }
                        }
                        SectionKind::Verse | SectionKind::Bridge | SectionKind::Build => {
                            if mix || combo != BeamCombo::Off {
                                p.rgb = if PositionPreset::is_floor_mounted(f, &show.stage) { c_secondary } else { c_primary };
                            }
                            let (fx, spread_mode, dir) = match px_var {
                                1 => (14, SpreadMode::CenterOut, FxDir::Bounce),
                                2 => (8, SpreadMode::OddEven, FxDir::Forward),
                                3 => (12, SpreadMode::Linear, FxDir::Bounce),
                                _ => (12, SpreadMode::EdgesIn, FxDir::Forward),
                            };
                            p.fx = fx;
                            p.beats = if fx == 8 {
                                cfg.hit_rate.beats(directive.motion_genre, sec.kind)
                            } else if sec.kind == SectionKind::Build {
                                2.0
                            } else {
                                4.0
                            };
                            p.spread = 0.65;
                            p.fx_spread_mode = spread_mode;
                            p.fx_dir = dir;
                            if fx == 8 {
                                p.size = 0.72;
                            }
                        }
                        SectionKind::Drop | SectionKind::Chorus => {
                            if mix || combo != BeamCombo::Off {
                                p.rgb = if PositionPreset::is_floor_mounted(f, &show.stage) { c_secondary } else { c_primary };
                            }
                            let (fx, spread_mode, dir) = match px_var {
                                1 => (14, SpreadMode::OddEven, FxDir::Forward),
                                2 => (12, SpreadMode::EdgesIn, FxDir::Bounce),
                                3 => (13, SpreadMode::Linear, FxDir::Reverse),
                                _ => (13, SpreadMode::CenterOut, FxDir::Bounce),
                            };
                            p.fx = fx;
                            p.beats = 2.0;
                            p.spread = 0.85;
                            p.fx_spread_mode = spread_mode;
                            p.fx_dir = dir;
                        }
                    }
                }
                LaneRole::StrobeBlinder => {
                    let is_strobe = node.role == FixtureRole::Strobe;
                    let is_blinder = node.role == FixtureRole::Blinder;
                    if is_strobe && !directive.allow_strobe {
                        p.dim = 0.0;
                    } else if is_blinder && !directive.allow_blinder {
                        p.dim = 0.0;
                    } else if matches!(sec.kind, SectionKind::Drop | SectionKind::Chorus) {
                        p.rgb = if is_blinder { [255, 212, 138] } else { [255, 250, 240] };
                        p.white = if is_blinder { 180 } else { 255 };
                        if is_blinder && node.caps.has_amber {
                            p.amber = 255;
                        }
                        p.dim = if is_strobe && directive.allow_strobe {
                            0.85 * directive.drop_intensity
                        } else if directive.allow_blinder {
                            0.90 * directive.drop_intensity
                        } else {
                            0.0
                        };
                        if is_strobe && directive.allow_strobe {
                            p.strobe = if sec.kind == SectionKind::Drop { 0.80 } else { 0.45 };
                        }
                    } else if is_blinder && sec.kind == SectionKind::Build && directive.allow_blinder {
                        p.rgb = [255, 210, 145];
                        if node.caps.has_amber {
                            p.amber = 220;
                        }
                        p.dim = 0.45;
                    } else {
                        p.dim = 0.0;
                    }
                }
                LaneRole::Accents => {
                    p.rgb = c_accent;
                    p.dim = if is_calm { 0.35 } else { 0.78 };
                }
            }

            if (mix || cfg.beam_combo==BeamCombo::Prism) && !cfg.allow_gobo && lane==LaneRole::BeamsMovers {
                if mix && pf.physics.bidirectional_prism {p.prism_rot=128;}
                p.gobo=pf.gobos.iter().find(|slot|slot.gobo=="open").map_or(0,|slot|slot.from);
                p.gobo_rot=0;
            }
            if matches!(lane,LaneRole::WashPars|LaneRole::PixelBars) {
                if combo==BeamCombo::Prism {p.dim*=0.32;}
                if mix {
                    p.dim*=if lane==LaneRole::PixelBars {
                        if is_peak {0.68}else{0.55}
                    }else if is_peak {0.48}else{0.65};
                }
            }
            if mix { p.dim*=(0.20+1.6*sec.energy).clamp(0.,1.); }
            if pf.wheel_only(){
                p.rgb=pf.wheel[pf.nearest_wheel(p.rgb)].1;
                p.fx=0;
            }
            if lane==LaneRole::BeamsMovers && matches!(opening,Pose::FlyoutBase) {
                if let Some(col)=column.filter(|c|c.layer==geometry::RigLayer::Main) {
                    BeamCombo::apply_flyout(&mut p,col,directive.motion_genre,cfg.hit_rate);
                }
            }else if !mix || (lane==LaneRole::BeamsMovers && (matches!(combo,BeamCombo::Spiral|BeamCombo::Chase) || (combo==BeamCombo::DepthWave && sec.kind==SectionKind::Build))) {
                if let Some(col)=column.filter(|c|c.layer==geometry::RigLayer::Main) {
                    let var = if salt == 0 { 0 } else { sec_idx + salt as usize };
                    combo.chase_variant(&mut p,col,sec.kind,directive.motion_genre,cfg.hit_rate,var);
                }
            }
            looks.insert(f.id, p);
        }

        steps.push(Step { looks, length: 1.0 });
    }

    let auto_page = ensure_auto_page(show);
    let base_looks = steps.first().map(|s| s.looks.clone()).unwrap_or_default();
    if mix || combo!=BeamCombo::Off {steps.clear();}
    let chase_beats = if is_peak { 1.0 } else { 2.0 };
    let id = show.id();
    let label = format!("{AUTO_CUE_PREFIX}{} · {} {}",lane.name(),sec.kind.label(),sec_idx+1);
    show.scenes.push(Scene {
        id,
        name: label,
        color: c_primary,
        page: auto_page,
        flash: false,
        fade: if is_calm { 1.2 } else { 0.35 },
        looks: base_looks,
        level: 1.0,
        chase: Chase {
            steps,
            sync: true,
            seconds: (chase_beats * 60.0 / show.bpm.max(40.0)).max(0.25),
            beats: chase_beats,
            crossfade: if is_peak { 0.2 } else { 0.7 },
            mode: 0,
            speed: 1.0,
        },
        merge: MergeMode::Ltp,
        source_fx: None,
        ..Default::default()
    });
    id
}

fn transition(show:&mut Show,track:usize,name:&str,at:f32,looks:Looks,fade:f32,position:f32){
    let scene=show.id();
    let page=ensure_auto_page(show);
    let name=format!("{AUTO_CUE_PREFIX}{} · {name}",show.tracks[track]);
    show.scenes.push(Scene{id:scene,page,name:name.clone(),looks,level:1.,merge:MergeMode::Ltp,..Default::default()});
    show.cues.push(Cue{scene,track,name,timed:true,at,fade,pos_fade:Some(position),..Default::default()});
}

pub fn orchestrate_auto_show(
    show: &mut Show,
    track: &Track,
    directive: &ShowDirective,
    cfg: &mut AiShowConfig,
    opts: &AutoProgramOptions,
) -> AutoProgramReport {
    let topo = RigTopology::analyze(show, opts.active_layout, &cfg.groups);
    if topo.nodes.is_empty() {
        return AutoProgramReport {
            summary: "No non-pyro lighting fixtures available.".into(),
            ..Default::default()
        };
    }

    let end=track.ending.map_or(track.duration,|e|e.at).clamp(0.,track.duration.max(0.));
    let mut sections=resolved_sections(track);
    sections.retain(|sec|sec.start_s<end && sec.end_s>sec.start_s);
    for sec in &mut sections{sec.end_s=sec.end_s.min(end);}
    let directive=&ShowDirective{
        palette_family:if cfg.palette_override!=PaletteFamily::Auto {cfg.palette_override}else{directive.palette_family},
        motion_genre:cfg.motion_genre.resolve(directive,Some(track)),
        allow_strobe:directive.allow_strobe && cfg.allow_strobe,
        allow_blinder:directive.allow_blinder && cfg.allow_blinder,
        ..directive.clone()
    };
    if sections.is_empty() {
        return AutoProgramReport {
            summary: "Track has no sections or duration to program.".into(),
            ..Default::default()
        };
    }

    // Group topology nodes by role lane, only for roles present on the rig.
    let mut by_lane: BTreeMap<LaneRole, Vec<usize>> = BTreeMap::new();
    let wash_leads=topo.routing.aerial.first().is_some_and(|&i| topo.nodes[i].role==FixtureRole::MovingWash);
    for (nidx, node) in topo.nodes.iter().enumerate() {
        let lane = if wash_leads && node.role==FixtureRole::MovingWash {
            LaneRole::BeamsMovers
        }else{LaneRole::from_fixture_role(node.role)};
        by_lane.entry(lane).or_default().push(nidx);
    }

    let needed=by_lane.keys().filter(|role| !show.tracks.iter().any(|t| t==role.name())).count();
    if needed+show.tracks.len()>16{
        return AutoProgramReport{summary:"Not enough free tracks to program this rig.".into(),..Default::default()};
    }
    // Map each present LaneRole to a track index in `show.tracks`.
    let mut lane_tracks: Vec<(LaneRole, usize, Vec<usize>)> = Vec::with_capacity(by_lane.len());
    for (lane, node_indices) in by_lane {
        let track_idx = ensure_track_lane(show, lane.name());
        lane_tracks.push((lane, track_idx, node_indices));
    }

    // Keep pinned, explicitly edited and protected lanes in their manual GO order.
    show.cues.retain(|c| !c.is_generated() || c.pin.is_some() || opts.locked.contains(&c.track)
        || !opts.regenerate_lane.map_or(opts.replace_auto_cues, |lane|lane==c.track));
    let manual_count=show.cues.len();
    let retained:std::collections::BTreeSet<_>=show.cues.iter().filter(|c|c.timed)
        .map(|c|(c.track,(c.at*show.fps as f32).round() as i64)).collect();
    let bpm = track.bpm.clamp(40.0, 240.0);
    let nominal_beat = 60.0 / bpm;
    let blackout_before_drop = directive.blackout_before_drop && cfg.blackout_before_drop;
    let led_weight = if opts.sync_led_video {
        directive.led_color_weight.max(cfg.led_color_weight).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let use_haze = opts.auto_haze || directive.auto_haze || cfg.auto_haze;

    let first_scene=show.scenes.len();
    let mut lanes_used = Vec::new();
    let has_strobe=lane_tracks.iter().any(|(role,_,ids)|*role==LaneRole::StrobeBlinder &&
        ids.iter().any(|&i|topo.nodes[i].role==FixtureRole::Strobe));
    let fps=show.fps.max(1) as f32;
    let effective_combo = if cfg.prism_mode == PrismMode::Always && cfg.beam_combo == BeamCombo::Mix {
        BeamCombo::Prism
    } else {
        cfg.beam_combo
    };
    let mix = effective_combo==BeamCombo::Mix && directive.uses_formation();
    let soft = directive.motion_genre==MotionGenre::Ballad;
    let salt = track_variation_salt(track, cfg.seed);
    if mix {
        // Adjacent labels on a steady passage do not warrant another entrance.
        sections.dedup_by(|next,prior| {
            if next.kind!=SectionKind::Drop && next.kind==prior.kind && (next.start_s-prior.end_s).abs()<0.02
                && (next.energy-prior.energy).abs()<0.12
                && next.end_s-prior.start_s<=48.*nominal_beat {
                prior.end_s=next.end_s;
                true
            } else {false}
        });
        // Split long uniform sections (> 52 beats) into 32-beat chapters aligned to downbeats.
        let mut chaptered = Vec::with_capacity(sections.len());
        let max_len = 52.0 * nominal_beat;
        let chapter_len = 32.0 * nominal_beat;
        let min_tail = 16.0 * nominal_beat;
        for sec in sections {
            if sec.end_s - sec.start_s <= max_len {
                chaptered.push(sec);
                continue;
            }
            let mut cur = sec.start_s;
            while sec.end_s - cur > max_len {
                let target = cur + chapter_len;
                let bi = track.beats.partition_point(|&b| b < target);
                let cut = track
                    .beats
                    .get(bi)
                    .copied()
                    .filter(|&b| b - cur >= min_tail && sec.end_s - b >= min_tail)
                    .unwrap_or(target);
                if cut <= cur + 1.0 || sec.end_s - cut < min_tail {
                    break;
                }
                chaptered.push(TrackSection {
                    start_s: cur,
                    end_s: cut,
                    kind: sec.kind,
                    energy: sec.energy,
                });
                cur = cut;
            }
            if sec.end_s - cur > 0.05 {
                chaptered.push(TrackSection {
                    start_s: cur,
                    end_s: sec.end_s,
                    kind: sec.kind,
                    energy: sec.energy,
                });
            }
        }
        sections = chaptered;
    }
    let want_prism = matches!(effective_combo, BeamCombo::Prism)
        || (effective_combo == BeamCombo::Mix && cfg.prism_mode != PrismMode::Off);
    let prism = if want_prism && directive.uses_formation() && !cfg.parallel_beams {
        lane_tracks.iter().find(|(lane,_,_)| *lane==LaneRole::BeamsMovers)
            .and_then(|(_,_,ids)| Formation::prism_bank(show,&topo,ids))
    } else {None};
    let combo_mode = if effective_combo==BeamCombo::Prism && prism.is_none() {BeamCombo::Off} else {effective_combo};
    let mut sec_prev_beam: BTreeMap<usize, Option<[u8; 3]>> = BTreeMap::new();
    for &(lane, track_idx, ref node_indices) in &lane_tracks {
        if opts.locked.contains(&track_idx) || opts.regenerate_lane.is_some_and(|l|l!=track_idx) {continue;}
        let manual_end=show.cues[..manual_count].iter().filter(|c| c.timed &&
            (c.track==track_idx||matches!(c.action,CueAction::Blackout{all:true})) &&
            (c.ending || (matches!(c.action,CueAction::Blackout{..}) && c.at>=end-2.*nominal_beat)))
            .map(|c|c.at).min_by(f32::total_cmp);
        let free=|at:f32| manual_end.is_none_or(|t|at<t) &&
            !retained.contains(&(track_idx,(at*fps).round() as i64));
        let pair_bars=lane==LaneRole::PixelBars && combo_mode!=BeamCombo::Off;
        let mut regular=((lane==LaneRole::BeamsMovers && combo_mode!=BeamCombo::Prism || pair_bars) && directive.uses_formation())
            .then(||Formation::new(show,&topo,node_indices,cfg.parallel_beams));
        if mix && lane==LaneRole::BeamsMovers {
            if let Some(g)=&mut regular {g.arrange_mix(prism.as_ref(), cfg.fan_width, cfg.use_floor_halo);}
        }
        let formation=if lane==LaneRole::BeamsMovers {regular.as_ref().or(prism.as_ref())} else {regular.as_ref()};
        let mut next_prism=f32::NEG_INFINITY;
        let mut rotation=None;
        let mut previous=Looks::new();
        let mut last_settled=0.;
        let mut last_at=0.;
        let mut first=true;
        let mut kind_counts=[0usize;8];
        let mut non_calm_occ=0usize;
        let mut prev_combo: Option<BeamCombo> = None;
        let mut prev_beam_primary: Option<[u8; 3]> = None;
        let mut fan_used_in_run = false;
        for (sec_idx,sec) in sections.iter().enumerate(){
            let at=sec.start_s;
            let dur=sec.end_s-at;
            let peak=matches!(sec.kind,SectionKind::Drop|SectionKind::Chorus);
            let drop=sec.kind==SectionKind::Drop;
            let kind_slot = section_kind_slot(sec.kind);
            let kind_occ = kind_counts[kind_slot];
            kind_counts[kind_slot] += 1;
            let calm = matches!(sec.kind, SectionKind::Intro | SectionKind::Breakdown | SectionKind::Outro);
            let sec_occ = if calm {
                kind_occ
            } else {
                let o = non_calm_occ;
                non_calm_occ += 1;
                o
            };
            if sec.kind != SectionKind::Chorus {
                fan_used_in_run = false;
            }
            let blinder=lane==LaneRole::StrobeBlinder;
            let rest=mix && (calm || sec.energy<0.26);
            if blinder && mix && (!peak || soft || sec.energy<0.78 || (!directive.allow_blinder && !directive.allow_strobe)) {continue;}
            if !free(at)||dur<1./fps {continue;}
            if blinder && (!peak || !node_indices.iter().any(|&i|match topo.nodes[i].role{
                FixtureRole::Blinder=>directive.allow_blinder,
                FixtureRole::Strobe=>directive.allow_strobe,
                _=>false,
            })){continue;}
            if first {lanes_used.push(lane.name().to_string());first=false;}
            let local=track.beats.partition_point(|&t|t<=at);
            let beat_s=if local>0 && local<track.beats.len(){
                (track.beats[local]-track.beats[local-1]).clamp(0.25,1.5)
            }else{nominal_beat};
            let beams=lane==LaneRole::BeamsMovers;
            let mut lead=if beams && peak && !previous.is_empty() {
                ((at-last_at)*0.5_f32).min(at-last_settled).min(4.*beat_s).max(0.)
            }else{0.};
            if lead<0.2 || !free(at-lead) || show.cues[..manual_count].iter().any(|c|
                c.timed && c.track==track_idx && c.at>=at-lead && c.at<at) {lead=0.;}
            let led=if opts.sync_led_video && led_weight>0.01{
                track.visual_timeline.as_ref().and_then(|vt|vt.palette_at(at))
            }else{None};
            let combo=if directive.uses_formation() && (formation.is_some() || lane==LaneRole::WashPars) {
                let mode=combo_mode.section_for(sec.kind,cfg.parallel_beams,kind_occ,prev_combo,salt,soft);
                if mix && (rest || (peak && sec.energy<0.62)) {BeamCombo::Off}
                else if mix && sec.kind==SectionKind::Verse && (sec.energy<0.55 || !matches!(directive.motion_genre, MotionGenre::Edm|MotionGenre::Techno)) {BeamCombo::Off}
                else if mode==BeamCombo::Spiral && dur<beat_s*11. {BeamCombo::Chase} else {mode}
            }else{BeamCombo::Off};
            prev_combo = Some(combo);
            let prev_beam_ref = if beams {
                sec_prev_beam.insert(sec_idx, prev_beam_primary);
                prev_beam_primary
            } else {
                sec_prev_beam.get(&sec_idx).copied().flatten()
            };
            let pal_occ = if mix && salt != 0 { sec_occ } else { kind_occ };
            let (motif,colors)=lane_palette(sec.kind,directive,lane,combo,led,led_weight,pal_occ,salt,prev_beam_ref);
            if beams && peak {
                prev_beam_primary = Some(colors.0);
            }
            let mut cut=0.;
            let fan=mix && beams && combo==BeamCombo::Sweep && !fan_used_in_run && lead>=3.*beat_s && sec.energy>=0.76
                && dur>=16.*beat_s && track.hits.iter().filter(|&&t| t>=at-beat_s*0.2 && t<at+beat_s*8.).take(4).count()==4;
            if fan && free(at-beat_s) && lane_tracks.iter().any(|(role,_,_)|*role==LaneRole::WashPars) {
                cut=beat_s;
                fan_used_in_run = true;
            }
            if ((drop && blackout_before_drop) || (mix && peak)) && lead>=0.4 && (!mix || sec.energy>=0.65) {
                let mut need=if drop && blackout_before_drop { beat_s*0.75 } else { 0. };
                if let Some(g)=&formation {
                    // The active wheels must reach the chosen slot before the downbeat.
                    for &i in node_indices {
                        let f=&show.fixtures[topo.nodes[i].fixture_idx];
                        let pf=&show.profiles[f.profile];
                        let Some(from)=previous.get(&f.id).filter(|p|p.dim>0.) else{continue;};
                        if !pf.wheel_only(){continue;}
                        let rgb=if g.level_for(g.columns[i],sec.kind,sec_occ,0,sec.energy,salt).0 {colors.1}else{colors.0};
                        let slots=pf.nearest_wheel(from.rgb).abs_diff(pf.nearest_wheel(rgb));
                        if slots >= if drop && blackout_before_drop { 1 } else { 2 } {
                            let seconds=0.001*(pf.physics.latency_ms+slots as f32*pf.physics.wheel_ms)+0.012;
                            if seconds>need {
                                need=(4.*seconds/beat_s).ceil()*beat_s*0.25;
                            }
                        }
                    }
                }
                if need > 0. {
                    let candidate=need.min(lead*0.6);
                    if free(at-candidate) {cut=cut.max(candidate);}
                }
            }
            let arc=match directive.motion_genre{
                MotionGenre::Ballad=>8., MotionGenre::Rock|MotionGenre::HipHop=>2., _=>4.
            };
            let move_s=if lead>0.{(lead-cut-0.1).max(0.)}
                else if peak && !previous.is_empty(){0.}
                else{(beat_s*arc).min(dur*0.45)};
            if beams && combo==BeamCombo::Prism {
                rotation=Some(cfg.hit_rate.rotation(track,sec,directive.motion_genre,rotation));
            }
            let scene=build_lane_scene(show,&topo,node_indices,lane,sec,sec_idx,sec_occ,salt,directive,motif,colors,&previous,move_s,formation,combo,cfg,rotation);
            let mut target=show.scenes.last().unwrap().looks.clone();
            let mut restore=None;
            if mix && beams && lead>0. && track.beat_at(at)>=next_prism && prism.is_some() {
                let prior=sections[sec_idx.saturating_sub(1)].energy;
                if let Some(release)=geometry::accent_end(track,sec,prior,beat_s,soft).filter(|&t|
                    free(t) && !show.cues[..manual_count].iter().any(|c|c.timed && c.at>at && c.at<=t &&
                        (c.track==track_idx || matches!(c.action,CueAction::Blackout{all:true})))) {
                    let pairs=if drop && !soft && node_indices.len()>=8 && kind_occ>=1 {2}else{1};
                    let sync=cfg.hit_rate.rotation(track,sec,directive.motion_genre,None);
                    if formation.is_some_and(|g|g.accent(show,&topo,node_indices,&mut target,cfg,sync,pairs)) {
                        let sc=show.scenes.last_mut().unwrap();
                        restore=Some((release,std::mem::replace(&mut sc.looks,target.clone())));
                        next_prism=track.beat_at(release)+24.;
                    }
                }
            }
            if lead>0.{
                let mut prep=previous.clone();
                for (id,p) in &mut prep{
                    if let Some(dest)=target.get(id){
                        p.pan=dest.pan;
                        p.tilt=dest.tilt;
                        // A standby wheel may need the whole lead to cross its slots.
                        if p.dim==0. {
                            p.rgb=dest.rgb;
                            if restore.is_some() && dest.prism>0 { *p=Program{dim:0.,..*dest}; }
                        }
                    }
                    p.strobe=0.; p.fx=0; p.flyout=None;
                    if mix && (soft || fan) && cut>0. {p.dim=0.;}
                }
                let dip=if mix && (soft || fan) && cut>0. {move_s}else{0.};
                transition(show,track_idx,"Prepare",at-lead,prep,dip,move_s);
            }
            let dark=||target.iter().map(|(&id,&p)|(id,Program{dim:0.,strobe:0.,fx:0,flyout:None,..p})).collect::<Looks>();
            if cut>0. {transition(show,track_idx,"Cut",at-cut,dark(),0.,0.);}
            let fade=if blinder || (peak && beams && !(mix && soft)){0.}else{(beat_s*1.5).min(dur*0.25)};
            // A song can start on a chorus. Let both wings leave their home positions in the dark.
            let ready=track.beats.get(track.beats.partition_point(|&t|t<at+move_s))
                .copied().filter(|&t|t<at+dur*0.6).unwrap_or(at+move_s);
            let align=beams && formation.is_some() && previous.is_empty() && (sec.kind==SectionKind::Intro || peak)
                && move_s>=0.35 && free(ready) && !show.cues[..manual_count].iter().any(|c|
                    c.timed && c.track==track_idx && c.at>=at && c.at<=ready);
            let onset=if align {
                transition(show,track_idx,"Align",at,dark(),0.,move_s);
                ready
            }else{at};
            let position=if lead>0. || align {0.}else{move_s};
            let haze=if use_haze && lane==LaneRole::WashPars && matches!(sec.kind,SectionKind::Build|SectionKind::Drop){
                Some(if drop{0.45}else{0.28})
            }else{None};
            let name=show.scene(scene).unwrap().name.clone();
            show.cues.push(Cue{scene,track:track_idx,timed:true,name,at:onset,fade,haze,
                pos_fade:Some(position),color_fade:Some(if peak && beams{0.}else{fade}),
                hold:sec.end_s-onset,..Default::default()});
            if blinder{
                let warm_swell = mix && directive.allow_blinder && !directive.allow_strobe;
                let off = if warm_swell {
                    at + (beat_s * 1.75).min(1.1).min(dur * 0.5)
                } else {
                    at + (beat_s * 0.5).min(0.35).min(dur * 0.5)
                };
                let off_fade = if warm_swell { (beat_s * 1.2).min(0.75) } else { 0. };
                if free(off){transition(show,track_idx,"Off",off,dark(),off_fade,0.);}
            }else if drop && beams && directive.allow_strobe && !has_strobe && dur>0.5 && free(at+beat_s*0.25)
                && (!mix || (!soft && sec.energy>=0.8 && restore.is_none())) {
                show.cues.push(Cue{scene,track:track_idx,name:format!("{AUTO_CUE_PREFIX}Drop accent"),timed:true,
                    at:at+beat_s*0.25,action:CueAction::Strobe{duration:(beat_s*0.4).min(0.22),rate:9.,mode:0,white:true},
                    ..Default::default()});
            }
            last_at=onset;
            last_settled=onset+position.max(fade);
            previous=target;

            if let Some((release,singles))=restore {
                if soft && free(release-beat_s) {
                    for (&id,p) in &mut previous {
                        if p.prism>0 {p.dim=0.;}else{*p=singles[&id];}
                    }
                    transition(show,track_idx,"Prism fade",release-beat_s,previous,beat_s,0.);
                }
                transition(show,track_idx,"Single beams",release,singles.clone(),0.,0.);
                last_at=release;
                last_settled=release+0.5*beat_s;
                previous=singles;
            }
            if beams && !rest && directive.aim_focus==AimFocus::Auto {
                let genre=directive.motion_genre;
                // Leave the next downbeat its full preparation window, including a dark wheel change.
                let reserve=if sections.get(sec_idx+1).is_some_and(|next|matches!(next.kind,SectionKind::Drop|SectionKind::Chorus)){
                    (dur*0.5).min(4.*beat_s)
                }else if sec_idx+1==sections.len(){
                    track.ending.map_or(0.,|e|e.fade_s).max(beat_s*0.5)
                }else{0.};
                let until=show.cues[..manual_count].iter()
                    .filter(|c|c.timed && c.at>at && (c.track==track_idx || matches!(c.action,CueAction::Blackout{all:true})))
                    .map(|c|c.at).fold(sec.end_s-reserve,f32::min);
                if let Some(g)=formation.filter(|_|fan && last_at==at && !cfg.parallel_beams) {
                    let grid=|n|motion::grid_time(track,at,beat_s,n);
                    let center=g.fan_group(&topo,node_indices,&previous,0..1);
                    let wings=g.fan_group(&topo,node_indices,&previous,1..3);
                    if grid(8)<until && [1,2,4,6,7].into_iter().all(|n|free(grid(n)))
                        && [&center,&wings].iter().all(|group|group.values().any(|p|p.dim>0.)) {
                        let sc=show.scenes.iter_mut().find(|s|s.id==scene).unwrap();
                        sc.looks=center.clone();
                        let width=g.fan_group(&topo,node_indices,&previous,0..2);
                        let fade=beat_s*0.48;
                        for (n,label,looks) in [(1,"Fan spread",width),(2,"Full fan",previous.clone()),
                            (4,"Wings",wings),(6,"Center",center),(7,"Full fan",previous.clone())] {
                            transition(show,track_idx,label,grid(n),looks,fade,0.);
                        }
                        last_at=grid(7);
                        last_settled=last_at+fade;
                    }
                }
                let turn_var = if salt == 0 {
                    0
                } else {
                    (salt as usize).wrapping_add(kind_occ)
                };
                let base_dims: BTreeMap<u32, f32> = previous.iter().map(|(&id, p)| (id, p.dim)).collect();
                let energy_scale = if mix { (0.20 + 1.6 * sec.energy).clamp(0., 1.) } else { 1. };
                for (turn,travel,pose) in genre.turns_varied(track,sec,beat_s,until,combo,last_settled,mix,turn_var){
                    if turn+0.0001<last_settled || travel<0.35 || !free(turn){continue;}
                    let mut changed=false;
                    let end_chase=mix && sec.kind!=SectionKind::Build && !matches!(pose,Pose::Spiral(_));
                    let positions=formation.as_ref().map(|g|g.positions(show,&topo,node_indices,&previous,pose,travel,soft));
                    for &idx in node_indices {
                        let node=&topo.nodes[idx];
                        if !node.caps.has_pan_tilt {continue;}
                        let Some(p)=previous.get_mut(&node.fixture_id) else{continue;};
                        let f=&show.fixtures[node.fixture_idx];
                        let col = formation.map(|g| g.columns[idx]);
                        if let Some(level)=formation.and_then(|g|g.extra_level(g.columns[idx],pose,sec.kind,sec.energy)) {
                            let scaled = level * energy_scale;
                            if (p.dim-scaled).abs()>1e-4 {
                                p.dim=scaled;
                                changed=true;
                            }
                        }else if let Some(&base_dim)=base_dims.get(&f.id){
                            if (p.dim-base_dim).abs()>1e-4 {
                                p.dim=base_dim;
                                changed=true;
                            }
                        }
                        if mix && combo!=BeamCombo::Prism && matches!(pose,Pose::TiltWave(_)|Pose::CanCan(true)) {
                            if let Some(c)=col.filter(|c|c.layer==geometry::RigLayer::Main) {
                                if matches!(pose,Pose::TiltWave(_)) || (sec_idx+salt as usize)%2==1 {
                                    combo.chase_variant(p,c,sec.kind,directive.motion_genre,cfg.hit_rate,sec_idx+salt as usize+1);
                                    changed=true;
                                }else if p.fx==8 || p.fx==9 {
                                    p.fx=0;p.fx_slot=None;changed=true;
                                }
                            }
                        }else if end_chase && (p.fx==8 || p.fx==9) {
                            p.fx=0;p.fx_slot=None;changed=true;
                        }
                        // Build-Up Riser: accelerate chase from 1/4 to 1/8 on the second half of a Build (Auto hit rate only).
                        if mix && cfg.hit_rate==HitRate::Auto && sec.kind==SectionKind::Build && p.fx==8 && turn>=at+dur*0.48 && p.beats>1.01 {
                            p.beats=(p.beats*0.5).max(1.0);
                            changed=true;
                        }
                        if matches!(pose,Pose::FlyoutBase) {
                            if let Some(col)=col.filter(|c|c.layer==geometry::RigLayer::Main && p.dim>0.01) {
                                BeamCombo::apply_flyout(p,col,directive.motion_genre,cfg.hit_rate);
                                changed=true;
                            }
                        }else if p.flyout.is_some() {
                            p.flyout=None;
                            changed=true;
                        }
                        let from=*p;
                        if let Some(angles)=&positions {
                            let Some(&pt)=angles.get(&f.id) else{continue;};
                            (p.pan,p.tilt)=pt;
                        }else{
                            (p.pan,p.tilt)=pose.aim(show,&topo,idx,from,soft);
                            limit_motion(f,&show.profiles[f.profile],from,p,travel);
                        }
                        if (p.pan-from.pan).abs().max((p.tilt-from.tilt).abs())>0.05 {
                            changed=true;
                        }else{*p=from;}
                    }
                    if !changed {continue;}
                    transition(show,track_idx,pose.name(formation.is_some() && !cfg.parallel_beams),turn,previous.clone(),beat_s*0.5,travel);
                    last_at=turn;
                    last_settled=turn+travel;
                }
            }
        }
        if !previous.is_empty() && manual_end.is_none() && free(end) {
            let tail=track.ending.map_or(0.,|e|e.fade_s).min((end-last_at)*0.8).max(0.);
            let mut off=previous.clone();
            for p in off.values_mut(){p.dim=0.;p.strobe=0.;p.fx=0;}
            if lane!=LaneRole::StrobeBlinder && tail>=1./fps && free(end-tail){
                transition(show,track_idx,"Fade out",end-tail,off.clone(),tail,0.);
            }else if tail<1./fps && lane==LaneRole::BeamsMovers && track.ending.is_some(){
                let hit=end-(nominal_beat*0.5).min(0.24);
                if hit>last_settled && free(hit){
                    for p in previous.values_mut(){
                        if p.dim>0. {p.dim=1.;}
                        p.fx=0;
                        p.strobe=0.;
                    }
                    transition(show,track_idx,"Last hit",hit,previous,0.,0.);
                }
            }
            for (&id,p) in off.iter_mut().filter(|(_,p)|p.prism_sync.is_some()){
                if let Some(f)=show.fixture(id){p.pause_prism(&show.profiles[f.profile]);}
                p.prism_sync=None;
                p.prism=0;
            }
            transition(show,track_idx,"End",end,off,0.,0.);
        }
    }
    let scenes_created=show.scenes.len()-first_scene;
    let cues_created=show.cues.len()-manual_count;

    // Never reorder the operator's manual cue list.
    for c in &mut show.cues[manual_count..] {c.generated=Some(true);}
    show.cues[manual_count..].sort_by(|a, b| {
        a.at.total_cmp(&b.at)
            .then_with(|| a.track.cmp(&b.track))
    });

    // Garbage-collect any orphaned [AI] scenes left behind by replacement/regeneration.
    gc_orphaned_auto_scenes(show);

    cfg.brief = show.cues.last().map(|_| cfg.brief.clone()).unwrap_or_default();
    cfg.blackout_before_drop = directive.blackout_before_drop;
    cfg.allow_strobe = directive.allow_strobe;
    cfg.allow_blinder = directive.allow_blinder;
    cfg.auto_haze = use_haze;

    let summary = format!(
        "Created {cues_created} cues ({scenes_created} scenes) across {} lane(s): {}",
        lanes_used.len(),
        lanes_used.join(", ")
    );
    AutoProgramReport {
        cues_created,
        scenes_created,
        lanes_used,
        summary,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoSourceMode {
    #[default]
    LiveAudio,
    LedVisualOnly,
    HybridAudioAndLed,
    TrackRecognition,
}

impl AutoSourceMode {
    pub const ALL: [Self; 4] = [
        Self::LiveAudio,
        Self::LedVisualOnly,
        Self::HybridAudioAndLed,
        Self::TrackRecognition,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiveAudio => "Live Audio",
            Self::LedVisualOnly => "LED Visual Only",
            Self::HybridAudioAndLed => "Hybrid Audio + LED",
            Self::TrackRecognition => "Track Recognition",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LiveAutoDirector {
    pub enabled: bool,
    pub source_mode: AutoSourceMode,
    pub directive: ShowDirective,
    pub active_preset: Option<VibePreset>,
    pub haze_burst_remaining: f32,
    pub haze_cooldown_remaining: f32,
    pub matched_track_index: Option<usize>,
    pub match_confidence: f32,
    pub match_offset_s: f32,
    pub match_hold_frames: u8,
    pub fallback_active: bool,
    pub status: String,
    last_visual_cut_time: f32,
    last_led_style_idx: usize,
}

impl Default for LiveAutoDirector {
    fn default() -> Self {
        Self {
            enabled: false,
            source_mode: AutoSourceMode::HybridAudioAndLed,
            directive: ShowDirective::default(),
            active_preset: Some(VibePreset::EdmFestival),
            haze_burst_remaining: 0.0,
            haze_cooldown_remaining: 0.0,
            matched_track_index: None,
            match_confidence: 0.0,
            match_offset_s: 0.0,
            match_hold_frames: 0,
            fallback_active: false,
            status: "Idle".into(),
            last_visual_cut_time: -10.0,
            last_led_style_idx: 0,
        }
    }
}

impl LiveAutoDirector {
    pub fn apply_preset(&mut self, preset: VibePreset, cfg: &mut AiShowConfig) {
        self.active_preset = Some(preset);
        let brief = preset.brief();
        self.directive = ShowDirective::from_brief(brief);
        cfg.brief = brief.to_string();
        cfg.blackout_before_drop = self.directive.blackout_before_drop;
        self.directive.allow_strobe &= cfg.allow_strobe;
        cfg.allow_strobe = self.directive.allow_strobe;
        cfg.allow_blinder = self.directive.allow_blinder;
        cfg.led_color_weight = self.directive.led_color_weight;
        cfg.auto_haze = self.directive.auto_haze;
    }

    pub fn apply_brief(&mut self, brief: &str, cfg: &mut AiShowConfig) {
        self.active_preset = None;
        self.directive = ShowDirective::from_brief(brief);
        cfg.brief = brief.to_string();
        cfg.blackout_before_drop = self.directive.blackout_before_drop;
        self.directive.allow_strobe &= cfg.allow_strobe;
        cfg.allow_strobe = self.directive.allow_strobe;
        cfg.allow_blinder = self.directive.allow_blinder;
        cfg.led_color_weight = self.directive.led_color_weight;
        cfg.auto_haze = self.directive.auto_haze;
    }

    /// Bounded automatic hazer burst (<= 3.5s) + cooldown (>= 18s).
    /// Immediately cuts to 0 on blackout or when disabled.
    pub fn step_auto_haze(
        &mut self,
        dt: f32,
        black: bool,
        auto_haze_enabled: bool,
        musical_state: LiveMusicalState,
        visual_flux: f32,
    ) -> bool {
        let dt = dt.clamp(0.0, 0.25);
        if black || !auto_haze_enabled {
            self.haze_burst_remaining = 0.0;
            if self.haze_cooldown_remaining > 0.0 {
                self.haze_cooldown_remaining = (self.haze_cooldown_remaining - dt).max(0.0);
            }
            return false;
        }
        if self.haze_burst_remaining > 0.0 {
            self.haze_burst_remaining = (self.haze_burst_remaining - dt).max(0.0);
            return self.haze_burst_remaining > 0.0;
        }
        if self.haze_cooldown_remaining > 0.0 {
            self.haze_cooldown_remaining = (self.haze_cooldown_remaining - dt).max(0.0);
            return false;
        }
        let trigger = matches!(
            musical_state,
            LiveMusicalState::Build | LiveMusicalState::DropImpact
        ) || visual_flux >= 0.65;
        if trigger {
            self.haze_burst_remaining = 3.0; // <= 3.5s
            self.haze_cooldown_remaining = 20.0; // >= 18s
            return true;
        }
        false
    }

    /// Updates TrackRecognizer with hysteresis and smooth fallback to HybridAudioAndLed.
    pub fn update_track_recognition(
        &mut self,
        recognizer: &TrackRecognizer,
        library: &[Track],
    ) {
        if self.source_mode != AutoSourceMode::TrackRecognition {
            self.fallback_active = false;
            return;
        }
        if let Some(m) = recognizer.match_library(library) {
            if m.confidence >= 0.20 || Some(m.track_index) == self.matched_track_index {
                self.matched_track_index = Some(m.track_index);
                self.match_confidence = m.confidence;
                self.match_offset_s = m.offset_s;
                self.match_hold_frames = 12;
                self.fallback_active = false;
                self.status = format!(
                    "Matched #{} ({:.0}%)",
                    m.track_index + 1,
                    m.confidence * 100.0
                );
                return;
            }
        }
        if self.match_hold_frames > 0 {
            self.match_hold_frames -= 1;
        } else {
            self.matched_track_index = None;
            self.match_confidence = 0.0;
            self.fallback_active = true;
            self.status = "Track unknown — Hybrid Audio+LED fallback".into();
        }
    }

    /// Handles silent-video / LedVisualOnly scene-cut AI scene switching.
    pub fn maybe_step_led_scene(
        &mut self,
        time: f32,
        visual: &VisualFrameFeatures,
        show: &mut Show,
        cfg: &mut AiShowConfig,
    ) -> Option<u32> {
        if !self.enabled || !visual.active {
            return None;
        }
        let allow_led_switch = matches!(
            self.source_mode,
            AutoSourceMode::LedVisualOnly | AutoSourceMode::HybridAudioAndLed
        ) || (self.source_mode == AutoSourceMode::TrackRecognition && self.fallback_active);
        if !allow_led_switch {
            return None;
        }
        if visual.scene_cut && (time - self.last_visual_cut_time) >= 4.0 {
            self.last_visual_cut_time = time;
            let step = if visual.visual_flux > 0.65 { 1 } else { 3 };
            self.last_led_style_idx = (self.last_led_style_idx + step) % AiStyle::ALL.len();
            let style = AiStyle::ALL[self.last_led_style_idx];
            return generate_ai_show(show, Some(style), cfg);
        }
        None
    }

    /// Zero-allocation per-role live reactive modulation using `RigTopology`, `AudioAnalyzer`,
    /// and `VisualFrameFeatures`. Strictly touches ONLY `topo.nodes` (never pyro/effect/unverified).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_live_reactive_flat(
        &self,
        show: &Show,
        topo: &RigTopology,
        audio: &AudioAnalyzer,
        visual: &VisualFrameFeatures,
        led_sync_mode: LedSyncMode,
        led_color_weight: f32,
        out: &mut [Program],
        out_cells: &mut CellLooks,
    ) {
        if !self.enabled || topo.nodes.is_empty() {
            return;
        }

        let effective_mode = if self.source_mode == AutoSourceMode::TrackRecognition
            && self.fallback_active
        {
            AutoSourceMode::HybridAudioAndLed
        } else {
            self.source_mode
        };

        let use_audio = effective_mode != AutoSourceMode::LedVisualOnly;
        let use_led = effective_mode != AutoSourceMode::LiveAudio
            && visual.active
            && led_sync_mode != LedSyncMode::Off;

        let bass = if use_audio { audio.bands4[0] } else { 0.0 };
        let mid = if use_audio {
            0.5 * (audio.bands4[1] + audio.bands4[2])
        } else {
            0.0
        };
        let high = if use_audio { audio.bands4[3] } else { 0.0 };
        let vu = if use_audio { audio.vu.clamp(0.0, 1.0) } else { 0.0 };

        let led_w = if use_led {
            led_color_weight
                .max(self.directive.led_color_weight)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        for node in &topo.nodes {
            let Some(f) = show.fixtures.get(node.fixture_idx) else {
                continue;
            };
            let Some(pf) = show.profiles.get(f.profile) else {
                continue;
            };
            if show.is_pyro(f) || pf.is_effect() || pf.unverified {
                continue;
            }
            let Some(p) = out.get_mut(node.fixture_idx) else {
                continue;
            };

            // 1. Intensity / transient modulation by role
            match node.role {
                FixtureRole::Beam | FixtureRole::Spot | FixtureRole::Scanner => {
                    let energy_drive = if use_audio {
                        0.45 + 0.55 * bass.max(vu)
                    } else {
                        0.40 + 0.60 * visual.luma.max(visual.visual_flux)
                    };
                    p.dim = (p.dim * energy_drive).clamp(0.0, 1.0);
                    if use_audio && audio.kick_pulse {
                        p.dim = p.dim.max(0.92);
                    }
                }
                FixtureRole::MovingWash | FixtureRole::StaticWash => {
                    let wash_drive = if use_audio {
                        0.30 + 0.70 * mid.max(vu * 0.8)
                    } else {
                        0.35 + 0.65 * visual.luma
                    };
                    p.dim = (p.dim * wash_drive).clamp(0.0, 1.0);
                }
                FixtureRole::PixelBar => {
                    let band_idx = ((node.u_lr * 15.0).round() as usize).min(15);
                    let spec_val = if use_audio {
                        audio.spectrum[band_idx]
                    } else {
                        visual.luma
                    };
                    p.dim = (p.dim * (0.25 + 0.75 * spec_val)).clamp(0.0, 1.0);
                }
                FixtureRole::Strobe => {
                    if !self.directive.allow_strobe {
                        p.dim = 0.0;
                        p.strobe = 0.0;
                    } else if (use_audio && audio.hat_pulse && audio.musical_state == LiveMusicalState::DropImpact)
                        || (use_led && visual.visual_flash)
                    {
                        p.dim = 0.9;
                        p.strobe = 0.75;
                    }
                }
                FixtureRole::Blinder => {
                    if !self.directive.allow_blinder {
                        p.dim = 0.0;
                    } else if (use_audio && audio.snare_pulse && matches!(audio.musical_state, LiveMusicalState::DropImpact | LiveMusicalState::DropSustain))
                        || (use_led && visual.visual_flash)
                    {
                        p.dim = (p.dim.max(0.85 * self.directive.drop_intensity)).clamp(0.0, 1.0);
                    }
                }
            }

            // 2. LED spatial / palette color blend
            if use_led && led_w > 0.01 {
                let target_rgb = match led_sync_mode {
                    LedSyncMode::PaletteOnly => match node.role {
                        FixtureRole::Beam | FixtureRole::Spot | FixtureRole::Scanner => {
                            visual.accent_rgb
                        }
                        FixtureRole::MovingWash | FixtureRole::StaticWash => visual.primary_rgb,
                        _ => visual.secondary_rgb,
                    },
                    LedSyncMode::SpatialZones | LedSyncMode::FullPixelAndAmbience => {
                        sample_zone_uv(&visual.zones_4x3, node.led_uv[0], node.led_uv[1])
                    }
                    LedSyncMode::Off => p.rgb,
                };
                p.rgb = blend_rgb(p.rgb, target_rgb, led_w);

                // Populate multi-cell PixelBar / multi-cell looks if FullPixelAndAmbience or SpatialZones
                if node.caps.cell_count > 1
                    && matches!(
                        led_sync_mode,
                        LedSyncMode::SpatialZones | LedSyncMode::FullPixelAndAmbience
                    )
                {
                    let base_cell = CellState {
                        rgb: p.rgb,
                        dim: p.dim,
                        white: p.white,
                        amber: p.amber,
                        uv: p.uv,
                        strobe: p.strobe,
                        ..Default::default()
                    };
                    let cells = out_cells
                        .entry(f.id)
                        .or_insert_with(|| vec![base_cell; node.caps.cell_count]);
                    if cells.len() != node.caps.cell_count {
                        cells.resize(node.caps.cell_count, base_cell);
                    }
                    for (ci, cell) in cells.iter_mut().enumerate() {
                        let cu = if node.caps.cell_count <= 1 {
                            node.led_uv[0]
                        } else {
                            (node.led_uv[0] * 0.65
                                + (ci as f32 / (node.caps.cell_count - 1) as f32) * 0.35)
                                .clamp(0.0, 1.0)
                        };
                        let c_rgb = sample_zone_uv(&visual.zones_4x3, cu, node.led_uv[1]);
                        cell.rgb = blend_rgb(p.rgb, c_rgb, led_w);
                        cell.dim = p.dim;
                    }
                }
            } else if use_audio
                && node.caps.cell_count > 1
                && node.role == FixtureRole::PixelBar
            {
                // Populate PixelBar cells from 16-band spectrum
                let base_cell = CellState {
                    rgb: p.rgb,
                    dim: p.dim,
                    white: p.white,
                    amber: p.amber,
                    uv: p.uv,
                    strobe: p.strobe,
                    ..Default::default()
                };
                let cells = out_cells
                    .entry(f.id)
                    .or_insert_with(|| vec![base_cell; node.caps.cell_count]);
                if cells.len() != node.caps.cell_count {
                    cells.resize(node.caps.cell_count, base_cell);
                }
                for (ci, cell) in cells.iter_mut().enumerate() {
                    let b = (ci * 16 / node.caps.cell_count.max(1)).min(15);
                    let lvl = audio.spectrum[b].clamp(0.0, 1.0);
                    cell.rgb = hsv((b as f32 / 16.0 + high * 0.15).rem_euclid(1.0));
                    cell.dim = (p.dim * (0.2 + 0.8 * lvl)).clamp(0.0, 1.0);
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetlistManager {
    pub tracks: Vec<Track>,
    pub active_index: Option<usize>,
}

impl SetlistManager {
    pub fn default_path() -> PathBuf {
        crate::files::app_support_dir().join("auto_setlist.json")
    }

    pub fn add_track(&mut self, track: Track) -> usize {
        self.tracks.push(track);
        let idx = self.tracks.len() - 1;
        if self.active_index.is_none() {
            self.active_index = Some(idx);
        }
        idx
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&data).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{v, Profile};

    #[test]
    fn vibe_brief_parses_vietnamese_and_english_intents() {
        let vi = ShowDirective::from_brief(
            "Tối ấm, không strobe, giữ blackout trước drop, đánh khói nhẹ",
        );
        assert_eq!(vi.palette_family, PaletteFamily::WarmAmber);
        assert!(!vi.allow_strobe);
        assert!(vi.blackout_before_drop);
        assert!(vi.auto_haze);
        assert!(vi.energy_bias < 0.45);

        let vi_no_accent = ShowDirective::from_brief(
            "Toi am, khong strobe, giu blackout truoc drop, danh khoi",
        );
        assert_eq!(vi_no_accent.palette_family, PaletteFamily::WarmAmber);
        assert!(!vi_no_accent.allow_strobe);
        assert!(vi_no_accent.blackout_before_drop);
        assert!(vi_no_accent.auto_haze);

        let en = ShowDirective::from_brief(
            "EDM festival cyberpunk neon, full LED sync, no blackout, laser & fire pyro",
        );
        assert_eq!(en.palette_family, PaletteFamily::CyberNeon);
        assert!(!en.blackout_before_drop);
        assert!(en.led_color_weight >= 0.75);
        assert!(en.energy_bias >= 0.85);
    }

    #[test]
    fn orchestrate_auto_show_builds_multilane_editable_timeline_and_is_pyro_safe() {
        let mut show = Show::demo();
        // Add a laser + flame + hazer to verify Pyro Safe exclusion
        show.profiles.push(Profile::new(
            "Stage Laser",
            "Laser",
            "dimmer laserMode red green blue",
        ));
        let laser_prof = show.profiles.len() - 1;
        let laser_id = show.patch(laser_prof, "Laser", 3, 1, 1, false).unwrap()[0];

        show.profiles
            .push(Profile::new("Flame Jet", "Flame machine", "dimmer arm"));
        let flame_prof = show.profiles.len() - 1;
        let flame_id = show.patch(flame_prof, "Flame", 3, 20, 1, false).unwrap()[0];

        let track = Track {
            path: "demo.mp3".into(),
            bpm: 128.0,
            first: 0.0,
            duration: 32.0,
            labeled_sections: vec![
                TrackSection {
                    start_s: 0.0,
                    end_s: 8.0,
                    kind: SectionKind::Intro,
                    energy: 0.25,
                },
                TrackSection {
                    start_s: 8.0,
                    end_s: 16.0,
                    kind: SectionKind::Build,
                    energy: 0.58,
                },
                TrackSection {
                    start_s: 16.0,
                    end_s: 32.0,
                    kind: SectionKind::Drop,
                    energy: 0.94,
                },
            ],
            ..Default::default()
        };

        let directive =
            ShowDirective::from_brief("EDM festival, laser & fire pyro, blackout before drop");
        let mut cfg = AiShowConfig::default();
        let report = orchestrate_auto_show(
            &mut show,
            &track,
            &directive,
            &mut cfg,
            &AutoProgramOptions::default(),
        );

        assert!(report.cues_created >= 4);
        assert!(report.scenes_created >= 4);
        assert!(report.lanes_used.len() >= 2);
        assert!(show.tracks.iter().any(|t| t == "Beams & Movers"));
        assert!(show.tracks.iter().any(|t| t == "Wash & Pars"));

        // Every generated cue scene contains ONLY fixtures for its lane and NEVER pyro/laser
        for c in &show.cues {
            if !c.name.starts_with(AUTO_CUE_PREFIX) {
                continue;
            }
            let sc = show.scene(c.scene).expect("scene exists");
            assert!(!sc.looks.contains_key(&laser_id));
            assert!(!sc.looks.contains_key(&flame_id));
            for step in &sc.chase.steps {
                assert!(!step.looks.contains_key(&laser_id));
                assert!(!step.looks.contains_key(&flame_id));
            }
        }
    }

    #[test]
    fn orchestrate_auto_show_regenerates_single_lane_preserving_manual_cues() {
        let mut show = Show::demo();
        let manual_scene = show.scenes[0].id;
        let track = Track {
            path: "demo.mp3".into(),
            bpm: 124.0,
            duration: 24.0,
            labeled_sections: vec![
                TrackSection {
                    start_s: 0.0,
                    end_s: 12.0,
                    kind: SectionKind::Verse,
                    energy: 0.45,
                },
                TrackSection {
                    start_s: 12.0,
                    end_s: 24.0,
                    kind: SectionKind::Drop,
                    energy: 0.90,
                },
            ],
            ..Default::default()
        };

        let directive = ShowDirective::from_preset(VibePreset::EdmFestival);
        let mut cfg = AiShowConfig::default();
        orchestrate_auto_show(
            &mut show,
            &track,
            &directive,
            &mut cfg,
            &AutoProgramOptions::default(),
        );

        let beam_lane = show
            .tracks
            .iter()
            .position(|t| t == "Beams & Movers")
            .unwrap();
        let wash_lane = show
            .tracks
            .iter()
            .position(|t| t == "Wash & Pars")
            .unwrap();

        // Add a manual cue on beam_lane
        show.cues.push(Cue {
            scene: manual_scene,
            name: "Manual Special".into(),
            at: 5.0,
            fade: 0.5,
            hold: 2.0,
            track: beam_lane,
            timed: true,
            ..Default::default()
        });

        let wash_cues_before: Vec<Cue> = show
            .cues
            .iter()
            .filter(|c| c.track == wash_lane)
            .cloned()
            .collect();

        let warm_directive = ShowDirective::from_preset(VibePreset::WarmMoodyDrop);
        let regen = orchestrate_auto_show(
            &mut show,
            &track,
            &warm_directive,
            &mut cfg,
            &AutoProgramOptions {
                regenerate_lane: Some(beam_lane),
                ..Default::default()
            },
        );

        assert_eq!(regen.lanes_used, vec!["Beams & Movers".to_string()]);
        assert!(show.cues.iter().any(|c| c.name == "Manual Special"));
        let wash_cues_after: Vec<Cue> = show
            .cues
            .iter()
            .filter(|c| c.track == wash_lane)
            .cloned()
            .collect();
        assert_eq!(wash_cues_before, wash_cues_after);
    }

    #[test]
    fn live_auto_director_hybrid_audio_and_led_spatial_sync() {
        let mut show = Show::demo();
        // Add an LED wall + Pixel bar
        show.stage.objects.push(crate::model::Object {
            mvr_uuid: String::new(),
            mvr_layer: String::new(),
            mvr_class: String::new(),
            id: 99,
            name: "Main LED".into(),
            kind: "LED wall".into(),
            pos: v(0.0, 3.0, -4.0),
            size: v(8.0, 4.0, 0.2),
            rot: v(0.0, 0.0, 0.0),
            color: [255, 255, 255],
            triangles: std::sync::Arc::new(Vec::new()),
            surface: crate::stage_tools::Finish::default(),
        });
        show.profiles.push(Profile::new(
            "Pixel Bar 4",
            "Pixel bar",
            "dimmer red green blue",
        ));
        let pb_prof = show.profiles.len() - 1;
        let pb_id = show.patch(pb_prof, "Bar", 3, 1, 1, false).unwrap()[0];
        let pb_idx = show.fixtures.iter().position(|f| f.id == pb_id).unwrap();
        show.fixtures[pb_idx].pos = v(-3.5, 4.0, -3.5);

        let topo = RigTopology::analyze(&show, 0, &std::collections::BTreeSet::new());
        let mut out: Vec<Program> = show
            .fixtures
            .iter()
            .map(|f| Program {
                dim: 0.8,
                rgb: [20, 20, 20],
                ..f.home
            })
            .collect();
        let mut cells = CellLooks::new();

        let mut director = LiveAutoDirector {
            enabled: true,
            source_mode: AutoSourceMode::HybridAudioAndLed,
            ..Default::default()
        };
        director.directive.led_color_weight = 1.0;

        let mut visual = VisualFrameFeatures {
            active: true,
            primary_rgb: [240, 30, 30],
            secondary_rgb: [30, 40, 240],
            accent_rgb: [30, 240, 80],
            luma: 0.8,
            ..Default::default()
        };
        // Left side of 4x3 zones is bright red
        visual.zones_4x3[0] = [250, 10, 10];
        visual.zones_4x3[4] = [250, 10, 10];
        visual.zones_4x3[8] = [250, 10, 10];

        let mut audio = AudioAnalyzer::default();
        audio.vu = 0.85;
        audio.bands4 = [0.9, 0.7, 0.6, 0.5];
        audio.spectrum = [0.8; 16];

        director.apply_live_reactive_flat(
            &show,
            &topo,
            &audio,
            &visual,
            LedSyncMode::SpatialZones,
            1.0,
            &mut out,
            &mut cells,
        );

        assert!(out[pb_idx].rgb[0] > 180, "expected red-dominant LED sync on left pixel bar, got {:?}", out[pb_idx].rgb);
    }

    #[test]
    fn orchestrate_auto_show_uses_dedicated_auto_page_and_gcs_orphaned_scenes() {
        let mut show = Show::concert();
        let track = Track {
            path: "festival.wav".into(),
            bpm: 128.0,
            duration: 32.0,
            labeled_sections: vec![
                TrackSection { start_s: 0.0, end_s: 8.0, kind: SectionKind::Intro, energy: 0.25 },
                TrackSection { start_s: 8.0, end_s: 16.0, kind: SectionKind::Build, energy: 0.65 },
                TrackSection { start_s: 16.0, end_s: 24.0, kind: SectionKind::Drop, energy: 0.95 },
                TrackSection { start_s: 24.0, end_s: 32.0, kind: SectionKind::Outro, energy: 0.20 },
            ],
            ..Default::default()
        };
        let mut cfg = AiShowConfig::default();
        let directive = ShowDirective::from_preset(VibePreset::EdmFestival);
        let opts = AutoProgramOptions::default();

        let page0_before = show.scenes.iter().filter(|s| s.page == 0).count();
        let _r1 = orchestrate_auto_show(&mut show, &track, &directive, &mut cfg, &opts);
        let page0_after = show.scenes.iter().filter(|s| s.page == 0).count();
        assert_eq!(page0_after, page0_before, "Page 0 (Main) must not be flooded by [AI] scenes");
        let auto_page_idx = show.pages.iter().position(|p| p == "Auto-Show").expect("Auto-Show page created");
        assert!(show.scenes.iter().any(|s| s.page == auto_page_idx && s.name.starts_with(AUTO_CUE_PREFIX)));

        let count_after_first = show.scenes.len();
        let _r2 = orchestrate_auto_show(&mut show, &track, &directive, &mut cfg, &opts);
        let _r3 = orchestrate_auto_show(&mut show, &track, &directive, &mut cfg, &opts);
        assert_eq!(show.scenes.len(), count_after_first, "regenerating must GC orphaned [AI] scenes");
    }

    #[test]
    fn moving_wash_can_lead_a_small_rig_without_overriding_strobe_off(){
        let mut show=Show::demo();
        show.fixtures.retain(|f| show.profiles[f.profile].kind=="Moving head");
        show.cues.clear();
        let mut cfg=AiShowConfig{allow_strobe:false,..Default::default()};
        let mut director=LiveAutoDirector::default();
        director.apply_preset(VibePreset::EdmFestival,&mut cfg);
        assert!(!director.directive.allow_strobe && !cfg.allow_strobe);
        director.apply_brief("EDM strobe",&mut cfg);
        assert!(!director.directive.allow_strobe && !cfg.allow_strobe);
        let track=Track{duration:16.,bpm:120.,labeled_sections:vec![
            TrackSection{start_s:0.,end_s:8.,kind:SectionKind::Verse,energy:0.4},
            TrackSection{start_s:8.,end_s:16.,kind:SectionKind::Drop,energy:1.},
        ],..Default::default()};
        orchestrate_auto_show(&mut show,&track,&director.directive,&mut cfg,&Default::default());
        assert!(!show.cues.iter().any(|c|matches!(c.action,CueAction::Strobe{..})));
        let look=|at|&show.scene(show.cues.iter().find(|c|c.at==at).unwrap().scene).unwrap().looks;
        assert!(!look(8.).is_empty());
        assert!(look(8.).iter().any(|(id,p)|{
            let q=look(0.)[id];
            (q.pan-p.pan).abs()+(q.tilt-p.tilt).abs()>1.
        }));
    }

    #[test]
    fn peak_prepares_once_and_keeps_motion_palette_and_optics_through_the_chase(){
        let mut show=Show::concert();
        show.cues.clear();
        let track=Track{bpm:120.,duration:32.,ending:Some(crate::music::MusicEnd{at:30.,fade_s:1.5}),
            labeled_sections:vec![
                TrackSection{start_s:0.,end_s:8.,kind:SectionKind::Verse,energy:0.25},
                TrackSection{start_s:8.,end_s:16.,kind:SectionKind::Drop,energy:0.95},
                TrackSection{start_s:16.,end_s:22.,kind:SectionKind::Breakdown,energy:0.2},
                TrackSection{start_s:22.,end_s:32.,kind:SectionKind::Drop,energy:0.95},
            ],..Default::default()};
        let mut cfg=AiShowConfig{allow_strobe:false,..Default::default()};
        orchestrate_auto_show(&mut show,&track,&Default::default(),&mut cfg,&Default::default());
        assert!(show.cues.iter().all(|c|c.at<=30. && !matches!(c.action,CueAction::Strobe{..})));
        assert!(show.scenes.iter().filter(|s|s.name.starts_with(AUTO_CUE_PREFIX)).all(|s|s.looks.values().all(|p|p.strobe==0.)));
        let beams=show.tracks.iter().position(|s|s=="Beams & Movers").unwrap();
        let cue=|at|show.cues.iter().find(|c|c.at==at && c.track==beams).unwrap();
        let sc=|at|show.scene(cue(at).scene).unwrap();
        assert!(cue(6.).name.contains("Prepare"));
        assert!(cue(7.625).name.contains("Cut"));
        assert!(cue(12.).name.contains("Fan in"));
        assert_eq!(cue(12.).pos_fade,Some(2.));
        assert!(sc(12.).looks.iter().any(|(id,p)| (p.pan-sc(8.).looks[id].pan).abs()>2.));
        assert!(sc(12.).looks.iter().all(|(id,p)| p.rgb==sc(8.).looks[id].rgb && p.fx==0));
        let count=|at|sc(at).looks.values().filter(|p|p.dim>0.).count();
        assert!(count(16.)<count(0.) && count(0.)<count(8.));
        assert!(cue(28.5).name.contains("Fade out"));
        assert!(sc(30.).looks.values().all(|p|p.dim==0.));
        for (&id,p) in &sc(8.).looks{
            for q in [sc(6.).looks[&id],sc(7.625).looks[&id]]{
                assert_eq!((p.pan,p.tilt),(q.pan,q.tilt));
            }
            assert_eq!(sc(7.625).looks[&id].dim,0.);
            assert_eq!(p.rgb,sc(22.).looks[&id].rgb);
            for step in &sc(8.).chase.steps{
                let mut q=step.looks[&id];
                q.dim=p.dim;
                assert_eq!(q,*p);
                assert_eq!(q.fx,0);
            }
        }
    }

    #[test]
    fn beam_and_spot_use_gobo_prism_and_pixel_bars_use_pixel_fx() {
        let mut show = Show::concert();
        let track = Track {
            path: "fx.wav".into(),
            bpm: 128.0,
            duration: 24.0,
            labeled_sections: vec![
                TrackSection { start_s: 0.0, end_s: 8.0, kind: SectionKind::Build, energy: 0.65 },
                TrackSection { start_s: 8.0, end_s: 16.0, kind: SectionKind::Drop, energy: 0.95 },
                TrackSection { start_s: 16.0, end_s: 24.0, kind: SectionKind::Breakdown, energy: 0.30 },
            ],
            ..Default::default()
        };
        let mut cfg = AiShowConfig::default();
        let directive = ShowDirective::from_preset(VibePreset::EdmFestival);
        let _ = orchestrate_auto_show(&mut show, &track, &directive, &mut cfg, &AutoProgramOptions::default());

        // Check Beam Drop scene uses gobo & prism on odd steps, open beam on Build
        let build_beam_sc = show.scenes.iter().find(|s| s.name.contains("Beams & Movers · Build")).unwrap();
        let drop_beam_sc = show.scenes.iter().find(|s| s.name.contains("Beams & Movers · Drop")).unwrap();
        let beam_id = show.fixtures.iter().find(|f| show.profiles[f.profile].kind == "Beam").unwrap().id;
        assert_eq!(build_beam_sc.chase.steps[0].looks[&beam_id].gobo, 0, "Build beam should be open razor beam");
        assert!(drop_beam_sc.chase.steps[1].looks[&beam_id].gobo > 0, "Drop odd step should engage gobo on Beam");
        assert!(drop_beam_sc.chase.steps[1].looks[&beam_id].prism > 0, "Drop odd step should engage prism on Beam");

        // Check PixelBar uses pixel FX (12..=14)
        let drop_pixel_sc = show.scenes.iter().find(|s| s.name.contains("Pixel & Bars · Drop")).unwrap();
        let pixel_id = show.fixtures.iter().find(|f| show.profiles[f.profile].kind == "Pixel bar").unwrap().id;
        assert!((12..=14).contains(&drop_pixel_sc.chase.steps[0].looks[&pixel_id].fx));
    }
}
