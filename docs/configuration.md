# Configuration

Both files are in `%LOCALAPPDATA%\PrintCheck\config\` (tray icon > **Open settings folder**).
Deleting a file restores its defaults the next time PrintCheck starts.

## settings.toml

Restart PrintCheck after editing (tray icon > Quit, then start it again from
`%LOCALAPPDATA%\PrintCheck\bin\printcheck.exe`).

| Key | Default | Meaning |
|---|---|---|
| `watch_folder` | `%LOCALAPPDATA%\PrintCheck\Inbox` | Folder that is watched for exported files |
| `keep_prints` | `30` | How many past prints (analysis and chats, never the G-code) are kept |
| `default_model` | `"haiku"` | Model for a new chat |
| `models` | `["haiku", "sonnet", "opus"]` | Models offered in the chat dropdown. Any name `claude --model` accepts. |
| `claude_path` | `""` | Full path to the `claude` command. Empty means find it automatically. |
| `stable_seconds` | `1.5` | A new file must be unchanged this long before it is picked up |

Only `.gcode` and `.3mf` files are taken from the watch folder. Other files are left alone.

## mapping.toml

This file says what the G-code means. It is read every time a file is analysed, so an edit applies to the
next file you drop. If the file cannot be parsed, the built-in mapping is used and the window says so.

### `[markers]`

Comment lines and commands that structure the file. Each is matched as a prefix of the trimmed line.

| Key | Default | Marks |
|---|---|---|
| `layer_change` | `; CHANGE_LAYER` | Start of a layer |
| `z_height` | `; Z_HEIGHT:` | Height of the layer |
| `feature` | `; FEATURE:` | Extrusion type that follows |
| `object_start`, `object_stop` | `; start printing object, unique label id:` ... | Object labels |
| `print_start`, `print_end` | `; MACHINE_START_GCODE_END`, `; MACHINE_END_GCODE_START` | Where the print itself begins and ends |
| `initial_filament` | `;VT` | Comment naming the first filament |
| `change_begin`, `change_end` | `M620`, `M621` | Commands that wrap a filament change |

### `[[fan]]`

One block per fan.

```toml
[[fan]]
key = "aux"             # short name, used in the data files
label = "Auxiliary fan" # shown in the window
command = "M106"
index = 2               # the P parameter
max_value = 255         # S value that means 100 %
```

Add `default = true` to the fan that is meant when the command has no `P` parameter.
A fan index that appears in a file but not here is listed under unrecognised commands.

### `[[duct]]`

A command whose parameter selects a state, such as the air duct.

```toml
[[duct]]
key = "duct"
label = "Air duct / vent"
command = "M145"
param = "P"
[duct.states]
0 = "open (cooling mode)"
1 = "closed (heating mode)"
```

### `[temperature]`

```toml
[temperature]
commands = ["M104", "M109"]
tool_param = "physical_nozzle"
```

`tool_param` says what the `T` parameter of these commands refers to: `"physical_nozzle"` or `"filament"`.
On the X2D it is the physical nozzle, which is not the same number as the filament.
See [G-code notes](gcode-notes.md).

### `[features]`

Maps each `; FEATURE:` name to a group: `model`, `support`, `interface`, `brim`, `skirt`, `tower` or `custom`.
A name that is not listed is counted as model and reported in the checklist.

### `[geometry]`

The extrusion types the overhang map relies on: `outer_wall` (these loops are filled to get the solid area of
a layer), `overhang_wall` and `bridge`.

### `[commands]`

Known commands with a short description. Anything not listed that appears inside a filament change or next
to a fan, duct or temperature change shows up under unrecognised commands.

```toml
[commands]
"M620.10" = "filament change parameters"
```

## Adapting to another printer

1. Drop a sliced file and look at the unrecognised commands and at the chart.
2. If a fan is missing or mislabelled, find its `M106 P<n>` lines in the G-code and add or edit a `[[fan]]` block.
3. If nozzle temperatures look swapped, change `tool_param`.
4. If an extrusion type is reported as not in the mapping, add it to `[features]`.
