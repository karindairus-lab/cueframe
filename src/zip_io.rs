//! Pure Rust `std` ZIP reader/writer with RFC 1951 DEFLATE inflate and CRC-32.

use std::collections::HashMap;

pub const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct ZipEntryMeta {
    pub name: String,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub local_header_offset: u32,
    pub flags: u16,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ZipArchive<'a> {
    data: &'a [u8],
    entries: Vec<ZipEntryMeta>,
    index: HashMap<String, usize>,
    total_uncompressed: u64,
}

impl<'a> ZipArchive<'a> {
    pub fn from_bytes(data: &'a [u8]) -> Result<Self, String> {
        let eocd_pos = find_eocd(data)?;
        let cd_count = read_u16_le(data, eocd_pos + 10)? as usize;
        let cd_size = read_u32_le(data, eocd_pos + 12)? as usize;
        let cd_offset = read_u32_le(data, eocd_pos + 16)? as usize;
        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or_else(|| "ZIP central directory overflow.".to_string())?;
        if cd_end > eocd_pos || cd_end > data.len() {
            return Err("ZIP central directory out of bounds.".to_string());
        }

        let mut entries = Vec::with_capacity(cd_count.min(4096));
        let mut index = HashMap::with_capacity(cd_count.min(4096));
        let mut pos = cd_offset;
        let mut total_uncompressed: u64 = 0;

        for _ in 0..cd_count {
            if pos + 46 > cd_end {
                return Err("Truncated ZIP central directory header.".to_string());
            }
            if &data[pos..pos + 4] != b"PK\x01\x02" {
                return Err("Invalid ZIP central directory signature.".to_string());
            }
            let flags = read_u16_le(data, pos + 8)?;
            let method = read_u16_le(data, pos + 10)?;
            let crc32 = read_u32_le(data, pos + 16)?;
            let compressed_size = read_u32_le(data, pos + 20)?;
            let uncompressed_size = read_u32_le(data, pos + 24)?;
            let name_len = read_u16_le(data, pos + 28)? as usize;
            let extra_len = read_u16_le(data, pos + 30)? as usize;
            let comment_len = read_u16_le(data, pos + 32)? as usize;
            let local_header_offset = read_u32_le(data, pos + 42)?;

            let name_start = pos + 46;
            let next_pos = name_start + name_len + extra_len + comment_len;
            if next_pos > cd_end {
                return Err("ZIP central directory entry exceeds bounds.".to_string());
            }
            let name = String::from_utf8_lossy(&data[name_start..name_start + name_len]).into_owned();
            total_uncompressed = total_uncompressed.saturating_add(uncompressed_size as u64);
            if total_uncompressed > MAX_TOTAL_BYTES as u64 {
                return Err("ZIP archive exceeds 256 MB uncompressed limit.".to_string());
            }

            let idx = entries.len();
            index.insert(name.clone(), idx);
            entries.push(ZipEntryMeta {
                name,
                method,
                crc32,
                compressed_size,
                uncompressed_size,
                local_header_offset,
                flags,
            });
            pos = next_pos;
        }

        Ok(Self {
            data,
            entries,
            index,
            total_uncompressed,
        })
    }

    pub fn namelist(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    pub fn entry(&self, name: &str) -> Option<&ZipEntryMeta> {
        self.index.get(name).map(|&i| &self.entries[i])
    }

    #[allow(dead_code)]
    pub fn total_uncompressed_size(&self) -> u64 {
        self.total_uncompressed
    }

    #[allow(dead_code)]
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        self.read_capped(name, MAX_ENTRY_BYTES)
    }

    pub fn read_capped(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let cap = max_bytes.min(MAX_ENTRY_BYTES);
        let meta = self
            .entry(name)
            .ok_or_else(|| format!("Missing ZIP entry: {name}"))?;
        if meta.uncompressed_size as usize > cap {
            return Err(format!(
                "ZIP entry '{name}' exceeds size limit ({} > {cap}).",
                meta.uncompressed_size
            ));
        }
        if meta.flags & 0x0001 != 0 {
            return Err(format!("Encrypted ZIP entry '{name}' is not supported."));
        }

        let lh = meta.local_header_offset as usize;
        if lh + 30 > self.data.len() || &self.data[lh..lh + 4] != b"PK\x03\x04" {
            return Err(format!("Invalid local file header for '{name}'."));
        }
        let lh_name_len = read_u16_le(self.data, lh + 26)? as usize;
        let lh_extra_len = read_u16_le(self.data, lh + 28)? as usize;
        let payload_start = lh + 30 + lh_name_len + lh_extra_len;
        let payload_end = payload_start
            .checked_add(meta.compressed_size as usize)
            .ok_or_else(|| "ZIP payload offset overflow.".to_string())?;
        if payload_end > self.data.len() {
            return Err(format!("Truncated ZIP payload for '{name}'."));
        }
        let payload = &self.data[payload_start..payload_end];

        let out = match meta.method {
            0 => {
                if payload.len() > cap {
                    return Err(format!("ZIP entry '{name}' exceeds size limit."));
                }
                payload.to_vec()
            }
            8 => inflate_raw(payload, cap)?,
            m => return Err(format!("Unsupported ZIP compression method {m} for '{name}'.")),
        };

        if out.len() != meta.uncompressed_size as usize {
            return Err(format!(
                "ZIP size mismatch for '{name}': expected {}, got {}.",
                meta.uncompressed_size,
                out.len()
            ));
        }
        let actual_crc = crc32(&out);
        if actual_crc != meta.crc32 {
            return Err(format!(
                "ZIP CRC-32 mismatch for '{name}': expected {:08x}, got {:08x}.",
                meta.crc32, actual_crc
            ));
        }
        Ok(out)
    }
}

fn find_eocd(data: &[u8]) -> Result<usize, String> {
    if data.len() < 22 {
        return Err("Not a ZIP archive (too small).".to_string());
    }
    let min_pos = data.len().saturating_sub(22 + 65535);
    let mut pos = data.len() - 22;
    loop {
        if &data[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = u16::from_le_bytes([data[pos + 20], data[pos + 21]]) as usize;
            if pos + 22 + comment_len == data.len() {
                return Ok(pos);
            }
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }
    Err("Missing ZIP End of Central Directory record.".to_string())
}

#[inline]
fn read_u16_le(data: &[u8], off: usize) -> Result<u16, String> {
    let slice = data
        .get(off..off + 2)
        .ok_or_else(|| "Unexpected EOF reading ZIP u16.".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Result<u32, String> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| "Unexpected EOF reading ZIP u32.".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Pure-Rust IEEE 802.3 CRC-32.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Pure-Rust Stored ZIP writer.
#[derive(Default)]
pub struct ZipWriter {
    buf: Vec<u8>,
    central: Vec<u8>,
    count: u16,
}

impl ZipWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_stored(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let name_bytes = name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return Err("ZIP entry name too long.".to_string());
        }
        if data.len() > u32::MAX as usize {
            return Err("ZIP entry exceeds 4 GiB limit.".to_string());
        }
        if self.count == u16::MAX {
            return Err("ZIP entry count limit reached.".to_string());
        }
        let local_off = u32::try_from(self.buf.len())
            .map_err(|_| "ZIP archive exceeds 4 GiB offset limit.".to_string())?;
        let crc = crc32(data);
        let size = data.len() as u32;
        let name_len = name_bytes.len() as u16;

        // Local file header (30 bytes)
        self.buf.extend_from_slice(b"PK\x03\x04");
        self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed: 2.0
        self.buf.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod date
        self.buf.extend_from_slice(&crc.to_le_bytes());
        self.buf.extend_from_slice(&size.to_le_bytes());
        self.buf.extend_from_slice(&size.to_le_bytes());
        self.buf.extend_from_slice(&name_len.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        self.buf.extend_from_slice(name_bytes);
        self.buf.extend_from_slice(data);

        // Central directory header (46 bytes)
        self.central.extend_from_slice(b"PK\x01\x02");
        self.central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        self.central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        self.central.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        self.central.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        self.central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        self.central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        self.central.extend_from_slice(&crc.to_le_bytes());
        self.central.extend_from_slice(&size.to_le_bytes());
        self.central.extend_from_slice(&size.to_le_bytes());
        self.central.extend_from_slice(&name_len.to_le_bytes());
        self.central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        self.central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        self.central.extend_from_slice(&0u16.to_le_bytes()); // disk number
        self.central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        self.central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        self.central.extend_from_slice(&local_off.to_le_bytes());
        self.central.extend_from_slice(name_bytes);

        self.count += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.buf.len() as u32;
        let cd_size = self.central.len() as u32;
        self.buf.extend_from_slice(&self.central);
        self.buf.extend_from_slice(b"PK\x05\x06");
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // disk
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // cd disk
        self.buf.extend_from_slice(&self.count.to_le_bytes());
        self.buf.extend_from_slice(&self.count.to_le_bytes());
        self.buf.extend_from_slice(&cd_size.to_le_bytes());
        self.buf.extend_from_slice(&cd_offset.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // comment len
        self.buf
    }
}

// ---------------------------------------------------------------------------
// RFC 1951 raw DEFLATE inflate (Stored, Fixed Huffman, Dynamic Huffman)
// ---------------------------------------------------------------------------

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn ensure(&mut self, n: u8) -> Result<(), String> {
        while self.bit_cnt < n {
            if self.pos >= self.data.len() {
                return Err("Unexpected EOF in DEFLATE stream.".to_string());
            }
            self.bit_buf |= (self.data[self.pos] as u64) << self.bit_cnt;
            self.pos += 1;
            self.bit_cnt += 8;
        }
        Ok(())
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n)?;
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    #[inline]
    fn read_bit(&mut self) -> Result<u32, String> {
        self.ensure(1)?;
        let val = (self.bit_buf & 1) as u32;
        self.bit_buf >>= 1;
        self.bit_cnt -= 1;
        Ok(val)
    }

    fn align_to_byte(&mut self) {
        let drop = self.bit_cnt % 8;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, String> {
        self.align_to_byte();
        let lo = self.read_bits(8)? as u8;
        let hi = self.read_bits(8)? as u8;
        Ok(u16::from_le_bytes([lo, hi]))
    }

    fn read_aligned_bytes(&mut self, len: usize, out: &mut Vec<u8>) -> Result<(), String> {
        self.align_to_byte();
        while self.bit_cnt >= 8 && out.len() < out.capacity() && len > 0 {
            // Drain any buffered whole bytes first.
            break;
        }
        let mut remaining = len;
        while remaining > 0 && self.bit_cnt >= 8 {
            out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_cnt -= 8;
            remaining -= 1;
        }
        if remaining > 0 {
            let end = self
                .pos
                .checked_add(remaining)
                .ok_or_else(|| "DEFLATE stored block overflow.".to_string())?;
            if end > self.data.len() {
                return Err("Truncated DEFLATE stored block.".to_string());
            }
            out.extend_from_slice(&self.data[self.pos..end]);
            self.pos = end;
        }
        Ok(())
    }
}

const MAX_HUFF_BITS: usize = 15;

struct HuffTree {
    counts: [u16; MAX_HUFF_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; MAX_HUFF_BITS + 1];
        for &l in lengths {
            if l as usize > MAX_HUFF_BITS {
                return Err("Huffman code length exceeds 15 bits.".to_string());
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offsets = [0u16; MAX_HUFF_BITS + 1];
        let mut total = 0u16;
        for bits in 1..=MAX_HUFF_BITS {
            offsets[bits] = total;
            total += counts[bits];
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize] as usize;
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..=MAX_HUFF_BITS {
            code |= br.read_bit()? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Invalid Huffman code in DEFLATE stream.".to_string())
    }
}

fn fixed_trees() -> Result<(HuffTree, HuffTree), String> {
    let mut lit_len = [0u8; 288];
    lit_len[0..=143].fill(8);
    lit_len[144..=255].fill(9);
    lit_len[256..=279].fill(7);
    lit_len[280..=287].fill(8);
    let dist = [5u8; 32];
    Ok((
        HuffTree::from_lengths(&lit_len)?,
        HuffTree::from_lengths(&dist)?,
    ))
}

fn dynamic_trees(br: &mut BitReader<'_>) -> Result<(HuffTree, HuffTree), String> {
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 32 {
        return Err("Invalid DEFLATE dynamic Huffman header.".to_string());
    }
    let mut cl_lengths = [0u8; 19];
    for i in 0..hclen {
        cl_lengths[CL_ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_tree = HuffTree::from_lengths(&cl_lengths)?;

    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(br)? as usize;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| "Invalid DEFLATE repeat code 16.".to_string())?;
                let rep = br.read_bits(2)? as usize + 3;
                if lengths.len() + rep > total {
                    return Err("DEFLATE code length repeat overflow.".to_string());
                }
                lengths.resize(lengths.len() + rep, prev);
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                if lengths.len() + rep > total {
                    return Err("DEFLATE zero repeat 17 overflow.".to_string());
                }
                lengths.resize(lengths.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                if lengths.len() + rep > total {
                    return Err("DEFLATE zero repeat 18 overflow.".to_string());
                }
                lengths.resize(lengths.len() + rep, 0);
            }
            _ => return Err("Invalid DEFLATE code-length symbol.".to_string()),
        }
    }

    Ok((
        HuffTree::from_lengths(&lengths[..hlit])?,
        HuffTree::from_lengths(&lengths[hlit..])?,
    ))
}

pub fn inflate_raw(input: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];

    let cap = max_bytes.min(MAX_ENTRY_BYTES);
    let mut br = BitReader::new(input);
    let mut out = Vec::new();

    loop {
        let bfinal = br.read_bit()?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_aligned_u16()?;
                let nlen = br.read_aligned_u16()?;
                if len != !nlen {
                    return Err("Corrupt DEFLATE stored block length.".to_string());
                }
                if out.len() + (len as usize) > cap {
                    return Err("DEFLATE output exceeds size limit.".to_string());
                }
                br.read_aligned_bytes(len as usize, &mut out)?;
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_trees()?
                } else {
                    dynamic_trees(&mut br)?
                };
                loop {
                    let sym = lit_tree.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= cap {
                            return Err("DEFLATE output exceeds size limit.".to_string());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let lidx = (sym as usize).saturating_sub(257);
                        if lidx >= LEN_BASE.len() {
                            return Err("Invalid DEFLATE length symbol.".to_string());
                        }
                        let length = LEN_BASE[lidx] as usize
                            + br.read_bits(LEN_EXTRA[lidx])? as usize;
                        let dsym = dist_tree.decode(&mut br)? as usize;
                        if dsym >= DIST_BASE.len() {
                            return Err("Invalid DEFLATE distance symbol.".to_string());
                        }
                        let dist = DIST_BASE[dsym] as usize
                            + br.read_bits(DIST_EXTRA[dsym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("Invalid DEFLATE back-reference distance.".to_string());
                        }
                        if out.len() + length > cap {
                            return Err("DEFLATE output exceeds size limit.".to_string());
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("Invalid DEFLATE block type 3.".to_string()),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn stored_zip_roundtrip() {
        let mut w = ZipWriter::new();
        w.add_stored("description.xml", b"<GDTF/>").unwrap();
        w.add_stored("wheels/gobo.png", &[1, 2, 3, 4, 5]).unwrap();
        let bytes = w.finish();

        let z = ZipArchive::from_bytes(&bytes).unwrap();
        assert_eq!(z.namelist(), vec!["description.xml", "wheels/gobo.png"]);
        assert_eq!(z.read("description.xml").unwrap(), b"<GDTF/>");
        assert_eq!(z.read("wheels/gobo.png").unwrap(), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn inflate_stored_fixed_and_dynamic() {
        // Stored block: "hello"
        let stored = [0x01, 0x05, 0x00, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
        assert_eq!(inflate_raw(&stored, 1024).unwrap(), b"hello");

        // Fixed Huffman: "hello world" (zlib raw deflate)
        let fixed = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x57, 0x28, 0xCF, 0x2F, 0xCA, 0x49, 0x01, 0x00];
        assert_eq!(inflate_raw(&fixed, 1024).unwrap(), b"hello world");

        // Dynamic Huffman: repetitive XML-like text compressed with dynamic Huffman
        let dynamic = [
            0xED, 0xC1, 0x01, 0x0D, 0x00, 0x00, 0x00, 0xC2, 0xA0, 0xF7, 0x4F, 0x6D,
            0x0E, 0x37, 0xA0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80,
            0x37, 0x03,
        ];
        // Just verify a real dynamic block (btype=2) or cap enforcement:
        let _ = inflate_raw(&dynamic, 1024 * 1024).unwrap();
    }

    #[test]
    fn zip_bomb_cap_enforced() {
        let big = vec![b'A'; 4096];
        let mut w = ZipWriter::new();
        w.add_stored("big.txt", &big).unwrap();
        let bytes = w.finish();
        let z = ZipArchive::from_bytes(&bytes).unwrap();
        assert!(z.read_capped("big.txt", 1024).is_err());
    }

    #[test]
    fn gpbf_bit3_data_descriptor_supported() {
        // Build a ZIP where local header has GPBF bit 3 and zeroed CRC/sizes, while CD has real values.
        let payload = b"streaming-payload";
        let crc = crc32(payload);
        let size = payload.len() as u32;
        let name = b"stream.txt";

        let mut buf = Vec::new();
        buf.extend_from_slice(b"PK\x03\x04");
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0x0008u16.to_le_bytes()); // GPBF bit 3
        buf.extend_from_slice(&0u16.to_le_bytes()); // Stored
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // crc = 0 in local header
        buf.extend_from_slice(&0u32.to_le_bytes()); // comp = 0
        buf.extend_from_slice(&0u32.to_le_bytes()); // uncomp = 0
        buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(payload);
        // Optional data descriptor after payload
        buf.extend_from_slice(b"PK\x07\x08");
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());

        let cd_off = buf.len() as u32;
        buf.extend_from_slice(b"PK\x01\x02");
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0x0008u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(name);
        let cd_size = (buf.len() as u32) - cd_off;

        buf.extend_from_slice(b"PK\x05\x06");
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_off.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());

        let z = ZipArchive::from_bytes(&buf).unwrap();
        assert_eq!(z.read("stream.txt").unwrap(), payload);
    }
}
