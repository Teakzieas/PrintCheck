//! Where PrintCheck keeps its files, and the user settings.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "PrintCheck";

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Root of everything the app owns (binary, config, working folders, logs).
pub fn app_home() -> PathBuf {
    if let Some(p) = std::env::var_os("PRINTCHECK_HOME") {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(p).join(APP_NAME);
        }
    }
    home_dir().join(".printcheck")
}

pub fn bin_dir() -> PathBuf {
    app_home().join("bin")
}
pub fn installed_exe() -> PathBuf {
    bin_dir().join(if cfg!(windows) { "printcheck.exe" } else { "printcheck" })
}
pub fn config_dir() -> PathBuf {
    app_home().join("config")
}
pub fn work_dir() -> PathBuf {
    app_home().join("work")
}
pub fn log_file() -> PathBuf {
    app_home().join("printcheck.log")
}
pub fn mapping_file() -> PathBuf {
    config_dir().join("mapping.toml")
}
pub fn settings_file() -> PathBuf {
    config_dir().join("settings.toml")
}

/// The watch folder lives next to the program, so there is one place to pin.
/// It is named after the program, so the pinned folder reads "PrintCheck".
pub fn default_watch_folder() -> PathBuf {
    app_home().join(APP_NAME)
}

/// Watch folders that earlier versions used by default.
pub fn old_default_watch_folders() -> Vec<PathBuf> {
    vec![app_home().join("Inbox"), home_dir().join("Desktop").join("PrintCheck Inbox")]
}

/// The program icon as a file, for the folder, the shortcut and Installed apps.
pub fn icon_file() -> PathBuf {
    app_home().join("printcheck.ico")
}

/// Compares two paths the way Windows does: ignoring case, separator style and a trailing separator.
pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
        let s = s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s);
        s.trim_end_matches('\\').to_string()
    };
    norm(a) == norm(b)
}

/// True when this process is the installed copy of the program.
pub fn running_installed_exe() -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    let target = installed_exe();
    if !target.exists() {
        return false;
    }
    let me = std::fs::canonicalize(&me).unwrap_or(me);
    let target = std::fs::canonicalize(&target).unwrap_or(target);
    same_path(&me, &target)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folder that is watched for exported G-code.
    pub watch_folder: PathBuf,
    /// How many past prints (analysis + chats, never the raw G-code) are kept.
    pub keep_prints: usize,
    /// Model used for a new chat.
    pub default_model: String,
    /// Models offered in the chat dropdown (names accepted by `claude --model`).
    pub models: Vec<String>,
    /// Full path to the claude command. Empty = find it automatically.
    pub claude_path: String,
    /// A new file must be unchanged for this long before it is picked up.
    pub stable_seconds: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            watch_folder: default_watch_folder(),
            keep_prints: 30,
            default_model: "haiku".into(),
            models: vec!["haiku".into(), "sonnet".into(), "opus".into()],
            claude_path: String::new(),
            stable_seconds: 1.5,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let path = settings_file();
        match std::fs::read_to_string(&path) {
            Ok(t) => toml::from_str(&t).unwrap_or_default(),
            Err(_) => {
                let s = Settings::default();
                s.save();
                s
            }
        }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        let header = "# PrintCheck settings. Restart PrintCheck (tray icon > Quit, then start it again) after editing.\n";
        if let Ok(t) = toml::to_string_pretty(self) {
            let _ = std::fs::write(settings_file(), format!("{header}{t}"));
        }
    }
}

/// Appends one line to the log file. Never fails.
pub fn log(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(app_home());
    let path = log_file();
    if let Ok(m) = std::fs::metadata(&path) {
        if m.len() > 1_000_000 {
            let _ = std::fs::rename(&path, path.with_extension("log.old"));
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{now} [{}] {msg}", std::process::id());
    }
}

/// Makes a string safe to use as a folder name.
pub fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let s = s.trim_matches('_').to_string();
    let s: String = s.chars().take(48).collect();
    if s.is_empty() {
        "print".into()
    } else {
        s
    }
}

pub fn is_gcode_file(p: &Path) -> bool {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    n.ends_with(".gcode") || n.ends_with(".gcode.3mf") || n.ends_with(".3mf")
}
