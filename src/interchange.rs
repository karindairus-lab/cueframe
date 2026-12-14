//! Pure Rust fixture & patch importer: GDTF 1.1/1.2, MVR 1.6, QXF, OFL/Lumora JSON,
//! FreeStyler `.fxt`/`.pff`, CSV, and grandMA2 "Only XML" (`<MA>`).

use crate::model::{v, FixtureModelMesh, MAX_GDTF_PROFILE_TRIS};
use crate::xml_io::{self, XmlNode};
use crate::zip_io::ZipArchive;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

const MAX_IMPORT_FILE_BYTES: u64 = 96 * 1024 * 1024;
const MAX_ARCHIVE_ENTRY_BYTES: usize = 32 * 1024 * 1024;
const MAX_GOBO_PNG_BYTES: usize = 256 * 1024;
const MAX_MVR_MESHES: usize = 300;
const MAX_MVR_TRIS: usize = 100_000;
const MAX_MVR_ASSET_BYTES: u64 = 96_000_000;

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Point {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Imported {
    #[serde(default)]
    pub profiles: Vec<Value>,
    #[serde(default)]
    pub raw_profiles: Vec<Value>,
    #[serde(default)]
    pub fixtures: Vec<(String, usize, u16, u16, Point, Point)>,
    #[serde(default)]
    pub uuids: Vec<String>,
    #[serde(default)]
    pub fixture_ids: Vec<String>,
    #[serde(default)]
    pub mvr_layers: Vec<String>,
    #[serde(default)]
    pub mvr_classes: Vec<String>,
    #[serde(default)]
    pub meshes: Vec<(String, Vec<[Point; 3]>)>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

pub fn read(path: &Path) -> Result<Imported, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_IMPORT_FILE_BYTES {
        return Err("The import exceeds the 96 MB limit.".to_string());
    }
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{}", s.to_ascii_lowercase()))
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Fixture");

    match ext.as_str() {
        ".gdtf" => {
            let modes = parse_gdtf(&data)?;
            Ok(Imported {
                profiles: modes.into_iter().map(|(_, p)| p).collect(),
                ..Default::default()
            })
        }
        ".mvr" => parse_mvr(&data),
        ".qxf" => {
            let profiles = parse_qxf(&data, stem)?;
            Ok(Imported {
                profiles,
                ..Default::default()
            })
        }
        ".json" => {
            let (profiles, raw_profiles) = parse_ofl_or_lumora_json(&data, stem)?;
            Ok(Imported {
                profiles,
                raw_profiles,
                ..Default::default()
            })
        }
        ".csv" => parse_csv(&data),
        ".fxt" => {
            let raw = parse_fxt(&data, stem)?;
            Ok(Imported {
                raw_profiles: vec![raw],
                ..Default::default()
            })
        }
        ".pff" => {
            let raw = parse_pff(&data, stem)?;
            Ok(Imported {
                raw_profiles: vec![raw],
                ..Default::default()
            })
        }
        ".xml" => parse_ma2_xml(&data, stem),
        _ => Err(
            "Choose a GDTF, QXF, OFL JSON, MVR, grandMA2 XML, .fxt, .pff or exported CSV file."
                .to_string(),
        ),
    }
}

// ---------------------------------------------------------------------------
// Attribute normalization & profile helpers
// ---------------------------------------------------------------------------

pub fn attr(name: &str) -> &'static str {
    let n: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    const TABLE: &[(&[&str], &str)] = &[
        (&["panfine", "finepan"], "panFine"),
        (&["tiltfine", "finetilt"], "tiltFine"),
        (&["dimmerfine", "finedimmer", "intensityfine", "masterfine"], "dimmerFine"),
        (&["redfine", "coloraddrfine", "finered"], "redFine"),
        (&["greenfine", "coloraddgfine", "finegreen"], "greenFine"),
        (&["bluefine", "coloraddbfine", "fineblue"], "blueFine"),
        (&["cyanfine", "colorsubcfine", "finecyan"], "cyanFine"),
        (&["magentafine", "colorsubmfine", "finemagenta"], "magentaFine"),
        (&["yellowfine", "colorsubyfine", "fineyellow"], "yellowFine"),
        (&["zoomfine", "finezoom"], "zoomFine"),
        (&["focusfine", "finefocus"], "focusFine"),
        (
            &[
                "goborotationfine",
                "goborotatefine",
                "gobo1posrotatefine",
                "gobo1rotatefine",
                "gobo1rotationfine",
            ],
            "goboRotationFine",
        ),
        (
            &[
                "prismrotationfine",
                "prismrotatefine",
                "prism1posrotatefine",
                "prism1rotatefine",
                "prism1rotationfine",
            ],
            "prismRotationFine",
        ),
        (
            &["shutterrot", "shutterrotation", "bladerot", "bladerotation", "shaperrot", "framingrot"],
            "bladeRot",
        ),
        (&["strobe"], "strobe"),
        (&["blade1", "shutter1"], "blade1"),
        (&["blade2", "shutter2"], "blade2"),
        (&["blade3", "shutter3"], "blade3"),
        (&["blade4", "shutter4"], "blade4"),
        (&["shutter"], "strobe"),
        (&["coloraddr", "red"], "red"),
        (&["coloraddg", "green"], "green"),
        (&["coloraddb", "blue"], "blue"),
        (&["coloraddw", "white"], "white"),
        (&["coloradda", "amber"], "amber"),
        (&["coloradduv", "uv", "ultraviolet"], "uv"),
        (&["colorsubc", "cyan"], "cyan"),
        (&["colorsubm", "magenta"], "magenta"),
        (&["colorsuby", "yellow"], "yellow"),
        (&["cto"], "cto"),
        (&["ctb"], "ctb"),
        (&["animationwheel", "animation1", "animation"], "animation"),
        (&["ctc", "colortemperature", "colortemp"], "ctc"),
        (&["dimmer", "intensity", "master"], "dimmer"),
        (&["pantilt", "ptspeed"], "speed"),
        (&["pan"], "pan"),
        (&["tilt"], "tilt"),
        (
            &["goborotation", "goborotate", "gobo1posrotate", "gobo1rotate", "gobo1rotation"],
            "goboRotation",
        ),
        (
            &["prismrotation", "prismrotate", "prism1posrotate", "prism1rotate", "prism1rotation"],
            "prismRotation",
        ),
        (&["colorwheel", "colourwheel", "color1", "color2", "color3"], "colorWheel"),
        (&["gobo2"], "gobo2"),
        (&["gobo"], "gobo"),
        (&["iris"], "iris"),
        (&["zoom"], "zoom"),
        (&["prism"], "prism"),
        (&["frost"], "frost"),
        (&["focus"], "focus"),
    ];
    for &(aliases, dest) in TABLE {
        if aliases.iter().any(|k| n.starts_with(k) || n.ends_with(k)) {
            return dest;
        }
    }
    "unused"
}

fn is_fine_capable(a: &str) -> bool {
    matches!(
        a,
        "pan"
            | "tilt"
            | "dimmer"
            | "red"
            | "green"
            | "blue"
            | "cyan"
            | "magenta"
            | "yellow"
            | "zoom"
            | "focus"
            | "goboRotation"
            | "prismRotation"
    )
}

pub fn effect_kind(text: &str) -> Option<&'static str> {
    let t = text.to_ascii_lowercase();
    let b = t.as_bytes();
    if b.windows(5).enumerate().any(|(i, w)| {
        w == b"spark" && !b.get(i + 5..i + 7).is_some_and(|tail| tail == b"le")
    }) {
        return Some("Spark machine");
    }
    const EFFECTS: &[(&str, &str)] = &[
        ("laser", "Laser"),
        ("flame", "Flame machine"),
        ("co2", "CO2 jet"),
        ("confetti", "Confetti"),
        ("pyro", "Flame machine"),
        ("hazer", "Hazer"),
        ("haze", "Hazer"),
        ("smoke", "Fog machine"),
        ("fog", "Fog machine"),
    ];
    EFFECTS
        .iter()
        .find(|(k, _)| t.contains(k))
        .map(|(_, kind)| *kind)
}

fn is_light_type(text: &str) -> bool {
    const LIGHT_TYPES: &[&str] = &[
        "moving head",
        "scanner",
        "color changer",
        "colour changer",
        "dimmer",
        "strobe",
        "blinder",
        "led bar",
        "pixel bar",
        "matrix",
        "par",
        "wash",
        "spot",
        "beam",
        "barrel scanner",
        "light",
    ];
    let t = text.to_ascii_lowercase();
    LIGHT_TYPES.iter().any(|w| t.contains(w))
}

fn build_profile(
    name: &str,
    channels: &[String],
    types: &[&str],
    labels: Option<&[String]>,
) -> Result<Map<String, Value>, String> {
    if channels.is_empty() || channels.len() > 512 {
        return Err("A profile must use between 1 and 512 addresses.".to_string());
    }
    let red_count = channels.iter().filter(|c| c.as_str() == "red").count();
    let mut kind = if channels.iter().any(|c| c == "pan") {
        "Moving head"
    } else if red_count > 1 {
        "Pixel bar"
    } else if red_count > 0 {
        "Wash"
    } else {
        "Spot"
    };
    let mut known = false;
    for t in types {
        if let Some(found) = effect_kind(t) {
            kind = found;
            known = true;
            break;
        }
        if is_light_type(t) {
            known = true;
        }
    }
    let mut out = Map::new();
    out.insert("name".into(), json!(name));
    out.insert("kind".into(), json!(kind));
    out.insert("channels".into(), json!(channels));
    out.insert("pan".into(), json!(540.0));
    out.insert("tilt".into(), json!(270.0));
    if let Some(lbls) = labels {
        if lbls.len() == channels.len() {
            out.insert("labels".into(), json!(lbls));
        }
    }
    if !known && channels.iter().any(|c| c == "unused") {
        out.insert("unverified".into(), json!(true));
    }
    Ok(out)
}

pub fn safe_lamp_default(candidate: i32, reset_val: i32) -> u8 {
    let val = candidate.clamp(0, 255);
    if reset_val > 0 && (val - reset_val).abs() <= 5 {
        for alt in [0, 128, 64, 200] {
            if (alt - reset_val).abs() > 5 {
                return alt as u8;
            }
        }
    }
    val as u8
}

// ---------------------------------------------------------------------------
// GDTF 1.1 / 1.2
// ---------------------------------------------------------------------------

fn dmx_word(raw: &str, width: usize) -> Result<u32, String> {
    let s = raw.trim();
    let (val_s, size, shift) = if let Some((l, r)) = s.split_once('/') {
        let shift = r.ends_with('s') || r.ends_with('S');
        let r_num = r.trim_end_matches(['s', 'S']);
        let n: usize = r_num
            .parse()
            .map_err(|_| format!("Invalid GDTF DMX value {raw}"))?;
        if !(1..=4).contains(&n) {
            return Err(format!("Invalid GDTF DMX value {raw}"));
        }
        (l, n, shift)
    } else {
        (s, width.clamp(1, 4), false)
    };
    let val: u64 = val_s
        .parse()
        .map_err(|_| format!("Invalid GDTF DMX value {raw}"))?;
    let max_val = 1u64 << (8 * size);
    if val >= max_val {
        return Err("GDTF value exceeds its byte count".to_string());
    }
    let data = (val as u32).to_be_bytes();
    let src = &data[4 - size..4];
    let mut repeated = Vec::with_capacity(width * 2);
    repeated.extend_from_slice(src);
    if shift {
        repeated.extend(std::iter::repeat_n(0u8, width));
    } else {
        while repeated.len() < width {
            repeated.extend_from_slice(src);
        }
    }
    let mut out = 0u32;
    for &b in repeated.iter().take(width) {
        out = (out << 8) | (b as u32);
    }
    Ok(out)
}

fn dmx_to_u8(raw: Option<&str>, default: Option<u8>) -> Option<u8> {
    let s = raw?.trim().trim_end_matches(['s', 'S']);
    if s.is_empty() {
        return default;
    }
    if let Some((val_s, bytes_s)) = s.split_once('/') {
        let val = val_s.parse::<f64>().ok()? as i64;
        let nbytes = bytes_s.parse::<usize>().ok()?.max(1);
        let shifted = if nbytes == 1 {
            val
        } else {
            val >> ((nbytes - 1) * 8)
        };
        Some(shifted.clamp(0, 255) as u8)
    } else {
        let val = s.parse::<f64>().ok()? as i64;
        Some(val.clamp(0, 255) as u8)
    }
}

fn opt_f32(raw: Option<&str>) -> Option<f32> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let v = s.parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

fn parse_cie_xyy(raw: Option<&str>) -> Option<[f32; 3]> {
    let parts: Vec<&str> = raw?.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }
    let x: f32 = parts[0].parse().ok()?;
    let y: f32 = parts[1].parse().ok()?;
    let big_y: f32 = parts[2].parse().ok()?;
    if x.is_finite() && y.is_finite() && big_y.is_finite() {
        Some([x, y, big_y])
    } else {
        None
    }
}

fn cie_xyy_to_rgb(xyy: [f32; 3]) -> [u8; 3] {
    let [x, y, big_y] = xyy;
    if y <= 1e-6 {
        return [0, 0, 0];
    }
    let yn = if big_y > 1.0 {
        big_y / 100.0
    } else {
        big_y.max(0.0)
    };
    let big_x = (yn / y) * x;
    let big_z = (yn / y) * (1.0 - x - y).max(0.0);
    let mut rl = (3.2406 * big_x - 1.5372 * yn - 0.4986 * big_z).max(0.0);
    let mut gl = (-0.9689 * big_x + 1.8758 * yn + 0.0415 * big_z).max(0.0);
    let mut bl = (0.0557 * big_x - 0.2040 * yn + 1.0570 * big_z).max(0.0);
    let peak = rl.max(gl).max(bl);
    if peak > 1.0 {
        rl /= peak;
        gl /= peak;
        bl /= peak;
    }
    let gamma = |c: f32| -> u8 {
        let g = if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (g * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [gamma(rl), gamma(gl), gamma(bl)]
}

fn gdtf_gobo_id(name: &str) -> &'static str {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return "dots";
    }
    const KW: &[(&str, &str)] = &[
        ("open", "open"),
        ("empty", "open"),
        ("clear", "open"),
        ("star", "star"),
        ("heart", "heart"),
        ("triang", "triangle"),
        ("square", "squares"),
        ("box", "squares"),
        ("rect", "squares"),
        ("flower", "flower"),
        ("petal", "flower"),
        ("daisy", "flower"),
        ("ring", "ring"),
        ("circle", "ring"),
        ("donut", "ring"),
        ("cone", "ring"),
        ("dot", "dots"),
        ("bubble", "dots"),
        ("spot", "dots"),
        ("beam", "dots"),
        ("spiral", "spiral"),
        ("swirl", "spiral"),
        ("vortex", "spiral"),
        ("line", "lines"),
        ("bar", "lines"),
        ("grid", "lines"),
        ("stripe", "lines"),
        ("cross", "cross"),
        ("plus", "cross"),
        ("x-", "cross"),
        ("sun", "sun"),
        ("ray", "sun"),
        ("burst", "sun"),
        ("galaxy", "galaxy"),
        ("nebula", "galaxy"),
        ("cosmos", "galaxy"),
        ("leaf", "breakup"),
        ("leaves", "breakup"),
        ("breakup", "breakup"),
        ("foliage", "breakup"),
        ("tree", "breakup"),
    ];
    for &(k, gid) in KW {
        if low.contains(k) {
            return gid;
        }
    }
    "dots"
}

fn base64_encode(data: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(B64[b0 >> 2] as char);
        out.push(B64[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        out.push(if chunk.len() > 1 {
            B64[((b1 & 0x0F) << 2) | (b2 >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[b2 & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

fn load_gdtf_png(
    zip: &ZipArchive<'_>,
    zip_map: &HashMap<String, String>,
    media_name: Option<&str>,
) -> Option<String> {
    let stem = media_name?
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string();
    if stem.is_empty() {
        return None;
    }
    let low = stem.to_ascii_lowercase();
    let cands = [
        if low.ends_with(".png") {
            format!("wheels/{low}")
        } else {
            format!("wheels/{low}.png")
        },
        if low.ends_with(".png") {
            low.clone()
        } else {
            format!("{low}.png")
        },
    ];
    for cand in &cands {
        if let Some(member) = zip_map.get(cand) {
            if let Some(meta) = zip.entry(member) {
                if meta.uncompressed_size > 0 && (meta.uncompressed_size as usize) <= MAX_GOBO_PNG_BYTES {
                    if let Ok(raw) = zip.read_capped(member, MAX_GOBO_PNG_BYTES) {
                        return Some(format!("data:image/png;base64,{}", base64_encode(&raw)));
                    }
                }
            }
        }
    }
    None
}

fn parse_offsets(raw: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut num = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else if !num.is_empty() {
            if let Ok(v) = num.parse::<usize>() {
                out.push(v);
            }
            num.clear();
        }
    }
    if !num.is_empty() {
        if let Ok(v) = num.parse::<usize>() {
            out.push(v);
        }
    }
    out
}

fn parse_matrix_4x3(text: Option<&str>) -> [f32; 12] {
    let Some(t) = text else {
        return crate::model::IDENTITY_MAT3X4;
    };
    let nums = extract_floats(t);
    crate::model::gdtf_mat4_to_lumora_mat3x4(&nums)
}

fn extract_floats(text: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.' | 'e' | 'E') {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<f32>() {
                out.push(v);
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        if let Ok(v) = cur.parse::<f32>() {
            out.push(v);
        }
    }
    out
}

fn collect_gdtf_geometries(
    node: &XmlNode,
    parent: Option<usize>,
    out: &mut Vec<Value>,
) {
    for child in &node.children {
        let kind = match child.tag.as_str() {
            "Geometry" => "Normal",
            "Axis" => "Axis",
            "Head" => "Head",
            "Beam" => "Beam",
            "GeometryReference" => "Reference",
            "FilterBeam" | "FilterColor" | "FilterGobo" | "FilterShaper" => "Filter",
            "MediaServerLayer" | "MediaServerCamera" | "MediaServerMaster" => "Media",
            "Display" | "Laser" | "WiringObject" | "Inventory" | "Structure" | "Support"
            | "Magnet" => child.tag.as_str(),
            _ => continue,
        };
        let idx = out.len();
        let matrix = parse_matrix_4x3(child.attr("Position"));
        let breaks: Vec<Value> = child
            .children_named("Break")
            .filter_map(|br| {
                let dmx_break: u16 = br.attr("DMXBreak").unwrap_or("1").parse().ok()?;
                let dmx_offset: u16 = br.attr("DMXOffset").unwrap_or("1").parse().ok()?;
                Some(json!({ "dmx_break": dmx_break, "dmx_offset": dmx_offset }))
            })
            .collect();
        let beam = if child.tag == "Beam" {
            Some(json!({
                "beam_radius_m": opt_f32(child.attr("BeamRadius")).unwrap_or(0.0),
                "luminous_flux": opt_f32(child.attr("LuminousFlux")).unwrap_or(0.0),
                "beam_angle": opt_f32(child.attr("BeamAngle")).unwrap_or(0.0),
                "field_angle": opt_f32(child.attr("FieldAngle")).unwrap_or(0.0),
                "color_temp": opt_f32(child.attr("ColorTemperature")).unwrap_or(0.0),
            }))
        } else {
            None
        };
        let mut g = json!({
            "parent": parent,
            "name": child.attr("Name").unwrap_or(""),
            "kind": kind,
            "matrix": matrix,
            "ref_geometry": child.attr("Geometry").unwrap_or(""),
            "breaks": breaks,
        });
        if let Some(model) = child.attr("Model").map(str::trim).filter(|s| !s.is_empty()) {
            g["model"] = json!(model);
        }
        if let Some(b) = beam {
            g.as_object_mut().unwrap().insert("beam".into(), b);
        }
        out.push(g);
        collect_gdtf_geometries(child, Some(idx), out);
    }
}

// Weld split 3DS vertices by position. Adjacent faces must traverse their shared
// edge in opposite directions. Signed volume selects the outside of each closed shell.
fn orient_fixture_mesh(tris: &mut [[[f32; 3]; 3]]) -> Option<()> {
    let mut edges: HashMap<_, (usize, bool)> = HashMap::new();
    let mut links = vec![Vec::new(); tris.len()];
    for (i, tri) in tris.iter().enumerate() {
        let keys = tri.map(|p| p.map(|x| if x == 0. { 0 } else { x.to_bits() }));
        for k in 0..3 {
            let (a, b) = (keys[k], keys[(k + 1) % 3]);
            let key = (a.min(b), a.max(b));
            if let Some((j, forward)) = edges.remove(&key) {
                let flip = forward == (a < b);
                links[i].push((j, flip));
                links[j].push((i, flip));
            } else {
                edges.insert(key, (i, a < b));
            }
        }
    }
    let mut flips = vec![None; tris.len()];
    let mut shell = Vec::new();
    for first in 0..tris.len() {
        if flips[first].is_some() { continue; }
        flips[first] = Some(false);
        shell.clear();
        shell.push(first);
        let mut n = 0;
        let mut volume = 0.0f64;
        let mut closed = true;
        while n < shell.len() {
            let i = shell[n];
            n += 1;
            let flip = flips[i]?;
            if flip { tris[i].swap(1, 2); }
            let [a, b, c] = tris[i].map(|[x, y, z]| v(x, y, z));
            volume += a.dot(b.cross(c)) as f64;
            closed &= links[i].len() == 3;
            for &(j, opposite) in &links[i] {
                let next = flip ^ opposite;
                if let Some(prev) = flips[j] {
                    if prev != next { return None; }
                } else {
                    flips[j] = Some(next);
                    shell.push(j);
                }
            }
        }
        if closed && volume < 0. {
            for &i in &shell { tris[i].swap(1, 2); }
        }
    }
    Some(())
}

fn gdtf_models(
    fixture: &XmlNode, zip: &ZipArchive<'_>, entries: &HashMap<String, String>,
) -> Option<Vec<FixtureModelMesh>> {
    let mut models = Vec::new();
    let mut remaining = MAX_GDTF_PROFILE_TRIS;
    for model in fixture.find_path(&["Models", "Model"]) {
        let name = model.attr("Name").unwrap_or("").trim();
        let file = model.attr("File").unwrap_or("").trim().to_ascii_lowercase();
        // PrimitiveType-only models use the procedural housing.
        if name.is_empty() || file.is_empty() { continue; }
        let stem = file.strip_suffix(".3ds").unwrap_or(&file);
        let mut candidates = ["3ds_low", "3ds_default", "3ds"].into_iter()
            .filter_map(|dir| entries.get(&format!("models/{dir}/{stem}.3ds"))).peekable();
        if candidates.peek().is_none() {
            // An optional primitive (e.g. a lens) need not have its own mesh.
            let primitive = model.attr("PrimitiveType").unwrap_or("").trim();
            if !primitive.is_empty() && !primitive.eq_ignore_ascii_case("Undefined") { continue; }
            return None;
        }
        // Never retain a truncated part, or assemble a partial housing on budget failure.
        let raw = candidates.find_map(|key| {
            let bytes = zip.read_capped(key, MAX_ARCHIVE_ENTRY_BYTES).ok()?;
            triangles_3ds(&bytes, &IDENTITY_4X3, remaining).ok()
        })?;
        remaining -= raw.len();
        // triangles_3ds already applies the right-handed (X, Z, -Y) basis change.
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in raw.iter().flatten() {
            for (i, x) in [p.x, p.y, p.z].into_iter().enumerate() {
                lo[i] = lo[i].min(x);
                hi[i] = hi[i].max(x);
            }
        }
        let size: [f32; 3] = std::array::from_fn(|i| hi[i] - lo[i]);
        let dims = ["Length", "Height", "Width"].map(|key| opt_f32(model.attr(key)));
        let dims = std::array::from_fn(|i| dims[i].filter(|&d| d > 0.).unwrap_or(size[i]));
        let mut tris: Vec<_> = raw.into_iter().map(|t| t.map(|p| {
            let xyz = [p.x, p.y, p.z];
            std::array::from_fn(|i| if size[i] > 0. {
                ((xyz[i] - lo[i]) / size[i] - 0.5) * dims[i]
            } else { 0. })
        })).collect();
        tris.retain(|tri| {
            let [a, b, c] = tri.map(|[x, y, z]| v(x, y, z));
            let area = (b - a).cross(c - a).len();
            area.is_finite() && area > 0.
        });
        if tris.is_empty() { return None; }
        orient_fixture_mesh(&mut tris)?;
        models.push(FixtureModelMesh { name: name.into(), dims, tris });
    }
    Some(models)
}

pub fn parse_gdtf(data: &[u8]) -> Result<Vec<(String, Value)>, String> {
    let zip = ZipArchive::from_bytes(data)?;
    let mut zip_map = HashMap::new();
    let mut desc_key: Option<String> = None;
    for name in zip.namelist() {
        let low = name.to_ascii_lowercase();
        if low.ends_with("description.xml") && desc_key.is_none() {
            desc_key = Some(name.to_owned());
        }
        zip_map.insert(low, name.to_owned());
    }
    let key = desc_key.ok_or_else(|| "The GDTF description is missing.".to_string())?;
    let xml_bytes = zip.read_capped(&key, MAX_ARCHIVE_ENTRY_BYTES)?;
    let root = xml_io::parse_bytes(&xml_bytes)?;
    let fixture = root
        .find("FixtureType")
        .ok_or_else(|| "The fixture type is missing.".to_string())?;

    let manufacturer = fixture.attr("Manufacturer").unwrap_or("").trim().to_string();
    let short_name = fixture.attr("ShortName").unwrap_or("").trim().to_string();
    let model_name = if short_name.is_empty() {
        fixture.attr("Name").unwrap_or("Fixture").trim().to_string()
    } else {
        short_name
    };
    let fixture_type_id = fixture
        .attr("FixtureTypeID")
        .unwrap_or("")
        .trim()
        .to_string();
    let data_version = root.attr("DataVersion").unwrap_or("");
    let models = gdtf_models(fixture, &zip, &zip_map);

    // Wheels
    let mut wheels_map: HashMap<String, Vec<Value>> = HashMap::new();
    let mut wheels_vec: Vec<Value> = Vec::new();
    let mut missing_media: Vec<String> = Vec::new();
    for wh in fixture.find_path(&["Wheels", "Wheel"]) {
        let wname = wh.attr("Name").unwrap_or("").to_string();
        let mut slots = Vec::new();
        for sl in wh.children_named("Slot") {
            let xyy = parse_cie_xyy(sl.attr("Color"));
            let rgb = xyy.map(cie_xyy_to_rgb);
            let media_name = sl.attr("MediaFileName").unwrap_or("").to_string();
            let img = load_gdtf_png(&zip, &zip_map, (!media_name.is_empty()).then_some(media_name.as_str()));
            if !media_name.is_empty() && img.is_none() {
                missing_media.push(media_name.clone());
            }
            let facets = sl.children_named("Facet").count().min(255) as u8;
            let mut slot_obj = Map::new();
            slot_obj.insert("name".into(), json!(sl.attr("Name").unwrap_or("")));
            if let Some(c) = xyy {
                slot_obj.insert("color_xyy".into(), json!(c));
            }
            if let Some(c) = rgb {
                slot_obj.insert("rgb".into(), json!(c));
            }
            if !media_name.is_empty() {
                slot_obj.insert("media_name".into(), json!(media_name));
            }
            if let Some(im) = img {
                slot_obj.insert("image".into(), json!(im));
            }
            if facets > 0 {
                slot_obj.insert("facets".into(), json!(facets));
            }
            slots.push(Value::Object(slot_obj));
        }
        if !wname.is_empty() {
            wheels_map.insert(wname.clone(), slots.clone());
            wheels_vec.push(json!({ "name": wname, "slots": slots }));
        }
    }

    // Geometries & optical properties
    let mut geometries_arena = Vec::new();
    if let Some(geos) = fixture.child("Geometries") {
        collect_gdtf_geometries(geos, None, &mut geometries_arena);
    }
    let mut luminous_flux: Option<f32> = None;
    let mut beam_angle: Option<f32> = None;
    let mut field_angle: Option<f32> = None;
    let mut color_temp: Option<f32> = None;
    for beam in fixture.find_all("Beam") {
        if luminous_flux.is_none() {
            luminous_flux = opt_f32(beam.attr("LuminousFlux"));
        }
        if beam_angle.is_none() {
            beam_angle = opt_f32(beam.attr("BeamAngle"));
        }
        if field_angle.is_none() {
            field_angle = opt_f32(beam.attr("FieldAngle"));
        }
        if color_temp.is_none() {
            color_temp = opt_f32(beam.attr("ColorTemperature"));
        }
    }

    // GeometryReference breaks map
    let mut refs: HashMap<String, Vec<(u16, u16)>> = HashMap::new();
    for r in fixture.find_all("GeometryReference") {
        if let Some(g) = r.attr("Geometry") {
            for br in r.children_named("Break") {
                let dmx_br: u16 = br.attr("DMXBreak").unwrap_or("1").parse().unwrap_or(1);
                let dmx_off: u16 = br
                    .attr("DMXOffset")
                    .unwrap_or("1")
                    .parse::<u16>()
                    .unwrap_or(1)
                    .saturating_sub(1);
                refs.entry(g.to_string()).or_default().push((dmx_br, dmx_off));
            }
        }
    }

    let mut out: Vec<(String, Value)> = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for m in fixture.find_all("DMXMode") {
        let mode_name = m.attr("Name").unwrap_or("Mode");
        // Group DMXChannels by break
        let mut groups: BTreeMap<u16, Vec<XmlNode>> = BTreeMap::new();
        for c in m.find_all("DMXChannel") {
            let offsets = parse_offsets(c.attr("Offset").unwrap_or(""));
            if offsets.is_empty() {
                continue;
            }
            if offsets.len() > 4 {
                return Err("This GDTF uses more than 32 bits per attribute.".to_string());
            }
            let raw_break = c.attr("DMXBreak").unwrap_or("1");
            let addresses: Vec<(u16, u16)> = if raw_break == "Overwrite" {
                let geom = c.attr("Geometry").unwrap_or("");
                refs.get(geom)
                    .cloned()
                    .ok_or_else(|| format!("Missing GeometryReference break for {geom}"))?
            } else {
                let br: u16 = raw_break.parse().unwrap_or(1);
                vec![(br, 0)]
            };
            for (br, shift) in addresses {
                if !(1..=512).contains(&br) || shift >= 512 {
                    return Err("Invalid GDTF break or reference offset.".to_string());
                }
                let grp = groups.entry(br).or_default();
                if grp.len() >= 512 {
                    return Err("Too many channels in a GDTF break.".to_string());
                }
                let mut ch = c.clone();
                let shifted: Vec<String> = offsets
                    .iter()
                    .map(|&x| (x + shift as usize).to_string())
                    .collect();
                ch.set_attr("Offset", shifted.join(","));
                grp.push(ch);
            }
        }

        for (br, channels_nodes) in groups {
            let mut tracks: BTreeMap<usize, &'static str> = BTreeMap::new();
            let mut names: BTreeMap<usize, String> = BTreeMap::new();
            let mut defs: BTreeMap<usize, u8> = BTreeMap::new();
            let mut physics = Map::new();
            physics.insert(
                "source".into(),
                json!(format!("GDTF {data_version} / {mode_name}")),
            );
            let mut speeds = Map::new();
            let mut mode_masters: Vec<Value> = Vec::new();
            let mut values: HashMap<String, usize> = HashMap::new();

            for ch in &channels_nodes {
                if let Some(lc) = ch.child("LogicalChannel") {
                    let key_name = format!(
                        "{}_{}",
                        ch.attr("Geometry").unwrap_or(""),
                        lc.attr("Attribute").unwrap_or("")
                    );
                    if let Some(first_off) = parse_offsets(ch.attr("Offset").unwrap_or("")).first() {
                        values.insert(key_name, first_off.saturating_sub(1));
                    }
                }
            }

            let mut shutter_ranges: Vec<Value> = Vec::new();
            let mut wheel_colors: Vec<Value> = Vec::new();
            let mut gobo_slots: Vec<Value> = Vec::new();
            let mut prism_on: Vec<Value> = Vec::new();
            let mut frost_lo: Option<u8> = None;
            let mut frost_hi: Option<u8> = None;
            let mut lamp_on: Option<u8> = None;
            let mut lamp_off: Option<u8> = None;
            let mut reset_val: Option<u8> = None;
            let mut zoom_min_deg: Option<f32> = None;
            let mut zoom_max_deg: Option<f32> = None;
            let mut pan_funcs: Vec<Value> = Vec::new();
            let mut tilt_funcs: Vec<Value> = Vec::new();
            let mut channel_functions_out: Vec<Value> = Vec::new();

            for c in &channels_nodes {
                let offsets = parse_offsets(c.attr("Offset").unwrap_or(""));
                if offsets.is_empty() {
                    continue;
                }
                if offsets.iter().any(|&o| !(1..=512).contains(&o)) {
                    return Err("The mode exceeds one universe.".to_string());
                }
                let logicals: Vec<&XmlNode> = c.children_named("LogicalChannel").collect();
                let raw = logicals
                    .first()
                    .and_then(|l| l.attr("Attribute"))
                    .or_else(|| c.attr("InitialFunction"))
                    .unwrap_or("");
                let mut ch_attr = attr(raw);
                if raw.eq_ignore_ascii_case("shutter1") {
                    ch_attr = "strobe";
                }

                let mut cfs: Vec<(u8, &str, &XmlNode)> = Vec::new();
                for lc in &logicals {
                    let lc_attr = lc.attr("Attribute").unwrap_or(raw);
                    for cf in lc.children_named("ChannelFunction") {
                        let dmx_from = dmx_to_u8(cf.attr("DMXFrom"), Some(0)).unwrap_or(0);
                        cfs.push((dmx_from, lc_attr, cf));
                    }
                }
                cfs.sort_by_key(|item| item.0);

                if ch_attr == "blade1"
                    && cfs.iter().any(|(_, _, cf)| {
                        let hay = format!(
                            "{} {}",
                            cf.attr("Attribute").unwrap_or(""),
                            cf.attr("Name").unwrap_or("")
                        )
                        .to_ascii_lowercase();
                        hay.contains("strobe")
                    })
                {
                    ch_attr = "strobe";
                }

                let mut ch_default = dmx_to_u8(c.attr("Default"), None);
                if ch_default.is_none() {
                    if let Some((_, _, first_cf)) = cfs.first() {
                        ch_default = dmx_to_u8(first_cf.attr("Default"), None);
                    }
                }
                let ch_default_u8 = ch_default.unwrap_or(if matches!(ch_attr, "pan" | "tilt") {
                    128
                } else {
                    0
                });

                let width = offsets.len().min(2);
                let mut axis_word_bytes = [0u8; 4];
                if matches!(ch_attr, "pan" | "tilt") {
                    let record_axis_funcs = if ch_attr == "pan" {
                        pan_funcs.is_empty()
                    } else {
                        tilt_funcs.is_empty()
                    };
                    let mut funcs: Vec<(u32, &XmlNode)> = Vec::new();
                    for &(_, _, cf) in &cfs {
                        let start = dmx_word(cf.attr("DMXFrom").unwrap_or("0/1"), width)?;
                        funcs.push((start, cf));
                    }
                    funcs.sort_by_key(|p| p.0);
                    let default_raw = c
                        .attr("Default")
                        .or_else(|| funcs.first().and_then(|(_, cf)| cf.attr("Default")));
                    let word = match default_raw {
                        Some(d) => dmx_word(d, width)?,
                        None => 1u32 << (8 * width - 1),
                    };
                    axis_word_bytes = word.to_be_bytes();
                    for j in 0..funcs.len() {
                        let (start, cf) = funcs[j];
                        let end = if j + 1 < funcs.len() {
                            funcs[j + 1].0.saturating_sub(1)
                        } else {
                            ((1u64 << (8 * width)) - 1) as u32
                        };
                        if start > end {
                            return Err("Overlapping GDTF axis functions".to_string());
                        }
                        if let (Some(lo), Some(hi)) = (
                            opt_f32(cf.attr("PhysicalFrom")),
                            opt_f32(cf.attr("PhysicalTo")),
                        ) {
                            if lo != hi && record_axis_funcs {
                                let entry = json!([start, end, lo, hi]);
                                if ch_attr == "pan" {
                                    pan_funcs.push(entry);
                                } else {
                                    tilt_funcs.push(entry);
                                }
                            }
                        }
                    }
                }

                for (i, &off) in offsets.iter().enumerate() {
                    if tracks.contains_key(&off) {
                        return Err(format!("Overlapping channel in GDTF break {br}"));
                    }
                    let mapped = if i == 0 {
                        ch_attr
                    } else if i == 1 && is_fine_capable(ch_attr) {
                        match ch_attr {
                            "pan" => "panFine",
                            "tilt" => "tiltFine",
                            "dimmer" => "dimmerFine",
                            "red" => "redFine",
                            "green" => "greenFine",
                            "blue" => "blueFine",
                            "cyan" => "cyanFine",
                            "magenta" => "magentaFine",
                            "yellow" => "yellowFine",
                            "zoom" => "zoomFine",
                            "focus" => "focusFine",
                            "goboRotation" => "goboRotationFine",
                            "prismRotation" => "prismRotationFine",
                            _ => "unused",
                        }
                    } else {
                        "unused"
                    };
                    tracks.insert(off, mapped);
                    names.insert(off, raw.to_string());
                    let def_byte = if matches!(ch_attr, "pan" | "tilt") {
                        if i < width {
                            axis_word_bytes[4 - width + i]
                        } else {
                            0
                        }
                    } else if i == 0 {
                        ch_default_u8
                    } else {
                        0
                    };
                    defs.insert(off, def_byte);
                }

                // ChannelFunction & ChannelSet semantic ranges
                let offsets_0: Vec<u16> = offsets.iter().map(|&o| (o - 1) as u16).collect();
                for (fi, &(cf_from, lc_attr, cf)) in cfs.iter().enumerate() {
                    let cf_to = if fi + 1 < cfs.len() {
                        cfs[fi + 1].0.saturating_sub(1).max(cf_from)
                    } else {
                        255
                    };
                    let cf_attr_raw = cf
                        .attr("Attribute")
                        .filter(|s| !s.is_empty())
                        .unwrap_or(if lc_attr.is_empty() { raw } else { lc_attr });
                    let cf_attr = cf_attr_raw.to_ascii_lowercase();
                    let cf_name = cf.attr("Name").unwrap_or("").to_ascii_lowercase();
                    let cf_wheel = cf.attr("Wheel").unwrap_or("");
                    let phys_from = opt_f32(cf.attr("PhysicalFrom"));
                    let phys_to = opt_f32(cf.attr("PhysicalTo"));

                    let mut mm_rule: Option<Value> = None;
                    if let Some(master) = cf.attr("ModeMaster") {
                        let key_m = master.split('.').next().unwrap_or("");
                        let control = values
                            .get(key_m)
                            .copied()
                            .ok_or_else(|| format!("Unsupported or missing ModeMaster {master}"))?;
                        let m_from = dmx_to_u8(cf.attr("ModeFrom"), Some(0)).unwrap_or(0);
                        let m_to = dmx_to_u8(cf.attr("ModeTo"), Some(255)).unwrap_or(255);
                        mode_masters.push(json!([
                            offsets[0] - 1,
                            cf_from,
                            cf_to,
                            control,
                            m_from,
                            m_to
                        ]));
                        mm_rule = Some(json!({
                            "control_offsets": [control as u16],
                            "from": m_from as u32,
                            "to": m_to as u32,
                        }));
                    }

                    let fade = opt_f32(cf.attr("RealFade"));
                    let ramp = opt_f32(cf.attr("RealAcceleration"));
                    if matches!(ch_attr, "pan" | "tilt") {
                        if let (Some(pf), Some(pt)) = (phys_from, phys_to) {
                            if let Some(r) = ramp {
                                if (0.001..=120.0).contains(&r) {
                                    physics.insert(format!("{ch_attr}_ramp_s"), json!(r));
                                    if let Some(f) = fade {
                                        if f >= 2.0 * r {
                                            let spd = (pt - pf).abs() / (f - r);
                                            if (10.0..=2000.0).contains(&spd) {
                                                speeds.insert(
                                                    format!("{ch_attr}_speed_dps"),
                                                    json!(spd),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            if pf > pt {
                                physics.insert(format!("{ch_attr}_reversed"), json!(true));
                            }
                        }
                    }
                    if matches!(ch_attr, "zoom" | "focus" | "iris" | "frost" | "dimmer") {
                        if let Some(f) = fade {
                            if (0.001..=120.0).contains(&f) {
                                physics.insert(format!("{ch_attr}_s"), json!(f));
                            }
                        }
                    }
                    if matches!(ch_attr, "cyan" | "magenta" | "yellow" | "cto" | "ctb") {
                        if let Some(f) = fade {
                            if (0.001..=120.0).contains(&f) {
                                physics.insert("filter_s".into(), json!(f));
                            }
                        }
                    }
                    if ch_attr == "strobe" && cf_attr.contains("strobe") {
                        if let (Some(pf), Some(pt)) = (phys_from, phys_to) {
                            if pf.min(pt) >= 0.0 && pf.max(pt) <= 200.0 && pf != pt {
                                physics.insert("strobe_hz".into(), json!([pf, pt]));
                            }
                        }
                    }
                    if ch_attr == "goboRotation" && cf_attr.ends_with("pos") {
                        physics.insert("index_gobo".into(), json!(true));
                    }
                    if ch_attr == "prism" {
                        'prism_loop: for slot in fixture.find_all("Slot") {
                            let facets = slot.children_named("Facet").count();
                            if (2..=16).contains(&facets) {
                                physics.insert("facets".into(), json!(facets));
                                physics.insert(
                                    "linear_prism".into(),
                                    json!(slot
                                        .attr("Name")
                                        .unwrap_or("")
                                        .to_ascii_lowercase()
                                        .contains("linear")),
                                );
                                break 'prism_loop;
                            }
                        }
                    }

                    if ch_attr == "zoom" || cf_attr.contains("zoom") {
                        if let (Some(pf), Some(pt)) = (phys_from, phys_to) {
                            let zlo = pf.min(pt);
                            let zhi = pf.max(pt);
                            if zhi > zlo && zhi <= 180.0 {
                                let rlo = (zlo * 100.0).round() / 100.0;
                                let rhi = (zhi * 100.0).round() / 100.0;
                                zoom_min_deg = Some(zoom_min_deg.map_or(rlo, |v| v.min(rlo)));
                                zoom_max_deg = Some(zoom_max_deg.map_or(rhi, |v| v.max(rhi)));
                            }
                        }
                    }

                    let mut csets: Vec<(u8, &XmlNode)> = cf
                        .children_named("ChannelSet")
                        .map(|cs| (dmx_to_u8(cs.attr("DMXFrom"), Some(cf_from)).unwrap_or(cf_from), cs))
                        .collect();
                    csets.sort_by_key(|item| item.0);

                    let mut sets_json: Vec<Value> = Vec::with_capacity(csets.len());
                    let ranges: Vec<(u8, u8, String, usize)> = if !csets.is_empty() {
                        csets
                            .iter()
                            .enumerate()
                            .map(|(si, &(cs_from, cs))| {
                                let r_from = cf_from.max(cs_from);
                                let r_to = if si + 1 < csets.len() {
                                    cf_to.min(csets[si + 1].0.saturating_sub(1)).max(cs_from)
                                } else {
                                    cf_to
                                };
                                let r_name = cs.attr("Name").unwrap_or("").trim().to_string();
                                let slot_idx: usize = cs
                                    .attr("WheelSlotIndex")
                                    .unwrap_or("0")
                                    .parse()
                                    .unwrap_or(0);
                                sets_json.push(json!({
                                    "name": r_name,
                                    "dmx_from": r_from as u32,
                                    "dmx_to": r_to as u32,
                                    "phys_from": opt_f32(cs.attr("PhysicalFrom")),
                                    "phys_to": opt_f32(cs.attr("PhysicalTo")),
                                    "wheel_slot_index": slot_idx as u16,
                                }));
                                (r_from, r_to, r_name, slot_idx)
                            })
                            .collect()
                    } else {
                        vec![(
                            cf_from,
                            cf_to,
                            cf.attr("Name").unwrap_or("").trim().to_string(),
                            0,
                        )]
                    };

                    // Record full ChannelFunction metadata (full byte width 1..=4)
                    let full_w = offsets.len().clamp(1, 4);
                    let cf_from_w = cf
                        .attr("DMXFrom")
                        .and_then(|s| dmx_word(s, full_w).ok())
                        .unwrap_or(0);
                    let cf_to_w = if fi + 1 < cfs.len() {
                        cfs[fi + 1]
                            .2
                            .attr("DMXFrom")
                            .and_then(|s| dmx_word(s, full_w).ok())
                            .map(|next_f| next_f.saturating_sub(1).max(cf_from_w))
                            .unwrap_or(cf_to as u32)
                    } else {
                        ((1u64 << (8 * full_w)) - 1) as u32
                    };
                    let cf_def_w = cf
                        .attr("Default")
                        .and_then(|s| dmx_word(s, full_w).ok())
                        .unwrap_or(cf_from_w);
                    let mut cf_obj = Map::new();
                    cf_obj.insert("offsets".into(), json!(offsets_0));
                    cf_obj.insert(
                        "geometry".into(),
                        json!(c.attr("Geometry").unwrap_or("")),
                    );
                    cf_obj.insert("name".into(), json!(cf.attr("Name").unwrap_or("")));
                    cf_obj.insert("attribute".into(), json!(cf_attr_raw));
                    cf_obj.insert("dmx_from".into(), json!(cf_from_w));
                    cf_obj.insert("dmx_to".into(), json!(cf_to_w));
                    cf_obj.insert("default_dmx".into(), json!(cf_def_w));
                    if let Some(pf) = phys_from {
                        cf_obj.insert("phys_from".into(), json!(pf));
                    }
                    if let Some(pt) = phys_to {
                        cf_obj.insert("phys_to".into(), json!(pt));
                    }
                    if let Some(f) = fade {
                        cf_obj.insert("real_fade".into(), json!(f));
                    }
                    if let Some(r) = ramp {
                        cf_obj.insert("real_accel".into(), json!(r));
                    }
                    if !cf_wheel.is_empty() {
                        cf_obj.insert("wheel".into(), json!(cf_wheel));
                    }
                    if let Some(mm) = mm_rule {
                        cf_obj.insert("mode_master".into(), mm);
                    }
                    if !sets_json.is_empty() {
                        cf_obj.insert("sets".into(), json!(sets_json));
                    }
                    channel_functions_out.push(Value::Object(cf_obj));

                    // Shutter / Strobe ranges
                    if ch_attr == "strobe"
                        || cf_attr.contains("strobe")
                        || (cf_attr.starts_with("shutter") && !cf_attr.starts_with("shutterrot"))
                    {
                        for (r_from, r_to, r_name, _) in &ranges {
                            let rl = r_name.to_ascii_lowercase();
                            let fallback = format!("{cf_name} {cf_attr}");
                            let mut kind_s: Option<&str> = None;
                            for txt in [rl.as_str(), fallback.as_str()] {
                                if txt.trim().is_empty() {
                                    continue;
                                }
                                if txt.contains("closed")
                                    || txt.contains("close")
                                    || txt.contains("blackout")
                                {
                                    kind_s = Some("closed");
                                    break;
                                }
                                if txt.contains("strobe")
                                    || txt.contains("pulse")
                                    || txt.contains("random")
                                    || txt.contains("flash")
                                    || txt.contains("blink")
                                {
                                    kind_s = Some(if txt.contains("random") {
                                        "random"
                                    } else if txt.contains("pulse") {
                                        if txt.contains("down") || txt.contains("close") {
                                            "pulsedown"
                                        } else {
                                            "pulseup"
                                        }
                                    } else {
                                        "strobe"
                                    });
                                    break;
                                }
                                if txt.contains("open") {
                                    kind_s = Some("open");
                                    break;
                                }
                            }
                            if let Some(ks) = kind_s {
                                shutter_ranges.push(json!({
                                    "from": r_from,
                                    "to": r_to,
                                    "kind": ks
                                }));
                            }
                        }
                    }

                    // Color wheel slots
                    if ch_attr == "colorWheel"
                        || (wheels_map.contains_key(cf_wheel) && cf_attr.contains("color"))
                    {
                        if let Some(wslots) = wheels_map.get(cf_wheel) {
                            for &(r_from, r_to, _, slot_idx) in &ranges {
                                if slot_idx >= 1 && slot_idx <= wslots.len() {
                                    if let Some(rgb) = wslots[slot_idx - 1].get("rgb") {
                                        if !rgb.is_null() {
                                            let mid = ((r_from as u16 + r_to as u16) / 2) as u8;
                                            wheel_colors.push(json!([mid, rgb]));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Gobo wheel slots
                    if matches!(ch_attr, "gobo" | "gobo2")
                        || (wheels_map.contains_key(cf_wheel)
                            && cf_attr.contains("gobo")
                            && !cf_attr.contains("rot"))
                    {
                        let wslots = wheels_map.get(cf_wheel);
                        let cf_shake = cf_attr.contains("shake") || cf_name.contains("shake");
                        let cf_scroll = ["spin", "scroll", "wheelspin", "rainbow"]
                            .iter()
                            .any(|w| cf_attr.contains(w) || cf_name.contains(w));
                        for (r_from, r_to, r_name, slot_idx) in &ranges {
                            let rl = r_name.to_ascii_lowercase();
                            let slot_meta = wslots
                                .and_then(|ws| slot_idx.checked_sub(1).and_then(|i| ws.get(i)));
                            let is_scroll = cf_scroll
                                || ["scroll", "spin", "rainbow"]
                                    .iter()
                                    .any(|w| rl.contains(w));
                            let is_shake = !is_scroll && (cf_shake || rl.contains("shake"));
                            let gid = if is_scroll {
                                "scroll"
                            } else {
                                let slot_name = slot_meta
                                    .and_then(|m| m.get("name").and_then(Value::as_str))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(r_name.as_str());
                                gdtf_gobo_id(slot_name)
                            };
                            let mut g_entry = Map::new();
                            g_entry.insert("from".into(), json!(r_from));
                            g_entry.insert("to".into(), json!(r_to));
                            g_entry.insert("gobo".into(), json!(gid));
                            g_entry.insert("shake".into(), json!(is_shake));
                            if !is_scroll {
                                if let Some(im) = slot_meta.and_then(|m| m.get("image")) {
                                    if !im.is_null() {
                                        g_entry.insert("image".into(), im.clone());
                                    }
                                }
                            }
                            gobo_slots.push(Value::Object(g_entry));
                        }
                    }

                    // Prism ON ranges
                    if ch_attr == "prism" || (cf_attr.contains("prism") && !cf_attr.contains("rot")) {
                        for (r_from, r_to, r_name, _) in &ranges {
                            let rl = format!("{r_name} {cf_name}").to_ascii_lowercase();
                            if ["open", "off", "none", "no prism", "stop"]
                                .iter()
                                .any(|w| rl.contains(w))
                            {
                                continue;
                            }
                            if r_to >= r_from && (*r_from > 0 || rl.contains("prism")) {
                                prism_on.push(json!([r_from, r_to]));
                            }
                        }
                    }

                    // Frost range
                    if ch_attr == "frost" || cf_attr.contains("frost") {
                        for (r_from, r_to, r_name, _) in &ranges {
                            let rl = r_name.to_ascii_lowercase();
                            if matches!(rl.as_str(), "open" | "off" | "none" | "no frost")
                                && *r_from == 0
                                && *r_to < 255
                            {
                                continue;
                            }
                            frost_lo = Some(frost_lo.map_or(*r_from, |v| v.min(*r_from)));
                            frost_hi = Some(frost_hi.map_or(*r_to, |v| v.max(*r_to)));
                        }
                    }

                    // Lamp ON / OFF / Reset
                    for &(r_from, r_to, ref r_name, _) in &ranges {
                        let rl = format!("{r_name} {cf_name} {cf_attr}").to_ascii_lowercase();
                        let mid = ((r_from as u16 + r_to as u16) / 2) as u8;
                        if lamp_on.is_none()
                            && (rl.contains("lamp on")
                                || rl.contains("lampon")
                                || rl.contains("lamp_on"))
                        {
                            lamp_on = Some(mid);
                        }
                        if lamp_off.is_none()
                            && (rl.contains("lamp off")
                                || rl.contains("lampoff")
                                || rl.contains("lamp_off"))
                        {
                            lamp_off = Some(mid);
                        }
                        if reset_val.is_none()
                            && rl.contains("reset")
                            && !["no reset", "noreset", "idle", "none"]
                                .iter()
                                .any(|w| rl.contains(w))
                        {
                            reset_val = Some(mid);
                        }
                    }
                }
            }

            if tracks.is_empty() {
                continue;
            }

            let n = *tracks.keys().max().unwrap();
            let channels_list: Vec<String> = (1..=n)
                .map(|i| (*tracks.get(&i).unwrap_or(&"unused")).to_string())
                .collect();
            let labels_list: Vec<String> = (1..=n)
                .map(|i| names.get(&i).cloned().unwrap_or_default())
                .collect();
            let mut defaults_list: Vec<u8> = (1..=n)
                .map(|i| defs.get(&i).copied().unwrap_or(0))
                .collect();
            if let Some(rv) = reset_val {
                for (idx_c, ch_a) in channels_list.iter().enumerate() {
                    if matches!(ch_a.as_str(), "lamp" | "reset") {
                        defaults_list[idx_c] =
                            safe_lamp_default(defaults_list[idx_c] as i32, rv as i32);
                    }
                }
            }

            let base_name = format!(
                "{} · {mode_name}",
                fixture.attr("Name").unwrap_or("Fixture")
            );
            let mut p = build_profile(&base_name, &channels_list, &[], Some(&labels_list))?;

            if !pan_funcs.is_empty() {
                let travel = axis_travel(&pan_funcs, 1080.0, "pan")?;
                p.insert("pan".into(), json!(travel));
                physics.insert("pan_functions".into(), json!(pan_funcs));
            }
            if !tilt_funcs.is_empty() {
                let travel = axis_travel(&tilt_funcs, 720.0, "tilt")?;
                p.insert("tilt".into(), json!(travel));
                physics.insert("tilt_functions".into(), json!(tilt_funcs));
            }
            if defaults_list.iter().any(|&d| d != 0) {
                p.insert("defaults".into(), json!(defaults_list));
            }
            if !wheel_colors.is_empty() {
                p.insert("wheel".into(), json!(wheel_colors));
            }
            if !shutter_ranges.is_empty() {
                p.insert("shutter".into(), json!(shutter_ranges));
            }
            if !gobo_slots.is_empty() {
                p.insert("gobos".into(), json!(gobo_slots));
            }
            if !prism_on.is_empty() {
                p.insert("prism_on".into(), json!(prism_on));
            }
            if let (Some(lo), Some(hi)) = (frost_lo, frost_hi) {
                if lo <= hi {
                    p.insert("frost_range".into(), json!([lo, hi]));
                }
            }
            if let Some(v) = lamp_on {
                p.insert("lamp_on".into(), json!(v));
            }
            if let Some(v) = lamp_off {
                p.insert("lamp_off".into(), json!(v));
            }
            if let Some(v) = reset_val {
                p.insert("reset_val".into(), json!(v));
            }
            if let Some(v) = zoom_min_deg {
                p.insert("zoom_min_deg".into(), json!(v));
            }
            if let Some(v) = zoom_max_deg {
                p.insert("zoom_max_deg".into(), json!(v));
            }
            if let Some(v) = luminous_flux {
                p.insert("luminous_flux".into(), json!(v));
            }
            if let Some(v) = beam_angle {
                p.insert("beam_angle".into(), json!(v));
            }
            if let Some(v) = field_angle {
                p.insert("field_angle".into(), json!(v));
            }
            if let Some(v) = color_temp {
                p.insert("color_temp".into(), json!(v));
            }
            for (k, v) in speeds {
                p.insert(k, v);
            }
            p.insert("physics".into(), Value::Object(physics));
            p.insert("mode_masters".into(), json!(mode_masters));
            p.insert("dmx_break".into(), json!(br));
            p.insert("gdtf_mode".into(), json!(mode_name));
            if !manufacturer.is_empty() {
                p.insert("manufacturer".into(), json!(manufacturer));
            }
            if !model_name.is_empty() {
                p.insert("model_name".into(), json!(model_name));
            }
            if !fixture_type_id.is_empty() {
                p.insert("fixture_type_id".into(), json!(fixture_type_id));
            }
            if !channel_functions_out.is_empty() {
                p.insert("channel_functions".into(), json!(channel_functions_out));
            }
            if !wheels_vec.is_empty() {
                p.insert("wheels".into(), json!(wheels_vec));
            }
            if !geometries_arena.is_empty() {
                p.insert("geometries".into(), json!(geometries_arena));
            }

            let mut warn = String::new();
            match &models {
                Some(parts) if !parts.is_empty() => { p.insert("models".into(), json!(parts)); }
                None => warn.push_str("Missing, invalid or excessive 3DS geometry. Using procedural housing. "),
                _ => {}
            }
            if channels_list.iter().any(|c| c == "unused") {
                warn.push_str(&format!("Unmapped or sparse DMX channels in {mode_name}"));
            }
            if !missing_media.is_empty() {
                let preview: Vec<&str> = missing_media.iter().take(5).map(String::as_str).collect();
                warn.push_str(&format!(
                    " Unavailable wheel media, using generic masks: {}",
                    preview.join(", ")
                ));
            }
            if !warn.is_empty() {
                p.insert("warning".into(), json!(warn));
            }

            let key = if br == 1 {
                mode_name.to_string()
            } else {
                let cur = p["name"].as_str().unwrap_or("").to_string();
                p.insert("name".into(), json!(format!("{cur} · Break {br}")));
                format!("{mode_name} · Break {br}")
            };
            if !seen_keys.insert(key.clone()) {
                return Err(format!("Ambiguous GDTF mode {key}"));
            }
            out.push((key, Value::Object(p)));
        }
    }
    Ok(out)
}

fn axis_travel(funcs: &[Value], max_allowed: f32, axis: &str) -> Result<f32, String> {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for f in funcs {
        if let Some(arr) = f.as_array() {
            if arr.len() >= 4 {
                if let (Some(a), Some(b)) = (arr[2].as_f64(), arr[3].as_f64()) {
                    lo = lo.min(a as f32).min(b as f32);
                    hi = hi.max(a as f32).max(b as f32);
                }
            }
        }
    }
    let travel = hi - lo;
    if !(1.0..=max_allowed).contains(&travel) {
        return Err(format!("Unsupported {axis} travel"));
    }
    Ok(travel)
}

// ---------------------------------------------------------------------------
// MVR 1.6 + 3DS static meshes
// ---------------------------------------------------------------------------

const IDENTITY_4X3: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

fn mvr_compose(parent: &[f32; 12], text: Option<&str>) -> Result<[f32; 12], String> {
    let Some(t) = text.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(*parent);
    };
    let local = extract_floats(t);
    if local.len() != 12 || !local.iter().all(|x| x.is_finite()) {
        return Err("Malformed MVR transform".to_string());
    }
    let mut out = [0.0f32; 12];
    for j in 0..4 {
        for i in 0..3 {
            let mut sum = if j == 3 { parent[9 + i] } else { 0.0 };
            for k in 0..3 {
                sum += parent[3 * k + i] * local[3 * j + k];
            }
            out[3 * j + i] = sum;
        }
    }
    Ok(out)
}

fn mvr_pose(a: &[f32; 12]) -> Result<(Point, Point), String> {
    let origin = Point::new(a[9] / 1000.0, a[11] / 1000.0, -a[10] / 1000.0);
    let mut cols = [0.0f32; 9];
    for c in 0..3 {
        let len = (a[c * 3] * a[c * 3] + a[c * 3 + 1] * a[c * 3 + 1] + a[c * 3 + 2] * a[c * 3 + 2])
            .sqrt();
        if len < 1e-8 {
            return Err("Degenerate MVR transform".to_string());
        }
        cols[c * 3] = a[c * 3] / len;
        cols[c * 3 + 1] = a[c * 3 + 1] / len;
        cols[c * 3 + 2] = a[c * 3 + 2] / len;
    }
    let z = cols[2].clamp(-1.0, 1.0).asin();
    let (x, y) = if z.cos().abs() < 1e-7 {
        (0.0, (-cols[3]).atan2(cols[4]))
    } else {
        (cols[5].atan2(cols[8]), cols[1].atan2(cols[0]))
    };
    Ok((
        origin,
        Point::new(x.to_degrees(), y.to_degrees(), z.to_degrees()),
    ))
}

fn collect_mvr_nodes<'a>(
    node: &'a XmlNode,
    parent: [f32; 12],
    layer: &str,
    depth: usize,
    out: &mut Vec<(&'a XmlNode, [f32; 12], String)>,
) -> Result<(), String> {
    if depth > 64 {
        return Err("MVR object hierarchy is too deep".to_string());
    }
    let world = mvr_compose(&parent, node.child_text("Matrix"))?;
    let cur_layer = if node.tag == "Layer" {
        node.attr("name").unwrap_or(layer).to_string()
    } else {
        layer.to_string()
    };
    if matches!(
        node.tag.as_str(),
        "Fixture" | "SceneObject" | "Truss" | "Support" | "VideoScreen"
    ) {
        out.push((node, world, cur_layer.clone()));
    }
    for child in &node.children {
        if !matches!(
            child.tag.as_str(),
            "Matrix" | "Addresses" | "Geometries" | "CustomCommands"
        ) {
            collect_mvr_nodes(child, world, &cur_layer, depth + 1, out)?;
        }
    }
    Ok(())
}

fn parse_mvr_address(fixture_node: &XmlNode, dmx_break: u16) -> Result<(u16, u16), String> {
    let chosen = fixture_node
        .find_path(&["Addresses", "Address"])
        .into_iter()
        .find(|a| a.attr("break").unwrap_or("0").parse::<u16>().unwrap_or(0) + 1 == dmx_break)
        .ok_or_else(|| format!("Missing MVR address for break {dmx_break}"))?;
    let raw = chosen.text.trim();
    let (universe, address) = if let Some((u_s, a_s)) = raw.split_once('.') {
        let u: i32 = u_s
            .trim()
            .parse()
            .map_err(|_| format!("Invalid MVR address {raw}"))?;
        let a: i32 = a_s
            .trim()
            .parse()
            .map_err(|_| format!("Invalid MVR address {raw}"))?;
        (u, a)
    } else {
        let abs: i32 = raw
            .parse()
            .map_err(|_| format!("Invalid MVR address {raw}"))?;
        let (u0, a0) = ((abs - 1).div_euclid(512), (abs - 1).rem_euclid(512));
        (u0 + 1, a0 + 1)
    };
    if !(1..=63999).contains(&universe) || !(1..=512).contains(&address) {
        return Err(format!("Invalid MVR address {raw}"));
    }
    Ok((universe as u16, address as u16))
}

fn triangles_3ds(
    data: &[u8],
    world: &[f32; 12],
    budget: usize,
) -> Result<Vec<[Point; 3]>, String> {
    fn visit_chunks(
        data: &[u8],
        mut i: usize,
        end: usize,
        depth: usize,
        out: &mut Vec<(u16, usize, usize)>,
    ) -> Result<(), String> {
        if depth > 12 {
            return Err("3DS nesting limit".to_string());
        }
        while i < end {
            if end - i < 6 {
                return Err("Truncated 3DS chunk".to_string());
            }
            let kind = u16::from_le_bytes([data[i], data[i + 1]]);
            let size = u32::from_le_bytes([data[i + 2], data[i + 3], data[i + 4], data[i + 5]])
                as usize;
            if size < 6 || size > end - i {
                return Err("Invalid 3DS chunk length".to_string());
            }
            let mut a = i + 6;
            let b = i + size;
            if kind == 0x4000 {
                let nul = data[a..b]
                    .iter()
                    .position(|&x| x == 0)
                    .ok_or_else(|| "Truncated 3DS object name".to_string())?;
                a += nul + 1;
            }
            if matches!(kind, 0x4D4D | 0x3D3D | 0x4000) {
                visit_chunks(data, a, b, depth + 1, out)?;
            } else if matches!(kind, 0x4100 | 0x4110 | 0x4120) {
                out.push((kind, a, b));
            }
            i = b;
        }
        Ok(())
    }

    let mut top_chunks = Vec::new();
    visit_chunks(data, 0, data.len(), 0, &mut top_chunks)?;
    let mut triangles = Vec::new();

    for (kind, a, b) in top_chunks {
        if kind != 0x4100 {
            continue;
        }
        let mut sub_chunks = Vec::new();
        visit_chunks(data, a, b, 1, &mut sub_chunks)?;
        let mut vertices = Vec::new();
        let mut faces: Vec<(usize, usize, usize)> = Vec::new();
        for (key, x, y) in sub_chunks {
            if key == 0x4110 {
                if y - x < 2 {
                    return Err("Missing 3DS count".to_string());
                }
                let n = u16::from_le_bytes([data[x], data[x + 1]]) as usize;
                let stop = x + 2 + n * 12;
                if stop > y {
                    return Err("Invalid 3DS array".to_string());
                }
                for v_i in 0..n {
                    let o = x + 2 + v_i * 12;
                    let vx = f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
                    let vy =
                        f32::from_le_bytes([data[o + 4], data[o + 5], data[o + 6], data[o + 7]]);
                    let vz = f32::from_le_bytes([
                        data[o + 8],
                        data[o + 9],
                        data[o + 10],
                        data[o + 11],
                    ]);
                    let xyz = [vx, vy, vz];
                    let mut t = [0.0f32; 3];
                    for j in 0..3 {
                        t[j] = world[9 + j]
                            + (0..3).map(|k| world[3 * k + j] * xyz[k]).sum::<f32>();
                    }
                    if !t.iter().all(|c| c.is_finite() && c.abs() < 1e9) {
                        return Err("Invalid 3DS coordinate".to_string());
                    }
                    vertices.push(Point::new(t[0] / 1000.0, t[2] / 1000.0, -t[1] / 1000.0));
                }
            } else if key == 0x4120 {
                if y - x < 2 {
                    return Err("Missing 3DS count".to_string());
                }
                let n = u16::from_le_bytes([data[x], data[x + 1]]) as usize;
                let stop = x + 2 + n * 8;
                if n + faces.len() + triangles.len() > budget {
                    return Err("Invalid or excessive 3DS faces".to_string());
                }
                if stop > y {
                    return Err("Invalid 3DS array".to_string());
                }
                for f_i in 0..n {
                    let o = x + 2 + f_i * 8;
                    let i0 = u16::from_le_bytes([data[o], data[o + 1]]) as usize;
                    let i1 = u16::from_le_bytes([data[o + 2], data[o + 3]]) as usize;
                    let i2 = u16::from_le_bytes([data[o + 4], data[o + 5]]) as usize;
                    faces.push((i0, i1, i2));
                }
            }
        }
        for (i, j, k) in faces {
            if triangles.len() >= budget || i >= vertices.len() || j >= vertices.len() || k >= vertices.len() {
                return Err("Invalid or excessive 3DS faces".to_string());
            }
            triangles.push([vertices[i], vertices[j], vertices[k]]);
        }
    }
    if triangles.is_empty() {
        return Err("No static 3DS triangle mesh".to_string());
    }
    Ok(triangles)
}

pub fn parse_mvr(data: &[u8]) -> Result<Imported, String> {
    let zip = ZipArchive::from_bytes(data)?;
    let mut zip_map = HashMap::new();
    let mut scene_key: Option<String> = None;
    for name in zip.namelist() {
        let low = name.to_ascii_lowercase();
        if low.ends_with("generalscenedescription.xml") && scene_key.is_none() {
            scene_key = Some(name.to_owned());
        }
        zip_map.insert(low, name.to_owned());
    }
    let scene_key =
        scene_key.ok_or_else(|| "The MVR GeneralSceneDescription.xml is missing.".to_string())?;
    let root = xml_io::parse_bytes(&zip.read_capped(&scene_key, MAX_ARCHIVE_ENTRY_BYTES)?)?;

    let mut nodes = Vec::new();
    collect_mvr_nodes(&root, IDENTITY_4X3, "", 0, &mut nodes)?;

    let mut modes_cache: HashMap<String, Vec<(String, Value)>> = HashMap::new();
    let mut profiles: Vec<Value> = Vec::new();
    let mut fixtures: Vec<(String, usize, u16, u16, Point, Point)> = Vec::new();
    let mut uuids: Vec<String> = Vec::new();
    let mut fixture_ids: Vec<String> = Vec::new();
    let mut mvr_layers: Vec<String> = Vec::new();
    let mut mvr_classes: Vec<String> = Vec::new();
    let mut meshes: Vec<(String, Vec<[Point; 3]>)> = Vec::new();
    let mut warnings: BTreeSet<String> = BTreeSet::new();
    let mut seen_uuids: BTreeSet<String> = BTreeSet::new();
    let mut remaining = MAX_MVR_TRIS;
    let mut asset_bytes: u64 = 0;

    for (f, world, layer_name) in nodes {
        if f.tag != "Fixture" {
            if let Some(geos) = f.child("Geometries") {
                for geo in &geos.children {
                    let fname = geo.attr("fileName").unwrap_or("");
                    let key = zip_map.get(&fname.to_ascii_lowercase());
                    if key.is_none()
                        || !key.unwrap().to_ascii_lowercase().ends_with(".3ds")
                        || geo.tag != "Geometry3D"
                    {
                        let what = if fname.is_empty() {
                            geo.tag.as_str()
                        } else {
                            fname
                        };
                        warnings.insert(format!("Missing or unsupported MVR geometry: {what}"));
                        continue;
                    }
                    let key = key.unwrap();
                    if let Some(meta) = zip.entry(key) {
                        asset_bytes = asset_bytes.saturating_add(meta.uncompressed_size as u64);
                    }
                    if asset_bytes > MAX_MVR_ASSET_BYTES || meshes.len() >= MAX_MVR_MESHES {
                        return Err("MVR scene exceeds the geometry limit".to_string());
                    }
                    let geo_world = mvr_compose(&world, geo.child_text("Matrix"))?;
                    let tris = triangles_3ds(
                        &zip.read_capped(key, MAX_ARCHIVE_ENTRY_BYTES)?,
                        &geo_world,
                        remaining,
                    )?;
                    remaining -= tris.len();
                    let label = f.attr("name").filter(|s| !s.is_empty()).unwrap_or(fname);
                    meshes.push((label.to_string(), tris));
                }
            }
            continue;
        }

        let uuid = f.attr("uuid").unwrap_or("").to_string();
        if !uuid.is_empty() && !seen_uuids.insert(uuid.clone()) {
            return Err(format!("Duplicate MVR fixture UUID {uuid}"));
        }
        let spec = f.child_text("GDTFSpec").unwrap_or("").trim();
        let mode_name = f.child_text("GDTFMode").unwrap_or("").trim();
        let gdtf_key = zip_map
            .get(&spec.to_ascii_lowercase())
            .or_else(|| zip_map.get(&format!("{spec}.gdtf").to_ascii_lowercase()))
            .cloned()
            .or_else(|| {
                let suffix = format!("/{}", spec.to_ascii_lowercase());
                zip.namelist()
                    .into_iter()
                    .find(|k| k.to_ascii_lowercase().ends_with(&suffix))
                    .map(str::to_owned)
            });

        let mut parts: Vec<Value> = Vec::new();
        if let Some(ref gk) = gdtf_key {
            if !modes_cache.contains_key(gk) {
                let g_bytes = zip.read_capped(gk, MAX_ARCHIVE_ENTRY_BYTES)?;
                modes_cache.insert(gk.clone(), parse_gdtf(&g_bytes)?);
            }
            if let Some(mode_list) = modes_cache.get(gk) {
                for (_, p) in mode_list {
                    if p.get("gdtf_mode")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .eq_ignore_ascii_case(mode_name)
                    {
                        let mut p_copy = p.clone();
                        if let Some(obj) = p_copy.as_object_mut() {
                            if !spec.is_empty() {
                                obj.insert("gdtf_spec".into(), json!(spec));
                            }
                        }
                        parts.push(p_copy);
                    }
                }
            }
        }

        let addr_nodes = f.find_path(&["Addresses", "Address"]);
        if parts.is_empty() {
            let why = if gdtf_key.is_none() {
                "Missing GDTF"
            } else {
                "Missing or ambiguous mode"
            };
            let label = format!("{why}: {spec} / {mode_name}");
            for a in &addr_nodes {
                let br = a.attr("break").unwrap_or("0").parse::<u16>().unwrap_or(0) + 1;
                parts.push(json!({
                    "name": label,
                    "kind": "Dimmer",
                    "channels": ["unused"],
                    "unverified": true,
                    "pan": 540.0,
                    "tilt": 270.0,
                    "dmx_break": br,
                    "gdtf_spec": spec,
                    "warning": label,
                }));
            }
            if parts.is_empty() {
                return Err(format!("No address for {label}"));
            }
        }

        let (origin, rot) = mvr_pose(&world)?;
        let fid = f.child_text("FixtureID").unwrap_or("").trim().to_string();
        let mut fname = f.attr("name").unwrap_or("").trim().to_string();
        if fname.is_empty() {
            fname = "Fixture".to_string();
        }
        if !fid.is_empty() && !fname.contains(&fid) {
            fname.push_str(&format!(" #{fid}"));
        }
        let classing = f
            .child_text("Classing")
            .or_else(|| f.attr("classing"))
            .unwrap_or("")
            .trim()
            .to_string();

        let addresses: Vec<u16> = addr_nodes
            .iter()
            .map(|a| a.attr("break").unwrap_or("0").parse::<u16>().unwrap_or(0) + 1)
            .collect();
        let addr_set: BTreeSet<u16> = addresses.iter().copied().collect();
        let part_set: BTreeSet<u16> = parts
            .iter()
            .filter_map(|p| p.get("dmx_break").and_then(Value::as_u64).map(|b| b as u16))
            .collect();
        if addr_set.len() != addresses.len() || addr_set != part_set {
            return Err(format!("Duplicate or unmatched MVR break in {fname}"));
        }

        let multi = parts.len() > 1;
        for p in parts {
            let br = p["dmx_break"].as_u64().unwrap_or(1) as u16;
            let (universe, address) = parse_mvr_address(f, br)?;
            let p_idx = if let Some(pos) = profiles.iter().position(|x| x == &p) {
                pos
            } else {
                profiles.push(p);
                profiles.len() - 1
            };
            let suffix = if multi {
                format!(" · Break {br}")
            } else {
                String::new()
            };
            fixtures.push((
                format!("{fname}{suffix}"),
                p_idx,
                universe,
                address,
                origin,
                rot,
            ));
            uuids.push(uuid.clone());
            fixture_ids.push(fid.clone());
            mvr_layers.push(layer_name.clone());
            mvr_classes.push(classing.clone());
        }
    }

    Ok(Imported {
        profiles,
        raw_profiles: Vec::new(),
        fixtures,
        uuids,
        fixture_ids,
        mvr_layers,
        mvr_classes,
        meshes,
        warnings: warnings.into_iter().collect(),
    })
}

// ---------------------------------------------------------------------------
// QXF
// ---------------------------------------------------------------------------

pub fn parse_qxf(data: &[u8], stem: &str) -> Result<Vec<Value>, String> {
    let root = xml_io::parse_bytes(data)?;
    let name = root
        .child_text("Model")
        .filter(|s| !s.is_empty())
        .unwrap_or(stem);
    let ftype = root.child_text("Type").unwrap_or("");
    let mut channels: HashMap<String, String> = HashMap::new();
    for c in root.children_named("Channel") {
        let name_attr = c.attr("Name").unwrap_or("");
        let group = c.child("Group");
        let color = c.child_text("Colour").unwrap_or("");
        let mut a = attr(if color.is_empty() { name_attr } else { color }).to_string();
        if a == "unused" {
            if let Some(g) = group {
                a = attr(&g.text).to_string();
            }
        }
        if let Some(g) = group {
            if g.attr("Byte") == Some("1") && matches!(a.as_str(), "pan" | "tilt") {
                a.push_str("Fine");
            }
        }
        channels.insert(name_attr.to_string(), a);
    }

    let mut profiles = Vec::new();
    for m in root.children_named("Mode") {
        let mut seq: BTreeMap<usize, (String, String)> = BTreeMap::new();
        for c in m.children_named("Channel") {
            let num: usize = c.attr("Number").unwrap_or("0").parse().unwrap_or(0);
            let ch_name = c.text.trim();
            let a = channels
                .get(ch_name)
                .cloned()
                .unwrap_or_else(|| "unused".to_string());
            seq.insert(num, (a, ch_name.to_string()));
        }
        if let Some(&max_num) = seq.keys().max() {
            if max_num < 512 {
                let attrs_list: Vec<String> = (0..=max_num)
                    .map(|i| {
                        seq.get(&i)
                            .map(|(a, _)| a.clone())
                            .unwrap_or_else(|| "unused".to_string())
                    })
                    .collect();
                let labels_list: Vec<String> = (0..=max_num)
                    .map(|i| seq.get(&i).map(|(_, l)| l.clone()).unwrap_or_default())
                    .collect();
                let mode_name = m.attr("Name").unwrap_or("Mode");
                let p = build_profile(
                    &format!("{name} · {mode_name}"),
                    &attrs_list,
                    &[ftype],
                    Some(&labels_list),
                )?;
                profiles.push(Value::Object(p));
            }
        }
    }
    Ok(profiles)
}

// ---------------------------------------------------------------------------
// OFL JSON / Lumora JSON
// ---------------------------------------------------------------------------

pub fn parse_ofl_or_lumora_json(
    data: &[u8],
    stem: &str,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    let d: Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    let mut profiles = Vec::new();
    let mut raw_profiles = Vec::new();

    if d.is_object() && d.get("modes").is_some() {
        let modes = d["modes"].as_array().ok_or("Invalid OFL modes.")?;
        let avail = d.get("availableChannels").and_then(Value::as_object);
        let cats: Vec<&str> = d
            .get("categories")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let fx_name = d.get("name").and_then(Value::as_str).unwrap_or(stem);

        for mode in modes {
            let Some(mobj) = mode.as_object() else {
                continue;
            };
            let mut ch_attrs = Vec::new();
            let mut ch_names = Vec::new();
            if let Some(ch_arr) = mobj.get("channels").and_then(Value::as_array) {
                for ch_item in ch_arr {
                    if ch_item.is_object() {
                        return Err(
                            "This fixture uses a matrix template. Import an expanded GDTF mode."
                                .to_string(),
                        );
                    }
                    let cname = ch_item.as_str().unwrap_or("");
                    let ch_def = avail.and_then(|m| m.get(cname));
                    let cap = ch_def.and_then(|c| {
                        c.get("capability").or_else(|| {
                            c.get("capabilities")
                                .and_then(Value::as_array)
                                .and_then(|a| a.first())
                        })
                    });
                    let mut a = attr(cname);
                    if a == "unused" {
                        if let Some(c) = cap {
                            let hint = c
                                .get("color")
                                .or_else(|| c.get("type"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            a = attr(hint);
                        }
                    }
                    ch_attrs.push(a.to_string());
                    ch_names.push(cname.to_string());
                }
            }
            let mode_name = mobj.get("name").and_then(Value::as_str).unwrap_or("Mode");
            let p = build_profile(
                &format!("{fx_name} · {mode_name}"),
                &ch_attrs,
                &cats,
                Some(&ch_names),
            )?;
            profiles.push(Value::Object(p));
        }
    } else {
        let items: Vec<Value> = if let Some(arr) = d.as_array() {
            arr.clone()
        } else {
            vec![d]
        };
        for mut p in items {
            let Some(ch_arr) = p.get("channels").and_then(Value::as_array).cloned() else {
                return Err("Missing 'channels' in JSON fixture profile.".to_string());
            };
            let mut new_ch = Vec::with_capacity(ch_arr.len());
            for item in ch_arr {
                let mut ch_obj = if let Some(obj) = item.as_object() {
                    obj.clone()
                } else {
                    let mut m = Map::new();
                    m.insert("attr".into(), item);
                    m
                };
                let orig = ch_obj
                    .get("attr")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mapped = attr(&orig);
                if !matches!(orig.as_str(), "gobo2" | "prism2") && mapped != "unused" {
                    ch_obj.insert("attr".into(), json!(mapped));
                }
                new_ch.push(Value::Object(ch_obj));
            }
            if let Some(obj) = p.as_object_mut() {
                obj.insert("channels".into(), Value::Array(new_ch));
            }
            raw_profiles.push(p);
        }
    }
    Ok((profiles, raw_profiles))
}

// ---------------------------------------------------------------------------
// FreeStyler .fxt / .pff
// ---------------------------------------------------------------------------

fn strip_accents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            'ç' | 'Ç' => 'c',
            _ => ch,
        };
        out.push(mapped);
    }
    out
}

fn fxt_channel_attr(name: &str) -> &'static str {
    let mut low = strip_accents(name).trim().to_ascii_lowercase();
    for prefix in ["aro ", "ring "] {
        if let Some(rest) = low.strip_prefix(prefix) {
            low = rest.trim().to_string();
        }
    }
    let base = {
        let trimmed = low.trim_end();
        let without_digits = trimmed.trim_end_matches(|c: char| c.is_ascii_digit());
        if without_digits.len() < trimmed.len() && without_digits.ends_with(char::is_whitespace) {
            without_digits.trim()
        } else {
            trimmed
        }
    };
    const FXT_MAP: &[(&[&str], &str)] = &[
        (&["pan fino", "pan fine", "x fine"], "panFine"),
        (&["tilt fino", "tilt fine", "y fine"], "tiltFine"),
        (
            &["velocidad xy", "velocidad", "pt speed", "pan/tilt speed", "speed"],
            "speed",
        ),
        (&["rojo", "red"], "red"),
        (&["verde", "green"], "green"),
        (&["azul", "blue"], "blue"),
        (
            &["blanco", "white", "ww", "cw", "warm white", "cold white", "cool white"],
            "white",
        ),
        (&["ambar", "amber"], "amber"),
        (&["uv", "ultravioleta", "ultraviolet"], "uv"),
        (&["cian", "cyan"], "cyan"),
        (&["amarillo", "yellow"], "yellow"),
        (&["magenta"], "magenta"),
        (&["lampara", "lamp"], "lamp"),
        (&["reset"], "reset"),
        (&["niebla", "humo", "smoke", "fog", "haze"], "fog"),
        (&["dimmer", "intensity", "master"], "dimmer"),
        (&["obturador", "shutter", "strobe", "estrobo"], "strobe"),
        (&["pan"], "pan"),
        (&["tilt"], "tilt"),
        (&["foco", "focus"], "focus"),
        (&["zoom"], "zoom"),
        (&["iris"], "iris"),
        (&["frost"], "frost"),
        (&["rotacion de prisma", "prism rotation", "prism rot"], "prismRotation"),
        (&["prisma 2", "prism 2"], "prism2"),
        (&["prisma", "prism"], "prism"),
    ];
    for &(keys, dest) in FXT_MAP {
        if keys.iter().any(|&k| k == base || k == low) {
            return dest;
        }
    }
    attr(&low)
}

fn map_fxt_color_wheel(entries: &[(i32, String)]) -> Vec<Value> {
    let mut colors = Vec::new();
    for (i, (val, text)) in entries.iter().enumerate() {
        let nxt = if i + 1 < entries.len() {
            entries[i + 1].0 - 1
        } else {
            255
        };
        let hi = (*val).max(nxt.min(255));
        let t = text.trim();
        if t.len() >= 7
            && t.starts_with('#')
            && t.as_bytes()[1..7].iter().all(|b| b.is_ascii_hexdigit())
            && (0..=255).contains(val)
        {
            colors.push(json!({
                "from": val,
                "to": hi,
                "color": t[..7].to_ascii_lowercase()
            }));
        }
    }
    colors
}

fn map_fxt_gobo_name(tag: &str) -> &'static str {
    match tag {
        "estrella" | "copo" => "star",
        "corazon" => "heart",
        "triangulo" => "triangle",
        "cuadro" | "rombo" => "squares",
        "flor" => "flower",
        "circulo" | "media-luna" => "ring",
        "puntos" | "burbujas" | "nota" => "dots",
        "espiral" => "spiral",
        "rayas" | "rejilla" => "lines",
        "cruz" => "cross",
        "hojas" | "relampago" | "llama" => "breakup",
        "sol" => "sun",
        _ => "dots",
    }
}

fn map_fxt_gobo_wheel(entries: &[(i32, String)]) -> Vec<Value> {
    let mut gobos = Vec::new();
    let mut seen: Vec<&'static str> = Vec::new();
    for (i, (val, text)) in entries.iter().enumerate() {
        let nxt = if i + 1 < entries.len() {
            entries[i + 1].0 - 1
        } else {
            255
        };
        let hi = (*val).max(nxt.min(255));
        if !(0..=255).contains(val) {
            continue;
        }
        let t = text.trim().to_ascii_lowercase();
        if t == "#ffffff" {
            gobos.push(json!({ "from": val, "to": hi, "gobo": "open", "shake": false }));
        } else if t.starts_with("#auto-") {
            gobos.push(json!({ "from": val, "to": hi, "gobo": "scroll", "shake": false }));
        } else if let Some(rest) = t.strip_prefix("#shake-") {
            let mut parts = rest.splitn(2, '-');
            let idx = parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1));
            let tag = parts.next();
            let g_name = if let Some(tg) = tag {
                map_fxt_gobo_name(tg)
            } else if let Some(ix) = idx {
                seen.get(ix).copied().unwrap_or("dots")
            } else {
                "dots"
            };
            gobos.push(json!({ "from": val, "to": hi, "gobo": g_name, "shake": true }));
        } else if let Some(tag) = t.strip_prefix("#gobo-") {
            let g_name = map_fxt_gobo_name(tag);
            seen.push(g_name);
            gobos.push(json!({ "from": val, "to": hi, "gobo": g_name, "shake": false }));
        } else {
            seen.push("dots");
            gobos.push(json!({ "from": val, "to": hi, "gobo": "dots", "shake": false }));
        }
    }
    gobos
}

pub fn parse_pff(data: &[u8], stem: &str) -> Result<Value, String> {
    if data.len() > MAX_ARCHIVE_ENTRY_BYTES {
        return Err("The fixture file exceeds the import limit.".to_string());
    }
    let mut pos = 0usize;
    while pos < data.len() {
        let nul1 = data[pos..]
            .iter()
            .position(|&b| b == 0)
            .map(|o| pos + o)
            .ok_or_else(|| "Invalid PFF archive: missing entry name terminator.".to_string())?;
        let name = String::from_utf8_lossy(&data[pos..nul1]).into_owned();
        let nul2 = data[nul1 + 1..]
            .iter()
            .position(|&b| b == 0)
            .map(|o| nul1 + 1 + o)
            .ok_or_else(|| "Invalid PFF archive: missing entry size terminator.".to_string())?;
        let size_str = std::str::from_utf8(&data[nul1 + 1..nul2])
            .map_err(|_| "Invalid PFF archive: invalid entry size.".to_string())?;
        let size: usize = size_str
            .parse()
            .map_err(|_| "Invalid PFF archive: invalid entry size.".to_string())?;
        if size > MAX_ARCHIVE_ENTRY_BYTES || nul2 + 1 + size > data.len() {
            return Err("Invalid PFF archive: entry size out of bounds.".to_string());
        }
        let raw = &data[nul2 + 1..nul2 + 1 + size];
        if name.to_ascii_lowercase().ends_with(".fxt") {
            let text = xml_io::decode_cp1252(raw);
            return parse_fxt_text(&text, stem);
        }
        pos = nul2 + 1 + size;
    }
    Err("The PFF archive does not contain an FXT profile.".to_string())
}

pub fn parse_fxt(data: &[u8], stem: &str) -> Result<Value, String> {
    if data.len() > MAX_ARCHIVE_ENTRY_BYTES {
        return Err("The fixture file exceeds the import limit.".to_string());
    }
    let text = xml_io::decode_cp1252(data);
    parse_fxt_text(&text, stem)
}

fn parse_fxt_text(text: &str, stem: &str) -> Result<Value, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0usize;
    let mut next_str = |default: &str| -> String {
        if idx >= lines.len() {
            default.to_string()
        } else {
            let v = lines[idx].to_string();
            idx += 1;
            v
        }
    };
    let next_int = |idx: &mut usize, default: i32| -> i32 {
        if *idx >= lines.len() {
            return default;
        }
        let s = lines[*idx].trim();
        *idx += 1;
        if s.is_empty() {
            default
        } else {
            s.parse::<i32>().unwrap_or(default)
        }
    };
    let next_str_idx = |idx: &mut usize, default: &str| -> String {
        if *idx >= lines.len() {
            default.to_string()
        } else {
            let v = lines[*idx].to_string();
            *idx += 1;
            v
        }
    };
    let read_wheel = |idx: &mut usize| -> (i32, Vec<(i32, String)>) {
        let ch = next_int(idx, 0);
        let mut entries = Vec::new();
        if ch > 0 {
            let count = next_int(idx, 0).max(0) as usize;
            for _ in 0..count {
                let v = next_int(idx, 0);
                let label = next_str_idx(idx, "");
                entries.push((v, label));
            }
        }
        (ch, entries)
    };
    let _ = &mut next_str;

    let fab_raw = next_str_idx(&mut idx, "");
    let fabricante = if fab_raw.trim().is_empty() {
        "Personalizado".to_string()
    } else {
        fab_raw.trim().to_string()
    };
    let _comments_hdr = next_str_idx(&mut idx, "");
    let comentario = next_str_idx(&mut idx, "").trim().trim_matches('"').to_string();
    let nombre_raw = next_str_idx(&mut idx, "");
    let nombre = if nombre_raw.trim().is_empty() {
        stem.to_string()
    } else {
        nombre_raw.trim().to_string()
    };
    let n_canales = next_int(&mut idx, 0);
    if !(1..=512).contains(&n_canales) {
        return Err("A profile must use between 1 and 512 channels.".to_string());
    }
    let n_ch = n_canales as usize;
    let pan_ch = next_int(&mut idx, 0);
    let tilt_ch = next_int(&mut idx, 0);
    let _imagen = next_str_idx(&mut idx, "");

    let (gobo1_ch, gobo1_entries) = read_wheel(&mut idx);
    let (color1_ch, color1_entries) = read_wheel(&mut idx);
    let (gobo2_ch, gobo2_entries) = read_wheel(&mut idx);
    let (color2_ch, color2_entries) = read_wheel(&mut idx);

    let obturador_ch = next_int(&mut idx, 0);
    let abierto = next_int(&mut idx, 0);
    let cerrado = next_int(&mut idx, 0);

    let rgb_flag = next_int(&mut idx, 0);
    let (rojo_ch, verde_ch, azul_ch) = if rgb_flag == 1 {
        (
            next_int(&mut idx, 0),
            next_int(&mut idx, 0),
            next_int(&mut idx, 0),
        )
    } else {
        (0, 0, 0)
    };

    let mut nombres = Vec::with_capacity(n_ch);
    for i in 0..n_ch {
        let def = format!("Channel {}", i + 1);
        nombres.push(next_str_idx(&mut idx, &def).trim().to_string());
    }

    let strobe_ch = next_int(&mut idx, 0);
    let strobe_slow = next_int(&mut idx, 0);
    let strobe_mid = next_int(&mut idx, 0);
    let strobe_fast = next_int(&mut idx, 0);
    let dimmer_ch = next_int(&mut idx, 0);
    let iris_ch = next_int(&mut idx, 0);
    let foco_ch = next_int(&mut idx, 0);
    let zoom_ch = next_int(&mut idx, 0);
    let reset_ch = next_int(&mut idx, 0);
    let reset_val = next_int(&mut idx, 0);
    let gobo_rot1_ch = next_int(&mut idx, 0);
    let gobo_rot2_ch = next_int(&mut idx, 0);
    let prisma_ch = next_int(&mut idx, 0);

    let mut omision: Option<Vec<i32>> = None;
    let mut frost_from: Option<i32> = None;
    let mut frost_to: Option<i32> = None;
    let mut prism_on: i32 = 0;
    let mut dimmer_100: Option<i32> = None;
    let mut tipo_tag: Option<String> = None;
    let mut rainbow_values: Vec<Value> = Vec::new();
    let mut ring_slots: Vec<Value> = Vec::new();
    let mut auto_programs: Vec<Value> = Vec::new();
    let mut speed_links: Vec<Value> = Vec::new();
    let mut macro_entries: Vec<Value> = Vec::new();

    let macros_hdr = next_str_idx(&mut idx, "");
    if macros_hdr.trim().eq_ignore_ascii_case("macros") {
        let macro_total = (next_int(&mut idx, 0) - 2).max(0) as usize;
        for _ in 0..macro_total {
            let mut vec_vals = Vec::with_capacity(n_ch);
            for _ in 0..n_ch {
                vec_vals.push(next_int(&mut idx, -1));
            }
            let marca = next_str_idx(&mut idx, "").trim().to_string();
            let low_m = marca.to_ascii_lowercase();
            if low_m == "#omision" {
                omision = Some(vec_vals);
            } else if low_m == "#frost-desde" {
                frost_from = vec_vals.into_iter().find(|&v| v >= 0);
            } else if low_m == "#frost-hasta" {
                frost_to = vec_vals.into_iter().find(|&v| v >= 0);
            } else if low_m == "#prisma" {
                prism_on = vec_vals.into_iter().find(|&v| v >= 0).unwrap_or(0);
            } else if low_m == "#dimmer-0" {
                let _ = vec_vals.into_iter().find(|&v| v >= 0);
            } else if low_m == "#dimmer-100" {
                dimmer_100 = vec_vals.into_iter().find(|&v| v >= 0);
            } else if let Some(rest) = low_m.strip_prefix("#tipo:") {
                tipo_tag = Some(rest.trim().to_string());
            } else if matches!(
                low_m.as_str(),
                "#arcoiris-lento" | "#arcoiris-medio" | "#arcoiris-rapido"
            ) {
                let speed_label = &low_m[10..];
                for (ch_idx, v) in vec_vals.into_iter().enumerate() {
                    if v >= 0 {
                        rainbow_values.push(json!([speed_label, ch_idx + 1, v.clamp(0, 255)]));
                    }
                }
            } else if low_m.starts_with("#aro:") {
                let val = vec_vals.into_iter().find(|&v| v >= 0);
                let tag = marca[5..].trim().to_ascii_lowercase();
                if let Some(v) = val {
                    if !tag.is_empty() {
                        ring_slots.push(json!([v.clamp(0, 255), tag]));
                    }
                }
            } else if let Some(rest) = low_m.strip_prefix("#modo-auto:") {
                let val = vec_vals.into_iter().find(|&v| v >= 0);
                if let (Some(v), Ok(prog_num)) = (val, rest.trim().parse::<i32>()) {
                    if prog_num >= 1 {
                        auto_programs.push(json!([v.clamp(0, 255), prog_num]));
                    }
                }
            } else if let Some(rest) = low_m.strip_prefix("#velocidad-de:") {
                let speed_ch = vec_vals
                    .iter()
                    .enumerate()
                    .find_map(|(ci, &v)| (v >= 0).then_some(ci + 1));
                if let (Some(sc), Ok(ec)) = (speed_ch, rest.trim().parse::<usize>()) {
                    if (1..=n_ch).contains(&ec) {
                        speed_links.push(json!([sc, ec]));
                    }
                }
            } else if low_m.starts_with("#macro:") {
                let val = vec_vals.into_iter().find(|&v| v >= 0);
                let macro_name = marca[7..].trim();
                if let Some(v) = val {
                    if !macro_name.is_empty() {
                        macro_entries.push(json!([v.clamp(0, 255), macro_name]));
                    }
                }
            }
        }
    }

    let ambar_ch = next_int(&mut idx, 0);
    let _unused1 = next_int(&mut idx, 0);
    let frost_ch = next_int(&mut idx, 0);
    let (gobo3_ch, gobo3_entries) = read_wheel(&mut idx);
    let pan_fino_ch = next_int(&mut idx, 0);
    let tilt_fino_ch = next_int(&mut idx, 0);
    let _unused2 = next_int(&mut idx, 0);
    let prisma_rot_ch = next_int(&mut idx, 0);
    let _unused3 = next_int(&mut idx, 0);
    let lampara_ch = next_int(&mut idx, 0);
    let lampara_encender = next_int(&mut idx, 0);
    let lampara_apagar = next_int(&mut idx, 0);
    let _unused4 = next_int(&mut idx, 0);
    let _unused5 = next_int(&mut idx, 0);
    let niebla_ch = next_int(&mut idx, 0);
    let ventilador_ch = next_int(&mut idx, 0);

    let mut fn_map: HashMap<i32, &'static str> = HashMap::new();
    for (ch_num, attr_name) in [
        (pan_ch, "pan"),
        (pan_fino_ch, "panFine"),
        (tilt_ch, "tilt"),
        (tilt_fino_ch, "tiltFine"),
        (dimmer_ch, "dimmer"),
        (obturador_ch, "strobe"),
        (strobe_ch, "strobe"),
        (rojo_ch, "red"),
        (verde_ch, "green"),
        (azul_ch, "blue"),
        (ambar_ch, "amber"),
        (color1_ch, "colorWheel"),
        (color2_ch, "colorWheel"),
        (gobo1_ch, "gobo"),
        (gobo2_ch, "gobo2"),
        (gobo3_ch, "gobo3"),
        (gobo_rot1_ch, "goboRotation"),
        (gobo_rot2_ch, "goboRotation"),
        (iris_ch, "iris"),
        (foco_ch, "focus"),
        (zoom_ch, "zoom"),
        (frost_ch, "frost"),
        (prisma_ch, "prism"),
        (prisma_rot_ch, "prismRotation"),
        (reset_ch, "reset"),
        (lampara_ch, "lamp"),
        (niebla_ch, "fog"),
        (ventilador_ch, "fan"),
    ] {
        if ch_num > 0 {
            fn_map.insert(ch_num, attr_name);
        }
    }

    let mut shutter_ranges: Vec<Value> = Vec::new();
    if obturador_ch > 0 || strobe_ch > 0 {
        if obturador_ch > 0 && abierto != cerrado {
            shutter_ranges.push(json!({ "from": cerrado, "to": cerrado, "kind": "closed" }));
            shutter_ranges.push(json!({ "from": abierto, "to": abierto, "kind": "open" }));
        } else if obturador_ch > 0 && abierto > 0 {
            shutter_ranges.push(json!({ "from": abierto, "to": abierto, "kind": "open" }));
        }
        let strobe_pts: Vec<i32> = [strobe_slow, strobe_mid, strobe_fast]
            .into_iter()
            .filter(|&v| v > 0)
            .collect();
        if strobe_ch > 0 && !strobe_pts.is_empty() {
            shutter_ranges.push(json!({
                "from": *strobe_pts.iter().min().unwrap(),
                "to": *strobe_pts.iter().max().unwrap(),
                "kind": "strobe"
            }));
        }
        shutter_ranges.sort_by_key(|r| r["from"].as_i64().unwrap_or(0));
    }

    let mut channels = Vec::with_capacity(n_ch);
    let mut has_unused = false;
    for i in 0..n_ch {
        let ch_num = (i + 1) as i32;
        let label = if nombres[i].is_empty() {
            format!("Channel {ch_num}")
        } else {
            nombres[i].clone()
        };
        let ch_attr = fn_map
            .get(&ch_num)
            .copied()
            .unwrap_or_else(|| fxt_channel_attr(&label));
        if ch_attr == "unused" {
            has_unused = true;
        }

        let om_val = omision
            .as_ref()
            .and_then(|om| om.get(i).copied())
            .filter(|&v| v >= 0);
        let default_val: i32 = if matches!(ch_attr, "lamp" | "reset") {
            let cand = if let Some(ov) = om_val {
                ov
            } else if ch_attr == "lamp" && lampara_encender > 0 {
                lampara_encender
            } else {
                0
            };
            safe_lamp_default(cand, reset_val) as i32
        } else if let Some(ov) = om_val {
            ov.clamp(0, 255)
        } else if ch_attr == "dimmer" {
            dimmer_100.unwrap_or(255)
        } else if ch_attr == "strobe" {
            if obturador_ch > 0 {
                abierto
            } else {
                0
            }
        } else if matches!(ch_attr, "pan" | "tilt") {
            128
        } else if matches!(ch_attr, "red" | "green" | "blue") {
            255
        } else {
            0
        };

        let mut entry = Map::new();
        entry.insert("attr".into(), json!(ch_attr));
        entry.insert("label".into(), json!(label));
        entry.insert("default".into(), json!(default_val));
        if ch_attr == "strobe"
            && !shutter_ranges.is_empty()
            && (ch_num == obturador_ch || ch_num == strobe_ch)
        {
            entry.insert("ranges".into(), json!(shutter_ranges));
        }
        if ch_num == color1_ch && !color1_entries.is_empty() {
            let colors = map_fxt_color_wheel(&color1_entries);
            if !colors.is_empty() {
                entry.insert("colors".into(), json!(colors));
            }
        } else if ch_num == color2_ch && !color2_entries.is_empty() {
            let colors = map_fxt_color_wheel(&color2_entries);
            if !colors.is_empty() {
                entry.insert("colors".into(), json!(colors));
            }
        }
        if ch_num == gobo1_ch && !gobo1_entries.is_empty() {
            let gobos = map_fxt_gobo_wheel(&gobo1_entries);
            if !gobos.is_empty() {
                entry.insert("gobos".into(), json!(gobos));
            }
        } else if ch_num == gobo2_ch && !gobo2_entries.is_empty() {
            let gobos = map_fxt_gobo_wheel(&gobo2_entries);
            if !gobos.is_empty() {
                entry.insert("gobos".into(), json!(gobos));
            }
        } else if ch_num == gobo3_ch && !gobo3_entries.is_empty() {
            let gobos = map_fxt_gobo_wheel(&gobo3_entries);
            if !gobos.is_empty() {
                entry.insert("gobos".into(), json!(gobos));
            }
        }
        if ch_num == prisma_ch && prism_on > 0 {
            entry.insert(
                "ranges".into(),
                json!([{ "from": prism_on, "to": 255, "kind": "on" }]),
            );
        }
        channels.push(Value::Object(entry));
    }

    let hay = format!("{nombre} {comentario}").to_ascii_lowercase();
    let (visual, known_class) = if tipo_tag.as_deref() == Some("laser")
        || (tipo_tag.is_none() && hay.contains("laser"))
    {
        ("laser", true)
    } else if tipo_tag.as_deref() == Some("cabeza")
        || (tipo_tag.is_none() && (pan_ch > 0 || tilt_ch > 0))
    {
        (if hay.contains("beam") { "beam" } else { "moving" }, true)
    } else if niebla_ch > 0
        || ["fog", "smoke", "haze", "niebla", "humo"]
            .iter()
            .any(|w| hay.contains(w))
    {
        ("fog", true)
    } else if tipo_tag.as_deref() == Some("par")
        || (tipo_tag.is_none() && (dimmer_ch > 0 || rojo_ch > 0))
    {
        ("par", true)
    } else {
        ("par", false)
    };

    let mut out = Map::new();
    out.insert(
        "name".into(),
        json!(format!("{fabricante} · {nombre} ({n_canales}ch)")),
    );
    out.insert("visual".into(), json!(visual));
    out.insert("panRange".into(), json!(540));
    out.insert("tiltRange".into(), json!(270));
    out.insert("channels".into(), Value::Array(channels));
    if let (Some(ff), Some(ft)) = (frost_from, frost_to) {
        if ff <= ft {
            out.insert("frostRange".into(), json!([ff, ft]));
        }
    }
    if lampara_ch > 0 && lampara_encender > 0 {
        out.insert("lampOn".into(), json!(lampara_encender));
    }
    if lampara_ch > 0 && lampara_apagar > 0 {
        out.insert("lampOff".into(), json!(lampara_apagar));
    }
    if reset_ch > 0 && reset_val > 0 {
        out.insert("resetVal".into(), json!(reset_val));
    }
    if !rainbow_values.is_empty() {
        out.insert("rainbowValues".into(), json!(rainbow_values));
    }
    if !ring_slots.is_empty() {
        out.insert("ringSlots".into(), json!(ring_slots));
    }
    if !auto_programs.is_empty() {
        out.insert("autoPrograms".into(), json!(auto_programs));
    }
    if !speed_links.is_empty() {
        out.insert("speedLinks".into(), json!(speed_links));
    }
    if !macro_entries.is_empty() {
        out.insert("macros".into(), json!(macro_entries));
    }
    if !known_class && has_unused {
        out.insert("unverified".into(), json!(true));
    }
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if in_quotes {
            if ch == b'"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
            } else {
                // Advance full UTF-8 char
                let rest = &text[i..];
                let c = rest.chars().next().unwrap();
                field.push(c);
                i += c.len_utf8();
                continue;
            }
        } else if ch == b'"' {
            in_quotes = true;
        } else if ch == b',' {
            row.push(std::mem::take(&mut field));
        } else if ch == b'\r' || ch == b'\n' {
            if ch == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            row.push(std::mem::take(&mut field));
            if row.len() > 1 || !row[0].is_empty() {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            let rest = &text[i..];
            let c = rest.chars().next().unwrap();
            field.push(c);
            i += c.len_utf8();
            continue;
        }
        i += 1;
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

pub fn parse_csv(data: &[u8]) -> Result<Imported, String> {
    let text = xml_io::decode_xml_bytes(data)?;
    let rows = parse_csv_rows(&text);
    if rows.is_empty() {
        return Ok(Imported::default());
    }
    let headers = &rows[0];
    let col = |name: &str| -> Option<usize> { headers.iter().position(|h| h.trim() == name) };
    let i_name = col("Name").ok_or("Missing CSV column Name")?;
    let i_prof = col("Profile").ok_or("Missing CSV column Profile")?;
    let i_kind = col("Kind").ok_or("Missing CSV column Kind")?;
    let i_univ = col("Universe").ok_or("Missing CSV column Universe")?;
    let i_addr = col("Address").ok_or("Missing CSV column Address")?;
    let i_x = col("X").ok_or("Missing CSV column X")?;
    let i_y = col("Y").ok_or("Missing CSV column Y")?;
    let i_z = col("Z").ok_or("Missing CSV column Z")?;
    let i_rx = col("RotationX");
    let i_ry = col("RotationY");
    let i_rz = col("RotationZ");
    let i_ch = col("Channels").ok_or("Missing CSV column Channels")?;

    let mut profiles: Vec<Value> = Vec::new();
    let mut fixtures = Vec::new();
    for r in rows.iter().skip(1) {
        let get = |idx: usize| -> &str { r.get(idx).map(String::as_str).unwrap_or("") };
        let chs: Vec<String> = get(i_ch)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let kind = get(i_kind);
        let mut p_map = build_profile(get(i_prof), &chs, &[kind], None)?;
        p_map.insert("kind".into(), json!(kind));
        p_map.remove("unverified");
        let p_val = Value::Object(p_map);
        let p_idx = if let Some(pos) = profiles.iter().position(|x| x == &p_val) {
            pos
        } else {
            profiles.push(p_val);
            profiles.len() - 1
        };
        let u: u16 = get(i_univ).trim().parse().map_err(|_| "Invalid CSV Universe")?;
        let a: u16 = get(i_addr).trim().parse().map_err(|_| "Invalid CSV Address")?;
        let px: f32 = get(i_x).trim().parse().map_err(|_| "Invalid CSV X")?;
        let py: f32 = get(i_y).trim().parse().map_err(|_| "Invalid CSV Y")?;
        let pz: f32 = get(i_z).trim().parse().map_err(|_| "Invalid CSV Z")?;
        let rx: f32 = i_rx
            .map(|i| get(i).trim().parse().unwrap_or(0.0))
            .unwrap_or(0.0);
        let ry: f32 = i_ry
            .map(|i| get(i).trim().parse().unwrap_or(0.0))
            .unwrap_or(0.0);
        let rz: f32 = i_rz
            .map(|i| get(i).trim().parse().unwrap_or(0.0))
            .unwrap_or(0.0);
        fixtures.push((
            get(i_name).to_string(),
            p_idx,
            u,
            a,
            Point::new(px, py, pz),
            Point::new(rx, ry, rz),
        ));
    }
    Ok(Imported {
        profiles,
        fixtures,
        ..Default::default()
    })
}

// ---------------------------------------------------------------------------
// P1.4 grandMA2 "Only XML" FixtureType & Patch XML (<MA>)
// ---------------------------------------------------------------------------

fn ma2_dmx24_to_u8(raw: Option<&str>, default: u8) -> u8 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default;
    };
    if let Ok(v) = s.parse::<u32>() {
        ((v >> 16) & 0xFF) as u8
    } else {
        default
    }
}

fn ma2_dmx24_to_u16(raw: Option<&str>, default: u16) -> u16 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default;
    };
    if let Ok(v) = s.parse::<u32>() {
        ((v >> 8) & 0xFFFF) as u16
    } else {
        default
    }
}

fn parse_ma2_fixture_type(ft: &XmlNode, stem: &str) -> Result<Value, String> {
    let ft_name = ft
        .attr("name")
        .or_else(|| ft.attr("short_name"))
        .unwrap_or(stem)
        .trim()
        .to_string();
    let manufacturer = ft.attr("manufacturer").unwrap_or("").trim().to_string();

    // Parse <Wheels>/<Wheel>/<Slot>
    let mut wheels_map: HashMap<usize, Vec<Value>> = HashMap::new();
    let mut wheels_vec: Vec<Value> = Vec::new();
    for (wi, wh) in ft.find_path(&["Wheels", "Wheel"]).into_iter().enumerate() {
        let wname = wh
            .attr("name")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Wheel {}", wi + 1));
        let mut slots = Vec::new();
        for sl in wh.children_named("Slot") {
            let sname = sl.attr("name").unwrap_or("").to_string();
            let rgb = sl.attr("color").and_then(|c| {
                let c = c.trim().trim_start_matches('#');
                if c.len() == 6 {
                    let v = u32::from_str_radix(c, 16).ok()?;
                    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
                } else {
                    None
                }
            });
            let mut s_obj = Map::new();
            s_obj.insert("name".into(), json!(sname));
            if let Some(c) = rgb {
                s_obj.insert("rgb".into(), json!(c));
            }
            if let Some(mf) = sl.attr("media_file_name") {
                if !mf.is_empty() {
                    s_obj.insert("media_name".into(), json!(mf));
                }
            }
            slots.push(Value::Object(s_obj));
        }
        wheels_map.insert(wi, slots.clone());
        wheels_vec.push(json!({ "name": wname, "slots": slots }));
    }

    // Parse <Modules>/<Module>/<ChannelType>
    let mut tracks: BTreeMap<usize, &'static str> = BTreeMap::new();
    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    let mut defs: BTreeMap<usize, u8> = BTreeMap::new();
    let mut channel_functions_out: Vec<Value> = Vec::new();
    let mut shutter_ranges: Vec<Value> = Vec::new();
    let mut gobo_slots: Vec<Value> = Vec::new();
    let mut wheel_colors: Vec<Value> = Vec::new();
    let mut prism_on: Vec<Value> = Vec::new();
    let mut frost_lo: Option<u8> = None;
    let mut frost_hi: Option<u8> = None;
    let mut lamp_on: Option<u8> = None;
    let mut lamp_off: Option<u8> = None;
    let mut reset_val: Option<u8> = None;
    let mut pan_funcs: Vec<Value> = Vec::new();
    let mut tilt_funcs: Vec<Value> = Vec::new();

    for ct in ft.find_all("ChannelType") {
        // Skip virtual channels without coarse offset
        let Some(coarse_str) = ct.attr("coarse").filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let Ok(coarse) = coarse_str.trim().parse::<usize>() else {
            continue;
        };
        if !(1..=512).contains(&coarse) {
            continue;
        }
        let fine = ct
            .attr("fine")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .filter(|&f| (1..=512).contains(&f));
        let raw_attr = ct
            .attr("attribute")
            .or_else(|| ct.attr("name"))
            .unwrap_or("");
        let mut ch_attr = attr(raw_attr);
        if ch_attr == "unused" && raw_attr.eq_ignore_ascii_case("dim") {
            ch_attr = "dimmer";
        }
        if ch_attr == "unused" {
            if let Some(n) = ct.attr("name") {
                ch_attr = attr(n);
            }
        }
        if ch_attr == "unused" {
            let hay = format!("{} {}", raw_attr, ct.attr("name").unwrap_or("")).to_ascii_lowercase();
            if hay.contains("reset") {
                ch_attr = "reset";
            } else if hay.contains("lamp") {
                ch_attr = "lamp";
            }
        }

        let mut offsets_0 = vec![(coarse - 1) as u16];
        tracks.insert(coarse, ch_attr);
        names.insert(coarse, raw_attr.to_string());
        if let Some(f) = fine {
            offsets_0.push((f - 1) as u16);
            let fine_attr = if is_fine_capable(ch_attr) {
                match ch_attr {
                    "pan" => "panFine",
                    "tilt" => "tiltFine",
                    "dimmer" => "dimmerFine",
                    "red" => "redFine",
                    "green" => "greenFine",
                    "blue" => "blueFine",
                    "cyan" => "cyanFine",
                    "magenta" => "magentaFine",
                    "yellow" => "yellowFine",
                    "zoom" => "zoomFine",
                    "focus" => "focusFine",
                    "goboRotation" => "goboRotationFine",
                    "prismRotation" => "prismRotationFine",
                    _ => "unused",
                }
            } else {
                "unused"
            };
            tracks.insert(f, fine_attr);
            names.insert(f, format!("{raw_attr} Fine"));
        }

        let default_raw = ct.attr("default").and_then(|s| s.trim().parse::<u32>().ok());
        if let Some(d) = default_raw {
            if d > 255 {
                let d16 = ((d >> 8) & 0xFFFF) as u16;
                defs.insert(coarse, (d16 >> 8) as u8);
                if let Some(f) = fine {
                    defs.insert(f, (d16 & 0xFF) as u8);
                }
            } else {
                defs.insert(coarse, d as u8);
            }
        } else {
            defs.insert(
                coarse,
                if matches!(ch_attr, "pan" | "tilt") { 128 } else { 0 },
            );
        }

        for cf in ct.children_named("ChannelFunction") {
            let cf_name = cf.attr("name").unwrap_or("").to_string();
            let cf_attr_raw = cf.attr("attribute").unwrap_or(raw_attr);
            let cf_attr = cf_attr_raw.to_ascii_lowercase();
            let dmx_from_8 = ma2_dmx24_to_u8(cf.attr("min_dmx_24"), 0);
            let dmx_to_8 = ma2_dmx24_to_u8(cf.attr("max_dmx_24"), 255).max(dmx_from_8);
            let phys_from = opt_f32(cf.attr("min_phys"));
            let phys_to = opt_f32(cf.attr("max_phys"));

            if matches!(ch_attr, "pan" | "tilt") {
                if let (Some(pf), Some(pt)) = (phys_from, phys_to) {
                    if pf != pt {
                        let (lo_d, hi_d) = if fine.is_some() {
                            (
                                ma2_dmx24_to_u16(cf.attr("min_dmx_24"), 0) as u32,
                                ma2_dmx24_to_u16(cf.attr("max_dmx_24"), 65535) as u32,
                            )
                        } else {
                            (dmx_from_8 as u32, dmx_to_8 as u32)
                        };
                        if ch_attr == "pan" {
                            pan_funcs.push(json!([lo_d, hi_d, pf, pt]));
                        } else {
                            tilt_funcs.push(json!([lo_d, hi_d, pf, pt]));
                        }
                    }
                }
            }

            let mut sets_json = Vec::new();
            for cs in cf.children_named("ChannelSet") {
                let cs_name = cs.attr("name").unwrap_or("").trim().to_string();
                let cs_from = ma2_dmx24_to_u8(cs.attr("min_dmx_24"), dmx_from_8);
                let cs_to = ma2_dmx24_to_u8(cs.attr("max_dmx_24"), dmx_to_8).max(cs_from);
                // grandMA2 uses 0-based slot_index; Lumora uses 1-based wheel_slot_index
                let slot_idx_1 = cs
                    .attr("slot_index")
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .filter(|&v| v >= 0)
                    .map(|v| (v + 1) as u16)
                    .unwrap_or(0);
                sets_json.push(json!({
                    "name": cs_name,
                    "dmx_from": cs_from as u32,
                    "dmx_to": cs_to as u32,
                    "wheel_slot_index": slot_idx_1,
                }));

                let rl = format!("{cs_name} {cf_name} {cf_attr}").to_ascii_lowercase();
                let mid = ((cs_from as u16 + cs_to as u16) / 2) as u8;
                if lamp_on.is_none()
                    && (rl.contains("lamp on") || rl.contains("lampon") || rl.contains("lamp_on"))
                {
                    lamp_on = Some(mid);
                }
                if lamp_off.is_none()
                    && (rl.contains("lamp off") || rl.contains("lampoff") || rl.contains("lamp_off"))
                {
                    lamp_off = Some(mid);
                }
                if reset_val.is_none()
                    && rl.contains("reset")
                    && !["no reset", "noreset", "idle", "none"]
                        .iter()
                        .any(|w| rl.contains(w))
                {
                    reset_val = Some(mid);
                }
                if ch_attr == "strobe" {
                    let ks = if rl.contains("closed") || rl.contains("close") || rl.contains("blackout") {
                        Some("closed")
                    } else if rl.contains("strobe") || rl.contains("pulse") || rl.contains("random") {
                        Some("strobe")
                    } else if rl.contains("open") {
                        Some("open")
                    } else {
                        None
                    };
                    if let Some(k) = ks {
                        shutter_ranges.push(json!({ "from": cs_from, "to": cs_to, "kind": k }));
                    }
                }
                if matches!(ch_attr, "gobo" | "gobo2") {
                    let gid = gdtf_gobo_id(&cs_name);
                    gobo_slots.push(json!({
                        "from": cs_from,
                        "to": cs_to,
                        "gobo": gid,
                        "shake": rl.contains("shake"),
                    }));
                }
                if ch_attr == "colorWheel" && slot_idx_1 >= 1 {
                    if let Some(w_idx) = cf
                        .attr("wheel")
                        .and_then(|s| s.trim().parse::<usize>().ok())
                    {
                        if let Some(slot) = wheels_map.get(&w_idx).and_then(|ws| ws.get(slot_idx_1 as usize - 1)) {
                            if let Some(rgb) = slot.get("rgb") {
                                if !rgb.is_null() {
                                    wheel_colors.push(json!([mid, rgb]));
                                }
                            }
                        }
                    }
                }
                if ch_attr == "prism"
                    && !["open", "off", "none", "stop"]
                        .iter()
                        .any(|w| rl.contains(w))
                    && cs_from > 0
                {
                    prism_on.push(json!([cs_from, cs_to]));
                }
                if ch_attr == "frost"
                    && !matches!(cs_name.to_ascii_lowercase().as_str(), "open" | "off" | "none")
                {
                    frost_lo = Some(frost_lo.map_or(cs_from, |v| v.min(cs_from)));
                    frost_hi = Some(frost_hi.map_or(cs_to, |v| v.max(cs_to)));
                }
            }

            let mut cf_obj = Map::new();
            cf_obj.insert("offsets".into(), json!(offsets_0));
            cf_obj.insert("name".into(), json!(cf_name));
            cf_obj.insert("attribute".into(), json!(cf_attr_raw));
            cf_obj.insert("dmx_from".into(), json!(dmx_from_8 as u32));
            cf_obj.insert("dmx_to".into(), json!(dmx_to_8 as u32));
            if let Some(pf) = phys_from {
                cf_obj.insert("phys_from".into(), json!(pf));
            }
            if let Some(pt) = phys_to {
                cf_obj.insert("phys_to".into(), json!(pt));
            }
            if !sets_json.is_empty() {
                cf_obj.insert("sets".into(), json!(sets_json));
            }
            channel_functions_out.push(Value::Object(cf_obj));
        }
    }

    if tracks.is_empty() {
        return Ok(json!({
            "name": ft_name,
            "kind": "Dimmer",
            "channels": ["unused"],
            "unverified": true,
            "pan": 540.0,
            "tilt": 270.0,
            "warning": format!("No patched coarse channels in grandMA2 FixtureType '{ft_name}'"),
        }));
    }

    let n = *tracks.keys().max().unwrap();
    let channels_list: Vec<String> = (1..=n)
        .map(|i| (*tracks.get(&i).unwrap_or(&"unused")).to_string())
        .collect();
    let labels_list: Vec<String> = (1..=n)
        .map(|i| names.get(&i).cloned().unwrap_or_default())
        .collect();
    let mut defaults_list: Vec<u8> = (1..=n)
        .map(|i| defs.get(&i).copied().unwrap_or(0))
        .collect();

    if let Some(rv) = reset_val {
        for (idx_c, ch_a) in channels_list.iter().enumerate() {
            if matches!(ch_a.as_str(), "lamp" | "reset") {
                defaults_list[idx_c] = safe_lamp_default(defaults_list[idx_c] as i32, rv as i32);
            }
        }
    }

    let mut p = build_profile(&ft_name, &channels_list, &[], Some(&labels_list))?;
    if !manufacturer.is_empty() {
        p.insert("manufacturer".into(), json!(manufacturer));
    }
    p.insert("model_name".into(), json!(ft_name));
    if defaults_list.iter().any(|&d| d != 0) {
        p.insert("defaults".into(), json!(defaults_list));
    }
    if !channel_functions_out.is_empty() {
        p.insert("channel_functions".into(), json!(channel_functions_out));
    }
    if !wheels_vec.is_empty() {
        p.insert("wheels".into(), json!(wheels_vec));
    }
    if !wheel_colors.is_empty() {
        p.insert("wheel".into(), json!(wheel_colors));
    }
    if !shutter_ranges.is_empty() {
        p.insert("shutter".into(), json!(shutter_ranges));
    }
    if !gobo_slots.is_empty() {
        p.insert("gobos".into(), json!(gobo_slots));
    }
    if !prism_on.is_empty() {
        p.insert("prism_on".into(), json!(prism_on));
    }
    if let (Some(lo), Some(hi)) = (frost_lo, frost_hi) {
        if lo <= hi {
            p.insert("frost_range".into(), json!([lo, hi]));
        }
    }
    if let Some(v) = lamp_on {
        p.insert("lamp_on".into(), json!(v));
    }
    if let Some(v) = lamp_off {
        p.insert("lamp_off".into(), json!(v));
    }
    if let Some(v) = reset_val {
        p.insert("reset_val".into(), json!(v));
    }
    if !pan_funcs.is_empty() {
        if let Ok(travel) = axis_travel(&pan_funcs, 1080.0, "pan") {
            p.insert("pan".into(), json!(travel));
        }
    }
    if !tilt_funcs.is_empty() {
        if let Ok(travel) = axis_travel(&tilt_funcs, 720.0, "tilt") {
            p.insert("tilt".into(), json!(travel));
        }
    }

    // <Instances>/<Instance> -> geometries / cells
    let mut cells = Vec::new();
    for (ord, inst) in ft.find_path(&["Instances", "Instance"]).into_iter().enumerate() {
        let px = opt_f32(inst.attr("pos_x")).unwrap_or(0.0);
        let py = opt_f32(inst.attr("pos_y")).unwrap_or(0.0);
        let pz = opt_f32(inst.attr("pos_z")).unwrap_or(0.0);
        // Z-up -> Y-up
        cells.push(json!({
            "name": inst.attr("name").unwrap_or("Cell"),
            "order": ord as u16,
            "local_pos": { "x": px, "y": pz, "z": -py },
            "local_dir": { "x": 0.0, "y": -1.0, "z": 0.0 },
            "radius": 0.05,
            "dmx_break": 1,
        }));
    }
    if cells.len() > 1 {
        p.insert("cells".into(), json!(cells));
    }

    Ok(Value::Object(p))
}

fn parse_ma2_patch_addr(raw: &str) -> Result<(u16, u16), String> {
    let s = raw.trim();
    if let Some((u_s, a_s)) = s.split_once('.') {
        let u: u16 = u_s.trim().parse().map_err(|_| format!("Invalid MA2 address {s}"))?;
        let a: u16 = a_s.trim().parse().map_err(|_| format!("Invalid MA2 address {s}"))?;
        if (1..=63999).contains(&u) && (1..=512).contains(&a) {
            return Ok((u, a));
        }
    } else if let Ok(abs) = s.parse::<u32>() {
        if abs >= 1 {
            let u = ((abs - 1) / 512 + 1) as u16;
            let a = ((abs - 1) % 512 + 1) as u16;
            if (1..=63999).contains(&u) {
                return Ok((u, a));
            }
        }
    }
    Err(format!("Invalid MA2 address {s}"))
}

pub fn parse_ma2_xml(data: &[u8], stem: &str) -> Result<Imported, String> {
    let root = xml_io::parse_bytes(data)?;
    if root.tag != "MA" {
        return Err("Expected <MA> root element in grandMA2 XML.".to_string());
    }

    let mut profiles: Vec<Value> = Vec::new();
    let mut ft_by_name: HashMap<String, usize> = HashMap::new();
    for (idx, ft) in root.find_all("FixtureType").into_iter().enumerate() {
        let p = parse_ma2_fixture_type(ft, stem)?;
        let pname = p["name"].as_str().unwrap_or(stem).to_string();
        ft_by_name.insert(pname.to_ascii_lowercase(), idx);
        if let Some(sn) = ft.attr("short_name") {
            ft_by_name.insert(sn.trim().to_ascii_lowercase(), idx);
        }
        profiles.push(p);
    }

    let mut fixtures = Vec::new();
    let mut fixture_ids = Vec::new();
    let mut mvr_layers = Vec::new();
    let mut warnings = Vec::new();

    for layer in root.find_path(&["Layers", "Layer"]) {
        let layer_name = layer.attr("name").unwrap_or("").to_string();
        for fx in layer.children_named("Fixture") {
            let fname = fx.attr("name").unwrap_or("Fixture").trim().to_string();
            let fid = fx
                .attr("fix_id")
                .or_else(|| fx.attr("fixture_id"))
                .or_else(|| fx.child_text("FixtureID"))
                .unwrap_or("")
                .trim()
                .to_string();
            let ft_ref = fx
                .attr("fixture_type")
                .or_else(|| fx.attr("type"))
                .or_else(|| fx.child("FixtureType").and_then(|n| n.attr("name")))
                .unwrap_or("")
                .trim();

            let p_idx = if let Some(&i) = ft_by_name.get(&ft_ref.to_ascii_lowercase()) {
                i
            } else {
                let fallback = json!({
                    "name": if ft_ref.is_empty() { "Missing MA2 FixtureType".to_string() } else { format!("Missing MA2 FixtureType: {ft_ref}") },
                    "kind": "Dimmer",
                    "channels": ["unused"],
                    "unverified": true,
                    "pan": 540.0,
                    "tilt": 270.0,
                });
                warnings.push(format!("Missing FixtureType '{ft_ref}' for '{fname}'"));
                let pos = profiles
                    .iter()
                    .position(|x| x == &fallback)
                    .unwrap_or_else(|| {
                        profiles.push(fallback);
                        profiles.len() - 1
                    });
                pos
            };

            let addr_raw = fx
                .attr("patch")
                .or_else(|| fx.child("Patch").and_then(|p| p.attr("address")))
                .or_else(|| fx.child_text("Patch"))
                .unwrap_or("1.1");
            let (universe, address) = parse_ma2_patch_addr(addr_raw)?;

            let pos_node = fx
                .child("AbsolutePosition")
                .or_else(|| fx.child("Position"));
            let (pos, rot) = if let Some(pn) = pos_node {
                let x = opt_f32(pn.attr("x")).unwrap_or(0.0);
                let y = opt_f32(pn.attr("y")).unwrap_or(0.0);
                let z = opt_f32(pn.attr("z")).unwrap_or(0.0);
                let rx = opt_f32(pn.attr("rot_x")).unwrap_or(0.0);
                let ry = opt_f32(pn.attr("rot_y")).unwrap_or(0.0);
                let rz = opt_f32(pn.attr("rot_z")).unwrap_or(0.0);
                // Z-up -> Y-up
                (Point::new(x, z, -y), Point::new(rx, rz, -ry))
            } else {
                (Point::default(), Point::default())
            };

            fixtures.push((fname, p_idx, universe, address, pos, rot));
            fixture_ids.push(fid);
            mvr_layers.push(layer_name.clone());
        }
    }

    Ok(Imported {
        profiles,
        fixtures,
        fixture_ids,
        mvr_layers,
        warnings,
        ..Default::default()
    })
}
