# Records one scene: opens a demo file in the viewer with a scripted fly-through.
# The viewer writes its own frames to the video file; the screen is not captured.
param(
    [Parameter(Mandatory)] [string]$Case,     # file name in showcase/cases
    [Parameter(Mandatory)] [string]$Name,     # output name, without extension
    [string]$Script = "full",                 # full | alert
    [string]$Title = ""                       # name shown in the window header
)
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root "target\release\printcheck.exe"
$env:PRINTCHECK_FFMPEG = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.1-full_build\bin\ffmpeg.exe"
$env:PRINTCHECK_HOME = Join-Path $PSScriptRoot "home"
$src = Join-Path $PSScriptRoot "cases\$Case"
if ($Title -eq "") { $Title = [IO.Path]::GetFileNameWithoutExtension($Case) -replace '\.gcode$', '' }
$job = Join-Path $env:PRINTCHECK_HOME ("work\" + (Get-Date -Format "yyyyMMdd-HHmmss") + "-" + $Name)
New-Item -ItemType Directory -Force (Join-Path $job "source") | Out-Null
Copy-Item -LiteralPath $src (Join-Path $job "source\")
@{ name = $Title; created = (Get-Date -Format "yyyy-MM-dd HH:mm"); source_file = $Case } | ConvertTo-Json | Set-Content -Encoding ascii (Join-Path $job "print.json")
$out = Join-Path $PSScriptRoot "raw\$Name.mp4"
Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue
$view = Start-Process -FilePath $exe -ArgumentList @("--view", "`"$job`"", "--demo", $Script, "--record", "`"$out`"") -PassThru
if (-not $view.WaitForExit(1200000)) { $view.Kill(); "timed out" }
if (Test-Path -LiteralPath $out) { "recorded $out ($([math]::Round((Get-Item -LiteralPath $out).Length / 1MB, 1)) MB)" } else { "no output file" }
