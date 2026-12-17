//! Forward SMPTE LTC. A word describes its first sample, not the UI tick
//! at which the 80th bit happens to be consumed.
use crate::output::TimeSignal;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Decoder {
    sign: i8,
    run: u32,
    half: bool,
    bits: u128,
    valid: u8,
    next: Option<i64>,
    age: Option<Instant>,
    previous: Option<i64>,
    sum: f32,
    count: usize,
    phase: u32,
}

fn unpack(word: u64, fps: u32) -> Option<TimeSignal> {
    let bcd = |offset: u32, mask: u64| {
        let units = (word >> offset) & 15;
        let tens = (word >> (offset + 8)) & mask;
        (units < 10).then_some((units + 10 * tens) as u8)
    };
    let kind = match fps {
        24 => 0,
        25 => 1,
        30 => 3,
        _ => return None,
    };
    let df = (word & (1 << 10)) != 0;
    TimeSignal::hms(bcd(48, 3)?, bcd(32, 7)?, bcd(16, 7)?, bcd(0, 3)?, if df { 2 } else { kind })
}

impl Decoder {
    fn edge(&mut self, value: f32, period: f32) -> Option<u64> {
        let sign = if value > 0.025 {
            1
        } else if value < -0.025 {
            -1
        } else {
            self.sign
        };
        self.run = self.run.saturating_add(1);
        if self.sign == sign {
            return None;
        }
        let ready = self.sign != 0;
        self.sign = sign;
        let len = std::mem::take(&mut self.run) as f32 / period;
        if !ready {
            return None;
        }
        if !(0.32..=1.24).contains(&len) {
            self.valid = 0;
            self.half = false;
            return None;
        }
        let bit = len < 0.75;
        if bit && !self.half {
            self.half = true;
            return None;
        }
        if !bit && self.half {
            self.valid = 0;
        }
        self.half = false;
        self.bits = (self.bits >> 1) | ((bit as u128) << 79);
        self.valid = (self.valid + 1).min(80);
        if self.valid == 80 && (self.bits >> 64) as u16 == 0x3ffd_u16.reverse_bits() {
            self.valid = 0;
            return Some(self.bits as u64);
        }
        None
    }

    pub fn feed(
        &mut self,
        block: &crate::audio_in::Block,
        channel: usize,
        fps: u32,
        mut music: Option<&mut Vec<f32>>,
        out: &mut Vec<(Instant, TimeSignal)>,
    ) {
        let channels = block.channels;
        let rate = block.rate;
        if channel >= channels
            || !(32000..=192000).contains(&rate)
            || !matches!(fps, 24 | 25 | 30)
            || block.pcm.len() % channels != 0
        {
            return;
        }
        if self.next.is_some_and(|expected| expected != block.first)
            || self
                .age
                .is_some_and(|t| block.at.max(t).duration_since(block.at.min(t)) > Duration::from_millis(15))
        {
            *self = Self::default();
        }
        let samples = (block.pcm.len() / channels) as i64;
        self.next = Some(block.first + samples);
        self.age = Some(block.at + Duration::from_secs_f64(samples as f64 / rate as f64));
        let period = rate as f32 / (80 * fps) as f32;
        for (i, s) in block.pcm.chunks_exact(channels).enumerate() {
            if let Some(buf) = music.as_deref_mut().filter(|_| channels > 1) {
                // Never mix the LTC channel into the FFT, even on stereo loopback.
                self.sum += s.iter().enumerate().filter(|(j, _)| *j != channel).map(|(_, v)| v).sum::<f32>()
                    / (channels - 1) as f32;
                self.count += 1;
                self.phase += crate::audio_in::AUDIO_SR as u32;
                if self.phase >= rate {
                    buf.push(self.sum / self.count as f32);
                    self.phase -= rate;
                    self.count = 0;
                    self.sum = 0.;
                }
            }
            let Some(bits) = self.edge(s[channel], period) else {
                continue;
            };
            let end = block.first + i as i64;
            let last = self.previous.replace(end);
            // Reject a different frame rate that happens to pass edge tolerances.
            if !last.is_some_and(|prev| (((end - prev) as f32 / (80. * period)) - 1.).abs() < 0.03) {
                continue;
            }
            if let Some(signal) = unpack(bits, fps) {
                let end_time = block.at + Duration::from_secs_f64(i as f64 / rate as f64);
                if let Some(start) = end_time.checked_sub(Duration::from_secs_f64(1. / fps as f64)) {
                    out.push((start, signal));
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::audio_in::{AudioAnalyzer, Block};
    // Independent biphase-mark writer. Frame labels start four frames before 01:00:00:00.
    pub(crate) fn pcm(rate: u32, fps: u32, polarity: f32) -> Vec<f32> {
        let mut wave = vec![];
        let mut value = 0.28 * polarity;
        let mut half_ticks = 0u64;
        for number in 3600 * fps - 4..3600 * fps + 10 {
            let mut bits = [false; 80];
            for (idx, v) in [number % fps, number / fps % 60, number / fps / 60 % 60, number / fps / 3600]
                .into_iter()
                .enumerate()
            {
                for b in 0..4 {
                    bits[idx * 16 + b] = (v % 10) & (1 << b) != 0;
                    bits[idx * 16 + 8 + b] = (v / 10) & (1 << b) != 0;
                }
            }
            for (i, b) in b"0011111111111101".iter().enumerate() {
                bits[64 + i] = *b == b'1';
            }
            if bits.iter().filter(|&&v| !v).count() % 2 != 0 {
                bits[if fps == 25 { 59 } else { 27 }] = true;
            }
            for bit in bits {
                for half in 0..2 {
                    if half == 0 || bit {
                        value = -value;
                    }
                    half_ticks += 1;
                    let next = (half_ticks * rate as u64 / (fps * 160) as u64) as usize;
                    wave.resize(next, value);
                }
            }
        }
        wave
    }
    pub(crate) fn decode(
        wave: &[f32],
        rate: u32,
        fps: u32,
        ch: usize,
        gap: Option<usize>,
        t: Instant,
    ) -> (Vec<(Instant, TimeSignal)>, Vec<f32>) {
        let mut decoder = Decoder::default();
        let mut frames = vec![];
        let mut music = vec![];
        for (i, chunk) in wave.chunks(503).enumerate() {
            if Some(i) == gap {
                continue;
            }
            let mut pcm = vec![];
            for (j, &pulse) in chunk.iter().enumerate() {
                let m = ((i * 503 + j) as f32 * 440. * std::f32::consts::TAU / rate as f32).sin() * 0.4;
                let mut pair = [m, m];
                pair[ch] = pulse;
                pcm.extend(pair);
            }
            let block = Block {
                pcm,
                first: (i * 503) as i64,
                at: t + Duration::from_secs_f64((i * 503) as f64 / rate as f64),
                rate,
                channels: 2,
            };
            decoder.feed(&block, ch, fps, Some(&mut music), &mut frames);
        }
        (frames, music)
    }
    #[test]
    fn ltc_decodes_either_channel_and_polarity_without_leaking_into_music() {
        for rate in [44100, 48000] {
            for fps in [24, 25, 30] {
                let t = Instant::now();
                let wave = pcm(rate, fps, 1.);
                let (a, music) = decode(&wave, rate, fps, 0, None, t);
                let (b, right_music) = decode(&pcm(rate, fps, -1.), rate, fps, 1, None, t);
                let (_, reference) = decode(&vec![0.; wave.len()], rate, fps, 0, None, t);
                assert_eq!(a, b);
                assert!(a.len() >= 11, "{rate}/{fps} {a:?}");
                for &(stamp, signal) in &a {
                    let TimeSignal::Frame { number, fps: r } = signal else { panic!() };
                    assert_eq!(r, fps);
                    let expected = (number + 4 - 3600 * fps) as f64 / fps as f64;
                    assert!((stamp.duration_since(t).as_secs_f64() - expected).abs() < 2. / rate as f64);
                }
                assert_eq!(music, right_music);
                assert_eq!(music, reference);
                let analyse = |pcm: &[f32]| {
                    let mut a = AudioAnalyzer::default();
                    for s in pcm.chunks(512) {
                        a.feed_samples(s, s.len() as f32 / 11025.);
                    }
                    (a.bpm, a.spectrum, a.vu)
                };
                assert_eq!(analyse(&music), analyse(&reference));
            }
        }
    }
    #[test]
    fn discontinuity_discards_partial_word_and_invalid_clock_rates_do_not_lock() {
        let wave = pcm(48000, 25, 1.);
        let t = Instant::now();
        let (frames, _) = decode(&wave, 48000, 25, 1, Some(20), t);
        assert!(frames.iter().any(|(at, _)| at.duration_since(t).as_secs_f64() > 0.35));
        assert!(!frames.iter().any(|(at, _)| (0.20..0.28).contains(&at.duration_since(t).as_secs_f64())));
        assert!(decode(&wave, 48000, 30, 0, None, t).0.is_empty());
        assert!(decode(&wave, 48000, 24, 0, None, t).0.is_empty());
        assert_eq!(unpack(1 << 10, 30), Some(TimeSignal::DropFrame));
        assert_eq!(unpack(0xau64 << 16, 30), None);
        assert_eq!(unpack(0x20f, 25), None);
    }
}
