# G-code notes (Bambu Studio 02.09.02.65, Bambu Lab X2D)

Everything here was read from `samples/AMS HT - first print all parts.gcode.3mf`
(one plate, 172 layers, 337,692 lines, PETG model + PLA support interface, two nozzles).
Line numbers refer to `Metadata/plate_1.gcode` inside that file.
Where something is a guess it says so.

## Container

A `.gcode.3mf` is a zip. Relevant entries:

| Entry | Use |
|---|---|
| `Metadata/plate_<n>.gcode` | The G-code for plate n. One per sliced plate. |
| `Metadata/slice_info.config` | XML. Per plate: object names (`<object identify_id= name=>`), filaments (`<filament id= type= color= used_g=>`), `support_used`, print time prediction. |
| `Metadata/plate_<n>.json` | Bounding boxes and object names. |
| `Metadata/project_settings.config` | Full settings as JSON (same content as the config block in the G-code). |
| `Metadata/filament_sequence.json` | Filament order for the plate. |

A plain `.gcode` export is the same text as `plate_<n>.gcode`, without the object names.
The `identify_id` in `slice_info.config` equals the `unique label id` used in the G-code.

## File layout

```
; HEADER_BLOCK_START ... ; HEADER_BLOCK_END        lines 1-17
; CONFIG_BLOCK_START ... ; CONFIG_BLOCK_END        lines 19-654
; EXECUTABLE_BLOCK_START                           line 656
   machine start G-code ... ; MACHINE_START_GCODE_END   line 1055
   the print
; MACHINE_END_GCODE_START                          line 337581
; EXECUTABLE_BLOCK_END                             line 337691
```

Header lines of use: `; total layer number: 172`, `; total filament length [mm] : a,b`,
`; total filament weight [g] : a,b`, `; filament: 1,2` (1-based filaments used),
`; model label id: 457,479,...`, `; filament_density:`, `; filament_diameter:`.

The config block is `; key = value`, one setting per line, about 630 keys. Per-filament values
are separated by `,` or `;` (strings are quoted). Custom G-code templates are stored on one line with `\n`.

## Layers

Each layer starts with

```
; CHANGE_LAYER
; Z_HEIGHT: 12
; LAYER_HEIGHT: 0.2
...
M73 L60                    ; 1-based layer number (from the layer_change_gcode template)
M991 S0 P59 ;notify layer change
```

`; CHANGE_LAYER` appears exactly 172 times. Everything before the first one is start G-code ("layer 0" in the app).

## Extrusion types

`; FEATURE: <name>` precedes every run of extrusion. Names seen and how the app groups them:

| Feature | Count | Group |
|---|---|---|
| Outer wall, Inner wall, Overhang wall, Floating vertical shell | 776 / 769 / 9 / 95 | model |
| Sparse infill, Internal solid infill, Gap infill | 531 / 385 / 76 | model |
| Top surface, Bottom surface, Bridge | 61 / 6 / 32 | model |
| Support | 150 | support |
| Support transition | 17 | support |
| Support interface | 10 | support interface |
| Brim | 2 | brim |
| Prime tower | 174 | prime tower |
| Custom | 2 | custom (start and end G-code) |

Extrusion is relative (`M83`). `G1`, `G2` and `G3` all carry `E`. Retractions are negative `E`
(inside `; WIPE_START` / `; WIPE_END` and before travel), followed by an equal positive `E`.
The app counts net extrusion: a positive `E` first pays back the outstanding retraction.

## Objects

```
; OBJECT_ID: 457
; start printing object, unique label id: 457
M624 AQAAAAAAAAA=          ; base64 bitmask of the object(s), for skipping
...
; stop printing object, unique label id: 457
M625
```

The current object is everything between `start printing object` and `stop printing object`.
The prime tower is printed outside any object.

## Filament changes

The printer has two nozzles. A change of filament is also a change of nozzle here. Sequence (line 88494 onward):

```
; NOZZLE_CHANGE_START OF0 NF1 ON0 NN1     old/new filament, old/new nozzle (0-based)
M104 T1 S25 N0 C ;Multi extruder pre cooling
; filament end gcode
; FilamentChangeGCodeStart
M620 S1A B H-1                             begin change to filament index 1
M106 P1 S0                                 part fan off during the change
M620.10 / M620.15 / M620.11 / M620.22      parameters for the change
T1 H-1                                     <- the actual switch, T = filament index (0-based)
SYNC T0
M1002 set_filament_type:PLA
M621 S1A B                                 end change
; FilamentChangeGCodeEnd
M106 S0
; filament start gcode
; CP_TOOLCHANGE_WIPE ... ; CP TOOLCHANGE END    wipe on the prime tower
```

`T<n>` with n below 1000 is the switch. `T65279` and `T65535` at the end unload both nozzles.
Two `T0` appear inside the start G-code (loading); the app only counts changes after `; MACHINE_START_GCODE_END`.
This sample has 12 changes: 6 of filament 1 to 2 and 6 of 2 to 1, matching `filament_sequence.json`.

## Fans

`M106 [P<index>] S<0-255>`.

| Command | Fan | Evidence |
|---|---|---|
| `M106 S..` (no P) and `M106 P1 S..` | Part cooling fan | slicer output for bridges and overhangs; `M106 S0 ; turn off fan` |
| `M106 P2 S..` | Auxiliary fan | `; aux fan off` |
| `M106 P3 S..` | Chamber exhaust fan | `; exhaust fan off`, `; turn off chamber cooling fan` |
| `M106 P10 S..` | Filter / chamber recirculation fan | `; filter/chamber fan off` (my start G-code); the stock end G-code calls it "remote part1 cooling fan" |

1,135 `M106` lines in total, 1,097 of them the part fan without `P`. `M107` does not appear.
`; COOLING_NODE: n` comments appear 1,534 times; meaning not established, ignored.

## Ducting / vent

`M145 P<n>` sets the air duct mode. From the comments in the start G-code:
`M145 P1` = heating mode, vent closed, air recirculates. The end G-code uses `M145 P0` before running the
exhaust fan, so `P0` = cooling mode, vent open. `M142` (chamber auto cooling) is mentioned in a comment
as deliberately absent and does not occur. `M141 S..` is the chamber temperature target.

## Nozzle temperature

`M104` sets, `M109` sets and waits.

```
M104 T0 S220 N0 W ;Multi extruder pre heating
M104 T1 S25 N0 C ;Multi extruder pre cooling
M104 T1 S250 N0 W ;Wipe tower reheat before wipe
M104 M S250 ; set nozzle temperature
M104 S245 A
M109 S250
```

Important: the `T` in `M104`/`M109` is the **physical nozzle**, not the filament. In this file
filament index 0 (PETG, 250 C) is heated with `M104 T1` and filament index 1 (PLA, 220 C) with `M104 T0`.
That matches the config: `filament_map = 1,2,...` (filament to extruder, 1-based) and
`physical_extruder_map = 1,0` (extruder to physical nozzle). So
physical nozzle = `physical_extruder_map[filament_map[filament] - 1]`.
Without `T` the command applies to the active nozzle. The `N0`, `W`, `C`, `A`, `M` flags are not identified.
Which physical nozzle is left and which is right is not stated in the file.

## Print time

`M73 P<percent> R<minutes remaining>` appears 431 times; the first is `M73 P0 R333`.
The app estimates time between these from move length and feed rate and pins it to the `M73` values.

## Commands not identified

These occur in the sample and I could not establish what they do from the file itself.
Those marked * occur inside the filament change block.

`M620.10`* `M620.11`* `M620.13`* `M620.15`* `M620.17` (parameters of the filament change, exact meaning unknown),
`M628`* `M629`* `M632` `M633` (the last two wrap every pre-heat `M104`),
`M639` `M630` `SYNC`* `G150.1`* `G150.2` `G150` (`G150.1` is commented "wipe mouth" once, `G150.3` "move to garbage can"),
`M983.3`* (commented once as "cali dynamic extrusion compensation") `M983.1`,
`M1003` `M1012.1` `M1012.5` `M1028` `M562` `M970.3` `M974` `M972` (detections) `G130` `G151` `G380` `G383` `G383.3` `G383.4` `G29.99`,
`M971` (timelapse photo, by position in the timelapse block), and the `; COOLING_NODE` comment.

Commented by Bambu or by the start G-code and therefore taken as known: `M620`/`M621` (filament change begin/end),
`M620.22` (runout auto purge), `M620.6` and `M1015.4` (air printing detect), `M1015.3` (clog detect),
`M622`/`M623`/`M622.1`/`M1002` (conditional blocks and flags), `M624`/`M625` (object labels),
`M991` (layer change notify), `M1004` (external shutter), `M981` (spaghetti detector), `M960` (lights),
`M975` (input shaping), `M982.2` (noise reduction), `M983.4` (deformation compensation), `M993` (nozzle camera), `M1006` (sound).

## Not covered by this sample

- Tree supports (`support_type = normal(auto)` here). The feature names are expected to be the same.
- A file with more than one plate.
- A plain `.gcode` export (expected to be identical to the plate file).
- Chamber or aux fan changes during the print: this profile only sets them in start and end G-code,
  plus one `M106 P2 S102` at layer 1.

## Second sample

`samples/Sent to printer 2026-12-10 (Bambu project)_plate_2.gcode.3mf`: one plate of a two-plate project
(602 layers, 2,809,884 lines, 75 MB of G-code, 28 filament changes).

- The zip holds only `Metadata/plate_2.gcode`: a "send/export plate" file contains the G-code of the exported plate only,
  under its own plate number. `slice_info.config` has one `<plate>` block with `index = 2`. The app therefore takes the
  plate number from the entry name and never assumes plate 1.
- `support_type = normal(manual)` (painted supports) and `brim_type = brim_ears` (painted brim). The extrusion types are
  labelled exactly as in the first sample.
- No command occurs here that does not occur in the first sample.
- New `M104`/`M109` comments: `M109 T1 S250 N0 ;Wipe tower interface layer enter` and
  `M104 T1 S235 N0 C ;Wipe tower interface layer leave restore` (the PETG nozzle is raised to 250 C to print the tower layer
  that separates the two materials).
- The PLA preset here is the normal one: the part fan goes to 100 % for every PLA interface layer and back to 30 % for PETG.
  In the first sample the "(NO FAN)" PLA preset keeps it at 0 %.
- Part fan values other than 30 % and 50 % appear in the upper layers (31 % to 59 %): the slicer's layer-time cooling.

Still not covered by any sample: tree supports, a file that really contains two plates, a plain `.gcode` export,
aux / exhaust / filter fan or vent changes during the print.
