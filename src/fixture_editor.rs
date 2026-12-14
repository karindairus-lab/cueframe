use crate::desk::Desk;
use crate::model::{CellChannels, Profile, ShutterMode, ShutterRange};
use crate::optics::{GoboSlot, GOBOS};
use crate::style::{
    self, ACCENT, ACCENT_EDGE, ACCENT_HI, ACCENT_TINT, ALERT, ALERT_FILL, CARD, EDGE, INK, LIFT,
    MUTED, OK, OK_TINT, RADIUS, WARN, WARN_TINT,
};
use crate::ui_kit::{self, Prominence};
use eframe::egui::{
    self, vec2, Color32, ComboBox, Context, DragValue, Frame, Key, Margin, RichText, ScrollArea,
    Stroke, TextEdit, Ui, Window,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const KINDS: &[&str] = &[
    "Moving head",
    "Profile",
    "Beam",
    "Spot",
    "Wash",
    "Pixel bar",
    "Strobe",
    "Blinder",
    "Scanner",
    "Dimmer",
    "Laser",
    "Fog machine",
    "Hazer",
    "CO2 jet",
    "Spark machine",
    "Flame machine",
    "Confetti",
];

const ATTRS: &[&str] = &[
    "dimmer",
    "dimmerFine",
    "red",
    "redFine",
    "green",
    "greenFine",
    "blue",
    "blueFine",
    "white",
    "whiteFine",
    "amber",
    "uv",
    "cyan",
    "magenta",
    "yellow",
    "cto",
    "ctc",
    "ctb",
    "pan",
    "panFine",
    "tilt",
    "tiltFine",
    "strobe",
    "shutter",
    "colorWheel",
    "gobo",
    "gobo2",
    "goboRotation",
    "prism",
    "prismRotation",
    "frost",
    "focus",
    "focusFine",
    "zoom",
    "zoomFine",
    "iris",
    "blade1",
    "blade2",
    "blade3",
    "blade4",
    "bladeRot",
    "animation",
    "speed",
    "macro",
    "auto",
    "lamp",
    "reset",
    "fog",
    "output",
    "arm",
    "laserMode",
    "unused",
];

const QUICK_TAGS: &[(&str, &str)] = &[
    ("Dim", "dimmer"),
    ("Pan", "pan"),
    ("Tilt", "tilt"),
    ("R", "red"),
    ("G", "green"),
    ("B", "blue"),
    ("W", "white"),
    ("ColW", "colorWheel"),
    ("Gobo", "gobo"),
    ("Prism", "prism"),
    ("Frost", "frost"),
    ("Strobe", "strobe"),
    ("Lamp", "lamp"),
    ("Reset", "reset"),
    ("Unused", "unused"),
];

const STANDARD_SWATCHES: &[(&str, [u8; 3])] = &[
    ("Open / White", [255, 255, 255]),
    ("Red", [255, 36, 36]),
    ("Orange", [255, 138, 24]),
    ("Yellow", [255, 224, 32]),
    ("Green", [36, 214, 72]),
    ("Cyan", [40, 220, 240]),
    ("Blue", [40, 88, 255]),
    ("Magenta", [230, 44, 218]),
    ("UV", [138, 44, 255]),
];

#[derive(Clone, Debug)]
pub struct FixtureEditorState {
    pub open: bool,
    pub live_builder: bool,
    pub edit_profile_idx: Option<usize>,
    pub preview_fixture_id: Option<u32>,

    draft: Profile,
    loaded_key: Option<(bool, Option<usize>, Option<u32>)>,
    tab: usize,
    live_fader_val: u8,
    live_fader_ch: Option<usize>,
    saved_override: Option<(u32, usize, Option<u8>)>,
    capture_color: [u8; 3],
    last_picked_ch: Option<usize>,

    live_builder_u: u16,
    live_builder_a: u16,
    live_builder_ch_count: usize,
    live_builder_faders: Vec<u8>,
    live_builder_attrs: Vec<String>,
    live_builder_name: String,
    live_builder_kind: String,
    live_builder_parked: BTreeSet<(u16, usize)>,

    status_err: String,
}

impl Default for FixtureEditorState {
    fn default() -> Self {
        let ch_count = 8;
        Self {
            open: false,
            live_builder: false,
            edit_profile_idx: None,
            preview_fixture_id: None,
            draft: Profile::new("Custom fixture", "Moving head", "dimmer"),
            loaded_key: None,
            tab: 0,
            live_fader_val: 0,
            live_fader_ch: None,
            saved_override: None,
            capture_color: [255, 255, 255],
            last_picked_ch: None,
            live_builder_u: 1,
            live_builder_a: 1,
            live_builder_ch_count: ch_count,
            live_builder_faders: vec![0; ch_count],
            live_builder_attrs: vec!["unused".into(); ch_count],
            live_builder_name: "Custom fixture".into(),
            live_builder_kind: "Moving head".into(),
            live_builder_parked: BTreeSet::new(),
            status_err: String::new(),
        }
    }
}

impl FixtureEditorState {
    pub fn open_new(&mut self) {
        self.open = true;
        self.live_builder = false;
        self.edit_profile_idx = None;
        self.preview_fixture_id = None;
        self.loaded_key = None;
        self.tab = 0;
        self.status_err.clear();
    }

    pub fn open_edit(&mut self, profile_idx: usize, fixture_id: Option<u32>) {
        self.open = true;
        self.live_builder = false;
        self.edit_profile_idx = Some(profile_idx);
        self.preview_fixture_id = fixture_id;
        self.loaded_key = None;
        self.tab = 0;
        self.status_err.clear();
    }

    pub fn open_live_faders(&mut self, fixture_id: Option<u32>) {
        self.open = true;
        self.live_builder = true;
        self.preview_fixture_id = fixture_id;
        self.loaded_key = None;
        self.status_err.clear();
    }
}

impl Desk {
    pub fn fixture_editor_window(&mut self, ctx: &Context) {
        if !self.fixture_editor.open {
            self.restore_editor_live_overrides();
            return;
        }

        let current_key = (
            self.fixture_editor.live_builder,
            self.fixture_editor.edit_profile_idx,
            self.fixture_editor.preview_fixture_id,
        );
        if self.fixture_editor.loaded_key != Some(current_key) {
            self.restore_editor_live_overrides();
            self.init_fixture_editor(current_key);
        }

        let title = if self.fixture_editor.live_builder {
            "Live Fader Fixture Builder"
        } else if self.fixture_editor.edit_profile_idx.is_some() {
            "Edit Fixture Profile"
        } else {
            "New Fixture Profile"
        };

        let mut window_open = self.fixture_editor.open;
        let mut close_requested = false;

        Window::new(title)
            .open(&mut window_open)
            .collapsible(false)
            .default_size([780.0, 560.0])
            .min_width(600.0)
            .min_height(420.0)
            .show(ctx, |ui| {
                if self.fixture_editor.live_builder {
                    close_requested = self.draw_live_builder(ui);
                } else {
                    close_requested = self.draw_profile_editor(ui);
                }
            });

        if !window_open || close_requested {
            self.restore_editor_live_overrides();
            self.fixture_editor.open = false;
            self.fixture_editor.loaded_key = None;
        }
    }

    fn init_fixture_editor(&mut self, key: (bool, Option<usize>, Option<u32>)) {
        let (live_builder, edit_idx, _preview_id) = key;
        self.fixture_editor.status_err.clear();
        self.fixture_editor.last_picked_ch = None;

        if live_builder {
            let u = 1;
            let count = 8;
            let free_a = find_free_address(&self.show, u, count).unwrap_or(1);
            self.fixture_editor.live_builder_u = u;
            self.fixture_editor.live_builder_a = free_a;
            self.fixture_editor.live_builder_ch_count = count;
            self.fixture_editor.live_builder_faders = vec![0; count];
            self.fixture_editor.live_builder_attrs = vec!["unused".into(); count];
            self.fixture_editor.live_builder_name = "Custom fixture".into();
            self.fixture_editor.live_builder_kind = "Moving head".into();
        } else {
            let mut draft = edit_idx
                .and_then(|idx| self.show.profiles.get(idx).cloned())
                .unwrap_or_else(|| {
                    let mut p = Profile::new("Custom fixture", "Moving head", "dimmer");
                    p.labels = vec!["Dimmer".into()];
                    p.defaults = vec![0];
                    p
                });
            sync_profile_parallel_vecs(&mut draft);
            self.fixture_editor.draft = draft;
            self.fixture_editor.tab = 0;
            self.fixture_editor.live_fader_val = 0;
            self.fixture_editor.live_fader_ch = default_wheel_channel(&self.fixture_editor.draft);
        }

        self.fixture_editor.loaded_key = Some(key);
    }

    fn restore_saved_override(&mut self) {
        if let Some((fid, ch, prev)) = self.fixture_editor.saved_override.take() {
            if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == fid) {
                if let Some(v) = prev {
                    f.channels.insert(ch, v);
                } else {
                    f.channels.remove(&ch);
                }
            }
        }
    }

    fn cleanup_live_builder_parked(&mut self) {
        let keys = std::mem::take(&mut self.fixture_editor.live_builder_parked);
        for key in keys {
            self.parked.remove(&key);
        }
    }

    fn restore_editor_live_overrides(&mut self) {
        self.restore_saved_override();
        self.cleanup_live_builder_parked();
    }

    fn draw_profile_editor(&mut self, ui: &mut Ui) -> bool {
        let mut close_requested = false;

        // Header: Name, Kind, Pan/Tilt ranges
        ui_kit::card_full(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Name").color(MUTED).size(12.0));
                ui.add(
                    TextEdit::singleline(&mut self.fixture_editor.draft.name)
                        .desired_width(210.0)
                        .hint_text("Fixture profile name"),
                );

                ui.add_space(6.0);
                ui.label(RichText::new("Kind").color(MUTED).size(12.0));
                ComboBox::from_id_salt("fe_kind")
                    .selected_text(&self.fixture_editor.draft.kind)
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for &k in KINDS {
                            ui.selectable_value(
                                &mut self.fixture_editor.draft.kind,
                                k.to_string(),
                                k,
                            );
                        }
                    });

                ui.add_space(6.0);
                ui.label(RichText::new("Pan").color(MUTED).size(12.0));
                ui.add(
                    DragValue::new(&mut self.fixture_editor.draft.pan)
                        .range(0.0..=720.0)
                        .speed(1.0)
                        .suffix("°"),
                );

                ui.label(RichText::new("Tilt").color(MUTED).size(12.0));
                ui.add(
                    DragValue::new(&mut self.fixture_editor.draft.tilt)
                        .range(0.0..=540.0)
                        .speed(1.0)
                        .suffix("°"),
                );
            });

            ui.collapsing("Simulation · calibration",|ui|{
                let p=&mut self.fixture_editor.draft;
                let c=&mut p.physics;
                ui.label("Giá trị giả định — cần đo/kiểm tra với datasheet");
                ui.horizontal_wrapped(|ui|{
                    ui.label("Manufacturer");
                    ui.add(TextEdit::singleline(&mut p.manufacturer).desired_width(110.0).hint_text("Lumora"));
                    ui.label("Model");
                    ui.add(TextEdit::singleline(&mut p.model_name).desired_width(120.0).hint_text("Fixture"));
                    ui.label("DMX mode");
                    ui.add(TextEdit::singleline(&mut p.gdtf_mode).desired_width(100.0).hint_text("Standard"));
                    ui.label("Source / mode");
                    ui.text_edit_singleline(&mut c.source);
                    for (label,value,lo,hi) in [
                        ("Pan °/s",&mut p.pan_speed_dps,0.,2000.),("Tilt °/s",&mut p.tilt_speed_dps,0.,2000.),
                        ("Pan ramp s",&mut c.pan_ramp_s,0.001,120.),("Tilt ramp s",&mut c.tilt_ramp_s,0.001,120.),
                        ("Brake ratio",&mut c.brake_ratio,0.05,20.),("Latency ms",&mut c.latency_ms,0.,500.),
                        ("Step °",&mut c.microstep_deg,0.,5.),("Resonance Hz",&mut c.resonance_hz,0.,20.),
                        ("Damping",&mut c.damping,0.1,1.2),("Wheel ms/slot",&mut c.wheel_ms,1.,5000.),
                        ("Duty",&mut c.duty,0.001,0.999),("Warm τ s",&mut c.warm_s,0.001,3600.),
                        ("Strike s",&mut c.strike_s,0.,3600.),("Restrike s",&mut c.restrike_s,0.,3600.),
                        ("Dimmer s",&mut c.dimmer_s,0.,120.),("Shutter s",&mut c.shutter_s,0.,120.),("CMY/CTO s",&mut c.filter_s,0.,120.),
                        ("Frost s",&mut c.frost_s,0.001,120.),
                        ("Cool τ s",&mut c.cool_s,0.001,3600.),("Beam °",&mut p.beam_angle_deg,0.,160.),
                        ("Field °",&mut p.field_angle_deg,0.,175.),("Lumens",&mut p.luminous_flux_lm,0.,500000.)
                    ]{ui.label(label);ui.add(DragValue::new(value).speed(0.01).range(lo..=hi));}
                    ui.label("Strobe Hz");
                    for v in &mut c.strobe_hz{ui.add(DragValue::new(v).range(0.0..=200.0));}
                    ui.label("Facets");ui.add(DragValue::new(&mut c.facets).range(2..=16));
                    ui.checkbox(&mut c.longest_pan,"Long aim path");
                    ui.checkbox(&mut c.reversed_speed,"Reverse speed channel");
                    ui.checkbox(&mut c.discharge,"Discharge");
                    ui.checkbox(&mut c.linear_prism,"Linear prism");
                    ui.checkbox(&mut c.bidirectional_prism,"Prism CW / CCW");
                    ui.checkbox(&mut c.index_gobo,"Gobo indexing");
                });
            });
            if self.fixture_editor.draft.unverified {
                ui.add_space(4.0);
                style::badge(
                    ui,
                    WARN,
                    "Imported as unverified — saving will mark this profile verified.",
                );
            }
        });

        ui.add_space(6.0);

        // Tabs
        let prev_tab = self.fixture_editor.tab;
        ui_kit::segmented(
            ui,
            "fe_tabs",
            &mut self.fixture_editor.tab,
            &[
                (0, "Channels", "Channel table, defaults & quick auto-fill"),
                (1, "DMX & Safety", "Lamp, reset, frost, prism & shutter ranges"),
                (2, "Wheels", "Color & gobo wheels + live wheel fader"),
            ],
        );
        if prev_tab != self.fixture_editor.tab && prev_tab == 2 {
            self.restore_saved_override();
        }

        ui.add_space(6.0);

        let safety_res = self.fixture_editor.draft.validate_startup_safety();

        // Main body scroll area (reserve space for footer)
        let body_h = (ui.available_height() - 48.0).max(160.0);
        ScrollArea::vertical()
            .id_salt("fe_body_scroll")
            .max_height(body_h)
            .show(ui, |ui| match self.fixture_editor.tab {
                0 => self.draw_tab_channels(ui),
                1 => self.draw_tab_dmx_safety(ui, &safety_res),
                _ => self.draw_tab_wheels(ui),
            });

        ui.add_space(6.0);
        ui_kit::divider(ui);
        ui.add_space(4.0);

        // Footer: status / safety error + Save / Save as Copy / Cancel
        if !self.fixture_editor.status_err.is_empty() {
            ui.colored_label(ALERT, &self.fixture_editor.status_err);
            ui.add_space(2.0);
        }

        let safety_ok = safety_res.is_ok();
        let name_ok = !self.fixture_editor.draft.name.trim().is_empty();
        let has_channels = !self.fixture_editor.draft.channels.is_empty();
        let can_save = safety_ok && name_ok && has_channels;

        ui.horizontal(|ui| {
            if let Err(ref err) = safety_res {
                ui.label(RichText::new(format!("Safety blocked: {err}")).color(ALERT).size(12.0));
            } else if !name_ok {
                ui.label(RichText::new("Enter a profile name.").color(WARN).size(12.0));
            } else {
                ui.label(
                    RichText::new(format!(
                        "{} channels",
                        self.fixture_editor.draft.channels.len()
                    ))
                    .color(MUTED)
                    .size(12.0),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::button(ui, "Cancel", Prominence::Secondary).clicked() {
                    close_requested = true;
                }

                if ui
                    .add_enabled_ui(can_save, |ui| {
                        ui_kit::button(ui, "Export GDTF…", Prominence::Secondary)
                    })
                    .inner
                    .on_hover_text("Export this fixture profile as a GDTF 1.2 (.gdtf) archive")
                    .clicked()
                {
                    self.export_draft_gdtf();
                }

                if let Some(edit_idx) = self.fixture_editor.edit_profile_idx {
                    let orig_len = self
                        .show
                        .profiles
                        .get(edit_idx)
                        .map(|p| p.channels.len());
                    let same_count = orig_len == Some(self.fixture_editor.draft.channels.len());

                    if same_count {
                        if ui
                            .add_enabled(can_save, style::accent_button("Save"))
                            .clicked()
                        {
                            let mut saved = self.fixture_editor.draft.clone();
                            saved.name = saved.name.trim().to_string();
                            saved.unverified = false;
                            self.show.profiles[edit_idx] = saved;
                            self.dirty = true;
                            close_requested = true;
                        }
                        if ui
                            .add_enabled_ui(can_save, |ui| {
                                ui_kit::button(ui, "Save as Copy", Prominence::Tonal)
                            })
                            .inner
                            .clicked()
                        {
                            let mut copy = self.fixture_editor.draft.clone();
                            copy.unverified = false;
                            copy.name = unique_profile_name(
                                &self.show.profiles,
                                copy.name.trim(),
                                " (copy)",
                            );
                            self.show.profiles.push(copy);
                            self.dirty = true;
                            close_requested = true;
                        }
                    } else {
                        if ui
                            .add_enabled(can_save, style::accent_button("Save as New Profile"))
                            .clicked()
                        {
                            let mut new_p = self.fixture_editor.draft.clone();
                            new_p.unverified = false;
                            let trimmed = new_p.name.trim().to_string();
                            let collides = self
                                .show
                                .profiles
                                .iter()
                                .any(|p| p.name.eq_ignore_ascii_case(&trimmed));
                            new_p.name = if collides {
                                unique_profile_name(&self.show.profiles, &trimmed, " (edited)")
                            } else {
                                trimmed
                            };
                            self.show.profiles.push(new_p);
                            self.dirty = true;
                            close_requested = true;
                        }
                    }
                } else if ui
                    .add_enabled(can_save, style::accent_button("Save Profile"))
                    .clicked()
                {
                    let mut new_p = self.fixture_editor.draft.clone();
                    new_p.name = new_p.name.trim().to_string();
                    new_p.unverified = false;
                    self.show.profiles.push(new_p);
                    self.dirty = true;
                    close_requested = true;
                }
            });
        });

        close_requested
    }

    fn draw_tab_channels(&mut self, ui: &mut Ui) {
        let draft = &mut self.fixture_editor.draft;
        sync_profile_parallel_vecs(draft);

        let mut move_up: Option<usize> = None;
        let mut move_down: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;
        let mut attr_changed_to: Option<(usize, String)> = None;

        ui_kit::section(ui, "CHANNELS", |ui| {
            // Header row
            ui.horizontal(|ui| {
                ui.add_sized([28.0, 18.0], egui::Label::new(RichText::new("#").color(MUTED).size(11.0)));
                ui.add_sized([180.0, 18.0], egui::Label::new(RichText::new("Label").color(MUTED).size(11.0)));
                ui.add_sized([140.0, 18.0], egui::Label::new(RichText::new("Attr").color(MUTED).size(11.0)));
                ui.add_sized([80.0, 18.0], egui::Label::new(RichText::new("Default").color(MUTED).size(11.0)));
                ui.label(RichText::new("Order / Remove").color(MUTED).size(11.0));
            });
            ui_kit::divider(ui);

            let len = draft.channels.len();
            for i in 0..len {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [28.0, 22.0],
                        egui::Label::new(RichText::new(format!("{}", i + 1)).monospace().color(MUTED)),
                    );

                    ui.add_sized(
                        [180.0, 22.0],
                        TextEdit::singleline(&mut draft.labels[i]).hint_text("Channel label"),
                    );

                    let prev_attr = draft.channels[i].clone();
                    ComboBox::from_id_salt(("fe_attr", i))
                        .selected_text(&draft.channels[i])
                        .width(132.0)
                        .show_ui(ui, |ui| {
                            for &a in ATTRS {
                                ui.selectable_value(&mut draft.channels[i], a.to_string(), a);
                            }
                        });
                    if draft.channels[i] != prev_attr {
                        attr_changed_to = Some((i, draft.channels[i].clone()));
                    }

                    ui.add_sized(
                        [76.0, 22.0],
                        DragValue::new(&mut draft.defaults[i]).range(0..=255),
                    );

                    if ui
                        .add_enabled(i > 0, egui::Button::new("^").min_size(vec2(24.0, 22.0)))
                        .on_hover_text("Move up")
                        .clicked()
                    {
                        move_up = Some(i);
                    }
                    if ui
                        .add_enabled(i + 1 < len, egui::Button::new("v").min_size(vec2(24.0, 22.0)))
                        .on_hover_text("Move down")
                        .clicked()
                    {
                        move_down = Some(i);
                    }
                    if ui
                        .add_enabled(len > 1, egui::Button::new("x").min_size(vec2(24.0, 22.0)))
                        .on_hover_text("Delete channel")
                        .clicked()
                    {
                        delete_idx = Some(i);
                    }
                });
            }

            // Apply smart auto-fill when an attribute is picked
            if let Some((i, new_attr)) = attr_changed_to {
                self.fixture_editor.last_picked_ch = Some(i);
                if new_attr == "red" {
                    set_or_push_attr(draft, i + 1, "green");
                    set_or_push_attr(draft, i + 2, "blue");
                }
            }

            if let Some(i) = move_up {
                swap_channel(draft, i, i - 1);
            } else if let Some(i) = move_down {
                swap_channel(draft, i, i + 1);
            } else if let Some(i) = delete_idx {
                delete_channel(draft, i);
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui_kit::button(ui, "+ Add channel", Prominence::Tonal).clicked() {
                    draft.channels.push("unused".into());
                    draft.labels.push(String::new());
                    draft.defaults.push(0);
                }

                // Contextual quick-fill chips for RGB (+W, +A, +UV) or Pan (+PanFine, +Tilt, +TiltFine)
                let ctx_idx = self
                    .fixture_editor
                    .last_picked_ch
                    .filter(|&idx| idx < draft.channels.len());
                let has_red = ctx_idx.is_some_and(|idx| draft.channels[idx] == "red")
                    || draft.channels.iter().any(|c| c == "red");
                let has_pan = ctx_idx.is_some_and(|idx| draft.channels[idx] == "pan")
                    || draft.channels.iter().any(|c| c == "pan");

                if has_red {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Color:").color(MUTED).size(11.5));
                    for &(label, attr) in &[("+W", "white"), ("+A", "amber"), ("+UV", "uv")] {
                        if ui_kit::chip(ui, label, false, None).clicked() {
                            insert_after_block(draft, &["red", "green", "blue", "white", "amber"], attr);
                        }
                    }
                }

                if has_pan {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Motion:").color(MUTED).size(11.5));
                    for &(label, attr) in &[
                        ("+PanFine", "panFine"),
                        ("+Tilt", "tilt"),
                        ("+TiltFine", "tiltFine"),
                    ] {
                        if ui_kit::chip(ui, label, false, None).clicked() {
                            insert_after_block(draft, &["pan", "panFine", "tilt"], attr);
                        }
                    }
                }
            });
        });
    }

    fn draw_tab_dmx_safety(&mut self, ui: &mut Ui, safety_res: &Result<(), String>) {
        // Real-time safety banner
        match safety_res {
            Err(err) => {
                Frame::new()
                    .fill(ALERT_FILL)
                    .stroke(Stroke::new(1.0_f32, ALERT))
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("STARTUP SAFETY VIOLATION: {err}"))
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
                ui.add_space(6.0);
            }
            Ok(()) => {
                if self.fixture_editor.draft.reset_val.is_some()
                    || self
                        .fixture_editor
                        .draft
                        .channels
                        .iter()
                        .any(|c| c == "lamp" || c == "reset")
                {
                    Frame::new()
                        .fill(OK_TINT)
                        .stroke(Stroke::new(1.0_f32, OK))
                        .corner_radius(RADIUS)
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(
                                RichText::new("Startup safety OK: no lamp/reset default within ±5 of reset value.")
                                    .color(OK)
                                    .size(12.0),
                            );
                        });
                    ui.add_space(6.0);
                }
            }
        }

        let draft = &mut self.fixture_editor.draft;

        ui_kit::section(ui, "LAMP, RESET & FROST", |ui| {
            opt_u8_row(ui, "Lamp On DMX value", &mut draft.lamp_on, 200);
            opt_u8_row(ui, "Lamp Off DMX value", &mut draft.lamp_off, 240);
            opt_u8_row(ui, "Reset DMX value", &mut draft.reset_val, 250);

            ui.horizontal(|ui| {
                let mut enabled = draft.frost_range.is_some();
                if ui.checkbox(&mut enabled, "Frost range").changed() {
                    draft.frost_range = if enabled { Some([1, 255]) } else { None };
                }
                if let Some(ref mut range) = draft.frost_range {
                    ui.label(RichText::new("From").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut range[0]).range(0..=255));
                    ui.label(RichText::new("To").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut range[1]).range(0..=255));
                }
            });
        });

        ui.add_space(6.0);

        ui_kit::section(ui, "PRISM ON RANGES", |ui| {
            let mut remove_idx = None;
            for (i, range) in draft.prism_on.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{}", i + 1)).color(MUTED).size(12.0));
                    ui.label(RichText::new("From").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut range[0]).range(0..=255));
                    ui.label(RichText::new("To").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut range[1]).range(0..=255));
                    if ui.small_button("x").clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                draft.prism_on.remove(i);
            }
            if ui_kit::button(ui, "+ Add prism range", Prominence::Secondary).clicked() {
                draft.prism_on.push([21, 255]);
            }
        });

        ui.add_space(6.0);

        ui_kit::section(ui, "SHUTTER RANGES", |ui| {
            let mut remove_idx = None;
            for (i, sr) in draft.shutter.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("#{}", i + 1)).color(MUTED).size(12.0));
                    ui.label(RichText::new("From").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut sr.from).range(0..=255));
                    ui.label(RichText::new("To").color(MUTED).size(12.0));
                    ui.add(DragValue::new(&mut sr.to).range(0..=255));
                    ComboBox::from_id_salt(("fe_shutter", i))
                        .selected_text(shutter_label(sr.kind))
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut sr.kind, ShutterMode::Open, "Open");
                            ui.selectable_value(&mut sr.kind, ShutterMode::Closed, "Closed");
                            for mode in [ShutterMode::Strobe, ShutterMode::PulseUp, ShutterMode::PulseDown, ShutterMode::Random] {
                                ui.selectable_value(&mut sr.kind, mode, shutter_label(mode));
                            }
                        });
                    if ui.small_button("x").clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                draft.shutter.remove(i);
            }
            if ui_kit::button(ui, "+ Add shutter range", Prominence::Secondary).clicked() {
                draft.shutter.push(ShutterRange {
                    from: 0,
                    to: 31,
                    kind: ShutterMode::Open,
                });
            }
        });
    }

    fn draw_tab_wheels(&mut self, ui: &mut Ui) {
        let preview_fid = self.fixture_editor.preview_fixture_id;
        let has_preview = preview_fid.is_some();

        ui.columns(if has_preview { 2 } else { 1 }, |cols| {
            let mut main_col = 0;

            if let Some(fid) = preview_fid {
                main_col = 1;
                let ui = &mut cols[0];
                ui_kit::section(ui, "LIVE WHEEL FADER", |ui| {
                    let fname = self
                        .show
                        .fixture(fid)
                        .map(|f| f.name.clone())
                        .unwrap_or_else(|| format!("Fixture #{fid}"));
                    ui.label(RichText::new(fname).strong().color(INK));

                    let ch_count = self.fixture_editor.draft.channels.len();
                    if ch_count == 0 {
                        ui.label(RichText::new("Add channels first.").color(MUTED));
                        return;
                    }

                    let mut sel_ch = self
                        .fixture_editor
                        .live_fader_ch
                        .unwrap_or_else(|| {
                            default_wheel_channel(&self.fixture_editor.draft).unwrap_or(0)
                        })
                        .min(ch_count - 1);

                    let sel_label = format!(
                        "Ch {}: {}",
                        sel_ch + 1,
                        self.fixture_editor.draft.channels[sel_ch]
                    );
                    ComboBox::from_id_salt("fe_live_wheel_ch")
                        .selected_text(sel_label)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for (i, attr) in
                                self.fixture_editor.draft.channels.iter().enumerate()
                            {
                                ui.selectable_value(
                                    &mut sel_ch,
                                    i,
                                    format!("Ch {}: {}", i + 1, attr),
                                );
                            }
                        });
                    self.fixture_editor.live_fader_ch = Some(sel_ch);

                    ui.add_space(6.0);

                    // Vertical live fader
                    let mut norm = self.fixture_editor.live_fader_val as f32 / 255.0;
                    ui.horizontal(|ui| {
                        if style::fader_v(ui, &mut norm, ACCENT, 160.0).changed() {
                            self.fixture_editor.live_fader_val =
                                (norm * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "DMX {}",
                                    self.fixture_editor.live_fader_val
                                ))
                                .monospace()
                                .size(16.0)
                                .strong()
                                .color(ACCENT_HI),
                            );
                            ui.add(
                                DragValue::new(&mut self.fixture_editor.live_fader_val)
                                    .range(0..=255),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Swatch").color(MUTED).size(11.5));
                                ui.color_edit_button_srgb(&mut self.fixture_editor.capture_color);
                            });
                        });
                    });

                    // Push live fader value into fixture.channels[sel_ch]
                    self.apply_live_wheel_override(fid, sel_ch, self.fixture_editor.live_fader_val);

                    ui.add_space(6.0);
                    let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                    let capture_clicked =
                        ui_kit::button(ui, "+ Capture DMX value", Prominence::Primary)
                            .on_hover_text("Also triggered by Enter")
                            .clicked();

                    if capture_clicked || enter_pressed {
                        let dmx = self.fixture_editor.live_fader_val;
                        let attr = self
                            .fixture_editor
                            .draft
                            .channels
                            .get(sel_ch)
                            .map(String::as_str)
                            .unwrap_or("");
                        if attr == "gobo" {
                            self.fixture_editor.draft.gobos.push(GoboSlot {
                                from: dmx,
                                to: dmx.saturating_add(7),
                                gobo: "open".into(),
                                shake: false,
                                image: None,
                            });
                        } else {
                            self.fixture_editor
                                .draft
                                .wheel
                                .push((dmx, self.fixture_editor.capture_color));
                        }
                    }
                });
            }

            let ui = &mut cols[main_col];
            let draft = &mut self.fixture_editor.draft;

            ui_kit::section(ui, "COLOR WHEEL", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for &(name, rgb) in STANDARD_SWATCHES {
                        if ui_kit::chip(ui, name, false, Some(style::color(rgb))).clicked() {
                            let next_dmx = draft
                                .wheel
                                .last()
                                .map(|(v, _)| v.saturating_add(16))
                                .unwrap_or(0);
                            draft.wheel.push((next_dmx, rgb));
                        }
                    }
                });

                ui.add_space(4.0);
                let mut remove_idx = None;
                for (i, (dmx, rgb)) in draft.wheel.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("DMX").color(MUTED).size(12.0));
                        ui.add(DragValue::new(dmx).range(0..=255));
                        ui.color_edit_button_srgb(rgb);
                        if ui.small_button("x").clicked() {
                            remove_idx = Some(i);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    draft.wheel.remove(i);
                }

                if ui_kit::button(ui, "+ Add color slot", Prominence::Secondary).clicked() {
                    let next_dmx = draft
                        .wheel
                        .last()
                        .map(|(v, _)| v.saturating_add(16))
                        .unwrap_or(0);
                    draft.wheel.push((next_dmx, [255, 255, 255]));
                }
            });

            ui.add_space(6.0);

            ui_kit::section(ui, "GOBO WHEEL", |ui| {
                let mut remove_idx = None;
                for (i, slot) in draft.gobos.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut slot.from).range(0..=255));
                        ui.label(RichText::new("..").color(MUTED));
                        ui.add(DragValue::new(&mut slot.to).range(0..=255));

                        let selected_name = gobo_display_name(&slot.gobo);
                        ComboBox::from_id_salt(("fe_gobo", i))
                            .selected_text(selected_name)
                            .width(110.0)
                            .show_ui(ui, |ui| {
                                for &(id, label) in &GOBOS {
                                    ui.selectable_value(&mut slot.gobo, id.to_string(), label);
                                }
                                ui.selectable_value(
                                    &mut slot.gobo,
                                    "scroll".to_string(),
                                    "Scroll",
                                );
                            });

                        ui.checkbox(&mut slot.shake, "Shake");
                        if ui.small_button("x").clicked() {
                            remove_idx = Some(i);
                        }
                    });
                }
                if let Some(i) = remove_idx {
                    draft.gobos.remove(i);
                }

                if ui_kit::button(ui, "+ Add gobo slot", Prominence::Secondary).clicked() {
                    let next_from = draft
                        .gobos
                        .last()
                        .map(|s| s.to.saturating_add(1))
                        .unwrap_or(0);
                    draft.gobos.push(GoboSlot {
                        from: next_from,
                        to: next_from.saturating_add(15),
                        gobo: "open".into(),
                        shake: false,
                        image: None,
                    });
                }
            });
        });
    }

    fn apply_live_wheel_override(&mut self, fid: u32, wheel_ch: usize, val: u8) {
        if let Some((old_fid, old_ch, _)) = self.fixture_editor.saved_override {
            if (old_fid, old_ch) != (fid, wheel_ch) {
                self.restore_saved_override();
            }
        }
        if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == fid) {
            if self.fixture_editor.saved_override.is_none() {
                let prev = f.channels.get(&wheel_ch).copied();
                self.fixture_editor.saved_override = Some((fid, wheel_ch, prev));
            }
            f.channels.insert(wheel_ch, val);
        }
    }

    fn draw_live_builder(&mut self, ui: &mut Ui) -> bool {
        let mut close_requested = false;

        let prev_u = self.fixture_editor.live_builder_u;
        let prev_a = self.fixture_editor.live_builder_a;
        let prev_count = self.fixture_editor.live_builder_ch_count;

        ui_kit::card_full(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Name").color(MUTED).size(12.0));
                ui.add(
                    TextEdit::singleline(&mut self.fixture_editor.live_builder_name)
                        .desired_width(180.0)
                        .hint_text("Fixture name"),
                );

                ui.label(RichText::new("Kind").color(MUTED).size(12.0));
                ComboBox::from_id_salt("fe_lb_kind")
                    .selected_text(&self.fixture_editor.live_builder_kind)
                    .width(125.0)
                    .show_ui(ui, |ui| {
                        for &k in KINDS {
                            ui.selectable_value(
                                &mut self.fixture_editor.live_builder_kind,
                                k.to_string(),
                                k,
                            );
                        }
                    });

                ui.label(RichText::new("U").color(MUTED).size(12.0));
                ui.add(
                    DragValue::new(&mut self.fixture_editor.live_builder_u).range(1..=63999),
                );

                ui.label(RichText::new("Addr").color(MUTED).size(12.0));
                ui.add(DragValue::new(&mut self.fixture_editor.live_builder_a).range(1..=512));

                if ui.small_button("Auto free").clicked() {
                    if let Some(a) = find_free_address(
                        &self.show,
                        self.fixture_editor.live_builder_u,
                        self.fixture_editor.live_builder_ch_count,
                    ) {
                        self.fixture_editor.live_builder_a = a;
                    }
                }

                ui.label(RichText::new("Ch").color(MUTED).size(12.0));
                ui.add(
                    DragValue::new(&mut self.fixture_editor.live_builder_ch_count).range(1..=48),
                );
            });
        });

        let count = self.fixture_editor.live_builder_ch_count.clamp(1, 48);
        self.fixture_editor.live_builder_ch_count = count;
        if self.fixture_editor.live_builder_faders.len() != count {
            self.fixture_editor.live_builder_faders.resize(count, 0);
        }
        if self.fixture_editor.live_builder_attrs.len() != count {
            self.fixture_editor
                .live_builder_attrs
                .resize(count, "unused".into());
        }

        if prev_u != self.fixture_editor.live_builder_u
            || prev_a != self.fixture_editor.live_builder_a
            || prev_count != count
        {
            self.cleanup_live_builder_parked();
        }

        let u = self.fixture_editor.live_builder_u;
        let a_0 = (self.fixture_editor.live_builder_a as usize).saturating_sub(1);
        let addr_ok = self
            .show
            .patch_ok(u, self.fixture_editor.live_builder_a, count, None);

        if !addr_ok {
            ui.add_space(4.0);
            Frame::new()
                .fill(WARN_TINT)
                .stroke(Stroke::new(1.0_f32, WARN))
                .corner_radius(RADIUS)
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Address range overlaps an existing fixture or exceeds 512.")
                            .color(WARN)
                            .size(12.0),
                    );
                });
        }

        ui.add_space(6.0);

        let faders_h = (ui.available_height() - 48.0).max(220.0);
        ScrollArea::horizontal()
            .id_salt("fe_lb_faders")
            .max_height(faders_h)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..count {
                        let dmx_addr = self.fixture_editor.live_builder_a as usize + i;
                        Frame::new()
                            .fill(CARD)
                            .stroke(Stroke::new(1.0_f32, EDGE))
                            .corner_radius(RADIUS)
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(72.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(format!("Ch {}", i + 1))
                                            .strong()
                                            .size(11.5)
                                            .color(INK),
                                    );
                                    ui.label(
                                        RichText::new(format!("U{u}.{dmx_addr}"))
                                            .monospace()
                                            .size(10.0)
                                            .color(MUTED),
                                    );
                                    ui.label(
                                        RichText::new(&self.fixture_editor.live_builder_attrs[i])
                                            .size(10.5)
                                            .color(ACCENT_HI),
                                    );

                                    let mut norm =
                                        self.fixture_editor.live_builder_faders[i] as f32 / 255.0;
                                    if style::fader_v(ui, &mut norm, ACCENT, 130.0).changed() {
                                        let v = (norm * 255.0).round().clamp(0.0, 255.0) as u8;
                                        self.fixture_editor.live_builder_faders[i] = v;
                                        if a_0 + i < 512 {
                                            self.parked.insert((u, a_0 + i), v);
                                            self.fixture_editor
                                                .live_builder_parked
                                                .insert((u, a_0 + i));
                                        }
                                    }

                                    ui.label(
                                        RichText::new(format!(
                                            "{}",
                                            self.fixture_editor.live_builder_faders[i]
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(INK),
                                    );

                                    ui.add_space(3.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                                        for &(short, attr) in QUICK_TAGS {
                                            let active =
                                                self.fixture_editor.live_builder_attrs[i] == attr;
                                            let btn = egui::Button::new(
                                                RichText::new(short).size(9.5).color(if active {
                                                    ACCENT_HI
                                                } else {
                                                    MUTED
                                                }),
                                            )
                                            .fill(if active { ACCENT_TINT } else { LIFT })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if active { ACCENT_EDGE } else { EDGE },
                                            ))
                                            .min_size(vec2(28.0, 18.0));

                                            if ui.add(btn).clicked() {
                                                self.fixture_editor.live_builder_attrs[i] =
                                                    attr.to_string();
                                                // RGB / Pan-Tilt auto-advance
                                                if attr == "red" {
                                                    if i + 1 < count
                                                        && self.fixture_editor.live_builder_attrs
                                                            [i + 1]
                                                            == "unused"
                                                    {
                                                        self.fixture_editor.live_builder_attrs
                                                            [i + 1] = "green".into();
                                                    }
                                                    if i + 2 < count
                                                        && self.fixture_editor.live_builder_attrs
                                                            [i + 2]
                                                            == "unused"
                                                    {
                                                        self.fixture_editor.live_builder_attrs
                                                            [i + 2] = "blue".into();
                                                    }
                                                } else if attr == "pan"
                                                    && i + 1 < count
                                                    && self.fixture_editor.live_builder_attrs[i + 1]
                                                        == "unused"
                                                {
                                                    self.fixture_editor.live_builder_attrs
                                                        [i + 1] = "tilt".into();
                                                }
                                            }
                                        }
                                    });
                                });
                            });
                    }
                });
            });

        ui.add_space(6.0);
        ui_kit::divider(ui);
        ui.add_space(4.0);

        if !self.fixture_editor.status_err.is_empty() {
            ui.colored_label(ALERT, &self.fixture_editor.status_err);
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "Live probing {count} channels on U{u}.{}",
                    self.fixture_editor.live_builder_a
                ))
                .color(MUTED)
                .size(12.0),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::button(ui, "Cancel", Prominence::Secondary).clicked() {
                    close_requested = true;
                }

                let name_owned = self.fixture_editor.live_builder_name.trim().to_string();
                let can_patch = addr_ok && !name_owned.is_empty();
                if ui
                    .add_enabled(can_patch, style::accent_button("Save & Patch"))
                    .clicked()
                {
                    let profile = Profile {
                        name: name_owned.clone(),
                        kind: self.fixture_editor.live_builder_kind.clone(),
                        channels: self.fixture_editor.live_builder_attrs.clone(),
                        pan: 540.0,
                        tilt: 270.0,
                        defaults: vec![0; count],
                        labels: vec![],
                        wheel: vec![],
                        shutter: vec![],
                        gobos: vec![],
                        prism_on: vec![],
                        frost_range: None,
                        lamp_on: None,
                        lamp_off: None,
                        reset_val: None,
                        rainbow_vals: vec![],
                        ring_slots: vec![],
                        auto_programs: vec![],
                        speed_links: vec![],
                        macros: vec![],
                        unverified: false,
                        ..Default::default()
                    };

                    if let Err(err) = profile.validate_startup_safety() {
                        self.fixture_editor.status_err = err;
                    } else {
                        self.cleanup_live_builder_parked();
                        self.show.profiles.push(profile);
                        let pidx = self.show.profiles.len() - 1;
                        let a = self.fixture_editor.live_builder_a;
                        match self.show.patch(pidx, &name_owned, u, a, 1, false) {
                            Ok(_) => {
                                self.dirty = true;
                                close_requested = true;
                            }
                            Err(err) => {
                                self.show.profiles.pop();
                                self.fixture_editor.status_err = err;
                            }
                        }
                    }
                }
            });
        });

        close_requested
    }

    fn export_draft_gdtf(&mut self) {
        let mut prof = self.fixture_editor.draft.clone();
        prof.name = prof.name.trim().to_string();
        let suggest = crate::gdtf_export::suggested_gdtf_filename(&prof);
        let picked = pick_gdtf_export_path(&suggest);
        let Some(mut path) = picked else {
            return;
        };
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gdtf"))
        {
            let mut os = path.into_os_string();
            os.push(".gdtf");
            path = PathBuf::from(os);
        }
        match export_profile_gdtf_file(&prof, &path) {
            Ok(bytes) => {
                self.fixture_editor.status_err.clear();
                self.notify(
                    format!("Exported GDTF ({bytes} bytes): {}", path.display()),
                    false,
                );
            }
            Err(err) => {
                self.fixture_editor.status_err = err.clone();
                self.notify(err, true);
            }
        }
    }
}

pub fn export_profile_gdtf_file(profile: &Profile, path: &Path) -> Result<usize, String> {
    profile.validate_startup_safety()?;
    let bytes = crate::gdtf_export::export_profile_gdtf(profile)?;
    crate::gdtf_export::validate_gdtf_bytes(&bytes)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    crate::files::atomic(path, &bytes)?;
    Ok(bytes.len())
}

fn pick_gdtf_export_path(default_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    if !cfg!(test) {
        let script = "on run argv\ntry\nset picked to choose file name with prompt (item 1 of argv) default name (item 2 of argv)\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run";
        if let Ok(r) = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", script, "--", "Export GDTF fixture profile", default_name])
            .output()
        {
            if r.status.success() {
                let p = String::from_utf8_lossy(&r.stdout).trim().to_owned();
                return (!p.is_empty()).then(|| PathBuf::from(p));
            }
        }
    }
    let dir = crate::files::app_support_dir().join("gdtf");
    Some(dir.join(default_name))
}

fn remap_cell_channels(ch: &mut CellChannels, mut f: impl FnMut(u16) -> Option<u16>) {
    for slot in [
        &mut ch.dimmer,
        &mut ch.dimmer_fine,
        &mut ch.red,
        &mut ch.red_fine,
        &mut ch.green,
        &mut ch.green_fine,
        &mut ch.blue,
        &mut ch.blue_fine,
        &mut ch.white,
        &mut ch.white_fine,
        &mut ch.amber,
        &mut ch.uv,
        &mut ch.cyan,
        &mut ch.magenta,
        &mut ch.yellow,
        &mut ch.strobe,
        &mut ch.pan,
        &mut ch.pan_fine,
        &mut ch.tilt,
        &mut ch.tilt_fine,
        &mut ch.zoom,
        &mut ch.zoom_fine,
    ] {
        *slot = slot.and_then(&mut f);
    }
    ch.extra.retain_mut(|(_, o)| {
        if let Some(mapped) = f(*o) {
            *o = mapped;
            true
        } else {
            false
        }
    });
}

fn sync_profile_parallel_vecs(p: &mut Profile) {
    let n = p.channels.len();
    if p.labels.len() != n {
        p.labels.resize(n, String::new());
    }
    if p.defaults.len() != n {
        p.defaults.resize(n, 0);
    }
    let limit = n as u16;
    p.channel_functions.retain_mut(|cf| {
        if cf.offsets.is_empty() || cf.offsets.iter().any(|&o| o >= limit) {
            return false;
        }
        if let Some(mm) = &cf.mode_master {
            if mm.target_offsets.is_empty() || mm.target_offsets.iter().any(|&o| o >= limit) {
                cf.mode_master = None;
            }
        }
        true
    });
    p.mode_masters
        .retain(|m| (m[0] as usize) < n && (m[3] as usize) < n);
    p.speed_links
        .retain(|&(a, b)| (a as usize) < n && (b as usize) < n);
    for cell in &mut p.cells {
        remap_cell_channels(&mut cell.channel_offsets, |o| (o < limit).then_some(o));
    }
}

fn swap_channel(p: &mut Profile, a: usize, b: usize) {
    if a == b || a >= p.channels.len() || b >= p.channels.len() {
        return;
    }
    p.channels.swap(a, b);
    p.labels.swap(a, b);
    p.defaults.swap(a, b);
    let (au, bu) = (a as u16, b as u16);
    let map = |o: u16| if o == au { bu } else if o == bu { au } else { o };
    for cf in &mut p.channel_functions {
        for o in &mut cf.offsets {
            *o = map(*o);
        }
        if let Some(mm) = &mut cf.mode_master {
            for o in &mut mm.target_offsets {
                *o = map(*o);
            }
        }
    }
    for m in &mut p.mode_masters {
        m[0] = map(m[0]);
        m[3] = map(m[3]);
    }
    for (x, y) in &mut p.speed_links {
        *x = map(*x);
        *y = map(*y);
    }
    for cell in &mut p.cells {
        remap_cell_channels(&mut cell.channel_offsets, |o| Some(map(o)));
    }
}

fn delete_channel(p: &mut Profile, idx: usize) {
    if idx >= p.channels.len() {
        return;
    }
    p.channels.remove(idx);
    if idx < p.labels.len() {
        p.labels.remove(idx);
    }
    if idx < p.defaults.len() {
        p.defaults.remove(idx);
    }
    let u = idx as u16;
    let map = |o: u16| if o == u { None } else if o > u { Some(o - 1) } else { Some(o) };
    p.channel_functions.retain_mut(|cf| {
        if cf.offsets.contains(&u) {
            return false;
        }
        for o in &mut cf.offsets {
            if *o > u {
                *o -= 1;
            }
        }
        if let Some(mm) = &mut cf.mode_master {
            if mm.target_offsets.contains(&u) {
                cf.mode_master = None;
            } else {
                for o in &mut mm.target_offsets {
                    if *o > u {
                        *o -= 1;
                    }
                }
            }
        }
        true
    });
    p.mode_masters.retain_mut(|m| {
        if m[0] == u || m[3] == u {
            return false;
        }
        if m[0] > u {
            m[0] -= 1;
        }
        if m[3] > u {
            m[3] -= 1;
        }
        true
    });
    p.speed_links.retain_mut(|(x, y)| {
        if *x == u || *y == u {
            return false;
        }
        if *x > u {
            *x -= 1;
        }
        if *y > u {
            *y -= 1;
        }
        true
    });
    for cell in &mut p.cells {
        remap_cell_channels(&mut cell.channel_offsets, map);
    }
}

fn set_or_push_attr(p: &mut Profile, idx: usize, attr: &str) {
    if idx < p.channels.len() {
        if p.channels[idx] == "unused" {
            p.channels[idx] = attr.to_string();
        }
    } else if idx == p.channels.len() {
        p.channels.push(attr.to_string());
        p.labels.push(String::new());
        p.defaults.push(0);
    }
}

fn insert_after_block(p: &mut Profile, block_attrs: &[&str], new_attr: &str) {
    if p.channels.iter().any(|c| c == new_attr) {
        return;
    }
    let pos = p
        .channels
        .iter()
        .rposition(|c| block_attrs.contains(&c.as_str()))
        .map(|i| i + 1)
        .unwrap_or(p.channels.len());
    p.channels.insert(pos, new_attr.to_string());
    p.labels.insert(pos, String::new());
    p.defaults.insert(pos, 0);
    let u = pos as u16;
    let bump = |o: u16| if o >= u { o.saturating_add(1) } else { o };
    for cf in &mut p.channel_functions {
        for o in &mut cf.offsets {
            *o = bump(*o);
        }
        if let Some(mm) = &mut cf.mode_master {
            for o in &mut mm.target_offsets {
                *o = bump(*o);
            }
        }
    }
    for m in &mut p.mode_masters {
        m[0] = bump(m[0]);
        m[3] = bump(m[3]);
    }
    for (x, y) in &mut p.speed_links {
        *x = bump(*x);
        *y = bump(*y);
    }
    for cell in &mut p.cells {
        remap_cell_channels(&mut cell.channel_offsets, |o| Some(bump(o)));
    }
}

fn opt_u8_row(ui: &mut Ui, label: &str, opt: &mut Option<u8>, default_val: u8) {
    ui.horizontal(|ui| {
        let mut enabled = opt.is_some();
        if ui.checkbox(&mut enabled, label).changed() {
            *opt = if enabled { Some(default_val) } else { None };
        }
        if let Some(ref mut v) = opt {
            ui.add(DragValue::new(v).range(0..=255));
        }
    });
}

fn shutter_label(mode: ShutterMode) -> &'static str {
    match mode {
        ShutterMode::Open => "Open",
        ShutterMode::Closed => "Closed",
        ShutterMode::Strobe => "Strobe",
        ShutterMode::PulseUp => "Pulse up",
        ShutterMode::PulseDown => "Pulse down",
        ShutterMode::Random => "Random",
    }
}

fn gobo_display_name(id: &str) -> &str {
    if id == "scroll" {
        return "Scroll";
    }
    GOBOS
        .iter()
        .find(|(gid, _)| *gid == id)
        .map(|(_, label)| *label)
        .unwrap_or(id)
}

fn default_wheel_channel(p: &Profile) -> Option<usize> {
    p.channels
        .iter()
        .position(|c| c == "colorWheel")
        .or_else(|| p.channels.iter().position(|c| c == "gobo"))
}

fn unique_profile_name(profiles: &[Profile], base: &str, suffix: &str) -> String {
    let candidate = format!("{base}{suffix}");
    if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(&candidate)) {
        return candidate;
    }
    for n in 2..=99 {
        let c = format!("{base}{suffix} {n}");
        if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(&c)) {
            return c;
        }
    }
    format!("{base}{suffix} *")
}

fn find_free_address(show: &crate::model::Show, universe: u16, span: usize) -> Option<u16> {
    if span == 0 || span > 512 {
        return None;
    }
    (1..=(513 - span) as u16).find(|&a| show.patch_ok(universe, a, span, None))
}

#[cfg(test)]
mod fixture_editor_extension_tests {
    use super::*;
    use crate::model::{ChannelFunction, GeometryCell, ModeMasterRule};

    #[test]
    fn channel_edits_remap_and_prune_functions_mode_masters_speed_links_and_cells() {
        let mut p = Profile::new("Test", "Moving head", "pan tilt dimmer red green blue speed");
        sync_profile_parallel_vecs(&mut p);
        p.channel_functions.push(ChannelFunction {
            offsets: vec![2],
            name: "Dim".into(),
            attribute: "Dimmer".into(),
            dmx_from: 0,
            dmx_to: 255,
            mode_master: Some(ModeMasterRule { target_offsets: vec![6], from: 0, to: 127 }),
            ..Default::default()
        });
        p.mode_masters.push([2, 0, 255, 6, 0, 127]);
        p.speed_links.push((0, 6));
        p.cells.push(GeometryCell {
            name: "Cell 1".into(),
            order: 0,
            channel_offsets: CellChannels {
                dimmer: Some(2),
                red: Some(3),
                green: Some(4),
                blue: Some(5),
                ..Default::default()
            },
            ..Default::default()
        });

        // Swap ch 2 (dimmer) <-> ch 3 (red)
        swap_channel(&mut p, 2, 3);
        assert_eq!(p.channel_functions[0].offsets, vec![3]);
        assert_eq!(p.mode_masters[0][0], 3);
        assert_eq!(p.cells[0].channel_offsets.dimmer, Some(3));
        assert_eq!(p.cells[0].channel_offsets.red, Some(2));

        // Insert white after blue (index 6, pushing speed from 6 -> 7)
        insert_after_block(&mut p, &["red", "green", "blue"], "white");
        assert_eq!(p.channels[6], "white");
        assert_eq!(p.channels[7], "speed");
        assert_eq!(p.channel_functions[0].mode_master.as_ref().unwrap().target_offsets, vec![7]);
        assert_eq!(p.mode_masters[0][3], 7);
        assert_eq!(p.speed_links[0], (0, 7));

        // Delete ch 1 (tilt): offsets > 1 shift down by 1
        delete_channel(&mut p, 1);
        assert_eq!(p.channel_functions[0].offsets, vec![2]);
        assert_eq!(p.channel_functions[0].mode_master.as_ref().unwrap().target_offsets, vec![6]);
        assert_eq!(p.mode_masters[0], [2, 0, 255, 6, 0, 127]);
        assert_eq!(p.speed_links[0], (0, 6));
        assert_eq!(p.cells[0].channel_offsets.dimmer, Some(2));
        assert_eq!(p.cells[0].channel_offsets.red, Some(1));

        // Delete master channel 6 (speed): prunes mode_master, mode_masters, speed_links
        delete_channel(&mut p, 6);
        assert!(p.channel_functions[0].mode_master.is_none());
        assert!(p.mode_masters.is_empty());
        assert!(p.speed_links.is_empty());
        assert!(p.validate_startup_safety().is_ok());
    }

    #[test]
    fn attrs_and_kinds_cover_extended_fixture_types_and_channels() {
        for k in ["Strobe", "Blinder", "Scanner", "Dimmer"] {
            assert!(KINDS.contains(&k), "missing kind {k}");
        }
        for a in ["cyan", "magenta", "yellow", "cto", "ctc", "iris", "dimmerFine", "redFine", "blade1", "bladeRot", "gobo2", "macro", "auto", "fog"] {
            assert!(ATTRS.contains(&a), "missing attr {a}");
        }
    }
}
