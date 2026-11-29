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
                if ui.add_sized(vec2(38., 24.), Button::new("Tap").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Tap tempo").clicked() { self.tap(); }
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
        ui.horizontal(|ui| {
            ui.label(RichText::new("Scenes").size(15.5).strong());
            ui.add_space(4.);
            ComboBox::from_id_salt("dock_bank")
                .selected_text(&self.show.pages[self.scene_page])
                .width(82.)
                .show_ui(ui, |ui| for (i, n) in self.show.pages.iter().enumerate() {
                    ui.selectable_value(&mut self.scene_page, i, n);
                });
            if !self.show.cues.is_empty() {
                ui.separator();
                if ui.small_button("‹").on_hover_text("Previous cue").clicked() { self.go(true); }
                if primary(ui, "GO ›").on_hover_text("Fire next cue").clicked() { self.go(false); }
                if let Some(i) = self.cue {
                    if let Some(c) = self.show.cues.get(i) {
                        ui.label(RichText::new(format!("{:02} {}", i + 1, c.name)).size(12.).color(INFO));
                    }
                }
            }
            ui.separator();
            crate::ui_kit::segmented_compact(
                ui,
                "show_dock_tab",
                &mut self.show_dock_tab,
                &[
                    (0, "Pads", "Scene trigger pads & levels"),
                    (1, "Busk", "Live color, position & FX busking deck"),
                    (2, "Groups", "Group submaster faders"),
                ],
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::ui_kit::button(ui, "Release", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.release();
                    self.force_redraw = true;
                }
                let pyro_lbl = if self.pyro_locked { "Pyro Safe" } else { "Pyro Armed" };
                if crate::ui_kit::chip(ui, pyro_lbl, self.pyro_locked, Some(if self.pyro_locked { WARN } else { OK }))
                    .on_hover_text("Safety lock prevents accidental Flame, CO2, Spark & Confetti DMX firing")
                    .clicked()
                {
                    self.pyro_locked = !self.pyro_locked;
                    self.force_redraw = true;
                    self.notify(if self.pyro_locked { "Pyro safety lock enabled." } else { "Pyro outputs armed." }, false);
                }
                if self.blind && crate::ui_kit::button(ui, "Apply Blind", crate::ui_kit::Prominence::Primary).clicked() {
                    self.apply_blind();
                }
                if !self.show.programmer.is_empty() {
                    if crate::ui_kit::button(ui, "Clear", crate::ui_kit::Prominence::Tonal)
                        .on_hover_text("Clear active programmer values")
                        .clicked()
                    {
                        self.clear_programmer();
                    }
                    badge(ui, WARN, &format!("Programmer holds {} fixtures", self.show.programmer.len()));
                }
            });
        });
        ui.add_space(3.);
        Frame::new().fill(CARD).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5., 3.);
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
        ui.add_space(3.);
        let pad_h = (ui.available_height() - 10.).clamp(78., 220.);
        match self.show_dock_tab {
            1 => self.show_busk_deck(ui, pad_h),
            2 => self.show_group_masters(ui, pad_h),
            _ => {
                let scenes: Vec<_> = self.show.scenes.iter().enumerate()
                    .filter(|(_, s)| s.page == self.scene_page)
                    .map(|(i, s)| (i, s.id, s.name.clone(), s.color, s.flash, s.fade, s.chase.steps.len() > 1))
                    .collect();
                ScrollArea::horizontal().id_salt("scene_pad_row").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        if scenes.is_empty() {
                            small(ui, "No scenes in this bank — record scenes in Program → Looks.");
                        }
                        for (j, (index, id, name, c, flash, fade, is_chase)) in scenes.into_iter().enumerate() {
                            let (r, res) = ui.allocate_exact_size(vec2(114., pad_h), Sense::click_and_drag());
                            let active = self.show.on_air.contains(&id);
                            let co = color(c);
                            let p = ui.painter_at(r);
                            p.rect_filled(r, crate::ui_kit::HIG_RADIUS, if active { Color32::from_rgb(BG.r() + c[0] / 8, BG.g() + c[1] / 8, BG.b() + c[2] / 8) } else if res.hovered() { HOVER } else { CARD });
                            p.rect_stroke(r.shrink(0.5), crate::ui_kit::HIG_RADIUS, Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, if active { co } else { EDGE }), StrokeKind::Inside);
                            p.rect_filled(Rect::from_min_size(r.min + vec2(6., 5.), vec2(r.width() - 12., 3.5)), 2.0, co);
                            let key = KEYS.chars().nth(j).unwrap_or(' ').to_ascii_uppercase();
                            let badge_rect = Rect::from_min_size(r.left_top() + vec2(8., 14.), vec2(18., 16.));
                            p.rect_filled(badge_rect, 4.0, SUNK);
                            p.text(badge_rect.center(), Align2::CENTER_CENTER, key, FontId::monospace(10.), if active { co } else { MUTED });
                            if active {
                                p.circle_filled(r.right_top() + vec2(-12., 22.), 3.5, co);
                                p.text(r.right_top() + vec2(-20., 16.), Align2::RIGHT_TOP, "ON AIR", FontId::monospace(8.5), co);
                            } else if flash {
                                p.text(r.right_top() + vec2(-8., 16.), Align2::RIGHT_TOP, "FLASH", FontId::monospace(8.5), MUTED);
                            } else if is_chase {
                                p.text(r.right_top() + vec2(-8., 16.), Align2::RIGHT_TOP, "CHASE", FontId::monospace(8.5), ACCENT_HI);
                            }
                            let name_galley = p.layout(name.clone(), FontId::proportional(13.5), INK, r.width() - 16.);
                            p.galley(pos2(r.left() + 8., r.bottom() - 22. - name_galley.size().y), name_galley, INK);
                            p.text(r.left_bottom() + vec2(8., -6.), Align2::LEFT_BOTTOM, format!("{fade:.1}s fade"), FontId::proportional(10.), MUTED);
                            res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, &name));
                            let res = res.on_hover_text(format!("{name}\nClick to {}", if flash { "flash" } else { "toggle" }));
                            if flash {
                                if res.is_pointer_button_down_on() && self.flash_held != Some(id) { self.flash(id, true); }
                                if self.flash_held == Some(id) && ui.input(|i| i.pointer.any_released()) { self.flash(id, false); }
                            } else if res.clicked() {
                                self.switch_scene(id, false, None);
                            }
                            ui.allocate_ui_with_layout(vec2(32., pad_h), Layout::top_down(Align::Center), |ui| {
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
                            self.sel = self.show.fixtures.iter().map(|f| f.id).collect();
                        }
                        let mut pick = None;
                        for g in &self.show.groups {
                            let on = !g.fixtures.is_empty() && g.fixtures.iter().all(|id| self.sel.contains(id));
                            if crate::ui_kit::chip(ui, &g.name, on, None).clicked() {
                                pick = Some(g.fixtures.clone());
                            }
                        }
                        if let Some(ids) = pick { self.sel = ids.into_iter().collect(); }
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
                    self.sel = ids.into_iter().collect();
                    self.force_redraw = true;
                }
            });
        });
    }

    pub(crate) fn stage_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let narrow = ui.available_width() < 600.;
        let mode = self.screen.mode();
        let building = mode != Mode::Program && mode != Mode::Show;
        // In full view the floating Blackout sits in the top-right corner; the toolbar wraps before it.
        let toolbar = if self.big { (ui.available_width() - 100.).max(160.) } else { ui.available_width() };
        ui.allocate_ui_with_layout(vec2(toolbar, 0.), Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
            if mode != Mode::Show {
                let tools: &[(usize, &str, &str)] = match mode {
                    Mode::Program => &[
                        (0, "Orbit", "Drag to orbit stage"),
                        (2, "Aim", "Click stage to aim selected moving fixtures"),
                    ],
                    _ => &[
                        (0, "Orbit", "Drag to orbit stage"),
                        (1, "Move", "Drag selection to move"),
                        (2, "Aim", "Click stage to aim selected moving fixtures"),
                        (3, "Rotate", "Drag selection to rotate"),
                    ],
                };
                crate::ui_kit::segmented_compact(ui, ("stage_tool", mode as u8), &mut self.tool, tools);
            }
            if building {
                ComboBox::from_id_salt("stage_snap").width(70.).selected_text(if self.stage_snap == 0. { "Free".into() } else { format!("{} cm", (self.stage_snap * 100.).round()) }).show_ui(ui, |ui| {
                    for step in [0., 0.01, 0.05, 0.10, 0.25, 0.5, 1.] {
                        ui.selectable_value(&mut self.stage_snap, step, if step == 0. { "Free move".into() } else { format!("{} cm", (step * 100.).round()) });
                    }
                });
                ui.menu_button("+ Add", |ui| {
                    if ui.button("Fixtures…").clicked() { ui.close_menu(); self.patch_dialog(); }
                    if ui.button("Scenery…").clicked() { ui.close_menu(); self.show_objects = true; }
                    if ui.button("LED layouts…").clicked() { ui.close_menu(); self.led_layout_open = true; }
                    if ui.button("Venue…").clicked() { ui.close_menu(); self.hall_open = true; }
                    if ui.button("3D model…").clicked() { ui.close_menu(); self.ask_file(FileAction::Mesh); }
                });
            }
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.use_gpu, "GPU renderer").on_hover_text("OpenGL 3.3 volumetric shader pipeline");
                ui.checkbox(&mut self.grid, "Ground grid");
                ui.checkbox(&mut self.beams, "Light beams");
                ui.checkbox(&mut self.labels, "Fixture labels");
                ui.checkbox(&mut self.cutaway, "Hide walls and roof");
                if ui.button("Export client stage…").clicked() { ui.close_menu(); self.ask_file(FileAction::Client); }
            });
            let quality_names = ["Saver", "Low", "Medium", "High"];
            ComboBox::from_id_salt("stage_quality").width(74.).selected_text(quality_names[self.quality]).show_ui(ui, |ui| {
                for (i, label) in quality_names.iter().enumerate() { ui.selectable_value(&mut self.quality, i, *label); }
            }).response.on_hover_text("3D preview quality");
            if (building || narrow && mode == Mode::Program) && ui.small_button("Inspector").clicked() {
                // Program keeps the programmer in the workbench when the side panel cannot show.
                if self.big || ctx.screen_rect().width() <= 760. && building { self.floating_inspector = true; } else { self.sidebar = !self.sidebar; }
            }
            if ui.small_button(if self.big { "Exit full view" } else { "Expand" }).clicked() { self.big = !self.big; }
        });
        ui.add_space(2.);
        let size = ui.available_size().max(vec2(16., 16.));
        let (r, res) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let scale = ctx.pixels_per_point().min([1., 1., 1.25, 2.][self.quality]);
        let max_width = [850., 1050., 1440., 2400.][self.quality];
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
        if self.use_gpu && self.gpu.is_some() {
            let ppp = ctx.pixels_per_point().min([1., 1., 1.5, 2.][self.quality]);
            let gw = ((size.x * ppp).round() as usize).clamp(16, 4096);
            let gh = ((size.y * ppp).round() as usize).clamp(16, 4096);
            let input = self.gpu_frame(gw, gh);
            if let Some(gpu) = self.gpu.clone() {
                painter.add(PaintCallback {
                    rect: r,
                    callback: std::sync::Arc::new(eframe::egui_glow::CallbackFn::new(move |info, _painter| {
                        let vp = info.viewport_in_pixels();
                        if let Ok(mut g) = gpu.lock() {
                            g.paint(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px, &input);
                        }
                    })),
                });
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
        let tl = r.min + vec2(17., 14.);
        painter.text(tl, Align2::LEFT_TOP, &self.show.name, FontId::proportional(19.), INK);
        painter.text(tl + vec2(0., 24.), Align2::LEFT_TOP, "3D stage", FontId::proportional(11.5), MUTED);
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
            1 => "Drag selection to move  ·  Option-drag for height  ·  Shift-drag to pan",
            2 => "Click stage to aim selected moving fixtures",
            3 => "Drag to rotate  ·  Option-drag to tilt",
            _ => "Drag to orbit  ·  Shift-drag to pan  ·  Scroll to zoom",
        };
        if size.x > 400. { painter.text(r.right_bottom() - vec2(14., 11.), Align2::RIGHT_BOTTOM, hint, FontId::proportional(11.), MUTED); }
        if size.x > 400. {
            let views: &[(usize, &str, f32)] = &[(1, "Front", 46.0), (0, "3/4", 38.0), (2, "Top", 38.0), (3, "Side", 42.0), (99, "Focus", 46.0)];
            let inner_pad = 2.0_f32;
            let total_w: f32 = views.iter().map(|v| v.2).sum::<f32>() + inner_pad * 2.0;
            let cap_rect = Rect::from_min_size(pos2(r.right() - total_w - 12., r.top() + 12.), vec2(total_w, 26.));
            let track_cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
            let thumb_cr = CornerRadius::same((crate::ui_kit::HIG_RADIUS - 1.5).max(2.0) as u8);
            painter.rect_filled(cap_rect, track_cr, PANEL.gamma_multiply_u8(225));
            painter.rect_stroke(cap_rect, track_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);

            let mut x = cap_rect.left() + inner_pad;
            let mut seg_rects = Vec::with_capacity(views.len());
            let mut seg_resps = Vec::with_capacity(views.len());
            for (idx, &(preset, label, sw)) in views.iter().enumerate() {
                let sr = Rect::from_min_size(pos2(x, cap_rect.top() + inner_pad), vec2(sw, 26. - inner_pad * 2.0));
                let mut resp = ui.interact(sr, ui.id().with(("cam_preset_seg", idx)), Sense::click());
                if preset == 99 {
                    resp = resp.on_hover_text("Focus camera on selected fixtures (Shift+F)");
                    if resp.clicked() { self.focus_selected(); }
                } else {
                    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, self.camera.preset == preset, label));
                    if resp.clicked() { self.camera.view(preset, &self.show.stage); }
                }
                seg_rects.push(sr);
                seg_resps.push(resp);
                x += sw;
            }
            for (idx, &(preset, label, _)) in views.iter().enumerate() {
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
        if res.hovered() {
            let d = ctx.input(|i| i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.25);
            if d.abs() > 0.01 { self.camera.zoom(d, &self.show.stage); }
        }
        if let Some(mouse) = res.interact_pointer_pos() {
            let fx = (mouse.x - r.left()) / r.width();
            let fy = (mouse.y - r.top()) / r.height();
            let delta = res.drag_delta();
            let multi = ctx.input(|i| i.modifiers.shift || i.modifiers.command);
            if res.double_clicked() && self.tool == 0 {
                self.camera.view(0, &self.show.stage);
            } else if res.clicked() {
                if self.tool == 2 {
                    if let Some(target) = self.stage_frame.as_ref().and_then(|f| f.projection.aim_point(fx, fy, &self.show.stage)) {
                        let mut n = 0;
                        for id in self.sel.clone() {
                            let Some(f) = self.show.fixture(id).cloned() else { continue };
                            let prof = &self.show.profiles[f.profile];
                            let mut p = self.show.resolve_presets(id, self.base(id));
                            if prof.channels.iter().any(|x| x == "pan") {
                                let pan_sign = if f.invert_pan { -1. } else { 1. };
                                let tilt_sign = if f.invert_tilt { -1. } else { 1. };
                                let (pan, tilt) = aim(f.pos, target, f.rot, prof.pan, prof.tilt, p.pan * pan_sign, p.tilt * tilt_sign);
                                p.pan = pan * pan_sign;
                                p.tilt = tilt * tilt_sign;
                                p.preset_pos = None;
                                self.show.programmer.insert(id, p);
                                n += 1;
                            }
                        }
                        self.force_redraw = true;
                        self.notify(format!("Aimed {n} moving fixtures."), false);
                    }
                } else if let Some(id) = self.stage_frame.as_ref().and_then(|f| f.pick(fx, fy, &self.show.fixtures)) {
                    self.select(id, multi);
                }
            }
            if res.dragged_by(PointerButton::Secondary) || res.dragged_by(PointerButton::Middle) || res.dragged() && multi {
                self.camera.pan(delta.x, delta.y, r.height());
            } else if res.dragged() && self.tool == 0 {
                self.camera.orbit(delta.x, delta.y);
            } else if res.dragged() && (self.tool == 1 || self.tool == 3) {
                let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
                if self.transform_drag.is_none() {
                    if let Some(id) = self.stage_frame.as_ref().and_then(|f| f.pick((origin.x - r.left()) / r.width(), (origin.y - r.top()) / r.height(), &self.show.fixtures)) {
                        if !self.sel.contains(&id) && self.object != Some(id) { self.select(id, false); }
                    }
                    let mut poses: Vec<_> = self.show.fixtures.iter().filter(|f| self.sel.contains(&f.id)).map(|f| (f.id, f.pos, f.rot)).collect();
                    if let Some(o) = self.show.stage.objects.iter().find(|o| Some(o.id) == self.object && !o.surface.locked) { poses.push((o.id, o.pos, o.rot)); }
                    self.transform_drag = Some((origin, poses));
                }
                if let Some((start, poses)) = self.transform_drag.clone() {
                    if let Some((_, base, _)) = poses.first() {
                        let total = mouse - start;
                        let rotate = self.tool == 3;
                        let vertical = ctx.input(|i| i.modifiers.alt);
                        let step = if rotate { 15. } else { self.stage_snap };
                        let snap = |v: f32| if step > 0. { (v / step).round() * step } else { v };
                        let pj = self.stage_frame.as_ref().map(|f| f.projection);
                        let displacement = if rotate {
                            if vertical { v(snap(total.y * 0.5), 0., 0.) } else { v(0., snap(total.x * 0.5), 0.) }
                        } else if vertical {
                            v(0., snap(-total.y * self.camera.distance * 0.93 / r.height()), 0.)
                        } else if let Some((a, b)) = pj.and_then(|p| Some((p.plane((start.x - r.left()) / r.width(), (start.y - r.top()) / r.height(), base.y)?, p.plane(fx, fy, base.y)?))) {
                            v(snap(b.x - a.x), 0., snap(b.z - a.z))
                        } else {
                            V::default()
                        };
                        for (id, pos, rot) in poses { self.transform_selection(id, if rotate { rot + displacement } else { pos + displacement }, rotate); }
                    }
                }
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) { self.transform_drag = None; }
        let mut pills: Vec<(&str, Color32, Color32)> = Vec::new();
        if self.black { pills.push(("BLACKOUT", ALERT_FILL, Color32::WHITE)); }
        if self.blind { pills.push(("BLIND", INFO_TINT, INFO)); }
        if self.freeze.as_ref().is_some_and(|f| f.0) { pills.push(("FREEZE", ACCENT_TINT, ACCENT_HI)); }
        if self.pyro_locked { pills.push(("PYRO SAFE", WARN_TINT, WARN)); }
        if !pills.is_empty() {
            let mut x = r.center_top().x - (pills.len() as f32 * 96.0 - 6.0) * 0.5;
            for (text, bg_col, fg_col) in pills {
                let b_rect = Rect::from_min_size(pos2(x, r.top() + 10.), vec2(90., 24.));
                painter.rect_filled(b_rect, RADIUS, bg_col);
                painter.rect_stroke(b_rect, RADIUS, Stroke::new(1_f32, fg_col), StrokeKind::Inside);
                painter.text(b_rect.center(), Align2::CENTER_CENTER, text, FontId::monospace(11.5), fg_col);
                x += 96.;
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
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
            for (label, dim, tip) in [("Full", 1.0, "Set dimmer to 100%"), ("50%", 0.5, "Set dimmer to 50%"), ("0%", 0.0, "Set dimmer to 0%")] {
                if ui.add(Button::new(RichText::new(label).size(11.5)).corner_radius(cr).min_size(vec2(0., 23.))).on_hover_text(tip).clicked() {
                    self.edit_lamps(|l| l.dim = dim);
                }
            }
            if ui.add(Button::new(RichText::new("Locate").size(11.5)).corner_radius(cr).min_size(vec2(0., 23.))).on_hover_text("Full white at pan/tilt 0°").clicked() { self.locate_selected(); }
            if ui.add(Button::new(RichText::new("Home").size(11.5)).corner_radius(cr).min_size(vec2(0., 23.))).on_hover_text("Reset selected to home values").clicked() { self.home_selected(); }
            let clear_btn = Button::new(RichText::new(if sel_in_prog { "Clear" } else { "Clear all" }).size(11.5).color(if any_in_prog { INFO } else { MUTED }))
                .fill(if any_in_prog { INFO_TINT } else { LIFT })
                .stroke(Stroke::new(1_f32, if any_in_prog { INFO } else { EDGE }))
                .corner_radius(cr)
                .min_size(vec2(0., 23.));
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
                crate::ui_kit::section(ui, "INTENSITY & COLOR", |ui| {
                    if pct(ui, "Intensity", &mut p.dim) { self.edit_lamps(|l| l.dim = p.dim); }
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.color_edit_button_srgb(&mut p.rgb).changed() { self.edit_lamps(|l| { l.rgb = p.rgb; l.preset_color = None; }); }
                            ui.label(RichText::new(format!("#{:02X}{:02X}{:02X}", p.rgb[0], p.rgb[1], p.rgb[2])).monospace().size(11.).color(MUTED));
                        });
                    });
                    ui.add_space(2.);
                    ui.horizontal(|ui| {
                        for c in [[232, 240, 251], [255, 170, 87], [241, 93, 127], [166, 103, 250], [77, 147, 255], [77, 223, 221], [132, 225, 131]] {
                            let (r, res) = ui.allocate_exact_size(vec2(21., 18.), Sense::click());
                            ui.painter().rect_filled(r, RADIUS, color(c));
                            if p.rgb == c { ui.painter().rect_stroke(r, RADIUS, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Outside); }
                            if res.clicked() { self.edit_lamps(|l| { l.rgb = c; l.preset_color = None; }); }
                        }
                    });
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
        let edit = crate::position_pad::position_pad(ui, p.pan, p.tilt, profile.pan, profile.tilt, &others);
        if edit.changed() { self.edit_position(edit); }
    }

    fn extra_channels_controls(&mut self, ui: &mut Ui, f: &Fixture, profile: &Profile, collapsible: bool) {
        let extras: Vec<(usize, &String)> = profile.channels.iter().enumerate()
            .filter(|(_, a)| !matches!(a.as_str(), "red" | "green" | "blue" | "white" | "amber" | "uv" | "cyan" | "magenta" | "yellow" | "dimmer" | "pan" | "tilt" | "panFine" | "tiltFine" | "zoom" | "strobe" | "gobo" | "goboRotation" | "prism" | "prismRotation" | "focus" | "frost" | "colorWheel"))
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
    }

    fn beam_controls(&mut self, ui: &mut Ui, profile: &Profile, p: &mut Program) {
        use crate::optics::{self as op, GOBOS};
        let has = |a: &str| profile.channels.iter().any(|c| c == a);
        let o = op::optics(profile, p);
        let kind = op::kind(profile);
        small(ui, format!("{} · {:.1}° beam", match kind { op::Kind::Beam => "Beam", op::Kind::Moving => "Moving head", op::Kind::ParCan => "Conventional", op::Kind::Par => "PAR / wash" }, op::spread(kind, &o).to_degrees()));
        if has("zoom") && pct(ui, "Zoom", &mut p.zoom) { let z = p.zoom; self.edit_lamps(|l| l.zoom = z); }
        if pct(ui, "Strobe", &mut p.strobe) { let s = p.strobe; self.edit_lamps(|l| l.strobe = s); }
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
        if has("goboRotation") {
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
                self.edit_lamps(|l| l.prism = v);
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
                    self.edit_lamps(|l| l.prism_angle = p.prism_angle);
                }
                let shown = format!("{angle:.0}°");
                if locked && level(ui, "Prism angle", &mut angle, 0.0..=359., shown) { self.edit_lamps(|l| l.prism_angle = Some(angle)); }
            }
        }
        if has("prismRotation") && (!prism_on || p.prism_angle.is_none()) {
            let mut speed = p.prism_rot as f32 / 255.;
            let shown = if speed < 10. / 255. { "Slow drift".into() } else { format!("{:.0}%", speed * 100.) };
            if level(ui, "Prism rotation", &mut speed, 0.0..=1., shown) {
                let byte = (speed * 255.).round() as u8;
                p.prism_rot = byte;
                self.edit_lamps(|l| l.prism_rot = byte);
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
    }

    pub fn effects(&mut self, ui: &mut Ui, id: u32) {
        let old = self.base(id);
        let mut p = old;
        ui.horizontal(|ui| {
            ui.label("Effect");
            ComboBox::from_id_salt(ui.id().with("fx")).selected_text(FX[p.fx.min(FX.len() - 1)]).width(124.).show_ui(ui, |ui| {
                for (i, n) in FX.iter().enumerate() {
                    if ui.selectable_label(i == p.fx, *n).clicked() { self.edit_lamps(|l| l.set_fx(i)); p.set_fx(i); }
                }
            });
        });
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
            if pct(ui, "Spread", &mut p.spread) { self.edit_lamps(|l| l.spread = p.spread); }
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
            small(ui, &o.kind);
            ui.separator();
            ui.add_enabled_ui(!o.surface.locked, |ui| {
                vector_fields(ui, "Position", &mut o.pos, " m", 0.05);
                ui.add_enabled_ui(o.surface.led.is_none(), |ui| vector_fields(ui, "Dimensions", &mut o.size, " m", 0.05));
                o.size = v(o.size.x.max(0.01), o.size.y.max(0.01), o.size.z.max(0.01));
                vector_fields(ui, "Rotation", &mut o.rot, "°", 1.);
            });
            ui.horizontal(|ui| { ui.label("Material"); ui.color_edit_button_srgb(&mut o.color); });
            let mut clone = o.clone();
            ui.add_space(6.);
            ui.horizontal(|ui| {
                if crate::ui_kit::button(ui, "Duplicate", crate::ui_kit::Prominence::Secondary).clicked() && self.show.stage.objects.len() < 300 {
                    clone.id = self.show.id();
                    clone.pos.x += 0.5;
                    clone.name += " copy";
                    self.object = Some(clone.id);
                    self.show.stage.objects.push(clone);
                }
                if crate::ui_kit::button(ui, "Remove", crate::ui_kit::Prominence::Destructive).clicked() {
                    self.show.stage.objects.retain(|o| Some(o.id) != self.object);
                    self.object = None;
                }
            });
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
