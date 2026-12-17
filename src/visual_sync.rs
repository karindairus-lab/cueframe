use serde::{Deserialize, Serialize};

pub const FLAG_SCENE_CUT: u8 = 1 << 0;
pub const FLAG_VISUAL_FLASH: u8 = 1 << 1;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LedSyncMode {
    #[default]
    Off,
    PaletteOnly,
    SpatialZones,
    FullPixelAndAmbience,
}

#[allow(dead_code)]
impl LedSyncMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::PaletteOnly => "Palette Only",
            Self::SpatialZones => "Spatial Zones",
            Self::FullPixelAndAmbience => "Full Pixel + Ambience",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisualFrameFeatures {
    pub active: bool,
    pub primary_rgb: [u8; 3],
    pub secondary_rgb: [u8; 3],
    pub accent_rgb: [u8; 3],
    pub zones_4x3: [[u8; 3]; 12],
    pub luma: f32,
    pub saturation: f32,
    pub visual_flux: f32,
    pub visual_flash: bool,
    pub scene_cut: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualTimelineFrame {
    pub primary_rgb: [u8; 3],
    pub secondary_rgb: [u8; 3],
    pub accent_rgb: [u8; 3],
    pub luma: u8,
    pub flux: u8,
    pub flags: u8,
}

#[allow(dead_code)]
impl VisualTimelineFrame {
    pub fn is_scene_cut(self) -> bool {
        (self.flags & FLAG_SCENE_CUT) != 0
    }

    pub fn is_visual_flash(self) -> bool {
        (self.flags & FLAG_VISUAL_FLASH) != 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VisualTimeline {
    #[serde(default)]
    pub sample_fps: f32,
    #[serde(default)]
    pub duration_s: f32,
    #[serde(default)]
    pub frames: Vec<VisualTimelineFrame>,
    #[serde(default)]
    pub scene_cuts: Vec<f32>,
}

impl VisualTimeline {
    pub fn from_thumbs(
        rgb_frames: &[u8],
        w: usize,
        h: usize,
        frame_count: usize,
        sample_fps: f32,
        duration_s: f32,
    ) -> Self {
        let fps = if sample_fps > 0.0 { sample_fps } else { 5.0 };
        let frame_bytes = w.saturating_mul(h).saturating_mul(3);
        if frame_bytes == 0 || frame_count == 0 {
            return Self {
                sample_fps: fps,
                duration_s: duration_s.max(0.0),
                frames: Vec::new(),
                scene_cuts: Vec::new(),
            };
        }
        let max_frames = (rgb_frames.len() / frame_bytes).min(frame_count);
        let mut frames = Vec::with_capacity(max_frames);
        let mut scene_cuts = Vec::new();
        let mut analyzer = VisualAnalyzer::new();
        let dt = 1.0 / fps;

        for i in 0..max_frames {
            let start = i * frame_bytes;
            let slice = &rgb_frames[start..start + frame_bytes];
            let feat = analyzer.analyze_rgb(slice, w, h, dt);
            let mut flags = 0u8;
            if feat.scene_cut {
                flags |= FLAG_SCENE_CUT;
                scene_cuts.push(i as f32 / fps);
            }
            if feat.visual_flash {
                flags |= FLAG_VISUAL_FLASH;
            }
            frames.push(VisualTimelineFrame {
                primary_rgb: feat.primary_rgb,
                secondary_rgb: feat.secondary_rgb,
                accent_rgb: feat.accent_rgb,
                luma: (feat.luma.clamp(0.0, 1.0) * 255.0).round() as u8,
                flux: (feat.visual_flux.clamp(0.0, 1.0) * 255.0).round() as u8,
                flags,
            });
        }

        let computed_dur = if duration_s > 0.0 {
            duration_s
        } else {
            max_frames as f32 / fps
        };

        Self {
            sample_fps: fps,
            duration_s: computed_dur,
            frames,
            scene_cuts,
        }
    }

    #[allow(dead_code)]
    pub fn at(&self, time_s: f32) -> Option<&VisualTimelineFrame> {
        if self.frames.is_empty() {
            return None;
        }
        let fps = if self.sample_fps > 0.0 {
            self.sample_fps
        } else {
            5.0
        };
        let t = time_s.max(0.0);
        let idx = ((t * fps).floor() as usize).min(self.frames.len() - 1);
        self.frames.get(idx)
    }

    #[allow(dead_code)]
    pub fn palette_at(&self, time_s: f32) -> Option<([u8; 3], [u8; 3], [u8; 3])> {
        self.at(time_s)
            .map(|f| (f.primary_rgb, f.secondary_rgb, f.accent_rgb))
    }
}

#[derive(Clone, Debug)]
pub struct VisualAnalyzer {
    prev_hist: [f32; 24],
    prev_luma: f32,
    flux_ema: f32,
    has_prev: bool,
}

impl Default for VisualAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl VisualAnalyzer {
    pub fn new() -> Self {
        Self {
            prev_hist: [0.0; 24],
            prev_luma: 0.0,
            flux_ema: 0.0,
            has_prev: false,
        }
    }

    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.prev_hist = [0.0; 24];
        self.prev_luma = 0.0;
        self.flux_ema = 0.0;
        self.has_prev = false;
    }

    /// Zero-allocation frame analysis using 32x18 stride sampling, 24-bin hue histogram,
    /// 4x3 spatial zones, and chi-squared histogram distance for scene cuts & flashes.
    pub fn analyze_rgb(&mut self, rgb: &[u8], w: usize, h: usize, dt: f32) -> VisualFrameFeatures {
        if w == 0 || h == 0 || rgb.len() < w.saturating_mul(h).saturating_mul(3) {
            return VisualFrameFeatures::default();
        }

        const GRID_W: usize = 32;
        const GRID_H: usize = 18;

        let mut hist_w = [0.0f32; 24];
        let mut hist_rgb = [[0.0f32; 3]; 24];
        let mut zone_rgb = [[0.0f32; 3]; 12];
        let mut zone_cnt = [0u32; 12];

        let mut sum_r = 0.0f32;
        let mut sum_g = 0.0f32;
        let mut sum_b = 0.0f32;
        let mut sum_luma = 0.0f32;
        let mut sum_sat = 0.0f32;
        let mut peak_sv = -1.0f32;
        let mut accent_rgb = [255u8; 3];
        let mut total_samples = 0u32;

        for sy in 0..GRID_H {
            let py = (sy * h) / GRID_H;
            let zy = (sy * 3) / GRID_H;
            let row_off = py * w;
            for sx in 0..GRID_W {
                let px = (sx * w) / GRID_W;
                let zx = (sx * 4) / GRID_W;
                let idx = (row_off + px) * 3;
                let r = rgb[idx];
                let g = rgb[idx + 1];
                let b = rgb[idx + 2];

                let rf = r as f32 / 255.0;
                let gf = g as f32 / 255.0;
                let bf = b as f32 / 255.0;

                let z_idx = zy * 4 + zx;
                zone_rgb[z_idx][0] += r as f32;
                zone_rgb[z_idx][1] += g as f32;
                zone_rgb[z_idx][2] += b as f32;
                zone_cnt[z_idx] += 1;

                sum_r += r as f32;
                sum_g += g as f32;
                sum_b += b as f32;
                sum_luma += 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;

                let (hue_deg, sat, val) = rgb_to_hsv(rf, gf, bf);
                sum_sat += sat;

                let sv = sat * val;
                if sv > peak_sv {
                    peak_sv = sv;
                    accent_rgb = [r, g, b];
                }

                // Weight saturated + bright pixels more strongly in the hue histogram
                let weight = if sat > 0.05 {
                    sat * val + 0.02 * val
                } else {
                    0.005 * val
                };
                let bin = ((hue_deg / 15.0).floor() as usize) % 24;
                hist_w[bin] += weight;
                hist_rgb[bin][0] += r as f32 * weight;
                hist_rgb[bin][1] += g as f32 * weight;
                hist_rgb[bin][2] += b as f32 * weight;

                total_samples += 1;
            }
        }

        let inv_n = 1.0 / (total_samples.max(1) as f32);
        let luma = (sum_luma * inv_n).clamp(0.0, 1.0);
        let saturation = (sum_sat * inv_n).clamp(0.0, 1.0);
        let avg_rgb = [
            (sum_r * inv_n).round().clamp(0.0, 255.0) as u8,
            (sum_g * inv_n).round().clamp(0.0, 255.0) as u8,
            (sum_b * inv_n).round().clamp(0.0, 255.0) as u8,
        ];

        let mut zones_4x3 = [[0u8; 3]; 12];
        for i in 0..12 {
            let c = zone_cnt[i].max(1) as f32;
            zones_4x3[i] = [
                (zone_rgb[i][0] / c).round().clamp(0.0, 255.0) as u8,
                (zone_rgb[i][1] / c).round().clamp(0.0, 255.0) as u8,
                (zone_rgb[i][2] / c).round().clamp(0.0, 255.0) as u8,
            ];
        }

        let mut primary_bin = 0usize;
        let mut primary_w = -1.0f32;
        let mut total_w = 0.0f32;
        for (i, &w_val) in hist_w.iter().enumerate() {
            total_w += w_val;
            if w_val > primary_w {
                primary_w = w_val;
                primary_bin = i;
            }
        }

        let primary_rgb = if primary_w > 1e-4 {
            [
                (hist_rgb[primary_bin][0] / primary_w).round().clamp(0.0, 255.0) as u8,
                (hist_rgb[primary_bin][1] / primary_w).round().clamp(0.0, 255.0) as u8,
                (hist_rgb[primary_bin][2] / primary_w).round().clamp(0.0, 255.0) as u8,
            ]
        } else {
            avg_rgb
        };

        // Secondary: highest weight bin >= 45 degrees (>= 3 bins) away from primary_bin
        let mut secondary_bin = None;
        let mut secondary_w = 0.0f32;
        for (i, &w_val) in hist_w.iter().enumerate() {
            let diff = primary_bin.abs_diff(i);
            let circ_diff = diff.min(24 - diff);
            if circ_diff >= 3 && w_val > secondary_w {
                secondary_w = w_val;
                secondary_bin = Some(i);
            }
        }

        let secondary_rgb = match secondary_bin {
            Some(sb) if secondary_w > total_w * 0.02 => [
                (hist_rgb[sb][0] / secondary_w).round().clamp(0.0, 255.0) as u8,
                (hist_rgb[sb][1] / secondary_w).round().clamp(0.0, 255.0) as u8,
                (hist_rgb[sb][2] / secondary_w).round().clamp(0.0, 255.0) as u8,
            ],
            _ => primary_rgb,
        };

        if peak_sv <= 0.01 {
            accent_rgb = primary_rgb;
        }

        let mut norm_hist = [0.0f32; 24];
        if total_w > 1e-6 {
            let inv_w = 1.0 / total_w;
            for i in 0..24 {
                norm_hist[i] = hist_w[i] * inv_w;
            }
        } else {
            norm_hist[0] = 1.0;
        }

        let mut chi2 = 0.0f32;
        let mut luma_diff = 0.0f32;
        let mut luma_jump = 0.0f32;
        if self.has_prev {
            for i in 0..24 {
                let num = norm_hist[i] - self.prev_hist[i];
                let den = norm_hist[i] + self.prev_hist[i] + 1e-5;
                chi2 += (num * num) / den;
            }
            luma_diff = (luma - self.prev_luma).abs();
            luma_jump = (luma - self.prev_luma).max(0.0);
        }

        let raw_flux = (chi2 * 0.55 + luma_diff * 1.4).clamp(0.0, 1.0);
        let alpha = if dt > 0.0 {
            (dt * 12.0).clamp(0.15, 1.0)
        } else {
            0.5
        };
        self.flux_ema = self.flux_ema * (1.0 - alpha) + raw_flux * alpha;
        let visual_flux = raw_flux.max(self.flux_ema);

        let scene_cut = self.has_prev && (chi2 > 0.45 || (chi2 > 0.25 && luma_diff > 0.25));
        let visual_flash = self.has_prev && luma_jump > 0.28 && (luma > 0.55 || luma_jump > 0.40);

        self.prev_hist = norm_hist;
        self.prev_luma = luma;
        self.has_prev = true;

        VisualFrameFeatures {
            active: true,
            primary_rgb,
            secondary_rgb,
            accent_rgb,
            zones_4x3,
            luma,
            saturation,
            visual_flux,
            visual_flash,
            scene_cut,
        }
    }
}

#[allow(dead_code)]
pub fn sample_zone_uv(zones_4x3: &[[u8; 3]; 12], u: f32, v: f32) -> [u8; 3] {
    let gx = u.clamp(0.0, 1.0) * 3.0;
    let gy = v.clamp(0.0, 1.0) * 2.0;

    let x0 = (gx.floor() as usize).min(2);
    let y0 = (gy.floor() as usize).min(1);
    let x1 = x0 + 1;
    let y1 = y0 + 1;

    let fx = gx - x0 as f32;
    let fy = gy - y0 as f32;

    let c00 = zones_4x3[y0 * 4 + x0];
    let c10 = zones_4x3[y0 * 4 + x1];
    let c01 = zones_4x3[y1 * 4 + x0];
    let c11 = zones_4x3[y1 * 4 + x1];

    let mut out = [0u8; 3];
    for ch in 0..3 {
        let top = c00[ch] as f32 * (1.0 - fx) + c10[ch] as f32 * fx;
        let bot = c01[ch] as f32 * (1.0 - fx) + c11[ch] as f32 * fx;
        let val = top * (1.0 - fy) + bot * fy;
        out[ch] = val.round().clamp(0.0, 255.0) as u8;
    }
    out
}

#[inline]
fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let sat = if max > 1e-6 { delta / max } else { 0.0 };
    let hue = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() < 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    (hue, sat, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_frame(w: usize, h: usize, rgb: [u8; 3]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(w * h * 3);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&rgb);
        }
        buf
    }

    #[test]
    fn visual_analyzer_extracts_3color_palette_4x3_zones_and_scene_cuts() {
        let w = 64usize;
        let h = 36usize;
        let mut frame1 = vec![0u8; w * h * 3];

        // Top half: strong red on left, strong blue on right, plus a bright green accent spot
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) * 3;
                let rgb = if x >= 44 && x < 52 && y >= 14 && y < 22 {
                    [0, 255, 40] // peak sat*val bright green accent
                } else if x < w / 2 {
                    [220, 20, 20] // dominant red
                } else {
                    [20, 40, 210] // secondary blue (>= 45 deg away)
                };
                frame1[idx] = rgb[0];
                frame1[idx + 1] = rgb[1];
                frame1[idx + 2] = rgb[2];
            }
        }

        let mut analyzer = VisualAnalyzer::new();
        let feat1 = analyzer.analyze_rgb(&frame1, w, h, 0.033);
        assert!(feat1.active);
        assert!(!feat1.scene_cut);
        // Primary & secondary should be red/blue (>= 45 deg apart), accent should be green
        assert!(feat1.primary_rgb[0] > 150 || feat1.primary_rgb[2] > 150);
        assert!(feat1.secondary_rgb[0] > 150 || feat1.secondary_rgb[2] > 150);
        assert_ne!(feat1.primary_rgb, feat1.secondary_rgb);
        assert!(feat1.accent_rgb[1] > 200, "accent={:?}", feat1.accent_rgb);

        // Check 4x3 spatial zones: left column is red, right column is blue
        assert!(feat1.zones_4x3[0][0] > 180 && feat1.zones_4x3[0][2] < 50);
        assert!(feat1.zones_4x3[3][2] > 180 && feat1.zones_4x3[3][0] < 50);

        // Bilinear sampling check
        let left_mid = sample_zone_uv(&feat1.zones_4x3, 0.0, 0.5);
        assert!(left_mid[0] > 180);
        let right_mid = sample_zone_uv(&feat1.zones_4x3, 1.0, 0.5);
        assert!(right_mid[2] > 180);

        // Second frame: sudden cut to bright cyan/yellow flash
        let frame2 = make_solid_frame(w, h, [255, 240, 60]);
        let feat2 = analyzer.analyze_rgb(&frame2, w, h, 0.033);
        assert!(feat2.scene_cut, "expected scene_cut on hard color cut");
        assert!(feat2.visual_flash, "expected visual_flash on luma jump");
        assert!(feat2.visual_flux > 0.4);

        // Timeline from 2 thumbs
        let mut combined = Vec::with_capacity(frame1.len() + frame2.len());
        combined.extend_from_slice(&frame1);
        combined.extend_from_slice(&frame2);
        let tl = VisualTimeline::from_thumbs(&combined, w, h, 2, 5.0, 0.4);
        assert_eq!(tl.frames.len(), 2);
        assert_eq!(tl.scene_cuts.len(), 1);
        assert!(tl.at(0.0).is_some());
        assert!(tl.palette_at(0.25).is_some());
        assert!(tl.frames[1].is_scene_cut());
        assert!(tl.frames[1].is_visual_flash());
        assert_eq!(LedSyncMode::default(), LedSyncMode::Off);
        assert_eq!(LedSyncMode::FullPixelAndAmbience.label(), "Full Pixel + Ambience");

        analyzer.reset();
        let feat_after_reset = analyzer.analyze_rgb(&frame2, w, h, 0.033);
        assert!(!feat_after_reset.scene_cut);
    }
}
