//! The demonstration cases: each one has a known mistake, and the checklist must say so.

use printcheck::analysis::{analyze, Analysis, Group, PlateMeta};
use printcheck::cases;
use printcheck::checks::{checks, Status};
use printcheck::mapping::Mapping;
use std::io::{BufReader, Cursor};
use std::path::PathBuf;

fn trimmed(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples").join("trimmed").join(name)
}

fn load(path: &std::path::Path) -> Analysis {
    analyze(BufReader::new(std::fs::File::open(path).unwrap()), &Mapping::builtin(), PlateMeta::default()).unwrap()
}

fn status(a: &Analysis, key: &str) -> Status {
    checks(a).into_iter().find(|c| c.key == key).unwrap_or_else(|| panic!("no check {key}")).status
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("printcheck-showcase-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn good_print_passes() {
    let a = load(&trimmed("ams_ht_plate_1.gcode"));
    assert_eq!(status(&a, "supports"), Status::Fine);
    assert_eq!(status(&a, "interface"), Status::Fine);
    assert_eq!(status(&a, "swaps"), Status::Fine);
    assert_eq!(a.changes.len(), 12);
}

#[test]
fn forgotten_supports_are_caught() {
    let out = temp("no-supports.gcode");
    let removed = cases::strip_supports(&trimmed("project_plate_2.gcode"), &out).unwrap();
    assert!(removed > 1000, "support moves were removed ({removed})");
    let a = load(&out);
    assert_eq!(a.mm_of(Group::Support), 0.0);
    assert_eq!(a.mm_of(Group::Interface), 0.0);
    assert!(a.mm_of(Group::Model) > 0.0, "the model is still there");
    assert_eq!(a.layer_count(), 602, "the layer structure is untouched");
    assert_eq!(status(&a, "supports"), Status::Missing);
    assert_eq!(status(&a, "interface"), Status::Missing);
    // Supports are still switched on in the settings, which is the giveaway for forgotten painted supports.
    assert_eq!(a.cfg("enable_support"), "1");
    let supports = checks(&a).into_iter().find(|c| c.key == "supports").unwrap();
    assert!(supports.evidence.iter().any(|e| e.contains("switched on in the settings")));
}

#[test]
fn interface_in_the_model_filament_is_flagged() {
    let out = temp("interface.gcode");
    let removed = cases::interface_in_model_filament(&trimmed("ams_ht_plate_1.gcode"), &out).unwrap();
    assert_eq!(removed, 10, "ten of the twelve filament switches were removed");
    let a = load(&out);
    assert_eq!(a.changes.len(), 2);
    assert_eq!(a.filaments_of(Group::Interface), vec![0, 1], "interface is now printed in both filaments");
    assert_eq!(a.filaments_of(Group::Model), vec![0]);
    assert_eq!(status(&a, "supports"), Status::Fine);
    assert_eq!(status(&a, "interface"), Status::Look);
}

#[test]
fn tall_thin_wall_is_a_bed_contact_risk_and_has_no_supports() {
    let a = analyze(Cursor::new(cases::tall_thin_wall().into_bytes()), &Mapping::builtin(), PlateMeta::default()).unwrap();
    assert_eq!(a.layer_count(), 200);
    assert_eq!(status(&a, "supports"), Status::Missing);
    assert_eq!(status(&a, "contact"), Status::Look);
    let wall = a.geometry.contacts.iter().find(|c| c.object == 2).unwrap();
    assert!(wall.very_risky(), "the wall: {} mm tall on a {} mm wide footprint", wall.height, wall.width);
    let block = a.geometry.contacts.iter().find(|c| c.object == 1).unwrap();
    assert!(!block.risky(), "the block is fine");
    // Nothing is printed over thin air in this one.
    assert_ne!(status(&a, "overhangs"), Status::Missing);
}

#[test]
fn the_two_samples_cool_the_interface_differently() {
    let part = |a: &Analysis| a.outputs.iter().position(|o| o.key == "part").unwrap();
    let no_fan = load(&trimmed("ams_ht_plate_1.gcode"));
    let full_fan = load(&trimmed("project_plate_2.gcode"));
    assert_eq!(no_fan.changes[0].after[part(&no_fan)], 0.0, "the NO FAN PLA preset keeps the part fan off");
    assert_eq!(full_fan.changes[0].after[part(&full_fan)], 100.0, "the normal PLA preset runs it at full speed");
}
