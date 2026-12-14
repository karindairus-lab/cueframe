//! Pure-Rust ANSI E1.20 RDM (Remote Device Management) codec, Art-Net 4 RDM transport
//! (`ArtTodRequest`/`ArtTodData`/`ArtTodControl`/`ArtRdm`), Enttec USB DMX Pro RDM framing,
//! confirmation-gated write controller, and persistent audit logging (P3.1).
#![allow(dead_code)]

use crate::model::Show;
use crate::output::{bind_udp_reuse, Output};
use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/* ---- ANSI E1.20 Constants ---- */

pub const SC_RDM: u8 = 0xCC;
pub const SC_SUB_MESSAGE: u8 = 0x01;

pub const CC_DISCOVERY_COMMAND: u8 = 0x10;
pub const CC_DISCOVERY_COMMAND_RESPONSE: u8 = 0x11;
pub const CC_GET_COMMAND: u8 = 0x20;
pub const CC_GET_COMMAND_RESPONSE: u8 = 0x21;
pub const CC_SET_COMMAND: u8 = 0x30;
pub const CC_SET_COMMAND_RESPONSE: u8 = 0x31;

pub const RESPONSE_TYPE_ACK: u8 = 0x00;
pub const RESPONSE_TYPE_ACK_TIMER: u8 = 0x01;
pub const RESPONSE_TYPE_NACK_REASON: u8 = 0x02;
pub const RESPONSE_TYPE_ACK_OVERFLOW: u8 = 0x03;

pub const PID_DISC_UNIQUE_BRANCH: u16 = 0x0001;
pub const PID_DISC_MUTE: u16 = 0x0002;
pub const PID_DISC_UN_MUTE: u16 = 0x0003;
pub const PID_QUEUED_MESSAGE: u16 = 0x0020;
pub const PID_STATUS_MESSAGES: u16 = 0x0030;
pub const PID_DEVICE_INFO: u16 = 0x0060;
pub const PID_DEVICE_MODEL_DESCRIPTION: u16 = 0x0080;
pub const PID_MANUFACTURER_LABEL: u16 = 0x0081;
pub const PID_DEVICE_LABEL: u16 = 0x0082;
pub const PID_DMX_PERSONALITY: u16 = 0x00E0;
pub const PID_DMX_PERSONALITY_DESCRIPTION: u16 = 0x00E1;
pub const PID_DMX_START_ADDRESS: u16 = 0x00F0;
pub const PID_SENSOR_DEFINITION: u16 = 0x0200;
pub const PID_SENSOR_VALUE: u16 = 0x0201;
pub const PID_IDENTIFY_DEVICE: u16 = 0x1000;

pub const STATUS_GET_LAST_MESSAGE: u8 = 0x01;
pub const STATUS_ADVISORY: u8 = 0x02;
pub const STATUS_WARNING: u8 = 0x03;
pub const STATUS_ERROR: u8 = 0x04;

pub const OP_TOD_REQUEST: u16 = 0x8000;
pub const OP_TOD_DATA: u16 = 0x8100;
pub const OP_TOD_CONTROL: u16 = 0x8200;
pub const OP_RDM: u16 = 0x8300;

pub const ENTTEC_LABEL_RX_DMX: u8 = 5;
pub const ENTTEC_LABEL_SEND_RDM: u8 = 7;
pub const ENTTEC_LABEL_SEND_RDM_DISCOVERY: u8 = 11;
pub const ENTTEC_LABEL_RDM_TIMEOUT: u8 = 12;

/// Lumora controller source UID (ESTA prototyping / private range 0x7FF0).
pub const CONTROLLER_UID: RdmUid = RdmUid {
    manufacturer: 0x7FF0,
    device: 0x4C55_4D31, // "LUM1"
};

/* ---- RDM UID ---- */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RdmUid {
    pub manufacturer: u16,
    pub device: u32,
}

impl RdmUid {
    pub const BROADCAST_ALL: Self = Self {
        manufacturer: 0xFFFF,
        device: 0xFFFF_FFFF,
    };

    pub const fn new(manufacturer: u16, device: u32) -> Self {
        Self { manufacturer, device }
    }

    pub fn to_bytes(self) -> [u8; 6] {
        let m = self.manufacturer.to_be_bytes();
        let d = self.device.to_be_bytes();
        [m[0], m[1], d[0], d[1], d[2], d[3]]
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 6 {
            return None;
        }
        Some(Self {
            manufacturer: u16::from_be_bytes([b[0], b[1]]),
            device: u32::from_be_bytes([b[2], b[3], b[4], b[5]]),
        })
    }

    pub fn to_u48(self) -> u64 {
        ((self.manufacturer as u64) << 32) | (self.device as u64)
    }

    pub fn from_u48(v: u64) -> Self {
        Self {
            manufacturer: ((v >> 32) & 0xFFFF) as u16,
            device: (v & 0xFFFF_FFFF) as u32,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (m, d) = s.split_once(':')?;
        let manufacturer = u16::from_str_radix(m.trim(), 16).ok()?;
        let device = u32::from_str_radix(d.trim(), 16).ok()?;
        Some(Self { manufacturer, device })
    }
}

impl fmt::Display for RdmUid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:08X}", self.manufacturer, self.device)
    }
}

/* ---- ANSI E1.20 Packet Codec ---- */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RdmPacket {
    pub dest_uid: RdmUid,
    pub src_uid: RdmUid,
    pub tn: u8,
    pub port_or_response: u8,
    pub msg_count: u8,
    pub sub_device: u16,
    pub cc: u8,
    pub pid: u16,
    pub param_data: Vec<u8>,
}

impl RdmPacket {
    pub fn get(dest_uid: RdmUid, src_uid: RdmUid, tn: u8, pid: u16, param_data: Vec<u8>) -> Self {
        Self {
            dest_uid,
            src_uid,
            tn,
            port_or_response: 1,
            msg_count: 0,
            sub_device: 0,
            cc: CC_GET_COMMAND,
            pid,
            param_data,
        }
    }

    pub fn set(dest_uid: RdmUid, src_uid: RdmUid, tn: u8, pid: u16, param_data: Vec<u8>) -> Self {
        Self {
            dest_uid,
            src_uid,
            tn,
            port_or_response: 1,
            msg_count: 0,
            sub_device: 0,
            cc: CC_SET_COMMAND,
            pid,
            param_data,
        }
    }

    pub fn discovery(dest_uid: RdmUid, src_uid: RdmUid, tn: u8, pid: u16, param_data: Vec<u8>) -> Self {
        Self {
            dest_uid,
            src_uid,
            tn,
            port_or_response: 1,
            msg_count: 0,
            sub_device: 0,
            cc: CC_DISCOVERY_COMMAND,
            pid,
            param_data,
        }
    }

    pub fn ack_response(req: &Self, pid: u16, param_data: Vec<u8>) -> Self {
        let resp_cc = match req.cc {
            CC_DISCOVERY_COMMAND => CC_DISCOVERY_COMMAND_RESPONSE,
            CC_GET_COMMAND => CC_GET_COMMAND_RESPONSE,
            CC_SET_COMMAND => CC_SET_COMMAND_RESPONSE,
            other => other,
        };
        Self {
            dest_uid: req.src_uid,
            src_uid: req.dest_uid,
            tn: req.tn,
            port_or_response: RESPONSE_TYPE_ACK,
            msg_count: 0,
            sub_device: req.sub_device,
            cc: resp_cc,
            pid,
            param_data,
        }
    }

    /// Encode complete ANSI E1.20 RDM packet including leading `0xCC` start code and trailing 16-bit checksum.
    pub fn encode(&self) -> Vec<u8> {
        let pdl = self.param_data.len().min(231);
        let msg_len = (24 + pdl) as u8;
        let mut buf = Vec::with_capacity(26 + pdl);
        buf.push(SC_RDM);
        buf.push(SC_SUB_MESSAGE);
        buf.push(msg_len);
        buf.extend_from_slice(&self.dest_uid.to_bytes());
        buf.extend_from_slice(&self.src_uid.to_bytes());
        buf.push(self.tn);
        buf.push(self.port_or_response);
        buf.push(self.msg_count);
        buf.extend_from_slice(&self.sub_device.to_be_bytes());
        buf.push(self.cc);
        buf.extend_from_slice(&self.pid.to_be_bytes());
        buf.push(pdl as u8);
        buf.extend_from_slice(&self.param_data[..pdl]);
        let sum: u16 = buf.iter().fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)));
        buf.extend_from_slice(&sum.to_be_bytes());
        buf
    }

    /// Encode RDM packet omitting the leading `0xCC` start code (required by Art-Net `ArtRdm 0x8300`).
    /// The 16-bit checksum still includes the implicit `0xCC` byte per Art-Net 4 / E1.20.
    pub fn encode_without_sc(&self) -> Vec<u8> {
        let full = self.encode();
        full[1..].to_vec()
    }

    /// Decode complete ANSI E1.20 RDM packet starting with `0xCC, 0x01`.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 26 {
            return Err("RDM packet too short (< 26 bytes).".into());
        }
        if bytes[0] != SC_RDM || bytes[1] != SC_SUB_MESSAGE {
            return Err(format!(
                "Invalid RDM start/sub-start bytes: {:02X} {:02X}",
                bytes[0], bytes[1]
            ));
        }
        let msg_len = bytes[2] as usize;
        if msg_len < 24 || bytes.len() < msg_len + 2 {
            return Err(format!(
                "Invalid RDM message length {} for {} byte buffer.",
                msg_len,
                bytes.len()
            ));
        }
        let pdl = bytes[23] as usize;
        if 24 + pdl != msg_len {
            return Err(format!("RDM PDL {pdl} disagrees with message length {msg_len}."));
        }
        let expected_sum: u16 = bytes[..msg_len]
            .iter()
            .fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)));
        let got_sum = u16::from_be_bytes([bytes[msg_len], bytes[msg_len + 1]]);
        if expected_sum != got_sum {
            return Err(format!(
                "RDM checksum mismatch: expected 0x{expected_sum:04X}, got 0x{got_sum:04X}."
            ));
        }
        Ok(Self {
            dest_uid: RdmUid::from_bytes(&bytes[3..9]).ok_or("Invalid dest UID")?,
            src_uid: RdmUid::from_bytes(&bytes[9..15]).ok_or("Invalid src UID")?,
            tn: bytes[15],
            port_or_response: bytes[16],
            msg_count: bytes[17],
            sub_device: u16::from_be_bytes([bytes[18], bytes[19]]),
            cc: bytes[20],
            pid: u16::from_be_bytes([bytes[21], bytes[22]]),
            param_data: bytes[24..24 + pdl].to_vec(),
        })
    }

    /// Decode Art-Net `ArtRdm` payload (omits leading `0xCC`, begins at `0x01`).
    pub fn decode_without_sc(bytes: &[u8]) -> Result<Self, String> {
        let mut full = Vec::with_capacity(bytes.len() + 1);
        full.push(SC_RDM);
        full.extend_from_slice(bytes);
        Self::decode(&full)
    }
}

/* ---- Typed E1.20 PID Payload Decoders ---- */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RdmDeviceInfo {
    pub rdm_ver: u16,
    pub model_id: u16,
    pub product_category: u16,
    pub software_version_id: u32,
    pub dmx_footprint: u16,
    pub current_personality: u8,
    pub personality_count: u8,
    pub dmx_start_address: u16,
    pub sub_device_count: u16,
    pub sensor_count: u8,
}

impl RdmDeviceInfo {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 19 {
            return None;
        }
        Some(Self {
            rdm_ver: u16::from_be_bytes([data[0], data[1]]),
            model_id: u16::from_be_bytes([data[2], data[3]]),
            product_category: u16::from_be_bytes([data[4], data[5]]),
            software_version_id: u32::from_be_bytes([data[6], data[7], data[8], data[9]]),
            dmx_footprint: u16::from_be_bytes([data[10], data[11]]),
            current_personality: data[12],
            personality_count: data[13],
            dmx_start_address: u16::from_be_bytes([data[14], data[15]]),
            sub_device_count: u16::from_be_bytes([data[16], data[17]]),
            sensor_count: data[18],
        })
    }

    pub fn encode(&self) -> [u8; 19] {
        let mut out = [0u8; 19];
        out[0..2].copy_from_slice(&self.rdm_ver.to_be_bytes());
        out[2..4].copy_from_slice(&self.model_id.to_be_bytes());
        out[4..6].copy_from_slice(&self.product_category.to_be_bytes());
        out[6..10].copy_from_slice(&self.software_version_id.to_be_bytes());
        out[10..12].copy_from_slice(&self.dmx_footprint.to_be_bytes());
        out[12] = self.current_personality;
        out[13] = self.personality_count;
        out[14..16].copy_from_slice(&self.dmx_start_address.to_be_bytes());
        out[16..18].copy_from_slice(&self.sub_device_count.to_be_bytes());
        out[18] = self.sensor_count;
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RdmPersonalityDesc {
    pub personality: u8,
    pub dmx_slots: u16,
    pub description: String,
}

impl RdmPersonalityDesc {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 3 {
            return None;
        }
        Some(Self {
            personality: data[0],
            dmx_slots: u16::from_be_bytes([data[1], data[2]]),
            description: decode_rdm_ascii(&data[3..]),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RdmSensorDef {
    pub sensor_id: u8,
    pub sensor_type: u8,
    pub unit: u8,
    pub prefix: u8,
    pub range_min: i16,
    pub range_max: i16,
    pub normal_min: i16,
    pub normal_max: i16,
    pub recorded_support: u8,
    pub description: String,
}

impl RdmSensorDef {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 13 {
            return None;
        }
        Some(Self {
            sensor_id: data[0],
            sensor_type: data[1],
            unit: data[2],
            prefix: data[3],
            range_min: i16::from_be_bytes([data[4], data[5]]),
            range_max: i16::from_be_bytes([data[6], data[7]]),
            normal_min: i16::from_be_bytes([data[8], data[9]]),
            normal_max: i16::from_be_bytes([data[10], data[11]]),
            recorded_support: data[12],
            description: decode_rdm_ascii(&data[13..]),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RdmSensorValue {
    pub sensor_id: u8,
    pub present: i16,
    pub lowest: i16,
    pub highest: i16,
    pub recorded: i16,
}

impl RdmSensorValue {
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 9 {
            return None;
        }
        Some(Self {
            sensor_id: data[0],
            present: i16::from_be_bytes([data[1], data[2]]),
            lowest: i16::from_be_bytes([data[3], data[4]]),
            highest: i16::from_be_bytes([data[5], data[6]]),
            recorded: i16::from_be_bytes([data[7], data[8]]),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RdmStatusMessage {
    pub sub_device: u16,
    pub status_type: u8,
    pub status_id: u16,
    pub data1: i16,
    pub data2: i16,
}

impl RdmStatusMessage {
    pub fn decode_list(data: &[u8]) -> Vec<Self> {
        data.chunks_exact(9)
            .map(|c| Self {
                sub_device: u16::from_be_bytes([c[0], c[1]]),
                status_type: c[2],
                status_id: u16::from_be_bytes([c[3], c[4]]),
                data1: i16::from_be_bytes([c[5], c[6]]),
                data2: i16::from_be_bytes([c[7], c[8]]),
            })
            .collect()
    }
}

pub fn decode_rdm_ascii(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/* ---- Art-Net 4 RDM Codecs (0x8000 / 0x8100 / 0x8200 / 0x8300) ---- */

pub fn universe_to_artnet_net_addr(universe: u16) -> (u8, u8) {
    let zero = universe.saturating_sub(1);
    let net = ((zero >> 8) & 0x7F) as u8;
    let addr = (zero & 0xFF) as u8;
    (net, addr)
}

pub fn artnet_net_addr_to_universe(net: u8, address: u8) -> u16 {
    (((u16::from(net & 0x7F)) << 8) | u16::from(address)) + 1
}

/// Build an Art-Net `ArtTodRequest (0x8000)` packet for 1..=32 low-byte port addresses under `net`.
pub fn art_tod_request(net: u8, addresses: &[u8]) -> Vec<u8> {
    let count = addresses.len().min(32);
    let mut p = vec![0u8; 24 + count];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&OP_TOD_REQUEST.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p[21] = net & 0x7F;
    p[22] = 0x00; // TodFull
    p[23] = count as u8;
    p[24..24 + count].copy_from_slice(&addresses[..count]);
    p
}

/// Build an Art-Net `ArtTodControl (0x8200)` packet (`flush = true` forces full RDM re-discovery).
pub fn art_tod_control(net: u8, address: u8, flush: bool) -> [u8; 24] {
    let mut p = [0u8; 24];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&OP_TOD_CONTROL.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p[21] = net & 0x7F;
    p[22] = if flush { 0x01 } else { 0x00 };
    p[23] = address;
    p
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtTodData {
    pub net: u8,
    pub address: u8,
    pub universe: u16,
    pub command_response: u8,
    pub block_count: u8,
    pub uid_total: u16,
    pub uids: Vec<RdmUid>,
}

/// Build an Art-Net `ArtTodData (0x8100)` packet (used by tests & responder helpers).
pub fn art_tod_data(
    net: u8,
    address: u8,
    block_count: u8,
    uid_total: u16,
    uids: &[RdmUid],
) -> Vec<u8> {
    let count = uids.len().min(200);
    let mut p = vec![0u8; 28 + count * 6];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&OP_TOD_DATA.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p[12] = 0x01; // RDM Std v1.0
    p[13] = 1; // Port 1
    p[20] = 1; // BindIndex
    p[21] = net & 0x7F;
    p[22] = 0x00; // TodFull
    p[23] = address;
    p[24..26].copy_from_slice(&uid_total.to_be_bytes());
    p[26] = block_count;
    p[27] = count as u8;
    for (i, uid) in uids[..count].iter().enumerate() {
        p[28 + i * 6..28 + (i + 1) * 6].copy_from_slice(&uid.to_bytes());
    }
    p
}

/// Parse an Art-Net `ArtTodData (0x8100)` packet.
pub fn parse_art_tod_data(buf: &[u8]) -> Option<ArtTodData> {
    if buf.len() < 28 || &buf[..8] != b"Art-Net\0" {
        return None;
    }
    if u16::from_le_bytes([buf[8], buf[9]]) != OP_TOD_DATA {
        return None;
    }
    let net = buf[21] & 0x7F;
    let command_response = buf[22];
    let address = buf[23];
    let uid_total = u16::from_be_bytes([buf[24], buf[25]]);
    let block_count = buf[26];
    let uid_count = buf[27] as usize;
    if buf.len() < 28 + uid_count * 6 {
        return None;
    }
    let mut uids = Vec::with_capacity(uid_count);
    for i in 0..uid_count {
        if let Some(u) = RdmUid::from_bytes(&buf[28 + i * 6..28 + (i + 1) * 6]) {
            uids.push(u);
        }
    }
    Some(ArtTodData {
        net,
        address,
        universe: artnet_net_addr_to_universe(net, address),
        command_response,
        block_count,
        uid_total,
        uids,
    })
}

/// Build an Art-Net `ArtRdm (0x8300)` packet (automatically strips leading `0xCC` start code).
pub fn art_rdm_packet(net: u8, address: u8, pkt: &RdmPacket) -> Vec<u8> {
    let payload = pkt.encode_without_sc();
    let mut p = vec![0u8; 24 + payload.len()];
    p[..8].copy_from_slice(b"Art-Net\0");
    p[8..10].copy_from_slice(&OP_RDM.to_le_bytes());
    p[10..12].copy_from_slice(&14u16.to_be_bytes());
    p[12] = 0x01; // RdmVer
    p[21] = net & 0x7F;
    p[22] = 0x00; // ArProcess
    p[23] = address;
    p[24..].copy_from_slice(&payload);
    p
}

/// Parse an Art-Net `ArtRdm (0x8300)` packet into `(universe_1based, RdmPacket)`.
pub fn parse_art_rdm_packet(buf: &[u8]) -> Option<(u16, RdmPacket)> {
    if buf.len() < 24 + 25 || &buf[..8] != b"Art-Net\0" {
        return None;
    }
    if u16::from_le_bytes([buf[8], buf[9]]) != OP_RDM {
        return None;
    }
    let universe = artnet_net_addr_to_universe(buf[21], buf[23]);
    let pkt = RdmPacket::decode_without_sc(&buf[24..]).ok()?;
    Some((universe, pkt))
}

/* ---- Enttec USB DMX Pro RDM Framing (Labels 5, 7, 11, 12) ---- */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbProRdmRequest {
    pub label: u8,
    pub payload: Vec<u8>,
    pub timeout_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbProRdmReply {
    pub label: u8,
    pub payload: Vec<u8>,
    pub timed_out: bool,
}

/// Wrap any Enttec USB DMX Pro message: `0x7E | label | len_lo | len_hi | payload | 0xE7`.
pub fn enttec_wrap(label: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len().min(600) as u16;
    let mut out = Vec::with_capacity(5 + len as usize);
    out.push(0x7E);
    out.push(label);
    out.push((len & 0xFF) as u8);
    out.push((len >> 8) as u8);
    out.extend_from_slice(&payload[..len as usize]);
    out.push(0xE7);
    out
}

/// Parse the first complete Enttec USB Pro frame from a byte stream.
/// Returns `Some((label, payload, bytes_consumed))`.
pub fn enttec_unwrap(stream: &[u8]) -> Option<(u8, Vec<u8>, usize)> {
    let mut start = 0usize;
    while start < stream.len() {
        let rel = stream[start..].iter().position(|&b| b == 0x7E)?;
        let pos = start + rel;
        if pos + 5 > stream.len() {
            return None;
        }
        let label = stream[pos + 1];
        let len = u16::from_le_bytes([stream[pos + 2], stream[pos + 3]]) as usize;
        if len > 600 {
            start = pos + 1;
            continue;
        }
        let end = pos + 4 + len;
        if end >= stream.len() {
            return None;
        }
        if stream[end] == 0xE7 {
            return Some((label, stream[pos + 4..end].to_vec(), end + 1));
        }
        start = pos + 1;
    }
    None
}

/// Enttec Pro Label 7 (Send RDM Packet Request) — payload includes leading `0xCC`.
pub fn enttec_send_rdm_frame(pkt: &RdmPacket) -> Vec<u8> {
    enttec_wrap(ENTTEC_LABEL_SEND_RDM, &pkt.encode())
}

/// Enttec Pro Label 11 (Send RDM Discovery Request) carrying `DISC_UNIQUE_BRANCH`.
pub fn enttec_discovery_branch_frame(src: RdmUid, lo: RdmUid, hi: RdmUid, tn: u8) -> Vec<u8> {
    let mut pd = Vec::with_capacity(12);
    pd.extend_from_slice(&lo.to_bytes());
    pd.extend_from_slice(&hi.to_bytes());
    let pkt = RdmPacket::discovery(RdmUid::BROADCAST_ALL, src, tn, PID_DISC_UNIQUE_BRANCH, pd);
    enttec_wrap(ENTTEC_LABEL_SEND_RDM_DISCOVERY, &pkt.encode())
}

/// Encode an ANSI E1.20 `DISC_UNIQUE_BRANCH` wire response (for unit tests & collision simulation).
pub fn encode_disc_unique_branch_reply(uid: RdmUid) -> [u8; 24] {
    let mut out = [0xFEu8; 24];
    out[7] = 0xAA;
    let raw = uid.to_bytes();
    let mut sum = 0u16;
    for i in 0..6 {
        let hi = raw[i] | 0xAA;
        let lo = raw[i] | 0x55;
        out[8 + i * 2] = hi;
        out[9 + i * 2] = lo;
        sum = sum.wrapping_add(u16::from(hi)).wrapping_add(u16::from(lo));
    }
    let cs = sum.to_be_bytes();
    out[20] = cs[0] | 0xAA;
    out[21] = cs[0] | 0x55;
    out[22] = cs[1] | 0xAA;
    out[23] = cs[1] | 0x55;
    out
}

/// Decode an ANSI E1.20 `DISC_UNIQUE_BRANCH` serial reply (preamble `0xFE..0xAA`, 12B masked UID, 4B masked checksum).
/// Returns `None` on malformed or colliding replies (triggering binary-tree split).
pub fn decode_disc_unique_branch_reply(raw: &[u8]) -> Option<RdmUid> {
    let sep = raw.iter().position(|&b| b == 0xAA)?;
    if raw.len() < sep + 1 + 16 {
        return None;
    }
    let eu = &raw[sep + 1..sep + 13];
    let ec = &raw[sep + 13..sep + 17];
    let expected_cs: u16 = eu.iter().fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)));
    let cs_hi = ec[0] & ec[1];
    let cs_lo = ec[2] & ec[3];
    if u16::from_be_bytes([cs_hi, cs_lo]) != expected_cs {
        return None;
    }
    let mut uid_bytes = [0u8; 6];
    for i in 0..6 {
        uid_bytes[i] = eu[i * 2] & eu[i * 2 + 1];
    }
    RdmUid::from_bytes(&uid_bytes)
}

/* ---- High-Level RDM Device Model, Confirmation Gate & Audit Log ---- */

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RdmTransport {
    ArtNet {
        node_ip: String,
        port: u16,
        universe: u16,
    },
    UsbDmxPro {
        universe: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RdmDevice {
    pub uid: RdmUid,
    pub transport: RdmTransport,
    pub universe: u16,
    pub dmx_address: u16,
    pub footprint: u16,
    pub personality: u8,
    pub personality_count: u8,
    pub personality_label: String,
    pub manufacturer: String,
    pub model: String,
    pub label: String,
    pub identifying: bool,
    pub sensors: Vec<(RdmSensorDef, Option<RdmSensorValue>)>,
    pub status_messages: Vec<RdmStatusMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RdmWriteOp {
    SetDmxAddress { old_address: u16, new_address: u16 },
    SetPersonality { old_personality: u8, new_personality: u8 },
    SetDeviceLabel { old_label: String, new_label: String },
}

/// Summary object displayed in the mandatory RDM write confirmation dialog before any SET is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRdmWrite {
    pub uid: RdmUid,
    pub node_label: String,
    pub universe: u16,
    pub fixture_id: Option<u32>,
    pub op: RdmWriteOp,
    pub patch_ok: bool,
    pub warning: Option<String>,
}

/// Proof-of-confirmation token required by `RdmController::execute_confirmed_write`.
/// Private inner field guarantees no code path can perform an RDM SET without `PendingRdmWrite::confirm(true)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedRdmWrite {
    pending: PendingRdmWrite,
}

impl PendingRdmWrite {
    pub fn confirm(self, user_confirmed: bool) -> Result<ConfirmedRdmWrite, String> {
        if !user_confirmed {
            return Err("RDM write cancelled: explicit operator confirmation is required.".into());
        }
        Ok(ConfirmedRdmWrite { pending: self })
    }
}

impl ConfirmedRdmWrite {
    pub fn pending(&self) -> &PendingRdmWrite {
        &self.pending
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RdmAuditEntry {
    pub timestamp: String,
    pub action: String,
    pub uid: String,
    pub universe: u16,
    pub detail: String,
    pub outcome: String,
}

impl RdmAuditEntry {
    pub fn format_line(&self) -> String {
        format!(
            "{} | {} | {} | U{} | {} | {}",
            self.timestamp, self.action, self.uid, self.universe, self.detail, self.outcome
        )
    }

    pub fn parse_line(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split(" | ").collect();
        if parts.len() < 6 {
            return None;
        }
        let universe = parts[3].strip_prefix('U')?.parse::<u16>().ok()?;
        Some(Self {
            timestamp: parts[0].to_string(),
            action: parts[1].to_string(),
            uid: parts[2].to_string(),
            universe,
            detail: parts[4].to_string(),
            outcome: parts[5..].join(" | "),
        })
    }
}

fn utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("T+{secs}s")
}

/* ---- RDM Controller (Zero Unprompted Traffic) ---- */

pub struct RdmController {
    pub devices: Vec<RdmDevice>,
    pub audit_log: Vec<RdmAuditEntry>,
    pub last_error: Option<String>,
    src_uid: RdmUid,
    next_tn: u8,
    audit_path_override: Option<PathBuf>,
}

impl Default for RdmController {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            audit_log: Vec::new(),
            last_error: None,
            src_uid: CONTROLLER_UID,
            next_tn: 1,
            audit_path_override: None,
        }
    }
}

impl RdmController {
    pub fn audit_log_path(&self) -> PathBuf {
        self.audit_path_override
            .clone()
            .unwrap_or_else(|| crate::files::app_support_dir().join("rdm_audit.log"))
    }

    pub fn set_audit_log_path(&mut self, path: PathBuf) {
        self.audit_path_override = Some(path);
    }

    pub fn load_audit_log(&mut self) {
        let path = self.audit_log_path();
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        self.audit_log = text
            .lines()
            .filter_map(RdmAuditEntry::parse_line)
            .collect();
    }

    fn record_audit(&mut self, action: &str, uid: RdmUid, universe: u16, detail: String, outcome: &str) -> RdmAuditEntry {
        let entry = RdmAuditEntry {
            timestamp: utc_timestamp(),
            action: action.to_string(),
            uid: uid.to_string(),
            universe,
            detail,
            outcome: outcome.to_string(),
        };
        let path = self.audit_log_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{}", entry.format_line());
        }
        self.audit_log.push(entry.clone());
        entry
    }

    fn alloc_tn(&mut self) -> u8 {
        let tn = self.next_tn;
        self.next_tn = self.next_tn.wrapping_add(1);
        if self.next_tn == 0 {
            self.next_tn = 1;
        }
        tn
    }

    fn open_artnet_socket(port: u16) -> io::Result<UdpSocket> {
        let sock = if port == 6454 {
            bind_udp_reuse(6454).or_else(|_| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)))?
        } else {
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_read_timeout(Some(Duration::from_millis(80)));
        Ok(sock)
    }

    fn artnet_exchange(
        &mut self,
        sock: &UdpSocket,
        node_ip: Ipv4Addr,
        port: u16,
        universe: u16,
        req: &RdmPacket,
        timeout_ms: u64,
    ) -> Result<RdmPacket, String> {
        let (net, addr) = universe_to_artnet_net_addr(universe);
        let wire = art_rdm_packet(net, addr, req);
        sock.send_to(&wire, (node_ip, port))
            .map_err(|e| format!("Failed sending ArtRdm to {node_ip}:{port}: {e}"))?;

        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(80));
        let mut buf = [0u8; 1024];
        while Instant::now() < deadline {
            match sock.recv_from(&mut buf) {
                Ok((n, SocketAddr::V4(_))) => {
                    let Some((u, resp)) = parse_art_rdm_packet(&buf[..n]) else {
                        continue;
                    };
                    if u != universe || resp.src_uid != req.dest_uid || resp.tn != req.tn {
                        continue;
                    }
                    if resp.port_or_response == RESPONSE_TYPE_ACK_TIMER && resp.param_data.len() >= 2 {
                        let wait_tenths = u16::from_be_bytes([resp.param_data[0], resp.param_data[1]]) as u64;
                        std::thread::sleep(Duration::from_millis((wait_tenths * 100).clamp(20, 500)));
                        let q_tn = self.alloc_tn();
                        let q_req = RdmPacket::get(
                            req.dest_uid,
                            self.src_uid,
                            q_tn,
                            PID_QUEUED_MESSAGE,
                            vec![STATUS_GET_LAST_MESSAGE],
                        );
                        return self.artnet_exchange(sock, node_ip, port, universe, &q_req, timeout_ms);
                    }
                    return Ok(resp);
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(format!("ArtRdm socket error: {e}")),
            }
        }
        Err(format!("RDM timeout waiting for {} (PID 0x{:04X}).", req.dest_uid, req.pid))
    }

    fn usb_pro_exchange(
        &mut self,
        output: &Output,
        req: &RdmPacket,
        timeout_ms: u32,
    ) -> Result<RdmPacket, String> {
        let reply = output.send_usb_pro_rdm(UsbProRdmRequest {
            label: ENTTEC_LABEL_SEND_RDM,
            payload: req.encode(),
            timeout_ms,
        })?;
        if reply.timed_out || reply.label == ENTTEC_LABEL_RDM_TIMEOUT {
            return Err(format!("USB Pro RDM timeout for {} (PID 0x{:04X}).", req.dest_uid, req.pid));
        }
        // Enttec Label 5 payload: [status_byte, rdm_bytes...]
        let body = if reply.label == ENTTEC_LABEL_RX_DMX && reply.payload.len() > 1 {
            &reply.payload[1..]
        } else {
            &reply.payload[..]
        };
        let resp = RdmPacket::decode(body)?;
        if resp.src_uid != req.dest_uid || resp.tn != req.tn {
            return Err("Unexpected USB Pro RDM responder or transaction number.".into());
        }
        Ok(resp)
    }

    fn exchange_for_transport(
        &mut self,
        transport: &RdmTransport,
        req: &RdmPacket,
        output: Option<&Output>,
    ) -> Result<RdmPacket, String> {
        match transport {
            RdmTransport::ArtNet { node_ip, port, universe } => {
                let ip = node_ip
                    .parse::<Ipv4Addr>()
                    .map_err(|_| format!("Invalid Art-Net node IP '{node_ip}'"))?;
                let sock = Self::open_artnet_socket(*port)
                    .map_err(|e| format!("Could not open ArtRdm UDP socket: {e}"))?;
                self.artnet_exchange(&sock, ip, *port, *universe, req, 400)
            }
            RdmTransport::UsbDmxPro { .. } => {
                let out = output.ok_or("USB DMX Pro output must be active for USB RDM.")?;
                self.usb_pro_exchange(out, req, 400)
            }
        }
    }

    fn query_device_details(
        &mut self,
        uid: RdmUid,
        transport: RdmTransport,
        universe: u16,
        output: Option<&Output>,
    ) -> RdmDevice {
        let mut dev = RdmDevice {
            uid,
            transport: transport.clone(),
            universe,
            dmx_address: 1,
            footprint: 0,
            personality: 1,
            personality_count: 1,
            personality_label: String::new(),
            manufacturer: String::new(),
            model: String::new(),
            label: String::new(),
            identifying: false,
            sensors: Vec::new(),
            status_messages: Vec::new(),
        };

        let tn = self.alloc_tn();
        let req_info = RdmPacket::get(uid, self.src_uid, tn, PID_DEVICE_INFO, vec![]);
        let mut sensor_count = 0u8;
        if let Ok(resp) = self.exchange_for_transport(&transport, &req_info, output) {
            if resp.port_or_response == RESPONSE_TYPE_ACK {
                if let Some(info) = RdmDeviceInfo::decode(&resp.param_data) {
                    dev.dmx_address = info.dmx_start_address;
                    dev.footprint = info.dmx_footprint;
                    dev.personality = info.current_personality;
                    dev.personality_count = info.personality_count;
                    sensor_count = info.sensor_count;
                }
            }
        }

        for pid in [
            PID_MANUFACTURER_LABEL,
            PID_DEVICE_MODEL_DESCRIPTION,
            PID_DEVICE_LABEL,
        ] {
            let tn = self.alloc_tn();
            let req = RdmPacket::get(uid, self.src_uid, tn, pid, vec![]);
            if let Ok(resp) = self.exchange_for_transport(&transport, &req, output) {
                if resp.port_or_response == RESPONSE_TYPE_ACK {
                    let txt = decode_rdm_ascii(&resp.param_data);
                    match pid {
                        PID_MANUFACTURER_LABEL => dev.manufacturer = txt,
                        PID_DEVICE_MODEL_DESCRIPTION => dev.model = txt,
                        PID_DEVICE_LABEL => dev.label = txt,
                        _ => {}
                    }
                }
            }
        }

        if dev.personality > 0 {
            let tn = self.alloc_tn();
            let req = RdmPacket::get(uid, self.src_uid, tn, PID_DMX_PERSONALITY_DESCRIPTION, vec![dev.personality]);
            if let Ok(resp) = self.exchange_for_transport(&transport, &req, output) {
                if resp.port_or_response == RESPONSE_TYPE_ACK {
                    if let Some(pd) = RdmPersonalityDesc::decode(&resp.param_data) {
                        dev.personality_label = pd.description;
                        if pd.dmx_slots > 0 {
                            dev.footprint = pd.dmx_slots;
                        }
                    }
                }
            }
        }

        for sid in 0..sensor_count.min(16) {
            let tn = self.alloc_tn();
            let req_def = RdmPacket::get(uid, self.src_uid, tn, PID_SENSOR_DEFINITION, vec![sid]);
            if let Ok(resp) = self.exchange_for_transport(&transport, &req_def, output) {
                if resp.port_or_response == RESPONSE_TYPE_ACK {
                    if let Some(def) = RdmSensorDef::decode(&resp.param_data) {
                        let tn2 = self.alloc_tn();
                        let req_val = RdmPacket::get(uid, self.src_uid, tn2, PID_SENSOR_VALUE, vec![sid]);
                        let val = self
                            .exchange_for_transport(&transport, &req_val, output)
                            .ok()
                            .filter(|r| r.port_or_response == RESPONSE_TYPE_ACK)
                            .and_then(|r| RdmSensorValue::decode(&r.param_data));
                        dev.sensors.push((def, val));
                    }
                }
            }
        }

        let tn = self.alloc_tn();
        let req_status = RdmPacket::get(uid, self.src_uid, tn, PID_STATUS_MESSAGES, vec![STATUS_ADVISORY]);
        if let Ok(resp) = self.exchange_for_transport(&transport, &req_status, output) {
            if resp.port_or_response == RESPONSE_TYPE_ACK {
                dev.status_messages = RdmStatusMessage::decode_list(&resp.param_data);
            }
        }

        dev
    }

    /// Discover RDM devices behind an Art-Net RDM gateway via `ArtTodRequest` + multi-block `ArtTodData`.
    pub fn discover_artnet(
        &mut self,
        node_ip: Ipv4Addr,
        port: u16,
        universe: u16,
        timeout_ms: u64,
    ) -> Result<Vec<RdmDevice>, String> {
        let universe = universe.max(1);
        let sock = Self::open_artnet_socket(port)
            .map_err(|e| format!("Failed opening Art-Net RDM UDP socket: {e}"))?;
        let (net, addr) = universe_to_artnet_net_addr(universe);
        let req = art_tod_request(net, &[addr]);
        sock.send_to(&req, (node_ip, port))
            .map_err(|e| format!("Failed sending ArtTodRequest to {node_ip}:{port}: {e}"))?;

        let mut uids = BTreeSet::new();
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(120));
        let mut buf = [0u8; 1500];
        while Instant::now() < deadline {
            match sock.recv_from(&mut buf) {
                Ok((n, SocketAddr::V4(_))) => {
                    let Some(tod) = parse_art_tod_data(&buf[..n]) else {
                        continue;
                    };
                    if tod.universe != universe || tod.command_response == 0xFF {
                        continue;
                    }
                    let expected_total = tod.uid_total as usize;
                    for u in tod.uids {
                        uids.insert(u);
                    }
                    if uids.len() >= expected_total {
                        break;
                    }
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(format!("ArtTodData receive error: {e}")),
            }
        }

        let transport = RdmTransport::ArtNet {
            node_ip: node_ip.to_string(),
            port,
            universe,
        };
        let mut discovered = Vec::new();
        for uid in uids {
            let dev = self.query_device_details(uid, transport.clone(), universe, None);
            if let Some(slot) = self.devices.iter_mut().find(|d| d.uid == uid) {
                *slot = dev.clone();
            } else {
                self.devices.push(dev.clone());
            }
            discovered.push(dev);
        }
        self.record_audit(
            "DISCOVER_ARTNET",
            RdmUid::BROADCAST_ALL,
            universe,
            format!("node={node_ip}:{port} found={}", discovered.len()),
            "OK",
        );
        self.last_error = None;
        Ok(discovered)
    }

    /// Discover RDM devices over an active Enttec USB DMX Pro link via binary-search `DISC_UNIQUE_BRANCH` + `MUTE`/`UN_MUTE`.
    pub fn discover_usb_pro(&mut self, output: &Output, universe: u16) -> Result<Vec<RdmDevice>, String> {
        let universe = universe.max(1);
        // 1. Broadcast DISC_UN_MUTE to all devices
        let unmute_tn = self.alloc_tn();
        let unmute = RdmPacket::discovery(RdmUid::BROADCAST_ALL, self.src_uid, unmute_tn, PID_DISC_UN_MUTE, vec![]);
        let _ = output.send_usb_pro_rdm(UsbProRdmRequest {
            label: ENTTEC_LABEL_SEND_RDM,
            payload: unmute.encode(),
            timeout_ms: 80,
        })?;

        // 2. Iterative binary search over 48-bit UID space (capped to prevent runaway loops)
        let mut stack: Vec<(u64, u64)> = vec![(0u64, 0x0000_FFFF_FFFF_FFFEu64)];
        let mut found_uids = BTreeSet::new();
        let mut probes = 0usize;
        while let Some((lo, hi)) = stack.pop() {
            if probes >= 256 || found_uids.len() >= 64 {
                break;
            }
            probes += 1;
            let tn = self.alloc_tn();
            let mut pd = Vec::with_capacity(12);
            pd.extend_from_slice(&RdmUid::from_u48(lo).to_bytes());
            pd.extend_from_slice(&RdmUid::from_u48(hi).to_bytes());
            let pkt = RdmPacket::discovery(RdmUid::BROADCAST_ALL, self.src_uid, tn, PID_DISC_UNIQUE_BRANCH, pd);
            let reply = output.send_usb_pro_rdm(UsbProRdmRequest {
                label: ENTTEC_LABEL_SEND_RDM_DISCOVERY,
                payload: pkt.encode(),
                timeout_ms: 60,
            })?;
            if reply.timed_out || reply.label == ENTTEC_LABEL_RDM_TIMEOUT || reply.payload.is_empty() {
                continue;
            }
            if let Some(uid) = decode_disc_unique_branch_reply(&reply.payload) {
                let mute_tn = self.alloc_tn();
                let mute = RdmPacket::discovery(uid, self.src_uid, mute_tn, PID_DISC_MUTE, vec![]);
                if self.usb_pro_exchange(output, &mute, 120).is_ok() {
                    found_uids.insert(uid);
                    // Re-probe this range in case another responder was masked
                    stack.push((lo, hi));
                    continue;
                }
            }
            if lo < hi {
                let mid = lo + (hi - lo) / 2;
                stack.push((mid + 1, hi));
                stack.push((lo, mid));
            }
        }

        let transport = RdmTransport::UsbDmxPro { universe };
        let mut discovered = Vec::new();
        for uid in found_uids {
            let dev = self.query_device_details(uid, transport.clone(), universe, Some(output));
            if let Some(slot) = self.devices.iter_mut().find(|d| d.uid == uid) {
                *slot = dev.clone();
            } else {
                self.devices.push(dev.clone());
            }
            discovered.push(dev);
        }
        self.record_audit(
            "DISCOVER_USB_PRO",
            RdmUid::BROADCAST_ALL,
            universe,
            format!("found={}", discovered.len()),
            "OK",
        );
        self.last_error = None;
        Ok(discovered)
    }

    /// Blink/identify a fixture via `IDENTIFY_DEVICE (0x1000)` (non-destructive).
    pub fn identify(
        &mut self,
        uid: RdmUid,
        on: bool,
        output: Option<&Output>,
    ) -> Result<(), String> {
        let (transport, universe) = {
            let dev = self
                .devices
                .iter()
                .find(|d| d.uid == uid)
                .ok_or_else(|| format!("RDM device {uid} not found."))?;
            (dev.transport.clone(), dev.universe)
        };
        let tn = self.alloc_tn();
        let req = RdmPacket::set(uid, self.src_uid, tn, PID_IDENTIFY_DEVICE, vec![u8::from(on)]);
        let resp = self.exchange_for_transport(&transport, &req, output)?;
        if resp.port_or_response != RESPONSE_TYPE_ACK {
            let msg = format!("IDENTIFY_DEVICE NACK (resp=0x{:02X})", resp.port_or_response);
            self.record_audit("IDENTIFY", uid, universe, format!("on={on}"), &msg);
            self.last_error = Some(msg.clone());
            return Err(msg);
        }
        if let Some(dev) = self.devices.iter_mut().find(|d| d.uid == uid) {
            dev.identifying = on;
        }
        self.record_audit("IDENTIFY", uid, universe, format!("on={on}"), "ACK");
        self.last_error = None;
        Ok(())
    }

    /// Refresh live `SENSOR_VALUE` and `STATUS_MESSAGES` for a discovered device.
    pub fn refresh_device_status(
        &mut self,
        uid: RdmUid,
        output: Option<&Output>,
    ) -> Result<(), String> {
        let (transport, sensor_ids) = {
            let dev = self
                .devices
                .iter()
                .find(|d| d.uid == uid)
                .ok_or_else(|| format!("RDM device {uid} not found."))?;
            (
                dev.transport.clone(),
                dev.sensors.iter().map(|(d, _)| d.sensor_id).collect::<Vec<_>>(),
            )
        };
        let mut updated_vals = Vec::new();
        for sid in sensor_ids {
            let tn = self.alloc_tn();
            let req = RdmPacket::get(uid, self.src_uid, tn, PID_SENSOR_VALUE, vec![sid]);
            let val = self
                .exchange_for_transport(&transport, &req, output)
                .ok()
                .filter(|r| r.port_or_response == RESPONSE_TYPE_ACK)
                .and_then(|r| RdmSensorValue::decode(&r.param_data));
            updated_vals.push((sid, val));
        }
        let tn = self.alloc_tn();
        let req_st = RdmPacket::get(uid, self.src_uid, tn, PID_STATUS_MESSAGES, vec![STATUS_ADVISORY]);
        let statuses = self
            .exchange_for_transport(&transport, &req_st, output)
            .ok()
            .filter(|r| r.port_or_response == RESPONSE_TYPE_ACK)
            .map(|r| RdmStatusMessage::decode_list(&r.param_data));

        if let Some(dev) = self.devices.iter_mut().find(|d| d.uid == uid) {
            for (sid, val) in updated_vals {
                if let Some(slot) = dev.sensors.iter_mut().find(|(d, _)| d.sensor_id == sid) {
                    slot.1 = val;
                }
            }
            if let Some(st) = statuses {
                dev.status_messages = st;
            }
        }
        Ok(())
    }

    /// Build a `PendingRdmWrite` for changing `DMX_START_ADDRESS (0x00F0)`. Must be confirmed before execution.
    pub fn prepare_set_address(
        &self,
        show: &Show,
        uid: RdmUid,
        new_address: u16,
        fixture_id: Option<u32>,
    ) -> Result<PendingRdmWrite, String> {
        if !(1..=512).contains(&new_address) {
            return Err(format!("DMX start address {new_address} is outside 1..=512."));
        }
        let dev = self
            .devices
            .iter()
            .find(|d| d.uid == uid)
            .ok_or_else(|| format!("RDM device {uid} not found."))?;
        let span = (dev.footprint as usize).max(1);
        if (new_address as usize) - 1 + span > 512 {
            return Err(format!(
                "Address {new_address} + footprint {span} exceeds channel 512."
            ));
        }
        let patch_ok = show.patch_ok(dev.universe, new_address, span, fixture_id);
        let warning = if !patch_ok {
            Some(format!(
                "U{}.{new_address} (footprint {span}) overlaps another patched fixture in the show.",
                dev.universe
            ))
        } else {
            None
        };
        let node_label = match &dev.transport {
            RdmTransport::ArtNet { node_ip, port, .. } => format!("Art-Net {node_ip}:{port}"),
            RdmTransport::UsbDmxPro { .. } => "USB DMX Pro".to_string(),
        };
        Ok(PendingRdmWrite {
            uid,
            node_label,
            universe: dev.universe,
            fixture_id,
            op: RdmWriteOp::SetDmxAddress {
                old_address: dev.dmx_address,
                new_address,
            },
            patch_ok,
            warning,
        })
    }

    /// Build a `PendingRdmWrite` for changing `DMX_PERSONALITY (0x00E0)`. Must be confirmed before execution.
    pub fn prepare_set_personality(
        &self,
        uid: RdmUid,
        new_personality: u8,
        fixture_id: Option<u32>,
    ) -> Result<PendingRdmWrite, String> {
        let dev = self
            .devices
            .iter()
            .find(|d| d.uid == uid)
            .ok_or_else(|| format!("RDM device {uid} not found."))?;
        let max_p = dev.personality_count.max(1);
        if new_personality == 0 || new_personality > max_p {
            return Err(format!(
                "Personality {new_personality} is outside 1..={max_p}."
            ));
        }
        let node_label = match &dev.transport {
            RdmTransport::ArtNet { node_ip, port, .. } => format!("Art-Net {node_ip}:{port}"),
            RdmTransport::UsbDmxPro { .. } => "USB DMX Pro".to_string(),
        };
        Ok(PendingRdmWrite {
            uid,
            node_label,
            universe: dev.universe,
            fixture_id,
            op: RdmWriteOp::SetPersonality {
                old_personality: dev.personality,
                new_personality,
            },
            patch_ok: true,
            warning: Some("Changing DMX personality may change fixture channel footprint.".into()),
        })
    }

    /// Reject and audit-log an unconfirmed RDM write attempt without sending any packets.
    pub fn reject_unconfirmed_write(&mut self, pending: &PendingRdmWrite) -> Result<(), String> {
        let detail = match &pending.op {
            RdmWriteOp::SetDmxAddress { old_address, new_address } => {
                format!("addr {old_address}->{new_address}")
            }
            RdmWriteOp::SetPersonality { old_personality, new_personality } => {
                format!("personality {old_personality}->{new_personality}")
            }
            RdmWriteOp::SetDeviceLabel { old_label, new_label } => {
                format!("label '{old_label}'->'{new_label}'")
            }
        };
        self.record_audit("SET_REJECTED", pending.uid, pending.universe, detail, "UNCONFIRMED");
        Err("RDM write requires explicit operator confirmation.".into())
    }

    /// Execute a confirmed RDM `SET`, verify via immediate post-ACK `GET`, update `Fixture.address` if verified,
    /// and append an entry to `rdm_audit.log`.
    pub fn execute_confirmed_write(
        &mut self,
        token: ConfirmedRdmWrite,
        show: Option<&mut Show>,
        output: Option<&Output>,
    ) -> Result<RdmAuditEntry, String> {
        let pending = token.pending;
        let transport = self
            .devices
            .iter()
            .find(|d| d.uid == pending.uid)
            .ok_or_else(|| format!("RDM device {} not found.", pending.uid))?
            .transport
            .clone();

        match &pending.op {
            RdmWriteOp::SetDmxAddress { old_address, new_address } => {
                let detail = format!("addr {old_address}->{new_address}");
                let tn = self.alloc_tn();
                let set_req = RdmPacket::set(
                    pending.uid,
                    self.src_uid,
                    tn,
                    PID_DMX_START_ADDRESS,
                    new_address.to_be_bytes().to_vec(),
                );
                let set_resp = self.exchange_for_transport(&transport, &set_req, output)?;
                if set_resp.port_or_response != RESPONSE_TYPE_ACK {
                    let outcome = format!("NACK(0x{:02X})", set_resp.port_or_response);
                    self.record_audit("SET_DMX_ADDRESS", pending.uid, pending.universe, detail, &outcome);
                    self.last_error = Some(outcome.clone());
                    return Err(format!("Device rejected DMX_START_ADDRESS SET: {outcome}"));
                }

                // Mandatory post-ACK GET verification before updating Lumora patch!
                let g_tn = self.alloc_tn();
                let get_req = RdmPacket::get(pending.uid, self.src_uid, g_tn, PID_DMX_START_ADDRESS, vec![]);
                let get_resp = self.exchange_for_transport(&transport, &get_req, output)?;
                if get_resp.port_or_response != RESPONSE_TYPE_ACK || get_resp.param_data.len() < 2 {
                    self.record_audit("SET_DMX_ADDRESS", pending.uid, pending.universe, detail, "VERIFY_GET_FAILED");
                    return Err("Post-ACK GET DMX_START_ADDRESS failed; Lumora patch NOT modified.".into());
                }
                let verified_addr = u16::from_be_bytes([get_resp.param_data[0], get_resp.param_data[1]]);
                if verified_addr != *new_address {
                    let outcome = format!("VERIFY_MISMATCH(got={verified_addr})");
                    self.record_audit("SET_DMX_ADDRESS", pending.uid, pending.universe, detail, &outcome);
                    return Err(format!(
                        "Device reported address {verified_addr} instead of {new_address}; Lumora patch NOT modified."
                    ));
                }

                if let Some(dev) = self.devices.iter_mut().find(|d| d.uid == pending.uid) {
                    dev.dmx_address = verified_addr;
                }
                if let (Some(show), Some(fid)) = (show, pending.fixture_id) {
                    if let Some(fx) = show.fixtures.iter_mut().find(|f| f.id == fid) {
                        fx.address = verified_addr;
                    }
                }
                let entry = self.record_audit("SET_DMX_ADDRESS", pending.uid, pending.universe, detail, "VERIFIED_OK");
                self.last_error = None;
                Ok(entry)
            }
            RdmWriteOp::SetPersonality { old_personality, new_personality } => {
                let detail = format!("personality {old_personality}->{new_personality}");
                let tn = self.alloc_tn();
                let set_req = RdmPacket::set(
                    pending.uid,
                    self.src_uid,
                    tn,
                    PID_DMX_PERSONALITY,
                    vec![*new_personality],
                );
                let set_resp = self.exchange_for_transport(&transport, &set_req, output)?;
                if set_resp.port_or_response != RESPONSE_TYPE_ACK {
                    let outcome = format!("NACK(0x{:02X})", set_resp.port_or_response);
                    self.record_audit("SET_PERSONALITY", pending.uid, pending.universe, detail, &outcome);
                    self.last_error = Some(outcome.clone());
                    return Err(format!("Device rejected DMX_PERSONALITY SET: {outcome}"));
                }

                let g_tn = self.alloc_tn();
                let get_req = RdmPacket::get(pending.uid, self.src_uid, g_tn, PID_DMX_PERSONALITY, vec![]);
                let get_resp = self.exchange_for_transport(&transport, &get_req, output)?;
                if get_resp.port_or_response != RESPONSE_TYPE_ACK || get_resp.param_data.is_empty() {
                    self.record_audit("SET_PERSONALITY", pending.uid, pending.universe, detail, "VERIFY_GET_FAILED");
                    return Err("Post-ACK GET DMX_PERSONALITY failed.".into());
                }
                let verified_p = get_resp.param_data[0];
                if verified_p != *new_personality {
                    let outcome = format!("VERIFY_MISMATCH(got={verified_p})");
                    self.record_audit("SET_PERSONALITY", pending.uid, pending.universe, detail, &outcome);
                    return Err(format!(
                        "Device reported personality {verified_p} instead of {new_personality}."
                    ));
                }
                if let Some(dev) = self.devices.iter_mut().find(|d| d.uid == pending.uid) {
                    dev.personality = verified_p;
                    if get_resp.param_data.len() >= 2 {
                        dev.personality_count = get_resp.param_data[1];
                    }
                }
                let entry = self.record_audit("SET_PERSONALITY", pending.uid, pending.universe, detail, "VERIFIED_OK");
                self.last_error = None;
                Ok(entry)
            }
            RdmWriteOp::SetDeviceLabel { old_label, new_label } => {
                let trimmed: String = new_label.chars().take(32).collect();
                let detail = format!("label '{old_label}'->'{trimmed}'");
                let tn = self.alloc_tn();
                let set_req = RdmPacket::set(
                    pending.uid,
                    self.src_uid,
                    tn,
                    PID_DEVICE_LABEL,
                    trimmed.as_bytes().to_vec(),
                );
                let set_resp = self.exchange_for_transport(&transport, &set_req, output)?;
                if set_resp.port_or_response != RESPONSE_TYPE_ACK {
                    let outcome = format!("NACK(0x{:02X})", set_resp.port_or_response);
                    self.record_audit("SET_DEVICE_LABEL", pending.uid, pending.universe, detail, &outcome);
                    return Err(format!("Device rejected DEVICE_LABEL SET: {outcome}"));
                }
                let g_tn = self.alloc_tn();
                let get_req = RdmPacket::get(pending.uid, self.src_uid, g_tn, PID_DEVICE_LABEL, vec![]);
                let get_resp = self.exchange_for_transport(&transport, &get_req, output)?;
                if get_resp.port_or_response != RESPONSE_TYPE_ACK {
                    self.record_audit("SET_DEVICE_LABEL", pending.uid, pending.universe, detail, "VERIFY_GET_FAILED");
                    return Err("Post-ACK GET DEVICE_LABEL failed.".into());
                }
                let verified_label = decode_rdm_ascii(&get_resp.param_data);
                if verified_label != trimmed.trim() {
                    let outcome = format!("VERIFY_MISMATCH(got='{verified_label}')");
                    self.record_audit("SET_DEVICE_LABEL", pending.uid, pending.universe, detail, &outcome);
                    return Err(format!("Device reported label '{verified_label}' instead of '{trimmed}'."));
                }
                if let Some(dev) = self.devices.iter_mut().find(|d| d.uid == pending.uid) {
                    dev.label = verified_label;
                }
                let entry = self.record_audit("SET_DEVICE_LABEL", pending.uid, pending.universe, detail, "VERIFIED_OK");
                self.last_error = None;
                Ok(entry)
            }
        }
    }
}
