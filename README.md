# PrintCheck

A pre-flight checker for sliced Bambu Studio prints. It sits in the system tray and watches one folder.
Export a sliced file into that folder and a window opens with:

- a checklist: supports, support interface, brim, filament swaps, overhangs printed over nothing, bed contact
- a 3D view and a top-down map of the plate showing model, supports, interface and unsupported areas
- a timeline of every fan, the air duct and both nozzle temperatures, by layer or by print time
- a table of every filament change with before and after values
- every cooling change the G-code made on its own, grouped
- commands near those changes that are not in the mapping
- a chat panel that asks Claude about the print through the Claude Code already installed on the machine

Closing the window deletes the G-code. The watch folder is always empty again.

## Using it

1. In Bambu Studio, slice the plate.
2. Arrow next to "Print plate" > "Export plate sliced file" (or File > Export > Export plate sliced file) and save into the watch folder.
   "Export G-code" (a plain `.gcode`) works as well.
3. Look through the window, tick the checks, close it.

## Files

| What | Where |
|---|---|
| Program | `%LOCALAPPDATA%\PrintCheck\bin\printcheck.exe` |
| Settings | `%LOCALAPPDATA%\PrintCheck\config\settings.toml` |
| Command mapping | `%LOCALAPPDATA%\PrintCheck\config\mapping.toml` |
| Working folders (analysis and chats of the last 30 prints) | `%LOCALAPPDATA%\PrintCheck\work\` |
| Log | `%LOCALAPPDATA%\PrintCheck\printcheck.log` |
| Watch folder | `Desktop\PrintCheck Inbox` (change `watch_folder` in settings.toml) |

`mapping.toml` says which G-code command drives which fan, what toggles the duct, how nozzle temperature
commands address the nozzles, and which extrusion types count as support, interface, brim and so on.
Edit it and drop the next file; delete it to get the defaults back. `docs/gcode-notes.md` records how it was derived.

## Commands

```
printcheck                run in the background (tray icon + watcher)
printcheck --install      copy to the program folder, start at login, start now
printcheck --uninstall    stop, remove start at login, delete all PrintCheck files
printcheck --history      open the saved chats
printcheck --analyze f.gcode       print the analysis of a G-code file
printcheck --trim in.gcode out.gcode   make a small test copy of a G-code file
```

Uninstall: run `%LOCALAPPDATA%\PrintCheck\uninstall.cmd`, or `printcheck.exe --uninstall`.

## Building

Needs Rust (rustup, `x86_64-pc-windows-gnu` toolchain) and the MinGW-w64 binutils
(`winget install BrechtSanders.WinLibs.POSIX.UCRT`). Then:

```
build.cmd
cargo test --release
```

The tests run against trimmed copies of two real sliced files in `samples/trimmed/`.

## Layout

| File | Purpose |
|---|---|
| `src/analysis.rs` | streaming G-code parser |
| `src/geometry.rs` | per-layer grids: unsupported areas, bed contact |
| `src/checks.rs` | checklist logic |
| `src/report.rs` | summary and CSV files written for each print |
| `src/source.rs` | `.gcode` and `.gcode.3mf` input |
| `src/watcher.rs` | tray icon and folder watcher |
| `src/viewer.rs`, `timeline.rs`, `geomap.rs`, `view3d.rs` | the window |
| `src/chat.rs`, `chat_ui.rs` | Claude Code child process and the chat panel |
| `src/job.rs` | working folders, saved chats, clean-up and retention |
| `src/install.rs` | install and uninstall |
