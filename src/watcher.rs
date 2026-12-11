//! The background part: a tray icon and a folder watcher. It does no analysis
//! itself. For every file that lands in the watch folder it moves the file
//! into a private working folder and starts a viewer process for it.

use crate::{job, mapping::Mapping, paths, paths::Settings, winutil};
use anyhow::{Context, Result};
use notify::{RecursiveMode, Watcher};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

fn single_instance_lock() -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(paths::app_home().join("watcher.lock")).ok()
}

/// True when nothing else has the file open, i.e. the slicer has finished writing it.
fn can_open_exclusively(p: &Path) -> bool {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(p).is_ok()
}

struct Candidate {
    size: u64,
    since: Instant,
}

pub fn run() -> Result<()> {
    std::fs::create_dir_all(paths::app_home())?;
    // A watcher that was just stopped (by an update) can hold the lock for a moment longer.
    let mut lock = single_instance_lock();
    for _ in 0..8 {
        if lock.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        lock = single_instance_lock();
    }
    let _lock = match lock {
        Some(l) => l,
        None => {
            // Started again (e.g. from the Start menu) while running: show the folder instead.
            paths::log("watcher: another instance is already running, opening the watch folder");
            winutil::open_folder(&Settings::load().watch_folder);
            return Ok(());
        }
    };
    let settings = Settings::load();
    let (_, map_err) = Mapping::load_or_create(&paths::mapping_file());
    if let Some(e) = map_err {
        paths::log(&format!("mapping.toml problem: {e}"));
    }
    let watch = settings.watch_folder.clone();
    std::fs::create_dir_all(&watch).with_context(|| format!("cannot create the watch folder {}", watch.display()))?;
    std::fs::create_dir_all(paths::work_dir())?;
    paths::log(&format!("watcher started, watching {}", watch.display()));
    job::cleanup(settings.keep_prints, &[]);

    // Folder notifications only set a flag; the scan below does the work.
    let (tx, rx) = channel();
    let mut fs_watcher = notify::recommended_watcher(move |_res| {
        let _ = tx.send(());
    })
    .ok();
    if let Some(w) = fs_watcher.as_mut() {
        if let Err(e) = w.watch(&watch, RecursiveMode::NonRecursive) {
            paths::log(&format!("folder notifications unavailable ({e}); falling back to polling"));
        }
    }

    // Tray icon and menu.
    let menu = Menu::new();
    // Start at login always points at the installed copy, which runs as the
    // watcher without arguments. A copy that is not installed cannot offer it.
    let login_exe = paths::installed_exe();
    let m_open = MenuItem::new("Open watch folder", true, None);
    let m_pause = CheckMenuItem::new("Pause watching", true, false, None);
    let m_auto = CheckMenuItem::new("Start at login", login_exe.exists(), winutil::autostart_enabled(), None);
    let m_quit = MenuItem::new("Quit PrintCheck", true, None);
    menu.append_items(&[
        &m_open,
        &PredefinedMenuItem::separator(),
        &m_pause,
        &m_auto,
        &PredefinedMenuItem::separator(),
        &m_quit,
    ])
    .map_err(|e| anyhow::anyhow!("menu: {e}"))?;
    let icon = Icon::from_rgba(winutil::icon_rgba(32), 32, 32).map_err(|e| anyhow::anyhow!("icon: {e}"))?;
    let tooltip = |paused: bool| format!("PrintCheck{}\nExport sliced files to: {}", if paused { " (paused)" } else { "" }, watch.display());
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(tooltip(false))
        .with_icon(icon)
        .build()
        .map_err(|e| anyhow::anyhow!("tray icon: {e}"))?;

    let exe = std::env::current_exe()?;
    let stable = Duration::from_secs_f64(settings.stable_seconds.max(0.2));
    let mut candidates: HashMap<PathBuf, Candidate> = HashMap::new();
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    let mut viewer: Option<(Child, PathBuf)> = None;
    let mut paused = false;
    let mut dirty = true; // files that were already there at startup
    let mut last_scan = Instant::now() - Duration::from_secs(60);

    loop {
        let busy = !candidates.is_empty() || !queue.is_empty() || viewer.is_some() || dirty;
        winutil::pump_messages(if busy { 300 } else { 2000 });

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == m_open.id() {
                winutil::open_folder(&watch);
            } else if ev.id == m_pause.id() {
                paused = m_pause.is_checked();
                let _ = tray.set_tooltip(Some(tooltip(paused)));
                dirty = true;
                paths::log(if paused { "watching paused" } else { "watching resumed" });
            } else if ev.id == m_auto.id() {
                let want = m_auto.is_checked();
                winutil::set_autostart(&login_exe, want);
                m_auto.set_checked(winutil::autostart_enabled());
            } else if ev.id == m_quit.id() {
                paths::log("watcher: quit from tray menu");
                return Ok(());
            }
        }

        while rx.try_recv().is_ok() {
            dirty = true;
        }

        // Scan: on a notification, while files are settling, and every few seconds as a safety net.
        if !paused && (dirty || !candidates.is_empty() || last_scan.elapsed() > Duration::from_secs(5)) {
            dirty = false;
            last_scan = Instant::now();
            let mut seen: Vec<PathBuf> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&watch) {
                for e in rd.flatten() {
                    let p = e.path();
                    if !p.is_file() || !paths::is_gcode_file(&p) {
                        continue;
                    }
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    seen.push(p.clone());
                    let c = candidates.entry(p.clone()).or_insert(Candidate { size, since: Instant::now() });
                    if c.size != size {
                        c.size = size;
                        c.since = Instant::now();
                        continue;
                    }
                    if size > 0 && c.since.elapsed() >= stable && can_open_exclusively(&p) {
                        match job::create_job(&p) {
                            Ok(dir) => {
                                paths::log(&format!("picked up {} -> {}", p.display(), dir.display()));
                                queue.push_back(dir);
                                candidates.remove(&p);
                            }
                            Err(e) => paths::log(&format!("could not take {}: {e:#}", p.display())),
                        }
                    }
                }
            }
            candidates.retain(|p, _| seen.contains(p));
        }

        // One viewer at a time; the rest wait in the queue.
        if let Some((child, dir)) = viewer.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                paths::log(&format!("viewer for {} closed ({status})", dir.display()));
                job::remove_raw(dir);
                viewer = None;
                let skip: Vec<PathBuf> = queue.iter().cloned().collect();
                job::cleanup(settings.keep_prints, &skip);
            }
        }
        if viewer.is_none() {
            if let Some(dir) = queue.pop_front() {
                match Command::new(&exe).arg("--view").arg(&dir).spawn() {
                    Ok(child) => viewer = Some((child, dir)),
                    Err(e) => {
                        paths::log(&format!("could not start the viewer: {e}"));
                        job::remove_raw(&dir);
                    }
                }
            }
        }
    }
}
