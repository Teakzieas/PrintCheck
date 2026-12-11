//! Opening a sliced file: a plain `.gcode`, or a `.gcode.3mf` (a zip with one
//! G-code file per sliced plate plus metadata).

use crate::analysis::PlateMeta;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};

/// One plate, extracted to a plain G-code file on disk.
#[derive(Debug, Clone)]
pub struct Plate {
    pub index: u32,
    pub gcode: PathBuf,
    pub meta: PlateMeta,
}

pub fn is_3mf(path: &Path) -> bool {
    // Decide by content: a zip starts with "PK".
    let mut magic = [0u8; 2];
    match File::open(path).and_then(|mut f| f.read_exact(&mut magic)) {
        Ok(()) => &magic == b"PK",
        Err(_) => false,
    }
}

/// Puts the G-code of every plate in `source` into `dest_dir` as `plate_<n>.gcode`.
/// A plain G-code file is moved (not copied), a 3MF is extracted by streaming.
pub fn extract_plates(source: &Path, dest_dir: &Path, display_name: &str) -> Result<Vec<Plate>> {
    std::fs::create_dir_all(dest_dir)?;
    if !is_3mf(source) {
        let gcode = dest_dir.join("plate_1.gcode");
        if std::fs::rename(source, &gcode).is_err() {
            std::fs::copy(source, &gcode).context("cannot copy the G-code file")?;
            let _ = std::fs::remove_file(source);
        }
        return Ok(vec![Plate {
            index: 1,
            gcode,
            meta: PlateMeta { source_name: display_name.to_string(), plate: 1, ..Default::default() },
        }]);
    }

    let file = File::open(source).context("cannot open the 3MF file")?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).context("the 3MF file is not a valid zip")?;
    let mut entries: Vec<(u32, String)> = Vec::new();
    for i in 0..zip.len() {
        let name = zip.by_index_raw(i)?.name().to_string();
        let lower = name.to_lowercase();
        if lower.ends_with(".gcode") {
            let stem = lower.rsplit('/').next().unwrap_or("").trim_end_matches(".gcode").to_string();
            let digits: String = stem.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
            let idx = digits.parse::<u32>().unwrap_or(entries.len() as u32 + 1);
            entries.push((idx, name));
        }
    }
    if entries.is_empty() {
        bail!("this 3MF contains no sliced G-code. In Bambu Studio, slice the plate first, then use \"Export plate sliced file\".");
    }
    entries.sort();

    let slice_info = read_text(&mut zip, "Metadata/slice_info.config").unwrap_or_default();
    let mut plates = Vec::new();
    for (idx, entry) in entries {
        let gcode = dest_dir.join(format!("plate_{idx}.gcode"));
        {
            let mut src = zip.by_name(&entry)?;
            let mut out = BufWriter::with_capacity(1 << 20, File::create(&gcode)?);
            std::io::copy(&mut src, &mut out).with_context(|| format!("cannot extract {entry}"))?;
        }
        let mut meta = PlateMeta { source_name: display_name.to_string(), plate: idx, ..Default::default() };
        meta.object_names = object_names(&slice_info, idx);
        if let Some(json) = read_text(&mut zip, &format!("Metadata/plate_{idx}.json")) {
            meta.object_boxes = object_boxes(&json);
        }
        plates.push(Plate { index: idx, gcode, meta });
    }
    Ok(plates)
}

fn read_text<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let mut f = zip.by_name(name).ok()?;
    if f.size() > 8_000_000 {
        return None;
    }
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!("{name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(
        tag[start..end]
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">"),
    )
}

/// Object label id to name, for one plate, from `slice_info.config`.
fn object_names(xml: &str, plate: u32) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for block in xml.split("<plate>").skip(1) {
        let block = block.split("</plate>").next().unwrap_or(block);
        let mut index = None;
        for tag in block.split('<') {
            if tag.starts_with("metadata") && attr(tag, "key").as_deref() == Some("index") {
                index = attr(tag, "value").and_then(|v| v.parse::<u32>().ok());
            }
        }
        if index != Some(plate) {
            continue;
        }
        for tag in block.split('<') {
            if tag.starts_with("object") {
                if let (Some(id), Some(name)) = (attr(tag, "identify_id").and_then(|v| v.parse::<u32>().ok()), attr(tag, "name")) {
                    out.insert(id, name);
                }
            }
        }
    }
    out
}

fn object_boxes(json: &str) -> Vec<(String, [f64; 4])> {
    let mut out = Vec::new();
    let v: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(_) => return out,
    };
    if let Some(list) = v.get("bbox_objects").and_then(|b| b.as_array()) {
        for o in list {
            let name = o.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
            let bbox: Vec<f64> = o.get("bbox").and_then(|b| b.as_array()).map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
            if bbox.len() == 4 && name != "wipe_tower" {
                out.push((name, [bbox[0], bbox[1], bbox[2], bbox[3]]));
            }
        }
    }
    out
}
