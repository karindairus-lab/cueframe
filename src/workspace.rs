use crate::{desk::*, mode::{Mode, Screen}, model::*, style::*};
use eframe::egui::*;

impl Desk {
    pub(crate) fn master_panel(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            cap(ui, "MASTER");
            ui.add_space(4.);
            let avail = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.add_sized(vec2((avail - 42.).max(64.), 24.), DragValue::new(&mut self.show.bpm).range(20.0..=400.).suffix(" BPM"));
                if ui.add_sized(vec2(38., 24.), Button::new("Tap").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Tap tempo (⌥T)").clicked() { self.tap(); }
            });
            ui.add_space(3.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let bw = ((avail - 6.) / 3.).max(28.);
                for (mult, lbl) in [(0.5_f32, "½×"), (1.0, "1×"), (2.0, "2×")] {
                    let on = (self.speed_mult - mult).abs() < 0.02;
                    if ui.add_sized(vec2(bw, 20.), Button::new(RichText::new(lbl).size(11.).color(if on { ON_ACCENT } else { MUTED })).fill(if on { ACCENT } else { SUNK }).corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("FX Speed multiplier").clicked() {
                        self.speed_mult = mult;
                    }
                }
            });
            ui.add_space(5.);
            let h = (ui.available_height() - 236.).clamp(64., 175.);
            fader_v(ui, &mut self.show.master, ACCENT, h);
            ui.add_space(2.);
            ui.label(RichText::new(format!("{:.0}%", self.show.master * 100.)).monospace().size(13.).strong());
            if self.show.groups.iter().any(|g| !g.fixtures.is_empty() && g.level < 0.01) {
                ui.add_space(3.);
                if ui.add_sized(
                    vec2(avail, 22.),
                    Button::new(RichText::new("Group 0% · Reset").size(10.5).strong().color(WARN))
                        .fill(WARN_TINT)
                        .stroke(Stroke::new(1_f32, WARN))
                        .corner_radius(CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8)),
                )
                .on_hover_text("One or more fixture group masters are at 0% — click to reset to 100%")
                .clicked()
                {
                    self.reset_zeroed_groups();
                }
            }
            ui.separator();
            self.freeze_pad = pill(ui, "Hold freeze", self.freeze.as_ref().is_some_and(|s| s.0)).on_hover_text("Hold Tab").is_pointer_button_down_on();
            self.strobe_pad = pill(ui, "Hold strobe", self.strobe).on_hover_text("Hold Shift").is_pointer_button_down_on();
            ui.add_sized(vec2(avail, 22.), DragValue::new(&mut self.strobe_rate).range(1.0..=15.).suffix(" Hz"));
            ComboBox::from_id_salt("strobe_mode")
                .width((avail - 8.).max(64.))
                .selected_text(["All", "Sweep", "Bounce", "Random"][self.strobe_mode])
                .show_ui(ui, |ui| for (i, n) in ["All", "Sweep", "Bounce", "Random"].iter().enumerate() {
                    ui.selectable_value(&mut self.strobe_mode, i, *n);
                });
            crate::ui_kit::switch(ui, &mut self.strobe_white, "White");
            ui.add_space(4.);
            if crate::ui_kit::button(ui, "Release all", crate::ui_kit::Prominence::Secondary).clicked() {
                self.release();
                self.force_redraw = true;
            }
        });
    }

    pub(crate) fn scene_dock(&mut self, ui: &mut Ui) {
        ui.set_min_height(ui.max_rect().height());
        let held = !self.show.programmer.is_empty();
        let narrow = ui.available_width() < if held { 950. } else { 740. };
        let fold_fx = ui.available_height() < if narrow || ui.available_width() < 800. { 224. } else { 178. };
        let compact = narrow || fold_fx;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Scenes").size(15.5).strong());
            ui.add_space(4.);
            ComboBox::from_id_salt("dock_bank").truncate()
                .selected_text(&self.show.pages[self.scene_page])
                .width(82.)
                .show_ui(ui, |ui| for (i, n) in self.show.pages.iter().enumerate() {
                    ui.selectable_value(&mut self.scene_page, i, n);
                });
            if fold_fx {
                ui.menu_button("Beat FX ▾", |ui| {
                    ui.set_width(430.);
                    self.beat_fx_bar(ui);
                });
                if !self.fx_triggers.is_empty() && ui.small_button("Stop FX").clicked() {
                    self.clear_fx_triggers();
                }
            }
            if !self.show.cues.is_empty() {
                ui.separator();
                if ui.small_button("‹").on_hover_text("Previous cue (⌘←)").clicked() { self.go(true); }
                if primary(ui, "GO ›").on_hover_text("Fire next cue (⌘→)").clicked() { self.go(false); }
                if let Some((i, cue)) = self.cue.and_then(|i| self.show.cues.get(i).map(|cue| (i, cue))) {
                    let room = ui.available_rect_before_wrap().width() - if compact { 0. } else if held { 680. } else { 465. };
                    if room > 60. {
                        let next = self.show.cues.get(i + 1).map(|c| format!("   →  {}", c.name)).unwrap_or_default();
                        let text = format!("{:02} {}{next}", i + 1, cue.name);
                        ui.add_sized(vec2(room.min(300.), 24.), Label::new(RichText::new(&text).size(12.).color(INFO)).truncate()).on_hover_text(text);
                    }
                }
            }
            if compact { ui.end_row(); } else { ui.separator(); }
            crate::ui_kit::segmented_compact(
                ui,
                "show_dock_tab",
                &mut self.show_dock_tab,
                &[
                    (0, "Pads", "Scene trigger pads & levels"),
                    (1, "Busk", "Live color, position & FX busking deck"),
                    (2, "Groups", "Group submaster faders"),
                    (3, "AI / Audio", "Live audio capture, Al Ritmo sound-to-light & AI Show generator"),
                ],
            );
            let short_warning = ui.available_rect_before_wrap().width() < 430.;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::ui_kit::button(ui, "Release", crate::ui_kit::Prominence::Secondary).on_hover_text("Release playback (Esc)").clicked() {
                    self.release();
                    self.force_redraw = true;
                }
                let pyro_lbl = if self.pyro_locked { "Pyro Safe" } else { "Pyro Armed" };
                if crate::ui_kit::chip(ui, pyro_lbl, !self.pyro_locked, Some(if self.pyro_locked { OK } else { ALERT }))
                    .on_hover_text("Safety lock holds Flame, CO2, Spark, Confetti & Laser DMX at zero")
                    .clicked()
                {
                    self.set_pyro_locked(!self.pyro_locked);
                    self.notify(if self.pyro_locked { "Pyro safety lock enabled." } else { "Pyro outputs armed." }, false);
                }
                if !self.show.programmer.is_empty() {
                    if crate::ui_kit::button(ui, "Clear", crate::ui_kit::Prominence::Tonal)
                        .on_hover_text("Clear active programmer values")
                        .clicked()
                    {
                        self.clear_programmer();
                    }
                    let count = self.show.programmer.len();
                    if short_warning {
                        ui.label(RichText::new(format!("Prog {count}")).size(11.).color(WARN)).on_hover_text("Fixtures held in Programmer");
                    } else {
                        badge(ui, WARN, &format!("Programmer holds {count} fixtures"));
                    }
                }
            });
        });
        if !fold_fx {
            ui.add_space(3.);
            self.beat_fx_bar(ui);
        }
        ui.add_space(3.);
        let pad_h = (ui.available_height() - 10.).clamp(78., 220.);
        match self.show_dock_tab {
            1 => self.show_busk_deck(ui, pad_h),
            2 => self.show_group_masters(ui, pad_h),
            3 => self.show_ai_audio_deck(ui, pad_h),
            _ => {
                let scenes: Vec<_> = self.show.scenes.iter().enumerate()
                    .filter(|(_, s)| s.page == self.scene_page)
                    .map(|(i, s)| (i, s.id, s.name.clone(), s.color, s.flash, s.fade, s.chase.steps.len() > 1))
                    .collect();
                let pad_width = (ui.available_width() / scenes.len().max(1) as f32 - 40.).floor().clamp(86., 142.);
                ScrollArea::horizontal().id_salt("scene_pad_row").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        if scenes.is_empty() {
                            let (er, _) = ui.allocate_exact_size(vec2(320., pad_h.min(96.)), Sense::hover());
                            let ep = ui.painter_at(er);
                            let cr = CornerRadius::same(6);
                            ep.rect_filled(er, cr, CARD);
                            ep.rect_stroke(er.shrink(0.5), cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                            ep.text(
                                er.center() - vec2(0., 9.),
                                Align2::CENTER_CENTER,
                                "No scenes in this bank",
                                FontId::proportional(13.),
                                INK,
                            );
                            ep.text(
                                er.center() + vec2(0., 10.),
                                Align2::CENTER_CENTER,
                                "Record scenes in Program → Looks to trigger them live.",
                                FontId::proportional(11.),
                                MUTED,
                            );
                        }
                        for (j, (index, id, name, c, flash, fade, is_chase)) in scenes.into_iter().enumerate() {
                            let (r, res) = ui.allocate_exact_size(vec2(pad_width, pad_h), Sense::click_and_drag());
                            let active = self.show.on_air.contains(&id);
                            let co = color(c);
                            let p = ui.painter_at(r);
                            let cr = CornerRadius::same(6);
                            let fill = if active {
                                Color32::from_rgb(
                                    (CARD.r() as f32 * 0.85 + co.r() as f32 * 0.15).round() as u8,
                                    (CARD.g() as f32 * 0.85 + co.g() as f32 * 0.15).round() as u8,
                                    (CARD.b() as f32 * 0.85 + co.b() as f32 * 0.15).round() as u8,
                                )
                            } else if res.hovered() {
                                HOVER
                            } else {
                                CARD
                            };
                            p.rect_filled(r, cr, fill);
                            if active {
                                p.rect_stroke(r.shrink(0.5), cr, Stroke::new(1.5_f32, co), StrokeKind::Inside);
                            } else {
                                p.rect_stroke(
                                    r.shrink(0.5),
                                    cr,
                                    Stroke::new(1_f32, if res.hovered() { EDGE_HI } else { EDGE }),
                                    StrokeKind::Inside,
                                );
                            }
                            p.rect_filled(Rect::from_min_size(r.min + vec2(6., 5.), vec2(r.width() - 12., 3.5)), 2.0, co);
                            let key = KEYS.chars().nth(j).unwrap_or(' ').to_ascii_uppercase();
                            let badge_rect = Rect::from_min_size(r.left_top() + vec2(8., 14.), vec2(18., 16.));
                            p.rect_filled(badge_rect, 4.0, SUNK);
                            p.rect_stroke(
                                badge_rect.shrink(0.5),
                                4.0,
                                Stroke::new(1_f32, if active { co.gamma_multiply_u8(165) } else { EDGE }),
                                StrokeKind::Inside,
                            );
                            p.text(badge_rect.center(), Align2::CENTER_CENTER, key, FontId::monospace(10.), if active { co } else { MUTED });
                            if active {
                                p.circle_filled(r.right_top() + vec2(-12., 22.), 3.5, INFO);
                                p.text(r.right_top() + vec2(-20., 16.), Align2::RIGHT_TOP, "ON AIR", FontId::monospace(10.), INFO);
                            } else if flash {
                                p.text(r.right_top() + vec2(-8., 16.), Align2::RIGHT_TOP, "FLASH", FontId::monospace(8.5), MUTED);
                            } else if is_chase {
                                p.text(r.right_top() + vec2(-8., 16.), Align2::RIGHT_TOP, "CHASE", FontId::monospace(8.5), ACCENT_HI);
                            }
                            scene_title(&p, r.left_bottom() + vec2(8., -39.), r.width() - 16., &name);
                            p.text(r.left_bottom() + vec2(8., -6.), Align2::LEFT_BOTTOM, format!("{fade:.1}s fade"), FontId::proportional(10.), MUTED);
                            if active && self.fade_len > 0.05 && self.fade_elapsed < self.fade_len {
                                let frac = (self.fade_elapsed / self.fade_len).clamp(0.0, 1.0);
                                let track_r = Rect::from_min_size(r.left_bottom() + vec2(6., -4.0), vec2(r.width() - 12., 2.5));
                                p.rect_filled(track_r, 1.25, SUNK);
                                let bar_r = Rect::from_min_size(track_r.min, vec2(track_r.width() * frac, 2.5));
                                p.rect_filled(bar_r, 1.25, co);
                            }
                            res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &name));
                            let res = res.on_hover_text(format!("{name}\nClick to {}", if flash { "flash" } else { "toggle" }));
                            if flash {
                                if res.is_pointer_button_down_on() && self.flash_held != Some(id) { self.flash(id, true); }
                                if self.flash_held == Some(id) && ui.input(|i| i.pointer.any_released()) { self.flash(id, false); }
                            } else if res.clicked() {
                                self.switch_scene(id, false, None);
                            }
                            let is_fav = self.is_favorite(FavoriteKind::Scene, id);
                            let mut toggle_fav = false;
                            res.context_menu(|ui| {
                                let lbl = if is_fav { "★ Unpin Favorite" } else { "★ Pin to Favorites" };
                                if ui.button(lbl).clicked() {
                                    toggle_fav = true;
                                    ui.close_menu();
                                }
                            });
                            if toggle_fav {
                                self.toggle_favorite(FavoriteKind::Scene, id, name.clone());
                            }
                            ui.allocate_ui_with_layout(vec2(28., pad_h), Layout::top_down(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.y = 3.;
                                let level = &mut self.show.scenes[index].level;
                                fader_v(ui, level, co, (pad_h - 18.).max(48.)).on_hover_text(format!("{name} level"));
                                ui.label(RichText::new(format!("{:.0}%", *level * 100.)).monospace().size(10.).color(MUTED));
                            });
                            ui.add_space(4.);
                        }
                    });
                });
            }
        }
    }

    fn beat_fx_bar(&mut self, ui: &mut Ui) {
        Frame::new().fill(CARD).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5., 3.);
                if ui.available_width() < 880. { ui.spacing_mut().button_padding.x = 5.; }
                cap(ui, "BEAT FX");
                let cur_beat = (self.beat.floor() as i32).rem_euclid(4);
                let beat_pulse = 1.0 - self.beat.rem_euclid(1.).min(1.);
                for b in 0..4 {
                    let on = b == cur_beat;
                    let (led_r, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                    // The pulse stays bright enough for the dark beat number on top.
                    let led_col = if on {
                        (if b == 0 { INFO } else { ACCENT }).gamma_multiply(0.75 + 0.25 * beat_pulse)
                    } else {
                        HOVER
                    };
                    ui.painter().circle_filled(led_r.center(), 5.5, led_col);
                    ui.painter().text(led_r.center(), Align2::CENTER_CENTER, b + 1, FontId::monospace(8.5), if on { ON_ACCENT } else { MUTED });
                }
                if ui.small_button("Sync 1").on_hover_text("Reset Beat 1 downbeat").clicked() {
                    self.sync_downbeat();
                }
                ui.separator();
                crate::ui_kit::segmented_compact(
                    ui,
                    "fx_quant_seg",
                    &mut self.fx_quant,
                    &[
                        (BeatQuant::Now, "Now", "Fire immediately"),
                        (BeatQuant::Beat, "Beat", "Quantize to next beat"),
                        (BeatQuant::Bar, "Bar", "Quantize to next bar"),
                    ],
                );
                ComboBox::from_id_salt("fx_dur").width(54.).selected_text(format!("{}b", self.fx_beats)).show_ui(ui, |ui| {
                    for d in [0.5, 1.0, 2.0, 4.0] {
                        ui.selectable_value(&mut self.fx_beats, d, format!("{d} beat"));
                    }
                }).response.on_hover_text("Burst duration in beats");
                ui.checkbox(&mut self.fx_loop, "Loop").on_hover_text("Repeat burst on every beat/bar");
                ui.separator();
                for kind in FxKind::ALL {
                    let (armed, firing) = self.fx_state(kind);
                    let accent = match kind {
                        FxKind::Flame => Color32::from_rgb(255, 130, 30),
                        FxKind::Co2 => Color32::from_rgb(90, 220, 255),
                        FxKind::Spark => Color32::from_rgb(255, 200, 60),
                        FxKind::Laser => Color32::from_rgb(60, 245, 120),
                        FxKind::Confetti => Color32::from_rgb(240, 95, 190),
                        FxKind::AllPyro => Color32::from_rgb(255, 72, 54),
                    };
                    let fill = if firing {
                        accent.gamma_multiply(0.35)
                    } else if armed {
                        WARN_TINT
                    } else {
                        LIFT
                    };
                    let stroke = if firing {
                        accent
                    } else if armed {
                        WARN
                    } else {
                        EDGE
                    };
                    let tag = if armed && !firing { format!("{} •", kind.label()) } else { kind.label().to_owned() };
                    let btn = Button::new(RichText::new(tag).size(11.5).strong().color(if firing { Color32::WHITE } else if armed { WARN } else { INK }))
                        .fill(fill)
                        .stroke(Stroke::new(if firing || armed { 1.4_f32 } else { 1.0_f32 }, stroke))
                        .corner_radius(RADIUS);
                    if ui.add(btn).on_hover_text("Trigger FX quantized to BPM beat").clicked() {
                        self.trigger_fx(kind);
                    }
                }
                if !self.fx_triggers.is_empty() && ui.small_button("Stop FX").clicked() {
                    self.clear_fx_triggers();
                }
            });
        });
    }

    fn show_busk_deck(&mut self, ui: &mut Ui, pad_h: f32) {
        use crate::position_presets::PositionPreset;
        ScrollArea::both().id_salt("show_busk_scroll").show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                let col_h = (pad_h - 4.).max(88.);
                Frame::new().fill(CARD).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_min_height(col_h);
                    ui.set_max_width(250.);
                    cap(ui, "TARGET & FADE TIME");
                    ui.add_space(3.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        let all_on = !self.show.fixtures.is_empty() && self.sel.len() == self.show.fixtures.len();
                        if crate::ui_kit::chip(ui, "All", all_on, None).clicked() {
                            let ids: Vec<u32> = self.show.fixtures.iter().map(|f| f.id).collect();
                            self.set_selection_ordered(ids);
                        }
                        let mut pick = None;
                        for g in &self.show.groups {
                            let on = !g.fixtures.is_empty() && g.fixtures.iter().all(|id| self.sel.contains(id));
                            if crate::ui_kit::chip(ui, &g.name, on, None).clicked() {
                                pick = Some(g.fixtures.clone());
                            }
                        }
                        if let Some(ids) = pick { self.set_selection_ordered(ids); }
                    });
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        small(ui, "Fade:");
                        for (t, lbl) in [(0.0_f32, "0s"), (0.5, "0.5s"), (1.0, "1s"), (2.0, "2s"), (4.0, "4s")] {
                            let on = (self.prog_fade - t).abs() < 0.05;
                            if crate::ui_kit::chip(ui, lbl, on, None).clicked() {
                                self.prog_fade = t;
                            }
                        }
                    });
                });

                Frame::new().fill(CARD).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_min_height(col_h);
                    ui.set_max_width(360.);
                    cap(ui, "LIVE POSITION & COLOR");
                    ui.add_space(3.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        for pr in [
                            PositionPreset::Center,
                            PositionPreset::Crowd,
                            PositionPreset::Sky,
                            PositionPreset::Cross,
                            PositionPreset::CrissCross,
                            PositionPreset::FanOut,
                            PositionPreset::VShape,
                            PositionPreset::SplitLR,
                        ] {
                            if crate::ui_kit::button(ui, pr.label(), crate::ui_kit::Prominence::Secondary).clicked() {
                                self.apply_position_preset(pr, 1.0);
                            }
                        }
                    });
                    ui.add_space(5.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5., 4.);
                        for (name, rgb) in [
                            ("White", [255u8, 255, 255]),
                            ("Warm", [255, 208, 150]),
                            ("Amber", [255, 150, 32]),
                            ("Red", [255, 36, 48]),
                            ("Magenta", [245, 58, 200]),
                            ("Orchid", [175, 82, 255]),
                            ("Blue", [48, 120, 255]),
                            ("Cyan", [45, 232, 255]),
                            ("Emerald", [46, 235, 118]),
                            ("UV", [110, 32, 255]),
                        ] {
                            let (r, res) = ui.allocate_exact_size(vec2(24., 22.), Sense::click());
                            ui.painter().rect_filled(r, crate::ui_kit::HIG_RADIUS, color(rgb));
                            ui.painter().rect_stroke(r.shrink(0.5), crate::ui_kit::HIG_RADIUS, Stroke::new(1_f32, EDGE_HI), StrokeKind::Inside);
                            if res.on_hover_text(name).clicked() {
                                self.begin_prog_fade();
                                self.edit_lamps(|l| { l.rgb = rgb; l.preset_color = None; });
                                self.notify(format!("Live color → {name}"), false);
                            }
                        }
                    });
                });

                Frame::new().fill(CARD).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_min_height(col_h);
                    ui.set_max_width(340.);
                    cap(ui, "LIVE FX ENGINE");
                    ui.add_space(3.);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        for (idx, label) in [
                            (0, "Static"),
                            (1, "Circle"),
                            (2, "Figure 8"),
                            (3, "Pan Sweep"),
                            (4, "Tilt Sweep"),
                            (5, "Fan"),
                            (6, "Rainbow"),
                            (8, "Chase"),
                            (9, "Pulse"),
                            (11, "Strobe"),
                        ] {
                            if crate::ui_kit::button(ui, label, crate::ui_kit::Prominence::Secondary).clicked() {
                                self.begin_prog_fade();
                                self.edit_lamps(|l| l.set_fx(idx));
                                self.notify(format!("Live FX → {label}"), false);
                            }
                        }
                    });
                });
            });
        });
    }

    fn show_group_masters(&mut self, ui: &mut Ui, pad_h: f32) {
        if self.show.groups.is_empty() {
            small(ui, "No fixture groups yet. Create fixture groups in Build → Patch.");
            return;
        }
        let fader_h = (pad_h - 46.).max(44.);
        ScrollArea::horizontal().id_salt("group_masters_row").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                let mut select_group = None;
                for (gi, g) in self.show.groups.iter_mut().enumerate() {
                    Frame::new().fill(CARD).stroke(Stroke::new(1_f32, if g.level < 0.99 { WARN } else { EDGE })).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                        ui.set_width(78.);
                        ui.vertical_centered(|ui| {
                            if ui.add(Button::new(RichText::new(&g.name).size(11.).strong().color(INK)).fill(Color32::TRANSPARENT)).on_hover_text(format!("{} fixtures · Click to select", g.fixtures.len())).clicked() {
                                select_group = Some(g.fixtures.clone());
                            }
                            let fcol = if g.level < 0.99 { WARN } else { ACCENT };
                            fader_v(ui, &mut g.level, fcol, fader_h);
                            ui.label(RichText::new(format!("{:.0}%", g.level * 100.)).monospace().size(10.5).color(if g.level < 0.99 { WARN } else { MUTED }));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.;
                                ui.push_id(gi, |ui| {
                                    if ui.small_button("100").clicked() { g.level = 1.0; }
                                    if ui.small_button("0").clicked() { g.level = 0.0; }
                                });
                            });
                        });
                    });
                }
                if let Some(ids) = select_group {
                    self.set_selection_ordered(ids);
                    self.force_redraw = true;
                }
            });
        });
    }

    fn show_ai_audio_deck(&mut self, ui: &mut Ui, pad_h: f32) {
        use crate::{audio_in::Genre, auto_show::AiStyle};
        ScrollArea::vertical().id_salt("show_ai_audio_scroll").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                let col_h = (pad_h - 4.).max(88.);

                // Card 0: Live Auto-Show Director (Wave 5)
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1_f32, EDGE))
                    .corner_radius(crate::ui_kit::HIG_RADIUS)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        use crate::auto_director::{AutoSourceMode, VibePreset};
                        use crate::visual_sync::LedSyncMode;
                        let lang = self.lang;
                        ui.set_min_height(col_h);
                        ui.set_max_width(295.);
                        cap(ui, crate::i18n::tr(lang, "LIVE AUTO DIRECTOR"));
                        ui.add_space(3.);
                        ui.horizontal(|ui| {
                            let on = self.auto_director.enabled;
                            let chip_lbl = if on {
                                format!("{} · ON", crate::i18n::tr(lang, "Auto Director"))
                            } else {
                                format!("{} · OFF", crate::i18n::tr(lang, "Auto Director"))
                            };
                            if crate::ui_kit::chip(ui, &chip_lbl, on, Some(if on { OK } else { ACCENT })).clicked() {
                                self.auto_director.enabled = !on;
                                if self.auto_director.enabled
                                    && matches!(
                                        self.auto_director.source_mode,
                                        AutoSourceMode::LiveAudio
                                            | AutoSourceMode::HybridAudioAndLed
                                            | AutoSourceMode::TrackRecognition
                                    )
                                    && !self.audio_in.listening
                                {
                                    self.audio_in.start();
                                }
                            }
                            let src_lbl = match self.auto_director.source_mode {
                                AutoSourceMode::LiveAudio => crate::i18n::tr(lang, "Audio In"),
                                AutoSourceMode::LedVisualOnly => crate::i18n::tr(lang, "LED Visual"),
                                AutoSourceMode::HybridAudioAndLed => crate::i18n::tr(lang, "Hybrid"),
                                AutoSourceMode::TrackRecognition => crate::i18n::tr(lang, "Track Sync"),
                            };
                            ComboBox::from_id_salt("auto_director_src")
                                .width(100.)
                                .selected_text(src_lbl)
                                .show_ui(ui, |ui| {
                                    for (mode, key) in [
                                        (AutoSourceMode::LiveAudio, "Audio In"),
                                        (AutoSourceMode::LedVisualOnly, "LED Visual"),
                                        (AutoSourceMode::HybridAudioAndLed, "Hybrid"),
                                        (AutoSourceMode::TrackRecognition, "Track Sync"),
                                    ] {
                                        ui.selectable_value(
                                            &mut self.auto_director.source_mode,
                                            mode,
                                            crate::i18n::tr(lang, key),
                                        );
                                    }
                                });
                        });
                        ui.add_space(3.);
                        // LiveMusicalState badge + Build Tension bar + 3 LED Swatches
                        ui.horizontal(|ui| {
                            let mstate = self.audio_in.analyzer.musical_state;
                            let state_col = match mstate {
                                crate::audio_in::LiveMusicalState::DropImpact
                                | crate::audio_in::LiveMusicalState::DropSustain => ALERT,
                                crate::audio_in::LiveMusicalState::Build => WARN,
                                crate::audio_in::LiveMusicalState::Groove => OK,
                                crate::audio_in::LiveMusicalState::Breakdown
                                | crate::audio_in::LiveMusicalState::Calm => INFO,
                                _ => MUTED,
                            };
                            badge(ui, state_col, mstate.label());
                            let tension = self.audio_in.analyzer.build_tension.clamp(0.0, 1.0);
                            let (tr_rect, _) = ui.allocate_exact_size(vec2(60., 11.), Sense::hover());
                            let tp = ui.painter_at(tr_rect);
                            tp.rect_filled(tr_rect, 2.5, SUNK);
                            if tension > 0.01 {
                                tp.rect_filled(
                                    Rect::from_min_size(tr_rect.min, vec2(tr_rect.width() * tension, tr_rect.height())),
                                    2.5,
                                    if tension > 0.75 { ALERT } else { WARN },
                                );
                            }
                            tp.rect_stroke(tr_rect, 2.5, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                            for rgb in [
                                self.visual_features.primary_rgb,
                                self.visual_features.secondary_rgb,
                                self.visual_features.accent_rgb,
                            ] {
                                let (sw, _) = ui.allocate_exact_size(vec2(12., 12.), Sense::hover());
                                let sp = ui.painter_at(sw);
                                sp.rect_filled(sw, 2.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                                sp.rect_stroke(sw, 2.0, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                            }
                        });
                        ui.add_space(3.);
                        // LedSyncMode + Auto Haze
                        ui.horizontal(|ui| {
                            let led_lbl = match self.ai_cfg.led_sync_mode {
                                LedSyncMode::Off => crate::i18n::tr(lang, "Off"),
                                LedSyncMode::PaletteOnly => crate::i18n::tr(lang, "Palette"),
                                LedSyncMode::SpatialZones => crate::i18n::tr(lang, "Spatial"),
                                LedSyncMode::FullPixelAndAmbience => crate::i18n::tr(lang, "Full Pixel"),
                            };
                            ComboBox::from_id_salt("auto_director_led_sync")
                                .width(100.)
                                .selected_text(led_lbl)
                                .show_ui(ui, |ui| {
                                    for (m, key) in [
                                        (LedSyncMode::Off, "Off"),
                                        (LedSyncMode::PaletteOnly, "Palette"),
                                        (LedSyncMode::SpatialZones, "Spatial"),
                                        (LedSyncMode::FullPixelAndAmbience, "Full Pixel"),
                                    ] {
                                        ui.selectable_value(&mut self.ai_cfg.led_sync_mode, m, crate::i18n::tr(lang, key));
                                    }
                                });
                            if ui
                                .checkbox(&mut self.ai_cfg.auto_haze, crate::i18n::tr(lang, "Auto Haze"))
                                .on_hover_text(crate::i18n::tr(
                                    lang,
                                    "Auto Haze uses only Fog/Hazer machines (bounded <= 3.5s burst, >= 18s cooldown) and never touches Pyro or Laser.",
                                ))
                                .changed()
                            {
                                self.auto_director.directive.auto_haze = self.ai_cfg.auto_haze;
                            }
                        });
                        ui.add_space(2.);
                        // Quick VibePreset selector + Track Sync status line
                        ui.horizontal(|ui| {
                            let cur_preset = self.auto_director.active_preset.map(|p| p.label()).unwrap_or("Custom");
                            let mut picked: Option<VibePreset> = None;
                            ComboBox::from_id_salt("auto_director_preset")
                                .width(130.)
                                .selected_text(cur_preset)
                                .show_ui(ui, |ui| {
                                    for p in VibePreset::ALL {
                                        if ui.selectable_label(self.auto_director.active_preset == Some(p), p.label()).clicked() {
                                            picked = Some(p);
                                        }
                                    }
                                });
                            if let Some(p) = picked {
                                self.auto_director.apply_preset(p, &mut self.ai_cfg);
                            }
                            ui.add(Label::new(RichText::new(&self.auto_director.status).size(11.).color(MUTED)).truncate());
                            if ui.small_button(format!("{} →", crate::i18n::tr(lang, "Open Auto-Show Studio"))).clicked() {
                                self.go_to(Screen::Cues);
                                if self.show.music.is_some() {
                                    self.tc.map_zoom = 1;
                                    self.tc.monitor = true;
                                }
                            }
                        });
                        if !self.show.media_slots.is_empty() {
                            ui.add_space(2.);
                            ui.horizontal(|ui| {
                                small(ui, crate::i18n::tr(lang, "Timecode"));
                                let cur_name = self
                                    .show
                                    .active_media_slot
                                    .and_then(|id| self.show.media_slots.iter().find(|s| s.id == id))
                                    .map(|s| s.name.clone())
                                    .unwrap_or_else(|| "Select media".into());
                                let mut pick_slot: Option<u32> = None;
                                ComboBox::from_id_salt("show_tc_media_slot")
                                    .width(145.)
                                    .selected_text(cur_name)
                                    .show_ui(ui, |ui| {
                                        for s in &self.show.media_slots {
                                            if ui.selectable_label(self.show.active_media_slot == Some(s.id), &s.name).clicked() {
                                                pick_slot = Some(s.id);
                                            }
                                        }
                                    });
                                if let Some(sid) = pick_slot {
                                    self.select_media_slot(sid);
                                }
                                if self.tc_run {
                                    if ui.small_button("⏹").on_hover_text(crate::i18n::tr(lang, "Pause clock")).clicked() {
                                        self.pause_timecode();
                                    }
                                } else if let Some(sid) = self.show.active_media_slot.or_else(|| self.show.media_slots.first().map(|s| s.id)) {
                                    if ui.small_button("▶ TC").on_hover_text(crate::i18n::tr(lang, "Run timecode for this media")).clicked() {
                                        self.run_media_slot_timecode(sid);
                                    }
                                }
                            });
                        }
                    });

                // Card 1: Audio Source (Listen)
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1_f32, EDGE))
                    .corner_radius(crate::ui_kit::HIG_RADIUS)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_min_height(col_h);
                        ui.set_max_width(265.);
                        cap(ui, crate::i18n::tr(self.lang, "AUDIO SOURCE (LISTEN)"));
                        ui.add_space(3.);
                        ui.horizontal(|ui| {
                            if crate::ui_kit::button(ui, "Scan", crate::ui_kit::Prominence::Secondary)
                                .on_hover_text("Scan macOS CoreAudio input & loopback devices")
                                .clicked()
                            {
                                self.audio_in.scan();
                            }
                            let listening = self.audio_in.listening;
                            let lbl = if listening { "Stop" } else { "Listen" };
                            let prom = if listening {
                                crate::ui_kit::Prominence::Primary
                            } else {
                                crate::ui_kit::Prominence::Tonal
                            };
                            if crate::ui_kit::button(ui, lbl, prom)
                                .on_hover_text("Start or stop live audio capture")
                                .clicked()
                            {
                                if listening {
                                    self.audio_in.stop();
                                } else {
                                    self.audio_in.start();
                                }
                            }
                            let sel_label = self
                                .audio_in
                                .devices
                                .get(self.audio_in.selected)
                                .map(|(_, name, lb)| if *lb { format!("★ {name}") } else { name.clone() })
                                .unwrap_or_else(|| "Default Input".into());
                            let mut restart_audio = false;
                            ComboBox::from_id_salt("audio_in_dev")
                                .width(135.)
                                .selected_text(sel_label)
                                .show_ui(ui, |ui| {
                                    for (i, (_, name, lb)) in self.audio_in.devices.iter().enumerate() {
                                        let label = if *lb { format!("★ {name}") } else { name.clone() };
                                        if ui.selectable_value(&mut self.audio_in.selected, i, label).changed()
                                            && self.audio_in.listening
                                        {
                                            restart_audio = true;
                                        }
                                    }
                                });
                            if restart_audio {
                                self.audio_in.start();
                            }
                        });
                        ui.add_space(3.);
                        // VU meter + live BPM
                        ui.horizontal(|ui| {
                            let vu = self.audio_in.analyzer.vu.clamp(0., 1.);
                            let (r, _) = ui.allocate_exact_size(vec2(150., 12.), Sense::hover());
                            let p = ui.painter_at(r);
                            p.rect_filled(r, 3.0, SUNK);
                            let fill_col = if vu > 0.85 {
                                ALERT
                            } else if vu > 0.6 {
                                WARN
                            } else {
                                OK
                            };
                            if vu > 0.005 {
                                p.rect_filled(
                                    Rect::from_min_size(r.min, vec2(r.width() * vu, r.height())),
                                    3.0,
                                    fill_col,
                                );
                            }
                            p.rect_stroke(r, 3.0, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                            ui.monospace(format!("{:.0} BPM", self.audio_in.analyzer.bpm));
                            if self.audio_in.analyzer.beat_pulse {
                                ui.colored_label(ACCENT, "●");
                            }
                        });
                        ui.add_space(3.);
                        ui.horizontal(|ui| {
                            small(ui, "Genre");
                            ComboBox::from_id_salt("audio_genre")
                                .width(120.)
                                .selected_text(self.audio_in.analyzer.genre.label())
                                .show_ui(ui, |ui| {
                                    for g in Genre::ALL {
                                        ui.selectable_value(&mut self.audio_in.analyzer.genre, g, g.label());
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            small(ui, "Sens");
                            ui.add(
                                Slider::new(&mut self.audio_in.analyzer.sensitivity, 0.05..=1.0)
                                    .show_value(false),
                            );
                            small(ui, "Mix");
                            let mut mix_pct = self.al_ritmo.audio_speed_mix * 100.0;
                            if ui
                                .add(Slider::new(&mut mix_pct, 0.0..=100.0).suffix("%").max_decimals(0))
                                .changed()
                            {
                                self.al_ritmo.audio_speed_mix = (mix_pct / 100.0).clamp(0.0, 1.0);
                            }
                        });
                    });

                // Card 2: Sound-to-Light (Al ritmo)
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1_f32, EDGE))
                    .corner_radius(crate::ui_kit::HIG_RADIUS)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_min_height(col_h);
                        ui.set_max_width(245.);
                        cap(ui, crate::i18n::tr(self.lang, "SOUND-TO-LIGHT (AL RITMO)"));
                        ui.add_space(3.);
                        ui.horizontal(|ui| {
                            let on = self.al_ritmo.enabled;
                            let btn_res = crate::ui_kit::chip(
                                ui,
                                if on { "Al ritmo · ON" } else { "Al ritmo · OFF" },
                                on,
                                Some(if on { OK } else { ACCENT }),
                            )
                            .on_hover_text("Toggle live sound-to-light director · Right-click for config");
                            if btn_res.clicked() {
                                self.al_ritmo.enabled = !self.al_ritmo.enabled;
                                if self.al_ritmo.enabled && !self.audio_in.listening {
                                    self.audio_in.start();
                                }
                            }
                            btn_res.context_menu(|ui| {
                                if ui.button("Al Ritmo Config…").clicked() {
                                    self.al_ritmo_config_open = true;
                                    ui.close_menu();
                                }
                            });
                            if ui.small_button("Config…").clicked() {
                                self.al_ritmo_config_open = true;
                            }
                            ui.checkbox(&mut self.al_ritmo.vu_effect, "VU Effect")
                                .on_hover_text("Modulate Wash & Pixel bar intensity with live audio VU");
                        });
                        small(ui, &self.al_ritmo.status);
                        ui.add_space(2.);
                        ui.horizontal(|ui| {
                            small(ui, "Aperture");
                            let mut ap_pct = self.al_ritmo.aperture * 100.0;
                            if ui
                                .add(Slider::new(&mut ap_pct, 0.0..=100.0).suffix("%").max_decimals(0))
                                .changed()
                            {
                                self.al_ritmo.aperture = (ap_pct / 100.0).clamp(0.0, 1.0);
                            }
                        });
                        ui.horizontal(|ui| {
                            small(ui, "Tilt Min");
                            ui.add(
                                DragValue::new(&mut self.al_ritmo.tilt_min)
                                    .range(-135.0..=135.0)
                                    .speed(1.0)
                                    .suffix("°"),
                            );
                            small(ui, "Max");
                            ui.add(
                                DragValue::new(&mut self.al_ritmo.tilt_max)
                                    .range(-135.0..=135.0)
                                    .speed(1.0)
                                    .suffix("°"),
                            );
                        });
                    });

                // Card 3: AI Show Generator (1-Click)
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1_f32, EDGE))
                    .corner_radius(crate::ui_kit::HIG_RADIUS)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_min_height(col_h);
                        ui.set_max_width(215.);
                        cap(ui, crate::i18n::tr(self.lang, "AI SHOW GENERATOR"));
                        ui.add_space(3.);
                        let mut trigger_style: Option<Option<AiStyle>> = None;
                        ui.horizontal(|ui| {
                            if primary(ui, "✨ AI Show")
                                .on_hover_text("Generate a fresh multi-step AI scene and switch to it")
                                .clicked()
                            {
                                trigger_style = Some(None);
                            }
                            if ui.small_button("Config…").clicked() {
                                self.ai_config_open = true;
                            }
                        });
                        ui.add_space(4.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4., 4.);
                            for (st, lbl) in [
                                (AiStyle::Pulse, "Pulse"),
                                (AiStyle::Mae, "Mae"),
                                (AiStyle::Uck, "UCK"),
                                (AiStyle::FxMix, "FX-Mix"),
                            ] {
                                if crate::ui_kit::button(ui, lbl, crate::ui_kit::Prominence::Secondary)
                                    .on_hover_text(st.description())
                                    .clicked()
                                {
                                    trigger_style = Some(Some(st));
                                }
                            }
                        });
                        if let Some(style_opt) = trigger_style {
                            if let Some(sid) = crate::auto_show::generate_ai_show(
                                &mut self.show,
                                style_opt,
                                &mut self.ai_cfg,
                            ) {
                                self.switch_scene(sid, true, Some(0.35));
                                self.dirty = true;
                                self.force_redraw = true;
                                let name = self
                                    .show
                                    .scene(sid)
                                    .map(|s| s.name.clone())
                                    .unwrap_or_else(|| "AI Show".into());
                                self.notify(format!("Generated & activated {name}."), false);
                            } else {
                                self.notify("No non-pyro lighting fixtures available for AI Show.", true);
                            }
                        }
                    });
            });
        });
    }

    pub(crate) fn stage_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mode = self.screen.mode();
        let building = mode != Mode::Program && mode != Mode::Show;
        // In full view the floating Blackout sits in the top-right corner; the toolbar keeps that corner free.
        let toolbar = if self.big { (ui.available_width() - 100.).max(160.) } else { ui.available_width() };
        let split_rows = (building && toolbar < 760.) || (mode == Mode::Program && toolbar < 520.);
        let inspector_button = |desk: &mut Self, ui: &mut Ui| {
            if mode == Mode::Show { return; }
            let floating = desk.big || ctx.screen_rect().width() <= 760.;
            let label = if floating || building { "Inspector" } else if desk.sidebar { "Hide panel" } else { "Show panel" };
            if ui.small_button(label).clicked() {
                if floating { desk.floating_inspector = true; } else { desk.sidebar = !desk.sidebar; }
            }
        };
        ui.allocate_ui_with_layout(vec2(toolbar, 0.), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            let draw_left_tools = |desk: &mut Self, ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                if mode != Mode::Show {
                    let tools: &[(usize, &str, &str)] = match mode {
                        Mode::Program => &[
                            (0, "Orbit", "Drag to orbit stage · Option-drag to box select"),
                            (4, "Select", "Drag rectangle to select fixtures"),
                            (2, "Aim", "Click or drag stage to aim selected moving fixtures"),
                        ],
                        _ => &[
                            (0, "Orbit", "Orbit camera (Q) · Option-drag to box select"),
                            (4, "Select", "Box-select fixtures (B)"),
                            (1, "Move", "Move selection (W) · X/Y/Z axis lock · Option-drag height"),
                            (2, "Aim", "Click or drag stage to aim moving heads (R)"),
                            (3, "Rotate", "Rotate selection (E) · Option-drag tilt"),
                        ],
                    };
                    if crate::ui_kit::segmented_compact(ui, ("stage_tool", mode as u8), &mut desk.tool, tools) {
                        desk.axis_lock = None;
                    }
                }
                if building {
                    ComboBox::from_id_salt("stage_snap").width(66.).selected_text(if desk.stage_snap == 0. { "Free".into() } else { format!("{} cm", (desk.stage_snap * 100.).round()) }).show_ui(ui, |ui| {
                        for step in [0., 0.01, 0.05, 0.10, 0.25, 0.5, 1.] {
                            ui.selectable_value(&mut desk.stage_snap, step, if step == 0. { "Free move".into() } else { format!("{} cm", (step * 100.).round()) });
                        }
                    }).response.on_hover_text("Grid snap ([ / ] to step)");
                    if let Some(ax) = desk.axis_lock {
                        let lbl = ["Axis: X ×", "Axis: Y ×", "Axis: Z ×"][ax.min(2) as usize];
                        if crate::ui_kit::chip(ui, lbl, true, Some(ACCENT)).on_hover_text("Click or press Esc to clear axis lock").clicked() {
                            desk.axis_lock = None;
                        }
                    }
                    ui.menu_button("+ Add", |ui| {
                        if ui.button("Fixtures…").clicked() { ui.close_menu(); desk.patch_dialog(); }
                        if ui.button("Scenery…").clicked() { ui.close_menu(); desk.show_objects = true; }
                        if ui.button("LED layouts…").clicked() { ui.close_menu(); desk.led_layout_open = true; }
                        if ui.button("Venue…").clicked() { ui.close_menu(); desk.hall_open = true; }
                        if ui.button("3D model…").clicked() { ui.close_menu(); desk.ask_file(FileAction::Mesh); }
                    });
                }
            };
            let draw_view_menu = |desk: &mut Self, ui: &mut Ui| {
                ui.menu_button("View ▾", |ui| desk.view_menu_contents(ui));
            };
            let view_modes: &[(usize, &str, &str)] = &[
                (0, "3D", "Full 3D Stage preview (⌥L)"),
                (1, "Split", "Split 3D Stage + 2D Layout View (⌥L)"),
                (2, "2D", "2D Layout View (grandMA style, ⌥L)"),
            ];
            if split_rows {
                ui.horizontal_wrapped(|ui| {
                    ui.set_min_height(26.);
                    draw_left_tools(self, ui);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.set_min_height(26.);
                    ui.spacing_mut().item_spacing.x = 6.;
                    crate::ui_kit::segmented_compact(ui, "stage_view_mode", &mut self.stage_view_mode, view_modes);
                    draw_view_menu(self, ui);
                    inspector_button(self, ui);
                    if ui.small_button(if self.big { "Exit full view" } else { "Expand" }).clicked() { self.big = !self.big; }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.);
                    draw_left_tools(self, ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        if ui.small_button(if self.big { "Exit full view" } else { "Expand" }).clicked() { self.big = !self.big; }
                        inspector_button(self, ui);
                        draw_view_menu(self, ui);
                        crate::ui_kit::segmented_compact(ui, "stage_view_mode", &mut self.stage_view_mode, view_modes);
                    });
                });
            }
        });
        ui.add_space(2.);
        let avail = ui.available_size().max(vec2(16., 16.));
        match self.stage_view_mode {
            1 => {
                if avail.x >= 760.0 {
                    let w3d = (avail.x * 0.56).floor();
                    let w2d = (avail.x - w3d - 6.0).max(160.0);
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(vec2(w3d, avail.y), Layout::top_down(Align::Min), |ui| {
                            self.stage_3d_canvas(ui, vec2(w3d, avail.y));
                        });
                        ui.add_space(6.0);
                        ui.allocate_ui_with_layout(vec2(w2d, avail.y), Layout::top_down(Align::Min), |ui| {
                            self.layout_2d_panel(ui);
                        });
                    });
                } else {
                    let h3d = (avail.y * 0.52).floor();
                    let h2d = (avail.y - h3d - 6.0).max(120.0);
                    ui.allocate_ui_with_layout(vec2(avail.x, h3d), Layout::top_down(Align::Min), |ui| {
                        self.stage_3d_canvas(ui, vec2(avail.x, h3d));
                    });
                    ui.add_space(6.0);
                    ui.allocate_ui_with_layout(vec2(avail.x, h2d), Layout::top_down(Align::Min), |ui| {
                        self.layout_2d_panel(ui);
                    });
                }
            }
            2 => self.layout_2d_panel(ui),
            _ => self.stage_3d_canvas(ui, avail),
        }
    }

    /// Body of the Stage toolbar `View ▾` menu (display toggles, quality, look sliders).
    /// Scrolls instead of running off the bottom of short windows.
    pub(crate) fn view_menu_contents(&mut self, ui: &mut Ui) {
        ui.set_min_width(236.);
        // The menu area remembers last frame's size, so pin the scrolled height to the room
        // left below the menu's top instead of letting it settle on a stale, shorter size.
        let max_h = (ui.ctx().screen_rect().bottom() - ui.cursor().top() - 16.).max(160.);
        ScrollArea::vertical().id_salt("view_menu_scroll").max_height(max_h).min_scrolled_height(max_h).drag_to_scroll(false).show(ui, |ui| {
            ui.set_min_width(236.);
            self.view_menu_items(ui);
        });
    }

    fn view_menu_items(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.use_gpu, "GPU renderer").on_hover_text("OpenGL 3.3 volumetric shader pipeline");
        ui.checkbox(&mut self.motor_physics, "Motor settling").on_hover_text("Add damped head motion to fixed-rate pan and tilt");
        ui.checkbox(&mut self.grid, "Ground grid (⌥G)");
        ui.checkbox(&mut self.beams, "Light beams (⌥B)");
        ui.checkbox(&mut self.labels, "Fixture labels (⌥N)");
        ui.checkbox(&mut self.cutaway, "Hide walls and roof (⌥H)");
        ui.separator();
        small(ui, format!("Preview quality · up to {} px",crate::render::PREVIEW_WIDTH[self.quality]));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (i, label) in ["Saver", "Low", "Medium", "High"].iter().enumerate() {
                if crate::ui_kit::chip(ui, label, self.quality == i, Some(ACCENT)).clicked() {
                    self.quality = i;
                    self.force_redraw = true;
                }
            }
        });
        ui.separator();
        let visibility = &mut self.show.stage.beam_visibility;
        let value = format!("{:.0}%", *visibility * 100.);
        if crate::ui_kit::slider(ui, "Beam visibility", visibility, 0.0..=3.0, &value) {
            self.force_redraw = true;
            self.dirty = true;
        }
        let wl_lbl = format!("{}%", (self.work_light * 100.).round() as i32);
        if crate::ui_kit::slider(ui, "Work light (⌥W)", &mut self.work_light, 0.0..=1.0, &wl_lbl) {
            self.force_redraw = true;
        }
        let bl_lbl = format!("{}%", (self.bloom_strength * 100.).round() as i32);
        if crate::ui_kit::slider(ui, "HDR Bloom", &mut self.bloom_strength, 0.0..=1.2, &bl_lbl) {
            self.force_redraw = true;
        }
        let fg_lbl = format!("{}%", (self.floor_gloss * 100.).round() as i32);
        if crate::ui_kit::slider(ui, "Floor gloss", &mut self.floor_gloss, 0.0..=1.0, &fg_lbl) {
            self.force_redraw = true;
        }
        let lf_lbl = format!("{}%", (self.lens_flare * 100.).round() as i32);
        if crate::ui_kit::slider(ui, "Lens flare", &mut self.lens_flare, 0.0..=1.2, &lf_lbl) {
            self.force_redraw = true;
        }
        let mut lux_on = crate::render::lux_heatmap_enabled();
        if ui.checkbox(&mut lux_on, crate::i18n::tr(self.lang, "Lux Heatmap")).on_hover_text(crate::i18n::tr(self.lang, "Estimated lux — assumed parameters, verify with datasheet")).changed() {
            crate::render::set_lux_heatmap_enabled(lux_on);
            self.force_redraw = true;
        }
        ui.separator();
        self.stage_visual_controls(ui);
        ui.separator();
        ui.checkbox(&mut self.stage_popout, "Pop-out 3D window").on_hover_text("Open a detachable live 3D Stage window");
        ui.checkbox(&mut self.stage_popout_pin, "Always on top").on_hover_text("Keep the detached 3D Stage window floating above other windows");
        ui.checkbox(&mut self.stage_second_screen, "2nd Screen Fullscreen").on_hover_text("Display live 3D Stage fullscreen on an external display");
        ui.separator();
        if ui.button("Export client stage…").clicked() { ui.close_menu(); self.ask_file(FileAction::Client); }
    }

    /// Compact tone-map, exposure, haze-detail and shadow controls for the 3D Stage.
    /// Every change marks the show dirty (the values persist in `.lumora`) and forces a redraw.
    pub(crate) fn stage_visual_controls(&mut self, ui: &mut Ui) {
        use crate::i18n::tr;
        let lang = self.lang;
        let chip_row = |ui: &mut Ui, label: &str, chips: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(13.).color(INK));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    chips(ui);
                });
            });
        };
        let mut tone = self.show.stage.tone_map;
        chip_row(ui, tr(lang, "Tone map"), &mut |ui| {
            // Right-to-left: the last chip drawn sits leftmost.
            for (mode, label, tip) in [
                (ToneMapMode::Aces, "ACES", tr(lang, "ACES filmic contrast; saturated LED colors may shift hue")),
                (ToneMapMode::Agx, "AgX", tr(lang, "AgX keeps saturated stage LED colors true")),
            ] {
                if crate::ui_kit::chip(ui, label, tone == mode, Some(ACCENT)).on_hover_text(tip).clicked() {
                    tone = mode;
                }
            }
        });
        if tone != self.show.stage.tone_map {
            self.show.stage.tone_map = tone;
            self.force_redraw = true;
            self.dirty = true;
        }
        let exp_lbl = exposure_label(self.show.stage.exposure);
        if crate::ui_kit::slider(ui, tr(lang, "Exposure"), &mut self.show.stage.exposure, -2.0..=2.0, &exp_lbl) {
            self.force_redraw = true;
            self.dirty = true;
        }
        let hz_lbl = format!("{:.0}%", self.show.stage.haze_turbulence * 100.);
        if crate::ui_kit::slider(ui, tr(lang, "Haze detail"), &mut self.show.stage.haze_turbulence, 0.0..=1.5, &hz_lbl) {
            self.force_redraw = true;
            self.dirty = true;
        }
        let mut shadows = self.show.stage.shadow_quality;
        chip_row(ui, tr(lang, "Shadows"), &mut |ui| {
            for (quality, label, tip) in [
                (ShadowQuality::High, tr(lang, "High"), tr(lang, "64×64 PCF soft shadows (16 beams)")),
                (ShadowQuality::Standard, tr(lang, "Standard"), tr(lang, "32×32 shadows (8 beams)")),
            ] {
                if crate::ui_kit::chip(ui, label, shadows == quality, Some(ACCENT)).on_hover_text(tip).clicked() {
                    shadows = quality;
                }
            }
        });
        if shadows != self.show.stage.shadow_quality {
            self.show.stage.shadow_quality = shadows;
            self.force_redraw = true;
            self.dirty = true;
        }
    }

    pub(crate) fn stage_3d_canvas(&mut self, ui: &mut Ui, size: Vec2) {
        self.stage_canvas(ui, size, false);
    }

    pub(crate) fn song_stage(&mut self, ui: &mut Ui) {
        let avail=ui.available_size();
        let width=avail.x.min(avail.y*16./9.).max(16.);
        let saved=(self.camera,self.grid);
        self.camera=crate::render::Camera::audience(&self.show.stage);
        if self.tc.overhead {self.camera.pitch=0.46;}
        self.grid=false;
        ui.vertical_centered(|ui|self.stage_canvas(ui,vec2(width,width*9./16.),true));
        (self.camera,self.grid)=saved;
    }

    fn stage_canvas(&mut self, ui: &mut Ui, size: Vec2, monitor:bool) {
        let ctx = ui.ctx().clone();
        let (r, res) = ui.allocate_exact_size(size, if monitor {Sense::hover()} else {Sense::click_and_drag()});
        let scale = ctx.pixels_per_point().min([1., 1., 1.25, 2.][self.quality]);
        let max_width=crate::render::PREVIEW_WIDTH[self.quality] as f32;
        let navigating = res.dragged() && (self.tool == 0 || res.dragged_by(PointerButton::Secondary)
            || res.dragged_by(PointerButton::Middle) || ctx.input(|i| i.modifiers.shift || i.modifiers.command));
        let zooming = res.hovered() && ctx.input(|i| (i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.25).abs() > 0.01);
        let animating = self.is_animating();
        let active_motion = animating || navigating || zooming;
        if !active_motion {
            if self.drs_level != 0 { self.force_redraw = true; }
            self.drs_level = 0;
            self.drs_hold = 0;
        }
        let painter = ui.painter_at(r);
        if !monitor {
            let prev_looks = self.preview_looks();
            if !prev_looks.is_empty() {
                self.live = prev_looks;
            }
        }
        if self.use_gpu && self.gpu.is_some() {
            let ppp = ctx.pixels_per_point().min([1., 1., 1.5, 2.][self.quality]);
            let gw = ((size.x * ppp).round() as usize).clamp(16, 4096);
            let gh = ((size.y * ppp).round() as usize).clamp(16, 4096);
            let (gw,gh)=crate::render::preview_size(gw,gh,self.quality);
            let input = self.gpu_frame(gw, gh);
            if let Some(gpu) = self.gpu.clone() {
                painter.add(crate::rehearsal::stage_callback(r,gpu,input));
            }
        } else {
            let drs_scale = [1.0, 0.85, 0.72, 0.60][self.drs_level];
            let ratio = (max_width / size.x.max(1.)).min(scale).min((max_width * 0.8) / size.y.max(1.));
            let ratio = if navigating || zooming { ratio * 0.7 } else { ratio * drs_scale };
            let w = (size.x * ratio).max(16.) as usize;
            let h = (size.y * ratio).max(16.) as usize;
            let fast_haze = self.drs_level >= 1 || navigating || zooming || self.quality <= 1;
            if let Some(ms) = self.texture_with_options(&ctx, w, h, fast_haze) {
                if active_motion {
                    self.render_ema_ms = self.render_ema_ms * 0.75 + ms * 0.25;
                    let budget = 1000.0 / self.preview_fps() as f32 * 0.65;
                    if self.render_ema_ms > budget * 1.15 {
                        self.drs_hold = self.drs_hold.saturating_add(1);
                        if self.drs_hold >= 3 && self.drs_level < 3 { self.drs_level += 1; self.drs_hold = 0; }
                    } else if self.render_ema_ms < budget * 0.55 {
                        self.drs_hold = self.drs_hold.saturating_add(1);
                        if self.drs_hold >= 16 && self.drs_level > 0 { self.drs_level -= 1; self.drs_hold = 0; }
                    } else {
                        self.drs_hold = 0;
                    }
                }
            }
            if let Some(t) = &self.tex { painter.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE); }
        }
        painter.rect_stroke(r.shrink(0.5), RADIUS, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
        if monitor {return;}
        let screen = |p: [f32; 2]| r.min + vec2(p[0] * r.width(), p[1] * r.height());
        if let Some(frame) = &self.stage_frame {
            for f in &self.show.fixtures {
                if let Some(p) = frame.projection.screen(f.pos) {
                    let xy = screen(p);
                    let selected = self.sel.contains(&f.id);
                    if selected {
                        let s = 9.;
                        let l = 4.;
                        for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                            let a = xy + vec2(x * s, y * s);
                            painter.line_segment([a, a - vec2(x * l, 0.)], Stroke::new(1.5_f32, INFO));
                            painter.line_segment([a, a - vec2(0., y * l)], Stroke::new(1.5_f32, INFO));
                        }
                    }
                    if self.labels { painter.text(xy + vec2(0., 12.), Align2::CENTER_TOP, &f.name, FontId::proportional(10.), INK); }
                }
            }
            if let Some(o) = self.object.and_then(|id| self.show.stage.objects.iter().find(|o| o.id == id)) {
                if let Some(p) = frame.projection.screen(o.pos) {
                    let at = screen(p);
                    painter.circle_stroke(at, 9., Stroke::new(1.5_f32, ACCENT));
                    painter.text(at + vec2(12., -2.), Align2::LEFT_CENTER, &o.name, FontId::proportional(12.), INK);
                }
            }
        }
        let draw_hud_tag = |rect: Rect, border: Color32| {
            let cr = CornerRadius::same(5);
            painter.rect_filled(rect, cr, PANEL.gamma_multiply_u8(235));
            painter.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1_f32, border), StrokeKind::Inside);
        };
        let tl = r.min + vec2(15., 12.);
        let title_sub = if !self.sel.is_empty() {
            format!("3D stage · {} selected", self.sel.len())
        } else if self.work_light > 0.25 {
            format!("3D stage · Work light {}%", (self.work_light * 100.).round() as i32)
        } else {
            "3D stage".into()
        };
        let title_font = FontId::proportional(18.5);
        let sub_font = FontId::proportional(11.);
        let cam_reserve = if size.x > 490. { 280. } else if size.x > 400. { 238. } else { 16. };
        let title_clip_r = Rect::from_min_max(
            r.min + vec2(10., 8.),
            pos2((r.right() - cam_reserve).max(r.left() + 120.), r.top() + 58.),
        );
        let title_painter = painter.with_clip_rect(title_clip_r);
        let shadow = Color32::from_black_alpha(190);
        title_painter.text(tl + vec2(0., 1.), Align2::LEFT_TOP, &self.show.name, title_font.clone(), shadow);
        title_painter.text(tl, Align2::LEFT_TOP, &self.show.name, title_font, INK);
        title_painter.text(tl + vec2(0., 23.), Align2::LEFT_TOP, &title_sub, sub_font.clone(), shadow);
        title_painter.text(tl + vec2(0., 22.), Align2::LEFT_TOP, title_sub, sub_font, MUTED);
        let center = r.left_bottom() + vec2(37., -32.);
        if let Some(f) = &self.stage_frame {
            if let Some(base) = f.projection.screen(self.camera.target) {
                for (a, c, t) in [(v(1., 0., 0.), ALERT, "X"), (v(0., 1., 0.), OK, "Y"), (v(0., 0., 1.), INFO, "Z")] {
                    if let Some(q) = f.projection.screen(self.camera.target + a) {
                        let delta = screen(q) - screen(base);
                        let end = center + delta.normalized() * 17.;
                        painter.line_segment([center, end], Stroke::new(1.5_f32, c));
                        painter.text(end + delta.normalized() * 5., Align2::CENTER_CENTER, t, FontId::monospace(9.), c);
                    }
                }
            }
        }
        let hint = match self.tool {
            1 => "Drag to move  ·  X/Y/Z axis lock  ·  Option-drag height  ·  Arrows nudge",
            2 => "Click or drag stage to aim selected moving fixtures",
            3 => "Drag to rotate  ·  X/Y/Z axis lock  ·  Option-drag tilt",
            4 => "Drag rectangle to box-select fixtures  ·  Shift adds to selection",
            _ => "Drag to orbit  ·  Shift-drag to pan  ·  Option-drag box select  ·  Scroll zoom",
        };
        if size.x > 400. {
            let hint = if size.x < 485. { hint.split("  ·  ").next().unwrap_or(hint) } else { hint };
            let hint_font = FontId::proportional(11.5);
            let hint_pos = r.right_bottom() - vec2(14., 11.);
            painter.text(hint_pos + vec2(0., 1.), Align2::RIGHT_BOTTOM, hint, hint_font.clone(), Color32::from_black_alpha(180));
            painter.text(hint_pos, Align2::RIGHT_BOTTOM, hint, hint_font, MUTED);
        }
        if size.x > 400. {
            let views: &[(usize, &str, f32, &str)] = if size.x > 490. {
                &[
                    (1, "Front", 46.0, "Front view (⌥1)"),
                    (0, "3/4", 38.0, "3/4 Perspective (⌥2)"),
                    (2, "Top", 38.0, "Top plan view (⌥3)"),
                    (3, "Side", 42.0, "Side view (⌥4)"),
                    (4, "Back", 42.0, "Back / Upstage view (⌥5)"),
                    (99, "Focus", 46.0, "Focus camera on selected fixtures (Shift+F)"),
                ]
            } else {
                &[
                    (1, "Front", 46.0, "Front view (⌥1)"),
                    (0, "3/4", 38.0, "3/4 Perspective (⌥2)"),
                    (2, "Top", 38.0, "Top plan view (⌥3)"),
                    (3, "Side", 42.0, "Side view (⌥4)"),
                    (99, "Focus", 46.0, "Focus camera on selected fixtures (Shift+F)"),
                ]
            };
            let inner_pad = 2.0_f32;
            let total_w: f32 = views.iter().map(|v| v.2).sum::<f32>() + inner_pad * 2.0;
            let cap_rect = Rect::from_min_size(pos2(r.right() - total_w - 12., r.top() + 12.), vec2(total_w, 26.));
            let track_cr = CornerRadius::same(5);
            let thumb_cr = CornerRadius::same(4);
            painter.rect_filled(cap_rect, track_cr, PANEL.gamma_multiply_u8(232));
            painter.rect_stroke(cap_rect.shrink(0.5), track_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);

            let mut x = cap_rect.left() + inner_pad;
            let mut seg_rects = Vec::with_capacity(views.len());
            let mut seg_resps = Vec::with_capacity(views.len());
            for (idx, &(preset, label, sw, tip)) in views.iter().enumerate() {
                let sr = Rect::from_min_size(pos2(x, cap_rect.top() + inner_pad), vec2(sw, 26. - inner_pad * 2.0));
                let mut resp = ui.interact(sr, ui.id().with(("cam_preset_seg", idx)), Sense::click());
                if preset == 99 {
                    resp = resp.on_hover_text(tip);
                    if resp.clicked() { self.focus_selected_smooth(); }
                } else {
                    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, self.camera.preset == preset, label));
                    resp = resp.on_hover_text(tip);
                    if resp.clicked() { self.set_camera_view(preset); }
                }
                seg_rects.push(sr);
                seg_resps.push(resp);
                x += sw;
            }
            for (idx, &(preset, label, _, _)) in views.iter().enumerate() {
                let sr = seg_rects[idx];
                let on = preset != 99 && self.camera.preset == preset;
                let hov = seg_resps[idx].hovered();
                if on {
                    painter.rect_filled(sr, thumb_cr, ACCENT);
                } else if hov {
                    painter.rect_filled(sr.shrink(0.5), thumb_cr, HOVER);
                }
                if idx + 1 < views.len() && !on && self.camera.preset != views[idx + 1].0 {
                    let dx = sr.right();
                    painter.line_segment([pos2(dx, sr.top() + 4.), pos2(dx, sr.bottom() - 4.)], Stroke::new(1_f32, EDGE));
                }
                painter.text(sr.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.5), if on { ON_ACCENT } else if hov { INK } else { MUTED });
            }
        }

        // Hover inspection & Aim target reticle
        self.stage_hover_id = None;
        self.aim_preview = None;
        let mut hover_world: Option<V> = None;
        if res.hovered() && !res.dragged() {
            if let Some(hp) = res.hover_pos() {
                let fx = ((hp.x - r.left()) / r.width()).clamp(0.0, 1.0);
                let fy = ((hp.y - r.top()) / r.height()).clamp(0.0, 1.0);
                if crate::render::lux_heatmap_enabled() {
                    hover_world = self.stage_frame.as_ref().and_then(|f| f.projection.aim_point(fx, fy, &self.show.stage));
                }
                if self.tool == 2 && !self.sel.is_empty() {
                    if let Some(target) = self.stage_frame.as_ref().and_then(|f| f.projection.aim_point(fx, fy, &self.show.stage)) {
                        self.aim_preview = Some(target);
                    }
                } else if let Some(hid) = self.stage_frame.as_ref().and_then(|f| f.pick(fx, fy, &self.show.fixtures)) {
                    self.stage_hover_id = Some(hid);
                }
            }
        }
        if crate::render::lux_heatmap_enabled() {
            let disclaimer = crate::i18n::tr(self.lang, "Estimated lux — assumed parameters, verify with datasheet");
            let disc_w = (disclaimer.chars().count() as f32 * 5.8 + 20.).clamp(240., (r.width() - 16.).max(240.));
            let disc_r = Rect::from_min_size(pos2(r.right() - disc_w - 10., r.top() + 8.), vec2(disc_w, 22.));
            draw_hud_tag(disc_r, ACCENT);
            painter.text(disc_r.center(), Align2::CENTER_CENTER, disclaimer, FontId::proportional(10.5), ACCENT_HI);
            if let Some(pt) = hover_world {
                let lux = crate::render::eval_hover_lux(pt, crate::model::v(0., 1., 0.));
                let lx_tip = format!("{lux:.0} lx @ ({:.1}, {:.1} m)", pt.x, pt.z);
                let lx_w = (lx_tip.chars().count() as f32 * 6.5 + 18.).clamp(140., 260.);
                let lx_r = Rect::from_min_size(pos2(r.right() - lx_w - 10., r.top() + 34.), vec2(lx_w, 22.));
                draw_hud_tag(lx_r, EDGE_HI);
                painter.text(lx_r.center(), Align2::CENTER_CENTER, lx_tip, FontId::monospace(10.5), INK);
            }
        }
        if let Some(hid) = self.stage_hover_id {
            if let Some(frame) = &self.stage_frame {
                if let Some(f) = self.show.fixture(hid) {
                    if let Some(p) = frame.projection.screen(f.pos) {
                        let xy = screen(p);
                        if !self.sel.contains(&hid) {
                            painter.circle_stroke(xy, 10., Stroke::new(1.5_f32, ACCENT_HI));
                        }
                        let dim = self.live.get(&hid).map_or(f.home.dim, |l| l.dim);
                        let tip = format!("{}  ·  U{}.{:03}  ·  {:.0}%", f.name, f.universe, f.address, dim * 100.);
                        let tip_w = (tip.chars().count() as f32 * 6.5 + 18.).clamp(120., 320.);
                        let tip_r = Rect::from_min_size(pos2(r.left() + 68., r.bottom() - 34.), vec2(tip_w, 22.));
                        draw_hud_tag(tip_r, EDGE_HI);
                        painter.text(tip_r.center(), Align2::CENTER_CENTER, tip, FontId::monospace(10.5), INK);
                    }
                } else if let Some(o) = self.show.stage.objects.iter().find(|o| o.id == hid) {
                    if let Some(p) = frame.projection.screen(o.pos) {
                        let xy = screen(p);
                        if self.object != Some(hid) {
                            painter.circle_stroke(xy, 10., Stroke::new(1.5_f32, ACCENT_HI));
                        }
                        let tip = format!("{} ({})  ·  {:.1}×{:.1}×{:.1} m", o.name, o.kind, o.size.x, o.size.y, o.size.z);
                        let tip_w = (tip.chars().count() as f32 * 6.5 + 18.).clamp(140., 340.);
                        let tip_r = Rect::from_min_size(pos2(r.left() + 68., r.bottom() - 34.), vec2(tip_w, 22.));
                        draw_hud_tag(tip_r, EDGE_HI);
                        painter.text(tip_r.center(), Align2::CENTER_CENTER, tip, FontId::monospace(10.5), INK);
                    }
                }
            }
        }

        // Live 3D Aim Reticle & beam preview guides
        if let Some(target) = self.aim_preview {
            if let Some(frame) = &self.stage_frame {
                if let Some(tp) = frame.projection.screen(target) {
                    let c = screen(tp);
                    for &fid in &self.sel {
                        if let Some(f) = self.show.fixture(fid) {
                            if let Some(fp) = frame.projection.screen(f.pos) {
                                painter.line_segment([screen(fp), c], Stroke::new(1.0_f32, INFO.gamma_multiply_u8(85)));
                            }
                        }
                    }
                    painter.circle_stroke(c, 11., Stroke::new(1.5_f32, INFO));
                    painter.line_segment([c - vec2(15., 0.), c - vec2(4., 0.)], Stroke::new(1.5_f32, INFO));
                    painter.line_segment([c + vec2(4., 0.), c + vec2(15., 0.)], Stroke::new(1.5_f32, INFO));
                    painter.line_segment([c - vec2(0., 15.), c - vec2(0., 4.)], Stroke::new(1.5_f32, INFO));
                    painter.line_segment([c + vec2(0., 4.), c + vec2(0., 15.)], Stroke::new(1.5_f32, INFO));
                    let lbl = format!("Aim ({:.2}, {:.2}, {:.2})", target.x, target.y, target.z);
                    let lr = Rect::from_min_size(c + vec2(14., -24.), vec2(152., 20.));
                    draw_hud_tag(lr, INFO);
                    painter.text(lr.center(), Align2::CENTER_CENTER, lbl, FontId::monospace(10.), INFO);
                }
            }
        }

        // 3D Move/Rotate Axis Gizmo & Height Drop-line
        let mut gizmo_axes: Vec<(u8, Pos2, Pos2)> = Vec::new();
        let mut pivot_world: Option<V> = None;
        if (self.tool == 1 || self.tool == 3) && (!self.sel.is_empty() || self.object.is_some()) {
            let mut sum = V::default();
            let mut cnt = 0usize;
            for f in &self.show.fixtures {
                if self.sel.contains(&f.id) { sum = sum + f.pos; cnt += 1; }
            }
            if cnt == 0 {
                if let Some(o) = self.object.and_then(|id| self.show.stage.objects.iter().find(|o| o.id == id)) {
                    sum = o.pos; cnt = 1;
                }
            }
            if cnt > 0 {
                pivot_world = Some(sum * (1.0 / cnt as f32));
            }
        }
        if let (Some(pivot), Some(frame)) = (pivot_world, &self.stage_frame) {
            if let Some(p0) = frame.projection.screen(pivot) {
                let s0 = screen(p0);
                // Vertical drop-line to stage deck or ground
                let on_deck = self.show.stage.platform
                    && pivot.x.abs() <= self.show.stage.width * 0.5
                    && pivot.z.abs() <= self.show.stage.depth * 0.5;
                let floor_y = if on_deck { self.show.stage.height } else { 0.0 };
                if (pivot.y - floor_y).abs() > 0.06 {
                    if let Some(pf) = frame.projection.screen(v(pivot.x, floor_y, pivot.z)) {
                        let sf = screen(pf);
                        let drop_col = MUTED.gamma_multiply_u8(135);
                        let segs = ((sf - s0).length() / 7.0).clamp(2.0, 28.0) as usize;
                        for k in (0..segs).step_by(2) {
                            let a = s0.lerp(sf, k as f32 / segs as f32);
                            let b = s0.lerp(sf, (k + 1).min(segs) as f32 / segs as f32);
                            painter.line_segment([a, b], Stroke::new(1.2_f32, drop_col));
                        }
                        painter.circle_stroke(sf, 4.0, Stroke::new(1.2_f32, drop_col));
                    }
                }
                let arm_len = (self.camera.distance * 0.11).clamp(0.45, 2.4);
                for (ax, dir, base_col, lbl) in [
                    (0u8, v(arm_len, 0., 0.), ALERT, "X"),
                    (1u8, v(0., arm_len, 0.), OK, "Y"),
                    (2u8, v(0., 0., arm_len), INFO, "Z"),
                ] {
                    if let Some(pa) = frame.projection.screen(pivot + dir) {
                        let sa = screen(pa);
                        let locked_this = self.axis_lock == Some(ax);
                        let dimmed = self.axis_lock.is_some() && !locked_this;
                        let col = if dimmed { base_col.gamma_multiply_u8(70) } else { base_col };
                        let thick = if locked_this { 3.2_f32 } else { 2.0_f32 };
                        painter.line_segment([s0, sa], Stroke::new(thick, col));
                        painter.circle_filled(sa, if locked_this { 5.0 } else { 3.8 }, col);
                        painter.text(sa + (sa - s0).normalized() * 10., Align2::CENTER_CENTER, lbl, FontId::monospace(10.), col);
                        gizmo_axes.push((ax, s0, sa));
                    }
                }
                painter.circle_filled(s0, 3.5, INK);
            }
        }

        if res.hovered() {
            let d = ctx.input(|i| i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.25);
            if d.abs() > 0.01 { self.cam_goal = None; self.camera.zoom(d, &self.show.stage); }
        }
        if let Some(mouse) = res.interact_pointer_pos() {
            let fx = (mouse.x - r.left()) / r.width();
            let fy = (mouse.y - r.top()) / r.height();
            let delta = res.drag_delta();
            let multi = ctx.input(|i| i.modifiers.shift || i.modifiers.command);
            let box_sel_active = self.tool == 4 || (self.tool == 0 && ctx.input(|i| i.modifiers.alt));
            if res.double_clicked() && self.tool == 0 {
                self.set_camera_view(0);
            } else if res.clicked() || (self.tool == 2 && res.dragged_by(PointerButton::Primary) && !multi) {
                if self.tool == 2 {
                    if let Some(target) = self.stage_frame.as_ref().and_then(|f| f.projection.aim_point(fx, fy, &self.show.stage)) {
                        let mut n = 0;
                        for id in self.sel.clone() {
                            let Some(f) = self.show.fixture(id).cloned() else { continue };
                            let prof = &self.show.profiles[f.profile];
                            let mut p = self.show.resolve_presets(id, self.base(id));
                            if prof.channels.iter().any(|x| x == "pan") {
                                (p.pan,p.tilt)=aim_program(&f,prof,p,target,prof.physics.longest_pan && res.clicked());
                                p.preset_pos = None;
                                self.show.programmer.insert(id, p);
                                n += 1;
                            }
                        }
                        self.force_redraw = true;
                        if res.clicked() { self.notify(format!("Aimed {n} moving fixtures."), false); }
                    }
                } else if let Some(id) = self.stage_frame.as_ref().and_then(|f| f.pick(fx, fy, &self.show.fixtures)) {
                    self.select(id, multi);
                }
            }
            if res.dragged_by(PointerButton::Secondary) || res.dragged_by(PointerButton::Middle) || (res.dragged() && multi && !box_sel_active) {
                self.cam_goal = None;
                self.camera.pan(delta.x, delta.y, r.height());
            } else if res.dragged_by(PointerButton::Primary) && box_sel_active {
                let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
                self.box_select = Some((origin, mouse));
            } else if res.dragged() && self.tool == 0 {
                self.cam_goal = None;
                self.camera.orbit(delta.x, delta.y);
            } else if res.dragged() && (self.tool == 1 || self.tool == 3) {
                let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
                if self.transform_drag.is_none() {
                    // Check if drag started near a gizmo axis handle to auto-lock that axis
                    let hit_axis = gizmo_axes.iter().find_map(|&(ax, _, sa)| {
                        (sa.distance(origin) <= 16.0).then_some(ax)
                    });
                    if let Some(ax) = hit_axis {
                        self.axis_lock = Some(ax);
                    } else if let Some(id) = self.stage_frame.as_ref().and_then(|f| f.pick((origin.x - r.left()) / r.width(), (origin.y - r.top()) / r.height(), &self.show.fixtures)) {
                        if !self.sel.contains(&id) && self.object != Some(id) { self.select(id, false); }
                    }
                    let mut poses: Vec<_> = self.show.fixtures.iter().filter(|f| self.sel.contains(&f.id)).map(|f| (f.id, f.pos, f.rot)).collect();
                    let obj_ids = self.selected_object_ids();
                    for o in &self.show.stage.objects {
                        if obj_ids.contains(&o.id) && !o.surface.locked {
                            poses.push((o.id, o.pos, o.rot));
                        }
                    }
                    self.transform_drag = Some((origin, poses));
                }
                if let Some((start, poses)) = self.transform_drag.clone() {
                    if let Some((_, base, _)) = poses.first() {
                        let total = mouse - start;
                        let rotate = self.tool == 3;
                        let vertical = ctx.input(|i| i.modifiers.alt) || self.axis_lock == Some(1);
                        let step = if rotate { 15. } else { self.stage_snap };
                        let snap = |v: f32| if step > 0. { (v / step).round() * step } else { v };
                        let pj = self.stage_frame.as_ref().map(|f| f.projection);
                        let mut displacement = if rotate {
                            if vertical { v(snap(total.y * 0.5), 0., 0.) } else { v(0., snap(total.x * 0.5), 0.) }
                        } else if vertical {
                            v(0., snap(-total.y * self.camera.distance * 0.93 / r.height()), 0.)
                        } else if let Some((a, b)) = pj.and_then(|p| Some((p.plane((start.x - r.left()) / r.width(), (start.y - r.top()) / r.height(), base.y)?, p.plane(fx, fy, base.y)?))) {
                            v(snap(b.x - a.x), 0., snap(b.z - a.z))
                        } else {
                            V::default()
                        };
                        if !rotate {
                            match self.axis_lock {
                                Some(0) => { displacement.y = 0.; displacement.z = 0.; }
                                Some(1) => { displacement.x = 0.; displacement.z = 0.; }
                                Some(2) => { displacement.x = 0.; displacement.y = 0.; }
                                _ => {}
                            }
                        }
                        if !rotate && !ctx.input(|i| i.modifiers.alt) && self.sel.is_empty() {
                            if let Some(&(lead_id, lead_pos, _)) = poses.first() {
                                let raw = lead_pos + displacement;
                                let snapped = crate::stage_tools::magnetic_snap_object(&self.show.stage, lead_id, raw);
                                displacement = snapped - lead_pos;
                            }
                        }
                        for (id, pos, rot) in poses { self.transform_selection(id, if rotate { rot + displacement } else { pos + displacement }, rotate); }
                        let hud_txt = if rotate {
                            format!("Rotate  Δ({:.0}°, {:.0}°, {:.0}°)", displacement.x, displacement.y, displacement.z)
                        } else {
                            let snap_lbl = if self.stage_snap == 0. { "Free".into() } else { format!("{}cm", (self.stage_snap * 100.).round()) };
                            format!("Move  Δ({:+.2}, {:+.2}, {:+.2}) m  [{}]", displacement.x, displacement.y, displacement.z, snap_lbl)
                        };
                        let hud_r = Rect::from_center_size(pos2(r.center().x, r.bottom() - 22.), vec2(276., 22.));
                        crate::ui_kit::hud_pill(&painter, hud_r, PANEL.gamma_multiply_u8(225), ACCENT_EDGE);
                        painter.text(hud_r.center(), Align2::CENTER_CENTER, hud_txt, FontId::monospace(10.5), ACCENT_HI);
                    }
                }
            }
        }
        if let Some((a, b)) = self.box_select {
            let rect = Rect::from_two_pos(a, b).intersect(r);
            painter.rect_filled(rect, 2.0, ACCENT.gamma_multiply_u8(34));
            painter.rect_stroke(rect, 2.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
            if let Some(frame) = &self.stage_frame {
                let count = self.show.fixtures.iter().filter(|f| {
                    frame.projection.screen(f.pos).is_some_and(|p| rect.contains(screen(p)))
                }).count();
                if count > 0 {
                    let badge_r = Rect::from_min_size(rect.right_bottom() + vec2(-68., 4.), vec2(68., 18.));
                    crate::ui_kit::hud_pill(&painter, badge_r, PANEL.gamma_multiply_u8(225), ACCENT_EDGE);
                    painter.text(badge_r.center(), Align2::CENTER_CENTER, format!("{count} fix"), FontId::monospace(10.), ACCENT_HI);
                }
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.transform_drag = None;
            if let Some((a, b)) = self.box_select.take() {
                let rect = Rect::from_two_pos(a, b).intersect(r);
                if rect.width() > 6. && rect.height() > 6. {
                    if let Some(frame) = &self.stage_frame {
                        let add = ctx.input(|i| i.modifiers.shift || i.modifiers.command);
                        if !add { self.sel.clear(); self.sel_order.clear(); }
                        for f in &self.show.fixtures {
                            if let Some(p) = frame.projection.screen(f.pos) {
                                if rect.contains(screen(p)) && self.sel.insert(f.id) {
                                    self.sel_order.push(f.id);
                                }
                            }
                        }
                        self.sync_sel_order();
                        if !self.sel.is_empty() {
                            self.object = None;
                            self.inspector = 0;
                            self.notify(format!("Selected {} fixture(s).", self.sel.len()), false);
                        }
                    }
                }
            }
        }
        let has_pyro = self.show.fixtures.iter().any(|f| self.show.is_pyro(f));
        let mut pills: Vec<(&str, Color32, Color32)> = Vec::new();
        if self.black { pills.push(("BLACKOUT", ALERT_FILL, Color32::WHITE)); }
        if self.blind { pills.push(("BLIND", INFO_TINT, INFO)); }
        if self.freeze.as_ref().is_some_and(|f| f.0) { pills.push(("FREEZE", ACCENT_TINT, ACCENT_HI)); }
        if has_pyro && !self.pyro_locked { pills.push(("PYRO ARMED", WARN_TINT, WARN)); }
        if !pills.is_empty() {
            let mut x = r.center_top().x - (pills.len() as f32 * 98.0 - 6.0) * 0.5;
            let cr = CornerRadius::same(5);
            for (text, bg_col, fg_col) in pills {
                let b_rect = Rect::from_min_size(pos2(x, r.top() + 12.), vec2(92., 24.));
                painter.rect_filled(b_rect, cr, bg_col.gamma_multiply_u8(235));
                painter.rect_stroke(b_rect.shrink(0.5), cr, Stroke::new(1_f32, fg_col), StrokeKind::Inside);
                painter.text(b_rect.center(), Align2::CENTER_CENTER, text, FontId::monospace(11.), fg_col);
                x += 98.;
            }
        }
    }

    pub fn inspector_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| { heading(ui, "Inspector"); });
        ui.add_space(2.);
        crate::ui_kit::segmented(
            ui,
            "inspector_section",
            &mut self.inspector,
            &[
                (0, "Fixtures", "Fixture programmer & transform"),
                (1, "Scenery", "Stage scenery & LED screens"),
                (2, "Stage", "Stage dimensions & exports"),
            ],
        );
        ui.add_space(4.);
        ScrollArea::vertical().id_salt("inspector_content").auto_shrink([false, false]).show(ui, |ui| {
            match self.inspector { 0 => self.fixture_inspector(ui), 1 => self.object_inspector(ui), _ => self.stage_inspector(ui) }
        });
    }

    pub fn fixture_inspector(&mut self, ui: &mut Ui) {
        let Some(id) = self.sel.first().copied() else {
            small(ui, "Select a fixture in the stage or patch a new one.");
            if crate::ui_kit::button(ui, "+ Patch fixtures", crate::ui_kit::Prominence::Primary).clicked() { self.patch_dialog(); }
            return;
        };
        let Some(f) = self.show.fixture(id).cloned() else { return };
        let profile = self.show.profiles[f.profile].clone();
        let live_rgb = self.live.get(&id).copied().unwrap_or(f.home).rendered_rgb();
        let end_addr = (f.address as usize + profile.channels.len().saturating_sub(1)).min(512);
        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8), ACCENT_TINT);
                icon(ui.painter(), r.center(), 19., "Fixture", if live_rgb.iter().copied().max().unwrap_or(0) > 12 { color(live_rgb) } else { ACCENT });
                ui.vertical(|ui| {
                    ui.label(RichText::new(if self.sel.len() == 1 { f.name.clone() } else { format!("{} fixtures selected", self.sel.len()) }).size(14.).strong());
                    small(ui, format!("U{} · {:03}–{:03}  ·  {}", f.universe, f.address, end_addr, profile.kind));
                });
            });
        });
        ui.add_space(4.);
        let sel_in_prog = self.sel.iter().any(|sid| self.show.programmer.contains_key(sid));
        let any_in_prog = !self.show.programmer.is_empty();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            let w = (ui.available_width() - 8.) / 3.;
            let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
            let active_only = self.store_active_only;
            for (label, dim, tip) in [("Full", 1.0, "Set dimmer to 100%"), ("50%", 0.5, "Set dimmer to 50%"), ("0%", 0.0, "Set dimmer to 0%")] {
                if ui.add(Button::new(RichText::new(label).size(11.5)).corner_radius(cr).min_size(vec2(w, 27.))).on_hover_text(tip).clicked() {
                    self.edit_lamps(|l| {
                        l.dim = dim;
                        if active_only { l.active_mask |= attr_mask::DIMMER; } else { l.active_mask = attr_mask::ALL; }
                    });
                }
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding.x = 3.;
            let w = (ui.available_width() - 12.) / 4.;
            let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
            if ui.add(Button::new(RichText::new("Locate").size(11.5)).corner_radius(cr).min_size(vec2(w, 27.))).on_hover_text("Full white at pan/tilt 0°").clicked() { self.locate_selected(); }
            if ui.add(Button::new(RichText::new("Home").size(11.5)).corner_radius(cr).min_size(vec2(w, 27.))).on_hover_text("Reset selected to home values").clicked() { self.home_selected(); }
            if ui.add(
                Button::new(RichText::new("Stop FX").size(11.5).color(WARN))
                    .fill(LIFT)
                    .stroke(Stroke::new(1_f32, EDGE))
                    .corner_radius(cr)
                    .min_size(vec2(w, 27.)),
            )
            .on_hover_text("Stop running FX on selected fixtures while keeping dimmer & position")
            .clicked()
            {
                self.stomp_fx();
            }
            let clear_btn = Button::new(RichText::new(if sel_in_prog { "Clear" } else { "Clear all" }).size(11.5).color(if any_in_prog { INFO } else { MUTED }))
                .fill(if any_in_prog { INFO_TINT } else { LIFT })
                .stroke(Stroke::new(1_f32, if any_in_prog { INFO } else { EDGE }))
                .corner_radius(cr)
                .min_size(vec2(w, 27.));
            if ui.add_enabled(any_in_prog, clear_btn).on_hover_text("Clear programmer overrides back to active scenes").clicked() {
                self.clear_programmer();
            }
        });
        ui.add_space(5.);
        crate::ui_kit::segmented(
            ui,
            "prog_attr_tab",
            &mut self.prog_tab,
            &[
                (0, "Quick", "Intensity, color, position & stored presets"),
                (1, "Pos", "Position presets & 2D pan/tilt pad"),
                (2, "Beam", "Zoom, strobe, gobo, prism & optics"),
                (3, "FX", "Effects, MAtricks & 3D transform"),
            ],
        );
        ui.add_space(6.);

        let old = self.base(id);
        let mut p = self.show.resolve_presets(id, old);
        let moves = profile.channels.iter().any(|c| c == "pan" || c == "tilt");
        match self.prog_tab {
            1 => {
                self.position_controls(ui, id, &f, &profile, p, moves);
            }
            2 => {
                crate::ui_kit::section(ui, "BEAM & OPTICS", |ui| self.beam_controls(ui, &profile, &mut p));
                self.extra_channels_controls(ui, &f, &profile, false);
            }
            3 => {
                crate::ui_kit::section(ui, "EFFECTS & MATRICKS", |ui| self.effects(ui, id));
                ui.add_space(6.);
                crate::ui_kit::section(ui, "3D TRANSFORM", |ui| self.fixture_transform_controls(ui, id));
            }
            _ => {
                let active_only = self.store_active_only;
                crate::ui_kit::section(ui, "INTENSITY & COLOR", |ui| {
                    if pct(ui, "Intensity", &mut p.dim) {
                        let d = p.dim;
                        self.edit_lamps(|l| {
                            l.dim = d;
                            if active_only { l.active_mask |= attr_mask::DIMMER; } else { l.active_mask = attr_mask::ALL; }
                        });
                    }
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.color_edit_button_srgb(&mut p.rgb).changed() {
                                let rgb = p.rgb;
                                self.edit_lamps(|l| {
                                    l.rgb = rgb;
                                    l.preset_color = None;
                                    if active_only { l.active_mask |= attr_mask::COLOR; } else { l.active_mask = attr_mask::ALL; }
                                });
                            }
                            ui.label(RichText::new(format!("#{:02X}{:02X}{:02X}", p.rgb[0], p.rgb[1], p.rgb[2])).monospace().size(11.).color(MUTED));
                        });
                    });
                    ui.add_space(2.);
                    ui.horizontal(|ui| {
                        for c in [[232, 240, 251], [255, 170, 87], [241, 93, 127], [166, 103, 250], [77, 147, 255], [77, 223, 221], [132, 225, 131]] {
                            let (r, res) = ui.allocate_exact_size(vec2(21., 18.), Sense::click());
                            ui.painter().rect_filled(r, RADIUS, color(c));
                            if p.rgb == c { ui.painter().rect_stroke(r, RADIUS, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Outside); }
                            if res.clicked() {
                                self.edit_lamps(|l| {
                                    l.rgb = c;
                                    l.preset_color = None;
                                    if active_only { l.active_mask |= attr_mask::COLOR; } else { l.active_mask = attr_mask::ALL; }
                                });
                            }
                        }
                    });
                    ui.add_space(3.);
                    let cto_k = (8000.0 - (p.cto as f32 / 255.0) * 5300.0).round() as i32;
                    let mut cto_val = p.cto;
                    if level(ui, "CTO (2700K–8000K)", &mut cto_val, 0..=255, format!("{cto_k}K")) {
                        p.cto = cto_val;
                        self.edit_lamps(|l| {
                            l.cto = cto_val;
                            if active_only { l.active_mask |= attr_mask::COLOR; } else { l.active_mask = attr_mask::ALL; }
                        });
                    }
                });
                if !self.show.presets.is_empty() {
                    ui.add_space(5.);
                    crate::ui_kit::section(ui, "SAVED PRESETS", |ui| {
                        let mut apply = None;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4., 4.);
                            for pr in &self.show.presets {
                                let active = p.preset_pos == Some(pr.id) || p.preset_color == Some(pr.id) || p.preset_beam == Some(pr.id);
                                let dot_col = if matches!(pr.kind, PresetKind::Color | PresetKind::All) {
                                    pr.universal.map_or(ACCENT, |u| color(u.rgb))
                                } else { INFO };
                                if crate::ui_kit::chip(ui, &pr.name, active, Some(dot_col)).clicked() { apply = Some(pr.id); }
                            }
                        });
                        if let Some(pid) = apply { self.apply_preset(pid); }
                    });
                }
                ui.add_space(5.);
                crate::ui_kit::disclosure(ui, "pos_disclosure", "Position", None, moves, |ui| {
                    self.position_controls(ui, id, &f, &profile, p, moves);
                });
                ui.add_space(3.);
                crate::ui_kit::disclosure(ui, "beam_disclosure", "Beam & optics", None, false, |ui| {
                    self.beam_controls(ui, &profile, &mut p);
                });
                self.extra_channels_controls(ui, &f, &profile, true);
                ui.add_space(3.);
                crate::ui_kit::disclosure(ui, "fx_transform_disclosure", "FX & Transform", None, false, |ui| {
                    self.effects(ui, id);
                    crate::ui_kit::divider(ui);
                    self.fixture_transform_controls(ui, id);
                });
            }
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if crate::ui_kit::button(ui, "Fixture list", crate::ui_kit::Prominence::Secondary).clicked() { self.go_to(Screen::Patch); }
            if crate::ui_kit::button(ui, "+ Patch", crate::ui_kit::Prominence::Tonal).clicked() { self.patch_dialog(); }
        });
    }

    fn position_controls(&mut self, ui: &mut Ui, id: u32, f: &Fixture, profile: &Profile, p: Program, moves: bool) {
        if !moves {
            small(ui, "This fixture has no pan or tilt channels. Use the Move tool in Build → Stage to place it.");
            return;
        }
        match crate::position_presets::picker(ui) {
            crate::position_presets::PositionPresetAction::None => {}
            crate::position_presets::PositionPresetAction::Apply(pr, spread) => {
                self.apply_position_preset(pr, spread);
            }
            crate::position_presets::PositionPresetAction::SaveToPool(name) => {
                self.store_preset(PresetKind::Position, &name);
            }
        }
        crate::ui_kit::divider(ui);
        let mut others_ids: Vec<(f32, u32)> = self.sel.iter().copied()
            .filter(|o| *o != id)
            .filter_map(|o| self.show.fixture(o).filter(|x| x.profile == f.profile).map(|x| (x.pos.x, o)))
            .collect();
        others_ids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let others: Vec<(f32, f32)> = others_ids.into_iter()
            .map(|(_, o)| {
                let b = self.show.resolve_presets(o, self.base(o));
                (b.pan, b.tilt)
            })
            .collect();
        let fx_preview = (p.fx > 0).then_some(crate::position_pad::FxPadPreview {
            fx: p.fx,
            size: p.size,
            angle_deg: p.fx_angle,
            phase: (self.beat / p.beats.max(0.25)).rem_euclid(1.0),
        });
        let edit = crate::position_pad::position_pad_with_fx(ui, p.pan, p.tilt, profile.pan, profile.tilt, &others, fx_preview);
        if edit.changed() {
            self.edit_position(edit);
            if self.store_active_only {
                for &sid in &self.sel {
                    if let Some(pr) = self.show.programmer.get_mut(&sid) {
                        pr.active_mask |= attr_mask::POS;
                    }
                }
            }
        }
        CollapsingHeader::new("Align / Fan Spread").default_open(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                small(ui, "Align");
                let aligns = [
                    (crate::model::AlignMode::Off, "Off", "Symmetric fan (-1..+1)"),
                    (crate::model::AlignMode::Left, "<", "Anchor left (0..+1)"),
                    (crate::model::AlignMode::Right, ">", "Anchor right (-1..0)"),
                    (crate::model::AlignMode::CenterOut, "<>", "Center out"),
                    (crate::model::AlignMode::EdgesIn, "><", "Edges in"),
                ];
                crate::ui_kit::segmented_compact(ui, "align_mode_seg", &mut self.align_mode, &aligns);
            });
            ui.horizontal(|ui| {
                if crate::ui_kit::button(ui, "Pan ±30°", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.fan_selected_pan_tilt(30.0, 0.0);
                }
                if crate::ui_kit::button(ui, "Tilt ±20°", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.fan_selected_pan_tilt(0.0, 20.0);
                }
                if crate::ui_kit::button(ui, "Zoom Fan", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.fan_selected_zoom(0.0, 1.0);
                }
                if crate::ui_kit::button(ui, "Color Fan", crate::ui_kit::Prominence::Secondary)
                    .on_hover_text("Fan color gradient from Amber to Cyan across selected fixtures")
                    .clicked()
                {
                    self.fan_selected_color_gradient([255, 165, 36], [56, 224, 245]);
                }
            });
        });
    }

    fn extra_channels_controls(&mut self, ui: &mut Ui, f: &Fixture, profile: &Profile, collapsible: bool) {
        let extras: Vec<(usize, &String)> = profile.channels.iter().enumerate()
            .filter(|(_, a)| !matches!(a.as_str(), "red" | "redFine" | "green" | "greenFine" | "blue" | "blueFine" | "white" | "amber" | "uv" | "cyan" | "cyanFine" | "magenta" | "magentaFine" | "yellow" | "yellowFine" | "dimmer" | "dimmerFine" | "pan" | "tilt" | "panFine" | "tiltFine" | "zoom" | "zoomFine" | "strobe" | "shutter" | "gobo" | "goboRotation" | "goboRotationFine" | "prism" | "prismRotation" | "prismRotationFine" | "focus" | "focusFine" | "frost" | "iris" | "cto" | "ctc" | "speed" | "blade1" | "blade2" | "blade3" | "blade4" | "bladeRot" | "colorWheel"))
            .collect();
        if extras.is_empty() { return; }
        let draw_list = |ui: &mut Ui, sel: &std::collections::BTreeSet<u32>, fixtures: &mut Vec<Fixture>| {
            for (i, attr) in extras {
                let home = profile.defaults.get(i).copied().unwrap_or(0);
                let label = profile.labels.get(i).unwrap_or(attr);
                let mut value = f.channels.get(&i).copied().unwrap_or(home);
                ui.push_id(i, |ui| if ui.add(Slider::new(&mut value, 0..=255).text(label)).changed() {
                    for lamp in fixtures.iter_mut().filter(|lamp| sel.contains(&lamp.id) && lamp.profile == f.profile) {
                        if value == home { lamp.channels.remove(&i); } else { lamp.channels.insert(i, value); }
                    }
                });
            }
        };
        if collapsible {
            ui.add_space(3.);
            crate::ui_kit::disclosure(ui, "extra_channels_disc", "Additional channels", None, false, |ui| {
                draw_list(ui, &self.sel, &mut self.show.fixtures);
            });
        } else {
            ui.add_space(5.);
            crate::ui_kit::section(ui, "ADDITIONAL CHANNELS", |ui| {
                draw_list(ui, &self.sel, &mut self.show.fixtures);
            });
        }
    }

    fn fixture_transform_controls(&mut self, ui: &mut Ui, id: u32) {
        if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == id) {
            vector_fields(ui, "Position", &mut f.pos, " m", 0.05);
            crate::ui_kit::divider(ui);
            vector_fields(ui, "Mount rotation", &mut f.rot, "°", 1.);
            ui.add_space(2.);
            crate::ui_kit::switch(ui, &mut f.invert_pan, "Invert pan");
            crate::ui_kit::switch(ui, &mut f.invert_tilt, "Invert tilt");
        }
        if self.sel.len() >= 2 {
            crate::ui_kit::divider(ui);
            cap(ui, "ALIGN & DISTRIBUTE");
            ui.add_space(3.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                if ui.small_button("Align X").clicked() { self.align_selected(0); }
                if ui.small_button("Align Y").clicked() { self.align_selected(1); }
                if ui.small_button("Align Z").clicked() { self.align_selected(2); }
                if self.sel.len() >= 3 && ui.small_button("Dist X").clicked() { self.distribute_selected(0); }
                if self.sel.len() >= 3 && ui.small_button("Dist Z").clicked() { self.distribute_selected(2); }
                if ui.small_button("Mirror X").clicked() { self.mirror_selected_x(); }
            });
        }
        if !self.sel.is_empty() {
            ui.add_space(4.);
            if ui.small_button(crate::i18n::tr(self.lang, "Rig on Truss")).on_hover_text("Auto-rig selected fixtures onto the widest overhead truss").clicked() {
                self.rig_selected_on_truss();
            }
        }
    }

    fn beam_controls(&mut self, ui: &mut Ui, profile: &Profile, p: &mut Program) {
        use crate::optics::{self as op, GOBOS};
        let has = |a: &str| profile.channels.iter().any(|c| c == a);
        let o = op::optics(profile, p);
        let kind = op::kind(profile);
        small(ui, format!("{} · {:.1}° beam", match kind { op::Kind::Beam => "Beam", op::Kind::Moving => "Moving head", op::Kind::Scanner => "Scanner", op::Kind::ParCan => "Conventional", op::Kind::Par => "PAR / wash" }, op::spread(kind, &o).to_degrees()));
        let active_only = self.store_active_only;
        if has("zoom") && pct(ui, "Zoom", &mut p.zoom) {
            let z = p.zoom;
            self.edit_lamps(|l| {
                l.zoom = z;
                if active_only { l.active_mask |= attr_mask::BEAM; } else { l.active_mask = attr_mask::ALL; }
            });
        }
        {
            let mut iris_val = p.iris;
            let iris_pct = (iris_val as f32 / 255.0 * 100.0).round() as i32;
            if level(ui, "Iris", &mut iris_val, 0..=255, format!("{iris_pct}%")) {
                p.iris = iris_val;
                self.edit_lamps(|l| {
                    l.iris = iris_val;
                    if active_only { l.active_mask |= attr_mask::BEAM; } else { l.active_mask = attr_mask::ALL; }
                });
            }
        }
        {
            let mut cto_val = p.cto;
            let cto_k = (8000.0 - (cto_val as f32 / 255.0) * 5300.0).round() as i32;
            if level(ui, "CTO (2700K–8000K)", &mut cto_val, 0..=255, format!("{cto_k}K")) {
                p.cto = cto_val;
                self.edit_lamps(|l| {
                    l.cto = cto_val;
                    if active_only { l.active_mask |= attr_mask::COLOR; } else { l.active_mask = attr_mask::ALL; }
                });
            }
        }
        {
            let mut value=p.ctb;
            if level(ui,"CTB",&mut value,0..=255,format!("{:.0}%",p.ctb as f32/2.55)){
                p.ctb=value;
                self.edit_lamps(|l|{
                    l.ctb=value;l.preset_color=None;
                    if active_only{l.active_mask|=attr_mask::COLOR;}else{l.active_mask=attr_mask::ALL;}
                });
            }
            if has("animation"){
                let mut value=p.animation;
                let text=match value{0=>"Open".to_owned(),128=>"Static".to_owned(),v=>format!("{:+}",v as i16-128)};
                if level(ui,"Animation wheel",&mut value,0..=255,text){
                    p.animation=value;
                    self.edit_lamps(|l|{
                        l.animation=value;l.preset_beam=None;
                        if active_only{l.active_mask|=attr_mask::BEAM;}else{l.active_mask=attr_mask::ALL;}
                    });
                }
            }
            let mut spd_val = p.pt_speed;
            let fastest=if profile.physics.reversed_speed{255}else{0};
            let spd_lbl = if spd_val == fastest { "Max".into() } else { format!("{spd_val}") };
            if level(ui, "P/T Speed", &mut spd_val, 0..=255, spd_lbl) {
                p.pt_speed = spd_val;
                self.edit_lamps(|l| {
                    l.pt_speed = spd_val;
                    if active_only { l.active_mask |= attr_mask::CONTROL; } else { l.active_mask = attr_mask::ALL; }
                });
            }
        }
        if pct(ui, "Strobe", &mut p.strobe) {
            let s = p.strobe;
            self.edit_lamps(|l| {
                l.strobe = s;
                if active_only { l.active_mask |= attr_mask::DIMMER; } else { l.active_mask = attr_mask::ALL; }
            });
        }
        if !profile.wheel.is_empty() {
            ui.label("Color wheel");
            ui.horizontal_wrapped(|ui| for (value, c) in profile.wheel.clone() {
                let (r, res) = ui.allocate_exact_size(vec2(20., 18.), Sense::click());
                ui.painter().rect_filled(r, RADIUS, Color32::from_rgb(c[0], c[1], c[2]));
                if p.rgb == c { ui.painter().rect_stroke(r, RADIUS, Stroke::new(2_f32, Color32::WHITE), StrokeKind::Outside); }
                if res.on_hover_text(format!("DMX {value}")).clicked() { p.rgb = c; self.edit_lamps(|l| l.rgb = c); }
            });
        }
        let generic = Profile { gobos: vec![], ..profile.clone() };
        let slots: Vec<(u8, Option<usize>, bool, bool)> = if !profile.gobos.is_empty() {
            profile.gobos.iter().map(|g| (((g.from as u16 + g.to as u16) / 2) as u8, op::gobo_index(&g.gobo).filter(|i| *i != 0), g.shake, g.gobo == "scroll")).collect()
        } else {
            std::iter::once((0u8, None, false, false)).chain((0..13u16).map(|i| { let value = (16 + 16 * i) as u8; (value, op::optics(&generic, &Program { gobo: value, ..*p }).gobo, false, false) })).collect()
        };
        if !has("gobo") && !has("prism") { small(ui, "No gobo wheel or prism on this model. Patch a spot or beam model for gobo and prism effects."); }
        if has("gobo") {
            ui.label("Gobo");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                for (value, shape, shake, scroll) in slots {
                    let (r, res) = ui.allocate_exact_size(vec2(30., 30.), Sense::click());
                    let selected = if profile.gobos.is_empty() { if shape.is_none() { p.gobo < 8 } else { o.gobo == shape } } else { profile.gobos.iter().any(|g| (g.from..=g.to).contains(&p.gobo) && ((g.from as u16 + g.to as u16) / 2) as u8 == value) };
                    let paint = ui.painter();
                    paint.rect_filled(r, RADIUS, if selected { ACCENT_TINT } else { LIFT });
                    let g = shape.unwrap_or(0);
                    if !scroll {
                        let custom = op::slot_image(profile, value);
                        let key = Id::new(("gobo icon", g, custom.map(|c| c.key())));
                        let texture = ui.ctx().data(|d| d.get_temp::<TextureHandle>(key)).unwrap_or_else(|| {
                            let samples = if let Some(mask) = custom.and_then(|c| c.mask()) {
                                (0..48 * 48).map(|i| mask.sample(((i % 48) as f32 + 0.5) / 48., ((i / 48) as f32 + 0.5) / 48.)).collect()
                            } else { op::preview(g, 48) };
                            let pixels = samples.into_iter().map(|a| Color32::from_white_alpha((255. * a) as u8)).collect();
                            let t = ui.ctx().load_texture(format!("Gobo {g}"), ColorImage { size: [48, 48], pixels }, TextureOptions::LINEAR);
                            ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
                            t
                        });
                        paint.image(texture.id(), r.shrink(4.), Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
                    } else {
                        paint.text(r.center(), Align2::CENTER_CENTER, "↻", FontId::proportional(15.), INFO);
                    }
                    if shake { paint.text(r.right_bottom() - vec2(3., 1.), Align2::RIGHT_BOTTOM, "~", FontId::proportional(12.), INFO); }
                    if selected { paint.rect_stroke(r, RADIUS, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside); }
                    let name = if scroll { "Scroll through all".to_string() } else { format!("{}{}", GOBOS[g].1, if shake { " · shake" } else { "" }) };
                    if res.on_hover_text(format!("{name} · DMX {value}")).clicked() { p.gobo = value; self.edit_lamps(|l| l.gobo = value); }
                }
            });
        }
        if has("goboRotation") && profile.physics.index_gobo{
            let mut raw=p.gobo_rot;
            if level(ui,"Gobo index",&mut raw,0..=255,format!("{:.1}°",p.gobo_rot as f32*360./255.)){
                p.gobo_rot=raw;
                self.edit_lamps(|l|{l.gobo_rot=raw;l.preset_beam=None;});
            }
        }else if has("goboRotation") {
            let mut speed = if p.gobo_rot < 10 { 0. } else { (p.gobo_rot as f32 - 128.) / 127. };
            let shown = if speed.abs() < 0.01 { "Stopped".into() } else { format!("{}{:.0}%", if speed < 0. { "◀ " } else { "▶ " }, speed.abs() * 100.) };
            if level(ui, "Gobo rotation", &mut speed, -1.0..=1., shown) {
                let byte = if speed.abs() < 0.01 { 0 } else { (128. + speed * 127.).round().clamp(10., 255.) as u8 };
                p.gobo_rot = byte;
                self.edit_lamps(|l| l.gobo_rot = byte);
            }
        }
        let mut prism_on = o.prism;
        if has("prism") {
            let on_value = profile.prism_on.first().map_or(128, |r| ((r[0] as u16 + r[1] as u16) / 2) as u8);
            if crate::ui_kit::switch(ui, &mut prism_on, "Prism").changed() {
                let v = if prism_on { on_value } else { 0 };
                p.prism = v;
                self.edit_lamps(|l| { l.prism = v; l.prism_sync = None; });
            }
            if prism_on {
                small(ui, "Prism layout · 3D preview");
                let mut rays = o.prism_rays;
                let shown = rays.to_string();
                if level(ui, "Beam count", &mut rays, 2..=16, shown) { self.edit_lamps(|l| l.prism_rays = Some(rays)); }
                let mut spread = o.prism_spread.to_degrees();
                let shown = format!("{spread:.1}°");
                if level(ui, "Beam separation", &mut spread, 0.5..=30., shown) { self.edit_lamps(|l| l.prism_spread = Some(spread)); }
                let mut locked = o.prism_angle.is_some();
                let mut angle = o.prism_angle.unwrap_or_else(|| self.sel.first().and_then(|id| self.phases.get(id)).map_or(0., |phase| phase.prism)).to_degrees();
                if crate::ui_kit::switch(ui, &mut locked, "Lock prism angle").changed() {
                    p.prism_angle = locked.then_some(angle);
                    self.edit_lamps(|l| { l.prism_angle = p.prism_angle; l.prism_sync = None; });
                }
                let shown = format!("{angle:.0}°");
                if locked && level(ui, "Prism angle", &mut angle, 0.0..=359., shown) { self.edit_lamps(|l| { l.prism_angle = Some(angle); l.prism_sync = None; }); }
            }
        }
        if has("prismRotation") && (!prism_on || p.prism_angle.is_none()) {
            let mut speed = p.prism_rot as f32 / 255.;
            let shown = if speed < 10. / 255. { "Slow drift".into() }
                else if profile.physics.bidirectional_prism{match p.prism_rot{128=>"Stopped".into(),v=>format!("{:+.0}%",(v as f32-128.)*100./127.)}}
                else { format!("{:.0}%", speed * 100.) };
            if level(ui, "Prism rotation", &mut speed, 0.0..=1., shown) {
                let byte = (speed * 255.).round() as u8;
                p.prism_rot = byte;
                self.edit_lamps(|l| { l.prism_rot = byte; l.prism_sync = None; });
            }
        }
        for (n, attr) in [("Frost", "frost"), ("Focus", "focus")] {
            let mut val = if attr == "frost" { p.frost } else { p.focus };
            if has(attr) && { let shown = val.to_string(); level(ui, n, &mut val, 0..=255, shown) } {
                if attr == "frost" { p.frost = val; } else { p.focus = val; }
                self.edit_lamps(|l| if attr == "frost" { l.frost = val; } else { l.focus = val; });
            }
        }
        for (n, attr) in [("White", "white"), ("Amber", "amber"), ("UV", "uv")] {
            if !has(attr) { continue; }
            let mut val = match attr { "white" => p.white, "amber" => p.amber, _ => p.uv };
            if { let shown = val.to_string(); level(ui, n, &mut val, 0..=255, shown) } {
                self.edit_lamps(|l| match attr { "white" => l.white = val, "amber" => l.amber = val, _ => l.uv = val });
            }
        }
        let show_lamp_on = profile.lamp_on.is_some() && has("lamp");
        let show_lamp_off = profile.lamp_off.is_some() && has("lamp");
        let show_reset = profile.reset_val.is_some() && (has("reset") || has("lamp"));
        if show_lamp_on || show_lamp_off || show_reset {
            ui.add_space(6.);
            ui.separator();
            ui.label(RichText::new("Lamp & Reset (Hold 5s)").size(12.).strong().color(MUTED));
            ui.add_space(2.);
            let mut any_down = false;
            let mut fire: Option<&'static str> = None;
            ui.horizontal_wrapped(|ui| {
                for (show, action, label) in [
                    (show_lamp_on, "lamp_on", "Lamp ON"),
                    (show_lamp_off, "lamp_off", "Lamp OFF"),
                    (show_reset, "reset", "Reset"),
                ] {
                    if !show { continue; }
                    let held_t = match self.hold_cmd {
                        Some((a, t)) if a == action => Some(t),
                        _ => None,
                    };
                    let text = match held_t {
                        Some(t) => format!("Hold {:.1}s...", (5.0 - t).max(0.0)),
                        None => label.to_string(),
                    };
                    let font = FontId::proportional(11.5);
                    let tw = ui.fonts(|f| f.layout_no_wrap(text.clone(), font.clone(), INK).size().x);
                    let (rect, res) = ui.allocate_exact_size(vec2((tw + 20.0).max(86.0), 26.0), Sense::click_and_drag());
                    let hot = res.hovered() || res.has_focus();
                    let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
                    let paint = ui.painter();
                    paint.rect_filled(rect, cr, if hot { HOVER } else { LIFT });
                    if let Some(t) = held_t {
                        let frac = (t / 5.0).clamp(0.0, 1.0);
                        let fill_rect = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * frac, rect.bottom()));
                        paint.rect_filled(fill_rect, cr, ALERT_FILL.gamma_multiply(0.55));
                    }
                    paint.rect_stroke(
                        rect,
                        cr,
                        Stroke::new(1_f32, if held_t.is_some() { ALERT } else if hot { EDGE_HI } else { EDGE }),
                        StrokeKind::Inside,
                    );
                    paint.text(rect.center(), Align2::CENTER_CENTER, text, font, if held_t.is_some() { Color32::WHITE } else { INK });
                    if !self.black && res.is_pointer_button_down_on() && ui.input(|i|i.focused && i.pointer.primary_down()) {
                        any_down = true;
                        let dt = ui.ctx().input(|i| i.unstable_dt).min(0.1);
                        let next_t = held_t.map_or(0.,|t|t+dt);
                        ui.ctx().request_repaint();
                        if next_t >= 5.0 {
                            self.hold_cmd = Some((action,5.));
                            if held_t!=Some(5.){fire = Some(action);}
                        } else {
                            self.hold_cmd = Some((action, next_t));
                        }
                    }
                }
            });
            if !any_down {
                self.hold_cmd = None;
            }
            if let Some(action) = fire {
                self.trigger_lamp_or_reset(action);
            }
        }
    }

    pub fn effects(&mut self, ui: &mut Ui, id: u32) {
        let old = self.base(id);
        let mut p = old;
        ui.horizontal(|ui| {
            ui.label("Effect");
            ComboBox::from_id_salt(ui.id().with("fx")).selected_text(FX[p.fx.min(FX.len() - 1)]).width(124.).show_ui(ui, |ui| {
                let active_only = self.store_active_only;
                for (i, n) in FX.iter().enumerate() {
                    if ui.selectable_label(i == p.fx, *n).clicked() {
                        self.edit_lamps(|l| {
                            l.set_fx(i);
                            if active_only { l.active_mask |= attr_mask::FX; } else { l.active_mask = attr_mask::ALL; }
                        });
                        p.set_fx(i);
                    }
                }
            });
            if crate::ui_kit::button(ui, "Stomp FX", crate::ui_kit::Prominence::Secondary)
                .on_hover_text("Stop running FX on selected fixtures without zeroing dimmer")
                .clicked()
            {
                self.stomp_fx();
            }
        });
        if p.fx==27{
            let mut attr=p.wave_attr;
            ComboBox::from_id_salt("wave_attr").selected_text(*WAVE_ATTRS.get(attr as usize).unwrap_or(&"Pan")).show_ui(ui,|ui|{
                for (i,name) in WAVE_ATTRS.iter().enumerate(){ui.selectable_value(&mut attr,i as u8,*name);}
            });
            if attr!=p.wave_attr{self.edit_lamps(|l|l.wave_attr=attr);}
        }
        if p.fx != 0 {
            ui.horizontal(|ui| {
                small(ui, "Cycle");
                ComboBox::from_id_salt(ui.id().with("cycle")).selected_text(format!("{} beats", p.beats)).show_ui(ui, |ui| {
                    for b in [0.25, 0.5, 1., 2., 4., 8., 16.] {
                        if ui.selectable_label(b == p.beats, format!("{b} beats")).clicked() { self.edit_lamps(|p| p.beats = b); }
                    }
                });
            });
            if pct(ui, "Size", &mut p.size) { self.edit_lamps(|l| l.size = p.size); }
            if pct(ui, "Spread", &mut p.spread) {
                self.edit_lamps(|l| {
                    l.spread = p.spread;
                    l.fx_phase_from = 0.0;
                    l.fx_phase_to = 0.0;
                });
            }
            ui.horizontal(|ui| {
                small(ui, "Spread mode");
                let modes = [
                    (crate::model::SpreadMode::Linear, "Linear"),
                    (crate::model::SpreadMode::Reverse, "Reverse"),
                    (crate::model::SpreadMode::CenterOut, "Center Out"),
                    (crate::model::SpreadMode::EdgesIn, "Edges In"),
                    (crate::model::SpreadMode::OddEven, "Odd / Even"),
                    (crate::model::SpreadMode::Random, "Random"),
                ];
                let cur_label = modes.iter().find(|(m, _)| *m == p.fx_spread_mode).map_or("Linear", |(_, l)| *l);
                ComboBox::from_id_salt(ui.id().with("fx_spread_mode")).width(106.).selected_text(cur_label).show_ui(ui, |ui| {
                    for &(m, lbl) in &modes {
                        if ui.selectable_label(p.fx_spread_mode == m, lbl).clicked() {
                            p.fx_spread_mode = m;
                            self.edit_lamps(|l| l.fx_spread_mode = m);
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                small(ui, "Direction");
                let dirs = [
                    (crate::model::FxDir::Forward, "Fwd", "Forward phase"),
                    (crate::model::FxDir::Reverse, "Rev", "Reverse phase"),
                    (crate::model::FxDir::Bounce, "Bounce", "Ping-pong bounce"),
                ];
                let mut d = p.fx_dir;
                if crate::ui_kit::segmented_compact(ui, "fx_dir_seg", &mut d, &dirs) {
                    p.fx_dir = d;
                    self.edit_lamps(|l| l.fx_dir = d);
                }
            });
            ui.horizontal(|ui| {
                small(ui, "Phase");
                let mut pf = p.fx_phase_from;
                let mut pt = p.fx_phase_to;
                let c1 = ui.add(DragValue::new(&mut pf).range(-720.0..=720.0).speed(2.0).suffix("°")).changed();
                small(ui, "→");
                let c2 = ui.add(DragValue::new(&mut pt).range(-720.0..=720.0).speed(2.0).suffix("°")).changed();
                if c1 || c2 {
                    p.fx_phase_from = pf;
                    p.fx_phase_to = pt;
                    self.edit_lamps(|l| {
                        l.fx_phase_from = pf;
                        l.fx_phase_to = pt;
                    });
                }
            });
            ui.horizontal(|ui| {
                for (lbl, deg) in [("Sync", 0.0f32), ("180°", 180.0), ("360°", 360.0), ("720°", 720.0)] {
                    let active = if deg == 0.0 {
                        p.spread.abs() < 1e-3 && p.fx_phase_from.abs() < 1e-3 && p.fx_phase_to.abs() < 1e-3
                    } else {
                        p.fx_phase_from.abs() < 1e-3 && (p.fx_phase_to - deg).abs() < 1.0
                    };
                    if crate::ui_kit::chip(ui, lbl, active, None).clicked() {
                        p.fx_phase_from = 0.0;
                        p.fx_phase_to = deg;
                        p.spread = deg / 360.0;
                        self.edit_lamps(|l| {
                            l.fx_phase_from = 0.0;
                            l.fx_phase_to = deg;
                            l.spread = deg / 360.0;
                        });
                    }
                }
            });
            if pct(ui, "Width", &mut p.fx_width) {
                let w = p.fx_width.clamp(0.05, 1.0);
                p.fx_width = w;
                self.edit_lamps(|l| l.fx_width = w);
            }
            if pct(ui, "Smooth", &mut p.fx_smooth) {
                let sm = p.fx_smooth.clamp(0.0, 1.0);
                p.fx_smooth = sm;
                self.edit_lamps(|l| l.fx_smooth = sm);
            }
            ui.horizontal(|ui| {
                small(ui, "Aspect");
                let mut asp = p.fx_aspect;
                if ui.add(DragValue::new(&mut asp).range(0.25..=4.0).speed(0.02).suffix("×")).changed() {
                    let a = asp.clamp(0.25, 4.0);
                    p.fx_aspect = a;
                    self.edit_lamps(|l| l.fx_aspect = a);
                }
            });
            // Compact Live Phase & Spread Scope (Anodized Studio Pro).
            {
                let scope_w = (ui.available_width() - 4.0).max(120.0);
                let (rect, _) = ui.allocate_exact_size(vec2(scope_w, 34.0), Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 5.0, SUNK);
                painter.rect_stroke(rect, 5.0, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
                let mid_y = rect.center().y;
                painter.line_segment([pos2(rect.left() + 4.0, mid_y), pos2(rect.right() - 4.0, mid_y)], Stroke::new(1.0_f32, EDGE));
                let cyc = match p.fx_dir {
                    crate::model::FxDir::Forward => self.beat / p.beats.max(0.0625),
                    crate::model::FxDir::Reverse => -self.beat / p.beats.max(0.0625),
                    crate::model::FxDir::Bounce => {
                        let u = (self.beat / (p.beats.max(0.0625) * 2.0)).rem_euclid(1.0);
                        if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 }
                    }
                };
                let use_pr = p.fx_phase_from.abs() > 1e-4 || p.fx_phase_to.abs() > 1e-4;
                let n_dots = self.sel.len().clamp(4, 12);
                let mut pts = Vec::with_capacity(48);
                for k in 0..=47 {
                    let t = k as f32 / 47.0;
                    let ph = (cyc - t).rem_euclid(1.0);
                    let yv = (ph * std::f32::consts::TAU).sin();
                    pts.push(pos2(
                        rect.left() + 6.0 + t * (rect.width() - 12.0),
                        mid_y - yv * (rect.height() * 0.34),
                    ));
                }
                painter.add(Shape::line(pts, Stroke::new(1.2_f32, EDGE_HI)));
                for s_idx in 0..n_dots {
                    let (pos_norm, _) = crate::model::spread_position(p.fx_spread_mode, s_idx, n_dots);
                    let off = if use_pr { (p.fx_phase_from + (p.fx_phase_to - p.fx_phase_from) * pos_norm) / 360.0 } else { p.spread * pos_norm };
                    let ph = (cyc - off).rem_euclid(1.0);
                    let yv = (ph * std::f32::consts::TAU).sin();
                    let px = rect.left() + 6.0 + (s_idx as f32 / (n_dots - 1).max(1) as f32) * (rect.width() - 12.0);
                    let py = mid_y - yv * (rect.height() * 0.34);
                    painter.circle_filled(pos2(px, py), 2.5, ACCENT);
                }
            }
            ui.horizontal(|ui| {
                small(ui, "Angle");
                if ui.add(DragValue::new(&mut p.fx_angle).range(0.0..=360.0).speed(1.0).suffix("°")).changed() {
                    let a = p.fx_angle.rem_euclid(360.0);
                    p.fx_angle = a;
                    self.edit_lamps(|l| l.fx_angle = a);
                }
                if ui.small_button("↻ 45°").on_hover_text("Rotate FX trajectory by +45°").clicked() {
                    let a = (p.fx_angle + 45.0) % 360.0;
                    p.fx_angle = a;
                    self.edit_lamps(|l| l.fx_angle = a);
                }
            });
            let mut ap_on = p.aperture_min.is_some();
            if crate::ui_kit::switch(ui, &mut ap_on, "Aperture").changed() {
                let val = ap_on.then_some(p.aperture_min.unwrap_or(0.25));
                p.aperture_min = val;
                self.edit_lamps(|l| l.aperture_min = val);
            }
            if let Some(mut ap_min) = p.aperture_min {
                if pct(ui, "Aperture min", &mut ap_min) {
                    p.aperture_min = Some(ap_min);
                    self.edit_lamps(|l| l.aperture_min = Some(ap_min));
                }
            }
            ui.horizontal(|ui| {
                small(ui, "LED Bar");
                let bar_modes = ["Single Line", "Per-Bar", "Whole Block"];
                let cur_m = (p.pixel_bar_mode as usize).min(2);
                ComboBox::from_id_salt(ui.id().with("pixel_bar_mode"))
                    .width(106.)
                    .selected_text(bar_modes[cur_m])
                    .show_ui(ui, |ui| {
                        for (mi, lbl) in bar_modes.iter().enumerate() {
                            if ui.selectable_label(cur_m == mi, *lbl).clicked() {
                                p.pixel_bar_mode = mi as u8;
                                self.edit_lamps(|l| l.pixel_bar_mode = mi as u8);
                            }
                        }
                    });
            });
            ui.add_space(3.);
            if crate::ui_kit::button(ui, "Freeze FX → Chase", crate::ui_kit::Prominence::Tonal)
                .on_hover_text("Bake 16 steps of this FX cycle into an editable chase scene")
                .clicked()
            {
                self.freeze_fx_to_chase();
            }
        }
        let mut enabled = p.tilt_saw.is_some();
        if crate::ui_kit::switch(ui, &mut enabled, "Tilt saw").changed() {
            self.edit_lamps(|l| l.tilt_saw = enabled.then_some(l.tilt_saw.unwrap_or(TiltSaw { beats: 4., size: 0.35, phase: 0. })));
        }
        if let Some(mut saw) = self.base(id).tilt_saw {
            if ui.add(DragValue::new(&mut saw.beats).range(0.0625..=64.).suffix(" beats / sweep")).changed() { self.edit_lamps(|l| if let Some(s) = &mut l.tilt_saw { s.beats = saw.beats; }); }
            if pct(ui, "Tilt travel", &mut saw.size) { self.edit_lamps(|l| if let Some(s) = &mut l.tilt_saw { s.size = saw.size; }); }
            if pct(ui, "Phase offset", &mut saw.phase) { self.edit_lamps(|l| if let Some(s) = &mut l.tilt_saw { s.phase = saw.phase; }); }
        }
        CollapsingHeader::new("MAtricks").default_open(false).show(ui, |ui| {
            let cur = self.base(id);
            let mut mt = cur.matricks.unwrap_or_default();
            let mut changed = false;
            ui.horizontal(|ui| {
                small(ui, "Wings");
                if ui.add(DragValue::new(&mut mt.wings).range(1..=8)).changed() { changed = true; }
                small(ui, "Blocks");
                if ui.add(DragValue::new(&mut mt.blocks).range(1..=8)).changed() { changed = true; }
                small(ui, "Groups");
                if ui.add(DragValue::new(&mut mt.groups).range(0..=16)).changed() { changed = true; }
            });
            ui.horizontal(|ui| {
                let forms = ["Sine", "Triangle", "Square", "Saw Up", "Saw Down"];
                small(ui, "Form");
                ComboBox::from_id_salt(ui.id().with("mat_form")).width(82.).selected_text(forms[mt.form.min(4) as usize]).show_ui(ui, |ui| {
                    for (fi, label) in forms.iter().enumerate() {
                        if ui.selectable_label(mt.form == fi as u8, *label).clicked() { mt.form = fi as u8; changed = true; }
                    }
                });
                small(ui, "Phase");
                if ui.add(DragValue::new(&mut mt.phase).range(0.0..=360.0).speed(2.0).suffix("°")).changed() { changed = true; }
            });
            if cur.matricks.is_some() && ui.small_button("Reset MAtricks").clicked() {
                self.edit_lamps(|l| l.matricks = None);
            } else if changed {
                let store = if mt == Matricks::default() { None } else { Some(mt) };
                self.edit_lamps(|l| l.matricks = store);
            }
        });
    }

    fn object_inspector(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if crate::ui_kit::button(ui, "+ Object", crate::ui_kit::Prominence::Primary).clicked() { self.show_objects = true; }
            if crate::ui_kit::button(ui, "LED Layouts", crate::ui_kit::Prominence::Tonal).clicked() { self.led_layout_open = true; }
            if crate::ui_kit::button(ui, "Venue", crate::ui_kit::Prominence::Secondary).clicked() { self.hall_open = true; }
        });
        ui.add_space(4.);
        let cur = self.object;
        ComboBox::from_id_salt("object_list").width(ui.available_width() - 12.).selected_text(self.show.stage.objects.iter().find(|o| Some(o.id) == cur).map(|o| o.name.as_str()).unwrap_or("Select scenery")).show_ui(ui, |ui| {
            for o in &self.show.stage.objects { ui.selectable_value(&mut self.object, Some(o.id), &o.name); }
        });
        if let Some(id) = self.object { self.surface_controls(ui, id); }
        if let Some(o) = self.show.stage.objects.iter_mut().find(|o| Some(o.id) == self.object) {
            ui.add_space(6.);
            ui.text_edit_singleline(&mut o.name);
            let has_group = o.surface.group_id.is_some();
            let is_locked = o.surface.locked;
            small(ui, if has_group { format!("{} · Grouped", o.kind) } else { o.kind.clone() });
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut o.surface.locked, crate::i18n::tr(self.lang, "Lock object")).changed() {
                    self.dirty = true;
                }
            });
            ui.separator();
            ui.add_enabled_ui(!o.surface.locked, |ui| {
                vector_fields(ui, "Position", &mut o.pos, " m", 0.05);
                ui.add_enabled_ui(o.surface.led.is_none(), |ui| vector_fields(ui, "Dimensions", &mut o.size, " m", 0.05));
                o.size = v(o.size.x.max(0.01), o.size.y.max(0.01), o.size.z.max(0.01));
                vector_fields(ui, "Rotation", &mut o.rot, "°", 1.);
            });
            ui.horizontal(|ui| { ui.label("Material"); ui.color_edit_button_srgb(&mut o.color); });
            let mut clone = o.clone();
            let mut rot_step: Option<f32> = None;
            let mut do_group = false;
            let mut do_ungroup = false;
            let mut do_copy = false;
            let mut do_paste = false;
            let mut do_remove = false;
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!is_locked, |ui| {
                    if ui.small_button("-5°").clicked() { rot_step = Some(-5.); }
                    if ui.small_button("+5°").clicked() { rot_step = Some(5.); }
                    if ui.small_button("+90°").clicked() { rot_step = Some(90.); }
                });
                if ui.small_button(crate::i18n::tr(self.lang, "Group objects")).clicked() { do_group = true; }
                if has_group && ui.small_button(crate::i18n::tr(self.lang, "Ungroup")).clicked() { do_ungroup = true; }
            });
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                if crate::ui_kit::button(ui, "Duplicate", crate::ui_kit::Prominence::Secondary).clicked() && self.show.stage.objects.len() < 300 {
                    clone.id = self.show.id();
                    clone.pos.x += 0.5;
                    clone.surface.locked = false;
                    clone.surface.group_id = None;
                    clone.name += " copy";
                    self.object = Some(clone.id);
                    self.sel_objects = [clone.id].into_iter().collect();
                    self.show.stage.objects.push(clone);
                }
                if ui.small_button("Copy").clicked() { do_copy = true; }
                if !self.copied_objects.is_empty() && ui.small_button("Paste").clicked() { do_paste = true; }
                ui.add_enabled_ui(!is_locked, |ui| {
                    if crate::ui_kit::button(ui, "Remove", crate::ui_kit::Prominence::Destructive).clicked() {
                        do_remove = true;
                    }
                });
            });
            if let Some(deg) = rot_step { self.rotate_selected_objects(deg); }
            if do_group { self.group_selected_objects(); }
            if do_ungroup { self.ungroup_selected_objects(); }
            if do_copy { self.copy_selected_objects(); }
            if do_paste { self.paste_selected_objects(); }
            if do_remove { self.delete_selection(); }
        } else {
            ui.add_space(6.);
            crate::ui_kit::disclosure(ui, "led_layouts_disc", "LED Stage Layouts", Some("8 layouts"), true, |ui| self.led_layout_picker(ui));
            ui.add_space(4.);
            crate::ui_kit::disclosure(ui, "scenery_cat_disc", "Scenery Catalog", None, true, |ui| {
                let cols = if ui.available_width() > 235. { 3 } else { 2 };
                let w = (ui.available_width() - (cols - 1) as f32 * 5.) / cols as f32;
                ui.spacing_mut().item_spacing = vec2(5., 5.);
                for (row, items) in OBJECTS.chunks(cols).enumerate() {
                    ui.horizontal(|ui| for (col, (name, _)) in items.iter().enumerate() {
                        if ui.add_sized(vec2(w, 34.), Button::new(*name).wrap()).clicked() {
                            if let Some(id) = self.show.add_object(row * cols + col) { self.select(id, false); } else { self.notify("The scenery limit is 300 objects.", true); }
                        }
                    });
                }
            });
        }
    }

    fn stage_inspector(&mut self, ui: &mut Ui) {
        ui.label("Show name");
        ui.text_edit_singleline(&mut self.show.name);
        ui.add_space(6.);
        crate::ui_kit::section(ui, "STAGE DIMENSIONS", |ui| {
            let s = &mut self.show.stage;
            for (n, p, lo, hi) in [("Width", &mut s.width, 2., 60.), ("Depth", &mut s.depth, 2., 40.), ("Deck height", &mut s.height, 0., 3.), ("Rig height", &mut s.rig, 2., 20.)] {
                field(ui, n, p, lo..=hi, " m");
            }
            ui.add_space(2.);
            crate::ui_kit::switch(ui, &mut s.platform, "Show platform");
            crate::ui_kit::switch(ui, &mut s.backdrop, "Backdrop");
        });
        ui.add_space(6.);
        pct(ui, "Atmospheric haze", &mut self.show.stage.haze);
        ui.add_space(6.);
        if crate::ui_kit::button(ui, "LED stage layouts…", crate::ui_kit::Prominence::Tonal).clicked() { self.led_layout_open = true; }
        if crate::ui_kit::button(ui, "Build a venue…", crate::ui_kit::Prominence::Secondary).clicked() { self.hall_open = true; }
        if crate::ui_kit::button(ui, "Export client stage…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Client); }
        if crate::ui_kit::button(ui, "Export stage image…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::View); }
        if crate::ui_kit::button(ui, "Equipment report…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Report); }
    }

    pub fn patch_dialog(&mut self) {
        self.show_patch = true;
        if let Some(a) = self.show.free_address(self.patch_u, self.patch_profile, self.patch_n) { self.patch_a = a; }
    }
}

pub fn vector_fields(ui: &mut Ui, name: &str, p: &mut V, suffix: &str, speed: f64) {
    ui.label(RichText::new(name).size(12.).color(MUTED));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let w = ((ui.available_width() - 8.) / 3.).clamp(45., 100.);
        for (n, a) in [("X ", &mut p.x), ("Y ", &mut p.y), ("Z ", &mut p.z)] {
            ui.add_sized(vec2(w, 23.), DragValue::new(a).prefix(n).suffix(suffix).speed(speed).range(-500.0..=500.).max_decimals(2));
        }
    });
}

/// `View ▾` exposure readout in signed EV with one decimal; `-0.0` reads as `+0.0 EV`.
pub(crate) fn exposure_label(ev: f32) -> String {
    let ev = (ev * 10.).round() / 10.;
    format!("{:+.1} EV", if ev == 0. { 0. } else { ev })
}
