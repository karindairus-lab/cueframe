//! The playback cursor and the DMX clock are separate. Safety and manual controls
//! keep wall time, including during a pause or an external signal loss.
use super::*;

struct AttributeFade {
    track: usize,
    start: f32,
    duration: f32,
    from: Program,
    to: Program,
}

pub(crate) struct PreviewFrame {
    pub at: f32,
    pub cue: Option<usize>,
    pub looks: Looks,
}

#[derive(Default)]
pub(crate) struct Playback {
    pub active: bool,
    pub live_seek: bool,
    pub monitor: bool,
    pub map_zoom: u8,
    pub overhead: bool,
    pub preview: Option<PreviewFrame>,
    start: Option<f32>,
    pub burst_until: Option<f32>,
    pub burst_scene: Option<u32>,
    pub finished: bool,
    pub dark: Looks,
    attributes: BTreeMap<(u32, u16), AttributeFade>,
    pub locked: BTreeSet<usize>,
    pub muted: BTreeSet<usize>,
    #[cfg(test)]
    pub fired: Vec<usize>,
}

impl Desk {
    pub(crate) fn cursor(&self) -> f32 {
        self.tc.preview.as_ref().map_or(self.playhead, |frame| frame.at)
    }

    pub(crate) fn play_timecode(&mut self, restart: bool) {
        if self.external.follow {
            self.set_follow(self.external.source, true);
            return;
        }
        if self.track_job.is_some() {
            self.notify("Wait for audio analysis to finish.", true);
            return;
        }
        let at = if restart || (self.tc.finished && self.tc.preview.is_none()) { 0. } else { self.cursor() };
        self.player.stop();
        self.rehearsal = None;
        self.tc.monitor = self.show.music.is_some() && self.show.cues.iter().any(|c| c.timed);
        self.tc.start = Some(at);
        if restart {
            self.tc.preview = None;
        }
        self.tc_run = true;
        self.playing = false;
        self.al_ritmo.enabled = false;
        self.auto_director.enabled = false;
        self.auto_haze_active = false;
        self.force_redraw = true;
    }

    pub(crate) fn pause_timecode(&mut self) {
        if self.external.follow {
            self.external.paused = true;
        }
        self.player.stop();
        self.tc.start = None;
        self.tc_run = false;
        self.playing = false;
        self.stop_song_strobe();
        self.force_redraw = true;
    }

    pub(super) fn stop_song_strobe(&mut self) {
        self.tc.burst_scene = None;
        if self.tc.burst_until.take().is_some() {
            self.burst = None;
            self.strobe = self.strobe_pad;
        }
    }

    pub(crate) fn reset_timecode(&mut self) {
        if self.external.follow {
            self.set_follow(self.external.source, false);
        }
        self.pause_timecode();
        self.tc.active = false;
        self.tc.monitor = false;
        self.tc.map_zoom = 0;
        self.tc.dark.clear();
        self.tc.attributes.clear();
        self.tc.finished = false;
        self.tc.preview = None;
        self.clock_tc = 0.;
        self.playhead = 0.;
    }

    pub(crate) fn song_beats(&self, at: f32) -> f32 {
        let beats = if let Some(m) = &self.show.music {
            m.beat_at(at) * self.show.bpm / m.bpm.max(1.)
        } else {
            at * self.show.bpm / 60.
        };
        beats * self.speed()
    }

    pub(super) fn scene_clock(&self, back: f32) -> (f32, f32) {
        if self.tc.active && self.flash_held.is_none() {
            let at = (self.playhead - back).max(0.);
            (at, self.song_beats(at))
        } else {
            (self.time - back, self.beat - back * self.show.bpm * self.speed() / 60.)
        }
    }

    pub(crate) fn advance_fades(&mut self, dt: f32) {
        self.scene_time += dt;
        self.fade_elapsed += dt;
        for lf in self.lane_fades.values_mut() {
            lf.elapsed += dt;
        }
    }

    // A tracked colour or intensity change does not restart the underlying
    // chase, position fade or FX. Keep each changed attribute on its own clock.
    pub(super) fn track_attributes(&mut self, c: &Cue) -> bool {
        if c.action == CueAction::Look && c.tracking {
            let Some(sc) = self.show.scene(c.scene) else {
                return false;
            };
            if !sc.looks.is_empty()
                && sc.chase.steps.len() <= 1
                && sc.looks.values().all(|p| {
                    p.active_mask != 0 && p.active_mask & !(attr_mask::COLOR | attr_mask::DIMMER) == 0
                })
            {
                for (&id, &raw) in &sc.looks {
                    let Some(&from) = self.fade_from.get(&id) else {
                        continue;
                    };
                    let mut to = self.show.resolve_presets(id, raw);
                    to.dim *= sc.level;
                    for bit in [attr_mask::DIMMER, attr_mask::COLOR] {
                        if !raw.has_attr(bit) {
                            continue;
                        }
                        let duration = if bit == attr_mask::COLOR {
                            c.color_fade.unwrap_or(c.fade)
                        } else if to.dim < from.dim {
                            c.out_fade.unwrap_or(c.fade)
                        } else {
                            c.fade
                        };
                        self.tc.attributes.insert(
                            (id, bit),
                            AttributeFade { track: c.track, start: c.at + c.delay, duration, from, to },
                        );
                    }
                }
                return true;
            }
        }
        self.tc.attributes.retain(|_, a| a.track != c.track);
        false
    }

    pub(super) fn apply_attributes(&self, looks: &mut Looks, programmer: &Looks, at: f32) {
        for (&(id, bit), fade) in &self.tc.attributes {
            if programmer.contains_key(&id) {
                continue;
            }
            if let Some(p) = looks.get_mut(&id) {
                let t = if at < fade.start {
                    0.
                } else if fade.duration <= 0. {
                    1.
                } else {
                    ((at - fade.start) / fade.duration).min(1.)
                };
                let mut value = if t >= 1. {
                    fade.to
                } else {
                    fade.from.blend_parts(fade.to, t, t, self.show.color_fade(id, t))
                };
                value.active_mask = bit;
                *p = merge_masked(*p, value, false);
            }
        }
    }

    // Resolve by fixture, not by row. A dimmer cue on another lane must not
    // block preparation, nor make the motor continue moving on Pause.
    pub(super) fn timed_mib(&self, looks: &mut Looks, programmer: &Looks, at: f32) {
        if !self.show.cues.iter().any(|c| c.timed && c.mib && c.at >= at) {
            return;
        }
        let mut last = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for (index, when) in self.timed_order(None, f32::INFINITY) {
            let c = &self.show.cues[index];
            if c.action != CueAction::Look {
                continue;
            }
            let Some(scene) = self.show.scene(c.scene) else {
                continue;
            };
            for (&id, &raw) in &scene.looks {
                if !raw.has_attr(attr_mask::POS) {
                    continue;
                }
                if when < at {
                    last.insert(id, when + c.delay + c.out_fade.unwrap_or(c.fade));
                    continue;
                }
                if !seen.insert(id) || !c.mib || programmer.contains_key(&id) {
                    continue;
                }
                let Some(p) = looks.get_mut(&id) else { continue };
                if p.dim > 0.005 {
                    continue;
                }
                let start = (when - c.mib_fade.max(0.01)).max(*last.get(&id).unwrap_or(&0.));
                if start > at {
                    continue;
                }
                let t = if when > start {
                    crate::playback::smooth(((at - start) / (when - start)).clamp(0., 1.))
                } else {
                    1.
                };
                let dest = self.show.resolve_presets(id, raw);
                let mut q = p.blend_split_beam(dest, t, t, t, self.show.color_fade(id, t), t);
                q.dim = 0.;
                q.strobe = 0.;
                q.fx = 0;
                q.tilt_saw = None;
                q.flyout = None;
                *p = q;
            }
        }
    }

    pub(crate) fn timed_order(&self, from: Option<f32>, through: f32) -> Vec<(usize, f32)> {
        let mut due: Vec<_> = self
            .show
            .cues
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.timed
                    && !self.tc.muted.contains(&c.track)
                    && c.at >= 0.
                    && from.is_none_or(|p| c.at > p)
                    && c.at <= through
            })
            .map(|(i, c)| (i, c.at))
            .collect();
        // Keep the manual GO and Favorites indices intact, including ties across tracks.
        due.sort_by(|a, b| a.1.total_cmp(&b.1));
        due
    }

    pub(crate) fn timed_cue(&mut self, i: usize, through: f32, restoring: bool) {
        let c = &self.show.cues[i];
        if let CueAction::Strobe { duration, rate, mode, white } = c.action {
            let end = c.at + duration;
            if end <= through || !self.tc_run || (restoring && c.at < through) {
                return;
            }
            self.burst = Some((self.time + end - through, rate, mode, white));
            self.tc.burst_until = Some(end);
            self.tc.burst_scene = c.is_generated().then_some(c.scene);
            self.cue = Some(i);
        } else {
            if let CueAction::Blackout { all: true } = c.action {
                self.stop_song_strobe();
                self.tc.attributes.clear();
            }
            // A held Flash is a live overlay. Update its saved return state instead.
            let flash = self.flash_held.take();
            if let Some((active, prog)) = self.flash_saved.as_mut() {
                std::mem::swap(active, &mut self.show.on_air);
                std::mem::swap(prog, &mut self.show.programmer);
            }
            self.apply_cue(i, true);
            if let Some((active, prog)) = self.flash_saved.as_mut() {
                std::mem::swap(active, &mut self.show.on_air);
                std::mem::swap(prog, &mut self.show.programmer);
            }
            self.flash_held = flash;
        }
        #[cfg(test)]
        if !restoring || self.show.cues[i].at == through {
            self.tc.fired.push(i);
        }
    }

    // Rebuild only lighting state. No output, motor simulation or transient playback
    // is run for intermediate events, even when seeking across a long cue sequence.
    pub(crate) fn restore_timecode(&mut self, target: f32) {
        let target = target.max(0.);
        self.stop_song_strobe();
        self.tc.active = true;
        self.tc.finished = false;
        self.tc.preview = None;
        self.cue = None;
        self.cue_lanes.clear();
        self.lane_fades.clear();
        if let Some((active, _)) = self.flash_saved.as_mut() {
            active.clear();
        } else {
            self.show.on_air.clear();
        }
        self.scene_starts.clear();
        self.tc.dark.clear();
        self.tc.attributes.clear();
        for c in self.show.cues.iter().filter(|c| c.timed && c.action == CueAction::Look) {
            if let Some(sc) = self.show.scene(c.scene) {
                for &id in sc.looks.keys().chain(sc.chase.steps.iter().flat_map(|step| step.looks.keys())) {
                    if let std::collections::btree_map::Entry::Vacant(entry) = self.tc.dark.entry(id) {
                        if let Some(f) = self.show.fixture(id) {
                            entry.insert(dark_position(f.home));
                        }
                    }
                }
            }
        }
        self.mib_blend.clear();
        self.fade_len = 0.;
        self.fade_delay = 0.;
        self.fade_out_len = 0.;
        self.fade_pos_len = 0.;
        self.fade_col_len = 0.;
        self.fade_beam_len = 0.;
        self.fade_elapsed = 0.;
        self.scene_time = 0.;
        self.playhead = 0.;
        for (i, at) in self.timed_order(None, target) {
            self.advance_fades(at - self.playhead);
            self.playhead = at;
            self.timed_cue(i, target, true);
        }
        self.advance_fades(target - self.playhead);
        self.playhead = target;
        self.clock_tc = f64::from(target);
        self.force_redraw = true;
    }

    pub(crate) fn preview_seek(&mut self, seconds: f32, released: bool) {
        if !seconds.is_finite() {
            return;
        }
        let limit = self.show.music.as_ref().map_or(86400., |m| m.duration.max(0.));
        let at = seconds.clamp(0., limit);
        if !self.external.follow {
            self.pause_timecode();
        }
        if released && self.tc.live_seek && !self.external.follow {
            self.restore_timecode(at);
        } else if self.tc.preview.as_ref().is_none_or(|frame| frame.at != at) {
            let mut preview = Desk::new(self.show.clone());
            preview.speed_mult = self.speed_mult;
            preview.tc.muted = self.tc.muted.clone();
            preview.restore_timecode(at);
            self.tc.preview = Some(PreviewFrame { at, cue: preview.cue, looks: preview.preview_looks() });
        }
        self.force_redraw = true;
    }

    pub(super) fn preview_override(&self) -> Option<&Looks> {
        self.tc.preview.as_ref().filter(|_| !self.black).map(|frame| &frame.looks)
    }

    fn internal_position(&mut self, elapsed: f64) -> Result<Option<f32>, String> {
        if !self.tc.active && self.tc.start.is_none() {
            self.tc.start = Some(self.playhead);
        }
        let requested = self.tc.start.unwrap_or(self.playhead);
        let at = if let Some(m) = &self.show.music {
            if !self.player.opened() {
                self.player.start(&m.path, requested)?;
            }
            let Some(time) = self.player.read_position(m.duration)? else { return Ok(None) };
            time.max(requested).min(m.duration)
        } else if self.tc.start.is_some() {
            requested
        } else {
            self.clock_tc += elapsed;
            self.clock_tc as f32
        };
        if let Some(start) = self.tc.start.take() {
            if !self.tc.active || self.tc.finished || self.tc.preview.is_some() || self.playhead != start {
                self.restore_timecode(start);
            }
        }
        Ok(Some(at))
    }

    pub(super) fn internal_tick(
        &mut self,
        elapsed: f64,
        preview_dt: &mut f32,
        edges: &mut Vec<(f64, u32, bool)>,
    ) {
        let at = match self.internal_position(elapsed) {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(e) => {
                self.pause_timecode();
                self.tc.monitor = false;
                self.notify(e, true);
                return;
            }
        };
        self.advance_timecode(at, preview_dt, edges);
        let ended = if let Some(m) = &self.show.music {
            at >= m.duration
        } else {
            self.show.cues.iter().any(|c| c.timed)
                && self.show.cues.iter().filter(|c| c.timed).all(|c| at >= c.end_time())
        };
        if ended {
            self.pause_timecode();
            self.tc.finished = true;
        }
    }

    pub(crate) fn advance_timecode(
        &mut self,
        target: f32,
        preview_dt: &mut f32,
        edges: &mut Vec<(f64, u32, bool)>,
    ) {
        let prev = self.playhead;
        if target <= prev {
            return;
        }
        let render = *preview_dt <= 5.
            && !self.dmx_driven_preview
            && self.dmx_in_mode != DmxInMode::VisualizerOnly
            && self.freeze.is_none();
        for (i, at) in self.timed_order(Some(prev), target) {
            self.advance_fades(at - self.playhead);
            self.playhead = at;
            let back = (target - at).clamp(0., *preview_dt);
            // Finish the preceding interval while its scene and fade are still available.
            if render && *preview_dt > back {
                let mut sim = std::mem::take(&mut self.physics);
                let mut phases = std::mem::take(&mut self.phases);
                sim.advance(
                    &self.show,
                    *preview_dt - back,
                    self.motor_physics,
                    |lag| {
                        let mut p =
                            self.compose(&self.show.programmer, &self.fade_from, &self.prog_fade_from, lag);
                        self.evaluate_at(&mut p, self.beat - lag * self.show.bpm * self.speed() / 60.);
                        let t = self.time - back - lag;
                        self.post_at(&mut p, t, self.strobe_pad || self.burst.is_some_and(|x| x.0 > t));
                        p
                    },
                    &mut phases,
                );
                edges.append(&mut sim.edges);
                self.physics = sim;
                self.phases = phases;
                *preview_dt = back;
            }
            self.timed_cue(i, target, false);
        }
        self.advance_fades(target - self.playhead);
        self.playhead = target;
        if self.tc.burst_until.is_some_and(|end| target >= end) {
            self.stop_song_strobe();
        }
    }
}

pub(super) fn dark_position(p: Program) -> Program {
    Program { dim: 0., strobe: 0., fx: 0, tilt_saw: None, flyout: None, ..p }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{checks::tick_at, model::Scene};
    fn rig() -> (Desk, u32, u32) {
        let mut s = Show::default();
        let ids = s.patch(0, "Mover", 1, 1, 2, false).unwrap();
        for (n, (track, at, pan, dim, fade)) in
            [(0, 0., -60., 1., 0.), (1, 0., 0., 1., 0.), (0, 20., 60., 0.5, 4.), (1, 20., 0., 0.25, 0.5)]
                .into_iter()
                .enumerate()
        {
            let scene = s.id();
            let p = Program {
                pan,
                dim,
                rgb: if n < 2 { [255, 0, 0] } else { [0, 0, 255] },
                ..Default::default()
            };
            s.scenes.push(Scene {
                id: scene,
                level: 1.,
                looks: Looks::from([(ids[track], p)]),
                ..Default::default()
            });
            s.cues.push(Cue { scene, at, fade, track, timed: true, hold: 12., ..Default::default() });
        }
        s.cues.push(Cue {
            at: 21.,
            track: 0,
            action: CueAction::Strobe { duration: 0.25, rate: 9., mode: 0, white: true },
            timed: true,
            ..Default::default()
        });
        (Desk::new(s), ids[0], ids[1])
    }
    #[test]
    fn rgb_cmy_and_mechanical_wheel_follow_the_same_two_second_cue() {
        let mut s = Show::default();
        let mut ids = vec![];
        for (i, channels) in
            ["dimmer red green blue", "dimmer cyan magenta yellow colorWheel", "dimmer colorWheel"]
                .into_iter()
                .enumerate()
        {
            let mut pf = crate::model::Profile::new("Spot", "Moving head", channels);
            if i > 0 {
                pf.wheel = vec![(0, [255; 3]), (40, [255, 0, 0]), (80, [128, 0, 128]), (120, [0, 0, 255])];
            }
            pf.physics.wheel_ms = 100.;
            s.profiles.push(pf);
            ids.push(s.patch(s.profiles.len() - 1, "Fixture", 1, 1 + i as u16 * 10, 1, false).unwrap()[0]);
        }
        for (at, rgb) in [(0., [255, 0, 0]), (1., [0, 0, 255])] {
            let scene = s.id();
            let looks = ids.iter().map(|&id| (id, Program { dim: 1., rgb, ..Default::default() })).collect();
            s.scenes.push(Scene { id: scene, level: 1., looks, ..Default::default() });
            s.cues.push(Cue {
                scene,
                at,
                timed: true,
                fade: if at == 0. { 0. } else { 2. },
                generated: Some(true),
                ..Default::default()
            });
        }
        let mut d = Desk::new(s);
        let mut slots = vec![];
        for n in 0..=60 {
            let t = n as f32 / 20.;
            d.restore_timecode(t);
            let look = d.source();
            let bytes = crate::output::frames(&d.show, &look, 0.);
            let data = &bytes[&1];
            assert_eq!(data[14], 0, "CMY wheel must be open");
            if slots.last() != Some(&data[21]) {
                slots.push(data[21]);
            }
            if n == 22 {
                assert_eq!(data[20], 0, "dark during two-slot transit");
            }
            if n == 25 {
                assert_eq!(data[20], 255);
            }
            if n == 40 {
                assert_eq!(look[&ids[0]].rgb, look[&ids[1]].rgb);
                for ch in [0, 2] {
                    assert!(look[&ids[0]].rgb[ch].abs_diff(128) <= 1);
                }
                let decoded = crate::dmx_decode::decode_frames(&d.show, &bytes, &Looks::new(), false);
                for id in &ids {
                    assert_eq!(decoded[id].rgb, look[id].rgb);
                }
            }
        }
        assert_eq!(slots, [40, 120]);
        d.restore_timecode(0.);
        d.set_blind(true);
        let wheel = ids[2];
        d.show.programmer.insert(wheel, Program { dim: 0., rgb: [0, 0, 255], ..Default::default() });
        d.restore_timecode(0.8);
        let live = d.dmx_source();
        assert_eq!(live[&wheel].rgb, [255, 0, 0]);
        assert_eq!(live[&wheel].dim, 1.);
        assert_eq!(d.source()[&wheel].dim, 0.);
    }

    #[test]
    fn a_dimmer_and_color_cue_does_not_restart_a_position_fade() {
        let (mut d, id, _) = rig();
        let scene = d.show.id();
        let p = Program {
            dim: 0.2,
            rgb: [20, 180, 70],
            active_mask: attr_mask::DIMMER | attr_mask::COLOR,
            ..Default::default()
        };
        d.show.scenes.push(Scene {
            id: scene,
            level: 1.,
            looks: Looks::from([(id, p)]),
            ..Default::default()
        });
        d.show.cues.push(Cue { scene, at: 20.25, timed: true, track: 0, ..Default::default() });
        for at in [20.3, 20.5, 20.9] {
            d.restore_timecode(at);
            let p = d.source()[&id];
            assert!((p.pan - (-60. + (at - 20.) * 30.)).abs() < 0.002, "{}", p.pan);
            assert_eq!(p.dim, 0.2);
            assert_eq!(p.rgb, [20, 180, 70]);
        }
    }
    #[test]
    fn mib_follows_the_fixture_across_unrelated_tracks() {
        let (mut d, id, _) = rig();
        d.show.scenes[0].looks.get_mut(&id).unwrap().dim = 0.;
        d.show.cues[2].mib = true;
        d.show.cues[2].mib_fade = 2.;
        d.show.cues[1].at = 19.5;
        let start = d.show.scenes[0].looks[&id].pan;
        let target = d.show.scenes[2].looks[&id].pan;
        d.restore_timecode(19.);
        assert!((d.source()[&id].pan - (start + target) * 0.5).abs() < 0.01);
        assert_eq!(d.source()[&id].dim, 0.);
        d.restore_timecode(19.98);
        assert!((d.source()[&id].pan - target).abs() < 0.1);
    }

    #[test]
    fn simultaneous_zero_and_late_cues_do_not_repeat() {
        let (mut d, a, b) = rig();
        let ctx = Context::default();
        d.al_ritmo.enabled = true;
        d.auto_director.enabled = true;
        d.toggle_cue_playback();
        for t in [0., 0., 19.96, 20.08, 20.08] {
            tick_at(&mut d, &ctx, t);
        }
        assert!(!d.al_ritmo.enabled && !d.auto_director.enabled);
        assert_eq!(d.tc.fired, vec![0, 1, 2, 3]);
        assert_eq!(d.cue_lanes.len(), 2);
        assert!((d.source()[&a].pan + 57.6).abs() < 0.002);
        assert!((d.source()[&b].dim - 0.88).abs() < 0.002);
        d.play_timecode(true);
        tick_at(&mut d, &ctx, 20.1);
        assert_eq!(d.playhead, 0.);
        assert_eq!(d.tc.fired, vec![0, 1, 2, 3, 0, 1]);
    }
    #[test]
    fn hard_end_arrives_on_the_last_preview_frame() {
        let (mut d, a, b) = rig();
        d.show.cues.truncate(4);
        for cue in &mut d.show.cues {
            cue.hold=0.;
            cue.fade=0.;
            if cue.at>0. {cue.at=1.;}
        }
        for scene in d.show.scenes.iter_mut().skip(2) {
            for p in scene.looks.values_mut() {p.dim=0.;}
        }
        let ctx=Context::default();
        d.play_timecode(true);
        tick_at(&mut d,&ctx,0.1);
        tick_at(&mut d,&ctx,0.8);
        assert!(d.live[&a].dim>0.9 && d.live[&b].dim>0.9);
        tick_at(&mut d,&ctx,1.1);
        assert!(d.tc.finished && !d.tc_run);
        assert_eq!((d.live[&a].dim,d.live[&b].dim),(0.,0.));
    }

    #[test]
    fn seek_and_pause_match_continuous_multitrack_play() {
        let (mut d, a, b) = rig();
        let ctx = Context::default();
        d.toggle_cue_playback();
        for t in [0., 20., 21., 22.] {
            tick_at(&mut d, &ctx, t);
        }
        let target = d.source();
        assert_eq!(target[&a].pan, 0.);
        assert_eq!(target[&a].rgb, [128, 0, 128]);
        assert_eq!(target[&b].dim, 0.25);
        assert!(d.burst.is_none());
        d.pause_timecode();
        let before = d.levels.clone();
        tick_at(&mut d, &ctx, 27.);
        assert_eq!(before, d.levels);
        assert_eq!(target, d.source());
        d.play_timecode(false);
        tick_at(&mut d, &ctx, 27.);
        tick_at(&mut d, &ctx, 28.);
        assert_eq!(d.source()[&a].pan, 30.);
        assert_eq!(d.tc.fired, vec![0, 1, 2, 3, 4]);
        let live_cue = d.cue;
        d.preview_seek(19., false);
        assert_eq!(d.tc.preview.as_ref().unwrap().cue, Some(1));
        assert_eq!(d.cue, live_cue);
        assert_ne!(d.cue, Some(1));
        d.preview_seek(22., false);
        tick_at(&mut d, &ctx, 28.1);
        assert_eq!(d.playhead, 23.);
        assert_eq!(d.preview_looks()[&a].pan, 0.);
        d.preview_seek(22., true);
        assert_eq!(d.source()[&a].pan, 30.);
        d.play_timecode(false);
        tick_at(&mut d, &ctx, 28.2);
        assert_eq!(d.source(), target);
        assert!(d.burst.is_none());
        d.tc.live_seek = true;
        d.preview_seek(20., false);
        assert_eq!(d.source(), target);
        d.preview_seek(20., true);
        assert_eq!(d.source()[&a].pan, -60.);
        assert!(!d.tc_run);
        let fired = d.tc.fired.len();
        d.play_timecode(false);
        tick_at(&mut d, &ctx, 28.3);
        assert_eq!(d.tc.fired.len(), fired);
    }
    #[test]
    fn blackout_between_cues_and_missing_media_are_safe() {
        let (mut d, a, b) = rig();
        d.show.fixtures[0].home.dim = 1.;
        d.show.cues.push(Cue {
            at: 22.,
            timed: true,
            action: CueAction::Blackout { all: true },
            ..Default::default()
        });
        d.restore_timecode(23.);
        assert_eq!((d.source()[&a].dim, d.source()[&b].dim), (0., 0.));
        assert!(d.burst.is_none() && d.show.on_air.is_empty());
        d.show.music = Some(crate::music::Track {
            path: "/nonexistent/lumora-audio.wav".into(),
            duration: 30.,
            ..Default::default()
        });
        d.play_timecode(true);
        tick_at(&mut d, &Context::default(), 0.);
        assert!(!d.tc_run && d.msg_error && d.show.on_air.is_empty());
    }
    #[test]
    fn prism_follows_audio_through_seek_pause_and_fx_speed_changes() {
        let (mut d, a, _) = rig();
        let p = d.show.scenes[0].looks.get_mut(&a).unwrap();
        p.prism = 191;
        p.prism_rays = Some(8);
        p.prism_sync = Some(crate::model::PrismSync {
            at: 0., phase: 0., from: 0.125, to: 0.125, span: 8., pulse: false,
        });
        d.show.music = Some(crate::music::Track {
            duration: 10., bpm: 120., beats: vec![0., 0.5, 1., 1.25, 1.5], ..Default::default()
        });
        d.tc_run = true;
        d.restore_timecode(1.125);
        let current = |d: &Desk| {
            let mut looks = d.source();
            d.finalize_evaluated(&mut looks);
            let mut flat = vec![];
            d.source_into_flat(&mut flat);
            d.finalize_evaluated_flat(&mut flat, d.beat);
            assert_eq!(flat[0], looks[&a]);
            looks[&a]
        };
        let running = current(&d);
        assert!(running.prism_rot > 0);
        assert!((running.prism_angle.unwrap() - if d.show.fixture(a).unwrap().pos.x < 0. {247.5} else {112.5}).abs() < 0.001);
        d.speed_mult = 2.;
        d.show.bpm = 90.;
        assert_eq!(current(&d), running);
        d.pause_timecode();
        d.beat += 120.;
        let held = current(&d);
        assert_eq!(held.prism_angle, running.prism_angle);
        assert_eq!(held.prism_rot, 0);
        d.preview_seek(0.5, true);
        d.preview_seek(1.125, true);
        assert_eq!(d.preview_looks()[&a].prism_angle, running.prism_angle);
    }
    #[test]
    fn motion_and_both_strobes_stop_without_stopping_the_safety_clock() {
        let (mut d, a, _) = rig();
        let p = d.show.scenes[2].looks.get_mut(&a).unwrap();
        p.set_fx(1);
        p.strobe = 0.5;
        let ctx = Context::default();
        d.play_timecode(false);
        for t in [0., 20., 21.1] {
            tick_at(&mut d, &ctx, t);
        }
        assert!(d.burst.is_some());
        d.pause_timecode();
        tick_at(&mut d, &ctx, 21.2);
        let mut p = d.source();
        d.finalize_evaluated(&mut p);
        assert_eq!(p[&a].strobe, 0.);
        tick_at(&mut d, &ctx, 26.7);
        let mut q = d.source();
        d.finalize_evaluated(&mut q);
        assert_eq!(p, q);
        assert!(!d.strobe && d.burst.is_none());
        assert!(d.time > 26. && d.playhead < 22.);
        d.black = true;
        tick_at(&mut d, &ctx, 26.8);
        assert!(d.levels.values().all(|u| u.iter().all(|v| *v == 0)));
    }
}
