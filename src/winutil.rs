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

/// Runs a command without a window and waits up to `timeout` for it.
/// Returns its exit code, or None when it could not be started or took too long.
pub fn run_hidden(cmd: &mut Command, timeout: std::time::Duration) -> Option<i32> {
    let mut child = hidden(cmd).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A string literal for a PowerShell script: single quotes, inner single quotes doubled.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Runs a PowerShell script without a window and returns its exit code.
/// The script is passed encoded, so quotes and spaces in it need no escaping
/// on the command line (string literals inside it still go through `ps_quote`).
pub fn powershell_code(script: &str) -> Option<i32> {
    if !cfg!(windows) {
        return None;
    }
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &base64(&utf16)]);
    run_hidden(&mut cmd, std::time::Duration::from_secs(30))
}

/// Runs a PowerShell script without a window. True when it exits with 0.
pub fn run_powershell(script: &str) -> bool {
    powershell_code(script) == Some(0)
}

/// Sets or clears file attributes with `attrib`, e.g. `["+s", "+h"]`. Extra
/// switches such as `/s` and `/d` go after the path.
pub fn attrib(flags: &[&str], path: &Path, switches: &[&str]) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut cmd = Command::new("attrib");
    cmd.args(flags).arg(path).args(switches);
    run_hidden(&mut cmd, std::time::Duration::from_secs(60)) == Some(0)
}

const QUICK_ACCESS: &str = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}";

/// Pins a folder to Quick access in Explorer. Ok(true) when it was pinned now,
/// Ok(false) when it already was, Err with a reason otherwise.
pub fn pin_to_quick_access(folder: &Path) -> Result<bool, String> {
    if !cfg!(windows) {
        return Err("only available on Windows".into());
    }
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
try {{
  $f = {folder}.TrimEnd('\')
  $sh = New-Object -ComObject Shell.Application
  function Find-Item {{
    $qa = $sh.Namespace({qa})
    if ($qa -eq $null) {{ return $null }}
    foreach ($i in @($qa.Items())) {{ if ($i.Path -and $i.Path.TrimEnd('\') -eq $f) {{ return $i }} }}
    return $null
  }}
  $it = Find-Item
  if ($it -ne $null) {{
    $p = $null
    try {{ $p = $it.ExtendedProperty('System.Home.IsPinned') }} catch {{ }}
    if ($p -ne $false) {{ exit 2 }}
  }}
  $ns = $sh.Namespace($f)
  if ($ns -eq $null) {{ exit 4 }}
  $ns.Self.InvokeVerb('pintohome')
  for ($k = 0; $k -lt 10; $k++) {{
    Start-Sleep -Milliseconds 300
    if ((Find-Item) -ne $null) {{ exit 0 }}
  }}
  exit 3
}} catch {{ exit 1 }}"#,
        folder = ps_quote(&folder.display().to_string()),
        qa = ps_quote(QUICK_ACCESS),
    );
    match powershell_code(&script) {
        Some(0) => Ok(true),
        Some(2) => Ok(false),
        Some(3) => Err("Explorer did not confirm the pin".into()),
        Some(4) => Err("the folder could not be opened".into()),
        Some(_) => Err("Explorer refused the request".into()),
        None => Err("PowerShell could not be run".into()),
    }
}

/// Removes a folder from Quick access. Ok(true) when it was there.
pub fn unpin_from_quick_access(folder: &Path) -> Result<bool, String> {
    if !cfg!(windows) {
        return Ok(false);
    }
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
try {{
  $f = {folder}.TrimEnd('\')
  $sh = New-Object -ComObject Shell.Application
  $qa = $sh.Namespace({qa})
  if ($qa -eq $null) {{ exit 2 }}
  $n = 0
  foreach ($i in @($qa.Items())) {{
    if ($i.Path -and $i.Path.TrimEnd('\') -eq $f) {{ $i.InvokeVerb('unpinfromhome'); $n++ }}
  }}
  if ($n -eq 0) {{ exit 2 }}
  Start-Sleep -Milliseconds 500
  exit 0
}} catch {{ exit 1 }}"#,
        folder = ps_quote(&folder.display().to_string()),
        qa = ps_quote(QUICK_ACCESS),
    );
    match powershell_code(&script) {
        Some(0) => Ok(true),
        Some(2) => Ok(false),
        Some(_) => Err("Explorer refused the request".into()),
        None => Err("PowerShell could not be run".into()),
    }
}

/// Where the Start menu shortcut goes.
pub fn start_menu_shortcut() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(appdata).join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("PrintCheck.lnk"))
}

/// Creates (or replaces) the Start menu shortcut.
pub fn create_start_menu_shortcut(exe: &Path, ico: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let Some(lnk) = start_menu_shortcut() else { return false };
    if let Some(dir) = lnk.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let workdir = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
try {{
  $ws = New-Object -ComObject WScript.Shell
  $s = $ws.CreateShortcut({lnk})
  $s.TargetPath = {exe}
  $s.WorkingDirectory = {workdir}
  $s.IconLocation = {icon}
  $s.Description = 'PrintCheck'
  $s.Save()
  exit 0
}} catch {{ exit 1 }}"#,
        lnk = ps_quote(&lnk.display().to_string()),
        exe = ps_quote(&exe.display().to_string()),
        workdir = ps_quote(&workdir),
        icon = ps_quote(&format!("{},0", ico.display())),
    );
    run_powershell(&script) && lnk.exists()
}

/// Removes the Start menu shortcut. True when it is gone.
pub fn remove_start_menu_shortcut() -> bool {
    match start_menu_shortcut() {
        Some(lnk) => {
            let _ = std::fs::remove_file(&lnk);
            !lnk.exists()
        }
        None => true,
    }
}

const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PrintCheck";

fn reg(args: &[&str]) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut cmd = Command::new("reg");
    cmd.args(args);
    run_hidden(&mut cmd, std::time::Duration::from_secs(20)) == Some(0)
}

/// Adds PrintCheck to Settings > Apps > Installed apps, for the current user.
pub fn register_uninstall_entry(exe: &Path, ico: &Path, home: &Path, version: &str) -> bool {
    let uninstall = format!("\"{}\" --uninstall", exe.display());
    let size_kb = std::fs::metadata(exe).map(|m| m.len() / 1024).unwrap_or(0).to_string();
    let date = chrono::Local::now().format("%Y%m%d").to_string();
    let strings: [(&str, String); 7] = [
        ("DisplayName", "PrintCheck".into()),
        ("DisplayVersion", version.into()),
        ("Publisher", "PrintCheck".into()),
        ("DisplayIcon", ico.display().to_string()),
        ("InstallLocation", home.display().to_string()),
        ("UninstallString", uninstall),
        ("InstallDate", date),
    ];
    let mut ok = true;
    for (name, value) in &strings {
        ok &= reg(&["add", UNINSTALL_KEY, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]);
    }
    for (name, value) in [("NoModify", "1"), ("NoRepair", "1"), ("EstimatedSize", size_kb.as_str())] {
        ok &= reg(&["add", UNINSTALL_KEY, "/v", name, "/t", "REG_DWORD", "/d", value, "/f"]);
    }
    ok
}

/// Removes the Installed apps entry. True when it is gone.
pub fn remove_uninstall_entry() -> bool {
    if !cfg!(windows) {
        return true;
    }
    reg(&["delete", UNINSTALL_KEY, "/f"]) || !reg(&["query", UNINSTALL_KEY])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_reference() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[cfg(windows)]
    #[test]
    fn powershell_receives_quoted_strings_intact() {
        let s = r"C:\Some Folder\it's here";
        let script = format!("if ({} -eq \"C:\\Some Folder\\it's here\") {{ exit 7 }} else {{ exit 3 }}", ps_quote(s));
        assert_eq!(powershell_code(&script), Some(7));
    }
}
