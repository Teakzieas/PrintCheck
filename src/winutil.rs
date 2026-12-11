//! Small operating-system helpers: tray icon image, start-at-login, opening
//! folders, the message pump the tray icon needs, console attachment.

use std::path::Path;
use std::process::{Command, Stdio};

/// The app icon. See `icon.rs`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    crate::icon::icon_rgba(size)
}

#[cfg(windows)]
fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hidden(cmd: &mut Command) -> &mut Command {
    cmd
}

pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let prog = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(prog).arg(path).spawn();
}

/// Puts text on the clipboard.
pub fn copy_to_clipboard(text: &str) -> bool {
    use std::io::Write;
    if !cfg!(windows) {
        return false;
    }
    let mut cmd = Command::new("clip");
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    match hidden(&mut cmd).spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            child.wait().map(|s| s.success()).unwrap_or(false)
        }
        Err(_) => false,
    }
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "PrintCheck";

pub fn autostart_enabled() -> bool {
    if !cfg!(windows) {
        return false;
    }
    hidden(Command::new("reg").args(["query", RUN_KEY, "/v", RUN_VALUE]))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_autostart(exe: &Path, on: bool) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut cmd = Command::new("reg");
    if on {
        let value = format!("\"{}\"", exe.display());
        cmd.args(["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &value, "/f"]);
    } else {
        cmd.args(["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }
    hidden(&mut cmd).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Stops every other running copy of this program.
pub fn kill_other_instances() {
    if cfg!(windows) {
        let me = std::process::id();
        let filter = format!("PID ne {me}");
        let _ = hidden(Command::new("taskkill").args(["/F", "/IM", "printcheck.exe", "/FI", &filter]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
}

/// Waits up to `timeout_ms` for window messages and dispatches them.
/// The tray icon lives on these messages.
#[cfg(windows)]
pub fn pump_messages(timeout_ms: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT};
    unsafe {
        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, timeout_ms, QS_ALLINPUT);
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
#[cfg(not(windows))]
pub fn pump_messages(timeout_ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(timeout_ms as u64));
}

/// The program has no console of its own (so nothing flashes at login).
/// When it is run from a terminal, this connects its output to that terminal.
#[cfg(windows)]
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
#[cfg(not(windows))]
pub fn attach_console() {}
