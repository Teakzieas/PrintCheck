//! Makes demonstration files with a known mistake in them, from a real sliced
//! file. Used for the showcase and for the tests that go with it.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

fn is_extruding_move(t: &[u8]) -> bool {
    if !(t.len() > 2 && t[0] == b'G' && (b'1'..=b'3').contains(&t[1]) && t[2] == b' ') {
        return false;
    }
    // An E word that is not negative.
    let code = t.split(|c| *c == b';').next().unwrap_or(t);
    code.windows(2).any(|w| w[0] == b'E' && w[1] != b'-') && code.iter().any(|c| *c == b'X' || *c == b'Y')
}

/// The same print with every support, support interface and support transition
/// extrusion taken out: what the file looks like when painted supports were forgotten.
pub fn strip_supports(input: &Path, output: &Path) -> std::io::Result<u64> {
    let r = BufReader::with_capacity(1 << 20, std::fs::File::open(input)?);
    let mut w = BufWriter::with_capacity(1 << 20, std::fs::File::create(output)?);
    let mut in_support = false;
    let mut removed = 0u64;
    for line in r.split(b'\n') {
        let line = line?;
        let t = trim(&line);
        if let Some(name) = t.strip_prefix(b"; FEATURE:") {
            in_support = trim(name).starts_with(b"Support");
            if in_support {
                // Keep the file well formed, but give the block no name of its own.
                continue;
            }
        }
        if in_support && is_extruding_move(t) {
            removed += 1;
            continue;
        }
        w.write_all(&line)?;
        w.write_all(b"\n")?;
    }
    w.flush()?;
    Ok(removed)
}

/// The same print with all filament changes after the first pair removed, so
/// the support interface ends up printed in the model filament.
pub fn interface_in_model_filament(input: &Path, output: &Path) -> std::io::Result<u64> {
    let r = BufReader::with_capacity(1 << 20, std::fs::File::open(input)?);
    let mut w = BufWriter::with_capacity(1 << 20, std::fs::File::create(output)?);
    let (mut printing, mut seen, mut removed) = (false, 0u32, 0u64);
    for line in r.split(b'\n') {
        let line = line?;
        let t = trim(&line);
        if t.starts_with(b"; MACHINE_START_GCODE_END") {
            printing = true;
        } else if t.starts_with(b"; MACHINE_END_GCODE_START") {
            printing = false;
        }
        let is_switch = printing && t.len() >= 2 && t[0] == b'T' && t[1].is_ascii_digit() && t.iter().skip(1).take_while(|c| c.is_ascii_digit()).count() <= 3;
        if is_switch {
            seen += 1;
            if seen > 2 {
                removed += 1;
                continue;
            }
        }
        w.write_all(&line)?;
        w.write_all(b"\n")?;
    }
    w.flush()?;
    Ok(removed)
}

/// A small synthetic print: a solid block and, next to it, a tall thin wall
/// that stands on almost nothing.
pub fn tall_thin_wall() -> String {
    let mut g = String::from(
        "; HEADER_BLOCK_START\n; BambuStudio 02.09.02.65\n; total layer number: 200\n; filament_density: 1.25\n; filament_diameter: 1.75\n; HEADER_BLOCK_END\n\n\
         ; CONFIG_BLOCK_START\n; enable_support = 0\n; brim_type = no_brim\n; filament_type = PETG\n; filament_settings_id = \"Demo PETG\"\n; printer_model = Bambu Lab X2D\n; printer_settings_id = Demo\n; printable_area = 0x0,256x0,256x256,0x256\n; initial_layer_print_height = 0.2\n; CONFIG_BLOCK_END\n\n\
         ; EXECUTABLE_BLOCK_START\nM83\nM106 S0\nM104 S250\n;VT0 H-1\n; MACHINE_START_GCODE_END\n",
    );
    let total = 200;
    for n in 1..=total {
        let z = n as f64 * 0.2;
        g.push_str(&format!("; CHANGE_LAYER\n; Z_HEIGHT: {z:.1}\n; LAYER_HEIGHT: 0.2\nM73 L{n}\nM73 P{} R{}\n", n * 100 / total, (total - n) / 4));
        if n == 4 {
            g.push_str("M106 S127.5\n");
        }
        // A 40 x 40 block, 12 mm tall.
        if n <= 60 {
            g.push_str("; start printing object, unique label id: 1\n; FEATURE: Outer wall\nG1 X60 Y100 F9000\nG1 X100 Y100 E1.3\nG1 X100 Y140 E1.3\nG1 X60 Y140 E1.3\nG1 X60 Y100 E1.3\n; FEATURE: Sparse infill\n");
            let mut y = 104.0;
            while y < 140.0 {
                g.push_str(&format!("G1 X62 Y{y} F9000\nG1 X98 Y{y} E1.1\n"));
                y += 6.0;
            }
            g.push_str("; stop printing object, unique label id: 1\n");
        }
        // A 60 x 0.9 mm wall, 40 mm tall.
        g.push_str("; start printing object, unique label id: 2\n; FEATURE: Outer wall\nG1 X130 Y120 F9000\nG1 X190 Y120 E1.9\nG1 X190 Y120.9 E0.03\nG1 X130 Y120.9 E1.9\nG1 X130 Y120 E0.03\n; stop printing object, unique label id: 2\n");
    }
    g.push_str("; MACHINE_END_GCODE_START\nM106 S0\nM104 S0\n; EXECUTABLE_BLOCK_END\n");
    g
}

fn trim(b: &[u8]) -> &[u8] {
    let mut s = 0;
    let mut e = b.len();
    while s < e && b[s].is_ascii_whitespace() {
        s += 1;
    }
    while e > s && b[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    &b[s..e]
}
