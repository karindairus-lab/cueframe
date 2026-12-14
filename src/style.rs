use eframe::egui::{self, *};
// Interface chrome only: lamp, scene and stage render colours live with their data.
pub const BG: Color32 = Color32::from_rgb(16, 14, 11);
pub const PANEL: Color32 = Color32::from_rgb(19, 21, 25);
pub const CARD: Color32 = Color32::from_rgb(24, 27, 32);
/// A button or tile at rest.
pub const LIFT: Color32 = Color32::from_rgb(35, 40, 49);
pub const HOVER: Color32 = Color32::from_rgb(43, 48, 57);
/// Wells that sit below the panels: tracks, bars, pads.
pub const SUNK: Color32 = Color32::from_rgb(9, 10, 12);
pub const EDGE: Color32 = Color32::from_rgb(51, 58, 69);
pub const EDGE_HI: Color32 = Color32::from_rgb(68, 75, 88);
pub const INK: Color32 = Color32::from_rgb(242, 244, 248);
pub const MUTED: Color32 = Color32::from_rgb(174, 182, 196);
/// Selection and primary actions. Text on it is `ON_ACCENT`.
pub const ACCENT: Color32 = Color32::from_rgb(245, 165, 36);
pub const ACCENT_HI: Color32 = Color32::from_rgb(255, 198, 90);
pub const ACCENT_TINT: Color32 = Color32::from_rgb(48, 35, 12);
pub const ACCENT_EDGE: Color32 = Color32::from_rgb(144, 102, 28);
pub const ON_ACCENT: Color32 = Color32::from_rgb(26, 18, 6);
/// Programmer values and timecode.
pub const INFO: Color32 = Color32::from_rgb(91, 200, 232);
pub const INFO_TINT: Color32 = Color32::from_rgb(15, 42, 51);
/// Output running, all well.
pub const OK: Color32 = Color32::from_rgb(95, 203, 130);
pub const OK_TINT: Color32 = Color32::from_rgb(20, 40, 27);
pub const OK_EDGE: Color32 = Color32::from_rgb(60, 138, 88);
/// Warnings. Pair with text or an icon.
pub const WARN: Color32 = Color32::from_rgb(255, 138, 76);
pub const WARN_TINT: Color32 = Color32::from_rgb(51, 32, 15);
/// Errors and blackout. `ALERT_FILL` carries white text.
pub const ALERT: Color32 = Color32::from_rgb(242, 102, 108);
pub const ALERT_FILL: Color32 = Color32::from_rgb(168, 50, 58);
pub const RADIUS: u8 = 6;

pub fn color(c: [u8; 3]) -> Color32 { Color32::from_rgb(c[0], c[1], c[2]) }

pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    #[cfg(target_os = "macos")]
    if let Ok(data) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
        fonts.font_data.insert("System UI".into(), std::sync::Arc::new(FontData::from_owned(data)));
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "System UI".into());
    }
    ctx.set_fonts(fonts);
    let mut s = (*ctx.style()).clone();
    s.visuals = Visuals::dark();
    s.visuals.panel_fill = BG;
    s.visuals.window_fill = PANEL;
    s.visuals.extreme_bg_color = BG;
    s.visuals.faint_bg_color = LIFT;
    s.visuals.override_text_color = Some(INK);
    // Every widget label is drawn in INK (see above), so state fills behind text stay dark.
    // Selected text gets this fill and no stroke, so it also has to stand out from the field.
    s.visuals.selection.bg_fill = ACCENT_EDGE;
    s.visuals.selection.stroke = Stroke::new(1_f32, ACCENT);
    s.visuals.text_cursor.stroke.color = ACCENT_HI;
    s.visuals.warn_fg_color = WARN;
    s.visuals.error_fg_color = ALERT;
    s.visuals.widgets.inactive.bg_fill = LIFT;
    s.visuals.widgets.inactive.weak_bg_fill = LIFT;
    s.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, EDGE);
    s.visuals.widgets.hovered.bg_fill = HOVER;
    s.visuals.widgets.hovered.weak_bg_fill = HOVER;
    s.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, EDGE_HI);
    // `bg_fill` is the slider handle and checkbox box (white mark on top); `weak_bg_fill` sits behind text.
    s.visuals.widgets.active.bg_fill = ACCENT_EDGE;
    s.visuals.widgets.active.weak_bg_fill = ACCENT_TINT;
    s.visuals.widgets.active.bg_stroke = Stroke::new(1_f32, ACCENT);
    s.visuals.widgets.open.bg_fill = LIFT;
    s.visuals.widgets.open.weak_bg_fill = LIFT;
    s.visuals.widgets.open.bg_stroke = Stroke::new(1_f32, EDGE_HI);
    s.visuals.widgets.noninteractive.bg_fill = PANEL;
    s.visuals.widgets.noninteractive.weak_bg_fill = PANEL;
    s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    let w = &mut s.visuals.widgets;
    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = CornerRadius::same(RADIUS);
    }
    s.visuals.window_stroke = Stroke::new(1_f32, EDGE);
    s.visuals.window_corner_radius = CornerRadius::same(RADIUS);
    s.visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    s.spacing.item_spacing = vec2(7., 7.);
    s.spacing.button_padding = vec2(10., 6.);
    s.spacing.slider_width = 115.;
    for (ty, size) in [(TextStyle::Body, 14.), (TextStyle::Button, 13.), (TextStyle::Small, 11.), (TextStyle::Heading, 22.)] {
        s.text_styles.insert(ty, FontId::proportional(size));
    }
    ctx.set_style(s);
}

pub fn panel(c: Color32, m: i8) -> Frame { Frame::new().fill(c).inner_margin(Margin::same(m)) }

#[allow(dead_code)]
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(CornerRadius::same(crate::ui_kit::HIG_CARD_RADIUS as u8))
        .inner_margin(Margin::same(11))
        .show(ui, add_contents)
}

pub fn heading(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).size(20.).strong().color(INK)); }
pub fn small(ui: &mut Ui, s: impl Into<String>) { ui.label(RichText::new(s).size(12.).color(MUTED)); }
pub fn cap(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).size(10.5).strong().color(MUTED)); }

/// The filled button of a main action.
pub fn accent_button(s: &str) -> Button<'static> {
    Button::new(RichText::new(s).strong().color(ON_ACCENT)).fill(ACCENT).stroke(Stroke::new(1_f32, ACCENT_HI)).corner_radius(RADIUS)
}

pub fn primary(ui: &mut Ui, s: &str) -> Response {
    ui.add(accent_button(s).min_size(vec2(0., 28.)))
}

pub fn pill(ui: &mut Ui, s: &str, on: bool) -> Response {
    ui.add(
        Button::new(RichText::new(s).size(12.).color(if on { ACCENT_HI } else { MUTED }))
            .fill(if on { ACCENT_TINT } else { Color32::TRANSPARENT })
            .stroke(Stroke::new(1_f32, if on { ACCENT_EDGE } else { EDGE }))
            .corner_radius(RADIUS)
            .min_size(vec2(0., 25.)),
    )
}

pub fn badge(ui: &mut Ui, dot: Color32, s: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let (r, _) = ui.allocate_exact_size(vec2(7., 10.), Sense::hover());
        ui.painter().circle_filled(r.center(), 3., dot);
        small(ui, s);
    });
}

pub fn fader_v(ui: &mut Ui, val: &mut f32, accent: Color32, height: f32) -> Response {
    let h = height.max(48.);
    let (rect, mut res) = ui.allocate_exact_size(vec2(28., h), Sense::click_and_drag());
    let pad = 8.0_f32;
    let track_top = rect.top() + pad;
    let track_bot = rect.bottom() - pad;
    let span = (track_bot - track_top).max(1.);
    if res.double_clicked() {
        *val = if *val > 0.5 { 0.0 } else { 1.0 };
        res.mark_changed();
    } else if res.dragged() || res.clicked() {
        if let Some(pos) = res.interact_pointer_pos() {
            let next = ((track_bot - pos.y) / span).clamp(0.0, 1.0);
            if (next - *val).abs() > 1e-4 {
                *val = next;
                res.mark_changed();
            }
        }
    }
    let v = val.clamp(0.0, 1.0);
    let hot = res.hovered() || res.dragged();
    let p = ui.painter();

    // Crisp 0/25/50/75/100% scale ticks on left & right (no outer 28xh box)
    for i in 0..=4 {
        let ty = track_bot - span * (i as f32 * 0.25);
        let len = if i % 2 == 0 { 4.5 } else { 2.5 };
        let col = MUTED.gamma_multiply_u8(if i % 2 == 0 { 65 } else { 38 });
        p.line_segment([pos2(rect.left() + 3.5, ty), pos2(rect.left() + 3.5 + len, ty)], Stroke::new(1_f32, col));
        p.line_segment([pos2(rect.right() - 3.5 - len, ty), pos2(rect.right() - 3.5, ty)], Stroke::new(1_f32, col));
    }

    // Narrow 4.5px recessed SUNK slot (1px EDGE stroke) + vivid accent level bar
    let cx = rect.center().x;
    let groove = Rect::from_min_max(pos2(cx - 2.25, track_top), pos2(cx + 2.25, track_bot));
    let groove_cr = CornerRadius::same(2);
    p.rect_filled(groove, groove_cr, SUNK);
    p.rect_stroke(groove, groove_cr, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
    let ky = track_bot - span * v;
    if v > 0.005 {
        let fill = Rect::from_min_max(pos2(cx - 2.25, ky), pos2(cx + 2.25, track_bot));
        p.rect_filled(fill, groove_cr, accent);
    }

    // Machined console fader cap (20x10, 3px chamfer, subtle y+2 drop shadow)
    let cap = Rect::from_center_size(pos2(cx, ky), vec2(20., 10.));
    let cap_cr = CornerRadius::same(3);
    p.rect_filled(cap.translate(vec2(0., 2.0)), cap_cr, Color32::from_black_alpha(72));
    let cap_fill = if res.dragged() {
        Color32::from_rgb(56, 62, 74)
    } else if res.hovered() {
        Color32::from_rgb(51, 56, 67)
    } else {
        Color32::from_rgb(46, 51, 61)
    };
    p.rect_filled(cap, cap_cr, cap_fill);
    p.rect_stroke(cap, cap_cr, Stroke::new(1_f32, if hot { accent } else { EDGE_HI }), StrokeKind::Inside);
    p.line_segment(
        [pos2(cap.left() + 3.0, ky), pos2(cap.right() - 3.0, ky)],
        Stroke::new(1.5_f32, INK),
    );
    res
}

pub fn icon(p: &Painter, center: Pos2, size: f32, name: &str, col: Color32) {
    let cv = |x: f32, y: f32| center + vec2(x - 8., y - 8.) * (size / 16.);
    let st = Stroke::new(if size >= 17. { 1.55_f32 } else { 1.25_f32 }, col);
    let line = |a: (f32, f32), b: (f32, f32)| { p.line_segment([cv(a.0, a.1), cv(b.0, b.1)], st); };
    let path = |coords: &[(f32, f32)]| { p.add(Shape::line(coords.iter().map(|a| cv(a.0, a.1)).collect(), st)); };
    match name {
        "3D Stage" | "Stage" | "Cube" => { path(&[(8., 1.), (14., 4.5), (14., 11.3), (8., 15.), (2., 11.3), (2., 4.5), (8., 1.)]); path(&[(2., 4.5), (8., 8.), (14., 4.5)]); line((8., 8.), (8., 15.)); }
        "Patch" => { for (x, y) in [(2., 2.), (9., 2.), (2., 9.), (9., 9.)] { p.rect_stroke(Rect::from_two_pos(cv(x, y), cv(x + 4.5, y + 4.5)), 1., st, StrokeKind::Middle); } }
        "Live" | "Program" => for (x, h) in [(3., 5.), (8., 10.), (13., 7.)] { line((x, 2.), (x, 14.)); line((x - 1.8, h), (x + 1.8, h)); p.circle_filled(cv(x, h), 1.8 * size / 16., col); },
        "Scenes" | "Looks" => { for (x, y) in [(2., 3.), (8., 6.)] { p.rect_stroke(Rect::from_min_size(cv(x, y), vec2(6.5, 7.) * (size / 16.)), 1., st, StrokeKind::Middle); } }
        "MIDI" => { p.rect_stroke(Rect::from_two_pos(cv(1., 4.), cv(15., 13.)), 1., st, StrokeKind::Middle); for x in [4.5, 8., 11.5] { line((x, 4.), (x, 11.)); } }
        "Cues" => { path(&[(2., 3.), (13., 3.), (13., 6.), (6., 6.), (6., 10.), (14., 10.)]); line((2., 13.), (9., 13.)); }
        "Pixels" => { for i in 0..3 { for j in 0..3 { p.rect_filled(Rect::from_center_size(cv(3. + i as f32 * 5., 3. + j as f32 * 5.), vec2(2.8, 2.8) * (size / 16.)), 0.5, col); } } }
        "Outputs" | "Output" => { line((2., 8.), (7., 8.)); path(&[(8., 2.), (8., 5.), (12., 5.)]); path(&[(8., 14.), (8., 11.), (12., 11.)]); line((8., 5.), (8., 11.)); for (x, y) in [(3., 8.), (13., 5.), (13., 11.)] { p.circle_stroke(cv(x, y), 1.8 * size / 16., st); } }
        "Fixture" => { path(&[(4., 2.), (11., 2.), (13., 4.), (12., 8.), (7., 11.), (4., 9.), (2., 6.), (4., 2.)]); path(&[(3., 8.), (4., 12.), (9., 13.), (11., 11.)]); line((7., 13.), (7., 15.)); line((4., 15.), (10., 15.)); }
        "Play" => { p.add(Shape::convex_polygon(vec![cv(4., 2.), cv(14., 8.), cv(4., 14.)], col, Stroke::NONE)); }
        "Grid" => { for x in [4., 10.] { line((x, 1.), (x, 15.)); line((1., x), (15., x)); } }
        "Save" => { path(&[(2., 2.), (12., 2.), (14., 4.), (14., 14.), (2., 14.), (2., 2.)]); path(&[(5., 2.), (5., 6.), (11., 6.), (11., 2.)]); path(&[(5., 13.), (5., 9.), (11., 9.), (11., 13.)]); }
        "Folder" => { path(&[(1., 4.), (6., 4.), (8., 6.), (15., 6.), (14., 13.), (1., 13.), (1., 4.)]); }
        "Build" => { line((1., 4.), (15., 4.)); line((1., 9.), (15., 9.)); path(&[(1., 9.), (4.5, 4.), (8., 9.), (11.5, 4.), (15., 9.)]); line((8., 9.), (8., 11.)); path(&[(6., 11.), (10., 11.), (11., 15.), (5., 15.), (6., 11.)]); }
        "Show" => { p.circle_stroke(center, 6.5 * size / 16., st); p.add(Shape::convex_polygon(vec![cv(6.5, 5.), cv(11.5, 8.), cv(6.5, 11.)], col, Stroke::NONE)); }
        "Setup" => { p.circle_stroke(center, 2.6 * size / 16., st); for k in 0..8 { let a = k as f32 * std::f32::consts::FRAC_PI_4; let (s, c) = a.sin_cos(); line((8. + 4.6 * c, 8. + 4.6 * s), (8. + 7. * c, 8. + 7. * s)); } p.circle_stroke(center, 4.6 * size / 16., st); }
        "Remote" => { p.rect_stroke(Rect::from_two_pos(cv(4.5, 1.), cv(11.5, 15.)), 1.5, st, StrokeKind::Middle); p.circle_filled(cv(8., 12.5), 0.9 * size / 16., col); }
        _ => { p.circle_stroke(center, 5. * size / 16., st); }
    }
}

/// The product name in the top bar; the mark itself sits at the top of the rail.
pub fn scene_title(p: &Painter, at: Pos2, width: f32, name: &str) {
    let mut job = text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(14.), INK);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    p.galley(at, p.layout_job(job), INK);
}

pub fn wordmark(ui: &mut Ui) { ui.label(RichText::new("Lumora").size(18.).strong()); }

/// One entry of the mode rail. `sub` entries are the screens of the open mode, indented
/// under it. The selected entry carries an ACCENT bar on its left. `compact` draws the icon
/// alone, with the label as a tooltip.
pub fn rail_item(ui: &mut Ui, label: &str, icon_name: &str, active: bool, compact: bool, sub: bool) -> Response {
    let h = match (sub, compact) { (false, false) => 54., (false, true) => 40., (true, false) => 32., (true, true) => 30. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    // A fixed id keeps keyboard focus on the entry while the entries around it change.
    let res = ui.interact(r, Id::new(("rail", icon_name, sub)), Sense::click());
    let p = ui.painter();
    let body = if sub { r.with_min_x(r.left() + if compact { 4. } else { 0. }) } else { r };
    let anim = ui.ctx().animate_bool(Id::new(("rail_anim", icon_name, sub)), active);
    let hot = res.hovered() || res.has_focus();
    let cr = CornerRadius::same(RADIUS);
    if !sub {
        // Parent mode entry: ACCENT_TINT backlit well + crisp 3px left ACCENT LED bar
        if active {
            p.rect_filled(body, cr, ACCENT_TINT);
        } else if hot {
            p.rect_filled(body, cr, LIFT);
        }
        if anim > 0.02 {
            let ind_h = (body.height() - 10.0).max(12.0) * anim;
            let ind = Rect::from_center_size(pos2(body.left() + 1.5, body.center().y), vec2(3.0, ind_h));
            p.rect_filled(ind, CornerRadius::same(2), ACCENT);
        }
    } else {
        // Sub-screen entry: LIFT fill + 2.5px ACCENT LED dot when active
        if active || hot {
            p.rect_filled(body, cr, LIFT);
        }
        if anim > 0.02 && !compact {
            p.circle_filled(
                pos2(body.left() + 6., body.center().y),
                2.5 * anim,
                ACCENT,
            );
        }
    }
    let (mark, ink) = if active {
        (ACCENT, INK)
    } else if hot {
        (INK, INK)
    } else {
        (MUTED, MUTED)
    };
    match (sub, compact) {
        (false, false) => {
            icon(p, pos2(r.center().x, r.top() + 17.), 20., icon_name, mark);
            p.text(pos2(r.center().x, r.bottom() - 13.), Align2::CENTER_CENTER, label, FontId::proportional(12.5), ink);
        }
        (false, true) => icon(p, r.center(), 18., icon_name, mark),
        (true, false) => { p.text(pos2(body.left() + 13., body.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.5), if active { ACCENT_HI } else { ink }); }
        (true, true) => icon(p, body.center() + vec2(1.5, 0.), 14., icon_name, mark),
    }
    res.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    if compact { res.on_hover_text(label) } else { res }
}

pub fn pct(ui: &mut Ui, label: &str, val: &mut f32) -> bool {
    crate::ui_kit::slider(ui, label, val, 0.0..=1.0, &format!("{}%", (*val * 100.).round() as i32))
}

/// A named full-width slider with its value written on the right, like `pct`.
pub fn level<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, val: &mut N, range: std::ops::RangeInclusive<N>, shown: String) -> bool {
    crate::ui_kit::slider(ui, label, val, range, &shown)
}

pub fn field(ui: &mut Ui, label: &str, val: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(DragValue::new(val).speed(0.05).range(range).max_decimals(2).suffix(suffix)).changed()
        }).inner
    }).inner
}
