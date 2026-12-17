use super::*;
use crate::{checks::Scratch, desk::{Desk, FileAction}, model::Show};
use crate::mode::{self, Mode, Screen};
use egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};

#[test]
fn old_cueframe_show_opens_and_saves_as_lumora() {
    let dir = Scratch::new("legacy-ext");
    let path = dir.0.join("night.cueframe");
    files::save(&path, &Show::demo()).unwrap();
    let mut d = Desk::open_document(&path).unwrap();
    assert!(d.path.is_none());
    assert_eq!(d.source_path.as_deref(), Some(path.as_path()));
    d.show.name = "Renamed".into();
    d.save_current();
    assert_eq!(d.file, Some(FileAction::Save));
    assert!(d.filename.ends_with("night.lumora"));
    let dest = std::path::PathBuf::from(&d.filename);
    d.do_file(FileAction::Save, dest.clone()).unwrap();
    assert!(!d.dirty);
    assert_eq!(d.path.as_deref(), Some(dest.as_path()));
    assert_eq!(files::open(&dest).unwrap().0.name, "Renamed");
    assert_eq!(files::open(&path).unwrap().0.name, "Nightfall");
}

#[test]
fn normalize_write_path_enforces_unified_extensions() {
    use std::path::PathBuf;
    assert_eq!(FileAction::Save.normalize_write_path(PathBuf::from("Concert v1.2")), PathBuf::from("Concert v1.2.lumora"));
    assert_eq!(FileAction::Save.normalize_write_path(PathBuf::from("legacy.cueframe")), PathBuf::from("legacy.lumora"));
    assert_eq!(FileAction::Save.normalize_write_path(PathBuf::from("legacy.json")), PathBuf::from("legacy.lumora"));
    assert_eq!(FileAction::Patch.normalize_write_path(PathBuf::from("patch v2.0")), PathBuf::from("patch v2.0.csv"));
    assert_eq!(FileAction::Report.normalize_write_path(PathBuf::from("report")), PathBuf::from("report.txt"));
    assert_eq!(FileAction::Movie.normalize_write_path(PathBuf::from("demo")),PathBuf::from("demo.mov"));
    assert_eq!(FileAction::View.normalize_write_path(PathBuf::from("shot.1")), PathBuf::from("shot.1.png"));
    assert_eq!(FileAction::Client.normalize_write_path(PathBuf::from("stage.htm")), PathBuf::from("stage.html"));
}

#[test]
fn stage_work_light_and_bloom_persist_in_lumora_file() {
    let dir = Scratch::new("stage-lighting");
    let path = dir.0.join("lit.lumora");
    let mut d = Desk::default();
    d.work_light = 0.65;
    d.bloom_strength = 0.85;
    d.do_file(FileAction::Save, path.clone()).unwrap();
    let reopened = Desk::open_document(&path).unwrap();
    assert!((reopened.work_light - 0.65).abs() < 1e-4);
    assert!((reopened.bloom_strength - 0.85).abs() < 1e-4);

    let legacy_path = dir.0.join("no_wl.lumora");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["stage"].as_object_mut().unwrap().remove("work_light");
    v["stage"].as_object_mut().unwrap().remove("bloom");
    std::fs::write(&legacy_path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let legacy = Desk::open_document(&legacy_path).unwrap();
    assert!((legacy.work_light - 0.18).abs() < 1e-4);
    assert!((legacy.bloom_strength - 0.42).abs() < 1e-4);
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
fn icon_draws_the_l_and_three_beams() {
    let i = brand::icon_image(64);
    let at = |x: usize, y: usize| i.pixels[y * 64 + x].to_array();
    assert_eq!(i.size, [64, 64]);
    assert_eq!(at(0, 0)[3], 0);
    // The tile darkens from top to bottom.
    let (top, bottom) = (at(32, 2), at(56, 61));
    assert_eq!(top[3], 255);
    assert!(top[..3].iter().zip(&bottom[..3]).all(|(t, b)| t > b), "{top:?} {bottom:?}");
    // Stem, foot, then the beams from top to bottom: amber, orange, ember.
    assert_eq!(at(19, 31), style::INK.to_array());
    assert_eq!(at(40, 46), style::INK.to_array());
    assert_eq!(at(30, 20), style::ACCENT_HI.to_array());
    assert_eq!(at(38, 24), [255, 154, 74, 255]);
    assert_eq!(at(42, 30), [255, 107, 61, 255]);
}

#[test]
fn small_icons_draw_two_wider_beams() {
    let i = brand::icon_image(32);
    let warm = i.pixels.iter().filter(|p| { let [r, g, b, _] = p.to_array(); r > 200 && g < 220 && b < 120 }).count();
    let hues: std::collections::BTreeSet<_> = i.pixels.iter().map(|p| p.to_array()).filter(|&[r, g, b, a]| a == 255 && r == 255 && b < 100 && g < 200).collect();
    assert!(warm > 20, "{warm}");
    assert!(hues.contains(&style::ACCENT_HI.to_array()) && hues.contains(&[255, 107, 61, 255]));
    assert!(!hues.contains(&[255, 154, 74, 255]), "the middle beam is left out");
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
    brand::app_icon_png(&path, false).unwrap();
    let png = image::open(&path).unwrap().to_rgba8();
    assert_eq!(png.dimensions(), (1024, 1024));
    // 824 px tile centred: 100 px of clear margin on every side.
    assert_eq!(png.get_pixel(99, 512).0[3], 0);
    assert_eq!(png.get_pixel(924, 512).0[3], 0);
    assert_eq!(png.get_pixel(512, 150).0, [22, 21, 25, 255]);
    // Half-covered pixels on the rounded corners keep the tile colour of their row; premultiplied output would darken them.
    let tile = |y: u32| { let t = (y as f32 + 0.5 - 100.) / 824.; [23. - 15. * t, 22. - 14. * t, 26. - 16. * t] };
    let edge: Vec<_> = png.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 40 && p.0[3] < 215).collect();
    assert!(!edge.is_empty());
    for (_, y, p) in edge { for (got, want) in p.0[..3].iter().zip(tile(y)) { assert!((*got as f32 - want).abs() <= 2., "{y} {p:?}"); } }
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
fn live_led_inspector_localizes_wall_and_floor_controls() {
    use crate::{i18n::{tr, Lang}, stage_tools::Content};
    let (mut desk, ctx) = desk();
    let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(270., 1600.));
    for kind in ["LED wall", "LED floor"] {
        let index = model::OBJECTS.iter().position(|(k, _)| *k == kind).unwrap();
        let id = desk.show.add_object(index).unwrap();
        for lang in Lang::ALL {
            desk.lang = lang;
            for content in [Content::Imag, Content::Syphon] {
                desk.show.stage.objects.last_mut().unwrap().surface.content = content;
                let out = ctx.run(egui::RawInput { screen_rect: Some(bounds), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| desk.surface_controls(ui, id));
                });
                let labels = texts(&out);
                let keys: &[&str] = match content {
                    Content::Imag => &["IMAG camera", "Camera position (m)", "Target (m)", "Vertical FOV"],
                    _ if cfg!(target_os = "macos") => &[
                        "Syphon", "Server name", "Refresh", "Syphon servers",
                        "The first active Syphon screen feeds mapped LED bars.",
                    ],
                    _ => &["Syphon", "Server name", "Syphon requires macOS."],
                };
                for key in keys {
                    assert!(labels.iter().any(|(s, r)| s == tr(lang, key) && bounds.contains_rect(*r)),
                        "{kind} {lang:?} missing or clipped {key}");
                }
            }
        }
    }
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

#[test]
fn shortcuts_cover_stage_tools_camera_programmer_and_cues() {
    let (mut d, c) = desk();
    let mut t = 0.0;
    d.go_to(Screen::Stage);
    for (k, want_tool) in [(Key::Q, 0), (Key::W, 1), (Key::E, 3), (Key::R, 2), (Key::B, 4)] {
        t += 0.05;
        frame(&mut d, &c, WIDE, t, vec![key(k, true, Modifiers::NONE)]);
        assert_eq!(d.tool, want_tool, "stage tool key {k:?}");
        t += 0.02;
        frame(&mut d, &c, WIDE, t, vec![key(k, false, Modifiers::NONE)]);
    }
    d.tool = 1;
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::X, true, Modifiers::NONE)]);
    assert_eq!(d.axis_lock, Some(0));
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::X, false, Modifiers::NONE)]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::X, true, Modifiers::NONE)]);
    assert_eq!(d.axis_lock, None);

    // Smooth camera preset via Option+1..5
    for (k, want_preset) in [(Key::Num1, 1), (Key::Num2, 0), (Key::Num3, 2), (Key::Num4, 3), (Key::Num5, 4)] {
        t += 0.05;
        frame(&mut d, &c, WIDE, t, vec![key(k, true, Modifiers::ALT)]);
        assert_eq!(d.cam_goal.unwrap().preset, want_preset, "camera preset {k:?}");
    }

    // Work light toggle via Option+W
    let wl0 = d.work_light;
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::W, true, Modifiers::ALT)]);
    assert!((d.work_light - wl0).abs() > 0.1);

    // Programmer shortcuts: Locate, Dimmer Full/0%, Odd/Even, Cue GO/Back
    d.go_to(Screen::Looks);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::A, true, Modifiers::COMMAND)]);
    assert_eq!(d.sel.len(), d.show.fixtures.len());
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, true, Modifiers::COMMAND)]);
    let first_id = d.show.fixtures[0].id;
    assert!((d.base(first_id).dim - 1.0).abs() < 1e-4);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::Num0, true, Modifiers::ALT)]);
    assert!(d.base(first_id).dim < 1e-4);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::ArrowRight, true, Modifiers::COMMAND)]);
    assert_eq!(d.cue, Some(0));
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::ArrowRight, false, Modifiers::COMMAND)]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::ArrowRight, true, Modifiers::COMMAND)]);
    assert_eq!(d.cue, Some(1));
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::ArrowRight, false, Modifiers::COMMAND)]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::ArrowLeft, true, Modifiers::COMMAND)]);
    assert_eq!(d.cue, Some(0));
}

#[test]
fn command_palette_searches_executes_and_respects_show_mode() {
    let (mut d, c) = desk();
    let mut t = 0.0;
    frame(&mut d, &c, WIDE, t, vec![]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::K, true, Modifiers::COMMAND)]);
    assert!(d.palette_open);
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::K, false, Modifiers::COMMAND)]);

    // Close palette via Escape, switch to Show mode, reopen via Cmd+K
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::Escape, true, Modifiers::NONE)]);
    assert!(!d.palette_open);
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::Escape, false, Modifiers::NONE)]);
    d.go_to(Screen::Perform);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::K, true, Modifiers::COMMAND)]);
    assert!(d.palette_open);
    t += 0.02;
    frame(&mut d, &c, WIDE, t, vec![key(Key::K, false, Modifiers::COMMAND)]);
    d.palette_query = "Locate".into();
    t += 0.05;
    let out = frame(&mut d, &c, WIDE, t, vec![]);
    assert!(!texts(&out).iter().any(|(s, _)| s.contains("Locate Selected")));

    // Search for Camera Front and press Enter
    d.palette_query = "Front View".into();
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::Enter, true, Modifiers::NONE)]);
    assert!(!d.palette_open);
    assert_eq!(d.screen, Screen::Perform);
    assert_eq!(d.cam_goal.unwrap().preset, 1);
}

#[test]
fn stage_align_distribute_mirror_and_duplicate_work() {
    let mut show = Show::default();
    let ids = show.patch(0, "Mover", 1, 1, 3, false).unwrap();
    for (i, &id) in ids.iter().enumerate() {
        let f = show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
        f.pos = model::v([-4.0, -1.0, 5.0][i], [4.0, 5.5, 6.5][i], -2.0);
    }
    let mut d = Desk::new(show);
    d.sel = ids.iter().copied().collect();

    d.distribute_selected(0);
    let xs: Vec<f32> = ids.iter().map(|id| d.show.fixture(*id).unwrap().pos.x).collect();
    assert!((xs[0] + 4.0).abs() < 1e-4 && (xs[1] - 0.5).abs() < 1e-4 && (xs[2] - 5.0).abs() < 1e-4);

    d.align_selected(1);
    for id in &ids {
        assert!((d.show.fixture(*id).unwrap().pos.y - 5.333333).abs() < 1e-3);
    }

    let before_count = d.show.fixtures.len();
    d.sel = std::collections::BTreeSet::from([ids[0]]);
    d.duplicate_selection();
    assert_eq!(d.show.fixtures.len(), before_count + 1);
}

#[test]
fn smooth_camera_converges_and_manual_orbit_cancels_goal() {
    let (mut d, _) = desk();
    d.set_camera_view(2);
    let goal = d.cam_goal.unwrap();
    for _ in 0..40 {
        if d.camera.step_toward(&goal, 0.05) {
            d.cam_goal = None;
            break;
        }
    }
    assert!(d.cam_goal.is_none());
    assert_eq!(d.camera.preset, 2);
}

#[test]
fn gpu_frame_prep_populates_dynamic_lights_and_work_light() {
    let (mut d, _) = desk();
    d.work_light = 0.65;
    d.bloom_strength = 0.75;
    d.live = d.source();
    let input = d.gpu_frame(640, 360);
    assert!((input.work_light - 0.65).abs() < 1e-4);
    assert!((input.bloom_strength - 0.75).abs() < 1e-4);
    assert!(input.stage_lights_col.iter().any(|c| c[3] > 0.01));
}

#[test]
fn stage_capture_visual_settings_persist_and_feed_gpu_frame() {
    let dir = Scratch::new("capture-visuals");
    let path = dir.0.join("capture.lumora");
    let (mut d, _) = desk();
    d.floor_gloss = 0.88;
    d.lens_flare = 1.05;
    d.show.stage.haze = 0.72;
    d.live = d.source();

    let input = d.gpu_frame(800, 450);
    assert!((input.floor_gloss - 0.88).abs() < 1e-4);
    assert!((input.lens_flare - 1.05).abs() < 1e-4);
    assert!((input.haze - 0.72).abs() < 1e-4);
    assert_eq!(input.stage_lights_pos.len(), 16);

    d.do_file(FileAction::Save, path.clone()).unwrap();
    let reopened = Desk::open_document(&path).unwrap();
    assert!((reopened.floor_gloss - 0.88).abs() < 1e-4);
    assert!((reopened.lens_flare - 1.05).abs() < 1e-4);

    let legacy_path = dir.0.join("old_no_gloss.lumora");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v["stage"].as_object_mut().unwrap().remove("floor_gloss");
    v["stage"].as_object_mut().unwrap().remove("lens_flare");
    std::fs::write(&legacy_path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let legacy = Desk::open_document(&legacy_path).unwrap();
    assert!((legacy.floor_gloss - 0.55).abs() < 1e-4);
    assert!((legacy.lens_flare - 0.65).abs() < 1e-4);
}

#[test]
fn layout_2d_view_modes_filter_and_selection_work() {
    let (mut d, c) = desk();
    let total = d.show.fixtures.len();
    assert!(total >= 4);

    // ⌥L cycles 3D -> Split -> 2D -> 3D
    assert_eq!(d.stage_view_mode, 0);
    let mut t = 0.1;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, true, Modifiers::ALT)]);
    assert_eq!(d.stage_view_mode, 1);

    // Render Split 3D + 2D at wide and narrow widths across Stage, Looks, Perform
    for scr in [Screen::Stage, Screen::Looks, Screen::Perform] {
        d.go_to(scr);
        t += 0.05;
        frame(&mut d, &c, WIDE, t, vec![]);
        t += 0.05;
        frame(&mut d, &c, egui::vec2(660., 480.), t, vec![]);
    }

    // ⌥L -> 2D Layout View (release L first so egui registers a fresh press)
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, false, Modifiers::ALT)]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, true, Modifiers::ALT)]);
    assert_eq!(d.stage_view_mode, 2);
    for proj in [0, 1, 2] {
        d.layout_proj = proj;
        t += 0.05;
        frame(&mut d, &c, WIDE, t, vec![]);
    }

    // ⌥L -> back to 3D Stage View
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, false, Modifiers::ALT)]);
    t += 0.05;
    frame(&mut d, &c, WIDE, t, vec![key(Key::L, true, Modifiers::ALT)]);
    assert_eq!(d.stage_view_mode, 0);

    // Odd / Even / Invert selection helpers
    d.sel = d.show.fixtures.iter().map(|f| f.id).collect();
    d.select_odd_even(false);
    let odd_count = d.sel.len();
    assert_eq!(odd_count, total.div_ceil(2));
    d.invert_selection();
    assert_eq!(d.sel.len(), total - odd_count);
}

#[test]
fn gpu_frame_refl_plane_y_tracks_stage_platform_and_height() {
    let (mut d, _) = desk();
    d.show.stage.platform = true;
    d.show.stage.height = 1.45;
    d.live = d.source();
    let with_platform = d.gpu_frame(640, 360);
    assert!((with_platform.refl_plane_y - 1.45).abs() < 1e-4);

    d.show.stage.platform = false;
    let without_platform = d.gpu_frame(640, 360);
    assert!(without_platform.refl_plane_y.abs() < 1e-6);
}

#[test]
fn ordered_selection_preserves_reverses_centers_and_splits_odd_even() {
    let (mut d, _) = desk();
    assert!(d.show.fixtures.len() >= 5);
    let ids: Vec<u32> = d.show.fixtures.iter().take(5).map(|f| f.id).collect();
    let custom = vec![ids[4], ids[1], ids[3], ids[0], ids[2]];

    // Deduplicates while preserving exact user-defined order
    d.set_selection_ordered(vec![custom[0], custom[1], custom[0], custom[2], custom[3], custom[4], custom[2]]);
    assert_eq!(d.sel_order, custom);
    assert_eq!(d.sel.len(), 5);

    // Reverse selection order
    d.reverse_selection_order();
    let rev: Vec<u32> = custom.iter().copied().rev().collect();
    assert_eq!(d.sel_order, rev);

    // Center-out on odd count (5): [mid, mid-1, mid+1, mid-2, mid+2]
    d.set_selection_ordered(custom.clone());
    d.center_out_selection_order();
    assert_eq!(d.sel_order, vec![custom[2], custom[1], custom[3], custom[0], custom[4]]);

    // Center-out on even count (4): [1, 2, 0, 3]
    let four = vec![ids[3], ids[1], ids[4], ids[0]];
    d.set_selection_ordered(four.clone());
    d.center_out_selection_order();
    assert_eq!(d.sel_order, vec![four[1], four[2], four[0], four[3]]);

    // Odd/Even selection follows sel_order (not fixture ID order)
    d.set_selection_ordered(custom.clone());
    d.select_odd_even(false);
    assert_eq!(d.sel_order, vec![custom[0], custom[2], custom[4]]);

    d.set_selection_ordered(custom.clone());
    d.select_odd_even(true);
    assert_eq!(d.sel_order, vec![custom[1], custom[3]]);
}

#[test]
fn layout_2d_persists_backward_compatibly_and_arrange_renders_wide_and_narrow() {
    use crate::model::Layout2D;
    use std::collections::{BTreeMap, BTreeSet};

    let dir = Scratch::new("layout-2d-roundtrip");
    let path = dir.0.join("custom_layout.lumora");
    let (mut d, c) = desk();
    let f0 = d.show.fixtures[0].id;
    let f1 = d.show.fixtures[1].id;
    let f2 = d.show.fixtures[2].id;

    let mut positions = BTreeMap::new();
    positions.insert(f0, [-3.5, 2.25]);
    positions.insert(f1, [0.0, 2.25]);
    positions.insert(f2, [3.5, 2.25]);
    let mut grid = BTreeMap::new();
    grid.insert(f0, [-2, 1]);
    grid.insert(f1, [0, 1]);
    grid.insert(f2, [2, 1]);
    let custom_layout = Layout2D { name: "FOH Arc".into(), positions, grid };
    d.show.layouts.push(custom_layout.clone());
    d.active_layout = 1;

    // Save & reload `.lumora` with custom Layout2D
    d.do_file(FileAction::Save, path.clone()).unwrap();
    let reopened = Desk::open_document(&path).unwrap();
    assert_eq!(reopened.show.layouts.len(), 1);
    assert_eq!(reopened.show.layouts[0], custom_layout);

    // Older `.lumora` without `layouts` field loads cleanly with empty layouts
    let legacy_path = dir.0.join("legacy_no_layouts.lumora");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("layouts");
    std::fs::write(&legacy_path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let legacy = Desk::open_document(&legacy_path).unwrap();
    assert!(legacy.show.layouts.is_empty());

    // Removing a fixture prunes its entries from every custom layout
    let mut pruned = reopened.show.clone();
    pruned.remove_fixtures(&BTreeSet::from([f1]));
    assert!(!pruned.layouts[0].positions.contains_key(&f1));
    assert!(!pruned.layouts[0].grid.contains_key(&f1));
    assert!(pruned.layouts[0].positions.contains_key(&f0));

    // Validation rejects non-finite coordinates and >32 layouts
    let mut bad = reopened.show.clone();
    bad.layouts[0].positions.insert(f0, [f32::NAN, 1.0]);
    assert!(files::validate(&bad).is_err());
    let mut too_many = reopened.show.clone();
    too_many.layouts = (0..33).map(|i| Layout2D { name: format!("L{i}"), ..Default::default() }).collect();
    assert!(files::validate(&too_many).is_err());

    // Render 2D Arrange mode across projections (Top, Front, Grid) and custom layout at wide & narrow sizes
    d.go_to(Screen::Looks);
    d.stage_view_mode = 2;
    d.layout_arrange = true;
    d.layout_show_order = true;
    d.set_selection_ordered(vec![f2, f0, f1]);
    let mut t = 0.1;
    for size in [WIDE, Vec2::new(660., 480.)] {
        for proj in [0, 1, 2] {
            d.layout_proj = proj;
            t += 0.05;
            frame(&mut d, &c, size, t, vec![]);
        }
    }
    // Also render Split 3D + 2D in Arrange mode at wide & narrow sizes
    d.stage_view_mode = 1;
    for size in [WIDE, Vec2::new(660., 480.)] {
        t += 0.05;
        frame(&mut d, &c, size, t, vec![]);
    }
}

#[test]
fn liquid_glass_modes_render_cleanly_across_screens() {
    use crate::ui_kit::{self, GlassMode};

    let (mut d, c) = desk();
    assert_eq!(ui_kit::glass_mode(&c), GlassMode::Tinted);
    assert_eq!(GlassMode::ALL, [GlassMode::Tinted, GlassMode::Clear, GlassMode::Solid]);
    assert_eq!(GlassMode::Tinted.as_u8(), 0);
    assert_eq!(GlassMode::Clear.as_u8(), 1);
    assert_eq!(GlassMode::Solid.as_u8(), 2);

    let mut t = 0.0;
    for mode in GlassMode::ALL {
        ui_kit::set_glass_mode(&c, mode);
        assert_eq!(ui_kit::glass_mode(&c), mode);
        for size in [WIDE, Vec2::new(640., 460.)] {
            for screen in Screen::ALL {
                d.go_to(screen);
                t += 0.05;
                frame(&mut d, &c, size, t, vec![]);
                t += 0.05;
                let out = frame(&mut d, &c, size, t, vec![]);
                assert_eq!(d.screen, screen, "{mode:?} {size:?}");
                assert!(!out.shapes.is_empty(), "empty frame for {mode:?} {screen:?} {size:?}");
            }
        }
    }
}

#[test]
fn preview_quality_caps_internal_buffer_but_preserves_aspect(){
    assert_eq!(crate::render::preview_size(1920,1080,2),(1440,810));
    assert_eq!(crate::render::preview_size(1920,1080,3),(1920,1080));
    assert_eq!(crate::render::preview_size(640,360,0),(640,360));
}

#[test]
fn beam_visibility_affects_only_air_and_roundtrips() {
    let mut d = Desk::default();
    d.live = d.source();
    let levels = output::frames(&d.show, &d.live, 0.);
    let input = d.gpu_frame(800, 450);
    assert!(input.beams.iter().any(|b| b.haze_gain > 0.));
    for scale in [0., 2.] {
        d.show.stage.beam_visibility = scale;
        let frame = d.gpu_frame(800, 450);
        assert_eq!(input.beams.len(), frame.beams.len());
        for (a, b) in input.beams.iter().zip(&frame.beams) {
            assert!((a.haze_gain * scale - b.haze_gain).abs() < 1e-5);
            assert_eq!(a.pool_energy, b.pool_energy);
        }
        assert_eq!(output::frames(&d.show, &d.live, 0.), levels);
    }
    let saved = serde_json::to_string(&d.show.stage).unwrap();
    let stage: model::Stage = serde_json::from_str(&saved).unwrap();
    assert_eq!(stage.beam_visibility, 2.);
    assert_eq!(serde_json::from_str::<model::Stage>("{}").unwrap().beam_visibility, 1.);
    d.show.stage.haze = 0.;
    assert!(d.gpu_frame(800, 450).beams.iter().all(|b| b.haze_gain == 0.));
    d.show.stage.beam_visibility = 3.1;
    assert!(files::validate(&d.show).is_err());
}

#[test]
fn opening_the_timecode_editor_preserves_generated_cues_and_zero_holds(){
    let (mut d,c)=desk();
    d.show.music=Some(synthetic_wave5_track());
    d.show.cues.clear();
    d.generate_first_show().unwrap();
    assert!(d.show.cues.iter().any(|row|row.hold==0. && row.is_generated()));
    let original=d.show.cues.clone();
    d.dirty=false;
    d.go_to(Screen::Cues);
    for i in 0..3{
        let view=frame(&mut d,&c,WIDE,0.1*(i+1) as f64,vec![]);
        for (row,before) in d.show.cues.iter().zip(&original){
            assert_eq!(row,before);
        }
        assert!(!d.dirty);
        if i>0{
            let labels=texts(&view);
            assert!(labels.iter().any(|(s,_)|s.starts_with("01+")));
        }
    }
}

#[test]
fn movement_controls_keep_the_full_cue_name_and_change_only_the_position_fade() {
    let (mut d,c)=desk();
    let mut row=d.show.cues[0].clone();
    row.track=d.show.tracks.len();
    d.show.tracks.push("Beams & Movers".into());
    row.name="[AI] Beams & Movers · Wave 2".into();
    row.generated=Some(true);
    row.at=4.;
    row.fade=0.5;
    row.delay=0.25;
    row.hold=0.;
    row.pos_fade=Some(3.725);
    assert!((row.end_time()-7.975).abs()<0.001);
    d.show.cues=vec![row.clone()];
    d.go_to(Screen::Cues);
    d.add_or_select_media_slot(synthetic_wave5_track());
    let size=WIDE;
    let mut t=0.2;
    frame(&mut d,&c,size,0.1,vec![]);
    let all=texts(&frame(&mut d,&c,size,t,vec![]));
    assert!(all.iter().any(|(s,r)|s=="×" && r.top()>600. && r.right()<=size.x-295. && r.bottom()<=size.y-32.));
    assert!(all.iter().any(|(s,_)|s=="Wave 2"));
    assert_eq!(d.show.cues[0],row);
    let reset=all.iter().find(|(s,_)|s=="↺").unwrap().1.center();
    let out=press_at(&mut d,&c,size,&mut t,reset);
    assert_eq!(d.show.cues[0].pos_fade,None);
    assert!(!d.show.cues[0].is_generated());
    assert!(texts(&out).iter().any(|(s,_)|s=="Wave 2"));
    let separate=texts(&out).into_iter().find(|(s,_)|s=="= Fade").unwrap().1.center();
    press_at(&mut d,&c,size,&mut t,separate);
    let edited=&d.show.cues[0];
    assert_eq!(edited.pos_fade,Some(0.5));
    assert_eq!((edited.fade,edited.at,edited.delay),(0.5,4.,0.25));
    assert_eq!(edited.name,row.name);
}

#[test]
fn beam_combo_choices_keep_parallel_lines_or_restore_mirroring() {
    use crate::auto_director::BeamCombo;
    let (mut d,c)=desk();
    d.go_to(Screen::Cues);
    assert_eq!(d.ai_cfg.beam_combo,BeamCombo::Mix);
    let original=d.show.cues.clone();
    let mut t=0.1;
    frame(&mut d,&c,WIDE,t,vec![]);
    for (label,expected,parallel) in [
        ("Parallel",BeamCombo::Chase,true),
        ("Combo · Pair chase",BeamCombo::Chase,true),
        ("Inward spiral",BeamCombo::Spiral,false),
        ("Combo · Inward spiral",BeamCombo::Spiral,false),
        ("Prism beams",BeamCombo::Prism,false),
        ("Combo · Prism beams",BeamCombo::Prism,false),
        ("Slow",BeamCombo::Prism,false),
    ] {
        t+=0.1;
        let labels=texts(&frame(&mut d,&c,WIDE,t,vec![]));
        let rect=labels.iter().find(|(s,_)|s.starts_with(label)).unwrap_or_else(||panic!("missing {label}")).1;
        assert!(Rect::from_min_size(Pos2::ZERO,WIDE).contains_rect(rect));
        press_at(&mut d,&c,WIDE,&mut t,rect.center());
        assert_eq!((d.ai_cfg.beam_combo,d.ai_cfg.parallel_beams),(expected,parallel),"{label}");
        assert_eq!(d.show.cues,original);
    }
    assert_eq!((d.ai_cfg.prism_rays,d.ai_cfg.hit_rate),(8,crate::auto_director::HitRate::Slow));
}

#[test]
fn changing_motion_waits_for_regeneration_and_keeps_the_brief() {
    use crate::auto_director::MotionGenre;
    let (mut d,c)=desk();
    d.go_to(Screen::Cues);
    let dir=Scratch::new("motion-compare");
    d.path=Some(dir.0.join("original.lumora"));
    d.ai_cfg.brief="EDM festival".into();
    d.show.music=Some(synthetic_wave5_track());
    d.show.cues.clear();
    d.generate_first_show().unwrap();
    let solo=crate::model::Cue{name:"Manual GO".into(),track:0,scene:d.show.scenes[0].id,timed:false,..Default::default()};
    d.show.cues.push(solo.clone());
    let before=d.show.cues.clone();
    let mut t=0.1;
    let size=Vec2::new(1440.,900.);
    frame(&mut d,&c,size,t,vec![]);
    t+=0.1;
    let labels=texts(&frame(&mut d,&c,size,t,vec![]));
    for name in ["Auto · EDM","Ballad","Rock","Hip-Hop / R&B","Pop / Dance","Static","Techno / House"] {
        let r=labels.iter().find(|(s,_)|s==name).unwrap_or_else(||panic!("missing {name}")).1;
        assert!(Rect::from_min_size(Pos2::ZERO,size).contains_rect(r),"{name} {r:?}");
        if name=="Techno / House"{press_at(&mut d,&c,size,&mut t,r.center());}
    }
    assert_eq!(d.ai_cfg.motion_genre,MotionGenre::Techno);
    assert!(labels.iter().any(|(s,_)|s=="Mirror"));
    assert!(!d.ai_cfg.parallel_beams);
    let parallel=labels.iter().find(|(s,_)|s=="Parallel").unwrap().1.center();
    press_at(&mut d,&c,size,&mut t,parallel);
    assert!(d.ai_cfg.parallel_beams);
    assert_eq!(d.ai_cfg.brief,"EDM festival");
    assert_eq!(d.show.cues,before);
    assert!(d.dirty && d.alternate.is_none());
    let button=labels.iter().find(|(s,_)|s=="Create B · Beams").unwrap().1.center();
    let lane=d.show.tracks.iter().position(|s|s==crate::auto_director::MOTION_TRACK).unwrap();
    d.tc.locked.insert(lane);
    press_at(&mut d,&c,size,&mut t,button);
    assert!(d.alternate.is_none());
    d.tc.locked.remove(&lane);
    press_at(&mut d,&c,size,&mut t,button);
    let b=&d.alternate.as_ref().unwrap_or_else(||panic!("{}",d.msg)).show;
    assert_eq!(d.show.cues,before);
    assert!(b.cues.contains(&solo));
    assert_eq!(before.iter().filter(|c|c.track!=lane).collect::<Vec<_>>(),b.cues.iter().filter(|c|c.track!=lane).collect::<Vec<_>>());
    assert!(b.cues.iter().any(|c|c.name.contains("Fold")));
}

#[test]
fn compact_vietnamese_cues_can_scroll_to_the_motion_controls(){
    for size in [Vec2::new(640.,460.),Vec2::new(800.,550.)] {
        let (mut d,c)=desk();
        d.lang=crate::i18n::Lang::Vi;
        d.show.cues.clear();
        d.add_or_select_media_slot(synthetic_wave5_track());
        d.generate_first_show().unwrap();
        d.go_to(Screen::Cues);
        let mut t=0.1;
        frame(&mut d,&c,size,t,vec![]);
        let mut found=false;
        for _ in 0..12 {
            t+=0.1;
            let view=frame(&mut d,&c,size,t,vec![
                Event::PointerMoved(Pos2::new(265.,350.)),
                Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:Vec2::new(0.,-44.),modifiers:Modifiers::NONE}
            ]);
            let all=texts(&view);
            if let Some((_,r))=all.iter().find(|(s,r)|s=="Tạo bản B · Beam" && r.bottom()<size.y-40.) {
                assert!(r.right()<size.x);
                for name in ["Đội hình tia","Đối xứng","Song song"] {
                    assert!(all.iter().any(|(s,rect)|s==name && rect.right()<size.x && rect.bottom()<size.y-40.),"{name} at {size:?}");
                }
                found=true;
                break;
            }
        }
        assert!(found,"missing motion controls at {size:?}");
    }
}

#[test]
fn music_map_keeps_the_song_and_original_cues_when_trying_a_new_rate() {
    use crate::auto_director::HitRate;
    for size in [Vec2::new(640.,460.),WIDE] {
        let (mut d,c)=desk();
        let dir=Scratch::new("map-rate");
        d.path=Some(dir.0.join("original.lumora"));
        d.go_to(Screen::Cues);
        d.show.music=Some(synthetic_wave5_track());
        d.show.cues.clear();
        d.generate_first_show().unwrap();
        let original=d.show.cues.clone();
        let bpm=d.show.bpm;
        let mut t=0.1;
        frame(&mut d,&c,size,t,vec![]);
        for (label,zoom) in [("Music map",1),("Slow",1),("+",2),("Full song",1),("Create B",1)] {
            t+=0.1;
            let all=texts(&frame(&mut d,&c,size,t,vec![]));
            let rect=all.iter().find(|(s,_)|s==label).unwrap_or_else(||panic!("missing {label} at {size:?}")).1;
            assert!(Rect::from_min_size(Pos2::ZERO,size).contains_rect(rect),"{label} at {rect:?}");
            if label!="Music map" {assert!(!all.iter().any(|(s,_)|s=="Programmer"));}
            press_at(&mut d,&c,size,&mut t,rect.center());
            assert_eq!(d.tc.map_zoom,zoom,"{label} at {size:?}");
            assert_eq!(d.show.cues,original);
        }
        assert_eq!(d.ai_cfg.hit_rate,HitRate::Slow);
        t+=0.1;
        let versions=texts(&frame(&mut d,&c,size,t,vec![]));
        for action in ["Preview A","Preview B","Use B"] {
            assert!(versions.iter().any(|(name,_)|name==action));
        }
        let b=&d.alternate.as_ref().expect("saved version B").show;
        assert_eq!(b.bpm,bpm);
        let chase:Vec<_>=b.cues.iter().filter(|c|c.is_generated()).filter_map(|c|b.scene(c.scene))
            .flat_map(|sc|sc.looks.values()).filter(|p|p.fx==8).collect();
        assert!(!chase.is_empty() && chase.iter().all(|p|p.beats==8.));
        d.play_timecode(true);
        assert!(d.tc.monitor && d.tc.map_zoom==1);
        d.pause_timecode();
        t+=0.1;
        let all=texts(&frame(&mut d,&c,size,t,vec![]));
        assert!(all.iter().any(|(s,_)|s=="High angle"));
        assert!(d.pyro_locked && !d.output.enabled());
        d.reset_timecode();
        assert_eq!(d.tc.map_zoom,0);
    }
}

#[test]
fn timecode_with_music_shows_the_stage_without_moving_the_editor_camera() {
    for size in [Vec2::new(640.,460.),WIDE] {
        let (mut d,c)=desk();
        d.go_to(Screen::Cues);
        d.show.music=Some(synthetic_wave5_track());
        d.show.cues.clear();
        d.generate_first_show().unwrap();
        let camera=d.camera.eye();
        let grid=d.grid;
        let mut t=0.1;
        frame(&mut d,&c,size,t,vec![]);
        d.play_timecode(true);
        assert!(d.tc_run && d.tc.monitor);
        // The synthetic track has no file. Pause before the UI tick opens the real audio device.
        d.pause_timecode();
        assert!(d.tc.monitor);
        for label in ["High angle","Edit cues"] {
            t+=0.1;
            let labels=texts(&frame(&mut d,&c,size,t,vec![]));
            let r=labels.iter().find(|(s,_)|s==label).unwrap().1;
            assert!(Rect::from_min_size(Pos2::ZERO,size).contains_rect(r));
            assert!(!labels.iter().any(|(s,_)|s=="Programmer"));
            assert!(labels.iter().any(|(s,_)|s=="Blackout"));
            press_at(&mut d,&c,size,&mut t,r.center());
            assert!(!d.tc_run && d.tc.overhead && d.grid==grid && (d.camera.eye()-camera).len()<0.001);
        }
        assert!(!d.tc.monitor);
        d.reset_timecode();
        assert!(!d.tc_run && !d.tc.monitor && d.pyro_locked && !d.output.enabled());
    }
}

#[test]
fn timecode_play_and_clock_sources_are_accessible_on_small_and_large_screens(){
    use crate::desk::ClockSource;
    for size in [Vec2::new(640.,460.),Vec2::new(800.,550.),Vec2::new(1440.,900.)]{
        let (mut d,c)=desk();
        d.go_to(Screen::Cues);
        let mut t=0.1;
        frame(&mut d,&c,size,t,vec![]);
        let get=|all:&[(String,Rect)],label:&str|{
            let rect=all.iter().find(|(s,_)|s==label).unwrap_or_else(||panic!("Missing {label} at {size:?}")).1;
            assert!(rect.left()>=0. && rect.right()<=size.x+1.,"{label} {rect:?} at {size:?}");
            rect
        };
        t+=0.1;
        let labels=texts(&frame(&mut d,&c,size,t,vec![]));
        let label=if labels.iter().any(|(s,_)|s=="▶ Play"){"▶ Play"}else{"▶ Play timecode"};
        let button=get(&labels,label);
        get(&labels,"Preview");get(&labels,"Live");
        press_at(&mut d,&c,size,&mut t,button.center());
        assert!(d.tc_run);
        t+=0.1;
        let pause=get(&texts(&frame(&mut d,&c,size,t,vec![])),"Pause");
        press_at(&mut d,&c,size,&mut t,pause.center());
        assert!(!d.tc_run);
        d.go_to(Screen::Output);
        for src in [ClockSource::Mtc,ClockSource::Art,ClockSource::Ltc]{
            d.external.source=src;
            t+=0.15;
            frame(&mut d,&c,size,t,vec![]);
            t+=0.1;
            let mut all=texts(&frame(&mut d,&c,size,t,vec![]));
            for _ in 0..8{
                if all.iter().any(|(s,r)|s=="MTC Out" && r.bottom()<size.y-24.){break;}
                t+=0.08;
                all=texts(&frame(&mut d,&c,size,t,vec![
                    Event::PointerMoved(Pos2::new(220.,240.)),
                    Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:Vec2::new(0.,-55.),modifiers:Modifiers::NONE}
                ]));
            }
            for label in [src.label(),"Follow","Clock start","Art-Net TC Out","MTC Out"]{
                get(&all,label);
            }
            if src==ClockSource::Ltc{
                for label in ["Scan audio","Select input","25 fps"]{get(&all,label);}
            }
        }
        assert!(!d.output.enabled() && !d.external.follow);
    }
}

#[test]
fn outputs_subtabs_render_and_live_test_restores_overrides() {
    let (mut d, c) = desk();
    assert_eq!(d.output_subtab, 0);
    assert!(!d.dmx_driven_preview);
    assert!(d.show.fixtures.len() >= 2);
    let f0 = d.show.fixtures[0].id;
    let f1 = d.show.fixtures[1].id;
    let orig_f0_ch = d.show.fixture(f0).unwrap().channels.clone();
    let orig_f1_ch = d.show.fixture(f1).unwrap().channels.clone();

    d.go_to(Screen::Output);
    let out0 = frame(&mut d, &c, WIDE, 0.1, vec![]);
    let t0 = texts(&out0);
    assert!(t0.iter().any(|(s, _)| s == "DMX I/O & Monitor"));
    assert!(t0.iter().any(|(s, _)| s == "Nodes & RDM"));
    assert!(t0.iter().any(|(s, _)| s == "Live Fixture Test"));
    assert!(t0.iter().any(|(s, _)| s == "DMX monitor"));

    d.set_output_subtab(1);
    let out1 = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let t1 = texts(&out1);
    assert!(t1.iter().any(|(s, _)| s == "NETWORK SYNC & ART-NET RESPONDER"));
    assert!(t1.iter().any(|(s, _)| s == "RDM DISCOVERY & CONTROL (MANUAL ONLY)"));
    assert!(t1.iter().any(|(s, _)| s == "Discover RDM"));

    d.open_live_fixture_test(Some(f0));
    assert_eq!(d.screen, Screen::Output);
    assert_eq!(d.output_subtab, 2);
    assert!(d.live_test.active);
    assert!(d.dmx_driven_preview);
    d.live_test_set_channel(f0, 0, 177).unwrap();
    assert_eq!(d.show.fixture(f0).unwrap().channels.get(&0), Some(&177));

    let out2 = frame(&mut d, &c, WIDE, 0.3, vec![]);
    let t2 = texts(&out2);
    assert!(t2.iter().any(|(s, _)| s == "LIVE DMX SLOTS"));
    assert!(t2.iter().any(|(s, _)| s == "DMX-Driven 3D Preview"));

    // Switching to another fixture restores the previous fixture's temporary overrides.
    d.enter_live_test(f1);
    assert_eq!(d.show.fixture(f0).unwrap().channels, orig_f0_ch);
    d.live_test_set_channel(f1, 0, 200).unwrap();
    assert_eq!(d.show.fixture(f1).unwrap().channels.get(&0), Some(&200));

    // Reset Test Overrides restores baseline immediately.
    d.reset_live_test_overrides();
    assert_eq!(d.show.fixture(f1).unwrap().channels, orig_f1_ch);

    // Leaving tab 2 or leaving Screen::Output restores overrides and previous dmx_driven_preview state.
    d.live_test_set_channel(f1, 0, 123).unwrap();
    d.set_output_subtab(0);
    assert!(!d.live_test.active);
    assert!(!d.dmx_driven_preview);
    assert_eq!(d.show.fixture(f1).unwrap().channels, orig_f1_ch);

    d.open_live_fixture_test(Some(f0));
    d.live_test_set_channel(f0, 0, 88).unwrap();
    d.go_to(Screen::Stage);
    assert!(!d.live_test.active);
    assert!(!d.dmx_driven_preview);
    assert_eq!(d.show.fixture(f0).unwrap().channels, orig_f0_ch);
}

#[test]
fn live_fixture_test_enforces_safety_invariants() {
    let (mut d, c) = desk();
    let mut prof = model::Profile::new("Safety Beam", "Beam", "dimmer control lamp reset");
    prof.defaults = vec![0, 0, 0, 0];
    prof.lamp_on = Some(130);
    prof.lamp_off = Some(230);
    prof.reset_val = Some(200);
    prof.channel_functions.push(model::ChannelFunction {
        offsets: vec![1],
        name: "Control".into(),
        attribute: "Control".into(),
        dmx_from: 0,
        dmx_to: 255,
        ..Default::default()
    });
    let safe_pidx = d.show.profiles.len();
    d.show.profiles.push(prof);
    let safe_fid = d.show.patch(safe_pidx, "SafeBeam", 9, 1, 1, false).unwrap()[0];

    let mut unv = model::Profile::new("Unknown Import", "Moving head", "dimmer unused");
    unv.unverified = true;
    let unv_pidx = d.show.profiles.len();
    d.show.profiles.push(unv);
    let unv_fid = d.show.patch(unv_pidx, "Unverified1", 9, 10, 1, false).unwrap()[0];

    let pyro_pidx = d.show.profiles.len();
    d.show.profiles.push(model::Profile::new("Flame Jet", "Flame machine", "arm dimmer"));
    let pyro_fid = d.show.patch(pyro_pidx, "Flame1", 9, 20, 1, false).unwrap()[0];

    // Lamp & Reset channels are NEVER controllable by raw sliders.
    d.open_live_fixture_test(Some(safe_fid));
    assert_eq!(d.live_test_channel_blocked(safe_fid, 2), Some("Hold 5s only"));
    assert_eq!(d.live_test_channel_blocked(safe_fid, 3), Some("Hold 5s only"));
    assert!(d.live_test_set_channel(safe_fid, 2, 130).is_err());
    assert!(d.live_test_set_channel(safe_fid, 3, 200).is_err());

    // Control channel values within ±5 of reset_val (200 -> 195..=205) are blocked.
    assert!(d.live_test_set_channel(safe_fid, 1, 200).is_err());
    assert!(d.live_test_set_channel(safe_fid, 1, 195).is_err());
    assert!(d.live_test_set_channel(safe_fid, 1, 205).is_err());
    assert!(d.live_test_set_channel(safe_fid, 1, 194).is_ok());
    let cf = d.show.profiles[safe_pidx].channel_functions[0].clone();
    assert!(d.live_test_set_function_raw(safe_fid, &cf, 202).is_err());
    assert!(d.live_test_set_function_raw(safe_fid, &cf, 50).is_ok());

    // Verify Hold 5s badge appears in UI for lamp/reset channels.
    let out = frame(&mut d, &c, WIDE, 0.1, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "[HOLD 5s ONLY]"));
    assert!(all.iter().any(|(s, _)| s == "Lamp & Reset (Hold 5s)"));

    // Pyro Safe & Unverified profiles remain locked at 0 while pyro_locked is true.
    assert!(d.pyro_locked);
    assert!(d.live_test_channel_blocked(unv_fid, 0).is_some());
    assert!(d.live_test_set_channel(unv_fid, 0, 255).is_err());
    assert!(d.live_test_channel_blocked(pyro_fid, 0).is_some());
    assert!(d.live_test_set_channel(pyro_fid, 0, 255).is_err());
    frame(&mut d, &c, WIDE, 0.2, vec![]);
    let u9 = d.levels.get(&9).copied().unwrap_or([0; 512]);
    assert_eq!(u9[9], 0, "unverified fixture must stay at 0 under Pyro Safe");
    assert_eq!(u9[19], 0, "pyro fixture must stay at 0 under Pyro Safe");

    // Show mode blocks all Live Fixture Test writes.
    d.go_to(Screen::Perform);
    assert_eq!(d.live_test_channel_blocked(safe_fid, 0), Some("Show mode"));
    assert!(d.live_test_set_channel(safe_fid, 0, 128).is_err());

    // Blackout immediately cuts smoke and clears active lamp/reset pulses.
    d.go_to(Screen::Output);
    d.smoke_manual = true;
    d.reset_pulses.insert((safe_fid, 3), (200, 5.0));
    d.black = true;
    frame(&mut d, &c, WIDE, 0.3, vec![]);
    assert!(!d.smoke_manual || d.levels.values().all(|u| u.iter().all(|&b| b == 0)));
    assert!(d.reset_pulses.is_empty(), "blackout must clear active lamp/reset pulses");
}

#[test]
fn rdm_write_requires_explicit_confirmation_modal_and_reengages_pyro_safe() {
    let (mut d, c) = desk();
    let fid = d.show.fixtures[0].id;
    let orig_addr = d.show.fixture(fid).unwrap().address;
    let uid = crate::rdm::RdmUid { manufacturer: 0x4C4D, device: 0x0000_0042 };
    d.rdm.devices.push(crate::rdm::RdmDevice {
        uid,
        transport: crate::rdm::RdmTransport::UsbDmxPro { universe: 1 },
        universe: 1,
        dmx_address: orig_addr,
        footprint: 16,
        personality: 1,
        personality_count: 3,
        personality_label: "16ch".into(),
        manufacturer: "Lumora".into(),
        model: "TestBeam".into(),
        label: "Beam 1".into(),
        identifying: false,
        sensors: vec![],
        status_messages: vec![],
    });

    // Queueing a write opens the confirmation modal without mutating fixture patch yet.
    d.queue_rdm_set_address(uid, 200, Some(fid)).unwrap();
    assert!(d.rdm_pending_write.is_some());
    assert_eq!(d.show.fixture(fid).unwrap().address, orig_addr);

    d.go_to(Screen::Output);
    d.set_output_subtab(1);
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let out = frame(&mut d, &c, WIDE, 0.2, vec![]);
    let all = texts(&out);
    assert!(all.iter().any(|(s, _)| s == "Confirm RDM Write"));
    assert!(all.iter().any(|(s, _)| s.contains("Pyro Safe will be engaged after write")));

    // Cancelling clears pending write and records rejection in audit log.
    d.cancel_pending_rdm_write();
    assert!(d.rdm_pending_write.is_none());
    assert_eq!(d.show.fixture(fid).unwrap().address, orig_addr);
    assert!(!d.rdm.audit_log.is_empty(), "cancelled RDM write must be logged");

    // Confirming an RDM write ALWAYS re-engages Pyro Safe even if hardware transport fails.
    d.set_pyro_locked(false);
    assert!(!d.pyro_locked);
    d.queue_rdm_set_personality(uid, 2, Some(fid)).unwrap();
    let _ = d.confirm_pending_rdm_write();
    assert!(d.rdm_pending_write.is_none());
    assert!(d.pyro_locked, "Pyro Safe must always re-engage after confirm_pending_rdm_write");
}

#[test]
fn wave3_i18n_keys_cover_all_languages() {
    use crate::i18n::{self, Lang};
    assert_eq!(Lang::default(), Lang::En);
    for key in [
        "DMX I/O & Monitor",
        "Nodes & RDM",
        "Live Fixture Test",
        "Live Test…",
        "Discover RDM",
        "Identify",
        "Confirm RDM Write",
        "ArtSync / sACN Sync",
        "Audit Log",
        "Lamp & Reset (Hold 5s)",
        "Reset Test Overrides",
    ] {
        assert!(i18n::CORE_KEYS.contains(&key), "missing key in CORE_KEYS: {key}");
        for lang in Lang::ALL {
            assert!(!i18n::tr(lang, key).trim().is_empty(), "empty translation for {lang:?} {key}");
        }
    }
}

#[test]
fn vietnamese_rail_keeps_screen_navigation_and_full_labels() {
    let (mut d, c) = desk();
    d.lang = crate::i18n::Lang::Vi;
    let mut t = 0.;
    for screen in [Screen::Cues, Screen::Output, Screen::Remote] {
        let key = if screen == Screen::Output { "Setup" } else { screen.label() };
        click(&mut d, &c, &mut t, crate::i18n::tr(crate::i18n::Lang::Vi, key));
        assert_eq!(d.screen, screen);
    }
    let all = texts(&frame(&mut d, &c, WIDE, t + 0.1, vec![]));
    for key in ["Build", "Program", "Show", "Setup", "Remote"] {
        assert!(all.iter().any(|(s, r)| s == crate::i18n::tr(d.lang, key) && r.left() >= 0. && r.right() <= 110.), "{key}");
    }
}

#[test]
fn scene_names_leave_room_for_shortcuts_and_single_click_only_selects() {
    let (mut d, c) = desk();
    d.show.scenes[1].name = "Long scene title ".repeat(12);
    let live = d.show.on_air.clone();
    frame(&mut d, &c, WIDE, 0.1, vec![]);
    let all = texts(&frame(&mut d, &c, WIDE, 0.2, vec![]));
    let title = all.iter().find(|(s, _)| s.starts_with("Long scene")).unwrap().1;
    let key = all.iter().find(|(s, r)| s == "2" && (r.center().y - title.center().y).abs() < 6.).unwrap().1;
    assert!(title.right() < key.left());
    let pos = title.center();
    for pressed in [true, false] {
        let event = Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut d, &c, WIDE, if pressed { 0.3 } else { 0.4 }, vec![Event::PointerMoved(pos), event]);
    }
    assert_eq!(d.edit_scene, Some(d.show.scenes[1].id));
    assert_eq!(d.show.on_air, live);
}

#[test]
fn compact_workspaces_keep_controls_separate() {
    for size in [Vec2::new(640., 460.), Vec2::new(780., 530.), Vec2::new(900., 600.), WIDE] {
        let (mut d, c) = desk();
        frame(&mut d, &c, size, 0.1, vec![]);
        let all = texts(&frame(&mut d, &c, size, 0.2, vec![]));
        if let Some((_, hint)) = all.iter().find(|(s, _)| s.starts_with("Click to edit")) {
            let exclusive = all.iter().find(|(s, _)| s == "Exclusive").unwrap().1;
            assert!(!hint.intersects(exclusive), "Scene hint overlaps at {size:?}");
        }
        d.go_to(Screen::Perform);
        d.cue = Some(0);
        d.show.cues[0].name = "Long cue title ".repeat(20);
        d.edit_lamps(|l| l.dim = 0.75);
        frame(&mut d, &c, size, 0.3, vec![]);
        let all = texts(&frame(&mut d, &c, size, 0.4, vec![]));
        let mut controls = vec![];
        for label in ["GO ›", "Pads", "AI / Audio", "Pyro Safe", "Release", "Clear", "Aurora"] {
            let rect = all.iter().find(|(s, _)| s == label).unwrap_or_else(|| panic!("Missing {label} at {size:?}")).1;
            assert!(Rect::from_min_size(Pos2::ZERO, size).contains_rect(rect), "{label} {rect:?} at {size:?}");
            for (other, r) in &controls {
                assert!(!rect.intersects(*r), "{label} overlaps {other} at {size:?}");
            }
            controls.push((label, rect));
        }
    }
}

#[test]
fn mvr_xchange_panel_localizes_station_controls_and_diff() {
    use crate::i18n::{tr, Lang};
    for lang in Lang::ALL {
        let (mut d, c) = desk();
        d.lang = lang;
        d.go_to(Screen::Output);
        d.set_output_subtab(1);
        let stopped = texts(&frame(&mut d, &c, WIDE, 0.1, vec![]));
        for key in ["MVR-xchange (LAN)", "Station Name", "MVR Group", "Start Station"] {
            assert!(stopped.iter().any(|(s, _)| s == tr(lang, key)), "{lang:?}: {key}");
        }
        d.mvr_xchange.start("127.0.0.1:0".parse().unwrap()).unwrap();
        d.mvr_xchange.last_diff = Some(files::MvrDiffReport { unchanged: 2, ..Default::default() });
        let active = texts(&frame(&mut d, &c, WIDE, 0.2, vec![]));
        for key in ["Stop Station", "Listening on", "Join", "Discover", "Push MVR Commit",
                    "Pull MVR (Diff)", "mDNS unavailable · use IP:port", "Last MVR diff"] {
            assert!(active.iter().any(|(s, _)| s == tr(lang, key)), "{lang:?}: {key}");
        }
        assert!(active.iter().any(|(s, _)| s == &format!("{} 2", tr(lang, "Unchanged"))));
        assert!(!d.dirty);
        d.mvr_xchange.stop();
    }
}

#[test]
fn lighting_plot_and_hdr_exports_use_localized_dialogs_and_guard_the_destination() {
    let dir = Scratch::new("plot-hdr");
    let (mut d, ctx) = desk();
    d.go_to(Screen::Patch);
    d.show.name = "Stage/01".into();
    let mut t = 0.;
    let patch = frame(&mut d, &ctx, WIDE, t, vec![]);
    assert!(texts(&patch).iter().any(|(s, _)| s == FileAction::PdfPlot.title()));
    for (action, ext, suffix) in [(FileAction::PdfPlot, "pdf", "_lighting_plot"),
        (FileAction::ExportExr, "exr", "_frame"), (FileAction::ExportHdr, "hdr", "_frame")] {
        assert!(action.writing());
        assert_eq!(action.ext(), ext);
        assert_eq!(action.format_badge(), format!(".{ext}"));
        assert!(action.dialog_prompt().contains(&format!(".{ext}")));
        assert_eq!(action.normalize_write_path("still".into()), PathBuf::from(format!("still.{ext}")));
        let upper = PathBuf::from(format!("still.{}", ext.to_ascii_uppercase()));
        assert_eq!(action.normalize_write_path(upper.clone()), upper);
        d.lang = i18n::Lang::En;
        d.palette_open = true;
        d.palette_query = format!(".{ext}");
        t += 0.1;
        frame(&mut d, &ctx, WIDE, t, vec![]);
        t += 0.1;
        frame(&mut d, &ctx, WIDE, t, vec![key(Key::Enter, true, Modifiers::NONE)]);
        assert_eq!(d.file, Some(action));
        assert_eq!(d.filename, format!("Stage-01{suffix}.{ext}"));
        t += 0.1;
        frame(&mut d, &ctx, WIDE, t, vec![key(Key::Enter, false, Modifiers::NONE)]);
        for lang in i18n::Lang::ALL {
            d.lang = lang;
            t += 0.1;
            frame(&mut d, &ctx, WIDE, t, vec![]);
            t += 0.1;
            let out = frame(&mut d, &ctx, WIDE, t, vec![]);
            let title = i18n::tr(lang, action.title());
            assert!(texts(&out).iter().any(|(s, _)| s == title), "{title}");
            assert!(!title.to_ascii_lowercase().contains("cueframe"));
        }
        let path = dir.0.join(format!("export.{ext}"));
        std::fs::write(&path, b"preserve").unwrap();
        d.do_file(action, path.clone()).unwrap();
        assert!(d.overwrite);
        assert_eq!(std::fs::read(&path).unwrap(), b"preserve");
        let original = d.show.clone();
        if action == FileAction::PdfPlot {
            d.do_file(action, path.clone()).unwrap();
            assert!(std::fs::read(path).unwrap().starts_with(b"%PDF-1.4"));
            assert_eq!(d.file, None);
            assert_eq!(d.msg, i18n::tr(d.lang, "Lighting plot exported."));
        } else {
            let err = d.do_file(action, path.clone()).unwrap_err();
            assert_eq!(err, i18n::tr(d.lang, "GPU preview is required for HDR export."));
            assert_eq!(std::fs::read(path).unwrap(), b"preserve");
            d.file = None;
            d.overwrite = false;
        }
        assert_eq!(d.show, original);
        assert!(d.pyro_locked);
    }
}

fn press_at(d: &mut Desk, c: &egui::Context, size: Vec2, t: &mut f64, at: Pos2) -> egui::FullOutput {
    let press = |p| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: p, modifiers: Modifiers::NONE };
    *t += 0.1; frame(d, c, size, *t, vec![Event::PointerMoved(at)]);
    *t += 0.1; frame(d, c, size, *t, vec![press(true)]);
    *t += 0.1; frame(d, c, size, *t, vec![press(false)]);
    *t += 0.1; frame(d, c, size, *t, vec![])
}

/// Opens the Stage toolbar `View ▾` menu and returns the frame with it open.
fn open_view_menu(d: &mut Desk, c: &egui::Context, size: Vec2, t: &mut f64) -> egui::FullOutput {
    d.go_to(Screen::Stage);
    d.floating_inspector = false;
    *t += 0.1; frame(d, c, size, *t, vec![]);
    *t += 0.1; let out = frame(d, c, size, *t, vec![]);
    let at = texts(&out).into_iter().find(|(s, _)| s == "View ▾").unwrap_or_else(|| panic!("View ▾ missing at {size:?}")).1.center();
    press_at(d, c, size, t, at)
}

#[test]
fn view_menu_visual_controls_update_stage_and_feed_gpu_frame() {
    use crate::{model::{ShadowQuality, ToneMapMode}, render::light::shadow_budget, workspace::exposure_label};
    assert_eq!(exposure_label(-0.0), "+0.0 EV");
    assert_eq!(exposure_label(-0.04), "+0.0 EV");
    assert_eq!(exposure_label(1.5), "+1.5 EV");
    assert_eq!(exposure_label(-2.0), "-2.0 EV");

    // The real `View ▾` menu: it stays on screen, and every Wave 4 control is reachable
    // (scrolling the menu on short windows) without clipping, wide and narrow.
    for size in [WIDE, Vec2::new(700., 520.), Vec2::new(640., 460.)] {
        let (mut d, c) = desk();
        let mut t = 0.;
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut out = open_view_menu(&mut d, &c, size, &mut t);
        let hover = texts(&out).into_iter().find(|(s, _)| s == "GPU renderer").unwrap_or_else(|| panic!("menu not open at {size:?}")).1.center();
        let row = |all: &[(String, Rect)], label: &str| all.iter().find(|(s, r)| s == label && screen.contains_rect(*r)).map(|(_, r)| *r);
        for _ in 0..12 {
            let all = texts(&out);
            if row(&all, "Tone map").is_some() && row(&all, "Shadows").is_some() { break; }
            t += 0.1;
            out = frame(&mut d, &c, size, t, vec![Event::PointerMoved(hover), Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0., -60.), modifiers: Modifiers::NONE }]);
        }
        t += 0.5; out = frame(&mut d, &c, size, t, vec![]);
        let all = texts(&out);
        for (s, r) in &all {
            if s.contains("Export client") || s == "GPU renderer" { assert!(r.bottom() <= size.y + 0.5, "menu runs off screen at {size:?}: {s} {r:?}"); }
        }
        let tone = row(&all, "Tone map").unwrap_or_else(|| panic!("Tone map unreachable at {size:?}"));
        let shadows = row(&all, "Shadows").unwrap_or_else(|| panic!("Shadows unreachable at {size:?}"));
        let in_row = |label: &str, of: Rect| all.iter().find(|(s, r)| s == label && (r.center().y - of.center().y).abs() < 8.).map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("{label} missing at {size:?}"));
        let (agx, aces) = (in_row("AgX", tone), in_row("ACES", tone));
        let (standard, high) = (in_row("Standard", shadows), in_row("High", shadows));
        for (label, r) in [("AgX", agx), ("ACES", aces), ("Standard", standard), ("High", high)] {
            assert!(screen.contains_rect(r), "{label} clipped at {size:?}: {r:?}");
        }
        // Labels and chips never overlap: AgX, ACES (and Standard, High) read left to right.
        assert!(tone.right() < agx.left() && agx.right() < aces.left(), "{size:?}");
        assert!(shadows.right() < standard.left() && standard.right() < high.left(), "{size:?}");
        for label in ["Exposure", "+0.0 EV", "Haze detail", "65%"] {
            assert!(all.iter().any(|(s, r)| s == label && r.top() > tone.top() && r.bottom() < shadows.top() && screen.contains_rect(*r)),
                "{label} missing between Tone map and Shadows at {size:?}");
        }
        assert!(!d.dirty);

        // Chips drive the show stage, mark it dirty, and leave the menu open.
        out = press_at(&mut d, &c, size, &mut t, aces.center());
        assert_eq!(d.show.stage.tone_map, ToneMapMode::Aces, "{size:?}");
        assert!(d.dirty);
        let all = texts(&out);
        let shadows = row(&all, "Shadows").expect("menu stays open after a chip click");
        let standard = all.iter().find(|(s, r)| s == "Standard" && (r.center().y - shadows.center().y).abs() < 8.).expect("Standard chip").1.center();
        out = press_at(&mut d, &c, size, &mut t, standard);
        assert_eq!(d.show.stage.shadow_quality, ShadowQuality::Standard, "{size:?}");

        // Dragging the Exposure slider inside the scrolling menu moves the value, not the menu.
        let all = texts(&out);
        let exposure = row(&all, "Exposure").expect("Exposure row");
        let readout = all.iter().find(|(s, r)| s == "+0.0 EV" && (r.center().y - exposure.center().y).abs() < 8.).expect("EV readout").1;
        let start = Pos2::new((exposure.left() + readout.right()) * 0.5, exposure.bottom() + 15.);
        let btn = |p| Event::PointerButton { pos: start, button: egui::PointerButton::Primary, pressed: p, modifiers: Modifiers::NONE };
        t += 0.1; frame(&mut d, &c, size, t, vec![Event::PointerMoved(start)]);
        t += 0.1; frame(&mut d, &c, size, t, vec![btn(true)]);
        for dx in [10., 25., 45.] { t += 0.05; frame(&mut d, &c, size, t, vec![Event::PointerMoved(start + Vec2::new(dx, 0.))]); }
        t += 0.1; frame(&mut d, &c, size, t, vec![Event::PointerButton { pos: start + Vec2::new(45., 0.), button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
        t += 0.1; out = frame(&mut d, &c, size, t, vec![]);
        assert!(d.show.stage.exposure > 0.3, "Exposure drag ignored at {size:?}: {}", d.show.stage.exposure);
        let moved = row(&texts(&out), "Exposure").expect("menu still open after slider drag");
        assert!((moved.top() - exposure.top()).abs() < 0.5, "slider drag scrolled the menu at {size:?}");
        assert!(row(&texts(&out), &crate::workspace::exposure_label(d.show.stage.exposure)).is_some(), "EV readout not updated at {size:?}");

        // Plain menu items keep working inside the scroll area: Export closes the menu.
        if size == WIDE {
            let mut out = out;
            for _ in 0..12 {
                if row(&texts(&out), "Export client stage…").is_some() { break; }
                t += 0.1;
                out = frame(&mut d, &c, size, t, vec![Event::PointerMoved(hover), Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0., -60.), modifiers: Modifiers::NONE }]);
            }
            t += 0.5; out = frame(&mut d, &c, size, t, vec![]);
            let export = row(&texts(&out), "Export client stage…").expect("Export client stage… reachable").center();
            let out = press_at(&mut d, &c, size, &mut t, export);
            assert_eq!(d.file, Some(FileAction::Client));
            assert!(!texts(&out).iter().any(|(s, _)| s == "Tone map"), "menu should close after Export");
        }
    }

    // Desk wiring: each look control misses the cached CPU preview and redraws.
    let (mut d, c) = desk();
    c.begin_pass(egui::RawInput::default());
    assert!(d.texture_with_options(&c, 160, 90, true).is_some());
    assert!(d.texture_with_options(&c, 160, 90, true).is_none(), "unchanged stage reuses the cached frame");
    let edits: [fn(&mut Desk); 4] = [
        |d| d.show.stage.exposure = 0.7,
        |d| d.show.stage.tone_map = ToneMapMode::Aces,
        |d| d.show.stage.haze_turbulence = 1.2,
        |d| d.show.stage.shadow_quality = ShadowQuality::Standard,
    ];
    for edit in edits {
        edit(&mut d);
        assert!(d.texture_with_options(&c, 160, 90, true).is_some(), "look change must redraw the stage preview");
        assert!(d.texture_with_options(&c, 160, 90, true).is_none());
    }
    let _ = c.end_pass();

    // Save → open keeps the look, and the reopened desk feeds it straight into the GPU frame.
    let dir = crate::checks::Scratch::new("view-visuals");
    let path = dir.0.join("look.lumora");
    let mut d = Desk::default();
    d.show.stage.tone_map = ToneMapMode::Aces;
    d.show.stage.exposure = -1.25;
    d.show.stage.haze_turbulence = 1.3;
    d.show.stage.shadow_quality = ShadowQuality::Standard;
    d.do_file(FileAction::Save, path.clone()).unwrap();
    let mut reopened = Desk::open_document(&path).unwrap();
    let st = &reopened.show.stage;
    assert_eq!((st.tone_map, st.exposure, st.haze_turbulence, st.shadow_quality), (ToneMapMode::Aces, -1.25, 1.3, ShadowQuality::Standard));
    let f = reopened.gpu_frame_for(320, 180, false);
    assert_eq!((f.tone_map, f.exposure, f.haze_turbulence), (ToneMapMode::Aces, -1.25, 1.3));
    assert_eq!(f.shadow_size, shadow_budget(ShadowQuality::Standard, false).0);
    assert_eq!(f.shadow_size, 32);
    reopened.show.stage.shadow_quality = ShadowQuality::High;
    reopened.show.stage.tone_map = ToneMapMode::Agx;
    let f = reopened.gpu_frame_for(320, 180, false);
    assert_eq!((f.tone_map, f.shadow_size), (ToneMapMode::Agx, 64));

    // A show saved before Wave 4 opens with the clean defaults.
    let legacy_path = dir.0.join("legacy.lumora");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for k in ["exposure", "tone_map", "haze_turbulence", "shadow_quality"] { v["stage"].as_object_mut().unwrap().remove(k); }
    std::fs::write(&legacy_path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let legacy = Desk::open_document(&legacy_path).unwrap();
    let st = &legacy.show.stage;
    assert_eq!((st.tone_map, st.exposure, st.haze_turbulence, st.shadow_quality), (ToneMapMode::Agx, 0., 0.65, ShadowQuality::High));
}

#[test]
fn wave4_visual_view_i18n_keys_cover_all_languages() {
    use crate::{i18n::{tr, Lang, VIEW_VISUAL_KEYS}, model::Show};
    let mut seen = std::collections::HashSet::new();
    for &key in VIEW_VISUAL_KEYS {
        assert!(seen.insert(key), "duplicate Wave 4 key {key}");
        assert_eq!(tr(Lang::En, key), key);
        let mut variants = std::collections::HashSet::new();
        for lang in Lang::ALL {
            let s = tr(lang, key);
            assert!(!s.trim().is_empty(), "{key} empty in {lang:?}");
            assert!(!s.to_lowercase().contains("cueframe"), "{key} in {lang:?}");
            if lang != Lang::En { assert_ne!(s, key, "{key} falls back to English in {lang:?}"); }
            assert!(variants.insert(s), "{key} repeats a translation in {lang:?}");
        }
    }
    // Every language draws the controls inside the 236 pt menu width without overlap.
    let (mut d, c) = desk();
    d.show = Show::demo();
    let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(236., 400.));
    for lang in Lang::ALL {
        d.lang = lang;
        let out = c.run(egui::RawInput { screen_rect: Some(bounds), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| d.stage_visual_controls(ui));
        });
        let all = texts(&out);
        let get = |s: &str| all.iter().find(|(t, _)| t == s).map(|(_, r)| *r).unwrap_or_else(|| panic!("{s} missing in {lang:?}"));
        for key in ["Tone map", "Exposure", "Haze detail", "Shadows", "Standard", "High"] {
            let r = get(tr(lang, key));
            assert!(bounds.contains_rect(r), "{key} clipped in {lang:?}: {r:?}");
        }
        let (tone, agx) = (get(tr(lang, "Tone map")), get("AgX"));
        let (shadows, standard) = (get(tr(lang, "Shadows")), get(tr(lang, "Standard")));
        assert!(tone.right() < agx.left() && shadows.right() < standard.left(), "label and chips overlap in {lang:?}");
        assert!((get(tr(lang, "High")).center().y - shadows.center().y).abs() < 8., "Shadows chips wrapped in {lang:?}");
    }
}

#[test]
fn auto_show_i18n_keys_cover_all_four_languages() {
    use crate::i18n::{tr, Lang, AUTO_SHOW_KEYS};
    let mut seen = std::collections::HashSet::new();
    for &key in AUTO_SHOW_KEYS {
        assert!(seen.insert(key), "duplicate Wave 5 key: {key}");
        assert_eq!(tr(Lang::En, key), key);
        for lang in Lang::ALL {
            let s = tr(lang, key);
            assert!(!s.trim().is_empty(), "{key} empty in {lang:?}");
            assert!(!s.to_lowercase().contains("cueframe"), "{key} in {lang:?}");
            if lang != Lang::En {
                assert_ne!(s, key, "{key} falls back to English in {lang:?}");
            }
        }
    }
}

fn synthetic_wave5_track() -> crate::music::Track {
    use crate::{
        music::{AudioFingerprint, SectionKind, Track, TrackSection},
        visual_sync::{VisualTimeline, VisualTimelineFrame, FLAG_SCENE_CUT},
    };
    Track {
        ending:None,
        path: "demo_set.mp4".into(),
        bpm: 128.0,
        first: 0.0,
        duration: 32.0,
        sections: vec![0.0, 8.0, 16.0, 24.0],
        waveform: vec![0.4; 64],
        spectrum: vec![[120; 16]; 32],
        labeled_sections: vec![
            TrackSection { start_s: 0.0, end_s: 8.0, kind: SectionKind::Intro, energy: 0.25 },
            TrackSection { start_s: 8.0, end_s: 16.0, kind: SectionKind::Build, energy: 0.65 },
            TrackSection { start_s: 16.0, end_s: 24.0, kind: SectionKind::Drop, energy: 0.95 },
            TrackSection { start_s: 24.0, end_s: 32.0, kind: SectionKind::Outro, energy: 0.30 },
        ],
        beats: (0..64).map(|i| i as f32 * 0.5).collect(),
        drops: vec![16.0],
        bands4: vec![[128, 128, 128, 128]; 32],
        has_video: true,
        visual_timeline: Some(VisualTimeline {
            sample_fps: 2.0,
            duration_s: 32.0,
            frames: (0..64)
                .map(|i| VisualTimelineFrame {
                    primary_rgb: [245, 165, 36],
                    secondary_rgb: [91, 200, 232],
                    accent_rgb: [255, 255, 255],
                    luma: 180,
                    flux: if i == 32 { 220 } else { 30 },
                    flags: if i == 32 { FLAG_SCENE_CUT } else { 0 },
                })
                .collect(),
            scene_cuts: vec![16.0],
        }),
        hits: vec![2.,8.,14.,16.,22.],
        fingerprint: Some(AudioFingerprint { hashes: vec![(0x1234_5678, 1), (0x9abc_def0, 4)] }),
    }
}

#[test]
fn auto_show_ui_renders_wide_and_narrow_with_zero_violet_chrome() {
    no_violet_chrome_remains();
    for size in [Vec2::new(1440., 900.), Vec2::new(800., 520.)] {
        let (mut d, c) = desk();
        d.show.music = Some(synthetic_wave5_track());

        // Show screen -> AI / Audio dock (Live Auto Director)
        d.go_to(Screen::Perform);
        d.show_dock_tab = 3;
        frame(&mut d, &c, size, 0.1, vec![]);
        let out = frame(&mut d, &c, size, 0.2, vec![]);
        let all = texts(&out);
        assert!(
            all.iter().any(|(s, _)| s == "LIVE AUTO DIRECTOR"),
            "LIVE AUTO DIRECTOR missing at {size:?}"
        );
        assert!(
            all.iter().any(|(s, _)| s == "Auto Haze"),
            "Auto Haze missing in Show dock at {size:?}"
        );

        // Cues screen -> Reference audio & Auto-Show Studio
        d.go_to(Screen::Cues);
        frame(&mut d, &c, size, 0.3, vec![]);
        let mut out = frame(&mut d, &c, size, 0.4, vec![]);
        let mut all = texts(&out);
        for needle in [
            "Reference audio & Auto-Show Studio",
            "Load Audio / Video…",
            "Sync to LED Wall",
            "Save to Setlist",
            "✨ Auto-Generate Show",
        ] {
            assert!(
                all.iter().any(|(s, _)| s == needle),
                "Missing '{needle}' in Cues at {size:?}"
            );
        }
        if size.y < 600. && !all.iter().any(|(s, _)| s == "Multi-Lane Cue Timeline") {
            let hover = all
                .iter()
                .find(|(s, _)| s == "✨ Auto-Generate Show")
                .unwrap()
                .1
                .center();
            for step in 0..8 {
                out = frame(
                    &mut d,
                    &c,
                    size,
                    0.5 + step as f64 * 0.05,
                    vec![
                        Event::PointerMoved(hover),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: Vec2::new(0., -80.),
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                all = texts(&out);
                if all.iter().any(|(s, _)| s == "Multi-Lane Cue Timeline") {
                    break;
                }
            }
        }
        assert!(
            all.iter().any(|(s, _)| s == "Multi-Lane Cue Timeline"),
            "Missing 'Multi-Lane Cue Timeline' in Cues at {size:?}"
        );
    }
}

#[test]
fn auto_show_cues_multilane_timeline_and_auto_haze_toggle() {
    let (mut d, c) = desk();
    let dir=crate::checks::Scratch::new("version-ui");
    d.path=Some(dir.0.join("original.lumora"));
    let before=d.show.cues.clone();
    d.show.music = Some(synthetic_wave5_track());
    d.go_to(Screen::Cues);
    let mut t = 0.1;
    frame(&mut d, &c, WIDE, t, vec![]);
    t += 0.1;
    let out = frame(&mut d, &c, WIDE, t, vec![]);
    let all = texts(&out);

    for needle in ["Mute", "Lock", "Regen", "Auto Haze", "Save to Setlist", "✨ Auto-Generate Show"] {
        assert!(all.iter().any(|(s, _)| s == needle), "Missing '{needle}' in Auto-Show Studio");
    }

    // Toggle Auto Haze checkbox
    assert!(!d.ai_cfg.auto_haze);
    let haze_pos = all.iter().find(|(s, _)| s == "Auto Haze").unwrap().1.center();
    t += 0.1;
    let out = press_at(&mut d, &c, WIDE, &mut t, haze_pos);
    assert!(d.ai_cfg.auto_haze, "Auto Haze checkbox did not toggle on");

    // Save to Setlist
    let save_pos = texts(&out).into_iter().find(|(s, _)| s == "Save to Setlist").unwrap().1.center();
    let out = press_at(&mut d, &c, WIDE, &mut t, save_pos);
    assert_eq!(d.auto_setlist.tracks.len(), 1);

    // Click ✨ Auto-Generate Show
    let gen_pos = texts(&out).into_iter().find(|(s, _)| s == "✨ Auto-Generate Show").unwrap().1.center();
    let _out = press_at(&mut d, &c, WIDE, &mut t, gen_pos);
    assert!(
        d.alternate.as_ref().is_some_and(|b|b.path.is_file() && b.show.cues.iter().any(|cue| cue.name.starts_with(crate::auto_director::AUTO_CUE_PREFIX))),
        "✨ Auto-Generate Show did not generate [AI] cues: {}",d.msg
    );
    assert_eq!(d.show.cues,before);
    assert!(!d.path.as_ref().unwrap().exists());
}

#[test]
fn auto_show_overhaul_controls_palette_fan_width_prism_and_music_map_drops() {
    use crate::auto_director::{FanWidth, PrismMode};
    no_violet_chrome_remains();
    for size in [Vec2::new(1440., 900.), Vec2::new(640., 460.)] {
        let (mut d, c) = desk();
        let dir = Scratch::new("overhaul-ui");
        d.path = Some(dir.0.join("original.lumora"));
        d.show.cues.clear();
        d.add_or_select_media_slot(synthetic_wave5_track());
        d.generate_first_show().unwrap();
        d.go_to(Screen::Cues);
        assert!(!d.ai_config_dirty());

        // Cues Auto-Show Studio renders Palette, Fan width, Prism, Blinder, Floor & Halo
        let mut t = 0.1;
        frame(&mut d, &c, size, t, vec![]);
        t += 0.1;
        let out = frame(&mut d, &c, size, t, vec![]);
        let all = texts(&out);
        assert!(all.iter().any(|(s, _)| s == "Open Music Map + 3D"));
        if size.y >= 600. {
            assert!(all.iter().any(|(s, _)| s.starts_with("Palette ·")));
        }

        // Modifying a setting flags dirty and surfaces the warning badge
        d.ai_cfg.fan_width = FanWidth::Wide;
        d.ai_cfg.prism_mode = PrismMode::Off;
        assert!(d.ai_config_dirty());
        if size.y >= 600. {
            t += 0.1;
            let out = frame(&mut d, &c, size, t, vec![]);
            assert!(texts(&out).iter().any(|(s, _)| s == "Settings changed · Create B to apply"));
        }

        // Switch to Music Map + 3D and verify Quick Director Bar + Drop jump buttons
        d.tc.map_zoom = 1;
        d.tc.monitor = true;
        t += 0.1;
        let out = frame(&mut d, &c, size, t, vec![]);
        let map_texts = texts(&out);
        assert!(map_texts.iter().any(|(s, _)| s.starts_with("Palette ·")));
        assert!(map_texts.iter().any(|(s, _)| s.starts_with("Fan width ·")));
        assert!(map_texts.iter().any(|(s, _)| s.starts_with("Prism ·")));
        assert!(map_texts.iter().any(|(s, _)| s == "New variation"));
        assert!(map_texts.iter().any(|(s, _)| s == "Drop ⏭" || s == "D ⏭"));
        if size == Vec2::new(1440., 900.) {
            let before_cues = d.show.cues.clone();
            let base_seed = d.ai_cfg.seed;
            let var_pos = map_texts
                .iter()
                .find(|(s, _)| s == "New variation")
                .unwrap()
                .1
                .center();
            press_at(&mut d, &c, size, &mut t, var_pos);
            let alt = d.alternate.as_ref().expect("New variation builds Version B");
            assert_eq!(d.show.cues, before_cues);
            let b_desk = Desk::open_document(&alt.path).unwrap();
            assert!(b_desk.ai_cfg.seed > base_seed);
        }
    }

    // Show -> AI / Audio quick jump to Auto-Show Studio + Music Map 3D
    let (mut d, c) = desk();
    d.show.cues.clear();
    d.add_or_select_media_slot(synthetic_wave5_track());
    d.go_to(Screen::Perform);
    d.show_dock_tab = 3;
    let mut t = 0.1;
    frame(&mut d, &c, WIDE, t, vec![]);
    t += 0.1;
    let out = frame(&mut d, &c, WIDE, t, vec![]);
    let jump = texts(&out)
        .into_iter()
        .find(|(s, _)| s.starts_with("Open Auto-Show Studio"))
        .expect("missing Open Auto-Show Studio button")
        .1
        .center();
    press_at(&mut d, &c, WIDE, &mut t, jump);
    assert_eq!(d.screen, Screen::Cues);
    assert!(d.tc.map_zoom == 1 && d.tc.monitor);
}
