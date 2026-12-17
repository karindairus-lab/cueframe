//! AI Show Generator, Al Ritmo live music-reactive engine, and AI Timeline auto-programmer.
//!
//! Safety invariant: Pyro, laser, and effect machines (`show.is_pyro(f)` or `Profile::is_effect()`)
//! are strictly excluded from all generated scenes, live overrides, and timeline cues.

use crate::{
    model::{aim_program, hsv, Fixture, Looks, MergeMode, Scene, Show},
    playback::{Chase, Step},
    position_presets::PositionPreset,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Built-in artistic styles for the AI Show generator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiStyle {
    #[default]
    Pulse,
    Mae,
    Uck,
    FxMix,
}

impl AiStyle {
    pub const ALL: [Self; 4] = [Self::Pulse, Self::Mae, Self::Uck, Self::FxMix];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pulse => "Pulse",
            Self::Mae => "Mae",
            Self::Uck => "Uck",
            Self::FxMix => "FX Mix",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Pulse => {
                "Punchy beat poses in white on moving heads over deep blue/indigo washes with alternating pairs & edges-to-center."
            }
            Self::Mae => {
                "2-bar smooth sweeping concert poses (X-cross, V-shape, fan) with contrasting upper/lower palette and prism."
            }
            Self::Uck => {
                "6-step dramatic gala reveal with 1-beat blackout cuts building to a wide magenta/rose prism fan."
            }
            Self::FxMix => {
                "8-step rainbow phase-spread blending Pulse, Mae, and Uck poses with periodic white strobe hits."
            }
        }
    }
}

fn default_led_color_weight() -> f32 {
    0.45
}

fn default_true() -> bool {
    true
}

/// Configuration for the AI Show generator and AI Timeline programmer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiShowConfig {
    /// Relative selection weights for `[Pulse, Mae, Uck, FxMix]`.
    pub style_weights: [u8; 4],
    /// Bias aiming toward the front/audience (`0.0` = upstage, `1.0` = audience).
    pub front_bias: f32,
    /// Minimum movement/spread amplitude (`0.0..=1.0`).
    pub size_min: f32,
    /// Maximum movement/spread amplitude (`0.0..=1.0`).
    pub size_max: f32,
    /// Base cycle length in beats.
    pub speed_beats: f32,
    /// Probability of white accent steps/fixtures (`0.0..=1.0`).
    pub white_ratio: f32,
    /// Probability of engaging gobos and prisms on capable fixtures (`0.0..=1.0`).
    pub gobo_prism_ratio: f32,
    /// Optional group IDs to restrict generation (empty = all non-pyro lighting fixtures).
    pub groups: BTreeSet<u32>,
    /// Deterministic PRNG seed incremented on every generation for fresh variations.
    pub seed: u64,
    /// Natural-language Vibe Brief (EN / VI).
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub motion_genre: crate::auto_director::MotionGenre,
    #[serde(default)]
    pub parallel_beams: bool,
    #[serde(default)]
    pub beam_combo: crate::auto_director::BeamCombo,
    #[serde(default)]
    pub hit_rate: crate::auto_director::HitRate,
    #[serde(default = "crate::model::default_prism_rays")]
    pub prism_rays: u8,
    /// Direct palette family override (`Auto` defers to Vibe Brief / musical motifs).
    #[serde(default)]
    pub palette_override: crate::auto_director::PaletteFamily,
    /// Outward fan reach (`Compact`, `Wide`, `Arena`).
    #[serde(default)]
    pub fan_width: crate::auto_director::FanWidth,
    /// Prism usage strategy (`Off`, `Accent`, `Always`).
    #[serde(default)]
    pub prism_mode: crate::auto_director::PrismMode,
    /// Activate symmetric Catwalk/B-Stage floor uplights and Halo Ring on peaks.
    #[serde(default = "default_true")]
    pub use_floor_halo: bool,
    /// Opt-in gobo textures in Auto Mix / Prism modes (default false: clean beams).
    #[serde(default)]
    pub allow_gobo: bool,
    /// LED screen / video visual sync mode.
    #[serde(default)]
    pub led_sync_mode: crate::visual_sync::LedSyncMode,
    /// Blend weight of LED screen colors into fixture palettes (`0.0..=1.0`).
    #[serde(default = "default_led_color_weight")]
    pub led_color_weight: f32,
    /// Insert a brief micro-blackout before major drops.
    #[serde(default = "default_true")]
    pub blackout_before_drop: bool,
    /// Allow strobe hits on drops and peaks.
    #[serde(default = "default_true")]
    pub allow_strobe: bool,
    /// Allow blinder swells on drops and choruses.
    #[serde(default = "default_true")]
    pub allow_blinder: bool,
    /// Allow bounded automatic hazer/fog bursts (strictly non-pyro).
    #[serde(default)]
    pub auto_haze: bool,
}

impl Default for AiShowConfig {
    fn default() -> Self {
        Self {
            style_weights: [25, 25, 25, 25],
            front_bias: 0.75,
            size_min: 0.20,
            size_max: 0.65,
            speed_beats: 4.0,
            white_ratio: 0.25,
            gobo_prism_ratio: 0.45,
            groups: BTreeSet::new(),
            seed: 1,
            brief: String::new(),
            motion_genre: Default::default(),
            parallel_beams: false,
            beam_combo: Default::default(),
            hit_rate: Default::default(),
            prism_rays: crate::model::default_prism_rays(),
            palette_override: Default::default(),
            fan_width: Default::default(),
            prism_mode: Default::default(),
            use_floor_halo: true,
            allow_gobo: false,
            led_sync_mode: crate::visual_sync::LedSyncMode::Off,
            led_color_weight: 0.45,
            blackout_before_drop: true,
            allow_strobe: true,
            allow_blinder: true,
            auto_haze: false,
        }
    }
}

/// Deterministic xorshift64 PRNG with splitmix64 seeding so sequential seeds diverge cleanly.
#[derive(Clone, Copy, Debug)]
struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        let mut s = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        s = (s ^ (s >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        s = (s ^ (s >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        s ^= s >> 31;
        Self(if s == 0 { 0xD1B5_4A32_D192_ED03 } else { s })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn range_f32(&mut self, lo: f32, hi: f32) -> f32 {
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        a + (b - a) * self.next_f32()
    }

    fn usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p.clamp(0.0, 1.0)
    }
}

fn pick_style_weighted(weights: [u8; 4], rng: &mut XorShift64) -> AiStyle {
    let total: u32 = weights.iter().map(|&w| w as u32).sum();
    if total == 0 {
        return AiStyle::ALL[rng.usize(AiStyle::ALL.len())];
    }
    let mut roll = rng.usize(total as usize) as u32;
    for (i, &w) in weights.iter().enumerate() {
        let w = w as u32;
        if roll < w {
            return AiStyle::ALL[i];
        }
        roll -= w;
    }
    AiStyle::Pulse
}

fn pick_diverse_poses(
    pool: &[PositionPreset],
    count: usize,
    rng: &mut XorShift64,
) -> Vec<PositionPreset> {
    if pool.is_empty() || count == 0 {
        return Vec::new();
    }
    let mut cand = pool.to_vec();
    for i in (1..cand.len()).rev() {
        let j = rng.usize(i + 1);
        cand.swap(i, j);
    }
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let mut pick = cand[idx % cand.len()];
        if out.last().copied() == Some(pick) && cand.len() > 1 {
            pick = cand[(idx + 1) % cand.len()];
        }
        out.push(pick);
    }
    out
}

fn is_safe_light(show: &Show, f: &Fixture) -> bool {
    if show.is_pyro(f) {
        return false;
    }
    !show
        .profiles
        .get(f.profile)
        .is_some_and(|p| p.is_effect() || p.unverified)
}

fn is_moving_head(show: &Show, f: &Fixture) -> bool {
    let Some(p) = show.profiles.get(f.profile) else {
        return false;
    };
    p.kind.eq_ignore_ascii_case("Moving head")
        || (p.channels.iter().any(|c| c == "pan") && p.channels.iter().any(|c| c == "tilt"))
}

fn is_wash_or_pixel_bar(show: &Show, f: &Fixture) -> bool {
    let Some(p) = show.profiles.get(f.profile) else {
        return false;
    };
    p.kind.eq_ignore_ascii_case("Wash") || p.kind.eq_ignore_ascii_case("Pixel bar")
}

fn has_gobo(show: &Show, f: &Fixture) -> bool {
    show.profiles.get(f.profile).is_some_and(|p| {
        !p.gobos.is_empty() || p.channels.iter().any(|c| c == "gobo")
    })
}

fn has_prism(show: &Show, f: &Fixture) -> bool {
    show.profiles.get(f.profile).is_some_and(|p| {
        !p.prism_on.is_empty() || p.channels.iter().any(|c| c == "prism")
    })
}

fn pick_gobo_byte(show: &Show, f: &Fixture, idx: usize) -> u8 {
    let Some(p) = show.profiles.get(f.profile) else {
        return 0;
    };
    let non_open: Vec<_> = p.gobos.iter().filter(|g| g.gobo != "open").collect();
    if !non_open.is_empty() {
        let g = non_open[idx % non_open.len()];
        return ((g.from as u16 + g.to as u16) / 2) as u8;
    }
    if p.channels.iter().any(|c| c == "gobo") {
        const GENERIC_SLOTS: [u8; 5] = [24, 40, 56, 72, 88];
        return GENERIC_SLOTS[idx % GENERIC_SLOTS.len()];
    }
    0
}

fn pick_prism_byte(show: &Show, f: &Fixture) -> u8 {
    let Some(p) = show.profiles.get(f.profile) else {
        return 0;
    };
    if let Some(range) = p.prism_on.first() {
        return ((range[0] as u16 + range[1] as u16) / 2) as u8;
    }
    if p.channels.iter().any(|c| c == "prism") {
        return 200;
    }
    0
}

/// Returns indices into `show.fixtures` of participating non-pyro lights sorted left-to-right.
fn participating_indices(show: &Show, groups: &BTreeSet<u32>) -> Vec<usize> {
    let allowed_ids: Option<BTreeSet<u32>> = if groups.is_empty() {
        None
    } else {
        let mut set = BTreeSet::new();
        for g in &show.groups {
            if groups.contains(&g.id) {
                set.extend(g.fixtures.iter().copied());
            }
        }
        Some(set)
    };

    let mut indices: Vec<usize> = show
        .fixtures
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            is_safe_light(show, f)
                && allowed_ids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&f.id))
        })
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let fa = &show.fixtures[a];
        let fb = &show.fixtures[b];
        fa.pos
            .x
            .total_cmp(&fb.pos.x)
            .then_with(|| fa.pos.z.total_cmp(&fb.pos.z))
            .then_with(|| fa.id.cmp(&fb.id))
    });
    indices
}

fn mover_span(show: &Show, mover_indices: &[usize]) -> (f32, f32) {
    if mover_indices.is_empty() {
        return (0.0, (show.stage.width * 0.6).max(2.0));
    }
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for &idx in mover_indices {
        let x = show.fixtures[idx].pos.x;
        lo = lo.min(x);
        hi = hi.max(x);
    }
    ((lo + hi) * 0.5, (hi - lo).max(2.0))
}

#[allow(clippy::too_many_arguments)]
fn aim_preset(
    show: &Show,
    topo: &crate::rig_topology::RigTopology,
    f: &Fixture,
    preset: PositionPreset,
    slot: usize,
    count: usize,
    cx: f32,
    span_x: f32,
    spread: f32,
    front_bias: f32,
) -> (f32, f32) {
    if let Some(&node_idx) = topo.by_fixture_id.get(&f.id) {
        return topo.aim_node(show, node_idx, preset, spread, front_bias);
    }
    let mut target = preset.target_for(f, slot, count, cx, span_x, &show.stage, spread);
    // Shift aim along Z according to front_bias (+Z is toward the audience).
    let z_shift = (front_bias.clamp(0.0, 1.0) - 0.5) * show.stage.depth * 0.65;
    if preset!=PositionPreset::Curtain {target.z += z_shift;}
    show.profiles.get(f.profile).map_or((f.home.pan,f.home.tilt),|pf|aim_program(f,pf,f.home,target,pf.physics.longest_pan))
}

/// Returns the dedicated `"Auto-Show"` scene page index (creating it if needed, within the 20-page limit)
/// so auto-generated scenes never flood page 0 (`"Main"`).
pub fn ensure_auto_page(show: &mut Show) -> usize {
    if let Some(i) = show.pages.iter().position(|p| p == "Auto-Show") {
        return i;
    }
    if show.pages.len() < 20 {
        show.pages.push("Auto-Show".to_string());
        return show.pages.len() - 1;
    }
    show.pages.len().saturating_sub(1)
}

/// Generates a multi-step Chase `Scene` in `show.scenes` for the requested (or weighted-random)
/// `AiStyle`, strictly excluding all Pyro/Laser/Effect fixtures.
///
/// Increments `cfg.seed` on every call so repeated clicks produce fresh variations.
/// Returns `Some(scene_id)` on success, or `None` if no participating non-pyro fixtures exist.
pub fn generate_ai_show(
    show: &mut Show,
    style: Option<AiStyle>,
    cfg: &mut AiShowConfig,
) -> Option<u32> {
    let indices = participating_indices(show, &cfg.groups);
    if indices.is_empty() {
        return None;
    }

    cfg.seed = cfg.seed.wrapping_add(1);
    let mut rng = XorShift64::new(cfg.seed);
    let chosen = style.unwrap_or_else(|| pick_style_weighted(cfg.style_weights, &mut rng));

    let movers: Vec<usize> = indices
        .iter()
        .copied()
        .filter(|&i| is_moving_head(show, &show.fixtures[i]))
        .collect();
    let (cx, span_x) = mover_span(show, &movers);

    let size_lo = cfg.size_min.clamp(0.05, 1.0);
    let size_hi = cfg.size_max.clamp(size_lo, 1.0);
    let spread = 0.55 + rng.range_f32(size_lo, size_hi) * 1.35;
    let base_beats = cfg.speed_beats.clamp(0.5, 16.0);

    let topo = crate::rig_topology::RigTopology::analyze(show, 0, &cfg.groups);
    let (steps, chase_beats, crossfade, scene_color, scene_fade) = match chosen {
        AiStyle::Pulse => build_pulse(show, &topo, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::Mae => build_mae(show, &topo, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::Uck => build_uck(show, &topo, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::FxMix => build_fx_mix(show, &topo, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
    };

    let auto_page = ensure_auto_page(show);
    let base_looks = steps.first().map(|s| s.looks.clone()).unwrap_or_default();
    let id = show.id();
    let scene = Scene {
        id,
        name: format!("AI {} #{}", chosen.label(), cfg.seed),
        color: scene_color,
        page: auto_page,
        flash: false,
        fade: scene_fade,
        looks: base_looks,
        level: 1.0,
        chase: Chase {
            steps,
            sync: true,
            seconds: (chase_beats * 60.0 / show.bpm.max(40.0)).max(0.25),
            beats: chase_beats,
            crossfade,
            mode: 0,
            speed: 1.0,
        },
        merge: MergeMode::Ltp,
        source_fx: None,
        ..Default::default()
    };
    show.scenes.push(scene);
    Some(id)
}

#[allow(clippy::too_many_arguments)]
fn build_pulse(
    show: &Show,
    topo: &crate::rig_topology::RigTopology,
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    let wash_palettes: [([u8; 3], [u8; 3]); 6] = [
        ([18, 48, 225], [58, 24, 210]),   // Deep blue + indigo
        ([0, 188, 240], [18, 72, 235]),   // Cyan + cobalt
        ([220, 32, 96], [255, 118, 36]),  // Crimson + amber
        ([18, 195, 138], [28, 108, 230]), // Emerald + blue
        ([235, 42, 165], [48, 210, 235]), // Magenta + cyan
        ([255, 145, 28], [185, 36, 48]),  // Gold + ruby
    ];
    let (wash_a, wash_b) = wash_palettes[rng.usize(wash_palettes.len())];
    const POSE_POOL: [PositionPreset; 10] = [
        PositionPreset::FanOut,
        PositionPreset::Cross,
        PositionPreset::SplitLR,
        PositionPreset::Center,
        PositionPreset::HighLow,
        PositionPreset::FanIn,
        PositionPreset::VShape,
        PositionPreset::AFrame,
        PositionPreset::CrissCross,
        PositionPreset::Sky,
    ];
    let poses = pick_diverse_poses(&POSE_POOL, 6, rng);
    const ACCENTS: [[u8; 3]; 5] = [
        [255, 255, 255],
        [205, 228, 255],
        [255, 232, 195],
        [185, 245, 255],
        [255, 215, 225],
    ];
    let alt_accent = ACCENTS[rng.usize(ACCENTS.len())];
    let mask_rot = rng.usize(6);
    let gobo_seed = rng.usize(8);
    let use_gobo = rng.chance(cfg.gobo_prism_ratio);
    let mover_count = movers.len().max(1);
    let total_count = indices.len().max(1);

    let mut steps = Vec::with_capacity(poses.len());
    for (step_idx, &preset) in poses.iter().enumerate() {
        let mut looks = Looks::new();
        for (slot_all, &fi) in indices.iter().enumerate() {
            let f = &show.fixtures[fi];
            let mut p = f.home;
            p.fx = 0;
            p.strobe = 0.0;
            p.prism = 0;
            p.gobo = 0;

            if let Some(m_slot) = movers.iter().position(|&mi| mi == fi) {
                let (pan, tilt) = aim_preset(
                    show,
                    topo,
                    f,
                    preset,
                    m_slot,
                    mover_count,
                    cx,
                    span_x,
                    spread,
                    cfg.front_bias,
                );
                p.pan = pan;
                p.tilt = tilt;

                // Alternating pairs, edges-to-center, and punchy sweeps rotated per seed.
                let pair_idx = m_slot / 2;
                let center_norm = if mover_count <= 1 {
                    0.0
                } else {
                    ((m_slot as f32 / (mover_count - 1) as f32) * 2.0 - 1.0).abs()
                };
                let lit = match (step_idx + mask_rot) % 6 {
                    0 => pair_idx % 2 == 0,
                    1 => pair_idx % 2 == 1,
                    2 => center_norm >= 0.45,
                    3 => center_norm <= 0.55,
                    4 => m_slot % 2 == 0,
                    _ => true,
                };

                let crisp_white = lit || rng.chance(cfg.white_ratio.max(0.55));
                if crisp_white {
                    p.rgb = [255, 255, 255];
                    p.white = 255;
                } else {
                    p.rgb = alt_accent;
                    p.white = 160;
                }
                p.dim = if lit { 1.0 } else { 0.16 };
                p.zoom = if step_idx % 2 == 0 { 0.12 } else { 0.28 };
                if use_gobo && step_idx >= 3 && has_gobo(show, f) {
                    p.gobo = pick_gobo_byte(show, f, gobo_seed + step_idx);
                }
            } else {
                // Deep blue / indigo washes with subtle alternating pulse.
                let alt = (slot_all + step_idx) % 2 == 0;
                p.rgb = if alt { wash_a } else { wash_b };
                p.white = 0;
                p.dim = if alt { 0.82 } else { 0.54 };
                if step_idx == 2 || step_idx == 3 {
                    let norm = if total_count <= 1 {
                        0.0
                    } else {
                        ((slot_all as f32 / (total_count - 1) as f32) * 2.0 - 1.0).abs()
                    };
                    p.dim = if step_idx == 2 {
                        0.45 + 0.45 * norm
                    } else {
                        0.90 - 0.40 * norm
                    };
                }
            }
            looks.insert(f.id, p);
        }
        steps.push(Step { looks, length: 1.0 });
    }

    let step_beats = (base_beats * 0.25).clamp(0.5, 4.0);
    (steps, step_beats, 0.22, [70, 145, 255], 0.25)
}

#[allow(clippy::too_many_arguments)]
fn build_mae(
    show: &Show,
    topo: &crate::rig_topology::RigTopology,
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    // Contrasting upper / lower concert palettes.
    const PALETTES: [([u8; 3], [u8; 3]); 8] = [
        ([40, 225, 240], [255, 155, 42]),  // Cyan / Amber-gold
        ([172, 68, 255], [255, 96, 72]),   // Electric violet / Warm coral
        ([24, 215, 178], [238, 52, 168]),  // Teal / Magenta
        ([105, 185, 255], [255, 128, 48]), // Ice blue / Sunset orange
        ([255, 200, 72], [32, 86, 245]),   // Champagne gold / Royal blue
        ([255, 48, 88], [0, 229, 255]),    // Crimson / Electric cyan
        ([140, 255, 110], [88, 64, 255]),  // Lime / Deep indigo
        ([255, 150, 210], [36, 175, 255]), // Rose pink / Sky blue
    ];
    let (upper_col, lower_col) = PALETTES[rng.usize(PALETTES.len())];
    const POSE_POOL: [PositionPreset; 10] = [
        PositionPreset::Cross,
        PositionPreset::VShape,
        PositionPreset::FanOut,
        PositionPreset::AFrame,
        PositionPreset::FanIn,
        PositionPreset::SplitLR,
        PositionPreset::Curtain,
        PositionPreset::HighLow,
        PositionPreset::Crowd,
        PositionPreset::Sky,
    ];
    let n_steps = 4 + rng.usize(3);
    let poses = pick_diverse_poses(&POSE_POOL, n_steps, rng);
    const FX_CHOICES: [usize; 6] = [3, 1, 5, 2, 16, 18];
    let fx_shift = rng.usize(FX_CHOICES.len());
    let spread_mode = match rng.usize(3) {
        0 => crate::model::SpreadMode::CenterOut,
        1 => crate::model::SpreadMode::EdgesIn,
        _ => crate::model::SpreadMode::OddEven,
    };
    let sweep_size = rng.range_f32(cfg.size_min, cfg.size_max).clamp(0.10, 0.75) * 0.65;
    let gobo_seed = rng.usize(8);
    let mover_count = movers.len().max(1);

    let mut steps = Vec::with_capacity(poses.len());
    for (step_idx, &preset) in poses.iter().enumerate() {
        let mut looks = Looks::new();
        // Prism engaged on alternating steps.
        let prism_step = step_idx % 2 == 1;
        let use_gobo = rng.chance(cfg.gobo_prism_ratio);

        for &fi in indices {
            let f = &show.fixtures[fi];
            let mut p = f.home;
            let upper = !PositionPreset::is_floor_mounted(f, &show.stage);
            let mut col = if upper { upper_col } else { lower_col };
            // Swap upper/lower accent on alternating steps for concert contrast.
            if step_idx >= 2 && step_idx % 2 == 0 {
                col = if upper { lower_col } else { upper_col };
            }
            p.rgb = col;
            p.white = 0;
            p.strobe = 0.0;
            p.gobo = 0;
            p.prism = 0;
            p.prism_rot = 0;

            if let Some(m_slot) = movers.iter().position(|&mi| mi == fi) {
                let (pan, tilt) = aim_preset(
                    show,
                    topo,
                    f,
                    preset,
                    m_slot,
                    mover_count,
                    cx,
                    span_x,
                    spread,
                    cfg.front_bias,
                );
                p.pan = pan;
                p.tilt = tilt;
                p.dim = 0.90;
                p.zoom = if prism_step { 0.35 } else { 0.18 };
                // Smooth concert sweep motion varied per seed.
                p.fx = FX_CHOICES[(step_idx + fx_shift) % FX_CHOICES.len()];
                p.beats = (base_beats * 2.0).clamp(4.0, 16.0);
                p.size = sweep_size;
                p.spread = 0.25;
                p.fx_spread_mode = spread_mode;

                if rng.chance(cfg.white_ratio * 0.6) {
                    p.rgb = [255, 246, 232];
                    p.white = 200;
                }
                if prism_step && has_prism(show, f) {
                    p.prism = pick_prism_byte(show, f);
                    p.prism_rot = 48;
                }
                if use_gobo && has_gobo(show, f) {
                    p.gobo = pick_gobo_byte(show, f, gobo_seed + step_idx);
                }
            } else {
                p.fx = 0;
                p.dim = if upper { 0.68 } else { 0.78 };
            }
            looks.insert(f.id, p);
        }
        steps.push(Step { looks, length: 1.0 });
    }

    // 2-bar smooth sweeping steps (8 beats at default speed_beats = 4.0).
    let step_beats = (base_beats * 2.0).clamp(2.0, 16.0);
    (steps, step_beats, 0.85, upper_col, 0.8)
}

#[allow(clippy::too_many_arguments)]
fn build_uck(
    show: &Show,
    topo: &crate::rig_topology::RigTopology,
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    const GALA_PALETTES: [([u8; 3], [u8; 3], [u8; 3]); 5] = [
        ([238, 46, 134], [212, 28, 198], [255, 218, 160]),  // Rose / Magenta / Champagne
        ([235, 32, 62], [255, 168, 42], [255, 240, 215]),   // Ruby / Gold / Warm white
        ([0, 212, 255], [48, 86, 255], [220, 242, 255]),    // Cyan / Indigo / Ice
        ([18, 205, 150], [0, 150, 220], [255, 222, 165]),   // Emerald / Teal / Champagne
        ([255, 108, 82], [168, 48, 255], [255, 210, 120]),  // Coral / Violet / Gold
    ];
    let (rose, magenta, champagne) = GALA_PALETTES[rng.usize(GALA_PALETTES.len())];
    let step_beats = (base_beats * 0.5).clamp(1.0, 8.0);
    // 1-beat blackout cut expressed in units of `step_beats`.
    let cut_len = (1.0 / step_beats).clamp(0.15, 1.0);
    let gobo_seed = rng.usize(8);
    let mover_count = movers.len().max(1);

    const POSE_POOL: [PositionPreset; 9] = [
        PositionPreset::Center,
        PositionPreset::SplitLR,
        PositionPreset::VShape,
        PositionPreset::FanOut,
        PositionPreset::AFrame,
        PositionPreset::Cross,
        PositionPreset::FanIn,
        PositionPreset::Sky,
        PositionPreset::HighLow,
    ];
    let picks = pick_diverse_poses(&POSE_POOL, 4, rng);
    let plan: [(PositionPreset, bool, f32, f32, bool); 6] = [
        (picks[0], false, 0.72, 1.0, false),
        (picks[1], true, 0.0, cut_len, false),
        (picks[1], false, 0.82, 1.0, false),
        (picks[2], true, 0.0, cut_len, false),
        (picks[2], false, 0.92, 1.0, false),
        (picks[3], false, 1.0, 1.5, true),
    ];

    let mut steps = Vec::with_capacity(6);
    for (step_idx, &(preset, is_cut, intensity, length, finale_prism)) in plan.iter().enumerate() {
        let mut looks = Looks::new();
        let step_spread = if finale_prism {
            (spread * 1.25).clamp(0.9, 1.75)
        } else {
            spread
        };

        for (slot_all, &fi) in indices.iter().enumerate() {
            let f = &show.fixtures[fi];
            let mut p = f.home;
            p.fx = 0;
            p.strobe = 0.0;
            p.gobo = 0;
            p.prism = 0;
            p.prism_rot = 0;

            if let Some(m_slot) = movers.iter().position(|&mi| mi == fi) {
                let (pan, tilt) = aim_preset(
                    show,
                    topo,
                    f,
                    preset,
                    m_slot,
                    mover_count,
                    cx,
                    span_x,
                    step_spread,
                    cfg.front_bias,
                );
                p.pan = pan;
                p.tilt = tilt;

                if is_cut {
                    p.dim = 0.0;
                    p.rgb = magenta;
                    p.white = 0;
                } else {
                    p.dim = intensity;
                    p.rgb = match step_idx {
                        0 => champagne,
                        2 => if m_slot % 2 == 0 { magenta } else { rose },
                        4 => if rng.chance(cfg.white_ratio) { [255, 245, 248] } else { rose },
                        _ => if m_slot % 2 == 0 { magenta } else { rose },
                    };
                    p.white = if step_idx == 0 { 90 } else if finale_prism { 40 } else { 0 };
                    p.zoom = if step_idx == 0 { 0.06 } else if finale_prism { 0.45 } else { 0.22 };
                    if (step_idx >= 2) && has_gobo(show, f) && (finale_prism || rng.chance(cfg.gobo_prism_ratio)) {
                        p.gobo = pick_gobo_byte(show, f, gobo_seed + step_idx);
                    }
                    if finale_prism && has_prism(show, f) {
                        p.prism = pick_prism_byte(show, f);
                        p.prism_rot = 64;
                    }
                }
            } else if is_cut {
                p.dim = 0.0;
                p.rgb = magenta;
                p.white = 0;
            } else {
                p.dim = match step_idx {
                    0 => 0.22,
                    2 => 0.56,
                    4 => 0.78,
                    _ => 0.95,
                };
                p.rgb = if (slot_all + step_idx) % 2 == 0 {
                    magenta
                } else {
                    rose
                };
                p.white = 0;
            }
            looks.insert(f.id, p);
        }
        steps.push(Step { looks, length });
    }

    (steps, step_beats, 0.18, rose, 0.35)
}

#[allow(clippy::too_many_arguments)]
fn build_fx_mix(
    show: &Show,
    topo: &crate::rig_topology::RigTopology,
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    // 8-step rainbow phase-spread blending varied poses + periodic white strobe steps (3 & 7).
    const POSE_POOL: [PositionPreset; 10] = [
        PositionPreset::Cross,
        PositionPreset::HighLow,
        PositionPreset::VShape,
        PositionPreset::FanOut,
        PositionPreset::SplitLR,
        PositionPreset::Center,
        PositionPreset::Crowd,
        PositionPreset::AFrame,
        PositionPreset::CrissCross,
        PositionPreset::FanIn,
    ];
    let poses = pick_diverse_poses(&POSE_POOL, 8, rng);
    let base_hue = rng.next_f32();
    let hue_step = 0.08 + rng.next_f32() * 0.14;
    let phase_span = 0.25 + rng.next_f32() * 0.45;
    const TRAJECTORIES: [usize; 9] = [1, 2, 3, 4, 5, 16, 18, 20, 21];
    let traj_shift = rng.usize(TRAJECTORIES.len());
    let spread_mode = match rng.usize(4) {
        0 => crate::model::SpreadMode::Linear,
        1 => crate::model::SpreadMode::CenterOut,
        2 => crate::model::SpreadMode::EdgesIn,
        _ => crate::model::SpreadMode::OddEven,
    };
    let use_wings = rng.chance(0.5);
    let fx_size = rng.range_f32(cfg.size_min, cfg.size_max).clamp(0.15, 0.85);
    let gobo_seed = rng.usize(8);
    let mover_count = movers.len().max(1);
    let total_count = indices.len().max(1);

    let mut steps = Vec::with_capacity(8);
    for (step_idx, &preset) in poses.iter().enumerate() {
        let is_strobe_step = step_idx == 3 || step_idx == 7;
        let mut looks = Looks::new();

        for (slot_all, &fi) in indices.iter().enumerate() {
            let f = &show.fixtures[fi];
            let mut p = f.home;
            let phase_norm = slot_all as f32 / total_count as f32;
            let hue = (base_hue + step_idx as f32 * hue_step + phase_norm * phase_span).rem_euclid(1.0);

            p.gobo = 0;
            p.prism = 0;
            p.prism_rot = 0;
            p.strobe = 0.0;
            p.fx = 0;

            if let Some(m_slot) = movers.iter().position(|&mi| mi == fi) {
                let (pan, tilt) = aim_preset(
                    show,
                    topo,
                    f,
                    preset,
                    m_slot,
                    mover_count,
                    cx,
                    span_x,
                    spread,
                    cfg.front_bias,
                );
                p.pan = pan;
                p.tilt = tilt;

                if is_strobe_step {
                    p.rgb = [255, 255, 255];
                    p.white = 255;
                    p.dim = 1.0;
                    p.strobe = 0.78;
                    p.fx = 11; // Strobe
                    p.beats = 0.5;
                    p.size = 1.0;
                } else {
                    p.rgb = if rng.chance(cfg.white_ratio * 0.4) {
                        p.white = 220;
                        [255, 255, 255]
                    } else {
                        p.white = 0;
                        hsv(hue)
                    };
                    p.dim = 0.94;
                    p.zoom = 0.25;
                    p.fx = TRAJECTORIES[(step_idx + traj_shift) % TRAJECTORIES.len()];
                    p.beats = base_beats;
                    p.size = fx_size * 0.6;
                    p.spread = 0.35;
                    p.fx_spread_mode = spread_mode;
                    if use_wings && step_idx % 2 == 0 {
                        p.matricks = Some(crate::model::Matricks {
                            wings: 2,
                            ..Default::default()
                        });
                    } else if step_idx == 5 {
                        p.fx = 0;
                        p.flyout = Some(crate::model::FlyoutFx {
                            beats: base_beats,
                            tilt_deg: 38.0,
                            phase: phase_norm * 0.8,
                            duty: 0.56,
                        });
                    }

                    if rng.chance(cfg.gobo_prism_ratio) {
                        if has_gobo(show, f) {
                            p.gobo = pick_gobo_byte(show, f, gobo_seed + step_idx);
                        }
                        if step_idx % 2 == 0 && has_prism(show, f) {
                            p.prism = pick_prism_byte(show, f);
                            p.prism_rot = 56;
                        }
                    }
                }
            } else if is_strobe_step {
                p.rgb = [255, 255, 255];
                p.white = 255;
                p.dim = 1.0;
                p.strobe = 0.75;
                p.fx = 11;
                p.beats = 0.5;
                p.size = 1.0;
            } else {
                p.rgb = hsv(hue);
                p.white = 0;
                p.dim = 0.80;
                p.fx = 6; // Rainbow phase-spread
                p.beats = (base_beats * 2.0).clamp(4.0, 16.0);
                p.spread = 0.85;
            }
            looks.insert(f.id, p);
        }

        let length = if is_strobe_step { 0.5 } else { 1.0 };
        steps.push(Step { looks, length });
    }

    let step_beats = (base_beats * 0.5).clamp(0.5, 8.0);
    (steps, step_beats, 0.35, [242, 108, 214], 0.3)
}

/// Output action produced by `AlRitmoState::step` for the console engine to apply.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlRitmoAction {
    pub switch_scene: Option<u32>,
    pub target_bpm: Option<f32>,
    pub speed_mult: Option<f32>,
    pub trigger_drop_strobe: bool,
    pub resting_white: bool,
}

/// Live music-reactive autonomous lighting director ("Al Ritmo").
#[derive(Clone, Debug)]
pub struct AlRitmoState {
    pub enabled: bool,
    pub audio_speed_mix: f32,
    pub min_phrase_s: f32,
    pub max_phrase_s: f32,
    pub aperture: f32,
    pub tilt_min: f32,
    pub tilt_max: f32,
    pub vu_effect: bool,
    pub groups: BTreeSet<u32>,
    pub style_weights: [u8; 4],
    pub phrase_elapsed: f32,
    pub next_switch_s: f32,
    pub smoothed_speed: f32,
    pub resting: bool,
    pub status: String,
    pub drop_strobe_until: f32,
    pub active_scene_id: Option<u32>,
    pub last_style: Option<AiStyle>,
    rng: u64,
}

impl Default for AlRitmoState {
    fn default() -> Self {
        Self {
            enabled: false,
            audio_speed_mix: 0.15,
            min_phrase_s: 12.0,
            max_phrase_s: 24.0,
            aperture: 1.0,
            tilt_min: -135.0,
            tilt_max: 135.0,
            vu_effect: true,
            groups: BTreeSet::new(),
            style_weights: [25, 25, 25, 25],
            phrase_elapsed: 0.0,
            next_switch_s: 16.0,
            smoothed_speed: 1.0,
            resting: false,
            status: "Idle".into(),
            drop_strobe_until: 0.0,
            active_scene_id: None,
            last_style: None,
            rng: 0x5A17_C0DE_1234_5678,
        }
    }
}

impl AlRitmoState {
    fn roll_next_phrase_s(&mut self) -> f32 {
        let mut prng = XorShift64(if self.rng == 0 { 0xCAFE_BABE } else { self.rng });
        let lo = self.min_phrase_s.clamp(4.0, 300.0);
        let hi = self.max_phrase_s.clamp(lo, 300.0);
        let next = prng.range_f32(lo, hi);
        self.rng = prng.0;
        next
    }

    fn pick_style_avoiding(&mut self, weights: [u8; 4], avoid: Option<AiStyle>) -> AiStyle {
        let mut prng = XorShift64(if self.rng == 0 { 0xDECA_FBAD } else { self.rng });
        let non_zero = weights.iter().filter(|&&w| w > 0).count();
        let mut picked = pick_style_weighted(weights, &mut prng);
        if (non_zero >= 2 || weights.iter().sum::<u8>() == 0) && Some(picked) == avoid {
            for _ in 0..4 {
                let cand = pick_style_weighted(weights, &mut prng);
                if Some(cand) != avoid {
                    picked = cand;
                    break;
                }
            }
        }
        self.rng = prng.0;
        picked
    }

    fn pick_drop_style(&mut self) -> AiStyle {
        let mut prng = XorShift64(if self.rng == 0 { 0xBEEF_F00D } else { self.rng });
        let pool = [
            (AiStyle::Pulse, self.style_weights[0] as u32),
            (AiStyle::FxMix, self.style_weights[3] as u32),
            (AiStyle::Uck, self.style_weights[2] as u32),
        ];
        let avail: Vec<(AiStyle, u32)> = pool.into_iter().filter(|&(_, w)| w > 0).collect();
        let mut style = if avail.is_empty() {
            pick_style_weighted(self.style_weights, &mut prng)
        } else {
            let total: u32 = avail.iter().map(|&(_, w)| w).sum();
            let mut roll = prng.usize(total as usize) as u32;
            let mut out = avail[0].0;
            for (st, w) in &avail {
                if roll < *w {
                    out = *st;
                    break;
                }
                roll -= *w;
            }
            out
        };
        if avail.len() >= 2 && Some(style) == self.last_style {
            for (st, _) in avail {
                if Some(st) != self.last_style {
                    style = st;
                    break;
                }
            }
        }
        self.rng = prng.0;
        style
    }

    /// Advances Al Ritmo by one frame and returns console actions (scene switch, speed, drop strobe).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dt: f32,
        time: f32,
        beat: f32,
        vu: f32,
        live_bpm: f32,
        beat_pulse: bool,
        drop: bool,
        is_silent: bool,
        waiting: bool,
        show: &mut Show,
        cfg: &mut AiShowConfig,
    ) -> AlRitmoAction {
        if !self.enabled {
            self.resting = false;
            self.status = "Off".into();
            return AlRitmoAction::default();
        }
        if waiting {
            self.resting = false;
            self.status = "Waiting for music...".into();
            return AlRitmoAction::default();
        }
        if is_silent {
            self.resting = true;
            self.status = "Silence — resting".into();
            return AlRitmoAction {
                resting_white: true,
                ..Default::default()
            };
        }

        self.resting = false;
        let dt = dt.clamp(0.0, 0.25);
        let vu_clamped = vu.clamp(0.0, 1.0);

        // Slew speed multiplier smoothly over ~3 seconds toward audio-modulated target.
        let target_speed =
            (1.0 + self.audio_speed_mix * (vu_clamped - 0.5) * 1.2).clamp(0.4, 2.2);
        let alpha = 1.0 - (-dt / 3.0).exp();
        self.smoothed_speed += (target_speed - self.smoothed_speed) * alpha;
        self.phrase_elapsed += dt;

        let mut action = AlRitmoAction {
            target_bpm: (live_bpm.is_finite() && (40.0..=240.0).contains(&live_bpm))
                .then_some(live_bpm),
            speed_mult: Some(self.smoothed_speed),
            ..Default::default()
        };

        // Sync Al Ritmo style weights and group filter into generator config.
        let prev_weights = cfg.style_weights;
        let prev_groups = cfg.groups.clone();
        cfg.style_weights = self.style_weights;
        if !self.groups.is_empty() {
            cfg.groups = self.groups.clone();
        }

        let on_beat_one = beat.rem_euclid(4.0) < 0.2 || beat_pulse;

        if drop && time >= self.drop_strobe_until {
            let style = self.pick_drop_style();
            if let Some(sid) = generate_ai_show(show, Some(style), cfg) {
                self.active_scene_id = Some(sid);
                self.last_style = Some(style);
                action.switch_scene = Some(sid);
            }
            action.trigger_drop_strobe = true;
            self.drop_strobe_until = time + 2.0;
            self.phrase_elapsed = 0.0;
            self.next_switch_s = self.roll_next_phrase_s();
            self.status = "Drop! Strobe + fresh look".into();
        } else if self.active_scene_id.is_none() {
            let style = self.pick_style_avoiding(cfg.style_weights, self.last_style);
            if let Some(sid) = generate_ai_show(show, Some(style), cfg) {
                self.active_scene_id = Some(sid);
                self.last_style = Some(style);
                action.switch_scene = Some(sid);
            }
            self.phrase_elapsed = 0.0;
            self.next_switch_s = self.roll_next_phrase_s();
            self.status = format!("Live · {:.0} BPM", live_bpm.clamp(40.0, 240.0));
        } else if self.phrase_elapsed >= self.next_switch_s && on_beat_one {
            let style = self.pick_style_avoiding(cfg.style_weights, self.last_style);
            if let Some(sid) = generate_ai_show(show, Some(style), cfg) {
                self.active_scene_id = Some(sid);
                self.last_style = Some(style);
                action.switch_scene = Some(sid);
            }
            self.phrase_elapsed = 0.0;
            self.next_switch_s = self.roll_next_phrase_s();
            self.status = format!("Phrase switch · {:.0} BPM", live_bpm.clamp(40.0, 240.0));
        } else {
            let remaining = (self.next_switch_s - self.phrase_elapsed).max(0.0);
            self.status = format!(
                "Live · {:.0} BPM · next in {:.0}s",
                live_bpm.clamp(40.0, 240.0),
                remaining
            );
        }

        if let Some(sid) = action.switch_scene {
            // Keep at most 4 unreferenced live "AI " scenes so Al Ritmo never floods the scene pool.
            let mut live_ai: Vec<u32> = show
                .scenes
                .iter()
                .filter(|s| {
                    s.id != sid
                        && s.name.starts_with("AI ")
                        && !show.cues.iter().any(|c| c.scene == s.id)
                        && !show.on_air.contains(&s.id)
                })
                .map(|s| s.id)
                .collect();
            while live_ai.len() > 3 {
                let drop_id = live_ai.remove(0);
                show.scenes.retain(|s| s.id != drop_id);
            }
        }
        cfg.style_weights = prev_weights;
        cfg.groups = prev_groups;
        action
    }

    /// Applies live aperture scaling, tilt clamping, silence resting look, and VU wash/pixel modulation.
    /// Strictly ignores all Pyro/Laser/Effect fixtures.
    pub fn apply_live_limits(&self, show: &Show, out: &mut Looks, vu: f32) {
        let participating: BTreeSet<u32> = participating_indices(show, &self.groups)
            .into_iter()
            .map(|i| show.fixtures[i].id)
            .collect();

        let (tmin, tmax) = if self.tilt_min <= self.tilt_max {
            (self.tilt_min, self.tilt_max)
        } else {
            (self.tilt_max, self.tilt_min)
        };
        let vu_clamped = vu.clamp(0.0, 1.0);

        for f in &show.fixtures {
            if !is_safe_light(show, f) {
                continue;
            }
            let Some(l) = out.get_mut(&f.id) else {
                continue;
            };
            let in_scope = participating.contains(&f.id);

            if is_moving_head(show, f) {
                if self.resting && self.enabled && in_scope {
                    l.rgb = [255, 240, 220];
                    l.white = 180;
                    l.amber = 40;
                    l.dim = 0.28;
                    l.pan = 0.0;
                    l.tilt = 0.0;
                    l.fx = 0;
                    l.strobe = 0.0;
                } else if self.aperture < 0.999 {
                    let ap = self.aperture.clamp(0.0, 1.0);
                    l.pan = f.home.pan + (l.pan - f.home.pan) * ap;
                    l.tilt = f.home.tilt + (l.tilt - f.home.tilt) * ap;
                    l.size *= ap;
                }
                l.tilt = l.tilt.clamp(tmin, tmax);
            } else if self.vu_effect && self.enabled && !self.resting && in_scope && is_wash_or_pixel_bar(show, f) {
                // Modulate participating Wash / Pixel bar fixtures proportionally to live VU.
                let gain = 0.15 + 0.85 * vu_clamped;
                l.dim = (l.dim * gain).clamp(0.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
use crate::{model::CueAction, music::Track};
#[cfg(test)]
pub fn auto_program_timeline(show:&mut Show, track:&Track, cfg:&mut AiShowConfig)->usize{
    let directive=crate::auto_director::ShowDirective::from_brief(&cfg.brief);
    crate::auto_director::orchestrate_auto_show(show,track,&directive,cfg,&Default::default()).cues_created
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Profile;

    fn show_with_pyro() -> (Show, u32) {
        let mut show = Show::demo();
        let pyro_prof = Profile::new("Stage Laser", "Laser", "dimmer laserMode red green blue");
        show.profiles.push(pyro_prof);
        let pidx = show.profiles.len() - 1;
        let ids = show.patch(pidx, "Laser", 3, 1, 1, false).unwrap();
        (show, ids[0])
    }

    #[test]
    fn generate_all_styles_and_exclude_pyro() {
        let (mut show, pyro_id) = show_with_pyro();
        let mut cfg = AiShowConfig::default();

        for style in AiStyle::ALL {
            let prev_seed = cfg.seed;
            let sid = generate_ai_show(&mut show, Some(style), &mut cfg).expect("scene created");
            assert_eq!(cfg.seed, prev_seed + 1);
            let sc = show.scene(sid).expect("scene exists");
            assert!(sc.chase.steps.len() >= 4);
            assert!(!sc.looks.contains_key(&pyro_id));
            for step in &sc.chase.steps {
                assert!(!step.looks.contains_key(&pyro_id));
            }
        }
    }

    #[test]
    fn al_ritmo_states_and_live_limits() {
        let (mut show, pyro_id) = show_with_pyro();
        let mut cfg = AiShowConfig::default();
        let mut ar = AlRitmoState {
            enabled: true,
            aperture: 0.5,
            tilt_min: -45.0,
            tilt_max: 45.0,
            ..Default::default()
        };

        let act_wait = ar.step(0.05, 0.0, 0.0, 0.0, 120.0, false, false, false, true, &mut show, &mut cfg);
        assert_eq!(ar.status, "Waiting for music...");
        assert!(act_wait.switch_scene.is_none());

        let act_silent = ar.step(0.05, 1.0, 0.0, 0.0, 120.0, false, false, true, false, &mut show, &mut cfg);
        assert!(ar.resting);
        assert!(act_silent.resting_white);

        let act_drop = ar.step(0.05, 2.0, 0.0, 0.9, 128.0, true, true, false, false, &mut show, &mut cfg);
        assert!(!ar.resting);
        assert!(act_drop.trigger_drop_strobe);
        assert!(act_drop.switch_scene.is_some());

        let mut looks: Looks = show.fixtures.iter().map(|f| {
            let mut p = f.home;
            p.dim = 1.0;
            p.tilt = 120.0;
            (f.id, p)
        }).collect();
        ar.apply_live_limits(&show, &mut looks, 0.5);
        assert_eq!(looks[&pyro_id].tilt, 120.0);
        for f in &show.fixtures {
            if !show.is_pyro(f) && is_moving_head(&show, f) {
                assert!(looks[&f.id].tilt <= 45.0 && looks[&f.id].tilt >= -45.0);
            }
        }
    }

    #[test]
    fn timeline_auto_programs_sections_and_drops() {
        let (mut show, pyro_id) = show_with_pyro();
        let mut cfg = AiShowConfig::default();
        let mut waveform = vec![0.15; 240];
        for v in &mut waveform[80..160] {
            *v = 0.55;
        }
        for v in &mut waveform[160..240] {
            *v = 0.95;
        }
        let track = Track {
            path: "test.wav".into(),
            bpm: 128.0,
            first: 0.0,
            duration: 60.0,
            sections: vec![20.0, 40.0],
            waveform,
            ..Default::default()
        };
        let before = show.cues.len();
        let created = auto_program_timeline(&mut show, &track, &mut cfg);
        assert!(created >= 4, "expected 3 section cues + drop strobe, got {created}");
        assert_eq!(show.cues.len(), before + created);
        assert!(show.cues[before..].iter().any(|c| matches!(c.action, CueAction::Strobe { .. })));
        for c in &show.cues[before..] {
            let sc = show.scene(c.scene).unwrap();
            assert!(!sc.looks.contains_key(&pyro_id));
        }
    }

    #[test]
    fn repeated_ai_show_generations_vary_poses_and_palettes_and_al_ritmo_avoids_back_to_back_style() {
        let mut show = Show::demo();
        let mut cfg = AiShowConfig::default();
        for style in AiStyle::ALL {
            let mut signatures = std::collections::BTreeSet::new();
            for _ in 0..3 {
                let sid = generate_ai_show(&mut show, Some(style), &mut cfg).unwrap();
                let sc = show.scene(sid).unwrap();
                let sig: Vec<_> = sc
                    .chase
                    .steps
                    .iter()
                    .map(|st| {
                        st.looks
                            .iter()
                            .map(|(&id, p)| (id, p.pan.round() as i32, p.tilt.round() as i32, p.rgb, p.fx))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                signatures.insert(sig);
            }
            assert!(
                signatures.len() >= 2,
                "repeated {style:?} generations must vary poses/palettes/fx"
            );
        }

        let mut ar = AlRitmoState {
            enabled: true,
            min_phrase_s: 8.0,
            max_phrase_s: 10.0,
            ..Default::default()
        };
        let mut prev_style = None;
        for step_idx in 0..8 {
            ar.phrase_elapsed = ar.next_switch_s + 0.5;
            let act = ar.step(
                0.05,
                step_idx as f32 * 10.0 + 1.0,
                0.0,
                0.6,
                124.0,
                true,
                false,
                false,
                false,
                &mut show,
                &mut cfg,
            );
            assert!(act.switch_scene.is_some());
            let cur = ar.last_style.expect("last_style recorded");
            if let Some(prev) = prev_style {
                assert_ne!(cur, prev, "AlRitmo repeated style {cur:?} back-to-back at step {step_idx}");
            }
            prev_style = Some(cur);
        }
    }
}

