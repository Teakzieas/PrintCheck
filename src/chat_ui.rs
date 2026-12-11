//! The chat panel: model switch, reset, history, streamed replies.

use crate::chat::{self, ChatEvent, ClaudeStatus, Running};
use crate::job::{self, ChatMsg, ChatRecord};
use crate::paths::Settings;
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

pub struct ChatPanel {
    settings: Settings,
    /// Working folder of the print shown in this window (None in the history-only window).
    print_dir: Option<PathBuf>,
    print_name: String,
    print_date: String,
    claude: Option<PathBuf>,
    status: ClaudeStatus,
    status_rx: Option<Receiver<(Option<PathBuf>, ClaudeStatus)>>,
    started: bool,
    model: String,
    record: ChatRecord,
    input: String,
    running: Option<Running>,
    streaming: String,
    activity: Vec<String>,
    stopped: bool,
    show_history: bool,
    history: Vec<ChatRecord>,
    scroll_to_end: bool,
}

fn new_id() -> String {
    format!("{}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S%3f"), std::process::id())
}

impl ChatPanel {
    pub fn new(settings: Settings, print_dir: Option<PathBuf>, print_name: String, print_date: String) -> Self {
        let model = settings.default_model.clone();
        let mut p = ChatPanel {
            settings,
            print_dir,
            print_name,
            print_date,
            claude: None,
            status: ClaudeStatus::Checking,
            status_rx: None,
            started: false,
            model,
            record: ChatRecord::default(),
            input: String::new(),
            running: None,
            streaming: String::new(),
            activity: Vec::new(),
            stopped: false,
            show_history: false,
            history: Vec::new(),
            scroll_to_end: false,
        };
        p.reset();
        p
    }

    pub fn set_print(&mut self, name: String, date: String) {
        self.print_name = name.clone();
        self.print_date = date.clone();
        if self.record.messages.is_empty() {
            self.record.print_name = name;
            self.record.print_date = date;
        }
    }

    /// Checks in the background that Claude Code is installed and signed in.
    pub fn check_status(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let settings = self.settings.clone();
        let ctx = ctx.clone();
        self.status = ClaudeStatus::Checking;
        self.status_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(chat::check_status(&settings));
            ctx.request_repaint();
        });
    }

    /// Starts a fresh conversation about the print of this window.
    pub fn reset(&mut self) {
        if let Some(r) = self.running.take() {
            r.stop();
        }
        self.streaming.clear();
        self.activity.clear();
        self.record = ChatRecord {
            id: new_id(),
            title: String::new(),
            session_id: None,
            model: self.model.clone(),
            created: job::now_string(),
            updated: job::now_string(),
            print_name: self.print_name.clone(),
            print_date: self.print_date.clone(),
            total_cost: 0.0,
            messages: Vec::new(),
            dir: self.print_dir.clone().unwrap_or_default(),
        };
    }

    pub fn open_history(&mut self) {
        self.history = job::all_chats();
        self.show_history = true;
    }

    fn open_record(&mut self, rec: ChatRecord) {
        if let Some(r) = self.running.take() {
            r.stop();
        }
        self.streaming.clear();
        self.activity.clear();
        if self.settings.models.contains(&rec.model) {
            self.model = rec.model.clone();
        }
        self.record = rec;
        self.show_history = false;
        self.scroll_to_end = true;
    }

    fn send(&mut self, ctx: &egui::Context) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.running.is_some() {
            return;
        }
        let claude = match &self.claude {
            Some(c) => c.clone(),
            None => return,
        };
        if self.record.dir.as_os_str().is_empty() || !self.record.dir.is_dir() {
            self.record.messages.push(ChatMsg { role: "error".into(), text: "The working folder of this print no longer exists, so this chat cannot be continued.".into(), meta: String::new() });
            return;
        }
        self.input.clear();
        if self.record.title.is_empty() {
            self.record.title = text.chars().take(70).collect();
        }
        self.record.messages.push(ChatMsg { role: "user".into(), text: text.clone(), meta: String::new() });
        self.record.model = self.model.clone();
        self.record.updated = job::now_string();
        job::save_chat(&self.record);
        self.streaming.clear();
        self.activity.clear();
        self.stopped = false;
        self.scroll_to_end = true;
        let ctx2 = ctx.clone();
        self.running = Some(chat::send(&claude, &self.record.dir, &self.model, self.record.session_id.as_deref(), &text, move || ctx2.request_repaint()));
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.status_rx {
            if let Ok((claude, status)) = rx.try_recv() {
                self.claude = claude;
                self.status = status;
                self.status_rx = None;
            }
        }
        let mut finished = false;
        if let Some(r) = &self.running {
            while let Ok(ev) = r.rx.try_recv() {
                match ev {
                    ChatEvent::Session(id) => self.record.session_id = Some(id),
                    ChatEvent::Delta(t) => {
                        self.streaming.push_str(&t);
                        self.scroll_to_end = true;
                    }
                    ChatEvent::Tool(t) => {
                        self.activity.push(t);
                        self.scroll_to_end = true;
                    }
                    ChatEvent::Done { text, meta, cost, is_error, auth_problem } => {
                        let body = if self.streaming.trim().is_empty() { text } else { std::mem::take(&mut self.streaming) };
                        if is_error {
                            self.record.messages.push(ChatMsg { role: "error".into(), text: body, meta: String::new() });
                            if auth_problem {
                                self.status = ClaudeStatus::NotSignedIn("Claude Code could not sign in (the saved login has expired).".into());
                            }
                        } else {
                            self.record.total_cost += cost;
                            self.record.messages.push(ChatMsg { role: "assistant".into(), text: body, meta });
                            if matches!(self.status, ClaudeStatus::Unknown(_)) {
                                self.status = ClaudeStatus::Ready("signed in".into());
                            }
                        }
                        finished = true;
                    }
                    ChatEvent::Failed(msg) => {
                        if !self.streaming.trim().is_empty() {
                            let partial = std::mem::take(&mut self.streaming);
                            self.record.messages.push(ChatMsg { role: "assistant".into(), text: partial, meta: "stopped before the reply was complete".into() });
                        }
                        if self.stopped {
                            self.record.messages.push(ChatMsg { role: "info".into(), text: "Stopped.".into(), meta: String::new() });
                        } else {
                            self.record.messages.push(ChatMsg { role: "error".into(), text: msg, meta: String::new() });
                        }
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.running = None;
            self.streaming.clear();
            self.activity.clear();
            self.record.updated = job::now_string();
            job::save_chat(&self.record);
            self.scroll_to_end = true;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.started {
            // Nothing is run until the panel is opened for the first time.
            self.started = true;
            self.check_status(&ctx);
        }
        self.poll();

        ui.horizontal(|ui| {
            ui.heading("Ask Claude");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("History").on_hover_text("Reopen a saved chat and continue it").clicked() {
                    if self.show_history {
                        self.show_history = false;
                    } else {
                        self.open_history();
                    }
                }
                if ui.add_enabled(self.print_dir.is_some(), egui::Button::new("Reset")).on_hover_text("Start a fresh conversation about this print").clicked() {
                    self.reset();
                    self.show_history = false;
                }
                egui::ComboBox::from_id_salt("model")
                    .selected_text(self.model.clone())
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for m in self.settings.models.clone() {
                            ui.selectable_value(&mut self.model, m.clone(), m);
                        }
                    })
                    .response
                    .on_hover_text("Model for the next message");
            });
        });

        // Status line.
        match &self.status {
            ClaudeStatus::Checking => {
                ui.label(RichText::new("Checking Claude Code...").color(crate::theme::MUTED));
            }
            ClaudeStatus::Ready(s) => {
                ui.label(RichText::new(format!("Claude Code: {s}. Uses your subscription; read-only access to this print's files.")).color(crate::theme::MUTED).small());
            }
            ClaudeStatus::Unknown(s) => {
                ui.label(RichText::new(format!("Claude Code found; {s}.")).color(crate::theme::MUTED).small());
            }
            ClaudeStatus::NotInstalled => {
                ui.colored_label(Color32::from_rgb(230, 150, 60), "Claude Code was not found on this computer.");
                ui.label("Install it from https://claude.com/claude-code, sign in, then press \"Check again\". If it is installed in an unusual place, put the full path in claude_path in settings.toml (in the config folder next to the program).");
                if ui.button("Check again").clicked() {
                    self.check_status(&ctx);
                }
            }
            ClaudeStatus::NotSignedIn(s) => {
                ui.colored_label(Color32::from_rgb(230, 150, 60), s.clone());
                let hint = chat::login_hint(self.claude.as_deref());
                ui.add(egui::Label::new(RichText::new(hint).monospace().small()).selectable(true));
                if ui.button("Check again").clicked() {
                    self.check_status(&ctx);
                }
            }
        }
        if !self.record.print_name.is_empty() {
            let other = self.print_dir.as_ref().map(|d| *d != self.record.dir).unwrap_or(true);
            let raw = job::has_raw(&self.record.dir);
            let note = if other || !raw { " (analysis files only, the raw G-code is deleted)" } else { "" };
            ui.label(RichText::new(format!("About: {} [{}]{}", self.record.print_name, self.record.print_date, note)).small().color(crate::theme::MUTED));
        }
        ui.separator();

        if self.show_history {
            self.history_ui(ui);
            return;
        }

        // Input area at the bottom, transcript above it.
        let can_send = self.claude.is_some() && self.status.usable() && self.running.is_none() && !self.record.dir.as_os_str().is_empty();
        egui::TopBottomPanel::bottom(ui.id().with("chat_input")).resizable(false).show_inside(ui, |ui| {
            ui.add_space(4.0);
            // Enter sends; it is taken away before the text box can turn it into a new line.
            let input_id = ui.id().with("chat_text");
            let had_focus = ui.memory(|m| m.has_focus(input_id));
            let enter = had_focus && ui.input_mut(|i| if i.modifiers.shift { false } else { i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) });
            let edit = egui::TextEdit::multiline(&mut self.input)
                .id(input_id)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text(if self.record.dir.as_os_str().is_empty() { "Pick a chat from History to continue it" } else { "Ask about this print. Enter sends, Shift+Enter adds a line." });
            let resp = ui.add(edit);
            ui.horizontal(|ui| {
                if self.running.is_some() {
                    if ui.button("Stop").clicked() {
                        self.stopped = true;
                        if let Some(r) = &self.running {
                            r.stop();
                        }
                    }
                    ui.spinner();
                } else if ui.add_enabled(can_send && !self.input.trim().is_empty(), egui::Button::new("Send")).clicked() || (enter && can_send) {
                    self.send(&ctx);
                    resp.request_focus();
                }
                if self.record.total_cost > 0.0 {
                    ui.label(RichText::new(format!("This chat so far: ${:.4} equivalent", self.record.total_cost)).small().color(crate::theme::MUTED))
                        .on_hover_text("Claude Code reports what the reply would cost at API prices. On a subscription this is not billed; it counts against your normal usage limits.");
                }
            });
        });

        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            if self.record.messages.is_empty() && self.running.is_none() {
                ui.label(RichText::new("Nothing has been sent yet. Claude is only started when you send a message.").color(crate::theme::MUTED));
                ui.add_space(6.0);
                for q in [
                    "Is there anything risky about the cooling when the print switches between the two materials?",
                    "Which layers have support interface and what are the fans doing there?",
                    "Summarise what the start G-code does to the fans and the vent.",
                ] {
                    if ui.small_button(q).clicked() {
                        self.input = q.to_string();
                    }
                }
            }
            for m in &self.record.messages {
                message_ui(ui, m);
            }
            if self.running.is_some() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Claude ({})", self.model)).strong().color(Color32::from_rgb(90, 190, 170)));
                for a in &self.activity {
                    ui.label(RichText::new(format!("  {a}")).small().color(crate::theme::MUTED));
                }
                if self.streaming.is_empty() {
                    ui.label(RichText::new("working...").color(crate::theme::MUTED));
                } else {
                    ui.add(egui::Label::new(markdown(ui, &self.streaming)).wrap().selectable(true));
                }
            }
            if self.scroll_to_end {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                self.scroll_to_end = false;
            }
        });
    }

    fn history_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(format!("Saved chats (the last {} prints are kept)", self.settings.keep_prints)).strong());
        if self.history.is_empty() {
            ui.label("No saved chats yet.");
            return;
        }
        let mut open: Option<ChatRecord> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for rec in &self.history {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(if rec.title.is_empty() { "(untitled)" } else { &rec.title }).strong());
                    ui.label(RichText::new(format!("{} [{}]", rec.print_name, rec.print_date)).small());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} | {} message(s) | {}", rec.updated, rec.messages.len(), rec.model)).small().color(crate::theme::MUTED));
                        if ui.small_button("Open").clicked() {
                            open = Some(rec.clone());
                        }
                    });
                });
            }
        });
        if let Some(r) = open {
            self.open_record(r);
        }
    }
}

fn message_ui(ui: &mut egui::Ui, m: &ChatMsg) {
    ui.add_space(4.0);
    match m.role.as_str() {
        "user" => {
            ui.label(RichText::new("You").strong().color(Color32::from_rgb(120, 170, 240)));
            ui.add(egui::Label::new(m.text.clone()).wrap().selectable(true));
        }
        "assistant" => {
            ui.label(RichText::new("Claude").strong().color(Color32::from_rgb(90, 190, 170)));
            ui.add(egui::Label::new(markdown(ui, &m.text)).wrap().selectable(true));
            if !m.meta.is_empty() {
                ui.label(RichText::new(&m.meta).small().color(crate::theme::MUTED));
            }
        }
        "error" => {
            ui.colored_label(Color32::from_rgb(235, 100, 90), m.text.clone());
        }
        _ => {
            ui.label(RichText::new(&m.text).color(crate::theme::MUTED));
        }
    }
}

/// Enough Markdown for chat replies: **bold**, `code`, # headings.
fn markdown(ui: &egui::Ui, text: &str) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let normal = TextFormat { font_id: body.clone(), color: crate::theme::TEXT, ..Default::default() };
    let bold = TextFormat { font_id: body.clone(), color: Color32::WHITE, ..Default::default() };
    let code = TextFormat { font_id: mono, color: Color32::from_rgb(150, 220, 205), background: Color32::from_rgb(30, 35, 45), ..Default::default() };
    let head = TextFormat { font_id: egui::FontId::proportional(body.size + 2.0), color: Color32::WHITE, ..Default::default() };
    let mut job = LayoutJob::default();
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            job.append("\n", 0.0, normal.clone());
        }
        let trimmed = line.trim_start_matches('#');
        if trimmed.len() != line.len() && trimmed.starts_with(' ') {
            job.append(trimmed.trim(), 0.0, head.clone());
            continue;
        }
        let (mut is_bold, mut is_code) = (false, false);
        let mut buf = String::new();
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let flush = |job: &mut LayoutJob, buf: &mut String, b: bool, c: bool| {
            if !buf.is_empty() {
                job.append(buf, 0.0, if c { code.clone() } else if b { bold.clone() } else { normal.clone() });
                buf.clear();
            }
        };
        while i < chars.len() {
            if chars[i] == '`' {
                flush(&mut job, &mut buf, is_bold, is_code);
                is_code = !is_code;
                i += 1;
            } else if !is_code && chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
                flush(&mut job, &mut buf, is_bold, is_code);
                is_bold = !is_bold;
                i += 2;
            } else {
                buf.push(chars[i]);
                i += 1;
            }
        }
        flush(&mut job, &mut buf, is_bold, is_code);
    }
    job
}
