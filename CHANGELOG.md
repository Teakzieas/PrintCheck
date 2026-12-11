# Changelog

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
- Setup window: install, update and uninstall for the current user without administrator rights. Pins the
  PrintCheck watch folder to Quick access with its own icon, adds a Start menu entry and an Installed-apps entry.
- Overhang slider: highlights every surface steeper than a chosen angle, coloured by whether it has support under it.
- Project logo, used for the program, the watch folder and the setup window.
