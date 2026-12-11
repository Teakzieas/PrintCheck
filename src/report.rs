//! Writes the analysis to disk as files that a person, or Claude, can read:
//! a summary in Markdown plus CSV tables with the per-layer and per-event data.

use crate::analysis::{trim_float, Analysis, Group, Phase, END_LAYER, GROUPS};
use crate::checks::{checks, other_changes};
use anyhow::Result;
use std::fmt::Write as _;
use std::io::{BufWriter, Write};
use std::path::Path;

fn csv(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn num(v: f32) -> String {
    if v.is_nan() {
        String::new()
    } else {
        trim_float(v as f64, 1)
    }
}

fn layer_name(l: u32) -> String {
    if l == END_LAYER {
        "end".into()
    } else {
        l.to_string()
    }
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Start => "start_gcode",
        Phase::Print => "print",
        Phase::End => "end_gcode",
    }
}

pub fn fmt_minutes(m: f64) -> String {
    let total = m.round() as i64;
    if total >= 60 {
        format!("{}h {:02}m", total / 60, total % 60)
    } else {
        format!("{total}m")
    }
}

/// Writes all files for one plate. Returns the file names written.
pub fn write_plate(dir: &Path, a: &Analysis) -> Result<Vec<String>> {
    let p = a.meta.plate;
    let mut files = Vec::new();

    // layers
    let name = format!("plate_{p}_layers.csv");
    let mut w = BufWriter::new(std::fs::File::create(dir.join(&name))?);
    let mut head = vec!["layer".to_string(), "z_mm".into(), "start_min".into(), "end_min".into(), "filament_at_start".into(), "filaments_extruding".into()];
    for g in GROUPS {
        head.push(format!("mm_{}", g.label().replace(' ', "_")));
    }
    for o in &a.outputs {
        for s in ["min", "max", "start", "end"] {
            head.push(format!("{}_{s}", o.key));
        }
    }
    writeln!(w, "{}", head.join(","))?;
    for l in &a.layers {
        let mut row = vec![
            if l.layer == 0 { "0(start_gcode)".into() } else { layer_name(l.layer) },
            trim_float(l.z, 3),
            trim_float(l.t_start, 2),
            trim_float(l.t_end, 2),
            l.filament_start.map(|f| (f + 1).to_string()).unwrap_or_default(),
            l.filaments.iter().map(|f| (f + 1).to_string()).collect::<Vec<_>>().join("+"),
        ];
        for g in GROUPS {
            row.push(trim_float(l.mm[g.idx()], 1));
        }
        for i in 0..a.outputs.len() {
            row.push(num(l.min[i]));
            row.push(num(l.max[i]));
            row.push(num(l.start[i]));
            row.push(num(l.end[i]));
        }
        writeln!(w, "{}", row.join(","))?;
    }
    w.flush()?;
    files.push(name);

    // events
    let name = format!("plate_{p}_events.csv");
    let mut w = BufWriter::new(std::fs::File::create(dir.join(&name))?);
    writeln!(w, "gcode_line,layer,phase,minute,output,old,new,during_feature,filament_change_no,comment")?;
    for e in &a.events {
        let o = &a.outputs[e.out];
        writeln!(
            w,
            "{},{},{},{},{},{},{},{},{},{}",
            e.line,
            layer_name(e.layer),
            phase_name(e.phase),
            trim_float(e.t, 2),
            o.key,
            csv(&o.fmt(e.old)),
            csv(&o.fmt(e.new)),
            csv(&e.feature.map(|f| a.features[f].name.clone()).unwrap_or_default()),
            e.change.map(|c| (c + 1).to_string()).unwrap_or_default(),
            csv(&e.comment)
        )?;
    }
    w.flush()?;
    files.push(name);

    // filament changes
    let name = format!("plate_{p}_filament_changes.csv");
    let mut w = BufWriter::new(std::fs::File::create(dir.join(&name))?);
    let mut head = vec!["no".to_string(), "gcode_line".into(), "layer".into(), "minute".into(), "from_filament".into(), "to_filament".into(), "printing_before".into(), "printing_after".into(), "support_model_switch".into()];
    for o in &a.outputs {
        head.push(format!("{}_before", o.key));
        head.push(format!("{}_after", o.key));
    }
    writeln!(w, "{}", head.join(","))?;
    for (i, c) in a.changes.iter().enumerate() {
        let mut row = vec![
            (i + 1).to_string(),
            c.line.to_string(),
            layer_name(c.layer),
            trim_float(c.t, 2),
            csv(&a.filament_name(c.from)),
            csv(&a.filament_name(c.to)),
            csv(&c.from_feature),
            csv(&c.to_feature),
            if c.crosses_support() { "yes".into() } else { "no".into() },
        ];
        for (j, o) in a.outputs.iter().enumerate() {
            row.push(csv(&o.fmt(c.before[j])));
            row.push(csv(&o.fmt(c.after[j])));
        }
        writeln!(w, "{}", row.join(","))?;
    }
    w.flush()?;
    files.push(name);

    // settings
    let name = format!("plate_{p}_settings.txt");
    let mut w = BufWriter::new(std::fs::File::create(dir.join(&name))?);
    writeln!(w, "# Header")?;
    for (k, v) in &a.header {
        writeln!(w, "{k}: {}", clip(v, 400))?;
    }
    writeln!(w, "\n# Slicer settings (config block). Long custom G-code values are cut short; the full text is in the raw G-code.")?;
    for (k, v) in &a.config {
        writeln!(w, "{k} = {}", clip(v, 400))?;
    }
    w.flush()?;
    files.push(name);

    // overhangs
    if !a.geometry.is_empty() {
        let name = format!("plate_{p}_overhangs.csv");
        let mut w = BufWriter::new(std::fs::File::create(dir.join(&name))?);
        writeln!(w, "layer,z_mm,area_mm2,reach_mm,x_min,x_max,y_min,y_max,object_id,bridge_share,serious")?;
        for pt in &a.geometry.patches {
            writeln!(
                w,
                "{},{},{},{},{},{},{},{},{},{},{}",
                pt.layer,
                trim_float(pt.z, 2),
                trim_float(pt.area, 0),
                trim_float(pt.reach, 0),
                trim_float(pt.bbox[0], 0),
                trim_float(pt.bbox[2], 0),
                trim_float(pt.bbox[1], 0),
                trim_float(pt.bbox[3], 0),
                pt.object,
                trim_float(pt.bridge_share, 2),
                if pt.serious() { "yes" } else { "no" }
            )?;
        }
        w.flush()?;
        files.push(name);
    }

    // summary
    let name = format!("plate_{p}_summary.md");
    std::fs::write(dir.join(&name), summary(a))?;
    files.push(name);
    Ok(files)
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        let t: String = s.chars().take(n).collect();
        format!("{t} ...[cut]")
    } else {
        s.to_string()
    }
}

pub fn summary(a: &Analysis) -> String {
    let mut s = String::new();
    let p = a.meta.plate;
    let _ = writeln!(s, "# Print analysis: {} (plate {p})\n", a.meta.source_name);
    let _ = writeln!(s, "- Printer: {}", a.printer);
    let _ = writeln!(s, "- Slicer: {}", a.slicer);
    let _ = writeln!(s, "- Printer preset: {}", a.cfg("printer_settings_id"));
    let _ = writeln!(s, "- Process preset: {}", a.cfg("print_settings_id"));
    let _ = writeln!(s, "- Layers: {} (header says {})", a.layer_count(), a.header_layers.map(|n| n.to_string()).unwrap_or("-".into()));
    if let Some(t) = a.total_min {
        let _ = writeln!(s, "- Estimated print time: {}", fmt_minutes(t));
    }
    let _ = writeln!(s, "- G-code lines: {}", a.line_count);
    let _ = writeln!(s, "\nFilaments are numbered from 1, as in Bambu Studio. In the G-code `T0` selects filament 1.\n");

    let _ = writeln!(s, "## Filaments\n");
    let _ = writeln!(s, "| Filament | Type | Colour | Nozzle | Used | Preset |\n|---|---|---|---|---|---|");
    for f in &a.filaments {
        let _ = writeln!(s, "| {} | {} | {} | T{} | {} m / {} g | {} |", f.index + 1, f.kind, f.colour, f.nozzle, trim_float(f.mm / 1000.0, 2), trim_float(f.grams, 1), f.preset);
    }

    let _ = writeln!(s, "\n## Checklist\n");
    for c in checks(a) {
        let _ = writeln!(s, "### {}: {}\n\n{}\n", c.title, c.status.label(), c.headline);
        for e in &c.evidence {
            let _ = writeln!(s, "- {e}");
        }
        let _ = writeln!(s);
    }

    let _ = writeln!(s, "## Extrusion by type\n");
    let _ = writeln!(s, "| Type | Group | Filament used (mm, by filament) | Layers |\n|---|---|---|---|");
    for f in &a.features {
        let by: Vec<String> = f.mm_by_filament.iter().map(|(k, v)| format!("F{}: {}", k + 1, trim_float(*v, 0))).collect();
        let _ = writeln!(s, "| {} | {}{} | {} | {} |", f.name, f.group.label(), if f.mapped { "" } else { " (not in mapping)" }, by.join(", "), crate::analysis::ranges(&f.layers));
    }

    let _ = writeln!(s, "\n## Cooling outputs\n");
    for o in &a.outputs {
        let vals: Vec<f32> = a.print_layers().flat_map(|l| [l.min[idx(a, &o.key)], l.max[idx(a, &o.key)]]).filter(|v| !v.is_nan()).collect();
        let lo = vals.iter().cloned().fold(f32::NAN, f32::min);
        let hi = vals.iter().cloned().fold(f32::NAN, f32::max);
        let n = a.events.iter().filter(|e| e.out == idx(a, &o.key) && e.phase == Phase::Print).count();
        let _ = writeln!(s, "- {} (`{}`): during the print between {} and {}, changed {} time(s)", o.label, o.key, o.fmt(lo), o.fmt(hi), n);
    }

    let _ = writeln!(s, "\n## Filament changes ({})\n", a.changes.len());
    if !a.changes.is_empty() {
        let mut head = "| # | Layer | Min | From | To | Was printing | Then printing |".to_string();
        let mut sep = "|---|---|---|---|---|---|---|".to_string();
        for o in &a.outputs {
            let _ = write!(head, " {} |", o.label);
            sep.push_str("---|");
        }
        let _ = writeln!(s, "{head}\n{sep}");
        for (i, c) in a.changes.iter().enumerate().take(400) {
            let mut row = format!("| {} | {} | {} | {} | {} | {} | {} |", i + 1, layer_name(c.layer), trim_float(c.t, 1), a.filament_name(c.from), a.filament_name(c.to), c.from_feature, c.to_feature);
            for (j, o) in a.outputs.iter().enumerate() {
                let _ = write!(row, " {} -> {} |", o.fmt(c.before[j]), o.fmt(c.after[j]));
            }
            let _ = writeln!(s, "{row}");
        }
        if a.changes.len() > 400 {
            let _ = writeln!(s, "\n(First 400 shown. All of them are in plate_{p}_filament_changes.csv.)");
        }
    }

    let _ = writeln!(s, "\n## Cooling, duct and temperature changes that were not part of a filament change\n");
    let _ = writeln!(s, "| Phase | Output | Change | While printing | Times | Layers | Comment in G-code |\n|---|---|---|---|---|---|---|");
    for g in other_changes(a) {
        let o = &a.outputs[g.out];
        let _ = writeln!(
            s,
            "| {} | {} | {} -> {} | {} | {} | {} | {} |",
            phase_name(g.phase),
            o.label,
            o.fmt(g.old),
            o.fmt(g.new),
            g.feature,
            g.events.len(),
            if g.phase == Phase::Print { crate::analysis::ranges(&g.layers) } else { "-".into() },
            g.comment
        );
    }

    let _ = writeln!(s, "\n## Unrecognised commands near fan or filament changes\n");
    if a.unknown.is_empty() {
        let _ = writeln!(s, "None.");
    }
    for u in &a.unknown {
        let _ = writeln!(s, "- `{}` x{} (first at line {}; {}): `{}`", u.cmd, u.count, u.first_line, u.contexts.join(", "), u.example);
    }

    let _ = writeln!(s, "\n## Data files in this folder\n");
    let _ = writeln!(s, "- `plate_{p}_layers.csv`: one row per layer. Min, max, start and end value of every output, active filaments, extrusion per group.");
    let _ = writeln!(s, "- `plate_{p}_events.csv`: every single change of a fan, the duct or a nozzle temperature, with the G-code line number.");
    let _ = writeln!(s, "- `plate_{p}_filament_changes.csv`: one row per filament change with before and after values.");
    let _ = writeln!(s, "- `plate_{p}_overhangs.csv`: every patch of model printed with nothing underneath it (layer, area, how far it reaches from anything below, position).");
    let _ = writeln!(s, "- `plate_{p}_settings.txt`: all slicer settings from the file.");
    let _ = writeln!(s, "- `plate_{p}.gcode`: the raw G-code. Only present while the PrintCheck window for this print is open. It is large: search it for specific lines, do not read it whole.");
    let _ = writeln!(s, "\nFan values are percent of full speed. Outputs: {}.", a.outputs.iter().map(|o| format!("`{}` = {}", o.key, o.label)).collect::<Vec<_>>().join(", "));
    let _ = Group::Model;
    s
}

fn idx(a: &Analysis, key: &str) -> usize {
    a.outputs.iter().position(|o| o.key == key).unwrap_or(0)
}
