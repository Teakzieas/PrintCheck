# Changelog

## beta 0.2

- Setup window: double-click `PrintCheck-Setup.exe` to install, update or uninstall. Adds a Start menu entry and
  an entry under Settings > Apps > Installed apps.
- The watch folder is now `%LOCALAPPDATA%\PrintCheck\PrintCheck`, has its own icon and is pinned to Quick access.
  An existing install is moved over automatically.
- Overhang slider: highlights every surface steeper than a chosen angle, coloured by whether it has support under it.
- Project logo, used for the program, the tray, the watch folder and the setup window.
- Tray menu reduced to: open watch folder, pause watching, start at login, quit.
- Uninstall removes everything reliably, including the Quick access pin.

## beta 0.1

First public build.

- Tray watcher: picks up `.gcode` and `.gcode.3mf` files from the watch folder, queues several, cleans up after a crash.
- Model view: 3D view with rotate, zoom, pan, view cube and cut-at-layer, plus a top-down map. Shows model, brim,
  supports, support interface and areas printed over nothing.
- Cooling and temperature timeline by layer or print time, with per-layer ranges and exact changes when zoomed in.
- Filament change table with before and after values of every fan, the duct and both nozzles.
- Checklist: supports, support interface, brim, filament swaps, overhangs without support, bed contact.
- Grouped list of cooling changes the G-code makes on its own, and of unrecognised commands.
- Chat panel that uses the installed Claude Code: model switch, reset, saved history, read-only access.
- Command mapping in `mapping.toml`, generated from Bambu Lab X2D files.
- Install, start at login and uninstall for the current user without administrator rights.
