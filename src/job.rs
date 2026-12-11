//! A "job" is one dropped file and its private working folder:
//! `work/<timestamp>-<name>/` with the raw G-code (only while the window is
//! open), the analysis files and the saved chats.

use crate::paths;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct PrintMeta {
    pub name: String,
    pub created: String,
    pub source_file: String,
    pub plates: Vec<u32>,
    pub ticks: BTreeMap<String, bool>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ChatMsg {
    /// "user", "assistant", "info" or "error".
    pub role: String,
    pub text: String,
    /// Model, cost and token figures for an assistant reply.
    pub meta: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct ChatRecord {
    pub id: String,
    pub title: String,
    pub session_id: Option<String>,
    pub model: String,
    pub created: String,
    pub updated: String,
    pub print_name: String,
    pub print_date: String,
    pub total_cost: f64,
    pub messages: Vec<ChatMsg>,
    /// Working folder of the print this chat belongs to (not stored).
    #[serde(skip)]
    pub dir: PathBuf,
}

pub fn now_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// Moves a file out of the watch folder into a new working folder.
pub fn create_job(file: &Path) -> Result<PathBuf> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "print.gcode".into());
    let stem = name.trim_end_matches(".3mf").trim_end_matches(".gcode");
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut dir = paths::work_dir().join(format!("{stamp}-{}", paths::sanitize(stem)));
    let mut n = 1;
    while dir.exists() {
        n += 1;
        dir = paths::work_dir().join(format!("{stamp}-{}-{n}", paths::sanitize(stem)));
    }
    let src_dir = dir.join("source");
    std::fs::create_dir_all(&src_dir)?;
    let dest = src_dir.join(&name);
    if std::fs::rename(file, &dest).is_err() {
        std::fs::copy(file, &dest).context("cannot copy the file into the working folder")?;
        std::fs::remove_file(file).context("cannot remove the file from the watch folder")?;
    }
    let meta = PrintMeta { name: stem.to_string(), created: now_string(), source_file: name, ..Default::default() };
    save_meta(&dir, &meta);
    Ok(dir)
}

pub fn load_meta(dir: &Path) -> PrintMeta {
    std::fs::read_to_string(dir.join("print.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_meta(dir: &Path, meta: &PrintMeta) {
    if let Ok(t) = serde_json::to_string_pretty(meta) {
        let _ = std::fs::write(dir.join("print.json"), t);
    }
}

pub fn source_file(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir.join("source")).ok()?.flatten().map(|e| e.path()).find(|p| p.is_file())
}

pub fn load_chats(dir: &Path) -> Vec<ChatRecord> {
    let mut v: Vec<ChatRecord> = std::fs::read_to_string(dir.join("chats.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    for c in &mut v {
        c.dir = dir.to_path_buf();
    }
    v
}

pub fn save_chat(rec: &ChatRecord) {
    if rec.dir.as_os_str().is_empty() || rec.messages.is_empty() {
        return;
    }
    let mut all = load_chats(&rec.dir);
    match all.iter_mut().find(|c| c.id == rec.id) {
        Some(c) => *c = rec.clone(),
        None => all.push(rec.clone()),
    }
    if let Ok(t) = serde_json::to_string_pretty(&all) {
        let _ = std::fs::write(rec.dir.join("chats.json"), t);
    }
}

/// Every working folder, oldest first (the names start with a timestamp).
pub fn list_jobs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(paths::work_dir()).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// All saved chats of all kept prints, newest first.
pub fn all_chats() -> Vec<ChatRecord> {
    let mut v: Vec<ChatRecord> = list_jobs().iter().flat_map(|d| load_chats(d)).collect();
    v.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
    v
}

const LOCK: &str = "viewer.lock";

/// Held by the viewer while its window is open. On Windows the file cannot be
/// deleted while it is held, which is how a live viewer is told from a crashed one.
pub fn hold_lock(dir: &Path) -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(dir.join(LOCK)).ok()
}

pub fn is_open(dir: &Path) -> bool {
    let lock = dir.join(LOCK);
    lock.exists() && std::fs::remove_file(&lock).is_err()
}

/// Deletes the raw G-code and the original file. The analysis and chats stay.
pub fn remove_raw(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join("source"));
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if p.is_file() && (n.ends_with(".gcode") || n.ends_with(".3mf")) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    let _ = std::fs::remove_file(dir.join(LOCK));
}

pub fn has_raw(dir: &Path) -> bool {
    if dir.join("source").exists() {
        return true;
    }
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.path().extension().map(|x| x.eq_ignore_ascii_case("gcode")).unwrap_or(false)))
        .unwrap_or(false)
}

/// Removes raw files left behind by a crash and keeps only the newest `keep`
/// prints. Folders whose window is still open, or that are in `skip`, are left alone.
pub fn cleanup(keep: usize, skip: &[PathBuf]) {
    let jobs: Vec<PathBuf> = list_jobs().into_iter().filter(|d| !skip.contains(d)).collect();
    let mut closed = Vec::new();
    for d in jobs {
        if is_open(&d) {
            continue;
        }
        if has_raw(&d) {
            paths::log(&format!("cleanup: removing leftover raw files in {}", d.display()));
            remove_raw(&d);
        }
        // A folder without an analysis is of no use to anyone.
        let has_summary = std::fs::read_dir(&d).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().ends_with("_summary.md"))).unwrap_or(false);
        if !has_summary {
            let _ = std::fs::remove_dir_all(&d);
        } else {
            closed.push(d);
        }
    }
    if closed.len() > keep {
        let excess = closed.len() - keep;
        for d in closed.into_iter().take(excess) {
            paths::log(&format!("retention: removing {}", d.display()));
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
