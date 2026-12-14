//! Preview-only mechanisms. All numeric fixture defaults are assumptions pending measurement.
//! Giá trị giả định — cần đo/kiểm tra với datasheet.
use crate::{model::*, optics};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const HZ: f64 = 240.;
const H: f32 = 1. / HZ as f32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calibration {
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub pan_functions: Vec<(u16,u16,f32,f32)>,
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub tilt_functions: Vec<(u16,u16,f32,f32)>,
    pub pan_ramp_s: f32,
    pub tilt_ramp_s: f32,
    pub brake_ratio: f32,
    pub latency_ms: f32,
    pub microstep_deg: f32,
    pub resonance_hz: f32,
    pub damping: f32,
    pub pan_reversed: bool,
    pub tilt_reversed: bool,
    pub reversed_speed: bool,
    pub speed_floor: f32,
    pub longest_pan: bool,
    pub wheel_ms: f32,
    pub zoom_s: f32,
    pub focus_s: f32,
    pub iris_s: f32,
    pub strobe_hz: [f32; 2],
    pub duty: f32,
    pub discharge: bool,
    pub warm_s: f32,
    pub cool_s: f32,
    pub strike_s: f32,
    pub restrike_s: f32,
    pub dimmer_s: f32,
    pub shutter_s:f32,
    pub filter_s: f32,
    pub frost_s: f32,
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub speed_ranges: Vec<SpeedRange>,
    pub bidirectional_prism: bool,
    pub linear_prism: bool,
    pub facets: u8,
    pub index_gobo: bool,
    pub source: String,
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct SpeedRange {
    pub from:u8, pub to:u8,
    pub mode:SpeedMode,
    pub values:[f32;2],
}
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub enum SpeedMode { DegreesPerSecond, FullTravelSeconds, Tracking }

impl Default for Calibration {
    fn default() -> Self {
        Self {
            pan_functions: vec![],
            tilt_functions: vec![],
            pan_ramp_s: 0.22,
            tilt_ramp_s: 0.22,
            brake_ratio: 1.,
            latency_ms: 0.,
            microstep_deg: 0.,
            resonance_hz: 14.,
            damping: 0.8,
            pan_reversed: false,
            tilt_reversed: false,
            reversed_speed: false,
            speed_floor: 0.12,
            longest_pan: false,
            wheel_ms: 40.,
            zoom_s: 0.8,
            focus_s: 0.5,
            iris_s: 0.35,
            strobe_hz: [1., 20.],
            duty: 0.35,
            discharge: false,
            warm_s: 30.,
            cool_s: 90.,
            strike_s: 0.,
            restrike_s: 0.,
            dimmer_s: 0.,
            shutter_s: 0.,
            filter_s: 0.,
            frost_s: 0.35,
            speed_ranges: vec![],
            bidirectional_prism: false,
            linear_prism: false,
            facets: 3,
            index_gobo: false,
            source: String::new(),
        }
    }
}
impl Calibration {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.speed_ranges.windows(2).any(|w|w[0].to>=w[1].from)
            || self.speed_ranges.iter().any(|r|r.from>r.to || r.values.iter().any(|v|!(0.001..=3600.).contains(v))){
            return Err("Invalid pan/tilt speed range".into())
        }
        for (v, lo, hi) in [
            (self.strike_s,0.,3600.),
            (self.restrike_s,0.,3600.),
            (self.dimmer_s,0.,120.),
            (self.shutter_s,0.,120.),
            (self.filter_s,0.,120.),
            (self.frost_s,0.001,120.),
            (self.pan_ramp_s, 0.001, 120.),
            (self.tilt_ramp_s, 0.001, 120.),
            (self.brake_ratio, 0.05, 20.),
            (self.latency_ms, 0., 500.),
            (self.microstep_deg, 0., 5.),
            (self.resonance_hz, 0., 20.),
            (self.damping, 0.1, 1.2),
            (self.speed_floor, 0.001, 1.),
            (self.wheel_ms, 1., 5000.),
            (self.zoom_s, 0.001, 120.),
            (self.focus_s, 0.001, 120.),
            (self.iris_s, 0.001, 120.),
            (self.strobe_hz[0], 0., 200.),
            (self.strobe_hz[1], 0., 200.),
            (self.duty, 0.001, 0.999),
            (self.warm_s, 0.001, 3600.),
            (self.cool_s, 0.001, 3600.),
            (self.facets as f32, 2., 16.),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(format!("Fixture physics value {v} outside {lo}..{hi}"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
struct Axis {
    q: f32,
    v: f32,
    x: f32,
    dx: f32,
}
fn towards(now: f32, end: f32, delta: f32) -> f32 {
    now + (end - now).clamp(-delta, delta)
}
impl Axis {
    fn at(q: f32) -> Self {
        Self {
            q,
            x: q,
            ..Default::default()
        }
    }
    fn step(
        &mut self,
        goal: f32,
        bounds: [f32; 2],
        speed: f32,
        ramp: f32,
        c: &Calibration,
        settle: bool,
        h: f32,
    ) -> bool {
        let [lo, hi] = bounds;
        let goal = goal.clamp(lo, hi);
        let previous = self.q;
        let e = goal - self.q;
        let a = speed / ramp.max(0.001);
        let brake = a * c.brake_ratio;
        // Solve braking distance including this tick’s trapezoid.
        let margin = brake * h * 0.5;
        let stop = ((2. * brake * e.abs() - 2. * margin * self.v * e.signum() + margin * margin)
            .max(0.)
            .sqrt()
            - margin)
            .max(0.);
        let want = e.signum() * speed.min(stop);
        let reversing = self.v * want < 0.;
        let accel = if reversing || self.v.abs() > want.abs() {
            brake
        } else {
            a
        };
        let stop_time = self.v.abs()/brake;
        if reversing && stop_time < h {
            self.q += 0.5*self.v*stop_time;
            let remaining = h-stop_time;
            self.v = towards(0.,want,a*remaining);
            self.q += 0.5*self.v*remaining;
        } else {
            let next = towards(self.v, if reversing { 0. } else { want }, accel * h);
            self.q += (self.v + next) * h * 0.5;
            self.v = next;
        }
        if self.q < lo || self.q > hi {
            self.q = self.q.clamp(lo, hi);
            self.v = 0.;
        }
        if (goal - self.q).abs() < 0.0001 && self.v.abs() <= brake * h {
            self.q = goal;
            self.v = 0.;
        }
        let drive = if c.microstep_deg > 0. {
            ((self.q / c.microstep_deg).round() * c.microstep_deg).clamp(lo, hi)
        } else {
            self.q
        };
        if settle && c.resonance_hz > 0. {
            let w = std::f32::consts::TAU * c.resonance_hz;
            // Implicit midpoint stays stable when resonance is close to the tick rate.
            let mid = drive + (previous - self.q) * 0.5;
            let velocity = (self.dx + 0.5 * h * w * w * (mid - self.x))
                / (1. + h * w * c.damping + 0.25 * h * h * w * w);
            self.x += velocity * h;
            self.dx = 2. * velocity - self.dx;
            if self.x < lo || self.x > hi {
                self.x = self.x.clamp(lo, hi);
                self.dx = 0.;
            }
        }
        if !settle
            || c.resonance_hz == 0.
            || ((drive - self.x).abs() < 0.0001 && self.dx.abs() < 0.005)
        {
            self.x = drive;
            self.dx = 0.;
        }
        self.q != goal || self.v != 0. || self.x != drive
    }
}
pub fn travel(functions:&[(u16,u16,f32,f32)], range:f32)->[f32;2]{
    if functions.is_empty(){return [-range*0.5,range*0.5]}
    functions.iter().fold([f32::INFINITY,f32::NEG_INFINITY],|[lo,hi],&(_,_,a,b)|[lo.min(a).min(b),hi.max(a).max(b)])
}

#[allow(dead_code)]
pub fn dmx_max_for_width(byte_width: usize) -> u32 {
    match byte_width {
        0 | 1 => 255,
        2 => 65_535,
        3 => 16_777_215,
        _ => u32::MAX,
    }
}

/// Read an 8/16/24/32-bit MSB-first DMX value from `dmx` using 0-based `offsets` (supports reversed offsets like `[1, 0]`).
#[allow(dead_code)]
pub fn read_dmx_multi(dmx: &[u8], offsets: &[u16]) -> Option<u32> {
    if offsets.is_empty() || offsets.len() > 4 {
        return None;
    }
    let mut acc = 0u32;
    for &off in offsets {
        let b = *dmx.get(off as usize)?;
        acc = (acc << 8) | (b as u32);
    }
    Some(acc)
}

/// Write an 8/16/24/32-bit MSB-first DMX value into `dmx` at 0-based `offsets` (supports reversed offsets like `[1, 0]`).
#[allow(dead_code)]
pub fn write_dmx_multi(dmx: &mut [u8], offsets: &[u16], value: u32) -> bool {
    let n = offsets.len();
    if n == 0 || n > 4 || offsets.iter().any(|&off| (off as usize) >= dmx.len()) {
        return false;
    }
    let clamped = value.min(dmx_max_for_width(n));
    for (k, &off) in offsets.iter().enumerate() {
        let shift = (n - 1 - k) * 8;
        dmx[off as usize] = ((clamped >> shift) & 0xff) as u8;
    }
    true
}

/// Evaluate whether a `ModeMasterRule` is currently satisfied by `dmx` (supports 8/16/24/32-bit masters).
#[allow(dead_code)]
pub fn mode_master_active(rule: &ModeMasterRule, dmx: &[u8]) -> bool {
    let Some(val) = read_dmx_multi(dmx, &rule.target_offsets) else {
        return false;
    };
    let (lo, hi) = if rule.from <= rule.to {
        (rule.from, rule.to)
    } else {
        (rule.to, rule.from)
    };
    val >= lo && val <= hi
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelEval<'a> {
    pub raw: u32,
    pub norm: f32,
    pub physical: Option<f32>,
    pub set: Option<&'a ChannelSet>,
    /// 1-based wheel slot index (normalized so `0` becomes `None`).
    pub wheel_slot_index: Option<u16>,
}

#[allow(dead_code)]
fn interp_phys(phys_from: Option<f32>, phys_to: Option<f32>, t: f64) -> Option<f32> {
    let (a, b) = (phys_from?, phys_to?);
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    Some((a as f64 + (b as f64 - a as f64) * t) as f32)
}

#[allow(dead_code)]
fn dmx_bounds(from: u32, to: u32) -> (u32, u32) {
    if from <= to { (from, to) } else { (to, from) }
}

/// Evaluate a single `ChannelFunction` against raw fixture DMX bytes `dmx`.
/// Returns `None` if its `ModeMasterRule` is inactive, offsets are out of range, or `raw` falls outside `dmx_from..=dmx_to`.
#[allow(dead_code)]
pub fn eval_channel_function<'a>(cf: &'a ChannelFunction, dmx: &[u8]) -> Option<ChannelEval<'a>> {
    if let Some(mm) = &cf.mode_master {
        if !mode_master_active(mm, dmx) {
            return None;
        }
    }
    let raw = read_dmx_multi(dmx, &cf.offsets)?;
    let (lo, hi) = dmx_bounds(cf.dmx_from, cf.dmx_to);
    if raw < lo || raw > hi {
        return None;
    }
    let norm_f64 = if hi == lo {
        0.0
    } else {
        (raw - lo) as f64 / (hi - lo) as f64
    };
    let set = cf.sets.iter().find(|s| {
        let (slo, shi) = dmx_bounds(s.dmx_from, s.dmx_to);
        raw >= slo && raw <= shi
    });
    let physical = if let Some(s) = set {
        match (s.phys_from, s.phys_to) {
            (Some(a), Some(b)) if a.is_finite() && b.is_finite() => {
                let (slo, shi) = dmx_bounds(s.dmx_from, s.dmx_to);
                let t = if shi == slo {
                    0.0
                } else {
                    (raw - slo) as f64 / (shi - slo) as f64
                };
                Some((a as f64 + (b as f64 - a as f64) * t) as f32)
            }
            _ => interp_phys(cf.phys_from, cf.phys_to, norm_f64),
        }
    } else {
        interp_phys(cf.phys_from, cf.phys_to, norm_f64)
    };
    let wheel_slot_index = set.and_then(|s| s.wheel_slot_index).filter(|&i| i > 0);
    Some(ChannelEval {
        raw,
        norm: norm_f64 as f32,
        physical,
        set,
        wheel_slot_index,
    })
}

/// Find the active `ChannelFunction` for a 0-based channel `offset` given current `dmx` bytes.
/// Prefers `ModeMasterRule`-gated matches over unguarded fallback functions, and primary-offset matches over fine bytes.
#[allow(dead_code)]
pub fn find_active_function<'a>(
    functions: &'a [ChannelFunction],
    dmx: &[u8],
    offset: u16,
) -> Option<&'a ChannelFunction> {
    let mut best: Option<(u8, &'a ChannelFunction)> = None;
    for cf in functions {
        let primary = cf.offsets.first() == Some(&offset);
        if !primary && !cf.offsets.contains(&offset) {
            continue;
        }
        if eval_channel_function(cf, dmx).is_none() {
            continue;
        }
        let rank = (u8::from(primary) << 1) | u8::from(cf.mode_master.is_some());
        if best.is_none_or(|(br, _)| rank > br) {
            best = Some((rank, cf));
        }
    }
    best.map(|(_, cf)| cf)
}

/// Find the active `ChannelFunction` matching `attr` (case-insensitive) given current `dmx` bytes.
/// Prefers a function matching both `mode_master` and current DMX value; falls back to the first `mode_master`-active function for `attr`.
#[allow(dead_code)]
pub fn find_active_function_for_attr<'a>(
    functions: &'a [ChannelFunction],
    dmx: &[u8],
    attr: &str,
) -> Option<&'a ChannelFunction> {
    let mut best: Option<(u8, &'a ChannelFunction)> = None;
    for cf in functions {
        if !cf.attribute.eq_ignore_ascii_case(attr) {
            continue;
        }
        let guarded = cf.mode_master.is_some();
        if let Some(mm) = &cf.mode_master {
            if !mode_master_active(mm, dmx) {
                continue;
            }
        }
        let in_range = eval_channel_function(cf, dmx).is_some();
        let rank = (u8::from(in_range) << 1) | u8::from(guarded);
        if best.is_none_or(|(br, _)| rank > br) {
            best = Some((rank, cf));
        }
    }
    best.map(|(_, cf)| cf)
}

#[allow(dead_code)]
fn map_physical_to_dmx(physical: f32, a: f32, b: f32, lo: u32, hi: u32) -> u32 {
    if (b - a).abs() <= f32::EPSILON {
        return lo + (hi - lo) / 2;
    }
    let (p_lo, p_hi) = if a <= b { (a, b) } else { (b, a) };
    let clamped = physical.clamp(p_lo, p_hi);
    let t = ((clamped as f64 - a as f64) / (b as f64 - a as f64)).clamp(0.0, 1.0);
    let delta = ((hi - lo) as f64 * t).round() as u64;
    (lo as u64).saturating_add(delta).min(hi as u64) as u32
}

/// Encode a physical value (or normalized `0.0..=1.0` when `phys_from`/`phys_to` are absent) into `dmx`
/// for `cf`, supporting 8/16/24/32-bit MSB-first & reversed offsets and `ModeMasterRule`.
#[allow(dead_code)]
pub fn encode_channel_function(cf: &ChannelFunction, physical: f32, dmx: &mut [u8]) -> Option<u32> {
    if !physical.is_finite() || cf.offsets.is_empty() || cf.offsets.len() > 4 {
        return None;
    }
    if let Some(mm) = &cf.mode_master {
        if !mode_master_active(mm, dmx) {
            return None;
        }
    }
    let (lo, hi) = dmx_bounds(cf.dmx_from, cf.dmx_to);
    let raw = if let Some(s) = cf.sets.iter().find(|s| match (s.phys_from, s.phys_to) {
        (Some(a), Some(b)) if a.is_finite() && b.is_finite() => {
            let (p_lo, p_hi) = if a <= b { (a, b) } else { (b, a) };
            physical >= p_lo && physical <= p_hi
        }
        _ => false,
    }) {
        let (slo, shi) = dmx_bounds(s.dmx_from, s.dmx_to);
        map_physical_to_dmx(physical, s.phys_from.unwrap(), s.phys_to.unwrap(), slo, shi)
    } else if let (Some(a), Some(b)) = (cf.phys_from, cf.phys_to) {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        map_physical_to_dmx(physical, a, b, lo, hi)
    } else {
        let t = (physical as f64).clamp(0.0, 1.0);
        let delta = ((hi - lo) as f64 * t).round() as u64;
        (lo as u64).saturating_add(delta).min(hi as u64) as u32
    };
    if !write_dmx_multi(dmx, &cf.offsets, raw) {
        return None;
    }
    Some(raw)
}

/// Encode a physical value across all `ModeMasterRule`-active `ChannelFunction`s matching `attr`,
/// picking the piecewise function whose physical range contains (or is closest to) `physical`.
#[allow(dead_code)]
pub fn encode_channel_functions_for_physical(
    functions: &[ChannelFunction],
    attr: &str,
    physical: f32,
    dmx: &mut [u8],
) -> Option<u32> {
    if !physical.is_finite() {
        return None;
    }
    let mut candidates: Vec<&ChannelFunction> = Vec::new();
    let mut any_guarded = false;
    for cf in functions {
        if !cf.attribute.eq_ignore_ascii_case(attr) {
            continue;
        }
        if let Some(mm) = &cf.mode_master {
            if !mode_master_active(mm, dmx) {
                continue;
            }
            any_guarded = true;
        }
        candidates.push(cf);
    }
    if any_guarded {
        candidates.retain(|cf| cf.mode_master.is_some());
    }
    let chosen = candidates.into_iter().min_by(|a, b| {
        let dist = |cf: &ChannelFunction| -> f32 {
            match (cf.phys_from, cf.phys_to) {
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                    let (lo, hi) = if x <= y { (x, y) } else { (y, x) };
                    if physical < lo {
                        lo - physical
                    } else if physical > hi {
                        physical - hi
                    } else {
                        0.0
                    }
                }
                _ => f32::MAX * 0.5,
            }
        };
        dist(a).total_cmp(&dist(b))
    })?;
    encode_channel_function(chosen, physical, dmx)
}
fn limits(bounds: [f32;2], limit: Option<[f32; 2]>, offset: f32, invert: bool) -> [f32; 2] {
    let [lo,hi] = bounds;
    let [a, b] = limit
        .unwrap_or(bounds)
        .map(|v| (v.clamp(lo,hi) - offset) * if invert { -1. } else { 1. });
    [a.min(b), a.max(b)]
}

#[derive(Clone, Debug)]
pub(crate) struct ProfilePhysLut {
    pub is_effect: bool,
    pub has_gobo: bool,
    pub has_prism: bool,
    pub has_prism_rot: bool,
    pub has_gobo_rot: bool,
    pub has_cmy: bool,
    pub has_dimmer: bool,
    pub has_macros_or_auto: bool,
    pub strobe_ch: Option<usize>,
    pub strobe_is_shutter: bool,
    pub strobe_default: u8,
    pub shutter_empty: bool,
    pub shutter_open_mid: Option<u8>,
    pub shutter_closed_mid: Option<u8>,
    pub shutter_strobe_range: Option<(u8, u8)>,
    pub shutter_lut: Option<Box<[(ShutterMode, f32); 256]>>,
    pub shutter_special_lut: Option<Box<[bool; 256]>>,
    pub gobo_slot_lut: [u16; 256],
    pub gobo_center_lut: Vec<u8>,
    pub gobo_shake_lut: [bool; 256],
    pub prism_on_lut: [bool; 256],
    pub pan_bounds: [f32; 2],
    pub tilt_bounds: [f32; 2],
    pub eff_pan_speed: f32,
    pub eff_tilt_speed: f32,
    pub macro_channels: Vec<usize>,
    pub wheel_hash: u64,
    pub stamp: u64,
}

#[inline]
fn fnv_mix(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h.wrapping_mul(0x0000_0100_0000_01B3)
}

impl ProfilePhysLut {
    pub(crate) fn from_profile(pf: &Profile) -> Self {
        let mut has_gobo = false;
        let mut has_prism = false;
        let mut has_prism_rot = false;
        let mut has_gobo_rot = false;
        let mut has_cmy = false;
        let mut has_dimmer = false;
        let mut strobe_ch = None;
        let mut macro_channels = Vec::new();
        let has_macros_or_auto = !pf.macros.is_empty() || !pf.auto_programs.is_empty();
        for (i, ch) in pf.channels.iter().enumerate() {
            match ch.as_str() {
                "gobo" => has_gobo = true,
                "prism" => has_prism = true,
                "prismRotation" => has_prism_rot = true,
                "goboRotation" => has_gobo_rot = true,
                "cyan" | "magenta" | "yellow" => has_cmy = true,
                "dimmer" => has_dimmer = true,
                "strobe" | "shutter" => {
                    if strobe_ch.is_none() {
                        strobe_ch = Some(i);
                    }
                }
                _ => {}
            }
            if has_macros_or_auto {
                let is_macro_ch = ch == "macro" || ch == "auto"
                    || pf.labels.get(i).is_some_and(|l| {
                        let lo = l.to_ascii_lowercase();
                        lo.contains("macro") || lo.contains("auto")
                    });
                if is_macro_ch {
                    macro_channels.push(i);
                }
            }
        }
        let strobe_is_shutter = strobe_ch.is_some_and(|i| pf.channels[i] == "shutter");
        let shutter_empty = pf.shutter.is_empty();
        let strobe_default = strobe_ch
            .and_then(|i| pf.defaults.get(i).copied())
            .unwrap_or(if shutter_empty && strobe_is_shutter { 255 } else { 0 });
        let (shutter_lut, shutter_special_lut, shutter_open_mid, shutter_closed_mid, shutter_strobe_range) =
            if shutter_empty {
                (None, None, None, None, None)
            } else {
                let mut lut = Box::new([(ShutterMode::Open, 0.0f32); 256]);
                let mut spec = Box::new([false; 256]);
                for b in 0..=255u8 {
                    if let Some(r) = pf.shutter.iter().find(|r| (r.from..=r.to).contains(&b)) {
                        lut[b as usize] = (r.kind, (b - r.from) as f32 / (r.to - r.from).max(1) as f32);
                    }
                    let in_oc = pf.shutter.iter().any(|r| {
                        matches!(r.kind, ShutterMode::Open | ShutterMode::Closed)
                            && (r.from..=r.to).contains(&b)
                    });
                    let in_pulse = pf.shutter.iter().any(|r| {
                        matches!(r.kind, ShutterMode::PulseUp | ShutterMode::PulseDown | ShutterMode::Random)
                            && (r.from..=r.to).contains(&b)
                    });
                    spec[b as usize] = in_oc || in_pulse;
                }
                let open_mid = pf
                    .shutter
                    .iter()
                    .find(|r| r.kind == ShutterMode::Open)
                    .map(|r| ((r.from as u16 + r.to as u16) / 2) as u8);
                let closed_mid = pf
                    .shutter
                    .iter()
                    .find(|r| r.kind == ShutterMode::Closed)
                    .map(|r| ((r.from as u16 + r.to as u16) / 2) as u8);
                let strobe_range = pf
                    .shutter
                    .iter()
                    .find(|r| r.kind == ShutterMode::Strobe)
                    .map(|r| (r.from, r.to));
                (Some(lut), Some(spec), open_mid, closed_mid, strobe_range)
            };

        let mut gobo_slot_lut = [u16::MAX; 256];
        let mut gobo_shake_lut = [false; 256];
        let gobo_center_lut: Vec<u8> = if pf.gobos.is_empty() {
            for b in 0..=255u8 {
                gobo_slot_lut[b as usize] = ((usize::from(b) + 8).div_euclid(16)) as u16;
            }
            Vec::new()
        } else {
            for b in 0..=255u8 {
                if let Some((idx, s)) = pf.gobos.iter().enumerate().find(|(_, g)| (g.from..=g.to).contains(&b)) {
                    gobo_slot_lut[b as usize] = idx as u16;
                    if has_gobo && s.gobo != "scroll" && s.gobo != "open" && s.shake {
                        gobo_shake_lut[b as usize] = true;
                    }
                }
            }
            pf.gobos.iter().map(|g| g.from + (g.to - g.from) / 2).collect()
        };

        let mut prism_on_lut = [false; 256];
        if pf.prism_on.is_empty() {
            for b in 21..=255usize {
                prism_on_lut[b] = true;
            }
        } else {
            for b in 0..=255u8 {
                prism_on_lut[b as usize] = pf.prism_on.iter().any(|r| (r[0]..=r[1]).contains(&b));
            }
        }

        let c = &pf.physics;
        let pan_bounds = travel(&c.pan_functions, pf.pan);
        let tilt_bounds = travel(&c.tilt_functions, pf.tilt);
        let eff_pan_speed = pf.effective_pan_speed();
        let eff_tilt_speed = pf.effective_tilt_speed();

        let mut wheel_hash = 0xcbf2_9ce4_8422_2325u64;
        wheel_hash = fnv_mix(wheel_hash, pf.wheel.len() as u64);
        for &(val, rgb) in &pf.wheel {
            let packed = (val as u64)
                | ((rgb[0] as u64) << 8)
                | ((rgb[1] as u64) << 16)
                | ((rgb[2] as u64) << 24);
            wheel_hash = fnv_mix(wheel_hash, packed);
        }

        let mut stamp = 0xcbf2_9ce4_8422_2325u64;
        stamp = fnv_mix(stamp, wheel_hash);
        stamp = fnv_mix(stamp, pan_bounds[0].to_bits() as u64);
        stamp = fnv_mix(stamp, pan_bounds[1].to_bits() as u64);
        stamp = fnv_mix(stamp, tilt_bounds[0].to_bits() as u64);
        stamp = fnv_mix(stamp, tilt_bounds[1].to_bits() as u64);
        stamp = fnv_mix(stamp, eff_pan_speed.to_bits() as u64);
        stamp = fnv_mix(stamp, eff_tilt_speed.to_bits() as u64);
        stamp = fnv_mix(stamp, c.latency_ms.to_bits() as u64);
        stamp = fnv_mix(stamp, c.microstep_deg.to_bits() as u64);
        stamp = fnv_mix(stamp, c.resonance_hz.to_bits() as u64);
        stamp = fnv_mix(stamp, c.wheel_ms.to_bits() as u64);
        stamp = fnv_mix(stamp, c.dimmer_s.to_bits() as u64);
        stamp = fnv_mix(stamp, c.shutter_s.to_bits() as u64);
        stamp = fnv_mix(stamp, c.filter_s.to_bits() as u64);
        stamp = fnv_mix(stamp, c.strobe_hz[0].to_bits() as u64);
        stamp = fnv_mix(stamp, c.strobe_hz[1].to_bits() as u64);
        stamp = fnv_mix(stamp, c.duty.to_bits() as u64);
        let flags = (u64::from(has_gobo))
            | (u64::from(has_prism) << 1)
            | (u64::from(has_prism_rot) << 2)
            | (u64::from(has_gobo_rot) << 3)
            | (u64::from(has_cmy) << 4)
            | (u64::from(has_dimmer) << 5)
            | (u64::from(shutter_empty) << 6)
            | (u64::from(c.discharge) << 7)
            | (u64::from(c.index_gobo) << 8)
            | (u64::from(c.bidirectional_prism) << 9)
            | (u64::from(pf.is_effect()) << 10)
            | ((pf.gobos.len() as u64) << 16)
            | ((pf.shutter.len() as u64) << 32);
        stamp = fnv_mix(stamp, flags);

        Self {
            is_effect: pf.is_effect(),
            has_gobo,
            has_prism,
            has_prism_rot,
            has_gobo_rot,
            has_cmy,
            has_dimmer,
            has_macros_or_auto,
            strobe_ch,
            strobe_is_shutter,
            strobe_default,
            shutter_empty,
            shutter_open_mid,
            shutter_closed_mid,
            shutter_strobe_range,
            shutter_lut,
            shutter_special_lut,
            gobo_slot_lut,
            gobo_center_lut,
            gobo_shake_lut,
            prism_on_lut,
            pan_bounds,
            tilt_bounds,
            eff_pan_speed,
            eff_tilt_speed,
            macro_channels,
            wheel_hash,
            stamp,
        }
    }

    #[inline]
    fn shutter_byte(&self, p: &Program) -> u8 {
        let raw = (p.strobe.clamp(0.0, 1.0) * 255.0).round() as u8;
        if p.from_dmx {
            return raw;
        }
        let def = self.strobe_default;
        if let Some(spec) = &self.shutter_special_lut {
            if raw == def || spec[raw as usize] {
                raw
            } else if p.strobe > 0.01 {
                if let Some((from, to)) = self.shutter_strobe_range {
                    (from as f32 + to.saturating_sub(from) as f32 * p.strobe.clamp(0.0, 1.0)).round() as u8
                } else {
                    raw
                }
            } else if !self.has_dimmer && p.dim <= 0.001 {
                self.shutter_closed_mid.unwrap_or(def)
            } else {
                self.shutter_open_mid.unwrap_or(def)
            }
        } else if self.strobe_is_shutter && p.strobe <= 0.01 {
            def
        } else {
            raw
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Shutter {
    open: bool,
    phase: f64,
    cycle: u32,
}
#[inline]
fn shutter_level_lut(f: &Fixture, lut: &ProfilePhysLut, p: &Program) -> f32 {
    if p.from_dmx || lut.shutter_empty {
        return p.strobe;
    }
    lut.strobe_ch.map_or(p.strobe, |i| {
        f.channels
            .get(&i)
            .copied()
            .unwrap_or_else(|| lut.shutter_byte(p)) as f32
            / 255.
    })
}
impl Shutter {
    #[cfg(test)]
    fn advance(
        &mut self,
        p: &Profile,
        level: f32,
        id: u32,
        edge: impl FnMut(f64, bool),
    ) -> f32 {
        self.interval(p, level, id, 1./HZ, edge)
    }
    fn advance_lut(
        &mut self,
        p: &Profile,
        lut: &ProfilePhysLut,
        level: f32,
        id: u32,
        mut edge: impl FnMut(f64, bool),
    ) -> (f32, bool) {
        let mut set = |t, open| {
            if self.open != open {
                self.open = open;
                edge(t, open);
            }
        };
        let b = (level * 255.).round() as u8;
        let (mode, u) = if let Some(table) = &lut.shutter_lut {
            table[b as usize]
        } else if b > 10 {
            (ShutterMode::Strobe, level)
        } else {
            (ShutterMode::Open, 0.)
        };
        match mode {
            ShutterMode::Closed => {
                set(0., false);
                return (0., true);
            }
            ShutterMode::Open => {
                set(0., true);
                return (1., true);
            }
            _ => {}
        }
        let [a, z] = p.physics.strobe_hz;
        let hz = f64::from(a + (z - a) * u);
        if hz <= 0. {
            set(0., true);
            return (1., true);
        }
        let d = f64::from(p.physics.duty);
        let integral = |x: f64| match mode {
            ShutterMode::PulseUp => x * x * 0.5,
            ShutterMode::PulseDown => x - x * x * 0.5,
            _ => x.min(d),
        };
        let seconds = 1. / HZ;
        let mut left = seconds;
        let mut energy = 0.;
        while left > 1e-12 {
            let rate = if mode == ShutterMode::Random {
                let mut s = self.cycle.wrapping_add(id.wrapping_mul(747796405));
                s = (s ^ (s >> 16)).wrapping_mul(2246822519);
                hz * (0.5 + s as f64 / u32::MAX as f64)
            } else {
                hz
            };
            let dt = left.min((1. - self.phase) / rate);
            let end = (self.phase + dt * rate).min(1.);
            let elapsed = seconds - left;
            if matches!(mode, ShutterMode::Strobe | ShutterMode::Random) {
                set(elapsed, self.phase < d);
                if self.phase < d && end >= d {
                    set(elapsed + (d - self.phase) / rate, false);
                }
            } else {
                set(elapsed, true);
            }
            energy += (integral(end) - integral(self.phase)) / rate;
            left -= dt;
            self.phase = end;
            if end >= 1. - 1e-12 {
                self.phase = 0.;
                self.cycle = self.cycle.wrapping_add(1);
            }
        }
        ((energy / seconds).clamp(0., 1.) as f32, false)
    }
    fn interval(&mut self,p:&Profile,level:f32,id:u32,seconds:f64,mut edge:impl FnMut(f64,bool))->f32{
        let mut set = |t, open| {
            if self.open != open {
                self.open = open;
                edge(t, open);
            }
        };
        let b = (level * 255.).round() as u8;
        let (mode, u) = if let Some(r) = p.shutter.iter().find(|r| (r.from..=r.to).contains(&b)) {
            (r.kind, (b - r.from) as f32 / (r.to - r.from).max(1) as f32)
        } else if p.shutter.is_empty() && b > 10 {
            (ShutterMode::Strobe, level)
        } else {
            (ShutterMode::Open, 0.)
        };
        match mode {
            ShutterMode::Closed => {
                set(0., false);
                return 0.;
            }
            ShutterMode::Open => {
                set(0., true);
                return 1.;
            }
            _ => {}
        }
        let [a, z] = p.physics.strobe_hz;
        let hz = f64::from(a + (z - a) * u);
        if hz <= 0. {
            set(0., true);
            return 1.;
        }
        let d = f64::from(p.physics.duty);
        let integral = |x: f64| match mode {
            ShutterMode::PulseUp => x * x * 0.5,
            ShutterMode::PulseDown => x - x * x * 0.5,
            _ => x.min(d),
        };
        let mut left = seconds;
        let mut energy = 0.;
        while left > 1e-12 {
            let rate = if mode == ShutterMode::Random {
                let mut s = self.cycle.wrapping_add(id.wrapping_mul(747796405));
                s = (s ^ (s >> 16)).wrapping_mul(2246822519);
                hz * (0.5 + s as f64 / u32::MAX as f64)
            } else {
                hz
            };
            let dt = left.min((1. - self.phase) / rate);
            let end = (self.phase + dt * rate).min(1.);
            let elapsed = seconds - left;
            if matches!(mode, ShutterMode::Strobe | ShutterMode::Random) {
                set(elapsed, self.phase < d);
                if self.phase < d && end >= d {
                    set(elapsed + (d - self.phase) / rate, false);
                }
            } else {
                set(elapsed, true);
            }
            // Exact time area even when a pulse begins and ends between UI frames.
            energy += (integral(end) - integral(self.phase)) / rate;
            left -= dt;
            self.phase = end;
            if end >= 1. - 1e-12 {
                self.phase = 0.;
                self.cycle = self.cycle.wrapping_add(1);
            }
        }
        (energy / seconds).clamp(0., 1.) as f32
    }
}

#[inline]
fn fixture_config_stamp(f: &Fixture, lut_stamp: u64) -> u64 {
    let mut h = lut_stamp;
    h = fnv_mix(h, f.pan_offset.to_bits() as u64);
    h = fnv_mix(h, f.tilt_offset.to_bits() as u64);
    if let Some([a, b]) = f.pan_limit {
        h = fnv_mix(h, 1 | ((a.to_bits() as u64) << 1) ^ ((b.to_bits() as u64) << 32));
    }
    if let Some([a, b]) = f.tilt_limit {
        h = fnv_mix(h, 2 | ((a.to_bits() as u64) << 2) ^ ((b.to_bits() as u64) << 33));
    }
    let flags = u64::from(f.invert_pan)
        | (u64::from(f.invert_tilt) << 1)
        | (u64::from(f.swap_pan_tilt) << 2)
        | (u64::from(f.blackout_gobo_jump) << 3)
        | (u64::from(f.blackout_color_jump) << 4)
        | ((f.dimmer_curve as u64) << 5);
    fnv_mix(h, flags)
}

#[derive(Clone, Debug)]
struct FixturePhysics {
    initialized: bool,
    pan: Axis,
    tilt: Axis,
    actual: Program,
    delayed: VecDeque<Program>,
    shutter: Shutter,
    shutter_start: Shutter,
    shutter_level: f32,
    flux: f32,
    previous_angles: [f32;2],
    spin: [f32;2],
    zoom: f32,
    iris: f32,
    focus: f32,
    frost: f32,
    gobo: f32,
    slot: Option<f32>,
    color: Option<f32>,
    prism: f32,
    exposure: f32,
    thermal: f32,
    powered: bool,
    arc: bool,
    off_time: f32,
    strike_time: f32,
    dimmer: f32,
    blade:f32,
    wave_slot:u8,
    filters: [f32;5],
    heat: f32,
    phase: optics::Phase,
    last_wheel: (u64, [u8; 3], usize),
    settled: bool,
    last_target: Program,
    last_shutter_level: f32,
    last_settle_flag: bool,
    last_config_stamp: u64,
}
impl FixturePhysics {
    fn uninit() -> Self {
        let mut s = Self::at(Program::default());
        s.initialized = false;
        s
    }
    fn at(p: Program) -> Self {
        Self {
            initialized: true,
            pan: Axis::at(p.pan),
            tilt: Axis::at(p.tilt),
            actual: p,
            delayed: VecDeque::new(),
            shutter: Shutter::default(),
            shutter_start: Shutter::default(),
            shutter_level: 0.,
            flux: 0.,
            previous_angles: [p.pan,p.tilt],
            spin: [0.;2],
            zoom: p.zoom,
            iris: p.iris as f32,
            focus: p.focus as f32,
            frost: p.frost as f32,
            gobo: p.gobo as f32,
            slot: None,
            color: None,
            prism: if p.prism > 20 { 1. } else { 0. },
            exposure: 0.,
            thermal: p.dim,
            powered: true,
            arc: true,
            off_time: 0.,
            strike_time: 0.,
            dimmer: p.dim,
            blade:1.,
            wave_slot:p.gobo,
            filters: [p.rgb[0],p.rgb[1],p.rgb[2],p.cto,p.ctb].map(f32::from),
            heat: 1.,
            phase: Default::default(),
            last_wheel: (0, [0; 3], 0),
            settled: false,
            last_target: p,
            last_shutter_level: f32::NAN,
            last_settle_flag: false,
            last_config_stamp: 0,
        }
    }
    fn step(
        &mut self,
        f: &Fixture,
        pf: &Profile,
        lut: &ProfilePhysLut,
        mut p: Program,
        tick: u64,
        settle: bool,
        edges: &mut Vec<(f64, u32, bool)>,
    ) -> bool {
        let orig_p = p;
        let cfg_stamp = fixture_config_stamp(f, lut.stamp);
        if self.settled
            && settle == self.last_settle_flag
            && cfg_stamp == self.last_config_stamp
            && orig_p == self.last_target
            && (!lut.has_macros_or_auto || f.channels.is_empty())
        {
            let level = shutter_level_lut(f, lut, &orig_p);
            if level.to_bits() == self.last_shutter_level.to_bits() {
                self.previous_angles = [self.actual.pan, self.actual.tilt];
                return false;
            }
        }
        self.previous_angles=[self.actual.pan,self.actual.tilt];
        let time = (tick-1) as f32 * H;
        let c = &pf.physics;
        let delay = (f64::from(c.latency_ms) * HZ / 1000.).ceil() as usize;
        let mut busy = false;
        if p.signal_lost {
            self.delayed.clear();
            p.pan=self.pan.q;
            p.tilt=self.tilt.q;
            p.strobe=0.;
        } else if delay > 0 {
            self.delayed.push_back(p);
            if self.delayed.len() <= delay {
                p=if p.from_dmx{Program{dim:0.,from_dmx:true,..f.home}}else{f.home};
                busy=true;
            } else {
                while self.delayed.len() > delay + 1 {
                    self.delayed.pop_front();
                }
                p = self.delayed.pop_front().unwrap();
                busy = self.delayed.iter().any(|target| *target != p);
            }
        } else {
            self.delayed.clear();
        }
        if lut.has_macros_or_auto {
            let b = if p.device_macro != 0 {
                p.device_macro
            } else if f.channels.is_empty() {
                0
            } else {
                lut.macro_channels
                    .iter()
                    .find_map(|&i| f.channels.get(&i).copied().filter(|&v| v != 0))
                    .unwrap_or(0)
            };
            if b != 0 {
                if let Some((pan, tilt, col)) = optics::eval_device_macro(pf, b, time) {
                    p.pan += pan;
                    p.tilt += tilt;
                    if p.rgb == [255; 3] {
                        p.rgb = col;
                    }
                    busy = true;
                }
            }
        }
        let mut u = p.pt_speed as f32 / 255.;
        if c.reversed_speed {
            u = 1. - u;
        }
        let speed=|max:f32,range:f32|{
            if c.speed_ranges.is_empty(){return max*(1.-u*(1.-c.speed_floor))}
            let Some(r)=c.speed_ranges.iter().find(|r|(r.from..=r.to).contains(&p.pt_speed)) else{return max};
            let x=f32::from(p.pt_speed-r.from)/f32::from((r.to-r.from).max(1));
            let v=r.values[0]+x*(r.values[1]-r.values[0]);
            match r.mode{
                SpeedMode::Tracking=>max,
                SpeedMode::DegreesPerSecond=>max.min(v),
                SpeedMode::FullTravelSeconds=>max.min(range/v),
            }
        };
        let pan = limits(lut.pan_bounds, f.pan_limit, f.pan_offset, f.invert_pan);
        let tilt = limits(lut.tilt_bounds, f.tilt_limit, f.tilt_offset, f.invert_tilt);
        let (a, b) = if f.swap_pan_tilt {
            (&mut self.tilt, &mut self.pan)
        } else {
            (&mut self.pan, &mut self.tilt)
        };
        busy |= a.step(
            if f.swap_pan_tilt { p.tilt } else { p.pan },
            pan,
            speed(lut.eff_pan_speed,pf.pan),
            c.pan_ramp_s,
            c,
            settle,
            H,
        );
        busy |= b.step(
            if f.swap_pan_tilt { p.pan } else { p.tilt },
            tilt,
            speed(lut.eff_tilt_speed,pf.tilt),
            c.tilt_ramp_s,
            c,
            settle,
            H,
        );
        p.pan = self.pan.x;
        p.tilt = self.tilt.x;
        let wheel = H * 1000. / c.wheel_ms;
        let mut transit = |current: &mut f32, target: f32, step: f32| {
            *current = towards(*current, target, step);
            busy |= (*current - target).abs() > 1e-5;
            *current
        };
        p.zoom = transit(&mut self.zoom, p.zoom, H / c.zoom_s);
        p.iris = transit(&mut self.iris, p.iris as f32, 255. * H / c.iris_s).round() as u8;
        p.focus = transit(&mut self.focus, p.focus as f32, 255. * H / c.focus_s).round() as u8;
        p.frost = transit(&mut self.frost, p.frost as f32, 255. * H / c.frost_s).round() as u8;
        if c.filter_s>0. {
            let cmy = lut.has_cmy;
            for (i,byte) in p.rgb.iter_mut().chain([&mut p.cto,&mut p.ctb]).enumerate(){
                if i>=3 || cmy{*byte=transit(&mut self.filters[i],f32::from(*byte),255.*H/c.filter_s).round() as u8;}
            }
        }
        let mut gobo_moving=false;
        if lut.has_gobo || self.gobo!=p.gobo as f32 {
            let slot=|byte:u8| {
                let idx = lut.gobo_slot_lut[byte as usize];
                (idx != u16::MAX).then_some(idx as usize)
            };
            let center=|i:usize| lut.gobo_center_lut.get(i).copied().unwrap_or_else(|| (i*16).min(255) as u8);
            if !p.from_dmx && p.fx==27 && p.wave_attr==16 {
                let edge=if p.gobo>self.wave_slot{p.gobo.saturating_sub(1)}else{p.gobo.saturating_add(1)};
                if slot(edge)==slot(self.wave_slot) && slot(p.gobo)!=slot(edge){p.gobo=self.wave_slot;}
            }
            self.wave_slot=p.gobo;
            if let Some(target)=slot(p.gobo) {
                let start=slot(self.gobo as u8).unwrap_or(target);
                let q=transit(self.slot.get_or_insert(start as f32),target as f32,wheel);
                gobo_moving=q!=target as f32;
                if gobo_moving{
                    let a=center(q.floor() as usize);
                    let b=center(q.ceil() as usize);
                    let t=q.fract();
                    p.gobo=(a as f32+(b as f32-a as f32)*t).round() as u8;
                    if t>0.001 && t<0.999 {p.gobo_transit=Some((a,b,t));}
                }
            }else{self.slot=None;}
            self.gobo=p.gobo as f32;
        }
        let prism = if !p.from_dmx && p.fx==27 && p.wave_attr==18 && pf.prism_on.is_empty() && (20..=21).contains(&p.prism){
            let held=self.actual.prism>20;
            p.prism=self.actual.prism;
            held
        } else {
            lut.prism_on_lut[p.prism as usize]
        };
        let insert = transit(&mut self.prism, if prism { 1. } else { 0. }, wheel);
        p.prism_mix = Some(insert);
        if pf.wheel.len() > 1 {
            let i = if self.last_wheel.0 == lut.wheel_hash && self.last_wheel.1 == p.rgb && self.last_wheel.2 < pf.wheel.len() {
                self.last_wheel.2
            } else {
                let found = pf
                    .wheel
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, (_, col))| {
                        col[0].abs_diff(p.rgb[0]) as u16
                            + col[1].abs_diff(p.rgb[1]) as u16
                            + col[2].abs_diff(p.rgb[2]) as u16
                    })
                    .unwrap()
                    .0;
                self.last_wheel = (lut.wheel_hash, p.rgb, found);
                found
            };
            let q = transit(self.color.get_or_insert(i as f32), i as f32, wheel);
            if (q - i as f32).abs() > 0.001 {
                let k = (q.floor() as usize).min(pf.wheel.len() - 1);
                p.rgb = pf.wheel[k].1;
                p.color_secondary = Some(pf.wheel[(k + 1).min(pf.wheel.len() - 1)].1);
                p.color_split = q.fract();
            }
        }
        let gobo_shake = lut.has_gobo && lut.gobo_shake_lut[p.gobo as usize];
        let o_prism = lut.has_prism && if let Some(mix) = p.prism_mix { mix > 0. } else { lut.prism_on_lut[p.prism as usize] };
        let prism_angle = p.prism_angle.filter(|v| v.is_finite()).map(|v| v.rem_euclid(360.).to_radians());
        let mut prism_spin = if prism_angle.is_some() {
            0.
        } else if !lut.has_prism_rot || p.prism_rot < 10 {
            if o_prism { 0.15 } else { 0. }
        } else if c.bidirectional_prism {
            (p.prism_rot as f32 - 128.) / 127. * 1.5
        } else {
            p.prism_rot as f32 / 255. * 1.5
        };
        let mut gobo_spin = if c.index_gobo || !lut.has_gobo_rot || p.gobo_rot < 10 {
            0.
        } else {
            (p.gobo_rot as f32 - 128.) / 127.
        };
        for (speed,goal) in self.spin.iter_mut().zip([&mut gobo_spin,&mut prism_spin]){
            *speed=towards(*speed,*goal,wheel);
            busy |= *speed!=*goal;
            *goal=*speed;
        }
        let phase_optics = optics::Optics {
            gobo: None,
            shake: gobo_shake,
            gobo_spin,
            prism: o_prism,
            prism_rays: 0,
            prism_spread: 0.,
            prism_angle,
            prism_spin,
            frost: 0.,
            zoom: None,
            iris: 1.,
            focus: 0.5,
            cto: 0.,
            beam_deg: 0.,
            field_deg: 0.,
            lumens: 0.,
            color_split: 0.,
            color_secondary: None,
            shutter_blades: [0.; 4],
            shutter_rot: 0.,
        };
        self.phase.advance(phase_optics, H, true);
        if p.animation != 0 {
            self.phase.animation = (self.phase.animation + H * (p.animation as f32 - 128.) / 32.)
                .rem_euclid(std::f32::consts::TAU);
        }
        if c.index_gobo {
            let tau = std::f32::consts::TAU;
            let delta = (p.gobo_rot as f32 * tau / 255. - self.phase.gobo + tau * 0.5)
                .rem_euclid(tau)
                - tau * 0.5;
            let limit = wheel * tau / pf.gobos.len().max(1) as f32;
            self.phase.gobo = (self.phase.gobo + delta.clamp(-limit, limit)).rem_euclid(tau);
            busy |= delta.abs() > limit;
        }
        busy |= p.strobe != 0.
            || gobo_shake
            || gobo_spin != 0.
            || (o_prism && prism_spin != 0.)
            || p.animation != 0;
        let level = shutter_level_lut(f, lut, &p);
        let d = if p.from_dmx {
            p.dim
        } else {
            f.dimmer_curve.apply(p.dim)
        };
        let d=if c.dimmer_s>0.{
            self.dimmer=towards(self.dimmer,d,H/c.dimmer_s);
            busy|=self.dimmer!=d;
            self.dimmer
        }else{d};
        if c.discharge {
            if let Some(on) = p.lamp_power {
                self.powered = on;
            }
            if !self.powered{
                self.arc=false;
                self.strike_time=0.;
            }
            if !self.arc{
                self.off_time+=H;
                if self.powered && self.off_time>=c.restrike_s{
                    self.strike_time+=H;
                    self.arc=self.strike_time>=c.strike_s;
                }
                busy |= self.powered;
            }
            if self.arc {self.off_time=0.;}
            let (eq, tau) = if self.arc {
                (1., c.warm_s)
            } else {
                (0., c.cool_s)
            };
            self.heat += (eq - self.heat) * (1. - (-H / tau).exp());
            busy |= (eq - self.heat).abs() > 0.001;
            p.dim = if self.arc { d * self.heat } else { 0. };
        } else if f.dimmer_curve == DimmerCurve::Halogen {
            let tau = if d >= self.thermal { 0.045 } else { 0.14 };
            self.thermal += (d - self.thermal) * (1. - (-H / tau).exp());
            p.dim = self.thermal;
            busy |= (d - p.dim).abs() > 0.001;
            let warm = ((0.35 - p.dim) / 0.35).clamp(0., 1.);
            p.rgb[1] = (p.rgb[1] as f32 * (1. - 0.24 * warm)).round() as u8;
            p.rgb[2] = (p.rgb[2] as f32 * (1. - 0.58 * warm)).round() as u8;
        } else {
            p.dim = d;
        }
        if (f.blackout_gobo_jump && gobo_moving)
            || (f.blackout_color_jump && self.color.is_some_and(|q|q.fract()!=0.)) {p.dim=0.;}
        if p.signal_lost{p.dim=0.;}
        self.flux=p.dim;
        self.shutter_start=self.shutter.clone();
        self.shutter_level=level;
        let edges_before = edges.len();
        let (gate, shutter_static) = self.shutter.advance_lut(pf, lut, level, f.id, |offset, on| {
            edges.push(((tick - 1) as f64 / HZ + offset, f.id, on))
        });
        let emitted_edge = edges.len() != edges_before;
        if c.shutter_s>0. {
            let previous=self.blade;
            self.blade=towards(previous,gate,H/c.shutter_s);
            busy |= self.blade!=gate;
            p.dim*=(previous+self.blade)*0.5;
        }else{
            self.blade=gate;
            p.dim*=gate;
        }
        self.actual = p;
        let thermal_done = (!c.discharge || (1.0 - self.heat).abs() < 1e-6)
            && (f.dimmer_curve != DimmerCurve::Halogen || (d - self.thermal).abs() < 1e-6);
        self.settled = !busy
            && shutter_static
            && !emitted_edge
            && self.arc
            && (!c.discharge || self.powered)
            && thermal_done
            && self.previous_angles == [self.actual.pan, self.actual.tilt]
            && (!lut.has_macros_or_auto || f.channels.is_empty());
        self.last_target = orig_p;
        self.last_shutter_level = level;
        self.last_settle_flag = settle;
        self.last_config_stamp = cfg_stamp;
        busy
    }
}

#[derive(Clone, Debug, Default)]
pub struct PhysicsEngine {
    ids: Vec<u32>,
    states: Vec<FixturePhysics>,
    ids_sorted: bool,
    ticks: u64,
    fraction: f64,
    /// Sub-tick binary shutter transitions in the most recent batch, before dimming.
    pub edges: Vec<(f64, u32, bool)>,
    pub busy: bool,
}
impl PhysicsEngine {
    #[inline]
    fn find_slot(&self, id: u32) -> Option<usize> {
        if self.ids_sorted {
            self.ids.binary_search(&id).ok()
        } else {
            self.ids.iter().position(|&x| x == id)
        }
    }
    #[cfg(test)]
    fn state(&self, id: u32) -> Option<&FixturePhysics> {
        self.find_slot(id).map(|i| &self.states[i])
    }
    fn sync_fixtures(&mut self, fixtures: &[Fixture]) {
        if self.ids.len() == fixtures.len()
            && self.ids.iter().zip(fixtures).all(|(&id, f)| id == f.id)
        {
            return;
        }
        let old_ids = std::mem::take(&mut self.ids);
        let old_states = std::mem::take(&mut self.states);
        let mut by_id: BTreeMap<u32, FixturePhysics> =
            old_ids.into_iter().zip(old_states).collect();
        self.ids.reserve(fixtures.len());
        self.states.reserve(fixtures.len());
        for f in fixtures {
            self.ids.push(f.id);
            self.states.push(
                by_id
                    .remove(&f.id)
                    .unwrap_or_else(FixturePhysics::uninit),
            );
        }
        self.ids_sorted = self.ids.windows(2).all(|w| w[0] < w[1]);
    }
    pub fn snap(&mut self, targets: &Looks) {
        *self = Self::default();
        self.ids.reserve(targets.len());
        self.states.reserve(targets.len());
        for (&id, &p) in targets {
            self.ids.push(id);
            self.states.push(FixturePhysics::at(p));
        }
        self.ids_sorted = true;
    }
    pub fn lamp(&mut self, id: u32, on: bool) {
        if let Some(i) = self.find_slot(id) {
            self.states[i].powered = on;
            self.states[i].settled = false;
        }
    }
    /// Integrate only the requested part of the last tick, without advancing replay.
    #[cfg(target_os="macos")]
    pub fn camera_sample(&self, pf:&Profile, id:u32, p:&mut Program, start:f64, end:f64){
        let Some(i)=self.find_slot(id) else{return};
        let s=&self.states[i];
        if !s.initialized || pf.is_effect(){return}
        let t=((start+end)*0.5) as f32;
        p.pan=s.previous_angles[0]+(s.actual.pan-s.previous_angles[0])*t;
        p.tilt=s.previous_angles[1]+(s.actual.tilt-s.previous_angles[1])*t;
        if pf.physics.shutter_s>0. || p.dim==0. || start==0. && end==1. {return}
        let mut shutter=s.shutter_start.clone();
        if start>0.{shutter.interval(pf,s.shutter_level,id,start/HZ,|_,_|{});}
        p.dim=s.flux*shutter.interval(pf,s.shutter_level,id,(end-start)/HZ,|_,_|{});
    }
    pub fn expose_live(&self, out: &mut Looks) {
        for (&id, p) in out {
            if p.strobe > 0. {
                if let Some(i) = self.find_slot(id) {
                    if self.states[i].initialized {
                        p.dim = self.states[i].exposure;
                    }
                }
            }
        }
    }
    /// Advance exactly one 240 Hz tick using flat fixture-indexed buffers (zero BTreeMap allocations).
    pub(crate) fn step_flat(
        &mut self,
        show: &Show,
        luts: &[ProfilePhysLut],
        targets: &[Program],
        out_actual: &mut Vec<Program>,
        out_phases: &mut Vec<optics::Phase>,
        settle: bool,
    ) {
        self.edges.clear();
        self.sync_fixtures(&show.fixtures);
        self.ticks += 1;
        self.busy = false;
        let count = show.fixtures.len();
        out_actual.clear();
        out_actual.reserve(count);
        out_phases.clear();
        out_phases.reserve(count);
        for (idx, f) in show.fixtures.iter().enumerate() {
            let p = targets.get(idx).copied().unwrap_or(f.home);
            let Some(pf) = show.profiles.get(f.profile) else {
                out_actual.push(p);
                out_phases.push(optics::Phase::default());
                continue;
            };
            let lut = &luts[f.profile];
            let s = &mut self.states[idx];
            if !s.initialized {
                *s = FixturePhysics::at(if pf.physics.latency_ms <= 0. {
                    p
                } else if p.from_dmx {
                    Program { dim: 0., from_dmx: true, ..f.home }
                } else {
                    f.home
                });
            }
            if lut.is_effect {
                s.actual = p;
                s.settled = false;
            } else {
                self.busy |= s.step(f, pf, lut, p, self.ticks, settle, &mut self.edges);
            }
            s.exposure = s.actual.dim;
            out_actual.push(s.actual);
            out_phases.push(s.phase);
        }
    }
    /// Advance `dt` seconds using a flat fixture-indexed sample buffer, writing `out` and `phases` once on the final tick.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance_flat(
        &mut self,
        show: &Show,
        dt: f32,
        settle: bool,
        mut sample: impl FnMut(f32, &mut Vec<Program>),
        target_buf: &mut Vec<Program>,
        out: &mut Looks,
        phases: &mut optics::Phases,
    ) {
        self.edges.clear();
        self.sync_fixtures(&show.fixtures);
        let luts: Vec<ProfilePhysLut> = show
            .profiles
            .iter()
            .map(ProfilePhysLut::from_profile)
            .collect();
        if dt.is_finite() && dt > 0. {
            self.fraction += f64::from(dt) * HZ;
        }
        // Allow sub-microsecond rounding at a cue boundary represented in f32.
        let n = (self.fraction + 1e-4).floor().max(0.) as u64;
        self.fraction -= n as f64;
        for i in 0..n.max(1) {
            let back = ((n.saturating_sub(i + 1) as f64 + self.fraction) / HZ) as f32;
            sample(back, target_buf);
            self.busy = false;
            if n > 0 {
                self.ticks += 1;
            }
            for (idx, f) in show.fixtures.iter().enumerate() {
                let Some(pf) = show.profiles.get(f.profile) else {
                    continue;
                };
                let lut = &luts[f.profile];
                let p = target_buf.get(idx).copied().unwrap_or(f.home);
                let s = &mut self.states[idx];
                if !s.initialized {
                    *s = FixturePhysics::at(if pf.physics.latency_ms <= 0. {
                        p
                    } else if p.from_dmx {
                        Program { dim: 0., from_dmx: true, ..f.home }
                    } else {
                        f.home
                    });
                }
                if lut.is_effect {
                    s.actual = p;
                    s.settled = false;
                } else if n > 0 {
                    self.busy |= s.step(f, pf, lut, p, self.ticks, settle, &mut self.edges);
                } else {
                    self.busy |= p != s.actual;
                }
                if n > 0 {
                    if i == 0 {
                        s.exposure = 0.;
                    }
                    s.exposure += s.actual.dim / n as f32;
                } else if self.ticks == 0 {
                    s.exposure = s.actual.dim;
                    let raw = (shutter_level_lut(f, lut, &p) * 255.).round() as u8;
                    if let Some(table) = &lut.shutter_lut {
                        if table[raw as usize].0 == ShutterMode::Closed {
                            s.actual.dim = 0.;
                            s.exposure = 0.;
                        }
                    }
                }
            }
        }
        // Write final live state & phases in-place when keys align, avoiding BTreeMap rebuilds.
        let can_zip = self.ids_sorted
            && out.len() == show.fixtures.len()
            && phases.len() == show.fixtures.len();
        let mut zipped = false;
        if can_zip {
            let mut ok = true;
            for ((&k, dst), (&fid, s)) in out.iter_mut().zip(self.ids.iter().zip(&self.states)) {
                if k == fid {
                    *dst = s.actual;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                for ((&k, dst), (&fid, s)) in phases.iter_mut().zip(self.ids.iter().zip(&self.states)) {
                    if k == fid {
                        *dst = s.phase;
                    } else {
                        ok = false;
                        break;
                    }
                }
            }
            zipped = ok;
        }
        if !zipped {
            out.clear();
            phases.clear();
            for (idx, f) in show.fixtures.iter().enumerate() {
                if show.profiles.get(f.profile).is_some() {
                    let s = &self.states[idx];
                    out.insert(f.id, s.actual);
                    phases.insert(f.id, s.phase);
                }
            }
        }
    }
    #[allow(dead_code)]
    pub fn advance(
        &mut self,
        show: &Show,
        dt: f32,
        settle: bool,
        mut sample: impl FnMut(f32) -> Looks,
        phases: &mut optics::Phases,
    ) -> Looks {
        let mut out = Looks::new();
        let mut target_buf = Vec::with_capacity(show.fixtures.len());
        self.advance_flat(
            show,
            dt,
            settle,
            |back, buf| {
                let targets = sample(back);
                buf.clear();
                buf.extend(
                    show.fixtures
                        .iter()
                        .map(|f| targets.get(&f.id).copied().unwrap_or(f.home)),
                );
            },
            &mut target_buf,
            &mut out,
            phases,
        );
        out
    }
    #[cfg(test)]
    pub fn step(&mut self, show: &Show, targets: &Looks, dt: f32) -> Looks {
        self.advance(show, dt, true, |_| targets.clone(), &mut Default::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_motion_and_pulse_energy_at_three_display_rates() {
        let mut show = Show::default();
        let id = show.patch(0, "Test", 1, 1, 1, false).unwrap()[0];
        let c = &mut show.profiles[0].physics;
        c.strobe_hz = [17., 17.];
        c.duty = 0.015;
        c.latency_ms = 25.;
        c.microstep_deg = 0.02;
        let input = |angle| {
            Looks::from([(
                id,
                Program {
                    pan: angle,
                    strobe: 0.7,
                    ..Default::default()
                },
            )])
        };
        let run = |fps: u32| {
            let mut sim = PhysicsEngine::default();
            sim.snap(&input(0.));
            let mut values = vec![];
            let mut transitions = vec![];
            for n in 1..=fps {
                let p = sim.step(
                    &show,
                    &input(if n <= fps / 2 { 180. } else { -90. }),
                    1. / fps as f32,
                );
                transitions.extend_from_slice(&sim.edges);
                if n % (fps / 30) == 0 {
                    values.push((p[&id].pan, p[&id].dim));
                }
            }
            assert_eq!(sim.ticks, 240);
            assert!(transitions.len() >= 32);
            (values, transitions)
        };
        assert_eq!(run(30), run(60));
        assert_eq!(run(30), run(120));
        let mut shutter = Shutter::default();
        let e: f32 = (0..240)
            .map(|_| shutter.advance(&show.profiles[0], 0.7, id, |_, _| {}))
            .sum();
        assert!((e / 240. - 0.015).abs() < 1e-5);
    }

    #[test]
    fn discharge_restrike_cooldown_and_speed_table() {
        let mut show=Show::default();
        let id=show.patch(0,"Head",1,1,1,false).unwrap()[0];
        let c=&mut show.profiles[0].physics;
        c.discharge=true;
        c.cool_s=0.05;
        c.strike_s=0.05;
        c.restrike_s=0.2;
        c.warm_s=0.3;
        c.speed_ranges=vec![SpeedRange{from:20,to:80,mode:SpeedMode::DegreesPerSecond,values:[20.,50.]}];
        let mut engine=PhysicsEngine::default();
        engine.snap(&Looks::from([(id,Program::default())]));
        let targets=Looks::from([(id,Program{pan:180.,pt_speed:50,..Default::default()})]);
        engine.lamp(id,false);
        assert_eq!(engine.step(&show,&targets,0.1)[&id].dim,0.);
        engine.lamp(id,true);
        assert_eq!(engine.step(&show,&targets,0.13)[&id].dim,0.);
        let flux=engine.step(&show,&targets,0.04)[&id].dim;
        assert!(flux>0. && flux<0.2);
        assert!((engine.state(id).unwrap().pan.v-35.).abs()<0.01);
        assert!(engine.step(&show,&targets,1.)[&id].dim>0.9);
    }

    #[test]
    fn no_thermal_filter_on_discharge_shutter() {
        let mut show = Show::default();
        let id = show.patch(0, "Test", 1, 1, 1, false).unwrap()[0];
        show.profiles[0].physics.discharge = true;
        show.profiles[0].shutter = vec![
            ShutterRange {
                from: 0,
                to: 127,
                kind: ShutterMode::Closed,
            },
            ShutterRange {
                from: 128,
                to: 255,
                kind: ShutterMode::Open,
            },
        ];
        let mut sim = PhysicsEngine::default();
        let mut p = Looks::from([(id, Program::default())]);
        assert_eq!(sim.step(&show, &p, 0.2)[&id].dim, 0.);
        p.get_mut(&id).unwrap().strobe = 1.;
        assert_eq!(sim.step(&show, &p, H)[&id].dim, 1.);
        sim.lamp(id, false);
        assert_eq!(sim.step(&show, &p, 1.)[&id].dim, 0.);
        assert!(sim.state(id).unwrap().heat > 0.);
    }

    #[test]
    fn aim_paths_and_absolute_dmx_have_distinct_travel() {
        let dest = v(0.1, -0.8, 1.);
        let solve = |long| {
            aim_path(
                V::default(),
                dest,
                V::default(),
                540.,
                270.,
                -180.,
                0.,
                long,
            )
        };
        let (a, t) = solve(false);
        let (b, u) = solve(true);
        assert!((a + 180.).abs() < (b + 180.).abs());
        let mut show = Show::default();
        let id = show.patch(0, "Test", 1, 1, 1, false).unwrap()[0];
        let f = show.fixture(id).unwrap();
        let dir = |pan, tilt| {
            direction(
                f,
                Program {
                    pan,
                    tilt,
                    ..Default::default()
                },
            )
        };
        assert!((dir(a, t) - dir(b, u)).len() < 1e-4);
        let mut sim = PhysicsEngine::default();
        sim.snap(&Looks::from([(
            id,
            Program {
                pan: -200.,
                ..Default::default()
            },
        )]));
        let p = Looks::from([(
            id,
            Program {
                pan: 200.,
                ..Default::default()
            },
        )]);
        let x = sim.step(&show, &p, 0.1)[&id].pan;
        assert!(x > -200. && x < -150.);
        assert!((sim.step(&show, &p, 3.)[&id].pan - 200.).abs() < 0.01);
    }
    #[test]
    fn pan_converges_at_double_tick_and_reverses_without_teleport() {
        let mut c = Calibration::default();
        c.microstep_deg = 0.02;
        let run = |hz: usize| {
            let h = 1. / hz as f32;
            let mut axis = Axis::at(-90.);
            let mut last = 0;
            for i in 1..=hz * 3 {
                axis.step(90., [-270., 270.], 240., c.pan_ramp_s, &c, true, h);
                if (axis.x - 90.).abs() > 0.1 {
                    last = i;
                }
                assert!(axis.v.abs() <= 240.);
            }
            assert!((axis.x - 90.).abs() < 0.01);
            (last + 1) as f32 * h
        };
        let (a, b) = (run(240), run(480));
        println!("180° synthetic settle ±0.1°: {a:.5}s / {b:.5}s");
        assert!((a - b).abs() <= H + 1e-6);
        let mut axis = Axis::at(0.);
        for i in 0..1200 {
            let prev = axis.x;
            axis.step(
                if i % 500 < 250 { 500. } else { -500. },
                [-270., 270.],
                400.,
                c.pan_ramp_s,
                &c,
                true,
                H,
            );
            assert!(axis.x.abs() <= 270. && (axis.x - prev).abs() < 3.);
        }
    }
    #[test]
    fn pulse_area_random_seed_and_short_flashes() {
        let mut pf = Profile::new("Synthetic", "Beam", "shutter");
        pf.physics.strobe_hz = [10., 10.];
        pf.physics.duty = 0.01;
        let run = |mode, id| {
            let mut pf = pf.clone();
            pf.shutter = vec![ShutterRange {
                from: 0,
                to: 255,
                kind: mode,
            }];
            let mut shutter = Shutter::default();
            let mut edges = vec![];
            let area: f32 = (0..240)
                .map(|tick| {
                    shutter.advance(&pf, 0.5, id, |dt, on| {
                        edges.push((tick as f64 / HZ + dt, on));
                    })
                })
                .sum();
            (area / 240., edges)
        };
        let (area, edges) = run(ShutterMode::Strobe, 1);
        assert!((area - 0.01).abs() < 1e-6);
        assert_eq!(edges.len(), 20);
        assert!((edges[1].0 - edges[0].0 - 0.001).abs() < 1e-8);
        for mode in [ShutterMode::PulseUp, ShutterMode::PulseDown] {
            assert!((run(mode, 1).0 - 0.5).abs() < 1e-5);
        }
        assert_eq!(run(ShutterMode::Random, 1), run(ShutterMode::Random, 1));
        assert_ne!(run(ShutterMode::Random, 1), run(ShutterMode::Random, 2));
    }

    #[test]
    fn wheel_crosses_intermediate_slots_and_animation_reverses_continuously() {
        let mut s = Show::default();
        let mut p = Profile::new(
            "Synthetic",
            "Beam",
            "dimmer gobo colorWheel animation prism prismRotation",
        );
        p.physics.wheel_ms = 100.;
        p.wheel = vec![(0, [255, 0, 0]), (20, [0, 255, 0]), (40, [0, 0, 255])];
        s.profiles.push(p);
        let id = s
            .patch(s.profiles.len() - 1, "Wheel", 1, 1, 1, false)
            .unwrap()[0];
        let mut sim = PhysicsEngine::default();
        let mut looks = Looks::from([(
            id,
            Program {
                rgb: [255, 0, 0],
                ..Default::default()
            },
        )]);
        sim.step(&s, &looks, H);
        looks.insert(
            id,
            Program {
                rgb: [0, 0, 255],
                gobo: 48,
                animation: 192,
                prism: 180,
                ..Default::default()
            },
        );
        let a = sim.step(&s, &looks, 0.05)[&id];
        assert_eq!(a.gobo, 8);
        assert_eq!(a.color_secondary, Some([0, 255, 0]));
        assert!((a.color_split - 0.5).abs() < 1e-4);
        assert!((a.prism_mix.unwrap() - 0.5).abs() < 1e-4);
        let b = sim.step(&s, &looks, 0.05)[&id];
        assert_eq!(b.gobo, 16);
        let forward = sim.state(id).unwrap().phase.animation;
        looks.get_mut(&id).unwrap().animation = 64;
        sim.step(&s, &looks, H);
        assert!((forward - sim.state(id).unwrap().phase.animation - 2. * H).abs() < 1e-5);
        let last = sim.step(&s, &looks, 0.3)[&id];
        assert_eq!((last.gobo, last.rgb), (48, [0, 0, 255]));
    }

    #[test]
    fn channel_function_eval_encode_multi_byte_reversed_and_mode_master() {
        // 8-bit, 16-bit normal, 16-bit reversed [1,0], 24-bit, 32-bit
        let mut buf = [0u8; 8];
        let cf16_rev = ChannelFunction {
            offsets: vec![1, 0],
            name: "PanRev".into(),
            attribute: "Pan".into(),
            dmx_from: 0,
            dmx_to: 65_535,
            phys_from: Some(-270.0),
            phys_to: Some(270.0),
            ..Default::default()
        };
        let raw = encode_channel_function(&cf16_rev, 90.0, &mut buf).unwrap();
        assert_eq!(raw, 43_690);
        assert_eq!(buf[1], (raw >> 8) as u8);
        assert_eq!(buf[0], (raw & 0xff) as u8);
        let ev = eval_channel_function(&cf16_rev, &buf).unwrap();
        assert_eq!(ev.raw, 43_690);
        assert!((ev.physical.unwrap() - 90.0).abs() < 0.01);

        let cf24 = ChannelFunction {
            offsets: vec![2, 3, 4],
            name: "Dim24".into(),
            attribute: "Dimmer".into(),
            dmx_from: 0,
            dmx_to: 16_777_215,
            phys_from: Some(0.0),
            phys_to: Some(1.0),
            ..Default::default()
        };
        let raw24 = encode_channel_function(&cf24, 0.25, &mut buf).unwrap();
        let ev24 = eval_channel_function(&cf24, &buf).unwrap();
        assert_eq!(ev24.raw, raw24);
        assert!((ev24.physical.unwrap() - 0.25).abs() < 1e-6);

        let cf32 = ChannelFunction {
            offsets: vec![4, 5, 6, 7],
            name: "Pos32".into(),
            attribute: "XYZ_X".into(),
            dmx_from: 0,
            dmx_to: u32::MAX,
            phys_from: Some(-10.0),
            phys_to: Some(10.0),
            ..Default::default()
        };
        let raw32 = encode_channel_function(&cf32, 10.0, &mut buf).unwrap();
        assert_eq!(raw32, u32::MAX);
        assert!((eval_channel_function(&cf32, &buf).unwrap().physical.unwrap() - 10.0).abs() < 1e-5);

        // ModeMasterRule (16-bit master) + ChannelSet wheel_slot_index
        let mut dmx = [0u8; 4];
        let funcs = vec![
            ChannelFunction {
                offsets: vec![0],
                name: "GoboIndex".into(),
                attribute: "Gobo1".into(),
                dmx_from: 0,
                dmx_to: 255,
                mode_master: Some(ModeMasterRule { target_offsets: vec![1, 2], from: 0, to: 32_767 }),
                sets: vec![
                    ChannelSet { name: "Open".into(), dmx_from: 0, dmx_to: 15, wheel_slot_index: Some(1), ..Default::default() },
                    ChannelSet { name: "Dots".into(), dmx_from: 16, dmx_to: 31, wheel_slot_index: Some(2), ..Default::default() },
                ],
                ..Default::default()
            },
            ChannelFunction {
                offsets: vec![0],
                name: "GoboSpin".into(),
                attribute: "Gobo1".into(),
                dmx_from: 0,
                dmx_to: 255,
                phys_from: Some(-360.0),
                phys_to: Some(360.0),
                mode_master: Some(ModeMasterRule { target_offsets: vec![1, 2], from: 32_768, to: 65_535 }),
                ..Default::default()
            },
        ];
        dmx[0] = 20;
        write_dmx_multi(&mut dmx, &[1, 2], 10_000);
        let active1 = find_active_function(&funcs, &dmx, 0).unwrap();
        assert_eq!(active1.name, "GoboIndex");
        assert_eq!(eval_channel_function(active1, &dmx).unwrap().wheel_slot_index, Some(2));

        write_dmx_multi(&mut dmx, &[1, 2], 40_000);
        let active2 = find_active_function_for_attr(&funcs, &dmx, "gobo1").unwrap();
        assert_eq!(active2.name, "GoboSpin");
        encode_channel_functions_for_physical(&funcs, "Gobo1", 180.0, &mut dmx).unwrap();
        let ev_spin = eval_channel_function(active2, &dmx).unwrap();
        assert!((ev_spin.physical.unwrap() - 180.0).abs() < 2.0);
    }

    #[test]
    fn profile_phys_lut_and_settled_fast_path_match_exact() {
        for (_, pf) in optics::templates() {
            let lut = ProfilePhysLut::from_profile(&pf);
            let strobe_ch = pf.channels.iter().position(|a| a == "strobe" || a == "shutter");
            assert_eq!(lut.strobe_ch, strobe_ch);
            for strobe in [0.0f32, 0.01, 0.25, 0.5, 0.9, 1.0] {
                for dim in [0.0f32, 0.5, 1.0] {
                    let p = Program { strobe, dim, ..Default::default() };
                    if let Some(i) = strobe_ch {
                        assert_eq!(lut.shutter_byte(&p), pf.shutter_byte(i, &p), "shutter_byte mismatch for {}", pf.name);
                    }
                }
            }
        }
        let mut show = Show::default();
        let id = show.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
        let luts: Vec<ProfilePhysLut> = show.profiles.iter().map(ProfilePhysLut::from_profile).collect();
        let mut eng = PhysicsEngine::default();
        let mut actual = Vec::new();
        let mut phases = Vec::new();
        let target = Program { pan: 0.0, tilt: 0.0, dim: 0.8, rgb: [120, 200, 255], ..Default::default() };
        eng.step_flat(&show, &luts, &[target], &mut actual, &mut phases, true);
        eng.step_flat(&show, &luts, &[target], &mut actual, &mut phases, true);
        assert!(eng.state(id).unwrap().settled, "static fixture should settle and enable fast-path");
        let settled_actual = actual[0];
        eng.step_flat(&show, &luts, &[target], &mut actual, &mut phases, true);
        assert_eq!(actual[0], settled_actual);
        assert!(!eng.busy);
        let moved = Program { pan: 45.0, ..target };
        eng.step_flat(&show, &luts, &[moved], &mut actual, &mut phases, true);
        assert!(eng.busy, "changing target must immediately exit settled fast-path");
        assert!(!eng.state(id).unwrap().settled);
    }
}
