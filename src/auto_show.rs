//! AI Show Generator, Al Ritmo live music-reactive engine, and AI Timeline auto-programmer.
//!
//! Safety invariant: Pyro, laser, and effect machines (`show.is_pyro(f)` or `Profile::is_effect()`)
//! are strictly excluded from all generated scenes, live overrides, and timeline cues.

use crate::{
    model::{aim_program, hsv, Cue, CueAction, Fixture, Looks, MergeMode, Scene, Show},
    music::Track,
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

fn is_safe_light(show: &Show, f: &Fixture) -> bool {
    if show.is_pyro(f) {
        return false;
    }
    !show
        .profiles
        .get(f.profile)
        .is_some_and(|p| p.is_effect())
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

fn aim_preset(
    show: &Show,
    f: &Fixture,
    preset: PositionPreset,
    slot: usize,
    count: usize,
    cx: f32,
    span_x: f32,
    spread: f32,
    front_bias: f32,
) -> (f32, f32) {
    let mut target = preset.target_for(f, slot, count, cx, span_x, &show.stage, spread);
    // Shift aim along Z according to front_bias (+Z is toward the audience).
    let z_shift = (front_bias.clamp(0.0, 1.0) - 0.5) * show.stage.depth * 0.65;
    target.z += z_shift;
    show.profiles.get(f.profile).map_or((f.home.pan,f.home.tilt),|pf|aim_program(f,pf,f.home,target,pf.physics.longest_pan))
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

    let (steps, chase_beats, crossfade, scene_color, scene_fade) = match chosen {
        AiStyle::Pulse => build_pulse(show, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::Mae => build_mae(show, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::Uck => build_uck(show, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
        AiStyle::FxMix => build_fx_mix(show, &indices, &movers, cx, span_x, spread, base_beats, cfg, &mut rng),
    };

    let base_looks = steps.first().map(|s| s.looks.clone()).unwrap_or_default();
    let id = show.id();
    let scene = Scene {
        id,
        name: format!("AI {} #{}", chosen.label(), cfg.seed),
        color: scene_color,
        page: 0,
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
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    let wash_palettes: [([u8; 3], [u8; 3]); 3] = [
        ([18, 48, 225], [58, 24, 210]),   // Deep blue + indigo
        ([14, 72, 235], [46, 20, 195]),   // Cobalt + royal indigo
        ([24, 38, 205], [78, 32, 230]),   // Midnight blue + deep violet-indigo
    ];
    let (wash_a, wash_b) = wash_palettes[rng.usize(wash_palettes.len())];
    let poses = [
        PositionPreset::FanOut,
        PositionPreset::Cross,
        PositionPreset::SplitLR,
        PositionPreset::Center,
        PositionPreset::HighLow,
        PositionPreset::FanIn,
    ];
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

                // Alternating pairs on steps 0..2, edges-to-center on steps 2..4, punchy all on 4..6.
                let pair_idx = m_slot / 2;
                let center_norm = if mover_count <= 1 {
                    0.0
                } else {
                    ((m_slot as f32 / (mover_count - 1) as f32) * 2.0 - 1.0).abs()
                };
                let lit = match step_idx {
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
                    p.rgb = [205, 228, 255];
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
    const PALETTES: [([u8; 3], [u8; 3]); 4] = [
        ([40, 225, 240], [255, 155, 42]),  // Cyan / Amber-gold
        ([172, 68, 255], [255, 96, 72]),   // Electric violet / Warm coral
        ([24, 215, 178], [238, 52, 168]),  // Teal / Magenta
        ([105, 185, 255], [255, 128, 48]), // Ice blue / Sunset orange
    ];
    let (upper_col, lower_col) = PALETTES[rng.usize(PALETTES.len())];
    let poses = [
        PositionPreset::Cross,
        PositionPreset::VShape,
        PositionPreset::FanOut,
        PositionPreset::AFrame,
    ];
    let sweep_size = rng.range_f32(cfg.size_min, cfg.size_max).clamp(0.10, 0.75) * 0.65;
    let gobo_seed = rng.usize(8);
    let mover_count = movers.len().max(1);

    let mut steps = Vec::with_capacity(poses.len());
    for (step_idx, &preset) in poses.iter().enumerate() {
        let mut looks = Looks::new();
        // Prism engaged on half the steps (steps 1 and 3).
        let prism_step = step_idx % 2 == 1;
        let use_gobo = rng.chance(cfg.gobo_prism_ratio);

        for &fi in indices {
            let f = &show.fixtures[fi];
            let mut p = f.home;
            let upper = !PositionPreset::is_floor_mounted(f, &show.stage);
            let mut col = if upper { upper_col } else { lower_col };
            // Swap upper/lower accent gently on step 2 for concert contrast.
            if step_idx == 2 {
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
                // Smooth concert sweep motion.
                p.fx = if step_idx % 2 == 0 { 3 } else { 1 }; // Pan sweep / Circle
                p.beats = (base_beats * 2.0).clamp(4.0, 16.0);
                p.size = sweep_size;
                p.spread = 0.25;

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
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    let rose = [238, 46, 134];
    let magenta = [212, 28, 198];
    let champagne = [255, 218, 160];
    let step_beats = (base_beats * 0.5).clamp(1.0, 8.0);
    // 1-beat blackout cut expressed in units of `step_beats`.
    let cut_len = (1.0 / step_beats).clamp(0.15, 1.0);
    let gobo_seed = rng.usize(8);
    let mover_count = movers.len().max(1);

    // 6-step dramatic gala reveal:
    // 0: Tight Center beam reveal
    // 1: 1-beat blackout cut (pre-aimed to SplitLR)
    // 2: SplitLR magenta/rose build
    // 3: 1-beat blackout cut (pre-aimed to VShape)
    // 4: VShape rising gala look
    // 5: Wide magenta/rose prism FanOut finale
    let plan: [(PositionPreset, bool, f32, f32, bool); 6] = [
        (PositionPreset::Center, false, 0.72, 1.0, false),
        (PositionPreset::SplitLR, true, 0.0, cut_len, false),
        (PositionPreset::SplitLR, false, 0.82, 1.0, false),
        (PositionPreset::VShape, true, 0.0, cut_len, false),
        (PositionPreset::VShape, false, 0.92, 1.0, false),
        (PositionPreset::FanOut, false, 1.0, 1.5, true),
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
    indices: &[usize],
    movers: &[usize],
    cx: f32,
    span_x: f32,
    spread: f32,
    base_beats: f32,
    cfg: &AiShowConfig,
    rng: &mut XorShift64,
) -> (Vec<Step>, f32, f32, [u8; 3], f32) {
    // 8-step rainbow phase-spread blending Pulse/Mae/Uck poses + periodic white strobe steps (3 & 7).
    let poses = [
        PositionPreset::Cross,
        PositionPreset::HighLow,
        PositionPreset::VShape,
        PositionPreset::FanOut, // white strobe hit
        PositionPreset::SplitLR,
        PositionPreset::Center,
        PositionPreset::Crowd,
        PositionPreset::FanOut, // white strobe hit
    ];
    let base_hue = rng.next_f32();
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
            let hue = (base_hue + step_idx as f32 * 0.125 + phase_norm * 0.42).rem_euclid(1.0);

            p.gobo = 0;
            p.prism = 0;
            p.prism_rot = 0;
            p.strobe = 0.0;
            p.fx = 0;

            if let Some(m_slot) = movers.iter().position(|&mi| mi == fi) {
                let (pan, tilt) = aim_preset(
                    show,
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
                    p.fx = match step_idx % 4 {
                        0 => 1, // Circle
                        1 => 3, // Pan sweep
                        2 => 5, // Fan
                        _ => 2, // Figure eight
                    };
                    p.beats = base_beats;
                    p.size = fx_size * 0.6;
                    p.spread = 0.35;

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
    rng: u64,
}

impl Default for AlRitmoState {
    fn default() -> Self {
        Self {
            enabled: false,
            audio_speed_mix: 0.15,
            min_phrase_s: 25.0,
            max_phrase_s: 50.0,
            aperture: 1.0,
            tilt_min: -135.0,
            tilt_max: 135.0,
            vu_effect: true,
            groups: BTreeSet::new(),
            style_weights: [25, 25, 25, 25],
            phrase_elapsed: 0.0,
            next_switch_s: 32.0,
            smoothed_speed: 1.0,
            resting: false,
            status: "Idle".into(),
            drop_strobe_until: 0.0,
            active_scene_id: None,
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

    fn pick_drop_style(&mut self) -> AiStyle {
        let mut prng = XorShift64(if self.rng == 0 { 0xBEEF_F00D } else { self.rng });
        let w_pulse = self.style_weights[0] as u32;
        let w_fx = self.style_weights[3] as u32;
        let style = if w_pulse + w_fx > 0 {
            if (prng.usize((w_pulse + w_fx) as usize) as u32) < w_pulse {
                AiStyle::Pulse
            } else {
                AiStyle::FxMix
            }
        } else {
            pick_style_weighted(self.style_weights, &mut prng)
        };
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
                action.switch_scene = Some(sid);
            }
            action.trigger_drop_strobe = true;
            self.drop_strobe_until = time + 2.0;
            self.phrase_elapsed = 0.0;
            self.next_switch_s = self.roll_next_phrase_s();
            self.status = "Drop! Strobe + fresh look".into();
        } else if self.active_scene_id.is_none() {
            if let Some(sid) = generate_ai_show(show, None, cfg) {
                self.active_scene_id = Some(sid);
                action.switch_scene = Some(sid);
            }
            self.phrase_elapsed = 0.0;
            self.next_switch_s = self.roll_next_phrase_s();
            self.status = format!("Live · {:.0} BPM", live_bpm.clamp(40.0, 240.0));
        } else if self.phrase_elapsed >= self.next_switch_s && on_beat_one {
            if let Some(sid) = generate_ai_show(show, None, cfg) {
                self.active_scene_id = Some(sid);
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

/// Computes `(start_s, end_s, normalized_rms_energy)` for each section of `track`
/// directly from `track.sections` and `track.waveform`.
fn section_energy_spans(track: &Track) -> Vec<(f32, f32, f32)> {
    let duration = track.duration.max(0.0);
    if duration <= 0.1 {
        return vec![];
    }

    let first = track.first.clamp(0.0, (duration * 0.25).min(8.0));
    let mut cuts: Vec<f32> = track
        .sections
        .iter()
        .copied()
        .filter(|&t| t.is_finite() && t > first + 1.5 && t < duration - 1.5)
        .collect();
    cuts.sort_by(f32::total_cmp);

    // Deduplicate boundaries closer than 2 seconds.
    let mut boundaries = vec![first];
    for t in cuts {
        if t - *boundaries.last().unwrap() >= 2.0 {
            boundaries.push(t);
        }
    }

    // If the track has no detected section boundaries, divide evenly by 8-bar phrases.
    if boundaries.len() == 1 {
        let bpm = track.bpm.clamp(40.0, 240.0);
        let bar_s = 240.0 / bpm;
        let step_s = (bar_s * 8.0).clamp(6.0, 32.0);
        let mut t = first + step_s;
        while t < duration - 2.0 {
            boundaries.push(t);
            t += step_s;
        }
    }
    boundaries.push(duration);

    let wf = &track.waveform;
    let mut raw = Vec::with_capacity(boundaries.len() - 1);
    let mut max_rms = 0.0f32;

    for pair in boundaries.windows(2) {
        let (a_s, b_s) = (pair[0], pair[1]);
        let rms = if !wf.is_empty() {
            let n = wf.len();
            let ia = ((a_s / duration) * n as f32).floor().clamp(0.0, (n - 1) as f32) as usize;
            let ib = ((b_s / duration) * n as f32).ceil().clamp((ia + 1) as f32, n as f32) as usize;
            let slice = &wf[ia..ib];
            (slice.iter().map(|&x| x * x).sum::<f32>() / slice.len().max(1) as f32).sqrt()
        } else {
            0.5
        };
        max_rms = max_rms.max(rms);
        raw.push((a_s, b_s, rms));
    }

    raw.into_iter()
        .map(|(a, b, rms)| {
            let norm = if max_rms > 1e-5 {
                (rms / max_rms).clamp(0.0, 1.0)
            } else {
                0.5
            };
            (a, b, norm)
        })
        .collect()
}

/// Automatically generates energy-matched AI scenes and appends timed `Cue`s across `track`.
///
/// Low-energy sections receive smooth `Mae` ballad looks; medium-energy sections build with `Uck`/`Mae`;
/// high-energy sections receive `Pulse`/`FxMix` plus a drop `CueAction::Strobe` on major energy jumps.
/// Never activates Pyro/Laser/Effect fixtures. Returns the number of cues created.
pub fn auto_program_timeline(show: &mut Show, track: &Track, cfg: &mut AiShowConfig) -> usize {
    if participating_indices(show, &cfg.groups).is_empty() {
        return 0;
    }
    let spans = section_energy_spans(track);
    if spans.is_empty() {
        return 0;
    }

    let orig_speed = cfg.speed_beats;
    let orig_size_max = cfg.size_max;
    let bpm = track.bpm.clamp(40.0, 240.0);
    let beat_s = 60.0 / bpm;

    let mut created = 0usize;
    let mut prev_energy = 0.0f32;

    for (idx, (start_s, end_s, energy)) in spans.into_iter().enumerate() {
        let dur = (end_s - start_s).max(0.5);
        let (style, fade, label_prefix) = if energy < 0.38 {
            cfg.speed_beats = (orig_speed * 2.0).clamp(4.0, 16.0);
            cfg.size_max = orig_size_max.min(0.42).max(cfg.size_min);
            (AiStyle::Mae, (1.5f32).min(dur * 0.35), "Ballad")
        } else if energy < 0.72 {
            cfg.speed_beats = orig_speed;
            cfg.size_max = orig_size_max;
            let st = if idx % 2 == 0 { AiStyle::Uck } else { AiStyle::Mae };
            (st, (0.75f32).min(dur * 0.25), "Build")
        } else {
            cfg.speed_beats = (orig_speed * 0.5).clamp(1.0, 8.0);
            cfg.size_max = orig_size_max.max(0.55);
            let st = if idx % 2 == 0 {
                AiStyle::Pulse
            } else {
                AiStyle::FxMix
            };
            (st, (0.25f32).min(dur * 0.15), "Peak")
        };

        let Some(scene_id) = generate_ai_show(show, Some(style), cfg) else {
            continue;
        };

        // Soften low-energy ballad looks to warm concert ambiance.
        if energy < 0.38 {
            if let Some(sc) = show.scenes.iter_mut().find(|s| s.id == scene_id) {
                sc.level = 0.72;
                let warm = [255, 196, 128];
                for p in sc.looks.values_mut() {
                    p.rgb = [
                        ((p.rgb[0] as u16 + warm[0] as u16) / 2) as u8,
                        ((p.rgb[1] as u16 + warm[1] as u16) / 2) as u8,
                        ((p.rgb[2] as u16 + warm[2] as u16) / 2) as u8,
                    ];
                    p.dim *= 0.78;
                }
                for step in &mut sc.chase.steps {
                    for p in step.looks.values_mut() {
                        p.rgb = [
                            ((p.rgb[0] as u16 + warm[0] as u16) / 2) as u8,
                            ((p.rgb[1] as u16 + warm[1] as u16) / 2) as u8,
                            ((p.rgb[2] as u16 + warm[2] as u16) / 2) as u8,
                        ];
                        p.dim *= 0.78;
                    }
                }
            }
        }

        let at = (start_s * 1000.0).round() / 1000.0;
        let is_drop = idx > 0 && energy >= 0.72 && prev_energy < 0.62 && (energy - prev_energy) >= 0.20;

        show.cues.push(Cue {
            scene: scene_id,
            name: format!("{} {} ({})", label_prefix, idx + 1, style.label()),
            at,
            fade,
            hold: dur,
            follow: false,
            track: 0,
            timed: true,
            action: CueAction::Look,
            ..Default::default()
        });
        created += 1;

        if is_drop {
            let strobe_dur = (beat_s * 2.0).clamp(0.5, 1.5);
            show.cues.push(Cue {
                scene: scene_id,
                name: format!("Drop Strobe {}", idx + 1),
                at,
                fade: 0.0,
                hold: strobe_dur,
                follow: true,
                track: 0,
                timed: true,
                action: CueAction::Strobe {
                    duration: strobe_dur,
                    rate: 12.0,
                    mode: 0,
                    white: true,
                },
                ..Default::default()
            });
            created += 1;
        }

        prev_energy = energy;
    }

    cfg.speed_beats = orig_speed;
    cfg.size_max = orig_size_max;
    created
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
}

