//! The app shell: the vertical mode rail, the top bar, the status bar and the panels of the
//! current screen. Full view hides the rail and the top bar but keeps a floating Blackout.
use crate::{desk::*, mode::{Mode, Screen}, model::tc, style::*};
use eframe::egui::*;
use std::collections::BTreeSet;

/// Rail width with labels, and with icons only below `COMPACT_BELOW` px of window width.
const RAIL: f32 = 76.;
const RAIL_COMPACT: f32 = 52.;
const COMPACT_BELOW: f32 = 830.;

impl Desk {
    pub fn chrome(&mut self, ctx: &Context) {
        // Full view only exists on screens with a stage; leaving one always shows the shell again.
        if self.big && !self.screen.has_stage() { self.big = false; }
        if self.big { self.floating_blackout(ctx); } else { self.rail(ctx); self.top_bar(ctx); }
        self.status_bar(ctx);
        self.panels(ctx);
    }

    fn rail(&mut self, ctx: &Context) {
        let compact = ctx.screen_rect().width() < COMPACT_BELOW;
        SidePanel::left("rail")
            .exact_width(if compact { RAIL_COMPACT } else { RAIL })
            .resizable(false)
            .frame(Frame::new().fill(PANEL).stroke(Stroke::new(1_f32, EDGE)).inner_margin(Margin::symmetric(4, 8)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                    crate::brand::paint(ui.painter(), r);
                });
                ui.add_space(10.);
                for mode in [Mode::Build, Mode::Program, Mode::Show] { self.rail_mode(ui, mode, compact); }
                // Setup is pinned to the bottom. Its entries are added top-down like the others,
                // so their order (and keyboard focus order) does not depend on the pinning.
                let open = self.screen.mode() == Mode::Setup;
                let (item, sub) = if compact { (40., 30.) } else { (48., 25.) };
                let n = Mode::Setup.screens().len() as f32;
                let need = item + if open { n * (sub + 2.) } else { 0. };
                let gap = ui.available_height() - need;
                if gap > 0. { ui.add_space(gap); }
                self.rail_mode(ui, Mode::Setup, compact);
            });
    }

    fn rail_mode(&mut self, ui: &mut Ui, mode: Mode, compact: bool) {
        let open = self.screen.mode() == mode;
        if rail_item(ui, mode.label(), mode.label(), open, compact, false).clicked() { self.go_mode(mode); }
        if open && mode.screens().len() > 1 {
            for &s in mode.screens() {
                if rail_item(ui, s.label(), s.label(), self.screen == s, compact, true).clicked() { self.go_to(s); }
            }
        }
    }

    /// The master column is the Show screen's own master; elsewhere the top bar carries one.
    fn master_column(&self, width: f32) -> bool { self.screen == Screen::Perform && !self.big && width > 975. }

    fn top_bar(&mut self, ctx: &Context) {
        let width = ctx.screen_rect().width();
        let master = !self.master_column(width);
        TopBottomPanel::top("top_bar").exact_height(46.).frame(Frame::new().fill(PANEL).stroke(Stroke::new(1_f32, EDGE)).inner_margin(Margin::symmetric(12, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                wordmark(ui);
                ui.separator();
                self.show_menu(ui, ctx);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.blackout_button(ui);
                    let dmx_on = self.output.enabled();
                    if crate::ui_kit::status_button(
                        ui,
                        if dmx_on { "DMX LIVE" } else { "DMX OFF" },
                        if dmx_on { OK } else { MUTED },
                        dmx_on,
                        OK_TINT,
                        OK_EDGE,
                        OK,
                    )
                    .on_hover_text("DMX network status · Click to open Output")
                    .clicked()
                    {
                        self.go_to(Screen::Output);
                    }
                    if master {
                        ui.separator();
                        ui.monospace(format!("{:3}%", (self.show.master * 100.).round() as i32));
                        let slider_w = if width < 900. { 68. } else { 104. };
                        crate::ui_kit::inline_slider(ui, &mut self.show.master, 0.0..=1.0, slider_w).on_hover_text("Grand master");
                        if width >= 900. { small(ui, "Master"); }
                    }
                });
            });
        });
    }

    fn show_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        let raw_doc = if self.dirty { format!("{} *", self.show.name) } else { self.show.name.clone() };
        let doc: String = if raw_doc.chars().count() > 14 { format!("{}…", raw_doc.chars().take(13).collect::<String>()) } else { raw_doc };
        let show_mode = self.screen == Screen::Perform;
        ui.menu_button(RichText::new(format!("{doc}  ▾")).size(13.5).color(INK), |ui| {
            ui.set_min_width(185.);
            if show_mode {
                if ui.button("Open show…").clicked() { ui.close_menu(); self.replace(Replace::Open, ctx, false); }
                ui.separator();
                if ui.button("Save show").clicked() { ui.close_menu(); self.save_current(); }
                if ui.button("Save as…").clicked() { ui.close_menu(); self.ask_file(FileAction::Save); }
                ui.separator();
                if ui.button("Controls").clicked() { ui.close_menu(); self.help = true; }
                return;
            }
            for (name, act) in [("New show", Replace::Empty), ("Open show…", Replace::Open), ("Open example", Replace::Demo), ("Open festival 100K (296 fixtures)", Replace::Concert)] {
                if ui.button(name).clicked() { ui.close_menu(); self.replace(act, ctx, false); }
            }
            ui.separator();
            if ui.button("Save show").clicked() { ui.close_menu(); self.save_current(); }
            if ui.button("Save as…").clicked() { ui.close_menu(); self.ask_file(FileAction::Save); }
            ui.separator();
            for (name, a) in [("Export client stage…", FileAction::Client), ("Export patch…", FileAction::Patch), ("Export stage image…", FileAction::View), ("Export show report…", FileAction::Report)] {
                if ui.button(name).clicked() { ui.close_menu(); self.ask_file(a); }
            }
            ui.separator();
            if ui.button("Undo").clicked() { ui.close_menu(); self.undo(false); }
            if ui.button("Redo").clicked() { ui.close_menu(); self.undo(true); }
            if self.source_path.is_some() && ui.button("Import report").clicked() { ui.close_menu(); self.import_report = true; }
            if ui.button("Controls").clicked() { ui.close_menu(); self.help = true; }
        });
    }

    fn blackout_button(&mut self, ui: &mut Ui) {
        if ui.add(
            Button::new(RichText::new("Blackout").strong().color(if self.black { Color32::WHITE } else { MUTED }))
                .fill(if self.black { ALERT_FILL } else { LIFT })
                .stroke(Stroke::new(1_f32, if self.black { ALERT } else { EDGE }))
                .corner_radius(CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8))
                .min_size(vec2(76., 28.)),
        ).on_hover_text("Toggle blackout · Space").clicked() {
            self.black = !self.black;
            self.force_redraw = true;
        }
    }

    /// In full view the top bar is gone, so Blackout floats over the stage's top-right corner.
    /// The stage toolbar keeps that corner free (see `stage_panel`).
    fn floating_blackout(&mut self, ctx: &Context) {
        Area::new(Id::new("full_view_blackout"))
            .anchor(Align2::RIGHT_TOP, vec2(-10., 8.))
            .order(Order::Foreground)
            .show(ctx, |ui| self.blackout_button(ui));
    }

    fn status_bar(&mut self, ctx: &Context) {
        let width = ctx.screen_rect().width();
        // Show has no command line, so a `/` pressed there must not stay latched until later.
        let commands = self.screen != Screen::Perform;
        if !commands { self.cmd_focus = false; }
        TopBottomPanel::bottom("status").exact_height(27.).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(14, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                // The right-hand group is laid out first; the left group gets what is left and
                // truncates its one line of text, so nothing overprints at small widths.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(tc(self.playhead, self.show.fps)).monospace().size(12.).color(if self.tc_run { INFO } else { MUTED }));
                    small(ui, format!("{} fps", self.preview_fps()));
                    let gpu_on = self.use_gpu && self.gpu.is_some();
                    badge(ui, if gpu_on { INFO } else { MUTED }, if gpu_on { "GPU" } else { "CPU" });
                    if self.drs_level > 0 && !gpu_on {
                        ui.label(RichText::new("DRS").monospace().size(10.5).color(WARN));
                    }
                    if self.output.enabled() {
                        ui.separator();
                        badge(ui, OK, &format!("{} · 40 Hz", self.output.protocol.name()));
                    }
                    if width > 1060. {
                        ui.separator();
                        small(ui, concat!("Lumora by ", env!("CARGO_PKG_AUTHORS")));
                    }
                    ui.separator();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.status_left(ui, ctx, commands, width));
                });
            });
        });
    }

    /// Command line (not on Show), then one truncated line: a message, or cue · fixtures · stage.
    fn status_left(&mut self, ui: &mut Ui, ctx: &Context, commands: bool, width: f32) {
        if commands {
            ui.label(RichText::new(">").monospace().size(12.).color(ACCENT_HI).strong());
            let (cmd_w, hint) = if width > 1080. { (210., "fix 1..4 at 80  [/]") } else if width >= 800. { (150., "fix 1..4 at 80  [/]") } else { (96., "fix 1 at 80 [/]") };
            let cmd_res = ui.add(TextEdit::singleline(&mut self.cmd_input).desired_width(cmd_w).font(FontId::monospace(11.)).hint_text(hint));
            if self.cmd_focus { cmd_res.request_focus(); self.cmd_focus = false; }
            if cmd_res.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                let raw = self.cmd_input.clone();
                match self.run_command_line(&raw) {
                    Ok(msg) => { self.cmd_input.clear(); self.notify(msg, false); }
                    Err(err) => self.notify(err, true),
                }
            }
            ui.separator();
        }
        let mut job = text::LayoutJob::default();
        let add = |job: &mut text::LayoutJob, s: &str, size: f32, col: Color32| {
            if !job.text.is_empty() { job.append("  ·  ", 0., TextFormat::simple(FontId::proportional(size), MUTED)); }
            job.append(s, 0., TextFormat::simple(FontId::proportional(size), col));
        };
        if !self.msg.is_empty() && (self.msg_error || self.time - self.status_time < 7.) {
            add(&mut job, &self.msg, 13., if self.msg_error { ALERT } else { INFO });
        } else {
            // The cue comes first: when space runs out, the fixture and stage summary is cut instead.
            if let Some(c) = self.cue.and_then(|i| self.show.cues.get(i).map(|c| (i, c))) {
                add(&mut job, &format!("Cue {:02} · {}", c.0 + 1, c.1.name), 11.5, ACCENT_HI);
            }
            let n = self.show.fixtures.len();
            let u = self.show.fixtures.iter().map(|f| f.universe).collect::<BTreeSet<_>>().len();
            add(&mut job, &format!("{n} fixtures · {u} universes"), 12., MUTED);
            if width > 920. { add(&mut job, &format!("{} × {} m stage", self.show.stage.width, self.show.stage.depth), 12., MUTED); }
        }
        ui.add(Label::new(job).truncate().selectable(false));
    }

    /// The working panels of the current screen (interim layout until the mode panels are rebuilt).
    fn panels(&mut self, ctx: &Context) {
        let width = ctx.screen_rect().width();
        if self.master_column(width) {
            SidePanel::right("live_master").exact_width((width * 0.115).clamp(138., 162.)).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(9, 10))).show(ctx, |ui| {
                self.master_panel(ui);
            });
        } else {
            self.freeze_pad = false;
            self.strobe_pad = false;
        }
        let programming = self.screen.mode() == Mode::Program;
        let inspector = (self.screen == Screen::Stage || programming) && !self.big && self.sidebar && width > 760.;
        if inspector {
            SidePanel::right("inspector")
                .resizable(true)
                .default_width(if programming { (width * 0.23).clamp(260., 420.) } else { 290. })
                .width_range(236.0..=460.)
                .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 10)))
                .show(ctx, |ui| {
                    if programming {
                        ui.horizontal(|ui| {
                            heading(ui, "Programmer");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                ui.add_sized(vec2(44., 22.), DragValue::new(&mut self.prog_fade).range(0.0..=10.0).speed(0.1).suffix("s"))
                                    .on_hover_text("Programmer live crossfade time");
                                let mut b = self.blind;
                                if crate::ui_kit::chip(ui, "Blind", b, Some(INFO))
                                    .on_hover_text("Edit in 3D preview without changing live DMX (⌘B)")
                                    .clicked()
                                {
                                    b = !b;
                                    self.set_blind(b);
                                }
                                if self.blind && ui.small_button("Apply").on_hover_text("Push blind programmer to live DMX").clicked() {
                                    self.apply_blind();
                                }
                            });
                        });
                        ui.add_space(4.);
                        self.fixture_select(ui);
                        ui.separator();
                        ScrollArea::vertical().id_salt("live_inspect").show(ui, |ui| self.fixture_inspector(ui));
                    } else {
                        self.inspector_panel(ui);
                    }
                });
        }
        if !self.big && self.screen == Screen::Perform {
            let height = ctx.available_rect().height();
            TopBottomPanel::bottom("scenes_dock")
                .resizable(true)
                .default_height((height * 0.36).clamp(185., 275.))
                .height_range(155.0..=(height * 0.56).max(155.))
                .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 8)))
                .show(ctx, |ui| self.scene_dock(ui));
        }
        if !self.big && self.screen == Screen::Looks {
            // Interim workbench until the Program layout lands: the scene bank, plus the
            // programmer when the side panel is hidden.
            let height = ctx.available_rect().height();
            TopBottomPanel::bottom("looks_workbench")
                .resizable(true)
                .default_height((height * 0.40).clamp(215., 340.))
                .height_range(155.0..=(height * 0.7).max(155.))
                .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 8)))
                .show(ctx, |ui| if inspector { ScrollArea::vertical().id_salt("looks_bank").show(ui, |ui| self.looks_panel(ui)); } else { self.live_panel(ui) });
        }
        CentralPanel::default().frame(panel(BG, if matches!(self.screen, Screen::Stage | Screen::Looks | Screen::Perform) { 8 } else { 16 })).show(ctx, |ui| {
            match self.screen {
                Screen::Stage | Screen::Looks | Screen::Perform => self.stage_panel(ui),
                Screen::Patch => self.patch_panel(ui),
                Screen::Cues => self.cues_panel(ui),
                Screen::Pixels => self.pixels_panel(ui),
                Screen::Midi => self.midi_panel(ui),
                Screen::Output => self.outputs_panel(ui),
                Screen::Remote => self.remote_panel(ui),
            }
        });
    }
}
