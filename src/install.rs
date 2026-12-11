//! Install and uninstall for the current user. No admin rights needed.

use crate::{mapping::Mapping, paths, paths::Settings, winutil};
use anyhow::{Context, Result};
use std::path::Path;
use std::process::Command;

/// What the install does besides copying the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallOptions {
    pub autostart: bool,
    pub pin_folder: bool,
    pub start_menu: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        InstallOptions { autostart: true, pin_folder: true, start_menu: true }
    }
}

const FOLDER_TIP: &str = "Export sliced files here. PrintCheck opens them automatically.";

/// The `--install` command: everything on, results printed.
pub fn install() -> Result<()> {
    println!("Installing PrintCheck for this user...");
    for line in install_with(&InstallOptions::default())? {
        println!("{line}");
    }
    println!("PrintCheck is running. Look for the teal tick icon in the system tray.");
    Ok(())
}

/// Installs (or updates) PrintCheck for the current user and starts it.
/// Returns one readable line per step. Only a failure to put the program in
/// place is an error; everything after that is reported as a line.
pub fn install_with(opts: &InstallOptions) -> Result<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    let me = std::env::current_exe()?;
    let target = paths::installed_exe();
    let home = paths::app_home();
    winutil::kill_other_instances();

    // The program.
    std::fs::create_dir_all(paths::bin_dir()).with_context(|| format!("cannot create {}", paths::bin_dir().display()))?;
    let same = target.exists() && {
        let a = std::fs::canonicalize(&me).unwrap_or_else(|_| me.clone());
        let b = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
        paths::same_path(&a, &b)
    };
    if !same {
        std::fs::copy(&me, &target).with_context(|| format!("cannot copy the program to {}", target.display()))?;
    }
    lines.push(format!("Program: {}", target.display()));

    // Settings, mapping, and the move away from older default watch folders.
    let mut settings = Settings::load();
    let new_watch = paths::default_watch_folder();
    let mut old_watch = None;
    if paths::old_default_watch_folders().iter().any(|old| paths::same_path(old, &settings.watch_folder)) {
        old_watch = Some(settings.watch_folder.clone());
        settings.watch_folder = new_watch.clone();
    }
    settings.save();
    Mapping::load_or_create(&paths::mapping_file());
    let watch = settings.watch_folder.clone();
    if let Err(e) = std::fs::create_dir_all(&watch) {
        lines.push(format!("Watch folder: could not create {} ({e})", watch.display()));
    }
    let _ = std::fs::create_dir_all(paths::work_dir());
    if let Some(old) = old_watch {
        // Not recursive: only goes away when nothing is left in it.
        if std::fs::remove_dir(&old).is_ok() {
            lines.push(format!("Old watch folder removed: {}", old.display()));
        } else if old.exists() {
            lines.push(format!("Old watch folder kept (not empty): {}", old.display()));
        }
    }
    lines.push(format!("Watch folder: {}", watch.display()));

    // Icon file and the folder's own icon.
    let ico = paths::icon_file();
    let have_icon = match std::fs::write(&ico, crate::icon::ico_bytes()) {
        Ok(()) => true,
        Err(e) => {
            lines.push(format!("Icon file: could not be written ({e})"));
            ico.exists()
        }
    };
    if have_icon && watch.is_dir() {
        match write_folder_icon(&watch, &ico) {
            Ok(()) => lines.push("Folder icon: set".into()),
            Err(e) => lines.push(format!("Folder icon: not set ({e})")),
        }
    }

    // Uninstall script.
    let uninstall_cmd = home.join("uninstall.cmd");
    match std::fs::write(&uninstall_cmd, format!("@echo off\r\n\"{}\" --uninstall\r\necho PrintCheck has been removed.\r\npause\r\n", target.display())) {
        Ok(()) => {}
        Err(e) => lines.push(format!("Uninstall script: could not be written ({e})")),
    }

    // Start at login.
    if opts.autostart {
        lines.push(if winutil::set_autostart(&target, true) { "Start at login: on".into() } else { "Start at login: could not be set".into() });
    } else {
        winutil::set_autostart(&target, false);
        lines.push("Start at login: off".into());
    }

    // Quick access.
    if opts.pin_folder {
        if watch.is_dir() {
            lines.push(match winutil::pin_to_quick_access(&watch) {
                Ok(true) => "Quick access: folder pinned".into(),
                Ok(false) => "Quick access: folder was already pinned".into(),
                Err(e) => format!("Quick access: could not pin the folder ({e})"),
            });
        } else {
            lines.push("Quick access: not pinned, the watch folder is missing".into());
        }
    }

    // Start menu.
    if opts.start_menu {
        lines.push(if winutil::create_start_menu_shortcut(&target, &ico) { "Start menu: shortcut added".into() } else { "Start menu: shortcut could not be created".into() });
    } else if winutil::start_menu_shortcut().map(|p| p.exists()).unwrap_or(false) {
        winutil::remove_start_menu_shortcut();
        lines.push("Start menu: shortcut removed".into());
    }

    // Settings > Apps > Installed apps.
    lines.push(if winutil::register_uninstall_entry(&target, &ico, &home, env!("CARGO_PKG_VERSION")) {
        "Installed apps: listed, uninstall from there or with uninstall.cmd".into()
    } else {
        "Installed apps: entry could not be added".into()
    });

    // Start the installed copy; with no arguments it runs as the watcher.
    let mut start = Command::new(&target);
    if let Some(dir) = target.parent() {
        start.current_dir(dir);
    }
    match start.spawn() {
        Ok(_) => lines.push("PrintCheck is running in the system tray".into()),
        Err(e) => lines.push(format!("PrintCheck could not be started now ({e}); it starts at the next login")),
    }
    paths::log(&format!("installed {} (watch folder {})", env!("CARGO_PKG_VERSION"), watch.display()));
    Ok(lines)
}

/// Gives the watch folder the PrintCheck icon and a tooltip through desktop.ini.
fn write_folder_icon(folder: &Path, ico: &Path) -> std::result::Result<(), String> {
    let ini = folder.join("desktop.ini");
    if ini.exists() {
        // An earlier desktop.ini is hidden, system and maybe read-only; it cannot be overwritten like that.
        winutil::attrib(&["-s", "-h", "-r"], &ini, &[]);
    }
    let text = format!("[.ShellClassInfo]\r\nIconResource={},0\r\nInfoTip={FOLDER_TIP}\r\n", ico.display());
    // UTF-16 with a byte order mark, so paths with any characters survive.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(|u| u.to_le_bytes()));
    std::fs::write(&ini, bytes).map_err(|e| format!("cannot write desktop.ini: {e}"))?;
    if cfg!(windows) {
        if !winutil::attrib(&["+s", "+h"], &ini, &[]) {
            return Err("cannot hide desktop.ini".into());
        }
        // Explorer only reads desktop.ini in a folder marked read-only (or system).
        if !winutil::attrib(&["+r"], folder, &[]) {
            return Err("cannot mark the folder".into());
        }
    }
    Ok(())
}

/// The `--uninstall` command: results printed.
pub fn uninstall() -> Result<()> {
    println!("Removing PrintCheck...");
    for line in uninstall_report()? {
        println!("{line}");
    }
    Ok(())
}

/// Stops PrintCheck, undoes everything the install did and hands the deletion
/// of the program folder to a temporary helper. Returns one line per step.
pub fn uninstall_report() -> Result<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    winutil::kill_other_instances();
    winutil::set_autostart(&paths::installed_exe(), false);
    lines.push("Start at login: removed".into());
    let settings = Settings::load();
    let home = paths::app_home();
    let watch = settings.watch_folder.clone();

    match winutil::unpin_from_quick_access(&watch) {
        Ok(true) => lines.push("Quick access: folder unpinned".into()),
        Ok(false) => {}
        Err(e) => lines.push(format!("Quick access: could not unpin the folder ({e})")),
    }
    if winutil::start_menu_shortcut().map(|p| p.exists()).unwrap_or(false) {
        lines.push(if winutil::remove_start_menu_shortcut() { "Start menu: shortcut removed".into() } else { "Start menu: shortcut could not be removed".into() });
    }
    lines.push(if winutil::remove_uninstall_entry() { "Installed apps: entry removed".into() } else { "Installed apps: entry could not be removed".into() });

    // Read-only, system and hidden files (desktop.ini, the marked folder) would stop the deletion.
    if home.is_dir() {
        winutil::attrib(&["-r", "-s", "-h"], &home.join("*"), &["/s", "/d"]);
    }
    if !watch.starts_with(&home) && watch.is_dir() {
        winutil::attrib(&["-r"], &watch, &[]);
        let ini = watch.join("desktop.ini");
        if ini.exists() {
            winutil::attrib(&["-s", "-h", "-r"], &ini, &[]);
            let _ = std::fs::remove_file(&ini);
        }
    }

    // A running program cannot delete its own file. A temporary copy of it
    // does the removal as soon as this one has exited.
    let helper = std::env::temp_dir().join(format!("printcheck-uninstall-{}.exe", std::process::id()));
    std::fs::copy(std::env::current_exe()?, &helper).context("cannot prepare the uninstall helper")?;
    let mut cmd = Command::new(&helper);
    cmd.arg("--uninstall-finish").arg(&home).arg(&watch).current_dir(std::env::temp_dir());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().context("cannot start the uninstall helper")?;
    lines.push(format!("Program folder: {} (being removed)", home.display()));
    if !watch.starts_with(&home) {
        lines.push(format!("Watch folder: {} (removed if it is empty)", watch.display()));
    }
    Ok(lines)
}

/// Second half of the uninstall, run from a temporary copy of the program.
pub fn uninstall_finish(home: &std::path::Path, watch: &std::path::Path) -> Result<()> {
    // Only ever remove a folder that really is a PrintCheck install.
    let looks_right = home.components().count() >= 3 && (home.join("bin").exists() || home.join("config").exists() || home.join("uninstall.cmd").exists());
    if looks_right {
        for _ in 0..60 {
            let _ = std::fs::remove_dir_all(home);
            if !home.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    if !watch.starts_with(home) {
        // Not recursive: only goes away when it is empty.
        let _ = std::fs::remove_dir(watch);
    }
    // Remove this temporary copy a little later; nothing else depends on when that happens.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(me) = std::env::current_exe() {
            let mut cmd = Command::new("cmd");
            cmd.raw_arg(format!("/c ping -n 4 127.0.0.1 >nul & del /q \"{}\"", me.display()));
            cmd.creation_flags(0x0800_0000);
            cmd.current_dir(std::env::temp_dir());
            let _ = cmd.spawn();
        }
    }
    Ok(())
}
