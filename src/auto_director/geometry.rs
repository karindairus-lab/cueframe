//! Stage-space lines. A mirrored pair is defined by its mount, never by patch order.
use super::{motion::Pose, *};
use crate::model::{aim_program, v, PrismSync};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanWidth {
    Compact,
    Wide,
    #[default]
    Arena,
}

impl FanWidth {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Wide, Self::Arena];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Wide => "Wide",
            Self::Arena => "Arena",
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrismMode {
    Off,
    #[default]
    Accent,
    Always,
}

impl PrismMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Accent, Self::Always];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Accent => "Accent",
            Self::Always => "Always",
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeamCombo {
    #[default]
    Off,
    Mix,
    Chase,
    Spiral,
    Fans,
    Hourglass,
    Sweep,
    Flyout,
    DepthWave,
    Prism,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitRate {
    #[default]
    Auto,
    Fast,
    Medium,
    Slow,
}

impl HitRate {
    pub const CHOICES: [(Self, &'static str); 4] =
        [(Self::Auto, "Auto"), (Self::Fast, "Fast"), (Self::Medium, "Medium"), (Self::Slow, "Slow")];

    pub(super) fn beats(self, genre: MotionGenre, kind: SectionKind) -> f32 {
        match self {
            Self::Slow => 8.,
            Self::Fast => 2.,
            Self::Medium => 4.,
            Self::Auto if genre == MotionGenre::Ballad => 8.,
            Self::Auto if genre == MotionGenre::Techno || kind == SectionKind::Build => 2.,
            Self::Auto => 4.,
        }
    }

    pub(super) fn rotation(self, track: &Track, sec: &TrackSection, genre: MotionGenre, prev: Option<PrismSync>) -> PrismSync {
        use SectionKind::*;
        let at = track.beat_at(sec.start_s);
        let length = (track.beat_at(sec.end_s) - at).max(0.01);
        let period = match self {
            Self::Fast => 4.,
            Self::Medium => 8.,
            Self::Slow => 16.,
            Self::Auto => {
                let beats = match sec.kind {
                    Intro | Breakdown | Outro => 16.,
                    Build | Drop => 4.,
                    Chorus | Bridge => 8.,
                    Verse => 12.,
                };
                if genre == MotionGenre::Ballad { beats * 2. } else { beats }
            }
        };
        let to = 1. / period;
        let build = self == Self::Auto && sec.kind == Build;
        let (phase, from) = prev.map(|p| p.sample(at)).unwrap_or((0., if build { to * 0.25 } else { to }));
        PrismSync { at, phase, from, to, span: if build { length } else { length.min(2.) }, pulse: self == Self::Auto }
    }
}

impl BeamCombo {
    pub const ALL: [Self; 10] = [
        Self::Off,
        Self::Mix,
        Self::Chase,
        Self::Spiral,
        Self::Fans,
        Self::Hourglass,
        Self::Sweep,
        Self::Flyout,
        Self::DepthWave,
        Self::Prism,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Mix => "Auto mix",
            Self::Chase => "Pair chase",
            Self::Spiral => "Inward spiral",
            Self::Fans => "Cross fans",
            Self::Hourglass => "Twin hourglass",
            Self::Sweep => "Bank sweep",
            Self::Flyout => "Flyout",
            Self::DepthWave => "Depth wave",
            Self::Prism => "Prism beams",
        }
    }

    pub(super) fn section(self, kind: SectionKind, parallel: bool, drop_no: usize) -> Self {
        use SectionKind::*;
        match (self, kind) {
            (Self::Prism, _) if !parallel => Self::Prism,
            (Self::Off, _) | (_, Intro | Breakdown | Outro) => Self::Off,
            _ if parallel => Self::Chase,
            (Self::Mix, Verse | Build) => Self::Spiral,
            (Self::Mix, Bridge) => Self::Chase,
            (Self::Mix, Chorus) => Self::Sweep,
            (Self::Mix, Drop) if drop_no % 2 == 1 => Self::Hourglass,
            (Self::Mix, Drop) => Self::Fans,
            _ => self,
        }
    }

    pub(super) fn section_for(
        self,
        kind: SectionKind,
        parallel: bool,
        kind_occ: usize,
        prev: Option<Self>,
        salt: u64,
        soft: bool,
    ) -> Self {
        use SectionKind::*;
        if self != Self::Mix || parallel || salt == 0 {
            return self.section(kind, parallel, kind_occ + 1);
        }
        if matches!(kind, Intro | Breakdown | Outro) {
            return Self::Off;
        }
        let pool: &[Self] = if soft {
            match kind {
                Drop | Chorus => &[Self::Off, Self::Fans, Self::DepthWave, Self::Hourglass],
                Verse | Build | Bridge => &[Self::Off, Self::DepthWave, Self::Chase],
                _ => return Self::Off,
            }
        } else {
            match kind {
                Drop => &[
                    Self::Hourglass,
                    Self::Fans,
                    Self::Flyout,
                    Self::DepthWave,
                    Self::Sweep,
                    Self::Chase,
                ],
                Chorus => &[
                    Self::Sweep,
                    Self::DepthWave,
                    Self::Flyout,
                    Self::Fans,
                    Self::Hourglass,
                ],
                Build => &[Self::Spiral, Self::Chase, Self::DepthWave],
                Verse => &[Self::Spiral, Self::Chase, Self::DepthWave, Self::Off],
                Bridge => &[Self::Chase, Self::DepthWave, Self::Flyout],
                _ => return Self::Off,
            }
        };
        let idx = (salt as usize).wrapping_add(kind_occ) % pool.len();
        let mut chosen = pool[idx];
        if !(salt == 0 && kind_occ == 0) && Some(chosen) == prev && pool.len() > 1 {
            chosen = pool[(idx + 1) % pool.len()];
        }
        chosen
    }

    pub(super) fn apply_flyout(p: &mut Program, col: Column, genre: MotionGenre, rate: HitRate) {
        if col.count < 2 || p.dim <= 0.01 {
            return;
        }
        let beats = match rate {
            HitRate::Fast => 2.,
            HitRate::Medium => 4.,
            HitRate::Slow => 8.,
            HitRate::Auto if genre == MotionGenre::Ballad => 8.,
            HitRate::Auto if genre == MotionGenre::Techno => 2.,
            HitRate::Auto => 4.,
        };
        let rank = col.index as f32 / col.count.max(1) as f32;
        p.fx = 0;
        p.fx_slot = None;
        p.flyout = Some(crate::model::FlyoutFx {
            beats,
            tilt_deg: 46.,
            phase: rank * 0.85,
            duty: 0.56,
        });
    }

    // One continuous dimmer phase per mirrored pair, including across position cues.
    pub(super) fn chase(
        self,
        p: &mut Program,
        col: Column,
        kind: SectionKind,
        genre: MotionGenre,
        rate: HitRate,
    ) {
        self.chase_variant(p, col, kind, genre, rate, 0);
    }

    pub(super) fn chase_variant(
        self,
        p: &mut Program,
        col: Column,
        kind: SectionKind,
        genre: MotionGenre,
        rate: HitRate,
        variant: usize,
    ) {
        if matches!(self, Self::Off | Self::Prism) || col.count < 2 || p.dim == 0. {
            return;
        }
        let peak = matches!(kind, SectionKind::Drop | SectionKind::Chorus);
        p.beats = rate.beats(genre, kind);
        p.spread = 1.;
        p.fx_smooth = 0.38;
        let mode = if kind == SectionKind::Build {
            variant % 4
        } else {
            variant % 5
        };
        match mode {
            0 => {
                p.fx = 8;
                p.fx_width = if col.count <= 3 { 0.46 } else { 0.28 };
                p.size = if self == Self::Chase {
                    0.94
                } else if peak {
                    0.56
                } else {
                    0.72
                };
                let rank = if self == Self::Sweep && col.count >= 6 {
                    // Keep each bank legible through the crossing.
                    p.size = 0.80;
                    let banks = col.count.div_ceil(3);
                    (banks - 1 - col.index / 3) as f32 / banks as f32
                } else {
                    (col.count - 1 - col.index) as f32 / col.count as f32
                };
                p.fx_slot = Some((rank - p.fx_width * 0.45).rem_euclid(1.));
            }
            1 => {
                p.fx = 8;
                p.fx_width = if col.count <= 3 { 0.44 } else { 0.28 };
                p.size = if self == Self::Chase {
                    0.92
                } else if peak {
                    0.58
                } else {
                    0.72
                };
                let rank = col.index as f32 / col.count as f32;
                p.fx_slot = Some((rank - p.fx_width * 0.45).rem_euclid(1.));
            }
            2 => {
                p.fx = 8;
                p.fx_width = 0.44;
                p.size = if peak { 0.68 } else { 0.78 };
                let rank = if col.index % 2 == 0 { 0. } else { 0.5 };
                p.fx_slot = Some((rank - p.fx_width * 0.45).rem_euclid(1.));
            }
            3 => {
                p.fx = 8;
                p.fx_width = if col.count <= 3 { 0.46 } else { 0.32 };
                p.size = 0.80;
                let banks = col.count.div_ceil(3);
                let rank = (col.index / 3) as f32 / banks as f32;
                p.fx_slot = Some((rank - p.fx_width * 0.45).rem_euclid(1.));
            }
            _ => {
                p.fx = 9;
                p.fx_width = 0.5;
                p.size = 0.74;
                p.fx_slot = Some(col.index as f32 / col.count as f32);
            }
        }
    }
}

// A section label alone is not an attack. Compare the two bars around the downbeat.
pub(super) fn accent_end(track: &Track, sec: &TrackSection, prior: f32, beat: f32, soft: bool) -> Option<f32> {
    let at = sec.start_s;
    let drop = sec.kind == SectionKind::Drop;
    if !(drop || sec.kind == SectionKind::Chorus) || sec.energy < 0.72 || at < 4. * beat {
        return None;
    }
    let marked = drop && track.drops.iter().any(|t| (t - at).abs() < beat * 0.35);
    let hit = track.hits.iter().any(|t| (t - at).abs() < beat * 0.22);
    let bass = |start: f32| {
        (0..16).map(|i| {
            let [sub, low, _, _] = track.bands4_at(start + (i as f32 + 0.5) * beat / 4.);
            0.7 * sub + 0.3 * low
        }).sum::<f32>() / 16.
    };
    let lift = bass(at) - bass(at - 4. * beat);
    let rise = sec.energy - prior;
    if !(marked || hit && lift > 0.10 && rise > 0.15) || (rise < 0.12 && lift < 0.09)
        || soft && (!drop || rise < 0.28 || sec.energy < 0.90) {
        return None;
    }
    let full = motion::grid_time(track, at, beat, 8);
    let end = if drop && sec.energy >= 0.88 && full + 2. * beat <= sec.end_s {
        full
    } else {
        motion::grid_time(track, at, beat, 4)
    };
    if end + 2. * beat > sec.end_s || end <= at { return None; }
    if !track.waveform.is_empty() && track.duration > 0. {
        let index = |t: f32| ((t / track.duration).clamp(0., 1.) * track.waveform.len() as f32) as usize;
        if !track.waveform[index(at)..index(end)].iter().any(|&a| a > 0.08) { return None; }
    }
    Some(end)
}

pub(super) fn split_beam(p: &mut Program, pf: &Profile, rays: u8, spread: f32, rotation: Option<PrismSync>) {
    p.prism = pick_prism_byte(pf);
    p.prism_rays = Some(rays.clamp(2,16));
    p.prism_spread = Some(spread);
    p.focus = 220;
    if pf.channels.iter().any(|ch| ch == "prismRotation") {
        p.prism_sync = rotation;
    } else {
        p.prism_angle = Some(0.);
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum RigLayer {
    #[default]
    None,
    Main,
    Wing,
    Floor,
    Halo,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Column {
    pub index: usize,
    row: usize,
    crossing: f32,
    span: f32,
    pub count: usize,
    x: f32,
    pair: usize,
    pub layer: RigLayer,
}

pub(super) struct Formation {
    pub columns: Vec<Column>,
    parallel: bool,
    rows: usize,
    mix: bool,
    wings: Option<usize>,
    fan_width: FanWidth,
    use_floor_halo: bool,
}

impl Formation {
    pub fn prism_bank(show: &Show, topo: &RigTopology, ids: &[usize]) -> Option<Self> {
        let mut rows = BTreeMap::<_, BTreeMap<i32, usize>>::new();
        let grid = |m: f32| (m * 20.).round() as i32;
        for &i in ids {
            let node = &topo.nodes[i];
            let f = &show.fixtures[node.fixture_idx];
            let pf = &show.profiles[f.profile];
            if !node.caps.has_prism || !pf.channels.iter().any(|c| c == "prism")
                || show.is_pyro(f) || pf.is_effect() || pf.unverified { continue; }
            let rotates = pf.channels.iter().any(|c| c == "prismRotation");
            let key = (rotates, grid(f.pos.z), grid(f.pos.y), f.profile);
            rows.entry(key).or_default().insert(grid(f.pos.x), i);
        }
        // Pick two matched pairs at most. A single head is preferable to a lopsided bank.
        let (_, chosen) = rows.iter().map(|(&(rotates, z, _, _), row)| {
            let pairs: Vec<_> = row.keys().copied().filter(|&x| x > 0 && row.contains_key(&-x)).collect();
            let mut chosen = Vec::new();
            if pairs.is_empty() {
                chosen.push(row[row.keys().min_by_key(|x| x.abs()).unwrap()]);
            } else {
                for k in [pairs.len() / 4, 3 * pairs.len() / 4] {
                    let x = pairs[k];
                    if !chosen.contains(&row[&x]) { chosen.extend([row[&-x], row[&x]]); }
                }
            }
            ((chosen.len() > 1, rotates, pairs.len(), std::cmp::Reverse(z)), chosen)
        }).max_by_key(|(score, _)| *score)?;
        Some(Self::new(show, topo, &chosen, false))
    }

    pub fn new(show: &Show, topo: &RigTopology, ids: &[usize], parallel: bool) -> Self {
        let mut rows = BTreeMap::<_, Vec<_>>::new();
        let grid = |m: f32| (m * 20.).round() as i32;
        for &i in ids {
            let node = &topo.nodes[i];
            let p = show.fixtures[node.fixture_idx].pos;
            rows.entry((node.role, grid(p.y), grid(p.z))).or_default().push((i, grid(p.x)));
        }
        // Prefer continuous rows over the stage to scattered towers down the runway.
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_by_key(|&((role, _, z), ref row)| {
            (
                z.abs() > grid(show.stage.depth * 0.65),
                std::cmp::Reverse(row.len()),
                role,
                std::cmp::Reverse(z),
            )
        });
        let largest = rows.first().map_or(0, |(_, r)| r.len());
        let layered = ids.len() >= 24 && largest >= 8;
        let banks = if layered {
            rows.iter()
                .take_while(|((_, _, z), r)| {
                    z.abs() <= grid(show.stage.depth * 0.65) && r.len() * 4 >= largest * 3
                })
                .count()
                .max(1)
        } else {
            1
        };
        // Only use matched towers beside the stage, never the delay towers in the audience.
        let wings = rows.iter().enumerate().skip(banks).filter(|(_, ((role, _, z), row))| {
            layered && !parallel && *role == FixtureRole::Beam && z.abs() <= grid(show.stage.depth * 0.5)
                && row.len()>=4 && row.iter().all(|&(_,x)| x.abs()>=grid(show.stage.width*0.48)
                    && x.abs()<=grid(show.stage.width*0.94) && row.iter().any(|&(_,other)|other == -x))
        }).max_by_key(|(_, ((_,y,_),row))|(row.len(),*y)).map(|(i,_)|i);
        let mut columns = vec![Column::default(); topo.nodes.len()];
        for (row, ((_, y, _), members)) in rows.into_iter().enumerate() {
            let xs: std::collections::BTreeSet<_> = members.iter().map(|&(_, x)| x).collect();
            let paired = !parallel && xs.iter().any(|&x| x > 0 && xs.contains(&-x));
            let mut distances: Vec<_> =
                xs.iter().filter(|&&x| !paired || xs.contains(&-x)).map(|x| x.abs()).collect();
            distances.sort_unstable();
            distances.dedup();
            let span = (*distances.last().unwrap()).max(1) as f32;
            let deck = grid(show.stage.height);
            let height = if y <= deck + grid(1.2) { grid(show.stage.rig) - y } else { y - deck };
            let height = height.max(1) as f32;
            for (i, x) in members {
                let index = distances.binary_search(&x.abs()).ok();
                let rank = index.unwrap_or(0);
                // Two adjacent rays meet halfway down their throw.
                let pitch = distances.get(rank ^ 1).map_or(0.28, |d| (x.abs() - d).abs() as f32 / height);
                let assigned_row = if index.is_none() {
                    usize::MAX
                } else if layered {
                    row
                } else {
                    0
                };
                let layer = if assigned_row < banks {
                    RigLayer::Main
                } else if wings == Some(assigned_row) {
                    RigLayer::Wing
                } else {
                    RigLayer::None
                };
                columns[i] = Column {
                    pair: 0,
                    index: rank,
                    crossing: pitch.clamp(0.06, 0.6),
                    span: span / 20.,
                    count: distances.len(),
                    row: assigned_row,
                    x: x as f32 / span,
                    layer,
                };
            }
        }
        // Discover symmetric Floor uplight (Catwalk/B-Stage) & Halo Ring beam layers automatically.
        if layered && !parallel {
            let coords: std::collections::BTreeSet<_> = ids
                .iter()
                .map(|&i| {
                    let p = show.fixtures[topo.nodes[i].fixture_idx].pos;
                    (topo.nodes[i].role, grid(p.x), grid(p.y), grid(p.z))
                })
                .collect();
            let mut floor_keys = Vec::new();
            let mut halo_keys = Vec::new();
            for &i in ids {
                if columns[i].layer != RigLayer::None {
                    continue;
                }
                let node = &topo.nodes[i];
                if node.role != FixtureRole::Beam {
                    continue;
                }
                let f = &show.fixtures[node.fixture_idx];
                let (gx, gy, gz) = (grid(f.pos.x), grid(f.pos.y), grid(f.pos.z));
                if !coords.contains(&(node.role, -gx, gy, gz)) {
                    continue;
                }
                if PositionPreset::is_floor_mounted(f, &show.stage) {
                    if gx != 0 && f.pos.z <= 45.0 {
                        floor_keys.push((gz, gx.abs()));
                    }
                } else if topo.clusters[node.cluster_id].mount == crate::rig_topology::MountKind::RingOrArc {
                    halo_keys.push((gz, gx.abs()));
                }
            }
            floor_keys.sort_unstable();
            floor_keys.dedup();
            halo_keys.sort_unstable();
            halo_keys.dedup();
            for &i in ids {
                if columns[i].layer != RigLayer::None {
                    continue;
                }
                let node = &topo.nodes[i];
                if node.role != FixtureRole::Beam {
                    continue;
                }
                let f = &show.fixtures[node.fixture_idx];
                let (gx, gy, gz) = (grid(f.pos.x), grid(f.pos.y), grid(f.pos.z));
                if !coords.contains(&(node.role, -gx, gy, gz)) {
                    continue;
                }
                if PositionPreset::is_floor_mounted(f, &show.stage) {
                    if gx != 0 && f.pos.z <= 45.0 {
                        if let Ok(rank) = floor_keys.binary_search(&(gz, gx.abs())) {
                            columns[i] = Column {
                                index: rank,
                                count: floor_keys.len(),
                                row: usize::MAX,
                                x: f.pos.x.signum(),
                                layer: RigLayer::Floor,
                                ..Default::default()
                            };
                        }
                    }
                } else if topo.clusters[node.cluster_id].mount == crate::rig_topology::MountKind::RingOrArc {
                    if let Ok(rank) = halo_keys.binary_search(&(gz, gx.abs())) {
                        columns[i] = Column {
                            index: rank,
                            count: halo_keys.len(),
                            row: usize::MAX,
                            x: f.pos.x.signum(),
                            layer: RigLayer::Halo,
                            ..Default::default()
                        };
                    }
                }
            }
        }
        Self {
            columns,
            parallel,
            rows: banks,
            mix: false,
            wings,
            fan_width: FanWidth::Arena,
            use_floor_halo: true,
        }
    }

    pub fn arrange_mix(&mut self, bank: Option<&Self>, fan_width: FanWidth, use_floor_halo: bool) {
        self.mix = true;
        self.fan_width = fan_width;
        self.use_floor_halo = use_floor_halo;
        let Some(bank) = bank else { return };
        if bank.columns.iter().filter(|c| c.count > 0).count() < 2 { return; }
        for (col, split) in self.columns.iter_mut().zip(&bank.columns) {
            if split.count > 0 && col.row < self.rows {
                col.pair = split.index + 1;
            }
        }
    }

    // Park the rear pair over the deck. A single-truss rig shares the main shape instead.
    fn reserved(&self, col: Column) -> bool {
        col.pair != 0 && col.row > 0 && col.count >= 4
    }

    pub fn extra_level(&self, col: Column, pose: Pose, kind: SectionKind, energy: f32) -> Option<f32> {
        if !self.mix {
            if let Pose::DepthWave(step) = pose {
                if col.layer == RigLayer::Main && self.rows >= 2 {
                    let active = (step as usize) % self.rows;
                    let stride = if col.count >= 8 { 2 } else { 1 };
                    if col.index % stride != 0 {
                        return Some(0.);
                    }
                    return Some(if col.row == active { 1.0 } else { 0.34 });
                }
            }
            return None;
        }
        match col.layer {
            RigLayer::Wing => {
                if self.fan_width == FanWidth::Compact {
                    return Some(0.);
                }
                let on = matches!(pose, Pose::Fountain | Pose::Fans(false) | Pose::SkyCrown);
                let stride = col.count.div_ceil(4);
                Some(if on && (col.count - 1 - col.index) % stride == 0 { 0.78 } else { 0. })
            }
            RigLayer::Floor => {
                if !self.use_floor_halo {
                    return Some(0.);
                }
                let peak = matches!(kind, SectionKind::Drop | SectionKind::Chorus) && energy >= 0.72;
                let on = (peak && matches!(pose, Pose::SkyCrown | Pose::FlyoutBase))
                    || (kind == SectionKind::Drop && energy >= 0.72 && matches!(pose, Pose::Fans(false)));
                let stride = col.count.div_ceil(5).max(1);
                Some(if on && col.index % stride == 0 { 0.48 } else { 0. })
            }
            RigLayer::Halo => {
                if !self.use_floor_halo {
                    return Some(0.);
                }
                let peak = matches!(kind, SectionKind::Drop | SectionKind::Chorus) && energy >= 0.72;
                let on = peak && matches!(pose, Pose::SkyCrown | Pose::Fountain | Pose::TiltBump | Pose::DepthWave(0));
                let stride = col.count.div_ceil(4).max(1);
                Some(if on && col.index % stride == 0 { 0.62 } else { 0. })
            }
            RigLayer::Main => {
                if let Pose::DepthWave(step) = pose {
                    if self.rows >= 2 {
                        let active = (step as usize) % self.rows;
                        let stride = if col.count >= 8 { 2 } else { 1 };
                        if col.index % stride != 0 || self.reserved(col) {
                            return Some(0.);
                        }
                        return Some(if col.row == active { 1.0 } else { 0.32 });
                    }
                }
                None
            }
            RigLayer::None => None,
        }
    }

    // Reveal thirds of both wings in stage order. The motors hold the same fan throughout.
    pub fn fan_group(&self, topo: &RigTopology, ids: &[usize], full: &Looks, groups: std::ops::Range<usize>) -> Looks {
        let mut looks = full.clone();
        for &i in ids {
            let col = self.columns[i];
            let band = if matches!(col.layer, RigLayer::Wing | RigLayer::Floor | RigLayer::Halo) {
                2
            } else {
                3 * col.index / col.count.max(1)
            };
            if !groups.contains(&band) {
                if let Some(p) = looks.get_mut(&topo.nodes[i].fixture_id) { p.dim = 0.; }
            }
        }
        looks
    }

    pub fn accent(&self, show: &Show, topo: &RigTopology, ids: &[usize], looks: &mut Looks,
        cfg: &AiShowConfig, rotation: PrismSync, pairs: usize) -> bool {
        let active = |i: usize| (1..=pairs).contains(&self.columns[i].pair);
        if !ids.iter().any(|&i| active(i)) { return false; }
        for &i in ids {
            let f = &show.fixtures[topo.nodes[i].fixture_idx];
            let Some(p) = looks.get_mut(&f.id) else { continue };
            p.fx = 0;
            p.flyout = None;
            if active(i) {
                split_beam(p, &show.profiles[f.profile], cfg.prism_rays, 14., Some(rotation));
                p.dim = 1.;
            } else {
                // A quieter, stationary frame leaves space between the split beams.
                p.dim *= if self.columns[i].count >= 8 && self.columns[i].index % 4 != 0 { 0. } else { 0.54 };
            }
        }
        true
    }

    pub fn level(&self, col: Column, kind: SectionKind, section: usize, step: usize) -> (bool, f32) {
        self.level_for(col, kind, section, step, 0.85, 0)
    }

    pub fn level_for(
        &self,
        col: Column,
        kind: SectionKind,
        section: usize,
        step: usize,
        energy: f32,
        salt: u64,
    ) -> (bool, f32) {
        use SectionKind::*;
        let calm = matches!(kind, Intro | Breakdown | Outro);
        let peak = matches!(kind, Drop | Chorus);
        let hero = if calm {
            if self.mix && self.rows >= 2 {
                self.rows - 1 - ((section + salt as usize) % self.rows.min(2))
            } else {
                self.rows - 1
            }
        } else if self.mix && self.rows >= 2 && !(salt == 0 && section == 0) {
            if peak {
                ((section / 2) + salt as usize) % self.rows
            } else {
                (section + salt as usize) % self.rows
            }
        } else {
            0
        };
        let mix_support_row = (self.mix && peak && energy >= 0.78 && self.rows > 1)
            .then(|| (hero + if self.rows >= 3 { 2 } else { 1 }) % self.rows);
        let support = (!self.mix && peak && self.rows > 1 && col.row == 1 + section % (self.rows - 1))
            || mix_support_row == Some(col.row);
        let stride = if col.count < 4 {
            1
        } else if support || calm {
            if self.mix && support && col.count >= 12 { 4 } else { 3 }
        } else if matches!(kind, Verse | Bridge) || (self.mix && col.count >= 8) {
            2
        } else {
            1
        };
        let mut level = if col.row == hero {
            1.
        } else if support {
            if self.mix { 0.56 } else { 0.45 }
        } else {
            0.
        };
        if col.index % stride != (stride - 1) / 2 || self.reserved(col) {
            level = 0.;
        }
        if peak && step > 0 && (col.index + step) % 3 != 0 {
            level *= 0.65;
        }
        // Keep the same palette on returning drops, even on standby rows.
        (support || (peak && col.row != hero), level)
    }

    pub fn positions(
        &self,
        show: &Show,
        topo: &RigTopology,
        ids: &[usize],
        previous: &Looks,
        pose: Pose,
        seconds: f32,
        soft: bool,
    ) -> BTreeMap<u32, (f32, f32)> {
        let mut moves = Vec::with_capacity(ids.len());
        let mut scales = BTreeMap::new();
        for &i in ids {
            let node = &topo.nodes[i];
            if !node.caps.has_pan_tilt {
                continue;
            }
            let f = &show.fixtures[node.fixture_idx];
            let pf = &show.profiles[f.profile];
            let from = previous.get(&f.id).copied().unwrap_or(f.home);
            let col = self.columns[i];
            let wing = self.mix && col.layer == RigLayer::Wing;
            let extra_floor = self.mix && self.use_floor_halo && col.layer == RigLayer::Floor;
            let extra_halo = self.mix && self.use_floor_halo && col.layer == RigLayer::Halo;
            let extra = wing || extra_floor || extra_halo;
            if col.count == 0 || (col.row >= self.rows && !extra) {
                continue;
            }
            let group = if extra_floor {
                usize::MAX - 1
            } else if extra_halo {
                usize::MAX - 2
            } else if self.parallel {
                0
            } else {
                col.row
            };
            let floor = PositionPreset::is_floor_mounted(f, &show.stage);
            let sign = if floor { -1. } else { 1. };
            let mut axis = if extra_floor {
                let spread = match self.fan_width {
                    FanWidth::Compact => 1.5,
                    FanWidth::Wide => 2.1,
                    FanWidth::Arena => 2.6,
                };
                let target = v(f.pos.x * spread, show.stage.rig + 8.0, f.pos.z - 2.0);
                (target - f.pos) * sign
            } else if extra_halo {
                let open_halo = matches!(pose, Pose::SkyCrown | Pose::Fans(false) | Pose::TiltBump | Pose::DepthWave(0));
                let scale_x = if open_halo { 1.75 } else { 0.35 };
                let scale_z = if open_halo { 0.72 } else { 0.35 };
                let target = v(f.pos.x * scale_x, show.stage.height, f.pos.z * scale_z);
                (target - f.pos) * sign
            } else if wing || matches!(pose, Pose::Fans(false) | Pose::SkyCrown) && !self.parallel {
                let rank = col.index as f32 / col.count.saturating_sub(1).max(1) as f32;
                let width = show.stage.width;
                let edge = if floor { show.stage.rig } else { show.stage.height };
                let drop_h = (edge - f.pos.y).abs().max(1.);
                let crown_boost = if matches!(pose, Pose::SkyCrown) { 1.06 } else { 1.0 };
                let x = if !wing {
                    let mult = match self.fan_width {
                        FanWidth::Compact => 0.46,
                        FanWidth::Wide => 0.68,
                        FanWidth::Arena => if self.mix && self.wings.is_some() { 0.72 } else { 0.84 },
                    };
                    col.x * width * mult * crown_boost
                } else if matches!(pose, Pose::Fountain | Pose::WingCross) {
                    col.x.signum() * width * (0.13 + 0.29 * rank)
                } else {
                    let (base_s, step_s) = match self.fan_width {
                        FanWidth::Compact => (0.25, 0.08),
                        FanWidth::Wide => (0.58, 0.16),
                        FanWidth::Arena => (0.94, 0.22),
                    };
                    f.pos.x + col.x.signum() * drop_h * (base_s + step_s * rank) * crown_boost
                };
                let reach = drop_h * 2.1;
                let x = x.clamp(f.pos.x - reach, f.pos.x + reach);
                let z = if matches!(pose, Pose::SkyCrown) {
                    -show.stage.depth * 0.24
                } else {
                    -show.stage.depth * 0.16
                };
                (v(x, edge, z) - f.pos) * sign
            } else if self.reserved(col) {
                let edge = if floor { show.stage.rig } else { show.stage.height };
                v(-0.22 * f.pos.x * sign, -(f.pos.y - edge).abs().max(1.), -0.85 * f.pos.z * sign)
            } else if matches!(pose, Pose::Fountain | Pose::WingCross) {
                let edge = if floor { show.stage.rig } else { show.stage.height + 0.25 };
                let x = match pose {
                    Pose::Fountain if floor => col.x * show.stage.width * 0.80,
                    Pose::Fountain => f.pos.x * 0.18,
                    _ if col.x == 0. => 0.,
                    _ => f.pos.x + col.x.signum() * col.span * if col.x.abs()<0.5 {0.51} else {-0.51},
                };
                (v(x, edge, -show.stage.depth * 0.12) - f.pos) * sign
            } else if let Pose::DepthWave(step) = pose {
                let active = (step as usize) % self.rows.max(1);
                let shape = match step % 4 {
                    0 => PositionPreset::VShape,
                    1 => PositionPreset::FanOut,
                    2 => PositionPreset::AFrame,
                    _ => PositionPreset::Cross,
                };
                let mut dir = col.axis(Pose::Aim(shape), self.parallel, soft);
                let z_bias = if col.row == active { 0.44 } else { -0.24 };
                dir.z = z_bias;
                dir
            } else if let Pose::Hourglass(open) = pose {
                // All rays on a wing meet at the same height, even with uneven spacing.
                let edge = if floor { show.stage.rig } else { show.stage.height };
                let throw = (f.pos.y - edge).abs().max(1.);
                let focus_x = if open && col.x != 0. { col.x.signum() * col.span * 0.56 } else { 0. };
                v((focus_x - f.pos.x) * sign, -throw * if soft { 0.76 } else { 0.54 }, 0.)
            } else if let Pose::Spiral(step) = pose {
                // Orbit in the stage plane, with opposite handedness on the two halves.
                let t = step as f32 / 8.;
                let u = col.x.abs();
                let (sin, cos) = (t * std::f32::consts::TAU + (1. - u) * 1.2).sin_cos();
                let radius = (0.80 * f.pos.x.abs()).min(show.stage.depth * 0.45 * u.sqrt()) * (1. - t);
                let y = if floor { show.stage.rig } else { show.stage.height + 0.25 };
                let focus = v(radius * f.pos.x.signum() * cos, y, radius * sin);
                (focus - f.pos) * sign
            } else if self.mix && matches!(pose, Pose::Sweep(_)) {
                // Return the banks toward the stage, including on a downstage truss.
                let mut dir = col.axis(pose, self.parallel, soft);
                dir.z = -f.pos.z * sign * 0.72 / (f.pos.y - show.stage.height).abs().max(1.);
                dir
            } else {
                col.axis(pose, self.parallel, soft)
            };
            if self.mix && !self.parallel && !floor && !extra_halo && axis.y < -0.001 && (wing || !matches!(pose, Pose::Spiral(_))) {
                // Open across the sides. Keep downstage heads pitched back toward the deck.
                let t = (f.pos.y - show.stage.height).max(0.1) / -axis.y;
                let depth = (show.stage.depth * 0.44).max(0.1);
                let near = if axis.x.abs()>0.001 {depth*0.42} else {depth};
                axis.z = ((f.pos.z+axis.z*t).clamp(-depth,near)-f.pos.z)/t;
            }
            let aim = |seed, dir| aim_program(f, pf, seed, f.pos + dir * (16. * sign), false);
            // At vertical, pan is undefined. Align it before the next sweep instead of inheriting home.
            let mut seed = from;
            if !previous.contains_key(&f.id) && axis.x.abs() < 0.0001 {
                let reference = col.axis(Pose::Aim(PositionPreset::VShape), self.parallel, false);
                (seed.pan, seed.tilt) = aim(Program::default(), reference);
            }
            let (pan, tilt) = aim(seed, axis);
            let scale = motion_scale(f, pf, from, Program { pan, tilt, ..from }, seconds);
            // A short tail before a drop cannot show half a focus or a skewed curtain.
            if !extra && !previous.is_empty()
                && scale < 0.99999
                && matches!(pose, Pose::Aim(PositionPreset::Curtain) | Pose::Hourglass(_) | Pose::Sweep(_) | Pose::WingCross)
            {
                return BTreeMap::new();
            }
            let group = if self.reserved(col) { usize::MAX } else { group };
            let common = scales.entry(group).or_insert(1_f32);
            *common = common.min(scale);
            moves.push((group, f.id, from, pan, tilt));
        }
        moves
            .into_iter()
            .map(|(group, id, from, pan, tilt)| {
                let k = scales[&group];
                (id, (from.pan + (pan - from.pan) * k, from.tilt + (tilt - from.tilt) * k))
            })
            .collect()
    }
}

impl Column {
    fn axis(self, pose: Pose, parallel: bool, soft: bool) -> crate::model::V {
        use PositionPreset::*;
        let side = if parallel {
            1.
        } else if self.x == 0. {
            0.
        } else {
            self.x.signum()
        };
        let u = if parallel { 1. } else { self.x.abs() };
        let outer = !parallel && self.index * 2 >= self.count;
        let (slope, depth) = match pose {
            Pose::Prism(open) => {
                let slope = if open { 0.18 } else { -0.24 };
                return v(side * slope * if soft { 0.55 } else { 1. }, -1., if open { 0.72 } else { 1.08 });
            }
            Pose::Aim(Curtain) => (0., 0.),
            Pose::Aim(FanOut) => (1.10 * u, 0.34),
            Pose::Aim(FanIn) => (-0.96 * u, 0.20),
            Pose::Aim(SplitLR) => (0.90, 0.16),
            Pose::Aim(VShape) => (0.46, 0.38),
            Pose::Aim(AFrame) => (-0.42, 0.29),
            Pose::Aim(Cross) => (-0.94, 0.15),
            Pose::Aim(CrissCross) => (
                if parallel {
                    -0.34
                } else if self.index % 2 == 0 {
                    self.crossing
                } else {
                    -self.crossing
                },
                0.24,
            ),
            Pose::Sweep(step) => {
                // Adjacent heads form a parallel bank, then the next bank picks up the sweep.
                let late = (self.index / 3) % 2 == 1;
                let down = step == 2 || (step == 1 && !late) || (step == 3 && late);
                (if down { -1.12 } else { -0.10 }, 1.40)
            }
            Pose::Fans(true) => (-0.48 - 0.84 * u, 0.26),
            Pose::Fans(false) => (0.08 + 0.62 * u, 0.26),
            Pose::Sway(dir) => (0.64 * dir, 0.23),
            Pose::Bank(first) => (if outer == first { -0.62 } else { 0.62 }, 0.20),
            Pose::Ripple(i) => {
                let phase = (if parallel { 0. } else { u * 0.5 } - i as f32 * 0.25) * std::f32::consts::TAU;
                (0.49 * phase.cos(), 0.30)
            }
            Pose::Fold(i) => {
                let step = (i as usize + usize::from(outer)) % 4;
                ([-0.54, 0., 0.54, 0.][step], 0.16)
            }
            Pose::CanCan(phase) => {
                let high = (self.index % 2 == 0) == phase;
                if high { (0.68 * u, 0.36) } else { (-0.42 * u, 0.18) }
            }
            Pose::TiltWave(step) => {
                let bank = (self.index / 3) as i32;
                let a = ((bank - step as i32).rem_euclid(4)) as f32 * 0.25 * std::f32::consts::TAU;
                (0.24 + 0.44 * u, 0.20 + 0.36 * a.sin())
            }
            Pose::SlowArc(dir) => (0.36 * f32::from(dir) * (0.45 + 0.55 * u), 0.18),
            Pose::TiltBump => (0.76 * u, 0.40),
            Pose::FlyoutBase => (0.28 + 0.22 * u, 0.24),
            _ => (0., 0.),
        };
        let slope = if side == 0. {
            0.
        } else if soft {
            slope * 0.66
        } else {
            slope
        };
        let depth = if parallel { 0.035 } else { depth };
        v(side * slope, -1., -depth * slope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::direction;

    #[test]
    fn prism_tempo_integrates_build_and_tracks_local_beats() {
        use SectionKind::*;
        let track = Track { bpm: 120., beats: vec![0., 0.5, 1., 1.25, 1.5], ..Default::default() };
        let section = |start_s, end_s, kind| TrackSection { start_s, end_s, kind, energy: 0.8 };
        let build = section(1., 5., Build);
        let spin = |sec: &TrackSection, prev| HitRate::Auto.rotation(&track, sec, MotionGenre::Edm, prev);
        let intro = spin(&section(0., 1., Intro), None);
        let rise = spin(&build, Some(intro));
        let drop = spin(&section(5., 10., Drop), Some(rise));
        assert_eq!(intro.sample(2.), rise.sample(2.));
        assert_eq!(rise.sample(18.), drop.sample(18.));
        assert_eq!((rise.from, rise.to, rise.span), (1. / 16., 0.25, 16.));
        assert!(rise.sample(10.).1 > rise.from && rise.sample(10.).1 < drop.to);
        assert_eq!(HitRate::Auto.rotation(&track, &build, MotionGenre::Ballad, None).to, drop.to / 2.);
        for (speed, period) in [(HitRate::Fast, 4.), (HitRate::Medium, 8.), (HitRate::Slow, 16.)] {
            let r = speed.rotation(&track, &build, MotionGenre::Edm, None);
            assert_eq!(r.sample(2. + period), (0., 1. / period));
        }
        let mut show = Show::concert();
        show.music = Some(track);
        let f = show.fixtures.iter().find(|f| f.pos.x < 0. && show.profiles[f.profile].channels.iter().any(|c|c=="prismRotation")).unwrap();
        let p = Program { prism: 200, prism_sync: Some(intro), ..Default::default() };
        let eval = |b| crate::model::evaluate(p, 0, 1, b, &show, f);
        let (slow, fast) = (eval(0.), eval(2.));
        assert!(fast.prism_rot.abs_diff(slow.prism_rot * 2) <= 1);
        assert!(eval(0.).prism_rot > eval(0.5).prism_rot);
        let bytes = crate::output::frames(&show, &Looks::from([(f.id, fast)]), 2.);
        let channel = show.profiles[f.profile].channels.iter().position(|c|c=="prismRotation").unwrap();
        assert_eq!(bytes[&f.universe][f.address as usize - 1 + channel], fast.prism_rot);
        let mut paused = fast;
        paused.pause_prism(&show.profiles[f.profile]);
        assert_eq!((paused.prism_rot, paused.prism_angle), (0, fast.prism_angle));
        show.profiles[f.profile].physics.bidirectional_prism = true;
        let mut cw = crate::model::evaluate(p, 0, 1, 2., &show, f);
        assert!(cw.prism_rot < 128);
        cw.pause_prism(&show.profiles[f.profile]);
        assert_eq!(cw.prism_rot, 128);
    }

    #[test]
    fn prism_limits_the_bank_and_respects_fixed_and_missing_optics() {
        let mut show = Show::concert();
        let preset = show.presets.iter().find(|p| p.name == "Prism 8-Facet").unwrap();
        assert!(preset.looks.values().all(|p| p.gobo == 0 && p.prism_rays == Some(8)));
        show.fixtures.reverse();
        let track = Track { bpm: 120., duration: 16., labeled_sections: vec![
            TrackSection { start_s: 0., end_s: 8., kind: SectionKind::Build, energy: 0.65 },
            TrackSection { start_s: 8., end_s: 16., kind: SectionKind::Drop, energy: 1. },
        ], ..Default::default() };
        let mut cfg = AiShowConfig { beam_combo: BeamCombo::Prism, prism_rays: 12, ..Default::default() };
        for mode in 0..3 {
            show.scenes.clear();
            show.cues.clear();
            if mode > 0 {
                for pf in &mut show.profiles {
                    pf.channels.retain(|c| c != if mode==1 { "prismRotation" } else { "prism" });
                    if mode == 2 { pf.prism_on.clear(); }
                }
            }
            orchestrate_auto_show(&mut show, &track, &Default::default(), &mut cfg, &Default::default());
            let lane = show.tracks.iter().position(|name| name == MOTION_TRACK).unwrap();
            let cue = show.cues.iter().find(|c| c.track == lane && c.at == 8.).unwrap();
            let looks = &show.scene(cue.scene).unwrap().looks;
            assert!(looks.values().all(|p|p.gobo == 0 && p.gobo_rot==0));
            let lit: Vec<_> = looks.values().filter(|p|p.dim>0.).collect();
            assert!(!lit.is_empty());
            if mode == 2 {
                assert!(lit.iter().all(|p|p.prism == 0 && p.prism_sync.is_none()));
                continue;
            }
            assert_eq!(lit.len(), 4);
            assert!(lit.iter().all(|p| p.prism>0 && p.prism_rays==Some(12) && p.gobo==0 && p.fx==0));
            assert!(lit.iter().all(|p| if mode==0 { p.prism_sync.is_some() } else {
                p.prism_sync.is_none() && p.prism_angle==Some(0.) && p.prism_rot==0
            }));
        }
        let legacy: Program = serde_json::from_str("{}").unwrap();
        assert!(!serde_json::to_string(&legacy).unwrap().contains("prism_sync"));
    }

    #[test]
    fn mix_listens_for_a_rise_and_releases_on_the_local_grid() {
        let mut music = Track {
            bpm: 120., duration: 30., hits: vec![8.],
            beats: (0..60).map(|i| if i < 16 { i as f32 * 0.5 } else { 8. + (i-16) as f32 * 0.4 }).collect(),
            bands4: vec![[20;4]; 300],
            ..Default::default()
        };
        let mut sec = TrackSection { start_s: 8., end_s: 19., kind: SectionKind::Chorus, energy: 0.85 };
        let end = |music: &Track, sec: &TrackSection| accent_end(music, sec, 0.35, 0.4, false);
        assert_eq!(end(&music,&sec), None);
        music.bands4[80..100].fill([180,140,80,70]);
        assert_eq!(end(&music,&sec), Some(music.beats[20]));
        music.hits.clear();
        assert_eq!(end(&music,&sec), None);
        sec.kind = SectionKind::Drop;
        sec.energy = 1.;
        music.drops.push(8.);
        assert_eq!(end(&music,&sec), Some(music.beats[24]));
        assert_eq!(accent_end(&music,&sec,0.82,0.4,true),None);
        music.waveform = vec![0.;300];
        assert_eq!(end(&music,&sec),None);
    }

    #[test]
    fn mix_keeps_a_single_beam_frame_and_never_overwrites_a_manual_return() {
        use SectionKind::*;
        let song = Track {
            bpm: 120., duration: 32., beats: (0..64).map(|i| i as f32 * 0.5).collect(),
            drops: vec![8.,20.],
            labeled_sections: [(0.,8.,Build,0.55),(8.,16.,Drop,1.),(16.,20.,Breakdown,0.1),(20.,32.,Drop,1.)]
                .into_iter().map(|(start_s,end_s,kind,energy)|TrackSection{start_s,end_s,kind,energy}).collect(),
            ..Default::default()
        };
        let mut cfg = AiShowConfig { motion_genre:MotionGenre::Edm, beam_combo:BeamCombo::Mix, allow_strobe:false,
            allow_blinder:false, ..Default::default() };
        let mut s = Show::concert();
        s.cues.clear();
        s.fixtures.reverse();
        for test in 0..3 {
            if test==2 {
                s.cues.clear();
                for pf in &mut s.profiles { pf.channels.retain(|v|v!="prism"); }
            }
            orchestrate_auto_show(&mut s,&song,&Default::default(),&mut cfg,&Default::default());
            let lane = s.tracks.iter().position(|name| name == MOTION_TRACK).unwrap();
            let mut lit = Vec::new();
            let mut frames = std::collections::BTreeSet::new();
            for c in s.cues.iter().filter(|c|c.track==lane) {
                assert!(frames.insert((c.at*s.fps as f32).round() as i64));
                let Some(sc)=s.scene(c.scene) else {continue;};
                assert!(sc.looks.values().all(|p|p.gobo==0 && p.gobo_rot==0));
                let prisms: Vec<_> = sc.looks.values().filter(|p|p.dim>0. && p.prism>0).collect();
                if !prisms.is_empty() {
                    lit.push(c.at);
                    assert_eq!(prisms.len(),if c.at==8. {2} else {4});
                    assert!(prisms.iter().all(|p|p.prism_sync.is_some() && p.fx==0));
                    assert!(sc.looks.values().any(|p|p.dim>0. && p.prism==0));
                }
                if c.name.ends_with("Single beams") {
                    assert!(sc.looks.values().all(|p| p.prism==0 && p.prism_sync.is_none() && p.prism_rays.is_none()));
                }
            }
            if test==0 {
                assert_eq!(lit,vec![8.]);
                assert!(s.cues.iter().any(|c|c.at==12. && c.name.ends_with("Single beams")));
                s.cues.push(Cue{timed:true,track:lane,at:12.,name:"Manual".into(),..Default::default()});
            } else if test==1 {
                assert_eq!(lit, vec![20.]);
                assert!(s.cues.iter().any(|c|c.name=="Manual" && c.at==12.));
            } else { assert!(lit.is_empty()); }
        }
    }

    #[test]
    fn a_sustained_chorus_opens_one_fan_then_crosses_over_the_deck() {
        let mut show = Show::concert();
        show.cues.clear();
        show.fixtures.reverse();
        let track = Track {
            duration: 32., bpm: 120.,
            beats: (0..64).map(|i|i as f32 * 0.5).collect(),
            hits: (16..60).map(|i|i as f32 * 0.5).collect(),
            labeled_sections: vec![
                TrackSection{start_s:0.,end_s:8.,energy:0.2,kind:SectionKind::Intro},
                TrackSection{start_s:8.,end_s:20.,energy:0.89,kind:SectionKind::Chorus},
                TrackSection{start_s:20.,end_s:32.,energy:0.91,kind:SectionKind::Chorus},
            ], ..Default::default()
        };
        let mut cfg=AiShowConfig { beam_combo:BeamCombo::Mix, motion_genre:MotionGenre::Edm, ..Default::default() };
        orchestrate_auto_show(&mut show,&track,&Default::default(),&mut cfg,&Default::default());
        let lane=show.tracks.iter().position(|l|l==MOTION_TRACK).unwrap();
        let cues:Vec<_>=show.cues.iter().filter(|c|c.track==lane).collect();
        assert_eq!(cues.iter().filter(|c|c.name.ends_with("Fan spread")).count(),1);
        let frame=|at| &show.scene(cues.iter().find(|c|c.at==at).unwrap().scene).unwrap().looks;
        let lit=|at| frame(at).iter().filter_map(|(&id,p)|(p.dim>0.).then_some(id)).collect::<std::collections::BTreeSet<_>>();
        assert!(lit(8.).is_subset(&lit(8.5)) && lit(8.5).len()<lit(9.).len());
        assert!(lit(10.).is_disjoint(&lit(11.)) && lit(10.).union(&lit(11.)).count()==lit(9.).len());
        let mut wing_lit = 0;
        let mut floor_lit = 0;
        let mut widest = 0.0_f32;
        for (&id,p) in frame(9.).iter().filter(|(_,p)|p.dim>0.) {
            let f=show.fixture(id).unwrap();
            for t in [8.,8.5,10.,11.,11.5] {
                let q=frame(t)[&id];
                assert_eq!((p.pan,p.tilt,p.rgb),(q.pan,q.tilt,q.rgb));
            }
            let fan_ray=direction(f,*p);
            if PositionPreset::is_floor_mounted(f, &show.stage) {
                floor_lit += 1;
                assert!(fan_ray.y > 0.3);
                assert_eq!(frame(12.)[&id].dim, 0.);
                continue;
            }
            let fan_hit=f.pos+fan_ray*((show.stage.height-f.pos.y)/fan_ray.y);
            assert!(fan_hit.x*f.pos.x>0. && fan_hit.x.abs()>f.pos.x.abs());
            widest=widest.max(fan_hit.x.abs());
            if f.pos.x.abs()>show.stage.width*0.48 {
                wing_lit += 1;
                assert_eq!(frame(12.)[&id].dim, 0.);
                continue;
            }
            let ray=direction(f,frame(12.)[&id]);
            let target=f.pos+ray*((show.stage.height+0.25-f.pos.y)/ray.y);
            assert!(target.x*f.pos.x>0. && target.z.abs()<show.stage.depth/2.);
            assert!((target.x.abs()>14.) != (f.pos.x.abs()>14.));
        }
        assert!(wing_lit >= 4 && widest > show.stage.width);
        let _ = floor_lit;
    }

    #[test]
    fn manual_curtain_is_vertical_on_every_mount() {
        let s = Show::concert();
        let topo = RigTopology::build(&s, 0);
        let mut count = 0;
        for (i, n) in topo.nodes.iter().enumerate().filter(|(_, n)| n.caps.has_pan_tilt) {
            let f = &s.fixtures[n.fixture_idx];
            let (pan, tilt) = topo.aim_node(&s, i, PositionPreset::Curtain, 1.5, 0.9);
            let d = direction(f, Program { pan, tilt, ..f.home });
            assert!(d.x.abs() + d.z.abs() < 0.0001, "{}: {d:?}", f.name);
            assert_eq!(d.y > 0., PositionPreset::is_floor_mounted(f, &s.stage));
            count += 1;
        }
        assert!(count >= 216);
    }

    #[test]
    fn reversed_patch_and_calibrated_axes_keep_the_shape_between_cues() {
        let mut s = Show::demo();
        s.fixtures.retain(|f| s.profiles[f.profile].kind == "Beam");
        assert_eq!(s.fixtures.len(), 4);
        for (j, f) in s.fixtures.iter_mut().enumerate() {
            f.invert_pan = j % 2 == 0;
            f.swap_pan_tilt = j % 2 != 0;
            f.pan_offset = j as f32 * 6. - 8.;
            f.tilt_offset = j as f32 - 1.;
            if j == 1 || j == 2 {
                f.pos.y = s.stage.height + 0.1;
                f.rot.x = 180.;
            }
            if j == 2 || j == 3 {
                f.rot.y = 180.;
            }
        }
        s.fixtures.swap(0, 2);
        let t = RigTopology::build(&s, 0);
        let ids: Vec<_> = (0..t.nodes.len()).rev().collect();
        let mut ordered: Vec<_> = s.fixtures.iter().collect();
        ordered.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
        for parallel in [false, true] {
            let g = Formation::new(&s, &t, &ids, parallel);
            let mut old = Looks::new();
            for pose in [
                Pose::Aim(PositionPreset::Curtain),
                Pose::Aim(PositionPreset::VShape),
                Pose::Ripple(1),
                Pose::Fold(2),
                Pose::Aim(PositionPreset::Cross),
                Pose::Bank(true),
            ] {
                let angles = g.positions(&s, &t, &ids, &old, pose, 3., false);
                let next: Looks = angles
                    .iter()
                    .map(|(&id, &(pan, tilt))| (id, Program { pan, tilt, ..Default::default() }))
                    .collect();
                if !old.is_empty() {
                    for t in [0.25, 0.5, 0.75, 1.] {
                        let line = |f: &Fixture| {
                            let p = old[&f.id].blend_split_beam(next[&f.id], t, t, t, t, t);
                            let d = direction(f, p);
                            d * if PositionPreset::is_floor_mounted(f, &s.stage) { -1. } else { 1. }
                        };
                        for (a, b) in ordered.iter().zip(ordered.iter().rev()) {
                            let d = line(a);
                            let expected = if parallel { line(ordered[0]) } else { v(-d.x, d.y, d.z) };
                            assert!(
                                (line(b) - expected).len() < 0.001,
                                "parallel={parallel} {} t={t} {} {:?} {:?}",
                                pose.name(!parallel),
                                b.name,
                                line(b),
                                expected
                            );
                        }
                    }
                }
                old = next;
            }
        }
    }

    #[test]
    fn chase_moves_from_both_edges_inward_without_changing_aim_or_colour() {
        let s = Show::concert();
        let t = RigTopology::build(&s, 0);
        let ids: Vec<_> =
            (0..t.nodes.len()).filter(|&i| t.nodes[i].role == FixtureRole::Beam).rev().collect();
        let g = Formation::new(&s, &t, &ids, false);
        let mut active = 0;
        for &i in &ids {
            let col = g.columns[i];
            if col.row != 0 {
                continue;
            }
            let f = &s.fixtures[t.nodes[i].fixture_idx];
            let mut p = Program { dim: 1., ..f.home };
            BeamCombo::Chase.chase(&mut p, col, SectionKind::Drop, MotionGenre::Edm, HitRate::Auto);
            let eval = |beat| crate::model::evaluate(p, i, ids.len(), beat, &s, f);
            let at = 4. * (col.count - 1 - col.index) as f32 / col.count as f32;
            let on = eval(at);
            assert!(on.dim > 0.99 && eval(at + 2.).dim < 0.1);
            assert_eq!((on.rgb, on.pan, on.tilt), (p.rgb, p.pan, p.tilt));
            active += 1;
        }
        assert_eq!(active, 24);
        assert_eq!(BeamCombo::Mix.section(SectionKind::Drop, true, 1), BeamCombo::Chase);
    }

    #[test]
    fn banks_are_parallel_and_each_hourglass_hits_one_moving_focus() {
        let s = Show::concert();
        let t = RigTopology::build(&s, 0);
        let ids: Vec<_> =
            (0..t.nodes.len()).rev().filter(|&i| t.nodes[i].role == FixtureRole::Beam).collect();
        let g = Formation::new(&s, &t, &ids, false);
        let mut old = Looks::new();
        for pose in [Pose::Sweep(1), Pose::Sweep(2), Pose::Hourglass(true), Pose::Hourglass(false)] {
            let angles = g.positions(&s, &t, &ids, &old, pose, 2.5, false);
            let mut banks = BTreeMap::new();
            for &i in &ids {
                let col = g.columns[i];
                if col.row != 0 {
                    continue;
                }
                let f = &s.fixtures[t.nodes[i].fixture_idx];
                let (pan, tilt) = angles[&f.id];
                let p = Program { pan, tilt, ..f.home };
                let ray = direction(f, p);
                if let Pose::Hourglass(open) = pose {
                    let y = (f.pos.y - s.stage.height) * 0.54;
                    let hit = f.pos + ray * (-y / ray.y);
                    let x = if open { col.span * 0.56 * f.pos.x.signum() } else { 0. };
                    assert!((hit.x - x).abs() < 0.001 && (hit.z - f.pos.z).abs() < 0.001);
                } else {
                    let key = (f.pos.x > 0., col.index / 3);
                    assert!((ray - *banks.entry(key).or_insert(ray)).len() < 0.0001);
                }
                old.insert(f.id, p);
            }
            if let Pose::Sweep(phase) = pose {
                let distance = (banks[&(true, 0)] - banks[&(true, 1)]).len();
                assert!(if phase == 1 { distance > 0.5 } else { distance < 0.001 });
            }
        }
        assert_eq!(old.len(), 24);
        assert!(g.positions(&s, &t, &ids, &old, Pose::Aim(PositionPreset::Curtain), 0.16, false).is_empty());
    }

    #[test]
    fn opening_chorus_aligns_in_the_dark_and_switches_wheels_before_the_next_drop() {
        let mut s = Show::concert();
        s.cues.clear();
        let track = Track {
            bpm: 128.,
            duration: 36.,
            labeled_sections: [
                SectionKind::Chorus,
                SectionKind::Drop,
                SectionKind::Chorus,
                SectionKind::Drop,
            ]
            .into_iter()
            .enumerate()
            .map(|(i, kind)| TrackSection {
                start_s: i as f32 * 9.,
                end_s: (i + 1) as f32 * 9.,
                kind,
                energy: 1.,
            })
            .collect(),
            ..Default::default()
        };
        let mut cfg =
            AiShowConfig { beam_combo: BeamCombo::Mix, motion_genre: MotionGenre::Edm, ..Default::default() };
        orchestrate_auto_show(&mut s, &track, &Default::default(), &mut cfg, &Default::default());
        let lane = s.tracks.iter().position(|name| name == MOTION_TRACK).unwrap();
        let cues: Vec<_> = s.cues.iter().filter(|c| c.track == lane).collect();
        let opening = cues.iter().find(|c| c.at == 0.).unwrap();
        assert!(opening.name.ends_with("Align"));
        assert!(s.scene(opening.scene).unwrap().looks.values().all(|p| p.dim == 0.));
        let cut = cues.iter().find(|c| c.name.ends_with("Cut") && c.at > 18.).unwrap();
        let prep = cues.iter().find(|c| c.name.ends_with("Prepare") && c.at > 18. && c.at < cut.at).unwrap();
        let before = &s.scene(prep.scene).unwrap().looks;
        let mut largest = 0;
        for (&id, p) in &s.scene(cut.scene).unwrap().looks {
            let pf = &s.profiles[s.fixture(id).unwrap().profile];
            if !pf.wheel_only() {
                continue;
            }
            let slots = pf.nearest_wheel(p.rgb).abs_diff(pf.nearest_wheel(before[&id].rgb));
            largest = largest.max(slots);
            assert!(27. - cut.at >= slots as f32 * pf.physics.wheel_ms * 0.001);
        }
        assert!(largest >= 10);
    }

    #[test]
    fn hit_speed_changes_the_paired_dimmer_only() {
        let mut p = Program { dim: 1., pan: 45., tilt: 12., ..Default::default() };
        let col = Column { index: 2, count: 6, ..Default::default() };
        for (rate, beats) in [(HitRate::Fast, 2.), (HitRate::Medium, 4.), (HitRate::Slow, 8.)] {
            BeamCombo::Sweep.chase(&mut p, col, SectionKind::Chorus, MotionGenre::Edm, rate);
            assert_eq!((p.fx, p.beats, p.pan, p.tilt, p.strobe), (8, beats, 45., 12., 0.));
        }
    }

    #[test]
    fn spiral_mirrors_a_shrinking_turn_on_the_actual_deck() {
        let mut s = Show::concert();
        s.cues.clear();
        let track = Track {
            duration: 14.,
            bpm: 120.,
            beats: (0..28).map(|i| i as f32 * 0.5).collect(),
            labeled_sections: vec![TrackSection {
                start_s: 0.,
                end_s: 14.,
                kind: SectionKind::Verse,
                energy: 0.6,
            }],
            ..Default::default()
        };
        let mut cfg =
            AiShowConfig { motion_genre: MotionGenre::Edm, beam_combo: BeamCombo::Mix, ..Default::default() };
        orchestrate_auto_show(&mut s, &track, &Default::default(), &mut cfg, &Default::default());
        let lane = s.tracks.iter().position(|t| t == MOTION_TRACK).unwrap();
        let mut rows: Vec<_> = s.cues.iter().filter(|c| c.track == lane).collect();
        rows.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut last = None::<crate::model::V>;
        for (step, c) in rows.iter().take(9).enumerate() {
            let sc = s.scene(c.scene).unwrap();
            let focus = |id| {
                let f = s.fixture(id).unwrap();
                let p = sc.looks[&id];
                assert!(p.dim > 0. && p.fx == 8 && p.strobe == 0.);
                let ray = direction(f, p);
                f.pos + ray * ((s.stage.height + 0.25 - f.pos.y) / ray.y)
            };
            let mut pt = focus(23);
            assert!((focus(2) - v(-pt.x, pt.y, pt.z)).len() < 0.001);
            pt.y = 0.;
            if let Some(prev) = last {
                assert!(pt.len() < prev.len());
                if step < 8 {
                    assert!(prev.x * pt.z - prev.z * pt.x > 0.);
                }
            }
            last = Some(pt);
        }
        assert!(last.unwrap().len() < 0.001 && rows[8].name.ends_with("Center focus"));
    }

    #[test]
    fn missing_sibling_stays_out_of_the_mirrored_chase_and_last_hit() {
        let mut s = Show::demo();
        s.fixtures.retain(|f| s.profiles[f.profile].kind == "Beam");
        s.fixtures.remove(0);
        s.cues.clear();
        let lonely = s.fixtures.last().unwrap().id;
        let t = Track {
            bpm: 120.,
            duration: 12.,
            ending: Some(crate::music::MusicEnd { at: 12., fade_s: 0. }),
            labeled_sections: vec![
                TrackSection { start_s: 0., end_s: 4., kind: SectionKind::Intro, energy: 0.2 },
                TrackSection { start_s: 4., end_s: 12., kind: SectionKind::Drop, energy: 1. },
            ],
            ..Default::default()
        };
        let mut cfg =
            AiShowConfig { motion_genre: MotionGenre::Rock, allow_strobe: false, ..Default::default() };
        orchestrate_auto_show(&mut s, &t, &ShowDirective::default(), &mut cfg, &Default::default());
        assert!(s.cues.iter().any(|c| c.at == 0. && c.name.contains("Align")));
        let mut hit = false;
        for cue in &s.cues {
            let Some(scene) = s.scene(cue.scene) else {
                continue;
            };
            for looks in std::iter::once(&scene.looks).chain(scene.chase.steps.iter().map(|step| &step.looks))
            {
                assert_eq!(looks[&lonely].dim, 0.);
                if cue.name.contains("Last hit") {
                    assert_eq!(looks.values().filter(|p| p.dim > 0.).count(), 2);
                    hit = true;
                }
            }
        }
        assert!(hit);
    }

    #[test]
    fn flyout_moves_upward_while_lit_and_returns_in_black_symmetrically() {
        let s = Show::concert();
        let left = s.fixtures.iter().find(|f| f.name == "Beam Front 01").unwrap();
        let right = s.fixtures.iter().find(|f| f.name == "Beam Front 24").unwrap();
        let fly = crate::model::FlyoutFx { beats: 4., tilt_deg: 46., phase: 0.25, duty: 0.56 };
        let pl = Program { dim: 1., pan: -30., tilt: 16., flyout: Some(fly), ..left.home };
        let pr = Program { dim: 1., pan: 30., tilt: 16., flyout: Some(fly), ..right.home };
        // Mid upward sweep (f = 0.25 < 0.56): lit and tilted higher than base
        let el = crate::model::evaluate(pl, 0, 2, 2.0, &s, left);
        let er = crate::model::evaluate(pr, 1, 2, 2.0, &s, right);
        assert!(el.dim > 0.95 && (el.dim - er.dim).abs() < 0.001);
        assert!(el.tilt > pl.tilt + 10. && (el.tilt - er.tilt).abs() < 0.001);
        let dl = direction(left, el);
        let dr = direction(right, er);
        assert!((v(-dl.x, dl.y, dl.z) - dr).len() < 0.001);
        // Return stroke (f = 0.75 >= 0.56): Move-in-Black (dim == 0)
        let dark_l = crate::model::evaluate(pl, 0, 2, 4.0, &s, left);
        let dark_r = crate::model::evaluate(pr, 1, 2, 4.0, &s, right);
        assert_eq!(dark_l.dim, 0.);
        assert_eq!(dark_r.dim, 0.);
    }

    #[test]
    fn fan_width_scales_spread_and_prism_mode_controls_accents() {
        let track = Track {
            duration: 24.,
            bpm: 128.,
            beats: (0..52).map(|i| i as f32 * 60. / 128.).collect(),
            drops: vec![8.],
            hits: (0..52).map(|i| i as f32 * 60. / 128.).collect(),
            waveform: vec![0.6; 400],
            labeled_sections: vec![
                TrackSection { start_s: 0., end_s: 8., energy: 0.35, kind: SectionKind::Build },
                TrackSection { start_s: 8., end_s: 24., energy: 0.95, kind: SectionKind::Drop },
            ],
            ..Default::default()
        };
        let mut spreads = Vec::new();
        for width in [FanWidth::Compact, FanWidth::Wide, FanWidth::Arena] {
            let mut s = Show::concert();
            s.cues.clear();
            let mut cfg = AiShowConfig {
                beam_combo: BeamCombo::Mix,
                motion_genre: MotionGenre::Edm,
                fan_width: width,
                prism_mode: PrismMode::Off,
                use_floor_halo: false,
                ..Default::default()
            };
            orchestrate_auto_show(&mut s, &track, &Default::default(), &mut cfg, &Default::default());
            let lane = s.tracks.iter().position(|t| t == MOTION_TRACK).unwrap();
            // PrismMode::Off must produce zero prism cues and zero gobo
            for cue in s.cues.iter().filter(|c| c.track == lane) {
                for p in s.scene(cue.scene).unwrap().looks.values() {
                    assert_eq!(p.prism, 0);
                    assert_eq!(p.gobo_rot, 0);
                }
            }
            let topo = RigTopology::build(&s, 0);
            let ids: Vec<_> = (0..topo.nodes.len()).filter(|&i| topo.nodes[i].role == FixtureRole::Beam).collect();
            let mut g = Formation::new(&s, &topo, &ids, false);
            g.arrange_mix(None, width, false);
            let angles = g.positions(&s, &topo, &ids, &Looks::new(), Pose::Fans(false), 3., false);
            let max_x = ids
                .iter()
                .filter_map(|&i| {
                    let col = g.columns[i];
                    if col.layer != RigLayer::Main && (width == FanWidth::Compact || col.layer != RigLayer::Wing) {
                        return None;
                    }
                    let f = &s.fixtures[topo.nodes[i].fixture_idx];
                    let (pan, tilt) = angles.get(&f.id).copied()?;
                    let ray = direction(f, Program { pan, tilt, ..f.home });
                    let hit = f.pos + ray * ((s.stage.height - f.pos.y) / ray.y);
                    Some(hit.x.abs())
                })
                .fold(0.0_f32, f32::max);
            spreads.push(max_x);
        }
        assert!(spreads[0] < spreads[1] && spreads[1] < spreads[2], "spreads = {spreads:?}");
    }

    #[test]
    fn new_timecode_poses_preserve_mirror_symmetry() {
        let s = Show::concert();
        let topo = RigTopology::build(&s, 0);
        let ids: Vec<_> = (0..topo.nodes.len()).filter(|&i| topo.nodes[i].role == FixtureRole::Beam).collect();
        let mut g = Formation::new(&s, &topo, &ids, false);
        g.arrange_mix(None, FanWidth::Arena, true);
        let poses = [
            Pose::CanCan(true),
            Pose::CanCan(false),
            Pose::TiltWave(0),
            Pose::TiltWave(2),
            Pose::SkyCrown,
            Pose::SlowArc(-1),
            Pose::SlowArc(1),
            Pose::TiltBump,
            Pose::FlyoutBase,
            Pose::DepthWave(1),
        ];
        for pose in poses {
            let angles = g.positions(&s, &topo, &ids, &Looks::new(), pose, 3., false);
            for &i in &ids {
                let f = &s.fixtures[topo.nodes[i].fixture_idx];
                if f.pos.x <= 0.01 {
                    continue;
                }
                let Some(&(pan, tilt)) = angles.get(&f.id) else { continue };
                let mate = s
                    .fixtures
                    .iter()
                    .find(|m| (m.pos - v(-f.pos.x, f.pos.y, f.pos.z)).len() < 0.02)
                    .unwrap();
                let &(mpan, mtilt) = angles.get(&mate.id).unwrap();
                let d1 = direction(f, Program { pan, tilt, ..f.home });
                let d2 = direction(mate, Program { pan: mpan, tilt: mtilt, ..mate.home });
                assert!(
                    (v(-d1.x, d1.y, d1.z) - d2).len() < 0.002,
                    "{} mismatch on {}",
                    pose.name(true),
                    f.name
                );
            }
        }
    }

    #[test]
    fn different_songs_and_seeds_produce_distinct_choreography_and_palettes() {
        let make_track = |name: &str| Track {
            path: name.into(),
            duration: 48.,
            bpm: 128.,
            beats: (0..104).map(|i| i as f32 * 60. / 128.).collect(),
            drops: vec![15., 36.],
            hits: (0..104).map(|i| i as f32 * 60. / 128.).collect(),
            waveform: vec![0.7; 400],
            bands4: vec![[180, 140, 100, 80]; 200],
            labeled_sections: vec![
                TrackSection { start_s: 0., end_s: 7.5, kind: SectionKind::Intro, energy: 0.28 },
                TrackSection { start_s: 7.5, end_s: 15., kind: SectionKind::Build, energy: 0.62 },
                TrackSection { start_s: 15., end_s: 26., kind: SectionKind::Drop, energy: 0.96 },
                TrackSection { start_s: 26., end_s: 36., kind: SectionKind::Chorus, energy: 0.92 },
                TrackSection { start_s: 36., end_s: 48., kind: SectionKind::Drop, energy: 0.98 },
            ],
            ..Default::default()
        };
        let run = |track: &Track, seed: u64| -> (Vec<String>, Vec<Vec<(u32, [u8; 3])>>) {
            let mut s = Show::concert();
            s.cues.clear();
            let mut cfg = AiShowConfig {
                beam_combo: BeamCombo::Mix,
                motion_genre: MotionGenre::Edm,
                allow_strobe: false,
                seed,
                ..Default::default()
            };
            orchestrate_auto_show(&mut s, track, &Default::default(), &mut cfg, &Default::default());
            let lane = s.tracks.iter().position(|t| t == MOTION_TRACK).unwrap();
            let mut names = Vec::new();
            let mut rgbs = Vec::new();
            for c in s.cues.iter().filter(|c| c.track == lane) {
                names.push(c.name.clone());
                let sc = s.scene(c.scene).unwrap();
                for (&id, _p) in &sc.looks {
                    let f = s.fixture(id).unwrap();
                    assert!(!s.is_pyro(f) && !s.profiles[f.profile].is_effect() && !s.profiles[f.profile].unverified);
                }
                rgbs.push(
                    sc.looks
                        .iter()
                        .filter(|(_, p)| p.dim > 0.01)
                        .map(|(&id, p)| (id, p.rgb))
                        .collect::<Vec<_>>(),
                );
            }
            (names, rgbs)
        };
        let a1 = run(&make_track("song_alpha.mp3"), 1);
        let b1 = run(&make_track("song_beta.mp3"), 1);
        let a2 = run(&make_track("song_alpha.mp3"), 2);
        assert_ne!(a1.0, b1.0, "different songs should choose distinct pose sequences");
        assert_ne!(a1.1, b1.1, "different songs should choose distinct palettes");
        assert_ne!(a1.0, a2.0, "incrementing seed should vary pose sequences");
        assert_ne!(a1.1, a2.1, "incrementing seed should vary palettes");
    }

    #[test]
    fn long_chorus_splits_into_chapters_without_repeating_four_pose_loop_and_restores_depth_wave_dims() {
        let mut s = Show::concert();
        s.cues.clear();
        let beat: f32 = 60. / 128.;
        let n_beats = (96. / beat).ceil() as usize;
        let track = Track {
            path: "long_festival_chorus.mp3".into(),
            duration: 96.,
            bpm: 128.,
            beats: (0..=n_beats).map(|i| i as f32 * beat).collect(),
            hits: (0..=n_beats).map(|i| i as f32 * beat).collect(),
            waveform: vec![0.8; 600],
            bands4: vec![[170, 150, 120, 90]; 300],
            labeled_sections: vec![
                TrackSection { start_s: 0., end_s: 6., kind: SectionKind::Intro, energy: 0.25 },
                TrackSection { start_s: 6., end_s: 96., kind: SectionKind::Chorus, energy: 0.92 },
            ],
            ..Default::default()
        };
        let mut cfg = AiShowConfig {
            beam_combo: BeamCombo::Mix,
            motion_genre: MotionGenre::Edm,
            allow_strobe: false,
            seed: 1,
            ..Default::default()
        };
        orchestrate_auto_show(&mut s, &track, &Default::default(), &mut cfg, &Default::default());
        let lane = s.tracks.iter().position(|t| t == MOTION_TRACK).unwrap();
        let cues: Vec<_> = s.cues.iter().filter(|c| c.track == lane).collect();
        let chorus_entries = cues.iter().filter(|c| c.name.contains("Chorus ")).count();
        assert!(chorus_entries >= 2, "90s Chorus should split into chapters, got {chorus_entries}");
        let fan_spreads = cues.iter().filter(|c| c.name.ends_with("Fan spread")).count();
        assert!(fan_spreads <= 1, "Fan spread should fire at most once per chorus run, got {fan_spreads}");

        let mut distinct_poses = std::collections::BTreeSet::new();
        let mut lit_z_rows = std::collections::BTreeSet::new();
        let mut saw_depth_wave = false;
        let mut restored_after_depth_wave = false;
        let mut just_left_depth_wave = false;

        for c in cues.iter().filter(|c| c.at >= 6. && c.at < 96.) {
            let short = c.name.split(" · ").last().unwrap_or(&c.name);
            if !matches!(short, "Prepare" | "Cut" | "Align") {
                distinct_poses.insert(short.to_string());
            }
            let sc = s.scene(c.scene).unwrap();
            let mut row_dims: BTreeMap<i32, usize> = BTreeMap::new();
            for (&id, p) in &sc.looks {
                let f = s.fixture(id).unwrap();
                if p.dim > 0.01 && f.pos.y >= 18.0 && f.pos.x.abs() <= 28.0 {
                    let rz = (f.pos.z * 10.).round() as i32;
                    lit_z_rows.insert(rz);
                    *row_dims.entry(rz).or_default() += 1;
                }
            }
            if short == "Depth wave" {
                saw_depth_wave = true;
                just_left_depth_wave = true;
            } else if just_left_depth_wave && !matches!(short, "Prepare" | "Cut") && !short.starts_with("Chorus ") {
                // Non-DepthWave poses should restore baseline row count (<= 2 overhead Main rows lit, not all 4 at 0.32).
                assert!(row_dims.len() <= 2, "DepthWave leaked into {short}: rows={row_dims:?}");
                restored_after_depth_wave = true;
                just_left_depth_wave = false;
            }
        }
        assert!(distinct_poses.len() >= 6, "expected >= 6 distinct poses, got {distinct_poses:?}");
        assert!(lit_z_rows.len() >= 2, "expected >= 2 overhead Main trusses lit, got {lit_z_rows:?}");
        assert!(saw_depth_wave, "expected Depth wave in long Chorus choreography: {distinct_poses:?}");
        assert!(restored_after_depth_wave, "expected clean dim restoration after Depth wave");
    }
}
