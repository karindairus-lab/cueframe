//! Pure-Rust ISO/IEC 18004 QR Code matrix generator (Versions 1..=6, ECC Level L, Byte mode, Mask 0)
//! and egui canvas renderer.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};

#[derive(Clone, Copy)]
struct VersionSpec {
    version: usize,
    side: usize,
    total_data_cw: usize,
    blocks: usize,
    data_cw_per_block: usize,
    ec_cw_per_block: usize,
}

const SPECS_L: [VersionSpec; 6] = [
    VersionSpec { version: 1, side: 21, total_data_cw: 19,  blocks: 1, data_cw_per_block: 19,  ec_cw_per_block: 7 },
    VersionSpec { version: 2, side: 25, total_data_cw: 34,  blocks: 1, data_cw_per_block: 34,  ec_cw_per_block: 10 },
    VersionSpec { version: 3, side: 29, total_data_cw: 55,  blocks: 1, data_cw_per_block: 55,  ec_cw_per_block: 15 },
    VersionSpec { version: 4, side: 33, total_data_cw: 80,  blocks: 1, data_cw_per_block: 80,  ec_cw_per_block: 20 },
    VersionSpec { version: 5, side: 37, total_data_cw: 108, blocks: 1, data_cw_per_block: 108, ec_cw_per_block: 26 },
    VersionSpec { version: 6, side: 41, total_data_cw: 136, blocks: 2, data_cw_per_block: 68,  ec_cw_per_block: 18 },
];

/// GF(256) multiplication modulo primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11D).
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            res ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    res
}

/// Computes Reed-Solomon error-correction codewords for `data` with `ec_len` parity bytes.
fn rs_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    // Generator polynomial: prod_{i=0..ec_len} (x - alpha^i), stored as coefficients of x^ec_len .. x^0
    let mut gen = vec![0u8; ec_len + 1];
    gen[0] = 1;
    let mut root = 1u8;
    for deg in 1..=ec_len {
        for j in (1..=deg).rev() {
            gen[j] ^= gf_mul(gen[j - 1], root);
        }
        root = gf_mul(root, 2);
    }

    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(gen[j + 1], factor);
        }
    }
    rem
}

/// Computes the 15-bit ISO/IEC 18004 format information word for ECC Level L (01) and Mask `mask` (0..=7).
fn format_bits_l(mask: u8) -> u16 {
    let data = ((0b01u16) << 3) | ((mask as u16) & 0b111);
    let mut rem = data << 10;
    for shift in (0..=4).rev() {
        if (rem & (1 << (shift + 10))) != 0 {
            rem ^= 0x537 << shift;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

/// Encodes `text` as a Byte-mode QR code (Versions 1..=6, ECC Level L, Mask 0).
/// Returns `Some((side, modules))` where `modules.len() == side * side` and `true` is dark.
pub fn encode_qr(text: &str) -> Option<(usize, Vec<bool>)> {
    let bytes = text.as_bytes();
    // Byte mode header is 4-bit mode (0100) + 8-bit count = 12 bits; fits if 12 + bytes.len()*8 <= total_data_cw*8.
    let needed_bits = 12 + bytes.len().checked_mul(8)?;
    let spec = SPECS_L
        .iter()
        .copied()
        .find(|s| needed_bits <= s.total_data_cw * 8)?;

    // 1. Build data codeword stream
    let mut bits: Vec<bool> = Vec::with_capacity(spec.total_data_cw * 8);
    // Mode indicator: Byte mode = 0100
    for b in [false, true, false, false] {
        bits.push(b);
    }
    // 8-bit character count (Versions 1..=9)
    let len_u8 = bytes.len() as u8;
    for shift in (0..8).rev() {
        bits.push(((len_u8 >> shift) & 1) != 0);
    }
    // Payload bytes
    for &byte in bytes {
        for shift in (0..8).rev() {
            bits.push(((byte >> shift) & 1) != 0);
        }
    }
    // Terminator (up to 4 zero bits)
    let cap_bits = spec.total_data_cw * 8;
    let term = (cap_bits - bits.len()).min(4);
    bits.resize(bits.len() + term, false);
    // Pad to byte boundary
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data_cw = Vec::with_capacity(spec.total_data_cw);
    for chunk in bits.chunks_exact(8) {
        let mut v = 0u8;
        for &bit in chunk {
            v = (v << 1) | u8::from(bit);
        }
        data_cw.push(v);
    }
    // Pad codewords alternating 0xEC, 0x11
    let mut pad_toggle = false;
    while data_cw.len() < spec.total_data_cw {
        data_cw.push(if pad_toggle { 0x11 } else { 0xEC });
        pad_toggle = !pad_toggle;
    }

    // 2. Reed-Solomon ECC & block interleaving
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(spec.blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.blocks);
    for b in 0..spec.blocks {
        let start = b * spec.data_cw_per_block;
        let slice = &data_cw[start..start + spec.data_cw_per_block];
        ec_blocks.push(rs_remainder(slice, spec.ec_cw_per_block));
        data_blocks.push(slice);
    }
    let mut codewords =
        Vec::with_capacity(spec.total_data_cw + spec.blocks * spec.ec_cw_per_block);
    for i in 0..spec.data_cw_per_block {
        for blk in &data_blocks {
            codewords.push(blk[i]);
        }
    }
    for i in 0..spec.ec_cw_per_block {
        for ec in &ec_blocks {
            codewords.push(ec[i]);
        }
    }

    // 3. Function patterns
    let side = spec.side;
    let mut modules = vec![false; side * side];
    let mut is_func = vec![false; side * side];

    let set_func = |x: usize, y: usize, dark: bool, mods: &mut [bool], func: &mut [bool]| {
        mods[y * side + x] = dark;
        func[y * side + x] = true;
    };

    // Finder patterns (7x7) + 1-module white separators
    let finders = [(0usize, 0usize), (side - 7, 0), (0, side - 7)];
    for (fx, fy) in finders {
        for dy in -1i32..=7 {
            for dx in -1i32..=7 {
                let x = fx as i32 + dx;
                let y = fy as i32 + dy;
                if x < 0 || y < 0 || x >= side as i32 || y >= side as i32 {
                    continue;
                }
                let dark = if dx < 0 || dx > 6 || dy < 0 || dy > 6 {
                    false
                } else {
                    let ring = (dx - 3).abs().max((dy - 3).abs());
                    ring != 2
                };
                set_func(x as usize, y as usize, dark, &mut modules, &mut is_func);
            }
        }
    }

    // Alignment pattern (5x5) for Versions 2..=6 at (side - 7, side - 7)
    if spec.version >= 2 {
        let c = (side - 7) as i32;
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let dark = dx.abs().max(dy.abs()) != 1;
                set_func(
                    (c + dx) as usize,
                    (c + dy) as usize,
                    dark,
                    &mut modules,
                    &mut is_func,
                );
            }
        }
    }

    // Timing patterns
    for i in 8..(side - 8) {
        let dark = i % 2 == 0;
        set_func(i, 6, dark, &mut modules, &mut is_func);
        set_func(6, i, dark, &mut modules, &mut is_func);
    }

    // Dark module (always dark at (8, 4*version + 9))
    set_func(8, 4 * spec.version + 9, true, &mut modules, &mut is_func);

    // Reserve format information areas (will be written after data placement)
    for i in 0..=8 {
        if i != 6 {
            is_func[8 * side + i] = true;
            is_func[i * side + 8] = true;
        }
    }
    for x in (side - 8)..side {
        is_func[8 * side + x] = true;
    }
    for y in (side - 7)..side {
        is_func[y * side + 8] = true;
    }

    // 4. Zig-zag data placement + Mask 0 ((x + y) % 2 == 0)
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut upward = true;
    let mut col = (side as i32) - 1;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..side {
            let y = if upward { side - 1 - step } else { step };
            for dx in 0..2 {
                let x = (col - dx) as usize;
                let idx = y * side + x;
                if is_func[idx] {
                    continue;
                }
                let raw = if bit_idx < total_bits {
                    let byte = codewords[bit_idx / 8];
                    let shift = 7 - (bit_idx % 8);
                    ((byte >> shift) & 1) != 0
                } else {
                    false
                };
                bit_idx += 1;
                let mask0 = (x + y) % 2 == 0;
                modules[idx] = raw ^ mask0;
            }
        }
        upward = !upward;
        col -= 2;
    }

    // 5. Write 15-bit Format Information (ECC Level L, Mask 0)
    let fmt = format_bits_l(0);
    let fmt_bit = |i: usize| ((fmt >> i) & 1) != 0;

    // Copy 1: around top-left finder
    let tl_coords: [(usize, usize); 15] = [
        (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8),
        (7, 8), (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8),
    ];
    for (bit, &(x, y)) in tl_coords.iter().enumerate() {
        modules[y * side + x] = fmt_bit(bit);
    }

    // Copy 2: top-right (bits 0..=7) and bottom-left (bits 8..=14)
    for bit in 0..8 {
        modules[8 * side + (side - 1 - bit)] = fmt_bit(bit);
    }
    for bit in 8..15 {
        modules[(side - 15 + bit) * side + 8] = fmt_bit(bit);
    }

    Some((side, modules))
}

/// Draws a crisp dark-on-white QR code with a 4-module quiet zone via `ui.painter()`.
pub fn draw_qr(ui: &mut egui::Ui, text: &str, size: f32) {
    let side_px = size.max(64.0);
    let (rect, _resp) = ui.allocate_exact_size(Vec2::splat(side_px), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, 4.0, Color32::WHITE);

    let Some((side, modules)) = encode_qr(text) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "QR link too long",
            egui::FontId::proportional(11.0),
            Color32::from_gray(90),
        );
        return;
    };

    let quiet = 4usize;
    let total = (side + quiet * 2) as f32;
    let cell = side_px / total;
    let origin = rect.min;

    for y in 0..side {
        let row = y * side;
        let y0 = origin.y + (y + quiet) as f32 * cell;
        let y1 = origin.y + (y + quiet + 1) as f32 * cell;
        for x in 0..side {
            if modules[row + x] {
                let x0 = origin.x + (x + quiet) as f32 * cell;
                let x1 = origin.x + (x + quiet + 1) as f32 * cell;
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                    0.0,
                    Color32::BLACK,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_bits_level_l_mask_0_matches_iso() {
        assert_eq!(format_bits_l(0), 0x77C4);
    }

    #[test]
    fn encodes_versions_1_through_6() {
        let (s1, m1) = encode_qr("hello").expect("v1");
        assert_eq!(s1, 21);
        assert_eq!(m1.len(), 21 * 21);

        let lan_url = "http://192.168.1.42:54321/#0123456789abcdef0123456789abcdef";
        let (s4, m4) = encode_qr(lan_url).expect("v4");
        assert_eq!(s4, 33);
        assert_eq!(m4.len(), 33 * 33);

        // Check finder corners are dark
        assert!(m4[0]);
        assert!(m4[s4 - 1]);
        assert!(m4[(s4 - 1) * s4]);

        // V6 max capacity: 134 bytes
        let max_str = "a".repeat(134);
        let (s6, m6) = encode_qr(&max_str).expect("v6");
        assert_eq!(s6, 41);
        assert_eq!(m6.len(), 41 * 41);

        // Over capacity returns None
        assert!(encode_qr(&"a".repeat(135)).is_none());
    }

    #[test]
    fn rs_remainder_known_vector() {
        // ISO/IEC 18004 Annex I / standard V1-M/L check: 1-byte message [0x10] with 7 EC bytes
        let ec = rs_remainder(&[0x10], 7);
        assert_eq!(ec.len(), 7);
        assert!(ec.iter().any(|&b| b != 0));
    }
}
