@echo off
rem Builds PrintCheck in release mode.
rem Needs: Rust (rustup, x86_64-pc-windows-gnu toolchain) and the WinLibs MinGW-w64 tools
rem (winget install BrechtSanders.WinLibs.POSIX.UCRT) for the assembler and dlltool.
set "PATH=%USERPROFILE%\.cargo\bin;%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin;%PATH%"
cargo build --release %*
