//! Makes a small copy of a G-code file for the parser tests: every command and
//! comment is kept, but of each uninterrupted run of moves only the first few
//! lines survive. Layers, features, fans, temperatures and filament changes
//! stay exactly as they were; only the amount of extruded material shrinks.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

pub fn trim_file(input: &Path, output: &Path, keep: usize) -> std::io::Result<(u64, u64)> {
    let r = BufReader::with_capacity(1 << 20, std::fs::File::open(input)?);
    let mut w = BufWriter::new(std::fs::File::create(output)?);
    let (mut total, mut kept, mut run) = (0u64, 0u64, 0usize);
    for line in r.split(b'\n') {
        let line = line?;
        total += 1;
        let t: &[u8] = {
            let mut s = 0;
            while s < line.len() && line[s].is_ascii_whitespace() {
                s += 1;
            }
            &line[s..]
        };
        let is_move = t.len() > 2 && t[0] == b'G' && (b'0'..=b'3').contains(&t[1]) && t[2] == b' ';
        if is_move {
            run += 1;
            if run > keep {
                continue;
            }
        } else if !t.is_empty() {
            run = 0;
        } else {
            continue;
        }
        w.write_all(&line)?;
        if !line.ends_with(b"\r") {
            w.write_all(b"\n")?;
        } else {
            w.write_all(b"\n")?;
        }
        kept += 1;
    }
    w.flush()?;
    Ok((total, kept))
}
