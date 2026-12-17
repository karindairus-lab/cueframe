//! Song structure and programmed cues share a time scale and the transport's seek policy.
use super::*;
use crate::auto_director::{BeamCombo, FanWidth, HitRate, PaletteFamily, PrismMode, ShowDirective};
use crate::music::SectionKind;

pub(super) fn section_color(kind: SectionKind) -> Color32 {
    use SectionKind::*;
    match kind {
        Intro | Outro => MUTED,
        Verse | Bridge => INFO,
        Build => WARN,
        Drop => ALERT,
        Chorus => ACCENT,
        Breakdown => OK,
    }
}

pub(super) fn waveform(p: &Painter, rect: Rect, values: &[f32], ink: Color32) {
    if values.is_empty() {
        return;
    }
    let count = (rect.width() as usize).clamp(1, values.len());
    let width = rect.width() / count as f32;
    for i in 0..count {
        let part = &values[i * values.len() / count..(i + 1) * values.len() / count];
        let height = part.iter().copied().fold(0., f32::max).clamp(0., 1.) * rect.height() * 0.5;
        let x = rect.left() + (i as f32 + 0.5) * width;
        p.vline(x, rect.center().y - height..=rect.center().y + height, Stroke::new(width.max(1.), ink));
    }
}

fn clock(at: f32) -> String {
    let s = at.round() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

impl Desk {
    pub(super) fn palette_menu(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        let cur = self.ai_cfg.palette_override;
        ui.menu_button(format!("{} · {} ▾", tr("Palette"), tr(cur.label())), |ui| {
            for fam in PaletteFamily::ALL {
                let selected = self.ai_cfg.palette_override == fam;
                ui.horizontal(|ui| {
                    for rgb in fam.swatches() {
                        let (sw, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                        let p = ui.painter_at(sw);
                        p.rect_filled(sw, 2.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                        p.rect_stroke(sw, 2.0, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                    }
                    if ui.selectable_label(selected, tr(fam.label())).clicked() {
                        self.ai_cfg.palette_override = fam;
                        self.dirty = true;
                        ui.close_menu();
                    }
                });
            }
        });
    }

    pub(super) fn fan_width_controls(&mut self, ui: &mut Ui, compact: bool) {
        let tr = |key| crate::i18n::tr(self.lang, key);
        if compact {
            ui.menu_button(
                format!("{} · {} ▾", tr("Fan width"), tr(self.ai_cfg.fan_width.label())),
                |ui| {
                    for w in FanWidth::ALL {
                        if ui.selectable_value(&mut self.ai_cfg.fan_width, w, tr(w.label())).clicked() {
                            self.dirty = true;
                            ui.close_menu();
                        }
                    }
                },
            );
            return;
        }
        cap(ui, tr("Fan width"));
        for w in FanWidth::ALL {
            let selected = self.ai_cfg.fan_width == w;
            if crate::ui_kit::chip(ui, tr(w.label()), selected, None).clicked() && !selected {
                self.ai_cfg.fan_width = w;
                self.dirty = true;
            }
        }
    }

    pub(super) fn prism_mode_controls(&mut self, ui: &mut Ui, compact: bool) {
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        let effective_mode = if self.ai_cfg.beam_combo == BeamCombo::Prism {
            PrismMode::Always
        } else {
            self.ai_cfg.prism_mode
        };
        let set_mode = |desk: &mut Self, m: PrismMode| {
            desk.ai_cfg.prism_mode = m;
            match m {
                PrismMode::Always => {
                    desk.ai_cfg.beam_combo = BeamCombo::Prism;
                    desk.ai_cfg.parallel_beams = false;
                }
                PrismMode::Off | PrismMode::Accent => {
                    if desk.ai_cfg.beam_combo == BeamCombo::Prism {
                        desk.ai_cfg.beam_combo = BeamCombo::Mix;
                    }
                }
            }
            desk.dirty = true;
        };
        if compact {
            ui.menu_button(
                format!("{} · {} ▾", tr("Prism"), tr(effective_mode.label())),
                |ui| {
                    for m in PrismMode::ALL {
                        if ui.selectable_label(effective_mode == m, tr(m.label())).clicked() {
                            set_mode(self, m);
                            ui.close_menu();
                        }
                    }
                    if effective_mode != PrismMode::Off {
                        ui.separator();
                        ui.horizontal(|ui| {
                            cap(ui, tr("3D beams"));
                            if ui
                                .add(DragValue::new(&mut self.ai_cfg.prism_rays).range(2..=16).speed(0.1))
                                .on_hover_text(tr(
                                    "Beams per head in 3D. The physical prism determines the real count.",
                                ))
                                .changed()
                            {
                                self.dirty = true;
                            }
                        });
                    }
                },
            );
            return;
        }
        cap(ui, tr("Prism"));
        for m in PrismMode::ALL {
            let selected = effective_mode == m;
            if crate::ui_kit::chip(ui, tr(m.label()), selected, None).clicked() && !selected {
                set_mode(self, m);
            }
        }
        if effective_mode != PrismMode::Off {
            cap(ui, tr("3D beams"));
            if ui
                .add(DragValue::new(&mut self.ai_cfg.prism_rays).range(2..=16).speed(0.1))
                .on_hover_text(tr("Beams per head in 3D. The physical prism determines the real count."))
                .changed()
            {
                self.dirty = true;
            }
        }
    }

    pub(super) fn hit_controls(&mut self, ui: &mut Ui) {
        let tr = |key| crate::i18n::tr(self.lang, key);
        let prism = self.ai_cfg.beam_combo == BeamCombo::Prism;
        let mix = self.ai_cfg.beam_combo == BeamCombo::Mix;
        cap(ui, tr(if prism { "Prism rotation" } else { "Hit rate" }));
        for (rate, label) in HitRate::CHOICES {
            let selected = self.ai_cfg.hit_rate == rate;
            if crate::ui_kit::chip(ui, tr(label), selected, None)
                .on_hover_text(tr(if mix {
                    "Single beams lead. Prism accents follow strong rises. Speed controls chase and rotation. Create B to apply."
                } else if prism {
                    "Auto follows the song. Fast, Medium, Slow = 4, 8, 16 beats per turn. Create B to apply."
                } else { "Chase cycle in beats. Create B to apply." }))
                .clicked()
                && !selected
            {
                self.ai_cfg.hit_rate = rate;
                self.dirty = true;
            }
        }
    }

    pub(super) fn combo_menu(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        ui.menu_button(format!("Combo · {} ▾", tr(self.ai_cfg.beam_combo.label())), |ui| {
            for combo in BeamCombo::ALL {
                if ui.selectable_value(&mut self.ai_cfg.beam_combo, combo, tr(combo.label())).clicked() {
                    if !matches!(combo, BeamCombo::Off | BeamCombo::Chase) {
                        self.ai_cfg.parallel_beams = false;
                    }
                    if combo == BeamCombo::Prism {
                        self.ai_cfg.prism_mode = PrismMode::Always;
                    } else if self.ai_cfg.prism_mode == PrismMode::Always {
                        self.ai_cfg.prism_mode = PrismMode::Accent;
                    }
                    self.dirty = true;
                    ui.close_menu();
                }
            }
            if self.tc.map_zoom == 0 && self.ai_cfg.beam_combo != BeamCombo::Off {
                ui.separator();
                self.hit_controls(ui);
            }
        })
        .response
        .on_hover_text(tr("Choose movement before import, or create B to try it with this song."));
    }

    pub(super) fn music_map(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        let height = ui.available_height();
        let narrow = ui.available_width() < 780.;
        let mut seek = None;
        let mut brief = ShowDirective::from_brief(&self.ai_cfg.brief);
        brief.motion_genre = self.ai_cfg.motion_genre.resolve(&brief, self.show.music.as_ref());
        let cfg_dirty = self.ai_config_dirty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            if brief.uses_formation() {
                self.combo_menu(ui);
                if self.ai_cfg.beam_combo != BeamCombo::Off {
                    ui.add_space(4.);
                    self.hit_controls(ui);
                }
                ui.add_space(4.);
                let create_btn = if cfg_dirty {
                    accent_button(tr("Create B"))
                } else {
                    Button::new(tr("Create B"))
                };
                if ui
                    .add(create_btn)
                    .on_hover_text(tr("Choose movement before import, or create B to try it with this song."))
                    .clicked()
                {
                    self.new_version(None, false);
                }
                if ui
                    .button(tr("New variation"))
                    .on_hover_text(format!(
                        "{} #{} — {}",
                        tr("Variation"),
                        self.ai_cfg.seed,
                        tr("Generate a fresh choreography & palette variation"),
                    ))
                    .clicked()
                {
                    self.new_version_with_seed(None, false, true);
                }
                ui.separator();
                self.palette_menu(ui);
                self.fan_width_controls(ui, true);
                self.prism_mode_controls(ui, true);
                ui.separator();
            }
            if ui.available_rect_before_wrap().width() < 175. {
                ui.end_row();
            }
            let zoom = &mut self.tc.map_zoom;
            if ui.add_enabled(*zoom > 1, Button::new("−")).on_hover_text(tr("Zoom out")).clicked() {
                *zoom /= 2;
            }
            small(ui, format!("{}×", *zoom));
            if ui.add_enabled(*zoom < 16, Button::new("+")).on_hover_text(tr("Zoom in")).clicked() {
                *zoom *= 2;
            }
            if ui.button(tr("Full song")).clicked() {
                *zoom = 1;
            }
            if let Some(drops) = self.show.music.as_ref().map(|m| &m.drops).filter(|d| !d.is_empty()) {
                let cur = self.cursor();
                let prev_drop = drops.iter().rev().copied().find(|&t| t < cur - 0.15);
                let next_drop = drops.iter().copied().find(|&t| t > cur + 0.15);
                if ui
                    .add_enabled(prev_drop.is_some(), Button::new(if narrow { "⏮ D" } else { "⏮ Drop" }))
                    .on_hover_text(tr("Prev drop"))
                    .clicked()
                {
                    seek = prev_drop;
                }
                if ui
                    .add_enabled(next_drop.is_some(), Button::new(if narrow { "D ⏭" } else { "Drop ⏭" }))
                    .on_hover_text(tr("Next drop"))
                    .clicked()
                {
                    seek = next_drop;
                }
            }
            if cfg_dirty {
                badge(ui, WARN, tr("Settings changed · Create B to apply"));
            }
        });
        self.version_controls(ui);
        let wide = ui.available_width() >= 775.;
        let split = wide && self.tc.monitor;
        ScrollArea::vertical().id_salt("song-map").show(ui, |ui| {
            if self.tc.monitor {
                let stage_height = (height * 0.48)
                    .clamp(170., 430.)
                    .min(ui.available_width() * 0.34)
                    .min(if split { (ui.available_width() - 421.) * 9. / 16. } else { 430. });
                ui.horizontal(|ui| {
                    ui.allocate_ui(
                        vec2((stage_height * 16. / 9.).min(ui.available_width()), stage_height),
                        |ui| self.song_stage(ui),
                    );
                    if split {
                        ui.vertical(|ui| {
                            self.music_counts(ui, false);
                            ScrollArea::vertical()
                                .id_salt("playing-sections")
                                .max_height((stage_height - 70.).max(80.))
                                .show(ui, |ui| self.section_list(ui, &mut seek));
                        });
                    } else {
                        ui.vertical(|ui| self.music_counts(ui, true));
                    }
                });
            } else {
                self.music_counts(ui, false);
            }
            self.song_chart(ui, &mut seek);
            if !split {
                self.section_list(ui, &mut seek);
            }
        });
        if let Some(at) = seek {
            self.preview_seek(at, true);
        }
    }

    fn music_counts(&self, ui: &mut Ui, stacked: bool) {
        let Some(t) = &self.show.music else { return };
        let breaks = t.labeled_sections.iter().filter(|s| s.kind == SectionKind::Breakdown).count();
        let metrics = [
            ("Beats", t.beats.len(), INFO),
            ("Sections", t.labeled_sections.len(), INK),
            ("Hits", t.hits.len(), ACCENT_HI),
            ("Drops", t.drops.len(), ALERT),
            ("Breaks", breaks, OK),
        ];
        if stacked {
            for (name, value, c) in metrics {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [92., 20.],
                        Label::new(RichText::new(crate::i18n::tr(self.lang, name)).color(MUTED).size(12.)),
                    );
                    ui.label(RichText::new(value.to_string()).color(c).strong());
                });
            }
            return;
        }
        ui.columns(metrics.len(), |cols| {
            for (ui, (name, value, c)) in cols.iter_mut().zip(metrics) {
                Frame::new().fill(CARD).corner_radius(RADIUS).inner_margin(Margin::symmetric(8, 5)).show(
                    ui,
                    |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(
                            Label::new(
                                RichText::new(crate::i18n::tr(self.lang, name)).color(MUTED).size(11.),
                            )
                            .truncate(),
                        );
                        let val = ui.label(RichText::new(value.to_string()).color(c).size(18.).strong());
                        if name == "Hits" {
                            val.on_hover_text(crate::i18n::tr(
                                self.lang,
                                "Audio hits detected in the recording",
                            ));
                        }
                    },
                );
            }
        });
    }

    fn section_list(&self, ui: &mut Ui, seek: &mut Option<f32>) {
        let Some(t) = &self.show.music else { return };
        let at = self.cursor();
        let stamp = |at: f32| {
            let cs = (at * 100.).round() as u32;
            format!("{:02}:{:02}.{:02}", cs / 6000, (cs / 100) % 60, cs % 100)
        };
        for s in &t.labeled_sections {
            let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 23.), Sense::click());
            let p = ui.painter_at(r);
            let active = at >= s.start_s && at < s.end_s;
            let tint = section_color(s.kind);
            p.rect_filled(
                r,
                4,
                if res.hovered() {
                    HOVER
                } else if active {
                    LIFT
                } else {
                    PANEL
                },
            );
            p.rect_filled(Rect::from_min_size(r.min, vec2(4., r.height())), 2, tint);
            let y = r.center().y;
            p.text(
                pos2(r.left() + 12., y),
                Align2::LEFT_CENTER,
                s.kind.label(),
                FontId::proportional(12.),
                tint,
            );
            p.text(
                pos2(r.left() + 100., y),
                Align2::LEFT_CENTER,
                format!("{}  →  {}", stamp(s.start_s), stamp(s.end_s)),
                FontId::monospace(11.),
                INK,
            );
            let energy = s.energy.clamp(0., 1.);
            let bar = Rect::from_min_max(pos2(r.left() + 262., y - 2.), pos2(r.right() - 57., y + 2.));
            if bar.width() > 0. {
                p.rect_filled(bar, 2, EDGE);
                p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * energy, 4.)), 2, tint);
            }
            p.text(
                pos2(r.right() - 9., y),
                Align2::RIGHT_CENTER,
                format!("{:.0}%", energy * 100.),
                FontId::monospace(11.),
                INK,
            );
            if res
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(self.lang, "Click to seek"))
                .clicked()
            {
                *seek = Some(s.start_s);
            }
        }
    }

    fn song_chart(&mut self, ui: &mut Ui, seek: &mut Option<f32>) {
        let Some(t) = self.show.music.clone() else { return };
        let tr = |key| crate::i18n::tr(self.lang, key);
        let dur = t.duration.clamp(0.01, 86400.);
        let span = dur / f32::from(self.tc.map_zoom.max(1));
        let at = self.cursor().clamp(0., dur);
        let start = ((at / span).floor() * span).min(dur - span);
        let end = start + span;
        let mut lanes = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for (ci, cue) in self.show.cues.iter().enumerate() {
            if cue.timed && cue.track < self.show.tracks.len() {
                lanes.entry(cue.track).or_default().push(ci);
            }
        }
        let wave_h = if self.tc.monitor { 68. } else { 136. };
        let (r, res) = ui.allocate_exact_size(
            vec2(ui.available_width(), wave_h + 120. + lanes.len() as f32 * 23.),
            Sense::click(),
        );
        let p = ui.painter_at(r);
        p.rect_filled(r, RADIUS, SUNK);
        let left = r.left() + if r.width() < 700. { 150. } else { 184. };
        let width = (r.right() - left - 8.).max(1.);
        let x = |s: f32| left + width * ((s - start) / span).clamp(0., 1.);
        let box_at = |y: f32, h: f32| Rect::from_min_size(pos2(left, y), vec2(width, h));
        let tag = |name: &str, y: f32, col: Color32, max_x: f32| {
            let rect = Rect::from_min_max(pos2(r.left() + 8., y - 9.), pos2(max_x, y + 9.));
            p.with_clip_rect(rect.intersect(p.clip_rect())).text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(11.5),
                col,
            );
        };
        let fit = |rect: Rect, name: &str, size: f32, ink| {
            if rect.width() < 18. {
                return;
            }
            let label = p.layout_no_wrap(name.to_owned(), FontId::proportional(size), ink);
            if label.size().x + 8. <= rect.width() {
                p.galley(rect.left_center() + vec2(4., -label.size().y * 0.5), label, ink);
            }
        };
        let top = r.top() + 6.;
        tag(tr("Sections"), top + 11., MUTED, left - 5.);
        for s in &t.labeled_sections {
            let w = x(s.end_s) - x(s.start_s);
            if w < 1. {
                continue;
            }
            let rect = Rect::from_min_size(pos2(x(s.start_s), top), vec2(w - 1., 22.));
            let tint = section_color(s.kind);
            p.rect_filled(rect, 2, tint.gamma_multiply(0.30));
            fit(rect, s.kind.label(), 11.5, tint);
        }
        let hits = top + 34.;
        let wave = box_at(hits + 9., wave_h);
        let energy = box_at(wave.bottom() + 7., 36.);
        let row = energy.bottom() + 24.;
        tag(tr("Hits"), hits, ACCENT_HI, left - 5.);
        tag(&format!("{:.1} BPM", t.bpm), wave.center().y, INFO, left - 5.);
        tag(tr("Energy"), energy.center().y, ACCENT, left - 5.);
        let offset = |s: f32| ((s / dur * t.waveform.len() as f32).round() as usize).min(t.waveform.len());
        let visible = &t.waveform[offset(start)..offset(end)];
        waveform(&p, wave, visible, INFO.gamma_multiply(0.82));
        if !visible.is_empty() {
            let stride = visible.len().div_ceil(width as usize).max(1);
            let radius = (0.28 * t.waveform.len() as f32 / dur) as usize;
            let points = (0..visible.len())
                .step_by(stride)
                .map(|i| {
                    let j = offset(start) + i;
                    let samples =
                        &t.waveform[j.saturating_sub(radius)..(j + radius + 1).min(t.waveform.len())];
                    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
                    pos2(
                        left + i as f32 * width / visible.len() as f32,
                        energy.bottom() - mean.clamp(0., 1.) * energy.height(),
                    )
                })
                .collect();
            p.add(Shape::line(points, Stroke::new(1.5_f32, ACCENT)));
        }
        let downbeat = t.beat_at(t.first).round().rem_euclid(4.) as usize;
        for (i, &s) in t.beats.iter().enumerate().filter(|(_, s)| **s >= start && **s < end) {
            let bar = i % 4 == downbeat;
            if bar || width * 60. / (span * t.bpm.max(1.)) > 6. {
                p.vline(
                    x(s),
                    wave.bottom() - if bar { 9. } else { 4. }..=wave.bottom(),
                    Stroke::new(1_f32, if bar { INK } else { EDGE_HI }),
                );
            }
        }
        let mut last = left - 5.;
        for &hit in t.hits.iter().filter(|&&s| s >= start && s < end) {
            let cx = x(hit);
            if cx - last > 3. {
                p.add(Shape::convex_polygon(
                    vec![
                        pos2(cx - 2.6, hits),
                        pos2(cx, hits - 3.6),
                        pos2(cx + 2.6, hits),
                        pos2(cx, hits + 3.6),
                    ],
                    ACCENT_HI,
                    Stroke::NONE,
                ));
                last = cx;
            }
        }
        let step = [1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 1800.]
            .into_iter()
            .find(|v| v * width / span >= 57.)
            .unwrap_or(3600.);
        let mut mark = (start / step).ceil() * step;
        while mark <= end && x(mark) + 31. < r.right() {
            p.text(
                pos2(x(mark), energy.bottom() + 11.),
                Align2::LEFT_CENTER,
                clock(mark),
                FontId::monospace(10.),
                MUTED,
            );
            mark += step;
        }
        let hover = res.hover_pos().filter(|pos| pos.x >= left && pos.x <= left + width);
        let mut detail = None::<String>;
        let mut toggle_mute = None;
        let mut toggle_lock = None;
        let mut regen_lane = None;
        let lane_btns_x = left - 56.;
        for (j, (lane, mut cue_ids)) in lanes.into_iter().enumerate() {
            let bar = box_at(row + j as f32 * 23., 18.);
            let muted = self.tc.muted.contains(&lane);
            let locked = self.tc.locked.contains(&lane);
            tag(&self.show.tracks[lane], bar.center().y, if muted { MUTED } else { INK }, lane_btns_x - 3.);
            // Inline M / L / ↻ buttons in the lane gutter
            let btn_specs = [
                ("M", muted, WARN, tr("Mute lane"), 0u8),
                ("L", locked, INFO, tr("Lock lane"), 1u8),
                ("↻", false, ACCENT, tr("Regen lane"), 2u8),
            ];
            for (k, (glyph, on, tint, tip, kind)) in btn_specs.into_iter().enumerate() {
                let br = Rect::from_min_size(pos2(lane_btns_x + k as f32 * 18., bar.top() + 1.), vec2(16., 16.));
                let bres = ui.interact(br, ui.id().with(("map_lane_btn", lane, kind)), Sense::click());
                let fill = if on {
                    tint.gamma_multiply(0.28)
                } else if bres.hovered() {
                    HOVER
                } else {
                    PANEL
                };
                p.rect_filled(br, 3., fill);
                p.rect_stroke(br, 3., Stroke::new(1_f32, if on { tint } else { EDGE }), StrokeKind::Inside);
                p.text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(10.),
                    if on { tint } else if kind == 2 && locked { MUTED } else { INK },
                );
                let bres = bres.on_hover_text(tip);
                if bres.clicked() {
                    match kind {
                        0 => toggle_mute = Some(lane),
                        1 => toggle_lock = Some(lane),
                        2 if !locked => regen_lane = Some(lane),
                        _ => {}
                    }
                }
            }
            p.rect_filled(bar, 2, LIFT);
            cue_ids.sort_by(|&a, &b| self.show.cues[a].at.total_cmp(&self.show.cues[b].at));
            for (i, &ci) in cue_ids.iter().enumerate() {
                let c = &self.show.cues[ci];
                let next = cue_ids.get(i + 1).map_or(dur, |&ni| self.show.cues[ni].at);
                let until =
                    if matches!(c.action, CueAction::Strobe { .. }) { c.end_time().min(next) } else { next };
                if until <= start || c.at >= end {
                    continue;
                }
                let block = Rect::from_min_max(
                    pos2(x(c.at), bar.top()),
                    pos2((x(until) - 1.).max(x(c.at) + 1.), bar.bottom()),
                );
                let active = at >= c.at && at < until;
                let tint = match c.action {
                    CueAction::Blackout { .. } => SUNK,
                    CueAction::Strobe { .. } => INK,
                    CueAction::Look => self
                        .show
                        .scene(c.scene)
                        .and_then(|s| s.looks.values().max_by(|a, b| a.dim.total_cmp(&b.dim)))
                        .map_or(EDGE, |p| if p.dim <= 0.001 { SUNK } else { color(p.rgb) }),
                };
                p.rect_filled(
                    block,
                    2,
                    tint.gamma_multiply(if muted {
                        0.16
                    } else if active {
                        0.9
                    } else {
                        0.5
                    }),
                );
                if active {
                    p.rect_stroke(block, 2, Stroke::new(1_f32, INK), StrokeKind::Inside);
                }
                let name = c.name.rsplit('·').next().unwrap_or("").trim();
                fit(block, name, 10.5, if active && tint.r().max(tint.g()) > 180 { SUNK } else { INK });
                if hover.is_some_and(|pos| block.contains(pos)) {
                    let mv = c.pos_fade.unwrap_or(c.fade);
                    detail = Some(format!("{}  (fade {:.2}s · move {:.2}s)", c.name.trim_start_matches("[AI] "), c.fade, mv));
                }
            }
        }
        for &s in t.drops.iter().filter(|&&s| s >= start && s <= end) {
            p.vline(x(s), top..=r.bottom() - 4., Stroke::new(1.3_f32, ALERT));
            p.circle_filled(pos2(x(s), top + 2.), 3.5, ALERT);
        }
        p.vline(x(at), top..=r.bottom() - 4., Stroke::new(1.5_f32, INK));
        p.circle_filled(pos2(x(at), top + 1.), 3., INK);
        if let Some(pos) = hover {
            let at = start + (pos.x - left) / width * span;
            p.vline(pos.x, top..=r.bottom() - 4., Stroke::new(1_f32, MUTED));
            if res.clicked() {
                *seek = Some(at);
            }
            res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!(
                "{}   {}",
                tc(at, self.show.fps),
                detail.as_deref().unwrap_or(tr("Click to seek"))
            ));
        }
        if let Some(lane) = toggle_mute {
            if !self.tc.muted.remove(&lane) {
                self.tc.muted.insert(lane);
            }
            if self.tc.active {
                self.sync_cues_to_playhead();
            }
        }
        if let Some(lane) = toggle_lock {
            if !self.tc.locked.remove(&lane) {
                self.tc.locked.insert(lane);
            }
        }
        if let Some(lane) = regen_lane {
            self.new_version(Some(lane), false);
        }
    }
}
