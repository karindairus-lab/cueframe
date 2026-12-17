use crate::model::*;
use std::{
    collections::BTreeMap,
    io,
    net::{Ipv4Addr, UdpSocket},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}},
    thread,
    time::{Duration, Instant},
};

pub type Frames = BTreeMap<u16, [u8; 512]>;

#[cfg(target_os = "macos")]
extern "C" {
    fn cf_open_serial(path: *const std::ffi::c_char) -> std::ffi::c_int;
    fn cf_write_serial(fd: std::ffi::c_int, data: *const u8, len: usize) -> std::ffi::c_int;
    fn cf_read_serial(fd: std::ffi::c_int, buf: *mut u8, len: usize, timeout_ms: std::ffi::c_int) -> std::ffi::c_int;
    fn cf_flush_serial_in(fd: std::ffi::c_int);
    fn cf_bind_udp_reuse(port: u16) -> std::ffi::c_int;
    fn cf_close_serial(fd: std::ffi::c_int);
    fn cf_open_serial_250k(path: *const std::ffi::c_char) -> std::ffi::c_int;
    fn cf_write_opendmx_frame(fd: std::ffi::c_int, dmx512: *const u8) -> std::ffi::c_int;
    fn cf_probe_usb_dmx(path: *const std::ffi::c_char) -> std::ffi::c_int;
    fn cf_udmx_present() -> std::ffi::c_int;
    fn cf_udmx_send(dmx512: *const u8) -> std::ffi::c_int;
    fn cf_ipv4_broadcasts(out_ips: *mut u32, max_count: usize) -> usize;
}

/// Bind an IPv4 UDP socket with `SO_REUSEADDR` and `SO_REUSEPORT` (macOS) so Art-Net `:6454` can be
/// shared safely between DMX-In, ArtPollReply responder, and RDM controller sockets.
pub fn bind_udp_reuse(port: u16) -> io::Result<UdpSocket> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::FromRawFd;
        let fd = unsafe { cf_bind_udp_reuse(port) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let sock = unsafe { UdpSocket::from_raw_fd(fd) };
        Ok(sock)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let _ = sock.set_broadcast(true);
        Ok(sock)
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn frames(show: &Show, looks: &Looks, beats: f32) -> Frames {
    frames_with_cells(show, looks, None, beats)
}

fn master_dimmer_indices(profile: &Profile, specs: &[CellSpec]) -> Option<(usize, Option<usize>)> {
    let cell_dim_offs: Vec<u16> = specs
        .iter()
        .flat_map(|c| {
            c.channel_offsets
                .dimmer
                .into_iter()
                .chain(c.channel_offsets.dimmer_fine)
        })
        .collect();
    let coarse = profile
        .channels
        .iter()
        .enumerate()
        .find(|&(i, a)| (a == "dimmer" || a == "output") && !cell_dim_offs.contains(&(i as u16)))
        .map(|(i, _)| i)?;
    let fine = if profile.channels[coarse] == "dimmer" {
        profile
            .channels
            .iter()
            .enumerate()
            .find(|&(i, a)| a == "dimmerFine" && !cell_dim_offs.contains(&(i as u16)))
            .map(|(i, _)| i)
    } else {
        None
    };
    Some((coarse, fine))
}

fn encode_axis_word(
    q: f32,
    functions: &[(u16, u16, f32, f32)],
    has_fine: bool,
    reverse: bool,
    range: f32,
) -> u16 {
    if functions.is_empty() {
        let v = if reverse { -q } else { q };
        if has_fine {
            return normalized_axis(v, range);
        }
        let byte = ((v / range.max(1.0) + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        return (byte as u16) << 8;
    }
    let error = |a: f32, b: f32| (q - q.clamp(a.min(b), a.max(b))).abs();
    let &(lo, hi, a, b) = functions
        .iter()
        .min_by(|x, y| error(x.2, x.3).total_cmp(&error(y.2, y.3)))
        .unwrap();
    let t = if a == b {
        0.0
    } else {
        ((q - a) / (b - a)).clamp(0.0, 1.0)
    };
    let raw = lo + (t * f32::from(hi - lo)).round() as u16;
    if has_fine { raw } else { raw << 8 }
}

pub fn frames_with_cells(
    show: &Show,
    looks: &Looks,
    cell_looks: Option<&CellLooks>,
    beats: f32,
) -> Frames {
    let mut frames = Frames::new();
    let mut written: BTreeMap<(u16, usize), (usize, u16)> = BTreeMap::new();
    // Precompute continuous single-line cell offsets across multi-cell pixel bars sharing an FX (mode 0).
    let mut bar_spans: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    let mut bars_by_fx: BTreeMap<usize, Vec<(f32, u32, usize)>> = BTreeMap::new();
    for f in &show.fixtures {
        if f.is_unpatched() || f.universe == 0 || f.address == 0 {
            continue;
        }
        let p = looks.get(&f.id).copied().unwrap_or(f.home);
        if p.pixel_bar_mode == 0 && (12..=15).contains(&p.fx) {
            if let Some(profile) = show.profiles.get(f.profile) {
                let cells = profile.channels.iter().filter(|c| *c == "red").count();
                if cells > 1 {
                    bars_by_fx.entry(p.fx).or_default().push((f.pos.x, f.id, cells));
                }
            }
        }
    }
    for (_, mut list) in bars_by_fx {
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let total: usize = list.iter().map(|&(_, _, c)| c).sum();
        let mut offset = 0usize;
        for (_, id, c) in list {
            bar_spans.insert(id, (offset, total.max(1)));
            offset += c;
        }
    }
    let u16_norm = |x: f32| -> u16 { (x.clamp(0.0, 1.0) * 65535.0).round() as u16 };
    let u8_or_u16_hi = |norm: f32, has_fine: bool| -> u8 {
        if has_fine {
            (u16_norm(norm) >> 8) as u8
        } else {
            (norm.clamp(0.0, 1.0) * 255.0).round() as u8
        }
    };
    let u16_lo = |norm: f32| -> u8 { (u16_norm(norm) & 0xff) as u8 };

    for f in &show.fixtures {
        if f.is_unpatched() || f.universe == 0 || f.address == 0 {
            continue;
        }
        let Some(profile) = show.profiles.get(f.profile) else {
            continue;
        };
        let p = looks.get(&f.id).copied().unwrap_or(f.home);
        let buf = frames.entry(f.universe).or_insert([0; 512]);
        let has_ch = |name: &str| profile.channels.iter().any(|s| s == name);
        let has_dim_ch = has_ch("dimmer");
        let dimmer = has_dim_ch || has_ch("output");
        let has_red = has_ch("red");
        let has_green = has_ch("green");
        let has_blue = has_ch("blue");
        let has_white = has_ch("white");
        let has_amber = has_ch("amber");
        let has_uv = has_ch("uv");
        let has_cyan = has_ch("cyan");
        let has_magenta = has_ch("magenta");
        let has_yellow = has_ch("yellow");
        let has_pan = has_ch("pan");
        let has_tilt = has_ch("tilt");
        let has_zoom = has_ch("zoom");
        let has_focus = has_ch("focus");
        let has_gobo_rot = has_ch("goboRotation");
        let has_prism_rot = has_ch("prismRotation");
        let has_rgb = has_red || has_green || has_blue;
        let has_cmy = has_cyan || has_magenta || has_yellow;
        let has_dim_fine = has_ch("dimmerFine");
        let has_zoom_fine = has_ch("zoomFine");
        let has_red_fine = has_ch("redFine");
        let has_green_fine = has_ch("greenFine");
        let has_blue_fine = has_ch("blueFine");
        let has_white_fine = has_ch("whiteFine");
        let has_amber_fine = has_ch("amberFine");
        let has_uv_fine = has_ch("uvFine");
        let has_cyan_fine = has_ch("cyanFine");
        let has_magenta_fine = has_ch("magentaFine");
        let has_yellow_fine = has_ch("yellowFine");
        let has_focus_fine = has_ch("focusFine");
        let has_gobo_rot_fine = has_ch("goboRotationFine");
        let has_prism_rot_fine = has_ch("prismRotationFine");
        let has_pan_fine = has_ch("panFine");
        let has_tilt_fine = has_ch("tiltFine");

        let dim_curved = f.dimmer_curve.apply(p.dim);
        let dim_u16 = u16_norm(dim_curved);
        let zoom_u16 = u16_norm(p.zoom);
        let scale = if dimmer { 1. } else { dim_curved };
        let (pan_deg, tilt_deg) = mechanical_angles(f, p);
        let c = &profile.physics;
        let pan = encode_axis_word(pan_deg, &c.pan_functions, has_pan_fine, c.pan_reversed, profile.pan);
        let tilt = encode_axis_word(tilt_deg, &c.tilt_functions, has_tilt_fine, c.tilt_reversed, profile.tilt);
        let min_wheel_slot = profile.wheel.iter().map(|&(v, _)| v).min().unwrap_or(0);
        let max_wheel_slot = profile.wheel.iter().map(|&(v, _)| v).max().unwrap_or(0);
        let wheel_home_safe = |h: u8| -> bool {
            (h <= 240 || max_wheel_slot > 240)
                && (h <= min_wheel_slot
                    || h >= max_wheel_slot
                    || profile.wheel.iter().any(|&(v, _)| v == h))
        };
        let cells = profile.channels.iter().filter(|c| *c == "red").count();
        let mut cell = 0usize;
        let base = f.address as usize - 1;
        for (i, attr) in profile.channels.iter().enumerate() {
            if base + i >= 512 {
                break;
            }
            let mut rgb = p.rgb;
            if cells > 1 && (12..=15).contains(&p.fx) {
                let n = if attr == "red" { cell } else { cell.saturating_sub(1) };
                let x = match p.pixel_bar_mode {
                    0 => {
                        let (off, total) = bar_spans.get(&f.id).copied().unwrap_or((0, cells));
                        ((off + n) as f32 + 0.5) / total as f32
                    }
                    2 => (f.pos.x / show.stage.width.max(0.01) + 0.5).clamp(0.0, 1.0),
                    _ => (n as f32 + 0.5) / cells as f32,
                };
                rgb = show.pixels.sample(p.fx - 12, x, f.pos.z / show.stage.depth.max(0.01) + 0.5, beats);
            }
            let def_byte = || profile.defaults.get(i).copied().unwrap_or(0);
            let value = match attr.as_str() {
                "dimmer" => if has_dim_fine { (dim_u16 >> 8) as u8 } else { (dim_curved.clamp(0.0, 1.0) * 255.0).round() as u8 },
                "dimmerFine" => if has_dim_ch { (dim_u16 & 0xff) as u8 } else { def_byte() },
                "red" => { cell += 1; u8_or_u16_hi(rgb[0] as f32 * scale / 255.0, has_red_fine) }
                "redFine" => if has_red { u16_lo(rgb[0] as f32 * scale / 255.0) } else { def_byte() },
                "green" => u8_or_u16_hi(rgb[1] as f32 * scale / 255.0, has_green_fine),
                "greenFine" => if has_green { u16_lo(rgb[1] as f32 * scale / 255.0) } else { def_byte() },
                "blue" => u8_or_u16_hi(rgb[2] as f32 * scale / 255.0, has_blue_fine),
                "blueFine" => if has_blue { u16_lo(rgb[2] as f32 * scale / 255.0) } else { def_byte() },
                "white" => u8_or_u16_hi(p.white as f32 * scale / 255.0, has_white_fine),
                "whiteFine" => if has_white { u16_lo(p.white as f32 * scale / 255.0) } else { def_byte() },
                "amber" => u8_or_u16_hi(p.amber as f32 * scale / 255.0, has_amber_fine),
                "amberFine" => if has_amber { u16_lo(p.amber as f32 * scale / 255.0) } else { def_byte() },
                "uv" => u8_or_u16_hi(p.uv as f32 * scale / 255.0, has_uv_fine),
                "uvFine" => if has_uv { u16_lo(p.uv as f32 * scale / 255.0) } else { def_byte() },
                "cyan" => u8_or_u16_hi((255 - rgb[0]) as f32 / 255.0, has_cyan_fine),
                "cyanFine" => if has_cyan { u16_lo((255 - rgb[0]) as f32 / 255.0) } else { def_byte() },
                "magenta" => u8_or_u16_hi((255 - rgb[1]) as f32 / 255.0, has_magenta_fine),
                "magentaFine" => if has_magenta { u16_lo((255 - rgb[1]) as f32 / 255.0) } else { def_byte() },
                "yellow" => u8_or_u16_hi((255 - rgb[2]) as f32 / 255.0, has_yellow_fine),
                "yellowFine" => if has_yellow { u16_lo((255 - rgb[2]) as f32 / 255.0) } else { def_byte() },
                "colorWheel" if !profile.wheel.is_empty() => {
                    let home = profile.defaults.get(i).copied().unwrap_or(0);
                    if has_rgb {
                        home
                    } else if has_cmy {
                        if profile.wheel_color(home) == [255, 255, 255] && wheel_home_safe(home) {
                            home
                        } else {
                            profile
                                .wheel
                                .iter()
                                .min_by_key(|(_, swatch)| {
                                    [255i32, 255, 255]
                                        .iter()
                                        .zip(swatch)
                                        .map(|(a, b)| (a - *b as i32).pow(2))
                                        .sum::<i32>()
                                })
                                .map_or(home, |(v, _)| *v)
                        }
                    } else {
                        let (best_byte,best_swatch)=profile.wheel[profile.nearest_wheel(rgb)];
                        if best_swatch == profile.wheel_color(home) && wheel_home_safe(home) {
                            home
                        } else {
                            best_byte
                        }
                    }
                }
                "pan" => (pan >> 8) as u8,
                "panFine" => if has_pan { pan as u8 } else { def_byte() },
                "tilt" => (tilt >> 8) as u8,
                "tiltFine" => if has_tilt { tilt as u8 } else { def_byte() },
                "zoom" => if has_zoom_fine { (zoom_u16 >> 8) as u8 } else { (p.zoom.clamp(0.0, 1.0) * 255.0).round() as u8 },
                "zoomFine" => if has_zoom { (zoom_u16 & 0xff) as u8 } else { def_byte() },
                "strobe" | "shutter" => profile.shutter_byte(i, &p),
                "gobo" => p.gobo,
                "prism" => p.prism,
                "goboRotation" => u8_or_u16_hi(p.gobo_rot as f32 / 255.0, has_gobo_rot_fine),
                "goboRotationFine" => if has_gobo_rot { u16_lo(p.gobo_rot as f32 / 255.0) } else { def_byte() },
                "prismRotation" => u8_or_u16_hi(p.prism_rot as f32 / 255.0, has_prism_rot_fine),
                "prismRotationFine" => if has_prism_rot { u16_lo(p.prism_rot as f32 / 255.0) } else { def_byte() },
                "focus" => u8_or_u16_hi(p.focus as f32 / 255.0, has_focus_fine),
                "focusFine" => if has_focus { u16_lo(p.focus as f32 / 255.0) } else { def_byte() },
                "iris" => p.iris,
                "cto" | "ctc" => p.cto,
                "speed" | "ptSpeed" => p.pt_speed,
                "ctb" => p.ctb,
                "animation" => p.animation,
                "blade1" => p.shutter_blades[0],
                "blade2" => p.shutter_blades[1],
                "blade3" => p.shutter_blades[2],
                "blade4" => p.shutter_blades[3],
                "bladeRot" => p.shutter_rot,
                "frost" => p.frost,
                "output" => (dim_curved.clamp(0.0, 1.0) * 255.0).round() as u8,
                "arm" => if p.dim > 0.004 { 255 } else { 0 },
                "laserMode" => if p.dim > 0.004 { 200 } else { 0 },
                "lamp" | "reset" => profile.defaults.get(i).copied().unwrap_or(0),
                _ => profile.defaults.get(i).copied().unwrap_or(0),
            };
            let slot = base + i;
            let out_val = if matches!(attr.as_str(), "lamp" | "reset") {
                value
            } else {
                f.channels.get(&i).copied().unwrap_or(value)
            };
            if written.get(&(f.universe, slot)).copied() == Some((f.profile, f.address))
                && matches!(
                    attr.as_str(),
                    "dimmer" | "red" | "green" | "blue" | "white" | "amber" | "uv" | "output"
                )
            {
                buf[slot] = buf[slot].max(out_val);
            } else {
                buf[slot] = out_val;
                written.insert((f.universe, slot), (f.profile, f.address));
            }
        }

        // Symmetric multi-cell encoding when explicit CellLooks are supplied for a Profile::cells() fixture.
        if let Some(states) = cell_looks.and_then(|m| m.get(&f.id)) {
            let specs = profile.cells();
            if !specs.is_empty() {
                let master_dim_idx = master_dimmer_indices(profile, &specs);
                let eff_master = if master_dim_idx.is_some() { dim_curved } else { 1.0 };
                let mut write_cell_slot = |off: u16, val: u8| {
                    let idx = off as usize;
                    let slot = base + idx;
                    if slot >= 512 {
                        return;
                    }
                    let is_reserved = profile
                        .channels
                        .get(idx)
                        .is_some_and(|a| matches!(a.as_str(), "lamp" | "reset"));
                    if is_reserved {
                        return;
                    }
                    let out_val = f.channels.get(&idx).copied().unwrap_or(val);
                    buf[slot] = out_val;
                    written.insert((f.universe, slot), (f.profile, f.address));
                };
                for (spec, st) in specs.iter().zip(states.iter()) {
                    let ch = &spec.channel_offsets;
                    let cell_dim_curved = f.dimmer_curve.apply(st.dim);
                    let rel_dim = if master_dim_idx.is_some() {
                        if eff_master > 1e-4 {
                            (cell_dim_curved / eff_master).clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    } else {
                        cell_dim_curved
                    };
                    let cell_has_dim = ch.dimmer.is_some();
                    if let Some(d_off) = ch.dimmer {
                        if let Some(df_off) = ch.dimmer_fine {
                            let d16 = u16_norm(rel_dim);
                            write_cell_slot(d_off, (d16 >> 8) as u8);
                            write_cell_slot(df_off, (d16 & 0xff) as u8);
                        } else {
                            write_cell_slot(d_off, (rel_dim.clamp(0.0, 1.0) * 255.0).round() as u8);
                        }
                    }
                    let cell_scale = if cell_has_dim { 1.0 } else { rel_dim };
                    let write_pair = |slot_fn: &mut dyn FnMut(u16, u8), coarse: Option<u16>, fine: Option<u16>, norm: f32| {
                        let Some(c_off) = coarse else { return };
                        if let Some(f_off) = fine {
                            let w = u16_norm(norm);
                            slot_fn(c_off, (w >> 8) as u8);
                            slot_fn(f_off, (w & 0xff) as u8);
                        } else {
                            slot_fn(c_off, (norm.clamp(0.0, 1.0) * 255.0).round() as u8);
                        }
                    };
                    let cell_has_rgb = ch.red.is_some() || ch.green.is_some() || ch.blue.is_some();
                    if cell_has_rgb {
                        write_pair(&mut write_cell_slot, ch.red, ch.red_fine, st.rgb[0] as f32 * cell_scale / 255.0);
                        write_pair(&mut write_cell_slot, ch.green, ch.green_fine, st.rgb[1] as f32 * cell_scale / 255.0);
                        write_pair(&mut write_cell_slot, ch.blue, ch.blue_fine, st.rgb[2] as f32 * cell_scale / 255.0);
                    } else if ch.cyan.is_some() || ch.magenta.is_some() || ch.yellow.is_some() {
                        write_pair(&mut write_cell_slot, ch.cyan, None, (255 - st.rgb[0]) as f32 / 255.0);
                        write_pair(&mut write_cell_slot, ch.magenta, None, (255 - st.rgb[1]) as f32 / 255.0);
                        write_pair(&mut write_cell_slot, ch.yellow, None, (255 - st.rgb[2]) as f32 / 255.0);
                    }
                    write_pair(&mut write_cell_slot, ch.white, ch.white_fine, st.white as f32 * cell_scale / 255.0);
                    write_pair(&mut write_cell_slot, ch.amber, None, st.amber as f32 * cell_scale / 255.0);
                    write_pair(&mut write_cell_slot, ch.uv, None, st.uv as f32 * cell_scale / 255.0);
                    if let Some(s_off) = ch.strobe {
                        let sp = Program { strobe: st.strobe, dim: st.dim, ..p };
                        write_cell_slot(s_off, profile.shutter_byte(s_off as usize, &sp));
                    }
                    if ch.pan.is_some() || ch.tilt.is_some() {
                        let sub_p = Program {
                            pan: st.pan.unwrap_or(p.pan),
                            tilt: st.tilt.unwrap_or(p.tilt),
                            ..p
                        };
                        let (cp, ct) = mechanical_angles(f, sub_p);
                        if let Some(p_off) = ch.pan {
                            let w = encode_axis_word(
                                cp,
                                &c.pan_functions,
                                ch.pan_fine.is_some(),
                                c.pan_reversed,
                                profile.pan,
                            );
                            write_cell_slot(p_off, (w >> 8) as u8);
                            if let Some(pf_off) = ch.pan_fine {
                                write_cell_slot(pf_off, (w & 0xff) as u8);
                            }
                        }
                        if let Some(t_off) = ch.tilt {
                            let w = encode_axis_word(
                                ct,
                                &c.tilt_functions,
                                ch.tilt_fine.is_some(),
                                c.tilt_reversed,
                                profile.tilt,
                            );
                            write_cell_slot(t_off, (w >> 8) as u8);
                            if let Some(tf_off) = ch.tilt_fine {
                                write_cell_slot(tf_off, (w & 0xff) as u8);
                            }
                        }
                    }
                    if let Some(z_off) = ch.zoom {
                        write_pair(&mut write_cell_slot, Some(z_off), ch.zoom_fine, st.zoom.unwrap_or(p.zoom));
                    }
                }
            }
        }

        // ModeMaster controller activation (legacy mode_masters + GDTF ChannelFunction.mode_master).
        // Never touches raw overrides, hold-only lamp/reset, hazard channels, or primary light axes.
        let ch_len = profile.channels.len().min(512usize.saturating_sub(base));
        if ch_len > 0 && (!profile.mode_masters.is_empty() || profile.channel_functions.iter().any(|cf| cf.mode_master.is_some())) {
            let can_drive_ctrl = |ctrl_idx: usize| -> bool {
                if ctrl_idx >= ch_len || f.channels.contains_key(&ctrl_idx) {
                    return false;
                }
                !matches!(
                    profile.channels.get(ctrl_idx).map(String::as_str),
                    None
                        | Some(
                            "lamp"
                                | "reset"
                                | "arm"
                                | "laserMode"
                                | "dimmer"
                                | "dimmerFine"
                                | "pan"
                                | "panFine"
                                | "tilt"
                                | "tiltFine"
                                | "red"
                                | "redFine"
                                | "green"
                                | "greenFine"
                                | "blue"
                                | "blueFine"
                                | "cyan"
                                | "cyanFine"
                                | "magenta"
                                | "magentaFine"
                                | "yellow"
                                | "yellowFine"
                        )
                )
            };
            let fx_dmx = &mut buf[base..base + ch_len];
            // 1. Legacy 8-bit mode_masters: [channel, lo, hi, control, start, end]
            for idx in 0..ch_len {
                let b = fx_dmx[idx] as u16;
                let mut matching = Vec::new();
                let mut satisfied = false;
                for &[channel, lo, hi, control, start, end] in &profile.mode_masters {
                    if channel as usize != idx || !(lo..=hi).contains(&b) {
                        continue;
                    }
                    matching.push((control as usize, start as u8, end as u8));
                    if let Some(&ctrl_val) = fx_dmx.get(control as usize) {
                        if (start..=end).contains(&(ctrl_val as u16)) {
                            satisfied = true;
                            break;
                        }
                    }
                }
                if !matching.is_empty() && !satisfied {
                    if let Some(&(ctrl_idx, start_byte, _)) = matching.iter().find(|&&(c, _, _)| can_drive_ctrl(c)) {
                        fx_dmx[ctrl_idx] = start_byte;
                    }
                }
            }
            // 2. GDTF ChannelFunction ModeMasterRule (8/16/24/32-bit)
            for cf in &profile.channel_functions {
                let Some(mm) = &cf.mode_master else { continue };
                let Some(&primary_off) = cf.offsets.first() else { continue };
                let Some(raw) = crate::physics::read_dmx_multi(fx_dmx, &cf.offsets) else { continue };
                let (lo, hi) = if cf.dmx_from <= cf.dmx_to {
                    (cf.dmx_from, cf.dmx_to)
                } else {
                    (cf.dmx_to, cf.dmx_from)
                };
                if raw < lo || raw > hi {
                    continue;
                }
                if crate::physics::mode_master_active(mm, fx_dmx) {
                    continue;
                }
                // If another ChannelFunction on the same channel is already active, do not override it.
                if crate::physics::find_active_function(&profile.channel_functions, fx_dmx, primary_off).is_some() {
                    continue;
                }
                if !mm.target_offsets.is_empty()
                    && mm.target_offsets.iter().all(|&o| can_drive_ctrl(o as usize))
                {
                    let target_val = mm.from.min(mm.to);
                    crate::physics::write_dmx_multi(fx_dmx, &mm.target_offsets, target_val);
                }
            }
        }
    }
    frames
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol { ArtNet, Sacn, UsbDmxPro, UsbOpenDmx, Udmx }
impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::ArtNet => "Art-Net",
            Self::Sacn => "sACN",
            Self::UsbDmxPro => "USB DMX Pro",
            Self::UsbOpenDmx => "Open DMX (FTDI)",
            Self::Udmx => "uDMX (USB)",
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn packet(protocol: Protocol, universe: u16, seq: u8, cid: &[u8; 16], priority: u8, end: bool, data: &[u8; 512]) -> io::Result<Vec<u8>> {
    packet_with_sync(protocol, universe, seq, cid, priority, end, 0, data)
}

pub fn packet_with_sync(
    protocol: Protocol,
    universe: u16,
    seq: u8,
    cid: &[u8; 16],
    priority: u8,
    end: bool,
    sync_universe: u16,
    data: &[u8; 512],
) -> io::Result<Vec<u8>> {
    match protocol {
        Protocol::UsbDmxPro => return Ok(usb_pro_packet(data)),
        Protocol::UsbOpenDmx | Protocol::Udmx => return Ok(data.to_vec()),
        Protocol::ArtNet | Protocol::Sacn => {}
    }
    if universe == 0 || universe > if protocol == Protocol::ArtNet { 32768 } else { 63999 } {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Universe outside the protocol range"));
    }
    match protocol {
        Protocol::ArtNet => {
            let mut p = vec![0; 530];
            p[..8].copy_from_slice(b"Art-Net\0");
            p[8..10].copy_from_slice(&0x5000u16.to_le_bytes());
            p[10..12].copy_from_slice(&14u16.to_be_bytes());
            p[12] = seq.max(1);
            p[14..16].copy_from_slice(&(universe - 1).to_le_bytes());
            p[16..18].copy_from_slice(&512u16.to_be_bytes());
            p[18..].copy_from_slice(data);
            Ok(p)
        }
        Protocol::Sacn => {
            if sync_universe > 63999 {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "Sync universe outside sACN range"));
            }
            let mut p = vec![0; 638];
            p[1] = 16;
            p[4..16].copy_from_slice(b"ASC-E1.17\0\0\0");
            for offset in [16, 38, 115] {
                p[offset..offset + 2].copy_from_slice(&(0x7000 | (638 - offset as u16)).to_be_bytes());
            }
            p[21] = 4;
            p[22..38].copy_from_slice(cid);
            p[43] = 2;
            p[44..50].copy_from_slice(b"Lumora");
            p[108] = priority.min(200);
            p[109..111].copy_from_slice(&sync_universe.to_be_bytes());
            p[111] = seq;
            p[112] = if end { 0x40 } else { 0 };
            p[113..115].copy_from_slice(&universe.to_be_bytes());
            p[117] = 2;
            p[118] = 0xa1;
            p[122] = 1;
            p[123..125].copy_from_slice(&513u16.to_be_bytes());
            p[126..].copy_from_slice(data);
            Ok(p)
        }
        Protocol::UsbDmxPro => Ok(usb_pro_packet(data)),
        Protocol::UsbOpenDmx | Protocol::Udmx => Ok(data.to_vec()),
    }
}

/// Art-Net 4 `ArtSync (0x5200)` 14-byte synchronization packet.
pub fn artsync_packet() -> [u8; 14] {
    let mut p = [0u8; 14];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&0x5200u16.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p
}

/// ANSI E1.31 sACN 49-byte Universe Synchronization packet.
pub fn sacn_sync_packet(cid: &[u8; 16], sync_seq: u8, sync_universe: u16) -> io::Result<[u8; 49]> {
    if sync_universe == 0 || sync_universe > 63999 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Sync universe outside 1..=63999"));
    }
    let mut p = [0u8; 49];
    p[1] = 16; // Preamble size = 0x0010
    p[4..16].copy_from_slice(b"ASC-E1.17\0\0\0");
    p[16..18].copy_from_slice(&(0x7000u16 | (49 - 16)).to_be_bytes());
    p[21] = 8; // VECTOR_ROOT_E131_EXTENDED
    p[22..38].copy_from_slice(cid);
    p[38..40].copy_from_slice(&(0x7000u16 | (49 - 38)).to_be_bytes());
    p[43] = 1; // VECTOR_E131_EXTENDED_SYNCHRONIZATION
    p[44] = sync_seq;
    p[45..47].copy_from_slice(&sync_universe.to_be_bytes());
    Ok(p)
}

/// Enttec DMX USB Pro frame (518 bytes): 0x7E, label 6 (Send DMX), length 513, start code 0, 512 slots, 0xE7.
pub fn usb_pro_packet(data: &[u8; 512]) -> Vec<u8> {
    let mut out = Vec::with_capacity(518);
    out.push(0x7E);
    out.push(6);
    out.push(0x01); // 513 & 0xFF
    out.push(0x02); // 513 >> 8
    out.push(0x00); // DMX start code
    out.extend_from_slice(data);
    out.push(0xE7);
    out
}

pub fn probe_usb_protocol(port: &str) -> Result<&'static str, String> {
    let port = port.trim();
    if port.is_empty() {
        return Err("Select a USB-DMX serial port first".into());
    }
    #[cfg(target_os = "macos")]
    {
        let c_path = std::ffi::CString::new(port).map_err(|_| "Invalid serial path".to_owned())?;
        let rc = unsafe { cf_probe_usb_dmx(c_path.as_ptr()) };
        match rc {
            1 => Ok("USB DMX Pro"),
            0 => Ok("Open DMX (FTDI)"),
            _ => Err(format!("Could not open {port}")),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = port;
        Err("USB DMX protocol probe is currently supported on macOS".into())
    }
}

pub fn ipv4_broadcasts() -> Vec<Ipv4Addr> {
    #[cfg(target_os = "macos")]
    {
        let mut raw = [0u32; 32];
        let n = unsafe { cf_ipv4_broadcasts(raw.as_mut_ptr(), raw.len()) };
        raw[..n.min(raw.len())].iter().copied().map(Ipv4Addr::from).collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub fn usb_serial_ports() -> Vec<String> {
    let mut ports = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ok = if cfg!(target_os = "macos") {
                name.starts_with("cu.usbserial") || name.starts_with("cu.usbmodem")
            } else {
                name.starts_with("ttyUSB") || name.starts_with("ttyACM")
            };
            if ok {
                ports.push(format!("/dev/{name}"));
            }
        }
    }
    ports.sort();
    ports
}

pub fn artpoll_packet() -> [u8; 14] {
    let mut p = [0u8; 14];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&0x2000u16.to_le_bytes()); // OpPoll
    p[10..12].copy_from_slice(&14u16.to_be_bytes()); // ProtVer 14
    p[12] = 0x02; // Send ArtPollReply whenever node conditions change
    p[13] = 0x00;
    p
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtNetNode {
    pub ip: String,
    pub short_name: String,
    pub long_name: String,
    pub universes: Vec<u16>,
    pub input_universes: Vec<u16>,
    pub bind_ip: String,
    pub bind_index: u8,
    pub status1: u8,
    pub status2: u8,
    pub style: u8,
    pub mac: [u8; 6],
    pub node_report: String,
    pub port_types: [u8; 4],
    pub good_input: [u8; 4],
    pub good_output: [u8; 4],
    pub sw_in: [u8; 4],
    pub sw_out: [u8; 4],
    pub rdm_capable: bool,
    pub merging: bool,
}

pub fn parse_artpoll_reply(ip: Ipv4Addr, buf: &[u8]) -> Option<ArtNetNode> {
    if buf.len() < 194 || &buf[..8] != b"Art-Net\0" { return None; }
    if u16::from_le_bytes([buf[8], buf[9]]) != 0x2100 { return None; } // OpPollReply
    let text = |slice: &[u8]| -> String {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).trim().to_owned()
    };
    let short_name = text(&buf[26..44]);
    let long_name = text(&buf[44..108]);
    let node_report = text(&buf[108..172]);
    let net_switch = u16::from(buf[18] & 0x7F);
    let sub_switch = u16::from(buf[19] & 0x0F);
    let status1 = buf[23];
    let num_ports = u16::from_be_bytes([buf[172], buf[173]]).min(4) as usize;
    let mut port_types = [0u8; 4];
    let mut good_input = [0u8; 4];
    let mut good_output = [0u8; 4];
    let mut sw_in = [0u8; 4];
    let mut sw_out = [0u8; 4];
    port_types.copy_from_slice(&buf[174..178]);
    good_input.copy_from_slice(&buf[178..182]);
    good_output.copy_from_slice(&buf[182..186]);
    sw_in.copy_from_slice(&buf[186..190]);
    sw_out.copy_from_slice(&buf[190..194]);

    let mut universes = Vec::new();
    let mut input_universes = Vec::new();
    let mut merging = false;
    for i in 0..num_ports {
        let pt = port_types[i];
        // Bit 7: can output from Art-Net; preserve legacy pt == 0 compatibility
        if pt & 0x80 != 0 || pt == 0 {
            let u = (net_switch << 8) | (sub_switch << 4) | u16::from(sw_out[i] & 0x0F);
            universes.push(u + 1);
            if good_output[i] & 0x08 != 0 {
                merging = true;
            }
        }
        // Bit 6: can input to Art-Net
        if pt & 0x40 != 0 {
            let u = (net_switch << 8) | (sub_switch << 4) | u16::from(sw_in[i] & 0x0F);
            input_universes.push(u + 1);
        }
    }

    let style = buf.get(200).copied().unwrap_or(0);
    let mut mac = [0u8; 6];
    if buf.len() >= 207 {
        mac.copy_from_slice(&buf[201..207]);
    }
    let bind_ip = if buf.len() >= 211 && buf[207..211] != [0, 0, 0, 0] {
        Ipv4Addr::new(buf[207], buf[208], buf[209], buf[210]).to_string()
    } else {
        ip.to_string()
    };
    let bind_index = buf.get(211).copied().unwrap_or(1).max(1);
    let status2 = buf.get(212).copied().unwrap_or(0);

    Some(ArtNetNode {
        ip: ip.to_string(),
        short_name: if short_name.is_empty() { "Art-Net Node".into() } else { short_name },
        long_name,
        universes,
        input_universes,
        bind_ip,
        bind_index,
        status1,
        status2,
        style,
        mac,
        node_report,
        port_types,
        good_input,
        good_output,
        sw_in,
        sw_out,
        rdm_capable: (status1 & 0x02) != 0,
        merging,
    })
}

/// Build a 239-byte Art-Net 4 `ArtPollReply (0x2100)` so Lumora appears as a discoverable node/controller.
pub fn artpoll_reply_packet(
    ip: Ipv4Addr,
    short_name: &str,
    long_name: &str,
    out_universes: &[u16],
    in_universes: &[u16],
) -> [u8; 239] {
    let mut p = [0u8; 239];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&0x2100u16.to_le_bytes());
    p[10..14].copy_from_slice(&ip.octets());
    p[14..16].copy_from_slice(&6454u16.to_le_bytes());
    p[16] = 0; // VersInfoH
    p[17] = 1; // VersInfoL

    let first_u = out_universes
        .first()
        .or_else(|| in_universes.first())
        .copied()
        .unwrap_or(1)
        .saturating_sub(1);
    let net_sw = ((first_u >> 8) & 0x7F) as u8;
    let sub_sw = ((first_u >> 4) & 0x0F) as u8;
    p[18] = net_sw;
    p[19] = sub_sw;
    p[20..22].copy_from_slice(&0x00FFu16.to_be_bytes());
    p[23] = 0xC2; // Normal indicator + RDM capable (bit 1)

    let write_cstr = |dst: &mut [u8], s: &str| {
        let bytes = s.as_bytes();
        let n = bytes.len().min(dst.len().saturating_sub(1));
        dst[..n].copy_from_slice(&bytes[..n]);
    };
    write_cstr(&mut p[26..44], short_name);
    write_cstr(&mut p[44..108], long_name);
    write_cstr(&mut p[108..172], "#0001 [0001] Lumora Ready");

    let n_ports = out_universes.len().max(in_universes.len()).min(4);
    p[172..174].copy_from_slice(&(n_ports as u16).to_be_bytes());
    for i in 0..n_ports {
        let mut pt = 0u8;
        if let Some(&u) = out_universes.get(i) {
            pt |= 0x80; // Output from Art-Net
            p[182 + i] = 0x80; // Data transmitted
            p[190 + i] = (u.saturating_sub(1) & 0x0F) as u8;
        }
        if let Some(&u) = in_universes.get(i) {
            pt |= 0x40; // Input to Art-Net
            p[178 + i] = 0x80; // Data received
            p[186 + i] = (u.saturating_sub(1) & 0x0F) as u8;
        }
        p[174 + i] = pt;
    }
    p[200] = 0x01; // Style: StController
    p[207..211].copy_from_slice(&ip.octets()); // BindIp
    p[211] = 1; // BindIndex
    p[212] = 0x08; // Status2: supports 15-bit Art-Net 3/4 port-address
    p
}

pub fn discover_artnet() -> Vec<ArtNetNode> {
    discover_artnet_on_port(6454, 320)
}

pub fn discover_artnet_on_port(port: u16, timeout_ms: u64) -> Vec<ArtNetNode> {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return vec![] };
    let _ = socket.set_broadcast(true);
    let _ = socket.set_read_timeout(Some(Duration::from_millis(60)));
    let poll = artpoll_packet();
    if port == 6454 {
        let bcasts = ipv4_broadcasts();
        for bip in &bcasts {
            let _ = socket.send_to(&poll, (*bip, port));
        }
        let _ = socket.send_to(&poll, (Ipv4Addr::BROADCAST, port));
    }
    let _ = socket.send_to(&poll, (Ipv4Addr::LOCALHOST, port));
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(80));
    let mut nodes: Vec<ArtNetNode> = Vec::new();
    let mut buf = [0u8; 512];
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((n, std::net::SocketAddr::V4(addr))) => {
                if let Some(node) = parse_artpoll_reply(*addr.ip(), &buf[..n]) {
                    if !nodes
                        .iter()
                        .any(|existing| existing.ip == node.ip && existing.bind_index == node.bind_index)
                    {
                        nodes.push(node);
                    }
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    nodes.sort_by(|a, b| a.ip.cmp(&b.ip).then(a.bind_index.cmp(&b.bind_index)));
    nodes
}

/// Toggleable Art-Net `ArtPollReply` responder so Lumora appears as a node/controller on LAN ArtPoll scans.
pub struct ArtNetResponder {
    pub timecode:ArtClock,
    running: Arc<AtomicBool>,
    universes: Arc<Mutex<(Vec<u16>, Vec<u16>)>>,
    replies: Arc<AtomicU64>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Default for ArtNetResponder {
    fn default() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            timecode:Default::default(),
            universes: Arc::new(Mutex::new((vec![1], vec![]))),
            replies: Arc::new(AtomicU64::new(0)),
            thread: None,
        }
    }
}

#[allow(dead_code)]
impl ArtNetResponder {
    pub fn enabled(&self) -> bool { self.thread.is_some() }

    pub fn replies_sent(&self) -> u64 { self.replies.load(Ordering::Relaxed) }

    pub fn update_universes(&self, out_universes: Vec<u16>, in_universes: Vec<u16>) {
        if let Ok(mut g) = self.universes.lock() {
            *g = (out_universes, in_universes);
        }
    }

    pub fn start(&mut self, port: u16, out_universes: Vec<u16>, in_universes: Vec<u16>) -> io::Result<()> {
        self.stop();
        self.update_universes(out_universes, in_universes);
        let socket = bind_udp_reuse(port)?;
        socket.set_nonblocking(true)?;
        self.running.store(true, Ordering::Release);
        self.replies.store(0, Ordering::Relaxed);
        let running = self.running.clone();
        let universes = self.universes.clone();
        let replies = self.replies.clone();
        let clock=self.timecode.clone();
        let handle = thread::Builder::new()
            .name("artnet responder".into())
            .spawn(move || {
                let mut buf = [0u8; 256];
                while running.load(Ordering::Acquire) {
                    match socket.recv_from(&mut buf) {
                        Ok((n, std::net::SocketAddr::V4(peer))) => {
                            clock.record(&buf[..n]);
                            if n >= 12
                                && &buf[..8] == b"Art-Net\0"
                                && u16::from_le_bytes([buf[8], buf[9]]) == 0x2000
                            {
                                let (out_u, in_u) = universes
                                    .lock()
                                    .map(|g| g.clone())
                                    .unwrap_or_else(|_| (vec![1], vec![]));
                                let local_ip = if peer.ip().is_loopback() {
                                    Ipv4Addr::LOCALHOST
                                } else {
                                    Ipv4Addr::new(0, 0, 0, 0)
                                };
                                let reply = artpoll_reply_packet(
                                    local_ip,
                                    "Lumora",
                                    "Lumora Lighting Console & Visualizer",
                                    &out_u,
                                    &in_u,
                                );
                                if socket.send_to(&reply, peer).is_ok() {
                                    replies.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                }
            })?;
        self.thread = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for ArtNetResponder {
    fn drop(&mut self) { self.stop(); }
}

/// A frame older than this means the UI has stopped ticking (a blocking dialog, a hang): the sender
/// then zeroes the pyro/laser channels instead of repeating a burst that is no longer being timed.
pub const STALE: Duration = Duration::from_millis(200);
/// What the UI last handed the sender: the frame, the pyro/laser slots, and when.
struct Latest { frames: Frames, hazard: Vec<(u16, usize)>, at: Instant }
impl Latest {
    /// The frame to send now: as given, or with hazard slots zeroed once it is stale.
    fn current(&self) -> Frames {
        let mut data = self.frames.clone();
        if self.at.elapsed() > STALE {
            for &(u, c) in &self.hazard { if let Some(b) = data.get_mut(&u) { if c < 512 { b[c] = 0; } } }
        }
        data
    }
}
type UsbProRdmCmd = (
    crate::rdm::UsbProRdmRequest,
    std::sync::mpsc::Sender<crate::rdm::UsbProRdmReply>,
);

struct Sender {
    frames: Arc<Mutex<Latest>>,
    running: Arc<AtomicBool>,
    count: Arc<AtomicU64>,
    rdm_tx: Option<std::sync::mpsc::Sender<UsbProRdmCmd>>,
    thread: thread::JoinHandle<io::Result<()>>,
}

pub struct Output {
    pub protocol: Protocol,
    pub dest: String,
    pub priority: u8,
    pub usb_port: String,
    pub usb_universe: u16,
    pub sync_enabled: bool,
    pub sync_universe: u16,
    cid: [u8; 16],
    sender: Option<Sender>,
    pub sent: u64,
}

impl Default for Output {
    fn default() -> Self {
        let mut cid = [0; 16];
        if getrandom::fill(&mut cid).is_err() {
            cid = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_be_bytes();
        }
        cid[6] = (cid[6] & 15) | 64;
        cid[8] = (cid[8] & 63) | 128;
        Self {
            protocol: Protocol::ArtNet,
            dest: "127.0.0.1".into(),
            priority: 100,
            usb_port: String::new(),
            usb_universe: 1,
            sync_enabled: false,
            sync_universe: 0,
            sender: None,
            cid,
            sent: 0,
        }
    }
}

impl Output {
    pub fn enabled(&self) -> bool { self.sender.is_some() }

    #[allow(dead_code)]
    pub fn send_usb_pro_rdm(
        &self,
        req: crate::rdm::UsbProRdmRequest,
    ) -> Result<crate::rdm::UsbProRdmReply, String> {
        let Some(sender) = &self.sender else {
            return Err("USB DMX Pro output is not running.".into());
        };
        let Some(tx) = &sender.rdm_tx else {
            return Err("Active output protocol does not support USB Pro RDM.".into());
        };
        let (rtx, rrx) = std::sync::mpsc::channel();
        let wait_ms = req.timeout_ms.max(80) as u64 + 250;
        tx.send((req, rtx))
            .map_err(|_| "USB DMX Pro thread is no longer accepting RDM commands.".to_string())?;
        sender.thread.thread().unpark();
        rrx.recv_timeout(Duration::from_millis(wait_ms))
            .map_err(|_| "Timed out waiting for USB DMX Pro RDM reply.".to_string())
    }

    pub fn start(&mut self) -> io::Result<()> {
        let default_port = if self.protocol == Protocol::Sacn { 5568 } else { 6454 };
        self.start_on_port(default_port)
    }

    pub fn start_on_port(&mut self, dest_port: u16) -> io::Result<()> {
        if self.sender.is_some() { return Ok(()); }
        let protocol = self.protocol;
        let frames = Arc::new(Mutex::new(Latest { frames: Frames::new(), hazard: vec![], at: Instant::now() }));
        let running = Arc::new(AtomicBool::new(true));
        let count = Arc::new(AtomicU64::new(0));
        let (latest, run, packets) = (frames.clone(), running.clone(), count.clone());

        if protocol == Protocol::UsbDmxPro {
            let port_path = self.usb_port.trim().to_owned();
            if port_path.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "Select a USB-DMX serial port first"));
            }
            let usb_univ = self.usb_universe.max(1);
            #[cfg(target_os = "macos")]
            let fd = {
                let c_path = std::ffi::CString::new(port_path.clone()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid serial path"))?;
                let fd = unsafe { cf_open_serial(c_path.as_ptr()) };
                if fd < 0 {
                    return Err(io::Error::other(format!("Could not open {port_path}")));
                }
                fd
            };
            #[cfg(not(target_os = "macos"))]
            let _ = usb_univ;
            #[cfg(not(target_os = "macos"))]
            return Err(io::Error::new(io::ErrorKind::Unsupported, "USB DMX Pro serial output is currently supported on macOS"));

            #[cfg(target_os = "macos")]
            let (rdm_tx, rdm_rx) = std::sync::mpsc::channel::<UsbProRdmCmd>();
            #[cfg(target_os = "macos")]
            let thread = thread::Builder::new().name("usb dmx output".into()).spawn(move || {
                struct FdGuard(std::ffi::c_int);
                impl Drop for FdGuard { fn drop(&mut self) { unsafe { cf_close_serial(self.0); } } }
                let _guard = FdGuard(fd);
                let mut next = Instant::now();
                loop {
                    let live = run.load(Ordering::Acquire);
                    // Drain any queued RDM transactions safely between DMX frames
                    while live {
                        let Ok((req, reply_tx)) = rdm_rx.try_recv() else { break };
                        unsafe { cf_flush_serial_in(fd); }
                        let wire = crate::rdm::enttec_wrap(req.label, &req.payload);
                        let _ = unsafe { cf_write_serial(fd, wire.as_ptr(), wire.len()) };
                        let deadline = Instant::now() + Duration::from_millis(req.timeout_ms.max(40) as u64);
                        let mut acc = Vec::<u8>::with_capacity(640);
                        let mut chunk = [0u8; 256];
                        let mut found = None;
                        while Instant::now() < deadline {
                            let rem = deadline
                                .saturating_duration_since(Instant::now())
                                .as_millis()
                                .clamp(1, 200) as std::ffi::c_int;
                            let n = unsafe { cf_read_serial(fd, chunk.as_mut_ptr(), chunk.len(), rem) };
                            if n > 0 {
                                acc.extend_from_slice(&chunk[..n as usize]);
                                if let Some((label, payload, _)) = crate::rdm::enttec_unwrap(&acc) {
                                    found = Some(crate::rdm::UsbProRdmReply {
                                        timed_out: label == crate::rdm::ENTTEC_LABEL_RDM_TIMEOUT,
                                        label,
                                        payload,
                                    });
                                    break;
                                }
                            } else if n < 0 {
                                break;
                            }
                        }
                        let reply = found.unwrap_or(crate::rdm::UsbProRdmReply {
                            label: crate::rdm::ENTTEC_LABEL_RDM_TIMEOUT,
                            payload: Vec::new(),
                            timed_out: true,
                        });
                        let _ = reply_tx.send(reply);
                    }
                    let empty = [0u8; 512];
                    let buf = if live {
                        let data = latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current();
                        data.get(&usb_univ).copied().unwrap_or(empty)
                    } else {
                        empty
                    };
                    let pkt = usb_pro_packet(&buf);
                    let wrote = unsafe { cf_write_serial(fd, pkt.as_ptr(), pkt.len()) };
                    if wrote > 0 { packets.fetch_add(1, Ordering::Relaxed); }
                    if !live { return Ok(()); }
                    next += Duration::from_millis(25);
                    if let Some(delay) = next.checked_duration_since(Instant::now()) {
                        thread::park_timeout(delay);
                    } else {
                        next = Instant::now();
                    }
                }
            })?;
            #[cfg(target_os = "macos")]
            {
                self.sent = 0;
                self.sender = Some(Sender { frames, running, count, rdm_tx: Some(rdm_tx), thread });
                return Ok(());
            }
        }

        if protocol == Protocol::UsbOpenDmx {
            let port_path = self.usb_port.trim().to_owned();
            if port_path.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "Select a USB-DMX serial port first"));
            }
            let usb_univ = self.usb_universe.max(1);
            #[cfg(target_os = "macos")]
            let fd = {
                let c_path = std::ffi::CString::new(port_path.clone()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid serial path"))?;
                let fd = unsafe { cf_open_serial_250k(c_path.as_ptr()) };
                if fd < 0 {
                    return Err(io::Error::other(format!("Could not open {port_path} at 250kbaud")));
                }
                fd
            };
            #[cfg(not(target_os = "macos"))]
            {
                let _ = usb_univ;
                return Err(io::Error::new(io::ErrorKind::Unsupported, "Open DMX serial output is currently supported on macOS"));
            }
            #[cfg(target_os = "macos")]
            let thread = thread::Builder::new().name("open dmx output".into()).spawn(move || {
                struct FdGuard(std::ffi::c_int);
                impl Drop for FdGuard { fn drop(&mut self) { unsafe { cf_close_serial(self.0); } } }
                let _guard = FdGuard(fd);
                let mut next = Instant::now();
                loop {
                    let live = run.load(Ordering::Acquire);
                    let empty = [0u8; 512];
                    let buf = if live {
                        let data = latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current();
                        data.get(&usb_univ).copied().unwrap_or(empty)
                    } else {
                        empty
                    };
                    let wrote = unsafe { cf_write_opendmx_frame(fd, buf.as_ptr()) };
                    if wrote > 0 { packets.fetch_add(1, Ordering::Relaxed); }
                    if !live { return Ok(()); }
                    next += Duration::from_millis(25);
                    if let Some(delay) = next.checked_duration_since(Instant::now()) {
                        thread::park_timeout(delay);
                    } else {
                        next = Instant::now();
                    }
                }
            })?;
            #[cfg(target_os = "macos")]
            {
                self.sent = 0;
                self.sender = Some(Sender { frames, running, count, rdm_tx: None, thread });
                return Ok(());
            }
        }

        if protocol == Protocol::Udmx {
            let usb_univ = self.usb_universe.max(1);
            #[cfg(target_os = "macos")]
            {
                if unsafe { cf_udmx_present() } == 0 {
                    return Err(io::Error::new(io::ErrorKind::NotFound, "No uDMX USB interface detected (VID 16C0 / PID 05DC)"));
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = usb_univ;
                return Err(io::Error::new(io::ErrorKind::Unsupported, "uDMX output is currently supported on macOS"));
            }
            #[cfg(target_os = "macos")]
            let thread = thread::Builder::new().name("udmx output".into()).spawn(move || {
                let mut next = Instant::now();
                loop {
                    let live = run.load(Ordering::Acquire);
                    let empty = [0u8; 512];
                    let buf = if live {
                        let data = latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current();
                        data.get(&usb_univ).copied().unwrap_or(empty)
                    } else {
                        empty
                    };
                    let rc = unsafe { cf_udmx_send(buf.as_ptr()) };
                    if rc >= 0 { packets.fetch_add(1, Ordering::Relaxed); }
                    if !live { return Ok(()); }
                    next += Duration::from_millis(25);
                    if let Some(delay) = next.checked_duration_since(Instant::now()) {
                        thread::park_timeout(delay);
                    } else {
                        next = Instant::now();
                    }
                }
            })?;
            #[cfg(target_os = "macos")]
            {
                self.sent = 0;
                self.sender = Some(Sender { frames, running, count, rdm_tx: None, thread });
                return Ok(());
            }
        }

        let dest = if protocol == Protocol::Sacn && self.dest.trim().eq_ignore_ascii_case("multicast") {
            None
        } else {
            Some(self.dest.trim().parse::<Ipv4Addr>().map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Enter a valid IPv4 address"))?)
        };
        let multi_bcast = if protocol == Protocol::ArtNet
            && matches!(dest, Some(ip) if ip == Ipv4Addr::BROADCAST || ip == Ipv4Addr::new(2, 255, 255, 255))
        {
            ipv4_broadcasts()
        } else {
            Vec::new()
        };
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        let cid = self.cid;
        let priority = self.priority;
        let sync_enabled = self.sync_enabled;
        let sacn_sync_u = if sync_enabled && protocol == Protocol::Sacn {
            if self.sync_universe > 0 { self.sync_universe.clamp(1, 63999) } else { 1 }
        } else {
            0
        };
        let thread = thread::Builder::new().name("lighting output".into()).spawn(move || {
            let mut sequence = BTreeMap::<u16, u8>::new();
            let mut sync_seq = 0u8;
            let mut send = |universe: u16, frame: &[u8; 512], end: bool, sync_u: u16| -> io::Result<()> {
                let seq = sequence.entry(universe).or_default();
                *seq = seq.wrapping_add(1);
                if protocol == Protocol::ArtNet && *seq == 0 { *seq = 1; }
                let data = packet_with_sync(protocol, universe, *seq, &cid, priority, end, sync_u, frame)?;
                if protocol == Protocol::ArtNet && !multi_bcast.is_empty() {
                    for &bip in &multi_bcast {
                        let _ = socket.send_to(&data, (bip, dest_port));
                        packets.fetch_add(1, Ordering::Relaxed);
                    }
                } else {
                    let ip = dest.unwrap_or_else(|| Ipv4Addr::new(239, 255, (universe >> 8) as u8, universe as u8));
                    socket.send_to(&data, (ip, dest_port))?;
                    packets.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            };
            let mut active = Vec::<u16>::new();
            let mut next = Instant::now();
            loop {
                let live = run.load(Ordering::Acquire);
                let data = if live {
                    latest.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?.current()
                } else {
                    Frames::new()
                };
                for &universe in &active {
                    if !data.contains_key(&universe) {
                        // sACN receivers ignore the data of Stream_Terminated packets, so ordinary zero
                        // frames go first; only then is the stream terminated.
                        if protocol == Protocol::Sacn {
                            for _ in 0..3 { send(universe, &[0; 512], false, 0)?; }
                            for _ in 0..3 { send(universe, &[0; 512], true, 0)?; }
                        } else {
                            send(universe, &[0; 512], true, 0)?;
                        }
                    }
                }
                if !live { return Ok(()); }
                for (&universe, frame) in &data {
                    send(universe, frame, false, sacn_sync_u)?;
                }
                // P3.3: Emit ArtSync (0x5200) or sACN E1.31 Sync (49B) after sending all active universes.
                if sync_enabled && !data.is_empty() {
                    if protocol == Protocol::ArtNet {
                        let sync_pkt = artsync_packet();
                        if !multi_bcast.is_empty() {
                            for &bip in &multi_bcast {
                                let _ = socket.send_to(&sync_pkt, (bip, dest_port));
                                packets.fetch_add(1, Ordering::Relaxed);
                            }
                        } else if let Some(ip) = dest {
                            let _ = socket.send_to(&sync_pkt, (ip, dest_port));
                            packets.fetch_add(1, Ordering::Relaxed);
                        }
                    } else if protocol == Protocol::Sacn && sacn_sync_u > 0 {
                        sync_seq = sync_seq.wrapping_add(1);
                        if let Ok(sync_pkt) = sacn_sync_packet(&cid, sync_seq, sacn_sync_u) {
                            let ip = dest.unwrap_or_else(|| {
                                Ipv4Addr::new(239, 255, (sacn_sync_u >> 8) as u8, sacn_sync_u as u8)
                            });
                            let _ = socket.send_to(&sync_pkt, (ip, dest_port));
                            packets.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                active.clear();
                active.extend(data.keys().copied());
                next += Duration::from_millis(25);
                if let Some(delay) = next.checked_duration_since(Instant::now()) {
                    thread::park_timeout(delay);
                } else {
                    next = Instant::now();
                }
            }
        })?;
        self.sent = 0;
        self.sender = Some(Sender { frames, running, count, rdm_tx: None, thread });
        Ok(())
    }

    /// Hands the sender the next frame and the pyro/laser slots it must cut if frames stop arriving.
    pub fn tick(&mut self, frames: &Frames, hazard: &[(u16, usize)]) -> io::Result<()> {
        let Some(s) = &self.sender else { return Ok(()) };
        if s.thread.is_finished() {
            let s = self.sender.take().unwrap();
            self.sent = s.count.load(Ordering::Relaxed);
            return s.thread.join().unwrap_or_else(|_| Err(io::Error::other("Lighting output stopped unexpectedly")));
        }
        self.sent = s.count.load(Ordering::Relaxed);
        let mut latest = s.frames.lock().map_err(|_| io::Error::other("Lost the lighting frame"))?;
        if latest.frames != *frames { latest.frames.clone_from(frames); }
        if latest.hazard != hazard { latest.hazard = hazard.to_vec(); }
        latest.at = Instant::now();
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.sender.take() {
            s.running.store(false, Ordering::Release);
            s.thread.thread().unpark();
            let _ = s.thread.join();
            self.sent = s.count.load(Ordering::Relaxed);
        }
    }
}
impl Drop for Output { fn drop(&mut self) { self.stop(); } }

/* ---- DMX Input (Art-Net OpDmx 0x5000 / sACN E1.31) & HTP Merge ---- */

#[allow(dead_code)]
pub fn merge_htp(desk_frames: &mut Frames, in_frames: &Frames) {
    for (&u, in_buf) in in_frames {
        let dst = desk_frames.entry(u).or_insert([0u8; 512]);
        for (d, &s) in dst.iter_mut().zip(in_buf.iter()) {
            if s > *d { *d = s; }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DmxSourceInfo {
    pub universe: u16,
    pub ip: String,
    pub source_name: String,
    pub priority: u8,
    pub sacn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniverseConflict {
    pub universe: u16,
    pub reason: String,
    pub sources: Vec<String>,
}

/// Pure multi-source universe conflict detector (P3.2):
/// flags universes with >= 2 active external DMX sources, conflict with Lumora's active output,
/// or a discovered Art-Net node reporting active HTP/LTP merge (`GoodOutputA & 0x08`).
pub fn detect_universe_conflicts(
    sources: &[DmxSourceInfo],
    active_output_universes: &[u16],
    nodes: &[ArtNetNode],
) -> Vec<UniverseConflict> {
    let mut by_u: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for s in sources {
        let label = if s.source_name.is_empty() {
            format!("{} (P{})", s.ip, s.priority)
        } else {
            format!("{} @ {} (P{})", s.source_name, s.ip, s.priority)
        };
        let entry = by_u.entry(s.universe).or_default();
        if !entry.contains(&label) {
            entry.push(label);
        }
    }
    let mut out_set = std::collections::BTreeSet::new();
    for &u in active_output_universes {
        if u > 0 {
            out_set.insert(u);
        }
    }
    let mut merging_nodes: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for n in nodes {
        if !n.merging {
            continue;
        }
        for (i, &u) in n.universes.iter().enumerate() {
            if n.good_output.get(i).is_some_and(|&g| g & 0x08 != 0) {
                merging_nodes
                    .entry(u)
                    .or_default()
                    .push(format!("{} ({})", n.short_name, n.ip));
            }
        }
    }

    let mut all_u = std::collections::BTreeSet::new();
    all_u.extend(by_u.keys().copied());
    all_u.extend(merging_nodes.keys().copied());

    let mut conflicts = Vec::new();
    for u in all_u {
        let mut reasons = Vec::new();
        let mut srcs = by_u.get(&u).cloned().unwrap_or_default();
        if srcs.len() >= 2 {
            reasons.push(format!("{} external sources driving U{u}", srcs.len()));
        }
        if !srcs.is_empty() && out_set.contains(&u) {
            reasons.push(format!("External DMX source overlaps active Lumora output on U{u}"));
            srcs.push("Lumora Output".to_string());
        }
        if let Some(mn) = merging_nodes.get(&u) {
            reasons.push(format!("Art-Net node merging multiple controllers on U{u}"));
            for label in mn {
                if !srcs.contains(label) {
                    srcs.push(label.clone());
                }
            }
        }
        if !reasons.is_empty() {
            conflicts.push(UniverseConflict {
                universe: u,
                reason: reasons.join("; "),
                sources: srcs,
            });
        }
    }
    conflicts
}

type Source=[u8;16];
pub type InputEvent=(Instant,u16,Option<[u8;512]>);
const SOURCE_TIMEOUT:Duration=Duration::from_millis(2500);
struct Stream{
    sequence:u8,
    seen:Instant,
    ip:Ipv4Addr,
    source_name:String,
    priority:u8,
    sacn:bool,
    active:Option<(u8,Instant,[u8;512])>,
    pending:Option<(u16,u8,[u8;512])>,
}
#[derive(Default)]
struct Receiver{
    streams:BTreeMap<(u16,Source),Stream>,
    synced:BTreeMap<Source,Instant>,
    sync_sequences:BTreeMap<(Source,u16),(u8,Instant)>,
    current:Frames,events:std::collections::VecDeque<InputEvent>,
    dropped:u64,
}
impl Receiver{
    fn active_sources(&self, now: Instant) -> Vec<DmxSourceInfo> {
        let mut out = Vec::new();
        for (&(u, _), s) in &self.streams {
            if now.duration_since(s.seen) >= SOURCE_TIMEOUT {
                continue;
            }
            out.push(DmxSourceInfo {
                universe: u,
                ip: s.ip.to_string(),
                source_name: s.source_name.clone(),
                priority: s.priority,
                sacn: s.sacn,
            });
        }
        out.sort_by(|a, b| a.universe.cmp(&b.universe).then(a.ip.cmp(&b.ip)).then(a.source_name.cmp(&b.source_name)));
        out
    }
    fn publish(&mut self,u:u16,at:Instant){
        let value=self.streams.range((u,[0;16])..=(u,[255;16]))
            .filter_map(|(_,s)|s.active.as_ref()).max_by_key(|(priority,time,_)|(*priority,*time)).map(|a|a.2);
        if self.current.get(&u)==value.as_ref(){return}
        if let Some(data)=value{self.current.insert(u,data);}else{self.current.remove(&u);}
        if self.events.len()==4096{self.events.pop_front();self.dropped+=1;}
        self.events.push_back((at,u,value));
    }
    fn expire(&mut self,at:Instant){
        let mut dirty=Vec::new();
        self.streams.retain(|(u,_),s|{
            if at.duration_since(s.seen)>=SOURCE_TIMEOUT{dirty.push(*u);false}else{true}
        });
        self.synced.retain(|_,t|at.duration_since(*t)<Duration::from_secs(4));
        self.sync_sequences.retain(|_,(_,t)|at.duration_since(*t)<SOURCE_TIMEOUT);
        for u in dirty{self.publish(u,at);}
    }
    fn sync(&mut self,source:Source,group:u16,now:Instant){
        let mut dirty=Vec::new();
        for (&(u,id),s) in &mut self.streams{
            if id==source && s.pending.as_ref().is_some_and(|(g,_,_)|*g==group){
                s.active=s.pending.take().map(|(_,priority,data)|(priority,now,data));
                dirty.push(u);
            }
        }
        for u in dirty{self.publish(u,now);}
    }
    fn receive(&mut self,b:&[u8],ip:Ipv4Addr,sacn:bool,now:Instant)->bool{
        let be=|i:usize|u16::from_be_bytes([b[i],b[i+1]]);
        let (src,u,seq,priority,sync,end,source_name,payload)=if sacn{
            if b.len()<49 || b[..4]!=[0,16,0,0] || &b[4..16]!=b"ASC-E1.17\0\0\0"
                || [16,38].iter().any(|&i|be(i)!=0x7000|(b.len()-i) as u16){return false}
            let id:Source=b[22..38].try_into().unwrap();
            if b[18..22]==[0,0,0,8] && b[40..44]==[0,0,0,1] {
                let group=be(45);
                if b.len()!=49 || !(1..=63999).contains(&group){return false}
                if let Some(&(seq,at))=self.sync_sequences.get(&(id,group)){
                    let d=b[44].wrapping_sub(seq);
                    if (d==0 || d>236) && now.duration_since(at)<SOURCE_TIMEOUT{return false}
                }else if self.sync_sequences.len()>=4096{return false}
                self.sync_sequences.insert((id,group),(b[44],now));
                self.sync(id,group,now);
                return true
            }
            if b.len()<126 || b[18..22]!=[0,0,0,4] || b[40..44]!=[0,0,0,2] ||
                be(115)!=(0x7000|(b.len()-115) as u16) || b[117..123]!=[2,0xa1,0,0,0,1] ||
                b[125]!=0 || b[108]>200 || b[112]&0x80!=0 || be(109)>63999 ||
                !(1..=63999).contains(&be(113)) || !(1..=513).contains(&be(123)) || be(123) as usize+125!=b.len(){return false}
            let name_raw=&b[44..108];
            let end_idx=name_raw.iter().position(|&c|c==0).unwrap_or(name_raw.len());
            let name=String::from_utf8_lossy(&name_raw[..end_idx]).trim().to_owned();
            (id,be(113),b[111],b[108],be(109),b[112]&0x40!=0,name,&b[126..])
        }else{
            if b.len()<14 || &b[..8]!=b"Art-Net\0" || be(10)<14{return false}
            let id=ip.to_ipv6_mapped().octets();
            if b.len()==14 && b[8..10]==[0,0x52]{
                if self.synced.len()<256||self.synced.contains_key(&id){self.synced.insert(id,now);}
                self.sync(id,1,now);
                return true
            }
            if b.len()<18 || b[8..10]!=[0,0x50] || b[15]>127 || !(2..=512).contains(&be(16)) || be(16)%2!=0 || be(16) as usize+18!=b.len(){return false}
            let group=u16::from(self.synced.contains_key(&id));
            (id,u16::from_le_bytes([b[14],b[15]])+1,b[12],100,group,false,format!("Art-Net {ip}"),&b[18..])
        };
        let key=(u,src);
        if let Some(s)=self.streams.get(&key){
            let d=seq.wrapping_sub(s.sequence);
            if (sacn || (seq!=0 && s.sequence!=0)) && (d==0||d>236) && now.duration_since(s.seen)<SOURCE_TIMEOUT{return false}
        }else if self.streams.len()>=4096{return false}
        if end{
            self.streams.remove(&key);
        }else{
            let mut data=[0;512];
            data[..payload.len()].copy_from_slice(payload);
            let mut stream=Stream{sequence:seq,seen:now,ip,source_name,priority,sacn,active:Some((priority,now,data)),pending:None};
            if sync!=0{
                stream.active=self.streams.get(&key).and_then(|s|s.active);
                stream.pending=Some((sync,priority,data));
            }
            self.streams.insert(key,stream);
        }
        self.publish(u,now);
        true
    }
}

pub struct DmxInput {
    pub timecode:ArtClock,
    pub interface:String,
    pub sync_universe:u16,
    pub dropped:u64,
    pub stale:bool,
    pub port: u16,
    pub sacn: bool,
    frames: Arc<Mutex<Receiver>>,
    running: Arc<AtomicBool>,
    packets: Arc<AtomicU64>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Default for DmxInput {
    fn default() -> Self {
        Self {
            port: 6454,
            sacn: false,interface:"0.0.0.0".into(),sync_universe:0,dropped:0,stale:false,
            timecode:Default::default(),
            frames: Arc::new(Mutex::new(Receiver::default())),
            running: Arc::new(AtomicBool::new(false)),
            packets: Arc::new(AtomicU64::new(0)),
            thread: None,
        }
    }
}

impl DmxInput {
    pub fn enabled(&self) -> bool { self.thread.is_some() }

    pub fn received(&self) -> u64 { self.packets.load(Ordering::Relaxed) }

    #[cfg(test)]
    pub fn start(&mut self, port:u16,sacn:bool)->io::Result<()>{self.listen(port,sacn,Default::default())}
    pub fn listen(&mut self,port:u16,sacn:bool,universes:std::collections::BTreeSet<u16>)->io::Result<()>{
        self.start_input(port,sacn,universes,false)
    }
    pub fn listen_timecode(&mut self,port:u16)->io::Result<()>{
        self.start_input(port,false,Default::default(),true)
    }
    fn start_input(&mut self,port:u16,sacn:bool,mut universes:std::collections::BTreeSet<u16>,clock_only:bool)->io::Result<()>{
        self.stop();
        let socket = if !sacn && port == 6454 {
            bind_udp_reuse(port).or_else(|_| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)))?
        } else {
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?
        };
        if sacn{
            let iface=self.interface.parse::<Ipv4Addr>().map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"Expected local interface IPv4 address"))?;
            if self.sync_universe>0{universes.insert(self.sync_universe);}
            for u in universes{
                socket.join_multicast_v4(&Ipv4Addr::new(239,255,(u>>8) as u8,u as u8),&iface)?;
            }
        }
        socket.set_nonblocking(true)?;
        self.port = port;
        self.sacn = sacn;
        self.running.store(true, Ordering::Release);
        self.packets.store(0, Ordering::Relaxed);
        let frames = self.frames.clone();
        let running = self.running.clone();
        let packets = self.packets.clone();
        let clock=self.timecode.clone();
        let handle = thread::Builder::new().name("dmx input".into()).spawn(move || {
            let mut buf = [0u8; 1024];
            while running.load(Ordering::Acquire) {
                match socket.recv_from(&mut buf) {
                    Ok((n, std::net::SocketAddr::V4(peer))) => {
                        if (!sacn && clock.record(&buf[..n])) || clock_only {continue;}
                        if let Ok(mut state)=frames.lock(){
                            if state.receive(&buf[..n],*peer.ip(),sacn,Instant::now()){
                                packets.fetch_add(1,Ordering::Relaxed);
                            }
                        }
                    }
                    Ok(_)=>{}
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        })?;
        self.thread = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard)=self.frames.lock(){*guard=Receiver::default();}
        self.stale=false;
        self.dropped=0;
    }

    pub fn drain(&mut self)->(Frames,std::collections::VecDeque<InputEvent>){
        let Ok(mut r)=self.frames.lock()else{return Default::default()};
        r.expire(Instant::now());
        self.stale=r.current.is_empty() && self.received()>0;
        self.dropped=r.dropped;
        (r.current.clone(),std::mem::take(&mut r.events))
    }

    #[allow(dead_code)]
    pub fn active_sources(&self) -> Vec<DmxSourceInfo> {
        let Ok(r) = self.frames.lock() else { return Vec::new() };
        r.active_sources(Instant::now())
    }

    #[allow(dead_code)]
    pub fn universe_conflicts(
        &self,
        active_output_universes: &[u16],
        nodes: &[ArtNetNode],
    ) -> Vec<UniverseConflict> {
        detect_universe_conflicts(&self.active_sources(), active_output_universes, nodes)
    }
}

impl Drop for DmxInput { fn drop(&mut self) { self.stop(); } }

/* ---- Art-Net Timecode (OpTimeCode 0x9700) ---- */

pub fn arttimecode_packet(seconds: f32, fps: u32) -> [u8; 19] {
    let fps_val = match fps { 24 => 24, 25 => 25, _ => 30 };
    let tc_type: u8 = match fps { 24 => 0, 25 => 1, 29 => 2, _ => 3 };
    let total_frames = (seconds.max(0.0) * fps_val as f32).floor() as u64;
    let fr = (total_frames % fps_val as u64) as u8;
    let total_secs = total_frames / fps_val as u64;
    let sec = (total_secs % 60) as u8;
    let min = ((total_secs / 60) % 60) as u8;
    let hr = ((total_secs / 3600) % 24) as u8;

    let mut p = [0u8; 19];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&0x9700u16.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p[14] = fr;
    p[15] = sec;
    p[16] = min;
    p[17] = hr;
    p[18] = tc_type;
    p
}

// Reuse an existing Art-Net listener. No DMX merge or ArtPoll reply is
// enabled just because the operator selected timecode.
#[derive(Default,Clone)]
pub struct ArtClock(Arc<Mutex<std::collections::VecDeque<(Instant,TimeSignal)>>>);
impl ArtClock{
    pub fn record(&self,packet:&[u8])->bool{
        let Some(frame)=parse_arttimecode(packet) else{return false;};
        if let Ok(mut q)=self.0.lock(){
            if q.len()>=128{q.pop_front();}
            q.push_back((Instant::now(),frame));
        }
        true
    }
    pub fn drain(&self)->Vec<(Instant,TimeSignal)>{
        self.0.lock().map(|mut q|q.drain(..).collect()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeSignal {
    Frame {number:u32,fps:u32},
    DropFrame,
}
impl TimeSignal {
    pub fn hms(hours:u8,minutes:u8,seconds:u8,frames:u8,kind:u8)->Option<Self>{
        let fps=match kind{0=>24,1=>25,2|3=>30,_=>return None};
        if hours>=24 || minutes>=60 || seconds>=60 || frames as u32>=fps{return None;}
        if kind==2{return Some(Self::DropFrame);}
        let number=(hours as u32*3600+minutes as u32*60+seconds as u32)*fps+frames as u32;
        Some(Self::Frame{number,fps})
    }
}

pub fn parse_arttimecode(buf:&[u8])->Option<TimeSignal>{
    if buf.len()<19 || &buf[..10]!=b"Art-Net\0\0\x97" || u16::from_be_bytes([buf[10],buf[11]])<14{return None;}
    TimeSignal::hms(buf[17],buf[16],buf[15],buf[14],buf[18])
}

pub fn send_arttimecode(dest: &str, seconds: f32, fps: u32) {
    let Ok(ip) = dest.trim().parse::<Ipv4Addr>() else { return };
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return };
    let _ = socket.set_broadcast(true);
    let pkt = arttimecode_packet(seconds, fps);
    let _ = socket.send_to(&pkt, (ip, 6454));
}

/* ---- Timecode Flywheel ---- */
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum TcStatus { #[default] Waiting, Locked, Coasting, Lost }

#[derive(Default)]
pub struct TimecodeFlywheel {
    pub status:TcStatus,
    pub fps:u32,
    last:Option<(u32,f64)>,
    pending:Option<(u32,u32,f64,u8)>,
    pub locate:bool,
}

impl TimecodeFlywheel {
    const COAST:f64=12.;
    /// Keep frame numbers integral up to the project start offset. Repeated
    /// timestamps are not a fresh clock, even when the sender repeats forever.
    pub fn on_frame(&mut self,number:u32,fps:u32,at:f64)->bool{
        if !matches!(fps,24|25|30) || number>=86400*fps || !at.is_finite(){return false;}
        let rate=f64::from(fps);
        if let Some((prev,when))=self.last{
            if at<when || (fps==self.fps && number==prev){return false;}
            let elapsed=(at-when)*rate;
            let delta=f64::from(number)-f64::from(prev);
            if self.status==TcStatus::Lost || fps!=self.fps || delta<0. || elapsed>Self::COAST+1e-6 || (delta-elapsed).abs()>4. {
                let count=match self.pending{
                    Some((n,r,stamp,k)) if r==fps && at>=stamp && (at-stamp)*rate<=Self::COAST=>{
                        if n==number{return false;}
                        if number>n && number-n<=4{k+1}else{1}
                    }
                    _=>1,
                };
                if count<3{self.pending=Some((number,fps,at,count));return false;}
                self.locate=true;
            }
        }else{self.locate=true;}
        self.last=Some((number,at));
        self.fps=fps;
        self.status=TcStatus::Locked;
        self.pending=None;
        true
    }

    /// Clamp against the last packet's capture time, even on a late UI tick.
    pub fn sample(&mut self,now:f64)->Option<f64>{
        let (number,at)=self.last?;
        let fps=f64::from(self.fps);
        let age=((now-at)*fps).max(0.);
        self.status=if age>=Self::COAST-1e-6 {TcStatus::Lost}
            else if age>2.5 {TcStatus::Coasting}else{TcStatus::Locked};
        Some((f64::from(number)+age.min(Self::COAST))/fps)
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn priorities_sync_and_timeout(){
        let now=Instant::now();
        let mut r=Receiver::default();
        let ip=Ipv4Addr::LOCALHOST;
        let data=|id,seq,priority,level,end|packet(Protocol::Sacn,7,seq,&[id;16],priority,end,&[level;512]).unwrap();
        let hi=data(1,255,130,23,false);
        assert!(r.receive(&hi,ip,true,now));
        assert!(!r.receive(&hi,ip,true,now));
        assert!(r.receive(&data(1,0,130,24,false),ip,true,now));
        assert!(!r.receive(&data(1,254,130,99,false),ip,true,now));
        assert!(r.receive(&data(2,1,100,78,false),ip,true,now));
        assert_eq!(r.current[&7][0],24);
        assert!(r.receive(&data(1,1,130,0,true),ip,true,now));
        assert_eq!(r.current[&7][0],78);
        let mut next=data(2,2,100,33,false);
        next[110]=12;
        assert!(r.receive(&next,ip,true,now));
        assert_eq!(r.current[&7][0],78);
        let mut sync=next[..49].to_vec();
        sync[21]=8;sync[43]=1;sync[45]=0;sync[46]=12;
        sync[16..18].copy_from_slice(&0x7021u16.to_be_bytes());sync[38..40].copy_from_slice(&0x700bu16.to_be_bytes());
        assert!(r.receive(&sync,ip,true,now));
        assert_eq!(r.current[&7][0],33);
        assert!(!r.receive(&sync,ip,true,now));
        assert!(!r.receive(&next[..125],ip,true,now));
        r.expire(now+SOURCE_TIMEOUT);
        assert!(r.current.is_empty());
        assert_eq!(r.events.len(),5);
    }

    #[test]
    fn art_sync_and_no_stale_partial_bytes(){
        let mut r=Receiver::default();
        let now=Instant::now();
        let ip=Ipv4Addr::LOCALHOST;
        let mut pkt=packet(Protocol::ArtNet,1,1,&[0;16],0,false,&[9;512]).unwrap();
        for n in 0..pkt.len(){assert!(!r.receive(&pkt[..n],ip,false,now));}
        assert!(r.receive(&pkt,ip,false,now));
        let mut sync=pkt[..14].to_vec();
        sync[9]=0x52;
        assert!(r.receive(&sync,ip,false,now));
        pkt.truncate(20);
        pkt[12]=2;pkt[16]=0;pkt[17]=2;pkt[18]=4;
        assert!(r.receive(&pkt,ip,false,now));
        assert_eq!(r.current[&1][0],9);
        assert!(r.receive(&sync,ip,false,now));
        assert_eq!(&r.current[&1][..3],&[4,9,0]);
    }
}
