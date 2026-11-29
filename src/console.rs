use crate::{desk::*, mode::{Mode, Screen}, model::*, output::Protocol, style::*};
use eframe::egui::*;
use std::{collections::BTreeSet, path::{Path, PathBuf}};

impl Desk {
    pub fn fixture_select(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            if crate::ui_kit::chip(ui, "All", self.sel.len() == self.show.fixtures.len() && !self.sel.is_empty(), None).clicked() {
                self.sel = self.show.fixtures.iter().map(|f| f.id).collect();
            }
            if crate::ui_kit::chip(ui, "None", self.sel.is_empty(), None).clicked() { self.sel.clear(); }
            for g in &self.show.groups {
                let active = !g.fixtures.is_empty() && g.fixtures.len() == self.sel.len() && g.fixtures.iter().all(|id| self.sel.contains(id));
                if crate::ui_kit::chip(ui, &g.name, active, None).clicked() {
                    self.sel = g.fixtures.iter().copied().collect();
                    self.inspector = 0;
                }
            }
        });
        if self.screen.mode() == Mode::Program && !self.show.fixtures.is_empty() {
            ui.add_space(4.);
            let badge = format!("{}/{}", self.sel.len(), self.show.fixtures.len());
            let mut pick = None;
            crate::ui_kit::disclosure(ui, "prog_fixture_grid", "Fixtures", Some(&badge), false, |ui| {
                let cols = (ui.available_width() / 74.).floor().clamp(2., 6.) as usize;
                let width = (ui.available_width() / cols as f32 - 6.).max(32.);
                ScrollArea::vertical().id_salt("live_fixture_grid").max_height(148.).show_rows(ui, 30., self.show.fixtures.len().div_ceil(cols), |ui, rows| {
                    for row in rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            for f in self.show.fixtures.iter().skip(row * cols).take(cols) {
                                let (r, res) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
                                let selected = self.sel.contains(&f.id);
                                let in_prog = self.show.programmer.contains_key(&f.id);
                                let look = self.live.get(&f.id).copied().unwrap_or(f.home);
                                let rgb = look.rendered_rgb();
                                let lit = rgb.iter().copied().max().unwrap_or(0) > 10;
                                let p = ui.painter();
                                let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
                                p.rect_filled(r, cr, if selected { ACCENT_TINT } else if res.hovered() { HOVER } else { LIFT });
                                p.rect_stroke(r.shrink(0.5), cr, Stroke::new(if selected { 1.4_f32 } else { 1.0_f32 }, if selected { ACCENT } else if in_prog { INFO } else { EDGE }), StrokeKind::Inside);
                                let swatch = if lit { color(rgb) } else { EDGE };
                                p.rect_filled(Rect::from_min_size(r.left_top() + vec2(3., 5.), vec2(3.5, r.height() - 11.)), RADIUS, swatch);
                                let dim = look.dim.clamp(0., 1.);
                                if dim > 0.01 {
                                    p.rect_filled(Rect::from_min_max(pos2(r.left() + 4., r.bottom() - 3.), pos2(r.left() + 4. + (r.width() - 8.) * dim, r.bottom() - 1.)), RADIUS, swatch);
                                }
                                if in_prog {
                                    p.circle_filled(r.right_top() + vec2(-6., 6.), 2.5, INFO);
                                }
                                let label = format!("{}.{:03}", f.universe, f.address);
                                p.text(r.center() + vec2(2., -1.), Align2::CENTER_CENTER, label, FontId::monospace(11.5), INK);
                                let prof_name = &self.show.profiles[f.profile].name;
                                if res.on_hover_text(format!("{}\n{}\nU{} · Ch {}  ·  Dim {:.0}%", f.name, prof_name, f.universe, f.address, dim * 100.)).clicked() {
                                    pick = Some(f.id);
                                }
                            }
                        });
                    }
                });
            });
            if let Some(id) = pick { self.select(id, ui.input(|i| i.modifiers.shift || i.modifiers.command)); }
        }
    }

    pub fn patch_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            heading(ui, "Fixture patch");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(ui, "+ Patch fixtures").clicked() { self.patch_dialog(); }
                if crate::ui_kit::button(ui, "Import…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Import); }
                if crate::ui_kit::button(ui, "Export…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Patch); }
            });
        });
        ui.add_space(4.);

        // Visual 512-channel DMX Universe Map
        let universes: BTreeSet<u16> = self.show.fixtures.iter().map(|f| f.universe).collect();
        if !universes.is_empty() {
            if !universes.contains(&self.mon_u) { self.mon_u = *universes.iter().next().unwrap(); }
            crate::ui_kit::card_full(ui, |ui| {
                let u = self.mon_u;
                let used: usize = self.show.fixtures.iter().filter(|f| f.universe == u).map(|f| self.show.profiles[f.profile].channels.len()).sum();
                ui.horizontal_wrapped(|ui| {
                    cap(ui, "UNIVERSE MAP");
                    for univ in &universes {
                        if crate::ui_kit::chip(ui, &format!("U{univ}"), self.mon_u == *univ, None).clicked() { self.mon_u = *univ; }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, format!("{used} / 512 ch used ({:.0}%) · {} free", used as f32 / 5.12, 512usize.saturating_sub(used)));
                    });
                });
                ui.add_space(3.);
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
                let p = ui.painter();
                p.rect_filled(bar, 4.0, SUNK);
                for f in self.show.fixtures.iter().filter(|f| f.universe == u) {
                    let span = self.show.profiles[f.profile].channels.len();
                    let x0 = bar.left() + (f.address as f32 - 1.) / 512. * bar.width();
                    let x1 = bar.left() + ((f.address as usize - 1 + span).min(512) as f32) / 512. * bar.width();
                    let slot = Rect::from_min_max(pos2(x0 + 0.5, bar.top() + 2.), pos2((x1 - 0.5).max(x0 + 2.), bar.bottom() - 2.));
                    let selected = self.sel.contains(&f.id);
                    p.rect_filled(slot, 3.0, if selected { ACCENT } else { INFO.gamma_multiply(0.55) });
                }
                p.rect_stroke(bar, 4.0, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
            });
            ui.add_space(6.);
        }

        if ui.available_width() >= 860.0 {
            let right_w = 276.0;
            let left_w = (ui.available_width() - right_w - 14.0).max(320.0);
            let pane_h = ui.available_height().max(280.);
            let table_h = (pane_h - 40.).clamp(180., 640.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left_w, pane_h), Layout::top_down(Align::Min), |ui| self.patch_table_pane(ui, table_h));
                ui.add_space(6.);
                ui.allocate_ui_with_layout(vec2(right_w, pane_h), Layout::top_down(Align::Min), |ui| self.patch_detail_pane(ui));
            });
        } else {
            ScrollArea::vertical().id_salt("patch_narrow").show(ui, |ui| {
                self.patch_table_pane(ui, 260.);
                ui.add_space(8.);
                self.patch_detail_pane(ui);
            });
        }
    }

    fn patch_table_pane(&mut self, ui: &mut Ui, max_h: f32) {
        ui.horizontal_wrapped(|ui| {
            ui.add(TextEdit::singleline(&mut self.filter).hint_text("Find fixture, profile or universe").desired_width(210.));
            small(ui, format!("{} selected", self.sel.len()));
            if crate::ui_kit::button(ui, "Select in 3D", crate::ui_kit::Prominence::Secondary).clicked() { self.go_to(Screen::Stage); self.inspector = 0; }
            if !self.sel.is_empty() {
                if crate::ui_kit::button(ui, "Locate", crate::ui_kit::Prominence::Tonal).on_hover_text("Turn selected fixtures on in white at home pan/tilt").clicked() { self.locate_selected(); }
                if crate::ui_kit::button(ui, "Remove selected", crate::ui_kit::Prominence::Destructive).clicked() { self.show.remove_fixtures(&self.sel); self.sel.clear(); }
            }
        });
        ui.add_space(4.);
        let filter = self.filter.to_lowercase();
        let mut select = None;
        ScrollArea::both().id_salt("patch_table").auto_shrink([false, false]).min_scrolled_height(max_h).max_height(max_h).show(ui, |ui| {
            Grid::new("patched_fixtures").striped(true).spacing([12., 7.]).min_row_height(27.).show(ui, |ui| {
                for h in ["", "FIXTURE", "PROFILE", "U", "ADDR", "CH", "POSITION (m)"] { cap(ui, h); }
                ui.end_row();
                for f in &self.show.fixtures {
                    let p = &self.show.profiles[f.profile];
                    if !format!("{} {} U{}", f.name, p.name, f.universe).to_lowercase().contains(&filter) { continue; }
                    let mut on = self.sel.contains(&f.id);
                    if ui.checkbox(&mut on, "").changed() { select = Some((f.id, true)); }
                    if ui.selectable_label(on, &f.name).clicked() { select = Some((f.id, ui.input(|i| i.modifiers.shift || i.modifiers.command))); }
                    small(ui, &p.name);
                    ui.monospace(format!("{:02}", f.universe));
                    ui.monospace(format!("{:03}", f.address));
                    small(ui, p.channels.len().to_string());
                    small(ui, format!("{:.2}   {:.2}   {:.2}", f.pos.x, f.pos.y, f.pos.z));
                    ui.end_row();
                }
            });
        });
        if let Some((id, multi)) = select { self.select(id, multi); }
    }

    fn patch_detail_pane(&mut self, ui: &mut Ui) {
        crate::ui_kit::section(ui, "EDIT PATCH", |ui| {
            if let Some(id) = self.sel.first().copied() {
                if let Some(f) = self.show.fixture(id).cloned() {
                    if let Some(light) = self.show.fixtures.iter_mut().find(|it| it.id == id) {
                        ui.add(TextEdit::singleline(&mut light.name).desired_width(ui.available_width()));
                    }
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        let mut u = f.universe;
                        let mut a = f.address;
                        ui.label("U");
                        let ch = ui.add(DragValue::new(&mut u).range(1..=63999)).changed();
                        ui.label("Addr");
                        if ui.add(DragValue::new(&mut a).range(1..=512)).changed() || ch {
                            if self.show.patch_ok(u, a, self.show.profiles[f.profile].channels.len(), Some(id)) {
                                let f = self.show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
                                f.universe = u;
                                f.address = a;
                            } else {
                                self.notify("That channel range is occupied.", true);
                            }
                        }
                    });
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, "Duplicate", crate::ui_kit::Prominence::Secondary).clicked() {
                            if let Some(a) = self.show.free_address(f.universe, f.profile, 1) {
                                let mut new = f.clone();
                                let old = self.base(id);
                                new.id = self.show.id();
                                new.name += " copy";
                                new.pos.x += 0.6;
                                new.address = a;
                                new.home = old;
                                let id = new.id;
                                self.show.fixtures.push(new);
                                self.select(id, false);
                            } else {
                                self.notify("No free block in this universe.", true);
                            }
                        }
                        if crate::ui_kit::button(ui, "Find free", crate::ui_kit::Prominence::Secondary).on_hover_text("Find the next free address range for a batch").clicked() {
                            self.patch_dialog();
                        }
                    });
                }
            } else {
                small(ui, "Select a fixture in the table to edit its name, universe, or DMX address.");
                ui.add_space(4.);
                if crate::ui_kit::button(ui, "Find free address", crate::ui_kit::Prominence::Secondary).clicked() { self.patch_dialog(); }
            }
        });
        ui.add_space(8.);
        crate::ui_kit::section(ui, "FIXTURE GROUPS", |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 96.).max(90.);
                ui.add(TextEdit::singleline(&mut self.group_name).hint_text("Group name").desired_width(w));
                let prom = if !self.sel.is_empty() { crate::ui_kit::Prominence::Primary } else { crate::ui_kit::Prominence::Secondary };
                if ui.add_enabled_ui(!self.sel.is_empty(), |ui| crate::ui_kit::button(ui, "Save group", prom)).inner.clicked() {
                    let id = self.show.id();
                    self.show.groups.push(Group { name: self.group_name.clone(), fixtures: self.sel.iter().copied().collect(), id, ..Default::default() });
                    self.notify("Fixture group saved.", false);
                }
            });
            ui.add_space(4.);
            if self.show.groups.is_empty() {
                small(ui, "Select fixtures and save reusable selection groups.");
            } else {
                let mut pick_group = None;
                let mut del_group = None;
                for (gi, g) in self.show.groups.iter().enumerate() {
                    let count = g.fixtures.len();
                    let all_sel = count > 0 && g.fixtures.iter().all(|id| self.sel.contains(id));
                    ui.horizontal(|ui| {
                        let label = format!("{} ({count})", if g.name.trim().is_empty() { "Group" } else { &g.name });
                        if crate::ui_kit::chip(ui, &label, all_sel, None).clicked() {
                            pick_group = Some(g.fixtures.clone());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_sized(vec2(22., 22.), Button::new("×").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Delete group").clicked() {
                                del_group = Some(gi);
                            }
                        });
                    });
                }
                if let Some(ids) = pick_group { self.sel = ids.into_iter().collect(); }
                if let Some(gi) = del_group { self.show.groups.remove(gi); }
            }
        });
    }

    pub fn live_panel(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("live_all").show(ui, |ui| {
            ui.horizontal(|ui| {
                heading(ui, "Scenes");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(DragValue::new(&mut self.prog_fade).range(0.0..=10.0).speed(0.1).suffix("s").prefix("Fade "));
                    let b = self.blind;
                    if crate::ui_kit::chip(ui, "Blind", b, Some(INFO)).clicked() { self.set_blind(!b); }
                    if self.blind && crate::ui_kit::button(ui, "Apply", crate::ui_kit::Prominence::Primary).clicked() { self.apply_blind(); }
                });
            });
            self.fixture_select(ui);
            ui.add_space(6.);
            if ui.available_width() < 680. {
                self.looks_panel(ui);
                ui.separator();
                self.fixture_inspector(ui);
            } else {
                let right_w = (ui.available_width() * 0.36).clamp(300., 430.);
                let left_w = (ui.available_width() - right_w - 18.).max(260.);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(left_w, 0.), Layout::top_down(Align::Min), |ui| self.looks_panel(ui));
                    ui.separator();
                    ui.allocate_ui_with_layout(vec2(right_w, 0.), Layout::top_down(Align::Min), |ui| self.fixture_inspector(ui));
                });
            }
        });
    }

    pub(crate) fn looks_panel(&mut self, ui: &mut Ui) {
        crate::ui_kit::card_full(ui, |ui| {
            cap(ui, "SCENE BANK");
            ui.horizontal_wrapped(|ui| {
                small(ui, "Page");
                ComboBox::from_id_salt("live_page").selected_text(&self.show.pages[self.scene_page]).show_ui(ui, |ui| {
                    for (i, n) in self.show.pages.iter().enumerate() { ui.selectable_value(&mut self.scene_page, i, n); }
                });
                ui.add(TextEdit::singleline(&mut self.new_page).desired_width(90.));
                if ui.add_enabled(self.show.pages.len() < 20, Button::new("+ Page")).clicked() {
                    self.show.pages.push(self.new_page.clone());
                    self.scene_page = self.show.pages.len() - 1;
                }
                ui.checkbox(&mut self.show.exclusive, "Exclusive");
            });
            ui.add_space(4.);
            let scenes: Vec<_> = self.show.scenes.iter().filter(|s| s.page == self.scene_page)
                .map(|s| (s.id, s.name.clone(), s.color, s.fade, s.flash, s.chase.steps.len() > 1))
                .collect();
            if scenes.is_empty() {
                small(ui, "No scenes on this page yet.");
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6., 6.);
                    for (id, name, c, fade, flash, chase) in scenes {
                        let active = self.show.on_air.contains(&id);
                        let editing = self.edit_scene == Some(id);
                        let co = color(c);
                        let (r, res) = ui.allocate_exact_size(vec2(142., 46.), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, crate::ui_kit::HIG_RADIUS, if editing { ACCENT_TINT } else if res.hovered() { HOVER } else { LIFT });
                        p.rect_stroke(r.shrink(0.5), crate::ui_kit::HIG_RADIUS, Stroke::new(if editing { 1.5_f32 } else { 1.0_f32 }, if editing { ACCENT } else if active { co } else { EDGE }), StrokeKind::Inside);
                        p.rect_filled(Rect::from_min_size(r.left_top() + vec2(3., 6.), vec2(4., r.height() - 12.)), 2.0, co);
                        p.text(r.left_top() + vec2(12., 7.), Align2::LEFT_TOP, &name, FontId::proportional(13.), INK);
                        let tag = if active { "ON AIR" } else if flash { "FLASH" } else if chase { "CHASE" } else { "SCENE" };
                        p.text(r.left_bottom() + vec2(12., -6.), Align2::LEFT_BOTTOM, format!("{tag} · {fade:.1}s"), FontId::proportional(10.5), if active { co } else { MUTED });
                        if active { p.circle_filled(r.right_top() + vec2(-9., 10.), 3., co); }
                        if res.double_clicked() {
                            self.edit_scene = Some(id);
                            self.switch_scene(id, false, None);
                        } else if res.clicked() {
                            self.edit_scene = Some(id);
                        }
                        if res.secondary_clicked() {
                            self.switch_scene(id, false, None);
                        }
                    }
                });
            }
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.add(TextEdit::singleline(&mut self.new_scene).desired_width(150.));
                if primary(ui, "Record look").clicked() { self.record(); }
                ui.checkbox(&mut self.selected_only, "Selected only");
            });
        });
        ui.add_space(8.);

        crate::ui_kit::card_full(ui, |ui| {
            cap(ui, "PRESETS POOL");
            crate::ui_kit::segmented(
                ui,
                "preset_kind_seg",
                &mut self.preset_kind,
                &[
                    (PresetKind::All, "All", "Show all preset kinds"),
                    (PresetKind::Position, "Position", "Pan/tilt position presets"),
                    (PresetKind::Color, "Color", "Color presets"),
                    (PresetKind::Beam, "Beam", "Gobo, prism, zoom & frost presets"),
                    (PresetKind::Dimmer, "Dimmer", "Intensity presets"),
                ],
            );
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.add(TextEdit::singleline(&mut self.preset_name).desired_width(130.).hint_text("Preset name"));
                if crate::ui_kit::button(ui, "Store preset", crate::ui_kit::Prominence::Primary).clicked() {
                    let kind = self.preset_kind;
                    let name = self.preset_name.clone();
                    self.store_preset(kind, &name);
                    self.preset_name.clear();
                }
            });
            ui.add_space(4.);
            let presets: Vec<_> = self.show.presets.iter()
                .filter(|p| self.preset_kind == PresetKind::All || p.kind == self.preset_kind)
                .map(|p| (p.id, p.name.clone(), p.kind, p.universal.map(|u| u.rgb).unwrap_or([120, 140, 180])))
                .collect();
            if presets.is_empty() {
                small(ui, "No selective presets yet. Set attributes and click Store preset.");
            } else {
                let mut act_apply = None;
                let mut act_update = None;
                let mut act_del = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6., 6.);
                    for (pid, pname, pkind, rgb) in presets {
                        let ktag = match pkind {
                            PresetKind::All => "ALL",
                            PresetKind::Position => "POS",
                            PresetKind::Color => "COL",
                            PresetKind::Beam => "BEAM",
                            PresetKind::Dimmer => "DIM",
                        };
                        Frame::new().fill(LIFT).stroke(Stroke::new(1_f32, EDGE)).corner_radius(RADIUS).inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if matches!(pkind, PresetKind::Color | PresetKind::All) {
                                    let (sw, _) = ui.allocate_exact_size(vec2(8., 16.), Sense::hover());
                                    ui.painter().rect_filled(sw, RADIUS, color(rgb));
                                }
                                if ui.button(RichText::new(format!("{ktag} · {pname}")).size(12.).color(INK)).clicked() {
                                    act_apply = Some(pid);
                                }
                                if ui.small_button("Upd").on_hover_text("Update preset & linked scenes").clicked() {
                                    act_update = Some(pid);
                                }
                                if ui.small_button("×").on_hover_text("Delete preset").clicked() {
                                    act_del = Some(pid);
                                }
                            });
                        });
                    }
                });
                if let Some(pid) = act_apply { self.apply_preset(pid); }
                if let Some(pid) = act_update { self.update_preset(pid); }
                if let Some(pid) = act_del { self.delete_preset(pid); }
            }
        });
        ui.add_space(8.);

        if let Some(id) = self.edit_scene {
            let mut do_fire = false;
            let mut do_update = false;
            let mut do_add_cue = false;
            let mut do_delete = false;
            let active = self.show.on_air.contains(&id);
            let pages = self.show.pages.clone();
            if let Some(sc) = self.show.scenes.iter_mut().find(|s| s.id == id) {
                crate::ui_kit::card_full(ui, |ui| {
                    ui.horizontal(|ui| {
                        cap(ui, "EDIT SCENE");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            small(ui, if active { "On air" } else { "Standby" });
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut sc.color);
                        ui.text_edit_singleline(&mut sc.name);
                    });
                    pct(ui, "Scene level", &mut sc.level);
                    if sc.chase.steps.len() > 1 {
                        let ch = &mut sc.chase;
                        ui.label(format!("{} chase steps", ch.steps.len()));
                        ui.checkbox(&mut ch.sync, "Sync to tempo");
                        if ch.sync {
                            ComboBox::from_id_salt("step_beats").selected_text(format!("{} beats", ch.beats)).show_ui(ui, |ui| {
                                for b in [0.25, 0.5, 1., 2., 4., 8., 16.] { ui.selectable_value(&mut ch.beats, b, format!("{b} beats")); }
                            });
                        } else {
                            ui.add(DragValue::new(&mut ch.seconds).speed(0.05).range(0.05..=120.).suffix(" s / step"));
                        }
                        pct(ui, "Step fade", &mut ch.crossfade);
                        ui.horizontal_wrapped(|ui| {
                            for (i, n) in ["Loop", "Once", "Bounce", "Random"].iter().enumerate() { ui.selectable_value(&mut ch.mode, i, *n); }
                            ui.add(DragValue::new(&mut ch.speed).speed(0.05).range(0.125..=8.).suffix(" ×"));
                        });
                        ui.collapsing("Step lengths", |ui| for (i, step) in ch.steps.iter_mut().enumerate() {
                            ui.horizontal(|ui| { ui.label(format!("Step {}", i + 1)); ui.add(DragValue::new(&mut step.length).range(0.5..=4.).speed(0.5).suffix(" ×")); });
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Fade");
                        ui.add(DragValue::new(&mut sc.fade).range(0.0..=120.).speed(0.05).suffix(" s"));
                        ui.label("Merge");
                        crate::ui_kit::segmented_compact(
                            ui,
                            ("scene_merge", id),
                            &mut sc.merge,
                            &[
                                (MergeMode::Htp, "HTP", "Highest Takes Precedence"),
                                (MergeMode::Ltp, "LTP", "Latest Takes Precedence"),
                                (MergeMode::Temp, "Temp", "Proportional blend by scene level"),
                            ],
                        );
                        ui.checkbox(&mut sc.flash, "Momentary flash");
                        ComboBox::from_id_salt("move_scene").selected_text(&pages[sc.page]).show_ui(ui, |ui| {
                            for (i, n) in pages.iter().enumerate() { ui.selectable_value(&mut sc.page, i, n); }
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, if active { "Turn off" } else { "Fire scene" }, crate::ui_kit::Prominence::Tonal).clicked() { do_fire = true; }
                        if crate::ui_kit::button(ui, "Update look", crate::ui_kit::Prominence::Secondary).clicked() { do_update = true; }
                        if crate::ui_kit::button(ui, "Add to cue list", crate::ui_kit::Prominence::Secondary).clicked() { do_add_cue = true; }
                        if crate::ui_kit::button(ui, "Delete", crate::ui_kit::Prominence::Destructive).clicked() { do_delete = true; }
                    });
                });
                ui.add_space(8.);
            }
            if do_fire { self.switch_scene(id, false, None); }
            if do_update {
                let mut looks = self.source();
                if self.selected_only { looks.retain(|i, _| self.sel.contains(i)); }
                if let Some(sc) = self.show.scenes.iter_mut().find(|s| s.id == id) {
                    if self.selected_only { sc.looks.extend(looks); } else { sc.looks = looks; }
                }
                self.notify("Updated scene.", false);
            }
            if do_add_cue { self.append_cue(id); }
            if do_delete {
                self.show.scenes.retain(|s| s.id != id);
                self.show.cues.retain(|c| c.action != CueAction::Look || c.scene != id);
                self.show.on_air.retain(|i| *i != id);
                self.edit_scene = None;
                self.cue = None;
            }
        }

        crate::ui_kit::card_full(ui, |ui| {
            ui.collapsing("Step chase builder", |ui| {
                let count = self.draft_steps.len();
                small(ui, format!("{count} recorded steps"));
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(count < 128 && !self.show.fixtures.is_empty(), Button::new("+ Capture step")).clicked() {
                        let mut looks = self.source();
                        if self.selected_only { looks.retain(|id, _| self.sel.contains(id)); }
                        if !looks.is_empty() { self.draft_steps.push(crate::playback::Step { looks, length: 1. }); }
                    }
                    if ui.add_enabled(count > 0, Button::new("Undo step")).clicked() { self.draft_steps.pop(); }
                    if ui.add_enabled(count >= 2, accent_button("Record chase")).clicked() {
                        let looks = self.draft_steps[0].looks.clone();
                        let color = looks.values().next().map(|p| p.rgb).unwrap_or([160, 95, 232]);
                        let id = self.show.id();
                        let name = if self.new_scene.trim().is_empty() || self.new_scene == "New scene" { format!("Chase {}", self.show.scenes.len() + 1) } else { self.new_scene.clone() };
                        self.show.scenes.push(crate::model::Scene { id, name, color, page: self.scene_page, flash: false, fade: 0.5, level: 1., looks, chase: crate::playback::Chase { steps: std::mem::take(&mut self.draft_steps), ..Default::default() }, merge: MergeMode::default() });
                        self.switch_scene(id, true, Some(0.));
                        self.edit_scene = Some(id);
                        self.selected_cue_scene = id;
                    }
                });
            });
            ui.separator();
            cap(ui, "PALETTES");
            ui.horizontal_wrapped(|ui| {
                ui.add(TextEdit::singleline(&mut self.palette_name).desired_width(140.));
                if ui.button("+ Save palette").clicked() {
                    if let Some(id) = self.sel.first() { self.show.palettes.push((self.palette_name.clone(), self.base(*id))); }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (name, p) in self.show.palettes.clone() {
                    if ui.button(RichText::new(name).color(color(p.rgb))).clicked() { self.edit_lamps(|l| *l = p); }
                }
            });
        });
    }

    fn append_cue(&mut self, id: u32) {
        if let Some(s) = self.show.scene(id) {
            let t = self.show.cues.iter().map(|c| c.at + c.hold.max(c.fade)).fold(0., f32::max);
            self.show.cues.push(Cue { scene: id, name: s.name.clone(), at: snap(t, self.show.bpm, self.snap), fade: s.fade, hold: 5., follow: false, track: self.cue_track, timed: true, action: CueAction::Look, ..Default::default() });
        }
    }

    pub fn cues_panel(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            heading(ui, "Cue list");
            ui.add_space(10.);
            if ui.button("‹ Back").clicked() { self.go(true); }
            if primary(ui, "GO ›").clicked() { self.go(false); }
            if ui.button(if self.playing { "Pause cues" } else { "Play cues" }).clicked() {
                self.playing = !self.playing;
                self.tc_run = false;
                if self.playing && self.cue.is_none() { self.fire_cue(0); }
            }
            ui.checkbox(&mut self.auto_follow, "Auto follow");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(i) = self.cue {
                    if let Some(c) = self.show.cues.get(i) {
                        ui.label(RichText::new(format!("Active: {:02} {}", i + 1, c.name)).size(12.5).strong().color(INFO));
                    }
                }
            });
        });
        ui.add_space(4.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tc(self.playhead, self.show.fps)).monospace().size(24.).color(INFO));
                ui.add_space(8.);
                if ui.button(if self.tc_run { "Pause clock" } else { "Run timecode" }).clicked() {
                    self.tc_run = !self.tc_run;
                    self.playing = false;
                }
                if ui.button("Rewind").clicked() { self.playhead = 0.; self.cue = None; self.tc_run = false; }
                if ui.add(DragValue::new(&mut self.playhead).range(0.0..=86400.).speed(0.1).suffix(" s")).changed() { self.player.stop(); }
                ComboBox::from_id_salt("fps").selected_text(format!("{} fps", self.show.fps)).show_ui(ui, |ui| {
                    for r in [24, 25, 30] { ui.selectable_value(&mut self.show.fps, r, format!("{r} fps")); }
                });
                ui.add(DragValue::new(&mut self.show.bpm).range(20.0..=400.).suffix(" BPM"));
                if ui.button("Tap").clicked() { self.tap(); }
            });
            ui.add_space(4.);
            // Visual Interactive Cue Timeline Strip
            let total_dur = self.show.cues.iter().filter(|c| c.timed).map(|c| c.at + c.hold.max(c.fade)).fold(30.0f32, f32::max);
            let total_dur = self.show.music.as_ref().map_or(total_dur, |m| total_dur.max(m.duration));
            let (tl_rect, tl_res) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click_and_drag());
            let p = ui.painter_at(tl_rect);
            p.rect_filled(tl_rect, RADIUS, SUNK);
            let mut sec = 0.0f32;
            let step_s = if total_dur > 180. { 30. } else if total_dur > 60. { 10. } else { 5. };
            while sec <= total_dur {
                let x = tl_rect.left() + (sec / total_dur) * tl_rect.width();
                p.line_segment([pos2(x, tl_rect.bottom() - 7.), pos2(x, tl_rect.bottom())], Stroke::new(1_f32, EDGE));
                if x < tl_rect.right() - 22. {
                    p.text(pos2(x + 3., tl_rect.bottom() - 2.), Align2::LEFT_BOTTOM, format!("{sec:.0}s"), FontId::monospace(8.5), MUTED);
                }
                sec += step_s;
            }
            for (i, c) in self.show.cues.iter().enumerate() {
                if !c.timed { continue; }
                let x = tl_rect.left() + (c.at / total_dur).clamp(0., 1.) * tl_rect.width();
                let col = match c.action {
                    CueAction::Blackout { .. } => ALERT,
                    CueAction::Strobe { .. } => WARN,
                    CueAction::Look => self.show.scene(c.scene).map(|s| color(s.color)).unwrap_or(ACCENT),
                };
                let active = self.cue == Some(i);
                p.line_segment([pos2(x, tl_rect.top() + 2.), pos2(x, tl_rect.bottom() - 10.)], Stroke::new(if active { 2.5_f32 } else { 1.5_f32 }, col));
                p.circle_filled(pos2(x, tl_rect.top() + 6.), if active { 4. } else { 3. }, col);
                p.text(pos2(x + 5., tl_rect.top() + 3.), Align2::LEFT_TOP, format!("{:02}", i + 1), FontId::monospace(9.5), if active { Color32::WHITE } else { MUTED });
            }
            let ph_x = tl_rect.left() + (self.playhead / total_dur).clamp(0., 1.) * tl_rect.width();
            p.line_segment([pos2(ph_x, tl_rect.top()), pos2(ph_x, tl_rect.bottom())], Stroke::new(2_f32, INFO));
            p.rect_stroke(tl_rect, RADIUS, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
            if (tl_res.clicked() || tl_res.dragged()) && tl_res.interact_pointer_pos().is_some() {
                let pos = tl_res.interact_pointer_pos().unwrap();
                self.playhead = ((pos.x - tl_rect.left()) / tl_rect.width()).clamp(0., 1.) * total_dur;
                self.player.stop();
            }
        });

        ui.collapsing("Reference audio & automatic timecode", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.track_job.is_none(), Button::new("Load reference audio…")).clicked() { self.ask_file(FileAction::Music); }
                if self.track_job.is_some() { ui.spinner(); small(ui, "Analysing track…"); }
                if let Some(t) = &self.show.music { small(ui, format!("{}   ·   {:.2} BPM", Path::new(&t.path).file_name().unwrap_or_default().to_string_lossy(), t.bpm)); }
            });
            if let Some(t) = &self.show.music {
                let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
                let p = ui.painter_at(r);
                p.rect_filled(r, RADIUS, LIFT);
                for (i, amp) in t.waveform.iter().enumerate() {
                    let x = r.left() + r.width() * i as f32 / t.waveform.len() as f32;
                    let d = amp * 17.;
                    p.line_segment([pos2(x, r.center().y - d), pos2(x, r.center().y + d)], Stroke::new(2_f32, ACCENT));
                }
                if res.clicked() { if let Some(pos) = res.interact_pointer_pos() { self.playhead = ((pos.x - r.left()) / r.width() * t.duration).max(0.); self.player.stop(); } }
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.music_sections, true, "Song sections");
                    ui.selectable_value(&mut self.music_sections, false, "Fixed bars");
                    if !self.music_sections { ui.add(DragValue::new(&mut self.every_bars).range(1..=32).suffix(" bars")); }
                    ui.checkbox(&mut self.only_empty, "Untimed cues only");
                    if ui.button("Set cue times").clicked() {
                        let existing: Vec<_> = self.show.cues.iter().map(|c| c.timed.then_some(c.at)).collect();
                        let times = t.assign(&existing, self.music_sections, self.every_bars, self.only_empty);
                        let n = times.iter().flatten().count();
                        for (c, v) in self.show.cues.iter_mut().zip(times) { if let Some(v) = v { c.at = v; c.timed = true; } }
                        self.msg = format!("Placed {n} cues on the audio grid.");
                        self.msg_error = false;
                        self.status_time = self.time;
                    }
                });
            }
        });
        ui.add_space(4.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let name = self.show.scene(self.selected_cue_scene).map(|s| s.name.clone()).unwrap_or_else(|| "Choose scene".into());
                ComboBox::from_id_salt("cue_src").selected_text(name).show_ui(ui, |ui| {
                    for s in &self.show.scenes { ui.selectable_value(&mut self.selected_cue_scene, s.id, &s.name); }
                });
                if primary(ui, "+ Add cue").clicked() { self.append_cue(self.selected_cue_scene); }
                ui.separator();
                for (name, action) in [("+ Blackout", CueAction::Blackout { all: true }), ("+ Strobe", CueAction::Strobe { duration: 1., rate: self.strobe_rate, mode: self.strobe_mode, white: self.strobe_white })] {
                    if crate::ui_kit::button(ui, name, crate::ui_kit::Prominence::Secondary).clicked() {
                        let at = self.show.cues.iter().map(|c| c.at + c.hold).fold(0., f32::max);
                        self.show.cues.push(Cue { scene: 0, name: name[2..].into(), at, fade: 0., hold: 1., follow: false, track: self.cue_track, timed: true, action, ..Default::default() });
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Snap");
                let opts = ["Off", "Quarter beat", "Beat", "Bar"];
                ComboBox::from_id_salt("snap").selected_text(opts[self.snap]).show_ui(ui, |ui| {
                    for (i, n) in opts.iter().enumerate() { ui.selectable_value(&mut self.snap, i, *n); }
                });
                ui.separator();
                ui.label("Track");
                ComboBox::from_id_salt("cue_track").selected_text(&self.show.tracks[self.cue_track]).show_ui(ui, |ui| {
                    for (i, n) in self.show.tracks.iter().enumerate() { ui.selectable_value(&mut self.cue_track, i, n); }
                });
                ui.add(TextEdit::singleline(&mut self.new_track).desired_width(105.).hint_text("Track name"));
                if ui.add_enabled(!self.new_track.trim().is_empty() && self.show.tracks.len() < 16, Button::new("+ Track").corner_radius(crate::ui_kit::HIG_RADIUS)).clicked() {
                    self.show.tracks.push(self.new_track.trim().to_string());
                    self.cue_track = self.show.tracks.len() - 1;
                    self.new_track.clear();
                }
            });
        });
        ui.add_space(6.);

        let mut go = None;
        let mut remove = None;
        let mut reorder = None;
        ScrollArea::both().id_salt("cues_table").show(ui, |ui| {
            Grid::new("cue_grid").striped(true).spacing([8., 6.]).min_row_height(28.).show(ui, |ui| {
                for h in ["#", "NAME", "TRACK", "TC", "AT (s)", "DELAY", "FADE", "HOLD", "MIB", "FOLLOW", "ORDER", ""] { cap(ui, h); }
                ui.end_row();
                for (i, c) in self.show.cues.iter_mut().enumerate() {
                    ui.push_id(i, |ui| { if pill(ui, &format!("{:02}  ›", i + 1), self.cue == Some(i)).clicked() { go = Some(i); } });
                    ui.add_sized([118., 25.], TextEdit::singleline(&mut c.name));
                    ComboBox::from_id_salt(("track_for", i)).width(72.).selected_text(&self.show.tracks[c.track]).show_ui(ui, |ui| {
                        for (k, n) in self.show.tracks.iter().enumerate() { ui.selectable_value(&mut c.track, k, n); }
                    });
                    ui.checkbox(&mut c.timed, "");
                    if ui.add(DragValue::new(&mut c.at).range(0.0..=86400.).speed(0.05)).drag_stopped() { c.at = snap(c.at, self.show.bpm, self.snap); }
                    ui.add(DragValue::new(&mut c.delay).range(0.0..=120.).speed(0.05));
                    ui.add(DragValue::new(&mut c.fade).range(0.0..=120.).speed(0.05));
                    ui.add(DragValue::new(&mut c.hold).range(0.05..=3600.).speed(0.1));
                    ui.checkbox(&mut c.mib, "").on_hover_text("Move-In-Black: pre-position dark fixtures before this cue");
                    ui.checkbox(&mut c.follow, "");
                    ui.horizontal(|ui| {
                        if ui.small_button("↑").clicked() && i > 0 { reorder = Some((i, i - 1)); }
                        if ui.small_button("↓").clicked() { reorder = Some((i, i + 1)); }
                    });
                    if ui.add_sized(vec2(24., 22.), Button::new("×").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Remove cue").clicked() { remove = Some(i); }
                    ui.end_row();
                }
            });
        });
        if let Some(i) = go { self.fire_cue(i); }
        if let Some(i) = remove { self.show.cues.remove(i); self.cue = None; }
        if let Some((a, b)) = reorder { if b < self.show.cues.len() { self.show.cues.swap(a, b); self.cue = None; } }
    }

    pub fn pixels_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            heading(ui, "Pixel mapper");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Import image…").clicked() { self.ask_file(FileAction::Image); }
            });
        });
        ui.add_space(4.);
        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let p = &mut self.show.pixels;
                crate::ui_kit::segmented_compact(
                    ui,
                    "pixel_mode_seg",
                    &mut p.mode,
                    &[
                        (0, "Bands", "Moving color bands"),
                        (1, "Ripple", "Radial wave ripple"),
                        (2, "Checker", "Animated checkerboard"),
                        (3, "Image", "Imported image"),
                    ],
                );
                ui.separator();
                ui.color_edit_button_srgb(&mut p.colors[0]);
                ui.color_edit_button_srgb(&mut p.colors[1]);
                ui.checkbox(&mut p.mirrored, "Mirror");
            });
            ui.horizontal_wrapped(|ui| {
                let p = &mut self.show.pixels;
                ui.label("Grid");
                ui.add(DragValue::new(&mut p.cols).range(1..=64));
                ui.label("×");
                ui.add(DragValue::new(&mut p.rows).range(1..=64));
                ui.label("Speed");
                ui.add(DragValue::new(&mut p.speed).range(-8.0..=8.).speed(0.05));
                ui.label("Scale");
                ui.add(DragValue::new(&mut p.scale).range(0.1..=12.).speed(0.05));
            });
        });
        ui.add_space(6.);
        let has_sidebar = self.sidebar && ui.ctx().screen_rect().width() > 760.;
        let reserve_bottom = if has_sidebar { 48. } else { 120. };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - reserve_bottom).clamp(85., 420.)), Sense::hover());
        let p = &self.show.pixels;
        let paint = ui.painter_at(rect);
        paint.rect_filled(rect, crate::ui_kit::HIG_RADIUS, CARD);
        paint.rect_stroke(rect, crate::ui_kit::HIG_RADIUS, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
        let sq = ((rect.width() - 16.) / p.cols as f32).min((rect.height() - 16.) / p.rows as f32);
        let min = rect.center() - vec2(p.cols as f32 * sq, p.rows as f32 * sq) * 0.5;
        for y in 0..p.rows {
            for x in 0..p.cols {
                let c = p.sample(p.mode, (x as f32 + 0.5) / p.cols as f32, (y as f32 + 0.5) / p.rows as f32, self.beat);
                paint.rect_filled(Rect::from_min_size(min + vec2(x as f32 * sq, y as f32 * sq), vec2(sq, sq)).shrink((sq * 0.06).clamp(0.5, 3.)), (sq * 0.2).min(RADIUS as f32), color(c));
            }
        }
        ui.add_space(6.);
        if !has_sidebar {
            self.fixture_select(ui);
        }
        ui.horizontal_wrapped(|ui| {
            let prom = if !self.sel.is_empty() { crate::ui_kit::Prominence::Primary } else { crate::ui_kit::Prominence::Secondary };
            if ui.add_enabled_ui(!self.sel.is_empty(), |ui| crate::ui_kit::button(ui, "Apply to selected fixtures", prom)).inner.clicked() {
                let mode = self.show.pixels.mode;
                self.edit_lamps(|l| { l.set_fx(12 + mode); l.dim = 1.; });
                self.notify("Pixel map applied to the selected fixtures.", false);
            }
            if crate::ui_kit::button(ui, "View on stage", crate::ui_kit::Prominence::Secondary).clicked() { self.go_to(Screen::Looks); }
            small(ui, format!("{} fixtures selected", self.sel.len()));
        });
    }

    pub fn outputs_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            heading(ui, "Outputs");
            badge(ui, if self.output.enabled() { OK } else { MUTED }, if self.output.enabled() { "Transmitting live DMX" } else { "Simulation" });
        });
        ui.add_space(4.);
        crate::ui_kit::card_full(ui, |ui| {
            let mut scan_artnet = false;
            let mut scan_usb = false;
            ui.horizontal_wrapped(|ui| {
                let on = self.output.enabled();
                ui.add_enabled_ui(!on, |ui| {
                    crate::ui_kit::segmented_compact(
                        ui,
                        "output_protocol_seg",
                        &mut self.output.protocol,
                        &[
                            (Protocol::ArtNet, Protocol::ArtNet.name(), "Art-Net UDP DMX"),
                            (Protocol::Sacn, Protocol::Sacn.name(), "Streaming ACN (E1.31)"),
                            (Protocol::UsbDmxPro, Protocol::UsbDmxPro.name(), "USB DMX Pro serial"),
                        ],
                    );
                    if self.output.protocol == Protocol::UsbDmxPro {
                        ui.label("Port");
                        ComboBox::from_id_salt("usb_port_sel").width(185.).selected_text(if self.output.usb_port.is_empty() { "Select serial port…" } else { &self.output.usb_port }).show_ui(ui, |ui| {
                            for port in &self.usb_ports {
                                ui.selectable_value(&mut self.output.usb_port, port.clone(), port);
                            }
                        });
                        if ui.small_button("Scan USB").clicked() { scan_usb = true; }
                        ui.label("Universe");
                        ui.add(DragValue::new(&mut self.output.usb_universe).range(1..=63999));
                    } else {
                        ui.label("Destination");
                        ui.add(TextEdit::singleline(&mut self.output.dest).desired_width(145.));
                        if self.output.protocol == Protocol::ArtNet {
                            if ui.small_button("Broadcast").on_hover_text("255.255.255.255 (all Art-Net nodes)").clicked() { self.output.dest = "255.255.255.255".into(); }
                            if ui.small_button("Localhost").clicked() { self.output.dest = "127.0.0.1".into(); }
                            if ui.add_enabled_ui(self.artnet_scan.is_none(), |ui| crate::ui_kit::button(ui, "Scan nodes", crate::ui_kit::Prominence::Secondary)).inner.clicked() { scan_artnet = true; }
                        } else {
                            ui.label("Priority");
                            ui.add(DragValue::new(&mut self.output.priority).range(0..=200));
                            if ui.small_button("Multicast").clicked() { self.output.dest = "multicast".into(); }
                            if ui.small_button("Localhost").clicked() { self.output.dest = "127.0.0.1".into(); }
                        }
                    }
                });
                let prom = if on { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Primary };
                if crate::ui_kit::button(ui, if on { "Stop output" } else { "Start output" }, prom).clicked() {
                    if on {
                        self.output.stop();
                        self.notify("DMX output stopped.", false);
                    } else if self.output.protocol == Protocol::ArtNet && self.show.fixtures.iter().any(|f| f.universe > 32768) {
                        self.notify("Art-Net accepts show universes 1–32768.", true);
                    } else {
                        match self.output.start() {
                            Ok(()) => self.notify("DMX output started.", false),
                            Err(e) => self.notify(format!("Could not start output. {e}"), true),
                        }
                    }
                }
            });
            if scan_usb { self.refresh_usb_ports(); }
            if scan_artnet { self.start_artnet_discovery(); }
            if self.output.protocol == Protocol::ArtNet && !self.artnet_nodes.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    small(ui, "Discovered:");
                    for n in &self.artnet_nodes {
                        let label = if n.short_name.is_empty() { format!("{}", n.ip) } else { format!("{} ({})", n.short_name, n.ip) };
                        if crate::ui_kit::chip(ui, &label, self.output.dest == n.ip.to_string(), None).clicked() {
                            self.output.dest = n.ip.to_string();
                        }
                    }
                });
            }
            let port_desc = match self.output.protocol {
                Protocol::ArtNet => "UDP 6454",
                Protocol::Sacn => "UDP 5568",
                Protocol::UsbDmxPro => "Enttec Pro 57600 8N2",
            };
            small(ui, format!("{} packets sent   ·   {port_desc}   ·   40 Hz", self.output.sent));
        });
        ui.add_space(8.);

        let patched_universes: BTreeSet<u16> = self.show.fixtures.iter().map(|f| f.universe).collect();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("DMX monitor").size(16.).strong());
            ui.add_space(6.);
            for univ in &patched_universes {
                if crate::ui_kit::chip(ui, &format!("U{univ}"), self.mon_u == *univ, None).clicked() { self.mon_u = *univ; }
            }
            ui.label("Universe");
            ui.add(DragValue::new(&mut self.mon_u).range(1..=63999));
            crate::ui_kit::segmented_compact(
                ui,
                "dmx_mon_page_seg",
                &mut self.mon_page,
                &[
                    (0, "1–128", "Channels 1 to 128"),
                    (1, "129–256", "Channels 129 to 256"),
                    (2, "257–384", "Channels 257 to 384"),
                    (3, "385–512", "Channels 385 to 512"),
                ],
            );
        });
        ui.add_space(4.);
        let empty = [0; 512];
        let levels = self.levels.get(&self.mon_u).unwrap_or(&empty).to_owned();
        if self.park_selected.is_some() || !self.parked.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if let Some(ch) = self.park_selected {
                    let is_parked = self.parked.contains_key(&(self.mon_u, ch));
                    let mut val = self.parked.get(&(self.mon_u, ch)).copied().unwrap_or(levels[ch]);
                    ui.label(RichText::new(format!("Test / Park U{}.Ch {:03}", self.mon_u, ch + 1)).color(if is_parked { WARN } else { INK }));
                    if crate::ui_kit::inline_slider(ui, &mut val, 0..=255, 130.).changed() {
                        self.parked.insert((self.mon_u, ch), val);
                    }
                    ui.monospace(format!("{val:3}"));
                    if ui.small_button("255").clicked() { self.parked.insert((self.mon_u, ch), 255); }
                    if ui.small_button("0").clicked() { self.parked.insert((self.mon_u, ch), 0); }
                    if is_parked && ui.small_button("Unpark").clicked() { self.parked.remove(&(self.mon_u, ch)); }
                }
                if !self.parked.is_empty() {
                    badge(ui, WARN, &format!("{} parked", self.parked.len()));
                    if ui.small_button("Clear parked").clicked() { self.parked.clear(); }
                }
            });
            ui.add_space(4.);
        }
        let mut labels: Vec<Option<(&str, &str)>> = vec![None; 512];
        for f in self.show.fixtures.iter().filter(|f| f.universe == self.mon_u) {
            let prof = &self.show.profiles[f.profile];
            for (k, attr) in prof.channels.iter().enumerate() {
                let ch = f.address as usize - 1 + k;
                if ch < 512 { labels[ch] = Some((&f.name, attr.as_str())); }
            }
        }
        ScrollArea::vertical().show(ui, |ui| {
            let cols = ((ui.available_width() / 54.).floor() as usize).clamp(4, 16);
            let w = (ui.available_width() - (cols - 1) as f32 * 4.) / cols as f32;
            for start in (0..128).step_by(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for j in start..(start + cols).min(128) {
                        let a = self.mon_page * 128 + j;
                        let n = levels[a];
                        let is_parked = self.parked.contains_key(&(self.mon_u, a));
                        let is_sel = self.park_selected == Some(a);
                        let (r, res) = ui.allocate_exact_size(vec2(w, 38.), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, RADIUS, if is_parked { WARN_TINT } else if n > 0 { LIFT } else { CARD });
                        p.rect_stroke(r.shrink(0.5), RADIUS, Stroke::new(if is_sel { 1.5_f32 } else { 1_f32 }, if is_parked { WARN } else if is_sel { ACCENT } else if n > 0 { EDGE_HI } else { EDGE }), StrokeKind::Inside);
                        if n > 0 {
                            p.rect_filled(Rect::from_min_max(pos2(r.left() + 1., r.bottom() - 3.), pos2(r.left() + 1. + (w - 2.) * n as f32 / 255., r.bottom() - 1.)), RADIUS, if is_parked { WARN } else { ACCENT });
                        }
                        p.text(r.left_top() + vec2(4., 3.), Align2::LEFT_TOP, format!("{:03}", a + 1), FontId::monospace(9.), if is_parked { WARN } else { MUTED });
                        p.text(r.center() + vec2(0., 3.), Align2::CENTER_CENTER, n, FontId::monospace(13.), if is_parked { WARN } else if n > 0 { INFO } else { MUTED });
                        if res.clicked() {
                            self.park_selected = if self.park_selected == Some(a) { None } else { Some(a) };
                        }
                        let tip = if let Some((fname, attr)) = labels[a] {
                            format!("U{} · Ch {:03} · {fname} ({attr}) · {n}{}", self.mon_u, a + 1, if is_parked { " [PARKED]" } else { "" })
                        } else {
                            format!("U{} · Ch {:03} · Unpatched · {n}{}", self.mon_u, a + 1, if is_parked { " [PARKED]" } else { "" })
                        };
                        res.on_hover_text(tip);
                    }
                });
            }
        });
    }

    /// Dedicated Setup → Remote screen for LAN companion controller pairing.
    pub fn remote_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            heading(ui, "Phone remote");
            badge(ui, if self.remote.is_some() { OK } else { MUTED }, if self.remote.is_some() { "Running" } else { "Offline" });
        });
        ui.add_space(6.);
        let w = ui.available_width().min(760.0);
        ui.allocate_ui_with_layout(vec2(w, 0.), Layout::top_down(Align::Min), |ui| {
            crate::ui_kit::section(ui, "LAN REMOTE SERVER", |ui| {
                if let Some(remote) = &self.remote {
                    let link = remote.link.clone();
                    let address = remote.address.clone();
                    small(ui, format!("Active on {address} · Open the pairing URL on a phone or tablet on the same Wi-Fi network."));
                    ui.add_space(6.);
                    Frame::new().fill(SUNK).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new(&link).monospace().size(12.).color(INFO));
                    });
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, "Copy pairing link", crate::ui_kit::Prominence::Primary).clicked() {
                            ui.ctx().copy_text(link);
                            self.notify("Remote link copied.", false);
                        }
                        if crate::ui_kit::button(ui, "Stop remote", crate::ui_kit::Prominence::Destructive).clicked() {
                            self.remote = None;
                            self.notify("LAN remote stopped.", false);
                        }
                    });
                } else {
                    small(ui, "Trigger scenes, fire cues, fade Master intensity, tap BPM tempo, and toggle blackout from a browser on any phone or tablet connected to the same local network.");
                    ui.add_space(8.);
                    if crate::ui_kit::button(ui, "Start LAN remote", crate::ui_kit::Prominence::Primary).clicked() {
                        match crate::remote::Remote::start() {
                            Ok(r) => {
                                self.remote = Some(r);
                                self.notify("LAN remote started.", false);
                            }
                            Err(e) => self.notify(e, true),
                        }
                    }
                }
            });
            ui.add_space(8.);
            crate::ui_kit::section(ui, "PAIRING NOTES", |ui| {
                small(ui, "• Uses an embedded HTTP server on port 7000 with a session pairing token.");
                small(ui, "• Works on iOS Safari and Android Chrome with zero app install required.");
                small(ui, "• Stop the server whenever finished to revoke the active pairing session.");
            });
        });
    }

    pub fn dialogs(&mut self, ctx: &Context) {
        self.stage_dialogs(ctx);
        if self.import_report {
            let mut open = true;
            Window::new("Show import").open(&mut open).default_width(420.).show(ctx, |ui| {
                ui.label(format!("{} fixtures, {} scenery objects and {} cues loaded.", self.show.fixtures.len(), self.show.stage.objects.len(), self.show.cues.len()));
                if self.import_notes.is_empty() { small(ui, "The patch and supported show settings are ready to edit."); } else {
                    ui.separator();
                    ui.label("Review before playback");
                    ScrollArea::vertical().max_height(260.).show(ui, |ui| for note in &self.import_notes { ui.label(note); });
                }
                if primary(ui, "Continue editing").clicked() { self.import_report = false; }
            });
            self.import_report &= open;
        }
        if self.floating_inspector {
            let mut open = true;
            Window::new("Stage inspector").open(&mut open).default_width(280.).show(ctx, |ui| self.inspector_panel(ui));
            self.floating_inspector = open;
        }
        if self.file.is_none() && !self.dirty {
            if let Some(action) = self.after_save.take() { self.replace(action, ctx, true); }
        }

        if self.show_patch {
            let mut open = true;
            Window::new("Patch fixtures").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_min_width(340.);
                ui.horizontal(|ui| {
                    ui.label("Fixture profile");
                    if ui.button("Search fixture library…").clicked() {
                        if self.library.is_some() { self.library_open = true; } else {
                            match crate::catalog::Catalog::installed() {
                                Ok(lib) => { self.library = Some(lib); self.library_open = true; }
                                Err(e) => { self.notify(format!("{e} Import GDTF or OFL files to add profiles."), true); }
                            }
                        }
                    }
                });
                let old = self.patch_profile;
                ui.horizontal(|ui| {
                    ui.label("Built-in model");
                    ComboBox::from_id_salt("patch_model").width(230.).selected_text("Add a model to this show…").show_ui(ui, |ui| {
                        for group in ["My equipment", "Basic", "Generic", "Lasers, LED bars and blinders", "Special effects"] {
                            ui.label(RichText::new(group).size(11.).color(MUTED));
                            for (g, model) in crate::optics::templates() {
                                if g != group { continue; }
                                if ui.selectable_label(false, &model.name).clicked() {
                                    self.patch_profile = match self.show.profiles.iter().position(|p| p.name == model.name) {
                                        Some(i) => i,
                                        None => { self.show.profiles.push(model); self.show.profiles.len() - 1 }
                                    };
                                }
                            }
                        }
                    });
                });
                ComboBox::from_id_salt("patch_profile").width(300.).selected_text(&self.show.profiles[self.patch_profile].name).show_ui(ui, |ui| {
                    for (i, p) in self.show.profiles.iter().enumerate() { ui.selectable_value(&mut self.patch_profile, i, &p.name); }
                });
                ui.horizontal(|ui| { ui.label("Fixture name"); ui.text_edit_singleline(&mut self.patch_name); });
                let previous = (self.patch_n, self.patch_u);
                ui.horizontal(|ui| {
                    ui.label("Quantity");
                    ui.add(DragValue::new(&mut self.patch_n).range(1..=512));
                    ui.label("Universe");
                    ui.add(DragValue::new(&mut self.patch_u).range(1..=63999));
                });
                if old != self.patch_profile { self.patch_name = self.show.profiles[self.patch_profile].kind.clone(); }
                if old != self.patch_profile || previous != (self.patch_n, self.patch_u) {
                    if let Some(a) = self.show.free_address(self.patch_u, self.patch_profile, self.patch_n) { self.patch_a = a; }
                }
                ui.horizontal(|ui| {
                    ui.label("Start address");
                    ui.add(DragValue::new(&mut self.patch_a).range(1..=512));
                    if ui.button("Find free range").clicked() {
                        if let Some(a) = self.show.free_address(self.patch_u, self.patch_profile, self.patch_n) { self.patch_a = a; } else { self.notify("No free block in that universe.", true); }
                    }
                });
                ui.checkbox(&mut self.floor, "Mount on the floor");
                let span = self.show.profiles[self.patch_profile].channels.len() * self.patch_n;
                let ok = self.show.patch_ok(self.patch_u, self.patch_a, span, None);
                ui.colored_label(if ok { INFO } else { ALERT }, if ok { format!("U{} · channels {}–{}", self.patch_u, self.patch_a, self.patch_a as usize + span - 1) } else { "Overlapping or out-of-range channels".into() });
                if ui.add_enabled(ok, accent_button("Patch fixtures")).clicked() {
                    match self.show.patch(self.patch_profile, &self.patch_name, self.patch_u, self.patch_a, self.patch_n, self.floor) {
                        Ok(ids) => { self.sel = ids.into_iter().collect(); self.inspector = 0; self.show_patch = false; self.notify(format!("Patched {} fixtures.", self.sel.len()), false); }
                        Err(e) => self.notify(e, true),
                    }
                }
            });
            self.show_patch &= open;
        }
        if self.show_objects {
            let mut open = true;
            Window::new("Add scenery").open(&mut open).collapsible(false).show(ctx, |ui| {
                ComboBox::from_id_salt("scenery_type").selected_text(OBJECTS[self.add_object].0).width(230.).show_ui(ui, |ui| {
                    for (i, (name, _)) in OBJECTS.iter().enumerate() { ui.selectable_value(&mut self.add_object, i, *name); }
                });
                let sz = OBJECTS[self.add_object].1;
                small(ui, format!("{} × {} × {} m", sz.x, sz.y, sz.z));
                ui.horizontal(|ui| {
                    if primary(ui, "Add to stage").clicked() {
                        if let Some(id) = self.show.add_object(self.add_object) { self.select(id, false); self.show_objects = false; } else { self.notify("The scenery limit is 300 objects.", true); }
                    }
                    if matches!(OBJECTS[self.add_object].0, "LED wall" | "LED floor")
                        && crate::ui_kit::button(ui, "Open LED stage layouts…", crate::ui_kit::Prominence::Secondary).clicked()
                    {
                        self.show_objects = false;
                        self.led_layout_open = true;
                    }
                });
            });
            self.show_objects &= open;
        }
        if let Some(a) = self.file {
            let mut open = true;
            Window::new(a.title()).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_min_width(380.);
                small(ui, match a {
                    FileAction::Client => "Interactive stage · opens offline in a browser",
                    FileAction::Artwork => "PNG or JPEG artwork",
                    FileAction::Open => "Lumora show or compatible show JSON",
                    FileAction::Music => "Audio or video reference track",
                    FileAction::Import => "GDTF, QXF, OFL JSON, MVR or a patch CSV",
                    FileAction::Mesh => "Wavefront OBJ with polygon faces",
                    FileAction::Image => "PNG or JPEG",
                    _ => "Destination file",
                });
                ui.horizontal(|ui| {
                    if ui.add(TextEdit::singleline(&mut self.filename).desired_width(286.).hint_text("File path")).changed() { self.overwrite = false; }
                    #[cfg(target_os = "macos")]
                    if ui.button("Browse…").clicked() {
                        let s = Path::new(&self.filename).file_name().unwrap_or_default().to_string_lossy();
                        match browse(a.writing(), &s) { Ok(Some(path)) => { self.filename = path; self.overwrite = false; } Ok(None) => {} Err(e) => self.notify(e, true) }
                    }
                });
                if self.overwrite { ui.colored_label(ALERT, "A file already exists at this destination."); }
                ui.horizontal(|ui| {
                    let label = if self.overwrite { "Replace file" } else if a.writing() { "Save" } else { "Open" };
                    if ui.add_enabled(!self.filename.trim().is_empty(), accent_button(label)).clicked() {
                        let mut path = PathBuf::from(self.filename.trim());
                        if a.writing() && path.extension().is_none() { path.set_extension(a.ext()); }
                        if let Err(e) = self.do_file(a, path) { self.notify(e, true); }
                    }
                    if ui.button("Cancel").clicked() { self.file = None; self.after_save = None; }
                });
                if self.msg_error { ui.colored_label(ALERT, &self.msg); }
            });
            if !open { self.file = None; self.after_save = None; }
        }
        if let Some(a) = self.confirm {
            Window::new("Save changes?").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
                ui.label(format!("{} has unsaved changes.", self.show.name));
                ui.horizontal(|ui| {
                    if ui.button("Keep editing").clicked() { self.confirm = None; }
                    if ui.button("Discard changes").clicked() { self.replace(a, ctx, true); }
                    if primary(ui, "Save show").clicked() { self.confirm = None; self.after_save = Some(a); self.save_current(); }
                });
            });
        }
        if self.help {
            Window::new("Controls & Live Show Guide").open(&mut self.help).default_width(470.).show(ctx, |ui| {
                crate::ui_kit::section(ui, "3D STAGE & CAMERA", |ui| {
                    for (k, v) in [
                        ("Drag / Scroll", "Orbit & zoom camera"),
                        ("Shift-drag / Right-drag", "Pan camera"),
                        ("Shift+F", "Focus camera on selected fixtures"),
                        ("Click / Shift-click", "Select one or more fixtures"),
                        ("W / E", "Move / Rotate tool (Build → Stage)"),
                    ] { ui.horizontal(|ui| { ui.monospace(k); small(ui, v); }); }
                });
                ui.add_space(5.);
                crate::ui_kit::section(ui, "LIVE SHOW PERFORMANCE", |ui| {
                    for (k, v) in [
                        ("Space", "Toggle Blackout"),
                        ("Escape", "Exit full view, otherwise Release playback"),
                        ("1–9, 0, letters", "Trigger scenes on current bank"),
                        ("Hold Tab", "Freeze look (Show mode)"),
                        ("Hold Shift", "Momentary Strobe (Show mode)"),
                        ("⌘B / ⇧⌘B", "Toggle Blind programmer / Apply to DMX"),
                    ] { ui.horizontal(|ui| { ui.monospace(k); small(ui, v); }); }
                });
                ui.add_space(5.);
                crate::ui_kit::section(ui, "COMMAND LINE (PRESS /)", |ui| {
                    for (k, v) in [
                        ("fix 1..12 at 80", "Select fixtures & set dimmer"),
                        ("pos cross / fanout", "Apply position preset to selection"),
                        ("blind on|off|apply", "Isolate programmer from DMX"),
                        ("pt 1.5 / speed 2", "Set Programmer Fade / FX Speed"),
                        ("pyro lock|unlock", "Safety lock Flame / CO2 / Spark"),
                    ] { ui.horizontal(|ui| { ui.monospace(k); small(ui, v); }); }
                });
            });
        }
    }
}
