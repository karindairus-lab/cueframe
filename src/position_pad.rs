//! Visual pan/tilt control: a 2D position pad with single-axis rulers, nudge buttons and
//! mouse-wheel fine tuning. The pad only reports what the person asked for; the desk applies it.
use crate::style::*;
use eframe::egui::*;

/// What the person did with the position controls this frame.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct PositionEdit {
    /// Absolute pan in degrees (jump / typed value), applied to every selected fixture.
    pub pan: Option<f32>,
    /// Absolute tilt in degrees.
    pub tilt: Option<f32>,
    /// Relative pan change in degrees, applied to each selected fixture keeping their spread.
    pub d_pan: f32,
    /// Relative tilt change in degrees.
    pub d_tilt: f32,
}
impl PositionEdit {
    pub fn changed(&self) -> bool { self.pan.is_some() || self.tilt.is_some() || self.d_pan != 0. || self.d_tilt != 0. }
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


/// Draw the controls for one fixture's position. `others` are the other selected fixtures'
/// positions, drawn as faint dots so the person sees the group's spread.
pub fn position_pad(ui: &mut Ui, pan: f32, tilt: f32, pan_range: f32, tilt_range: f32, others: &[(f32, f32)]) -> PositionEdit {
    let mut out = PositionEdit::default();
    let hp = (pan_range / 2.).max(1.);
    let ht = (tilt_range / 2.).max(1.);
    let step_id = ui.id().with("position_step");
    let mut step: f32 = ui.data_mut(|d| *d.get_persisted_mut_or(step_id, 1.0f32));
    let mods = ui.input(|i| i.modifiers);

    // Numeric rows: drag, type, or scroll over them to change one axis.
    for (axis, label, value, half) in [(0, "Pan", pan, hp), (1, "Tilt", tilt, ht)] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(13.).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (_, coarse, fine) = dmx16(value, half * 2.);
                ui.label(RichText::new(format!("DMX {coarse:3} · {fine:3}")).monospace().size(10.).color(MUTED));
                let mut v = value;
                let r = ui.add(DragValue::new(&mut v).speed(0.05).range(-half..=half).fixed_decimals(2).suffix("°"))
                    .on_hover_text("Drag, type, or scroll the mouse wheel to adjust. Option = fine, Command = coarse.");
                let wheel = take_wheel(ui, &r);
                let notch = (wheel.y + wheel.x) * step * modifier_scale(mods) / NOTCH;
                if r.changed() { if axis == 0 { out.pan = Some(v) } else { out.tilt = Some(v) } }
                else if notch != 0. { if axis == 0 { out.d_pan += notch } else { out.d_tilt += notch } }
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

    let res = ui.interact(pad, ui.id().with("pt_pad"), Sense::click_and_drag())
        .on_hover_text("Drag to move  ·  Option-drag for fine moves\nWheel: tilt  ·  Ctrl-wheel or sideways scroll: pan\nOption = fine, Command = coarse  ·  Double-click: centre");
    let pan_res = ui.interact(pan_bar, ui.id().with("pt_pan_bar"), Sense::click_and_drag()).on_hover_text("Pan only: drag, click or scroll");
    let tilt_res = ui.interact(tilt_bar, ui.id().with("pt_tilt_bar"), Sense::click_and_drag()).on_hover_text("Tilt only: drag, click or scroll");

    // Pad interaction.
    if res.double_clicked() { out.pan = Some(0.); out.tilt = Some(0.); }
    else if res.clicked() { if let Some(p) = res.interact_pointer_pos() { let (a, b) = from_screen(p); out.pan = Some(a); out.tilt = Some(b); } }
    else if res.drag_started() && !mods.alt {
        if let Some(p) = res.interact_pointer_pos() { let (a, b) = from_screen(p); out.pan = Some(a); out.tilt = Some(b); }
    } else if res.dragged() {
        let d = res.drag_delta();
        let k = if mods.alt { 0.1 } else { 1. };
        out.d_pan += d.x / pad.width() * 2. * hp * k;
        out.d_tilt -= d.y / pad.height() * 2. * ht * k;
    }
    let (wp, wt) = wheel_degrees(take_wheel(ui, &res), step, mods);
    out.d_pan += wp; out.d_tilt += wt;

    // Single-axis rulers.
    for (axis, r, rect) in [(0, &pan_res, pan_bar), (1, &tilt_res, tilt_bar)] {
        let k = if mods.alt { 0.1 } else { 1. };
        if r.double_clicked() { if axis == 0 { out.pan = Some(0.) } else { out.tilt = Some(0.) } }
        else if r.clicked() || (r.drag_started() && !mods.alt) {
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

    // Preview where the edit will land so the marker follows the pointer this same frame.
    let shown_pan = (out.pan.unwrap_or(pan) + out.d_pan).clamp(-hp, hp);
    let shown_tilt = (out.tilt.unwrap_or(tilt) + out.d_tilt).clamp(-ht, ht);

    // Painting.
    let p = ui.painter();
    let active = res.dragged() || res.hovered();
    p.rect_filled(pad, 6., Color32::from_rgb(19, 21, 29));
    // Grid: pan every 45° (bold at 90°), tilt every 15° (bold at 45°).
    let mut g = -hp;
    while g <= hp + 0.01 {
        let x = to_screen(g, 0.).x;
        let major = (g.round() as i32) % 90 == 0;
        p.line_segment([pos2(x, pad.top()), pos2(x, pad.bottom())], Stroke::new(1.0_f32, if major { Color32::from_rgb(44, 48, 64) } else { Color32::from_rgb(30, 33, 44) }));
        g += 45.;
    }
    let mut g = -ht;
    while g <= ht + 0.01 {
        let y = to_screen(0., g).y;
        let major = (g.round() as i32) % 45 == 0;
        p.line_segment([pos2(pad.left(), y), pos2(pad.right(), y)], Stroke::new(1.0_f32, if major { Color32::from_rgb(44, 48, 64) } else { Color32::from_rgb(30, 33, 44) }));
        g += 15.;
    }
    let c = to_screen(0., 0.);
    p.line_segment([pos2(c.x, pad.top()), pos2(c.x, pad.bottom())], Stroke::new(1.2_f32, Color32::from_rgb(70, 76, 102)));
    p.line_segment([pos2(pad.left(), c.y), pos2(pad.right(), c.y)], Stroke::new(1.2_f32, Color32::from_rgb(70, 76, 102)));
    p.text(pad.left_top() + vec2(5., 4.), Align2::LEFT_TOP, format!("+{:.0}° tilt", ht), FontId::proportional(9.), MUTED);
    p.text(pad.left_bottom() + vec2(5., -4.), Align2::LEFT_BOTTOM, format!("−{:.0}°", hp), FontId::proportional(9.), MUTED);
    p.text(pad.right_bottom() + vec2(-5., -4.), Align2::RIGHT_BOTTOM, format!("+{:.0}° pan", hp), FontId::proportional(9.), MUTED);
    for (a, b) in others { p.circle_filled(to_screen(*a, *b), 3., Color32::from_rgba_unmultiplied(160, 120, 250, 150)); }
    let m = to_screen(shown_pan, shown_tilt);
    let guide = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(77, 223, 221, 90));
    p.line_segment([pos2(m.x, pad.top()), pos2(m.x, pad.bottom())], guide);
    p.line_segment([pos2(pad.left(), m.y), pos2(pad.right(), m.y)], guide);
    p.circle_filled(m, if active { 7. } else { 6. }, Color32::from_rgba_unmultiplied(77, 223, 221, 60));
    p.circle_stroke(m, 6., Stroke::new(2.0_f32, TEAL));
    p.circle_filled(m, 2., Color32::WHITE);
    if let Some(h) = res.hover_pos().filter(|_| !res.dragged()) {
        let (a, b) = from_screen(h);
        p.text(h + vec2(10., -10.), Align2::LEFT_BOTTOM, format!("{:.1}°, {:.1}°", a, b), FontId::monospace(10.), INK);
    }
    p.rect_stroke(pad, 6., Stroke::new(1.0_f32, if active { TEAL } else { EDGE }), StrokeKind::Inside);

    // Rulers with fine ticks around the current value.
    for (axis, rect, value, half, hot) in [(0, pan_bar, shown_pan, hp, pan_res.hovered() || pan_res.dragged()), (1, tilt_bar, shown_tilt, ht, tilt_res.hovered() || tilt_res.dragged())] {
        p.rect_filled(rect, 4., Color32::from_rgb(24, 26, 36));
        let mut t = -half;
        while t <= half + 0.01 {
            let f = (t + half) / (2. * half);
            let big = (t.round() as i32) % 90 == 0;
            let len = if big { 8. } else { 4. };
            if axis == 0 { let x = rect.left() + f * rect.width(); p.line_segment([pos2(x, rect.bottom()), pos2(x, rect.bottom() - len)], Stroke::new(1.0_f32, MUTED)); }
            else { let y = rect.bottom() - f * rect.height(); p.line_segment([pos2(rect.right(), y), pos2(rect.right() - len, y)], Stroke::new(1.0_f32, MUTED)); }
            t += 15.;
        }
        let f = (value + half) / (2. * half);
        if axis == 0 {
            let x = rect.left() + f * rect.width();
            p.rect_filled(Rect::from_min_max(pos2(rect.left(), rect.top() + 3.), pos2(x, rect.top() + 7.)), 2., Color32::from_rgba_unmultiplied(77, 223, 221, 120));
            p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(2.0_f32, TEAL));
            p.text(pos2(rect.center().x, rect.bottom() - 2.), Align2::CENTER_BOTTOM, "PAN", FontId::proportional(8.), MUTED);
        } else {
            let y = rect.bottom() - f * rect.height();
            p.rect_filled(Rect::from_min_max(pos2(rect.left() + 3., y), pos2(rect.left() + 7., rect.bottom())), 2., Color32::from_rgba_unmultiplied(77, 223, 221, 120));
            p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(2.0_f32, TEAL));
        }
        p.rect_stroke(rect, 4., Stroke::new(1.0_f32, if hot { TEAL } else { EDGE }), StrokeKind::Inside);
    }

    // Nudge buttons and wheel step.
    ui.add_space(3.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let k = step * modifier_scale(mods);
        for (label, dp, dt, tip) in [("◀", -1., 0., "Pan left"), ("▶", 1., 0., "Pan right"), ("▼", 0., -1., "Tilt down"), ("▲", 0., 1., "Tilt up")] {
            if ui.add(Button::new(label).min_size(vec2(26., 22.))).on_hover_text(format!("{tip} {:.2}°  (Option = fine, Command = coarse)", k)).clicked() {
                out.d_pan += dp * k; out.d_tilt += dt * k;
            }
        }
        ui.add_space(4.);
        ComboBox::from_id_salt("pt_step").width(66.).selected_text(format!("{}°", step)).show_ui(ui, |ui| {
            for s in STEPS { ui.selectable_value(&mut step, s, format!("{s}° per step")); }
        }).response.on_hover_text("How far one wheel notch or arrow press moves");
        if ui.button("Centre").on_hover_text("Pan 0°, tilt 0°").clicked() { out.pan = Some(0.); out.tilt = Some(0.); }
    });
    small(ui, format!("Wheel {step}°/notch  ·  ⌥ ×0.1  ·  ⌘ ×10  ·  ⌃ wheel = pan"));
    ui.data_mut(|d| d.insert_persisted(step_id, step));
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
}
