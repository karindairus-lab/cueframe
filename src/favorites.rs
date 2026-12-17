//! Full-screen live Favorites performance overlay (`★ Favorites`).
//!
//! Provides a clean, touch-friendly performance deck with large color-coded Scene, Preset, and Cue
//! tiles, a live 2D Floorplan + Fixture Glow mini-map, and a bottom live master strip.

use crate::desk::Desk;
use crate::model::{FavoriteItem, FavoriteKind, PresetKind};
use crate::style::*;
use crate::ui_kit::{self, Prominence};
use eframe::egui::*;

/// Palette of subtle console accent colors used for group indicator strips when a group has no
/// explicit RGB color of its own.
const GROUP_STRIP_PALETTE: [Color32; 6] = [
    ACCENT,
    INFO,
    OK,
    WARN,
    Color32::from_rgb(235, 115, 145),
    Color32::from_rgb(130, 195, 255),
];

impl Desk {
    /// Full-screen `CentralPanel` wrapper for the Favorites performance overlay.
    /// Closing via `Exit (Esc)` or pressing `Escape` sets `*open = false`.
    pub fn favorites_overlay(&mut self, ctx: &Context, open: &mut bool) {
        if !*open {
            return;
        }
        let mut close = false;
        CentralPanel::default()
            .frame(panel(BG, 0))
            .show(ctx, |ui| {
                self.favorites_panel(ui, &mut close);
            });
        if close {
            *open = false;
        }
    }

    /// Renders the `★ Favorites` live performance interface inside `ui`.
    /// Sets `*close = true` when the operator clicks `Exit (Esc)` or presses `Escape`.
    pub fn favorites_panel(&mut self, ui: &mut Ui, close: &mut bool) {
        if ui.input(|i| i.key_pressed(Key::Escape)) && !ui.ctx().wants_keyboard_input() {
            *close = true;
        }

        // Top group color indicator strip across the full width.
        self.favorites_group_color_strip(ui);

        // Header bar (Anodized Studio Pro hardware bar).
        Frame::new()
            .fill(BG)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0_f32, EDGE))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("★ Favorites").size(19.0).strong().color(ACCENT_HI));
                            ui.add_space(6.0);
                            let count = self.show.favorites.len();
                            ui.label(
                                RichText::new(format!("{count} pinned"))
                                    .monospace()
                                    .size(11.5)
                                    .color(MUTED),
                            );
                            if !self.show.on_air.is_empty() {
                                ui.add_space(6.0);
                                badge(ui, OK, &format!("{} ON AIR", self.show.on_air.len()));
                            }
                            if self.black {
                                ui.add_space(6.0);
                                badge(ui, ALERT, "BLACKOUT");
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui_kit::button(ui, "Exit (Esc)", Prominence::Secondary).clicked() {
                                    *close = true;
                                }
                            });
                        });
                    });
            });

        // Bottom live master strip (anchored at the bottom of the panel).
        let bottom_h = 90.0_f32;
        let avail = ui.available_size();
        let body_h = (avail.y - bottom_h - 8.0).max(160.0);

        // Main body: responsive split between Favorite buttons grid (left) and 2D Floorplan mini-map (right).
        Frame::new()
            .fill(BG)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_min_height(body_h);
                let total_w = ui.available_width().max(320.0);
                let show_side = total_w >= 640.0;
                let side_w = if show_side { (total_w * 0.28).clamp(210.0, 320.0) } else { total_w };
                let main_w = if show_side { (total_w - side_w - 14.0).max(260.0) } else { total_w };

                if show_side {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(main_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                self.favorites_grid(ui, main_w, body_h);
                            },
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(side_w, body_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                self.favorites_floorplan_preview(ui, side_w, body_h);
                            },
                        );
                    });
                } else {
                    self.favorites_grid(ui, main_w, (body_h * 0.62).max(120.0));
                    ui.add_space(8.0);
                    self.favorites_floorplan_preview(ui, side_w, (body_h * 0.35).max(110.0));
                }
            });

        // Bottom live master strip.
        self.favorites_master_strip(ui);
    }

    /// Slim full-width group color indicator strip along the top border of the Favorites overlay.
    fn favorites_group_color_strip(&self, ui: &mut Ui) {
        let w = ui.available_width().max(64.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 4.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 0, SUNK);

        if self.show.groups.is_empty() {
            let accent_col = if self.black { ALERT } else { ACCENT };
            p.rect_filled(rect, 0, accent_col.gamma_multiply_u8(200));
            return;
        }

        let n = self.show.groups.len().max(1);
        let seg_w = rect.width() / n as f32;
        for (i, g) in self.show.groups.iter().enumerate() {
            // Derive live average RGB from group's fixtures if lit, else fall back to palette slot.
            let mut r_acc = 0.0_f32;
            let mut g_acc = 0.0_f32;
            let mut b_acc = 0.0_f32;
            let mut w_acc = 0.0_f32;
            for fid in &g.fixtures {
                if let Some(look) = self.live.get(fid) {
                    let dim = look.dim.clamp(0.0, 1.0);
                    if dim > 0.02 {
                        r_acc += look.rgb[0] as f32 * dim;
                        g_acc += look.rgb[1] as f32 * dim;
                        b_acc += look.rgb[2] as f32 * dim;
                        w_acc += dim;
                    }
                }
            }
            let col = if w_acc > 0.05 && !self.black {
                Color32::from_rgb(
                    (r_acc / w_acc).round().clamp(0.0, 255.0) as u8,
                    (g_acc / w_acc).round().clamp(0.0, 255.0) as u8,
                    (b_acc / w_acc).round().clamp(0.0, 255.0) as u8,
                )
            } else {
                GROUP_STRIP_PALETTE[i % GROUP_STRIP_PALETTE.len()].gamma_multiply_u8(150)
            };
            let seg = Rect::from_min_size(
                pos2(rect.left() + i as f32 * seg_w, rect.top()),
                vec2((seg_w - 1.0).max(1.0), rect.height()),
            );
            p.rect_filled(seg, 0, col);
        }
    }

    /// Left/main scrollable grid of large color-coded favorite buttons.
    fn favorites_grid(&mut self, ui: &mut Ui, width: f32, height: f32) {
        if self.show.favorites.is_empty() {
            Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1.0_f32, EDGE))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_min_size(vec2((width - 48.0).max(180.0), (height - 48.0).max(120.0)));
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        ui.label(RichText::new("★").size(32.0).color(ACCENT));
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Right-click any Scene, Preset, or Cue to pin it to ★ Favorites.")
                                .size(14.0)
                                .color(INK),
                        );
                        ui.add_space(4.0);
                        small(ui, "Pinned items appear here as large live performance pads.");
                        ui.add_space(14.0);
                        if ui_kit::button(ui, "Pin active scenes", Prominence::Primary).clicked() {
                            self.pin_active_scenes_to_favorites();
                        }
                    });
                });
            return;
        }

        enum FavAction {
            Trigger(FavoriteKind, u32),
            MoveLeft(usize),
            MoveRight(usize),
            Remove(usize),
        }

        let mut pending: Option<FavAction> = None;
        let total = self.show.favorites.len();
        let cols = ((width / 156.0).floor() as usize).clamp(2, 6);
        let spacing = 10.0_f32;
        let tile_w = ((width - spacing * (cols.saturating_sub(1) as f32) - 10.0) / cols as f32).max(116.0);
        let tile_h = 76.0_f32;

        ScrollArea::vertical()
            .id_salt("favorites_grid_scroll")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for row_start in (0..total).step_by(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(spacing, spacing);
                        for idx in row_start..(row_start + cols).min(total) {
                            let item = &self.show.favorites[idx];
                            let (title, kind_tag, swatch, active) = self.favorite_visuals(item);

                            let (rect, res) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                            let hot = res.hovered() || res.has_focus();
                            let cr = CornerRadius::same(7);
                            let p = ui.painter();

                            let fill = if active {
                                Color32::from_rgb(
                                    ((CARD.r() as u16 * 7 + swatch.r() as u16 * 3) / 10) as u8,
                                    ((CARD.g() as u16 * 7 + swatch.g() as u16 * 3) / 10) as u8,
                                    ((CARD.b() as u16 * 7 + swatch.b() as u16 * 3) / 10) as u8,
                                )
                            } else if hot {
                                HOVER
                            } else {
                                CARD
                            };
                            let stroke = if active {
                                Stroke::new(2.0_f32, swatch)
                            } else if hot {
                                Stroke::new(1.0_f32, EDGE_HI)
                            } else {
                                Stroke::new(1.0_f32, EDGE)
                            };
                            p.rect_filled(rect, cr, fill);
                            p.rect_stroke(rect, cr, stroke, StrokeKind::Inside);

                            // Vivid top LED color bar inside the executor tile.
                            let bar = Rect::from_min_size(rect.left_top() + vec2(6.0, 5.0), vec2(rect.width() - 12.0, 4.5));
                            if active {
                                p.rect_filled(bar.expand2(vec2(2.0, 2.5)), CornerRadius::same(3), swatch.gamma_multiply_u8(56));
                            }
                            p.rect_filled(bar, CornerRadius::same(2), if active { swatch } else { swatch.gamma_multiply_u8(215) });

                            // Crisp kind badge + ON AIR LED dot.
                            let kind_font = FontId::monospace(9.0);
                            let ktw = ui.fonts(|f| f.layout_no_wrap(kind_tag.to_owned(), kind_font.clone(), INK).size().x);
                            let badge_r = Rect::from_min_size(rect.left_top() + vec2(9.0, 15.0), vec2(ktw + 10.0, 15.0));
                            p.rect_filled(
                                badge_r,
                                CornerRadius::same(4),
                                if active { swatch.gamma_multiply_u8(42) } else { SUNK },
                            );
                            p.rect_stroke(
                                badge_r,
                                CornerRadius::same(4),
                                Stroke::new(1.0_f32, if active { swatch.gamma_multiply_u8(150) } else { EDGE }),
                                StrokeKind::Inside,
                            );
                            p.text(
                                badge_r.center(),
                                Align2::CENTER_CENTER,
                                kind_tag,
                                kind_font,
                                if active { INK } else { MUTED },
                            );
                            if active {
                                let dot_c = rect.right_top() + vec2(-13.0, 22.0);
                                p.circle_filled(dot_c, 7.0, OK.gamma_multiply_u8(55));
                                p.circle_filled(dot_c, 3.8, OK);
                                p.circle_filled(dot_c, 1.5, Color32::WHITE);
                            }

                            // Tile label (clipped cleanly to tile width).
                            let label_clip = p.with_clip_rect(rect.shrink2(vec2(8.0, 6.0)));
                            label_clip.text(
                                pos2(rect.left() + 10.0, rect.bottom() - 13.0),
                                Align2::LEFT_BOTTOM,
                                title,
                                FontId::proportional(14.0),
                                INK,
                            );

                            if res.clicked() {
                                let id=if item.kind==FavoriteKind::Cue {
                                    item.cue_index(&self.show.cues).map_or(u32::MAX,|i|i as u32)
                                }else{item.id};
                                pending = Some(FavAction::Trigger(item.kind, id));
                            }
                            res.context_menu(|ui| {
                                if ui.add_enabled(idx > 0, Button::new("Move Left")).clicked() {
                                    pending = Some(FavAction::MoveLeft(idx));
                                    ui.close_menu();
                                }
                                if ui.add_enabled(idx + 1 < total, Button::new("Move Right")).clicked() {
                                    pending = Some(FavAction::MoveRight(idx));
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("Remove from Favorites").clicked() {
                                    pending = Some(FavAction::Remove(idx));
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                    ui.add_space(spacing);
                }
            });

        if let Some(act) = pending {
            match act {
                FavAction::Trigger(FavoriteKind::Scene, id) => {
                    self.switch_scene(id, false, None);
                }
                FavAction::Trigger(FavoriteKind::Preset, id) => {
                    self.apply_preset(id);
                }
                FavAction::Trigger(FavoriteKind::Cue, id) => {
                    if id==u32::MAX {self.notify("This cue is not in the current song.",true);}
                    else {self.fire_cue(id as usize);}
                }
                FavAction::MoveLeft(idx) if idx > 0 => {
                    self.show.favorites.swap(idx - 1, idx);
                    self.dirty = true;
                }
                FavAction::MoveRight(idx) if idx + 1 < self.show.favorites.len() => {
                    self.show.favorites.swap(idx, idx + 1);
                    self.dirty = true;
                }
                FavAction::Remove(idx) if idx < self.show.favorites.len() => {
                    self.show.favorites.remove(idx);
                    self.dirty = true;
                }
                _ => {}
            }
        }
    }

    /// Resolves display title, kind badge, accent swatch, and active state for a `FavoriteItem`.
    fn favorite_visuals(&self, item: &FavoriteItem) -> (String, &'static str, Color32, bool) {
        match item.kind {
            FavoriteKind::Scene => {
                if let Some(sc) = self.show.scene(item.id) {
                    let label = if item.label.trim().is_empty() { sc.name.clone() } else { item.label.clone() };
                    let on = self.show.on_air.contains(&sc.id);
                    (label, "SCENE", color(sc.color), on)
                } else {
                    let label = if item.label.trim().is_empty() { format!("Scene #{}", item.id) } else { item.label.clone() };
                    (label, "SCENE", MUTED, false)
                }
            }
            FavoriteKind::Preset => {
                if let Some(pr) = self.show.presets.iter().find(|p| p.id == item.id) {
                    let label = if item.label.trim().is_empty() { pr.name.clone() } else { item.label.clone() };
                    let swatch = match pr.kind {
                        PresetKind::Color => {
                            pr.universal
                                .or_else(|| pr.looks.values().next().copied())
                                .map(|p| color(p.rgb))
                                .unwrap_or(ACCENT)
                        }
                        PresetKind::Position => INFO,
                        PresetKind::Dimmer => ACCENT,
                        PresetKind::Beam => OK,
                        PresetKind::All => ACCENT_HI,
                    };
                    (label, "PRESET", swatch, false)
                } else {
                    let label = if item.label.trim().is_empty() { format!("Preset #{}", item.id) } else { item.label.clone() };
                    (label, "PRESET", INFO, false)
                }
            }
            FavoriteKind::Cue => {
                let Some(idx)=item.cue_index(&self.show.cues) else {return (item.label.clone(),"UNAVAILABLE",WARN,false)};
                let active = self.cue == Some(idx);
                if let Some(c) = self.show.cues.get(idx) {
                    let label = if item.label.trim().is_empty() { c.name.clone() } else { item.label.clone() };
                    let swatch = self
                        .show
                        .scene(c.scene)
                        .map(|s| color(s.color))
                        .unwrap_or(WARN);
                    (label, "CUE", swatch, active)
                } else {
                    let label = if item.label.trim().is_empty() { format!("Cue #{}", idx + 1) } else { item.label.clone() };
                    (label, "CUE", WARN, active)
                }
            }
        }
    }

    /// Pins currently ON AIR scenes (or the first 6 scenes if none are ON AIR) into `show.favorites`.
    fn pin_active_scenes_to_favorites(&mut self) {
        let mut ids: Vec<u32> = self.show.on_air.clone();
        if ids.is_empty() {
            ids = self.show.scenes.iter().take(6).map(|s| s.id).collect();
        }
        let mut added = 0usize;
        for id in ids {
            let already = self
                .show
                .favorites
                .iter()
                .any(|f| f.kind == FavoriteKind::Scene && f.id == id);
            if already {
                continue;
            }
            if let Some(sc) = self.show.scene(id) {
                self.show.favorites.push(FavoriteItem {
                    kind: FavoriteKind::Scene,
                    cue_key:None,
                    id: sc.id,
                    label: sc.name.clone(),
                });
                added += 1;
            }
        }
        if added > 0 {
            self.dirty = true;
            self.notify(format!("Pinned {added} scene(s) to ★ Favorites."), false);
        } else {
            self.notify("No scenes available to pin yet.", true);
        }
    }

    /// Right-side live 2D Floorplan + Fixture Glow mini-map (GPU & headless compatible).
    fn favorites_floorplan_preview(&self, ui: &mut Ui, width: f32, height: f32) {
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width((width - 20.0).max(160.0));
                ui.horizontal(|ui| {
                    cap(ui, "LIVE STAGE FLOORPLAN");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.0} BPM", self.show.bpm))
                                .monospace()
                                .size(11.0)
                                .color(ACCENT_HI),
                        );
                    });
                });
                ui.add_space(6.0);

                let map_w = ui.available_width().max(140.0);
                let map_h = (height - 86.0).clamp(110.0, 260.0);
                let (rect, _) = ui.allocate_exact_size(vec2(map_w, map_h), Sense::hover());
                let p = ui.painter();
                let clip = p.with_clip_rect(rect);

                p.rect_filled(rect, CornerRadius::same(5), SUNK);

                // Stage grid lines.
                let stage_w = self.show.stage.width.max(4.0);
                let stage_d = self.show.stage.depth.max(4.0);
                let pad_m = 1.0_f32;
                let span_x = stage_w + pad_m * 2.0;
                let span_z = stage_d + pad_m * 2.0;
                let to_map = |x: f32, z: f32| {
                    let nx = ((x + span_x * 0.5) / span_x).clamp(0.04, 0.96);
                    let nz = ((z + span_z * 0.5) / span_z).clamp(0.04, 0.96);
                    pos2(rect.left() + nx * rect.width(), rect.top() + nz * rect.height())
                };

                for i in 1..4 {
                    let t = i as f32 / 4.0;
                    let gx = rect.left() + rect.width() * t;
                    let gy = rect.top() + rect.height() * t;
                    clip.line_segment([pos2(gx, rect.top()), pos2(gx, rect.bottom())], Stroke::new(1.0_f32, EDGE.gamma_multiply_u8(110)));
                    clip.line_segment([pos2(rect.left(), gy), pos2(rect.right(), gy)], Stroke::new(1.0_f32, EDGE.gamma_multiply_u8(110)));
                }

                // Stage deck outline.
                let deck = Rect::from_two_pos(
                    to_map(-stage_w * 0.5, -stage_d * 0.5),
                    to_map(stage_w * 0.5, stage_d * 0.5),
                );
                clip.rect_stroke(deck, 2.0, Stroke::new(1.0_f32, EDGE_HI), StrokeKind::Inside);
                clip.text(
                    pos2(deck.center().x, deck.top() + 3.0),
                    Align2::CENTER_TOP,
                    "UPSTAGE",
                    FontId::monospace(8.5),
                    MUTED,
                );
                clip.text(
                    pos2(deck.center().x, deck.bottom() - 3.0),
                    Align2::CENTER_BOTTOM,
                    "FRONT / AUDIENCE",
                    FontId::monospace(8.5),
                    MUTED,
                );

                // Live fixture dots + beam glow halos.
                for f in &self.show.fixtures {
                    let pos = to_map(f.pos.x, f.pos.z);
                    let look = self.live.get(&f.id).copied().unwrap_or(f.home);
                    let dim = if self.black { 0.0 } else { look.dim.clamp(0.0, 1.0) };
                    let rgb = color(look.rgb);
                    let selected = self.sel.contains(&f.id);

                    if dim > 0.02 {
                        let glow_r = 7.0 + dim * 11.0;
                        let halo_alpha = (dim * 85.0).round().clamp(12.0, 100.0) as u8;
                        clip.circle_filled(pos, glow_r, rgb.gamma_multiply_u8(halo_alpha));
                        let core_alpha = (110.0 + dim * 145.0).round().clamp(110.0, 255.0) as u8;
                        clip.circle_filled(pos, 4.0, rgb.gamma_multiply_u8(core_alpha));
                    } else {
                        clip.circle_filled(pos, 3.0, EDGE_HI);
                    }
                    if selected {
                        clip.circle_stroke(pos, 6.0, Stroke::new(1.25_f32, ACCENT));
                    }
                }

                p.rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    small(ui, format!("{} fixtures", self.show.fixtures.len()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let status = if self.al_ritmo.enabled {
                            "Al Ritmo ON"
                        } else {
                            "Manual"
                        };
                        ui.label(
                            RichText::new(status)
                                .size(11.0)
                                .color(if self.al_ritmo.enabled { OK } else { MUTED }),
                        );
                    });
                });
            });
    }

    /// Bottom live master strip: Tap, Al ritmo, Blackout, Speed, Aperture %, Tilt Min/Max, Grand Master.
    fn favorites_master_strip(&mut self, ui: &mut Ui) {
        Frame::new()
            .fill(BG)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0_f32, EDGE))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 6.0);

                    // Tap tempo button.
                    let tap_label = format!("Tap ({:.0})", self.show.bpm);
                    if ui_kit::button(ui, &tap_label, Prominence::Secondary)
                        .on_hover_text("Tap repeatedly to set live show BPM")
                        .clicked()
                    {
                        self.tap();
                    }

                    // Al ritmo toggle.
                    let ar_on = self.al_ritmo.enabled;
                    let ar_res = ui_kit::status_button(
                        ui,
                        "Al ritmo",
                        if ar_on { OK } else { MUTED },
                        ar_on,
                        OK_TINT,
                        OK_EDGE,
                        OK,
                    )
                    .on_hover_text("Toggle live sound-to-light autonomous director");
                    if ar_res.clicked() {
                        self.al_ritmo.enabled = !self.al_ritmo.enabled;
                        if self.al_ritmo.enabled && !self.audio_in.listening {
                            self.audio_in.start();
                        }
                        self.notify(
                            if self.al_ritmo.enabled {
                                "Al Ritmo sound-to-light enabled."
                            } else {
                                "Al Ritmo sound-to-light disabled."
                            },
                            false,
                        );
                    }

                    // Blackout button.
                    let bo_res = ui.add(
                        Button::new(
                            RichText::new("Blackout")
                                .strong()
                                .color(if self.black { Color32::WHITE } else { MUTED }),
                        )
                        .fill(if self.black { ALERT_FILL } else { LIFT })
                        .stroke(Stroke::new(1.0_f32, if self.black { ALERT } else { EDGE }))
                        .corner_radius(CornerRadius::same(5))
                        .min_size(vec2(84.0, 28.0)),
                    );
                    if bo_res.clicked() {
                        self.black = !self.black;
                    }

                    ui.separator();

                    // Speed slider.
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            small(ui, "Speed");
                            ui.label(
                                RichText::new(format!("{:.2}×", self.speed_mult))
                                    .monospace()
                                    .size(11.0)
                                    .color(INK),
                            );
                        });
                        ui_kit::inline_slider(ui, &mut self.speed_mult, 0.25..=4.0, 96.0);
                    });

                    // Aperture % slider.
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            small(ui, "Aperture");
                            ui.label(
                                RichText::new(format!("{}%", (self.al_ritmo.aperture * 100.0).round() as i32))
                                    .monospace()
                                    .size(11.0)
                                    .color(INK),
                            );
                        });
                        ui_kit::inline_slider(ui, &mut self.al_ritmo.aperture, 0.0..=1.0, 92.0);
                    });

                    // Tilt Min / Tilt Max limits.
                    ui.vertical(|ui| {
                        small(ui, "Tilt Min / Max");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let r_min = ui.add(
                                DragValue::new(&mut self.al_ritmo.tilt_min)
                                    .range(-135.0..=135.0)
                                    .speed(1.0)
                                    .suffix("°"),
                            );
                            if r_min.changed() && self.al_ritmo.tilt_min > self.al_ritmo.tilt_max {
                                self.al_ritmo.tilt_max = self.al_ritmo.tilt_min;
                            }
                            small(ui, "–");
                            let r_max = ui.add(
                                DragValue::new(&mut self.al_ritmo.tilt_max)
                                    .range(-135.0..=135.0)
                                    .speed(1.0)
                                    .suffix("°"),
                            );
                            if r_max.changed() && self.al_ritmo.tilt_max < self.al_ritmo.tilt_min {
                                self.al_ritmo.tilt_min = self.al_ritmo.tilt_max;
                            }
                        });
                    });

                    // Grand Master slider.
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            small(ui, "Grand Master");
                            ui.label(
                                RichText::new(format!("{}%", (self.show.master * 100.0).round() as i32))
                                    .monospace()
                                    .size(11.0)
                                    .color(ACCENT_HI),
                            );
                        });
                        ui_kit::inline_slider(ui, &mut self.show.master, 0.0..=1.0, 120.0);
                    });
                        });
                    });
            });
    }
}
