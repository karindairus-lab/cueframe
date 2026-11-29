use super::*;
use crate::{checks::Scratch, desk::{Desk, FileAction}, model::Show};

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
