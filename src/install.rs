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
    println!("Tip: the tray menu has \"Copy watch folder path\" for pinning the folder in Explorer.");
    Ok(())
}

pub fn uninstall() -> Result<()> {
    println!("Removing PrintCheck...");
    winutil::kill_other_instances();
    winutil::set_autostart(&paths::installed_exe(), false);
    let settings = Settings::load();
    let home = paths::app_home();
    let watch = settings.watch_folder.clone();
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
    println!("Start at login: removed");
    println!("Program folder: {} (being removed)", home.display());
    if !watch.starts_with(&home) {
        println!("Watch folder:   {} (removed if it is empty)", watch.display());
    }
    Ok(())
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
