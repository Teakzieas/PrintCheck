#![windows_subsystem = "windows"]

use printcheck::{analysis, install, mapping::Mapping, paths, report, setup_ui, trim, viewer, watcher, winutil};
use std::io::BufReader;
use std::path::PathBuf;

const HELP: &str = "PrintCheck - pre-flight checker for sliced prints

  printcheck                 the installed copy runs in the background (tray icon + folder watcher);
                             any other copy opens the setup window
  printcheck --setup         open the setup window (install, update, uninstall)
  printcheck --watch         run in the background (tray icon + folder watcher)
  printcheck --install       install for this user with all options, start now
  printcheck --uninstall     stop, undo the install, delete all PrintCheck files
  printcheck --history       open the saved chats
  printcheck --where         print the watch folder and the other locations
  printcheck --view <dir>    open the window for a working folder (used by the watcher)
  printcheck --analyze <file.gcode>      print the analysis summary
  printcheck --trim <in.gcode> <out.gcode>   make a small test copy of a G-code file";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("");
    const GUI_MODES: [&str; 6] = ["", "--watch", "--setup", "--view", "--history", "--uninstall-finish"];
    if !GUI_MODES.contains(&mode) {
        winutil::attach_console();
    }
    let result: anyhow::Result<()> = match mode {
        // The installed copy (started at login or from the Start menu) is the
        // watcher; a downloaded copy that is double-clicked is the installer.
        "" if paths::running_installed_exe() => watcher::run(),
        "" => setup_ui::run(),
        "--watch" => watcher::run(),
        "--setup" => setup_ui::run(),
        "--view" if args.len() >= 3 => {
            // Optional: --demo [full|alert] plays a scripted fly-through.
            let demo = args.iter().position(|a| a == "--demo").map(|i| printcheck::demo::Script::parse(args.get(i + 1).map(|s| s.as_str()).unwrap_or("full")));
            // Optional: --record <file.mp4> writes the fly-through to a video file.
            let record = args.iter().position(|a| a == "--record").and_then(|i| args.get(i + 1)).map(PathBuf::from);
            viewer::run_view(PathBuf::from(&args[2]), demo, record)
        }
        "--history" => viewer::run_history(),
        "--install" => install::install(),
        "--where" => {
            let s = paths::Settings::load();
            println!("Watch folder:   {}", s.watch_folder.display());
            println!("Program:        {}", paths::installed_exe().display());
            println!("Settings:       {}", paths::config_dir().display());
            println!("Working files:  {}", paths::work_dir().display());
            Ok(())
        }
        "--uninstall" => install::uninstall(),
        "--uninstall-finish" if args.len() >= 4 => install::uninstall_finish(&PathBuf::from(&args[2]), &PathBuf::from(&args[3])),
        "--analyze" if args.len() >= 3 => (|| {
            let t = std::time::Instant::now();
            let f = std::fs::File::open(&args[2])?;
            let (map, _) = if paths::mapping_file().exists() { Mapping::load_or_create(&paths::mapping_file()) } else { (Mapping::builtin(), None) };
            let a = analysis::analyze(BufReader::with_capacity(1 << 20, f), &map, Default::default())?;
            eprintln!("parsed {} lines in {:?}", a.line_count, t.elapsed());
            print!("{}", report::summary(&a));
            Ok(())
        })(),
        "--make-case" if args.len() >= 4 => (|| {
            let out = PathBuf::from(&args[args.len() - 1]);
            match args[2].as_str() {
                "no-supports" if args.len() >= 5 => println!("removed {} support moves", printcheck::cases::strip_supports(&PathBuf::from(&args[3]), &out)?),
                "interface" if args.len() >= 5 => println!("removed {} filament switches", printcheck::cases::interface_in_model_filament(&PathBuf::from(&args[3]), &out)?),
                "tall-wall" => std::fs::write(&out, printcheck::cases::tall_thin_wall())?,
                other => println!("unknown case '{other}'. Use: no-supports <in> <out>, interface <in> <out>, tall-wall <out>"),
            }
            Ok(())
        })(),
        "--trim" if args.len() >= 4 => (|| {
            let (total, kept) = trim::trim_file(&PathBuf::from(&args[2]), &PathBuf::from(&args[3]), 2)?;
            println!("kept {kept} of {total} lines");
            Ok(())
        })(),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = result {
        paths::log(&format!("error in mode '{mode}': {e:#}"));
        eprintln!("PrintCheck: {e:#}");
        std::process::exit(1);
    }
}
