//! Build script: puts the PrintCheck icon and version information into the
//! Windows executable.
//!
//! The icon is drawn by `src/icon.rs` (std only, so it can be compiled here
//! too) and written to `$OUT_DIR/printcheck.ico`. On Windows targets a resource
//! script is compiled with `windres` and the object linked into the binary.
//! If `windres` is missing the build still succeeds, just without the resource.
//!
//! Setting `PRINTCHECK_WRITE_LOGO=1` also writes `docs/images/logo.png` (the
//! 256 px icon) for the README; see `write_png`.

#[path = "src/icon.rs"]
#[allow(dead_code)]
mod icon;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PRINTCHECK_WRITE_LOGO");
    println!("cargo:rerun-if-env-changed=WINDRES");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    fs::write(out_dir.join("printcheck.ico"), icon::ico_bytes()).expect("write printcheck.ico");

    if env::var("PRINTCHECK_WRITE_LOGO").map(|v| v == "1").unwrap_or(false) {
        let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("docs").join("images");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("logo.png");
        match fs::write(&path, png_bytes(256, &icon::icon_rgba(256))) {
            Ok(()) => println!("cargo:warning=wrote {}", path.display()),
            Err(e) => println!("cargo:warning=could not write {}: {e}", path.display()),
        }
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource(&out_dir);
    }
}

/// Writes `printcheck.rc`, compiles it to `printcheck_res.o` and links that
/// into the binary. Everything happens inside OUT_DIR with relative file names,
/// so spaces in the project path never reach windres or its preprocessor.
fn embed_resource(out_dir: &Path) {
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut nums: Vec<u16> = version
        .split(|c: char| c == '.' || c == '-' || c == '+')
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    nums.resize(4, 0);
    let bin = format!("{},{},{},{}", nums[0], nums[1], nums[2], nums[3]);

    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "printcheck.ico"

1 VERSIONINFO
FILEVERSION {bin}
PRODUCTVERSION {bin}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "PrintCheck"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "printcheck"
            VALUE "OriginalFilename", "printcheck.exe"
            VALUE "ProductName", "PrintCheck"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    if let Err(e) = fs::write(out_dir.join("printcheck.rc"), rc) {
        println!("cargo:warning=could not write the resource script ({e}); building without an icon");
        return;
    }

    let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let obj = out_dir.join("printcheck_res.o");
    let status = Command::new(&windres)
        .current_dir(out_dir)
        .args(["printcheck.rc", "-O", "coff", "-o", "printcheck_res.o"])
        .status();
    match status {
        Ok(s) if s.success() && obj.exists() => {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
        }
        Ok(s) => println!("cargo:warning={windres} failed ({s}); building without the icon resource"),
        Err(e) => println!("cargo:warning=could not run {windres} ({e}); building without the icon resource"),
    }
}

/// A minimal PNG encoder: 8-bit RGBA, no filtering, and a zlib stream made of
/// "stored" (uncompressed) deflate blocks. The file is larger than a real
/// encoder would make it, but it is valid everywhere and needs no crates.
/// Only used to produce the README logo.
fn png_bytes(size: u32, rgba: &[u8]) -> Vec<u8> {
    // Raw scanlines, each prefixed with filter type 0.
    let row = size as usize * 4;
    let mut raw = Vec::with_capacity((row + 1) * size as usize);
    for y in 0..size as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * row..(y + 1) * row]);
    }

    // zlib: header, stored blocks of at most 65535 bytes, Adler-32.
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits, RGBA, deflate, no filter, no interlace

    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (kind, data) in [(b"IHDR", &ihdr), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    png
}

/// CRC-32 (IEEE), bitwise; fast enough for one small image.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
