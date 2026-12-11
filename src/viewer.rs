//! The window that pops up for a dropped file.

use crate::analysis::{self, ranges, trim_float, Analysis, OutputKind, Phase};
use crate::chat_ui::ChatPanel;
use crate::checks::{self, ChangeGroup, Check, Status};
use crate::mapping::Mapping;
use crate::paths::{self, Settings};
use crate::report::{self, fmt_minutes};
use crate::{geomap, job, source, timeline, winutil};
use anyhow::Result;
use eframe::egui::{self, Color32, RichText};
use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

pub use crate::theme::{AMBER, GREEN, RED};
use crate::theme::{self, MUTED};

pub struct TopGroup {
    pub phase: Phase,
    pub out: usize,
    pub feature: String,
    pub total: usize,
    pub subs: Vec<ChangeGroup>,
}

pub struct PlateView {
    pub a: Analysis,
    pub checks: Vec<Check>,
    pub groups: Vec<TopGroup>,
    pub timeline: timeline::Timeline,
    pub map: geomap::GeoMap,
}

impl PlateView {
    fn new(a: Analysis) -> Self {
        let checks = checks::checks(&a);
        let mut groups: Vec<TopGroup> = Vec::new();
        for g in checks::other_changes(&a) {
            match groups.iter_mut().find(|t| t.phase == g.phase && t.out == g.out && t.feature == g.feature) {
                Some(t) => {
                    t.total += g.events.len();
                    t.subs.push(g);
                }
                None => groups.push(TopGroup { phase: g.phase, out: g.out, feature: g.feature.clone(), total: g.events.len(), subs: vec![g] }),
            }
        }
        let timeline = timeline::Timeline::new(&a);
        let map = geomap::GeoMap::new(&a);
        PlateView { a, checks, groups, timeline, map }
    }
}

struct Loaded {
    plates: Vec<Analysis>,
    mapping_error: Option<String>,
    seconds: f64,
}

enum State {
    Loading(Receiver<Result<Loaded, String>>),
    Ready,
    Failed(String),
}

pub struct App {
    dir: Option<PathBuf>,
    _lock: Option<std::fs::File>,
    meta: job::PrintMeta,
    state: State,
    plates: Vec<PlateView>,
    current: usize,
    mapping_error: Option<String>,
    load_seconds: f64,
    chat: ChatPanel,
    chat_open: bool,
    focused: bool,
    /// A scripted fly-through, and when it started (once the analysis is ready).
    demo: Option<(crate::demo::Script, Option<std::time::Instant>)>,
    /// Where each card starts on the page, measured on the previous frame.
    offsets: [f32; 4],
    /// When set, every frame of the fly-through is written to a video file.
    recorder: Option<crate::demo::Recorder>,
    demo_frame: u32,
    shot_wait: u32,
}

fn load(dir: PathBuf, name: String) -> Result<Loaded, String> {
    let t = std::time::Instant::now();
    let src = job::source_file(&dir).ok_or_else(|| "The dropped file is no longer in the working folder.".to_string())?;
    let plates = source::extract_plates(&src, &dir, &name).map_err(|e| format!("{e:#}"))?;
    let (map, mapping_error) = Mapping::load_or_create(&paths::mapping_file());
    let mut out = Vec::new();
    for p in plates {
        let f = std::fs::File::open(&p.gcode).map_err(|e| format!("cannot open extracted G-code: {e}"))?;
        let a = analysis::analyze(BufReader::with_capacity(1 << 20, f), &map, p.meta.clone()).map_err(|e| format!("{e:#}"))?;
        if let Err(e) = report::write_plate(&dir, &a) {
            paths::log(&format!("could not write analysis files: {e:#}"));
        }
        out.push(a);
    }
    // The original 3MF is not needed once the plates are extracted.
    if source_is_extracted(&src, &dir) {
        let _ = std::fs::remove_dir_all(dir.join("source"));
    }
    Ok(Loaded { plates: out, mapping_error, seconds: t.elapsed().as_secs_f64() })
}

fn source_is_extracted(_src: &std::path::Path, dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| e.path().extension().map(|x| x == "gcode").unwrap_or(false))).unwrap_or(false)
}

fn style(ctx: &egui::Context) {
    theme::apply(ctx);
}

fn native_options(title: &str, size: [f32; 2], maximized: bool) -> eframe::NativeOptions {
    let icon = egui::IconData { rgba: winutil::icon_rgba(64), width: 64, height: 64 };
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([700.0, 500.0]).with_icon(icon).with_active(true).with_maximized(maximized),
        ..Default::default()
    }
}

/// Opens the window for one working folder and blocks until it is closed.
pub fn run_view(dir: PathBuf, demo: Option<crate::demo::Script>, record: Option<PathBuf>) -> Result<()> {
    let recording = record.is_some();
    let settings = Settings::load();
    let lock = job::hold_lock(&dir);
    let meta = job::load_meta(&dir);
    let (tx, rx) = channel();
    let title = format!("PrintCheck - {}", meta.name);
    let chat = ChatPanel::new(settings, Some(dir.clone()), meta.name.clone(), meta.created.clone());
    let app = App {
        dir: Some(dir.clone()),
        _lock: lock,
        meta: meta.clone(),
        state: State::Loading(rx),
        plates: Vec::new(),
        current: 0,
        mapping_error: None,
        load_seconds: 0.0,
        chat,
        chat_open: false,
        focused: false,
        demo: demo.map(|s| (s, None)),
        offsets: [0.0; 4],
        recorder: record.map(crate::demo::Recorder::new),
        demo_frame: 0,
        shot_wait: 0,
    };
    let name = meta.source_file.clone();
    let res = eframe::run_native(
        &title,
        native_options(&title, [1400.0, 860.0], !recording),
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let r = load(dir, name);
                let _ = tx.send(r);
                ctx.request_repaint();
            });
            Ok(Box::new(app))
        }),
    );
    res.map_err(|e| anyhow::anyhow!("window error: {e}"))
}

/// A window with only the chat history, for continuing old chats.
pub fn run_history() -> Result<()> {
    let settings = Settings::load();
    let mut chat = ChatPanel::new(settings, None, String::new(), String::new());
    chat.open_history();
    let app = App {
        dir: None,
        _lock: None,
        meta: Default::default(),
        state: State::Ready,
        plates: Vec::new(),
        current: 0,
        mapping_error: None,
        load_seconds: 0.0,
        chat,
        chat_open: true,
        focused: false,
        demo: None,
        offsets: [0.0; 4],
        recorder: None,
        demo_frame: 0,
        shot_wait: 0,
    };
    let title = "PrintCheck - chat history";
    eframe::run_native(
        title,
        native_options(title, [760.0, 820.0], false),
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("window error: {e}"))
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.focused {
            self.focused = true;
            if self.recorder.is_some() {
                // Recording: a fixed 1920 x 1080 picture, without taking the screen or the focus.
                let ppp = ctx.pixels_per_point();
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0 / ppp, 1080.0 / ppp)));
                // Tucked into the bottom right corner with only a sliver showing, so it is out of the way
                // and the mouse does not hover it. It stays on the same monitor so its scale does not change.
                if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(m.x - 40.0, m.y - 80.0)));
                }
            } else {
                if self.dir.is_some() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        // Frames of the window's own picture arrive here while recording.
        if let Some(rec) = self.recorder.as_mut() {
            let shots: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
                i.raw
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                    .collect()
            });
            for img in shots {
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
                rec.push(img.size, &bytes);
                self.shot_wait = 0;
            }
        }
        if let State::Loading(rx) = &self.state {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(l) => {
                        self.mapping_error = l.mapping_error;
                        self.load_seconds = l.seconds;
                        self.meta.plates = l.plates.iter().map(|a| a.meta.plate).collect();
                        self.plates = l.plates.into_iter().map(PlateView::new).collect();
                        if let Some(d) = &self.dir {
                            job::save_meta(d, &self.meta);
                        }
                        self.state = State::Ready;
                    }
                    Err(e) => {
                        paths::log(&format!("analysis failed: {e}"));
                        self.state = State::Failed(e);
                    }
                }
            }
        }

        if self.dir.is_none() {
            egui::CentralPanel::default().show(ctx, |ui| self.chat.ui(ui));
            return;
        }

        egui::TopBottomPanel::top("top").frame(egui::Frame::none().fill(theme::CARD).inner_margin(egui::Margin::symmetric(20.0, 12.0))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.meta.name).size(22.0).strong());
                if self.plates.len() > 1 {
                    ui.add_space(10.0);
                    for i in 0..self.plates.len() {
                        let label = format!("Plate {}", self.plates[i].a.meta.plate);
                        if theme::segment(ui, self.current == i, &label) {
                            self.current = i;
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.chat_open { "Hide chat" } else { "Ask Claude" };
                    if ui.add(egui::Button::new(RichText::new(label).strong().color(Color32::BLACK)).fill(theme::ACCENT).rounding(8.0)).clicked() {
                        self.chat_open = !self.chat_open;
                    }
                    ui.label(RichText::new("Closing this window deletes the G-code").color(MUTED).small());
                });
            });
            if let Some(p) = self.plates.get(self.current) {
                let a = &p.a;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}  |  {}  |  {} layers  |  {}  |  plate {}",
                            a.printer,
                            a.cfg("printer_settings_id"),
                            a.layer_count(),
                            a.total_min.map(fmt_minutes).unwrap_or_else(|| "time unknown".into()),
                            a.meta.plate,
                        ))
                        .color(MUTED),
                    )
                    .on_hover_text(format!("Analysed {} G-code lines in {:.1} s", a.line_count, self.load_seconds));
                    ui.add_space(8.0);
                    for f in &a.filaments {
                        theme::chip(ui, timeline::filament_colour(f.index), &format!("{}  {}", a.filament_name(f.index), f.preset));
                    }
                });
                // The verdict of every check at a glance; the details are further down.
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    for c in &p.checks {
                        theme::pill(ui, &format!("{}: {}", c.title, c.status.label().to_lowercase()), status_colour(c.status));
                    }
                });
            }
        });

        if self.chat_open {
            egui::SidePanel::right("chat").resizable(true).default_width(440.0).min_width(320.0).frame(egui::Frame::none().fill(theme::CARD).inner_margin(14.0)).show(ctx, |ui| {
                self.chat.ui(ui);
            });
        }

        egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::PAGE).inner_margin(egui::Margin { left: 16.0, right: 6.0, top: 12.0, bottom: 0.0 })).show(ctx, |ui| match &self.state {
            State::Loading(_) => {
                ui.centered_and_justified(|ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.heading("Analysing the sliced file...");
                    });
                });
            }
            State::Failed(e) => {
                ui.add_space(30.0);
                ui.colored_label(RED, RichText::new("This file could not be analysed").heading());
                ui.label(e);
                ui.label("Closing this window still removes the file, so the watch folder is ready for the next one.");
            }
            State::Ready => {
                let current = self.current.min(self.plates.len().saturating_sub(1));
                let plate_no = self.plates.get(current).map(|p| p.a.meta.plate).unwrap_or(1);
                let ticks = &mut self.meta.ticks;
                let mapping_error = self.mapping_error.clone();
                let offsets = &mut self.offsets;
                // The scripted fly-through, if one was asked for.
                let mut scroll_to: Option<f32> = None;
                if let (Some((script, started)), Some(p)) = (self.demo.as_mut(), self.plates.get_mut(current)) {
                    // While recording, time advances exactly one frame per picture, so the motion is even.
                    let t = if let Some(rec) = self.recorder.as_ref() {
                        started.get_or_insert_with(std::time::Instant::now);
                        self.demo_frame += 1;
                        // The clock is the number of pictures saved so far. A frame the system did not
                        // paint is simply asked for again, so none is skipped and the motion stays even.
                        rec.frames as f32 / crate::demo::FPS
                    } else {
                        started.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32()
                    };
                    // Ask for one picture at a time: `shot_wait` counts the updates since the last request,
                    // and is reset when the picture arrives. A request that got lost is repeated.
                    if self.recorder.is_some() && self.demo_frame > 8 && (self.shot_wait == 0 || self.shot_wait > 30) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                        self.shot_wait = 1;
                    } else if self.shot_wait > 0 {
                        self.shot_wait += 1;
                    }
                    let pose = crate::demo::pose(*script, t);
                    p.map.apply_pose(&pose, &p.a.geometry);
                    p.timeline.set_time_axis(pose.time_axis);
                    for (i, c) in p.checks.iter().enumerate() {
                        ticks.insert(format!("{plate_no}:{}", c.key), i < pose.ticks);
                    }
                    let s = pose.section.clamp(0.0, 3.0);
                    let (lo, hi) = (s.floor() as usize, (s.ceil() as usize).min(3));
                    // Section 0 is the very top of the page, so a warning banner above the first card is in view.
                    let at = |i: usize| if i == 0 { 0.0 } else { offsets[i] };
                    let y = at(lo) + (at(hi) - at(lo)) * (s - lo as f32);
                    scroll_to = Some((y - 4.0).max(0.0));
                    if pose.done {
                        self.demo = None;
                        if let Some(rec) = self.recorder.as_mut() {
                            rec.finish();
                            crate::paths::log(&format!("demo recording finished, {} frames", rec.frames));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    ctx.request_repaint();
                }
                if let Some(p) = self.plates.get_mut(current) {
                    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                    if let Some(y) = scroll_to {
                        area = area.vertical_scroll_offset(y);
                    }
                    area.show(ui, |ui| {
                        // Page Up / Page Down / Home scroll the page.
                        let page = ui.clip_rect().height() * 0.85;
                        let (down, up) = ui.input(|i| (i.key_pressed(egui::Key::PageDown), i.key_pressed(egui::Key::PageUp)));
                        if down {
                            ui.scroll_with_delta(egui::vec2(0.0, -page));
                        }
                        if up {
                            ui.scroll_with_delta(egui::vec2(0.0, page));
                        }
                        if let Some(e) = &mapping_error {
                            ui.colored_label(AMBER, format!("mapping.toml could not be read, the built-in mapping is used instead: {e}"));
                        }
                        let page_h = ui.clip_rect().height();
                        ui.set_width(ui.available_width() - 12.0);
                        plate_ui(ui, p, ticks, plate_no, page_h, offsets);
                    });
                }
            }
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(dir) = &self.dir {
            job::save_meta(dir, &self.meta);
            self._lock = None;
            job::remove_raw(dir);
            paths::log(&format!("window closed, raw G-code removed from {}", dir.display()));
        }
    }
}

fn status_colour(s: Status) -> Color32 {
    match s {
        Status::Fine => GREEN,
        Status::Look => AMBER,
        Status::Missing => RED,
    }
}

fn plate_ui(ui: &mut egui::Ui, p: &mut PlateView, ticks: &mut BTreeMap<String, bool>, plate_no: u32, page_h: f32, offsets: &mut [f32; 4]) {
    let origin = ui.min_rect().top();
    // The mistake that must be impossible to miss stays above everything else.
    for c in p.checks.iter().filter(|c| c.status == Status::Missing) {
        egui::Frame::none().fill(Color32::from_rgb(128, 22, 22)).stroke(egui::Stroke::new(2.0_f32, RED)).inner_margin(16.0).rounding(12.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("{}: {}", c.title.to_uppercase(), c.headline)).size(26.0).strong().color(Color32::WHITE));
            if let Some(e) = c.evidence.first() {
                ui.label(RichText::new(e).color(Color32::WHITE));
            }
        });
        ui.add_space(10.0);
    }

    // 1. The model.
    offsets[0] = ui.cursor().top() - origin;
    theme::card(ui, "Model", "supports, brim, interface and anything printed over thin air", |ui| {
        let h = (page_h - 190.0).clamp(380.0, 900.0);
        p.map.ui(ui, &p.a, h);
    });

    // 2. Cooling.
    offsets[1] = ui.cursor().top() - origin;
    theme::card(ui, "Cooling and temperature", "every fan, the air duct and both nozzles", |ui| {
        p.timeline.ui(ui, &p.a);
    });

    // 3. Filament changes.
    offsets[2] = ui.cursor().top() - origin;
    theme::card(ui, &format!("Filament changes  ({})", p.a.changes.len()), "state while the old filament was last printing, and when the new one starts", |ui| {
        changes_table(ui, &p.a);
    });

    // 4. Checklist.
    offsets[3] = ui.cursor().top() - origin;
    let done = p.checks.iter().filter(|c| *ticks.get(&format!("{plate_no}:{}", c.key)).unwrap_or(&false)).count();
    theme::card(ui, "Checklist", &format!("{done} of {} ticked. You can close the window at any time.", p.checks.len()), |ui| {
        for c in &p.checks {
            let col = status_colour(c.status);
            let key = format!("{plate_no}:{}", c.key);
            let resp = egui::Frame::none().fill(Color32::from_rgb(27, 31, 40)).rounding(10.0).inner_margin(egui::Margin { left: 18.0, right: 12.0, top: 10.0, bottom: 10.0 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let t = ticks.entry(key.clone()).or_insert(false);
                    ui.checkbox(t, "");
                    ui.label(RichText::new(c.title).size(16.5).strong());
                    theme::pill(ui, c.status.label(), col);
                    ui.label(RichText::new(&c.headline).color(if c.status == Status::Fine { theme::TEXT } else { col }));
                });
                ui.add_space(2.0);
                for e in &c.evidence {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(28.0);
                        ui.add(egui::Label::new(RichText::new(e).small().color(MUTED)).wrap().selectable(true));
                    });
                }
            });
            // Coloured bar down the left edge.
            let r = resp.response.rect;
            ui.painter().rect_filled(egui::Rect::from_min_max(r.left_top(), egui::pos2(r.left() + 4.0, r.bottom())), egui::Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 }, col);
            ui.add_space(4.0);
        }
        let unmapped: Vec<&str> = p.a.features.iter().filter(|f| !f.mapped).map(|f| f.name.as_str()).collect();
        if !unmapped.is_empty() {
            ui.colored_label(AMBER, format!("Extrusion types not in mapping.toml (counted as model): {}", unmapped.join(", ")));
        }
    });

    // 5. Everything else.
    theme::card(ui, "Cooling changes without a filament change", "what the G-code did on its own, grouped by output and by what was being printed", |ui| {
        other_changes_ui(ui, p);
    });

    theme::card(ui, &format!("Unrecognised commands  ({})", p.a.unknown.len()), "not in mapping.toml, inside a filament change or next to a fan, duct or temperature change", |ui| {
        if p.a.unknown.is_empty() {
            ui.label("None.");
        } else {
            egui::Grid::new("unknown").striped(true).num_columns(5).spacing([18.0, 5.0]).show(ui, |ui| {
                for h in ["Command", "Times", "First line", "Where", "Example"] {
                    ui.label(RichText::new(h).strong().small().color(MUTED));
                }
                ui.end_row();
                for u in &p.a.unknown {
                    ui.label(RichText::new(&u.cmd).monospace().color(AMBER));
                    ui.label(u.count.to_string());
                    ui.label(u.first_line.to_string());
                    ui.label(RichText::new(u.contexts.join("; ")).small());
                    ui.label(RichText::new(&u.example).monospace().small().color(MUTED));
                    ui.end_row();
                }
            });
            ui.label(RichText::new("Add a line for each to the [commands] table of mapping.toml once you know what it does.").color(MUTED).small());
        }
    });
    ui.add_space(20.0);
}

fn changes_table(ui: &mut egui::Ui, a: &Analysis) {
    if a.changes.is_empty() {
        ui.label("No filament changes in this print.");
        return;
    }
    for ((from, to), n) in a.pair_counts() {
        ui.label(format!("{} -> {}: {} time(s)", a.filament_name(from), a.filament_name(to), n));
    }
    ui.label(RichText::new("Highlighted rows switch between support material and model material. A cell shows before -> after when the value changed.").color(MUTED).small());
    let hl = theme::HIGHLIGHT;
    egui::ScrollArea::horizontal().id_salt("changes_scroll").show(ui, |ui| {
        egui::Grid::new("changes").striped(true).spacing([16.0, 5.0]).show(ui, |ui| {
            let mut heads = vec!["#".to_string(), "Layer".into(), "Time".into(), "From".into(), "To".into(), "Was printing".into(), "Then printing".into()];
            heads.extend(a.outputs.iter().map(|o| o.label.clone()));
            for h in heads {
                ui.label(RichText::new(h).strong().small().color(MUTED));
            }
            ui.end_row();
            for (i, c) in a.changes.iter().enumerate() {
                let cross = c.crosses_support();
                let txt = |s: String| if cross { RichText::new(s).color(hl).strong() } else { RichText::new(s) };
                ui.label(txt(format!("{}{}", i + 1, if cross { " *" } else { "" })));
                ui.label(txt(c.layer.to_string())).on_hover_text(format!("G-code line {}", c.line));
                ui.label(txt(fmt_minutes(c.t)));
                ui.label(txt(a.filament_name(c.from)));
                ui.label(txt(a.filament_name(c.to)));
                ui.label(txt(c.from_feature.clone()));
                ui.label(txt(c.to_feature.clone()));
                for (j, o) in a.outputs.iter().enumerate() {
                    let (b, af) = (c.before[j], c.after[j]);
                    let same = b == af || (b.is_nan() && af.is_nan());
                    if same {
                        ui.label(RichText::new(short(o, b)).color(MUTED));
                    } else {
                        ui.label(RichText::new(format!("{} -> {}", short(o, b), short(o, af))).strong().color(Color32::from_rgb(120, 200, 255)));
                    }
                }
                ui.end_row();
            }
        });
    });
}

fn short(o: &analysis::OutputDef, v: f32) -> String {
    if o.kind == OutputKind::Duct {
        let s = o.fmt(v);
        s.split(' ').next().unwrap_or("").to_string()
    } else {
        o.fmt(v)
    }
}

fn other_changes_ui(ui: &mut egui::Ui, p: &PlateView) {
    let a = &p.a;
    for (phase, title, open) in [(Phase::Print, "During the print", true), (Phase::Start, "Start G-code (before the first layer)", false), (Phase::End, "End G-code", false)] {
        let groups: Vec<&TopGroup> = p.groups.iter().filter(|g| g.phase == phase).collect();
        let total: usize = groups.iter().map(|g| g.total).sum();
        egui::CollapsingHeader::new(RichText::new(format!("{title}: {total} change(s) in {} group(s)", groups.len())).strong())
            .id_salt(("phase", title))
            .default_open(open)
            .show(ui, |ui| {
                if groups.is_empty() {
                    ui.label("None.");
                }
                for (gi, g) in groups.iter().enumerate() {
                    let o = &a.outputs[g.out];
                    let vals: Vec<f32> = g.subs.iter().flat_map(|s| [s.old, s.new]).filter(|v| !v.is_nan()).collect();
                    let lo = vals.iter().cloned().fold(f32::NAN, f32::min);
                    let hi = vals.iter().cloned().fold(f32::NAN, f32::max);
                    let mut layers: Vec<u32> = g.subs.iter().flat_map(|s| s.layers.iter().copied()).collect();
                    layers.sort_unstable();
                    layers.dedup();
                    let what = if g.feature.is_empty() { "no extrusion type".to_string() } else { format!("while printing {}", g.feature) };
                    let mut head = format!("{}  |  {}  |  {} change(s) between {} and {}", o.label, what, g.total, short(o, lo), short(o, hi));
                    if phase == Phase::Print {
                        head.push_str(&format!("  |  layers {}", ranges(&layers)));
                    }
                    egui::CollapsingHeader::new(head).id_salt(("grp", title, gi)).show(ui, |ui| {
                        for (si, s) in g.subs.iter().enumerate() {
                            let mut line = format!("{} -> {}   x{}", short(o, s.old), short(o, s.new), s.events.len());
                            if phase == Phase::Print {
                                line.push_str(&format!("   layers {}", ranges(&s.layers)));
                            }
                            if !s.comment.is_empty() {
                                line.push_str(&format!("   ; {}", s.comment));
                            }
                            egui::CollapsingHeader::new(line).id_salt(("sub", title, gi, si)).show(ui, |ui| {
                                let row_h = ui.text_style_height(&egui::TextStyle::Small) + 3.0;
                                egui::ScrollArea::vertical().id_salt(("ev", title, gi, si)).max_height(220.0).show_rows(ui, row_h, s.events.len(), |ui, range| {
                                    for i in range {
                                        let e = &a.events[s.events[i]];
                                        let layer = if e.layer == analysis::END_LAYER { "end".to_string() } else { e.layer.to_string() };
                                        ui.label(RichText::new(format!("layer {layer}   at {}   G-code line {}", fmt_minutes(e.t), e.line)).small().monospace());
                                    }
                                });
                            });
                        }
                    });
                }
            });
    }
    let _ = trim_float;
}
