# User guide

## The header

The top of the window shows the file name, printer, printer preset, layer count, estimated time, plate number
and the filaments in use. Below that is one pill per check with its verdict, so the result of the whole
checklist is visible without scrolling:

- green: fine
- amber: needs a look
- red: missing

If a 3MF contains more than one sliced plate, buttons for each plate appear next to the file name.

A red banner above everything means a check came out as "missing", for example no support material anywhere
in the file.

## Model

### 3D view

| Action | Result |
|---|---|
| Drag | Rotate. Up and down work as in Bambu Studio. |
| Scroll wheel | Zoom towards the pointer |
| Right-drag, middle-drag or Shift-drag | Pan |
| Double-click, or **Home** | Back to the isometric view |
| Click a face of the cube | Look from Top, Bottom, Front, Back, Left or Right |
| **Cut at layer** | Hide everything above that layer to look inside |
| **Reset view** | Home view and no cut |

Colours: grey model, green brim, blue support, orange support interface, red printed over nothing,
pink printed over nothing but as a bridge. **Red spots through the part** keeps those spots visible
when they are hidden behind the model.

The view is built from 1 mm cells per layer, so fine detail looks blocky. It is meant for seeing where
things are, not for inspecting surface quality.

### Overhang slider

**Highlight overhangs** lights up every surface that leans out at the chosen angle or steeper. The angle is
measured from vertical: 0 is a vertical wall, 45 is the usual limit for printing without support, 90 is a
flat ceiling. Lower the slider to include gentler overhangs.

![Overhang slider](images/overhang-slider.jpg)

| Colour | Meaning |
|---|---|
| Orange to red | Overhang with no support material under it. Redder means flatter. |
| Yellow | Overhang that has support under it |
| Red / pink | Printed over nothing at all (pink when the slicer prints it as a bridge) |

Next to the slider is the area, in mm2, without and with support at the current angle. The highlight works in
the 3D view and in the top-down map.

The angle comes from how far the part grows sideways compared with the layers below, on the 1 mm grid, so it
is approximate: expect steps of roughly 5 to 10 degrees.

### Top-down map

**Whole print** stacks all layers: every place that ever has supports or is ever printed over nothing.
**One layer** shows a single layer with the layer below in dark grey, walls the slicer itself marked as
overhang in yellow, and the unsupported cells. Hovering shows the position and, for 3MF files, the object name.

### Side panel

The small chart shows support area (blue) and area over nothing (red) per layer. Click a layer to jump there.
Below it is a list of the areas printed over nothing. Clicking one cuts the 3D model open at that layer.

## Cooling and temperature

One chart with the layer number along the bottom, or print time if you switch the axis.

- Left scale: fan speed in percent. Right scale: nozzle temperature.
- The tick boxes above the chart show and hide individual lines.
- The first strip under the chart is the active filament, the second the air duct state.
- Dashed vertical lines are filament changes. Yellow ones switch between support material and model material.

Zoomed out, each output is drawn as a band from its lowest to its highest value in that layer, because a
fan can change many times inside one layer. Zoom in to about 30 layers and the chart switches to the exact
step line with every single change.

Ctrl + scroll zooms, dragging pans, a right-drag draws a zoom box, a double-click or **Show whole print** resets.
Hovering shows the layer, its height, time and the range of every output in that layer.

Print time comes from the slicer's own remaining-time values in the G-code, with move lengths and feed rates
used to place events between them.

## Filament changes

One row per change. "Was printing" and "Then printing" are the extrusion types on either side. For each
output a cell shows `before -> after` when the value changed, or just the value when it did not.

- **Before** is the state while the old filament was last printing on the part.
- **After** is the state when the new filament first prints on the part.

Purging on the prime tower in between is ignored for both, so the row shows what the part actually sees.
Highlighted rows, marked with `*`, switch between a filament that is only used for supports and a model filament.

## Checklist

| Check | Fine | Needs a look | Missing |
|---|---|---|---|
| Supports | Support extrusion exists | | No support or interface extrusion anywhere |
| Support interface | Interface exists in its own filament, or the print uses one filament | The print uses several filaments and the interface is printed in a model filament | No interface extrusion |
| Brim | | Always. Brim is listed per object for you to confirm. | |
| Filament swaps | Changes found, or single filament | Several filaments extrude but no change command was found | |
| Overhangs without support | Nothing sizeable over thin air | Areas over nothing exist | Large areas over nothing and no supports at all |
| Bed contact | Every object has a reasonable footprint | An object is tall for its footprint | |

"Supports" looks at what was actually extruded, not at the setting. If supports are enabled but none were
generated, for example because the painted supports are missing, it says so.

### Overhangs without support

Each layer is compared with the one below on a 1 mm grid. A cell of the model counts as unsupported when no
model and no support is within 1 mm of it in the layers underneath. An area is listed when it covers at
least 12 mm2 and reaches at least 3 mm away from anything below. It counts as large from 60 mm2 and 8 mm reach.

A bridge that is held at both ends prints fine without support, so each area says whether the slicer printed
it as a bridge. Use the map to judge it.

### Bed contact

For each labelled object: the area of its first layer, the narrowest and widest extent of that footprint, its
height, and whether it has a brim. An object is flagged when it is at least 15 mm tall and more than five
times taller than its footprint is wide, or stands on less than 60 mm2 while being 25 mm or taller.
This is the case of a tall thin wall standing on almost nothing.

## Cooling changes without a filament change

Everything the G-code changed on its own: the slicer raising the part fan for bridges and overhangs,
pre-heating a nozzle before a change, the start and end G-code. Changes are grouped by output and by what
was being printed. Open a group to see the exact values, and open those to see every occurrence with layer,
time and G-code line number.

## Unrecognised commands

Commands that are not in `mapping.toml` and that sit inside a filament change or within a few lines of a fan,
duct or temperature change. Once you know what one does, add it to the `[commands]` table and it disappears
from the list. See [configuration](configuration.md).

## Ask Claude

The button in the top right opens a chat panel. It runs the Claude Code command line that is already
installed on the computer, so it uses that login and its usage limits. Nothing is started until the first
message is sent.

- The model dropdown applies from the next message. The default is the small, fast model.
- **Reset** starts a new conversation about the same print.
- **History** lists saved chats. Opening one continues it, also after the print window was closed.
  Without a print window, `printcheck.exe --history` opens the same list.
- Enter sends, Shift + Enter adds a line, **Stop** ends a running reply.
- Under each reply is the model, the cost figure Claude Code reports, token counts and the duration.
  On a subscription the cost figure is an equivalent, not a charge.

The chat can only read and search the files of that print: the summary, the per-layer and per-event tables,
the settings, and the raw G-code while the window is open. It cannot edit files, run commands or use the network.

If Claude Code is missing or not signed in, the panel says what to do and the rest of the app keeps working.

## Closing

Closing the window deletes the G-code. The analysis files and chats of the print are kept, for the last 30
prints by default, so an old chat can be continued. The tick boxes are saved with them.
