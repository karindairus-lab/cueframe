//! The app shell: the vertical mode rail, the top bar, the status bar and the panels of the
//! current screen. Full view hides the rail and the top bar but keeps a floating Blackout.
use crate::{desk::*, mode::{Mode, Screen}, model::tc, style::*};
use eframe::egui::*;
use std::collections::BTreeSet;

/// Rail width with labels, and with icons only below `COMPACT_BELOW` px of window width.
const RAIL: f32 = 88.;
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
        let width = if compact { RAIL_COMPACT } else if self.lang == crate::i18n::Lang::En { RAIL } else { 110. };
        SidePanel::left("rail")
            .exact_width(width)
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
                let (item, sub) = if compact { (40., 30.) } else { (54., 32.) };
                let n = Mode::Setup.screens().len() as f32;
                let need = item + if open { n * (sub + 2.) } else { 0. };
                let gap = ui.available_height() - need;
                if gap > 0. { ui.add_space(gap); }
                self.rail_mode(ui, Mode::Setup, compact);
            });
    }

    fn rail_mode(&mut self, ui: &mut Ui, mode: Mode, compact: bool) {
        let open = self.screen.mode() == mode;
        let shortcut = match mode {
            Mode::Build => "⌘1",
            Mode::Program => "⌘2",
            Mode::Show => "⌘3",
            Mode::Setup => "⌘,",
        };
        let label = crate::i18n::tr(self.lang, mode.label());
        if rail_item(ui, label, mode.label(), open, compact, false).on_hover_text(shortcut).clicked() { self.go_mode(mode); }
        if open && mode.screens().len() > 1 {
            for &s in mode.screens() {
                if rail_item(ui, crate::i18n::tr(self.lang, s.label()), s.label(), self.screen == s, compact, true).clicked() { self.go_to(s); }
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
                if width >= 980.0 {
                    ui.add_space(4.);
                    {
                        let label = crate::i18n::tr(self.lang, "Actions…  ⌘K");
                        let font = FontId::proportional(12.);
                        let wide = width >= 1180.;
                        let (rect, res) = ui.allocate_exact_size(vec2(if wide { 184. } else { 124. }, 28.), Sense::click());
                        res.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                        let hot = res.hovered() || res.has_focus();
                        let p = ui.painter();
                        let ink = if hot { INK } else { MUTED };
                        p.rect_filled(rect, RADIUS, if hot { LIFT } else { SUNK });
                        p.rect_stroke(rect, RADIUS, Stroke::new(1_f32, if hot { ACCENT_EDGE } else { EDGE }), StrokeKind::Inside);
                        let lens = rect.left_center() + vec2(14., -1.);
                        let stroke = Stroke::new(1.4_f32, ink);
                        p.circle_stroke(lens, 4.5, stroke);
                        p.line_segment([lens + vec2(3., 3.), lens + vec2(7., 7.)], stroke);
                        p.text(rect.left_center() + vec2(28., 0.), Align2::LEFT_CENTER, label.trim_end_matches("  ⌘K"), font, ink);
                        let key = Rect::from_center_size(rect.right_center() - vec2(21., 0.), vec2(31., 18.));
                        p.rect_filled(key, 4., LIFT);
                        p.text(key.center(), Align2::CENTER_CENTER, "⌘K", FontId::proportional(11.), ink);
                        if res.on_hover_text("Quick Command Palette (⌘K)").clicked() {
                            self.palette_open = true;
                            self.palette_focus = true;
                            self.palette_query.clear();
                            self.palette_sel = 0;
                        }
                    }
                    {
                        let (rect, res) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
                        res.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.help, "?"));
                        let hot = res.hovered() || res.has_focus();
                        let p = ui.painter();
                        let cr = CornerRadius::same(5);
                        let fill = if self.help { ACCENT_TINT } else if hot { HOVER } else { LIFT };
                        let stroke = if self.help { ACCENT_EDGE } else if hot { EDGE_HI } else { EDGE };
                        p.rect_filled(rect, cr, fill);
                        p.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1_f32, stroke), StrokeKind::Inside);
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "?",
                            FontId::proportional(12.5),
                            if self.help { ACCENT_HI } else if hot { INK } else { MUTED },
                        );
                        if res.on_hover_text("Keyboard shortcuts & controls (?)").clicked() {
                            self.help = !self.help;
                        }
                    }
                    if width >= 1060.0 {
                        let label = if width >= 1180. { crate::i18n::tr(self.lang, "★ Favorites") } else { "★ Fav" };
                        let (rect, res) = ui.allocate_exact_size(vec2(if width >= 1180. { 94. } else { 56. }, 28.), Sense::click());
                        res.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.favorites_open, label));
                        let hot = res.hovered() || res.has_focus();
                        let p = ui.painter();
                        let cr = CornerRadius::same(5);
                        let fill = if self.favorites_open { ACCENT_TINT } else if hot { HOVER } else { LIFT };
                        let stroke = if self.favorites_open { ACCENT_EDGE } else if hot { EDGE_HI } else { EDGE };
                        p.rect_filled(rect, cr, fill);
                        p.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1_f32, stroke), StrokeKind::Inside);
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(12.),
                            if self.favorites_open { ACCENT_HI } else if hot { INK } else { MUTED },
                        );
                        if res.on_hover_text("Open full-screen ★ Favorites performance deck").clicked() {
                            self.favorites_open = !self.favorites_open;
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.blackout_button(ui);
                    let dmx_on = self.output.enabled();
                    if crate::ui_kit::status_button(
                        ui,
                        crate::i18n::tr(self.lang, if dmx_on { "DMX LIVE" } else { "DMX OFF" }),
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
                    if self.al_ritmo.enabled && width >= 1020.0 {
                        if crate::ui_kit::status_button(
                            ui,
                            "AL RITMO",
                            ACCENT_HI,
                            true,
                            ACCENT_TINT,
                            ACCENT,
                            ACCENT_HI,
                        )
                        .on_hover_text("Al Ritmo sound-to-light active · Click to open AI / Audio")
                        .clicked()
                        {
                            self.go_to(Screen::Perform);
                            self.show_dock_tab = 3;
                        }
                    }
                    if self.has_smoke_fixture() {
                        let active = self.smoke_active();
                        let font = FontId::proportional(11.5);
                        let label = crate::i18n::tr(self.lang, "Smoke");
                        let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), INK).size().x);
                        let dot_w = if self.smoke_timer_on { 10.0 } else { 0.0 };
                        let (rect, res) = ui.allocate_exact_size(vec2(tw + dot_w + 18.0, 28.0), Sense::click_and_drag());
                        res.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, active, label));
                        let hot = res.hovered() || res.has_focus();
                        let cr = CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8);
                        let p = ui.painter();
                        let fill = if active { ACCENT_TINT } else if hot { HOVER } else { LIFT };
                        let stroke = if active { ACCENT } else if hot { EDGE_HI } else { EDGE };
                        let text_col = if active { ACCENT_HI } else if hot { INK } else { MUTED };
                        p.rect_filled(rect, cr, fill);
                        p.rect_stroke(rect, cr, Stroke::new(1_f32, stroke), StrokeKind::Inside);
                        if self.smoke_timer_on {
                            p.circle_filled(pos2(rect.left() + 10.0, rect.center().y), 2.5, if active { ACCENT_HI } else { INFO });
                        }
                        p.text(
                            pos2(rect.left() + 9.0 + dot_w, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            font,
                            text_col,
                        );
                        self.smoke_manual = res.is_pointer_button_down_on() && !self.black;
                        if self.smoke_manual {
                            ctx.request_repaint();
                        }
                        let res = res.on_hover_text("Hold for manual smoke · Right-click for auto timer");
                        res.context_menu(|ui| {
                            ui.set_min_width(170.0);
                            ui.checkbox(&mut self.smoke_timer_on, "Auto timer");
                            ui.horizontal(|ui| {
                                ui.label("Burst (s)");
                                ui.add(DragValue::new(&mut self.smoke_burst_s).range(1.0..=30.0).speed(0.1));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Interval (s)");
                                ui.add(DragValue::new(&mut self.smoke_interval_s).range(10.0..=600.0).speed(1.0));
                            });
                        });
                    } else {
                        self.smoke_manual = false;
                    }
                    if master {
                        ui.separator();
                        ui.monospace(format!("{:3}%", (self.show.master * 100.).round() as i32));
                        let slider_w = if width < 900. { 68. } else { 104. };
                        crate::ui_kit::inline_slider(ui, &mut self.show.master, 0.0..=1.0, slider_w).on_hover_text("Grand master");
                        if width >= 900. {
                            small(ui, crate::i18n::tr(self.lang, "Master"));
                            if self.show.groups.iter().any(|g| !g.fixtures.is_empty() && g.level < 0.01) {
                                if ui.add(
                                    Button::new(RichText::new("Group 0% · Reset").size(11.5).strong().color(WARN))
                                        .fill(WARN_TINT)
                                        .stroke(Stroke::new(1_f32, WARN))
                                        .corner_radius(CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8)),
                                )
                                .on_hover_text("One or more fixture group masters are at 0% — click to reset to 100%")
                                .clicked()
                                {
                                    self.reset_zeroed_groups();
                                }
                            }
                        }
                    }
                });
            });
        });
    }

    fn show_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        let raw_doc = self.show.name.clone();
        let doc: String = if raw_doc.chars().count() > 14 { format!("{}…", raw_doc.chars().take(13).collect::<String>()) } else { raw_doc.clone() };
        let changed = if self.dirty { " *" } else { "" };
        let show_mode = self.screen == Screen::Perform;
        let lang = self.lang;
        ui.menu_button(RichText::new(format!("{doc}{changed}  ▾")).size(13.5).color(INK), |ui| {
            ui.set_min_width(185.);
            if show_mode {
                if ui.button(crate::i18n::tr(lang, "Open show…")).clicked() { ui.close_menu(); self.replace(Replace::Open, ctx, false); }
                ui.separator();
                if ui.button(crate::i18n::tr(lang, "Save show")).clicked() { ui.close_menu(); self.save_current(); }
                if ui.button(crate::i18n::tr(lang, "Save as (.lumora)…")).clicked() { ui.close_menu(); self.ask_file(FileAction::Save); }
                ui.separator();
                if ui.button(crate::i18n::tr(lang, "★ Favorites")).clicked() { ui.close_menu(); self.favorites_open = !self.favorites_open; }
                if ui.button(crate::i18n::tr(lang, "Venue Rigs (Montaje)…")).clicked() { ui.close_menu(); self.venue_rig_open = true; }
                if ui.button(crate::i18n::tr(lang, "Restore Backup…")).clicked() { ui.close_menu(); self.backups_open = true; }
                ui.separator();
                ui.menu_button(format!("{} ({})", crate::i18n::tr(lang, "Language"), lang.code()), |ui| {
                    for l in crate::i18n::Lang::ALL {
                        if ui.selectable_label(self.lang == l, l.label()).clicked() {
                            self.lang = l;
                            ui.close_menu();
                        }
                    }
                });
                if ui.button(crate::i18n::tr(lang, "Controls")).clicked() { ui.close_menu(); self.help = true; }
                return;
            }
            for (name, act) in [(crate::i18n::tr(lang, "New show"), Replace::Empty), (crate::i18n::tr(lang, "Open show…"), Replace::Open), ("Open example", Replace::Demo), ("Open festival 100K (296 fixtures)", Replace::Concert)] {
                if ui.button(name).clicked() { ui.close_menu(); self.replace(act, ctx, false); }
            }
            ui.separator();
            if ui.button(crate::i18n::tr(lang, "Save show")).clicked() { ui.close_menu(); self.save_current(); }
            if ui.button(crate::i18n::tr(lang, "Save as (.lumora)…")).clicked() { ui.close_menu(); self.ask_file(FileAction::Save); }
            if ui.button(crate::i18n::tr(lang, "★ Favorites")).clicked() { ui.close_menu(); self.favorites_open = !self.favorites_open; }
            if ui.button(crate::i18n::tr(lang, "Venue Rigs (Montaje)…")).clicked() { ui.close_menu(); self.venue_rig_open = true; }
            if ui.button(crate::i18n::tr(lang, "Restore Backup…")).clicked() { ui.close_menu(); self.backups_open = true; }
            ui.separator();
            ui.menu_button(crate::i18n::tr(lang, "Export…"), |ui| {
                #[cfg(target_os="macos")]
                if ui.add_enabled(self.movie_job.is_none(),Button::new(if self.movie_job.is_some(){"Rendering ProRes…"}else{"Export video (.mov)…"})).clicked(){
                    ui.close_menu();self.ask_file(FileAction::Movie);
                }
                for (name, a) in [
                    ("Export stage image (.png)…", FileAction::View),
                    (FileAction::ExportExr.title(), FileAction::ExportExr),
                    (FileAction::ExportHdr.title(), FileAction::ExportHdr),
                    ("Export client stage (.html)…", FileAction::Client),
                    (FileAction::PdfPlot.title(), FileAction::PdfPlot),
                    ("Export patch (.csv)…", FileAction::Patch),
                    ("Console Patch Report…", FileAction::PatchReport),
                    ("Export GDTF…", FileAction::ExportGdtf),
                    ("Export MVR…", FileAction::ExportMvr),
                    ("Export show report (.txt)…", FileAction::Report),
                ] {
                    if ui.button(crate::i18n::tr(lang, name)).clicked() { ui.close_menu(); self.ask_file(a); }
                }
            });
            if ui.button(crate::i18n::tr(lang, "Re-import MVR (Diff)…")).clicked() {
                ui.close_menu(); self.ask_file(FileAction::ReimportMvrDiff);
            }
            ui.separator();
            if ui.button(crate::i18n::tr(lang, "Undo")).clicked() { ui.close_menu(); self.undo(false); }
            if ui.button(crate::i18n::tr(lang, "Redo")).clicked() { ui.close_menu(); self.undo(true); }
            if !self.import_notes.is_empty() && ui.button("Import report").clicked() { ui.close_menu(); self.import_report = true; }
            ui.menu_button(format!("{} ({})", crate::i18n::tr(lang, "Language"), lang.code()), |ui| {
                for l in crate::i18n::Lang::ALL {
                    if ui.selectable_label(self.lang == l, l.label()).clicked() {
                        self.lang = l;
                        ui.close_menu();
                    }
                }
            });
            if ui.button(crate::i18n::tr(lang, "Controls")).clicked() { ui.close_menu(); self.help = true; }
        }).response.on_hover_text(raw_doc);
    }

    fn blackout_button(&mut self, ui: &mut Ui) {
        let label = crate::i18n::tr(self.lang, "Blackout");
        let font = FontId::proportional(12.5);
        let tw = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), INK).size().x);
        let (rect, res) = ui.allocate_exact_size(vec2((tw + 20.).max(76.), 28.), Sense::click());
        res.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.black, label));
        let hot = res.hovered() || res.has_focus();
        let p = ui.painter();
        let cr = CornerRadius::same(5);
        if self.black {
            p.rect_filled(rect.expand(2.0), CornerRadius::same(7), ALERT.gamma_multiply_u8(48));
            p.rect_filled(rect, cr, ALERT_FILL);
            p.rect_stroke(rect.shrink(0.5), cr, Stroke::new(1.5_f32, ALERT), StrokeKind::Inside);
        } else {
            p.rect_filled(rect, cr, if hot { Color32::from_rgb(77, 33, 39) } else { Color32::from_rgb(44, 24, 29) });
            p.rect_stroke(
                rect.shrink(0.5),
                cr,
                Stroke::new(1_f32, if hot { ALERT } else { ALERT_FILL }),
                StrokeKind::Inside,
            );
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            if self.black { Color32::WHITE } else if hot { INK } else { ALERT },
        );
        if res.on_hover_text("Toggle blackout · Space").clicked() {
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
                    let time=tc(self.playhead,self.show.fps);
                    let live=if self.tc.preview.is_some(){format!("Live · {time}")}else{time};
                    ui.label(RichText::new(live).monospace().size(12.).color(if self.tc_run { INFO } else { MUTED }));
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
            let (cmd_w, hint) = if width > 1080. { (202., "fix 1..4 at 80  [/]") } else if width >= 800. { (142., "fix 1..4 at 80  [/]") } else { (88., "fix 1 at 80 [/]") };
            let cmd_id = ui.make_persistent_id("status_cmd_edit");
            let focused = ctx.memory(|m| m.has_focus(cmd_id));
            let frame_res = Frame::new()
                .fill(SUNK)
                .stroke(Stroke::new(1_f32, if focused { ACCENT_EDGE } else { EDGE }))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(5, 1))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.label(RichText::new(">").monospace().size(11.5).color(if focused { ACCENT_HI } else { ACCENT }).strong());
                        ui.add(
                            TextEdit::singleline(&mut self.cmd_input)
                                .id(cmd_id)
                                .frame(false)
                                .desired_width(cmd_w)
                                .font(FontId::monospace(11.))
                                .hint_text(hint),
                        )
                    }).inner
                });
            let cmd_res = frame_res.inner;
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
                if self.tc.preview.is_some() { add(&mut job,"Live",11.5,MUTED); }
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
        let watching = self.screen == Screen::Cues && (self.tc.monitor || self.tc.map_zoom>0);
        let inspector = (self.screen == Screen::Stage || programming) && !watching && !self.big && self.sidebar && width > 760.;
        if inspector {
            SidePanel::right("inspector")
                .resizable(true)
                .default_width(if programming { (width * 0.23).clamp(260., 420.) } else { 290. })
                .width_range(236.0..=460.)
                .frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12, 10)))
                .show(ctx, |ui| {
                    if programming {
                        ui.horizontal(|ui| {
                            if ui.available_width() >= if self.blind { 292. } else { 244. } {
                                heading(ui, "Programmer");
                            } else {
                                ui.label(RichText::new(if self.blind { "Edit" } else { "Programmer" }).size(14.).strong());
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                ui.add_sized(vec2(44., 22.), DragValue::new(&mut self.prog_fade).range(0.0..=10.0).speed(0.1).suffix("s"))
                                    .on_hover_text("Programmer live crossfade time");
                                let mut b = self.blind;
                                if crate::ui_kit::chip(ui, "Blind", b, b.then_some(INFO))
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
                        ScrollArea::vertical().id_salt("live_inspect").show(ui, |ui| {
                            self.fixture_select(ui);
                            ui.separator();
                            self.fixture_inspector(ui);
                        });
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
