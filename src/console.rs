mod music_map;
use crate::{desk::*, mode::{Mode, Screen}, model::*, output::Protocol, style::*};
use eframe::egui::*;
use std::{collections::BTreeSet, path::{Path, PathBuf}};

impl Desk {
    pub fn fixture_select(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            if crate::ui_kit::chip(ui, "All", self.sel.len() == self.show.fixtures.len() && !self.sel.is_empty(), None).clicked() {
                let ids: Vec<u32> = self.show.fixtures.iter().map(|f| f.id).collect();
                self.set_selection_ordered(ids);
            }
            if crate::ui_kit::chip(ui, "None", self.sel.is_empty(), None).clicked() { self.sel.clear(); self.sel_order.clear(); }
            let mut pick_group = None;
            for g in &self.show.groups {
                let active = !g.fixtures.is_empty() && g.fixtures.len() == self.sel.len() && g.fixtures.iter().all(|id| self.sel.contains(id));
                if crate::ui_kit::chip(ui, &g.name, active, None).clicked() {
                    pick_group = Some(g.fixtures.clone());
                }
            }
            if let Some(ids) = pick_group {
                self.set_selection_ordered(ids);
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
                if crate::ui_kit::button(ui, "Create on Faders", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.fixture_editor.open_live_faders(self.sel.first().copied());
                }
                if crate::ui_kit::button(ui, "New Profile", crate::ui_kit::Prominence::Secondary).clicked() {
                    self.fixture_editor.open_new();
                }
                if crate::ui_kit::button(ui, "Import…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Import); }
                if crate::ui_kit::button(ui, "Export…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::Patch); }
            });
        });
        ui.add_space(2.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6., 4.);
            if crate::ui_kit::button(ui, "Console Patch Report…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::PatchReport); }
            if crate::ui_kit::button(ui, crate::i18n::tr(self.lang, FileAction::PdfPlot.title()), crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::PdfPlot); }
            if crate::ui_kit::button(ui, "Export GDTF…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::ExportGdtf); }
            if crate::ui_kit::button(ui, "Export MVR…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::ExportMvr); }
            if crate::ui_kit::button(ui, "Re-import MVR (Diff)…", crate::ui_kit::Prominence::Secondary).clicked() { self.ask_file(FileAction::ReimportMvrDiff); }
        });
        ui.add_space(4.);

        // Visual 512-channel DMX Universe Map (Anodized Studio Pro bar)
        let universes: BTreeSet<u16> = self.show.fixtures.iter().filter(|f| !f.is_unpatched()).map(|f| f.universe).collect();
        if !universes.is_empty() {
            if !universes.contains(&self.mon_u) { self.mon_u = *universes.iter().next().unwrap(); }
            Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1_f32, EDGE))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let u = self.mon_u;
                    let used: usize = self.show.fixtures.iter().filter(|f| f.universe == u).map(|f| self.show.profiles[f.profile].channels.len()).sum();
                    ui.horizontal_wrapped(|ui| {
                        cap(ui, "UNIVERSE MAP");
                        for univ in &universes {
                            if crate::ui_kit::chip(ui, &format!("U{univ}"), self.mon_u == *univ, None).clicked() { self.mon_u = *univ; }
                        }
                        ui.separator();
                        if crate::ui_kit::chip(ui, "Table", !self.patch_view_grid, None).clicked() { self.patch_view_grid = false; }
                        if crate::ui_kit::chip(ui, "Grid 32x16", self.patch_view_grid, None).clicked() { self.patch_view_grid = true; }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            small(ui, format!("{used} / 512 ch used ({:.0}%) · {} free", used as f32 / 5.12, 512usize.saturating_sub(used)));
                        });
                    });
                    ui.add_space(4.);
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width().max(64.), 6.), Sense::hover());
                    let p = ui.painter();
                    let bar_cr = CornerRadius::same(3);
                    p.rect_filled(bar, bar_cr, SUNK);
                    // Quarter-universe subtle ticks at 128, 256, 384
                    for q in 1..4 {
                        let tx = bar.left() + (q as f32 * 0.25) * bar.width();
                        p.line_segment([pos2(tx, bar.top() + 1.), pos2(tx, bar.bottom() - 1.)], Stroke::new(1.0_f32, EDGE));
                    }
                    for f in self.show.fixtures.iter().filter(|f| !f.is_unpatched() && f.universe == u) {
                        let span = self.show.profiles[f.profile].channels.len();
                        let x0 = bar.left() + (f.address as f32 - 1.) / 512. * bar.width();
                        let x1 = bar.left() + ((f.address as usize - 1 + span).min(512) as f32) / 512. * bar.width();
                        let slot = Rect::from_min_max(pos2(x0 + 0.5, bar.top() + 1.), pos2((x1 - 0.5).max(x0 + 2.), bar.bottom() - 1.));
                        let selected = self.sel.contains(&f.id);
                        p.rect_filled(slot, CornerRadius::same(2), if selected { ACCENT_HI } else { INFO.gamma_multiply_u8(215) });
                    }
                    p.rect_stroke(bar, bar_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                });
            ui.add_space(6.);
        }

        if ui.available_width() >= 860.0 {
            let right_w = 276.0;
            let left_w = (ui.available_width() - right_w - 14.0).max(320.0);
            let pane_h = ui.available_height().max(280.);
            let table_h = (pane_h - 40.).clamp(180., 640.);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left_w, pane_h), Layout::top_down(Align::Min), |ui| {
                    if self.patch_view_grid {
                        self.patch_grid_pane(ui, table_h);
                    } else {
                        self.patch_table_pane(ui, table_h);
                    }
                });
                ui.add_space(6.);
                ui.allocate_ui_with_layout(vec2(right_w, pane_h), Layout::top_down(Align::Min), |ui| self.patch_detail_pane(ui));
            });
        } else {
            ScrollArea::vertical().id_salt("patch_narrow").show(ui, |ui| {
                if self.patch_view_grid {
                    self.patch_grid_pane(ui, 260.);
                } else {
                    self.patch_table_pane(ui, 260.);
                }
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
                if crate::ui_kit::button(ui, "Remove selected", crate::ui_kit::Prominence::Destructive).clicked() { self.show.remove_fixtures(&self.sel); self.sel.clear(); self.sel_order.clear(); }
            }
        });
        ui.add_space(4.);
        let filter = self.filter.to_lowercase();
        let mut select = None;
        let mut clear_filter = false;
        let mut shown_rows = 0usize;
        ScrollArea::both().id_salt("patch_table").auto_shrink([false, false]).min_scrolled_height(max_h).max_height(max_h).show(ui, |ui| {
            Grid::new("patched_fixtures").striped(true).spacing([12., 7.]).min_row_height(27.).show(ui, |ui| {
                for h in ["", "FIXTURE", "PROFILE", "U", "ADDR", "CH", "POSITION (m)"] { cap(ui, h); }
                ui.end_row();
                for f in &self.show.fixtures {
                    let p = &self.show.profiles[f.profile];
                    if !format!("{} {} U{}", f.name, p.name, f.universe).to_lowercase().contains(&filter) { continue; }
                    shown_rows += 1;
                    let mut on = self.sel.contains(&f.id);
                    if ui.checkbox(&mut on, "").changed() { select = Some((f.id, true)); }
                    if ui.selectable_label(on, &f.name).clicked() { select = Some((f.id, ui.input(|i| i.modifiers.shift || i.modifiers.command))); }
                    small(ui, &p.name);
                    if f.is_unpatched() {
                        ui.colored_label(WARN, "--");
                        ui.colored_label(WARN, "UNP");
                    } else {
                        ui.monospace(format!("{:02}", f.universe));
                        ui.monospace(format!("{:03}", f.address));
                    }
                    small(ui, p.channels.len().to_string());
                    small(ui, format!("{:.2}   {:.2}   {:.2}", f.pos.x, f.pos.y, f.pos.z));
                    ui.end_row();
                }
            });
            if shown_rows == 0 && !filter.is_empty() {
                ui.add_space(16.);
                ui.vertical_centered(|ui| {
                    small(
                        ui,
                        format!(
                            "No fixtures match \"{}\". Clear the filter to view all {} patched fixtures.",
                            self.filter.trim(),
                            self.show.fixtures.len()
                        ),
                    );
                    ui.add_space(6.);
                    if crate::ui_kit::button(ui, "Clear filter", crate::ui_kit::Prominence::Secondary).clicked() {
                        clear_filter = true;
                    }
                });
            }
        });
        if clear_filter { self.filter.clear(); }
        if let Some((id, multi)) = select { self.select(id, multi); }
    }

    fn patch_grid_pane(&mut self, ui: &mut Ui, max_h: f32) {
        const PALETTE: [Color32; 10] = [
            Color32::from_rgb(76, 141, 246),
            Color32::from_rgb(52, 199, 149),
            Color32::from_rgb(245, 166, 35),
            Color32::from_rgb(176, 114, 240),
            Color32::from_rgb(242, 92, 120),
            Color32::from_rgb(45, 196, 214),
            Color32::from_rgb(232, 126, 68),
            Color32::from_rgb(138, 196, 72),
            Color32::from_rgb(220, 108, 200),
            Color32::from_rgb(110, 168, 220),
        ];
        ui.horizontal_wrapped(|ui| {
            small(ui, format!("Universe {} · 32×16 DMX grid · Click select · Double-click edit · Hold 0.6s + drag to move", self.mon_u));
        });
        ui.add_space(4.);
        let u = self.mon_u;
        #[derive(Clone, Copy)]
        struct CellHit { id: u32, profile: usize, start: u16, linked: bool }
        let mut cells: [Option<CellHit>; 512] = [None; 512];
        for f in self.show.fixtures.iter().filter(|f| !f.is_unpatched() && f.universe == u) {
            let span = self.show.profiles.get(f.profile).map_or(1, |p| p.channels.len()).max(1);
            let linked = self.show.is_linked_fixture(f.id);
            for off in 0..span {
                let ch = f.address as usize + off;
                if (1..=512).contains(&ch) {
                    cells[ch - 1] = Some(CellHit { id: f.id, profile: f.profile, start: f.address, linked });
                }
            }
        }

        ScrollArea::both().id_salt("patch_grid").auto_shrink([false, false]).min_scrolled_height(max_h).max_height(max_h).show(ui, |ui| {
            let cell_w = ((ui.available_width() - 4.0) / 32.0).max(20.0);
            let cell_h = (cell_w * 0.85).clamp(18.0, 26.0);
            let (grid_rect, grid_res) = ui.allocate_exact_size(vec2(cell_w * 32.0, cell_h * 16.0), Sense::click_and_drag());
            let ch_at = |pos: Pos2| -> Option<u16> {
                if !grid_rect.contains(pos) { return None; }
                let col = ((pos.x - grid_rect.left()) / cell_w).floor().clamp(0.0, 31.0) as u16;
                let row = ((pos.y - grid_rect.top()) / cell_h).floor().clamp(0.0, 15.0) as u16;
                Some(row * 32 + col + 1)
            };
            let pointer_pos = ui.input(|i| i.pointer.interact_pos()).or(grid_res.hover_pos());
            let hover_ch = grid_res.hover_pos().and_then(ch_at);

            let p = ui.painter();
            p.rect_filled(grid_rect, 4.0, SUNK);
            for idx in 0..512usize {
                let row = (idx / 32) as f32;
                let col = (idx % 32) as f32;
                let r = Rect::from_min_size(pos2(grid_rect.left() + col * cell_w, grid_rect.top() + row * cell_h), vec2(cell_w, cell_h)).shrink(1.0);
                let ch = (idx + 1) as u16;
                if let Some(hit) = cells[idx] {
                    let base = PALETTE[hit.profile % PALETTE.len()];
                    let selected = self.sel.contains(&hit.id);
                    p.rect_filled(r, 2.0, base.gamma_multiply(if selected { 0.72 } else { 0.42 }));
                    if selected {
                        p.rect_stroke(r, 2.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
                    }
                    if ch == hit.start {
                        p.text(r.left_top() + vec2(2.0, 1.0), Align2::LEFT_TOP, format!("{ch}"), FontId::proportional(9.0), INK);
                        if hit.linked {
                            p.text(r.right_bottom() - vec2(2.0, 1.0), Align2::RIGHT_BOTTOM, "∞", FontId::proportional(9.5), Color32::WHITE);
                        }
                    }
                } else {
                    p.rect_stroke(r, 2.0, Stroke::new(0.5_f32, EDGE.gamma_multiply(0.5)), StrokeKind::Inside);
                    p.text(r.center(), Align2::CENTER_CENTER, format!("{ch}"), FontId::proportional(8.5), MUTED.gamma_multiply(0.45));
                }
            }

            if let Some(ch) = hover_ch {
                if let Some(hit) = cells[ch as usize - 1] {
                    if let Some(f) = self.show.fixture(hit.id) {
                        let pf = &self.show.profiles[f.profile];
                        let offset = (ch - hit.start) as usize;
                        let attr = pf.channels.get(offset).map(|s| s.as_str()).unwrap_or("?");
                        let label = pf.labels.get(offset).filter(|s| !s.is_empty()).map(|s| format!(" ({s})")).unwrap_or_default();
                        grid_res.clone().on_hover_text(format!("{}\n{}\nCh {ch} (+{} · {attr}{label})", f.name, pf.name, offset + 1));
                    }
                }
            }

            if grid_res.double_clicked() {
                if let Some(ch) = hover_ch {
                    if let Some(hit) = cells[ch as usize - 1] {
                        self.fixture_editor.open_edit(hit.profile, Some(hit.id));
                    }
                }
            } else if grid_res.clicked() {
                if let Some(ch) = hover_ch {
                    if let Some(hit) = cells[ch as usize - 1] {
                        let multi = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                        self.select(hit.id, multi);
                    }
                }
            }

            if self.patch_grid_drag.is_none() && grid_res.is_pointer_button_down_on() {
                if let Some(ch) = hover_ch {
                    if let Some(hit) = cells[ch as usize - 1] {
                        self.patch_grid_drag = Some((hit.id, 0.0, false));
                    }
                }
            }

            if let Some((drag_id, elapsed, active)) = self.patch_grid_drag {
                let down = ui.input(|i| i.pointer.primary_down());
                let target_addr = pointer_pos.and_then(ch_at);
                let drag_info = self.show.fixture(drag_id).map(|f| {
                    let span = self.show.profiles.get(f.profile).map_or(1, |p| p.channels.len()).max(1);
                    (f.profile, span, f.name.clone())
                });
                if let Some((drag_profile, span, drag_name)) = drag_info {
                    if down {
                        let next_t = if active { elapsed } else { elapsed + ui.input(|i| i.unstable_dt).min(0.1) };
                        let next_active = active || next_t >= 0.6;
                        self.patch_grid_drag = Some((drag_id, next_t, next_active));
                        ui.ctx().request_repaint();
                        if next_active {
                            if let Some(ta) = target_addr {
                                let valid = self.show.patch_ok_linked(drag_profile, u, ta, 1, Some(drag_id), true);
                                let col = if valid { OK } else { ALERT };
                                for off in 0..span {
                                    let c = ta as usize + off;
                                    if (1..=512).contains(&c) {
                                        let idx = c - 1;
                                        let r = Rect::from_min_size(
                                            pos2(grid_rect.left() + (idx % 32) as f32 * cell_w, grid_rect.top() + (idx / 32) as f32 * cell_h),
                                            vec2(cell_w, cell_h),
                                        ).shrink(1.0);
                                        p.rect_filled(r, 2.0, col.gamma_multiply(0.38));
                                        p.rect_stroke(r, 2.0, Stroke::new(1.5_f32, col), StrokeKind::Inside);
                                    }
                                }
                            }
                        }
                    } else {
                        if active {
                            if let Some(ta) = target_addr {
                                if self.show.patch_ok_linked(drag_profile, u, ta, 1, Some(drag_id), true) {
                                    if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == drag_id) {
                                        f.address = ta;
                                    }
                                    self.dirty = true;
                                    self.notify(format!("Moved {drag_name} to U{u} Ch {ta}."), false);
                                }
                            }
                        }
                        self.patch_grid_drag = None;
                    }
                } else {
                    self.patch_grid_drag = None;
                }
            }
        });
    }

    fn patch_detail_pane(&mut self, ui: &mut Ui) {
        crate::ui_kit::section(ui, "EDIT PATCH", |ui| {
            if let Some(id) = self.sel.first().copied() {
                if let Some(f) = self.show.fixture(id).cloned() {
                    if let Some(light) = self.show.fixtures.iter_mut().find(|it| it.id == id) {
                        ui.add(TextEdit::singleline(&mut light.name).desired_width(ui.available_width()));
                    }
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, "Edit Profile...", crate::ui_kit::Prominence::Secondary).clicked() {
                            self.fixture_editor.open_edit(f.profile, Some(id));
                        }
                        if crate::ui_kit::button(ui, crate::i18n::tr(self.lang, "Live Test…"), crate::ui_kit::Prominence::Tonal).clicked() {
                            self.open_live_fixture_test(Some(id));
                        }
                        if self.show.is_linked_fixture(id) {
                            badge(ui, INFO, "Linked");
                        }
                    });
                    ui.add_space(4.);
                    ui.checkbox(&mut self.patch_allow_link, "Allow link same model");
                    ui.horizontal(|ui| {
                        let mut u = f.universe;
                        let mut a = f.address;
                        ui.label("U");
                        let ch = ui.add(DragValue::new(&mut u).range(1..=63999)).changed();
                        ui.label("Addr");
                        if ui.add(DragValue::new(&mut a).range(1..=512)).changed() || ch {
                            if self.show.patch_ok_linked(f.profile, u, a, 1, Some(id), self.patch_allow_link) {
                                let f = self.show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
                                f.universe = u;
                                f.address = a;
                                self.dirty = true;
                            } else {
                                self.notify("That channel range is occupied.", true);
                            }
                        }
                    });
                    ui.add_space(4.);
                    let mut fix_changed = false;
                    if let Some(light) = self.show.fixtures.iter_mut().find(|it| it.id == id) {
                        fix_changed |= ui.checkbox(&mut light.blackout_color_jump, "Blackout on color jump").changed();
                        fix_changed |= ui.checkbox(&mut light.blackout_gobo_jump, "Blackout on gobo jump").changed();
                        fix_changed |= ui.checkbox(&mut light.swap_pan_tilt, "Swap Pan/Tilt").changed();
                        ui.horizontal(|ui| {
                            ui.label("Dimmer Curve");
                            let curve_label = |c: DimmerCurve| match c {
                                DimmerCurve::Linear => "Linear",
                                DimmerCurve::Square => "Square",
                                DimmerCurve::SCurve => "S-Curve",
                                DimmerCurve::Halogen => "Halogen",
                            };
                            ComboBox::from_id_salt(("patch_dim_curve", id))
                                .width(116.)
                                .selected_text(curve_label(light.dimmer_curve))
                                .show_ui(ui, |ui| {
                                    for c in [DimmerCurve::Linear, DimmerCurve::Square, DimmerCurve::SCurve, DimmerCurve::Halogen] {
                                        if ui.selectable_value(&mut light.dimmer_curve, c, curve_label(c)).changed() {
                                            fix_changed = true;
                                        }
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Pan Off");
                            fix_changed |= ui.add(DragValue::new(&mut light.pan_offset).range(-180.0..=180.0).speed(0.5).suffix("°")).changed();
                            ui.label("Tilt Off");
                            fix_changed |= ui.add(DragValue::new(&mut light.tilt_offset).range(-180.0..=180.0).speed(0.5).suffix("°")).changed();
                        });
                    }
                    if fix_changed {
                        self.dirty = true;
                    }
                    let fd_on = f.front_display.is_some();
                    if crate::ui_kit::button(
                        ui,
                        if fd_on { "Front Display: ON" } else { "Front Display: OFF" },
                        if fd_on { crate::ui_kit::Prominence::Tonal } else { crate::ui_kit::Prominence::Secondary },
                    ).clicked() {
                        self.toggle_front_display(id);
                    }
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, "Duplicate", crate::ui_kit::Prominence::Secondary).clicked() {
                            if let Some(a) = self.show.free_address(f.universe, f.profile, 1) {
                                let mut new = f.clone();
                                new.mvr_uuid.clear();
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
                    self.sync_sel_order();
                    self.show.groups.push(Group { name: self.group_name.clone(), fixtures: self.sel_order.clone(), id, ..Default::default() });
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
                if let Some(ids) = pick_group { self.set_selection_ordered(ids); }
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
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr(self.lang, "Scenes")).size(16.).strong());
                ComboBox::from_id_salt("live_page").width(110.).truncate()
                    .selected_text(&self.show.pages[self.scene_page]).show_ui(ui, |ui| {
                        for (i, n) in self.show.pages.iter().enumerate() { ui.selectable_value(&mut self.scene_page, i, n); }
                    }).response.on_hover_text("Switch page  [ / ]");
                ui.menu_button("+ Page", |ui| {
                    ui.label("Page name");
                    ui.add(TextEdit::singleline(&mut self.new_page).desired_width(160.));
                    if ui.add_enabled(self.show.pages.len() < 20 && !self.new_page.trim().is_empty(), accent_button("Create page")).clicked() {
                        self.show.pages.push(self.new_page.trim().to_owned());
                        self.scene_page = self.show.pages.len() - 1;
                        ui.close_menu();
                    }
                    if self.show.pages.len() >= 20 { small(ui, "Maximum of 20 pages"); }
                });
                ui.checkbox(&mut self.show.exclusive, "Exclusive").on_hover_text("Play one scene at a time");
                if ui.available_rect_before_wrap().width() > 310. {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        small(ui, "Click to edit   ·   Double-click to fire or reopen FX");
                    });
                }
            });
            ui.add_space(3.);
            let scenes: Vec<_> = self.show.scenes.iter().filter(|s| s.page == self.scene_page)
                .map(|s| (s.id, s.name.clone(), s.color, s.fade, s.flash, s.chase.steps.len() > 1, s.source_fx.is_some()))
                .collect();
            if scenes.is_empty() {
                small(ui, "Select fixtures, set their intensity and color, then record your first look.");
            } else {
                let mut reopen_fx_id: Option<u32> = None;
                let mut toggle_fav: Option<(u32, String)> = None;
                ui.horizontal_wrapped(|ui| {
                    let gap = 7.;
                    ui.spacing_mut().item_spacing = Vec2::splat(gap);
                    let available = ui.available_width() + gap;
                    let cols = ((available / 145.).floor() as usize).max(1);
                    let rows = scenes.len().div_ceil(cols);
                    let balanced = scenes.len().div_ceil(rows).max((available / 220.).ceil() as usize);
                    let tile_width = (available / balanced as f32 - gap).floor();
                    for (j, (id, name, c, fade, flash, chase, has_source_fx)) in scenes.into_iter().enumerate() {
                        let active = self.show.on_air.contains(&id);
                        let editing = self.edit_scene == Some(id);
                        let is_fav = self.is_favorite(FavoriteKind::Scene, id);
                        let co = color(c);
                        let (r, res) = ui.allocate_exact_size(vec2(tile_width, 52.), Sense::click());
                        res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, editing, &name));
                        let p = ui.painter_at(r);
                        let hot = res.hovered() || res.has_focus();
                        let scene_cr = CornerRadius::same(7);
                        let fill = if editing {
                            ACCENT_TINT
                        } else if active {
                            Color32::from_rgb(
                                ((CARD.r() as u16 * 5 + co.r() as u16) / 6) as u8,
                                ((CARD.g() as u16 * 5 + co.g() as u16) / 6) as u8,
                                ((CARD.b() as u16 * 5 + co.b() as u16) / 6) as u8,
                            )
                        } else if hot {
                            HOVER
                        } else {
                            LIFT
                        };
                        p.rect_filled(r, scene_cr, fill);
                        p.rect_stroke(
                            r.shrink(0.5),
                            scene_cr,
                            Stroke::new(
                                if editing || active { 1.5_f32 } else { 1.0_f32 },
                                if editing { ACCENT } else if active { INFO } else if hot { EDGE_HI } else { EDGE },
                            ),
                            StrokeKind::Inside,
                        );
                        p.rect_filled(Rect::from_min_size(r.left_top() + vec2(3., 6.), vec2(3.5, r.height() - 12.)), 2.0, co);
                        scene_title(&p, r.left_top() + vec2(14., 7.), r.width() - 42., &name);
                        let tag = if active { "ON AIR" } else if flash { "FLASH" } else if has_source_fx { "FX CHASE" } else if chase { "CHASE" } else { "SCENE" };
                        p.text(r.left_bottom() + vec2(14., -7.), Align2::LEFT_BOTTOM, format!("{tag} · {fade:.1}s"), FontId::proportional(11.5), if active { INFO } else { MUTED });
                        if let Some(kc) = KEYS.chars().nth(j) {
                            let badge = Rect::from_min_size(r.right_top() + vec2(-23., 6.), vec2(16., 15.));
                            p.rect_filled(badge, 3.0, SUNK);
                            p.rect_stroke(badge, 3.0, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
                            p.text(badge.center(), Align2::CENTER_CENTER, kc.to_ascii_uppercase(), FontId::monospace(10.5), if active { INFO } else { MUTED });
                        }
                        if active { p.circle_filled(r.right_bottom() + vec2(-11., -11.), 3., INFO); }
                        if res.double_clicked() {
                            if has_source_fx {
                                reopen_fx_id = Some(id);
                            } else {
                                self.edit_scene = Some(id);
                                self.switch_scene(id, false, None);
                            }
                        } else if res.clicked() {
                            self.edit_scene = Some(id);
                        }
                        res.context_menu(|ui| {
                            if ui.button(if active { "Turn off scene" } else { "Fire scene" }).clicked() {
                                self.switch_scene(id, false, None);
                                ui.close_menu();
                            }
                            if has_source_fx && ui.button("Reopen FX in Programmer").clicked() {
                                reopen_fx_id = Some(id);
                                ui.close_menu();
                            }
                            ui.separator();
                            let fav_lbl = if is_fav { "★ Unpin Favorite" } else { "★ Pin to Favorites" };
                            if ui.button(fav_lbl).clicked() {
                                toggle_fav = Some((id, name.clone()));
                                ui.close_menu();
                            }
                        });
                        let tip = if has_source_fx {
                            format!("{name} · Click to edit, double-click to reopen FX, right-click for menu")
                        } else {
                            format!("{name} · Click to edit, double-click to fire, right-click for menu")
                        };
                        res.on_hover_text(tip);
                    }
                });
                if let Some(id) = reopen_fx_id {
                    self.reopen_chase_in_fx(id);
                }
                if let Some((id, label)) = toggle_fav {
                    self.toggle_favorite(FavoriteKind::Scene, id, label);
                }
            }
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.add_sized(vec2(158., 28.), TextEdit::singleline(&mut self.new_scene).hint_text("Scene name").vertical_align(Align::Center));
                if primary(ui, "Record look").on_hover_text(if self.blind { "Save without going live  ⌘R" } else { "Save and play this scene  ⌘R" }).clicked() { self.record(); }
                ui.checkbox(&mut self.selected_only, "Selected only");
                ui.checkbox(&mut self.store_active_only, "Modified only")
                    .on_hover_text("Store only modified attribute groups (grandMA2-style selective recording)");
            });
        });
        ui.add_space(8.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(self.lang, "Presets")).size(16.).strong());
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
                let mut act_fav: Option<(u32, String)> = None;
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
                        let is_fav = self.is_favorite(FavoriteKind::Preset, pid);
                        Frame::new()
                            .fill(LIFT)
                            .stroke(Stroke::new(1_f32, EDGE))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if matches!(pkind, PresetKind::Color | PresetKind::All) {
                                        let (sw, _) = ui.allocate_exact_size(vec2(8., 15.), Sense::hover());
                                        ui.painter().rect_filled(sw, 3.0, color(rgb));
                                    }
                                    let btn = ui.add(Button::new(RichText::new(format!("{ktag} · {pname}")).size(12.).color(INK)).frame(false));
                                    if btn.clicked() {
                                        act_apply = Some(pid);
                                    }
                                    btn.context_menu(|ui| {
                                        let lbl = if is_fav { "★ Unpin Favorite" } else { "★ Pin to Favorites" };
                                        if ui.button(lbl).clicked() {
                                            act_fav = Some((pid, pname.clone()));
                                            ui.close_menu();
                                        }
                                    });
                                    if ui.add(Button::new(RichText::new("Upd").size(11.).color(MUTED)).frame(false)).on_hover_text("Update preset & linked scenes").clicked() {
                                        act_update = Some(pid);
                                    }
                                    if ui.add(Button::new(RichText::new("×").size(12.).color(MUTED)).frame(false)).on_hover_text("Delete preset").clicked() {
                                        act_del = Some(pid);
                                    }
                                });
                            });
                    }
                });
                if let Some(pid) = act_apply { self.apply_preset(pid); }
                if let Some(pid) = act_update { self.update_preset(pid); }
                if let Some(pid) = act_del { self.delete_preset(pid); }
                if let Some((pid, label)) = act_fav { self.toggle_favorite(FavoriteKind::Preset, pid, label); }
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
                        self.show.scenes.push(crate::model::Scene { id, name, color, page: self.scene_page, flash: false, fade: 0.5, level: 1., looks, chase: crate::playback::Chase { steps: std::mem::take(&mut self.draft_steps), ..Default::default() }, merge: MergeMode::default(), source_fx: None, ..Default::default() });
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
            let t = self.show.cues.iter().map(Cue::end_time).fold(0., f32::max);
            self.show.cues.push(Cue { scene: id, name: s.name.clone(), at: snap(t, self.show.bpm, self.snap), fade: s.fade, hold: 5., follow: false, track: self.cue_track, timed: true, action: CueAction::Look, ..Default::default() });
        }
    }

    fn timeline_duration(&self)->f32{
        self.show.music.as_ref().map_or_else(
            ||self.show.cues.iter().filter(|c|c.timed).map(Cue::end_time).fold(30.,f32::max),
            |m|m.duration
        ).clamp(0.01,86400.)
    }

    pub fn cues_panel(&mut self, ui: &mut Ui) {
        let lang=self.lang;
        let tr=|key|crate::i18n::tr(lang,key);
        if self.show.music.is_none() {self.tc.map_zoom=0;}
        ui.horizontal_wrapped(|ui| {
            if self.tc.monitor || self.tc.map_zoom>0 {
                if ui.button(tr("Edit cues")).clicked() {self.tc.monitor=false;self.tc.map_zoom=0;}
                if self.tc.monitor {ui.toggle_value(&mut self.tc.overhead,tr("High angle"));}
                let song=self.show.music.as_ref().and_then(|m| Path::new(&m.path).file_name())
                    .map(|n|n.to_string_lossy()).unwrap_or_default();
                ui.label(RichText::new("♫").color(ACCENT));
                let selected=self.tc.preview.as_ref().map_or(self.cue,|frame|frame.cue);
                let cue=selected.and_then(|i|self.show.cues.get(i)).map_or("",|c|c.name.trim_start_matches("[AI] "));
                let room=ui.available_rect_before_wrap().width().max(1.);
                ui.add_sized([(room*0.4).min(320.),24.],Label::new(RichText::new(song.as_ref()).strong()).truncate());
                let rest=(ui.available_rect_before_wrap().width()-2.).max(1.);
                let mut title=cue.to_owned();
                let looks=self.tc.preview.as_ref().map_or(&self.live,|frame|&frame.looks);
                let flyout_on=looks.values().any(|p|p.flyout.is_some());
                let mut spinning=looks.values().filter(|p|p.dim>0.01 && p.prism_sync.is_some());
                let mut extras=Vec::new();
                if flyout_on {extras.push(tr("Flyout").to_owned());}
                if let (Some(head),Some(track))=(spinning.next(),self.show.music.as_ref()) {
                    let (_,rate)=head.prism_sync.unwrap().sample(track.beat_at(self.cursor()));
                    if rate>0. && rate.is_finite() {
                        extras.push(format!("Prism {} × {}  ·  {:.1} {}",1+spinning.count(),head.prism_rays.unwrap_or(8),1./rate,tr("beats/turn")));
                    }
                }
                if !extras.is_empty() {
                    let status=extras.join("  ·  ");
                    title=if rest<350. || cue.is_empty(){status}else{format!("{cue}   ·   {status}")};
                }
                ui.add_sized([rest,24.],Label::new(RichText::new(title).color(INFO)).truncate());
                return;
            }
            heading(ui, "Cue list");
            ui.add_space(10.);
            if ui.button("‹ Back").clicked() { self.go(true); }
            if primary(ui, "GO ›").clicked() { self.go(false); }
            if ui.button(if self.playing || self.transport_running() { tr("Pause cues") } else { tr("Play cues") }).clicked() {
                self.toggle_cue_playback();
            }
            ui.checkbox(&mut self.auto_follow, "Auto follow");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(i) = self.cue {
                    if let Some(nxt) = self.show.cues.get(i + 1) {
                        small(ui, format!("→ Next: {:02} {}", i + 2, nxt.name));
                    }
                    if let Some(c) = self.show.cues.get(i) {
                        ui.label(RichText::new(format!("Active: {:02} {}", i + 1, c.name)).size(12.5).strong().color(INFO));
                    }
                }
            });
        });
        ui.add_space(4.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let compact=ui.available_width()<920.;
                if compact {ui.spacing_mut().item_spacing.x=4.;}
                ui.label(RichText::new(tc(self.cursor(), self.show.fps)).monospace().size(if compact {17.} else {24.}).color(INFO));
                ui.add_space(8.);
                let playing=self.transport_running();
                let label=if playing{tr("Pause")}else if self.external.follow{tr("Resume follow")}else if compact{tr("▶ Play")}else{tr("▶ Play timecode")};
                if ui.add_enabled(playing || self.track_job.is_none() || self.external.follow, Button::new(label)).clicked() {
                    if playing { self.pause_timecode(); } else { self.play_timecode(false); }
                }
                ui.selectable_value(&mut self.tc.live_seek, false, tr("Preview"))
                    .on_hover_text("Scrub the 3D view. Apply to stage on Play.");
                if self.external.follow{
                    ui.label(RichText::new(format!("{} · {}",self.external.source.label(),tc(self.playhead,self.show.fps))).monospace().color(OK));
                    if self.tc.preview.is_some() && ui.button(tr("Return to Live")).on_hover_text("Show the incoming clock again. Follow stays on.").clicked(){self.tc.preview=None;}
                }else{
                    ui.selectable_value(&mut self.tc.live_seek, true, "Live")
                        .on_hover_text("Apply the destination to stage on release. Music stays paused.");
                }
                if self.show.music.is_some() && !self.external.follow {
                    if ui.selectable_label(self.tc.monitor, "3D").on_hover_text(tr("Watch the stage with the song")).clicked(){
                        self.tc.monitor=!self.tc.monitor;
                    }
                }else if ui.add_enabled(self.gpu.is_some()&&self.rehearsal.is_none(),Button::new(if compact {"3D…"}else{"Preview timeline…"})).on_hover_text("Isolated 3D playback with seek. No output from the preview.").clicked(){
                    match crate::rehearsal::Preview::start_at(self.show.clone(),self.camera,ui.ctx().clone(),self.cursor() as f64){
                        Ok(view)=>self.rehearsal=Some(view),
                        Err(e)=>self.notify(e.to_string(),true)
                    }
                }
                if self.show.music.is_some() && ui.selectable_label(self.tc.map_zoom>0,tr("Music map")).clicked() {
                    self.tc.map_zoom=if self.tc.map_zoom==0 {1}else{0};
                }
                if ui.button(if compact {"⏮"}else{"Rewind"}).on_hover_text("Rewind").clicked() {
                    self.preview_seek(0.,true);
                }
                let mut seconds=self.cursor();
                let edit=ui.add(DragValue::new(&mut seconds).range(0.0..=86400.).speed(0.1).suffix(" s"));
                if edit.changed() || edit.drag_stopped() {
                    self.preview_seek(seconds,!edit.dragged());
                }
                if compact && self.tc.map_zoom>0 {return;}
                let mut timing=|ui:&mut Ui|{
                    ComboBox::from_id_salt("fps").selected_text(format!("{} fps", self.show.fps)).show_ui(ui, |ui| {
                        for r in [24, 25, 30] { ui.selectable_value(&mut self.show.fps, r, format!("{r} fps")); }
                    });
                    ui.add(DragValue::new(&mut self.show.bpm).range(20.0..=400.).suffix(" BPM"));
                    if ui.button("Tap").clicked() { self.tap(); }
                };
                if compact {ui.menu_button("BPM / fps",timing);} else {timing(ui);}
            });
            if self.tc.map_zoom==1 {return;}
            ui.add_space(4.);
            // Visual Interactive Cue Timeline Strip
            let total_dur = self.timeline_duration();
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
            let mut marks=std::collections::BTreeMap::new();
            for (i, c) in self.show.cues.iter().enumerate() {
                if !c.timed || c.at>total_dur { continue; }
                let x = tl_rect.left() + (c.at / total_dur).clamp(0., 1.) * tl_rect.width();
                let end_x = tl_rect.left() + (c.end_time() / total_dur).clamp(0., 1.) * tl_rect.width();
                let col = match c.action {
                    CueAction::Blackout { .. } => ALERT,
                    CueAction::Strobe { .. } => WARN,
                    CueAction::Look => self.show.scene(c.scene).map(|s| color(s.color)).unwrap_or(ACCENT),
                };
                let active = self.cue == Some(i);
                if end_x > x + 2. {
                    let span = Rect::from_min_max(pos2(x, tl_rect.top() + 14.), pos2(end_x, tl_rect.bottom() - 10.));
                    p.rect_filled(span, 2.0, col.gamma_multiply_u8(if active { 55 } else { 28 }));
                    let fade_x = tl_rect.left() + ((c.at + c.fade) / total_dur).clamp(0., 1.) * tl_rect.width();
                    if fade_x > x + 1. {
                        p.rect_filled(Rect::from_min_max(pos2(x, tl_rect.top() + 14.), pos2(fade_x.min(end_x), tl_rect.bottom() - 10.)), 2.0, col.gamma_multiply_u8(45));
                    }
                }
                p.line_segment([pos2(x, tl_rect.top() + 2.), pos2(x, tl_rect.bottom() - 10.)], Stroke::new(if active { 2.5_f32 } else { 1.5_f32 }, col));
                p.circle_filled(pos2(x, tl_rect.top() + 6.), if active { 4. } else { 3. }, col);
                let frame=(c.at*self.show.fps as f32).round() as u32;
                let mark=marks.entry(frame).or_insert((x,i+1,0,false));
                mark.2+=1;
                mark.3|=active;
            }
            // One label per frame. The lane view retains all individual cue numbers.
            let mut next=tl_rect.right();
            for &(x,first,count,active) in marks.values().rev(){
                let label=if count>1{format!("{first:02}+{}",count-1)}else{format!("{first:02}")};
                if x+8.+label.len() as f32*6.<=next{
                    p.text(pos2(x+5.,tl_rect.top()+3.),Align2::LEFT_TOP,label,FontId::monospace(9.5),if active{INK}else{MUTED});
                }
                next=x;
            }
            let ph_x = tl_rect.left() + (self.cursor() / total_dur).clamp(0., 1.) * tl_rect.width();
            p.line_segment([pos2(ph_x, tl_rect.top()), pos2(ph_x, tl_rect.bottom())], Stroke::new(5_f32, INFO.gamma_multiply_u8(42)));
            p.line_segment([pos2(ph_x, tl_rect.top()), pos2(ph_x, tl_rect.bottom())], Stroke::new(2_f32, INFO));
            if let Some(hp) = tl_res.hover_pos().filter(|_| !tl_res.dragged()) {
                let hover_s = ((hp.x - tl_rect.left()) / tl_rect.width()).clamp(0., 1.) * total_dur;
                p.line_segment([pos2(hp.x, tl_rect.top()), pos2(hp.x, tl_rect.bottom())], Stroke::new(1_f32, INK.gamma_multiply_u8(90)));
                p.text(pos2((hp.x + 4.).min(tl_rect.right() - 62.), tl_rect.top() + 2.), Align2::LEFT_TOP, tc(hover_s, self.show.fps), FontId::monospace(9.), INK);
            }
            p.rect_stroke(tl_rect, CornerRadius::same(5), Stroke::new(1_f32, EDGE), StrokeKind::Inside);
            if (tl_res.clicked() || tl_res.dragged()) && tl_res.interact_pointer_pos().is_some() {
                let pos = tl_res.interact_pointer_pos().unwrap();
                self.preview_seek(((pos.x - tl_rect.left()) / tl_rect.width()).clamp(0., 1.) * total_dur,tl_res.clicked());
            } else if tl_res.drag_stopped() { self.preview_seek(self.cursor(),true); }
        });

        if self.tc.map_zoom>0 {
            self.music_map(ui);
        }else if self.tc.monitor {
            self.song_stage(ui);
        }else if ui.available_height()<500. {
            ScrollArea::vertical().id_salt("cue-body").show(ui,|ui|self.cue_body(ui));
        }else{
            self.cue_body(ui);
        }
    }

    fn cue_body(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        let tr=|key|crate::i18n::tr(lang,key);
        CollapsingHeader::new(crate::i18n::tr(lang, "Reference audio & Auto-Show Studio"))
            .id_salt("ref_audio_auto_show_studio")
            .default_open(true)
            .show(ui, |ui| {
                // Leave room for the cue toolbar, column headings and two editable rows.
                let studio_h = (ui.available_height() - 188.).clamp(195., 380.);
                ScrollArea::vertical().id_salt("auto_show_studio_scroll").max_height(studio_h).show(ui, |ui| {
                    if !self.show.media_slots.is_empty() {
                        let slots_snap: Vec<(u32, String, f32, f32, usize, bool)> = self
                            .show
                            .media_slots
                            .iter()
                            .map(|s| {
                                let cues_n = if self.show.active_media_slot == Some(s.id) {
                                    self.show.cues.len()
                                } else {
                                    s.cues.len()
                                };
                                (s.id, s.name.clone(), s.track.bpm, s.track.duration, cues_n, s.track.has_video)
                            })
                            .collect();
                        let mut select_slot: Option<u32> = None;
                        let mut run_slot: Option<u32> = None;
                        let mut del_slot: Option<u32> = None;
                        ui.horizontal_wrapped(|ui| {
                            cap(ui, crate::i18n::tr(lang, "Timecode Media"));
                            for (sid, sname, sbpm, sdur, scues, has_vid) in slots_snap {
                                let active = self.show.active_media_slot == Some(sid);
                                let icon = if has_vid { "🎬" } else { "🎵" };
                                let lbl = format!("{icon} {sname} ({sbpm:.0} BPM · {sdur:.0}s · {scues}c)");
                                if crate::ui_kit::chip(ui, &lbl, active, active.then_some(INFO)).clicked() {
                                    select_slot = Some(sid);
                                }
                                if ui.small_button("▶").on_hover_text(crate::i18n::tr(lang, "Run timecode for this media")).clicked() {
                                    run_slot = Some(sid);
                                }
                                if ui.small_button("×").on_hover_text(crate::i18n::tr(lang, "Remove media slot")).clicked() {
                                    del_slot = Some(sid);
                                }
                            }
                        });
                        if let Some(sid) = select_slot {
                            self.select_media_slot(sid);
                        }
                        if let Some(sid) = run_slot {
                            self.run_media_slot_timecode(sid);
                        }
                        if let Some(sid) = del_slot {
                            self.remove_media_slot(sid);
                        }
                        ui.add_space(2.);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(self.track_job.is_none(), Button::new(crate::i18n::tr(lang, "Load Audio / Video…"))).clicked() {
                            self.ask_file(FileAction::Music);
                        }
                        if self.track_job.is_some() { ui.spinner(); small(ui, tr("Analysing music and preparing cues…")); }
                        if let Some(t) = self.show.music.clone() {
                            small(ui, format!("{}   ·   {:.2} BPM", Path::new(&t.path).file_name().unwrap_or_default().to_string_lossy(), t.bpm));
                            if t.has_video {
                                let led_idx = self.show.stage.objects.iter().position(|o| o.kind == "LED wall")
                                    .or_else(|| self.show.stage.objects.iter().position(|o| o.surface.led.is_some()));
                                let mut synced = led_idx.is_some_and(|idx| {
                                    let s = &self.show.stage.objects[idx].surface;
                                    s.content == crate::stage_tools::Content::Video && s.video_path == t.path && s.video_sync_playhead
                                });
                                if ui.checkbox(&mut synced, crate::i18n::tr(lang, "Sync to LED Wall")).changed() {
                                    if let Some(idx) = led_idx {
                                        let obj = &mut self.show.stage.objects[idx];
                                        if synced {
                                            obj.surface.content = crate::stage_tools::Content::Video;
                                            obj.surface.video_path = t.path.clone();
                                            obj.surface.video_sync_playhead = true;
                                            self.notify(crate::i18n::tr(lang, "Synced video to primary LED wall"), false);
                                        } else {
                                            obj.surface.video_sync_playhead = false;
                                        }
                                        self.dirty = true;
                                        self.force_redraw = true;
                                        self.geometry_revision += 1;
                                    } else {
                                        self.notify(crate::i18n::tr(lang, "No LED wall on stage"), true);
                                    }
                                }
                            }
                            if ui.button(crate::i18n::tr(lang, "Save to Setlist")).clicked() {
                                self.auto_setlist.add_track(t.clone());
                                #[cfg(not(test))]
                                {
                                    let _ = self.auto_setlist.save(&crate::auto_director::SetlistManager::default_path());
                                }
                                self.notify(crate::i18n::tr(lang, "Saved track to Auto Setlist"), false);
                            }
                            if ui.button(tr("Open Music Map + 3D")).clicked() {
                                self.tc.map_zoom = 1;
                                self.tc.monitor = true;
                            }
                        }
                    });

                    if let Some(t) = &self.show.music {
                        let dur = t.duration.max(0.01);
                        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click_and_drag());
                        let p = ui.painter_at(r);
                        p.rect_filled(r, RADIUS, SUNK);
                        // Colored labeled_sections bands
                        for sec in &t.labeled_sections {
                            let x0 = r.left() + (sec.start_s / dur).clamp(0., 1.) * r.width();
                            let x1 = r.left() + (sec.end_s / dur).clamp(0., 1.) * r.width();
                            if x1 > x0 + 1. {
                                let col=music_map::section_color(sec.kind);
                                p.rect_filled(Rect::from_min_max(pos2(x0, r.top() + 1.), pos2(x1, r.bottom() - 1.)), 2.0, col.gamma_multiply_u8(36));
                                if x1 - x0 > 28. {
                                    p.text(pos2(x0 + 3., r.top() + 2.), Align2::LEFT_TOP, sec.kind.label(), FontId::proportional(9.5), col);
                                }
                            }
                        }
                        music_map::waveform(&p,r.shrink2(vec2(0.,5.)),&t.waveform,ACCENT);
                        // Drop markers
                        for &drop_s in &t.drops {
                            let dx = r.left() + (drop_s / dur).clamp(0., 1.) * r.width();
                            p.line_segment([pos2(dx, r.top()), pos2(dx, r.bottom())], Stroke::new(1.5_f32, ALERT));
                            p.circle_filled(pos2(dx, r.top() + 4.), 3., ALERT);
                        }
                        // Visual scene cut ticks
                        if let Some(vt) = &t.visual_timeline {
                            for &cut_s in &vt.scene_cuts {
                                let cx = r.left() + (cut_s / dur).clamp(0., 1.) * r.width();
                                p.line_segment([pos2(cx, r.bottom() - 7.), pos2(cx, r.bottom())], Stroke::new(1.5_f32, INFO));
                            }
                        }
                        let wf_ph_x = r.left() + (self.cursor() / dur).clamp(0., 1.) * r.width();
                        p.line_segment([pos2(wf_ph_x, r.top()), pos2(wf_ph_x, r.bottom())], Stroke::new(1.5_f32, INFO));
                        p.rect_stroke(r, RADIUS, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                        // LED Color Ribbon directly below waveform
                        if let Some(vt) = &t.visual_timeline {
                            if !vt.frames.is_empty() {
                                let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
                                let rp = ui.painter_at(rr);
                                rp.rect_filled(rr, 2.0, SUNK);
                                let cols = (rr.width() as usize).clamp(1, 160);
                                let cw = rr.width() / cols as f32;
                                for c in 0..cols {
                                    let t_s = (c as f32 + 0.5) / cols as f32 * dur;
                                    if let Some(f) = vt.at(t_s) {
                                        let x0 = rr.left() + c as f32 * cw;
                                        let col = Color32::from_rgb(f.primary_rgb[0], f.primary_rgb[1], f.primary_rgb[2]);
                                        rp.rect_filled(Rect::from_min_max(pos2(x0, rr.top() + 1.), pos2(x0 + cw + 0.5, rr.bottom() - 1.)), 0.0, col);
                                        if f.is_scene_cut() {
                                            rp.line_segment([pos2(x0, rr.top()), pos2(x0, rr.bottom())], Stroke::new(1_f32, INK));
                                        }
                                    }
                                }
                                let rph_x = rr.left() + (self.cursor() / dur).clamp(0., 1.) * rr.width();
                                rp.line_segment([pos2(rph_x, rr.top()), pos2(rph_x, rr.bottom())], Stroke::new(1.5_f32, INFO));
                            }
                        }

                        // Compact live 16-Band Audio Spectrum while playing
                        if self.transport_running() {
                            let bands = t.spectrum_at(self.cursor());
                            let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
                            let sp = ui.painter_at(sr);
                            sp.rect_filled(sr, RADIUS, SUNK);
                            let bw = (sr.width() - 8.) / 16.0;
                            for (b, &val) in bands.iter().enumerate() {
                                let h = (val.clamp(0., 1.) * (sr.height() - 4.)).max(1.5);
                                let x0 = sr.left() + 4. + b as f32 * bw + 1.0;
                                let bar = Rect::from_min_max(
                                    pos2(x0, sr.bottom() - 2. - h),
                                    pos2((x0 + bw - 2.0).max(x0 + 1.0), sr.bottom() - 2.),
                                );
                                let col = if val > 0.8 { WARN } else if b < 4 { ACCENT } else { INFO };
                                sp.rect_filled(bar, 1.5, col);
                            }
                        }
                        if (res.clicked() || res.dragged()) && res.interact_pointer_pos().is_some() {
                            let pos = res.interact_pointer_pos().unwrap();
                            self.preview_seek(((pos.x - r.left()) / r.width() * dur).clamp(0., dur),res.clicked());
                        } else if res.drag_stopped() { self.preview_seek(self.cursor(),true); }
                    }

                    ui.add_space(2.);
                    self.version_controls(ui);
                    let cfg_dirty = self.ai_config_dirty();
                    // Step 2A: Vibe Brief, Palette Swatches & Primary Generate CTA
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        cap(ui, crate::i18n::tr(lang, "Vibe Brief"));
                        let brief_w = (ui.available_width() - 410.).clamp(110., 320.);
                        if ui.add_sized([brief_w, 24.], TextEdit::singleline(&mut self.ai_cfg.brief).hint_text(crate::i18n::tr(lang, "Vibe brief (EN / VI)..."))).changed() {
                            self.auto_director.active_preset = None;
                            self.dirty = true;
                        }
                        self.palette_menu(ui);
                        let has_music = self.show.music.is_some();
                        if ui.add_enabled(has_music, accent_button(crate::i18n::tr(lang, "✨ Auto-Generate Show")).min_size(vec2(0., 24.))).clicked() {
                            self.new_version(None,false);
                        }
                        if ui
                            .add_enabled(
                                has_music,
                                Button::new(tr("New variation")).min_size(vec2(0., 24.)),
                            )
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
                        if cfg_dirty {
                            badge(ui, WARN, tr("Settings changed · Create B to apply"));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        for preset in crate::auto_director::VibePreset::ALL {
                            if crate::ui_kit::chip(ui, preset.label(), self.ai_cfg.brief == preset.brief(), None).clicked() {
                                self.auto_director.apply_preset(preset, &mut self.ai_cfg);
                                self.dirty = true;
                            }
                        }
                    });
                    use crate::auto_director::{MotionGenre,ShowDirective};
                    let mut brief=ShowDirective::from_brief(&self.ai_cfg.brief);
                    // Step 2B: Movement Genre
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.,4.);
                        cap(ui,tr("Movement"));
                        let suggest=MotionGenre::Auto.resolve(&brief,self.show.music.as_ref());
                        for genre in MotionGenre::ALL {
                            let label=if genre==MotionGenre::Auto && suggest!=MotionGenre::Auto {
                                format!("{} · {}",tr("Auto"),tr(suggest.label()))
                            }else{tr(genre.label()).to_owned()};
                            if crate::ui_kit::chip(ui,&label,self.ai_cfg.motion_genre==genre,None)
                                .on_hover_text(tr("Choose movement before import, or create B to try it with this song.")).clicked()
                                && self.ai_cfg.motion_genre!=genre {
                                self.ai_cfg.motion_genre=genre;
                                self.dirty=true;
                            }
                        }
                    });
                    // Step 2C: Beam Geometry, Fan Width, Prism & Stage FX (compact single wrapped bar)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing=vec2(4.,4.);
                        cap(ui,tr("Beam geometry"));
                        brief.motion_genre=self.ai_cfg.motion_genre.resolve(&brief,self.show.music.as_ref());
                        if brief.uses_formation() {
                            use crate::auto_director::BeamCombo;
                            for (parallel,label) in [(false,"Mirror"),(true,"Parallel")] {
                                if crate::ui_kit::chip(ui,tr(label),self.ai_cfg.parallel_beams==parallel,None)
                                    .on_hover_text(tr("Choose movement before import, or create B to try it with this song.")).clicked()
                                    && self.ai_cfg.parallel_beams!=parallel {
                                    self.ai_cfg.parallel_beams=parallel;
                                    if parallel && self.ai_cfg.beam_combo!=BeamCombo::Off {
                                        self.ai_cfg.beam_combo=BeamCombo::Chase;
                                    }
                                    self.dirty=true;
                                }
                            }
                            self.combo_menu(ui);
                        }else{
                            small(ui,tr(if brief.motion_genre==MotionGenre::Still {"Static"}else{"Set by brief"}));
                        }
                        if let Some(lane)=self.show.tracks.iter().position(|s|s==crate::auto_director::MOTION_TRACK)
                            .filter(|_|self.show.music.is_some()) {
                            if ui.add_enabled(!self.tc.locked.contains(&lane),Button::new(tr("Create B · Beams")))
                                .on_disabled_hover_text(tr("Unlock lane to regenerate"))
                                .on_hover_text(tr("Rebuild Beams & Movers in a separate version. Keep the current show.")).clicked() {
                                self.new_version(Some(lane),false);
                            }
                        }
                        if brief.uses_formation() && !self.ai_cfg.parallel_beams {
                            self.fan_width_controls(ui, true);
                            self.prism_mode_controls(ui, true);
                        }
                        ui.add_space(6.);
                        ui.spacing_mut().slider_width=76.;
                        small(ui, crate::i18n::tr(lang, "LED Sync %"));
                        let mut pct = self.ai_cfg.led_color_weight * 100.0;
                        if ui.add(Slider::new(&mut pct, 0.0..=100.0).suffix("%").max_decimals(0)).changed() {
                            self.ai_cfg.led_color_weight = (pct / 100.0).clamp(0.0, 1.0);
                            self.dirty = true;
                        }
                        if ui.checkbox(&mut self.ai_cfg.blackout_before_drop, crate::i18n::tr(lang, "Pre-Drop Blackout")).changed() {
                            self.dirty = true;
                        }
                        if ui.checkbox(&mut self.ai_cfg.allow_blinder, tr("Blinder")).changed() {
                            self.dirty = true;
                        }
                        if ui.checkbox(&mut self.ai_cfg.allow_strobe, crate::i18n::tr(lang, "Strobe")).changed() {
                            self.dirty = true;
                        }
                        if ui.checkbox(&mut self.ai_cfg.use_floor_halo, tr("Floor & Halo")).changed() {
                            self.dirty = true;
                        }
                        if ui.checkbox(&mut self.ai_cfg.auto_haze, crate::i18n::tr(lang, "Auto Haze"))
                            .on_hover_text(crate::i18n::tr(lang, "Auto Haze uses only Fog/Hazer machines (bounded <= 3.5s burst, >= 18s cooldown) and never touches Pyro or Laser."))
                            .changed()
                        {
                            self.auto_director.directive.auto_haze = self.ai_cfg.auto_haze;
                            self.dirty = true;
                        }
                    });

                    // Multi-Lane Editable Cue Visualizer + RigTopology summary badge
                    ui.add_space(4.);
                    let n_fix = self.show.fixtures.len();
                    let stale = self.rig_topo.as_ref().is_none_or(|(rev, len, _)| *rev != self.geometry_revision || *len != n_fix);
                    if stale {
                        let topo = crate::rig_topology::RigTopology::analyze(&self.show, self.active_layout, &self.ai_cfg.groups);
                        self.rig_topo = Some((self.geometry_revision, n_fix, topo));
                    }
                    let (nodes_len, clusters_len, has_led) = self.rig_topo.as_ref()
                        .map(|(_, _, t)| (t.nodes.len(), t.clusters.len(), t.has_led_screen))
                        .unwrap_or((0, 0, false));
                    ui.horizontal_wrapped(|ui| {
                        cap(ui, crate::i18n::tr(lang, "Multi-Lane Cue Timeline"));
                        let rig_text = format!(
                            "{}: {} · {} clusters{}",
                            crate::i18n::tr(lang, "Rig"),
                            nodes_len,
                            clusters_len,
                            if has_led { " · LED" } else { "" }
                        );
                        badge(ui, INFO, &rig_text);
                        if self.show.music.is_some() {
                            let mut set_times = false;
                            ui.menu_button(format!("{} ▾", tr("Timing tools")), |ui| {
                                ui.selectable_value(&mut self.music_sections, true, "Song sections");
                                ui.selectable_value(&mut self.music_sections, false, "Fixed bars");
                                if !self.music_sections {
                                    ui.add(DragValue::new(&mut self.every_bars).range(1..=32).suffix(" bars"));
                                }
                                ui.checkbox(&mut self.only_empty, "Untimed cues only");
                                if ui.button("Set cue times").clicked() {
                                    set_times = true;
                                    ui.close_menu();
                                }
                            });
                            if set_times {
                                self.new_version(None, true);
                            }
                        }
                    });

                    let mut muted_lanes=self.tc.muted.clone();
                    let mut locked_lanes=self.tc.locked.clone();
                    let total_dur = self.timeline_duration();
                    let tracks_copy = self.show.tracks.clone();
                    let mut regen_lane: Option<usize> = None;

                    for (track_idx, track_name) in tracks_copy.iter().enumerate() {
                        let is_muted = muted_lanes.contains(&track_idx);
                        let is_locked = locked_lanes.contains(&track_idx);
                        ui.horizontal(|ui| {
                            let ctrl_w = if ui.available_width() < 520. { 150. } else { 195. };
                            ui.allocate_ui_with_layout(vec2(ctrl_w, 22.), Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 3.;
                                ui.add_sized([62., 18.], Label::new(RichText::new(track_name).size(11.).color(if is_muted { MUTED } else { INK })).truncate());
                                if ui.selectable_label(is_muted, RichText::new(crate::i18n::tr(lang, "Mute")).size(10.)).clicked() {
                                    if is_muted { muted_lanes.remove(&track_idx); } else { muted_lanes.insert(track_idx); }
                                }
                                if ui.selectable_label(is_locked, RichText::new(crate::i18n::tr(lang, "Lock")).size(10.)).clicked() {
                                    if is_locked { locked_lanes.remove(&track_idx); } else { locked_lanes.insert(track_idx); }
                                }
                                if ui.add_enabled(self.show.music.is_some() && !is_locked, Button::new(RichText::new(crate::i18n::tr(lang, "Regen")).size(10.)).min_size(vec2(0., 18.))).clicked() {
                                    regen_lane = Some(track_idx);
                                }
                            });
                            let strip_w = ui.available_width().max(80.);
                            let (strip, strip_res) = ui.allocate_exact_size(vec2(strip_w, 22.), Sense::click_and_drag());
                            let sp = ui.painter_at(strip);
                            sp.rect_filled(strip, 3.0, if is_muted { PANEL } else { SUNK });
                            for (ci, c) in self.show.cues.iter().enumerate() {
                                if !c.timed || c.track != track_idx { continue; }
                                let x0 = strip.left() + (c.at / total_dur).clamp(0., 1.) * strip.width();
                                let x1 = strip.left() + (c.end_time().max(c.at+0.25) / total_dur).clamp(0., 1.) * strip.width();
                                let x1 = x1.max(x0 + 5.0).min(strip.right());
                                let mut col = match c.action {
                                    CueAction::Blackout { .. } => ALERT,
                                    CueAction::Strobe { .. } => WARN,
                                    CueAction::Look => self.show.scene(c.scene).map(|s| color(s.color)).unwrap_or(ACCENT),
                                };
                                if is_muted { col = col.gamma_multiply_u8(90); }
                                let active = self.cue == Some(ci);
                                let rect = Rect::from_min_max(pos2(x0, strip.top() + 2.), pos2(x1, strip.bottom() - 2.));
                                sp.rect_filled(rect, 2.0, col.gamma_multiply_u8(if active { 210 } else { 140 }));
                                if active {
                                    sp.rect_stroke(rect, 2.0, Stroke::new(1.5_f32, INK), StrokeKind::Inside);
                                }
                                if rect.width() > 18. {
                                    sp.text(pos2(rect.left() + 3., rect.center().y), Align2::LEFT_CENTER, format!("{:02}", ci + 1), FontId::monospace(9.), ON_ACCENT);
                                }
                            }
                            let lph_x = strip.left() + (self.cursor() / total_dur).clamp(0., 1.) * strip.width();
                            sp.line_segment([pos2(lph_x, strip.top()), pos2(lph_x, strip.bottom())], Stroke::new(1.5_f32, INFO));
                            sp.rect_stroke(strip, 3.0, Stroke::new(1_f32, EDGE), StrokeKind::Inside);

                            let drag_id = Id::new(("multilane_drag", track_idx));
                            if (strip_res.clicked() || strip_res.drag_started()) && strip_res.interact_pointer_pos().is_some() {
                                let ptr = strip_res.interact_pointer_pos().unwrap();
                                let mut hit = None;
                                // Later moves are drawn over a longer section cue.
                                for (ci, c) in self.show.cues.iter().enumerate().rev() {
                                    if !c.timed || c.track != track_idx { continue; }
                                    let x0 = strip.left() + (c.at / total_dur).clamp(0., 1.) * strip.width();
                                    let x1 = (strip.left() + (c.end_time().max(c.at+0.25) / total_dur).clamp(0., 1.) * strip.width()).max(x0 + 6.0);
                                    if ptr.x >= x0 - 4. && ptr.x <= x1 + 4. {
                                        hit = Some(ci);
                                        break;
                                    }
                                }
                                if let Some(ci) = hit {
                                    if strip_res.clicked() { self.preview_seek(self.show.cues[ci].at,true); }
                                    if strip_res.drag_started() && !is_locked {
                                        ui.data_mut(|d| d.insert_temp(drag_id, Some(ci)));
                                    }
                                }
                            }
                            if strip_res.dragged() && !is_locked {
                                if let Some(Some(ci)) = ui.data(|d| d.get_temp::<Option<usize>>(drag_id)) {
                                    if let Some(c) = self.show.cues.get_mut(ci) {
                                        let delta_s = strip_res.drag_delta().x / strip.width().max(1.) * total_dur;
                                        c.at = (c.at + delta_s).clamp(0., total_dur);
                                        c.generated=Some(false);
                                        self.dirty = true;
                                    }
                                }
                            }
                            if strip_res.drag_stopped() {
                                if let Some(Some(ci)) = ui.data(|d| d.get_temp::<Option<usize>>(drag_id)) {
                                    if !is_locked {
                                        if let Some(c) = self.show.cues.get_mut(ci) {
                                            c.at = snap(c.at, self.show.bpm, self.snap);
                                        }
                                    }
                                    ui.data_mut(|d| d.insert_temp(drag_id, Option::<usize>::None));
                                }
                            }
                        });
                    }
                    if self.tc.muted!=muted_lanes{
                        self.tc.muted=muted_lanes;
                        if self.tc.active{self.sync_cues_to_playhead();}
                    }
                    self.tc.locked=locked_lanes;
                    if let Some(lane_idx)=regen_lane{
                        if self.tc.locked.contains(&lane_idx){
                            self.notify(crate::i18n::tr(lang,"Unlock lane to regenerate"),true);
                        }else{self.new_version(Some(lane_idx),false);}
                    }
                });
            });
        ui.add_space(4.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let name = self.show.scene(self.selected_cue_scene).map(|s| s.name.clone()).unwrap_or_else(|| "Choose scene".into());
                ComboBox::from_id_salt("cue_src").selected_text(name).show_ui(ui, |ui| {
                    for s in &self.show.scenes { ui.selectable_value(&mut self.selected_cue_scene, s.id, &s.name); }
                });
                if primary(ui, "+ Add cue").clicked() { self.append_cue(self.selected_cue_scene); }
                if crate::ui_kit::button(ui, "Record & +Cue", crate::ui_kit::Prominence::Tonal).on_hover_text("Capture current programmer look as a scene and append a cue").clicked() {
                    self.record_and_add_cue();
                }
                if self.cue.is_some() && crate::ui_kit::button(ui, "Dup", crate::ui_kit::Prominence::Secondary).on_hover_text("Duplicate active cue").clicked() {
                    self.duplicate_active_cue();
                }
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
        let mut cue_fav: Option<(u32, String)> = None;
        let fav_cues: std::collections::BTreeSet<u32> = self.show.favorites.iter()
            .filter_map(|f| f.cue_index(&self.show.cues).map(|i|i as u32))
            .collect();
        ScrollArea::both().id_salt("cues_table").show(ui, |ui| {
            let compact=ui.available_width()<940.;
            ui.spacing_mut().button_padding.x=if compact {4.}else{6.};
            ui.spacing_mut().item_spacing.x=4.;
            Grid::new("cue_grid").striped(true).min_col_width(18.).spacing([if compact{4.}else{6.},6.]).min_row_height(28.).show(ui, |ui| {
                for h in ["#", "NAME", "TRACK", "TC", "AT (s)", "DELAY", "FADE", tr("MOVE (s)"), "OUT FADE", "HOLD", "MIB", "FOLLOW", "ORDER", ""] { cap(ui, h); }
                ui.end_row();
                for (i, c) in self.show.cues.iter_mut().enumerate() {
                    let is_fav = fav_cues.contains(&(i as u32));
                    let cname = c.name.clone();
                    let before=c.clone();
                    ui.push_id(i, |ui| {
                        let r = pill(ui, &format!("{:02}  ›", i + 1), self.cue == Some(i));
                        if r.clicked() { go = Some(i); }
                        r.context_menu(|ui| {
                            let lbl = if is_fav { "★ Unpin Favorite" } else { "★ Pin to Favorites" };
                            if ui.button(lbl).clicked() {
                                cue_fav = Some((i as u32, cname.clone()));
                                ui.close_menu();
                            }
                        });
                    });
                    // The track already has its own column. Keep the full generated name until edited.
                    let mut title=c.name.strip_prefix(crate::auto_director::AUTO_CUE_PREFIX)
                        .and_then(|s|s.split_once(" · ")).filter(|(track,_)|c.is_generated() || *track==self.show.tracks[c.track])
                        .map_or(c.name.as_str(),|(_,s)|s).to_owned();
                    if ui.add_sized([if compact{104.}else{118.},25.],TextEdit::singleline(&mut title)).on_hover_text(cname).changed(){
                        c.name=title;
                    }
                    ComboBox::from_id_salt(("track_for", i)).width(if compact{122.}else{134.}).truncate().selected_text(&self.show.tracks[c.track]).show_ui(ui, |ui| {
                        for (k, n) in self.show.tracks.iter().enumerate() { ui.selectable_value(&mut c.track, k, n); }
                    });
                    ui.checkbox(&mut c.timed, "");
                    if ui.add(DragValue::new(&mut c.at).range(0.0..=86400.).speed(0.05)).drag_stopped() { c.at = snap(c.at, self.show.bpm, self.snap); }
                    ui.add(DragValue::new(&mut c.delay).range(0.0..=120.).speed(0.05));
                    ui.add(DragValue::new(&mut c.fade).range(0.0..=120.).speed(0.05));
                    if let Some(seconds)=c.pos_fade.as_mut() {
                        let reset=ui.horizontal(|ui|{
                            ui.add(DragValue::new(seconds).range(0.0..=86400.).speed(0.02).max_decimals(2))
                                .on_hover_text(tr("Pan and tilt time in seconds"));
                            ui.small_button("↺").on_hover_text(tr("Use the cue fade time for movement")).clicked()
                        });
                        if reset.inner {c.pos_fade=None;}
                    }else if ui.small_button("= Fade").on_hover_text(tr("Set a separate movement time")).clicked(){
                        c.pos_fade=Some(c.fade);
                    }
                    match c.out_fade.as_mut() {
                        None => {
                            if ui.small_button("= In").on_hover_text("Set separate out-fade").clicked() {
                                c.out_fade = Some(c.fade);
                            }
                        }
                        Some(v) => {
                            let mut clear = false;
                            ui.horizontal(|ui| {
                                ui.add(DragValue::new(v).range(0.0..=120.).speed(0.05));
                                if ui.small_button("x").on_hover_text("Revert to in-fade").clicked() {
                                    clear = true;
                                }
                            });
                            if clear { c.out_fade = None; }
                        }
                    }
                    ui.add(DragValue::new(&mut c.hold).range(0.0..=3600.).speed(0.1));
                    ui.horizontal(|ui|{
                        ui.checkbox(&mut c.mib, "").on_hover_text("Move-In-Black: pre-position dark fixtures before this cue");
                        let mut enabled=c.haze.is_some();
                        if ui.checkbox(&mut enabled,"Haze").on_hover_text("3D preview only").changed(){
                            c.haze=enabled.then_some(self.show.stage.haze);
                        }
                        if let Some(h)=&mut c.haze{ui.add(DragValue::new(h).speed(0.01).range(0.0..=1.0));}
                    });
                    ui.horizontal(|ui|{
                        ui.checkbox(&mut c.follow, "");
                        ui.checkbox(&mut c.ending,tr("End")).on_hover_text("Preserve this ending on this track when regenerating");
                    });
                    ui.horizontal(|ui| {
                        if ui.small_button("↑").clicked() && i > 0 { reorder = Some((i, i - 1)); }
                        if ui.small_button("↓").clicked() { reorder = Some((i, i + 1)); }
                    });
                    if ui.add_sized(vec2(24., 22.), Button::new("×").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Remove cue").clicked() { remove = Some(i); }
                    if *c!=before {c.generated=Some(false);self.dirty=true;}
                    ui.end_row();
                }
            });
        });
        if let Some(i) = go { self.fire_cue(i); }
        if let Some(i) = remove { self.show.cues.remove(i); self.cue = None; }
        if let Some((a, b)) = reorder { if b < self.show.cues.len() { self.show.cues.swap(a, b); self.cue = None; } }
        if let Some((cid, label)) = cue_fav { self.toggle_favorite(FavoriteKind::Cue, cid, label); }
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
        let pix_cr = CornerRadius::same(7);
        paint.rect_filled(rect, pix_cr, SUNK);
        paint.rect_stroke(rect, pix_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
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
        let lang = self.lang;
        let active_out_u: Vec<u16> = if self.output.enabled() {
            self.show.fixtures.iter().filter(|f| !f.is_unpatched()).map(|f| f.universe).collect::<BTreeSet<_>>().into_iter().collect()
        } else {
            Vec::new()
        };
        let conflicts = self.dmx_in.universe_conflicts(&active_out_u, &self.artnet_nodes);
        ui.horizontal_wrapped(|ui| {
            heading(ui, "Outputs");
            badge(ui, if self.output.enabled() { OK } else { MUTED }, if self.output.enabled() { "Transmitting live DMX" } else { "Simulation" });
            if self.output.sync_enabled {
                badge(ui, INFO, crate::i18n::tr(lang, "ArtSync / sACN Sync"));
            }
            if !conflicts.is_empty() {
                badge(ui, WARN, &format!("{} conflict{}", conflicts.len(), if conflicts.len() == 1 { "" } else { "s" }));
            }
        });
        ui.add_space(4.);
        let mut subtab = self.output_subtab;
        crate::ui_kit::segmented(
            ui,
            "output_subtab_seg",
            &mut subtab,
            &[
                (0, crate::i18n::tr(lang, "DMX I/O & Monitor"), "Art-Net, sACN, USB DMX output, DMX input, timecode and 512-channel monitor"),
                (1, crate::i18n::tr(lang, "Nodes & RDM"), "Art-Net node discovery, multi-source conflict check, ArtSync/sACN Sync and RDM"),
                (2, crate::i18n::tr(lang, "Live Fixture Test"), "Test fixture channels, ChannelFunctions, wheels and 5s Lamp/Reset with live 3D preview"),
            ],
        );
        if subtab != self.output_subtab {
            self.set_output_subtab(subtab);
        }
        ui.add_space(6.);
        match self.output_subtab {
            1 => self.outputs_nodes_rdm_subtab(ui, &conflicts),
            2 => self.outputs_live_test_subtab(ui),
            _ => {
                ScrollArea::vertical().id_salt("outputs-io").show(ui,|ui|self.outputs_dmx_io_subtab(ui));
            }
        }
    }

    fn outputs_dmx_io_subtab(&mut self, ui: &mut Ui) {
        crate::ui_kit::card_full(ui, |ui| {
            let mut scan_artnet = false;
            let mut scan_usb = false;
            let mut probe_usb = false;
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
                            (Protocol::UsbOpenDmx, Protocol::UsbOpenDmx.name(), "Open DMX FTDI 250kbaud"),
                            (Protocol::Udmx, Protocol::Udmx.name(), "uDMX USB control transfer"),
                        ],
                    );
                    match self.output.protocol {
                        Protocol::UsbDmxPro | Protocol::UsbOpenDmx => {
                            ui.label("Port");
                            ComboBox::from_id_salt("usb_port_sel").width(175.).selected_text(if self.output.usb_port.is_empty() { "Select serial port…" } else { &self.output.usb_port }).show_ui(ui, |ui| {
                                for port in &self.usb_ports {
                                    ui.selectable_value(&mut self.output.usb_port, port.clone(), port);
                                }
                            });
                            if ui.small_button("Scan USB").clicked() { scan_usb = true; }
                            if ui.small_button("Probe USB Protocol").on_hover_text("Detect Enttec Pro vs Open DMX on selected port").clicked() {
                                probe_usb = true;
                            }
                            ui.label("Universe");
                            ui.add(DragValue::new(&mut self.output.usb_universe).range(1..=63999));
                        }
                        Protocol::Udmx => {
                            ui.label("Universe");
                            ui.add(DragValue::new(&mut self.output.usb_universe).range(1..=63999));
                            small(ui, "Direct USB (VID 0x16C0 / PID 0x05DC)");
                        }
                        Protocol::ArtNet => {
                            ui.label("Destination");
                            ui.add(TextEdit::singleline(&mut self.output.dest).desired_width(145.));
                            if ui.small_button("Broadcast").on_hover_text("255.255.255.255 (all Art-Net nodes)").clicked() { self.output.dest = "255.255.255.255".into(); }
                            if ui.small_button("Localhost").clicked() { self.output.dest = "127.0.0.1".into(); }
                            if ui.add_enabled_ui(self.artnet_scan.is_none(), |ui| crate::ui_kit::button(ui, "Scan nodes", crate::ui_kit::Prominence::Secondary)).inner.clicked() { scan_artnet = true; }
                        }
                        Protocol::Sacn => {
                            ui.label("Destination");
                            ui.add(TextEdit::singleline(&mut self.output.dest).desired_width(145.));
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
            if probe_usb {
                match crate::output::probe_usb_protocol(&self.output.usb_port) {
                    Ok(proto) => {
                        self.usb_probe_msg = format!("Probe detected: {proto}");
                        self.notify(self.usb_probe_msg.clone(), false);
                    }
                    Err(e) => {
                        self.usb_probe_msg = e.clone();
                        self.notify(e, true);
                    }
                }
            }
            if scan_artnet { self.start_artnet_discovery(); }
            if matches!(self.output.protocol, Protocol::UsbDmxPro | Protocol::UsbOpenDmx) && !self.usb_probe_msg.is_empty() {
                small(ui, &self.usb_probe_msg);
            }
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
                Protocol::UsbOpenDmx => "Open DMX FTDI 250000 8N2",
                Protocol::Udmx => "uDMX USB control transfer",
            };
            small(ui, format!("{} packets sent   ·   {port_desc}   ·   40 Hz", self.output.sent));
        });
        ui.add_space(6.);

        crate::ui_kit::card_full(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                cap(ui, "DMX INPUT & VISUALIZER");
                let in_on = self.dmx_in.enabled();
                badge(ui, if in_on { OK } else { MUTED }, if in_on { "Listening" } else { "Off" });
                ui.add_enabled_ui(!in_on, |ui| {
                    let prev_sacn = self.dmx_in_sacn;
                    crate::ui_kit::segmented_compact(
                        ui,
                        "dmx_in_proto_seg",
                        &mut self.dmx_in_sacn,
                        &[
                            (false, "Art-Net", "Art-Net OpDmx (0x5000)"),
                            (true, "sACN", "sACN E1.31"),
                        ],
                    );
                    if self.dmx_in_sacn != prev_sacn && (self.dmx_in_port == 6454 || self.dmx_in_port == 5568) {
                        self.dmx_in_port = if self.dmx_in_sacn { 5568 } else { 6454 };
                    }
                    ui.label("Port");
                    ui.add(DragValue::new(&mut self.dmx_in_port).range(1024..=65535));
                });
                let prom = if in_on { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Secondary };
                if crate::ui_kit::button(ui, if in_on { "Stop DMX In" } else { "Start DMX In" }, prom).clicked() {
                    if in_on {
                        self.dmx_in.stop();
                        self.dmx_in_frames.clear();
                        self.notify("DMX input stopped.", false);
                    } else {
                        match self.dmx_in.listen(self.dmx_in_port,self.dmx_in_sacn,self.show.fixtures.iter().map(|f|f.universe).collect()) {
                            Ok(()) => self.notify(format!("DMX input listening on UDP :{}.", self.dmx_in_port), false),
                            Err(e) => self.notify(format!("Could not start DMX input. {e}"), true),
                        }
                    }
                }
                if self.dmx_in_sacn && !in_on {
                    ui.label("Local IPv4");
                    ui.add(TextEdit::singleline(&mut self.dmx_in.interface).desired_width(108.));
                    ui.label("Sync U");
                    ui.add(DragValue::new(&mut self.dmx_in.sync_universe).range(0..=63999));
                }
                small(ui, format!("{} pkts rx · {} dropped {}", self.dmx_in.received(),self.dmx_in.dropped,if self.dmx_in.stale{"· signal lost"}else{""}));
            });
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.label("DMX-In Mode");
                crate::ui_kit::segmented_compact(
                    ui,
                    "dmx_in_mode_seg",
                    &mut self.dmx_in_mode,
                    &[
                        (DmxInMode::Htp, "HTP Merge", "Highest Takes Precedence merge with Lumora output"),
                        (DmxInMode::Ltp, "LTP Merge", "Latest Takes Precedence override from incoming DMX"),
                        (DmxInMode::Hybrid, "HTP + LTP", "Highest intensity, last changed source for other attributes"),
                        (DmxInMode::VisualizerOnly, "Visualizer Only", "Drive 3D stage purely from incoming Art-Net/sACN"),
                    ],
                );
                ui.separator();
                ui.checkbox(&mut self.dmx_driven_preview, "DMX-Driven 3D Preview")
                    .on_hover_text("Decode final DMX universe frames back into 3D Stage preview");
                ui.checkbox(&mut self.motor_physics, "Motor settling")
                    .on_hover_text("Add calibrated mechanical settling to the fixed-rate motor simulation");
            });
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                cap(ui, "TIMECODE SYNC & OUTPUT");
                self.clock_controls(ui);
            });
        });
        ui.add_space(6.);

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
        for f in self.show.fixtures.iter().filter(|f| !f.is_unpatched() && f.universe == self.mon_u) {
            let prof = &self.show.profiles[f.profile];
            for (k, attr) in prof.channels.iter().enumerate() {
                let ch = f.address as usize - 1 + k;
                if ch < 512 { labels[ch] = Some((&f.name, attr.as_str())); }
            }
        }
        let dmx_in_on = self.dmx_in.enabled();
        ScrollArea::vertical().show(ui, |ui| {
            let cols = ((ui.available_width() / 54.).floor() as usize).clamp(4, 16);
            let w = (ui.available_width() - (cols - 1) as f32 * 4.) / cols as f32;
            for start in (0..128).step_by(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for j in start..(start + cols).min(128) {
                        let a = self.mon_page * 128 + j;
                        let n = levels[a];
                        let in_val = if dmx_in_on { self.dmx_in_frames.get(&self.mon_u).map_or(0, |f| f[a]) } else { 0 };
                        let is_parked = self.parked.contains_key(&(self.mon_u, a));
                        let is_sel = self.park_selected == Some(a);
                        let (r, res) = ui.allocate_exact_size(vec2(w, 38.), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, RADIUS, if is_parked { WARN_TINT } else if n > 0 || in_val > 0 { LIFT } else { CARD });
                        p.rect_stroke(r.shrink(0.5), RADIUS, Stroke::new(if is_sel { 1.5_f32 } else { 1_f32 }, if is_parked { WARN } else if is_sel { ACCENT } else if n > 0 { EDGE_HI } else { EDGE }), StrokeKind::Inside);
                        if n > 0 {
                            let fill_bar = Rect::from_min_max(pos2(r.left() + 1., r.bottom() - 3.), pos2(r.left() + 1. + (w - 2.) * n as f32 / 255., r.bottom() - 1.));
                            let bar_col = if is_parked { WARN } else { INFO };
                            p.rect_filled(fill_bar.expand2(vec2(0., 1.5)), RADIUS, bar_col.gamma_multiply_u8(48));
                            p.rect_filled(fill_bar, RADIUS, bar_col);
                        }
                        if in_val > 0 {
                            p.rect_filled(Rect::from_min_max(pos2(r.left() + 1., r.bottom() - 5.5), pos2(r.left() + 1. + (w - 2.) * in_val as f32 / 255., r.bottom() - 3.5)), RADIUS, ACCENT);
                        }
                        p.text(r.left_top() + vec2(4., 3.), Align2::LEFT_TOP, format!("{:03}", a + 1), FontId::monospace(9.), if is_parked { WARN } else { MUTED });
                        p.text(r.center() + vec2(0., 2.), Align2::CENTER_CENTER, n, FontId::monospace(13.), if is_parked { WARN } else if n > 0 { INFO } else { MUTED });
                        if res.clicked() {
                            self.park_selected = if self.park_selected == Some(a) { None } else { Some(a) };
                        }
                        let in_suffix = if in_val > 0 { format!(" · DMX In {in_val}") } else { String::new() };
                        let tip = if let Some((fname, attr)) = labels[a] {
                            format!("U{} · Ch {:03} · {fname} ({attr}) · {n}{in_suffix}{}", self.mon_u, a + 1, if is_parked { " [PARKED]" } else { "" })
                        } else {
                            format!("U{} · Ch {:03} · Unpatched · {n}{in_suffix}{}", self.mon_u, a + 1, if is_parked { " [PARKED]" } else { "" })
                        };
                        res.on_hover_text(tip);
                    }
                });
            }
        });
    }

    fn mvr_xchange_panel(&mut self, ui: &mut Ui) {
        use crate::ui_kit::{button, Prominence::*};
        let lang = self.lang;
        let tr = |key| crate::i18n::tr(lang, key);
        crate::ui_kit::section(ui, tr("MVR-xchange (LAN)"), |ui| {
            let station = &mut self.mvr_xchange;
            let addr = station.listen_addr();
            let mut toggle = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Station Name"));
                ui.add_enabled(addr.is_none(), TextEdit::singleline(&mut station.station_name).desired_width(135.).char_limit(60));
                ui.label(tr("MVR Group"));
                ui.add_enabled(addr.is_none(), TextEdit::singleline(&mut station.mvr_group).desired_width(105.).char_limit(63));
                toggle = if addr.is_some() {
                    button(ui, tr("Stop Station"), Destructive).clicked()
                } else {
                    button(ui, tr("Start Station"), Secondary).clicked()
                };
                if let Some(addr) = addr {
                    small(ui, tr("Listening on"));
                    ui.monospace(addr.to_string());
                }
            });
            if toggle {
                if addr.is_some() {
                    station.stop();
                } else if let Err(e) = station.start(std::net::SocketAddrV4::new(std::net::Ipv4Addr::UNSPECIFIED, 0)) {
                    let msg = if e.kind() == std::io::ErrorKind::InvalidInput {
                        tr("Invalid station name or MVR group").to_string()
                    } else { format!("MVR-xchange · {e}") };
                    self.notify(msg, true);
                    return;
                }
            }
            let running = station.listen_addr().is_some();
            let busy = station.busy();
            let mut join = false;
            let mut push = false;
            let mut pull = false;
            if running {
                let mdns = station.mdns_active();
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Peer IP:port"));
                    if ui.add_enabled(!busy, TextEdit::singleline(&mut station.manual).desired_width(166.).char_limit(260)).changed() {
                        station.selected = None;
                    }
                    join = ui.add_enabled_ui(!busy && !station.manual.trim().is_empty(), |ui| {
                        button(ui, tr("Join"), Secondary)
                    }).inner.clicked();
                    if ui.add_enabled_ui(mdns, |ui| button(ui, tr("Discover"), Secondary)).inner.clicked() {
                        station.discover();
                    }
                    if !mdns { small(ui, tr("mDNS unavailable · use IP:port")); }
                    if busy { ui.spinner(); }
                });
                if station.peers.is_empty() {
                    small(ui, tr("No stations in this group"));
                } else {
                    ScrollArea::vertical().id_salt("mvr_peers").max_height(150.).show(ui, |ui| {
                        for peer in &station.peers {
                            ui.horizontal_wrapped(|ui| {
                                let selected = station.selected.as_ref() == Some(&peer.station_uuid);
                                let title = format!("{} · {} · {}", peer.station_name, peer.mvr_group, peer.listen_addr);
                                if ui.add_enabled(!busy, SelectableLabel::new(selected, title)).clicked() {
                                    station.selected = Some(peer.station_uuid.clone());
                                    station.manual = peer.listen_addr.to_string();
                                }
                                if peer.joined { badge(ui, OK, tr("Connected")); }
                                if let Some(c) = &peer.latest {
                                    ui.monospace(&c.file_uuid);
                                    if !c.comment.is_empty() { ui.label(&c.comment); }
                                }
                            });
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(TextEdit::singleline(&mut station.comment).hint_text(tr("Comment (optional)")).desired_width(195.).char_limit(512));
                    push = ui.add_enabled_ui(!busy, |ui| button(ui, tr("Push MVR Commit"), Tonal)).inner.clicked();
                    pull = ui.add_enabled_ui(!busy && !station.manual.trim().is_empty(), |ui| {
                        button(ui, tr("Pull MVR (Diff)"), Primary)
                    }).inner.clicked();
                });
            }
            if let Some(d) = &station.last_diff {
                ui.horizontal_wrapped(|ui| {
                    cap(ui, tr("Last MVR diff"));
                    for (key, count) in [("Added", d.added.len()), ("Updated", d.updated.len()),
                        ("Unpatched", d.conflicts.len()), ("Unchanged", d.unchanged),
                        ("Missing (kept)", d.missing.len()), ("Warnings", d.warnings.len())] {
                        ui.label(format!("{} {count}", tr(key)));
                    }
                });
            }
            let result = if join {
                station.connect(false).map_err(|e| e.to_string())
            } else if push {
                self.push_mvr_commit()
            } else if pull {
                self.pull_mvr_diff().map_err(|e| e.to_string())
            } else { return };
            if let Err(e) = result { self.notify(format!("MVR-xchange · {e}"), true); }
        });
    }

    fn outputs_nodes_rdm_subtab(&mut self, ui: &mut Ui, conflicts: &[crate::output::UniverseConflict]) {
        let lang = self.lang;
        ScrollArea::vertical().id_salt("outputs_nodes_rdm_scroll").show(ui, |ui| {
            if !conflicts.is_empty() {
                Frame::new()
                    .fill(WARN_TINT)
                    .stroke(Stroke::new(1.0_f32, WARN))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, WARN, "UNIVERSE CONFLICT");
                            ui.label(RichText::new("Multiple DMX sources or merging nodes detected on active universes:").strong().color(INK));
                        });
                        ui.add_space(4.);
                        for c in conflicts {
                            let srcs = if c.sources.is_empty() { String::new() } else { format!(" ({})", c.sources.join(", ")) };
                            ui.label(RichText::new(format!("• U{}: {}{}", c.universe, c.reason, srcs)).size(12.).color(INK));
                        }
                    });
                ui.add_space(6.);
            }

            let patched_u: Vec<u16> = self.show.fixtures.iter().filter(|f| !f.is_unpatched()).map(|f| f.universe).collect::<BTreeSet<_>>().into_iter().collect();
            let in_u: Vec<u16> = if self.dmx_in.enabled() {
                self.dmx_in.active_sources().into_iter().map(|s| s.universe).collect::<BTreeSet<_>>().into_iter().collect()
            } else {
                Vec::new()
            };
            if self.artnet_responder.enabled() {
                self.artnet_responder.update_universes(patched_u.clone(), in_u.clone());
            }

            crate::ui_kit::card_full(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    cap(ui, "NETWORK SYNC & ART-NET RESPONDER");
                    ui.checkbox(&mut self.output.sync_enabled, crate::i18n::tr(lang, "ArtSync / sACN Sync"))
                        .on_hover_text("Emit ArtSync (OpSync 0x5200) after Art-Net frame bursts or E1.31 Sync packet for sACN");
                    ui.label("Sync U");
                    ui.add(DragValue::new(&mut self.output.sync_universe).range(0..=63999))
                        .on_hover_text("sACN synchronization universe (1–63999; 0 disables sACN sync packet)");
                    ui.separator();
                    let resp_on = self.artnet_responder.enabled();
                    badge(ui, if resp_on { OK } else { MUTED }, if resp_on { "PollReply Active" } else { "PollReply Off" });
                    let resp_prom = if resp_on { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Secondary };
                    if crate::ui_kit::button(ui, if resp_on { "Stop Responder" } else { "Start Responder" }, resp_prom).clicked() {
                        if resp_on {
                            self.artnet_responder.stop();
                            self.notify("Art-Net PollReply responder stopped.", false);
                        } else {
                            match self.artnet_responder.start(6454, patched_u.clone(), in_u.clone()) {
                                Ok(()) => self.notify("Art-Net PollReply responder listening on UDP :6454.", false),
                                Err(e) => self.notify(format!("Could not start Art-Net responder: {e}"), true),
                            }
                        }
                    }
                    small(ui, format!("{} replies sent", self.artnet_responder.replies_sent()));
                    if ui.add_enabled_ui(self.artnet_scan.is_none(), |ui| crate::ui_kit::button(ui, "Scan nodes", crate::ui_kit::Prominence::Secondary)).inner.clicked() {
                        self.start_artnet_discovery();
                    }
                });
            });
            ui.add_space(6.);

            self.mvr_xchange_panel(ui);
            ui.add_space(6.);
            crate::ui_kit::section(ui, "DISCOVERED ART-NET NODES", |ui| {
                if self.artnet_nodes.is_empty() {
                    small(ui, "No Art-Net nodes discovered yet. Click 'Scan nodes' to broadcast ArtPoll (UDP 6454).");
                } else {
                    let nodes = self.artnet_nodes.clone();
                    for n in &nodes {
                        Frame::new()
                            .fill(CARD)
                            .stroke(Stroke::new(1.0_f32, EDGE))
                            .corner_radius(CornerRadius::same(RADIUS))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let title = if !n.short_name.is_empty() { n.short_name.as_str() } else if !n.long_name.is_empty() { n.long_name.as_str() } else { "Art-Net Node" };
                                    ui.label(RichText::new(title).strong().color(INK));
                                    ui.monospace(n.ip.to_string());
                                    if n.bind_index > 0 || (!n.bind_ip.is_empty() && n.bind_ip != n.ip.to_string()) {
                                        small(ui, format!("Bind #{} ({})", n.bind_index, if n.bind_ip.is_empty() { n.ip.to_string() } else { n.bind_ip.clone() }));
                                    }
                                    if n.rdm_capable {
                                        badge(ui, INFO, "RDM");
                                    }
                                    if n.merging {
                                        badge(ui, WARN, "Merging");
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Use for RDM").clicked() {
                                            self.rdm_node_ip = n.ip.to_string();
                                            if let Some(&u) = n.universes.first().or_else(|| n.input_universes.first()) {
                                                self.rdm_universe = u.max(1);
                                            }
                                            self.notify(format!("Selected {} for RDM on U{}.", n.ip, self.rdm_universe), false);
                                        }
                                        if ui.small_button("Use as Dest").clicked() {
                                            self.output.dest = n.ip.to_string();
                                            self.notify(format!("Art-Net destination set to {}.", n.ip), false);
                                        }
                                    });
                                });
                                let out_str = if n.universes.is_empty() { "—".to_string() } else { n.universes.iter().map(|u| format!("U{u}")).collect::<Vec<_>>().join(", ") };
                                let in_str = if n.input_universes.is_empty() { "—".to_string() } else { n.input_universes.iter().map(|u| format!("U{u}")).collect::<Vec<_>>().join(", ") };
                                small(ui, format!("Out: {out_str}  ·  In: {in_str}{}", if n.node_report.is_empty() { String::new() } else { format!("  ·  {}", n.node_report) }));
                            });
                        ui.add_space(3.);
                    }
                }
            });
            ui.add_space(6.);

            let active_sources = self.dmx_in.active_sources();
            if !active_sources.is_empty() {
                crate::ui_kit::section(ui, "ACTIVE DMX-IN SOURCES", |ui| {
                    for s in &active_sources {
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, if s.sacn { INFO } else { ACCENT }, if s.sacn { "sACN" } else { "Art-Net" });
                            ui.monospace(format!("U{}", s.universe));
                            ui.monospace(&s.ip);
                            if !s.source_name.is_empty() {
                                ui.label(&s.source_name);
                            }
                            if s.sacn {
                                small(ui, format!("Priority {}", s.priority));
                            }
                        });
                    }
                });
                ui.add_space(6.);
            }

            crate::ui_kit::section(ui, "RDM DISCOVERY & CONTROL (MANUAL ONLY)", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Node IP");
                    ui.add(TextEdit::singleline(&mut self.rdm_node_ip).desired_width(135.));
                    ui.label("Universe");
                    ui.add(DragValue::new(&mut self.rdm_universe).range(1..=63999));
                    if crate::ui_kit::button(ui, crate::i18n::tr(lang, "Discover RDM"), crate::ui_kit::Prominence::Primary).clicked() {
                        match self.rdm_node_ip.trim().parse::<std::net::Ipv4Addr>() {
                            Ok(ip) => match self.rdm.discover_artnet(ip, 6454, self.rdm_universe, 500) {
                                Ok(found) => self.notify(format!("RDM discovered {} device(s) on {ip} U{}.", found.len(), self.rdm_universe), false),
                                Err(e) => self.notify(format!("RDM discovery failed: {e}"), true),
                            },
                            Err(_) => self.notify("Enter a valid IPv4 address for Art-Net RDM discovery.", true),
                        }
                    }
                    if crate::ui_kit::button(ui, "Discover USB Pro RDM", crate::ui_kit::Prominence::Secondary).clicked() {
                        match self.rdm.discover_usb_pro(&self.output, self.rdm_universe) {
                            Ok(found) => self.notify(format!("USB Pro RDM discovered {} device(s) on U{}.", found.len(), self.rdm_universe), false),
                            Err(e) => self.notify(format!("USB Pro RDM discovery failed: {e}"), true),
                        }
                    }
                    if ui.small_button("Load Audit Log").clicked() {
                        self.rdm.load_audit_log();
                        self.notify(format!("Loaded {} RDM audit entries.", self.rdm.audit_log.len()), false);
                    }
                });
                if let Some(err) = self.rdm.last_error.clone() {
                    ui.add_space(3.);
                    ui.colored_label(WARN, err);
                }
                ui.add_space(4.);
                if self.rdm.devices.is_empty() {
                    small(ui, "No RDM devices discovered. Discovery never runs automatically during playback.");
                } else {
                    let devices = self.rdm.devices.clone();
                    let mut toggle_identify: Option<(crate::rdm::RdmUid, bool)> = None;
                    let mut do_refresh: Option<crate::rdm::RdmUid> = None;
                    let mut req_addr: Option<(crate::rdm::RdmUid, u16, Option<u32>)> = None;
                    let mut req_pers: Option<(crate::rdm::RdmUid, u8, Option<u32>)> = None;
                    for dev in &devices {
                        let uid_str = dev.uid.to_string();
                        let matched_fid = self.show.fixtures.iter()
                            .find(|f| !f.is_unpatched() && f.universe == dev.universe && f.address == dev.dmx_address)
                            .map(|f| f.id);
                        let edit_addr = self.rdm_edit_addr.entry(uid_str.clone()).or_insert(dev.dmx_address.max(1));
                        let edit_pers = self.rdm_edit_pers.entry(uid_str.clone()).or_insert(dev.personality.max(1));
                        Frame::new()
                            .fill(CARD)
                            .stroke(Stroke::new(1.0_f32, if dev.identifying { ACCENT } else { EDGE }))
                            .corner_radius(CornerRadius::same(RADIUS))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(RichText::new(&uid_str).strong().color(INFO));
                                    let name = if !dev.label.is_empty() {
                                        dev.label.clone()
                                    } else if !dev.model.is_empty() {
                                        format!("{} {}", dev.manufacturer, dev.model).trim().to_string()
                                    } else {
                                        "RDM Device".into()
                                    };
                                    ui.label(RichText::new(name).strong().color(INK));
                                    badge(ui, MUTED, &format!("U{} · {:03} ({}ch)", dev.universe, dev.dmx_address, dev.footprint));
                                    let pers_lbl = if dev.personality_label.is_empty() {
                                        format!("Mode {}/{}", dev.personality, dev.personality_count.max(1))
                                    } else {
                                        format!("Mode {}/{} ({})", dev.personality, dev.personality_count.max(1), dev.personality_label)
                                    };
                                    badge(ui, MUTED, &pers_lbl);
                                    if !dev.sensors.is_empty() {
                                        badge(ui, INFO, &format!("{} sensors", dev.sensors.len()));
                                    }
                                    if !dev.status_messages.is_empty() {
                                        badge(ui, WARN, &format!("{} status", dev.status_messages.len()));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Refresh").clicked() {
                                            do_refresh = Some(dev.uid);
                                        }
                                        let id_prom = if dev.identifying { crate::ui_kit::Prominence::Primary } else { crate::ui_kit::Prominence::Tonal };
                                        if crate::ui_kit::button(ui, crate::i18n::tr(lang, "Identify"), id_prom).clicked() {
                                            toggle_identify = Some((dev.uid, !dev.identifying));
                                        }
                                    });
                                });
                                ui.add_space(4.);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Address");
                                    ui.add(DragValue::new(edit_addr).range(1..=512));
                                    if ui.small_button("Set Addr…").on_hover_text("Opens mandatory confirmation modal before writing DMX Start Address").clicked() {
                                        req_addr = Some((dev.uid, *edit_addr, matched_fid));
                                    }
                                    ui.separator();
                                    ui.label("Personality");
                                    let pmax = dev.personality_count.max(1);
                                    ui.add(DragValue::new(edit_pers).range(1..=pmax));
                                    if ui.small_button("Set Pers…").on_hover_text("Opens mandatory confirmation modal before changing DMX Personality").clicked() {
                                        req_pers = Some((dev.uid, *edit_pers, matched_fid));
                                    }
                                });
                            });
                        ui.add_space(3.);
                    }
                    if let Some((uid, on)) = toggle_identify {
                        match self.rdm.identify(uid, on, Some(&self.output)) {
                            Ok(()) => self.notify(format!("RDM Identify {} for {uid}.", if on { "ON" } else { "OFF" }), false),
                            Err(e) => self.notify(format!("RDM Identify failed: {e}"), true),
                        }
                    }
                    if let Some(uid) = do_refresh {
                        match self.rdm.refresh_device_status(uid, Some(&self.output)) {
                            Ok(()) => self.notify(format!("Refreshed RDM sensors & status for {uid}."), false),
                            Err(e) => self.notify(format!("RDM refresh failed: {e}"), true),
                        }
                    }
                    if let Some((uid, addr, fid)) = req_addr {
                        if let Err(e) = self.queue_rdm_set_address(uid, addr, fid) {
                            self.notify(format!("Cannot prepare RDM address write: {e}"), true);
                        }
                    }
                    if let Some((uid, pers, fid)) = req_pers {
                        if let Err(e) = self.queue_rdm_set_personality(uid, pers, fid) {
                            self.notify(format!("Cannot prepare RDM personality write: {e}"), true);
                        }
                    }
                }
            });
            ui.add_space(6.);

            crate::ui_kit::section(ui, crate::i18n::tr(lang, "Audit Log"), |ui| {
                if self.rdm.audit_log.is_empty() {
                    small(ui, "No RDM audit log entries recorded yet.");
                } else {
                    ScrollArea::vertical().id_salt("rdm_audit_scroll").max_height(170.).show(ui, |ui| {
                        for entry in self.rdm.audit_log.iter().rev() {
                            ui.horizontal_wrapped(|ui| {
                                small(ui, &entry.timestamp);
                                badge(ui, if entry.outcome.eq_ignore_ascii_case("ok") { OK } else { WARN }, &entry.outcome);
                                ui.monospace(&entry.uid);
                                small(ui, format!("U{} · {} · {}", entry.universe, entry.action, entry.detail));
                            });
                        }
                    });
                }
            });
        });
    }

    fn outputs_live_test_subtab(&mut self, ui: &mut Ui) {
        let lang = self.lang;
        if self.show.fixtures.is_empty() {
            small(ui, "Patch at least one fixture to use Live Fixture Test.");
            return;
        }
        let current_fid = self.live_test.fixture_id
            .filter(|id| self.show.fixture(*id).is_some())
            .or_else(|| self.sel.first().copied().filter(|id| self.show.fixture(*id).is_some()))
            .unwrap_or(self.show.fixtures[0].id);
        if !self.live_test.active || self.live_test.fixture_id != Some(current_fid) {
            self.enter_live_test(current_fid);
        }

        let Some(fixture) = self.show.fixture(current_fid).cloned() else { return };
        let Some(profile) = self.show.profiles.get(fixture.profile).cloned() else { return };
        let editing = self.editing_allowed();
        let startup_safety = profile.validate_startup_safety();

        ui.horizontal_wrapped(|ui| {
            ui.label("Fixture");
            let mut chosen_fid = current_fid;
            let sel_label = format!("{} (U{}.{:03} · {})", fixture.name, fixture.universe, fixture.address, profile.name);
            ComboBox::from_id_salt("live_test_fixture_sel")
                .width(260.)
                .selected_text(sel_label)
                .show_ui(ui, |ui| {
                    for f in &self.show.fixtures {
                        let pname = self.show.profiles.get(f.profile).map(|p| p.name.as_str()).unwrap_or("");
                        let lbl = format!("{} (U{}.{:03} · {})", f.name, f.universe, f.address, pname);
                        ui.selectable_value(&mut chosen_fid, f.id, lbl);
                    }
                });
            if chosen_fid != current_fid {
                self.enter_live_test(chosen_fid);
            }
            if crate::ui_kit::button(ui, crate::i18n::tr(lang, "Reset Test Overrides"), crate::ui_kit::Prominence::Secondary).clicked() {
                self.reset_live_test_overrides();
                self.notify("Restored fixture test overrides.", false);
            }
            badge(ui, INFO, "DMX-Driven 3D Preview");
            if !editing {
                badge(ui, WARN, "Read-only in Show mode");
            }
            if profile.unverified {
                badge(ui, WARN, "Unverified Profile · Locked");
            } else if profile.is_pyro() {
                badge(ui, if self.pyro_locked { WARN } else { ALERT }, if self.pyro_locked { "Pyro Safe Active" } else { "Pyro Armed" });
            }
            if let Err(ref msg) = startup_safety {
                let resp = ui.add(
                    Button::new(RichText::new("Startup Safety Warning").size(11.).strong().color(WARN))
                        .fill(WARN_TINT)
                        .stroke(Stroke::new(1.0_f32, WARN))
                        .corner_radius(CornerRadius::same(RADIUS)),
                );
                resp.on_hover_text(msg);
            }
        });
        ui.add_space(6.);

        // Build live fixture DMX byte slice from current DMX frame (falling back to overrides/defaults).
        let ch_len = profile.channels.len();
        let mut live_bytes = vec![0u8; ch_len];
        let univ_frame = self.levels.get(&fixture.universe);
        for i in 0..ch_len {
            let slot = fixture.address.saturating_sub(1) as usize + i;
            let from_frame = if !fixture.is_unpatched() && slot < 512 {
                univ_frame.map(|arr| arr[slot])
            } else {
                None
            };
            live_bytes[i] = fixture.channels.get(&i).copied()
                .or(from_frame)
                .unwrap_or_else(|| profile.defaults.get(i).copied().unwrap_or(0));
        }

        let avail = ui.available_size();
        let side_by_side = avail.x >= 760.0;
        let left_w = if side_by_side { (avail.x * 0.56).clamp(360.0, 660.0) } else { avail.x };
        let right_w = if side_by_side { (avail.x - left_w - 10.0).max(220.0) } else { avail.x };
        let pane_h = avail.y.max(260.0);

        let render_controls = |ui: &mut Ui, desk: &mut Desk| {
            ScrollArea::vertical().id_salt("live_test_controls_scroll").max_height(pane_h).show(ui, |ui| {
                // Live DMX Slot Byte Meter
                crate::ui_kit::card_full(ui, |ui| {
                    cap(ui, "LIVE DMX SLOTS");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        for (i, attr) in profile.channels.iter().enumerate() {
                            let val = live_bytes[i];
                            let overridden = fixture.channels.contains_key(&i);
                            let blocked = desk.live_test_channel_blocked(current_fid, i);
                            let (r, res) = ui.allocate_exact_size(vec2(52., 38.), Sense::hover());
                            let p = ui.painter();
                            let fill = if blocked.is_some() { WARN_TINT } else if overridden { ACCENT_TINT } else if val > 0 { LIFT } else { CARD };
                            let stroke_col = if blocked.is_some() { WARN } else if overridden { ACCENT } else if val > 0 { EDGE_HI } else { EDGE };
                            p.rect_filled(r, RADIUS, fill);
                            p.rect_stroke(r.shrink(0.5), RADIUS, Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);
                            if val > 0 {
                                let bar_w = (r.width() - 2.) * val as f32 / 255.;
                                p.rect_filled(Rect::from_min_max(pos2(r.left() + 1., r.bottom() - 3.), pos2(r.left() + 1. + bar_w, r.bottom() - 1.)), RADIUS, if overridden { ACCENT } else { INFO });
                            }
                            let addr_num = fixture.address as usize + i;
                            p.text(r.left_top() + vec2(3., 2.), Align2::LEFT_TOP, format!("{addr_num:03}"), FontId::monospace(8.5), MUTED);
                            p.text(r.center() + vec2(0., 1.), Align2::CENTER_CENTER, format!("{val:3}"), FontId::monospace(12.5), if blocked.is_some() { WARN } else if overridden { ACCENT_HI } else { INK });
                            let lbl = profile.labels.get(i).filter(|s| !s.is_empty()).map(String::as_str).unwrap_or(attr.as_str());
                            let tip = match blocked {
                                Some(reason) => format!("Ch {} (DMX {addr_num:03}) · {lbl} ({attr}) · {val} [{reason}]", i + 1),
                                None => format!("Ch {} (DMX {addr_num:03}) · {lbl} ({attr}) · {val}{}", i + 1, if overridden { " [OVERRIDE]" } else { "" }),
                            };
                            res.on_hover_text(tip);
                        }
                    });
                });
                ui.add_space(6.);

                // ChannelFunctions & ChannelSets (GDTF/rich profiles)
                if !profile.channel_functions.is_empty() {
                    crate::ui_kit::section(ui, "CHANNEL FUNCTIONS & SETS", |ui| {
                        for (cfi, cf) in profile.channel_functions.iter().enumerate() {
                            if cf.offsets.is_empty() { continue; }
                            let mm_active = cf.mode_master.as_ref().is_none_or(|mm| crate::physics::mode_master_active(mm, &live_bytes));
                            let blocked = cf.offsets.iter().find_map(|&off| desk.live_test_channel_blocked(current_fid, off as usize));
                            let (lo, hi) = if cf.dmx_from <= cf.dmx_to { (cf.dmx_from, cf.dmx_to) } else { (cf.dmx_to, cf.dmx_from) };
                            let max_w = cf.max_dmx();
                            let hi = hi.min(max_w);
                            let cur_raw = crate::physics::read_dmx_multi(&live_bytes, &cf.offsets).unwrap_or(lo);
                            let ev = crate::physics::eval_channel_function(cf, &live_bytes);
                            ui.push_id(("lt_cf", cfi), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let title = if !cf.name.is_empty() { cf.name.as_str() } else if !cf.attribute.is_empty() { cf.attribute.as_str() } else { "Function" };
                                    ui.label(RichText::new(title).strong().color(if mm_active { INK } else { MUTED }));
                                    small(ui, format!("{}b · {lo}..{hi}", cf.byte_width() * 8));
                                    if !mm_active {
                                        badge(ui, MUTED, "Inactive (ModeMaster)");
                                    }
                                    if let Some(phys) = ev.as_ref().and_then(|e| e.physical) {
                                        small(ui, format!("{phys:.2}"));
                                    }
                                    if let Some(reason) = blocked {
                                        badge(ui, WARN, if reason == "Hold 5s only" { "[HOLD 5s ONLY]" } else { "[LOCKED]" });
                                    }
                                });
                                if blocked.is_none() {
                                    let mut raw_val = cur_raw.clamp(lo, hi);
                                    ui.horizontal(|ui| {
                                        ui.add_enabled_ui(editing && mm_active, |ui| {
                                            if ui.add(Slider::new(&mut raw_val, lo..=hi).show_value(false)).changed() {
                                                if let Err(e) = desk.live_test_set_function_raw(current_fid, cf, raw_val) {
                                                    desk.notify(e, true);
                                                }
                                            }
                                        });
                                        ui.monospace(format!("{cur_raw}"));
                                    });
                                    if !cf.sets.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(4., 3.);
                                            for set in cf.sets.iter().take(24) {
                                                let (slo, shi) = if set.dmx_from <= set.dmx_to { (set.dmx_from, set.dmx_to) } else { (set.dmx_to, set.dmx_from) };
                                                let mid = slo + (shi - slo) / 2;
                                                let active = cur_raw >= slo && cur_raw <= shi;
                                                let swatch = set.wheel_slot_index.and_then(|idx| {
                                                    if idx == 0 { return None; }
                                                    profile.wheels.iter().find(|w| w.name == cf.wheel)
                                                        .and_then(|w| w.slots.get((idx - 1) as usize))
                                                        .and_then(|sl| sl.rgb)
                                                        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                                                });
                                                let lbl = if set.name.is_empty() { format!("{slo}–{shi}") } else { set.name.clone() };
                                                ui.add_enabled_ui(editing && mm_active, |ui| {
                                                    if crate::ui_kit::chip(ui, &lbl, active, swatch).clicked() {
                                                        if let Err(e) = desk.live_test_set_function_raw(current_fid, cf, mid) {
                                                            desk.notify(e, true);
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                    }
                                }
                                ui.add_space(4.);
                            });
                        }
                    });
                    ui.add_space(6.);
                }

                // Per-Channel Controls & Legacy Wheel/Shutter/Gobo/Prism/Frost Quick Chips
                crate::ui_kit::section(ui, "CHANNELS & WHEELS", |ui| {
                    for (ch_idx, attr) in profile.channels.iter().enumerate() {
                        let lbl = profile.labels.get(ch_idx).filter(|s| !s.is_empty()).map(String::as_str).unwrap_or(attr.as_str());
                        let blocked = desk.live_test_channel_blocked(current_fid, ch_idx);
                        let mut val = live_bytes[ch_idx];
                        let overridden = fixture.channels.contains_key(&ch_idx);
                        ui.push_id(("lt_ch", ch_idx), |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.monospace(format!("{:02}", ch_idx + 1));
                                ui.label(RichText::new(lbl).color(if blocked.is_some() { WARN } else { INK }));
                                if let Some(reason) = blocked {
                                    let btxt = if reason == "Hold 5s only" { "[HOLD 5s ONLY]".to_string() } else { format!("[LOCKED: {reason}]") };
                                    badge(ui, WARN, &btxt);
                                } else {
                                    ui.add_enabled_ui(editing, |ui| {
                                        if crate::ui_kit::inline_slider(ui, &mut val, 0..=255, 130.).changed() {
                                            if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, val) {
                                                desk.notify(e, true);
                                            }
                                        }
                                    });
                                    ui.monospace(format!("{val:3}"));
                                    if overridden && ui.add_enabled_ui(editing, |ui| ui.small_button("Def")).inner.clicked() {
                                        let def = profile.defaults.get(ch_idx).copied().unwrap_or(0);
                                        if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, def) {
                                            desk.notify(e, true);
                                        }
                                    }
                                }
                            });
                            if blocked.is_none() && editing {
                                match attr.as_str() {
                                    "colorWheel" if !profile.wheel.is_empty() => {
                                        ui.horizontal_wrapped(|ui| {
                                            for (idx, &(dmx, rgb)) in profile.wheel.iter().enumerate() {
                                                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                                if crate::ui_kit::chip(ui, &format!("C{} ({dmx})", idx + 1), val == dmx, Some(col)).clicked() {
                                                    if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, dmx) { desk.notify(e, true); }
                                                }
                                            }
                                        });
                                    }
                                    "gobo" if !profile.gobos.is_empty() => {
                                        ui.horizontal_wrapped(|ui| {
                                            for (idx, g) in profile.gobos.iter().enumerate() {
                                                let mid = g.from + (g.to.saturating_sub(g.from)) / 2;
                                                let name = if g.gobo.is_empty() { format!("G{}", idx + 1) } else { g.gobo.clone() };
                                                if crate::ui_kit::chip(ui, &name, val >= g.from && val <= g.to, None).clicked() {
                                                    if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, mid) { desk.notify(e, true); }
                                                }
                                            }
                                        });
                                    }
                                    "shutter" if !profile.shutter.is_empty() => {
                                        ui.horizontal_wrapped(|ui| {
                                            for sr in &profile.shutter {
                                                let mid = sr.from + (sr.to.saturating_sub(sr.from)) / 2;
                                                let active = val >= sr.from && val <= sr.to;
                                                if crate::ui_kit::chip(ui, &format!("{:?} ({mid})", sr.kind), active, None).clicked() {
                                                    if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, mid) { desk.notify(e, true); }
                                                }
                                            }
                                        });
                                    }
                                    "prism" if !profile.prism_on.is_empty() => {
                                        ui.horizontal_wrapped(|ui| {
                                            if crate::ui_kit::chip(ui, "Open (0)", val == 0, None).clicked() {
                                                if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, 0) { desk.notify(e, true); }
                                            }
                                            for (pi, &[lo, hi]) in profile.prism_on.iter().enumerate() {
                                                let mid = lo + (hi.saturating_sub(lo)) / 2;
                                                if crate::ui_kit::chip(ui, &format!("Prism {} ({mid})", pi + 1), val >= lo && val <= hi, None).clicked() {
                                                    if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, mid) { desk.notify(e, true); }
                                                }
                                            }
                                        });
                                    }
                                    "frost" if profile.frost_range.is_some() => {
                                        if let Some([lo, hi]) = profile.frost_range {
                                            ui.horizontal_wrapped(|ui| {
                                                for (name, v) in [("Open (0)", 0u8), ("Mid", lo + (hi.saturating_sub(lo)) / 2), ("Full", hi)] {
                                                    if crate::ui_kit::chip(ui, name, val == v, None).clicked() {
                                                        if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, v) { desk.notify(e, true); }
                                                    }
                                                }
                                            });
                                        }
                                    }
                                    "macro" | "auto" if !profile.macros.is_empty() => {
                                        ui.horizontal_wrapped(|ui| {
                                            for (dmx, name) in &profile.macros {
                                                let lbl = if name.is_empty() { format!("Macro {dmx}") } else { name.clone() };
                                                if crate::ui_kit::chip(ui, &lbl, val == *dmx, None).clicked() {
                                                    if let Err(e) = desk.live_test_set_channel(current_fid, ch_idx, *dmx) { desk.notify(e, true); }
                                                }
                                            }
                                        });
                                    }
                                    _ => {}
                                }
                            }
                        });
                    }
                });

                // 5-second Continuous Hold Lamp & Reset (never raw sliders)
                let has_attr = |a: &str| profile.channels.iter().any(|c| c == a);
                let show_lamp_on = profile.lamp_on.is_some() && has_attr("lamp");
                let show_lamp_off = profile.lamp_off.is_some() && has_attr("lamp");
                let show_reset = profile.reset_val.is_some() && (has_attr("reset") || has_attr("lamp"));
                if show_lamp_on || show_lamp_off || show_reset {
                    ui.add_space(6.);
                    crate::ui_kit::section(ui, crate::i18n::tr(lang, "Lamp & Reset (Hold 5s)"), |ui| {
                        small(ui, "Physical Lamp ON/OFF and Reset require a continuous 5-second hold and auto-clear after 5 seconds.");
                        ui.add_space(4.);
                        let mut any_down = false;
                        let mut fire: Option<&'static str> = None;
                        ui.horizontal_wrapped(|ui| {
                            for (show_btn, action, label) in [
                                (show_lamp_on, "lamp_on", "Lamp ON"),
                                (show_lamp_off, "lamp_off", "Lamp OFF"),
                                (show_reset, "reset", "Reset"),
                            ] {
                                if !show_btn { continue; }
                                let held_t = match desk.hold_cmd {
                                    Some((a, t)) if a == action => Some(t),
                                    _ => None,
                                };
                                let text = match held_t {
                                    Some(t) => format!("Hold {:.1}s...", (5.0 - t).max(0.0)),
                                    None => label.to_string(),
                                };
                                let font = FontId::proportional(11.5);
                                let tw = ui.fonts(|f| f.layout_no_wrap(text.clone(), font.clone(), INK).size().x);
                                let (rect, res) = ui.allocate_exact_size(vec2((tw + 20.0).max(90.0), 26.0), Sense::click_and_drag());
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
                                    Stroke::new(1.0_f32, if held_t.is_some() { ALERT } else if hot { EDGE_HI } else { EDGE }),
                                    StrokeKind::Inside,
                                );
                                paint.text(rect.center(), Align2::CENTER_CENTER, text, font, if held_t.is_some() { Color32::WHITE } else { INK });
                                if editing && !desk.black && res.is_pointer_button_down_on() && ui.input(|i| i.focused && i.pointer.primary_down()) {
                                    any_down = true;
                                    let dt = ui.ctx().input(|i| i.unstable_dt).min(0.1);
                                    let next_t = held_t.map_or(0.0, |t| t + dt);
                                    ui.ctx().request_repaint();
                                    if next_t >= 5.0 {
                                        desk.hold_cmd = Some((action, 5.0));
                                        if held_t != Some(5.0) { fire = Some(action); }
                                    } else {
                                        desk.hold_cmd = Some((action, next_t));
                                    }
                                }
                            }
                        });
                        if !any_down {
                            desk.hold_cmd = None;
                        }
                        if let Some(action) = fire {
                            desk.trigger_lamp_or_reset(action);
                        }
                    });
                }
            });
        };

        if side_by_side {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left_w, pane_h), Layout::top_down(Align::Min), |ui| {
                    render_controls(ui, self);
                });
                ui.add_space(6.);
                ui.allocate_ui_with_layout(vec2(right_w, pane_h), Layout::top_down(Align::Min), |ui| {
                    self.stage_3d_canvas(ui, vec2(right_w, pane_h.max(240.0)));
                });
            });
        } else {
            render_controls(ui, self);
            ui.add_space(6.);
            self.stage_3d_canvas(ui, vec2(avail.x.max(200.0), 220.0));
        }
    }

    fn rdm_confirm_modal(&mut self, ctx: &Context) {
        let Some(pending) = self.rdm_pending_write.clone() else { return };
        let lang = self.lang;
        let mut do_confirm = false;
        let mut do_cancel = false;
        let mut open = true;
        Window::new(crate::i18n::tr(lang, "Confirm RDM Write"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(420.)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    badge(ui, INFO, &format!("U{}", pending.universe));
                    ui.monospace(RichText::new(pending.uid.to_string()).strong().color(INK));
                    if !pending.node_label.is_empty() {
                        small(ui, &pending.node_label);
                    }
                });
                ui.add_space(6.);
                let op_summary = match &pending.op {
                    crate::rdm::RdmWriteOp::SetDmxAddress { old_address, new_address } => {
                        format!("DMX Start Address: {old_address:03} → {new_address:03}")
                    }
                    crate::rdm::RdmWriteOp::SetPersonality { old_personality, new_personality } => {
                        format!("DMX Personality: {old_personality} → {new_personality}")
                    }
                    crate::rdm::RdmWriteOp::SetDeviceLabel { old_label, new_label } => {
                        format!("Device Label: '{old_label}' → '{new_label}'")
                    }
                };
                ui.label(RichText::new(op_summary).strong().color(INK));
                ui.add_space(4.);
                if pending.patch_ok {
                    badge(ui, OK, "Local patch check passed");
                } else {
                    badge(ui, WARN, "Patch overlap / warning");
                }
                if let Some(ref w) = pending.warning {
                    ui.colored_label(WARN, w);
                }
                ui.add_space(6.);
                Frame::new()
                    .fill(WARN_TINT)
                    .stroke(Stroke::new(1.0_f32, WARN))
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new("Pyro Safe will be engaged after write. Verify the physical rig before confirming.").size(12.).color(INK));
                    });
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr(lang, "Cancel")).clicked() {
                        do_cancel = true;
                    }
                    let can_write = self.editing_allowed();
                    if ui.add_enabled(can_write, accent_button(crate::i18n::tr(lang, "Confirm RDM Write"))).clicked() {
                        do_confirm = true;
                    }
                });
            });
        if do_confirm {
            match self.confirm_pending_rdm_write() {
                Ok(entry) => self.notify(format!("RDM write confirmed ({}): {}.", entry.uid, entry.detail), false),
                Err(e) => self.notify(format!("RDM write failed: {e}"), true),
            }
        } else if do_cancel || !open {
            self.cancel_pending_rdm_write();
            self.notify("RDM write cancelled and logged.", false);
        }
    }

    /// Dedicated Setup → Remote & OSC screen for LAN companion controller pairing and 2-way OSC.
    pub fn remote_panel(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            heading(ui, "Remote & OSC");
            badge(ui, if self.remote.is_some() { OK } else { MUTED }, if self.remote.is_some() { "LAN Running" } else { "LAN Offline" });
            badge(ui, if self.osc.enabled() { OK } else { MUTED }, if self.osc.enabled() { "OSC Listening" } else { "OSC Off" });
        });
        ui.add_space(6.);
        crate::ui_kit::segmented(
            ui,
            "remote_subtab_seg",
            &mut self.remote_subtab,
            &[
                (0, "Phone / Tablet Remote", "Browser remote with QR pairing & 2D floorplan"),
                (1, "OSC (QLab / Companion / TouchOSC)", "Bidirectional OSC 1.0 UDP server & learn"),
            ],
        );
        ui.add_space(8.);

        ScrollArea::vertical().id_salt("remote_panel_scroll").show(ui, |ui| {
            let w = ui.available_width().min(820.0);
            ui.allocate_ui_with_layout(vec2(w, 0.), Layout::top_down(Align::Min), |ui| {
                if self.remote_subtab == 0 {
                    self.remote_lan_subtab(ui);
                } else {
                    self.remote_osc_subtab(ui);
                }
            });
        });
    }

    fn remote_lan_subtab(&mut self, ui: &mut Ui) {
        let mut do_rotate = false;
        let mut do_stop = false;
        let mut revoke_ip: Option<String> = None;
        let mut copy_link: Option<String> = None;

        crate::ui_kit::section(ui, "LAN REMOTE SERVER", |ui| {
            if let Some(remote) = &self.remote {
                let link = remote.link.clone();
                let address = remote.address.clone();
                let clients = remote.clients();
                let wide = ui.available_width() >= 520.0;
                if wide {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 180.0).max(200.0));
                            small(ui, format!("Active on {address} · Scan QR or open the pairing URL on a phone or tablet on the same Wi-Fi network."));
                            ui.add_space(6.);
                            Frame::new().fill(SUNK).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new(&link).monospace().size(12.).color(INFO));
                            });
                            ui.add_space(8.);
                            ui.horizontal_wrapped(|ui| {
                                if crate::ui_kit::button(ui, "Copy pairing link", crate::ui_kit::Prominence::Primary).clicked() {
                                    copy_link = Some(link.clone());
                                }
                                if crate::ui_kit::button(ui, "Rotate link", crate::ui_kit::Prominence::Secondary).on_hover_text("Generate a new pairing token and disconnect existing devices").clicked() {
                                    do_rotate = true;
                                }
                                if crate::ui_kit::button(ui, "Stop remote", crate::ui_kit::Prominence::Destructive).clicked() {
                                    do_stop = true;
                                }
                            });
                        });
                        ui.add_space(12.);
                        ui.vertical_centered(|ui| {
                            crate::qr::draw_qr(ui, &link, 160.);
                            ui.add_space(2.);
                            small(ui, "Scan to pair");
                        });
                    });
                } else {
                    small(ui, format!("Active on {address} · Scan QR or open the pairing URL on the same Wi-Fi."));
                    ui.add_space(6.);
                    crate::qr::draw_qr(ui, &link, 160.);
                    ui.add_space(6.);
                    Frame::new().fill(SUNK).stroke(Stroke::new(1_f32, EDGE)).corner_radius(crate::ui_kit::HIG_RADIUS).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new(&link).monospace().size(11.5).color(INFO));
                    });
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        if crate::ui_kit::button(ui, "Copy pairing link", crate::ui_kit::Prominence::Primary).clicked() {
                            copy_link = Some(link.clone());
                        }
                        if crate::ui_kit::button(ui, "Rotate link", crate::ui_kit::Prominence::Secondary).clicked() {
                            do_rotate = true;
                        }
                        if crate::ui_kit::button(ui, "Stop remote", crate::ui_kit::Prominence::Destructive).clicked() {
                            do_stop = true;
                        }
                    });
                }
                ui.add_space(8.);
                ui.separator();
                ui.add_space(4.);
                cap(ui, "CONNECTED DEVICES");
                if clients.is_empty() {
                    small(ui, "No phones or tablets connected in the last 60 seconds.");
                } else {
                    for (ip, secs_ago) in clients {
                        let active = secs_ago < 10.0;
                        ui.horizontal(|ui| {
                            badge(ui, if active { OK } else { MUTED }, if active { "Active" } else { "Idle" });
                            ui.label(RichText::new(&ip).monospace().size(12.).color(if active { ACCENT_HI } else { INK }));
                            small(ui, format!("{secs_ago:.0}s ago"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Revoke").on_hover_text("Block this device IP until link is rotated").clicked() {
                                    revoke_ip = Some(ip.clone());
                                }
                            });
                        });
                    }
                }
            } else {
                small(ui, "Trigger scenes, fire cues, fade Master intensity, tap BPM tempo, aim fixtures on a 2D floorplan, and toggle blackout from a browser on any phone or tablet connected to the same local network.");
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
        if let Some(link) = copy_link {
            ui.ctx().copy_text(link);
            self.notify("Remote link copied.", false);
        }
        if let Some(ip) = revoke_ip {
            if let Some(r) = &self.remote {
                r.revoke_client(&ip);
            }
            self.notify(format!("Revoked remote client {ip}."), false);
        }
        if do_rotate {
            if let Some(r) = &mut self.remote {
                r.rotate_token();
            }
            self.notify("Pairing link rotated — old links invalidated.", false);
        }
        if do_stop {
            self.remote = None;
            self.notify("LAN remote stopped.", false);
        }
        ui.add_space(8.);
        crate::ui_kit::section(ui, "PAIRING NOTES", |ui| {
            small(ui, "• Uses an embedded HTTP server with a per-session bearer token.");
            small(ui, "• Works on iOS Safari and Android Chrome with zero app install required.");
            small(ui, "• Rotate link or stop the server whenever finished to revoke active pairing sessions.");
        });
    }

    fn remote_osc_subtab(&mut self, ui: &mut Ui) {
        crate::ui_kit::section(ui, "OSC 2-WAY SERVER", |ui| {
            let on = self.osc.enabled();
            ui.horizontal_wrapped(|ui| {
                let prom = if on { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Primary };
                if crate::ui_kit::button(ui, if on { "Stop OSC" } else { "Start OSC" }, prom).clicked() {
                    if on {
                        self.osc.stop();
                        self.notify("OSC server stopped.", false);
                    } else {
                        match self.osc.start() {
                            Ok(()) => self.notify(format!("OSC server listening on UDP :{}.", self.osc.listen_port), false),
                            Err(e) => self.notify(e, true),
                        }
                    }
                }
                ui.add_enabled_ui(!on, |ui| {
                    ui.label("Listen Port");
                    ui.add(DragValue::new(&mut self.osc.listen_port).range(1024..=65535));
                });
                ui.label("Feedback IP:Port");
                ui.add(TextEdit::singleline(&mut self.osc.feedback_addr).desired_width(155.).hint_text("127.0.0.1:9000"));
            });
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.osc.feedback_on, "2-Way Feedback");
                ui.checkbox(&mut self.osc.auto_reply, "Auto-reply sender");
                ui.separator();
                small(ui, &self.osc.info);
            });
            ui.add_space(2.);
            ui.horizontal_wrapped(|ui| {
                small(ui, "Last RX:");
                if self.osc.last_rx.is_empty() {
                    small(ui, "—");
                } else {
                    ui.label(RichText::new(&self.osc.last_rx).monospace().size(11.5).color(INFO));
                }
            });
        });
        ui.add_space(8.);

        crate::ui_kit::section(ui, "OSC LEARN & CUSTOM MAPPINGS", |ui| {
            ui.horizontal_wrapped(|ui| {
                let cur_target = crate::desk::OSC_TARGETS.get(self.osc.learn_target).copied().unwrap_or("go");
                ui.label("Target");
                ComboBox::from_id_salt("osc_learn_target").width(120.).selected_text(cur_target).show_ui(ui, |ui| {
                    for (i, t) in crate::desk::OSC_TARGETS.iter().enumerate() {
                        ui.selectable_value(&mut self.osc.learn_target, i, *t);
                    }
                });
                ui.label("ID");
                ui.add(DragValue::new(&mut self.osc.learn_id).range(0..=65535));
                let learn_prom = if self.osc.learn { crate::ui_kit::Prominence::Tonal } else { crate::ui_kit::Prominence::Secondary };
                if crate::ui_kit::button(ui, if self.osc.learn { "Cancel Learn" } else { "OSC Learn" }, learn_prom).clicked() {
                    self.osc.learn = !self.osc.learn;
                }
                if self.osc.learn {
                    badge(ui, ACCENT, "Waiting for OSC message…");
                }
            });
            ui.add_space(4.);
            if self.show.osc.is_empty() {
                small(ui, "No custom OSC mappings yet. Start OSC, pick a target, click OSC Learn, and send any OSC message.");
            } else {
                let mut del_idx: Option<usize> = None;
                for (i, m) in self.show.osc.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&m.path).monospace().size(12.).color(INFO));
                        small(ui, format!("→ {} (id {})", m.target, m.id));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("x").on_hover_text("Delete OSC mapping").clicked() {
                                del_idx = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = del_idx {
                    self.show.osc.remove(i);
                    self.dirty = true;
                }
            }
        });
        ui.add_space(8.);

        crate::ui_kit::section(ui, "CANONICAL OSC ROUTES", |ui| {
            let filter_id = Id::new("osc_route_filter");
            let mut query = ui.data_mut(|d| d.get_temp::<String>(filter_id).unwrap_or_default());
            ui.horizontal(|ui| {
                ui.label("Search");
                if ui.add(TextEdit::singleline(&mut query).desired_width(220.).hint_text("Filter routes (e.g. scene, cue, master)…")).changed() {
                    ui.data_mut(|d| d.insert_temp(filter_id, query.clone()));
                }
                if !query.is_empty() && ui.small_button("Clear").clicked() {
                    query.clear();
                    ui.data_mut(|d| d.insert_temp(filter_id, String::new()));
                }
            });
            ui.add_space(4.);
            let scenes: Vec<(u32, String)> = self.show.scenes.iter().map(|s| (s.id, s.name.clone())).collect();
            let groups: Vec<(u32, String)> = self.show.groups.iter().map(|g| (g.id, g.name.clone())).collect();
            let routes = crate::osc::canonical_routes(&scenes, &groups, self.show.cues.len());
            let q = query.trim().to_ascii_lowercase();
            let mut copied: Option<String> = None;
            ScrollArea::vertical().id_salt("osc_routes_scroll").max_height(240.).show(ui, |ui| {
                Grid::new("osc_routes_grid").striped(true).spacing([10., 5.]).show(ui, |ui| {
                    for (route, desc) in &routes {
                        if !q.is_empty() && !route.to_ascii_lowercase().contains(&q) && !desc.to_ascii_lowercase().contains(&q) {
                            continue;
                        }
                        ui.label(RichText::new(route).monospace().size(11.5).color(INFO));
                        small(ui, desc);
                        if ui.small_button("Copy").clicked() {
                            copied = Some(route.clone());
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some(route) = copied {
                ui.ctx().copy_text(route.clone());
                self.notify(format!("Copied OSC route {route}"), false);
            }
        });
    }

    pub fn dialogs(&mut self, ctx: &Context) {
        self.stage_dialogs(ctx);
        self.command_palette(ctx);
        self.fixture_editor_window(ctx);
        if self.ai_config_open {
            let lang = self.lang;
            let tr = |k| crate::i18n::tr(lang, k);
            let mut open = true;
            Window::new(tr("AI Show Configuration"))
                .open(&mut open)
                .collapsible(false)
                .default_width(320.)
                .show(ctx, |ui| {
                    cap(ui, tr("STYLE MIX WEIGHTS (%)"));
                    let labels = ["Pulse", "Mae", "UCK", "FX-Mix"];
                    for (i, lbl) in labels.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(*lbl);
                            let mut w = self.ai_cfg.style_weights[i];
                            if ui.add(Slider::new(&mut w, 0..=100).suffix("%")).changed() {
                                self.ai_cfg.style_weights[i] = w;
                            }
                        });
                    }
                    ui.separator();
                    ui.add(Slider::new(&mut self.ai_cfg.front_bias, 0.0..=1.0).text(tr("Front bias")));
                    ui.add(Slider::new(&mut self.ai_cfg.size_min, 0.05..=1.0).text(tr("Size min")));
                    if self.ai_cfg.size_max < self.ai_cfg.size_min {
                        self.ai_cfg.size_max = self.ai_cfg.size_min;
                    }
                    ui.add(Slider::new(&mut self.ai_cfg.size_max, 0.05..=1.0).text(tr("Size max")));
                    ui.add(Slider::new(&mut self.ai_cfg.white_ratio, 0.0..=1.0).text(tr("White ratio")));
                    ui.add(Slider::new(&mut self.ai_cfg.gobo_prism_ratio, 0.0..=1.0).text(tr("Gobo / Prism ratio")));
                    if !self.show.groups.is_empty() {
                        ui.separator();
                        cap(ui, tr("PARTICIPATING GROUPS"));
                        small(ui, tr("Leave all unchecked to include every non-pyro light."));
                        ui.horizontal_wrapped(|ui| {
                            for g in &self.show.groups {
                                let mut on = self.ai_cfg.groups.contains(&g.id);
                                if ui.checkbox(&mut on, &g.name).changed() {
                                    if on {
                                        self.ai_cfg.groups.insert(g.id);
                                    } else {
                                        self.ai_cfg.groups.remove(&g.id);
                                    }
                                }
                            }
                        });
                    }
                });
            self.ai_config_open &= open;
        }
        if self.al_ritmo_config_open {
            let lang = self.lang;
            let tr = |k| crate::i18n::tr(lang, k);
            let mut open = true;
            Window::new(tr("Al Ritmo Configuration"))
                .open(&mut open)
                .collapsible(false)
                .default_width(320.)
                .show(ctx, |ui| {
                    ui.add(Slider::new(&mut self.al_ritmo.min_phrase_s, 4.0..=180.0).suffix("s").text(tr("Min phrase")));
                    if self.al_ritmo.max_phrase_s < self.al_ritmo.min_phrase_s {
                        self.al_ritmo.max_phrase_s = self.al_ritmo.min_phrase_s;
                    }
                    ui.add(Slider::new(&mut self.al_ritmo.max_phrase_s, 4.0..=300.0).suffix("s").text(tr("Max phrase")));
                    ui.add(Slider::new(&mut self.audio_in.analyzer.silence_hold_s, 0.2..=15.0).suffix("s").text(tr("Silence hold")));
                    ui.separator();
                    cap(ui, tr("STYLE MIX WEIGHTS (%)"));
                    let labels = ["Pulse", "Mae", "UCK", "FX-Mix"];
                    for (i, lbl) in labels.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(*lbl);
                            let mut w = self.al_ritmo.style_weights[i];
                            if ui.add(Slider::new(&mut w, 0..=100).suffix("%")).changed() {
                                self.al_ritmo.style_weights[i] = w;
                            }
                        });
                    }
                    if !self.show.groups.is_empty() {
                        ui.separator();
                        cap(ui, tr("PARTICIPATING GROUPS"));
                        small(ui, tr("Leave all unchecked to include every non-pyro light."));
                        ui.horizontal_wrapped(|ui| {
                            for g in &self.show.groups {
                                let mut on = self.al_ritmo.groups.contains(&g.id);
                                if ui.checkbox(&mut on, &g.name).changed() {
                                    if on {
                                        self.al_ritmo.groups.insert(g.id);
                                    } else {
                                        self.al_ritmo.groups.remove(&g.id);
                                    }
                                }
                            }
                        });
                    }
                });
            self.al_ritmo_config_open &= open;
        }
        if self.venue_rig_open {
            let mut open = true;
            Window::new("Venue Rigs (Montaje)")
                .open(&mut open)
                .collapsible(false)
                .default_width(420.)
                .show(ctx, |ui| {
                    cap(ui, "SAVE CURRENT RIG (.lumora-rig)");
                    ui.horizontal(|ui| {
                        ui.label("Rig name");
                        ui.add(TextEdit::singleline(&mut self.venue_rig_name).desired_width(220.).hint_text(&self.show.name));
                    });
                    ui.horizontal(|ui| {
                        ui.label("File path");
                        ui.add(TextEdit::singleline(&mut self.venue_rig_path).desired_width(260.).hint_text("Auto path in Application Support/Lumora/rigs/"));
                    });
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, "Save current rig").clicked() {
                            let rig = crate::venue_rig::extract_rig(&self.show, &self.venue_rig_name);
                            let target = if self.venue_rig_path.trim().is_empty() {
                                let dir = crate::files::app_support_dir().join("rigs");
                                let _ = std::fs::create_dir_all(&dir);
                                let clean: String = rig.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(48).collect();
                                let stem = if clean.trim_matches('_').is_empty() { "venue".to_owned() } else { clean.trim_matches('_').to_owned() };
                                dir.join(format!("{stem}.lumora-rig"))
                            } else {
                                let p = PathBuf::from(self.venue_rig_path.trim());
                                if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lumora-rig")) {
                                    p
                                } else {
                                    let mut os = p.into_os_string();
                                    os.push(".lumora-rig");
                                    PathBuf::from(os)
                                }
                            };
                            match crate::venue_rig::save_rig(&target, &rig) {
                                Ok(()) => {
                                    self.venue_rig_path = target.to_string_lossy().into_owned();
                                    self.notify(format!("Saved venue rig '{}'.", rig.name), false);
                                }
                                Err(e) => self.notify(e, true),
                            }
                        }
                        if crate::ui_kit::button(ui, "Adapt Show to Rig", crate::ui_kit::Prominence::Tonal)
                            .on_hover_text("Load the .lumora-rig at File path and remap all scenes, presets & programmer looks")
                            .clicked()
                        {
                            let p = PathBuf::from(self.venue_rig_path.trim());
                            match crate::venue_rig::open_rig(&p) {
                                Ok(rig) => {
                                    if !cfg!(test) {
                                        let _ = crate::files::write_rolling_backup(&self.show, "before_adapt_rig");
                                    }
                                    let mut adapted=self.show.clone();
                                    let msg = crate::venue_rig::adapt_show_to_rig(&mut adapted, rig);
                                    if let Err(err)=crate::files::validate(&adapted){
                                        self.notify(err,true);
                                        return;
                                    }
                                    self.output.stop();
                                    self.set_pyro_locked(true);
                                    self.reset_pulses.clear();
                                    self.hold_cmd=None;
                                    self.parked.clear();
                                    self.live.clear();
                                    self.levels.clear();
                                    self.physics.snap(&Default::default());
                                    self.show=adapted;
                                    self.sel.clear();
                                    self.sel_order.clear();
                                    self.object = None;
                                    self.dirty = true;
                                    self.geometry_revision = self.geometry_revision.wrapping_add(1);
                                    self.force_redraw = true;
                                    self.notify(msg, false);
                                }
                                Err(e) => self.notify(format!("Could not load rig: {e}"), true),
                            }
                        }
                    });
                    let rigs_dir = crate::files::app_support_dir().join("rigs");
                    if let Ok(rd) = std::fs::read_dir(&rigs_dir) {
                        let mut saved: Vec<PathBuf> = rd.flatten()
                            .map(|e| e.path())
                            .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lumora-rig")))
                            .collect();
                        saved.sort();
                        if !saved.is_empty() {
                            ui.separator();
                            cap(ui, "SAVED VENUE RIGS");
                            ScrollArea::vertical().id_salt("saved_rigs_list").max_height(110.).show(ui, |ui| {
                                for p in saved {
                                    let fname = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                    if ui.selectable_label(self.venue_rig_path == p.to_string_lossy(), fname).clicked() {
                                        self.venue_rig_path = p.to_string_lossy().into_owned();
                                    }
                                }
                            });
                        }
                    }
                    if !self.show.groups.is_empty() {
                        ui.separator();
                        cap(ui, "ADAPT SELECTED FIXTURES INTO GROUP");
                        let sel_ids: Vec<u32> = self.sel.iter().copied().collect();
                        small(ui, format!("{} fixture(s) currently selected.", sel_ids.len()));
                        ui.horizontal_wrapped(|ui| {
                            let group_names: Vec<String> = self.show.groups.iter().map(|g| g.name.clone()).collect();
                            for (gi, gname) in group_names.into_iter().enumerate() {
                                if ui.add_enabled(!sel_ids.is_empty(), Button::new(format!("Adapt into '{gname}'"))).clicked() {
                                    let n = crate::venue_rig::adapt_new_fixtures_into_group(&mut self.show, gi, &sel_ids);
                                    self.dirty = true;
                                    self.force_redraw = true;
                                    self.notify(format!("Adapted {} fixture(s) into '{}' ({n} looks updated).", sel_ids.len(), gname), false);
                                }
                            }
                        });
                    }
                });
            self.venue_rig_open &= open;
        }
        if self.backups_open {
            let mut open = true;
            let mut restore_path: Option<PathBuf> = None;
            Window::new("Restore Auto-Save / Backup")
                .open(&mut open)
                .collapsible(false)
                .default_width(420.)
                .show(ctx, |ui| {
                    let backups = crate::files::list_backups();
                    if backups.is_empty() {
                        small(ui, "No auto-saves or rolling backups found yet.");
                    } else {
                        small(ui, "Select a snapshot below to restore your show:");
                        ui.add_space(4.);
                        ScrollArea::vertical().id_salt("backups_list").max_height(240.).show(ui, |ui| {
                            for (label, path) in backups {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&label).strong().color(INK));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if crate::ui_kit::button(ui, "Restore", crate::ui_kit::Prominence::Tonal).clicked() {
                                            restore_path = Some(path.clone());
                                        }
                                    });
                                });
                                ui.separator();
                            }
                        });
                    }
                });
            self.backups_open &= open;
            if let Some(path) = restore_path {
                match self.do_file(FileAction::Open, path) {
                    Ok(()) => { self.backups_open = false; }
                    Err(e) => { self.notify(format!("Backup restore failed: {e}"), true); }
                }
            }
        }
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
                        Ok(ids) => { self.set_selection_ordered(ids); self.show_patch = false; self.notify(format!("Patched {} fixtures.", self.sel.len()), false); }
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
            Window::new(crate::i18n::tr(self.lang, a.title())).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.set_min_width(420.);
                ui.horizontal(|ui| {
                    small(ui, match a {
                        FileAction::Client => "Interactive stage · opens offline in a browser",
                        FileAction::Artwork => "PNG or JPEG artwork",
                        FileAction::Open => "Lumora show file (.lumora)",
                        FileAction::Music => "Audio or video reference track",
                        FileAction::Import => "GDTF, QXF, grandMA2 XML, FreeStyler (.fxt/.pff), OFL JSON, MVR or patch CSV",
                        FileAction::Mesh => "Wavefront OBJ with polygon faces",
                        FileAction::Image => "PNG or JPEG",
                        FileAction::Save => "Native Lumora show file",
                        FileAction::Patch => "Fixture patch spreadsheet",
                        FileAction::Report => "Stage & cue equipment summary",
                        FileAction::PatchReport => "Console technician patch report with overlaps, modes & safety flags",
                        FileAction::PdfPlot => crate::i18n::tr(self.lang, "A3 landscape · stage plan, patch and warnings"),
                        FileAction::ExportExr => crate::i18n::tr(self.lang, "Current camera · linear RGB · uncompressed HALF"),
                        FileAction::ExportHdr => crate::i18n::tr(self.lang, "Current camera · linear RGBE · Radiance HDR"),
                        FileAction::ExportGdtf => "GDTF 1.2 fixture profile archive (Manufacturer@Model.gdtf)",
                        FileAction::ExportMvr => "MVR 1.6 scene archive with embedded GDTF & 3D geometry",
                        FileAction::ReimportMvrDiff => "Add/update MVR fixtures by UUID without deleting local cues or groups",
                        FileAction::Movie => "1920×1080 ProRes 422 · timed cues · current camera",
                        FileAction::View => "1600×900 3D stage snapshot",
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        badge(ui, INFO, a.format_badge());
                    });
                });
                if a==FileAction::Movie{
                    ui.horizontal(|ui|{
                        let [duration,fps,samples]=&mut self.movie_settings;
                        ui.add(DragValue::new(duration).range(1..=14400).suffix(" s"));
                        ui.selectable_value(fps,25,"25 FPS");
                        ui.selectable_value(fps,50,"50 FPS");
                        ui.add(DragValue::new(samples).range(1..=32).suffix(" samples"));
                    });
                    ui.label("Silent video from time zero. Choose a new file.");
                }
                if a == FileAction::Save && self.source_path.is_some() {
                    ui.colored_label(INFO, "Original legacy file stays untouched — saving as unified .lumora format.");
                }
                let mut enter_submit = false;
                ui.horizontal(|ui| {
                    let edit = ui.add(TextEdit::singleline(&mut self.filename).desired_width(316.).hint_text("File path"));
                    if edit.changed() { self.overwrite = false; }
                    if edit.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) && !self.filename.trim().is_empty() {
                        enter_submit = true;
                    }
                    #[cfg(target_os = "macos")]
                    if ui.button("Browse…").clicked() {
                        match browse(a, &self.filename, self.lang) { Ok(Some(path)) => { self.filename = path; self.overwrite = false; } Ok(None) => {} Err(e) => self.notify(e, true) }
                    }
                });
                if self.overwrite { ui.colored_label(ALERT, "A file already exists at this destination."); }
                ui.horizontal(|ui| {
                    let label = if self.overwrite { "Replace file" } else if a.writing() { "Save" } else { "Open" };
                    if enter_submit || ui.add_enabled(!self.filename.trim().is_empty(), accent_button(label)).clicked() {
                        let path = a.normalize_write_path(PathBuf::from(self.filename.trim()));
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
            let mut open = true;
            Window::new("Controls & Keyboard Shortcuts")
                .open(&mut open)
                .default_width(660.)
                .max_height((ctx.screen_rect().height() - 60.).clamp(400., 680.))
                .show(ctx, |ui| {
                    let row = |ui: &mut Ui, key: &str, desc: &str| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(vec2(138., 22.), Layout::left_to_right(Align::Center), |ui| {
                                crate::ui_kit::keycap(ui, key);
                            });
                            small(ui, desc);
                        });
                    };
                    ScrollArea::vertical().id_salt("help_shortcuts_scroll").show(ui, |ui| {
                        crate::ui_kit::section(ui, "GLOBAL & NAVIGATION", |ui| {
                            for (k, v) in [
                                ("⌘K", "Open Quick Command Palette (jump, presets, actions)"),
                                ("⌘1 / ⌘2 / ⌘3 / ⌘,", "Switch to Build / Program / Show / Setup"),
                                ("⌘[ / ⌘]", "Cycle sub-screens inside current mode"),
                                ("⌘\\", "Toggle Inspector / Programmer sidebar"),
                                ("⇧⌘F", "Toggle Full View (Expand 3D stage)"),
                                ("⌘Z / ⇧⌘Z", "Undo / Redo"),
                                ("⌘S / ⌘O / ⌘N", "Save / Open / New show"),
                                ("?  or  ⌘/", "Toggle this shortcuts guide"),
                            ] { row(ui, k, v); }
                        });
                        ui.add_space(5.);
                        crate::ui_kit::section(ui, "3D STAGE & CAMERA", |ui| {
                            for (k, v) in [
                                ("Drag / Scroll", "Orbit & zoom camera"),
                                ("Shift-drag / Right-drag", "Pan camera"),
                                ("⌥1 .. ⌥5", "Smooth camera: Front, 3/4, Top, Side, Back"),
                                ("⇧F", "Smooth focus camera on selected fixtures/object"),
                                ("⌥W / ⌥G / ⌥B / ⌥N / ⌥H", "Toggle Work Light / Grid / Beams / Labels / Cutaway"),
                                ("⌥L", "Cycle 3D / Split / 2D Layout View (grandMA style)"),
                                ("Q / W / E / R / B", "Stage tools: Orbit / Move / Rotate / Aim / Box Select"),
                                ("X / Y / Z", "Lock / unlock Move or Rotate axis (Build → Stage)"),
                                ("Arrows / ⌥Arrows", "Nudge selection X/Z (or Y height with ⌥↑/↓); ⇧ = 5×"),
                                ("[ / ]", "Decrease / increase stage grid snap"),
                                ("⌘D / Backspace", "Duplicate / Delete selected fixtures or scenery"),
                            ] { row(ui, k, v); }
                        });
                        ui.add_space(5.);
                        crate::ui_kit::section(ui, "2D LAYOUT VIEW (⌥L)", |ui| {
                            for (k, v) in [
                                ("Marquee drag", "Directional L→R, R→L, or vertical box-select sets ordered 1 → 2 → 3"),
                                ("Shift / Alt-drag", "Add to or remove from 2D selection while preserving order"),
                                ("Rev / Sym / Order", "Reverse order, center-out symmetry, or toggle 1→2→3 flow path"),
                                ("Arrange mode", "Drag fixtures into custom 2D layouts (Align H/V, Dist H, Arc) without moving 3D"),
                                ("Right-drag / Scroll", "Pan & zoom 2D canvas · Double-click empty canvas to Fit"),
                            ] { row(ui, k, v); }
                        });
                        ui.add_space(5.);
                        crate::ui_kit::section(ui, "PROGRAMMER & LIGHTING", |ui| {
                            for (k, v) in [
                                ("/", "Focus console command line (outside Show)"),
                                ("⌘A / ⇧⌘A", "Select all fixtures / Clear selection"),
                                ("⌥O / ⌥E", "Select Odd / Even fixtures"),
                                ("⇧← / ⇧→", "Step to previous / next fixture"),
                                ("⌘L / ⇧⌘H", "Locate (white @ 0°) / Home selected fixtures"),
                                ("⌥F / ⌥0 / ⌥− / ⌥+", "Dimmer Full / 0% / −10% / +10% (⇧↑/↓ also ±10%)"),
                                ("⌥← / ⌥→ / ⌥↑ / ⌥↓", "Nudge Pan / Tilt ±5° (±15° with ⇧) in Program"),
                                ("⌘C / ⌥C / ⌘⌫", "Clear selected / all programmer values"),
                                ("⌘B / ⇧⌘B", "Toggle Blind programmer / Apply Blind to live DMX"),
                                ("⌘R / ⌘U", "Record look as scene / Update active scene"),
                            ] { row(ui, k, v); }
                        });
                        ui.add_space(5.);
                        crate::ui_kit::section(ui, "CUES & LIVE SHOW", |ui| {
                            for (k, v) in [
                                ("Space", "Toggle Blackout"),
                                ("Escape", "Exit Full View / Clear axis lock / Release playback"),
                                ("⌘→ / ⌘←  (PgDn/PgUp)", "GO next cue / Back previous cue"),
                                ("⌥Space", "Play / Pause cue list or timecode clock"),
                                ("⌥T", "Tap BPM tempo"),
                                ("⌥[ / ⌥]", "Previous / Next scene bank page"),
                                ("⌘↑ / ⌘↓", "Grand Master +10% / −10%"),
                                ("1–9, 0, Q–M", "Trigger or Flash scenes on current bank"),
                                ("Hold Tab / Hold Shift", "Freeze look / Momentary Strobe (Show mode)"),
                            ] { row(ui, k, v); }
                        });
                        ui.add_space(5.);
                        crate::ui_kit::section(ui, "CONSOLE COMMAND LINE (PRESS /)", |ui| {
                            for (k, v) in [
                                ("fix 1..12 at 80", "Select fixtures & set dimmer (or color name)"),
                                ("pos cross / fanout", "Apply geometric position preset"),
                                ("align x|y|z / dist x|z", "Align or distribute selected fixtures"),
                                ("cam front|3/4|top|side|back|focus", "Switch 3D camera view"),
                                ("wl 65 / bpm 128 / master 80", "Set Work Light / Tempo / Grand Master"),
                                ("rec [name] / upd / addcue", "Record scene / Update scene / Record & add cue"),
                                ("blind on|off|apply / pyro lock", "Isolate programmer / Lock Pyro Safe"),
                            ] { row(ui, k, v); }
                        });
                    });
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        if crate::ui_kit::button(ui, "Open Quick Actions (⌘K)", crate::ui_kit::Prominence::Tonal).clicked() {
                            self.help = false;
                            self.palette_open = true;
                            self.palette_focus = true;
                            self.palette_query.clear();
                            self.palette_sel = 0;
                        }
                    });
                });
            self.help &= open;
        }
        self.rdm_confirm_modal(ctx);
    }

    fn command_palette(&mut self, ctx: &Context) {
        if !self.palette_open { return; }
        #[derive(Clone)]
        enum PaletteAction {
            Screen(Screen),
            NodesRdm,
            LiveTest,
            Cam(usize),
            Focus,
            Tool(usize),
            ViewMode(usize),
            WorkLight,
            ToggleGrid,
            ToggleBeams,
            ToggleLabels,
            ToggleCutaway,
            ToggleMotorPhysics,
            ToggleLayoutArrange,
            Patch,
            Scenery,
            LedLayouts,
            Venue,
            Duplicate,
            Align(u8),
            Distribute(u8),
            MirrorX,
            Locate,
            Home,
            Dim(f32),
            ClearProg,
            SelAll,
            SelOdd(bool),
            InvertSel,
            ReverseSelOrder,
            CenterOutSelOrder,
            Blind,
            ApplyBlind,
            PosPreset(crate::position_presets::PositionPreset),
            Go(bool),
            PlayCues,
            Tap,
            Record,
            RecordAddCue,
            Blackout,
            Release,
            PyroLock,
            File(FileAction),
            Scene(u32),
            Group(Vec<u32>, String),
            Preset(u32),
        }
        struct Entry {
            cat: &'static str,
            title: String,
            key: &'static str,
            action: PaletteAction,
        }
        let editing = self.editing_allowed();
        let mut entries = vec![
            Entry { cat: "Mode", title: "Build: 3D Stage".into(), key: "⌘1", action: PaletteAction::Screen(Screen::Stage) },
            Entry { cat: "Mode", title: "Build: Fixture Patch".into(), key: "", action: PaletteAction::Screen(Screen::Patch) },
            Entry { cat: "Mode", title: "Program: Looks & Programmer".into(), key: "⌘2", action: PaletteAction::Screen(Screen::Looks) },
            Entry { cat: "Mode", title: "Program: Cue List & Timecode".into(), key: "", action: PaletteAction::Screen(Screen::Cues) },
            Entry { cat: "Mode", title: "Program: Pixel Mapper".into(), key: "", action: PaletteAction::Screen(Screen::Pixels) },
            Entry { cat: "Mode", title: "Show: Perform Live".into(), key: "⌘3", action: PaletteAction::Screen(Screen::Perform) },
            Entry { cat: "Mode", title: "Setup: DMX Outputs".into(), key: "⌘,", action: PaletteAction::Screen(Screen::Output) },
            Entry { cat: "Mode", title: "Setup: Art-Net Nodes & RDM".into(), key: "", action: PaletteAction::NodesRdm },
            Entry { cat: "Mode", title: "Setup: Live Fixture Test".into(), key: "", action: PaletteAction::LiveTest },
            Entry { cat: "Mode", title: "Setup: MIDI Mapping".into(), key: "", action: PaletteAction::Screen(Screen::Midi) },
            Entry { cat: "Mode", title: "Setup: Phone LAN Remote".into(), key: "", action: PaletteAction::Screen(Screen::Remote) },
            Entry { cat: "Camera", title: "Camera: Front View".into(), key: "⌥1", action: PaletteAction::Cam(1) },
            Entry { cat: "Camera", title: "Camera: 3/4 Perspective".into(), key: "⌥2", action: PaletteAction::Cam(0) },
            Entry { cat: "Camera", title: "Camera: Top Plan View".into(), key: "⌥3", action: PaletteAction::Cam(2) },
            Entry { cat: "Camera", title: "Camera: Side Elevation".into(), key: "⌥4", action: PaletteAction::Cam(3) },
            Entry { cat: "Camera", title: "Camera: Back / Upstage View".into(), key: "⌥5", action: PaletteAction::Cam(4) },
            Entry { cat: "Camera", title: "Camera: Focus Selection".into(), key: "⇧F", action: PaletteAction::Focus },
            Entry { cat: "View", title: "3D Stage View".into(), key: "⌥L", action: PaletteAction::ViewMode(0) },
            Entry { cat: "View", title: "Split 3D + 2D Layout (Capture + MA)".into(), key: "⌥L", action: PaletteAction::ViewMode(1) },
            Entry { cat: "View", title: "2D Layout View (grandMA style)".into(), key: "⌥L", action: PaletteAction::ViewMode(2) },
            Entry { cat: "View", title: "Toggle Work Light (Stage Illumination)".into(), key: "⌥W", action: PaletteAction::WorkLight },
            Entry { cat: "View", title: "Toggle Ground Grid".into(), key: "⌥G", action: PaletteAction::ToggleGrid },
            Entry { cat: "View", title: "Toggle Light Beams".into(), key: "⌥B", action: PaletteAction::ToggleBeams },
            Entry { cat: "View", title: "Toggle Fixture Labels".into(), key: "⌥N", action: PaletteAction::ToggleLabels },
            Entry { cat: "View", title: "Toggle Cutaway (Hide Walls & Roof)".into(), key: "⌥H", action: PaletteAction::ToggleCutaway },
            Entry { cat: "View", title: "Toggle Smooth Motor Physics".into(), key: "", action: PaletteAction::ToggleMotorPhysics },
            Entry { cat: "Show", title: "GO Next Cue".into(), key: "⌘→", action: PaletteAction::Go(false) },
            Entry { cat: "Show", title: "Back Previous Cue".into(), key: "⌘←", action: PaletteAction::Go(true) },
            Entry { cat: "Show", title: "Play / Pause Cues & Timecode".into(), key: "⌥Space", action: PaletteAction::PlayCues },
            Entry { cat: "Show", title: "Tap BPM Tempo".into(), key: "⌥T", action: PaletteAction::Tap },
            Entry { cat: "Show", title: "Toggle Blackout".into(), key: "Space", action: PaletteAction::Blackout },
            Entry { cat: "Show", title: "Release All Playback".into(), key: "Esc", action: PaletteAction::Release },
            Entry { cat: "Safety", title: "Engage Pyro Safe Lock".into(), key: "", action: PaletteAction::PyroLock },
        ];
        if editing {
            entries.extend([
                Entry { cat: "Stage", title: "Tool: Orbit Camera".into(), key: "Q", action: PaletteAction::Tool(0) },
                Entry { cat: "Stage", title: "Tool: Move Selection".into(), key: "W", action: PaletteAction::Tool(1) },
                Entry { cat: "Stage", title: "Tool: Rotate Selection".into(), key: "E", action: PaletteAction::Tool(3) },
                Entry { cat: "Stage", title: "Tool: Click / Drag to Aim".into(), key: "R", action: PaletteAction::Tool(2) },
                Entry { cat: "Stage", title: "Tool: Box Select Fixtures".into(), key: "B", action: PaletteAction::Tool(4) },
                Entry { cat: "Build", title: "Patch Fixtures…".into(), key: "", action: PaletteAction::Patch },
                Entry { cat: "Build", title: "Console Patch Report…".into(), key: "", action: PaletteAction::File(FileAction::PatchReport) },
                Entry { cat: "Build", title: crate::i18n::tr(self.lang, FileAction::PdfPlot.title()).into(), key: "", action: PaletteAction::File(FileAction::PdfPlot) },
                Entry { cat: "View", title: crate::i18n::tr(self.lang, FileAction::ExportExr.title()).into(), key: "", action: PaletteAction::File(FileAction::ExportExr) },
                Entry { cat: "View", title: crate::i18n::tr(self.lang, FileAction::ExportHdr.title()).into(), key: "", action: PaletteAction::File(FileAction::ExportHdr) },
                Entry { cat: "Build", title: "Export GDTF…".into(), key: "", action: PaletteAction::File(FileAction::ExportGdtf) },
                Entry { cat: "Build", title: "Export MVR…".into(), key: "", action: PaletteAction::File(FileAction::ExportMvr) },
                Entry { cat: "Build", title: "Re-import MVR (Diff)…".into(), key: "", action: PaletteAction::File(FileAction::ReimportMvrDiff) },
                Entry { cat: "Build", title: "Add Scenery Object…".into(), key: "", action: PaletteAction::Scenery },
                Entry { cat: "Build", title: "LED Stage Layouts…".into(), key: "", action: PaletteAction::LedLayouts },
                Entry { cat: "Build", title: "Build Venue Walls & Roof…".into(), key: "", action: PaletteAction::Venue },
                Entry { cat: "Build", title: "Duplicate Selection".into(), key: "⌘D", action: PaletteAction::Duplicate },
                Entry { cat: "Build", title: "Align Selected Fixtures on X".into(), key: "", action: PaletteAction::Align(0) },
                Entry { cat: "Build", title: "Align Selected Fixtures on Y (Height)".into(), key: "", action: PaletteAction::Align(1) },
                Entry { cat: "Build", title: "Align Selected Fixtures on Z".into(), key: "", action: PaletteAction::Align(2) },
                Entry { cat: "Build", title: "Distribute Selected Evenly on X".into(), key: "", action: PaletteAction::Distribute(0) },
                Entry { cat: "Build", title: "Distribute Selected Evenly on Z".into(), key: "", action: PaletteAction::Distribute(2) },
                Entry { cat: "Build", title: "Mirror Selection Across Center (X=0)".into(), key: "", action: PaletteAction::MirrorX },
                Entry { cat: "Program", title: "Locate Selected Fixtures (White @ 0°)".into(), key: "⌘L", action: PaletteAction::Locate },
                Entry { cat: "Program", title: "Home Selected Fixtures".into(), key: "⇧⌘H", action: PaletteAction::Home },
                Entry { cat: "Program", title: "Dimmer Full (100%)".into(), key: "⌥F", action: PaletteAction::Dim(1.0) },
                Entry { cat: "Program", title: "Dimmer 50%".into(), key: "", action: PaletteAction::Dim(0.5) },
                Entry { cat: "Program", title: "Dimmer Out (0%)".into(), key: "⌥0", action: PaletteAction::Dim(0.0) },
                Entry { cat: "Program", title: "Clear Programmer".into(), key: "⌘⌫", action: PaletteAction::ClearProg },
                Entry { cat: "Program", title: "Select All Fixtures".into(), key: "⌘A", action: PaletteAction::SelAll },
                Entry { cat: "Program", title: "Select Odd Fixtures".into(), key: "⌥O", action: PaletteAction::SelOdd(false) },
                Entry { cat: "Program", title: "Select Even Fixtures".into(), key: "⌥E", action: PaletteAction::SelOdd(true) },
                Entry { cat: "Program", title: "Invert Fixture Selection".into(), key: "", action: PaletteAction::InvertSel },
                Entry { cat: "Program", title: "Reverse Selection Order".into(), key: "", action: PaletteAction::ReverseSelOrder },
                Entry { cat: "Program", title: "Center-Out Selection Order".into(), key: "", action: PaletteAction::CenterOutSelOrder },
                Entry { cat: "Layout", title: "Toggle 2D Layout Arrange Mode".into(), key: "", action: PaletteAction::ToggleLayoutArrange },
                Entry { cat: "Program", title: "Toggle Blind Mode".into(), key: "⌘B", action: PaletteAction::Blind },
                Entry { cat: "Program", title: "Apply Blind Programmer to Live DMX".into(), key: "⇧⌘B", action: PaletteAction::ApplyBlind },
                Entry { cat: "Program", title: "Record Look as New Scene".into(), key: "⌘R", action: PaletteAction::Record },
                Entry { cat: "Program", title: "Record Look & Add to Cue List".into(), key: "", action: PaletteAction::RecordAddCue },
            ]);
            for pr in crate::position_presets::PositionPreset::ALL {
                entries.push(Entry { cat: "Position", title: format!("Position Preset: {}", pr.label()), key: "", action: PaletteAction::PosPreset(pr) });
            }
            for pr in &self.show.presets {
                entries.push(Entry { cat: "Preset", title: format!("Apply Preset: {}", pr.name), key: "", action: PaletteAction::Preset(pr.id) });
            }
        }
        for g in &self.show.groups {
            entries.push(Entry { cat: "Group", title: format!("Select Group: {} ({})", g.name, g.fixtures.len()), key: "", action: PaletteAction::Group(g.fixtures.clone(), g.name.clone()) });
        }
        for s in &self.show.scenes {
            entries.push(Entry { cat: "Scene", title: format!("Toggle Scene: {}", s.name), key: "", action: PaletteAction::Scene(s.id) });
        }

        let words: Vec<String> = self.palette_query.split_whitespace().map(|w| w.to_ascii_lowercase()).collect();
        let filtered: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| {
            if words.is_empty() { return true; }
            let hay = format!("{} {}", e.cat, e.title).to_ascii_lowercase();
            words.iter().all(|w| hay.contains(w))
        }).map(|(i, _)| i).take(40).collect();

        if !filtered.is_empty() {
            self.palette_sel = self.palette_sel.min(filtered.len() - 1);
        } else {
            self.palette_sel = 0;
        }

        let mut picked: Option<PaletteAction> = None;
        let mut run_raw = false;
        let (arrow_down, arrow_up, enter_pressed) = ctx.input(|i| (
            i.events.iter().any(|e| matches!(e, Event::Key { key: Key::ArrowDown, pressed: true, .. })),
            i.events.iter().any(|e| matches!(e, Event::Key { key: Key::ArrowUp, pressed: true, .. })),
            i.events.iter().any(|e| matches!(e, Event::Key { key: Key::Enter, pressed: true, .. })),
        ));
        if arrow_down && !filtered.is_empty() {
            self.palette_sel = (self.palette_sel + 1) % filtered.len();
        }
        if arrow_up && !filtered.is_empty() {
            self.palette_sel = (self.palette_sel + filtered.len() - 1) % filtered.len();
        }
        if enter_pressed {
            if let Some(&idx) = filtered.get(self.palette_sel) {
                picked = Some(entries[idx].action.clone());
            } else if !self.palette_query.trim().is_empty() && editing {
                run_raw = true;
            }
        }

        let cat_color = |cat: &str| -> Color32 {
            match cat {
                "Mode" | "Stage" | "Build" => ACCENT,
                "Camera" | "View" | "Layout" => INFO,
                "Program" | "Position" | "Preset" => ACCENT_HI,
                "Show" | "Scene" | "Group" => OK,
                "Safety" => ALERT,
                _ => MUTED,
            }
        };

        let mut open = true;
        let win_resp = Window::new("Quick Command Palette")
            .order(Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, vec2(0., 64.))
            .default_width(520.)
            .max_width(520.)
            .open(&mut open)
            .frame(
                Frame::NONE
                    .corner_radius(CornerRadius::same(crate::ui_kit::HIG_SHEET_RADIUS as u8))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                // Studio Command Bar Search Header: ⌘K keycap + recessed SUNK query input + Esc key
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (k_rect, _) = ui.allocate_exact_size(vec2(34., 24.), Sense::hover());
                    let kp = ui.painter();
                    let k_cr = CornerRadius::same(5);
                    kp.rect_filled(k_rect, k_cr, SUNK);
                    kp.rect_stroke(k_rect, k_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
                    kp.text(k_rect.center(), Align2::CENTER_CENTER, "⌘K", FontId::monospace(11.5), ACCENT_HI);

                    let res = ui.add(
                        TextEdit::singleline(&mut self.palette_query)
                            .desired_width((ui.available_width() - 48.).max(160.))
                            .font(FontId::proportional(15.))
                            .hint_text("Type a command, preset, scene, group, or camera view…"),
                    );
                    if self.palette_focus {
                        res.request_focus();
                        self.palette_focus = false;
                    }
                    let esc_btn = ui.add(
                        Button::new(RichText::new("Esc").monospace().size(10.5).color(MUTED))
                            .fill(SUNK)
                            .stroke(Stroke::new(1_f32, EDGE))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(vec2(38., 22.)),
                    );
                    if esc_btn.clicked() {
                        self.palette_open = false;
                    }
                });
                ui.add_space(6.);
                crate::ui_kit::divider(ui);
                ScrollArea::vertical().id_salt("palette_results").max_height(324.).show(ui, |ui| {
                    if filtered.is_empty() {
                        small(ui, if editing { "No matching action — press Enter to run as console command." } else { "No matching action." });
                    }
                    for (pos, &idx) in filtered.iter().enumerate() {
                        let e = &entries[idx];
                        let sel = pos == self.palette_sel;
                        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                        let hot = res.hovered() || res.has_focus();
                        let p = ui.painter();
                        let row_cr = CornerRadius::same(5);
                        if sel {
                            p.rect_filled(r, row_cr, ACCENT_TINT);
                            p.rect_stroke(r, row_cr, Stroke::new(1_f32, ACCENT_EDGE), StrokeKind::Inside);
                        } else if hot {
                            p.rect_filled(r, row_cr, HOVER);
                        }

                        // Color-coded category tag
                        let ccol = cat_color(e.cat);
                        let cat_r = Rect::from_min_size(pos2(r.left() + 6., r.center().y - 9.5), vec2(62., 19.));
                        let cat_cr = CornerRadius::same(4);
                        p.rect_filled(cat_r, cat_cr, ccol.gamma_multiply_u8(if sel { 38 } else { 24 }));
                        p.rect_stroke(cat_r, cat_cr, Stroke::new(1.0_f32, ccol.gamma_multiply_u8(if sel { 150 } else { 95 })), StrokeKind::Inside);
                        p.text(cat_r.center(), Align2::CENTER_CENTER, e.cat, FontId::monospace(9.5), ccol);

                        // Command title
                        p.text(
                            pos2(r.left() + 76., r.center().y),
                            Align2::LEFT_CENTER,
                            &e.title,
                            FontId::proportional(13.),
                            if sel || hot { INK } else { MUTED },
                        );

                        // Recessed hardware keycap badge
                        if !e.key.is_empty() {
                            let kfont = FontId::monospace(10.0);
                            let ktw = ui.fonts(|f| f.layout_no_wrap(e.key.to_owned(), kfont.clone(), INK).size().x);
                            let kw = (ktw + 12.0).max(22.0);
                            let kr = Rect::from_min_size(pos2(r.right() - kw - 6., r.center().y - 9.5), vec2(kw, 19.0));
                            let kcr = CornerRadius::same(4);
                            p.rect_filled(kr, kcr, SUNK);
                            p.rect_stroke(kr, kcr, Stroke::new(1_f32, if sel { ACCENT_EDGE } else { EDGE_HI }), StrokeKind::Inside);
                            p.line_segment(
                                [pos2(kr.left() + 3.0, kr.bottom() - 1.5), pos2(kr.right() - 3.0, kr.bottom() - 1.5)],
                                Stroke::new(1_f32, EDGE),
                            );
                            p.text(kr.center() - vec2(0.0, 0.5), Align2::CENTER_CENTER, e.key, kfont, if sel { ACCENT_HI } else { INK });
                        }
                        if res.clicked() { picked = Some(e.action.clone()); }
                    }
                });
            });

        // Full-screen soft dark scrim behind the palette + Anodized Studio Command Bar backdrop (0-frame lag).
        let palette_rect = win_resp.as_ref().map(|r| r.response.rect);
        let screen = ctx.screen_rect();
        Area::new(Id::new("palette_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, scrim_res) = ui.allocate_exact_size(screen.size(), Sense::click());
                let p = ui.painter();
                p.rect_filled(rect, 0.0, Color32::from_black_alpha(120));
                if let Some(sheet) = palette_rect {
                    let sr = CornerRadius::same(crate::ui_kit::HIG_SHEET_RADIUS as u8);
                    p.rect_filled(sheet.expand(4.0).translate(vec2(0., 8.)), sr, Color32::from_black_alpha(90));
                    p.rect_filled(sheet.translate(vec2(0., 3.)), sr, Color32::from_black_alpha(110));
                    p.rect_filled(sheet, sr, PANEL);
                    p.rect_stroke(sheet, sr, Stroke::new(1.0_f32, EDGE_HI), StrokeKind::Inside);
                }
                if scrim_res.clicked()
                    && palette_rect.is_none_or(|sheet| {
                        scrim_res.interact_pointer_pos().is_none_or(|pt| !sheet.contains(pt))
                    })
                {
                    self.palette_open = false;
                }
            });

        self.palette_open &= open;

        if run_raw {
            let raw = self.palette_query.clone();
            self.palette_open = false;
            match self.run_command_line(&raw) {
                Ok(m) => self.notify(m, false),
                Err(e) => self.notify(e, true),
            }
        } else if let Some(act) = picked {
            self.palette_open = false;
            match act {
                PaletteAction::Screen(s) => self.go_to(s),
                PaletteAction::NodesRdm => { self.go_to(Screen::Output); self.set_output_subtab(1); }
                PaletteAction::LiveTest => self.open_live_fixture_test(self.sel.first().copied()),
                PaletteAction::Cam(p) => { if !self.screen.has_stage() { self.go_to(Screen::Stage); } self.set_camera_view(p); }
                PaletteAction::Focus => { if !self.screen.has_stage() { self.go_to(Screen::Stage); } self.focus_selected_smooth(); }
                PaletteAction::Tool(t) => { self.go_to(Screen::Stage); self.tool = t; self.axis_lock = None; }
                PaletteAction::ViewMode(m) => { if !self.screen.has_stage() { self.go_to(Screen::Stage); } self.stage_view_mode = m; }
                PaletteAction::WorkLight => { self.work_light = if self.work_light > 0.3 { 0.0 } else { 0.65 }; self.force_redraw = true; }
                PaletteAction::ToggleGrid => { self.grid = !self.grid; self.force_redraw = true; }
                PaletteAction::ToggleBeams => { self.beams = !self.beams; self.force_redraw = true; }
                PaletteAction::ToggleLabels => { self.labels = !self.labels; }
                PaletteAction::ToggleCutaway => { self.cutaway = !self.cutaway; self.force_redraw = true; }
                PaletteAction::ToggleMotorPhysics => {
                    self.motor_physics = !self.motor_physics;
                    self.notify(if self.motor_physics { "Motor settling enabled." } else { "Motor settling disabled." }, false);
                }
                PaletteAction::ToggleLayoutArrange => {
                    if !self.screen.has_stage() { self.go_to(Screen::Stage); }
                    if self.stage_view_mode == 0 { self.stage_view_mode = 1; }
                    self.layout_arrange = !self.layout_arrange;
                    self.notify(if self.layout_arrange { "2D Layout: Arrange mode." } else { "2D Layout: Select mode." }, false);
                }
                PaletteAction::Patch => self.patch_dialog(),
                PaletteAction::Scenery => self.show_objects = true,
                PaletteAction::LedLayouts => self.led_layout_open = true,
                PaletteAction::Venue => self.hall_open = true,
                PaletteAction::Duplicate => self.duplicate_selection(),
                PaletteAction::Align(a) => self.align_selected(a),
                PaletteAction::Distribute(a) => self.distribute_selected(a),
                PaletteAction::MirrorX => self.mirror_selected_x(),
                PaletteAction::Locate => self.locate_selected(),
                PaletteAction::Home => self.home_selected(),
                PaletteAction::Dim(d) => self.edit_lamps(|l| l.dim = d),
                PaletteAction::ClearProg => self.clear_programmer(),
                PaletteAction::SelAll => { let ids: Vec<u32> = self.show.fixtures.iter().map(|f| f.id).collect(); self.set_selection_ordered(ids); }
                PaletteAction::SelOdd(ev) => self.select_odd_even(ev),
                PaletteAction::InvertSel => self.invert_selection(),
                PaletteAction::ReverseSelOrder => self.reverse_selection_order(),
                PaletteAction::CenterOutSelOrder => self.center_out_selection_order(),
                PaletteAction::Blind => self.set_blind(!self.blind),
                PaletteAction::ApplyBlind => self.apply_blind(),
                PaletteAction::PosPreset(pr) => { self.apply_position_preset(pr, 1.0); }
                PaletteAction::Go(b) => self.go(b),
                PaletteAction::PlayCues => self.toggle_cue_playback(),
                PaletteAction::Tap => self.tap(),
                PaletteAction::Record => self.record(),
                PaletteAction::RecordAddCue => self.record_and_add_cue(),
                PaletteAction::Blackout => { self.black = !self.black; self.force_redraw = true; }
                PaletteAction::Release => { self.release(); self.force_redraw = true; }
                PaletteAction::PyroLock => self.set_pyro_locked(true),
                PaletteAction::File(a) => self.ask_file(a),
                PaletteAction::Scene(id) => self.switch_scene(id, false, None),
                PaletteAction::Group(ids, name) => { self.set_selection_ordered(ids); self.notify(format!("Selected group {name}."), false); }
                PaletteAction::Preset(id) => self.apply_preset(id),
            }
        }
    }
}
