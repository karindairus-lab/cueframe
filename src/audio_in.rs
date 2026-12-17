use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    f32::consts::TAU,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Instant,Duration},
};

pub const AUDIO_SR: usize = 11025;
const FFT_N: usize = 512;
const BANDS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiveMusicalState {
    #[default]
    Waiting,
    Silence,
    Calm,
    Groove,
    Build,
    DropImpact,
    DropSustain,
    Breakdown,
}

impl LiveMusicalState {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            LiveMusicalState::Waiting => "Waiting",
            LiveMusicalState::Silence => "Silence",
            LiveMusicalState::Calm => "Calm",
            LiveMusicalState::Groove => "Groove",
            LiveMusicalState::Build => "Build",
            LiveMusicalState::DropImpact => "Drop Impact",
            LiveMusicalState::DropSustain => "Drop Sustain",
            LiveMusicalState::Breakdown => "Breakdown",
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub struct TrackMatch {
    pub track_index: usize,
    pub offset_s: f32,
    pub confidence: f32,
    pub matched_hashes: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct TrackRecognizer {
    edges: [usize; BANDS + 1],
    accum_dt: f32,
    elapsed_s: f32,
    frames: VecDeque<[u8; 16]>,
    hashes: VecDeque<(u32, u16)>,
}

#[allow(dead_code)]
fn recognizer_edges() -> [usize; BANDS + 1] {
    let f_min = 60.0f32;
    let f_max = 5000.0f32;
    let ratio = f_max / f_min;
    let mut edges = [1usize; BANDS + 1];
    for (i, slot) in edges.iter_mut().enumerate() {
        let hz = f_min * ratio.powf(i as f32 / BANDS as f32);
        let bin = ((hz * FFT_N as f32) / AUDIO_SR as f32).round() as usize;
        *slot = bin.clamp(1, FFT_N / 2 - 1);
    }
    for i in 1..=BANDS {
        if edges[i] <= edges[i - 1] {
            edges[i] = (edges[i - 1] + 1).min(FFT_N / 2);
        }
    }
    edges
}

impl Default for TrackRecognizer {
    fn default() -> Self {
        Self {
            edges: recognizer_edges(),
            accum_dt: 0.0,
            elapsed_s: 0.0,
            frames: VecDeque::with_capacity(128),
            hashes: VecDeque::with_capacity(256),
        }
    }
}

#[allow(dead_code)]
impl TrackRecognizer {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn feed_mags(&mut self, mags: &[f32; 256], dt: f32) {
        let dt = dt.clamp(0.0, 0.5);
        self.elapsed_s += dt;
        self.accum_dt += dt;
        if self.accum_dt < 0.05 && !self.frames.is_empty() {
            return;
        }
        while self.accum_dt >= 0.05 || self.frames.is_empty() {
            if self.accum_dt >= 0.05 {
                self.accum_dt -= 0.05;
            }
            let mut raw = [0.0f32; BANDS];
            let mut peak = 1e-6f32;
            for b in 0..BANDS {
                let a = self.edges[b];
                let end = self.edges[b + 1].max(a + 1).min(FFT_N / 2);
                let mean = mags[a..end].iter().sum::<f32>() / (end - a) as f32;
                raw[b] = mean;
                peak = peak.max(mean);
            }
            let frame: [u8; 16] = std::array::from_fn(|b| {
                ((raw[b] / peak).clamp(0.0, 1.0) * 255.0).round() as u8
            });
            if self.frames.len() >= 120 {
                self.frames.pop_front();
            }
            self.frames.push_back(frame);

            let n = self.frames.len();
            if n >= 4 {
                let t = n - 4;
                let f = &self.frames[t];
                let mut b1 = 0usize;
                let mut v1 = 0u8;
                let mut b1_2 = 0usize;
                let mut v2 = 0u8;
                for (idx, &val) in f.iter().enumerate() {
                    if val > v1 {
                        v2 = v1;
                        b1_2 = b1;
                        v1 = val;
                        b1 = idx;
                    } else if val > v2 {
                        v2 = val;
                        b1_2 = idx;
                    }
                }
                let fut = &self.frames[t + 3];
                let mut b2 = 0usize;
                let mut fv = 0u8;
                for (idx, &val) in fut.iter().enumerate() {
                    if val > fv {
                        fv = val;
                        b2 = idx;
                    }
                }
                if v1 >= 8 && fv >= 8 {
                    let hash = ((b1 as u32) << 12)
                        | ((b1_2 as u32) << 8)
                        | ((b2 as u32) << 4)
                        | 3u32;
                    let time_ds = ((self.elapsed_s - 0.15).max(0.0) * 10.0)
                        .round()
                        .clamp(0.0, u16::MAX as f32) as u16;
                    if self.hashes.len() >= 240 {
                        self.hashes.pop_front();
                    }
                    self.hashes.push_back((hash, time_ds));
                }
            }
            if self.accum_dt < 0.05 {
                break;
            }
        }
    }

    pub fn match_library(&self, tracks: &[crate::music::Track]) -> Option<TrackMatch> {
        if self.hashes.len() < 8 {
            return None;
        }
        let mut live_map: HashMap<u32, Vec<u16>> = HashMap::new();
        for &(h, t_ds) in &self.hashes {
            live_map.entry(h).or_default().push(t_ds);
        }

        let mut best: Option<TrackMatch> = None;
        for (track_idx, track) in tracks.iter().enumerate() {
            let Some(fp) = track.fingerprint.as_ref() else {
                continue;
            };
            if fp.hashes.is_empty() {
                continue;
            }
            let mut hist: HashMap<i32, usize> = HashMap::new();
            for &(h, track_ds) in &fp.hashes {
                if let Some(live_times) = live_map.get(&h) {
                    for &live_ds in live_times {
                        let delta = (track_ds as i32 - live_ds as i32).div_euclid(2);
                        *hist.entry(delta).or_insert(0) += 1;
                    }
                }
            }
            if let Some((&best_bin, &count)) = hist.iter().max_by_key(|(_, &c)| c) {
                let confidence = (count as f32 / self.hashes.len().max(1) as f32).clamp(0.0, 1.0);
                if count >= 5 && confidence >= 0.15 {
                    let offset_s = ((best_bin * 2) as f32 * 0.1 + self.elapsed_s)
                        .clamp(0.0, track.duration.max(0.0));
                    if best.as_ref().map_or(true, |b| count > b.matched_hashes) {
                        best = Some(TrackMatch {
                            track_index: track_idx,
                            offset_s,
                            confidence,
                            matched_hashes: count,
                        });
                    }
                }
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Genre {
    #[default]
    Auto,
    Edm,
    PopLatin,
    HipHop,
    Ballad,
    RockDnb,
}

impl Genre {
    pub const ALL: [Genre; 6] = [
        Genre::Auto,
        Genre::Edm,
        Genre::PopLatin,
        Genre::HipHop,
        Genre::Ballad,
        Genre::RockDnb,
    ];

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Genre::Auto => "Auto",
            Genre::Edm => "EDM / House",
            Genre::PopLatin => "Pop / Latin",
            Genre::HipHop => "Hip-Hop / R&B",
            Genre::Ballad => "Ballad / Acoustic",
            Genre::RockDnb => "Rock / DnB",
        }
    }

    pub fn bpm_range(self) -> (f32, f32) {
        match self {
            Genre::Auto => (30., 300.),
            Genre::Edm => (118., 145.),
            Genre::PopLatin => (85., 125.),
            Genre::HipHop => (65., 105.),
            Genre::Ballad => (55., 90.),
            Genre::RockDnb => (130., 185.),
        }
    }

    /// Fold 2x / 0.5x octave ambiguity into the genre's BPM range.
    pub fn clamp_octave(self, bpm: f32) -> f32 {
        let (lo, hi) = self.bpm_range();
        if !bpm.is_finite() || bpm <= 0.0 {
            return if matches!(self, Genre::Auto) {
                120.0
            } else {
                (lo + hi) * 0.5
            };
        }
        let mut v = bpm;
        for _ in 0..4 {
            if v < lo && v * 2.0 <= hi * 1.15 {
                v *= 2.0;
            } else if v > hi && v * 0.5 >= lo * 0.85 {
                v *= 0.5;
            } else {
                break;
            }
        }
        v.clamp(lo, hi)
    }
}

fn fft_512(re: &mut [f32; FFT_N], im: &mut [f32; FFT_N]) {
    let mut j = 0usize;
    for i in 1..FFT_N {
        let mut bit = FFT_N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= FFT_N {
        let (si, co) = (-TAU / len as f32).sin_cos();
        for start in (0..FFT_N).step_by(len) {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for i in start..start + len / 2 {
                let k = i + len / 2;
                let tr = re[k] * wr - im[k] * wi;
                let ti = re[k] * wi + im[k] * wr;
                re[k] = re[i] - tr;
                im[k] = im[i] - ti;
                re[i] += tr;
                im[i] += ti;
                (wr, wi) = (wr * co - wi * si, wr * si + wi * co);
            }
        }
        len *= 2;
    }
}

fn band_edges() -> [usize; BANDS + 1] {
    let f_min = 40.0f32;
    let f_max = 5200.0f32;
    let ratio = f_max / f_min;
    let mut edges = [1usize; BANDS + 1];
    for (i, slot) in edges.iter_mut().enumerate() {
        let hz = f_min * ratio.powf(i as f32 / BANDS as f32);
        let bin = ((hz * FFT_N as f32) / AUDIO_SR as f32).round() as usize;
        *slot = bin.clamp(1, FFT_N / 2 - 1);
    }
    for i in 1..=BANDS {
        if edges[i] <= edges[i - 1] {
            edges[i] = (edges[i - 1] + 1).min(FFT_N / 2);
        }
    }
    edges
}

#[derive(Clone, Debug)]
pub struct AudioAnalyzer {
    pub vu: f32,
    pub spectrum: [f32; BANDS],
    pub bpm: f32,
    pub beat_pulse: bool,
    pub drop_detected: bool,
    pub is_silent: bool,
    pub waiting_for_music: bool,
    pub sensitivity: f32,
    pub silence_hold_s: f32,
    pub genre: Genre,
    pub bands4: [f32; 4],
    pub kick_pulse: bool,
    pub snare_pulse: bool,
    pub hat_pulse: bool,
    pub build_tension: f32,
    pub in_breakdown: bool,
    pub beat_phase: f32,
    pub bar_beat: u8,
    pub phrase_bars: u8,
    pub musical_state: LiveMusicalState,
    pub last_mags: [f32; 256],

    ring: [f32; FFT_N],
    ring_pos: usize,
    hann: [f32; FFT_N],
    edges: [usize; BANDS + 1],
    prev_mags: [f32; FFT_N / 2],
    flux_hist: VecDeque<f32>,
    energy_hist: VecDeque<(f32, f32)>,
    energy_time_sum: f32,
    energy_val_sum: f32,
    beat_times: VecDeque<f32>,
    elapsed_s: f32,
    last_beat_s: f32,
    last_drop_s: f32,
    silence_elapsed: f32,
    has_heard_music: bool,
    ema_b4: [f32; 4],
    last_kick_s: f32,
    last_snare_s: f32,
    last_hat_s: f32,
    long_vu_ema: f32,
    drop_sustain_s: f32,
}

impl Default for AudioAnalyzer {
    fn default() -> Self {
        let hann = std::array::from_fn(|i| 0.5 - 0.5 * (TAU * i as f32 / FFT_N as f32).cos());
        Self {
            vu: 0.0,
            spectrum: [0.0; BANDS],
            bpm: 120.0,
            beat_pulse: false,
            drop_detected: false,
            is_silent: true,
            waiting_for_music: true,
            sensitivity: 0.65,
            silence_hold_s: 2.0,
            genre: Genre::Auto,
            bands4: [0.0; 4],
            kick_pulse: false,
            snare_pulse: false,
            hat_pulse: false,
            build_tension: 0.0,
            in_breakdown: false,
            beat_phase: 0.0,
            bar_beat: 0,
            phrase_bars: 0,
            musical_state: LiveMusicalState::Waiting,
            last_mags: [0.0; 256],

            ring: [0.0; FFT_N],
            ring_pos: 0,
            hann,
            edges: band_edges(),
            prev_mags: [0.0; FFT_N / 2],
            flux_hist: VecDeque::with_capacity(48),
            energy_hist: VecDeque::with_capacity(128),
            energy_time_sum: 0.0,
            energy_val_sum: 0.0,
            beat_times: VecDeque::with_capacity(16),
            elapsed_s: 0.0,
            last_beat_s: -10.0,
            last_drop_s: -10.0,
            silence_elapsed: 0.0,
            has_heard_music: false,
            ema_b4: [0.0; 4],
            last_kick_s: -10.0,
            last_snare_s: -10.0,
            last_hat_s: -10.0,
            long_vu_ema: 0.0,
            drop_sustain_s: 0.0,
        }
    }
}

impl AudioAnalyzer {
    pub fn reset(&mut self) {
        let sens = self.sensitivity;
        let hold = self.silence_hold_s;
        let genre = self.genre;
        *self = Self::default();
        self.sensitivity = sens;
        self.silence_hold_s = hold;
        self.genre = genre;
    }

    pub fn feed_samples(&mut self, samples: &[f32], dt: f32) {
        let dt = dt.clamp(0.0, 0.5);
        self.elapsed_s += dt;
        self.beat_pulse = false;
        self.drop_detected = false;
        self.kick_pulse = false;
        self.snare_pulse = false;
        self.hat_pulse = false;

        if samples.is_empty() {
            let decay = (1.0 - dt * 6.0).clamp(0.0, 1.0);
            self.vu *= decay;
            for b in &mut self.spectrum {
                *b *= decay;
            }
            for b in &mut self.bands4 {
                *b *= decay;
            }
            self.update_silence(0.0, dt);
            self.musical_state = if self.waiting_for_music {
                LiveMusicalState::Waiting
            } else if self.is_silent {
                LiveMusicalState::Silence
            } else {
                LiveMusicalState::Calm
            };
            return;
        }

        // 1. RMS / VU
        let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / samples.len() as f32).sqrt();
        let target_vu = (rms * 3.5).clamp(0.0, 1.0);
        if target_vu >= self.vu {
            self.vu = self.vu * 0.25 + target_vu * 0.75;
        } else {
            let decay = (1.0 - dt * 5.0).clamp(0.4, 0.95);
            self.vu = self.vu * decay + target_vu * (1.0 - decay);
        }

        self.update_silence(rms, dt);

        // 2. Push into 512-sample ring buffer
        for &s in samples {
            self.ring[self.ring_pos] = s;
            self.ring_pos = (self.ring_pos + 1) % FFT_N;
        }

        // 3. Windowed 512-point FFT
        let mut re = [0.0f32; FFT_N];
        let mut im = [0.0f32; FFT_N];
        for i in 0..FFT_N {
            let idx = (self.ring_pos + i) % FFT_N;
            re[i] = self.ring[idx] * self.hann[i];
        }
        fft_512(&mut re, &mut im);

        let mut mags = [0.0f32; FFT_N / 2];
        let mut flux = 0.0f32;
        for k in 1..FFT_N / 2 {
            let mag = re[k].hypot(im[k]) / (FFT_N as f32 * 0.25);
            let log_mag = (mag * 12.0).ln_1p();
            mags[k] = log_mag;
            let diff = (log_mag - self.prev_mags[k]).max(0.0);
            // Weight low/mid frequencies slightly higher for percussion onsets.
            let weight = if k <= 24 { 1.6 } else if k <= 80 { 1.1 } else { 0.6 };
            flux += diff * weight;
            self.prev_mags[k] = log_mag;
        }
        flux /= (FFT_N / 2) as f32;
        self.last_mags = mags;

        // 4. 16-band spectrum
        for b in 0..BANDS {
            let a = self.edges[b];
            let end = self.edges[b + 1].max(a + 1).min(FFT_N / 2);
            let mean: f32 = mags[a..end].iter().sum::<f32>() / (end - a) as f32;
            let norm = (mean / 3.2).clamp(0.0, 1.0);
            if norm >= self.spectrum[b] {
                self.spectrum[b] = self.spectrum[b] * 0.3 + norm * 0.7;
            } else {
                self.spectrum[b] = self.spectrum[b] * 0.78 + norm * 0.22;
            }
        }

        // 4b. 4-band [sub_bass, low_mid, mid_vocal, high_perc] & transient pulses
        let hi_mean =
            (self.spectrum[12] + self.spectrum[13] + self.spectrum[14] + self.spectrum[15]) / 4.0;
        let hi_peak = self.spectrum[12..16]
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        self.bands4 = [
            (self.spectrum[0] + self.spectrum[1] + self.spectrum[2]) / 3.0,
            (self.spectrum[3] + self.spectrum[4] + self.spectrum[5] + self.spectrum[6]) / 4.0,
            (self.spectrum[7]
                + self.spectrum[8]
                + self.spectrum[9]
                + self.spectrum[10]
                + self.spectrum[11])
                / 5.0,
            (hi_mean * 0.5 + hi_peak * 0.5).clamp(0.0, 1.0),
        ];
        if !self.is_silent {
            if self.bands4[0] > self.ema_b4[0] * 1.32 + 0.04
                && (self.elapsed_s - self.last_kick_s) >= 0.16
            {
                self.kick_pulse = true;
                self.last_kick_s = self.elapsed_s;
            }
            let mid_comb = 0.5 * (self.bands4[1] + self.bands4[2]);
            let mid_ema = 0.5 * (self.ema_b4[1] + self.ema_b4[2]);
            if mid_comb > mid_ema * 1.35 + 0.04
                && (self.elapsed_s - self.last_snare_s) >= 0.16
            {
                self.snare_pulse = true;
                self.last_snare_s = self.elapsed_s;
            }
            if self.bands4[3] > self.ema_b4[3] * 1.35 + 0.015
                && (self.elapsed_s - self.last_hat_s) >= 0.08
            {
                self.hat_pulse = true;
                self.last_hat_s = self.elapsed_s;
            }
        }
        let ema_a = (dt * 3.5).clamp(0.02, 0.4);
        for k in 0..4 {
            self.ema_b4[k] = self.ema_b4[k] * (1.0 - ema_a) + self.bands4[k] * ema_a;
        }

        // 5. Onset flux history & beat detection
        if self.flux_hist.len() >= 43 {
            self.flux_hist.pop_front();
        }
        self.flux_hist.push_back(flux);

        let sens = self.sensitivity.clamp(0.05, 1.0);
        let bass_energy = (self.spectrum[0] + self.spectrum[1] + self.spectrum[2]) / 3.0;
        let short_energy = bass_energy + flux * 2.5;

        // Compute 4-second rolling average BEFORE pushing current spike so drops stand out clearly.
        let avg_4s = if self.energy_time_sum > 0.25 {
            self.energy_val_sum / self.energy_time_sum
        } else {
            0.0
        };

        if !self.is_silent && self.flux_hist.len() >= 6 {
            let n = self.flux_hist.len() as f32;
            let mean = self.flux_hist.iter().sum::<f32>() / n;
            let var = self
                .flux_hist
                .iter()
                .map(|&v| (v - mean) * (v - mean))
                .sum::<f32>()
                / n;
            let std = var.sqrt();
            // Higher sensitivity lowers the threshold multiplier (range ~0.75..2.3).
            let mult = 2.35 - sens * 1.6;
            let min_flux = 0.025 * (1.2 - sens * 0.7);
            let thresh = mean + mult * std;
            let min_gap = 0.24;

            if flux > thresh && flux > min_flux && (self.elapsed_s - self.last_beat_s) >= min_gap {
                self.beat_pulse = true;
                self.last_beat_s = self.elapsed_s;
                if self.beat_times.len() >= 16 {
                    self.beat_times.pop_front();
                }
                self.beat_times.push_back(self.elapsed_s);
                self.update_bpm();

                // Drop detection: short-term bass+flux > 1.8x 4s average on a beat.
                if avg_4s > 0.02
                    && short_energy > 1.8 * avg_4s
                    && (self.elapsed_s - self.last_drop_s) >= 2.0
                {
                    self.drop_detected = true;
                    self.last_drop_s = self.elapsed_s;
                }
            }
        }

        // Update 4-second rolling energy window
        if dt > 0.0 {
            self.energy_hist.push_back((dt, short_energy));
            self.energy_time_sum += dt;
            self.energy_val_sum += short_energy * dt;
            while self.energy_time_sum > 4.0 && self.energy_hist.len() > 1 {
                if let Some((old_dt, old_val)) = self.energy_hist.pop_front() {
                    self.energy_time_sum = (self.energy_time_sum - old_dt).max(0.0);
                    self.energy_val_sum = (self.energy_val_sum - old_val * old_dt).max(0.0);
                }
            }
        }

        // 6. Build tension, breakdown, PLL beat phase, and musical state
        if !self.is_silent && dt > 0.0 {
            let slow_a = (dt * 0.25).clamp(0.005, 0.15);
            self.long_vu_ema = self.long_vu_ema * (1.0 - slow_a) + self.vu * slow_a;

            // Build tension rises when high_perc is elevated while sub_bass is dipping/low.
            if self.drop_detected {
                self.build_tension = 0.0;
                self.drop_sustain_s = 4.0;
            } else {
                if self.drop_sustain_s > 0.0 {
                    self.drop_sustain_s = (self.drop_sustain_s - dt).max(0.0);
                }
                let high_dom = self.bands4[3] > 0.015 && self.bands4[3] > self.bands4[0] * 1.15;
                if high_dom && self.bands4[0] < 0.25 {
                    self.build_tension = (self.build_tension + dt * 0.45).clamp(0.0, 1.0);
                } else {
                    self.build_tension = (self.build_tension - dt * 0.6).clamp(0.0, 1.0);
                }
            }

            // Breakdown when energy drops well below recent sustained average.
            if self.drop_detected || self.vu > self.long_vu_ema * 0.85 {
                self.in_breakdown = false;
            } else if self.has_heard_music
                && self.long_vu_ema > 0.20
                && self.vu < self.long_vu_ema * 0.55
                && self.bands4[0] < 0.20
            {
                self.in_breakdown = true;
            }

            // PLL beat phase & bar/phrase tracking
            self.beat_phase += dt * (self.bpm.max(30.0) / 60.0);
            while self.beat_phase >= 1.0 {
                self.beat_phase -= 1.0;
                self.bar_beat = (self.bar_beat + 1) % 4;
                if self.bar_beat == 0 {
                    self.phrase_bars = (self.phrase_bars + 1) % 8;
                }
            }
            if self.beat_pulse {
                if self.beat_phase > 0.5 {
                    self.bar_beat = (self.bar_beat + 1) % 4;
                    if self.bar_beat == 0 {
                        self.phrase_bars = (self.phrase_bars + 1) % 8;
                    }
                    self.beat_phase = (self.beat_phase - (self.beat_phase - 1.0) * 0.35).rem_euclid(1.0);
                } else {
                    self.beat_phase = (self.beat_phase * 0.65).clamp(0.0, 1.0);
                }
            }
            if self.drop_detected {
                self.beat_phase = 0.0;
                self.bar_beat = 0;
                self.phrase_bars = 0;
            }
        }

        self.musical_state = if self.waiting_for_music {
            LiveMusicalState::Waiting
        } else if self.is_silent {
            LiveMusicalState::Silence
        } else if self.drop_detected {
            LiveMusicalState::DropImpact
        } else if self.drop_sustain_s > 0.0 && self.bands4[0] > 0.22 {
            LiveMusicalState::DropSustain
        } else if self.in_breakdown {
            LiveMusicalState::Breakdown
        } else if self.build_tension >= 0.30 {
            LiveMusicalState::Build
        } else if self.vu >= 0.22 || self.bands4[0] >= 0.20 {
            LiveMusicalState::Groove
        } else {
            LiveMusicalState::Calm
        };
    }

    fn update_silence(&mut self, rms: f32, dt: f32) {
        let sens = self.sensitivity.clamp(0.05, 1.0);
        let silence_thresh = 0.004 + (1.0 - sens) * 0.012;
        if rms < silence_thresh {
            self.silence_elapsed += dt;
            if self.silence_elapsed >= self.silence_hold_s.max(0.1) {
                self.is_silent = true;
            }
            if !self.has_heard_music {
                self.waiting_for_music = true;
            }
        } else {
            self.silence_elapsed = 0.0;
            self.is_silent = false;
            self.waiting_for_music = false;
            self.has_heard_music = true;
        }
    }

    fn update_bpm(&mut self) {
        if self.beat_times.len() < 3 {
            return;
        }
        let mut iois: Vec<f32> = self
            .beat_times
            .iter()
            .zip(self.beat_times.iter().skip(1))
            .map(|(&a, &b)| b - a)
            .filter(|&d| (0.20..=2.50).contains(&d))
            .collect();
        if iois.len() < 2 {
            return;
        }
        iois.sort_by(f32::total_cmp);
        let mid = iois.len() / 2;
        let median_ioi = if iois.len() % 2 == 1 {
            iois[mid]
        } else {
            0.5 * (iois[mid - 1] + iois[mid])
        };
        if median_ioi <= 0.0 {
            return;
        }
        let raw_bpm = 60.0 / median_ioi;
        let clamped = self.genre.clamp_octave(raw_bpm);
        // Smooth BPM updates while allowing quick convergence on initial beats.
        let alpha = if self.beat_times.len() <= 5 { 0.5 } else { 0.25 };
        self.bpm = self.bpm * (1.0 - alpha) + clamped * alpha;
    }
}

pub(crate) struct Block{
    pub pcm:Vec<f32>,
    pub first:i64,
    pub at:Instant,
    pub rate:u32,
    pub channels:usize,
}

type Sink=extern "C" fn(*const std::ffi::c_void,*const f32,usize,i64,u64);
struct SinkContext{tx:SyncSender<Block>,channels:usize,rate:u32}
struct Capture{
    handle:usize,
    _context:Box<SinkContext>,
    rx:Receiver<Block>,
}

impl Drop for Capture{
    fn drop(&mut self){
        #[cfg(target_os="macos")]
        unsafe{cf_close_audio_input(self.handle as *mut _);}
    }
}

struct LtcInput {
    device:u32,channel:usize,fps:u32,
    capture:Option<Capture>,
    decoder:crate::ltc::Decoder,
    last:Instant,
    check:Instant,
    signal:Option<Instant>,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn cf_audio_input_count() -> usize;
    fn cf_audio_input_info(
        i: usize,
        name: *mut std::ffi::c_char,
        len: usize,
        is_loopback: *mut std::ffi::c_int,
    ) -> u32;
    fn cf_open_audio_input(device_id:u32,channels:u32,rate:u32,context:*const std::ffi::c_void,sink:Sink)->*mut std::ffi::c_void;
    fn cf_input_channels(device_id:u32)->u32;
    fn cf_input_rate(device_id:u32)->u32;
    fn cf_audio_permission(request:i32)->i32;
    fn cf_close_audio_input(handle: *mut std::ffi::c_void);
}

// AudioQueueDispose is synchronous. Each queue keeps its own boxed sender
// until its last callback has returned, even if a preview desk was dropped.
extern "C" fn receive(context:*const std::ffi::c_void,samples:*const f32,count:usize,first:i64,age_ns:u64){
    if context.is_null()||samples.is_null()||count==0||count>512*256{return;}
    let sink=unsafe{&*context.cast::<SinkContext>()};
    let Some(at)=Instant::now().checked_sub(Duration::from_nanos(age_ns)) else{return;};
    let pcm=unsafe{std::slice::from_raw_parts(samples,count)}.to_vec();
    let _=sink.tx.try_send(Block{pcm,at,first,rate:sink.rate,channels:sink.channels});
}
impl Capture {
    #[cfg(target_os="macos")]
    fn open(device:u32,channels:u32,rate:u32)->Result<Self,String>{
        let (tx,rx)=mpsc::sync_channel(64);
        let context=Box::new(SinkContext{tx,channels:channels as usize,rate});
        let handle=unsafe{cf_open_audio_input(device,channels,rate,(&*context as *const SinkContext).cast(),receive)} as usize;
        if handle==0{return Err("Cannot open the selected audio input. Check the device and its format.".into());}
        Ok(Self{handle,_context:context,rx})
    }
}
pub fn input_channels(device:u32)->usize{
    #[cfg(target_os="macos")]
    unsafe{return cf_input_channels(device) as usize;}
    #[cfg(not(target_os="macos"))]
    {let _=device;0}
}
fn permission(request:bool)->i32{
    #[cfg(target_os="macos")]
    unsafe{return cf_audio_permission(request as i32);}
    #[cfg(not(target_os="macos"))]
    {let _=request;-1}
}

pub struct LiveAudio {
    pub analyzer: AudioAnalyzer,
    /// `(device_id, display_name, is_loopback)`
    pub devices: Vec<(u32, String, bool)>,
    pub selected: usize,
    pub listening: bool,
    pub info: String,
    capture:Option<Capture>,
    device:Option<u32>,
    ltc:Option<LtcInput>,
    split_music:Vec<f32>,
    since_last_chunk_s: f32,
}

impl Default for LiveAudio {
    fn default() -> Self {
        Self {
            analyzer: AudioAnalyzer::default(),
            devices: Vec::new(),
            selected: 0,
            listening: false,
            info: String::new(),
            capture:None,device:None,ltc:None,split_music:vec![],
            since_last_chunk_s: 0.0,
        }
    }
}

impl Drop for LiveAudio {
    fn drop(&mut self) {
        self.stop();
    }
}

impl LiveAudio {
    pub fn scan(&mut self) {
        let prev_id = self.devices.get(self.selected).map(|d| d.0);
        self.devices.clear();

        #[cfg(target_os = "macos")]
        unsafe {
            let count = cf_audio_input_count();
            for i in 0..count {
                let mut buf = [0 as std::ffi::c_char; 256];
                let mut loopback: std::ffi::c_int = 0;
                let id = cf_audio_input_info(i, buf.as_mut_ptr(), buf.len(), &mut loopback);
                if id != 0 {
                    let name = std::ffi::CStr::from_ptr(buf.as_ptr())
                        .to_string_lossy()
                        .into_owned();
                    let label = if name.is_empty() {
                        format!("Audio Input {}", i + 1)
                    } else {
                        name
                    };
                    self.devices.push((id, label, loopback != 0));
                }
            }
        }

        if let Some(id) = prev_id {
            if let Some(pos) = self.devices.iter().position(|d| d.0 == id) {
                self.selected = pos;
            } else {
                self.selected = 0;
            }
        } else {
            self.selected = 0;
        }

        #[cfg(target_os = "macos")]
        {
            let loopbacks = self.devices.iter().filter(|d| d.2).count();
            self.info = if self.devices.is_empty() {
                "No audio input devices found.".into()
            } else if loopbacks > 0 {
                format!(
                    "{} audio inputs ({} loopback).",
                    self.devices.len(),
                    loopbacks
                )
            } else {
                format!("{} audio inputs found.", self.devices.len())
            };
        }

        #[cfg(not(target_os = "macos"))]
        {
            self.info = "Live audio capture requires macOS CoreAudio.".into();
        }
    }

    pub fn start(&mut self) {
        self.stop();
        if self.devices.is_empty() {
            self.scan();
        }

        #[cfg(target_os = "macos")]
        {
            let Some((device_id,name,_))=self.devices.get(self.selected).cloned() else{
                self.info="No audio input device selected.".into();return;
            };
            let shared=self.ltc.as_ref().is_some_and(|l|l.device==device_id);
            if shared && input_channels(device_id)<2 {
                self.info="The only input channel is assigned to LTC.".into();return;
            }
            if !shared{
                match Capture::open(device_id,1,AUDIO_SR as u32){
                    Ok(input)=>self.capture=Some(input),
                    Err(e)=>{self.info=e;return;}
                }
            }
            self.device=Some(device_id);
            self.listening=true;
            self.analyzer.reset();
            self.info=format!("Listening: {name}");
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.listening = false;
            self.info = "Live audio capture is not supported on this platform.".into();
        }
    }

    pub fn stop(&mut self){
        self.capture=None;
        self.device=None;
        self.split_music.clear();
        self.listening=false;
        self.since_last_chunk_s=0.;
    }

    pub fn start_ltc(&mut self,device:u32,channel:usize,fps:u32)->Result<(),String>{
        self.stop_ltc();
        if device==0 || input_channels(device)<=channel{return Err("Select a connected LTC input and channel.".into());}
        if permission(true)<0{return Err("Microphone access denied. Check Privacy & Security in System Settings.".into());}
        if self.device==Some(device){
            self.capture=None;
            self.analyzer.reset();
            if input_channels(device)<2{self.stop();self.info="Mono input reserved for LTC.".into();}
        }
        self.ltc=Some(LtcInput{device,channel,fps,capture:None,decoder:Default::default(),
            last:Instant::now(),check:Instant::now(),signal:None});
        Ok(())
    }

    pub fn stop_ltc(&mut self){
        if self.ltc.take().is_some() && self.listening && self.capture.is_none(){
            self.stop();
            self.info="Shared LTC input stopped.".into();
        }
    }

    pub fn ltc_status(&self)->&'static str{
        match &self.ltc{
            Some(l) if l.capture.is_none()=>"Waiting for microphone access",
            Some(l) if l.signal.is_none_or(|t|t.elapsed()>Duration::from_millis(500))=>"Input open · no valid LTC",
            Some(_)=>"LTC detected",
            None=>""
        }
    }

    pub fn poll_ltc(&mut self)->Result<Vec<(Instant,crate::output::TimeSignal)>,String>{
        let mut frames=vec![];
        let Some(l)=&mut self.ltc else{return Ok(frames);};
        #[cfg(target_os="macos")]
        if l.capture.is_none(){
            match permission(false){
                0=>return Ok(frames),
                1=>{},
                _=>return Err("Microphone access denied.".into())
            }
            let rate=unsafe{cf_input_rate(l.device)};
            let channels=input_channels(l.device);
            if channels<=l.channel{return Err("LTC device or channel disconnected.".into());}
            if rate==0{return Err("LTC input needs 32–192 kHz audio.".into());}
            l.capture=Some(Capture::open(l.device,channels as u32,rate)?);
            l.last=Instant::now(); l.check=l.last;
        }
        let Some(capture)=&l.capture else{return Err("LTC capture requires macOS.".into());};
        if l.check.elapsed()>=Duration::from_millis(500){
            l.check=Instant::now();
            if input_channels(l.device)!=capture._context.channels || permission(false)<1{
                return Err("LTC input disconnected or permission revoked.".into());
            }
        }
        let shared=self.device==Some(l.device) && self.listening;
        for block in capture.rx.try_iter().take(64){
            if block.at.elapsed()>Duration::from_millis(250){l.decoder=Default::default();continue;}
            l.last=Instant::now();
            l.decoder.feed(&block,l.channel,l.fps,shared.then_some(&mut self.split_music),&mut frames);
        }
        if l.last.elapsed()>Duration::from_secs(1){return Err("LTC input stopped delivering audio.".into());}
        if !frames.is_empty(){l.signal=Some(Instant::now());}
        Ok(frames)
    }

    pub fn poll(&mut self, dt: f32) {
        if !self.listening {
            self.analyzer.beat_pulse = false;
            self.analyzer.drop_detected = false;
            return;
        }

        let mut chunks = Vec::new();
        if !self.split_music.is_empty(){chunks.push(std::mem::take(&mut self.split_music));}
        if let Some(capture)=&self.capture{
            chunks.extend(capture.rx.try_iter().take(64).map(|b|b.pcm));
        }

        if chunks.is_empty() {
            self.since_last_chunk_s += dt.max(0.0);
            self.analyzer.beat_pulse = false;
            self.analyzer.drop_detected = false;
            if self.since_last_chunk_s > 0.25 {
                self.analyzer.feed_samples(&[], dt);
            }
            return;
        }

        self.since_last_chunk_s = 0.0;
        let mut any_beat = false;
        let mut any_drop = false;
        for chunk in &chunks {
            let chunk_dt = chunk.len() as f32 / AUDIO_SR as f32;
            self.analyzer.feed_samples(chunk, chunk_dt);
            any_beat |= self.analyzer.beat_pulse;
            any_drop |= self.analyzer.drop_detected;
        }
        self.analyzer.beat_pulse = any_beat;
        self.analyzer.drop_detected = any_drop;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genre_octave_clamping() {
        assert!((Genre::Edm.clamp_octave(64.0) - 128.0).abs() < 0.01);
        assert!((Genre::Edm.clamp_octave(256.0) - 128.0).abs() < 0.01);
        assert!((Genre::HipHop.clamp_octave(170.0) - 85.0).abs() < 0.01);
        assert!((Genre::Ballad.clamp_octave(140.0) - 70.0).abs() < 0.01);
        assert!((Genre::RockDnb.clamp_octave(87.0) - 174.0).abs() < 0.01);
        assert!((Genre::PopLatin.clamp_octave(200.0) - 100.0).abs() < 0.01);
        assert!((Genre::Auto.clamp_octave(120.0) - 120.0).abs() < 0.01);
    }

    #[test]
    fn analyzer_silence_and_music_wakeup() {
        let mut a = AudioAnalyzer::default();
        assert!(a.is_silent);
        assert!(a.waiting_for_music);

        let zeros = [0.0f32; 512];
        let dt = 512.0 / AUDIO_SR as f32;
        for _ in 0..10 {
            a.feed_samples(&zeros, dt);
        }
        assert!(a.is_silent);
        assert!(a.waiting_for_music);

        // Feed loud 220 Hz sine
        let tone: Vec<f32> = (0..512)
            .map(|i| 0.5 * (TAU * 220.0 * i as f32 / AUDIO_SR as f32).sin())
            .collect();
        a.feed_samples(&tone, dt);
        assert!(!a.is_silent);
        assert!(!a.waiting_for_music);
        assert!(a.vu > 0.2);

        // Return to silence for > silence_hold_s
        for _ in 0..60 {
            a.feed_samples(&zeros, dt);
        }
        assert!(a.is_silent);
        assert!(!a.waiting_for_music);
    }

    #[test]
    fn analyzer_tracks_120_bpm_kicks_and_drop() {
        let mut a = AudioAnalyzer::default();
        a.genre = Genre::Edm;
        let dt = 512.0 / AUDIO_SR as f32;
        let total_samples = AUDIO_SR * 8;
        let mut signal = vec![0.0f32; total_samples];

        // 120 BPM = 0.5s per beat; gentle background for first 5s, big drop at 5.0s
        let beat_samples = AUDIO_SR / 2;
        for i in 0..total_samples {
            let t = i as f32 / AUDIO_SR as f32;
            let pos_in_beat = (i % beat_samples) as f32 / AUDIO_SR as f32;
            let amp = if t >= 5.0 { 0.95 } else { 0.12 };
            let kick = if pos_in_beat < 0.08 {
                let env = (-pos_in_beat * 45.0).exp();
                amp * env * (TAU * 75.0 * pos_in_beat).sin()
            } else {
                0.01 * (TAU * 300.0 * t).sin()
            };
            signal[i] = kick;
        }

        let mut beats = 0usize;
        let mut drops = 0usize;
        for chunk in signal.chunks(512) {
            a.feed_samples(chunk, dt);
            if a.beat_pulse {
                beats += 1;
            }
            if a.drop_detected {
                drops += 1;
            }
        }

        assert!(beats >= 6, "expected >= 6 beats, got {beats}");
        assert!(
            (a.bpm - 120.0).abs() < 12.0,
            "expected BPM near 120, got {}",
            a.bpm
        );
        assert!(drops >= 1, "expected at least 1 drop detected, got {drops}");
    }

    #[test]
    fn audio_in_detects_4band_build_tension_breakdown_and_pll_beats() {
        let mut a = AudioAnalyzer::default();
        a.genre = Genre::Edm;
        let dt = 512.0 / AUDIO_SR as f32;
        let beat_samples = AUDIO_SR / 2;

        // 1. Groove phase (4s, 120 BPM kicks + bass)
        let mut groove = vec![0.0f32; AUDIO_SR * 4];
        for i in 0..groove.len() {
            let t = i as f32 / AUDIO_SR as f32;
            let pos = (i % beat_samples) as f32 / AUDIO_SR as f32;
            let kick = if pos < 0.1 {
                0.7 * (-pos * 30.0).exp() * (TAU * 70.0 * pos).sin()
            } else {
                0.15 * (TAU * 90.0 * t).sin()
            };
            groove[i] = kick + 0.10 * (TAU * 600.0 * t).sin();
        }
        let mut saw_kick = false;
        let mut phase_moved = false;
        let mut bar_beats_seen = std::collections::BTreeSet::new();
        for chunk in groove.chunks(512) {
            a.feed_samples(chunk, dt);
            saw_kick |= a.kick_pulse;
            if a.beat_phase > 0.1 && a.beat_phase < 0.9 {
                phase_moved = true;
            }
            bar_beats_seen.insert(a.bar_beat);
        }
        assert!(saw_kick, "expected kick_pulse during groove");
        assert!(phase_moved, "expected PLL beat_phase to advance");
        assert!(bar_beats_seen.len() >= 3, "expected bar_beat to cycle, got {bar_beats_seen:?}");
        assert!(a.bands4[0] > 0.15, "expected sub_bass > 0.15, got {:?}", a.bands4);

        // 2. Build phase (3s, 8th-note high-freq snare/hat roll, no sub-bass)
        let mut build = vec![0.0f32; AUDIO_SR * 3];
        let eighth_samples = AUDIO_SR / 4;
        for i in 0..build.len() {
            let t = i as f32 / AUDIO_SR as f32;
            let pos = (i % eighth_samples) as f32 / AUDIO_SR as f32;
            let env = if pos < 0.06 { (-pos * 35.0).exp() } else { 0.12 };
            build[i] = env * (0.55 * (TAU * 2800.0 * t).sin() + 0.35 * (TAU * 3600.0 * t).sin());
        }
        let mut max_tension = 0.0f32;
        let mut saw_hat = false;
        for chunk in build.chunks(512) {
            a.feed_samples(chunk, dt);
            max_tension = max_tension.max(a.build_tension);
            saw_hat |= a.hat_pulse;
        }
        assert!(max_tension > 0.30, "expected build_tension > 0.30, got {max_tension}");
        assert!(saw_hat, "expected hat_pulse during high-freq build");
        assert_eq!(a.musical_state, LiveMusicalState::Build);

        // 3. Breakdown phase (3s, soft quiet pad)
        let mut breakdown = vec![0.0f32; AUDIO_SR * 3];
        for i in 0..breakdown.len() {
            let t = i as f32 / AUDIO_SR as f32;
            breakdown[i] = 0.04 * (TAU * 440.0 * t).sin();
        }
        let mut saw_breakdown = false;
        for chunk in breakdown.chunks(512) {
            a.feed_samples(chunk, dt);
            saw_breakdown |= a.in_breakdown;
        }
        assert!(saw_breakdown, "expected in_breakdown to trigger on quiet pad after groove/build");
    }

    #[test]
    fn track_recognizer_matches_live_audio_offset_and_rejects_unknown() {
        // Build a 12s synthetic melodic track with varying frequencies so constellation hashes are unique
        let dur_s = 12usize;
        let n = AUDIO_SR * dur_s;
        let samples: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / AUDIO_SR as f32;
                let step = (t * 4.0) as usize;
                let freqs = [110.0, 220.0, 440.0, 880.0, 330.0, 660.0, 1400.0, 2400.0];
                let f1 = freqs[(step * 7 + step * step) % freqs.len()];
                let f2 = freqs[(step * 5 + 3 + (step / 4)) % freqs.len()];
                0.5 * (TAU * f1 * t).sin() + 0.35 * (TAU * f2 * t).sin()
            })
            .collect();
        let track = crate::music::analyze(&samples).expect("analyze track");
        let library = vec![track];

        // Feed live audio starting at offset 4.0s for 3.5s
        let mut analyzer = AudioAnalyzer::default();
        let mut rec = TrackRecognizer::default();
        let start_idx = AUDIO_SR * 4;
        let end_idx = AUDIO_SR * 7 + AUDIO_SR / 2;
        let dt = 512.0 / AUDIO_SR as f32;
        for chunk in samples[start_idx..end_idx].chunks(512) {
            analyzer.feed_samples(chunk, dt);
            rec.feed_mags(&analyzer.last_mags, dt);
        }

        let m = rec.match_library(&library).expect("expected TrackMatch");
        assert_eq!(m.track_index, 0);
        assert!(
            (m.offset_s - 7.5).abs() < 1.2,
            "expected matched offset near 7.5s, got {}",
            m.offset_s
        );
        assert!(m.matched_hashes >= 5);

        // Unknown constant-frequency audio should be rejected
        rec.reset();
        analyzer.reset();
        let unknown: Vec<f32> = (0..AUDIO_SR * 3)
            .map(|i| 0.4 * (TAU * 173.0 * i as f32 / AUDIO_SR as f32).sin())
            .collect();
        for chunk in unknown.chunks(512) {
            analyzer.feed_samples(chunk, dt);
            rec.feed_mags(&analyzer.last_mags, dt);
        }
        assert!(
            rec.match_library(&library).is_none(),
            "expected unknown audio to be rejected"
        );
    }
}
