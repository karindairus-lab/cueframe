//! Compile musical phrases to ordinary editable position cues.
use super::*;
use crate::model::{aim_program, v};
use crate::rig_topology::MountKind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotionGenre {
    #[default]
    Auto,
    Edm,
    Pop,
    HipHop,
    Rock,
    Techno,
    Ballad,
    Still,
}

pub(super) fn grid_time(track: &Track, at: f32, beat_s: f32, offset: usize) -> f32 {
    let i = (track.beat_at(at).round() as isize).saturating_add(offset as isize);
    let beats = &track.beats;
    let n = beats.len();
    if n < 2 || i < 0 {
        at + offset as f32 * beat_s
    } else if let Some(&time) = beats.get(i as usize) {
        time
    } else {
        // Continue a truncated grid at its final tempo, even after a tempo change.
        let last = beats[n - 1];
        last + (i as usize - (n - 1)) as f32 * (last - beats[n - 2]).clamp(0.25, 1.5)
    }
}

impl MotionGenre {
    pub const ALL: [Self; 8] =
        [Self::Auto, Self::Edm, Self::Pop, Self::HipHop, Self::Rock, Self::Techno, Self::Ballad, Self::Still];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Edm => "EDM",
            Self::Pop => "Pop / Dance",
            Self::HipHop => "Hip-Hop / R&B",
            Self::Rock => "Rock",
            Self::Techno => "Techno / House",
            Self::Ballad => "Ballad",
            Self::Still => "Static",
        }
    }

    pub(super) fn from_words(norm: &str) -> Self {
        use MotionGenre::*;
        for word in norm.split(|c: char| !c.is_ascii_alphanumeric()) {
            match word {
                "edm" | "dubstep" | "hardstyle" => return Edm,
                "hiphop" | "rap" | "trap" | "rnb" => return HipHop,
                "pop" | "kpop" | "vpop" | "dance" | "disco" | "funk" | "latin" => return Pop,
                "ballad" | "acoustic" | "gala" | "moody" => return Ballad,
                "rock" | "metal" | "punk" | "dnb" => return Rock,
                "house" | "techno" | "vinahouse" | "cyberpunk" => return Techno,
                _ => {}
            }
        }
        if contains_any(norm, &["hip hop", "hip-hop", "r&b"]) {
            HipHop
        } else {
            Auto
        }
    }

    pub fn resolve(self, brief: &ShowDirective, song: Option<&Track>) -> Self {
        use MotionGenre::*;
        if self != Auto {
            return self;
        }
        if brief.movement_style == MovementStyle::Static {
            return Still;
        }
        if brief.motion_genre != Auto {
            return brief.motion_genre;
        }
        if brief.movement_style == MovementStyle::SlowSweep {
            return Ballad;
        }
        let Some(t) = song else { return Auto };
        // A choreography suggestion, never a tempo correction or a change to the song.
        let mut bands = [0u64; 4];
        for frame in t.bands4.iter().step_by((t.bands4.len() / 256).max(1)) {
            for (sum, &value) in bands.iter_mut().zip(frame) {
                *sum += u64::from(value);
            }
        }
        let [sub, low, mid, high] = bands;
        let bass_heavy = sub + low > 2 * (mid + high) && sub > mid;
        let drop = !t.drops.is_empty() || t.labeled_sections.iter().any(|s| s.kind == SectionKind::Drop);
        match t.bpm {
            bpm if bpm < 108. && bass_heavy => HipHop,
            bpm if bpm < 88. => Ballad,
            bpm if bpm >= 150. && !drop => Rock,
            bpm if bpm >= 116. && drop => Edm,
            bpm if bpm >= 116. && bass_heavy => Techno,
            _ => Pop,
        }
    }

    pub(super) fn opening(self, kind: SectionKind, focus: AimFocus) -> PositionPreset {
        use MotionGenre::*;
        use PositionPreset::*;
        use SectionKind::*;
        if focus != AimFocus::Auto {
            return preset_for_section(kind, focus);
        }
        match (self, kind) {
            (Ballad, Verse | Bridge) => FanIn,
            (Ballad, Drop | Chorus) => VShape,
            (Rock, Verse | Bridge) => SplitLR,
            (Rock, Drop | Chorus) => Cross,
            (Techno, Verse | Bridge | Build) => Curtain,
            (Techno, Drop | Chorus) => CrissCross,
            (HipHop, Verse | Bridge) => AFrame,
            (HipHop, Drop | Chorus) => SplitLR,
            (Pop, Drop | Chorus) => VShape,
            _ => preset_for_section(kind, focus),
        }
    }

    pub(super) fn turns<'a>(
        self,
        track: &'a Track,
        sec: &TrackSection,
        beat_s: f32,
        until: f32,
        combo: BeamCombo,
        settled: f32,
        auto_mix: bool,
    ) -> impl Iterator<Item = (f32, f32, Pose)> + 'a {
        self.turns_varied(track, sec, beat_s, until, combo, settled, auto_mix, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn turns_varied<'a>(
        self,
        track: &'a Track,
        sec: &TrackSection,
        beat_s: f32,
        until: f32,
        combo: BeamCombo,
        settled: f32,
        auto_mix: bool,
        variation: usize,
    ) -> impl Iterator<Item = (f32, f32, Pose)> + 'a {
        let (mut stride, sequence) = self.phrase(sec.kind);
        if combo == BeamCombo::Prism { stride = 8; }
        if combo == BeamCombo::Fans && matches!(self, Self::Edm | Self::Techno) {
            stride = if beat_s >= 0.42 { 2 } else { 4 };
        }
        if auto_mix {
            // Give the audience a full phrase to read each shape before it changes.
            stride = if self == Self::Ballad || sec.energy < 0.55 || (self == Self::HipHop && beat_s < 0.43) { 16 } else { 8 };
        }
        let at = sec.start_s;
        let on_grid = move |offset| grid_time(track, at, beat_s, offset);
        // Use the actual beat grid for the orbit, then resume the genre phrase on a downbeat.
        let mut spiral = Vec::new();
        let mut resume = settled;
        if combo == BeamCombo::Spiral {
            let first = (1..=64).find(|&i| on_grid(i) + 0.0001 >= settled).unwrap_or(64);
            let last = (first..=first + 16)
                .take_while(|&i| on_grid(i) <= until - beat_s * 0.9)
                .last()
                .unwrap_or(first);
            let span = on_grid(last) - on_grid(first);
            if span >= 2.4 {
                let count = if span >= 4. { 8 } else { 4 };
                for i in 0..=count {
                    let beat = first as f32 + (last - first) as f32 * i as f32 / count as f32;
                    let b = beat as usize;
                    let end = on_grid(b) + beat.fract() * (on_grid(b + 1) - on_grid(b));
                    if i > 0 {
                        spiral.push((resume, end - resume, Pose::Spiral((8 * i / count) as u8)));
                    }
                    resume = end;
                }
            }
        }
        let held = auto_mix && stride>0 && on_grid(stride)<settled;
        let seq_len = sequence.len().max(1);
        let phrase = sequence
            .iter()
            .copied()
            .cycle()
            .skip(variation % seq_len)
            .take(8192)
            .enumerate()
            .map(move |(index, pose)| {
                let phase = index.saturating_sub(usize::from(held));
                let choose = |variants: &[&[Pose]], phase: usize, var: usize| -> Pose {
                    let len = variants[0].len();
                    let bank = (var + phase / len) % variants.len();
                    variants[bank][phase % variants[bank].len()]
                };
                const SWEEP_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::WingCross,
                        Pose::TiltWave(0),
                        Pose::TiltWave(1),
                        Pose::SkyCrown,
                        Pose::Fans(false),
                        Pose::CanCan(true),
                        Pose::CanCan(false),
                        Pose::DepthWave(0),
                        Pose::FlyoutBase,
                        Pose::Sweep(1),
                    ],
                    &[
                        Pose::Sweep(1),
                        Pose::Sweep(2),
                        Pose::DepthWave(1),
                        Pose::DepthWave(2),
                        Pose::CanCan(true),
                        Pose::CanCan(false),
                        Pose::SkyCrown,
                        Pose::TiltBump,
                        Pose::Fans(true),
                        Pose::WingCross,
                    ],
                    &[
                        Pose::TiltWave(0),
                        Pose::TiltWave(2),
                        Pose::FlyoutBase,
                        Pose::Fans(false),
                        Pose::WingCross,
                        Pose::DepthWave(0),
                        Pose::DepthWave(3),
                        Pose::TiltBump,
                        Pose::SkyCrown,
                        Pose::CanCan(true),
                    ],
                ];
                const HOURGLASS_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::Hourglass(false),
                        Pose::Hourglass(true),
                        Pose::FlyoutBase,
                        Pose::SkyCrown,
                        Pose::DepthWave(0),
                        Pose::CanCan(true),
                        Pose::WingCross,
                        Pose::TiltWave(1),
                    ],
                    &[
                        Pose::Hourglass(true),
                        Pose::TiltBump,
                        Pose::Hourglass(false),
                        Pose::TiltWave(0),
                        Pose::TiltWave(2),
                        Pose::FlyoutBase,
                        Pose::Fans(false),
                        Pose::SkyCrown,
                    ],
                    &[
                        Pose::Hourglass(false),
                        Pose::DepthWave(1),
                        Pose::DepthWave(2),
                        Pose::Hourglass(true),
                        Pose::CanCan(true),
                        Pose::CanCan(false),
                        Pose::FlyoutBase,
                        Pose::Fountain,
                    ],
                ];
                const FANS_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::Fans(false),
                        Pose::SkyCrown,
                        Pose::CanCan(true),
                        Pose::Aim(PositionPreset::Curtain),
                        Pose::WingCross,
                        Pose::TiltWave(0),
                        Pose::DepthWave(1),
                        Pose::FlyoutBase,
                    ],
                    &[
                        Pose::Fans(true),
                        Pose::Fans(false),
                        Pose::TiltBump,
                        Pose::DepthWave(0),
                        Pose::DepthWave(2),
                        Pose::SkyCrown,
                        Pose::CanCan(true),
                        Pose::CanCan(false),
                    ],
                    &[
                        Pose::Fans(false),
                        Pose::TiltWave(1),
                        Pose::TiltWave(3),
                        Pose::FlyoutBase,
                        Pose::WingCross,
                        Pose::Hourglass(true),
                        Pose::SkyCrown,
                        Pose::Fans(true),
                    ],
                ];
                const FLYOUT_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::SkyCrown,
                        Pose::TiltWave(0),
                        Pose::FlyoutBase,
                        Pose::CanCan(true),
                        Pose::CanCan(false),
                        Pose::Fans(false),
                        Pose::DepthWave(1),
                        Pose::WingCross,
                    ],
                    &[
                        Pose::WingCross,
                        Pose::DepthWave(0),
                        Pose::FlyoutBase,
                        Pose::SkyCrown,
                        Pose::TiltBump,
                        Pose::Hourglass(true),
                        Pose::TiltWave(2),
                        Pose::Fans(false),
                    ],
                ];
                const DEPTH_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::DepthWave(1),
                        Pose::DepthWave(2),
                        Pose::DepthWave(3),
                        Pose::SkyCrown,
                        Pose::WingCross,
                        Pose::FlyoutBase,
                        Pose::CanCan(true),
                        Pose::DepthWave(0),
                    ],
                    &[
                        Pose::DepthWave(3),
                        Pose::DepthWave(2),
                        Pose::DepthWave(1),
                        Pose::Fans(false),
                        Pose::TiltWave(0),
                        Pose::TiltWave(2),
                        Pose::TiltBump,
                        Pose::SkyCrown,
                    ],
                ];
                const CHASE_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::Aim(PositionPreset::SplitLR),
                        Pose::WingCross,
                        Pose::TiltWave(0),
                        Pose::Bank(false),
                        Pose::Bank(true),
                        Pose::Fans(false),
                        Pose::CanCan(true),
                        Pose::SkyCrown,
                    ],
                    &[
                        Pose::Sweep(1),
                        Pose::Sweep(3),
                        Pose::DepthWave(0),
                        Pose::DepthWave(2),
                        Pose::TiltBump,
                        Pose::Aim(PositionPreset::CrissCross),
                        Pose::FlyoutBase,
                        Pose::Fans(true),
                    ],
                ];
                const BALLAD_ARCS: &[&[Pose]] = &[
                    &[
                        Pose::Aim(PositionPreset::FanOut),
                        Pose::SlowArc(1),
                        Pose::Aim(PositionPreset::FanIn),
                        Pose::Fountain,
                        Pose::SlowArc(-1),
                        Pose::Aim(PositionPreset::VShape),
                    ],
                    &[
                        Pose::Fountain,
                        Pose::SlowArc(-1),
                        Pose::SkyCrown,
                        Pose::SlowArc(1),
                        Pose::DepthWave(0),
                        Pose::Aim(PositionPreset::FanOut),
                    ],
                    &[
                        Pose::Aim(PositionPreset::VShape),
                        Pose::TiltWave(0),
                        Pose::SlowArc(1),
                        Pose::Fans(false),
                        Pose::SlowArc(-1),
                        Pose::Hourglass(true),
                    ],
                ];

                let pose = if auto_mix {
                    match combo {
                        BeamCombo::Sweep => choose(SWEEP_ARCS, phase, variation),
                        BeamCombo::Hourglass => choose(HOURGLASS_ARCS, phase, variation),
                        BeamCombo::Fans => choose(FANS_ARCS, phase, variation),
                        BeamCombo::Flyout => choose(FLYOUT_ARCS, phase, variation),
                        BeamCombo::DepthWave => choose(DEPTH_ARCS, phase, variation),
                        BeamCombo::Chase => choose(CHASE_ARCS, phase, variation),
                        BeamCombo::Prism => Pose::Prism(phase % 2 == 0),
                        BeamCombo::Off if self == Self::Ballad => choose(BALLAD_ARCS, phase, variation),
                        BeamCombo::Spiral | BeamCombo::Off => pose,
                        BeamCombo::Mix => pose,
                    }
                } else {
                    match (combo, phase % 4) {
                        (BeamCombo::Flyout, p) => if p % 2 == 0 { Pose::FlyoutBase } else { Pose::SkyCrown },
                        (BeamCombo::DepthWave, p) => Pose::DepthWave(p as u8),
                        (BeamCombo::Prism, p) => Pose::Prism(p % 2 == 0),
                        (BeamCombo::Hourglass, 0) => Pose::Hourglass(false),
                        (BeamCombo::Hourglass, 1) => Pose::Hourglass(true),
                        (BeamCombo::Hourglass, 2) => Pose::Aim(PositionPreset::Curtain),
                        (BeamCombo::Hourglass, _) => Pose::Hourglass(true),
                        (BeamCombo::Sweep, p) => Pose::Sweep(((p + 1) % 4) as u8),
                        (BeamCombo::Fans, 0) => Pose::Fans(false),
                        (BeamCombo::Fans, 2) => Pose::Fans(true),
                        (BeamCombo::Fans, 1) if self == Self::Edm => Pose::Aim(PositionPreset::Curtain),
                        _ => pose,
                    }
                };
                let n = (index + 1) * stride;
                let turn = on_grid(n);
                let next = on_grid(n + stride);
                let fraction: f32 = match (self, pose) {
                    (_, Pose::TiltBump) => 0.36,
                    (_, Pose::CanCan(_)) => 0.45,
                    (_, Pose::SlowArc(_)) => 0.92,
                    (_, Pose::Sweep(_) | Pose::Hourglass(_) | Pose::TiltWave(_) | Pose::DepthWave(_)) => 0.86,
                    (Self::HipHop, _) => 0.38,
                    (Self::Rock, _) => 0.55,
                    (Self::Edm, Pose::Aim(PositionPreset::FanIn)) => 1.,
                    (Self::Edm, _) => 0.7,
                    _ => 1.,
                };
                let fraction = if auto_mix && !matches!(pose, Pose::SlowArc(_)) { fraction.min(0.64_f32) } else { fraction };
                (turn, ((next - turn) * fraction).min(until - turn), pose)
            })
            .take_while(move |&(t, _, _)| t < until)
            .skip_while(move |&(t, _, _)| t + 0.0001 < resume);
        spiral.into_iter().chain(phrase)
    }

    fn phrase(self, kind: SectionKind) -> (usize, &'static [Pose]) {
        use MotionGenre::*;
        use Pose::*;
        use PositionPreset::*;
        use SectionKind::*;
        match (self, kind) {
            (Still | Auto, _) | (_, Outro) => (0, &[]),
            (Ballad, Drop | Chorus) => (8, &[Aim(FanOut), SlowArc(1), Aim(FanIn), Aim(VShape)]),
            (Ballad, _) => (8, &[SlowArc(-1), SlowArc(1)]),
            (_, Intro | Breakdown) => (8, &[Aim(Curtain), Aim(FanIn)]),
            (_, Build) => (4, &[Aim(Cross), Aim(Curtain)]),
            (Edm, Drop | Chorus) => (4, &[Aim(SplitLR), Aim(FanIn), Aim(VShape), Aim(FanOut)]),
            (Edm, _) => (4, &[Aim(Curtain), Aim(VShape), Aim(AFrame), Aim(FanIn)]),
            (Pop, Drop | Chorus) => (4, &[Sway(-1.), Sway(1.), Aim(SplitLR), Aim(VShape)]),
            (Pop, _) => (4, &[Ripple(0), Ripple(1), Ripple(2), Ripple(3)]),
            (HipHop, Drop | Chorus) => (4, &[TiltBump, Bank(false), Bank(true), Aim(SplitLR)]),
            (HipHop, _) => (4, &[Bank(false), Bank(true), Aim(Curtain), Aim(SplitLR)]),
            (Rock, Drop | Chorus) => (4, &[Aim(SplitLR), TiltBump, Aim(CrissCross), Aim(Cross)]),
            (Rock, _) => (4, &[Aim(Cross), Aim(SplitLR)]),
            (Techno, _) => {
                (if matches!(kind, Drop | Chorus) { 2 } else { 4 }, &[Fold(0), Fold(1), Fold(2), Fold(3)])
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Pose {
    Aim(PositionPreset),
    Sway(f32),
    Bank(bool),
    Ripple(u8),
    Fold(u8),
    Spiral(u8),
    Fans(bool),
    Hourglass(bool),
    Sweep(u8),
    Fountain,
    WingCross,
    Prism(bool),
    CanCan(bool),
    TiltWave(u8),
    SkyCrown,
    SlowArc(i8),
    TiltBump,
    FlyoutBase,
    DepthWave(u8),
}

impl Pose {
    pub(super) fn name(self, mirror: bool) -> &'static str {
        match self {
            Self::Spiral(8) => "Center focus",
            Self::Fountain => "Stage fan",
            Self::WingCross => "Crossed wings",
            Self::CanCan(true) => "Can-Can A",
            Self::CanCan(false) => "Can-Can B",
            Self::TiltWave(_) => "Tilt wave",
            Self::SkyCrown => "Sky crown",
            Self::SlowArc(d) => if d < 0 { "Slow arc in" } else { "Slow arc out" },
            Self::TiltBump => "Tilt bump",
            Self::FlyoutBase => "Flyout",
            Self::DepthWave(_) => "Depth wave",
            Self::Prism(true) => "Prism open",
            Self::Prism(false) => "Prism close",
            Self::Spiral(_) => "Inward spiral",
            Self::Hourglass(true) => "Twin hourglass",
            Self::Hourglass(false) => "Center hourglass",
            Self::Sweep(0) => "Upright banks",
            Self::Sweep(2) => "Low canopy",
            Self::Sweep(_) => "Bank sweep",
            Self::Fans(true) => "Cross fans",
            Self::Fans(false) => "Open fans",
            Self::Sway(dir) if mirror => {
                if dir < 0. {
                    "Close"
                } else {
                    "Open"
                }
            }
            Self::Bank(outer) if mirror => {
                if outer {
                    "Outer pair"
                } else {
                    "Inner pair"
                }
            }
            Self::Aim(PositionPreset::FanIn) => "Fan in",
            Self::Aim(p) => p.label(),
            Self::Sway(x) => {
                if x < 0. {
                    "Sweep left"
                } else {
                    "Sweep right"
                }
            }
            Self::Bank(right) => {
                if right {
                    "Right wing"
                } else {
                    "Left wing"
                }
            }
            Self::Ripple(i) => ["Wave 1", "Wave 2", "Wave 3", "Wave 4"][i as usize],
            Self::Fold(i) => ["Fold 1", "Fold 2", "Fold 3", "Fold 4"][i as usize],
        }
    }

    pub(super) fn aim(
        self,
        show: &Show,
        topo: &RigTopology,
        idx: usize,
        from: Program,
        soft: bool,
    ) -> (f32, f32) {
        let node = &topo.nodes[idx];
        let f = &show.fixtures[node.fixture_idx];
        let stage = &show.stage;
        let cluster = &topo.clusters[node.cluster_id];
        let floor = cluster.mount == MountKind::Floor || PositionPreset::is_floor_mounted(f, stage);
        let y = if floor { stage.rig + 1.8 } else { stage.height + 0.35 };
        let z_sign = if f.pos.z > stage.depth * 0.2 { -1. } else { 1. };
        let target = match self {
            Self::Spiral(_) | Self::Hourglass(_) => {
                return topo.aim_from(show, idx, PositionPreset::Cross, 0.85, 0.25, from);
            }
            Self::Fans(true) | Self::WingCross => {
                return topo.aim_from(show, idx, PositionPreset::CrissCross, 0.9, 0.25, from);
            }
            Self::Fans(false) | Self::SkyCrown | Self::FlyoutBase => {
                return topo.aim_from(show, idx, PositionPreset::FanOut, 1.0, 0.35, from);
            }
            Self::Sweep(_) | Self::TiltWave(_) | Self::DepthWave(_) => {
                return topo.aim_from(show, idx, PositionPreset::VShape, 0.85, 0.25, from);
            }
            Self::Fountain | Self::CanCan(_) | Self::SlowArc(_) | Self::TiltBump | Self::Prism(_) => {
                return topo.aim_from(show, idx, PositionPreset::Curtain, 0.8, 0.25, from);
            }
            Self::Aim(p) => return topo.aim_from(show, idx, p, if soft { 0.7 } else { 1. }, 0.25, from),
            Self::Sway(side) => {
                let dx = side * stage.width * if soft { 0.09 } else { 0.23 };
                v(f.pos.x * 0.72 + dx, y, f.pos.z + z_sign * stage.depth * 0.22)
            }
            Self::Bank(right) => {
                let on_right = if node.cluster_len > 1 { node.u_lr > 0.5 } else { f.pos.x > 0. };
                let p = if right == on_right { PositionPreset::Cross } else { PositionPreset::Curtain };
                return topo.aim_from(show, idx, p, 0.82, 0.15, from);
            }
            Self::Ripple(i) | Self::Fold(i) => {
                let u = match cluster.mount {
                    MountKind::RingOrArc => node.u_ring,
                    MountKind::VerticalTotem => node.u_height,
                    _ if matches!(self, Self::Fold(_)) => node.u_sym,
                    _ => node.u_lr,
                };
                let phase = (u * 0.8 - i as f32 * 0.25) * std::f32::consts::TAU;
                let lateral = if matches!(self, Self::Fold(_)) {
                    (node.u_lr - 0.5) * (0.10 + 0.32 * phase.cos())
                } else {
                    0.11 * phase.cos()
                };
                v(
                    f.pos.x + stage.width * lateral,
                    y,
                    f.pos.z + z_sign * stage.depth * (0.26 + 0.21 * phase.sin()),
                )
            }
        };
        aim_program(f, &show.profiles[f.profile], from, target, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MotionGenre::*;

    fn song() -> Track {
        Track {
            duration: 32.,
            bpm: 120.,
            beats: (0..64).map(|i| i as f32 * 0.5).collect(),
            labeled_sections: vec![
                TrackSection { start_s: 0., end_s: 12., energy: 0.4, kind: SectionKind::Verse },
                TrackSection { start_s: 12., end_s: 28., energy: 1., kind: SectionKind::Drop },
                TrackSection { start_s: 28., end_s: 32., energy: 0.2, kind: SectionKind::Outro },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn cross_fans_keep_the_genre_between_open_and_close() {
        let t = song();
        let mut phrases = std::collections::BTreeSet::new();
        for genre in [Edm, Pop, HipHop, Rock, Techno, Ballad] {
            let turns: Vec<_> = genre
                .turns(&t, &t.labeled_sections[1], 0.5, 28., BeamCombo::Fans, 12., false)
                .take(4)
                .map(|(_, _, pose)| pose.name(true))
                .collect();
            assert_eq!((turns[0], turns[2]), ("Open fans", "Cross fans"));
            assert!(phrases.insert(turns));
        }
    }

    fn program(genre: MotionGenre) -> (Show, usize) {
        let mut show = Show::demo();
        show.cues.clear();
        let mut cfg = AiShowConfig {
            motion_genre: genre,
            allow_strobe: false,
            allow_blinder: false,
            ..Default::default()
        };
        orchestrate_auto_show(&mut show, &song(), &Default::default(), &mut cfg, &Default::default());
        let lane = show.tracks.iter().position(|l| l == "Beams & Movers").unwrap();
        (show, lane)
    }

    #[test]
    fn motion_suggestion_uses_brief_then_song_and_accepts_a_manual_override() {
        let mut t = song();
        for (words, expected) in [
            ("Nhạc Hip-Hop", HipHop),
            ("VinaHouse", Techno),
            ("K-Pop", Pop),
            ("EDM tĩnh, đứng yên", Still),
            (VibePreset::ConcertRock.brief(), Rock),
            ("Ballad nhẹ nhàng", Ballad),
            ("", Edm),
        ] {
            assert_eq!(Auto.resolve(&ShowDirective::from_brief(words), Some(&t)), expected, "{words}");
        }
        for preset in VibePreset::ALL {
            assert_eq!(ShowDirective::from_brief(preset.brief()).aim_focus, AimFocus::Auto, "{preset:?}");
        }
        assert_eq!(ShowDirective::from_brief("lên trần").aim_focus, AimFocus::Sky);
        assert_eq!(ShowDirective::from_brief("Rock hướng khán giả").aim_focus, AimFocus::Audience);
        assert_eq!(Pop.resolve(&ShowDirective::from_brief("EDM"), Some(&t)), Pop);
        let d = ShowDirective::default();
        t.labeled_sections.clear();
        t.bpm = 80.;
        assert_eq!(Auto.resolve(&d, Some(&t)), Ballad);
        t.bands4 = vec![[220, 180, 50, 12]; 32];
        assert_eq!(Auto.resolve(&d, Some(&t)), HipHop);
        t.bpm = 132.;
        assert_eq!(Auto.resolve(&d, Some(&t)), Techno);
        t.bpm = 155.;
        assert_eq!(Auto.resolve(&d, Some(&t)), Rock);
    }

    #[test]
    fn six_distinct_phrases_change_real_angles_without_spinning_colour_or_gobo() {
        let mut signatures = std::collections::BTreeSet::new();
        for genre in [Edm, Pop, HipHop, Rock, Techno, Ballad, Still] {
            let (show, lane) = program(genre);
            let rows: Vec<_> =
                show.cues.iter().filter(|c| c.track == lane && c.at >= 12. && c.at < 28.).collect();
            let base = &show.scene(rows[0].scene).unwrap().looks;
            assert!(!base.is_empty());
            if genre == Still {
                assert_eq!(rows.len(), 1);
                for cue in show.cues.iter().filter(|c| c.track == lane) {
                    for (id, p) in &show.scene(cue.scene).unwrap().looks {
                        let f = show.fixture(*id).unwrap();
                        assert_eq!((p.pan, p.tilt), (f.home.pan, f.home.tilt));
                    }
                }
                continue;
            }
            assert!(rows.len() >= 3, "{genre:?}");
            let mut angles = Vec::new();
            let mut settled = 12.;
            for row in rows {
                assert!(row.at >= settled && (row.at * 2.).fract() == 0.);
                settled = row.at + row.pos_fade.unwrap();
                for (id, p) in &show.scene(row.scene).unwrap().looks {
                    let f = show.fixture(*id).unwrap();
                    assert!(!show.is_pyro(f) && !show.profiles[f.profile].unverified);
                    assert_eq!(
                        (p.rgb, p.gobo, p.prism, p.fx, p.strobe),
                        (base[id].rgb, base[id].gobo, base[id].prism, 0, 0.)
                    );
                    assert!(p.pan.is_finite() && p.tilt.is_finite());
                    angles.push((p.pan.round() as i32, p.tilt.round() as i32));
                }
            }
            assert!(angles.chunks(base.len()).skip(1).any(|a| a != &angles[..base.len()]), "{genre:?}");
            assert!(signatures.insert(angles), "{genre:?}");
        }
    }

    #[test]
    fn fast_phrases_respect_slow_inverted_heads_with_swapped_axes_and_limits() {
        let mut show = Show::demo();
        show.cues.clear();
        for f in &mut show.fixtures {
            f.home = Program::default();
            f.swap_pan_tilt = true;
            f.invert_pan = true;
            f.invert_tilt = true;
            f.pan_limit = Some([-55., 55.]);
            f.tilt_limit = Some([-42., 42.]);
        }
        for pf in &mut show.profiles {
            pf.pan_speed_dps = 30.;
            pf.tilt_speed_dps = 20.;
            pf.physics.latency_ms = 45.;
        }
        let mut cfg = AiShowConfig { motion_genre: Techno, allow_strobe: false, ..Default::default() };
        orchestrate_auto_show(&mut show, &song(), &Default::default(), &mut cfg, &Default::default());
        let lane = show.tracks.iter().position(|t| t == "Beams & Movers").unwrap();
        let mut rows: Vec<_> = show.cues.iter().filter(|c| c.track == lane).collect();
        rows.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut previous = Looks::new();
        let mut changes = 0;
        for row in rows {
            let travel = row.pos_fade.unwrap_or(0.);
            let available = (travel - 0.080).max(0.);
            for (&id, &p) in &show.scene(row.scene).unwrap().looks {
                let f = show.fixture(id).unwrap();
                let (a, b) = mechanical_angles(f, previous.insert(id, p).unwrap_or(f.home));
                let (x, y) = mechanical_angles(f, p);
                assert!(x.abs() <= 55.001 && y.abs() <= 42.001);
                assert!((x - a).abs() * 1.5 <= 30. * available + 0.001, "{} pan", row.name);
                assert!((y - b).abs() * 1.5 <= 20. * available + 0.001, "{} tilt", row.name);
                if (x - a).abs() + (y - b).abs() > 0.2 {
                    changes += 1;
                }
            }
        }
        assert!(changes > 12);
    }

    #[test]
    fn motion_follows_a_tempo_change_and_extrapolates_from_the_last_beat() {
        let mut t = song();
        t.beats = vec![0., 0.5, 1., 1.5, 2., 2.625, 3.25, 3.875, 4.5, 5.125];
        let points: Vec<_> = Pop
            .turns(&t, &t.labeled_sections[0], 0.5, 10., BeamCombo::Off, 0., false)
            .map(|(at, d, _)| (at, d))
            .collect();
        assert_eq!(points, vec![(2., 2.5), (4.5, 2.5), (7., 2.5), (9.5, 0.5)]);
    }

    #[test]
    fn regenerating_movement_respects_manual_cues_locks_and_explicit_focus() {
        let (mut show, lane) = program(Pop);
        let manual = Cue {
            name: "Solo".into(),
            scene: show.scenes[0].id,
            track: lane,
            timed: true,
            at: 17.,
            ..Default::default()
        };
        show.cues.push(manual.clone());
        let others: Vec<_> = show.cues.iter().filter(|c| c.track != lane).cloned().collect();
        let mut opts = AutoProgramOptions { regenerate_lane: Some(lane), ..Default::default() };
        let mut cfg = AiShowConfig { motion_genre: Techno, allow_strobe: false, ..Default::default() };
        orchestrate_auto_show(&mut show, &song(), &Default::default(), &mut cfg, &opts);
        assert!(show.cues.contains(&manual));
        assert!(show.cues.iter().any(|c| c.at == 13. && c.name.contains("Fold")));
        assert!(!show.cues.iter().any(|c| c.track == lane && c.at >= 17. && c.at < 28. && c.is_generated()));
        assert_eq!(others, show.cues.iter().filter(|c| c.track != lane).cloned().collect::<Vec<_>>());
        let before = show.cues.clone();
        opts.locked.insert(lane);
        cfg.motion_genre = Pop;
        orchestrate_auto_show(&mut show, &song(), &Default::default(), &mut cfg, &opts);
        assert_eq!(before, show.cues);
        opts.locked.clear();
        orchestrate_auto_show(
            &mut show,
            &song(),
            &ShowDirective::from_brief("aim at stage"),
            &mut cfg,
            &opts,
        );
        assert!(!show.cues.iter().any(|c| c.name.contains("Wave") || c.name.contains("Sweep")));
    }
}
