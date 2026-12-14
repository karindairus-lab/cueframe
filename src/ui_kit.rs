//! Anodized Studio Pro (grandMA3 / Logic Pro 11 precision dark hardware) UI primitives
//! built solely on `crate::style` tokens.
use crate::style::*;
use eframe::egui::{self, *};

pub const HIG_RADIUS: f32 = 5.0;
pub const HIG_PILL_RADIUS: f32 = 6.0;
pub const HIG_CARD_RADIUS: f32 = 7.0;
pub const HIG_SHEET_RADIUS: f32 = 9.0;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassMode {
    #[default]
    Tinted,
    Clear,
    Solid,
}

#[allow(dead_code)]
impl GlassMode {
    pub const ALL: [Self; 3] = [Self::Tinted, Self::Clear, Self::Solid];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tinted => "Tinted",
            Self::Clear => "Clear",
            Self::Solid => "Solid",
        }
    }
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Tinted => 0,
            Self::Clear => 1,
            Self::Solid => 2,
        }
    }
}

#[allow(dead_code)]
pub fn glass_mode(ctx: &egui::Context) -> GlassMode {
    ctx.data(|d| d.get_temp::<GlassMode>(Id::new("lumora_glass_mode"))).unwrap_or_default()
}

#[allow(dead_code)]
pub fn set_glass_mode(ctx: &egui::Context, mode: GlassMode) {
    ctx.data_mut(|d| d.insert_temp(Id::new("lumora_glass_mode"), mode));
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prominence {
    Primary,
    Tonal,
    Secondary,
    Destructive,
}

fn blend_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| ((x as f32) + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

#[allow(dead_code)]
pub fn paint_glass(
    p: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    tint: egui::Color32,
    _mode: GlassMode,
    hot: bool,
    _pointer: Option<egui::Pos2>,
) {
    if rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let cr = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    let fill = if hot { blend_color(tint, HOVER, 0.25) } else { tint };
    let stroke = if hot { EDGE_HI } else { EDGE };
    p.rect_filled(rect, cr, fill);
    p.rect_stroke(rect, cr, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
}

#[allow(dead_code)]
pub fn paint_hud_glass_overlay(
    p: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    tint: egui::Color32,
    mode: GlassMode,
    _gpu_refracted: bool,
    pointer: Option<egui::Pos2>,
) {
    let hot = pointer.is_some_and(|pos| rect.contains(pos));
    paint_glass(p, rect, radius, tint.gamma_multiply_u8(232), mode, hot, pointer);
}

/// Crisp matte anodized horizontal toolbar container.
#[allow(dead_code)]
pub fn glass_bar<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, EDGE))
        .corner_radius(CornerRadius::same(HIG_RADIUS as u8))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| ui.horizontal(add_contents).inner)
}

/// Action button styled with Anodized Studio Pro prominence levels.
pub fn button(ui: &mut Ui, label: &str, prominence: Prominence) -> Response {
    let (rich, fill, stroke, min_h) = match prominence {
        Prominence::Primary => (
            RichText::new(label).size(13.).strong().color(ON_ACCENT),
            ACCENT,
            Stroke::new(1_f32, ACCENT_HI),
            27.,
        ),
        Prominence::Tonal => (
            RichText::new(label).size(12.5).strong().color(ACCENT_HI),
            ACCENT_TINT,
            Stroke::new(1_f32, ACCENT_EDGE),
            26.,
        ),
        Prominence::Secondary => (
            RichText::new(label).size(12.5).color(INK),
            LIFT,
            Stroke::new(1_f32, EDGE),
            26.,
        ),
        Prominence::Destructive => (
            RichText::new(label).size(12.5).strong().color(Color32::WHITE),
            ALERT_FILL,
            Stroke::new(1_f32, ALERT),
            26.,
        ),
    };
    ui.add(
        Button::new(rich)
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(HIG_RADIUS as u8))
            .min_size(vec2(0., min_h)),
    )
}

fn segmented_impl<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut T,
    items: &[(T, &str, &str)],
    fill_width: bool,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let mut changed = false;
    let base_id = ui.id().with(id_salt);
    let count = items.len();
    let font = FontId::proportional(12.0);
    let pad_x = if fill_width { 8.0 } else { 10.0 };
    let h = 26.0_f32;
    let inner_pad = 2.0_f32;

    let label_widths: Vec<f32> = items
        .iter()
        .map(|(_, label, _)| {
            ui.fonts(|f| f.layout_no_wrap((*label).to_owned(), font.clone(), INK).size().x) + pad_x * 2.0
        })
        .collect();
    let natural_total: f32 = label_widths.iter().sum::<f32>() + inner_pad * 2.0;
    let avail = ui.available_width().max(64.0);

    let seg_widths: Vec<f32> = if fill_width && avail >= natural_total {
        let each = ((avail - inner_pad * 2.0) / count as f32).max(24.0);
        vec![each; count]
    } else if natural_total <= avail {
        label_widths
    } else {
        // Compress gracefully while keeping segments readable inside narrow panes.
        let scale = ((avail - inner_pad * 2.0) / label_widths.iter().sum::<f32>().max(1.0)).clamp(0.65, 1.0);
        label_widths.into_iter().map(|w| (w * scale).max(26.0)).collect()
    };

    let total_w = seg_widths.iter().sum::<f32>() + inner_pad * 2.0;
    let (track_rect, _) = ui.allocate_exact_size(vec2(total_w, h), Sense::hover());

    // Pass 1: interact & collect responses for each segment before painting.
    let mut x = track_rect.left() + inner_pad;
    let mut seg_rects = Vec::with_capacity(count);
    let mut seg_resps = Vec::with_capacity(count);
    for (idx, (item_val, label, tip)) in items.iter().enumerate() {
        let sw = seg_widths[idx];
        let seg_r = Rect::from_min_size(pos2(x, track_rect.top() + inner_pad), vec2(sw, h - inner_pad * 2.0));
        let mut res = ui.interact(seg_r, base_id.with(("seg", idx)), Sense::click());
        let active = *value == *item_val;
        res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, *label));
        if res.clicked() && *value != *item_val {
            *value = *item_val;
            changed = true;
        }
        if !tip.is_empty() {
            res = res.on_hover_text(*tip);
        }
        seg_rects.push(seg_r);
        seg_resps.push(res);
        x += sw;
    }

    // Pass 2: recessed SUNK trough, subtle 1px EDGE dividers, and crisp backlit amber active keycap.
    let active_idx = items.iter().position(|(v, _, _)| *v == *value);
    let p = ui.painter();
    let track_cr = CornerRadius::same(HIG_RADIUS as u8);
    let thumb_cr = CornerRadius::same((HIG_RADIUS - 1.0).max(2.0) as u8);
    p.rect_filled(track_rect, track_cr, SUNK);
    p.rect_stroke(track_rect, track_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);

    for i in 0..count {
        let active = *value == items[i].0;
        let hovered = seg_resps[i].hovered() || seg_resps[i].has_focus();
        let seg_r = seg_rects[i];
        if !active && hovered {
            p.rect_filled(seg_r.shrink(0.5), thumb_cr, HOVER);
        }
        if i + 1 < count {
            let next_active = *value == items[i + 1].0;
            if !active && !next_active {
                let dx = seg_r.right();
                p.line_segment(
                    [pos2(dx, seg_r.top() + 4.0), pos2(dx, seg_r.bottom() - 4.0)],
                    Stroke::new(1_f32, EDGE),
                );
            }
        }
    }

    // Smooth X/width slide animation for backlit amber active keycap
    if let Some(aidx) = active_idx {
        let target_r = seg_rects[aidx];
        let anim_dx = ui.ctx().animate_value_with_time(
            base_id.with("thumb_dx"),
            target_r.left() - track_rect.left(),
            0.12,
        );
        let anim_w = ui.ctx().animate_value_with_time(
            base_id.with("thumb_w"),
            target_r.width(),
            0.12,
        );
        let thumb_r = Rect::from_min_size(
            pos2(track_rect.left() + anim_dx, target_r.top()),
            vec2(anim_w.max(12.0), target_r.height()),
        );
        p.rect_filled(thumb_r, thumb_cr, ACCENT_TINT);
        p.rect_stroke(thumb_r, thumb_cr, Stroke::new(1_f32, ACCENT_EDGE), StrokeKind::Inside);
    }

    for i in 0..count {
        let active = *value == items[i].0;
        let hovered = seg_resps[i].hovered() || seg_resps[i].has_focus();
        let text_col = if active { ACCENT_HI } else if hovered { INK } else { MUTED };
        let label_font = FontId::proportional(12.0);
        p.text(seg_rects[i].center(), Align2::CENTER_CENTER, items[i].1, label_font, text_col);
    }

    changed
}

/// Full-width equal-segment console segmented control.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut T,
    items: &[(T, &str, &str)],
) -> bool {
    segmented_impl(ui, id_salt, value, items, true)
}

/// Compact content-fitted segmented control for toolbars.
pub fn segmented_compact<T: Copy + PartialEq>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    value: &mut T,
    items: &[(T, &str, &str)],
) -> bool {
    segmented_impl(ui, id_salt, value, items, false)
}

/// Console toggle switch row with animated thumb.
pub fn switch(ui: &mut Ui, value: &mut bool, label: &str) -> Response {
    let w = ui.available_width().max(110.0);
    let h = 24.0_f32;
    let id = ui.id().with(("hig_switch", label));
    let (rect, mut res) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if res.clicked() {
        *value = !*value;
        res.mark_changed();
    }
    res.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));

    let t = ui.ctx().animate_bool(id, *value);
    let hot = res.hovered() || res.has_focus();
    let p = ui.painter();
    if hot {
        p.rect_filled(rect, CornerRadius::same(HIG_RADIUS as u8), LIFT);
    }

    let text_col = if ui.is_enabled() { INK } else { MUTED };
    p.text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        text_col,
    );

    let track_w = 34.0_f32;
    let track_h = 18.0_f32;
    let track = Rect::from_center_size(pos2(rect.right() - track_w * 0.5 - 2.0, rect.center().y), vec2(track_w, track_h));
    let track_fill = blend_color(SUNK, ACCENT, t);
    let track_stroke = if *value { ACCENT_HI } else if hot { EDGE_HI } else { EDGE };
    let track_cr = CornerRadius::same(9);
    p.rect_filled(track, track_cr, track_fill);
    p.rect_stroke(track, track_cr, Stroke::new(1_f32, track_stroke), StrokeKind::Inside);

    let thumb_r = 7.0_f32;
    let kx = lerp((track.left() + 9.0)..=(track.right() - 9.0), t);
    let thumb_center = pos2(kx, track.center().y);
    let thumb_col = if *value { ON_ACCENT } else { INK };
    p.circle_filled(thumb_center, thumb_r, thumb_col);
    p.circle_stroke(
        thumb_center,
        thumb_r,
        Stroke::new(1.25_f32, if hot { ACCENT } else { EDGE_HI }),
    );
    res
}

/// Inset grouped section with uppercase header and full-width anodized matte card container.
pub fn section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if !title.is_empty() {
        cap(ui, title);
        ui.add_space(3.);
    }
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(CornerRadius::same(HIG_CARD_RADIUS as u8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
}

/// Full-width anodized matte card container without a section caption.
pub fn card_full<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(CornerRadius::same(HIG_CARD_RADIUS as u8))
        .inner_margin(Margin::symmetric(11, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
}

/// Collapsible disclosure section with header chevron and optional right badge.
pub fn disclosure<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    title: &str,
    badge: Option<&str>,
    default_open: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(id_salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
    let open = state.is_open();

    let w = ui.available_width().max(80.0);
    let (hdr, res) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    if res.clicked() {
        state.toggle(ui);
    }
    res.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, title));

    let hot = res.hovered() || res.has_focus();
    let p = ui.painter();
    if hot {
        p.rect_filled(hdr, CornerRadius::same(HIG_RADIUS as u8), LIFT);
    }
    let cx = hdr.left() + 10.0;
    let cy = hdr.center().y;
    let chevron_col = if open { ACCENT_HI } else { MUTED };
    let st = Stroke::new(1.5_f32, chevron_col);
    if open {
        p.add(Shape::line(vec![pos2(cx - 3.5, cy - 1.5), pos2(cx, cy + 2.5), pos2(cx + 3.5, cy - 1.5)], st));
    } else {
        p.add(Shape::line(vec![pos2(cx - 1.5, cy - 3.5), pos2(cx + 2.5, cy), pos2(cx - 1.5, cy + 3.5)], st));
    }
    p.text(
        pos2(hdr.left() + 22.0, cy),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.5),
        INK,
    );
    if let Some(b) = badge {
        p.text(
            pos2(hdr.right() - 6.0, cy),
            Align2::RIGHT_CENTER,
            b,
            FontId::monospace(10.5),
            MUTED,
        );
    }

    let out = if state.is_open() {
        ui.add_space(2.);
        let ir = Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1_f32, EDGE))
            .corner_radius(CornerRadius::same(HIG_CARD_RADIUS as u8))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                add_contents(ui)
            });
        Some(ir.inner)
    } else {
        None
    };
    state.store(ui.ctx());
    out
}

/// Subtle 1px hairline divider.
pub fn divider(ui: &mut Ui) {
    ui.add_space(4.);
    let w = ui.available_width().max(16.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1_f32, EDGE));
    ui.add_space(4.);
}

fn draw_slider_track<N: egui::emath::Numeric>(
    ui: &mut Ui,
    val: &mut N,
    range: std::ops::RangeInclusive<N>,
    width: f32,
    thumb_r: f32,
) -> Response {
    let min = range.start().to_f64();
    let max = range.end().to_f64();
    let span = (max - min).abs();
    let (rect, mut res) = ui.allocate_exact_size(vec2(width.max(40.0), 20.0), Sense::click_and_drag());
    let margin = thumb_r + 0.5;
    let track_left = rect.left() + margin;
    let track_right = (rect.right() - margin).max(track_left + 1.0);
    let track_span = track_right - track_left;

    if (res.clicked() || res.dragged()) && span > 1e-12 {
        if let Some(pos) = res.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_span).clamp(0.0, 1.0) as f64;
            let raw = min + (max - min) * t;
            let next = if N::INTEGRAL { N::from_f64(raw.round()) } else { N::from_f64(raw) };
            if (next.to_f64() - val.to_f64()).abs() > 1e-9 {
                *val = next;
                res.mark_changed();
            }
        }
    }

    let frac = if span > 1e-12 {
        ((val.to_f64() - min) / (max - min)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let hot = res.hovered() || res.dragged();
    let cy = rect.center().y;
    let kx = track_left + track_span * frac;
    let p = ui.painter();

    // Clean 4px recessed SUNK track (1px EDGE) + vivid ACCENT active fill
    let track_r = Rect::from_min_max(pos2(track_left, cy - 2.0), pos2(track_right, cy + 2.0));
    let track_cr = CornerRadius::same(2);
    p.rect_filled(track_r, track_cr, SUNK);
    p.rect_stroke(track_r, track_cr, Stroke::new(1_f32, if hot { EDGE_HI } else { EDGE }), StrokeKind::Inside);

    if kx > track_left + 0.5 {
        let active_r = Rect::from_min_max(pos2(track_left, cy - 2.0), pos2(kx, cy + 2.0));
        p.rect_filled(active_r, track_cr, ACCENT);
    }

    // Crisp circular encoder knob
    let thumb_center = pos2(kx, cy);
    p.circle_filled(thumb_center + vec2(0.0, 1.2), thumb_r, Color32::from_black_alpha(64));
    p.circle_filled(thumb_center, thumb_r, INK);
    p.circle_stroke(
        thumb_center,
        thumb_r,
        Stroke::new(1.25_f32, if hot { ACCENT } else { EDGE_HI }),
    );
    res
}

/// Single-row horizontal slider without a header label.
pub fn inline_slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    val: &mut N,
    range: std::ops::RangeInclusive<N>,
    width: f32,
) -> Response {
    draw_slider_track(ui, val, range, width, 6.0)
}

/// Horizontal slider with header label, right monospace readout, recessed track, and encoder knob.
pub fn slider<N: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    val: &mut N,
    range: std::ops::RangeInclusive<N>,
    shown: &str,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.).color(INK));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(shown).monospace().size(12.).color(MUTED));
        });
    });
    let w = ui.available_width().max(48.0);
    draw_slider_track(ui, val, range, w, 6.5).changed()
}

/// Status pill button with a leading status indicator dot.
pub fn status_button(
    ui: &mut Ui,
    label: &str,
    dot: Color32,
    active: bool,
    active_fill: Color32,
    active_stroke: Color32,
    active_text: Color32,
) -> Response {
    let font = FontId::proportional(11.5);
    let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), INK).size().x);
    let (rect, res) = ui.allocate_exact_size(vec2(tw + 28.0, 28.0), Sense::click());
    res.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, active, label));
    let hot = res.hovered() || res.has_focus();
    let cr = CornerRadius::same(HIG_RADIUS as u8);
    let p = ui.painter();
    let fill = if active { active_fill } else if hot { HOVER } else { LIFT };
    let stroke = if active { active_stroke } else if hot { EDGE_HI } else { EDGE };
    let text_col = if active { active_text } else if hot { INK } else { MUTED };
    p.rect_filled(rect, cr, fill);
    p.rect_stroke(rect, cr, Stroke::new(1_f32, stroke), StrokeKind::Inside);
    p.circle_filled(pos2(rect.left() + 11.0, rect.center().y), 3.0, dot);
    p.text(pos2(rect.left() + 19.0, rect.center().y), Align2::LEFT_CENTER, label, font, text_col);
    res
}

/// Interactive visual tile with custom vector glyph and bottom caption.
pub fn glyph_tile(
    ui: &mut Ui,
    size: Vec2,
    label: &str,
    active: bool,
    tooltip: &str,
    paint_glyph: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let (rect, res) = ui.allocate_exact_size(size, Sense::click());
    res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    let hot = res.hovered() || res.has_focus();
    let p = ui.painter();
    let cr = CornerRadius::same(HIG_RADIUS as u8);
    p.rect_filled(rect, cr, if active { ACCENT_TINT } else if hot { HOVER } else { LIFT });
    p.rect_stroke(
        rect,
        cr,
        Stroke::new(
            if active { 1.5_f32 } else { 1.0_f32 },
            if active { ACCENT_EDGE } else if hot { EDGE_HI } else { EDGE },
        ),
        StrokeKind::Inside,
    );

    let split_y = rect.top() + rect.height() * 0.62;
    let glyph_rect = Rect::from_min_max(rect.left_top() + vec2(5., 4.), pos2(rect.right() - 5., split_y));
    paint_glyph(p, glyph_rect, if active { ACCENT_HI } else { INK });

    p.text(
        pos2(rect.center().x, (split_y + rect.bottom()) * 0.5 - 1.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.5),
        if active { ACCENT_HI } else { MUTED },
    );

    if tooltip.is_empty() { res } else { res.on_hover_text(tooltip) }
}

/// Machined filter or selection chip with an optional color dot.
#[allow(dead_code)]
pub fn chip(ui: &mut Ui, label: &str, active: bool, dot: Option<Color32>) -> Response {
    let font = FontId::proportional(12.0);
    let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), INK).size().x);
    let dot_w = if dot.is_some() { 12.0 } else { 0.0 };
    let (rect, res) = ui.allocate_exact_size(vec2(tw + dot_w + 18.0, 24.0), Sense::click());
    res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    let hot = res.hovered() || res.has_focus();
    let cr = CornerRadius::same(HIG_PILL_RADIUS as u8);
    let p = ui.painter();
    p.rect_filled(rect, cr, if active { ACCENT_TINT } else if hot { HOVER } else { LIFT });
    p.rect_stroke(
        rect,
        cr,
        Stroke::new(1_f32, if active { ACCENT_EDGE } else if hot { EDGE_HI } else { EDGE }),
        StrokeKind::Inside,
    );
    let mut tx = rect.left() + 9.0;
    if let Some(d) = dot {
        p.circle_filled(pos2(tx + 3.0, rect.center().y), 3.0, d);
        tx += 12.0;
    }
    p.text(pos2(tx, rect.center().y), Align2::LEFT_CENTER, label, font, if active { ACCENT_HI } else { INK });
    res
}

/// Recessed keyboard keycap badge for shortcuts and command palette hints.
pub fn keycap(ui: &mut Ui, label: &str) {
    let font = FontId::monospace(10.5);
    let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), INK).size().x);
    let w = (tw + 12.0).max(22.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    let p = ui.painter();
    let cr = CornerRadius::same(4);
    p.rect_filled(rect, cr, SUNK);
    p.rect_stroke(rect, cr, Stroke::new(1_f32, EDGE_HI), StrokeKind::Inside);
    p.text(rect.center() - vec2(0.0, 0.5), Align2::CENTER_CENTER, label, font, INK);
}

/// Crisp dark matte HUD tag used over the 3D viewport.
pub fn hud_pill(p: &Painter, rect: Rect, fill: Color32, stroke: Color32) {
    let cr = CornerRadius::same(HIG_RADIUS as u8);
    p.rect_filled(rect, cr, fill);
    p.rect_stroke(rect, cr, Stroke::new(1_f32, stroke), StrokeKind::Inside);
}
