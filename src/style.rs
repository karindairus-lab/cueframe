use eframe::egui::{self, *};
pub const BG: Color32 = Color32::from_rgb(10, 12, 16);
pub const PANEL: Color32 = Color32::from_rgb(16, 19, 26);
pub const CARD: Color32 = Color32::from_rgb(20, 24, 34);
pub const LIFT: Color32 = Color32::from_rgb(25, 30, 41);
pub const EDGE: Color32 = Color32::from_rgb(42, 49, 66);
pub const INK: Color32 = Color32::from_rgb(234, 237, 244);
pub const MUTED: Color32 = Color32::from_rgb(148, 158, 180);
pub const VIOLET: Color32 = Color32::from_rgb(179, 139, 255);
pub const PURPLE: Color32 = Color32::from_rgb(118, 66, 200);
pub const TEAL: Color32 = Color32::from_rgb(88, 224, 202);
pub const ALERT: Color32 = Color32::from_rgb(242, 102, 108);
pub const AMBER: Color32 = Color32::from_rgb(245, 185, 78);
pub const GREEN: Color32 = Color32::from_rgb(74, 214, 138);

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
    s.visuals.selection.bg_fill = PURPLE;
    s.visuals.selection.stroke = Stroke::new(1_f32, INK);
    s.visuals.widgets.inactive.bg_fill = LIFT;
    s.visuals.widgets.inactive.weak_bg_fill = LIFT;
    s.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, EDGE);
    s.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    s.visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 42, 58);
    s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 42, 58);
    s.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, Color32::from_rgb(76, 86, 114));
    s.visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    s.visuals.widgets.active.bg_fill = PURPLE;
    s.visuals.widgets.active.corner_radius = CornerRadius::same(6);
    s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    s.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);
    s.visuals.window_stroke = Stroke::new(1_f32, EDGE);
    s.visuals.window_corner_radius = CornerRadius::same(8);
    s.visuals.menu_corner_radius = CornerRadius::same(8);
    s.spacing.item_spacing = vec2(7., 7.);
    s.spacing.button_padding = vec2(10., 6.);
    s.spacing.slider_width = 115.;
    for (ty, size) in [(TextStyle::Body, 14.), (TextStyle::Button, 13.), (TextStyle::Small, 11.), (TextStyle::Heading, 22.)] {
        s.text_styles.insert(ty, FontId::proportional(size));
    }
    ctx.set_style(s);
}

pub fn panel(c: Color32, m: i8) -> Frame { Frame::new().fill(c).inner_margin(Margin::same(m)) }

pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(8.)
        .inner_margin(Margin::same(11))
        .show(ui, add_contents)
}

pub fn heading(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).size(20.).strong().color(INK)); }
pub fn small(ui: &mut Ui, s: impl Into<String>) { ui.label(RichText::new(s).size(12.).color(MUTED)); }
pub fn cap(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).size(10.5).strong().color(MUTED)); }

pub fn primary(ui: &mut Ui, s: &str) -> Response {
    ui.add(Button::new(RichText::new(s).strong().color(Color32::WHITE)).fill(PURPLE).stroke(Stroke::new(1_f32, Color32::from_rgb(148, 102, 232))).corner_radius(6.).min_size(vec2(0., 28.)))
}

pub fn pill(ui: &mut Ui, s: &str, on: bool) -> Response {
    ui.add(
        Button::new(RichText::new(s).size(12.).color(if on { VIOLET } else { MUTED }))
            .fill(if on { Color32::from_rgb(43, 34, 62) } else { Color32::TRANSPARENT })
            .stroke(Stroke::new(1_f32, if on { Color32::from_rgb(106, 76, 148) } else { EDGE }))
            .corner_radius(6.)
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
    p.rect_filled(rect, 6., Color32::from_rgb(13, 15, 22));
    p.rect_stroke(rect, 6., Stroke::new(1_f32, if hot { Color32::from_rgb(76, 86, 114) } else { EDGE }), StrokeKind::Inside);

    // Subtle console tick marks at 0%, 25%, 50%, 75%, 100%
    for i in 0..=4 {
        let ty = track_bot - span * (i as f32 * 0.25);
        let len = if i % 2 == 0 { 5. } else { 3. };
        let col = Color32::from_rgba_unmultiplied(148, 158, 180, if i % 2 == 0 { 95 } else { 55 });
        p.line_segment([pos2(rect.left() + 3., ty), pos2(rect.left() + 3. + len, ty)], Stroke::new(1_f32, col));
        p.line_segment([pos2(rect.right() - 3. - len, ty), pos2(rect.right() - 3., ty)], Stroke::new(1_f32, col));
    }

    // Recessed center slot + luminous fill bar
    let cx = rect.center().x;
    let groove = Rect::from_min_max(pos2(cx - 2.5, track_top), pos2(cx + 2.5, track_bot));
    p.rect_filled(groove, 2.5, Color32::from_rgb(8, 10, 14));
    let ky = track_bot - span * v;
    if v > 0.005 {
        let fill = Rect::from_min_max(pos2(cx - 2.5, ky), pos2(cx + 2.5, track_bot));
        p.rect_filled(fill, 2.5, accent);
    }

    // Tactile fader cap
    let cap = Rect::from_center_size(pos2(cx, ky), vec2(20., 10.));
    p.rect_filled(cap, 3., if res.dragged() { Color32::from_rgb(64, 70, 92) } else if res.hovered() { Color32::from_rgb(54, 60, 80) } else { Color32::from_rgb(44, 49, 66) });
    p.rect_stroke(cap, 3., Stroke::new(1_f32, if hot { accent } else { Color32::from_rgb(82, 90, 118) }), StrokeKind::Inside);
    p.line_segment([pos2(cap.left() + 3., ky), pos2(cap.right() - 3., ky)], Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(245, 247, 252, 220)));
    res
}

pub fn icon(p: &Painter, center: Pos2, size: f32, name: &str, col: Color32) {
    let cv = |x: f32, y: f32| center + vec2(x - 8., y - 8.) * (size / 16.);
    let st = Stroke::new(if size >= 17. { 1.55_f32 } else { 1.25_f32 }, col);
    let line = |a: (f32, f32), b: (f32, f32)| { p.line_segment([cv(a.0, a.1), cv(b.0, b.1)], st); };
    let path = |coords: &[(f32, f32)]| { p.add(Shape::line(coords.iter().map(|a| cv(a.0, a.1)).collect(), st)); };
    match name {
        "3D Stage" | "Cube" => { path(&[(8., 1.), (14., 4.5), (14., 11.3), (8., 15.), (2., 11.3), (2., 4.5), (8., 1.)]); path(&[(2., 4.5), (8., 8.), (14., 4.5)]); line((8., 8.), (8., 15.)); }
        "Patch" => { for (x, y) in [(2., 2.), (9., 2.), (2., 9.), (9., 9.)] { p.rect_stroke(Rect::from_two_pos(cv(x, y), cv(x + 4.5, y + 4.5)), 1., st, StrokeKind::Middle); } }
        "Live" => for (x, h) in [(3., 5.), (8., 10.), (13., 7.)] { line((x, 2.), (x, 14.)); line((x - 1.8, h), (x + 1.8, h)); p.circle_filled(cv(x, h), 1.8 * size / 16., col); },
        "Scenes" => { for (x, y) in [(2., 3.), (8., 6.)] { p.rect_stroke(Rect::from_min_size(cv(x, y), vec2(6.5, 7.) * (size / 16.)), 1., st, StrokeKind::Middle); } }
        "MIDI" => { p.rect_stroke(Rect::from_two_pos(cv(1., 4.), cv(15., 13.)), 1., st, StrokeKind::Middle); for x in [4.5, 8., 11.5] { line((x, 4.), (x, 11.)); } }
        "Cues" => { path(&[(2., 3.), (13., 3.), (13., 6.), (6., 6.), (6., 10.), (14., 10.)]); line((2., 13.), (9., 13.)); }
        "Pixels" => { for i in 0..3 { for j in 0..3 { p.rect_filled(Rect::from_center_size(cv(3. + i as f32 * 5., 3. + j as f32 * 5.), vec2(2.8, 2.8) * (size / 16.)), 0.5, col); } } }
        "Outputs" => { line((2., 8.), (7., 8.)); path(&[(8., 2.), (8., 5.), (12., 5.)]); path(&[(8., 14.), (8., 11.), (12., 11.)]); line((8., 5.), (8., 11.)); for (x, y) in [(3., 8.), (13., 5.), (13., 11.)] { p.circle_stroke(cv(x, y), 1.8 * size / 16., st); } }
        "Fixture" => { path(&[(4., 2.), (11., 2.), (13., 4.), (12., 8.), (7., 11.), (4., 9.), (2., 6.), (4., 2.)]); path(&[(3., 8.), (4., 12.), (9., 13.), (11., 11.)]); line((7., 13.), (7., 15.)); line((4., 15.), (10., 15.)); }
        "Play" => { p.add(Shape::convex_polygon(vec![cv(4., 2.), cv(14., 8.), cv(4., 14.)], col, Stroke::NONE)); }
        "Grid" => { for x in [4., 10.] { line((x, 1.), (x, 15.)); line((1., x), (15., x)); } }
        "Save" => { path(&[(2., 2.), (12., 2.), (14., 4.), (14., 14.), (2., 14.), (2., 2.)]); path(&[(5., 2.), (5., 6.), (11., 6.), (11., 2.)]); path(&[(5., 13.), (5., 9.), (11., 9.), (11., 13.)]); }
        "Folder" => { path(&[(1., 4.), (6., 4.), (8., 6.), (15., 6.), (14., 13.), (1., 13.), (1., 4.)]); }
        _ => { p.circle_stroke(center, 5. * size / 16., st); }
    }
}

pub fn brand(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(29., 30.), Sense::hover());
    let p = ui.painter();
    let t = r.min;
    for (i, col) in [VIOLET, Color32::from_rgb(143, 84, 233), Color32::from_rgb(106, 64, 172)].into_iter().enumerate() {
        let y = i as f32 * 6.;
        p.add(Shape::convex_polygon(vec![t + vec2(3., 10. + y), t + vec2(16., 3. + y), t + vec2(25., 7. + y), t + vec2(12., 14. + y)], col, Stroke::NONE));
    }
    ui.label(RichText::new("Cueframe").size(21.).strong());
}

pub fn tab(ui: &mut Ui, name: &str, active: bool, compact: bool) -> Response {
    let text = ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.5), if active { INK } else { MUTED });
    let w = if compact { 35. } else { text.size().x + 44. };
    let (r, res) = ui.allocate_exact_size(vec2(w, 38.), Sense::click());
    let p = ui.painter();
    if res.hovered() || active {
        p.rect_filled(r, 6., if active { Color32::from_rgb(31, 28, 46) } else { LIFT });
    }
    icon(p, pos2(r.left() + if compact { 17. } else { 15. }, r.center().y), 16.5, name, if active { VIOLET } else { MUTED });
    if !compact {
        p.galley(pos2(r.left() + 30., r.center().y - text.size().y / 2.), text, INK);
    }
    if active {
        p.rect_filled(Rect::from_min_max(pos2(r.left() + 6., r.bottom() - 2.), pos2(r.right() - 6., r.bottom())), 1., VIOLET);
    }
    res.on_hover_text(name)
}

pub fn pct(ui: &mut Ui, label: &str, val: &mut f32) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.monospace(format!("{}%", (*val * 100.).round() as i32));
        });
    });
    let w = ui.available_width();
    ui.spacing_mut().slider_width = w;
    ui.add(egui::Slider::new(val, 0.0..=1.0).show_value(false)).changed()
}

/// A named full-width slider with its value written on the right, like `pct`.
pub fn level<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, val: &mut N, range: std::ops::RangeInclusive<N>, shown: String) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.monospace(shown);
        });
    });
    let w = ui.available_width();
    ui.spacing_mut().slider_width = w;
    ui.add(egui::Slider::new(val, range).show_value(false)).changed()
}

pub fn field(ui: &mut Ui, label: &str, val: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(DragValue::new(val).speed(0.05).range(range).max_decimals(2).suffix(suffix)).changed()
        }).inner
    }).inner
}
