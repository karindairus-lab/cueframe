use crate::{
    desk::Desk,
    model::{Fixture, Layout2D},
    style::*,
    ui_kit,
};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cat {
    Beam,
    Spot,
    Wash,
    Par,
    Strobe,
    Pixel,
    Fx,
}

const CATS: [(Cat, &str); 7] = [
    (Cat::Beam, "BEAM"),
    (Cat::Spot, "SPOT"),
    (Cat::Wash, "WASH"),
    (Cat::Par, "PAR"),
    (Cat::Strobe, "STROBE"),
    (Cat::Pixel, "PIXEL"),
    (Cat::Fx, "FX"),
];

const QUICK_COLORS: [(&str, [u8; 3]); 6] = [
    ("White", [255, 255, 255]),
    ("Amber", [255, 165, 32]),
    ("Red", [255, 42, 42]),
    ("Cyan", [45, 235, 255]),
    ("Blue", [52, 115, 255]),
    ("Magenta", [245, 55, 235]),
];

const MAX_LAYOUTS: usize = 32;
const GRID_CELL_M: f32 = 0.9;

#[derive(Clone)]
struct ArrangeDrag {
    layout_idx: usize,
    start_pointer: Pos2,
    center_w: Vec2,
    px_per_unit: f32,
    initial: Vec<(u32, Vec2)>,
    in_grid: bool,
}

fn classify(kind: &str, name: &str) -> Cat {
    let k = kind.to_ascii_lowercase();
    let n = name.to_ascii_lowercase();
    if k.contains("beam") || n.contains("beam") || n.contains("sharpy") || n.contains("pointe") {
        Cat::Beam
    } else if k.contains("strobe")
        || k.contains("blinder")
        || n.contains("strobe")
        || n.contains("blinder")
        || n.contains("atomic")
    {
        Cat::Strobe
    } else if k.contains("pixel")
        || k.contains("bar")
        || n.contains("pixel")
        || n.contains("bar")
        || n.contains("batten")
    {
        Cat::Pixel
    } else if k.contains("laser")
        || k.contains("fog")
        || k.contains("haze")
        || k.contains("flame")
        || k.contains("co2")
        || k.contains("spark")
        || k.contains("confetti")
    {
        Cat::Fx
    } else if k.contains("spot") || k.contains("profile") || k.contains("moving") || n.contains("spot") {
        Cat::Spot
    } else if k.contains("par") || n.contains("par") {
        Cat::Par
    } else {
        Cat::Wash
    }
}

fn world_coord(f: &Fixture, proj: usize) -> Vec2 {
    match proj {
        1 => vec2(f.pos.x, f.pos.y), // Front (X / Y)
        2 => vec2((f.pos.x / GRID_CELL_M).round(), (-f.pos.z / GRID_CELL_M).round()),
        _ => vec2(f.pos.x, -f.pos.z), // Top (X / -Z so upstage is top)
    }
}

fn sanitize_xy(x: f32, y: f32) -> [f32; 2] {
    [
        if x.is_finite() { x } else { 0.0 },
        if y.is_finite() { y } else { 0.0 },
    ]
}

fn bounds_for(coords: &[Vec2], min_span: f32) -> (Vec2, Vec2) {
    if coords.is_empty() {
        return (vec2(-8.0, -6.0), vec2(8.0, 6.0));
    }
    let mut lo = coords[0];
    let mut hi = coords[0];
    for &c in &coords[1..] {
        lo.x = lo.x.min(c.x);
        lo.y = lo.y.min(c.y);
        hi.x = hi.x.max(c.x);
        hi.y = hi.y.max(c.y);
    }
    let pad_x = ((hi.x - lo.x) * 0.14).max(min_span * 0.25);
    let pad_y = ((hi.y - lo.y) * 0.14).max(min_span * 0.25);
    (lo - vec2(pad_x, pad_y), hi + vec2(pad_x, pad_y))
}

fn next_layout_name(layouts: &[Layout2D]) -> String {
    for n in 1..=(MAX_LAYOUTS + 1) {
        let candidate = format!("Layout {n}");
        if !layouts.iter().any(|l| l.name == candidate) {
            return candidate;
        }
    }
    format!("Layout {}", layouts.len() + 1)
}

fn layout_display_name(layouts: &[Layout2D], active: usize) -> String {
    if active == 0 {
        "Auto (Stage)".into()
    } else if let Some(l) = layouts.get(active - 1) {
        if l.name.trim().is_empty() {
            format!("Layout {active}")
        } else {
            l.name.clone()
        }
    } else {
        "Auto (Stage)".into()
    }
}

fn write_layout_coord(layout: &mut Layout2D, id: u32, pt: Vec2, in_grid: bool) {
    if in_grid {
        let col = if pt.x.is_finite() { pt.x.round() as i32 } else { 0 };
        let row = if pt.y.is_finite() { pt.y.round() as i32 } else { 0 };
        layout.grid.insert(id, [col, row]);
        layout.positions.insert(id, sanitize_xy(col as f32 * GRID_CELL_M, row as f32 * GRID_CELL_M));
    } else {
        layout.positions.insert(id, sanitize_xy(pt.x, pt.y));
    }
}

fn compact_btn(ui: &mut Ui, label: &str, active: bool) -> Response {
    ui.add(
        Button::new(
            RichText::new(label)
                .size(11.5)
                .color(if active { ACCENT_HI } else { INK }),
        )
        .fill(if active { ACCENT_TINT } else { LIFT })
        .stroke(Stroke::new(1.0_f32, if active { ACCENT_EDGE } else { EDGE }))
        .corner_radius(CornerRadius::same(5))
        .min_size(vec2(0.0, 22.0)),
    )
}

fn draw_arrowhead(painter: &Painter, tip: Pos2, dir: Vec2, size: f32, col: Color32) {
    let perp = vec2(-dir.y, dir.x);
    let back = tip - dir * size;
    let half_w = size * 0.56;
    let pts = vec![tip, back + perp * half_w, back - perp * half_w];
    painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
}

impl Desk {
    /// Interactive grandMA3-style 2D Layout View with editable custom layouts,
    /// Select/Arrange modes, ordered selection flow visualization, quantized Selection Grid,
    /// category & group pool chips, and live quick-test controls.
    pub(crate) fn layout_2d_panel(&mut self, ui: &mut Ui) {
        self.sync_sel_order();
        if self.active_layout > self.show.layouts.len() {
            self.active_layout = 0;
        }
        let total_groups = self.show.groups.len();
        let max_filter = CATS.len() + total_groups;
        if self.layout_filter > max_filter {
            self.layout_filter = 0;
        }

        let editing = self.editing_allowed();
        let arrange_active = self.layout_arrange && editing;
        let drag_id = ui.id().with("layout_2d_arrange_drag");
        if !arrange_active {
            ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
        }

        // Top toolbar: Custom Layout Selector | Projection | Mode | Context Tools (Anodized Studio Pro bar)
        Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);

            // Custom Layout Selector
            let active_name = layout_display_name(&self.show.layouts, self.active_layout);
            let prev_layout = self.active_layout;
            ComboBox::from_id_salt("layout_2d_active_selector")
                .selected_text(RichText::new(&active_name).size(12.0).color(if self.active_layout > 0 { ACCENT_HI } else { INK }))
                .width(116.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.active_layout, 0, "Auto (Stage)");
                    for (idx, lay) in self.show.layouts.iter().enumerate() {
                        let lbl = if lay.name.trim().is_empty() {
                            format!("Layout {}", idx + 1)
                        } else {
                            lay.name.clone()
                        };
                        ui.selectable_value(&mut self.active_layout, idx + 1, lbl);
                    }
                });
            if self.active_layout != prev_layout {
                ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
                self.layout_box = None;
            }

            if editing {
                if ui_kit::button(ui, "+ Layout", ui_kit::Prominence::Secondary)
                    .on_hover_text("Clone current 2D layout into a new editable custom layout")
                    .clicked()
                {
                    if self.create_custom_layout().is_some() {
                        self.layout_zoom = 1.0;
                        self.layout_pan = Vec2::ZERO;
                        ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
                    }
                }
                if self.active_layout > 0
                    && ui_kit::button(ui, "×", ui_kit::Prominence::Secondary)
                        .on_hover_text("Delete active custom layout")
                        .clicked()
                {
                    let remove_idx = self.active_layout - 1;
                    let removed_name = layout_display_name(&self.show.layouts, self.active_layout);
                    self.show.layouts.remove(remove_idx);
                    self.active_layout = if self.show.layouts.is_empty() {
                        0
                    } else {
                        remove_idx.min(self.show.layouts.len() - 1) + 1
                    };
                    self.layout_zoom = 1.0;
                    self.layout_pan = Vec2::ZERO;
                    ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
                    self.notify(format!("Deleted {removed_name}."), false);
                }
            }

            ui.separator();

            // Projection toggle: Top | Front | Grid
            let projs: &[(usize, &str, &str)] = &[
                (0, "Top", "Top-down stage plan (X / Z)"),
                (1, "Front", "Front elevation (X / Y)"),
                (2, "Grid", "Quantized 2D Selection Grid (grandMA3 matrix)"),
            ];
            if ui_kit::segmented_compact(ui, "layout_2d_proj", &mut self.layout_proj, projs) {
                ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
            }

            // Select vs Arrange mode toggle
            if editing {
                ui.separator();
                let modes: &[(bool, &str, &str)] = &[
                    (false, "Select", "Select & order fixtures (click or directional marquee)"),
                    (true, "Arrange", "Drag & arrange fixtures in 2D without moving 3D stage positions"),
                ];
                if ui_kit::segmented_compact(ui, "layout_2d_mode", &mut self.layout_arrange, modes) {
                    self.layout_box = None;
                    ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
                }
            }

            ui.separator();

            let arrange_now = self.layout_arrange && editing;
            if arrange_now {
                if ui_kit::button(ui, "Align H", ui_kit::Prominence::Secondary)
                    .on_hover_text("Align selected fixtures onto a horizontal line in 2D")
                    .clicked()
                {
                    self.arrange_align_2d(true);
                }
                if ui_kit::button(ui, "Align V", ui_kit::Prominence::Secondary)
                    .on_hover_text("Align selected fixtures onto a vertical line in 2D")
                    .clicked()
                {
                    self.arrange_align_2d(false);
                }
                if ui_kit::button(ui, "Dist H", ui_kit::Prominence::Secondary)
                    .on_hover_text("Distribute selected fixtures evenly horizontally in 2D")
                    .clicked()
                {
                    self.arrange_distribute_h_2d();
                }
                if ui_kit::button(ui, "Arc", ui_kit::Prominence::Secondary)
                    .on_hover_text("Arrange selected fixtures along a smooth curved arc in selection order")
                    .clicked()
                {
                    self.arrange_arc_2d();
                }
                if ui_kit::button(ui, "Reset 3D", ui_kit::Prominence::Secondary)
                    .on_hover_text("Reset selected (or visible) fixtures back to 3D stage projection")
                    .clicked()
                {
                    self.arrange_reset_3d_2d();
                }
            } else {
                if ui_kit::button(ui, "Sel Visible", ui_kit::Prominence::Secondary)
                    .on_hover_text("Select all fixtures in the active layout filter (left → right)")
                    .clicked()
                {
                    let mut visible: Vec<(u32, Vec2)> = self
                        .show
                        .fixtures
                        .iter()
                        .filter(|f| self.fixture_matches_layout(f))
                        .map(|f| (f.id, self.fixture_2d_coord(f)))
                        .collect();
                    visible.sort_by(|a, b| {
                        a.1.x
                            .total_cmp(&b.1.x)
                            .then(b.1.y.total_cmp(&a.1.y))
                            .then(a.0.cmp(&b.0))
                    });
                    let ids: Vec<u32> = visible.into_iter().map(|(id, _)| id).collect();
                    self.set_selection_ordered(ids);
                }
                if ui_kit::button(ui, "Odd", ui_kit::Prominence::Secondary)
                    .on_hover_text("Select odd fixtures in order (1, 3, 5…)")
                    .clicked()
                {
                    self.select_odd_even(false);
                }
                if ui_kit::button(ui, "Even", ui_kit::Prominence::Secondary)
                    .on_hover_text("Select even fixtures in order (2, 4, 6…)")
                    .clicked()
                {
                    self.select_odd_even(true);
                }
                if ui_kit::button(ui, "Invert", ui_kit::Prominence::Secondary)
                    .on_hover_text("Invert fixture selection")
                    .clicked()
                {
                    self.invert_selection();
                }
                if ui_kit::button(ui, "Rev", ui_kit::Prominence::Secondary)
                    .on_hover_text("Reverse selection order (N → 1)")
                    .clicked()
                {
                    self.reverse_selection_order();
                }
                if ui_kit::button(ui, "Sym", ui_kit::Prominence::Secondary)
                    .on_hover_text("Reorder selection symmetrically from center outward")
                    .clicked()
                {
                    self.center_out_selection_order();
                }
            }

            if ui_kit::button(
                ui,
                "Order",
                if self.layout_show_order {
                    ui_kit::Prominence::Tonal
                } else {
                    ui_kit::Prominence::Secondary
                },
            )
            .on_hover_text("Toggle 1 → 2 → 3 ordered selection flow path & order badges")
            .clicked()
            {
                self.layout_show_order = !self.layout_show_order;
            }
            if ui_kit::button(ui, "Fit", ui_kit::Prominence::Secondary)
                .on_hover_text("Reset zoom & pan to fit layout")
                .clicked()
            {
                self.layout_zoom = 1.0;
                self.layout_pan = Vec2::ZERO;
            }
            });
        });
        ui.add_space(4.0);

        let arrange_active = self.layout_arrange && editing;
        let in_grid = self.layout_proj == 2;

        // Reserve space for Quick-Test Strip (when editing) + bottom grandMA3 Layouts strip
        let bottom_reserve = if editing { 70.0 } else { 40.0 };
        let canvas_h = (ui.available_height() - bottom_reserve - 6.0).max(64.0);
        let canvas_size = vec2(ui.available_width().max(60.0), canvas_h);
        let (rect, res) = ui.allocate_exact_size(canvas_size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let mods = ui.input(|i| i.modifiers);

        // Apply active Arrange drag BEFORE computing coords so dragged fixtures follow cursor with 0-frame lag
        let mut frozen_view: Option<(Vec2, f32)> = None;
        if let Some(drag) = ui.data(|d| d.get_temp::<ArrangeDrag>(drag_id)) {
            if arrange_active
                && self.active_layout == drag.layout_idx + 1
                && drag.layout_idx < self.show.layouts.len()
                && res.dragged_by(PointerButton::Primary)
            {
                if let Some(cur_pos) = ui.input(|i| i.pointer.hover_pos()).or(res.interact_pointer_pos()) {
                    let dx = (cur_pos.x - drag.start_pointer.x) / drag.px_per_unit.max(1e-3);
                    let dy = -(cur_pos.y - drag.start_pointer.y) / drag.px_per_unit.max(1e-3);
                    let snap_step = if !drag.in_grid && mods.shift { 0.25 } else { 0.0 };
                    let lay = &mut self.show.layouts[drag.layout_idx];
                    for &(id, start_pt) in &drag.initial {
                        let mut nx = start_pt.x + dx;
                        let mut ny = start_pt.y + dy;
                        if snap_step > 0.0 {
                            nx = (nx / snap_step).round() * snap_step;
                            ny = (ny / snap_step).round() * snap_step;
                        }
                        write_layout_coord(lay, id, vec2(nx, ny), drag.in_grid);
                    }
                }
                frozen_view = Some((drag.center_w, drag.px_per_unit));
            } else {
                ui.data_mut(|d| d.remove::<ArrangeDrag>(drag_id));
            }
        }

        // Dark console canvas background with crisp machined border
        let canvas_bg = SUNK;
        let canvas_cr = CornerRadius::same(7);
        painter.rect_filled(rect, canvas_cr, canvas_bg);
        let border_stroke = if arrange_active {
            Stroke::new(1.5_f32, ACCENT_EDGE)
        } else {
            Stroke::new(1.0_f32, EDGE)
        };
        painter.rect_stroke(rect.shrink(0.5), canvas_cr, border_stroke, StrokeKind::Inside);

        // Compute 2D layout coordinates for every fixture
        let raw_coords: Vec<Vec2> = self
            .show
            .fixtures
            .iter()
            .map(|f| self.fixture_2d_coord(f))
            .collect();

        let (center_w, px_per_unit) = if let Some((cw, ppu)) = frozen_view {
            (cw, ppu)
        } else {
            let mut ref_coords: Vec<Vec2> = self
                .show
                .fixtures
                .iter()
                .zip(&raw_coords)
                .filter(|(f, _)| self.fixture_matches_layout(f))
                .map(|(_, &c)| c)
                .collect();
            if ref_coords.is_empty() {
                ref_coords = raw_coords.clone();
            }
            if !in_grid && self.active_layout == 0 {
                let sw = self.show.stage.width * 0.5;
                if self.layout_proj == 1 {
                    ref_coords.push(vec2(-sw, 0.0));
                    ref_coords.push(vec2(sw, self.show.stage.rig + 1.0));
                } else {
                    let sd = self.show.stage.depth * 0.5;
                    ref_coords.push(vec2(-sw, -sd));
                    ref_coords.push(vec2(sw, sd));
                }
            }
            let (lo, hi) = bounds_for(&ref_coords, if in_grid { 4.0 } else { 8.0 });
            let span = (hi - lo).max(vec2(2.0, 2.0));
            let cw = (lo + hi) * 0.5;
            let base_scale = ((rect.width() - 36.0) / span.x)
                .min((rect.height() - 36.0) / span.y)
                .max(4.0);
            let ppu = base_scale * self.layout_zoom.clamp(0.4, 8.0);
            (cw, ppu)
        };
        let view_center = rect.center() + self.layout_pan;

        let to_screen = |w: Vec2| -> Pos2 {
            pos2(
                view_center.x + (w.x - center_w.x) * px_per_unit,
                view_center.y - (w.y - center_w.y) * px_per_unit,
            )
        };
        let to_world = |p: Pos2| -> Vec2 {
            vec2(
                (p.x - view_center.x) / px_per_unit + center_w.x,
                -(p.y - view_center.y) / px_per_unit + center_w.y,
            )
        };

        // Pan & Zoom interactions
        if res.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.raw_scroll_delta.y * 0.25);
            if scroll.abs() > 0.01 {
                let factor = (1.0 + scroll * 0.0025).clamp(0.85, 1.18);
                self.layout_zoom = (self.layout_zoom * factor).clamp(0.4, 8.0);
            }
        }
        if res.dragged_by(PointerButton::Secondary) || res.dragged_by(PointerButton::Middle) {
            self.layout_pan += res.drag_delta();
        }

        let pointer_pos = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));

        // Background grid & stage guides
        let vis_lo_x = ((rect.left() - view_center.x) / px_per_unit + center_w.x).floor();
        let vis_hi_x = ((rect.right() - view_center.x) / px_per_unit + center_w.x).ceil();
        let vis_lo_y = (-(rect.bottom() - view_center.y) / px_per_unit + center_w.y).floor();
        let vis_hi_y = (-(rect.top() - view_center.y) / px_per_unit + center_w.y).ceil();

        if in_grid {
            // Quantized Selection Grid / Pixel Matrix look: cell (c, r) spans [c-0.5, c+0.5] x [r-0.5, r+0.5]
            let col_lo = (vis_lo_x - 1.0).floor() as i32;
            let col_hi = (vis_hi_x + 1.0).ceil() as i32;
            let row_lo = (vis_lo_y - 1.0).floor() as i32;
            let row_hi = (vis_hi_y + 1.0).ceil() as i32;

            let cell_line = EDGE.gamma_multiply_u8(95);
            let cell_major = EDGE_HI.gamma_multiply_u8(130);
            let axis_col = Color32::from_rgba_unmultiplied(245, 165, 36, 48);

            // Subtle individual cell backing when zoomed in reasonably
            let n_cols = (col_hi - col_lo + 1).max(0) as usize;
            let n_rows = (row_hi - row_lo + 1).max(0) as usize;
            if px_per_unit >= 14.0 && n_cols.saturating_mul(n_rows) <= 1600 {
                let cell_fill = PANEL;
                let cell_border = Stroke::new(1.0_f32, EDGE.gamma_multiply_u8(120));
                let inset = (px_per_unit * 0.08).clamp(1.0, 2.5);
                for c in col_lo..=col_hi {
                    for r in row_lo..=row_hi {
                        let p0 = to_screen(vec2(c as f32 - 0.5, r as f32 + 0.5));
                        let p1 = to_screen(vec2(c as f32 + 0.5, r as f32 - 0.5));
                        let cell_r = Rect::from_two_pos(p0, p1).shrink(inset);
                        if cell_r.width() > 2.0 && cell_r.height() > 2.0 && rect.intersects(cell_r) {
                            painter.rect_filled(cell_r, 2.0, cell_fill);
                            painter.rect_stroke(cell_r, 2.0, cell_border, StrokeKind::Inside);
                        }
                    }
                }
            } else {
                // Fast half-integer matrix lines when zoomed far out
                let line_step = (((col_hi - col_lo).max(row_hi - row_lo).max(1) as f32 / 120.0).ceil() as i32).max(1);
                let mut c = col_lo.div_euclid(line_step) * line_step;
                while c <= col_hi {
                    let sx = to_screen(vec2(c as f32 - 0.5, 0.0)).x;
                    let col = if c == 0 {
                        axis_col
                    } else if c % 5 == 0 {
                        cell_major
                    } else {
                        cell_line
                    };
                    painter.line_segment([pos2(sx, rect.top()), pos2(sx, rect.bottom())], Stroke::new(1.0_f32, col));
                    c += line_step;
                }
                let mut r = row_lo.div_euclid(line_step) * line_step;
                while r <= row_hi {
                    let sy = to_screen(vec2(0.0, r as f32 - 0.5)).y;
                    let col = if r == 0 {
                        axis_col
                    } else if r % 5 == 0 {
                        cell_major
                    } else {
                        cell_line
                    };
                    painter.line_segment([pos2(rect.left(), sy), pos2(rect.right(), sy)], Stroke::new(1.0_f32, col));
                    r += line_step;
                }
            }

            // Highlight hovered grid cell
            if let Some(hp) = pointer_pos {
                let hw = to_world(hp);
                let hc = hw.x.round();
                let hr = hw.y.round();
                let p0 = to_screen(vec2(hc - 0.5, hr + 0.5));
                let p1 = to_screen(vec2(hc + 0.5, hr - 0.5));
                let hover_cell = Rect::from_two_pos(p0, p1).shrink(1.0);
                painter.rect_stroke(
                    hover_cell,
                    2.0,
                    Stroke::new(1.0_f32, ACCENT.gamma_multiply_u8(95)),
                    StrokeKind::Inside,
                );
            }

            // Subtle column / row coordinate ticks when readable
            if px_per_unit >= 16.0 {
                let tick_step = if px_per_unit >= 26.0 { 1 } else { 2 };
                let tick_col = MUTED.gamma_multiply_u8(120);
                for c in col_lo..=col_hi {
                    if c.rem_euclid(tick_step) != 0 {
                        continue;
                    }
                    let sx = to_screen(vec2(c as f32, 0.0)).x;
                    if sx > rect.left() + 26.0 && sx < rect.right() - 12.0 {
                        painter.text(
                            pos2(sx, rect.top() + 4.0),
                            Align2::CENTER_TOP,
                            c.to_string(),
                            FontId::monospace(8.5),
                            tick_col,
                        );
                    }
                }
                for r in row_lo..=row_hi {
                    if r.rem_euclid(tick_step) != 0 {
                        continue;
                    }
                    let sy = to_screen(vec2(0.0, r as f32)).y;
                    if sy > rect.top() + 38.0 && sy < rect.bottom() - 38.0 {
                        painter.text(
                            pos2(rect.left() + 5.0, sy),
                            Align2::LEFT_CENTER,
                            r.to_string(),
                            FontId::monospace(8.5),
                            tick_col,
                        );
                    }
                }
            }
        } else {
            let grid_col = EDGE.gamma_multiply_u8(75);
            let grid_major = EDGE.gamma_multiply_u8(145);
            let step = if px_per_unit < 10.0 { 5.0 } else { 2.0 };
            let mut gx = (vis_lo_x / step).floor() * step;
            while gx <= vis_hi_x {
                let sx = to_screen(vec2(gx, 0.0)).x;
                let major = (gx / (step * 5.0)).fract().abs() < 0.01;
                painter.line_segment(
                    [pos2(sx, rect.top()), pos2(sx, rect.bottom())],
                    Stroke::new(1.0_f32, if major { grid_major } else { grid_col }),
                );
                gx += step;
            }
            let mut gy = (vis_lo_y / step).floor() * step;
            while gy <= vis_hi_y {
                let sy = to_screen(vec2(0.0, gy)).y;
                let major = (gy / (step * 5.0)).fract().abs() < 0.01;
                painter.line_segment(
                    [pos2(rect.left(), sy), pos2(rect.right(), sy)],
                    Stroke::new(1.0_f32, if major { grid_major } else { grid_col }),
                );
                gy += step;
            }

            // Stage outline guide (shown in Auto Stage mode)
            if self.active_layout == 0 {
                let hw = self.show.stage.width * 0.5;
                let stage_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(245, 165, 36, 48));
                if self.layout_proj == 1 {
                    let p0 = to_screen(vec2(-hw, self.show.stage.height));
                    let p1 = to_screen(vec2(hw, 0.0));
                    painter.rect_stroke(Rect::from_two_pos(p0, p1), 2.0, stage_stroke, StrokeKind::Inside);
                    let rig_y = to_screen(vec2(0.0, self.show.stage.rig)).y;
                    painter.line_segment(
                        [pos2(p0.x, rig_y), pos2(p1.x, rig_y)],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 175, 255, 42)),
                    );
                } else {
                    let hd = self.show.stage.depth * 0.5;
                    let p0 = to_screen(vec2(-hw, -hd));
                    let p1 = to_screen(vec2(hw, hd));
                    painter.rect_stroke(Rect::from_two_pos(p0, p1), 2.0, stage_stroke, StrokeKind::Inside);
                }
            }
        }

        // Build ordered selection map (1..N) from self.sel_order
        let order_map: BTreeMap<u32, usize> = self
            .sel_order
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i + 1))
            .collect();

        // Precompute screen positions for all fixtures
        let sym_r = if in_grid {
            (px_per_unit * 0.38).clamp(5.0, 16.0)
        } else {
            (px_per_unit * 0.34).clamp(4.5, 14.0)
        };

        let mut screen_pts: Vec<(u32, Pos2, bool)> = Vec::with_capacity(self.show.fixtures.len());
        let mut id_to_screen: BTreeMap<u32, (Pos2, bool)> = BTreeMap::new();
        for (idx, f) in self.show.fixtures.iter().enumerate() {
            let matches = self.fixture_matches_layout(f);
            let xy = to_screen(raw_coords[idx]);
            screen_pts.push((f.id, xy, matches));
            id_to_screen.insert(f.id, (xy, matches));
        }

        // Ordered selection flow path (1 -> 2 -> 3) drawn cleanly behind symbols
        if self.layout_show_order && self.sel_order.len() >= 2 {
            let flow_pts: Vec<Pos2> = self
                .sel_order
                .iter()
                .filter_map(|id| id_to_screen.get(id).and_then(|&(xy, m)| m.then_some(xy)))
                .collect();
            if flow_pts.len() >= 2 {
                let glow_stroke = Stroke::new(4.5_f32, ACCENT.gamma_multiply_u8(38));
                let core_stroke = Stroke::new(1.5_f32, ACCENT_HI.gamma_multiply_u8(180));
                let arrow_col = ACCENT_HI.gamma_multiply_u8(225);
                for win in flow_pts.windows(2) {
                    let (a, b) = (win[0], win[1]);
                    if !rect.expand(40.0).contains(a) && !rect.expand(40.0).contains(b) {
                        continue;
                    }
                    let delta = b - a;
                    let dist = delta.length();
                    if dist < 2.0 {
                        continue;
                    }
                    painter.line_segment([a, b], glow_stroke);
                    painter.line_segment([a, b], core_stroke);
                    if dist >= sym_r * 1.8 + 8.0 {
                        let dir = delta / dist;
                        let tip = a + dir * (dist * 0.54 + 3.0);
                        draw_arrowhead(&painter, tip, dir, 6.5, arrow_col);
                    }
                }
            }
        }

        // Draw fixtures & detect hover
        let mut hovered: Option<(u32, Pos2, f32)> = None;
        let hit_pad = if in_grid { (px_per_unit * 0.45).max(sym_r + 5.0) } else { sym_r + 6.0 };

        for (idx, f) in self.show.fixtures.iter().enumerate() {
            let (_, xy, matches) = screen_pts[idx];
            if !rect.expand(24.0).contains(xy) {
                continue;
            }
            let pf = self.show.profiles.get(f.profile);
            let cat = pf.map_or(Cat::Wash, |p| classify(&p.kind, &f.name));
            let selected = self.sel.contains(&f.id);
            let look = self.live.get(&f.id).copied().unwrap_or(f.home);
            let rgb = look.rendered_rgb();
            let dim = look.dim.clamp(0.0, 1.0);
            let lit = rgb.iter().copied().max().unwrap_or(0) > 8;

            if !matches {
                let ghost = Color32::from_rgba_unmultiplied(150, 145, 138, if selected { 110 } else { 38 });
                if in_grid {
                    let gs = (px_per_unit * 0.62).clamp(5.0, 24.0);
                    painter.rect_stroke(
                        Rect::from_center_size(xy, vec2(gs, gs)),
                        2.0,
                        Stroke::new(1.0_f32, ghost),
                        StrokeKind::Inside,
                    );
                } else {
                    painter.circle_stroke(xy, (sym_r * 0.65).max(2.5), Stroke::new(1.0_f32, ghost));
                }
                continue;
            }

            if let Some(hp) = pointer_pos {
                let d = hp.distance(xy);
                if d <= hit_pad && hovered.is_none_or(|(_, _, best)| d < best) {
                    hovered = Some((f.id, xy, d));
                }
            }

            let fill = if lit {
                Color32::from_rgb(rgb[0], rgb[1], rgb[2])
            } else {
                LIFT
            };
            let stroke_col = if selected {
                ACCENT_HI
            } else if lit {
                INK.gamma_multiply_u8(170)
            } else {
                EDGE_HI
            };
            let stroke_w = if selected { 2.0_f32 } else { 1.0_f32 };

            let is_hover = self.layout_hover_id == Some(f.id);

            if in_grid {
                // Clean quantized square matrix block for Selection Grid
                let block_sz = (px_per_unit * 0.74).clamp(8.0, 32.0);
                let r_box = Rect::from_center_size(xy, vec2(block_sz, block_sz));
                if lit {
                    let outer_a = (20.0 + 36.0 * dim) as u8;
                    let inner_a = (38.0 + 62.0 * dim) as u8;
                    painter.rect_filled(
                        r_box.expand(4.5),
                        5.5,
                        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], outer_a),
                    );
                    painter.rect_filled(
                        r_box.expand(2.2),
                        4.0,
                        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], inner_a),
                    );
                }
                if selected {
                    painter.rect_filled(r_box.expand(3.0), 4.5, ACCENT.gamma_multiply_u8(44));
                } else if is_hover {
                    painter.rect_filled(r_box.expand(2.5), 4.0, INFO.gamma_multiply_u8(34));
                }
                painter.rect_filled(r_box, 2.5, fill);
                // Subtle bottom dimmer bar inside matrix block when space permits
                if block_sz >= 15.0 && dim > 0.01 {
                    let bar_w = (block_sz - 4.0) * dim;
                    let bar = Rect::from_min_size(
                        pos2(r_box.left() + 2.0, r_box.bottom() - 3.5),
                        vec2(bar_w.max(1.5), 2.0),
                    );
                    painter.rect_filled(bar, 1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 190));
                }
                painter.rect_stroke(r_box, 2.5, Stroke::new(stroke_w, stroke_col), StrokeKind::Outside);
                if selected {
                    painter.rect_stroke(
                        r_box.expand(2.2),
                        4.0,
                        Stroke::new(1.0_f32, ACCENT_HI.gamma_multiply_u8(165)),
                        StrokeKind::Outside,
                    );
                }
                if self.layout_show_order && order_map.get(&f.id) == Some(&1) {
                    painter.rect_stroke(
                        r_box.expand(4.0),
                        5.0,
                        Stroke::new(1.2_f32, ACCENT_HI.gamma_multiply_u8(210)),
                        StrokeKind::Outside,
                    );
                }
            } else {
                // Layered optical glow halo when lit
                if lit {
                    let outer_a = (20.0 + 36.0 * dim) as u8;
                    let inner_a = (44.0 + 74.0 * dim) as u8;
                    painter.circle_filled(
                        xy,
                        sym_r * 1.9,
                        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], outer_a),
                    );
                    painter.circle_filled(
                        xy,
                        sym_r * 1.4,
                        Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], inner_a),
                    );
                }
                // Selection & hover glow rings behind fixture node
                if selected {
                    painter.circle_filled(xy, sym_r + 4.5, ACCENT.gamma_multiply_u8(46));
                    painter.circle_stroke(xy, sym_r + 3.0, Stroke::new(1.1_f32, ACCENT_HI.gamma_multiply_u8(175)));
                } else if is_hover {
                    painter.circle_filled(xy, sym_r + 3.5, INFO.gamma_multiply_u8(34));
                    painter.circle_stroke(xy, sym_r + 2.5, Stroke::new(1.0_f32, INFO.gamma_multiply_u8(150)));
                }

                match cat {
                    Cat::Beam | Cat::Spot => {
                        painter.circle_filled(xy, sym_r, fill);
                        painter.circle_stroke(xy, sym_r, Stroke::new(stroke_w, stroke_col));
                        if cat == Cat::Beam {
                            painter.circle_filled(
                                xy,
                                (sym_r * 0.34).max(1.8),
                                if lit { Color32::WHITE } else { MUTED },
                            );
                        }
                    }
                    Cat::Pixel => {
                        let r_box = Rect::from_center_size(xy, vec2(sym_r * 2.3, sym_r * 0.95));
                        painter.rect_filled(r_box, 2.0, fill);
                        painter.rect_stroke(r_box, 2.0, Stroke::new(stroke_w, stroke_col), StrokeKind::Outside);
                    }
                    Cat::Strobe => {
                        let r_box = Rect::from_center_size(xy, vec2(sym_r * 2.0, sym_r * 1.2));
                        painter.rect_filled(r_box, 3.0, fill);
                        painter.rect_stroke(r_box, 3.0, Stroke::new(stroke_w, stroke_col), StrokeKind::Outside);
                    }
                    Cat::Fx => {
                        let pts = vec![
                            xy + vec2(0.0, -sym_r),
                            xy + vec2(sym_r, 0.0),
                            xy + vec2(0.0, sym_r),
                            xy + vec2(-sym_r, 0.0),
                        ];
                        painter.add(Shape::convex_polygon(pts, fill, Stroke::new(stroke_w, stroke_col)));
                    }
                    Cat::Wash | Cat::Par => {
                        let r_box = Rect::from_center_size(xy, vec2(sym_r * 1.75, sym_r * 1.75));
                        painter.rect_filled(r_box, 3.0, fill);
                        painter.rect_stroke(r_box, 3.0, Stroke::new(stroke_w, stroke_col), StrokeKind::Outside);
                    }
                }

                if self.layout_show_order && order_map.get(&f.id) == Some(&1) {
                    painter.circle_stroke(
                        xy,
                        sym_r + 5.5,
                        Stroke::new(1.3_f32, ACCENT_HI.gamma_multiply_u8(210)),
                    );
                }
            }

            // Crisp 1..N selection order badge when layout_show_order is enabled
            if self.layout_show_order {
                if let Some(&ord) = order_map.get(&f.id) {
                    let ord_str = ord.to_string();
                    let label_size = if ord >= 100 { 7.5 } else { 8.5 };
                    if sym_r >= 6.5 || (in_grid && px_per_unit >= 14.0) {
                        let lum = 0.2126 * fill.r() as f32 + 0.7152 * fill.g() as f32 + 0.0722 * fill.b() as f32;
                        let txt_col = if lum > 140.0 { Color32::BLACK } else { Color32::WHITE };
                        painter.text(xy, Align2::CENTER_CENTER, ord_str, FontId::monospace(label_size), txt_col);
                    } else if self.sel_order.len() <= 32 {
                        let badge_c = xy + vec2(sym_r + 4.0, -sym_r - 3.0);
                        let badge_r = Rect::from_center_size(badge_c, vec2(12.0 + if ord >= 10 { 4.0 } else { 0.0 }, 11.0));
                        painter.rect_filled(badge_r, 3.0, ACCENT_TINT);
                        painter.rect_stroke(badge_r, 3.0, Stroke::new(1.0_f32, ACCENT_EDGE), StrokeKind::Inside);
                        painter.text(badge_c, Align2::CENTER_CENTER, ord_str, FontId::monospace(8.0), ACCENT_HI);
                    }
                }
            }
        }

        self.layout_hover_id = hovered.map(|(id, _, _)| id);

        // Cursor feedback in Arrange mode
        if arrange_active {
            let dragging_now = ui.data(|d| d.get_temp::<ArrangeDrag>(drag_id)).is_some();
            if dragging_now {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if hovered.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }

        // Click, Arrange Drag, and Directional Marquee Box-Selection
        if res.double_clicked() && self.layout_hover_id.is_none() {
            self.layout_zoom = 1.0;
            self.layout_pan = Vec2::ZERO;
        } else if res.clicked_by(PointerButton::Primary) {
            if let Some((id, _, _)) = hovered {
                self.select(id, mods.shift || mods.command);
            } else if !mods.shift && !mods.command && !mods.alt {
                self.set_selection_ordered(Vec::new());
            }
        }

        if res.drag_started_by(PointerButton::Primary) {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .or(res.interact_pointer_pos());
            if let Some(start_p) = origin {
                let mut started_arrange = false;
                if arrange_active {
                    let hit = screen_pts
                        .iter()
                        .filter(|&&(_, _, m)| m)
                        .filter_map(|&(id, xy, _)| {
                            let d = start_p.distance(xy);
                            (d <= hit_pad + 2.0).then_some((id, d))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| id);

                    if let Some(hit_id) = hit {
                        if !self.sel.contains(&hit_id) {
                            if mods.shift || mods.command {
                                self.select(hit_id, true);
                            } else {
                                self.set_selection_ordered(vec![hit_id]);
                            }
                        }
                        if let Some(layout_idx) = self.ensure_custom_layout() {
                            let initial: Vec<(u32, Vec2)> = self
                                .show
                                .fixtures
                                .iter()
                                .filter(|f| self.sel.contains(&f.id))
                                .map(|f| (f.id, self.fixture_2d_coord(f)))
                                .collect();
                            let drag = ArrangeDrag {
                                layout_idx,
                                start_pointer: start_p,
                                center_w,
                                px_per_unit,
                                initial,
                                in_grid,
                            };
                            ui.data_mut(|d| d.insert_temp(drag_id, drag));
                            self.layout_box = None;
                            started_arrange = true;
                        }
                    }
                }
                if !started_arrange {
                    self.layout_box = Some((start_p, res.interact_pointer_pos().unwrap_or(start_p)));
                }
            }
        } else if res.dragged_by(PointerButton::Primary) {
            if ui.data(|d| d.get_temp::<ArrangeDrag>(drag_id)).is_none() {
                if let Some((start, _)) = self.layout_box {
                    if let Some(p) = ui.input(|i| i.pointer.hover_pos()).or(res.interact_pointer_pos()) {
                        self.layout_box = Some((start, p));
                    }
                }
            }
        }

        if let Some((a, b)) = self.layout_box {
            let sel_rect = Rect::from_two_pos(a, b);
            painter.rect_filled(sel_rect, 2.0, ACCENT.gamma_multiply_u8(36));
            painter.rect_stroke(sel_rect, 2.0, Stroke::new(1.5_f32, ACCENT_HI), StrokeKind::Inside);

            // Subtle directional sort cue on marquee box
            let dv = b - a;
            if dv.length() > 14.0 {
                let dir_hint = if dv.y.abs() > dv.x.abs() * 1.5 {
                    if dv.y >= 0.0 { "1→N ↓" } else { "1→N ↑" }
                } else if dv.x >= 0.0 {
                    "1→N →"
                } else {
                    "1→N ←"
                };
                painter.text(
                    sel_rect.center(),
                    Align2::CENTER_CENTER,
                    dir_hint,
                    FontId::monospace(10.0),
                    ACCENT_HI,
                );
            }

            if !res.dragged_by(PointerButton::Primary) {
                if sel_rect.width() > 4.0 || sel_rect.height() > 4.0 {
                    let mut picked: Vec<(u32, Pos2)> = screen_pts
                        .iter()
                        .filter(|&&(_, xy, matches)| matches && sel_rect.contains(xy))
                        .map(|&(id, xy, _)| (id, xy))
                        .collect();

                    // Directional sorting: vertical if |dy| > |dx|*1.5, else L->R or R->L
                    if dv.y.abs() > dv.x.abs() * 1.5 {
                        if dv.y >= 0.0 {
                            picked.sort_by(|u, v| {
                                u.1.y
                                    .total_cmp(&v.1.y)
                                    .then(u.1.x.total_cmp(&v.1.x))
                                    .then(u.0.cmp(&v.0))
                            });
                        } else {
                            picked.sort_by(|u, v| {
                                v.1.y
                                    .total_cmp(&u.1.y)
                                    .then(u.1.x.total_cmp(&v.1.x))
                                    .then(u.0.cmp(&v.0))
                            });
                        }
                    } else if dv.x >= 0.0 {
                        picked.sort_by(|u, v| {
                            u.1.x
                                .total_cmp(&v.1.x)
                                .then(u.1.y.total_cmp(&v.1.y))
                                .then(u.0.cmp(&v.0))
                        });
                    } else {
                        picked.sort_by(|u, v| {
                            v.1.x
                                .total_cmp(&u.1.x)
                                .then(u.1.y.total_cmp(&v.1.y))
                                .then(u.0.cmp(&v.0))
                        });
                    }

                    let picked_ids: Vec<u32> = picked.into_iter().map(|(id, _)| id).collect();
                    if mods.alt {
                        let drop_set: BTreeSet<u32> = picked_ids.into_iter().collect();
                        let remaining: Vec<u32> = self
                            .sel_order
                            .iter()
                            .copied()
                            .filter(|id| !drop_set.contains(id))
                            .collect();
                        self.set_selection_ordered(remaining);
                    } else if mods.shift || mods.command {
                        let mut next = self.sel_order.clone();
                        next.extend(picked_ids);
                        self.set_selection_ordered(next);
                    } else {
                        self.set_selection_ordered(picked_ids);
                    }
                }
                self.layout_box = None;
            }
        }

        // Top-left HUD badge
        let filter_label = self.active_layout_label();
        let layout_name = layout_display_name(&self.show.layouts, self.active_layout);
        let hud_txt = if arrange_active {
            format!("{layout_name} · {filter_label} · ARRANGE · {} selected", self.sel.len())
        } else {
            format!("{layout_name} · {filter_label} · {} selected", self.sel.len())
        };
        let hud_font = FontId::proportional(11.0);
        let hud_tw = ui.fonts(|f| f.layout_no_wrap(hud_txt.clone(), hud_font.clone(), INK).size().x);
        let hud_w = (hud_tw + 18.0).min((rect.width() - 20.0).max(80.0));
        ui_kit::hud_pill(
            &painter,
            Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(hud_w, 24.0)),
            PANEL.gamma_multiply_u8(205),
            if arrange_active {
                ACCENT.gamma_multiply_u8(180)
            } else {
                EDGE.gamma_multiply_u8(180)
            },
        );
        painter.text(rect.min + vec2(19.0, 22.0), Align2::LEFT_CENTER, hud_txt, hud_font, INK);

        // Hover HUD (bottom-left): Fixture info or Grid cell (col, row)
        let mut drew_bottom_left_hud = false;
        if let Some(hid) = self.layout_hover_id {
            if let Some(f) = self.show.fixture(hid) {
                let kind = self
                    .show
                    .profiles
                    .get(f.profile)
                    .map_or("Fixture", |p| p.kind.as_str());
                let dim = (self.live.get(&f.id).copied().unwrap_or(f.home).dim * 100.0).round() as i32;
                let ord_suffix = order_map
                    .get(&f.id)
                    .map_or_else(String::new, |&n| format!(" · #{n}"));
                let c2 = self.fixture_2d_coord(f);
                let info = if in_grid {
                    format!(
                        "{} · {} · Grid ({}, {}) · U{}.{:03} · {}%{}",
                        f.name,
                        kind,
                        c2.x.round() as i32,
                        c2.y.round() as i32,
                        f.universe,
                        f.address,
                        dim,
                        ord_suffix
                    )
                } else if self.active_layout > 0 {
                    format!(
                        "{} · {} · U{}.{:03} · {}% · 2D ({:.1}, {:.1}){}",
                        f.name, kind, f.universe, f.address, dim, c2.x, c2.y, ord_suffix
                    )
                } else {
                    format!(
                        "{} · {} · U{}.{:03} · {}% · ({:.1}, {:.1}, {:.1})m{}",
                        f.name, kind, f.universe, f.address, dim, f.pos.x, f.pos.y, f.pos.z, ord_suffix
                    )
                };
                let info_font = FontId::proportional(10.5);
                let itw = ui.fonts(|f| f.layout_no_wrap(info.clone(), info_font.clone(), INK).size().x);
                let iw = (itw + 18.0).min((rect.width() - 20.0).max(80.0));
                ui_kit::hud_pill(
                    &painter,
                    Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 34.0), vec2(iw, 24.0)),
                    PANEL.gamma_multiply_u8(218),
                    ACCENT.gamma_multiply_u8(155),
                );
                painter.text(
                    pos2(rect.left() + 19.0, rect.bottom() - 22.0),
                    Align2::LEFT_CENTER,
                    info,
                    info_font,
                    INK,
                );
                drew_bottom_left_hud = true;
            }
        } else if in_grid {
            if let Some(hp) = pointer_pos {
                let hw = to_world(hp);
                let info = format!("Grid ({}, {})", hw.x.round() as i32, hw.y.round() as i32);
                let info_font = FontId::monospace(10.5);
                let itw = ui.fonts(|f| f.layout_no_wrap(info.clone(), info_font.clone(), INK).size().x);
                let iw = (itw + 16.0).min((rect.width() - 20.0).max(60.0));
                ui_kit::hud_pill(
                    &painter,
                    Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 34.0), vec2(iw, 24.0)),
                    PANEL.gamma_multiply_u8(200),
                    EDGE.gamma_multiply_u8(180),
                );
                painter.text(
                    pos2(rect.left() + 18.0, rect.bottom() - 22.0),
                    Align2::LEFT_CENTER,
                    info,
                    info_font,
                    MUTED,
                );
                drew_bottom_left_hud = true;
            }
        }

        // Bottom-right subtle interaction hint when canvas is wide enough not to collide with hover HUD
        if !drew_bottom_left_hud && rect.width() >= 360.0 {
            let hint = if arrange_active {
                "Drag fixtures to arrange · Shift snap · Right-drag pan · Scroll zoom"
            } else {
                "Drag L→R / R→L / ↕ to order · Right-drag pan · Scroll zoom"
            };
            painter.text(
                rect.right_bottom() - vec2(10.0, 10.0),
                Align2::RIGHT_BOTTOM,
                hint,
                FontId::proportional(10.0),
                MUTED.gamma_multiply_u8(180),
            );
        }

        // Compact Live Quick-Test Strip (when editing_allowed)
        if editing {
            let (all_full, all_half, all_out) = if self.sel.is_empty() {
                (false, false, false)
            } else {
                let mut f_all = true;
                let mut h_all = true;
                let mut o_all = true;
                for &id in &self.sel {
                    let dim = self
                        .live
                        .get(&id)
                        .map(|l| l.dim)
                        .or_else(|| self.show.fixture(id).map(|f| f.home.dim))
                        .unwrap_or(0.0);
                    f_all &= dim >= 0.98;
                    h_all &= (dim - 0.5).abs() <= 0.04;
                    o_all &= dim <= 0.01;
                }
                (f_all, h_all, o_all)
            };
            ui.add_space(4.0);
            ScrollArea::horizontal()
                .id_salt("layout_2d_quick_test")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("LIVE").size(10.0).strong().color(MUTED));

                        if compact_btn(ui, "Full", all_full)
                            .on_hover_text("Set selected fixtures dimmer to 100%")
                            .clicked()
                        {
                            self.quick_test_dim(1.0);
                        }
                        if compact_btn(ui, "50%", all_half)
                            .on_hover_text("Set selected fixtures dimmer to 50%")
                            .clicked()
                        {
                            self.quick_test_dim(0.5);
                        }
                        if compact_btn(ui, "Out", all_out)
                            .on_hover_text("Set selected fixtures dimmer to 0%")
                            .clicked()
                        {
                            self.quick_test_dim(0.0);
                        }
                        if compact_btn(ui, "Locate", false)
                            .on_hover_text("Locate selected fixtures (Full white, center pan/tilt)")
                            .clicked()
                        {
                            if self.sel.is_empty() {
                                self.notify("Select fixtures first.", true);
                            } else {
                                self.locate_selected();
                            }
                        }

                        ui.separator();

                        for (cname, rgb) in QUICK_COLORS {
                            let (sr, sres) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                            sres.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, cname));
                            let hot = sres.hovered() || sres.has_focus();
                            let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                            let cr = CornerRadius::same(4);
                            ui.painter().rect_filled(sr, cr, col);
                            ui.painter().rect_stroke(
                                sr,
                                cr,
                                Stroke::new(if hot { 1.5_f32 } else { 1.0_f32 }, if hot { ACCENT_HI } else { EDGE_HI }),
                                StrokeKind::Inside,
                            );
                            if sres.on_hover_text(format!("Set selected color: {cname}")).clicked() {
                                self.quick_test_color(rgb, cname);
                            }
                        }
                    });
                });
        }

        // Bottom grandMA3 Layouts filter pool strip inside Anodized Studio Pro bar
        ui.add_space(4.0);
        Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ScrollArea::horizontal()
                    .id_salt("layout_2d_pool_strip")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let all_lbl = format!("ALL ({})", self.show.fixtures.len());
                            if ui_kit::chip(ui, &all_lbl, self.layout_filter == 0, Some(ACCENT)).clicked() {
                                self.layout_filter = 0;
                            }
                            for (i, (cat, name)) in CATS.iter().enumerate() {
                                let count = self
                                    .show
                                    .fixtures
                                    .iter()
                                    .filter(|f| {
                                        self.show
                                            .profiles
                                            .get(f.profile)
                                            .is_some_and(|p| classify(&p.kind, &f.name) == *cat)
                                    })
                                    .count();
                                if count == 0 {
                                    continue;
                                }
                                let idx = i + 1;
                                let lbl = format!("{name} ({count})");
                                if ui_kit::chip(ui, &lbl, self.layout_filter == idx, Some(ACCENT)).clicked() {
                                    self.layout_filter = idx;
                                }
                            }
                            for (gi, g) in self.show.groups.iter().enumerate() {
                                let idx = 1 + CATS.len() + gi;
                                let lbl = format!("{} ({})", g.name, g.fixtures.len());
                                if ui_kit::chip(ui, &lbl, self.layout_filter == idx, Some(INFO)).clicked() {
                                    self.layout_filter = idx;
                                }
                            }
                        });
                    });
            });
    }

    fn fixture_2d_coord(&self, f: &Fixture) -> Vec2 {
        if self.active_layout > 0 {
            if let Some(lay) = self.show.layouts.get(self.active_layout - 1) {
                if self.layout_proj == 2 {
                    if let Some(&[c, r]) = lay.grid.get(&f.id) {
                        return vec2(c as f32, r as f32);
                    }
                    if let Some(&[x, y]) = lay.positions.get(&f.id) {
                        return vec2((x / GRID_CELL_M).round(), (y / GRID_CELL_M).round());
                    }
                    return world_coord(f, 2);
                }
                if let Some(&[x, y]) = lay.positions.get(&f.id) {
                    return vec2(x, y);
                }
            }
        }
        world_coord(f, self.layout_proj)
    }

    fn create_custom_layout(&mut self) -> Option<usize> {
        if self.show.layouts.len() >= MAX_LAYOUTS {
            self.notify(format!("Maximum of {MAX_LAYOUTS} custom layouts reached."), true);
            return None;
        }
        let name = next_layout_name(&self.show.layouts);
        let mut positions = BTreeMap::new();
        let mut grid = BTreeMap::new();
        let in_grid = self.layout_proj == 2;
        if self.active_layout > 0 {
            if let Some(src) = self.show.layouts.get(self.active_layout - 1) {
                grid = src.grid.clone();
            }
        }
        for f in &self.show.fixtures {
            let pt = self.fixture_2d_coord(f);
            if in_grid {
                let c = pt.x.round() as i32;
                let r = pt.y.round() as i32;
                grid.insert(f.id, [c, r]);
                positions.insert(f.id, sanitize_xy(c as f32 * GRID_CELL_M, r as f32 * GRID_CELL_M));
            } else {
                positions.insert(f.id, sanitize_xy(pt.x, pt.y));
            }
        }
        self.show.layouts.push(Layout2D {
            name: name.clone(),
            positions,
            grid,
        });
        let idx = self.show.layouts.len() - 1;
        self.active_layout = idx + 1;
        self.notify(format!("Created {name}."), false);
        Some(idx)
    }

    fn ensure_custom_layout(&mut self) -> Option<usize> {
        if self.active_layout > 0 && self.active_layout <= self.show.layouts.len() {
            return Some(self.active_layout - 1);
        }
        self.create_custom_layout()
    }

    fn ordered_selected_ids(&self) -> Vec<u32> {
        self.sel_order
            .iter()
            .copied()
            .filter(|id| self.sel.contains(id) && self.show.fixture(*id).is_some())
            .collect()
    }

    fn arrange_align_2d(&mut self, horizontal: bool) {
        let ids = self.ordered_selected_ids();
        if ids.len() < 2 {
            self.notify("Select at least 2 fixtures to align in 2D.", true);
            return;
        }
        let coords: Vec<(u32, Vec2)> = ids
            .iter()
            .filter_map(|&id| self.show.fixture(id).map(|f| (id, self.fixture_2d_coord(f))))
            .collect();
        let n = coords.len();
        if n < 2 {
            return;
        }
        let avg = if horizontal {
            coords.iter().map(|(_, c)| c.y).sum::<f32>() / n as f32
        } else {
            coords.iter().map(|(_, c)| c.x).sum::<f32>() / n as f32
        };
        let Some(lay_idx) = self.ensure_custom_layout() else { return };
        let in_grid = self.layout_proj == 2;
        let lay = &mut self.show.layouts[lay_idx];
        for (id, c) in coords {
            let pt = if horizontal { vec2(c.x, avg) } else { vec2(avg, c.y) };
            write_layout_coord(lay, id, pt, in_grid);
        }
        self.notify(
            format!(
                "Aligned {n} fixtures {} in 2D layout.",
                if horizontal { "horizontally" } else { "vertically" }
            ),
            false,
        );
    }

    fn arrange_distribute_h_2d(&mut self) {
        let ids = self.ordered_selected_ids();
        if ids.len() < 3 {
            self.notify("Select at least 3 fixtures to distribute horizontally.", true);
            return;
        }
        let mut pts: Vec<(u32, Vec2, usize)> = ids
            .iter()
            .enumerate()
            .filter_map(|(ord, &id)| self.show.fixture(id).map(|f| (id, self.fixture_2d_coord(f), ord)))
            .collect();
        let n = pts.len();
        if n < 3 {
            return;
        }
        pts.sort_by(|a, b| {
            a.1.x
                .total_cmp(&b.1.x)
                .then(a.2.cmp(&b.2))
                .then(a.0.cmp(&b.0))
        });
        let lo_x = pts.first().unwrap().1.x;
        let hi_x = pts.last().unwrap().1.x;
        let span = if (hi_x - lo_x).abs() < 1e-4 {
            (n - 1) as f32
        } else {
            hi_x - lo_x
        };
        let start_x = if (hi_x - lo_x).abs() < 1e-4 {
            lo_x - span * 0.5
        } else {
            lo_x
        };
        let Some(lay_idx) = self.ensure_custom_layout() else { return };
        let in_grid = self.layout_proj == 2;
        let lay = &mut self.show.layouts[lay_idx];
        for (i, (id, c, _)) in pts.into_iter().enumerate() {
            let t = i as f32 / (n - 1) as f32;
            let nx = start_x + span * t;
            write_layout_coord(lay, id, vec2(nx, c.y), in_grid);
        }
        self.notify(format!("Distributed {n} fixtures horizontally in 2D layout."), false);
    }

    fn arrange_arc_2d(&mut self) {
        let ids = self.ordered_selected_ids();
        if ids.len() < 3 {
            self.notify("Select at least 3 fixtures to arrange in an arc.", true);
            return;
        }
        let coords: Vec<(u32, Vec2)> = ids
            .iter()
            .filter_map(|&id| self.show.fixture(id).map(|f| (id, self.fixture_2d_coord(f))))
            .collect();
        let n = coords.len();
        if n < 3 {
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(_, c) in &coords {
            min_x = min_x.min(c.x);
            max_x = max_x.max(c.x);
            min_y = min_y.min(c.y);
            max_y = max_y.max(c.y);
        }
        let in_grid = self.layout_proj == 2;
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let span_x = (max_x - min_x)
            .max((n as f32 - 1.0) * if in_grid { 1.25 } else { 1.1 })
            .max(4.0);
        let radius = (span_x * 0.62).max(2.5);

        let Some(lay_idx) = self.ensure_custom_layout() else { return };
        let lay = &mut self.show.layouts[lay_idx];
        for (i, (id, _)) in coords.into_iter().enumerate() {
            let t = i as f32 / (n - 1) as f32;
            let ang = (-65.0_f32 + 130.0_f32 * t).to_radians();
            let x = cx + radius * ang.sin();
            let y = cy + radius * (ang.cos() - 0.72);
            write_layout_coord(lay, id, vec2(x, y), in_grid);
        }
        self.notify(format!("Arranged {n} fixtures in a 2D arc."), false);
    }

    fn arrange_reset_3d_2d(&mut self) {
        if self.active_layout == 0 || self.active_layout > self.show.layouts.len() {
            self.notify("Already using Auto 3D stage projection.", false);
            return;
        }
        let lay_idx = self.active_layout - 1;
        let in_grid = self.layout_proj == 2;
        let use_sel = !self.sel.is_empty();
        let updates: Vec<(u32, Vec2)> = self
            .show
            .fixtures
            .iter()
            .filter(|f| if use_sel { self.sel.contains(&f.id) } else { self.fixture_matches_layout(f) })
            .map(|f| (f.id, world_coord(f, self.layout_proj)))
            .collect();
        let count = updates.len();
        if count == 0 {
            return;
        }
        let lay = &mut self.show.layouts[lay_idx];
        for (id, w) in updates {
            if in_grid {
                write_layout_coord(lay, id, w, true);
            } else {
                lay.positions.insert(id, sanitize_xy(w.x, w.y));
                lay.grid.remove(&id);
            }
        }
        self.notify(format!("Reset {count} fixture(s) to 3D projection."), false);
    }

    fn quick_test_dim(&mut self, level: f32) {
        if self.sel.is_empty() {
            self.notify("Select fixtures first.", true);
            return;
        }
        self.begin_prog_fade();
        self.edit_lamps(|p| p.dim = level.clamp(0.0, 1.0));
    }

    fn quick_test_color(&mut self, rgb: [u8; 3], name: &str) {
        if self.sel.is_empty() {
            self.notify("Select fixtures first.", true);
            return;
        }
        self.begin_prog_fade();
        self.edit_lamps(|p| {
            p.rgb = rgb;
            p.preset_color = None;
            if p.dim <= 0.01 {
                p.dim = 1.0;
            }
        });
        self.notify(format!("Set {} fixture(s) to {name}.", self.sel.len()), false);
    }

    fn fixture_matches_layout(&self, f: &Fixture) -> bool {
        if self.layout_filter == 0 {
            return true;
        }
        if self.layout_filter <= CATS.len() {
            let target = CATS[self.layout_filter - 1].0;
            return self
                .show
                .profiles
                .get(f.profile)
                .is_some_and(|p| classify(&p.kind, &f.name) == target);
        }
        let gi = self.layout_filter - 1 - CATS.len();
        self.show
            .groups
            .get(gi)
            .is_some_and(|g| g.fixtures.contains(&f.id))
    }

    fn active_layout_label(&self) -> String {
        if self.layout_filter == 0 {
            "ALL".into()
        } else if self.layout_filter <= CATS.len() {
            CATS[self.layout_filter - 1].1.into()
        } else {
            let gi = self.layout_filter - 1 - CATS.len();
            self.show
                .groups
                .get(gi)
                .map_or_else(|| "Group".into(), |g| g.name.clone())
        }
    }
}
