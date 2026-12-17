//! A rebuild never changes the show on air or the destination of its next Save.
use super::*;
use crate::{
    auto_director::{self, AutoProgramOptions, ShowDirective},
    auto_show::AiShowConfig,
    music::Track,
};

pub(crate) struct Version {
    pub show: Show,
    pub path: PathBuf,
    config: AiShowConfig,
}

pub(super) fn generate(
    show: &mut Show,
    cfg: &mut AiShowConfig,
    options: &AutoProgramOptions,
) -> Result<usize, String> {
    let track = show.music.clone().ok_or("Load a song first.")?;
    let mut directive = ShowDirective::from_brief(&cfg.brief);
    directive.allow_strobe &= cfg.allow_strobe;
    directive.allow_blinder &= cfg.allow_blinder;
    directive.blackout_before_drop &= cfg.blackout_before_drop;
    directive.auto_haze = cfg.auto_haze;
    directive.led_color_weight = cfg.led_color_weight;
    let report = auto_director::orchestrate_auto_show(show, &track, &directive, cfg, options);
    if report.cues_created == 0 {
        return Err(report.summary);
    }
    Ok(report.cues_created)
}

// Work in source order within each lane. Guard the whole operation before changing a cue.
fn assign_lanes(
    cues: &mut [Cue],
    track: &Track,
    fps: u32,
    sections: bool,
    every: usize,
    keep: bool,
) -> Result<(), String> {
    if !(track.duration > 0. && track.duration.is_finite() && track.bpm > 0. && track.bpm.is_finite()) {
        return Err("No usable audio timing grid.".into());
    }
    let fps = fps.max(1) as f32;
    let mut lanes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, c) in cues.iter().enumerate() {
        lanes.entry(c.track).or_default().push(i);
    }
    let mut edits = vec![];
    for (lane, indices) in lanes {
        let times: Vec<_> = indices.iter().map(|&i| (keep && cues[i].timed).then_some(cues[i].at)).collect();
        if times.iter().all(Option::is_some) {
            continue;
        }
        let proposed = track.assign(&times, sections, every, keep);
        let mut cursor = 0;
        while cursor < times.len() {
            if times[cursor].is_some() {
                cursor += 1;
                continue;
            }
            let first = cursor;
            while cursor < times.len() && times[cursor].is_none() {
                cursor += 1;
            }
            let lo = if first == 0 { None } else { times[first - 1] };
            let hi = times.get(cursor).copied().flatten().unwrap_or(track.duration).min(track.duration);
            let mut min = lo.map_or(0., |t| (t * fps).round() + 1.);
            let max = (hi * fps).round() - 1.;
            if max - min + 1. < (cursor - first) as f32 {
                return Err(format!(
                    "Track {} · {}: no free frames between {:.3} and {:.3} s.",
                    lane + 1,
                    cues[indices[first]].name,
                    lo.unwrap_or(0.),
                    hi
                ));
            }
            for j in first..cursor {
                let last = max - (cursor - 1 - j) as f32;
                let ideal = proposed[j].map_or((min + last) * 0.5, |s| s * fps).round().clamp(min, last);
                let valid = |&&s: &&f32| s.is_finite() && (min..=last).contains(&(s * fps).round());
                let strong = track
                    .drops
                    .iter()
                    .chain(track.labeled_sections.iter().map(|s| &s.start_s))
                    .chain(track.sections.iter())
                    .filter(valid)
                    .min_by(|a, b| (**a * fps - ideal).abs().total_cmp(&(**b * fps - ideal).abs()));
                let beat = track
                    .beats
                    .iter()
                    .filter(valid)
                    .min_by(|a, b| (**a * fps - ideal).abs().total_cmp(&(**b * fps - ideal).abs()));
                let choice = if sections && (lo.is_some() || j > first) { strong.or(beat) } else { beat };
                let frame = choice.map_or(ideal, |&time| (time * fps).round());
                min = frame + 1.;
                edits.push((indices[j], frame / fps));
            }
        }
    }
    for (i, t) in edits {
        cues[i].timed = true;
        cues[i].at = t;
    }
    Ok(())
}

fn isolate_shared_scenes(show: &mut Show) {
    let shared: BTreeSet<u32> = show
        .media_slots
        .iter()
        .filter(|s| Some(s.id) != show.active_media_slot)
        .flat_map(|s| s.cues.iter().filter(|c| c.action == CueAction::Look).map(|c| c.scene))
        .collect();
    let used: BTreeSet<u32> = show.cues.iter().map(|c| c.scene).filter(|id| shared.contains(id)).collect();
    for id in used {
        let Some(mut copy) = show.scene(id).cloned() else { continue };
        copy.id = show.id();
        for c in show.cues.iter_mut().filter(|c| c.scene == id) {
            c.scene = copy.id;
        }
        show.scenes.push(copy);
    }
}

impl Desk {
    pub(super) fn options(&self, lane: Option<usize>) -> AutoProgramOptions {
        AutoProgramOptions {
            replace_auto_cues: lane.is_none(),
            regenerate_lane: lane,
            active_layout: self.active_layout,
            sync_led_video: true,
            auto_haze: self.ai_cfg.auto_haze,
            locked: self.tc.locked.clone(),
        }
    }

    pub(crate) fn generate_first_show(&mut self) -> Result<usize, String> {
        if !self.show.cues.is_empty() {
            return Ok(0);
        }
        let opts = self.options(None);
        let n = generate(&mut self.show, &mut self.ai_cfg, &opts)?;
        self.save_active_media_slot();
        self.dirty = true;
        Ok(n)
    }

    fn version_base(&self) -> Result<PathBuf, String> {
        if let Some(path) = self.path.as_ref() {
            return Ok(path.clone());
        }
        let dir = files::app_support_dir().join("Versions");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stem = self
            .show
            .music
            .as_ref()
            .and_then(|m| Path::new(&m.path).file_stem())
            .and_then(|n| n.to_str())
            .unwrap_or("Show");
        Ok(dir.join(format!("{}.lumora", files::public_label(stem))))
    }

    fn snapshot(&self) -> (Show, AiShowConfig) {
        let mut show = self.show.clone();
        show.stage.work_light = self.work_light;
        show.stage.bloom = self.bloom_strength;
        show.stage.floor_gloss = self.floor_gloss;
        show.stage.lens_flare = self.lens_flare;
        Self::sync_slot(&mut show, &self.ai_cfg);
        (show, self.ai_cfg.clone())
    }

    pub(crate) fn new_version(&mut self, lane: Option<usize>, timing_only: bool) {
        self.new_version_with_seed(lane, timing_only, false);
    }

    pub(crate) fn new_version_with_seed(
        &mut self,
        lane: Option<usize>,
        timing_only: bool,
        force_new_variation: bool,
    ) {
        if self.version_job.is_some() {
            self.notify("A version is already being prepared.", true);
            return;
        }
        let base = match self.version_base() {
            Ok(path) => path,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        let (mut show, mut config) = self.snapshot();
        if !timing_only && (force_new_variation || lane.is_some() || !self.ai_config_dirty()) {
            let base_seed = self
                .alternate
                .as_ref()
                .map_or(self.ai_cfg.seed, |v| v.config.seed)
                .max(self.ai_cfg.seed);
            config.seed = base_seed.wrapping_add(1).max(1);
        }
        let opts = self.options(lane);
        let (sections, every, keep) =
            (!timing_only || self.music_sections, self.every_bars, !timing_only || self.only_empty);
        let make = move || -> Result<Version, String> {
            let track = show.music.as_ref().ok_or("Load a song first.")?;
            // A one-lane rebuild never assigns times or new scene IDs to manual cues on other lanes.
            if lane.is_none() {
                assign_lanes(&mut show.cues, track, show.fps, sections, every, keep)?;
                isolate_shared_scenes(&mut show);
            }
            if !timing_only {
                generate(&mut show, &mut config, &opts)?;
            }
            Self::sync_slot(&mut show, &config);
            auto_director::gc_orphaned_auto_scenes(&mut show);
            let (path, show) = files::save_version(&base, &show)?;
            Ok(Version { show, path, config })
        };
        if self.output.enabled() || self.tc_run || self.external.follow {
            let (tx, rx) = std::sync::mpsc::channel();
            self.version_job = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(make());
            });
        } else {
            self.finish_version(make());
        }
    }

    pub(super) fn poll_versions(&mut self, ctx: &Context) {
        let Some(rx) = &self.version_job else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => self.finish_version(result),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.finish_version(Err("Version generation stopped.".into()))
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50))
            }
        }
    }
    fn finish_version(&mut self, result: Result<Version, String>) {
        self.version_job = None;
        match result {
            Ok(v) => {
                self.notify(format!("{} cues saved to {}", v.show.cues.len(), v.path.display()), false);
                self.alternate = Some(v);
            }
            Err(e) => self.notify(e, true),
        }
    }

    pub(crate) fn use_alternate(&mut self) -> Result<(), String> {
        if self.tc_run || self.external.follow || self.output.enabled() || self.version_job.is_some() {
            return Err("Pause and stop DMX output before changing show versions.".into());
        }
        let Some(next) = self.alternate.as_ref() else { return Err("No alternate version.".into()) };
        let (new_show, _) = files::open(&next.path)?;
        let (previous, config) = self.snapshot();
        // Preserve unsaved operator edits before the old workspace is replaced.
        let old_path = if self.dirty || self.path.is_none() {
            files::save_version(&self.version_base()?, &previous)?.0
        } else {
            self.path.clone().unwrap()
        };
        let next = self.alternate.take().unwrap();
        let camera = self.camera;
        let at = self.cursor();
        self.reset(new_show, Some(next.path));
        self.camera = camera;
        self.ai_cfg = next.config;
        self.alternate = Some(Version { show: previous, path: old_path, config });
        self.preview_seek(at, true);
        Ok(())
    }

    pub(crate) fn version_controls(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        if self.version_job.is_some() {
            ui.spinner();
            ui.label(tr("Preparing a separate version…"));
        }
        if self.alternate.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let other = self.alternate.as_ref().unwrap();
            let name = other.path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(format!("B · {name} · {} cues", other.show.cues.len()))
                .on_hover_text(other.path.display().to_string());
            let mut compare = None;
            for (b, label) in [(false, "Preview A"), (true, "Preview B")] {
                if ui.add_enabled(self.gpu.is_some(), Button::new(tr(label))).clicked() {
                    compare = Some(b);
                }
            }
            if let Some(b) = compare {
                let show = if b { other.show.clone() } else { self.show.clone() };
                let camera=if show.music.is_some(){Camera::audience(&show.stage)}else{self.camera};
                match crate::rehearsal::Preview::start_at(
                    show,
                    camera,
                    ui.ctx().clone(),
                    self.cursor() as f64,
                ) {
                    Ok(preview) => self.rehearsal = Some(preview),
                    Err(e) => self.notify(e.to_string(), true),
                }
            }
            if ui
                .add_enabled(
                    !self.tc_run
                        && !self.external.follow
                        && !self.output.enabled()
                        && self.version_job.is_none(),
                    Button::new(tr("Use B")),
                )
                .on_disabled_hover_text(tr("Stop playback and outputs before switching versions."))
                .clicked()
            {
                if let Err(e) = self.use_alternate() {
                    self.notify(e, true);
                }
            }
            if ui.small_button("×").on_hover_text("Close comparison and keep both files").clicked() {
                self.alternate = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::Scratch;
    fn song(path: &str) -> Track {
        Track {
            path: path.into(),
            duration: 40.,
            bpm: 120.,
            first: 0.,
            beats: (0..80).map(|n| n as f32 / 2.).collect(),
            sections: vec![8., 16., 24.],
            ..Default::default()
        }
    }
    #[test]
    fn assign_uses_own_lane_and_never_moves_an_anchor() {
        let mut cues = vec![
            Cue { track: 0, at: 0., timed: true, ..Default::default() },
            Cue { track: 1, at: 20., timed: true, ..Default::default() },
            Cue { track: 0, name: "Solo".into(), ..Default::default() },
            Cue { track: 0, at: 12., timed: true, ..Default::default() },
            Cue { track: 1, name: "Side".into(), ..Default::default() },
        ];
        assign_lanes(&mut cues, &song("test"), 25, true, 1, true).unwrap();
        assert_eq!(cues.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0., 20., 8., 12., 24.]);
        assert!(cues.iter().all(|c| c.timed));
        let mut bad = vec![
            Cue { timed: true, at: 4., ..Default::default() },
            Cue { name: "Trouble".into(), ..Default::default() },
            Cue { timed: true, at: 4.02, ..Default::default() },
        ];
        let before = bad.clone();
        assert!(assign_lanes(&mut bad, &song("test"), 25, true, 1, true).unwrap_err().contains("Trouble"));
        assert_eq!(bad, before);
    }

    #[test]
    fn version_keeps_original_and_other_song_and_unsaved_edits() {
        let dir = Scratch::new("versions");
        let path = dir.0.join("show.lumora");
        let mut d = Desk::default();
        let first = d.add_or_select_media_slot(song("one"));
        let shared = d.show.cues[0].scene;
        let mut common = d.show.cues[0].clone();
        common.timed = false;
        let second = d.add_or_select_media_slot(song("two"));
        d.show.cues.push(common);
        d.toggle_favorite(FavoriteKind::Cue, 0, "Solo".into());
        d.save_active_media_slot();
        d.path = Some(path.clone());
        d.save_current();
        let bytes = std::fs::read(&path).unwrap();
        d.ai_cfg.motion_genre = crate::auto_director::MotionGenre::Techno;
        d.ai_cfg.parallel_beams = true;
        d.show.cues[0].name = "Unwritten edit".into();
        d.dirty = true;
        let before = d.show.clone();
        d.new_version(None, false);
        let candidate = d.alternate.as_ref().unwrap_or_else(|| panic!("{}", d.msg));
        assert_eq!(d.show, before);
        assert_eq!(d.path.as_ref(), Some(&path));
        assert!(d.dirty);
        let v = candidate.path.clone();
        let vbytes = std::fs::read(&v).unwrap();
        let mut b = Desk::open_document(&v).unwrap();
        assert_eq!(b.show.active_media_slot, Some(second));
        assert_eq!(b.ai_cfg.motion_genre, crate::auto_director::MotionGenre::Techno);
        assert!(b.ai_cfg.parallel_beams);
        assert!(b.show.cues[0].timed);
        assert_eq!(b.show.cues[0].name, "Unwritten edit");
        let private = b.show.cues[0].scene;
        assert_ne!(private, shared);
        b.show.scenes.iter_mut().find(|s| s.id == private).unwrap().color = [1, 2, 3];
        b.show.cues.swap(0, 1);
        assert_eq!(b.show.favorites[0].cue_index(&b.show.cues), Some(1));
        b.select_media_slot(first);
        assert_eq!(b.ai_cfg.motion_genre, crate::auto_director::MotionGenre::Auto);
        assert!(!b.ai_cfg.parallel_beams);
        assert_eq!(b.show.favorites[0].cue_index(&b.show.cues), None);
        assert_eq!(b.show.cues[0].scene, shared);
        assert_ne!(b.show.scene(shared).unwrap().color, [1, 2, 3]);
        b.select_media_slot(second);
        assert_eq!(b.ai_cfg.motion_genre, crate::auto_director::MotionGenre::Techno);
        assert!(b.ai_cfg.parallel_beams);
        assert_eq!(b.show.favorites[0].cue_index(&b.show.cues), Some(1));
        d.new_version(None, false);
        assert_ne!(d.alternate.as_ref().unwrap().path, v);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read(&v).unwrap(), vbytes);
        d.use_alternate().unwrap();
        assert_ne!(d.path.as_ref(), Some(&path));
        assert!(d.pyro_locked);
        assert!(d.show.cues[0].timed);
        d.use_alternate().unwrap();
        assert!(!d.show.cues[0].timed);
        assert_eq!(d.show.cues[0].name, "Unwritten edit");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn write_error_does_not_replace_an_older_version_or_clear_live_state() {
        let dir = Scratch::new("version-fail");
        let mut d = Desk::default();
        d.add_or_select_media_slot(song("one"));
        d.path = Some(dir.0.join("missing").join("A.lumora"));
        d.dirty = true;
        d.fire_cue(2);
        let a = d.show.clone();
        d.new_version(None, false);
        assert!(d.msg_error && d.dirty && d.alternate.is_none());
        assert_eq!(d.show, a);
        assert_eq!(d.cue, Some(2));
    }
}
