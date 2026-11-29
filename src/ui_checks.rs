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
    for src in [include_str!("style.rs"), include_str!("workspace.rs"), include_str!("console.rs"), include_str!("position_pad.rs")] {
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
