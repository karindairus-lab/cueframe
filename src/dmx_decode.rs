//! Reverse DMX-512 frame decoding (`Frames -> Looks`) and DMX-In universe merging
//! for real-time Art-Net / sACN / USB DMX visualization and external console control.
#![allow(dead_code)]

use crate::model::*;
use crate::output::Frames;

/// Visualizer-only input and replay stay dark until a universe has live data.
pub fn preview(show: &Show, frames: &Frames, fallback: &Looks) -> Looks {
    preview_with_pyro(show, frames, fallback, true)
}

/// Visualizer-only input and replay stay dark until a universe has live data, honoring `pyro_locked`.
pub fn preview_with_pyro(show: &Show, frames: &Frames, fallback: &Looks, pyro_locked: bool) -> Looks {
    let mut decoded = decode_frames(show, frames, fallback, pyro_locked);
    for f in &show.fixtures {
        if f.is_unpatched() || !frames.contains_key(&f.universe) {
            if let Some(p) = decoded.get_mut(&f.id) {
                p.dim = 0.;
                p.from_dmx = true;
                p.signal_lost = true;
            }
        }
    }
    decoded
}

/// Decodes multi-cell states for Visualizer-only / DMX-driven preview, honoring `pyro_locked`.
pub fn preview_cells(show: &Show, frames: &Frames, pyro_locked: bool) -> CellLooks {
    decode_cells(show, frames, pyro_locked)
}

/// Decodes both fixture-level `Looks` and multi-cell `CellLooks` from DMX frames.
pub fn decode_frames_with_cells(
    show: &Show,
    frames: &Frames,
    fallback: &Looks,
    pyro_locked: bool,
) -> (Looks, CellLooks) {
    (
        decode_frames(show, frames, fallback, pyro_locked),
        decode_cells(show, frames, pyro_locked),
    )
}

fn read_channel_slot(
    profile: &Profile,
    buf: &[u8; 512],
    base_idx: usize,
    idx: usize,
    pyro: Option<&PyroMask>,
) -> Option<u8> {
    if pyro.is_some_and(|m| m.channels.contains(&idx)) {
        return Some(0);
    }
    let b = *buf.get(base_idx + idx)?;
    let mut conditional = false;
    for &[channel, lo, hi, control, start, end] in &profile.mode_masters {
        if channel as usize != idx || !(lo..=hi).contains(&(b as u16)) {
            continue;
        }
        conditional = true;
        let controller = *buf.get(base_idx + control as usize)?;
        if (start..=end).contains(&(controller as u16)) {
            return Some(b);
        }
    }
    if conditional {
        return None;
    }
    if !profile.channel_functions.is_empty() {
        let ch_len = profile.channels.len().min(512usize.saturating_sub(base_idx));
        let fx_dmx = &buf[base_idx..base_idx + ch_len];
        let mut cf_conditional = false;
        let mut cf_matched = false;
        for cf in &profile.channel_functions {
            if !cf.offsets.contains(&(idx as u16)) {
                continue;
            }
            let Some(raw) = crate::physics::read_dmx_multi(fx_dmx, &cf.offsets) else {
                continue;
            };
            let (lo, hi) = if cf.dmx_from <= cf.dmx_to {
                (cf.dmx_from, cf.dmx_to)
            } else {
                (cf.dmx_to, cf.dmx_from)
            };
            if raw < lo || raw > hi {
                continue;
            }
            if let Some(mm) = &cf.mode_master {
                cf_conditional = true;
                if crate::physics::mode_master_active(mm, fx_dmx) {
                    cf_matched = true;
                    break;
                }
            } else {
                cf_matched = true;
                break;
            }
        }
        if cf_conditional && !cf_matched {
            return None;
        }
    }
    Some(b)
}

fn decode_axis_bytes(
    coarse: u8,
    fine: Option<u8>,
    functions: &[(u16, u16, f32, f32)],
    range: f32,
    reverse: bool,
) -> Option<f32> {
    let (raw, max) = match fine {
        Some(low) => (u16::from_be_bytes([coarse, low]), 65535.),
        None => (u16::from(coarse), 255.),
    };
    if functions.is_empty() {
        return Some((raw as f32 / max - 0.5) * range * if reverse { -1. } else { 1. });
    }
    let &(lo, hi, a, b) = functions
        .iter()
        .find(|&&(lo, hi, _, _)| (lo..=hi).contains(&raw))?;
    Some(a + (b - a) * f32::from(raw - lo) / f32::from((hi - lo).max(1)))
}

fn invert_mechanical(v: f32, limit: Option<[f32; 2]>, offset: f32, flip: bool) -> f32 {
    let q = limit.map_or(v, |[a, b]| v.clamp(a.min(b), a.max(b)));
    (q - offset) * if flip { -1. } else { 1. }
}

/// Decodes DMX-512 universe buffers into fixture `Looks`, honoring 16-bit fine channels,
/// color wheel split/spin, shutter ranges, pan/tilt swaps/offsets/limits, `ModeMasterRule`, and `PyroMask`.
pub fn decode_frames(show: &Show, frames: &Frames, fallback: &Looks, pyro_locked: bool) -> Looks {
    let mut out = Looks::new();
    for f in &show.fixtures {
        let mut p = fallback.get(&f.id).copied().unwrap_or(f.home);
        let Some(profile) = show.profiles.get(f.profile) else {
            out.insert(f.id, p);
            continue;
        };
        let pyro = if pyro_locked { show.pyro_mask(f) } else { None };
        let whole_pyro = pyro.as_ref().is_some_and(|m| m.whole);
        if f.is_unpatched() || f.universe == 0 || f.address == 0 {
            if whole_pyro {
                p.dim = 0.0;
                p.strobe = 0.0;
            }
            out.insert(f.id, p);
            continue;
        }
        let Some(buf) = frames.get(&f.universe) else {
            if whole_pyro {
                p.dim = 0.0;
                p.strobe = 0.0;
            }
            out.insert(f.id, p);
            continue;
        };

        let base_idx = (f.address as usize).saturating_sub(1);
        let slot = |attr: &str| -> Option<u8> {
            let idx = profile.channels.iter().position(|c| c == attr)?;
            read_channel_slot(profile, buf, base_idx, idx, pyro.as_ref())
        };
        let u16_norm = |coarse: &str, fine: &str| -> Option<f32> {
            let hi = slot(coarse)?;
            if let Some(lo) = slot(fine) {
                Some(u16::from_be_bytes([hi, lo]) as f32 / 65535.0)
            } else {
                Some(hi as f32 / 255.0)
            }
        };

        // 1. Pan & Tilt (8/16-bit) with limit clamping, offset, invert, and swap reversal
        let c = &profile.physics;
        if let Some(coarse) = slot("pan") {
            if let Some(v) = decode_axis_bytes(coarse, slot("panFine"), &c.pan_functions, profile.pan, c.pan_reversed) {
                let q = invert_mechanical(v, f.pan_limit, f.pan_offset, f.invert_pan);
                if f.swap_pan_tilt { p.tilt = q } else { p.pan = q }
            }
        }
        if let Some(coarse) = slot("tilt") {
            if let Some(v) = decode_axis_bytes(coarse, slot("tiltFine"), &c.tilt_functions, profile.tilt, c.tilt_reversed) {
                let q = invert_mechanical(v, f.tilt_limit, f.tilt_offset, f.invert_tilt);
                if f.swap_pan_tilt { p.pan = q } else { p.tilt = q }
            }
        }

        // 2. Dimmer (8/16-bit)
        let has_dimmer = slot("dimmer").is_some() || slot("output").is_some();
        if let Some(d) =
            u16_norm("dimmer", "dimmerFine").or_else(|| slot("output").map(|b| b as f32 / 255.0))
        {
            p.dim = d.clamp(0.0, 1.0);
        }

        // 3. Color: RGB (8/16-bit), White/Amber/UV (8/16-bit), CMY (8/16-bit), Color Wheel (with split & spin)
        let r_opt = u16_norm("red", "redFine");
        let g_opt = u16_norm("green", "greenFine");
        let b_opt = u16_norm("blue", "blueFine");
        let has_rgb = r_opt.is_some() || g_opt.is_some() || b_opt.is_some();

        let c_opt = u16_norm("cyan", "cyanFine");
        let m_opt = u16_norm("magenta", "magentaFine");
        let y_opt = u16_norm("yellow", "yellowFine");
        let has_cmy = c_opt.is_some() || m_opt.is_some() || y_opt.is_some();

        if has_rgb {
            if let Some(r) = r_opt {
                p.rgb[0] = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            if let Some(g) = g_opt {
                p.rgb[1] = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            if let Some(b) = b_opt {
                p.rgb[2] = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            p.color_split = 0.0;
            p.color_secondary = None;
        } else {
            let mut base_rgb = [255u8; 3];
            let mut wheel_decoded = false;
            if let Some(cw) = slot("colorWheel") {
                if !profile.wheel.is_empty() {
                    wheel_decoded = true;
                    let mut sorted = profile.wheel.clone();
                    sorted.sort_by_key(|(v, _)| *v);
                    let max_slot = sorted.last().map_or(0, |(v, _)| *v);
                    if cw > 240 && max_slot <= 240 {
                        // Continuous color wheel spin (only when static slots do not extend past 240)
                        let c0 = sorted[0].1;
                        let c1 = sorted[sorted.len() / 2].1;
                        base_rgb = c0;
                        p.color_secondary = Some(c1);
                        p.color_split = ((cw - 240) as f32 / 15.0).clamp(0.15, 1.0);
                    } else if sorted.len() == 1 {
                        base_rgb = sorted[0].1;
                        p.color_split = 0.0;
                        p.color_secondary = None;
                    } else {
                        let hi_idx = sorted.partition_point(|(v, _)| *v < cw);
                        if hi_idx == 0 {
                            base_rgb = sorted[0].1;
                            p.color_split = 0.0;
                            p.color_secondary = None;
                        } else if hi_idx >= sorted.len() {
                            base_rgb = sorted[sorted.len() - 1].1;
                            p.color_split = 0.0;
                            p.color_secondary = None;
                        } else if sorted[hi_idx].0 == cw {
                            base_rgb = sorted[hi_idx].1;
                            p.color_split = 0.0;
                            p.color_secondary = None;
                        } else {
                            let (v0, c0) = sorted[hi_idx - 1];
                            let (v1, c1) = sorted[hi_idx];
                            let span = (v1 - v0).max(1) as f32;
                            let t = ((cw - v0) as f32 / span).clamp(0.0, 1.0);
                            if c0 != c1 && t > 0.22 && t < 0.78 {
                                base_rgb = c0;
                                p.color_secondary = Some(c1);
                                p.color_split = ((t - 0.22) / 0.56).clamp(0.0, 1.0);
                            } else {
                                base_rgb = if t < 0.5 { c0 } else { c1 };
                                p.color_split = 0.0;
                                p.color_secondary = None;
                            }
                        }
                    }
                }
            }
            if has_cmy {
                let c = c_opt.unwrap_or(0.0).clamp(0.0, 1.0);
                let m = m_opt.unwrap_or(0.0).clamp(0.0, 1.0);
                let y = y_opt.unwrap_or(0.0).clamp(0.0, 1.0);
                p.rgb = [
                    (base_rgb[0] as f32 * (1.0 - c)).round().clamp(0.0, 255.0) as u8,
                    (base_rgb[1] as f32 * (1.0 - m)).round().clamp(0.0, 255.0) as u8,
                    (base_rgb[2] as f32 * (1.0 - y)).round().clamp(0.0, 255.0) as u8,
                ];
            } else if wheel_decoded {
                p.rgb = base_rgb;
            }
        }

        let w_opt = u16_norm("white", "whiteFine");
        let a_opt = u16_norm("amber", "amberFine");
        let u_opt = u16_norm("uv", "uvFine");
        let has_wauv = w_opt.is_some() || a_opt.is_some() || u_opt.is_some();
        if let Some(w) = w_opt {
            p.white = (w * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(a) = a_opt {
            p.amber = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(u) = u_opt {
            p.uv = (u * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if !has_dimmer && (has_rgb || has_cmy || has_wauv) {
            p.dim = 1.0;
        }

        // Decode arm / laserMode when Pyro Safe is unlocked
        if !pyro_locked {
            let arm = slot("arm");
            let laser = slot("laserMode");
            if arm.is_some() || laser.is_some() {
                let armed = arm.is_none_or(|b| b > 0) && laser.is_none_or(|b| b > 0);
                if !has_dimmer {
                    p.dim = if armed { 1.0 } else { 0.0 };
                } else if !armed {
                    p.dim = 0.0;
                }
            }
        }

        // Keep raw channel functions intact. Physics resolves the range exactly once.
        p.from_dmx = true;
        let shutter_slot = slot("shutter");
        let strobe_slot = slot("strobe");
        let sb_opt = match (shutter_slot, strobe_slot) {
            (Some(sh), Some(st)) if profile.shutter.is_empty() && sh == profile.default_byte("shutter").unwrap_or(255) => {
                Some(st)
            }
            (Some(sh), _) => Some(sh),
            (None, Some(st)) => Some(st),
            (None, None) => None,
        };
        if let Some(sb) = sb_opt {
            p.strobe = sb as f32 / 255.;
        }
        p.ctb = slot("ctb").unwrap_or(p.ctb);
        p.animation = slot("animation").unwrap_or(p.animation);
        p.device_macro = slot("macro").or_else(|| slot("auto")).unwrap_or(0);
        if let Some(b) = slot("lamp") {
            p.lamp_power = if Some(b) == profile.lamp_on {
                Some(true)
            } else if Some(b) == profile.lamp_off {
                Some(false)
            } else {
                None
            };
        }

        // 5. Beam, Gobo, Optics, Speed & Framing Shutters
        if let Some(v) = slot("gobo") {
            p.gobo = v;
        }
        if let Some(v) = u16_norm("goboRotation", "goboRotationFine") {
            p.gobo_rot = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(v) = slot("prism") {
            p.prism = v;
        }
        if let Some(v) = u16_norm("prismRotation", "prismRotationFine") {
            p.prism_rot = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(z) = u16_norm("zoom", "zoomFine") {
            p.zoom = z.clamp(0.0, 1.0);
        }
        if let Some(fc) = u16_norm("focus", "focusFine") {
            p.focus = (fc * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(v) = slot("iris") {
            p.iris = v;
        }
        if let Some(v) = slot("cto").or_else(|| slot("ctc")) {
            p.cto = v;
        }
        if let Some(v) = slot("frost") {
            p.frost = v;
        }
        if let Some(v) = slot("speed").or_else(|| slot("ptSpeed")) {
            p.pt_speed = v;
        }
        for (i, attr) in ["blade1", "blade2", "blade3", "blade4"].iter().enumerate() {
            if let Some(v) = slot(attr) {
                p.shutter_blades[i] = v;
            }
        }
        if let Some(v) = slot("bladeRot") {
            p.shutter_rot = v;
        }

        // 6. Never un-zero locked pyro fixtures
        if whole_pyro {
            p.dim = 0.0;
            p.strobe = 0.0;
        }

        out.insert(f.id, p);
    }
    out
}

/// Decodes per-cell states for multi-cell fixtures (`!profile.cells().is_empty()`) symmetrically with
/// `output::frames_with_cells`, respecting `pyro_locked`, `ModeMasterRule`, and master dimmer scaling.
pub fn decode_cells(show: &Show, frames: &Frames, pyro_locked: bool) -> CellLooks {
    let mut out = CellLooks::new();
    for f in &show.fixtures {
        if f.is_unpatched() || f.universe == 0 || f.address == 0 {
            continue;
        }
        let Some(profile) = show.profiles.get(f.profile) else {
            continue;
        };
        let specs = profile.cells();
        if specs.is_empty() {
            continue;
        }
        let Some(buf) = frames.get(&f.universe) else {
            continue;
        };
        let pyro = if pyro_locked { show.pyro_mask(f) } else { None };
        let whole_pyro = pyro.as_ref().is_some_and(|m| m.whole);
        let base_idx = (f.address as usize).saturating_sub(1);
        let read_off = |off: u16| -> Option<u8> {
            read_channel_slot(profile, buf, base_idx, off as usize, pyro.as_ref())
        };
        let read_norm = |coarse: Option<u16>, fine: Option<u16>| -> Option<f32> {
            let hi = read_off(coarse?)?;
            if let Some(lo) = fine.and_then(read_off) {
                Some(u16::from_be_bytes([hi, lo]) as f32 / 65535.0)
            } else {
                Some(hi as f32 / 255.0)
            }
        };

        // Detect master dimmer (a profile-level dimmer/output not owned by any individual cell)
        let cell_dim_offs: Vec<u16> = specs
            .iter()
            .flat_map(|c| {
                c.channel_offsets
                    .dimmer
                    .into_iter()
                    .chain(c.channel_offsets.dimmer_fine)
            })
            .collect();
        let master_dim = profile
            .channels
            .iter()
            .enumerate()
            .find(|&(i, a)| (a == "dimmer" || a == "output") && !cell_dim_offs.contains(&(i as u16)))
            .and_then(|(i, a)| {
                let fine_idx = if a == "dimmer" {
                    profile
                        .channels
                        .iter()
                        .enumerate()
                        .find(|&(j, fa)| fa == "dimmerFine" && !cell_dim_offs.contains(&(j as u16)))
                        .map(|(j, _)| j as u16)
                } else {
                    None
                };
                read_norm(Some(i as u16), fine_idx)
            });

        let c = &profile.physics;
        let mut states = Vec::with_capacity(specs.len());
        for spec in &specs {
            let ch = &spec.channel_offsets;
            let mut st = CellState::default();
            let cell_dim = read_norm(ch.dimmer, ch.dimmer_fine);
            let has_rgb = ch.red.is_some() || ch.green.is_some() || ch.blue.is_some();
            let has_cmy = ch.cyan.is_some() || ch.magenta.is_some() || ch.yellow.is_some();
            let has_wauv = ch.white.is_some() || ch.amber.is_some() || ch.uv.is_some();

            st.dim = match (master_dim, cell_dim) {
                (Some(m), Some(cd)) => (m * cd).clamp(0.0, 1.0),
                (Some(m), None) => m.clamp(0.0, 1.0),
                (None, Some(cd)) => cd.clamp(0.0, 1.0),
                (None, None) => {
                    if has_rgb || has_cmy || has_wauv {
                        1.0
                    } else {
                        0.0
                    }
                }
            };

            if has_rgb {
                st.rgb[0] = read_norm(ch.red, ch.red_fine)
                    .map_or(0, |v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
                st.rgb[1] = read_norm(ch.green, ch.green_fine)
                    .map_or(0, |v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
                st.rgb[2] = read_norm(ch.blue, ch.blue_fine)
                    .map_or(0, |v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
            } else if has_cmy {
                let cv = read_norm(ch.cyan, None).unwrap_or(0.0).clamp(0.0, 1.0);
                let mv = read_norm(ch.magenta, None).unwrap_or(0.0).clamp(0.0, 1.0);
                let yv = read_norm(ch.yellow, None).unwrap_or(0.0).clamp(0.0, 1.0);
                st.rgb = [
                    (255.0 * (1.0 - cv)).round().clamp(0.0, 255.0) as u8,
                    (255.0 * (1.0 - mv)).round().clamp(0.0, 255.0) as u8,
                    (255.0 * (1.0 - yv)).round().clamp(0.0, 255.0) as u8,
                ];
            } else {
                st.rgb = [255, 255, 255];
            }

            st.white = read_norm(ch.white, ch.white_fine)
                .map_or(0, |v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
            st.amber = ch.amber.and_then(read_off).unwrap_or(0);
            st.uv = ch.uv.and_then(read_off).unwrap_or(0);
            st.strobe = ch.strobe.and_then(read_off).map_or(0.0, |b| b as f32 / 255.0);

            if let Some(p_off) = ch.pan {
                if let Some(coarse) = read_off(p_off) {
                    if let Some(v) = decode_axis_bytes(
                        coarse,
                        ch.pan_fine.and_then(read_off),
                        &c.pan_functions,
                        profile.pan,
                        c.pan_reversed,
                    ) {
                        let q = invert_mechanical(v, f.pan_limit, f.pan_offset, f.invert_pan);
                        if f.swap_pan_tilt {
                            st.tilt = Some(q);
                        } else {
                            st.pan = Some(q);
                        }
                    }
                }
            }
            if let Some(t_off) = ch.tilt {
                if let Some(coarse) = read_off(t_off) {
                    if let Some(v) = decode_axis_bytes(
                        coarse,
                        ch.tilt_fine.and_then(read_off),
                        &c.tilt_functions,
                        profile.tilt,
                        c.tilt_reversed,
                    ) {
                        let q = invert_mechanical(v, f.tilt_limit, f.tilt_offset, f.invert_tilt);
                        if f.swap_pan_tilt {
                            st.pan = Some(q);
                        } else {
                            st.tilt = Some(q);
                        }
                    }
                }
            }
            if let Some(z) = read_norm(ch.zoom, ch.zoom_fine) {
                st.zoom = Some(z.clamp(0.0, 1.0));
            }
            if whole_pyro {
                st.dim = 0.0;
                st.strobe = 0.0;
            }
            states.push(st);
        }
        out.insert(f.id, states);
    }
    out
}

/// Merges incoming DMX-In frames (`in_frames`) into `desk_frames` using HTP, LTP, or VisualizerOnly.
pub fn merge_dmx_in(desk_frames: &mut Frames, in_frames: &Frames, mode: DmxInMode) {
    match mode {
        DmxInMode::Htp => {
            for (&u, in_buf) in in_frames {
                let out = desk_frames.entry(u).or_insert([0; 512]);
                for i in 0..512 {
                    out[i] = out[i].max(in_buf[i]);
                }
            }
        }
        DmxInMode::Ltp | DmxInMode::Hybrid | DmxInMode::VisualizerOnly => {
            for (&u, in_buf) in in_frames {
                desk_frames.insert(u, *in_buf);
            }
        }
    }
}

// Treat a coarse/fine pair as one value. Never merge a remote Lamp/Reset command.
pub fn merge_patched(show: &Show, desk: &mut Frames, input: &Frames, mode: DmxInMode) {
    if mode == DmxInMode::VisualizerOnly {
        return;
    }
    let before = desk.clone();
    merge_dmx_in(desk, input, mode);
    for f in &show.fixtures {
        if f.is_unpatched() || f.universe == 0 || f.address == 0 {
            continue;
        }
        let Some(remote) = input.get(&f.universe) else {
            continue;
        };
        let Some(profile) = show.profiles.get(f.profile) else {
            continue;
        };
        let dst = desk.get_mut(&f.universe).unwrap();
        let base = f.address.saturating_sub(1) as usize;
        let local = before.get(&f.universe).unwrap_or(&[0; 512]);
        for (i, name) in profile.channels.iter().enumerate() {
            let ch = base + i;
            if ch >= 512 {
                break;
            }
            if matches!(name.as_str(), "lamp" | "reset") {
                dst[ch] = local[ch];
            }
            if mode != DmxInMode::Htp {
                continue;
            }
            let Some(coarse) = name.strip_suffix("Fine") else {
                continue;
            };
            let Some(j) = profile.channels.iter().position(|a| a == coarse) else {
                continue;
            };
            let high = base + j;
            if high >= 512 {
                continue;
            }
            let src = if (remote[high], remote[ch]) > (local[high], local[ch]) {
                remote
            } else {
                local
            };
            dst[high] = src[high];
            dst[ch] = src[ch];
        }
    }
}

#[derive(Default)]
pub struct Routing {
    previous: Frames,
    incoming: Frames,
    local_owner: Frames,
}
impl Routing {
    pub fn merge(&mut self, show:&Show, desk:&mut Frames, input:&Frames, mode:DmxInMode) {
        if input.is_empty() || !matches!(mode,DmxInMode::Hybrid|DmxInMode::Ltp) {
            self.previous.clear();
            self.incoming.clear();
            self.local_owner.clear();
            if !input.is_empty(){merge_patched(show,desk,input,mode);}
            return;
        }
        let local=desk.clone();
        self.local_owner.retain(|u,_|input.contains_key(u));
        for f in &show.fixtures {
            if f.is_unpatched() || f.universe == 0 || f.address == 0 {
                continue;
            }
            let u=f.universe;
            let (Some(remote),Some(ours))=(input.get(&u),local.get(&u)) else{continue};
            let Some(profile)=show.profiles.get(f.profile) else{continue};
            let owner=self.local_owner.entry(u).or_insert([0;512]);
            let out=desk.get_mut(&u).unwrap();
            let names=&profile.channels;
            let base=f.address as usize-1;
            for (i,name) in names.iter().enumerate() {
                if matches!(name.as_str(),"lamp"|"reset") || name.ends_with("Fine"){continue}
                let hi=base+i;
                if hi>=512{break}
                let lo=names.iter().position(|n|n.strip_suffix("Fine")==Some(name)).map_or(hi,|j|base+j);
                if lo>=512{continue}
                let value=|b:&[u8;512]|(b[hi],b[lo]);
                let use_local=if mode==DmxInMode::Hybrid && matches!(name.as_str(),"dimmer"|"output"){
                    value(ours)>value(remote)
                }else{
                    if self.incoming.get(&u).map(value)!=Some(value(remote)){owner[hi]=0;}
                    else if self.previous.get(&u).map(value)!=Some(value(ours)){owner[hi]=1;}
                    owner[hi]!=0
                };
                if !use_local{out[hi]=remote[hi];out[lo]=remote[lo];}
            }
        }
        self.previous=local;
        self.incoming.clone_from(input);
    }
}
