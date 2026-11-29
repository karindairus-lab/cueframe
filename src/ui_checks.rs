use super::*;
use crate::{checks::Scratch, desk::{Desk, FileAction}, model::Show};
use crate::mode::{self, Mode, Screen};
use egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};

#[test]
fn old_cueframe_show_opens_and_saves_in_place() {
    let dir = Scratch::new("legacy-ext");
    let path = dir.0.join("night.cueframe");
    files::save(&path, &Show::demo()).unwrap();
    let mut d = Desk::open_document(&path).unwrap();
    d.show.name = "Renamed".into();
    d.save_current();
    assert!(!d.dirty);
    assert_eq!(files::open(&path).unwrap().0.name, "Renamed");
    assert!(!dir.0.join("night.lumora").exists());
}

#[test]
fn new_shows_default_to_the_lumora_extension() {
    let mut d = Desk::default();
    d.ask_file(FileAction::Save);
    assert!(d.filename.ends_with(".lumora"));
}

#[test]
fn sacn_source_name_is_lumora() {
    let p = output::packet(output::Protocol::Sacn, 1, 1, &[1; 16], 100, false, &[0; 512]).unwrap();
    assert_eq!(&p[44..50], b"Lumora");
    assert!(p[50..108].iter().all(|b| *b == 0));
}

fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
    let l = |c: egui::Color32| {
        let f = |v: u8| { let x = v as f32 / 255.; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (l(a).max(l(b)), l(a).min(l(b)));
    (x + 0.05) / (y + 0.05)
}

#[test]
fn palette_is_amber_and_readable() {
    use style::*;
    assert_eq!(BG, egui::Color32::from_rgb(16, 14, 11));
    assert_eq!(ACCENT, egui::Color32::from_rgb(245, 165, 36));
    for fg in [INK, MUTED, ACCENT, ACCENT_HI, INFO, OK, WARN, ALERT] {
        for bg in [BG, PANEL, CARD, LIFT] { assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}"); }
    }
    assert!(contrast(ON_ACCENT, ACCENT) >= 4.5);
    assert!(contrast(egui::Color32::WHITE, ALERT_FILL) >= 4.5);
}

#[test]
fn no_violet_chrome_remains() {
    for src in [
        include_str!("style.rs"),
        include_str!("ui_kit.rs"),
        include_str!("position_presets.rs"),
        include_str!("workspace.rs"),
        include_str!("console.rs"),
        include_str!("position_pad.rs"),
    ] {
        for old in ["VIOLET", "PURPLE", "179, 139, 255", "118, 66, 200", "43, 34, 62", "48, 38, 82", "46, 36, 72", "160, 120, 250"] {
            assert!(!src.contains(old), "{old}");
        }
    }
}

#[test]
fn icon_draws_the_l_and_both_beams() {
    let i = brand::icon_image(64);
    let at = |x: usize, y: usize| i.pixels[y * 64 + x].to_array();
    assert_eq!(i.size, [64, 64]);
    assert_eq!(at(0, 0)[3], 0);
    assert_eq!(at(32, 5), [16, 14, 11, 255]);
    assert_eq!(at(17, 25), [243, 238, 228, 255]);
    assert_eq!(at(45, 49), [243, 238, 228, 255]);
    assert_eq!(at(44, 16), [255, 196, 87, 255]);
    assert_eq!(at(50, 32), [255, 107, 61, 255]);
}

/// Widget text takes the override colour (INK), so every state fill egui picks must carry it.
#[test]
fn widget_state_fills_keep_text_readable() {
    let c = egui::Context::default();
    style::setup(&c);
    let v = c.style().visuals.clone();
    let text = v.override_text_color.unwrap();
    for fill in [v.selection.bg_fill, v.widgets.inactive.weak_bg_fill, v.widgets.hovered.weak_bg_fill, v.widgets.active.weak_bg_fill, v.widgets.open.weak_bg_fill] {
        assert!(contrast(text, fill) >= 4.5, "{text:?} on {fill:?}");
    }
    for w in [v.widgets.noninteractive, v.widgets.inactive, v.widgets.hovered, v.widgets.active, v.widgets.open] {
        assert_eq!(w.corner_radius, egui::CornerRadius::same(style::RADIUS));
    }
}

#[test]
fn app_icon_png_keeps_straight_alpha_and_a_margin() {
    let dir = Scratch::new("icon");
    let path = dir.0.join("icon.png");
    brand::app_icon_png(&path).unwrap();
    let png = image::open(&path).unwrap().to_rgba8();
    assert_eq!(png.dimensions(), (1024, 1024));
    // 824 px tile centred: 100 px of clear margin on every side.
    assert_eq!(png.get_pixel(99, 512).0[3], 0);
    assert_eq!(png.get_pixel(924, 512).0[3], 0);
    assert_eq!(png.get_pixel(512, 150).0, [16, 14, 11, 255]);
    // Half-covered pixels on the rounded corner keep the tile colour; premultiplied output would darken them.
    let edge: Vec<_> = png.pixels().filter(|p| p.0[3] > 40 && p.0[3] < 215).collect();
    assert!(!edge.is_empty());
    for p in edge { for (got, want) in p.0[..3].iter().zip([16u8, 14, 11]) { assert!(got.abs_diff(want) <= 2, "{p:?}"); } }
}

/// egui paints selected text with `selection.bg_fill` alone, so the fill itself must stand out from the field.
#[test]
fn text_selection_is_visible_and_readable() {
    let c = egui::Context::default();
    style::setup(&c);
    let v = c.style().visuals.clone();
    let seen = contrast(v.selection.bg_fill, v.extreme_bg_color);
    assert!(seen >= 3., "selection against the field is {seen:.2}:1");
    let read = contrast(style::INK, v.selection.bg_fill);
    assert!(read >= 4.5, "INK on the selection is {read:.2}:1");
}

pub(super) fn frame(d: &mut Desk, c: &egui::Context, size: Vec2, t: f64, events: Vec<Event>) -> egui::FullOutput {
    let modifiers = events.iter().find_map(|e| match e { Event::Key { modifiers, pressed: true, .. } => Some(*modifiers), _ => None }).unwrap_or_default();
    c.run(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(t), events, modifiers, focused: true, ..Default::default() }, |ctx| d.ui(ctx))
}
fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event { Event::Key { key, physical_key: None, pressed, repeat: false, modifiers } }
fn desk() -> (Desk, egui::Context) { let c = egui::Context::default(); style::setup(&c); (Desk::default(), c) }
const WIDE: Vec2 = Vec2::new(1240., 790.);

#[test]
fn old_tab_names_still_open_the_right_screen() {
    use Screen::*;
    for (name, screen) in [("3D Stage", Stage), ("stage", Stage), ("Patch", Patch), ("Live", Perform), ("Scenes", Looks), ("Cues", Cues), ("Pixels", Pixels),
        ("Outputs", Output), ("MIDI", Midi), ("Remote", Remote), ("build", Stage), ("program", Looks), ("show", Perform), ("setup", Output)] {
        assert_eq!(mode::screen_from_name(name), Some(screen), "{name}");
    }
    assert_eq!(mode::screen_from_name("nope"), None);
}

#[test]
fn opens_in_program_and_modes_remember_their_screen() {
    let (mut d, _) = desk();
    assert_eq!(d.screen, Screen::Looks);
    d.go_to(Screen::Cues); d.go_mode(Mode::Setup); d.go_mode(Mode::Program);
    assert_eq!(d.screen, Screen::Cues);
}

#[test]
fn switching_screens_keeps_output() {
    let c = egui::Context::default(); style::setup(&c);
    let mut show = Show::default(); let ids = show.patch(0, "Wash", 1, 1, 2, false).unwrap();
    let mut d = Desk::new(show); d.sel = ids.iter().copied().collect();
    d.edit_lamps(|l| { l.dim = 0.8; l.rgb = [25, 120, 230]; }); d.record();
    let scene = d.show.scenes[0].id; d.clear_programmer(); d.switch_scene(scene, true, Some(0.));
    frame(&mut d, &c, WIDE, 1.0, vec![]); let before = d.levels.clone();
    for (i, s) in Screen::ALL.into_iter().enumerate() {
        d.go_to(s); frame(&mut d, &c, WIDE, 2.0 + i as f64, vec![]);
        assert_eq!(d.levels, before, "{s:?}");
    }
}

#[test]
fn opening_a_show_keeps_the_current_mode() {
    let dir = Scratch::new("keep-mode"); let path = dir.0.join("a.lumora");
    files::save(&path, &Show::demo()).unwrap();
    let (mut d, c) = desk(); d.go_to(Screen::Perform);
    d.do_file(FileAction::Open, path).unwrap(); assert_eq!(d.screen, Screen::Perform);
    d.go_to(Screen::Patch); d.replace(desk::Replace::Empty, &c, true); assert_eq!(d.screen, Screen::Patch);
}

#[test]
fn freeze_key_works_only_in_show_and_ends_on_leaving() {
    let (mut d, c) = desk();
    frame(&mut d, &c, WIDE, 0.1, vec![key(Key::Tab, true, Modifiers::NONE)]);
    assert!(d.freeze.is_none());
    frame(&mut d, &c, WIDE, 0.2, vec![key(Key::Tab, false, Modifiers::NONE)]);
    d.go_to(Screen::Perform);
    frame(&mut d, &c, WIDE, 0.3, vec![key(Key::Tab, true, Modifiers::NONE)]);
    frame(&mut d, &c, WIDE, 0.4, vec![]);
    assert!(d.freeze.as_ref().is_some_and(|f| f.0));
    d.go_to(Screen::Looks); frame(&mut d, &c, WIDE, 0.5, vec![]);
    assert!(!d.freeze.as_ref().is_some_and(|f| f.0));
}

#[test]
fn command_keys_switch_modes_but_not_while_typing() {
    let (mut d, c) = desk(); let mut t = 0.;
    for (k, m) in [(Key::Num1, Mode::Build), (Key::Num2, Mode::Program), (Key::Num3, Mode::Show), (Key::Comma, Mode::Setup)] {
        t += 0.1; frame(&mut d, &c, WIDE, t, vec![key(k, true, Modifiers::COMMAND)]);
        assert_eq!(d.screen.mode(), m);
    }
    d.go_to(Screen::Looks); d.cmd_focus = true;
    frame(&mut d, &c, WIDE, 1.0, vec![]); frame(&mut d, &c, WIDE, 1.1, vec![]);
    frame(&mut d, &c, WIDE, 1.2, vec![key(Key::Num1, true, Modifiers::COMMAND)]);
    assert_eq!(d.screen, Screen::Looks);
}

#[test]
fn every_screen_draws_wide_and_narrow() {
    let (mut d, c) = desk(); let mut t = 0.;
    for size in [WIDE, Vec2::new(700., 520.)] {
        for s in Screen::ALL { d.go_to(s); t += 0.1; frame(&mut d, &c, size, t, vec![]); t += 0.1; frame(&mut d, &c, size, t, vec![]); assert_eq!(d.screen, s); }
    }
}

/// Show has no command line: `/` there focuses nothing, and nothing grabs focus after leaving.
/// (Tab while typing on Show is covered with the BPM field below.)
#[test]
fn slash_on_show_opens_no_command_line() {
    let (mut d, c) = desk(); d.go_to(Screen::Perform);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    frame(&mut d, &c, WIDE, 0.2, vec![key(Key::Slash, true, Modifiers::NONE)]);
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    assert!(!c.wants_keyboard_input()); assert!(!d.cmd_focus);
    d.go_to(Screen::Looks); frame(&mut d, &c, WIDE, 0.4, vec![]); frame(&mut d, &c, WIDE, 0.5, vec![]);
    assert!(!c.wants_keyboard_input());
}

#[test]
fn tab_with_a_focused_button_on_show_still_freezes() {
    // Tab on Looks moves keyboard focus onto a header button (not a text field).
    let (mut d, c) = desk();
    frame(&mut d, &c, WIDE, 0.1, vec![key(Key::Tab, true, Modifiers::NONE)]);
    frame(&mut d, &c, WIDE, 0.2, vec![key(Key::Tab, false, Modifiers::NONE)]);
    d.go_to(Screen::Perform); frame(&mut d, &c, WIDE, 0.3, vec![]);
    let focused = c.memory(|m| m.focused()).expect("a focused button");
    assert!(egui::text_edit::TextEditState::load(&c, focused).is_none());
    frame(&mut d, &c, WIDE, 0.4, vec![key(Key::Tab, true, Modifiers::NONE)]);
    frame(&mut d, &c, WIDE, 0.5, vec![]);
    assert!(d.freeze.as_ref().is_some_and(|f| f.0));
}

#[test]
fn tab_while_editing_bpm_on_show_does_not_freeze_or_fire() {
    let (mut d, c) = desk(); d.go_to(Screen::Perform);
    let out = frame(&mut d, &c, WIDE, 0.1, vec![]);
    let at = out.shapes.iter().find_map(|s| match &s.shape { egui::Shape::Text(t) if t.galley.text() == "120 BPM" => Some(t.pos + t.galley.size() / 2.), _ => None }).expect("BPM field");
    let click = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&mut d, &c, WIDE, 0.2, vec![Event::PointerMoved(at), click(true)]);
    frame(&mut d, &c, WIDE, 0.3, vec![click(false)]);
    frame(&mut d, &c, WIDE, 0.4, vec![]);
    assert!(c.wants_keyboard_input(), "BPM field in text-edit mode");
    let (on_air, black) = (d.show.on_air.clone(), d.black);
    frame(&mut d, &c, WIDE, 0.5, vec![key(Key::Tab, true, Modifiers::NONE)]);
    frame(&mut d, &c, WIDE, 0.6, vec![]);
    for (t, k) in [(0.7, Key::Num8), (0.75, Key::Num2), (0.8, Key::Space)] {
        frame(&mut d, &c, WIDE, t, vec![key(k, true, Modifiers::NONE)]);
        frame(&mut d, &c, WIDE, t + 0.05, vec![key(k, false, Modifiers::NONE)]);
    }
    assert!(!d.freeze.as_ref().is_some_and(|f| f.0));
    assert_eq!(d.show.on_air, on_air); assert!(d.flash_held.is_none()); assert_eq!(d.black, black);
}

pub(super) fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, v: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Text(t) => { let r = t.galley.rect.translate(t.pos.to_vec2()); if clip.intersects(r) { v.push((t.galley.text().to_owned(), r)); } }
            egui::Shape::Vec(all) => for s in all { walk(s, clip, v) },
            _ => {}
        }
    }
    let mut v = vec![]; for s in &out.shapes { walk(&s.shape, s.clip_rect, &mut v); } v
}
fn click(d: &mut Desk, c: &egui::Context, t: &mut f64, label: &str) {
    *t += 0.1; let out = frame(d, c, WIDE, *t, vec![]);
    let at = texts(&out).into_iter().find(|(s, r)| s == label && r.left() < 80.).unwrap_or_else(|| panic!("missing {label}")).1.center();
    let press = |p| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: p, modifiers: Modifiers::NONE };
    *t += 0.1; frame(d, c, WIDE, *t, vec![Event::PointerMoved(at), press(true)]);
    *t += 0.1; frame(d, c, WIDE, *t, vec![press(false)]);
}

#[test]
fn rail_navigates_modes_and_screens() {
    let (mut d, c) = desk(); let mut t = 0.;
    for (label, screen) in [("Build", Screen::Stage), ("Patch", Screen::Patch), ("Program", Screen::Looks), ("Cues", Screen::Cues),
        ("Pixels", Screen::Pixels), ("Show", Screen::Perform), ("Setup", Screen::Output), ("MIDI", Screen::Midi), ("Remote", Screen::Remote)] {
        click(&mut d, &c, &mut t, label); assert_eq!(d.screen, screen, "{label}");
    }
}

#[test]
fn blackout_is_on_every_screen_including_full_view() {
    for size in [WIDE, Vec2::new(640., 460.)] {
        for screen in Screen::ALL {
            for big in [false, true] {
                let (mut d, c) = desk(); d.go_to(screen); d.big = big;
                frame(&mut d, &c, size, 0.1, vec![]); let out = frame(&mut d, &c, size, 0.2, vec![]);
                assert!(texts(&out).iter().any(|(s, r)| s == "Blackout" && Rect::from_min_size(Pos2::ZERO, size).contains_rect(*r)), "{screen:?} {size:?} big={big}");
            }
        }
    }
}

#[test]
fn full_view_ends_on_screens_without_a_stage() {
    let (mut d, c) = desk();
    d.go_to(Screen::Patch); d.go_to(Screen::Looks); d.big = true;
    frame(&mut d, &c, WIDE, 0.1, vec![key(Key::Num1, true, Modifiers::COMMAND)]);
    assert_eq!(d.screen, Screen::Patch); assert!(!d.big);
    d.big = true; d.go_to(Screen::Stage); assert!(d.big);
    frame(&mut d, &c, WIDE, 0.2, vec![key(Key::Comma, true, Modifiers::COMMAND)]);
    assert_eq!(d.screen.mode(), Mode::Setup); assert!(!d.big);
}

/// At the minimum height with labels shown, every rail entry of every mode stays in the window.
#[test]
fn rail_fits_at_the_minimum_height() {
    let size = Vec2::new(900., 460.);
    for (mode, labels) in [(Mode::Build, &["Build", "Stage", "Patch", "Program", "Show", "Setup"][..]),
        (Mode::Program, &["Build", "Program", "Looks", "Cues", "Pixels", "Show", "Setup"][..]), (Mode::Show, &["Build", "Program", "Show", "Setup"][..]),
        (Mode::Setup, &["Build", "Program", "Show", "Setup", "Output", "MIDI", "Remote"][..])] {
        let (mut d, c) = desk(); d.go_mode(mode);
        frame(&mut d, &c, size, 0.1, vec![]); let out = frame(&mut d, &c, size, 0.2, vec![]);
        let all = texts(&out);
        for l in labels {
            assert!(all.iter().any(|(s, r)| s == l && r.left() < 80. && Rect::from_min_size(Pos2::ZERO, size).contains_rect(*r)), "{mode:?} {l}");
        }
    }
}

/// The floating Blackout of full view must not cover the button that leaves it.
#[test]
fn full_view_blackout_leaves_exit_reachable() {
    for size in [WIDE, Vec2::new(640., 460.)] {
        let (mut d, c) = desk(); d.go_to(Screen::Stage); d.big = true;
        frame(&mut d, &c, size, 0.1, vec![]); let out = frame(&mut d, &c, size, 0.2, vec![]);
        let all = texts(&out);
        let find = |l: &str| all.iter().find(|(s, _)| s == l).unwrap_or_else(|| panic!("missing {l} at {size:?}")).1;
        assert!(!find("Blackout").intersects(find("Exit full view")), "{size:?}");
    }
}

#[test]
fn position_presets_aim_cross_crisscross_and_fan_geometrically() {
    use crate::{model::{direction, v}, position_presets::PositionPreset};

    let mut show = Show::default();
    let ids = show.patch(0, "Mover", 1, 1, 6, false).unwrap();
    for (i, &id) in ids.iter().enumerate() {
        let f = show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
        f.pos = v(-5.0 + i as f32 * 2.0, 6.0, -2.0);
        f.rot = v(0., 0., 0.);
    }
    let mut d = Desk::new(show);
    d.sel = ids.iter().copied().collect();
    let dir_of = |desk: &Desk, id: u32| {
        let f = desk.show.fixture(id).unwrap();
        let p = desk.show.resolve_presets(id, desk.base(id));
        direction(f, p)
    };

    assert_eq!(d.apply_position_preset(PositionPreset::Cross, 1.0), 6);
    assert!(dir_of(&d, ids[0]).x > 0.15, "leftmost beam should aim right in Cross");
    assert!(dir_of(&d, ids[5]).x < -0.15, "rightmost beam should aim left in Cross");

    d.apply_position_preset(PositionPreset::CrissCross, 1.0);
    assert!(dir_of(&d, ids[0]).x > 0.1 && dir_of(&d, ids[1]).x < -0.1, "pair 0-1 crosses");
    assert!(dir_of(&d, ids[2]).x > 0.1 && dir_of(&d, ids[3]).x < -0.1, "pair 2-3 crosses");

    d.apply_position_preset(PositionPreset::FanOut, 1.0);
    assert!(dir_of(&d, ids[0]).x < -0.15 && dir_of(&d, ids[5]).x > 0.15, "fan opens outward");

    d.apply_position_preset(PositionPreset::HighLow, 1.0);
    let t0 = d.base(ids[0]).tilt;
    let t1 = d.base(ids[1]).tilt;
    assert!((t0 - t1).abs() > 8.0, "High/Low must separate adjacent tilts");

    d.apply_position_preset(PositionPreset::SplitLR, 1.0);
    assert!(dir_of(&d, ids[2]).x < -0.05 && dir_of(&d, ids[3]).x > 0.05, "Split L/R separates halves");

    // Floor-mounted fixtures shoot upward when Cross / FanOut are applied.
    let mut floor_show = Show::default();
    let fids = floor_show.patch(0, "FloorMover", 1, 1, 4, true).unwrap();
    for (i, &id) in fids.iter().enumerate() {
        let f = floor_show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
        f.pos = v(-3.0 + i as f32 * 2.0, floor_show.stage.height + 0.01, 0.0);
    }
    let mut fd = Desk::new(floor_show);
    fd.sel = fids.iter().copied().collect();
    fd.apply_position_preset(PositionPreset::Cross, 1.0);
    for &id in &fids {
        assert!(direction(fd.show.fixture(id).unwrap(), fd.base(id)).y > 0.2, "floor Cross points upward");
    }
    fd.apply_position_preset(PositionPreset::FanOut, 1.0);
    for &id in &fids {
        assert!(direction(fd.show.fixture(id).unwrap(), fd.base(id)).y > 0.2, "floor FanOut points upward");
    }

    assert!(d.run_command_line("pos cross").is_ok());
    assert!(dir_of(&d, ids[0]).x > 0.15);
    assert!(d.run_command_line("pos crisscross").is_ok());
    assert!(dir_of(&d, ids[1]).x < -0.1);
}

#[test]
fn shaped_led_screens_render_validate_and_roundtrip() {
    use crate::{model::v, stage_tools::{Content, LedShape}};

    for shape in LedShape::ALL {
        let pts = shape.outline();
        let tris = shape.triangles();
        assert!(pts.len() >= 3, "{shape:?}");
        assert!(!tris.is_empty(), "{shape:?}");
        for [a, b, c] in &tris {
            let area2 = (pts[*b][0] - pts[*a][0]) * (pts[*c][1] - pts[*a][1])
                - (pts[*b][1] - pts[*a][1]) * (pts[*c][0] - pts[*a][0]);
            assert!(area2 > 0.0, "triangle {shape:?} must be CCW, got {area2}");
        }
        let frac = shape.area_fraction();
        assert!(frac > 0.25 && frac <= 1.01, "{shape:?} area {frac}");
        assert_eq!(shape.uv_triangles().len(), tris.len() * 3);
    }
    for shape in [LedShape::Diamond, LedShape::Triangle, LedShape::Circle, LedShape::Hexagon, LedShape::Chevron] {
        assert!(!shape.contains_uv(0.02, 0.02), "{shape:?} corner must be outside");
    }

    // CPU raster comparison: Diamond Solid LED wall lights ~50% as many pixels as Rectangle.
    let mut show = Show::default();
    show.stage.platform = false;
    show.stage.backdrop = false;
    show.add_object(4).unwrap();
    {
        let wall = &mut show.stage.objects[0];
        wall.pos = v(0., 3.0, 0.);
        wall.size = v(6.0, 6.0, 0.12);
        wall.color = [255, 180, 40];
        wall.surface.content = Content::Solid;
        wall.surface.brightness = 1.0;
    }
    let mut cam = render::Camera::default();
    cam.target = v(0., 3.0, 0.);
    cam.eye_at(v(0., 3.0, 9.0));
    let count_lit = |s: &Show| {
        let frame = render::StageCache::default().draw(0, s, &Default::default(), &cam, 320, 240, false, false, 0., false, &Default::default());
        let lit = frame.pixels.pixels.iter().filter(|px| {
            let [r, g, b, _] = px.to_array();
            r > 180 && g > 100 && b < 100
        }).count();
        (frame, lit)
    };
    let (_, rect_lit) = count_lit(&show);
    show.stage.objects[0].surface.led_shape = LedShape::Diamond;
    let (diamond_frame, diamond_lit) = count_lit(&show);
    assert!(rect_lit > 2000, "rect_lit={rect_lit}");
    assert!(diamond_lit > 800 && (diamond_lit as f32) < (rect_lit as f32) * 0.65, "diamond={diamond_lit} rect={rect_lit}");
    let center = diamond_frame.pixels.pixels[120 * 320 + 160].to_array();
    assert!(center[0] > 180 && center[1] > 100, "diamond center should be lit: {center:?}");

    // GPU GpuArtQuad & client HTML geometry carry shape & UV triangles.
    show.stage.objects[0].surface.content = Content::Animated;
    let (gpu_frame, _) = render::StageCache::default().prepare_gpu_frame(1, &show, &Default::default(), &cam, 320, 240, false, false, 0., false, &Default::default());
    assert_eq!(gpu_frame.arts.len(), 1);
    assert_eq!(gpu_frame.arts[0].shape, LedShape::Diamond);
    let client = serde_json::to_value(render::client_geometry(&show, &Default::default(), 0., &Default::default())).unwrap();
    assert_eq!(client["images"][0][3].as_array().unwrap().len(), 6);

    // Save/open roundtrip preserves multiple shapes & omits/defaults Rectangle cleanly.
    let dir = Scratch::new("led-shapes");
    for shape in [LedShape::Triangle, LedShape::Chevron] {
        let id = show.add_object(4).unwrap();
        let o = show.stage.objects.iter_mut().find(|o| o.id == id).unwrap();
        o.surface.led_shape = shape;
    }
    let path = dir.0.join("shapes.lumora");
    files::save(&path, &show).unwrap();
    let reopened = Desk::open_document(&path).unwrap();
    assert_eq!(reopened.show, show);

    let mut legacy_show = Show::default();
    legacy_show.add_object(4).unwrap();
    let mut val = serde_json::to_value(&legacy_show).unwrap();
    val["stage"]["objects"][0].as_object_mut().unwrap().remove("led_shape");
    let legacy_path = dir.0.join("legacy_rect.lumora");
    std::fs::write(&legacy_path, val.to_string()).unwrap();
    let loaded_legacy = Desk::open_document(&legacy_path).unwrap();
    assert_eq!(loaded_legacy.show.stage.objects[0].surface.led_shape, LedShape::Rectangle);
}

#[test]
fn led_layout_presets_build_valid_stages_and_respect_replace() {
    use crate::stage_tools::LedLayoutPreset;

    for layout in LedLayoutPreset::ALL {
        let mut s = Show::default();
        let ids = s.add_led_layout(layout, false).unwrap();
        assert!(ids.len() >= 3, "{layout:?}");
        files::validate(&s).expect("layout show must validate");
    }

    let mut s = Show::default();
    let truss_id = s.add_object(0).unwrap();
    s.add_object(4).unwrap();
    let initial_leds = s.stage.objects.iter().filter(|o| o.kind == "LED wall").count();
    assert_eq!(initial_leds, 1);

    let first_ids = s.add_led_layout(LedLayoutPreset::DiamondCenter, true).unwrap();
    assert_eq!(first_ids.len(), 3);
    assert!(s.stage.objects.iter().any(|o| o.id == truss_id), "replace_existing must keep trusses");
    assert_eq!(s.stage.objects.iter().filter(|o| o.kind == "LED wall").count(), 3);

    let second_ids = s.add_led_layout(LedLayoutPreset::TrianglePrism, false).unwrap();
    assert_eq!(second_ids.len(), 3);
    assert_eq!(s.stage.objects.iter().filter(|o| o.kind == "LED wall").count(), 6);
    files::validate(&s).unwrap();
}

#[test]
fn hig_ui_kit_and_new_panels_draw_wide_and_narrow() {
    let sizes = [WIDE, Vec2::new(640., 460.)];
    for size in sizes {
        let (mut d, c) = desk();
        d.go_to(Screen::Stage);
        d.floating_inspector = size.x <= 760.;
        d.inspector = 1;
        d.object = None;
        frame(&mut d, &c, size, 0.1, vec![]);
        let out = frame(&mut d, &c, size, 0.2, vec![]);
        let all = texts(&out);
        assert!(all.iter().any(|(s, _)| s == "Diamond Center"), "LED layout grid missing at {size:?}");

        let wall_id = d.show.stage.objects.iter().find(|o| o.kind == "LED wall").unwrap().id;
        d.select(wall_id, false);
        d.led_layout_open = true;
        frame(&mut d, &c, size, 0.3, vec![]);
        let out = frame(&mut d, &c, size, 0.4, vec![]);
        let all = texts(&out);
        assert!(all.iter().any(|(s, _)| s == "Diamond"), "LED shape picker missing at {size:?}");
        assert!(all.iter().any(|(s, _)| s == "LED stage layouts"), "LED layout dialog missing at {size:?}");

        d.led_layout_open = false;
        if size.x > 760. {
            d.inspector = 0;
            d.prog_tab = 1;
            let mover_id = d.show.fixtures[0].id;
            d.select(mover_id, false);
            frame(&mut d, &c, size, 0.45, vec![]);
            let out = frame(&mut d, &c, size, 0.48, vec![]);
            let all = texts(&out);
            assert!(all.iter().any(|(s, _)| s == "Criss-Cross"), "Position presets missing on Stage inspector at {size:?}");
            assert!(all.iter().any(|(s, _)| s == "+ Save position preset"), "Save position preset button missing at {size:?}");
            assert!(all.iter().any(|(s, _)| s == "XY"), "Position pad missing at {size:?}");
            d.prog_tab = 0;
        }

        d.floating_inspector = false;
        d.go_to(Screen::Looks);
        let mover_id = d.show.fixtures[0].id;
        d.select(mover_id, false);
        frame(&mut d, &c, size, 0.5, vec![]);
        let out = frame(&mut d, &c, size, 0.6, vec![]);
        let all = texts(&out);
        assert!(all.iter().any(|(s, _)| s == "Programmer" || s == "Scenes"), "Looks screen missing at {size:?}");
        if size.x > 760. {
            assert!(all.iter().any(|(s, _)| s == "Criss-Cross"), "Position presets missing on Looks at {size:?}");
        }
    }
}

/// Status bar texts never overprint, with output live and a cue loaded, or with a long message.
#[test]
fn status_bar_texts_stay_apart_when_tight() {
    for size in [Vec2::new(640., 460.), Vec2::new(750., 520.)] {
        for long_message in [false, true] {
            let (mut d, c) = desk();
            d.output.dest = "127.0.0.1".into(); d.output.start().unwrap();
            assert!(!d.show.cues.is_empty()); d.cue = Some(0);
            if long_message { d.notify("Could not reach the Art-Net node at 192.168.1.50 on universe 3; check the cable and the network settings.", true); }
            frame(&mut d, &c, size, 0.1, vec![]); let out = frame(&mut d, &c, size, 0.2, vec![]);
            d.output.stop();
            let bar: Vec<_> = texts(&out).into_iter().filter(|(s, r)| r.top() > size.y - 27. && !s.trim().is_empty()).collect();
            assert!(bar.iter().any(|(s, _)| s.contains("40 Hz")), "{size:?} {bar:?}");
            for (i, (a, ra)) in bar.iter().enumerate() {
                assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(*ra), "{a} outside at {size:?}");
                for (b, rb) in &bar[i + 1..] {
                    assert!(!ra.intersects(*rb), "{a:?} {ra:?} overlaps {b:?} {rb:?} at {size:?} long={long_message}");
                }
            }
        }
    }
}

#[test]
fn programmer_pos_tab_shows_presets_and_pad_without_scrolling() {
    let (mut d, c) = desk();
    d.go_to(Screen::Looks);
    let mover_id = d.show.fixtures[0].id;
    d.select(mover_id, false);
    d.prog_tab = 1;
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(WIDE.x, WIDE.y - 24.));
    for needle in ["Pos", "Criss-Cross", "+ Save position preset", "XY"] {
        let found = all.iter().find(|(s, _)| s == needle);
        assert!(found.is_some(), "Expected '{needle}' on Pos tab without scrolling");
        let (_, r) = found.unwrap();
        assert!(view.contains_rect(*r), "'{needle}' at {r:?} clipped outside {view:?}");
    }
}

#[test]
fn show_mode_is_clean_and_bpm_tap_fits() {
    let (mut d, c) = desk();
    d.go_to(Screen::Perform);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    assert!(!all.iter().any(|(s, _)| s == "+ Record"), "Show mode must not expose + Record");
    assert!(!all.iter().any(|(s, _)| s == "Edit scenes"), "Show mode must not expose Edit scenes");
    assert!(!all.iter().any(|(s, _)| s == "Exclusive"), "Show mode must not expose Exclusive toggle");

    let (_, bpm_r) = all.iter().find(|(s, _)| s.contains("120 BPM")).expect("120 BPM missing");
    let (_, tap_r) = all.iter().find(|(s, _)| s == "Tap").expect("Tap button missing");
    let view = Rect::from_min_size(Pos2::ZERO, WIDE);
    assert!(view.contains_rect(*bpm_r), "BPM clipped: {bpm_r:?}");
    assert!(view.contains_rect(*tap_r), "Tap clipped: {tap_r:?}");
    assert!(!bpm_r.intersects(*tap_r), "BPM {bpm_r:?} overlaps Tap {tap_r:?}");

    let mover_id = d.show.fixtures[0].id;
    d.select(mover_id, false);
    d.edit_lamps(|l| l.dim = 0.75);
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.4, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s.starts_with("Programmer holds ")), "Programmer warning missing in Show dock");
    assert!(all.iter().any(|(s, _)| s == "Clear"), "Clear button missing next to programmer warning");
}

#[test]
fn pixels_apply_and_cues_remove_stay_visible() {
    let (mut d, c) = desk();
    d.go_to(Screen::Pixels);
    let mover_id = d.show.fixtures[0].id;
    d.select(mover_id, false);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(WIDE.x, WIDE.y - 24.));
    assert_eq!(all.iter().filter(|(s, _)| s == "All").count(), 1, "Pixels screen should not duplicate fixture_select");
    for label in ["Apply to selected fixtures", "View on stage"] {
        let (_, r) = all.iter().find(|(s, _)| s == label).unwrap_or_else(|| panic!("Missing '{label}' in Pixels"));
        assert!(view.contains_rect(*r), "'{label}' at {r:?} clipped outside {view:?}");
    }

    d.go_to(Screen::Cues);
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.4, vec![]);
    let all = texts(&out);
    assert!(!d.show.cues.is_empty());
    let has_visible_remove = all.iter().any(|(s, r)| s == "×" && r.top() > 260. && r.right() <= WIDE.x - 295.);
    assert!(has_visible_remove, "Cues row remove '×' button missing or clipped on 1240x790: {:?}", all.iter().filter(|(s, _)| s == "×").collect::<Vec<_>>());
}

#[test]
fn remote_screen_renders_dedicated_panel() {
    let (mut d, c) = desk();
    d.go_to(Screen::Remote);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "LAN REMOTE SERVER"), "Remote panel missing LAN REMOTE SERVER");
    assert!(all.iter().any(|(s, _)| s == "Start LAN remote"), "Remote panel missing Start LAN remote");
    assert!(!all.iter().any(|(s, _)| s == "DMX monitor"), "Remote panel should not embed DMX monitor");

    d.go_to(Screen::Output);
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.4, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "DMX monitor"), "Outputs panel missing DMX monitor");
    assert!(all.iter().any(|(s, _)| s == "1–128"), "Outputs panel missing 1-128 segmented tab");
    assert!(!all.iter().any(|(s, _)| s == "LAN REMOTE SERVER"), "Outputs panel should not duplicate Remote server card");
}

#[test]
fn show_busk_and_group_masters_fit_cleanly() {
    let (mut d, c) = desk();
    d.go_to(Screen::Looks);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "Blind"), "Blind toggle missing in Program → Looks");
    assert!(all.iter().any(|(s, _)| s == "Focus"), "Focus camera button missing on stage HUD");

    d.go_to(Screen::Perform);
    d.show_dock_tab = 1;
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.4, vec![]);
    let all = texts(&out);
    for needle in ["Pads", "Busk", "Groups", "LIVE POSITION & COLOR", "LIVE FX ENGINE", "Pyro Safe"] {
        assert!(all.iter().any(|(s, _)| s == needle), "Missing '{needle}' on Show Busk tab");
    }

    d.show_dock_tab = 2;
    frame(&mut d, &c, WIDE, 0.5, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.6, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "Moving wash"), "Group submaster fader missing on Show Groups tab");
}

/// I3: on Show, Blind cannot be toggled by key, button or MIDI.
#[test]
fn blind_cannot_be_toggled_on_show() {
    let (mut d, c) = desk(); let mut t = 0.;
    d.show.midi = vec![serde_json::from_value(serde_json::json!({"status":144,"key":37,"target":"Blind toggle","scene":0})).unwrap()];
    d.go_to(Screen::Perform);
    for (blind, keys) in [(false, Modifiers::COMMAND), (true, Modifiers::COMMAND), (true, Modifiers { shift: true, ..Modifiers::COMMAND })] {
        d.blind = blind;
        t += 0.1; frame(&mut d, &c, WIDE, t, vec![key(Key::B, true, keys)]);
        t += 0.1; frame(&mut d, &c, WIDE, t, vec![key(Key::B, false, keys)]);
        assert_eq!(d.blind, blind, "{keys:?} changed Blind on Show");
        d.handle_midi_message(midi::Message::Control(0x90, 37, 127), None);
        d.handle_midi_message(midi::Message::Control(0x90, 37, 0), None);
        assert_eq!(d.blind, blind, "MIDI changed Blind on Show");
        d.set_blind(!blind); assert_eq!(d.blind, blind);
        d.apply_blind(); assert_eq!(d.blind, blind);
        t += 0.1; let out = frame(&mut d, &c, WIDE, t, vec![]);
        assert!(!texts(&out).iter().any(|(s, _)| s == "Apply Blind" || s == "Apply"), "Show offers Apply Blind");
    }
    d.blind = false; d.go_to(Screen::Looks);
    t += 0.1; frame(&mut d, &c, WIDE, t, vec![key(Key::B, true, Modifiers::COMMAND)]);
    assert!(d.blind, "Cmd+B still works outside Show");
}

/// M: on Show, Shift+F (focus) does not also strobe; Shift alone still strobes.
#[test]
fn shift_f_on_show_does_not_strobe() {
    let (mut d, c) = desk(); d.go_to(Screen::Perform);
    let held = |d: &mut Desk, t: f64, shift: bool, events: Vec<Event>| {
        let _ = c.run(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WIDE)), time: Some(t), events, focused: true,
            modifiers: if shift { Modifiers::SHIFT } else { Modifiers::NONE }, ..Default::default() }, |ctx| d.ui(ctx));
    };
    held(&mut d, 0.1, false, vec![]);
    held(&mut d, 0.2, true, vec![key(Key::F, true, Modifiers::SHIFT)]);
    assert!(!d.strobe, "Shift+F pressed together must not strobe");
    held(&mut d, 0.3, true, vec![]);
    assert!(!d.strobe, "F still down");
    held(&mut d, 0.4, true, vec![key(Key::F, false, Modifiers::SHIFT)]);
    held(&mut d, 0.5, true, vec![]);
    assert!(!d.strobe, "F released, Shift still held from the Shift+F chord");
    held(&mut d, 0.6, false, vec![]);
    held(&mut d, 0.7, true, vec![]);
    assert!(d.strobe, "Shift alone still strobes on Show");
    held(&mut d, 0.8, false, vec![]);
    assert!(!d.strobe);
}

/// Shift pressed while Tab (freeze) or a flash-scene key is already held still strobes on Show:
/// only a key pressed during Shift makes a chord.
#[test]
fn shift_strobes_while_freeze_or_flash_is_held() {
    for (held_key, what) in [(Key::Tab, "freeze"), (Key::Num8, "flash scene")] {
        let (mut d, c) = desk(); d.go_to(Screen::Perform);
        let run = |d: &mut Desk, t: f64, shift: bool, events: Vec<Event>| {
            let _ = c.run(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WIDE)), time: Some(t), events, focused: true,
                modifiers: if shift { Modifiers::SHIFT } else { Modifiers::NONE }, ..Default::default() }, |ctx| d.ui(ctx));
        };
        run(&mut d, 0.1, false, vec![]);
        run(&mut d, 0.2, false, vec![key(held_key, true, Modifiers::NONE)]);
        run(&mut d, 0.3, false, vec![]);
        run(&mut d, 0.4, true, vec![]);
        if held_key == Key::Tab { assert!(d.freeze.as_ref().is_some_and(|f| f.0), "freeze held"); } else { assert!(d.flash_held.is_some(), "flash held"); }
        assert!(d.strobe, "Shift while {what} is held must strobe");
        run(&mut d, 0.5, true, vec![key(Key::F, true, Modifiers::SHIFT)]);
        assert!(!d.strobe, "a key pressed during Shift is a chord");
    }
}

/// m-1: key-repeat of a held key is not a chord: Shift still strobes.
#[test]
fn key_repeat_does_not_cancel_shift_strobe() {
    let (mut d, c) = desk(); d.go_to(Screen::Perform);
    let run = |d: &mut Desk, t: f64, shift: bool, events: Vec<Event>| {
        let _ = c.run(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WIDE)), time: Some(t), events, focused: true,
            modifiers: if shift { Modifiers::SHIFT } else { Modifiers::NONE }, ..Default::default() }, |ctx| d.ui(ctx));
    };
    run(&mut d, 0.1, false, vec![]);
    run(&mut d, 0.2, false, vec![key(Key::Num8, true, Modifiers::NONE)]);
    run(&mut d, 0.3, true, vec![]);
    assert!(d.strobe);
    run(&mut d, 0.4, true, vec![Event::Key { key: Key::Num8, physical_key: None, pressed: true, repeat: true, modifiers: Modifiers::SHIFT }]);
    assert!(d.strobe, "a repeat of the held flash key must not stop the strobe");
}
