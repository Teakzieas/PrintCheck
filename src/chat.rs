//! Talks to Claude through the Claude Code command line that is already
//! installed and signed in on this machine. No API key, no server: one
//! `claude -p` child process per message, reply streamed back as JSON lines.

use crate::paths::Settings;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

pub const SYSTEM_PROMPT: &str = "You are helping the user check a sliced 3D print before it is sent to a Bambu Lab printer. \
The working directory contains an analysis of the sliced file made by the PrintCheck app. \
Start by reading the plate_<n>_summary.md file(s); they usually answer the question on their own. \
Use the CSV files (layers, events, filament_changes) when you need per-layer or per-event detail, and the settings file for slicer settings. \
If a raw plate_<n>.gcode file is present it is very large: never read it whole. Use Grep to find specific commands, \
or Read with offset and limit to look at a few lines around a line number taken from the CSV files. \
The raw G-code is deleted when the print window is closed, also in the middle of a conversation: before saying which files exist, list them again with Glob instead of relying on what you saw earlier. If no .gcode file is present, work from the analysis files. \
You can only read and search files in this folder; you cannot change anything. \
Answer briefly and concretely, and quote layer numbers and G-code line numbers. Filaments are numbered from 1 as in Bambu Studio.";

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

/// Finds the claude command even when the app was started at login, where the
/// PATH of an interactive terminal is not available.
pub fn find_claude(settings: &Settings) -> Option<PathBuf> {
    if !settings.claude_path.is_empty() {
        let p = PathBuf::from(&settings.claude_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd", "claude.bat"] } else { &["claude"] };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    if let Some(h) = &home {
        dirs.push(h.join(".local").join("bin"));
        dirs.push(h.join(".claude").join("local"));
        dirs.push(h.join(".claude").join("bin"));
        dirs.push(h.join(".npm-global").join("bin"));
        dirs.push(h.join(".bun").join("bin"));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(a).join("npm"));
    }
    if let Some(a) = std::env::var_os("LOCALAPPDATA") {
        let a = PathBuf::from(a);
        dirs.push(a.join("Microsoft").join("WinGet").join("Links"));
        dirs.push(a.join("Programs").join("claude"));
    }
    if !cfg!(windows) {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for d in dirs {
        for n in names {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Builds a command for claude with an environment that always uses the
/// subscription login: anything that would switch it to API billing, or that
/// leaked in from a parent Claude session, is removed.
fn claude_command(claude: &Path) -> Command {
    let mut cmd = Command::new(claude);
    for (k, _) in std::env::vars_os() {
        let key = k.to_string_lossy().to_uppercase();
        let keep = key == "CLAUDE_CONFIG_DIR" || key == "CLAUDE_CODE_OAUTH_TOKEN";
        let strip = key.starts_with("ANTHROPIC_")
            || key.starts_with("CLAUDE_CODE_")
            || key.starts_with("CLAUDE_AGENT_")
            || key == "CLAUDECODE"
            || key == "CLAUDE_PID"
            || key == "CLAUDE_EFFORT"
            || key == "AI_AGENT"
            || key.starts_with("AWS_BEARER_TOKEN_BEDROCK");
        if strip && !keep {
            cmd.env_remove(&k);
        }
    }
    no_window(&mut cmd);
    cmd
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClaudeStatus {
    Checking,
    NotInstalled,
    NotSignedIn(String),
    Ready(String),
    Unknown(String),
}

impl ClaudeStatus {
    pub fn usable(&self) -> bool {
        matches!(self, ClaudeStatus::Ready(_) | ClaudeStatus::Unknown(_))
    }
}

pub fn login_hint(claude: Option<&Path>) -> String {
    let exe = claude.map(|p| p.display().to_string()).unwrap_or_else(|| "claude".into());
    format!("Open a terminal and run:\n\n    & \"{exe}\" auth login\n\nSign in with your Claude account in the browser, then press \"Check again\".")
}

/// Asks the installed Claude Code whether it is signed in. Costs nothing.
pub fn check_status(settings: &Settings) -> (Option<PathBuf>, ClaudeStatus) {
    let claude = match find_claude(settings) {
        Some(c) => c,
        None => return (None, ClaudeStatus::NotInstalled),
    };
    let out = claude_command(&claude).args(["auth", "status"]).stdin(Stdio::null()).output();
    let status = match out {
        Err(e) => ClaudeStatus::Unknown(format!("could not run claude: {e}")),
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            match serde_json::from_str::<Value>(text.trim()) {
                Ok(v) => {
                    if v.get("loggedIn").and_then(|b| b.as_bool()) == Some(true) {
                        let plan = v.get("subscriptionType").and_then(|s| s.as_str()).unwrap_or("");
                        let method = v.get("authMethod").and_then(|s| s.as_str()).unwrap_or("");
                        if method == "claude.ai" || !plan.is_empty() {
                            ClaudeStatus::Ready(format!("signed in, {} plan", if plan.is_empty() { "subscription" } else { plan }))
                        } else {
                            ClaudeStatus::Ready(format!("signed in ({method})"))
                        }
                    } else {
                        ClaudeStatus::NotSignedIn("Claude Code is installed but not signed in.".into())
                    }
                }
                Err(_) => ClaudeStatus::Unknown("could not read the sign-in status; try sending a message".into()),
            }
        }
    };
    (Some(claude), status)
}

#[derive(Debug)]
pub enum ChatEvent {
    Session(String),
    Delta(String),
    Tool(String),
    Done { text: String, meta: String, cost: f64, is_error: bool, auth_problem: bool },
    Failed(String),
}

pub struct Running {
    pub rx: Receiver<ChatEvent>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Running {
    pub fn stop(&self) {
        if let Ok(mut g) = self.child.lock() {
            if let Some(c) = g.as_mut() {
                let _ = c.kill();
            }
        }
    }
}

fn tool_summary(name: &str, input: &Value) -> String {
    let get = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let file = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
    match name {
        "Read" => {
            let mut s = format!("Read {}", file(get("file_path")));
            if let Some(o) = input.get("offset").and_then(|v| v.as_i64()) {
                s.push_str(&format!(" from line {o}"));
            }
            s
        }
        "Grep" => {
            let p = get("path");
            let g = get("glob");
            let target = if !p.is_empty() { file(p) } else if !g.is_empty() { g.to_string() } else { "all files".into() };
            format!("Search \"{}\" in {}", get("pattern"), target)
        }
        "Glob" => format!("List files {}", get("pattern")),
        other => other.to_string(),
    }
}

/// Sends one message. `session` continues an earlier conversation.
pub fn send(claude: &Path, cwd: &Path, model: &str, session: Option<&str>, prompt: &str, repaint: impl Fn() + Send + 'static) -> Running {
    let (tx, rx) = channel();
    let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let mut cmd = claude_command(claude);
    cmd.current_dir(cwd)
        .arg("-p")
        .args(["--output-format", "stream-json", "--verbose", "--include-partial-messages"])
        .args(["--model", model])
        // Read-only: only these three built-in tools exist for the model, they
        // run without asking, and anything else is refused instead of prompting.
        .args(["--tools", "Read,Grep,Glob"])
        .args(["--allowedTools", "Read,Grep,Glob"])
        .args(["--permission-mode", "dontAsk"])
        // No MCP servers, skills, plugins, hooks or CLAUDE.md: nothing that could
        // reach the network or add cost.
        .args(["--strict-mcp-config", "--disable-slash-commands", "--safe-mode"])
        .args(["--append-system-prompt", SYSTEM_PROMPT]);
    if let Some(s) = session {
        cmd.args(["--resume", s]);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let prompt = prompt.to_string();
    let model = model.to_string();
    let slot = child_slot.clone();
    std::thread::spawn(move || {
        let send = |e: ChatEvent| {
            let _ = tx.send(e);
            repaint();
        };
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                send(ChatEvent::Failed(format!("Could not start Claude Code: {e}")));
                return;
            }
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt.as_bytes());
        }
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        *slot.lock().unwrap() = Some(child);
        let err_thread = std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut e) = stderr {
                let _ = e.read_to_string(&mut s);
            }
            s
        });
        let mut got_result = false;
        let mut any_text = false;
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines() {
                let line = match line {
                    Ok(l) => l,
                    Err(_) => break,
                };
                let v: Value = match serde_json::from_str(&line) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                match v.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "system" => {
                        if v.get("subtype").and_then(|s| s.as_str()) == Some("init") {
                            if let Some(id) = v.get("session_id").and_then(|s| s.as_str()) {
                                send(ChatEvent::Session(id.to_string()));
                            }
                        }
                    }
                    "stream_event" => {
                        let ev = &v["event"];
                        match ev.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                            "content_block_delta" => {
                                if ev["delta"].get("type").and_then(|t| t.as_str()) == Some("text_delta") {
                                    if let Some(t) = ev["delta"].get("text").and_then(|t| t.as_str()) {
                                        any_text = true;
                                        send(ChatEvent::Delta(t.to_string()));
                                    }
                                }
                            }
                            "content_block_start" => {
                                if ev["content_block"].get("type").and_then(|t| t.as_str()) == Some("text") && any_text {
                                    send(ChatEvent::Delta("\n\n".into()));
                                }
                            }
                            _ => {}
                        }
                    }
                    "assistant" => {
                        if let Some(content) = v["message"].get("content").and_then(|c| c.as_array()) {
                            for block in content {
                                if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                                    let name = block.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                                    send(ChatEvent::Tool(tool_summary(name, &block["input"])));
                                }
                            }
                        }
                    }
                    "result" => {
                        got_result = true;
                        let text = v.get("result").and_then(|r| r.as_str()).unwrap_or("").to_string();
                        let is_error = v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
                        let cost = v.get("total_cost_usd").and_then(|c| c.as_f64()).unwrap_or(0.0);
                        let u = &v["usage"];
                        let n = |k: &str| u.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
                        let secs = v.get("duration_ms").and_then(|d| d.as_f64()).unwrap_or(0.0) / 1000.0;
                        let turns = v.get("num_turns").and_then(|d| d.as_u64()).unwrap_or(0);
                        let meta = format!(
                            "{model} | ${cost:.4} equivalent | in {} + cache {} / out {} tokens | {turns} step(s) | {secs:.0}s",
                            n("input_tokens"),
                            n("cache_read_input_tokens") + n("cache_creation_input_tokens"),
                            n("output_tokens"),
                        );
                        let low = text.to_lowercase();
                        let auth_problem = is_error && (low.contains("authenticate") || low.contains("oauth") || low.contains("/login") || low.contains("api key"));
                        if let Some(id) = v.get("session_id").and_then(|s| s.as_str()) {
                            if !is_error {
                                send(ChatEvent::Session(id.to_string()));
                            }
                        }
                        send(ChatEvent::Done { text, meta, cost, is_error, auth_problem });
                    }
                    _ => {}
                }
            }
        }
        let status = slot.lock().unwrap().take().map(|mut c| c.wait());
        let stderr_text = err_thread.join().unwrap_or_default();
        if !got_result {
            let code = match status {
                Some(Ok(s)) => s.code().map(|c| c.to_string()).unwrap_or_else(|| "stopped".into()),
                _ => "unknown".into(),
            };
            let detail = stderr_text.trim();
            let detail: String = detail.chars().take(600).collect();
            send(ChatEvent::Failed(if detail.is_empty() { format!("Claude Code ended without a reply (exit code {code}).") } else { format!("Claude Code ended without a reply (exit code {code}): {detail}") }));
        }
    });
    Running { rx, child: child_slot }
}
