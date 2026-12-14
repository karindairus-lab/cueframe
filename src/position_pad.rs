//! Visual pan/tilt control: a 2D position pad with single-axis rulers, nudge buttons and
//! mouse-wheel fine tuning. The pad only reports what the person asked for; the desk applies it.
use crate::style::*;
use eframe::egui::*;

/// How multi-fixture edits apply across the selected group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PositionMode {
    #[default]
    Relative,
    Absolute,
    Mirror,
    Fan,
}

/// What the person did with the position controls this frame.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct PositionEdit {
    /// Absolute pan in degrees (jump / typed value), applied only to pan.
    pub pan: Option<f32>,
    /// Absolute tilt in degrees, applied only to tilt.
    pub tilt: Option<f32>,
    /// Relative pan change in degrees, applied to each selected fixture according to `mode`.
    pub d_pan: f32,
    /// Relative tilt change in degrees, applied to each selected fixture according to `mode`.
    pub d_tilt: f32,
    /// Multi-fixture transform mode.
    pub mode: PositionMode,
    /// Align all selected fixtures' pan to the lead fixture (leaving tilt untouched).
    pub align_pan: bool,
    /// Align all selected fixtures' tilt to the lead fixture (leaving pan untouched).
    pub align_tilt: bool,
    /// Flip moving head (+-180 pan, inverted tilt).
    pub flip: bool,
}
impl PositionEdit {
    pub fn changed(&self) -> bool {
        self.pan.is_some()
            || self.tilt.is_some()
            || self.d_pan != 0.
            || self.d_tilt != 0.
            || self.align_pan
            || self.align_tilt
            || self.flip
    }
}

/// Wheel step choices in degrees per notch.
pub const STEPS: [f32; 7] = [0.05, 0.1, 0.5, 1., 5., 15., 45.];
/// One mouse-wheel notch arrives as this many points of scroll in egui-winit.
const NOTCH: f32 = 50.;

/// Multiplier from the held keys: Option/Alt for fine (× 0.1), Command/Ctrl+Command for coarse (× 10).
pub fn modifier_scale(m: Modifiers) -> f32 { if m.alt { 0.1 } else if m.command { 10. } else { 1. } }

/// Convert a wheel delta (in points) into degrees for the two axes.
/// Vertical wheel moves tilt; a horizontal wheel or Ctrl + vertical wheel moves pan.
pub fn wheel_degrees(delta: Vec2, step: f32, m: Modifiers) -> (f32, f32) {
    let k = step * modifier_scale(m) / NOTCH;
    if m.ctrl && !m.command { (delta.y * k, delta.x * k) } else { (delta.x * k, delta.y * k) }
}

/// 16-bit DMX value of a position in degrees, with its coarse and fine bytes.
pub fn dmx16(value: f32, range: f32) -> (u16, u8, u8) {
    let half = range.max(1.) / 2.;
    let v = (((value.clamp(-half, half) + half) / range.max(1.)) * 65535.).round() as u16;
    (v, (v >> 8) as u8, (v & 255) as u8)
}

/// Take the scroll over a hovered widget so the panel doesn't scroll, and return it in points.
fn take_wheel(ui: &Ui, res: &Response) -> Vec2 {
    if !res.hovered() { return Vec2::ZERO }
    ui.ctx().input_mut(|i| {
        let d = i.raw_scroll_delta;
        i.raw_scroll_delta = Vec2::ZERO;
        i.smooth_scroll_delta = Vec2::ZERO;
        d
    })
}


/// Optional live movement-FX preview overlay on the 2D position pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxPadPreview {
    pub fx: usize,
    pub size: f32,
    pub angle_deg: f32,
    pub phase: f32,
}

impl FxPadPreview {
    /// Returns `true` when `self.fx` is a 2D pan/tilt movement effect with a trajectory.
    pub fn is_movement_fx(&self) -> bool {
        matches!(self.fx, 1..=5 | 16..=24 | 26)
    }
}

/// Draw the controls for one fixture's position. `others` are the other selected fixtures'
/// positions (sorted left-to-right), drawn so the person sees and transforms the whole spread.
#[allow(dead_code)]
pub fn position_pad(ui: &mut Ui, pan: f32, tilt: f32, pan_range: f32, tilt_range: f32, others: &[(f32, f32)]) -> PositionEdit {
    position_pad_with_fx(ui, pan, tilt, pan_range, tilt_range, others, None)
}

/// Draw the 2D position pad with an optional live movement-FX trajectory overlay and moving phase dot.
/// Dragging on the pad while an FX is active shifts the base `(pan, tilt)` center live without
/// stopping or resetting the running FX.
pub fn position_pad_with_fx(
    ui: &mut Ui,
    pan: f32,
    tilt: f32,
    pan_range: f32,
    tilt_range: f32,
    others: &[(f32, f32)],
    fx_preview: Option<FxPadPreview>,
) -> PositionEdit {
    let mut out = PositionEdit::default();
    let hp = (pan_range / 2.).max(1.);
    let ht = (tilt_range / 2.).max(1.);
    let step_id = ui.id().with("position_step");
    let mode_id = ui.id().with("position_mode");
    let lock_id = ui.id().with("position_axis_lock");
    let mut step: f32 = ui.data_mut(|d| *d.get_persisted_mut_or(step_id, 1.0f32));
    let mut mode: PositionMode = ui.data_mut(|d| *d.get_persisted_mut_or(mode_id, PositionMode::Relative));
    let mut lock: u8 = ui.data_mut(|d| *d.get_persisted_mut_or(lock_id, 0u8)); // 0=XY, 1=Pan, 2=Tilt
    let multi = !others.is_empty();
    let eff_mode = if multi { mode } else { PositionMode::Absolute };
    out.mode = eff_mode;
    let mods = ui.input(|i| i.modifiers);

    // Compact multi-fixture transform & axis-lock bar (Apple HIG segmented controls).
    if multi {
        crate::ui_kit::segmented(
            ui,
            "pt_mode",
            &mut mode,
            &[
                (PositionMode::Relative, "Rel", "Shift all selected keeping their spread"),
                (PositionMode::Mirror, "Sym", "Mirror pan symmetrically left/right"),
                (PositionMode::Fan, "Fan", "Spread fixtures out or in across selection"),
                (PositionMode::Absolute, "Abs", "Move all selected fixtures to the same target"),
            ],
        );
        ui.add_space(3.);
    }
    crate::ui_kit::segmented(
        ui,
        "pt_lock",
        &mut lock,
        &[
            (0u8, "XY", "Free 2D movement"),
            (1u8, "Pan", "Lock Tilt (Pan only)"),
            (2u8, "Tilt", "Lock Pan (Tilt only)"),
        ],
    );
    out.mode = if multi { mode } else { PositionMode::Absolute };
    ui.add_space(3.);

    let pan_mixed = others.iter().any(|(a, _)| (a - pan).abs() > 0.05);
    let tilt_mixed = others.iter().any(|(_, b)| (b - tilt).abs() > 0.05);

    // Numeric rows: drag (relative when multi & !Abs), type (axis-only), or scroll one axis independently.
    for (axis, label, value, half, mixed) in [(0, "Pan", pan, hp, pan_mixed), (1, "Tilt", tilt, ht, tilt_mixed)] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.).color(MUTED));
            if mixed {
                ui.label(RichText::new("fan").size(9.5).color(ACCENT_HI));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (_, coarse, fine) = dmx16(value, half * 2.);
                ui.label(RichText::new(format!("DMX {coarse:3} · {fine:3}")).monospace().size(10.).color(MUTED));
                let mut v = value;
                let r = ui.add(DragValue::new(&mut v).speed(0.05).range(-half..=half).fixed_decimals(2).suffix("°"))
                    .on_hover_text("Drag, type, or scroll to adjust this axis independently. Option = fine, Command = coarse.");
                let wheel = take_wheel(ui, &r);
                let notch = (wheel.y + wheel.x) * step * modifier_scale(mods) / NOTCH;
                if r.changed() {
                    if multi && eff_mode != PositionMode::Absolute && r.dragged() {
                        if axis == 0 { out.d_pan += v - value; } else { out.d_tilt += v - value; }
                    } else if axis == 0 {
                        out.pan = Some(v);
                    } else {
                        out.tilt = Some(v);
                    }
                } else if notch != 0. {
                    if axis == 0 { out.d_pan += notch } else { out.d_tilt += notch }
                }
            });
        });
    }
    ui.add_space(4.);

    // Layout: pad with a vertical tilt ruler on its right and a horizontal pan ruler beneath.
    let ruler = 20.;
    let full = ui.available_width().max(120.);
    let pad_w = full - ruler - 4.;
    let pad_h = (pad_w * tilt_range.max(1.) / pan_range.max(1.)).clamp(96., 200.);
    let (area, _) = ui.allocate_exact_size(vec2(full, pad_h + ruler + 4.), Sense::hover());
    let pad = Rect::from_min_size(area.min, vec2(pad_w, pad_h));
    let tilt_bar = Rect::from_min_size(pos2(pad.right() + 4., pad.top()), vec2(ruler, pad_h));
    let pan_bar = Rect::from_min_size(pos2(pad.left(), pad.bottom() + 4.), vec2(pad_w, ruler));
    let to_screen = |p: f32, t: f32| pos2(pad.left() + (p + hp) / (2. * hp) * pad.width(), pad.top() + (ht - t) / (2. * ht) * pad.height());
    let from_screen = |s: Pos2| (((s.x - pad.left()) / pad.width() * 2. * hp - hp).clamp(-hp, hp), (ht - (s.y - pad.top()) / pad.height() * 2. * ht).clamp(-ht, ht));

    let active_fx = fx_preview.filter(|f| f.is_movement_fx());
    let pad_tip = if active_fx.is_some() {
        "Drag to shift FX center live without stopping FX  ·  Shift-drag locks to X/Y axis  ·  Option-drag for fine\nWheel: tilt  ·  Ctrl-wheel: pan  ·  Double-click: centre"
    } else {
        "Drag to move  ·  Shift-drag locks to X/Y axis  ·  Option-drag for fine\nWheel: tilt  ·  Ctrl-wheel: pan  ·  Double-click: centre"
    };
    let res = ui.interact(pad, ui.id().with("pt_pad"), Sense::click_and_drag())
        .on_hover_text(pad_tip);
    let pan_res = ui.interact(pan_bar, ui.id().with("pt_pan_bar"), Sense::click_and_drag()).on_hover_text("Pan only: drag smoothly or scroll (tilt unchanged)");
    let tilt_res = ui.interact(tilt_bar, ui.id().with("pt_tilt_bar"), Sense::click_and_drag()).on_hover_text("Tilt only: drag smoothly or scroll (pan unchanged)");

    // Pad interaction: keep spread intact when multi-selected in Rel/Sym/Fan!
    let abs_pad_edit = !multi || eff_mode == PositionMode::Absolute;
    if res.double_clicked() {
        if lock != 2 { out.pan = Some(0.); }
        if lock != 1 { out.tilt = Some(0.); }
    } else if res.clicked() && abs_pad_edit {
        if let Some(p) = res.interact_pointer_pos() {
            let (a, b) = from_screen(p);
            if lock != 2 { out.pan = Some(a); }
            if lock != 1 { out.tilt = Some(b); }
        }
    } else if abs_pad_edit && res.drag_started() && !mods.alt {
        if let Some(p) = res.interact_pointer_pos() {
            let (a, b) = from_screen(p);
            if lock != 2 { out.pan = Some(a); }
            if lock != 1 { out.tilt = Some(b); }
        }
    } else if res.dragged() {
        let mut d = res.drag_delta();
        if mods.shift {
            if d.x.abs() >= d.y.abs() { d.y = 0.; } else { d.x = 0.; }
        }
        let k = if mods.alt { 0.1 } else { 1. };
        if lock != 2 { out.d_pan += d.x / pad.width() * 2. * hp * k; }
        if lock != 1 { out.d_tilt -= d.y / pad.height() * 2. * ht * k; }
    }
    let (wp, wt) = wheel_degrees(take_wheel(ui, &res), step, mods);
    if lock != 2 { out.d_pan += wp; }
    if lock != 1 { out.d_tilt += wt; }

    // Single-axis rulers: strictly touch ONLY their own axis, never touching the other!
    for (axis, r, rect) in [(0, &pan_res, pan_bar), (1, &tilt_res, tilt_bar)] {
        let k = if mods.alt { 0.1 } else { 1. };
        if r.double_clicked() {
            if axis == 0 { out.pan = Some(0.) } else { out.tilt = Some(0.) }
        } else if abs_pad_edit && (r.clicked() || (r.drag_started() && !mods.alt)) {
            if let Some(p) = r.interact_pointer_pos() {
                if axis == 0 { out.pan = Some((((p.x - rect.left()) / rect.width()) * 2. * hp - hp).clamp(-hp, hp)) }
                else { out.tilt = Some((ht - (p.y - rect.top()) / rect.height() * 2. * ht).clamp(-ht, ht)) }
            }
        } else if r.dragged() {
            let d = r.drag_delta();
            if axis == 0 { out.d_pan += d.x / rect.width() * 2. * hp * k } else { out.d_tilt -= d.y / rect.height() * 2. * ht * k }
        }
        let w = take_wheel(ui, r);
        let n = (w.y + w.x) * step * modifier_scale(mods) / NOTCH;
        if axis == 0 { out.d_pan += n } else { out.d_tilt += n }
    }

    // Nudge & multi-fixture alignment buttons (drawn below after painting uses initial `out`? Let's put align check nicely cleanly before preview!)
    let mut do_nudge_dp = 0.;
    let mut do_nudge_dt = 0.;
    let mut do_center = false;
    let mut do_align_p = false;
    let mut do_align_t = false;
    let mut do_flip = false;

    // Preview where the lead marker will land so it follows the pointer this same frame.
    let shown_pan = (out.pan.unwrap_or(pan) + out.d_pan).clamp(-hp, hp);
    let shown_tilt = (out.tilt.unwrap_or(tilt) + out.d_tilt).clamp(-ht, ht);

    // Painting: Precision XY Encoder Scope (Anodized Studio Pro).
    let p = ui.painter();
    let active = res.dragged() || res.hovered();
    let pad_cr = CornerRadius::same(7);

    // Calibrated matte dark scope well.
    p.rect_filled(pad, pad_cr, SUNK);

    let pad_clip = p.with_clip_rect(pad.shrink(1.0));
    // Grid: pan every 45° (bold at 90°), tilt every 15° (bold at 45°).
    let mut g = -hp;
    while g <= hp + 0.01 {
        let x = to_screen(g, 0.).x;
        let major = (g.round() as i32) % 90 == 0;
        pad_clip.line_segment(
            [pos2(x, pad.top()), pos2(x, pad.bottom())],
            Stroke::new(1.0_f32, if major { EDGE } else { EDGE.gamma_multiply_u8(110) }),
        );
        g += 45.;
    }
    let mut g = -ht;
    while g <= ht + 0.01 {
        let y = to_screen(0., g).y;
        let major = (g.round() as i32) % 45 == 0;
        pad_clip.line_segment(
            [pos2(pad.left(), y), pos2(pad.right(), y)],
            Stroke::new(1.0_f32, if major { EDGE } else { EDGE.gamma_multiply_u8(110) }),
        );
        g += 15.;
    }

    // Calibrated dark technical crosshairs + 50% & 25% rings around (0°, 0°).
    let c = to_screen(0., 0.);
    pad_clip.line_segment([pos2(c.x, pad.top()), pos2(c.x, pad.bottom())], Stroke::new(1.0_f32, EDGE_HI));
    pad_clip.line_segment([pos2(pad.left(), c.y), pos2(pad.right(), c.y)], Stroke::new(1.0_f32, EDGE_HI));
    let ring_r = (pad.width().min(pad.height()) * 0.28).max(16.0);
    pad_clip.circle_stroke(c, ring_r, Stroke::new(1.0_f32, EDGE_HI.gamma_multiply_u8(150)));
    pad_clip.circle_stroke(c, ring_r * 0.5, Stroke::new(0.75_f32, EDGE));
    pad_clip.text(
        pos2(c.x + ring_r * 0.72, c.y - ring_r * 0.72),
        Align2::LEFT_BOTTOM,
        "50%",
        FontId::monospace(8.0),
        MUTED.gamma_multiply_u8(150),
    );

    pad_clip.text(pad.left_top() + vec2(6., 4.), Align2::LEFT_TOP, format!("+{:.0}° tilt", ht), FontId::proportional(9.), MUTED);
    pad_clip.text(pad.left_bottom() + vec2(6., -4.), Align2::LEFT_BOTTOM, format!("−{:.0}°", hp), FontId::proportional(9.), MUTED);
    pad_clip.text(pad.right_bottom() + vec2(-6., -4.), Align2::RIGHT_BOTTOM, format!("+{:.0}° pan", hp), FontId::proportional(9.), MUTED);

    let total = others.len() + 1;
    for (idx, (a, b)) in others.iter().enumerate() {
        let slot = idx + 1;
        let (pk, tk) = match eff_mode {
            PositionMode::Relative | PositionMode::Absolute => (1., 1.),
            PositionMode::Mirror => {
                if total % 2 == 1 && slot == total / 2 { (0., 1.) }
                else if slot < total / 2 { (1., 1.) }
                else { (-1., 1.) }
            }
            PositionMode::Fan => {
                let f = (slot as f32 / (total - 1).max(1) as f32) * 2. - 1.;
                (f, f)
            }
        };
        let pa = (out.pan.unwrap_or(*a) + out.d_pan * pk).clamp(-hp, hp);
        let pb = (out.tilt.unwrap_or(*b) + out.d_tilt * tk).clamp(-ht, ht);
        let op = to_screen(pa, pb);
        pad_clip.circle_filled(op, 5.0, ACCENT.gamma_multiply_u8(42));
        pad_clip.circle_filled(op, 3.0, ACCENT_HI);
    }

    let m = to_screen(shown_pan, shown_tilt);
    let guide = Stroke::new(1.0_f32, INFO.gamma_multiply_u8(85));
    pad_clip.line_segment([pos2(m.x, pad.top()), pos2(m.x, pad.bottom())], guide);
    pad_clip.line_segment([pos2(pad.left(), m.y), pos2(pad.right(), m.y)], guide);

    // Luminous movement-FX trajectory curve + glowing animated phase bead.
    if let Some(fxp) = active_fx {
        let samples = 48usize;
        let mut pts = Vec::with_capacity(samples + 1);
        for i in 0..=samples {
            let f = (i as f32) / (samples as f32);
            if let Some((dx, dy)) = crate::model::fx_trajectory_point(fxp.fx, f, 0, 1, fxp.size, 1.0, fxp.angle_deg) {
                pts.push(to_screen((shown_pan + dx).clamp(-hp, hp), (shown_tilt + dy).clamp(-ht, ht)));
            }
        }
        if pts.len() >= 2 {
            pad_clip.add(Shape::line(pts.clone(), Stroke::new(5.5_f32, INFO.gamma_multiply_u8(30))));
            pad_clip.add(Shape::line(pts.clone(), Stroke::new(3.0_f32, INFO.gamma_multiply_u8(65))));
            pad_clip.add(Shape::line(pts, Stroke::new(1.75_f32, INFO.gamma_multiply_u8(230))));
        }
        if let Some((dx, dy)) = crate::model::fx_trajectory_point(fxp.fx, fxp.phase, 0, 1, fxp.size, 1.0, fxp.angle_deg) {
            let dot = to_screen((shown_pan + dx).clamp(-hp, hp), (shown_tilt + dy).clamp(-ht, ht));
            pad_clip.circle_filled(dot, 8.0, ACCENT.gamma_multiply_u8(48));
            pad_clip.circle_filled(dot, 4.0, ACCENT_HI);
            pad_clip.circle_filled(dot, 1.5, INK);
        }
        pad_clip.text(
            pad.right_top() + vec2(-6., 4.),
            Align2::RIGHT_TOP,
            "FX LIVE",
            FontId::monospace(8.5),
            ACCENT_HI,
        );
    }

    // Crisp calibrated crosshair target reticle for the current (pan, tilt) dot.
    let ret_r = if active { 8.0 } else { 6.5 };
    let ret_col = if active { ACCENT_HI } else { INFO };
    pad_clip.circle_filled(m, ret_r + 3.5, ret_col.gamma_multiply_u8(if active { 40 } else { 26 }));
    pad_clip.circle_filled(m, ret_r, SUNK.gamma_multiply_u8(190));
    pad_clip.circle_stroke(m, ret_r, Stroke::new(1.75_f32, ret_col));
    let tick_in = ret_r - 2.0;
    let tick_out = ret_r + 3.0;
    pad_clip.line_segment([pos2(m.x - tick_out, m.y), pos2(m.x - tick_in, m.y)], Stroke::new(1.2_f32, ret_col));
    pad_clip.line_segment([pos2(m.x + tick_in, m.y), pos2(m.x + tick_out, m.y)], Stroke::new(1.2_f32, ret_col));
    pad_clip.line_segment([pos2(m.x, m.y - tick_out), pos2(m.x, m.y - tick_in)], Stroke::new(1.2_f32, ret_col));
    pad_clip.line_segment([pos2(m.x, m.y + tick_in), pos2(m.x, m.y + tick_out)], Stroke::new(1.2_f32, ret_col));
    pad_clip.circle_filled(m, 2.0, INK);

    if let Some(h) = res.hover_pos().filter(|_| !res.dragged()) {
        let (a, b) = from_screen(h);
        p.text(h + vec2(10., -10.), Align2::LEFT_BOTTOM, format!("{:.1}°, {:.1}°", a, b), FontId::monospace(10.), INK);
    }
    p.rect_stroke(pad, pad_cr, Stroke::new(1.0_f32, if active { INFO } else { EDGE }), StrokeKind::Inside);

    // Rulers with fine ticks around the current value.
    let ruler_cr = CornerRadius::same(5);
    for (axis, rect, value, half, hot) in [(0, pan_bar, shown_pan, hp, pan_res.hovered() || pan_res.dragged()), (1, tilt_bar, shown_tilt, ht, tilt_res.hovered() || tilt_res.dragged())] {
        p.rect_filled(rect, ruler_cr, CARD);
        let mut t = -half;
        while t <= half + 0.01 {
            let f = (t + half) / (2. * half);
            let big = (t.round() as i32) % 90 == 0;
            let len = if big { 8. } else { 4. };
            if axis == 0 { let x = rect.left() + f * rect.width(); p.line_segment([pos2(x, rect.bottom() - 1.), pos2(x, rect.bottom() - len)], Stroke::new(1.0_f32, MUTED.gamma_multiply_u8(150))); }
            else { let y = rect.bottom() - f * rect.height(); p.line_segment([pos2(rect.right() - 1., y), pos2(rect.right() - len, y)], Stroke::new(1.0_f32, MUTED.gamma_multiply_u8(150))); }
            t += 15.;
        }
        let f = (value + half) / (2. * half);
        if axis == 0 {
            let x = rect.left() + f * rect.width();
            p.rect_filled(Rect::from_min_max(pos2(rect.left() + 2., rect.top() + 2.), pos2(x, rect.top() + 5.)), RADIUS, INFO.gamma_multiply_u8(140));
            p.line_segment([pos2(x, rect.top() + 1.), pos2(x, rect.bottom() - 1.)], Stroke::new(2.0_f32, INFO));
            let badge = Rect::from_min_size(pos2(rect.left() + 3., rect.top() + 6.), vec2(24., 11.));
            p.rect_filled(badge, RADIUS, PANEL.gamma_multiply_u8(215));
            p.text(badge.center(), Align2::CENTER_CENTER, "PAN", FontId::proportional(8.), MUTED);
        } else {
            let y = rect.bottom() - f * rect.height();
            p.rect_filled(Rect::from_min_max(pos2(rect.left() + 3., y), pos2(rect.left() + 7., rect.bottom() - 2.)), RADIUS, INFO.gamma_multiply_u8(140));
            p.line_segment([pos2(rect.left() + 1., y), pos2(rect.right() - 1., y)], Stroke::new(2.0_f32, INFO));
        }
        p.rect_stroke(rect, ruler_cr, Stroke::new(1.0_f32, if hot { INFO } else { EDGE }), StrokeKind::Inside);
    }

    // Nudge buttons, wheel step, and multi-fixture Align/Flip helpers.
    ui.add_space(3.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3., 4.);
        let k = step * modifier_scale(mods);
        let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
        for (label, dp, dt, tip) in [("◀", -1., 0., "Pan left"), ("▶", 1., 0., "Pan right"), ("▼", 0., -1., "Tilt down"), ("▲", 0., 1., "Tilt up")] {
            if ui.add(Button::new(label).corner_radius(cr).min_size(vec2(26., 24.))).on_hover_text(format!("{tip} {:.2}°  (Option = fine, Command = coarse)", k)).clicked() {
                do_nudge_dp += dp * k; do_nudge_dt += dt * k;
            }
        }
        ui.add_space(2.);
        ComboBox::from_id_salt("pt_step").width(60.).selected_text(format!("{}°", step)).show_ui(ui, |ui| {
            for s in STEPS { ui.selectable_value(&mut step, s, format!("{s}° per step")); }
        }).response.on_hover_text("How far one wheel notch or arrow press moves");
        if crate::ui_kit::button(ui, "Centre", crate::ui_kit::Prominence::Secondary).on_hover_text("Pan 0°, tilt 0°").clicked() { do_center = true; }
        if multi {
            if crate::ui_kit::button(ui, "Align P", crate::ui_kit::Prominence::Secondary).on_hover_text("Match Pan across all selected without changing Tilt").clicked() { do_align_p = true; }
            if crate::ui_kit::button(ui, "Align T", crate::ui_kit::Prominence::Secondary).on_hover_text("Match Tilt across all selected without changing Pan").clicked() { do_align_t = true; }
            if crate::ui_kit::button(ui, "Flip", crate::ui_kit::Prominence::Secondary).on_hover_text("Flip head 180° to opposite pan/tilt wrap").clicked() { do_flip = true; }
        }
    });
    out.d_pan += do_nudge_dp;
    out.d_tilt += do_nudge_dt;
    if do_center { out.pan = Some(0.); out.tilt = Some(0.); }
    out.align_pan = do_align_p;
    out.align_tilt = do_align_t;
    out.flip = do_flip;

    small(ui, format!("Wheel {step}°/notch  ·  ⌥ ×0.1  ·  ⌘ ×10  ·  ⇧ axis lock"));
    ui.data_mut(|d| {
        d.insert_persisted(step_id, step);
        d.insert_persisted(mode_id, mode);
        d.insert_persisted(lock_id, lock);
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_notch_moves_one_step_and_modifiers_scale_it() {
        let none = Modifiers::NONE;
        assert_eq!(wheel_degrees(vec2(0., 50.), 1., none), (0., 1.));
        let (_, t) = wheel_degrees(vec2(0., 50.), 1., Modifiers { alt: true, ..none });
        assert!((t - 0.1).abs() < 1e-6);
        let (_, t) = wheel_degrees(vec2(0., -50.), 1., Modifiers { command: true, mac_cmd: true, ..none });
        assert!((t + 10.).abs() < 1e-5);
        assert_eq!(wheel_degrees(vec2(0., 50.), 0.5, Modifiers { ctrl: true, ..none }), (0.5, 0.));
        assert_eq!(wheel_degrees(vec2(50., 0.), 1., none), (1., 0.));
    }
    #[test]
    fn dmx16_maps_centre_and_ends() {
        assert_eq!(dmx16(-270., 540.), (0, 0, 0));
        assert_eq!(dmx16(270., 540.), (65535, 255, 255));
        assert_eq!(dmx16(0., 540.).1, 128);
    }
    #[test]
    fn fx_pad_preview_recognises_movement_fx_and_samples_48_points() {
        for fx in (1..=5).chain(16..=24) {
            let p = FxPadPreview { fx, size: 0.7, angle_deg: 20.0, phase: 0.25 };
            assert!(p.is_movement_fx(), "fx {fx} should be recognized as movement FX");
            let mut count = 0;
            for i in 0..48 {
                let f = i as f32 / 48.0;
                assert!(crate::model::fx_trajectory_point(p.fx, f, 0, 1, p.size, 1.0, p.angle_deg).is_some());
                count += 1;
            }
            assert_eq!(count, 48);
        }
        for fx in [0usize, 6, 7, 8, 15, 25] {
            let p = FxPadPreview { fx, size: 0.5, angle_deg: 0.0, phase: 0.0 };
            assert!(!p.is_movement_fx(), "fx {fx} should not be a movement FX");
        }
    }
}
