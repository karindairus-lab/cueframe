//! Offline timeline preview. The preview owns its snapshot and never calls Desk::tick.
use crate::{
    desk::Desk,
    model::Show,
    output::Frames,
    physics::{PhysicsEngine, HZ},
    render::{
        gpu::{GpuFrameInput, GpuStage},
        Camera,
    },
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

type Gpu = Arc<Mutex<GpuStage>>;
pub fn stage_callback(r: Rect, gpu: Gpu, input: Arc<GpuFrameInput>) -> PaintCallback {
    PaintCallback {
        rect: r,
        callback: std::sync::Arc::new(eframe::egui_glow::CallbackFn::new(move |info, _painter| {
            let vp = info.viewport_in_pixels();
            if let Ok(mut g) = gpu.lock() {
                g.paint(
                    vp.left_px,
                    vp.from_bottom_px,
                    vp.width_px,
                    vp.height_px,
                    &input,
                );
            }
        })),
    }
}

pub struct Timeline {
    locked_indices: Vec<usize>,
    static_source_flat: Option<Vec<crate::model::Program>>,
    profile_luts: Vec<crate::physics::ProfilePhysLut>,
    fixture_ids: Vec<u32>,
    ids_sorted: bool,
    target_buf: Vec<crate::model::Program>,
    actual_buf: Vec<crate::model::Program>,
    phase_buf: Vec<crate::optics::Phase>,
    beat: f64,
    cues: Vec<(usize, f32)>,
    next: usize,
}
impl Timeline {
    fn build_rig_tables(
        d: &Desk,
    ) -> (Vec<usize>, Vec<crate::physics::ProfilePhysLut>, Vec<u32>, bool) {
        let locked_indices = d
            .show
            .fixtures
            .iter()
            .enumerate()
            .filter(|(_, f)| d.show.pyro_mask(f).is_some_and(|m| m.whole))
            .map(|(i, _)| i)
            .collect();
        let profile_luts = d
            .show
            .profiles
            .iter()
            .map(crate::physics::ProfilePhysLut::from_profile)
            .collect();
        let fixture_ids: Vec<u32> = d.show.fixtures.iter().map(|f| f.id).collect();
        let ids_sorted = fixture_ids.windows(2).all(|w| w[0] < w[1]);
        (locked_indices, profile_luts, fixture_ids, ids_sorted)
    }
    pub fn new(d: &Desk, timed: bool) -> Self {
        let cues = if timed { d.timed_order(None, f32::MAX) } else { vec![] };
        // The offline rig is immutable. Resolve safety masks and profile LUTs once, outside the 240 Hz loop.
        let (locked_indices, profile_luts, fixture_ids, ids_sorted) = Self::build_rig_tables(d);
        let static_source_flat = if cues.is_empty() && d.show.on_air.is_empty() {
            let mut flat = Vec::with_capacity(fixture_ids.len());
            d.source_into_flat(&mut flat);
            Some(flat)
        } else {
            None
        };
        let cap = fixture_ids.len();
        Self {
            locked_indices,
            static_source_flat,
            profile_luts,
            fixture_ids,
            ids_sorted,
            target_buf: Vec::with_capacity(cap),
            actual_buf: Vec::with_capacity(cap),
            phase_buf: Vec::with_capacity(cap),
            beat: 0.,
            cues,
            next: 0,
        }
    }
    fn clock(&mut self, d: &mut Desk, tick: u64) {
        let h = if tick == 0 { 0. } else { (1. / HZ) as f32 };
        d.time = (tick as f64 / HZ) as f32;
        if tick == 0 { self.beat = 0.; }
        else { self.beat += f64::from(d.show.bpm * d.speed()) / (60. * HZ); }
        d.beat = self.beat as f32;
        if self.cues.is_empty() {
            d.playhead = d.time;
            d.advance_fades(h);
        } else if tick == 0 {
            d.tc_run = true;
            d.restore_timecode(0.);
            self.next = self.cues.partition_point(|&(_, at)| at <= 0.);
        } else {
            while let Some(&(i, at)) = self.cues.get(self.next) {
                if at > d.time {break;}
                d.advance_fades(at - d.playhead);
                d.playhead = at;
                d.timed_cue(i, d.time, false);
                self.next += 1;
            }
            d.advance_fades(d.time - d.playhead);
            d.playhead = d.time;
        }
        d.strobe = d.burst.is_some_and(|x| x.0 > d.time);
    }
    pub fn step(&mut self, d: &mut Desk, tick: u64, frames: Option<&Frames>) {
        if d.show.fixtures.len() != self.fixture_ids.len()
            || d.show.profiles.len() != self.profile_luts.len()
        {
            let (locked_indices, profile_luts, fixture_ids, ids_sorted) = Self::build_rig_tables(d);
            self.locked_indices = locked_indices;
            self.profile_luts = profile_luts;
            self.fixture_ids = fixture_ids;
            self.ids_sorted = ids_sorted;
            self.static_source_flat = None;
        }
        self.clock(d, tick);
        if let Some(static_flat) = &self.static_source_flat {
            self.target_buf.clear();
            self.target_buf.extend_from_slice(static_flat);
        } else {
            d.source_into_flat(&mut self.target_buf);
        }
        d.finalize_evaluated_flat(&mut self.target_buf, d.beat);
        d.apply_post_fx_flat(&mut self.target_buf);
        if let Some(input) = frames {
            let mut target_map = crate::model::Looks::new();
            for (&fid, &p) in self.fixture_ids.iter().zip(&self.target_buf) {
                target_map.insert(fid, p);
            }
            let decoded = crate::dmx_decode::preview(&d.show, input, &target_map);
            self.target_buf.clear();
            for f in &d.show.fixtures {
                self.target_buf.push(decoded.get(&f.id).copied().unwrap_or(f.home));
            }
        }
        d.physics.step_flat(
            &d.show,
            &self.profile_luts,
            &self.target_buf,
            &mut self.actual_buf,
            &mut self.phase_buf,
            true,
        );
        for &idx in &self.locked_indices {
            if let Some(p) = self.actual_buf.get_mut(idx) {
                p.dim = 0.;
            }
        }
        // Sync flat double-buffered outputs into Desk::live and Desk::phases in-place (zero BTreeMap rebuilds).
        let n = self.fixture_ids.len();
        let mut live_ok = self.ids_sorted && d.live.len() == n;
        if live_ok {
            for ((&k, dst), (&fid, &src)) in d
                .live
                .iter_mut()
                .zip(self.fixture_ids.iter().zip(&self.actual_buf))
            {
                if k == fid {
                    *dst = src;
                } else {
                    live_ok = false;
                    break;
                }
            }
        }
        if !live_ok {
            d.live.clear();
            for (&fid, &src) in self.fixture_ids.iter().zip(&self.actual_buf) {
                d.live.insert(fid, src);
            }
        }
        let mut phases_ok = self.ids_sorted && d.phases.len() == n;
        if phases_ok {
            for ((&k, dst), (&fid, &src)) in d
                .phases
                .iter_mut()
                .zip(self.fixture_ids.iter().zip(&self.phase_buf))
            {
                if k == fid {
                    *dst = src;
                } else {
                    phases_ok = false;
                    break;
                }
            }
        }
        if !phases_ok {
            d.phases.clear();
            for (&fid, &src) in self.fixture_ids.iter().zip(&self.phase_buf) {
                d.phases.insert(fid, src);
            }
        }
    }
}

struct Player {
    original: Show,
    desk: Desk,
    timeline: Timeline,
    next: u64,
    checkpoints: VecDeque<(u64, PhysicsEngine)>,
}
impl Player {
    fn new(show: Show, camera: Camera) -> Self {
        let mut desk = Desk::new(show.clone());
        desk.camera = camera;
        desk.grid = false;
        let timeline = Timeline::new(&desk, true);
        Self {
            original: show,
            desk,
            timeline,
            next: 0,
            checkpoints: VecDeque::new(),
        }
    }

    // Keep only motor state. Reconstruct fades and active scenes without simulating past motors.
    fn seek(&mut self, tick: u64) {
        let checkpoint = self
            .checkpoints
            .iter()
            .filter(|(t, _)| *t <= tick)
            .max_by_key(|p| p.0);
        if tick + 1 < self.next || checkpoint.is_some_and(|p| p.0 > self.next) {
            let camera = self.desk.camera;
            self.desk = Desk::new(self.original.clone());
            self.desk.camera = camera;
            self.desk.grid = false;
            self.timeline.next = 0;
            self.next = 0;
            if let Some((t, physics)) = checkpoint {
                for i in 0..*t {
                    self.timeline.clock(&mut self.desk, i);
                }
                self.desk.physics = physics.clone();
                self.next = *t;
            }
        }
        // Bound each batch so closing the window or dragging again interrupts a long seek.
        for _ in 0..32 {
            if self.next > tick {
                break;
            }
            self.timeline.step(&mut self.desk, self.next, None);
            self.next += 1;
            if self.next % (HZ as u64 * 2) == 0
                && !self.checkpoints.iter().any(|c| c.0 == self.next)
            {
                let cap = (2048 / self.desk.show.fixtures.len().max(1)).clamp(1, 8);
                if self.checkpoints.len() >= cap {
                    self.checkpoints.pop_front();
                }
                self.checkpoints
                    .push_back((self.next, self.desk.physics.clone()));
            }
        }
    }
}

type Picture = Arc<Mutex<Option<Arc<GpuFrameInput>>>>;
pub struct Preview {
    commands: mpsc::Sender<(f64, bool)>,
    picture: Picture,
    end: f64,
    playing: bool,
    position: f64,
    frame: Option<Arc<GpuFrameInput>>,
    song: Option<String>,
    silent: bool,
    audio: crate::music::Player,
    error: Option<String>,
}
impl Preview {
    pub fn start_at(show: Show, camera: Camera, ctx: Context, at:f64) -> std::io::Result<Self> {
        let song = show.music.as_ref().map(|m| m.path.clone());
        let end = show.music.as_ref().map_or_else(||show.cues.iter()
            .filter(|c| c.timed)
            .map(|c| f64::from(c.end_time()) + 2.)
            .fold(30., f64::max),|m|f64::from(m.duration)).clamp(0.,86400.);
        let (tx, rx) = mpsc::channel::<(f64, bool)>();
        let picture = Picture::default();
        let dest = picture.clone();
        std::thread::Builder::new()
            .name("Timeline simulation".into())
            .spawn(move || {
                let mut player = Player::new(show, camera);
                let mut request = Some((at.clamp(0.,end), false));
                let mut start = Instant::now();
                let (mut base, mut play) = (0., false);
                loop {
                    if let Some(cmd) = request.take().or_else(|| rx.try_recv().ok()) {
                        (base, play) = rx.try_iter().last().unwrap_or(cmd);
                        start = Instant::now();
                    }
                    let seconds = (base
                        + if play {
                            start.elapsed().as_secs_f64()
                        } else {
                            0.
                        })
                    .min(end);
                    let tick = (seconds * HZ).floor() as u64;
                    player.seek(tick);
                    if player.next <= tick {
                        match rx.try_recv() {
                            Ok(cmd) => request = Some(cmd),
                            Err(mpsc::TryRecvError::Disconnected) => break,
                            _ => {}
                        }
                        continue;
                    }
                    let frame = player.desk.gpu_frame(960, 540);
                    if let Ok(mut slot) = dest.lock() {
                        *slot = Some(frame);
                    }
                    ctx.request_repaint();
                    if play && seconds < end {
                        match rx.recv_timeout(Duration::from_millis(12)) {
                            Ok(cmd) => request = Some(cmd),
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            _ => {}
                        }
                    } else {
                        let Ok(cmd) = rx.recv() else { break };
                        request = Some(cmd);
                    }
                }
            })?;
        Ok(Self {
            commands: tx,
            picture,
            end,
            playing: false,
            position: at.clamp(0.,end),
            frame: None,
            silent: song.is_none(),
            song,
            audio: Default::default(),
            error: None,
        })
    }

    fn request(&mut self) {
        // A snapshot with music advances only to timestamps reported by its audio player.
        let run_silent = self.playing && self.silent;
        if self.commands.send((self.position,run_silent)).is_err() {
            self.audio.stop();
            self.playing=false;
            self.error=Some("Preview stopped".into());
        }
    }

    fn advance(&mut self, allow_sound:bool) -> Result<(),String> {
        let silent = !allow_sound || self.song.is_none();
        if self.silent != silent {
            self.silent = silent;
            self.playing = false;
            self.audio.stop();
            self.request();
        }
        if let Some(frame) = self.picture.lock().ok().and_then(|mut slot| slot.take()) {
            if self.silent {
                self.position = f64::from(frame.time);
                if self.position + 1. / HZ >= self.end { self.playing=false; }
            }
            self.frame = Some(frame);
        }
        if self.silent || !self.playing {return Ok(());}
        let Some(path)=&self.song else{return Ok(());};
        if !self.audio.opened() {
            // A long seek may still be rebuilding motor history. Wait for the matching picture.
            if self.frame.as_ref().is_none_or(|f|(f.time as f64-self.position).abs()>1./HZ+0.003) {
                return Ok(());
            }
            self.audio.start(path,self.position as f32)?;
        }
        if let Some(time)=self.audio.read_position(self.end as f32)? {
            let next=(time as f64).clamp(self.position,self.end);
            if next>self.position {
                self.position=next;
                self.request();
            }
            if self.position>=self.end {
                self.audio.stop();
                self.playing=false;
            }
        }
        Ok(())
    }

    pub fn window(&mut self, ctx: &Context, gpu: Gpu, blackout: bool, allow_sound:bool) -> bool {
        let mut open = true;
        if let Err(error)=self.advance(allow_sound) {
            self.playing=false;
            self.audio.stop();
            self.error=Some(error);
        }
        if self.playing && !self.silent {ctx.request_repaint_after(Duration::from_millis(12));}
        Window::new("Timeline preview")
            .open(&mut open)
            .default_width(640.)
            .show(ctx, |ui| {
                ui.label(if self.song.is_some() {
                    if allow_sound {"♫ Music + timed cues · no DMX from this window"}else{"Silent preview while timecode or Follow is active."}
                }else{"Offline snapshot · timed cues · no DMX from this window"});
                if let Some(msg)=&self.error {ui.label(msg);}
                let width = ui.available_width().clamp(240., 1280.);
                let (r, _) = ui.allocate_exact_size(vec2(width, width * 9. / 16.), Sense::hover());
                ui.painter().rect_filled(r, 0., Color32::BLACK);
                if !blackout {
                    if let Some(frame) = &self.frame {
                        ui.painter().add(stage_callback(r, gpu, frame.clone()));
                    }
                }
                ui.horizontal(|ui| {
                    let mut change = false;
                    if ui
                        .button(if self.playing { "Pause" } else { "Play" })
                        .clicked()
                    {
                        self.playing = !self.playing;
                        if self.position + 1. / HZ >= self.end {
                            self.position = 0.;
                        }
                        change = true;
                    }
                    if ui.button("Rewind").clicked() {
                        self.position = 0.;
                        change = true;
                    }
                    ui.spacing_mut().slider_width = (width - 245.).max(90.);
                    let seek=ui.add(Slider::new(&mut self.position, 0.0..=self.end)
                        .fixed_decimals(3).suffix(" s"));
                    if seek.changed(){self.playing=false;change=true;}
                    if change {
                        self.error=None;
                        self.audio.stop();
                        self.request();
                    }
                });
            });
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Cue, Program, Scene};
    #[test]
    fn seek_restores_motion_phase_and_timed_cues() {
        let mut s = Show::default();
        let id = s.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
        for (i, angle) in [-90., 90., -10.].into_iter().enumerate() {
            let scene = 10 + i as u32;
            let mut look = Scene {
                id: scene,
                level: 1.,
                ..Default::default()
            };
            look.looks.insert(
                id,
                Program {
                    pan: angle,
                    strobe: 0.51,
                    ..Default::default()
                },
            );
            s.scenes.push(look);
            s.cues.push(Cue {
                scene,
                at: i as f32 * 1.5,
                timed: true,
                fade: 0.3,
                haze: Some(i as f32 * 0.25),
                ..Default::default()
            });
        }
        let mut player = Player::new(s, Camera::default());
        let run = |p: &mut Player, t| {
            loop {
                p.seek(t);
                if p.next > t {
                    break;
                }
            }
            (p.desk.live[&id], p.desk.show.stage.haze, p.desk.cue)
        };
        let a = run(&mut player, 525);
        let b = run(&mut player, 1054);
        assert_ne!(a, b);
        assert_eq!(a, run(&mut player, 525));
        assert_eq!(b, run(&mut player, 1054));
        assert_eq!(run(&mut player, 0).2, Some(0));
        assert!(!player.desk.output.enabled());
    }

    #[test]
    fn timeline_flat_step_preserves_pyro_lock_and_live_sync() {
        let mut s = Show::default();
        let mover = s.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
        let mut pyro_pf = crate::model::Profile::new("Unverified Flame", "Flame", "dimmer");
        pyro_pf.unverified = true;
        let pyro_prof_idx = s.profiles.len();
        s.profiles.push(pyro_pf);
        let pyro = s.patch(pyro_prof_idx, "Flame", 1, 50, 1, false).unwrap()[0];
        assert!(s.pyro_mask(&s.fixtures[1]).is_some_and(|m| m.whole));

        for f in &mut s.fixtures {
            f.home.dim = 1.0;
            f.home.fx = 1;
            f.home.size = 0.5;
            f.home.beats = 2.0;
            // An idle rig starts dark. Drive both fixtures to exercise the lock.
            s.programmer.insert(f.id, f.home);
        }
        let mut d = Desk::new(s);
        let mut tl = Timeline::new(&d, false);
        assert!(tl.static_source_flat.is_some());
        assert_eq!(tl.locked_indices, vec![1]);

        for tick in 0..48 {
            tl.step(&mut d, tick, None);
            assert_eq!(d.live.len(), 2);
            assert_eq!(d.phases.len(), 2);
            assert!(d.live[&mover].dim > 0.5, "tick {tick}: mover should stay lit");
            assert_eq!(
                d.live[&pyro].dim, 0.0,
                "tick {tick}: pyro/unverified fixture must stay locked at 0"
            );
        }
    }
}
