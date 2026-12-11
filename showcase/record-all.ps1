# Records every scene of the showcase, one after another.
$r = Join-Path $PSScriptRoot "record.ps1"
if ($args -notcontains "-SkipTour") { & $r -Case "AMS mount bracket.gcode.3mf" -Name "tour" -Script full -Title "AMS mount bracket" }
& $r -Case "Forgot the supports.gcode" -Name "no-supports" -Script alert -Title "AMS mount bracket (supports forgotten)"
& $r -Case "Interface in model filament.gcode" -Name "interface" -Script alert -Title "AMS tray (interface in model filament)"
& $r -Case "Tall thin wall.gcode" -Name "tall-wall" -Script alert -Title "Tall thin wall"
& $r -Case "AMS tray - good print.gcode.3mf" -Name "good" -Script alert -Title "AMS tray"
"all scenes done"
