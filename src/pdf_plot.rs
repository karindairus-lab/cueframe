//! A3 landscape, in PDF points. As in Layout View, upstage (-Z) is at the top.
use crate::{
    files::{self, ConsolePatch, PatchRow},
    model::{direction, mechanical_angles, v, Object, Show, V},
};
use std::fmt::Write;

const INK: &str = "0.07 0.16 0.20";
const MUTED: &str = "0.27 0.36 0.40";
const TEAL: &str = "0.00 0.42 0.46";
const RUST: &str = "0.68 0.22 0.05";
const WHITE: &str = "1 1 1";

fn ascii(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let c = match ch {
            ' '..='~' => ch,
            '–' | '—' | '−' => '-',
            '×' => 'x',
            '·' => '/',
            '±' => { out.push_str("+/-"); continue; }
            '’' | '‘' => '\'',
            '“' | '”' => '"',
            '\u{300}'..='\u{36f}' => continue,
            c if c.is_whitespace() || c.is_control() => ' ',
            c => {
                let lower = c.to_lowercase().next().unwrap();
                let plain = match lower {
                    'à'|'á'|'ả'|'ã'|'ạ'|'ă'|'ằ'|'ắ'|'ẳ'|'ẵ'|'ặ'|'â'|'ầ'|'ấ'|'ẩ'|'ẫ'|'ậ'|'ä' => 'a',
                    'đ' => 'd',
                    'è'|'é'|'ẻ'|'ẽ'|'ẹ'|'ê'|'ề'|'ế'|'ể'|'ễ'|'ệ'|'ë' => 'e',
                    'ì'|'í'|'ỉ'|'ĩ'|'ị'|'ï' => 'i',
                    'ò'|'ó'|'ỏ'|'õ'|'ọ'|'ô'|'ồ'|'ố'|'ổ'|'ỗ'|'ộ'|'ơ'|'ờ'|'ớ'|'ở'|'ỡ'|'ợ'|'ö' => 'o',
                    'ù'|'ú'|'ủ'|'ũ'|'ụ'|'ư'|'ừ'|'ứ'|'ử'|'ữ'|'ự'|'ü' => 'u',
                    'ỳ'|'ý'|'ỷ'|'ỹ'|'ỵ' => 'y',
                    'ñ' => 'n',
                    _ => '?',
                };
                if c.is_uppercase() { plain.to_ascii_uppercase() } else { plain }
            }
        };
        out.push(c);
    }
    files::public_label(&out)
}

fn text(page: &mut String, x: f32, y: f32, size: f32, bold: bool, color: &str, label: &str) {
    let font = if bold { "F2" } else { "F1" };
    let safe = label.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
    writeln!(page, "{color} rg BT /{font} {size:.2} Tf {x:.2} {y:.2} Td ({safe}) Tj ET").unwrap();
}

// Conservative Helvetica widths for column wrapping and two-line plot labels.
fn width(s: &str, size: f32) -> f32 {
    s.bytes().map(|c| match c {
        b' ' | b'.' | b',' | b':' | b'i' | b'l' | b'!' | b'\'' | b'|' => 0.29,
        b'I' | b'j' | b't' | b'f' | b'r' | b'(' | b')' | b'/' | b'-' => 0.40,
        b'M' | b'W' | b'm' | b'w' | b'%' | b'@' => 0.99,
        b'A'..=b'Z' | b'&' => 0.79,
        b'0'..=b'9' | b'#' => 0.56,
        _ => 0.62,
    }).sum::<f32>() * size
}

fn fit(s: &str, size: f32, max: f32) -> String {
    if width(s, size) <= max { return s.to_owned(); }
    let mut short = &s[..s.len().min((max / (size * 0.28)) as usize)];
    while !short.is_empty() && width(short, size) + size > max { short = &short[..short.len() - 1]; }
    format!("{short}...")
}

fn header(show: &Show, patch: &ConsolePatch<'_>, title: &str) -> String {
    let mut p = format!("{INK} rg 32 758 1127 56 re f\n1 .65 .12 rg 32 758 5 56 re f\n");
    text(&mut p, 51., 795., 9., true, "1 .76 .31", &format!("LUMORA    /    {title}"));
    text(&mut p, 50., 772., 18., true, WHITE, &fit(&ascii(&show.name), 18., 548.));
    let stage = &show.stage;
    for (x, key, value) in [
        (617., "STAGE   W x D x H", format!("{:.2} x {:.2} x {:.2} m", stage.width, stage.depth, stage.height)),
        (835., "RIG HEIGHT", format!("{:.2} m", stage.rig)),
        (949., "FIXTURES", patch.rows.len().to_string()),
        (1051., "UNIVERSES", patch.used_universes.len().to_string()),
    ] {
        text(&mut p, x, 795., 8., true, ".69 .81 .84", key);
        text(&mut p, x, 774., 13., true, WHITE, &value);
    }
    p
}

const FAMILIES: [&str; 8] = ["Beam", "Spot", "Wash", "Profile", "Bar / Pixel", "Laser", "Pyro / Hazard", "PAR / Generic"];

fn family(show: &Show, row: &PatchRow<'_>) -> usize {
    let f = row.fixture;
    let Some(p) = show.profiles.get(f.profile) else { return 7; };
    let desc = format!("{} {} {}", p.kind, p.name, f.name).to_ascii_lowercase();
    if desc.contains("laser") || p.channels.iter().any(|c| c == "laserMode") { 5 }
    else if crate::model::hazard_text(&desc) || p.channels.iter().any(|c| c == "arm") || (!p.unverified && show.is_pyro(f)) { 6 }
    else if desc.contains("pixel") || desc.contains("bar") || desc.contains("batten") { 4 }
    else if desc.contains("profile") || desc.contains("ellipsoidal") { 3 }
    else if desc.contains("beam") || desc.contains("sharpy") { 0 }
    else if desc.contains("wash") { 2 }
    else if desc.contains("spot") || desc.contains("moving head") { 1 }
    else { 7 }
}

fn symbol(p: &mut String, kind: usize, x: f32, y: f32, scale: f32) {
    let (color, path) = match kind {
        0 => (INK, "0 5 m -4 -4 l 4 -4 l h B 0 2 m 0 -4 l S"),
        1 => ("0.10 0.32 0.63", "-4 -4 8 8 re B -3 -3 m 3 3 l -3 3 m 3 -3 l S"),
        2 => (TEAL, "4 0 m 4 5.5 -4 5.5 -4 0 c -4 -5.5 4 -5.5 4 0 c B -3 0 m 3 0 l 0 -3 m 0 3 l S"),
        3 => (INK, "-3 -4 6 8 re B -5 -2 m -3 -2 l 3 -2 m 5 -2 l -3 2 m 3 2 l S"),
        4 => (TEAL, "-6 -2.5 12 5 re B -2 -2.5 m -2 2.5 l 2 -2.5 m 2 2.5 l S"),
        5 => ("0.10 0.43 0.22", "0 5 m 5 0 l 0 -5 l -5 0 l h B -2 0 m 2 0 l S"),
        6 => (RUST, "0 5 m -5 -4 l 5 -4 l h B 0 2 m 0 -1 l 0 -2 m 0 -3 l S"),
        _ => (MUTED, "4 0 m 4 5.5 -4 5.5 -4 0 c -4 -5.5 4 -5.5 4 0 c B"),
    };
    writeln!(p, "q {scale} 0 0 {scale} {x:.2} {y:.2} cm 1.2 w 1 j {color} RG 1 1 1 rg {path} Q").unwrap();
}

fn footprint(o: &Object) -> Vec<V> {
    if matches!(o.kind.as_str(), "Truss ring" | "Round stage") {
        return (0..48).map(|i| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / 48.).sin_cos();
            o.pos + v(o.size.x * c, 0., o.size.z * s).rotate(o.rot) * 0.5
        }).collect();
    }
    // The silhouette of a rotated box is the sum of its three projected edges.
    let mut edges = [v(o.size.x, 0., 0.), v(0., o.size.y, 0.), v(0., 0., o.size.z)].map(|a| {
        let a = a.rotate(o.rot);
        if a.z < 0. || (a.z == 0. && a.x < 0.) { a * -1. } else { a }
    });
    edges.sort_by(|a, b| a.z.atan2(a.x).total_cmp(&b.z.atan2(b.x)));
    let mut at = o.pos - (edges[0] + edges[1] + edges[2]) * 0.5;
    let mut points = Vec::with_capacity(6);
    for sign in [1., -1.] {
        for edge in edges { points.push(at); at = at + edge * sign; }
    }
    points
}

fn legend(p: &mut String, step: f32) {
    writeln!(p, ".95 .97 .97 rg 965 57 194 683 re f").unwrap();
    text(p, 983., 714., 14., true, INK, "LEGEND");
    for (i, label) in FAMILIES.iter().enumerate() {
        let y = 686. - 29. * i as f32;
        symbol(p, i, 993., y, 1.3);
        text(p, 1014., y - 3.5, 10., false, INK, label);
    }
    for (i, (color, label)) in [(MUTED, "Truss / support"), (TEAL, "LED screen"), (".76 .81 .82", "Scenery"), (RUST, "Stage bounds")].iter().enumerate() {
        let y = 446. - 24. * i as f32;
        writeln!(p, "{color} rg 984 {y} 18 3 re f").unwrap();
        text(p, 1014., y - 2., 10., false, INK, label);
    }
    text(p, 983., 333., 9., true, TEAL, "READING THE PLOT");
    for (i, label) in ["FixID above U.Addr", "# = internal fixture ID", "Arrow = home heading", "X right  /  Z downstage", "Y = hanging height", "Origin = stage centre"].iter().enumerate() {
        text(p, 983., 310. - 17. * i as f32, 9.5, false, INK, label);
    }
    text(p, 983., 185., 9., true, TEAL, "COORDINATES");
    text(p, 983., 161., 12., true, INK, &format!("Grid   {step} m"));
    text(p, 983., 141., 9., false, MUTED, "All distances in metres");
    text(p, 983., 96., 9., true, TEAL, "PATCH TABLE");
    text(p, 983., 77., 9., false, INK, "Addresses and flags from p. 2");
}

fn plot(show: &Show, patch: &ConsolePatch<'_>) -> String {
    let mut p = header(show, patch, "LIGHTING PLOT");
    let g = &show.stage;
    let (hw, hd) = (g.width * 0.5, g.depth * 0.5);
    let mut shapes: Vec<_> = g.objects.iter().map(|o| {
        let kind = o.kind.to_ascii_lowercase();
        let layer = if kind.contains("led") || kind.contains("screen") { 2 }
            else if kind.contains("truss") || matches!(kind.as_str(), "tower" | "corner" | "hoist") { 1 }
            else { 0 };
        (layer, o, footprint(o))
    }).collect();
    shapes.sort_by_key(|(layer, ..)| *layer);
    let (mut x0, mut x1, mut z0, mut z1) = (-hw, hw, -hd, hd);
    for q in shapes.iter().flat_map(|(_, _, pts)| pts).chain(show.fixtures.iter().map(|f| &f.pos)) {
        x0 = x0.min(q.x); x1 = x1.max(q.x);
        z0 = z0.min(q.z); z1 = z1.max(q.z);
    }
    let scale = (824. / (x1 - x0)).min(598. / (z1 - z0));
    let x = |a: f32| 499. + (a - (x1 + x0) * 0.5) * scale;
    let y = |a: f32| 394. - (a - (z1 + z0) * 0.5) * scale;
    let mut step = 1.;
    while step * scale < 33. && step < 1e35 {
        step *= 2.;
        if step * scale < 33. { step *= 2.5; }
        if step * scale < 33. { step *= 2.; }
    }
    let (left, right, bottom, top) = (x(x0) - 17., x(x1) + 17., y(z1) - 17., y(z0) + 17.);
    text(&mut p, 32., 730., 9., true, MUTED, "PLAN    /    TOP VIEW");
    text(&mut p, 825., 730., 9., true, MUTED, "UPSTAGE   (-Z)");
    writeln!(p, "q .75 .82 .84 RG .45 w {left:.2} {bottom:.2} {:.2} {:.2} re S", right-left, top-bottom).unwrap();
    for (lo, hi, horizontal) in [(x0, x1, false), (z0, z1, true)] {
        for i in (lo / step).ceil() as i32..=(hi / step).floor() as i32 {
            let val = i as f32 * step;
            let shade = if i == 0 { ".55 .66 .69 RG .75 w" } else { ".83 .87 .88 RG .35 w" };
            if horizontal {
                let b = y(val);
                writeln!(p, "{shade} {left:.2} {b:.2} m {right:.2} {b:.2} l S").unwrap();
                text(&mut p, left - 28., b - 2., 7., false, MUTED, &format!("Z{val}"));
            } else {
                let a = x(val);
                writeln!(p, "{shade} {a:.2} {bottom:.2} m {a:.2} {top:.2} l S").unwrap();
                text(&mut p, a - 5., bottom - 13., 7., false, MUTED, &format!("X{val}"));
            }
        }
    }
    for (layer, o, pts) in &shapes {
        let style = match *layer {
            2 => "0 .42 .46 RG .35 .78 .79 rg 1.25 w",
            1 => ".27 .36 .40 RG .71 .78 .79 rg .75 w",
            _ => ".69 .76 .78 RG .93 .95 .96 rg .55 w",
        };
        write!(p, "{style} ").unwrap();
        for (i, q) in pts.iter().enumerate() {
            write!(p, "{:.2} {:.2} {} ", x(q.x), y(q.z), if i == 0 { "m" } else { "l" }).unwrap();
        }
        let ring = o.kind == "Truss ring";
        if ring { p.push_str("h 2 w S\n"); } else { p.push_str("h B\n"); }
    }
    writeln!(p, "{RUST} RG 1.25 w {:.2} {:.2} {:.2} {:.2} re S Q", x(-hw), y(hd), g.width * scale, g.depth * scale).unwrap();
    legend(&mut p, step);

    let dense = patch.rows.len() > 100;
    let (unit, size, stretch, padding) = if dense { (0.5, 4.8, 0.72, 0.65) } else { (1.05, 7.5, 1., 2.) };
    let marks: Vec<_> = patch.rows.iter().map(|r| (r, x(r.fixture.pos.x), y(r.fixture.pos.z))).collect();
    // Index occupied intervals by half-point rows to keep dense rigs legible.
    let mut occupied = vec![Vec::new(); 1484];
    let mut reserve = |l: f32, d: f32, w: f32, h: f32, symbol: bool| {
        if l < 42. || l+w > 949. || d < 62. || d+h > 722. { return false; }
        let band = &mut occupied[(2.*d).floor() as usize..(2.*(d+h)).ceil() as usize];
        if !symbol && band.iter().flatten().any(|&(lo, hi)| l < hi && l+w > lo) { return false; }
        for line in band { line.push((l, l+w)); }
        true
    };
    for &(_, a, b) in &marks {
        let r = 6. * unit;
        reserve(a-r, b-r, 2.*r, 2.*r, true);
    }
    let mut labels = String::new();
    for &(row, a, b) in &marks {
        let id = fit(&ascii(&row.fid), size, 64.);
        let addr = row.dmx_str.split('-').next().unwrap();
        let w = width(&id, size).max(width(addr, size)) * stretch + padding;
        let h = 2. * size + 0.25;
        let gap = 9.5 * unit;
        let mut origin = (a - w * 0.5, b + gap);
        // Prefer the nearest vertical label, then expand in rings around the fixture.
        'locate: for ring in 0..18 {
            for sx in 0..=ring {
                let dy = gap + h * 0.5 + (ring-sx) as f32 * (h + 0.55) * 0.6;
                for sign in [-1., 1.] {
                    let l = a + sign * sx as f32 * w * 0.52 - w * 0.5;
                    for d in [b+dy-h*0.5, b-dy-h*0.5] {
                        if reserve(l, d, w, h, false) { origin = (l, d); break 'locate; }
                    }
                    if sx == 0 { break; }
                    if sx == ring {
                        let l = a + sign * (gap + w * 0.5 + (sx-1) as f32 * w * 0.55) - w * 0.5;
                        let d = b - h * 0.5;
                        if reserve(l, d, w, h, false) { origin = (l, d); break 'locate; }
                    }
                }
            }
        }
        let (l, d) = origin;
        let cx = l + w * 0.5;
        writeln!(p, ".41 .52 .56 RG .35 w {a:.2} {b:.2} m {cx:.2} {:.2} l S", d + h * 0.5).unwrap();
        writeln!(labels, "1 1 1 rg {l:.2} {d:.2} {w:.2} {h:.2} re f").unwrap();
        writeln!(labels, "q {stretch} 0 0 1 {cx:.2} {d:.2} cm").unwrap();
        text(&mut labels, -width(&id, size)*0.5, 1.15*size, size, true, INK, &id);
        text(&mut labels, -width(addr, size)*0.5, 0.6, size, false, if row.fixture.is_unpatched() { RUST } else { MUTED }, addr);
        labels.push_str("Q\n");
    }
    for (_, o, pts) in &shapes {
        let (lo, hi) = pts.iter().map(|q| x(q.x)).fold((right, left), |(lo, hi), a| (lo.min(a), hi.max(a)));
        if hi-lo < 58. || matches!(o.kind.as_str(), "Roof" | "Floor" | "Floor plan") { continue; }
        let name = fit(&ascii(&o.name), 6.5, (hi-lo).min(138.));
        let w = width(&name, 6.5);
        'place: for offset in [5., -10., -2.5, 14., -19.] {
            let d = y(o.pos.z) + offset;
            for l in [x(o.pos.x) - w * 0.5, lo + 2., hi - w - 2.] {
                if reserve(l, d-1., w, 8., false) {
                    text(&mut p, l, d, 6.5, false, MUTED, &name);
                    break 'place;
                }
            }
        }
    }
    p.push_str(&labels);
    for (row, a, b) in marks {
        let f = row.fixture;
        let mut dir = direction(f, f.home);
        if dir.x.hypot(dir.z) < 0.001 {
            let (s, c) = mechanical_angles(f, f.home).0.to_radians().sin_cos();
            dir = v(s, 0., c).rotate(f.rot);
        }
        let (s, c) = (-dir.z).atan2(dir.x).sin_cos();
        let (u, v) = (c * unit, s * unit);
        writeln!(p, "q {u:.4} {v:.4} {:.4} {u:.4} {a:.2} {b:.2} cm {INK} rg 10 0 m 5 2.1 l 5 -2.1 l h f Q", -v).unwrap();
        symbol(&mut p, family(show, row), a, b, unit);
    }
    p
}

const COLUMNS: [(f32, &str); 7] = [
    (39., "FixID"), (115., "Name"), (291., "U.Addr..End"),
    (401., "Profile / Mode / Break"), (677., "Footprint"),
    (750., "Hanging Pos X/Y/Z (m)"), (928., "Flags"),
];

fn table_header(show: &Show, patch: &ConsolePatch<'_>) -> String {
    let mut p = header(show, patch, "PATCH TABLE");
    writeln!(p, "{TEAL} rg 32 718 1127 24 re f").unwrap();
    for (x, label) in COLUMNS { text(&mut p, x, 726., 9.5, true, WHITE, label); }
    p
}

fn wrap(mut s: &str, max: f32) -> Vec<&str> {
    let mut lines = Vec::new();
    while !s.is_empty() {
        let mut n = s.len().min((max / 2.5) as usize);
        while n > 1 && width(&s[..n], 9.5) > max { n -= 1; }
        if n < s.len() {
            if let Some(i) = s[..n].rfind(' ').filter(|&i| i > 0) { n = i; }
        }
        lines.push(&s[..n]);
        s = s[n..].trim_start();
    }
    lines
}

fn patch_pages(pages: &mut Vec<String>, show: &Show, patch: &ConsolePatch<'_>) {
    let mut p = table_header(show, patch);
    let mut y = 718.;
    for (i, row) in patch.rows.iter().enumerate() {
        let values = [
            ascii(&row.fid), ascii(&row.fixture.name), row.dmx_str.replace('-', ".."),
            ascii(&row.prof_str), row.span.to_string(), row.pos_str.clone(), row.flag_str.replace(',', "  "),
        ];
        let lines: Vec<_> = values.iter().enumerate().map(|(j, val)| {
            let right = COLUMNS.get(j + 1).map_or(1159., |col| col.0);
            wrap(val, right - COLUMNS[j].0 - 10.)
        }).collect();
        let count = lines.iter().map(Vec::len).max().unwrap();
        for line in 0..count {
            let height = if line == 0 { 19. } else { 13. };
            if y - height < 54. || (line == 0 && y - 19. - (count - 1) as f32 * 13. < 54. && y < 718.) {
                pages.push(p);
                p = table_header(show, patch);
                y = 718.;
            }
            y -= height;
            if i % 2 == 0 { writeln!(p, ".94 .96 .97 rg 32 {y} 1127 {height} re f").unwrap(); }
            for (j, column) in lines.iter().enumerate() {
                if let Some(value) = column.get(line) {
                    let color = match j {
                        6 if row.flag_str != "-" => RUST,
                        2 if row.fixture.is_unpatched() => RUST,
                        2 => TEAL,
                        _ => INK,
                    };
                    text(&mut p, COLUMNS[j].0, y + (height - 7.) / 2., 9.5, j == 0 || j == 6, color, value);
                }
            }
        }
    }
    let warning_header = |p: &mut String, y: f32| {
        writeln!(p, ".99 .94 .87 rg 32 {} 1127 26 re f", y - 26.).unwrap();
        text(p, 40., y - 17., 10., true, RUST, "WARNINGS & CONFLICTS");
        text(p, 719., y - 17., 9., true, INK, &format!(
            "UNVERIFIED   {}          PYRO   {}          UNPATCHED   {}",
            patch.unverified_count, patch.pyro_count, patch.unpatched_count
        ));
    };
    if y < 113. {
        pages.push(p);
        p = header(show, patch, "PATCH TABLE");
        y = 758.;
    }
    warning_header(&mut p, y - 14.);
    y -= 57.;
    if patch.warnings.is_empty() {
        text(&mut p, 40., y, 9.5, false, MUTED, "No overlaps, overflows, mode mismatches or startup safety issues detected.");
    }
    for warning in &patch.warnings {
        for part in wrap(&ascii(warning), 1110.) {
            if y < 54. {
                pages.push(p);
                p = header(show, patch, "PATCH TABLE");
                warning_header(&mut p, 744.);
                y = 701.;
            }
            text(&mut p, 40., y, 9.5, false, INK, part);
            y -= 15.;
        }
        y -= 3.;
    }
    pages.push(p);
}

pub fn export_pdf(show: &Show) -> Vec<u8> {
    let patch = files::console_patch(show);
    let mut pages = vec![plot(show, &patch)];
    patch_pages(&mut pages, show, &patch);
    let count = pages.len();
    let kids = (0..count).map(|i| format!("{} 0 R", 5 + 2*i)).collect::<Vec<_>>().join(" ");
    let mut doc = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    let mut object = |body: &str| {
        offsets.push(doc.len());
        writeln!(doc, "{} 0 obj\n{body}\nendobj", offsets.len()).unwrap();
    };
    object("<< /Type /Catalog /Pages 2 0 R >>");
    object(&format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>"));
    for font in ["Helvetica", "Helvetica-Bold"] {
        object(&format!("<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"));
    }
    for (i, mut page) in pages.into_iter().enumerate() {
        page.push_str(".69 .77 .79 RG .6 w 32 43 m 1159 43 l S\n");
        text(&mut page, 32., 26., 8., true, MUTED, "LUMORA    /    LIGHTING PLOT     +     PATCH TABLE");
        text(&mut page, 1065., 26., 8., true, MUTED, &format!("A3     /     {} of {count}", i + 1));
        let contents = 6 + 2*i;
        object(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1191 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {contents} 0 R >>"));
        object(&format!("<< /Length {} >>\nstream\n{page}endstream", page.len()));
    }
    let xref = doc.len();
    let size = offsets.len() + 1;
    writeln!(doc, "xref\n0 {size}\n0000000000 65535 f ").unwrap();
    for pos in offsets { writeln!(doc, "{pos:010} 00000 n ").unwrap(); }
    writeln!(doc, "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF").unwrap();
    doc.into_bytes()
}
