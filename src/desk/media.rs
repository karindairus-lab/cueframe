//! Analyse and program new songs off the playback thread. Commit only the new
//! scenes and their slot, never replace the live desk with a worker snapshot.
use super::*;
use crate::{auto_show::AiShowConfig, music::Track};
use std::sync::mpsc::{self, TryRecvError};

type Analysed = Result<(Track, Result<Option<Show>, String>), String>;
pub(crate) struct Import {
    origin: Option<u32>,
    config: AiShowConfig,
    rx: mpsc::Receiver<Analysed>,
}

impl Desk {
    fn factory_cues(&self) -> bool {
        if self.path.is_some()
            || self.source_path.is_some()
            || self.show.name != "Nightfall"
            || self.show.music.is_some()
            || !self.show.media_slots.is_empty()
        {
            return false;
        }
        let demo = Show::demo();
        self.show.cues == demo.cues && self.show.scenes == demo.scenes
    }

    pub(super) fn load_media(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.track_job =
            Some(Import { origin: self.show.active_media_slot, config: self.ai_cfg.clone(), rx });
        let mut cfg = self.ai_cfg.clone();
        let options = self.options(None);
        let new_song = !self.show.media_slots.iter().any(|slot| Path::new(&slot.track.path) == path)
            && self.show.music.as_ref().is_none_or(|t| Path::new(&t.path) != path);
        let needs_show =
            new_song && (self.show.music.is_some() || self.show.cues.is_empty() || self.factory_cues());
        let mut draft = needs_show.then(|| Show {
            stage: self.show.stage.clone(),
            fixtures: self.show.fixtures.clone(),
            profiles: self.show.profiles.clone(),
            groups: self.show.groups.clone(),
            layouts: self.show.layouts.clone(),
            pages: self.show.pages.clone(),
            tracks: self.show.tracks.clone(),
            fps: self.show.fps,
            ..Default::default()
        });
        std::thread::spawn(move || {
            let result = crate::music::load(&path).map(|track| {
                let built = if let Some(show) = draft.as_mut() {
                    show.bpm = track.bpm;
                    show.music = Some(track.clone());
                    versions::generate(show, &mut cfg, &options).map(|_| draft)
                } else {
                    Ok(None)
                };
                (track, built)
            });
            let _ = tx.send(result);
        });
        self.notify("Analysing music and preparing timecode…", false);
    }

    pub(super) fn poll_import(&mut self, ctx: &Context) {
        let Some(job) = &self.track_job else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("Audio analysis stopped unexpectedly.".into()),
        };
        let job = self.track_job.take().unwrap();
        let select = job.origin == self.show.active_media_slot
            && !self.tc_run
            && !self.output.enabled()
            && !self.external.follow
            && (!self.tc.active || self.tc.finished)
            && self.flash_held.is_none();
        let status = result.and_then(|(t, draft)| self.finish_import(t, draft, job.config, select));
        match status {
            Ok(msg) => self.notify(msg, false),
            Err(e) => self.notify(e, true),
        }
    }

    pub(super) fn register_media(&mut self, track: Track, refresh: bool) -> u32 {
        self.save_active_media_slot();
        if let Some(slot) = self.show.media_slots.iter_mut().find(|s| s.track.path == track.path) {
            if refresh {
                slot.track = track;
                if Some(slot.id) == self.show.active_media_slot {
                    self.show.music = Some(slot.track.clone());
                    self.show.bpm = slot.track.bpm;
                }
            }
            return slot.id;
        }
        let make_slot = |id, track: Track, cues| MediaShowSlot {
            id,
            name: Path::new(&track.path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
            track,
            cues,
            vibe_brief: self.ai_cfg.brief.clone(),
            motion_genre: self.ai_cfg.motion_genre,
            parallel_beams: self.ai_cfg.parallel_beams,
            beam_combo: self.ai_cfg.beam_combo,
            hit_rate: self.ai_cfg.hit_rate,
            prism_rays: self.ai_cfg.prism_rays,
            palette_override: self.ai_cfg.palette_override,
            fan_width: self.ai_cfg.fan_width,
            prism_mode: self.ai_cfg.prism_mode,
            use_floor_halo: self.ai_cfg.use_floor_halo,
            allow_gobo: self.ai_cfg.allow_gobo,
            allow_strobe: self.ai_cfg.allow_strobe,
            allow_blinder: self.ai_cfg.allow_blinder,
            blackout_before_drop: self.ai_cfg.blackout_before_drop,
            auto_haze: self.ai_cfg.auto_haze,
            led_color_weight: self.ai_cfg.led_color_weight,
            seed: self.ai_cfg.seed,
            ..Default::default()
        };
        // Preserve a single-song document written before the media list existed.
        if self.show.active_media_slot.is_none() {
            if let Some(old) = self.show.music.clone().filter(|t| t.path != track.path) {
                let id = self.show.id();
                self.show.media_slots.push(make_slot(id, old, self.show.cues.clone()));
                self.show.active_media_slot = Some(id);
            }
        }
        let cues = if self.show.media_slots.is_empty() { self.show.cues.clone() } else { vec![] };
        let id = self.show.id();
        self.show.media_slots.push(make_slot(id, track, cues));
        self.dirty = true;
        id
    }

    fn finish_import(
        &mut self,
        track: Track,
        draft: Result<Option<Show>, String>,
        config: AiShowConfig,
        select: bool,
    ) -> Result<String, String> {
        let factory = self.factory_cues();
        let exists = self.show.media_slots.iter().any(|s| s.track.path == track.path);
        if exists && !select {
            return Ok("Song already in the list. Live playback unchanged.".into());
        }
        let id = self.register_media(track, select);
        let index = self.show.media_slots.iter().position(|s| s.id == id).unwrap();
        let empty = self.show.media_slots[index].cues.is_empty();
        let mut count = 0;
        let mut error = None;
        if !exists && (empty || factory) {
            match draft {
                Ok(Some(mut built)) => {
                    if built.fixtures != self.show.fixtures
                        || built.profiles != self.show.profiles
                        || !built.tracks.starts_with(&self.show.tracks)
                        || !built.pages.starts_with(&self.show.pages)
                        || config != self.ai_cfg && select
                    {
                        error = Some(
                            "Rig or settings changed during analysis. Song kept. Rebuild before playback."
                                .into(),
                        );
                    } else {
                        let mut ids = BTreeMap::new();
                        for scene in &mut built.scenes {
                            let next = self.show.id();
                            ids.insert(scene.id, next);
                            scene.id = next;
                        }
                        for cue in &mut built.cues {
                            cue.scene = ids[&cue.scene];
                        }
                        count = built.cues.len();
                        self.show.tracks = built.tracks;
                        self.show.pages = built.pages;
                        self.show.scenes.extend(built.scenes);
                        let slot = &mut self.show.media_slots[index];
                        slot.cues = built.cues;
                        slot.vibe_brief = config.brief;
                        slot.motion_genre = config.motion_genre;
                        slot.parallel_beams = config.parallel_beams;
                        slot.beam_combo = config.beam_combo;
                        slot.hit_rate = config.hit_rate;
                        slot.prism_rays = config.prism_rays;
                        slot.palette_override = config.palette_override;
                        slot.fan_width = config.fan_width;
                        slot.prism_mode = config.prism_mode;
                        slot.use_floor_halo = config.use_floor_halo;
                        slot.allow_gobo = config.allow_gobo;
                        slot.allow_strobe = config.allow_strobe;
                        slot.allow_blinder = config.allow_blinder;
                        slot.blackout_before_drop = config.blackout_before_drop;
                        slot.auto_haze = config.auto_haze;
                        slot.led_color_weight = config.led_color_weight;
                        slot.seed = config.seed;
                    }
                }
                Err(e) => error = Some(e),
                Ok(None) => {}
            }
        }
        if select {
            self.select_media_slot(id);
        }
        if let Some(e) = error {
            return Err(e);
        }
        Ok(if !select {
            format!("Song added · {count} new cues. Live playback unchanged.")
        } else if count > 0 {
            format!("Ready · {count} cues. Press Play to run the show.")
        } else {
            "Song loaded. Existing cues preserved.".into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::Scratch;
    fn song(path: &Path, fade: bool) {
        let rate = 11025u32;
        let size = 32 * rate * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(size.to_le_bytes());
        for i in 0..32 * rate {
            let t = i as f32 / rate as f32;
            let mut amp = if t >= 30. {
                0.
            } else if t % 0.5 < 0.06 {
                0.9
            } else {
                0.32
            };
            if fade {
                amp *= ((30. - t) / 2.).clamp(0., 1.);
            }
            let v = (28000. * amp * (t * std::f32::consts::TAU * 110.).sin()) as i16;
            wav.extend(v.to_le_bytes());
        }
        std::fs::write(path, wav).unwrap();
    }
    fn import(d: &mut Desk, path: PathBuf) {
        d.do_file(FileAction::Music, path).unwrap();
        let ctx = Context::default();
        let start = std::time::Instant::now();
        while d.track_job.is_some() {
            d.poll_import(&ctx);
            assert!(start.elapsed().as_secs() < 30, "analysis timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!d.msg_error, "{}", d.msg);
    }

    #[test]
    fn real_audio_import_programs_new_songs_and_keeps_live_and_old_edits() {
        let dir = Scratch::new("auto-program-audio");
        let hard = dir.0.join("hit.wav");
        let soft = dir.0.join("tail.wav");
        song(&hard, false);
        song(&soft, true);
        let mut d = Desk::new(Show::demo());
        d.ai_cfg.allow_strobe = false;
        d.ai_cfg.motion_genre = crate::auto_director::MotionGenre::Techno;
        d.ai_cfg.parallel_beams = true;
        d.ai_cfg.beam_combo = crate::auto_director::BeamCombo::Chase;
        d.ai_cfg.hit_rate = crate::auto_director::HitRate::Slow;
        d.ai_cfg.prism_rays = 12;
        import(&mut d, hard.clone());
        assert!(d.show.cues.iter().any(|c| c.name.contains("Fold")));
        let slot = d.show.active_media_slot.unwrap();
        let end = d.show.music.as_ref().unwrap().ending.unwrap();
        assert!((end.at - 30.).abs() < 0.03 && end.fade_s == 0., "{end:?}");
        assert!(!d.tc_run && !d.output.enabled());
        assert!(d.show.cues.iter().any(|c| c.name.contains("Last hit")));
        assert!(d
            .show
            .cues
            .iter()
            .all(|c| c.timed && c.is_generated() && !matches!(c.action, CueAction::Strobe { .. })));
        assert!(d.show.cues.iter().filter(|c| c.at == 0.).count() >= 2);
        let manual = d.show.fixtures[0].id;
        d.show.programmer.insert(manual, Program { dim: 0.37, ..Default::default() });
        d.restore_timecode(29.9);
        assert!(d.source().iter().any(|(&id, p)| id != manual && p.dim > 0.));
        let flash = d.show.scenes.iter().find(|s| s.flash).unwrap().id;
        d.flash(flash, true);
        d.advance_timecode(end.at, &mut 0., &mut vec![]);
        d.flash(flash, false);
        assert!(d.source().iter().all(|(&id, p)| id == manual || p.dim == 0.));
        assert_eq!(d.source()[&manual].dim, 0.37);
        d.reset_timecode();
        d.show.cues[0].name = "Manual edit".into();
        d.show.cues[0].generated = Some(false);
        let saved = dir.0.join("edited.lumora");
        d.save_active_media_slot();
        files::save(&saved, &d.show).unwrap();
        let mut d = Desk::open_document(&saved).unwrap();
        assert!(!d.ai_cfg.allow_strobe);
        assert_eq!(d.ai_cfg.motion_genre, crate::auto_director::MotionGenre::Techno);
        assert!(d.ai_cfg.parallel_beams);
        assert_eq!(d.ai_cfg.beam_combo, crate::auto_director::BeamCombo::Chase);
        assert_eq!(d.ai_cfg.hit_rate, crate::auto_director::HitRate::Slow);
        assert_eq!(d.ai_cfg.prism_rays, 12);
        let cues = d.show.cues.clone();
        import(&mut d, hard);
        assert_eq!(d.show.cues, cues);
        d.restore_timecode(1.);
        d.tc_run = true;
        let live = d.source();
        import(&mut d, soft);
        assert!(d.tc_run);
        assert_eq!(d.show.active_media_slot, Some(slot));
        assert_eq!(d.show.cues, cues);
        assert_eq!(live, d.source());
        let other = d.show.media_slots.iter().find(|s| s.id != slot).unwrap();
        assert!(other.cues.iter().any(|c| c.name.contains("Fade out")));
        assert!(other.cues.iter().all(|c| c.at < 30.05));
        assert!(files::validate(&d.show).is_ok(), "{:?}", files::validate(&d.show));
    }

    #[test]
    fn first_attachment_keeps_manual_cues_and_an_import_cannot_replace_a_switched_song() {
        let dir = Scratch::new("manual-audio");
        let path = dir.0.join("manual.wav");
        song(&path, false);
        let mut d = Desk::new(Show::demo());
        d.show.cues[0].name = "Opening cue".into();
        let before = d.show.cues.clone();
        import(&mut d, path);
        assert_eq!(d.show.cues, before);
        let id = d.show.active_media_slot.unwrap();
        let other = d.add_or_select_media_slot(Track {
            path: "next.wav".into(),
            bpm: 120.,
            duration: 30.,
            ..Default::default()
        });
        let (tx, rx) = mpsc::channel();
        d.track_job = Some(Import { origin: Some(other), config: d.ai_cfg.clone(), rx });
        d.select_media_slot(id);
        tx.send(Ok((
            Track { path: "third.wav".into(), bpm: 120., duration: 32., ..Default::default() },
            Ok(None),
        )))
        .unwrap();
        d.poll_import(&Context::default());
        assert_eq!(d.show.active_media_slot, Some(id));
        assert_eq!(d.show.cues, before);
        assert_eq!(d.show.media_slots.len(), 3);
    }
}
