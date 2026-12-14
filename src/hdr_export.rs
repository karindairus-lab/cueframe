//! Scene-linear RGB files from top-down, interleaved RGBA. Alpha is deliberately omitted.

fn validate(w: usize, h: usize, rgba: &[f32]) -> Result<(), String> {
    if w == 0 || h == 0 || w > i32::MAX as usize / 6 || h > i32::MAX as usize
        || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
    {
        return Err("Invalid HDR frame dimensions or pixel count.".into());
    }
    Ok(())
}

fn light(x: f32) -> f32 {
    // max maps NaNs to black. Saturate infinities at the largest finite RGBA16F value.
    x.max(0.).min(65504.)
}

pub(crate) fn f32_to_f16(x: f32) -> u16 {
    let x = light(x);
    if x < 1. / 16384. {
        return (x * 16_777_216.).round_ties_even() as u16;
    }
    let bits = x.to_bits() - (112 << 23);
    // Discard 13 fraction bits, rounding ties to the nearest even significand.
    ((bits + 0xfff + ((bits >> 13) & 1)) >> 13) as u16
}

#[cfg(test)]
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    if bits & 0x8000 != 0 { return 0.; }
    match bits >> 10 {
        0 => f32::from(bits) / 16_777_216.,
        31 => if bits == 0x7c00 { 65504. } else { 0. },
        _ => f32::from_bits((u32::from(bits) << 13) + (112 << 23)),
    }
}

pub fn encode_exr(w: usize, h: usize, rgba: &[f32]) -> Result<Vec<u8>, String> {
    validate(w, h, rgba)?;
    let row_bytes = w * 6;
    let mut out = Vec::with_capacity(320 + h * (16 + row_bytes));
    out.extend([0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0]);

    let mut attr = |name: &str, kind: &str, value: &[u8]| {
        for s in [name, kind] {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        }
        out.extend((value.len() as u32).to_le_bytes());
        out.extend_from_slice(value);
    };
    let mut channels = Vec::new();
    for c in b"BGR" {
        channels.extend([*c, 0]);
        for field in [1i32, 0, 1, 1] { // HALF, pLinear + reserved, x/y sampling
            channels.extend(field.to_le_bytes());
        }
    }
    channels.push(0);
    attr("channels", "chlist", &channels);
    attr("compression", "compression", &[0]);
    let window = [0, 0, (w - 1) as i32, (h - 1) as i32].map(i32::to_le_bytes);
    attr("dataWindow", "box2i", window.as_flattened());
    attr("displayWindow", "box2i", window.as_flattened());
    attr("lineOrder", "lineOrder", &[0]);
    attr("pixelAspectRatio", "float", &1f32.to_le_bytes());
    attr("screenWindowCenter", "v2f", &[0; 8]);
    attr("screenWindowWidth", "float", &1f32.to_le_bytes());
    out.push(0);

    let first = out.len() + 8 * h;
    for y in 0..h {
        out.extend(((first + y * (8 + row_bytes)) as u64).to_le_bytes());
    }
    for (y, row) in rgba.chunks_exact(w * 4).enumerate() {
        out.extend((y as i32).to_le_bytes());
        out.extend((row_bytes as i32).to_le_bytes());
        for c in [2, 1, 0] {
            for pixel in row.chunks_exact(4) {
                out.extend(f32_to_f16(pixel[c]).to_le_bytes());
            }
        }
    }
    Ok(out)
}

fn rgbe(pixel: &[f32]) -> [u8; 4] {
    let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(light);
    let peak = r.max(g).max(b);
    if peak < 1e-32 { return [0; 4]; }
    let exponent = (peak.to_bits() >> 23) as i32 - 126;
    let scale = f32::from_bits(((127 + 8 - exponent) as u32) << 23);
    [(r * scale) as u8, (g * scale) as u8, (b * scale) as u8, (exponent + 128) as u8]
}

fn encode_plane(out: &mut Vec<u8>, row: &[[u8; 4]], c: usize) {
    let mut pos = 0;
    let mut raw = 0;
    let literals = |out: &mut Vec<u8>, start, end| {
        for chunk in row[start..end].chunks(128) {
            out.push(chunk.len() as u8);
            out.extend(chunk.iter().map(|p| p[c]));
        }
    };
    while pos < row.len() {
        let value = row[pos][c];
        let mut run = 1;
        while run < 127 && pos + run < row.len() && row[pos + run][c] == value {
            run += 1;
        }
        if run >= 4 {
            literals(out, raw, pos);
            out.push(128 + run as u8);
            out.push(value);
            pos += run;
            raw = pos;
        } else {
            pos += run;
        }
    }
    literals(out, raw, pos);
}

pub fn encode_hdr(w: usize, h: usize, rgba: &[f32]) -> Result<Vec<u8>, String> {
    validate(w, h, rgba)?;
    let mut out = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
    out.reserve(w * h * 4);
    let mut row = Vec::with_capacity(w);
    for scan in rgba.chunks_exact(w * 4) {
        row.clear();
        row.extend(scan.chunks_exact(4).map(rgbe));
        if (8..=32767).contains(&w) {
            out.extend([2, 2, (w >> 8) as u8, w as u8]);
            for c in 0..4 { encode_plane(&mut out, &row, c); }
        } else {
            out.extend_from_slice(row.as_flattened());
        }
    }
    Ok(out)
}
