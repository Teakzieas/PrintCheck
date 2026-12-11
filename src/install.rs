//! Install and uninstall for the current user. No admin rights needed.

use crate::{mapping::Mapping, paths, paths::Settings, winutil};
use anyhow::{Context, Result};
use std::process::Command;

pub fn install() -> Result<()> {
    let me = std::env::current_exe()?;
    let target = paths::installed_exe();
    println!("Installing PrintCheck for this user...");
    winutil::kill_other_instances();
    std::fs::create_dir_all(paths::bin_dir())?;
    if me != target {
        std::fs::copy(&me, &target).with_context(|| format!("cannot copy the program to {}", target.display()))?;
    }
    let settings = Settings::load();
    settings.save();
    Mapping::load_or_create(&paths::mapping_file());
    std::fs::create_dir_all(&settings.watch_folder)?;
    std::fs::create_dir_all(paths::work_dir())?;
    let uninstall = paths::app_home().join("uninstall.cmd");
    std::fs::write(&uninstall, format!("@echo off\r\n\"{}\" --uninstall\r\necho PrintCheck has been removed.\r\npause\r\n", target.display()))?;
    let auto = winutil::set_autostart(&target, true);
    Command::new(&target).spawn().context("cannot start PrintCheck")?;
    println!("Program:        {}", target.display());
    println!("Watch folder:   {}", settings.watch_folder.display());
    println!("Settings:       {}", paths::config_dir().display());
    println!("Working files:  {}", paths::work_dir().display());
    println!("Start at login: {}", if auto { "on" } else { "could not be set" });
    println!("Uninstall:      {}", uninstall.display());
    println!("PrintCheck is running. Look for the teal tick icon in the system tray.");
    Ok(())
}

pub fn uninstall() -> Result<()> {
    println!("Removing PrintCheck...");
    winutil::kill_other_instances();
    winutil::set_autostart(&paths::installed_exe(), false);
    let settings = Settings::load();
    // The watch folder is only removed when it is empty.
    let removed_watch = std::fs::remove_dir(&settings.watch_folder).is_ok();
    let home = paths::app_home();
    let _ = std::fs::remove_dir_all(paths::work_dir());
    let _ = std::fs::remove_dir_all(paths::config_dir());
    let _ = std::fs::remove_file(paths::log_file());
    // This program cannot delete itself while it runs: a hidden helper removes
    // the folder a moment after it has exited.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The command line is handed to cmd exactly as written (cmd has its own quoting rules).
        // The second rmdir has no /s: it only removes the watch folder if it is empty.
        let script = format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\" & rmdir \"{}\"", home.display(), settings.watch_folder.display());
        let mut cmd = Command::new("cmd");
        cmd.raw_arg(script);
        cmd.creation_flags(0x0800_0000);
        cmd.current_dir(std::env::temp_dir());
        let _ = cmd.spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::fs::remove_dir_all(&home);
    }
    println!("Start at login: removed");
    println!("Program folder: {} (removed)", home.display());
    let has_files = std::fs::read_dir(&settings.watch_folder).map(|mut d| d.next().is_some()).unwrap_or(false);
    if removed_watch || !has_files {
        println!("Watch folder:   {} (removed)", settings.watch_folder.display());
    } else {
        println!("Watch folder:   {} (kept, it still has files in it)", settings.watch_folder.display());
    }
    Ok(())
}
