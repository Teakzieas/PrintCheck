# How it works

## One program, three roles

`printcheck.exe` (published as `PrintCheck-Setup.exe`) decides what to be when it starts.

**Setup.** Started without arguments from anywhere other than its installed location, it opens the setup
window: install, update or uninstall.

**Watcher.** The installed copy, started without arguments (at login, from the Start menu, or by the setup).
A tray icon and a folder watcher. It does no analysis and uses about 12 MB of memory and no measurable CPU
while idle. For each file that lands in the watch folder it:

1. waits until the file has stopped growing and nothing else has it open,
2. moves it into a new private working folder, so the watch folder is empty again,
3. starts a viewer for it. If a viewer is already open, the file waits in a queue.

**Viewer** (`--view <folder>`). The window. It extracts the G-code, analyses it on a background thread and
shows the result. Because it is a separate process, a crash in the window never takes the watcher down.

## What the installer does

| Step | How |
|---|---|
| Program | Copied to `%LOCALAPPDATA%\PrintCheck\bin\printcheck.exe` |
| Watch folder | `%LOCALAPPDATA%\PrintCheck\PrintCheck` is created |
| Folder icon | `printcheck.ico` is written next to the program, and a hidden `desktop.ini` in the watch folder points at it |
| Quick access pin | Explorer's own "Pin to Quick access" action is invoked on the folder, unless it is already pinned |
| Start menu | A shortcut `PrintCheck.lnk` in the user's Start menu programs folder |
| Installed apps | An entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PrintCheck` |
| Start at login | See below |

Everything is per user. Nothing needs administrator rights and nothing is written outside the user profile
and the user's part of the registry. Uninstalling reverses each step.

## Start at login

Installing adds one value to the current user's start-up list in the registry:

```
HKCU\Software\Microsoft\Windows\CurrentVersion\Run
    PrintCheck = "C:\Users\<you>\AppData\Local\PrintCheck\bin\printcheck.exe"
```

Windows starts every program in that list when you log in, without administrator rights and without a
scheduled task or service. The tray menu item **Start at login** adds or removes that value. It also appears
in Task Manager > Startup apps, where it can be disabled.

A second copy of the watcher that is started while one is running opens the watch folder and exits.

## Folders

Everything lives in `%LOCALAPPDATA%\PrintCheck`:

```
PrintCheck\
  bin\printcheck.exe        the program
  PrintCheck\               the watch folder: export sliced files here (pinned to Quick access)
  printcheck.ico            the icon used for the folder and the shortcuts
  config\settings.toml      settings
  config\mapping.toml       what the G-code commands mean
  work\<date>-<name>\       one folder per print
  printcheck.log            what the watcher did
  uninstall.cmd
```

A working folder holds:

| File | Content | Kept after closing |
|---|---|---|
| `plate_<n>.gcode` | The raw G-code | No |
| `plate_<n>_summary.md` | Readable summary: checklist, filament changes, grouped cooling changes | Yes |
| `plate_<n>_layers.csv` | One row per layer: range of every output, filaments, extrusion per type | Yes |
| `plate_<n>_events.csv` | Every single fan, duct and temperature change with its G-code line | Yes |
| `plate_<n>_filament_changes.csv` | One row per filament change | Yes |
| `plate_<n>_overhangs.csv` | Every area printed over nothing | Yes |
| `plate_<n>_settings.txt` | All slicer settings from the file | Yes |
| `print.json`, `chats.json` | Name, date, tick boxes, saved chats | Yes |

The newest 30 working folders are kept (`keep_prints`). If a viewer crashes, the watcher deletes the
leftover G-code the next time it starts or the next time a window closes.

## Analysis

The G-code is read once, line by line, and never held in memory. A 75 MB file with 2.8 million lines takes
under a second. While reading, the parser tracks:

- the layer, the extrusion type and the labelled object,
- the active filament and every change of it,
- the value of each fan, the duct and each nozzle, as described by `mapping.toml`,
- net extrusion per type, filament, layer and object,
- a 1 mm occupancy grid of the layer for the model view and the overhang check.

For the overhang check, the outer wall loops of each layer are filled to get its solid area. A model cell of
the next layer that has no solid and no support within 1 mm below it is unsupported. Connected cells form an
area, and "reach" is how far the area extends from anything underneath.

## The chat

Each message starts one `claude -p` process in the print's working folder and streams its JSON output into
the panel. It is run with:

- only the Read, Grep and Glob tools, and a permission mode that refuses anything else,
- no MCP servers, plugins, hooks, skills or project instructions,
- `ANTHROPIC_API_KEY` and similar variables removed from its environment, so it always uses the signed-in
  subscription and never API billing,
- `--resume <session id>` to continue a conversation.

The context is given as files, not pasted into the prompt: the summary and tables above, plus the raw G-code
while the window is open.

## Privacy

PrintCheck makes no network connections of its own and collects nothing. The only data that leaves the
computer is what you send through the chat panel, which goes through your own Claude Code installation.

## Command line

```
printcheck                     setup window, or the watcher when it is the installed copy
printcheck --setup             open the setup window
printcheck --watch             run the watcher (tray icon + folder watcher)
printcheck --install           install with the default options, no window
printcheck --uninstall         stop, undo every install step, delete all PrintCheck files
printcheck --where             print the watch folder and the other locations
printcheck --history           open the saved chats
printcheck --analyze f.gcode   print the analysis summary of a G-code file
printcheck --trim in out       make a small test copy of a G-code file
```

## Source layout

| File | Purpose |
|---|---|
| `src/analysis.rs` | streaming G-code parser |
| `src/geometry.rs` | per-layer grids: unsupported areas, bed contact |
| `src/checks.rs` | checklist logic and grouping of cooling changes |
| `src/report.rs` | summary and CSV files written for each print |
| `src/source.rs` | `.gcode` and `.gcode.3mf` input |
| `src/mapping.rs`, `src/default_mapping.toml` | the command mapping |
| `src/watcher.rs` | tray icon and folder watcher |
| `src/job.rs` | working folders, saved chats, clean-up and retention |
| `src/viewer.rs`, `timeline.rs`, `geomap.rs`, `view3d.rs`, `theme.rs` | the print window |
| `src/chat.rs`, `chat_ui.rs` | the Claude Code child process and the chat panel |
| `src/setup_ui.rs`, `install.rs`, `winutil.rs` | setup window, install and uninstall steps, Windows helpers |
| `src/icon.rs`, `build.rs` | the logo, drawn in code, and embedding it in the executable |
| `tests/parser.rs` | parser tests against the trimmed samples |
| `src/cases.rs`, `tests/showcase.rs` | demonstration files with a known mistake, and tests that the checklist catches each one |
| `src/demo.rs` | scripted fly-through of the window (`--view <dir> --demo [full\|alert] [--record out.mp4]`), used for the showcase video |
| `showcase/` | scripts that record and cut the video |
