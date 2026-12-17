//! One external source owns Live. Preview may have a different playhead.
use super::*;
use crate::output::{DmxInput, TcStatus, TimeSignal};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClockSource {
    #[default]
    Mtc,
    Art,
    Ltc,
}
impl ClockSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mtc => "MTC",
            Self::Art => "ArtTimeCode",
            Self::Ltc => "SMPTE LTC",
        }
    }
}

#[derive(Default)]
pub(crate) struct External {
    pub source: ClockSource,
    pub follow: bool,
    pub paused: bool,
    offset: [u32; 4],
    device: u32,
    channel: usize,
    rate_index: usize,
    epoch: Option<Instant>,
    listener: DmxInput,
    error: Option<String>,
    started: bool,
}

const LTC_RATES: [u32; 3] = [25, 24, 30];
impl Desk {
    pub(crate) fn transport_running(&self) -> bool {
        if self.external.follow {
            !self.external.paused
        } else {
            self.tc_run
        }
    }

    pub(crate) fn set_follow(&mut self, source: ClockSource, enabled: bool) {
        self.pause_timecode();
        self.audio_in.stop_ltc();
        self.external.listener.stop();
        self.external.listener.timecode.drain();
        self.tc.monitor = false;
        self.external.follow = enabled;
        self.external.source = source;
        self.external.paused = false;
        self.external.started = false;
        self.external.error = None;
        self.external.epoch = enabled.then(Instant::now);
        self.tc_flywheel = Default::default();
        self.tc.live_seek = false;
        self.tc.preview = None;
        if enabled {
            if source == ClockSource::Ltc {
                if let Err(e) = self.audio_in.start_ltc(
                    self.external.device,
                    self.external.channel,
                    LTC_RATES[self.external.rate_index],
                ) {
                    self.external.error = Some(e);
                    self.external.follow = false;
                    self.external.epoch = None;
                    return;
                }
            }
            self.al_ritmo.enabled = false;
            self.auto_director.enabled = false;
            self.auto_haze_active = false;
        }
        self.force_redraw = true;
    }

    pub(crate) fn receive_clock(&mut self, source: ClockSource, signal: TimeSignal, when: Instant) {
        if !self.external.follow || self.external.source != source || self.external.paused {
            return;
        }
        let Some(at) = self.external.epoch.and_then(|t| when.checked_duration_since(t)) else {
            return;
        };
        match signal {
            TimeSignal::DropFrame => {
                self.external.error = Some("29.97 drop-frame is unsupported. Use 24, 25 or 30 fps.".into());
            }
            TimeSignal::Frame { number, fps } => {
                if self.external.offset[3] >= fps {
                    self.external.error = Some(format!("Start frame must be below {fps}."));
                } else if self.tc_flywheel.on_frame(number, fps, at.as_secs_f64()) {
                    self.external.error = None;
                }
            }
        }
    }

    fn poll_art_clock(&mut self, port: u16) -> std::io::Result<()> {
        let shared = self.dmx_in.enabled() && !self.dmx_in.sacn && self.dmx_in.port == port;
        let responder = self.artnet_responder.enabled() && port == 6454;
        if shared || responder {
            if self.external.listener.enabled() {
                self.external.listener.stop();
            }
        } else if !self.external.listener.enabled() {
            self.external.listener.listen_timecode(port)?;
        }
        let mut samples = self.external.listener.timecode.drain();
        if shared {
            samples.extend(self.dmx_in.timecode.drain());
        }
        if responder {
            samples.extend(self.artnet_responder.timecode.drain());
        }
        samples.sort_by_key(|s| s.0);
        for (stamp, frame) in samples {
            self.receive_clock(ClockSource::Art, frame, stamp);
        }
        Ok(())
    }

    pub(super) fn external_tick(
        &mut self,
        ctx: &Context,
        preview_dt: &mut f32,
        edges: &mut Vec<(f64, u32, bool)>,
    ) {
        if self.external.source == ClockSource::Ltc {
            match self.audio_in.poll_ltc() {
                Ok(samples) => {
                    for (when, signal) in samples {
                        self.receive_clock(ClockSource::Ltc, signal, when);
                    }
                }
                Err(e) => {
                    self.audio_in.stop_ltc();
                    self.external.error = Some(e);
                }
            }
        }
        if self.external.paused {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(8));
        if self.external.source == ClockSource::Art {
            if let Err(e) = self.poll_art_clock(6454) {
                self.pause_timecode();
                self.external.error = Some(format!("ArtTimeCode input: {e}"));
                return;
            }
        }
        if let Some(epoch) = self.external.epoch {
            self.follow_at(epoch.elapsed().as_secs_f64(), preview_dt, edges);
        }
    }

    fn follow_at(&mut self, now: f64, preview_dt: &mut f32, edges: &mut Vec<(f64, u32, bool)>) {
        if !self.external.follow || self.external.paused {
            return;
        }
        let Some(time) = self.tc_flywheel.sample(now) else {
            return;
        };
        let [h, m, s, f] = self.external.offset;
        let start = f64::from(h * 3600 + m * 60 + s) + f64::from(f) / f64::from(self.tc_flywheel.fps);
        if time + 1e-8 < start || self.black {
            self.external.started = false;
            self.tc_run = false;
            self.stop_song_strobe();
            return;
        }
        let end = self.show.music.as_ref().map_or(86400., |t| t.duration);
        // Host time is quantized to nanoseconds. Snap only rounding noise at frame boundaries.
        let fps = f64::from(self.tc_flywheel.fps);
        let frame = (time - start).max(0.) * fps;
        let frame = if (frame - frame.round()).abs() < 1e-6 { frame.round() } else { frame };
        let target = ((frame / fps) as f32).min(end);
        let lost = self.tc_flywheel.status == TcStatus::Lost;
        let locate = std::mem::take(&mut self.tc_flywheel.locate);
        let initial = !self.external.started;
        self.tc_run = true;
        if initial || (locate && (target - self.playhead).abs() > 1e-5) {
            let preview = self.tc.preview.take();
            self.restore_timecode(target);
            self.tc.preview = preview;
            self.external.started = true;
        } else if target > self.playhead {
            self.advance_timecode(target, preview_dt, edges);
        }
        if lost || target >= end {
            self.tc_run = false;
            self.stop_song_strobe();
        }
    }

    pub(crate) fn clock_controls(&mut self, ui: &mut Ui) {
        use crate::style::{ALERT, MUTED, OK, WARN};
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        let mut src = self.external.source;
        ComboBox::from_id_salt("timecode-source").selected_text(src.label()).show_ui(ui, |ui| {
            for s in [ClockSource::Mtc, ClockSource::Art, ClockSource::Ltc] {
                ui.selectable_value(&mut src, s, s.label());
            }
        });
        if src != self.external.source {
            self.set_follow(src, false);
        }
        if src == ClockSource::Ltc {
            if ui.available_rect_before_wrap().width() < 420. {
                ui.end_row();
            }
            ui.add_enabled_ui(!self.external.follow, |ui| {
                if ui.button(tr("Scan audio")).clicked() {
                    self.audio_in.scan();
                }
                let current = self.audio_in.devices.iter().find(|d| d.0 == self.external.device);
                let name = current.map_or(tr("Select input"), |d| d.1.as_str());
                ComboBox::from_id_salt("ltc-audio-input").selected_text(name).width(135.).truncate().show_ui(
                    ui,
                    |ui| {
                        for (id, name, _) in &self.audio_in.devices {
                            if ui.selectable_value(&mut self.external.device, *id, name).changed() {
                                self.external.channel = 0;
                            }
                        }
                    },
                );
                let mut ch = self.external.channel + 1;
                if ui.add(DragValue::new(&mut ch).prefix("Ch ").range(1..=256)).changed() {
                    self.external.channel = ch - 1;
                }
                ComboBox::from_id_salt("ltc-rate")
                    .width(66.)
                    .selected_text(format!("{} fps", LTC_RATES[self.external.rate_index]))
                    .show_ui(ui, |ui| {
                        for (i, r) in LTC_RATES.iter().enumerate() {
                            ui.selectable_value(&mut self.external.rate_index, i, format!("{r} fps"));
                        }
                    });
            });
            if self.external.follow {
                ui.label(self.audio_in.ltc_status());
            }
        }
        let mut enabled = self.external.follow;
        if ui.checkbox(&mut enabled, tr("Follow")).changed() {
            self.set_follow(src, enabled);
        }
        let (col, label) = if self.external.paused {
            (WARN, "Paused")
        } else {
            match self.tc_flywheel.status {
                TcStatus::Waiting => (MUTED, "Waiting"),
                TcStatus::Locked => (OK, "Locked"),
                TcStatus::Coasting => (WARN, "Coasting"),
                TcStatus::Lost => (ALERT, "Hold"),
            }
        };
        ui.colored_label(col, tr(label));
        if self.tc_flywheel.fps != 0 {
            ui.label(format!("{} fps", self.tc_flywheel.fps));
        }
        if ui.available_rect_before_wrap().width() < 290. {
            ui.end_row();
        }
        ui.label(tr("Clock start"));
        ui.add_enabled_ui(!enabled, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (idx, max) in [23, 59, 59, 29].into_iter().enumerate() {
                if idx > 0 {
                    ui.label(":");
                }
                ui.add(
                    DragValue::new(&mut self.external.offset[idx])
                        .range(0..=max)
                        .custom_formatter(|v, _| format!("{v:02.0}")),
                );
            }
        });
        ui.label(tr("Coast 12 fr"));
        ui.add_enabled(!enabled, Checkbox::new(&mut self.tc_out_artnet, "Art-Net TC Out"));
        ui.add_enabled(!enabled, Checkbox::new(&mut self.tc_out_mtc, "MTC Out"));
        ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
        if let Some(e) = &self.external.error {
            ui.colored_label(ALERT, e);
        } else if enabled && src == ClockSource::Mtc && !self.midi.connected() {
            ui.colored_label(WARN, "Select and connect the source in MIDI.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Scene;
    use crate::output::{arttimecode_packet, parse_arttimecode};
    fn fixture(fps: u32, source: ClockSource) -> Desk {
        let mut s = Show { fps: 30, tracks: vec!["Beam".into(), "Wash".into()], ..Default::default() };
        let ids = s.patch(0, "Test", 1, 1, 2, false).unwrap();
        for (i, frame) in [0, 0, 12, 12, 13, 13].into_iter().enumerate() {
            let track = i % 2;
            let scene = s.id();
            let p = Program {
                dim: 0.75,
                pan: 10. * i as f32,
                strobe: if i >= 2 { 0.2 } else { 0. },
                ..Default::default()
            };
            s.scenes.push(Scene {
                id: scene,
                level: 1.,
                looks: Looks::from([(ids[track], p)]),
                ..Default::default()
            });
            s.cues.push(Cue {
                track,
                timed: true,
                at: frame as f32 / fps as f32,
                fade: if i >= 2 { 2. } else { 0. },
                scene,
                ..Default::default()
            });
        }
        s.cues.push(Cue {
            timed: true,
            at: 0.7,
            action: CueAction::Strobe { duration: 0.25, rate: 9., mode: 0, white: true },
            ..Default::default()
        });
        let mut d = Desk::new(s);
        d.external.offset = [1, 0, 0, 0];
        // Inject samples with the same clock as the hardware callbacks, with no device opened.
        d.set_follow(ClockSource::Mtc, true);
        d.external.source = source;
        d
    }
    fn submit(d: &mut Desk, number: u32, fps: u32, at: f64) {
        d.receive_clock(
            d.external.source,
            TimeSignal::Frame { number, fps },
            d.external.epoch.unwrap_or_else(Instant::now) + Duration::from_secs_f64(at),
        );
        run(d, at);
    }
    fn run(d: &mut Desk, at: f64) {
        d.follow_at(at, &mut 0., &mut vec![]);
    }
    #[test]
    fn coasting_stops_exactly_at_source_frame_twelve_and_seek_recovers_all_lanes() {
        for source in [ClockSource::Mtc, ClockSource::Art, ClockSource::Ltc] {
            for rate in [24, 25, 30] {
                let mut d = fixture(rate, source);
                let base = 3600 * rate;
                let frame = 1. / rate as f64;
                submit(&mut d, base - 2, rate, 0.);
                assert!(d.tc.fired.is_empty());
                submit(&mut d, base, rate, 2. * frame);
                assert_eq!(d.tc.fired, vec![0, 1]);
                assert_eq!(d.show.fps, 30);
                d.tc.live_seek = true;
                let live = d.source();
                d.preview_seek(12., true);
                assert_eq!(d.cursor(), 12.);
                assert_eq!(live, d.source());
                assert!(d.tc_run && !d.external.paused);
                run(&mut d, 13. * frame);
                assert_eq!(d.tc.fired, vec![0, 1]);
                run(&mut d, 15. * frame);
                assert!((d.playhead - 12. / rate as f32).abs() < 1e-6);
                assert_eq!(d.tc.fired, vec![0, 1, 2, 3]);
                assert!(!d.tc_run);
                assert_eq!(d.tc_flywheel.status, TcStatus::Lost);
                let held = d.source();
                submit(&mut d, base, rate, 1.);
                run(&mut d, 2.);
                assert_eq!(held, d.source());
                submit(&mut d, base + rate * 300, rate, 2.001);
                assert_eq!(held, d.source());
                for i in 0..3 {
                    submit(&mut d, base + rate * 12 + i, rate, 2.02 + frame * i as f64);
                    if i < 2 {
                        assert_eq!(held, d.source());
                    }
                }
                assert!(d.tc_run);
                assert_eq!(d.cue_lanes.len(), 2);
                let mut reference = Desk::new(d.show.clone());
                reference.restore_timecode(d.playhead);
                assert_eq!(d.source(), reference.source());
                assert!(d.burst.is_none() && !d.output.enabled());
                assert_eq!(d.cursor(), 12.);
                d.pause_timecode();
                let pos = d.playhead;
                submit(&mut d, base + rate * 13, rate, 3.);
                assert_eq!(d.playhead, pos);
                assert!(!d.tc_run);
                d.release();
                submit(&mut d, base + rate * 14, rate, 4.);
                assert!(d.show.on_air.is_empty() && !d.external.follow);
            }
        }
    }
    #[test]
    fn live_media_cannot_be_replaced_while_following_an_external_clock() {
        let mut d = fixture(25, ClockSource::Mtc);
        d.set_follow(ClockSource::Mtc, false);
        let id = d.add_or_select_media_slot(crate::music::Track {
            path: "main.wav".into(),
            bpm: 120.,
            duration: 40.,
            ..Default::default()
        });
        let next = d.register_media(
            crate::music::Track { path: "other.wav".into(), bpm: 120., duration: 40., ..Default::default() },
            false,
        );
        d.set_follow(ClockSource::Mtc, true);
        d.run_media_slot_timecode(next);
        d.remove_media_slot(id);
        assert_eq!(d.show.active_media_slot, Some(id));
        assert!(d.external.follow);
        d.set_follow(ClockSource::Mtc, false);
        assert!(d.select_media_slot(next));
    }
    #[test]
    fn ltc_waveform_crosses_show_start_once_on_both_tracks() {
        use crate::ltc::tests::{decode, pcm};
        for fps in [24, 25, 30] {
            let mut d = fixture(fps, ClockSource::Ltc);
            let epoch = d.external.epoch.unwrap();
            let (frames, _) = decode(&pcm(48000, fps, -1.), 48000, fps, 1, None, epoch);
            for (stamp, signal) in frames {
                d.receive_clock(ClockSource::Ltc, signal, stamp);
                run(&mut d, stamp.duration_since(epoch).as_secs_f64());
            }
            assert_eq!(d.tc.fired, [0, 1]);
            assert!(d.tc_run && d.playhead > 0.2);
        }
    }
    #[test]
    fn mtc_requires_ordered_quarters_compensates_two_frames_and_rejects_drop_frame() {
        let mut parser = crate::midi::Parser::default();
        let mut d = fixture(25, ClockSource::Mtc);
        let mut feed = |d: &mut Desk, parts: &[u8]| {
            let mut n = 0;
            for &q in parts {
                parser.byte(0xf1);
                if let Some(msg) = parser.byte(q) {
                    d.handle_midi_message(msg, d.external.epoch);
                    n += 1;
                }
            }
            n
        };
        // 00:59:59:23 + two frames = 01:00:00:00.
        let seq = [0x07, 0x11, 0x2b, 0x33, 0x4b, 0x53, 0x60, 0x72];
        assert_eq!(feed(&mut d, &seq[..4]), 0);
        assert_eq!(feed(&mut d, &seq[5..]), 0);
        assert_eq!(feed(&mut d, &seq), 1);
        run(&mut d, 0.);
        assert_eq!(d.tc.fired, vec![0, 1]);
        assert_eq!(d.tc_flywheel.fps, 25);
        let mut drop = seq;
        drop[7] = 0x74;
        feed(&mut d, &drop);
        assert!(d.external.error.as_deref().unwrap().contains("29.97"));
        let mut bad = seq;
        bad[1] = 0x16;
        assert_eq!(feed(&mut d, &bad), 0);
        assert_eq!(d.show.fps, 30);
    }

    #[test]
    fn art_timecode_loopback_is_independent_of_dmx_and_does_not_echo() {
        use std::net::UdpSocket;
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        for mode in 0..3 {
            let mut d = fixture(25, ClockSource::Art);
            match mode {
                1 => d.dmx_in.start(0, true).unwrap(),
                2 => d.dmx_in.start(port, false).unwrap(),
                _ => {}
            }
            d.poll_art_clock(port).unwrap();
            let pkt = arttimecode_packet(3600., 25);
            for idx in [0, 9, 11, 14, 15, 16, 17, 18] {
                let mut bad = pkt;
                bad[idx] = if idx == 11 { 10 } else { 255 };
                assert_eq!(parse_arttimecode(&bad), None);
                tx.send_to(&bad, ("127.0.0.1", port)).unwrap();
            }
            tx.send_to(&pkt, ("127.0.0.1", port)).unwrap();
            let start = Instant::now();
            while d.tc_flywheel.status == TcStatus::Waiting {
                d.poll_art_clock(port).unwrap();
                assert!(start.elapsed().as_secs() < 1);
                std::thread::sleep(Duration::from_millis(2));
            }
            run(&mut d, 0.);
            assert_eq!(d.tc.fired, vec![0, 1]);
            assert_eq!(d.dmx_in.received(), 0);
            assert!(!d.output.enabled());
            tx.set_nonblocking(true).unwrap();
            assert_eq!(tx.recv(&mut [0; 32]).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
            d.set_follow(ClockSource::Art, false);
            assert!(!d.external.listener.enabled());
        }
    }
}
