//! The checklist, and the grouping of cooling changes, derived from an analysis.

use crate::analysis::{ranges, trim_float, Analysis, Group, Phase};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Fine,
    Look,
    Missing,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Fine => "FINE",
            Status::Look => "NEEDS A LOOK",
            Status::Missing => "MISSING",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Check {
    pub key: &'static str,
    pub title: &'static str,
    pub status: Status,
    pub headline: String,
    pub evidence: Vec<String>,
}

fn amount(a: &Analysis, g: Group) -> String {
    let mut mm = 0.0;
    let mut grams = 0.0;
    for f in &a.filaments {
        mm += f.mm_by_group[g.idx()];
        grams += a.grams(f.index, f.mm_by_group[g.idx()]);
    }
    format!("{} m of filament, about {} g", trim_float(mm / 1000.0, 2), trim_float(grams, 1))
}

fn object_label(a: &Analysis, id: u32, name: &str) -> String {
    if id == 0 {
        "(outside any object label)".to_string()
    } else if name.is_empty() {
        format!("object {id}")
    } else {
        let _ = a;
        format!("{name} (id {id})")
    }
}

fn filament_list(a: &Analysis, f: &[u32]) -> String {
    if f.is_empty() {
        "none".into()
    } else {
        f.iter().map(|i| a.filament_name(*i)).collect::<Vec<_>>().join(", ")
    }
}

/// Which named object a brim printed outside object labels most likely belongs to.
fn nearest_object(a: &Analysis, bbox: &[f64; 4]) -> Option<String> {
    let cx = (bbox[0] + bbox[2]) / 2.0;
    let cy = (bbox[1] + bbox[3]) / 2.0;
    let margin = 12.0;
    let mut best: Option<(f64, &str)> = None;
    for (name, b) in &a.meta.object_boxes {
        if cx >= b[0] - margin && cx <= b[2] + margin && cy >= b[1] - margin && cy <= b[3] + margin {
            let area = (b[2] - b[0]) * (b[3] - b[1]);
            if best.map(|(a, _)| area < a).unwrap_or(true) {
                best = Some((area, name.as_str()));
            }
        }
    }
    best.map(|(_, n)| n.to_string())
}

pub fn checks(a: &Analysis) -> Vec<Check> {
    let mut out = Vec::new();
    let real_objects: Vec<_> = a.objects.iter().filter(|o| o.id != 0).collect();

    // ---- Supports
    let sup_mm = a.mm_of(Group::Support);
    let int_mm = a.mm_of(Group::Interface);
    let sup_layers = {
        let mut v = a.layers_of(Group::Support);
        v.extend(a.layers_of(Group::Interface));
        v.sort_unstable();
        v.dedup();
        v
    };
    let enabled = a.cfg("enable_support");
    let mut ev = Vec::new();
    let settings = format!(
        "Settings: enable_support = {}, support_type = {}, support_style = {}, build plate only = {}, threshold angle = {}",
        or_dash(enabled),
        or_dash(a.cfg("support_type")),
        or_dash(a.cfg("support_style")),
        or_dash(a.cfg("support_on_build_plate_only")),
        or_dash(a.cfg("support_threshold_angle")),
    );
    if sup_mm + int_mm <= 0.0 {
        ev.push("No support or support interface extrusion exists anywhere in the G-code.".to_string());
        if enabled == "1" {
            ev.push("Supports are switched on in the settings, but nothing was generated. Painted supports may be missing.".to_string());
        }
        ev.push(settings);
        out.push(Check { key: "supports", title: "Supports", status: Status::Missing, headline: "NO SUPPORT MATERIAL IN THIS FILE".into(), evidence: ev });
    } else {
        ev.push(format!("Support body: {} in layers {}", amount(a, Group::Support), ranges(&a.layers_of(Group::Support))));
        ev.push(format!("All support material spans layers {} of {}", ranges(&sup_layers), a.layer_count()));
        ev.push(format!("Support body printed with filament {}", filament_list(a, &a.filaments_of(Group::Support))));
        if a.has_object_labels && !real_objects.is_empty() {
            let with: Vec<String> = real_objects
                .iter()
                .filter(|o| o.mm[Group::Support.idx()] + o.mm[Group::Interface.idx()] > 0.0)
                .map(|o| format!("{} [layers {}]", object_label(a, o.id, &o.name), ranges(&o.support_layers)))
                .collect();
            let without: Vec<String> = real_objects
                .iter()
                .filter(|o| o.mm[Group::Support.idx()] + o.mm[Group::Interface.idx()] <= 0.0)
                .map(|o| object_label(a, o.id, &o.name))
                .collect();
            ev.push(format!("Objects WITH supports ({}): {}", with.len(), if with.is_empty() { "none".into() } else { with.join("; ") }));
            ev.push(format!("Objects with NO supports ({}): {}", without.len(), if without.is_empty() { "none".into() } else { without.join("; ") }));
        } else {
            ev.push("The G-code does not label individual objects, so supports cannot be split by object.".to_string());
        }
        ev.push(settings);
        let headline = format!("Supports generated: {} over {} layers", amount(a, Group::Support), sup_layers.len());
        out.push(Check { key: "supports", title: "Supports", status: Status::Fine, headline, evidence: ev });
    }

    // ---- Support interface
    let int_fil = a.filaments_of(Group::Interface);
    let model_fil = a.filaments_of(Group::Model);
    let used_filaments = a.filaments.iter().filter(|f| f.mm > 0.0).count();
    let mut ev = Vec::new();
    let int_settings = format!(
        "Settings: support_interface_filament = {} (0 = default), top layers = {}, bottom layers = {}, support_filament = {}",
        or_dash(a.cfg("support_interface_filament")),
        or_dash(a.cfg("support_interface_top_layers")),
        or_dash(a.cfg("support_interface_bottom_layers")),
        or_dash(a.cfg("support_filament")),
    );
    if int_mm <= 0.0 {
        ev.push("No support interface extrusion exists in the G-code.".to_string());
        ev.push(int_settings);
        out.push(Check { key: "interface", title: "Support interface", status: Status::Missing, headline: "No support interface layers".into(), evidence: ev });
    } else {
        ev.push(format!("Interface: {} in layers {}", amount(a, Group::Interface), ranges(&a.layers_of(Group::Interface))));
        ev.push(format!("Interface printed with filament {}", filament_list(a, &int_fil)));
        ev.push(format!("Model printed with filament {}", filament_list(a, &model_fil)));
        ev.push(int_settings);
        let shared: Vec<u32> = int_fil.iter().copied().filter(|f| model_fil.contains(f)).collect();
        if used_filaments > 1 && !shared.is_empty() {
            let headline = format!("Interface is printed in the SAME filament as the model: {}", filament_list(a, &shared));
            out.push(Check { key: "interface", title: "Support interface", status: Status::Look, headline, evidence: ev });
        } else {
            let headline = format!("Interface layers present, printed with filament {}", filament_list(a, &int_fil));
            out.push(Check { key: "interface", title: "Support interface", status: Status::Fine, headline, evidence: ev });
        }
    }

    // ---- Brim
    let brim_mm = a.mm_of(Group::Brim);
    let mut ev = Vec::new();
    let brim_settings = format!(
        "Settings: brim_type = {}, brim_width = {} mm, brim_object_gap = {} mm",
        or_dash(a.cfg("brim_type")),
        or_dash(a.cfg("brim_width")),
        or_dash(a.cfg("brim_object_gap")),
    );
    if brim_mm <= 0.0 {
        ev.push("No brim extrusion exists anywhere in the G-code.".to_string());
        ev.push(brim_settings);
        out.push(Check { key: "brim", title: "Brim", status: Status::Look, headline: "No brim on any object. Confirm that is intended.".into(), evidence: ev });
    } else {
        let mut with = Vec::new();
        for b in &a.brims {
            let name = a.objects.iter().find(|o| o.id == b.object).map(|o| o.name.clone()).unwrap_or_default();
            let size = format!("{} mm of filament, around X {}-{} Y {}-{}", trim_float(b.mm, 0), trim_float(b.bbox[0], 0), trim_float(b.bbox[2], 0), trim_float(b.bbox[1], 0), trim_float(b.bbox[3], 0));
            if b.object == 0 {
                match nearest_object(a, &b.bbox) {
                    Some(n) => with.push(format!("printed outside an object label, located at \"{n}\" [{size}]")),
                    None => with.push(format!("printed outside an object label [{size}]")),
                }
            } else {
                with.push(format!("{} [{size}]", object_label(a, b.object, &name)));
            }
        }
        ev.push(format!("Brim: {} in layers {}", amount(a, Group::Brim), ranges(&a.layers_of(Group::Brim))));
        ev.push(format!("Brim found on: {}", with.join("; ")));
        if a.has_object_labels {
            let brim_ids: Vec<u32> = a.brims.iter().map(|b| b.object).collect();
            let without: Vec<String> = real_objects.iter().filter(|o| !brim_ids.contains(&o.id)).map(|o| object_label(a, o.id, &o.name)).collect();
            if a.brims.iter().any(|b| b.object == 0) {
                ev.push("Some brim is printed outside object labels (Bambu Studio does this for brim ears), so the list of objects without brim may include the object it belongs to.".to_string());
            }
            ev.push(format!("Objects with no labelled brim ({}): {}", without.len(), if without.is_empty() { "none".into() } else { without.join("; ") }));
        }
        ev.push(brim_settings);
        let headline = format!("Brim present in {} place(s). Confirm it is on the parts that need it.", a.brims.len().max(1));
        out.push(Check { key: "brim", title: "Brim", status: Status::Look, headline, evidence: ev });
    }

    // ---- Filament swaps
    let mut ev = Vec::new();
    for ((from, to), n) in a.pair_counts() {
        ev.push(format!("{} -> {}: {} time(s)", a.filament_name(from), a.filament_name(to), n));
    }
    if let Some(f) = a.first_filament {
        ev.push(format!("The print starts with filament {}", a.filament_name(f)));
    }
    for f in &a.filaments {
        ev.push(format!(
            "Filament {}: {} m, about {} g, on nozzle T{}{}",
            a.filament_name(f.index),
            trim_float(f.mm / 1000.0, 2),
            trim_float(f.grams, 1),
            f.nozzle,
            if f.preset.is_empty() { String::new() } else { format!(", preset \"{}\"", f.preset) }
        ));
    }
    let change_layers: Vec<u32> = {
        let mut v: Vec<u32> = a.changes.iter().map(|c| c.layer).collect();
        v.dedup();
        v
    };
    if !change_layers.is_empty() {
        ev.push(format!("Changes happen in layers {}", ranges(&change_layers)));
    }
    let crossing = a.changes.iter().filter(|c| c.crosses_support()).count();
    if crossing > 0 {
        ev.push(format!("{crossing} of the changes switch between support material and model material"));
    }
    let (status, headline) = if a.changes.is_empty() && used_filaments > 1 {
        (Status::Look, format!("{used_filaments} filaments extrude but no filament change command was found"))
    } else if a.changes.is_empty() {
        (Status::Fine, "No filament changes (single filament print)".to_string())
    } else {
        (Status::Fine, format!("{} filament changes in total", a.changes.len()))
    };
    out.push(Check { key: "swaps", title: "Filament swaps", status, headline, evidence: ev });

    // ---- Overhangs printed over nothing
    let g = &a.geometry;
    if !g.is_empty() {
        let obj_name = |id: u32| -> String {
            let name = a.objects.iter().find(|o| o.id == id).map(|o| o.name.clone()).unwrap_or_default();
            object_label(a, id, &name)
        };
        let serious = g.serious();
        let severe: Vec<_> = serious.iter().filter(|p| p.severe()).collect();
        let total_unsupported: f64 = g.layers.iter().map(|l| l.unsupported_area).sum();
        let overhang_wall: f64 = g.layers.iter().map(|l| l.overhang_wall_area).sum();
        let mut ev = Vec::new();
        ev.push(format!(
            "Checked every layer against the one below it on a 1 mm grid. {} mm2 in total is printed with nothing within 1 mm underneath; {} patch(es) are big enough to matter (12 mm2 or more, reaching 3 mm or more from anything below).",
            trim_float(total_unsupported, 0),
            serious.len()
        ));
        for p in serious.iter().take(10) {
            ev.push(format!(
                "Layer {} (z {} mm): {} mm2 over nothing, reaching {} mm from the nearest thing underneath, at X {}-{} Y {}-{}, {}. {}",
                p.layer,
                trim_float(p.z, 2),
                trim_float(p.area, 0),
                trim_float(p.reach, 0),
                trim_float(p.bbox[0], 0),
                trim_float(p.bbox[2], 0),
                trim_float(p.bbox[1], 0),
                trim_float(p.bbox[3], 0),
                obj_name(p.object),
                if p.mostly_bridge() { "The slicer prints it as a bridge." } else { "The slicer does NOT treat it as a bridge." }
            ));
        }
        if serious.len() > 10 {
            ev.push(format!("... and {} more. All of them are on the map below.", serious.len() - 10));
        }
        for deg in [45u8, 60, 75] {
            let (with, without) = g.overhang_area(deg);
            ev.push(format!("Overhangs of {deg} degrees or more from vertical: {} mm2 without support under them, {} mm2 with support.", trim_float(without, 0), trim_float(with, 0)));
        }
        ev.push(format!("Walls the slicer itself marked as overhang: {} mm2 across {} layer(s).", trim_float(overhang_wall, 0), g.layers.iter().filter(|l| l.overhang_wall_area > 0.0).count()));
        ev.push("A bridge that is held at both ends can print fine without support. Sloped overhangs that still rest partly on the layer below are not flagged here.".to_string());
        let no_supports = sup_mm + int_mm <= 0.0;
        let (status, headline) = if !severe.is_empty() && no_supports {
            (Status::Missing, format!("{} LARGE AREA(S) PRINTED OVER NOTHING AND THERE ARE NO SUPPORTS", severe.len()))
        } else if !severe.is_empty() {
            (Status::Look, format!("{} large area(s) are printed over nothing, with no support under them", severe.len()))
        } else if !serious.is_empty() {
            (Status::Look, format!("{} area(s) are printed over nothing; check they are bridges you expect", serious.len()))
        } else {
            (Status::Fine, "Nothing sizeable is printed over thin air".to_string())
        };
        out.push(Check { key: "overhangs", title: "Overhangs without support", status, headline, evidence: ev });

        // ---- Bed contact
        let mut ev = Vec::new();
        let risky: Vec<_> = g.contacts.iter().filter(|c| c.risky()).collect();
        for c in &g.contacts {
            let brim = a.brims.iter().any(|b| b.object == c.object);
            ev.push(format!(
                "{}{}: touches the bed with {} mm2, footprint about {} x {} mm, {} mm tall, height is {}x the narrowest footprint width. {}{}",
                if c.risky() { "RISK - " } else { "" },
                obj_name(c.object),
                trim_float(c.area, 0),
                trim_float(c.width, 1),
                trim_float(c.length, 1),
                trim_float(c.height, 1),
                trim_float(c.slenderness(), 1),
                if brim { "Has a labelled brim." } else { "No labelled brim." },
                if c.support_area > 0.0 { format!(" Its supports add {} mm2 on the bed.", trim_float(c.support_area, 0)) } else { String::new() }
            ));
        }
        if g.contacts.is_empty() {
            ev.push("The G-code does not label objects, so bed contact cannot be worked out per object.".to_string());
        }
        ev.push("Flagged when an object is at least 15 mm tall and more than 5 times taller than its footprint is wide, or stands on less than 60 mm2 while being 25 mm or taller.".to_string());
        let (status, headline) = if risky.iter().any(|c| c.very_risky()) {
            (Status::Look, format!("{} object(s) are tall and stand on a very narrow footprint", risky.len()))
        } else if !risky.is_empty() {
            (Status::Look, format!("{} object(s) are tall for the area they stand on", risky.len()))
        } else {
            (Status::Fine, "Every object has a reasonable footprint for its height".to_string())
        };
        out.push(Check { key: "contact", title: "Bed contact", status, headline, evidence: ev });
    }
    out
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() {
        "-"
    } else {
        s
    }
}

/// Cooling, duct and temperature changes that were not part of a filament change,
/// grouped so that a fan toggling on every bridge is one row and not a thousand.
#[derive(Clone, Debug)]
pub struct ChangeGroup {
    pub phase: Phase,
    pub out: usize,
    pub old: f32,
    pub new: f32,
    pub feature: String,
    pub comment: String,
    pub layers: Vec<u32>,
    pub events: Vec<usize>,
}

pub fn other_changes(a: &Analysis) -> Vec<ChangeGroup> {
    let mut map: BTreeMap<(u8, usize, i64, i64, String, String), ChangeGroup> = BTreeMap::new();
    for (i, e) in a.events.iter().enumerate() {
        if e.change.is_some() {
            continue;
        }
        let feature = e.feature.map(|f| a.features[f].name.clone()).unwrap_or_default();
        let key_f = |v: f32| if v.is_nan() { i64::MIN } else { (v * 10.0) as i64 };
        let phase = match e.phase {
            Phase::Start => 0u8,
            Phase::Print => 1,
            Phase::End => 2,
        };
        let key = (phase, e.out, key_f(e.old), key_f(e.new), feature.clone(), e.comment.clone());
        let g = map.entry(key).or_insert_with(|| ChangeGroup {
            phase: e.phase,
            out: e.out,
            old: e.old,
            new: e.new,
            feature,
            comment: e.comment.clone(),
            layers: Vec::new(),
            events: Vec::new(),
        });
        if e.phase == Phase::Print && g.layers.last() != Some(&e.layer) {
            g.layers.push(e.layer);
        }
        g.events.push(i);
    }
    let mut v: Vec<ChangeGroup> = map.into_values().collect();
    v.sort_by(|a, b| {
        let p = |g: &ChangeGroup| match g.phase {
            Phase::Print => 0,
            Phase::Start => 1,
            Phase::End => 2,
        };
        p(a).cmp(&p(b)).then(a.out.cmp(&b.out)).then(b.events.len().cmp(&a.events.len()))
    });
    v
}
