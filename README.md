# PrintCheck

A pre-flight checker for sliced Bambu Studio prints.

PrintCheck sits in the Windows system tray and watches one folder. Export a sliced file into that folder
and a window opens that shows what the G-code will really do: where the supports are, what is printed over
thin air, and what every fan, the vent and both nozzles do at each filament change. Close the window and the
G-code is deleted, so the folder is always empty for the next print.

![The PrintCheck window](docs/images/window.jpg)

It was written for a Bambu Lab X2D (dual nozzle) with hand-tuned multi-material profiles, where one forgotten
support, interface or fan setting ruins a long print. It reads plain G-code, so the mapping of commands to
fans can be adapted to other Bambu printers in a text file.

**Status: beta.** Tested with Bambu Studio 02.09 files for the X2D on Windows 11.

## What it checks

| Section | What you see |
|---|---|
| **Model** | A 3D view (rotate, zoom, pan, cut at any layer, view cube) and a top-down map. Model, brim, supports and support interface are colour coded. An overhang slider highlights every surface steeper than the angle you pick, and shows whether it has support under it. Anything printed with nothing underneath it is red. |
| **Cooling and temperature** | One chart, by layer or by print time: part fan, auxiliary fan, exhaust fan, filter fan, air duct state and each nozzle temperature, with the active filament and every filament change marked. |
| **Filament changes** | One row per change: layer, time, from, to, what was printing, and the before and after value of every fan, the duct and both nozzles. |
| **Checklist** | Supports, support interface, brim, filament swaps, overhangs without support, bed contact. Each has evidence, a status and a tick box. |
| **Other cooling changes** | Every fan, duct or temperature change the G-code made without a filament change, grouped. |
| **Unrecognised commands** | Commands near those changes that the mapping does not know. |
| **Ask Claude** | An optional chat about the print. It uses the Claude Code command line already installed and signed in on the machine. No API key. |

If the file has no support material at all, a red banner says so above everything else.

## Install

1. Download `printcheck.exe` from the [latest release](../../releases).
2. Run it once with `--install`, for example from PowerShell in the download folder:

   ```powershell
   .\printcheck.exe --install
   ```

That copies the program to `%LOCALAPPDATA%\PrintCheck`, creates the watch folder, registers it to start when
you log in, and starts it. No administrator rights are needed. A teal tick appears in the system tray.

Windows may show a SmartScreen prompt the first time because the file is not code signed.

## Use

1. Slice the plate in Bambu Studio.
2. Click the arrow next to **Print plate**, choose **Export plate sliced file**, and save into the watch folder:

   ```
   %LOCALAPPDATA%\PrintCheck\Inbox
   ```

   Tray icon > **Copy watch folder path** puts the full path on the clipboard, so you can paste it into the
   save dialog once and pin the folder to Quick access. **Export G-code** (a plain `.gcode` file) works too.
3. The window opens within a couple of seconds. Look through it, tick the checks, close it.

Dropping several files queues them: the next window opens when you close the current one.

## Tray menu

| Item | Does |
|---|---|
| Open watch folder | Opens the folder in Explorer |
| Copy watch folder path | Copies the full path to the clipboard |
| Chat history... | Opens saved chats so an old one can be continued |
| Open settings folder | Opens the folder with `settings.toml` and `mapping.toml` |
| Pause watching | Files stay in the folder until watching is resumed |
| Start at login | Turns the start-up entry on or off |
| Quit PrintCheck | Stops the background program |

## Uninstall

Run `%LOCALAPPDATA%\PrintCheck\uninstall.cmd`, or:

```powershell
& "$env:LOCALAPPDATA\PrintCheck\bin\printcheck.exe" --uninstall
```

This stops the program, removes the start-up entry and deletes the whole `PrintCheck` folder,
including saved chats and settings.

## Documentation

- [User guide](docs/user-guide.md): every part of the window, the checks and their thresholds, the chat panel.
- [Configuration](docs/configuration.md): `settings.toml` and `mapping.toml`.
- [How it works](docs/how-it-works.md): architecture, files, start at login, privacy.
- [G-code notes](docs/gcode-notes.md): what the sample files showed about Bambu G-code.
- [Changelog](CHANGELOG.md)

## Limits

- Windows only for now.
- Verified against X2D files with normal supports (automatic and painted). Tree supports, files with several
  plates in one 3MF and plain `.gcode` exports are handled but were only tested with synthetic or trimmed files.
- The overhang check works on a 1 mm grid. It finds surfaces that start in mid-air. It does not judge
  ordinary sloped overhangs that still rest partly on the layer below.
- It does not check flow rate, first layer settings or nozzle assignment, and it does not talk to the printer
  or to Bambu Studio.

## Build from source

Needs Rust (rustup, `x86_64-pc-windows-gnu` toolchain) and the MinGW-w64 binutils:

```powershell
winget install Rustlang.Rustup
rustup default stable-x86_64-pc-windows-gnu
winget install BrechtSanders.WinLibs.POSIX.UCRT
```

Then, in the project folder:

```powershell
.\build.cmd
cargo test --release
```

The result is `target\release\printcheck.exe`. The tests run against trimmed copies of two real sliced
files in `samples/trimmed/`.
