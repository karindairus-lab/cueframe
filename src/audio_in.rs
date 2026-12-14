use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    f32::consts::TAU,
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Mutex, OnceLock,
    },
};

pub const AUDIO_SR: usize = 11025;
const FFT_N: usize = 512;
const BANDS: usize = 16;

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

        if samples.is_empty() {
            self.vu *= (1.0 - dt * 6.0).clamp(0.0, 1.0);
            for b in &mut self.spectrum {
                *b *= (1.0 - dt * 6.0).clamp(0.0, 1.0);
            }
            self.update_silence(0.0, dt);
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

static AUDIO_TX: OnceLock<Mutex<Option<SyncSender<Vec<f32>>>>> = OnceLock::new();

#[cfg(target_os = "macos")]
extern "C" {
    fn cf_audio_input_count() -> usize;
    fn cf_audio_input_info(
        i: usize,
        name: *mut std::ffi::c_char,
        len: usize,
        is_loopback: *mut std::ffi::c_int,
    ) -> u32;
    fn cf_open_audio_input(device_id: u32) -> *mut std::ffi::c_void;
    fn cf_close_audio_input(handle: *mut std::ffi::c_void);
}

#[no_mangle]
pub extern "C" fn lumora_audio_samples(samples: *const f32, count: usize) {
    if samples.is_null() || count == 0 {
        return;
    }
    let Some(slot) = AUDIO_TX.get() else { return };
    let Ok(guard) = slot.try_lock() else { return };
    let Some(tx) = guard.as_ref() else { return };
    let slice = unsafe { std::slice::from_raw_parts(samples, count) };
    let _ = tx.try_send(slice.to_vec());
}

pub struct LiveAudio {
    pub analyzer: AudioAnalyzer,
    /// `(device_id, display_name, is_loopback)`
    pub devices: Vec<(u32, String, bool)>,
    pub selected: usize,
    pub listening: bool,
    pub info: String,
    handle: usize,
    rx: Option<Receiver<Vec<f32>>>,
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
            handle: 0,
            rx: None,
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
            let device_id = self.devices.get(self.selected).map(|d| d.0).unwrap_or(0);
            let (tx, rx) = mpsc::sync_channel(64);
            if let Ok(mut guard) = AUDIO_TX.get_or_init(|| Mutex::new(None)).lock() {
                *guard = Some(tx);
            }
            let handle = unsafe { cf_open_audio_input(device_id) } as usize;
            if handle != 0 {
                self.handle = handle;
                self.rx = Some(rx);
                self.listening = true;
                self.since_last_chunk_s = 0.0;
                self.analyzer.reset();
                let name = self
                    .devices
                    .get(self.selected)
                    .map(|d| d.1.as_str())
                    .unwrap_or("Default Input");
                self.info = format!("Listening: {name}");
            } else {
                if let Some(slot) = AUDIO_TX.get() {
                    if let Ok(mut guard) = slot.lock() {
                        *guard = None;
                    }
                }
                self.listening = false;
                self.info = "Could not open audio input device.".into();
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            self.listening = false;
            self.info = "Live audio capture is not supported on this platform.".into();
        }
    }

    pub fn stop(&mut self) {
        if self.handle != 0 {
            #[cfg(target_os = "macos")]
            unsafe {
                cf_close_audio_input(self.handle as *mut std::ffi::c_void);
            }
            self.handle = 0;
        }
        if let Some(slot) = AUDIO_TX.get() {
            if let Ok(mut guard) = slot.lock() {
                *guard = None;
            }
        }
        self.rx = None;
        self.listening = false;
        self.since_last_chunk_s = 0.0;
    }

    pub fn poll(&mut self, dt: f32) {
        if !self.listening {
            self.analyzer.beat_pulse = false;
            self.analyzer.drop_detected = false;
            return;
        }

        let mut chunks = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(buf) = rx.try_recv() {
                chunks.push(buf);
            }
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
}
