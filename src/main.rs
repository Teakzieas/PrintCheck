#![windows_subsystem = "windows"]

use printcheck::{analysis, install, mapping::Mapping, paths, report, trim, viewer, watcher, winutil};
use std::io::BufReader;
use std::path::PathBuf;

const HELP: &str = "PrintCheck - pre-flight checker for sliced prints

  printcheck                 run in the background (tray icon + folder watcher)
  printcheck --install       install for this user, start at login, start now
  printcheck --uninstall     stop, remove start at login, delete all PrintCheck files
  printcheck --history       open the saved chats
  printcheck --where         print the watch folder and the other locations
  printcheck --view <dir>    open the window for a working folder (used by the watcher)
  printcheck --analyze <file.gcode>      print the analysis summary
  printcheck --trim <in.gcode> <out.gcode>   make a small test copy of a G-code file";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("");
    if !mode.is_empty() && mode != "--view" && mode != "--history" && mode != "--uninstall-finish" {
        winutil::attach_console();
    }
    let result: anyhow::Result<()> = match mode {
        "" => watcher::run(),
        "--view" if args.len() >= 3 => viewer::run_view(PathBuf::from(&args[2])),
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
