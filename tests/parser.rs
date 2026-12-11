use printcheck::analysis::{analyze, Analysis, Group, OutputKind, Phase, PlateMeta};
use printcheck::checks::{checks, Status};
use printcheck::mapping::Mapping;
use std::io::{BufReader, Cursor, Write};
use std::path::PathBuf;

fn sample(name: &str) -> Analysis {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples").join("trimmed").join(name);
    let f = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    analyze(BufReader::new(f), &Mapping::builtin(), PlateMeta::default()).unwrap()
}

fn parse(text: &str) -> Analysis {
    analyze(Cursor::new(text.as_bytes().to_vec()), &Mapping::builtin(), PlateMeta::default()).unwrap()
}

fn out(a: &Analysis, key: &str) -> usize {
    a.outputs.iter().position(|o| o.key == key).unwrap_or_else(|| panic!("no output {key}"))
}

fn status(a: &Analysis, key: &str) -> Status {
    checks(a).into_iter().find(|c| c.key == key).unwrap().status
}

// ---------------------------------------------------------------- sample 1

#[test]
fn sample1_structure() {
    let a = sample("ams_ht_plate_1.gcode");
    assert_eq!(a.layer_count(), 172);
    assert_eq!(a.header_layers, Some(172));
    assert_eq!(a.printer, "Bambu Lab X2D");
    assert_eq!(a.total_min, Some(333.0));
    assert!(a.config.len() > 500, "config block parsed");
    assert_eq!(a.cfg("support_type"), "normal(auto)");
    assert!(a.has_object_labels);
}

#[test]
fn sample1_filament_changes() {
    let a = sample("ams_ht_plate_1.gcode");
    assert_eq!(a.changes.len(), 12);
    assert_eq!(a.pair_counts(), vec![((0, 1), 6), ((1, 0), 6)]);
    assert_eq!(a.first_filament, Some(0));
    let layers: Vec<u32> = a.changes.iter().map(|c| c.layer).collect();
    assert_eq!(layers, vec![40, 41, 42, 43, 81, 82, 83, 84, 85, 86, 106, 107]);
    // Changes in the start G-code (loading both nozzles) are not counted.
    assert!(a.changes.iter().all(|c| c.layer >= 1));
    assert!(a.changes.iter().all(|c| c.crosses_support()));
    assert_eq!(a.changes[0].to_feature, "Support interface");
}

#[test]
fn sample1_extrusion_types() {
    let a = sample("ams_ht_plate_1.gcode");
    for g in [Group::Model, Group::Support, Group::Interface, Group::Brim, Group::Tower] {
        assert!(a.mm_of(g) > 0.0, "{:?} has extrusion", g);
    }
    assert!(a.features.iter().all(|f| f.mapped), "every feature of the sample is in the mapping");
    assert_eq!(a.filaments_of(Group::Interface), vec![1]);
    assert_eq!(a.filaments_of(Group::Model), vec![0]);
    assert_eq!(a.filaments_of(Group::Support), vec![0]);
    assert_eq!(a.layers_of(Group::Interface), vec![40, 41, 42, 81, 82, 83, 84, 85, 106, 107]);
    assert_eq!(a.layers_of(Group::Brim), vec![1]);
    let brim_objects: Vec<u32> = a.brims.iter().map(|b| b.object).collect();
    assert_eq!(brim_objects, vec![501, 523]);
    let with_support: Vec<u32> = a.objects.iter().filter(|o| o.mm[Group::Support.idx()] > 0.0).map(|o| o.id).collect();
    assert_eq!(with_support, vec![457, 479]);
}

#[test]
fn sample1_fans_duct_and_temperature() {
    let a = sample("ams_ht_plate_1.gcode");
    for key in ["part", "aux", "exhaust", "filter", "duct", "nozzle0", "nozzle1"] {
        out(&a, key);
    }
    assert_eq!(a.outputs[out(&a, "duct")].kind, OutputKind::Duct);
    // The vent is closed for the whole print (M145 P1) and opened in the end G-code.
    let duct = out(&a, "duct");
    assert!(a.print_layers().all(|l| l.min[duct] == 1.0 && l.max[duct] == 1.0));
    assert!(a.events.iter().any(|e| e.out == duct && e.phase == Phase::End && e.new == 0.0));
    // Part fan: 30 % and 50 % only, M106 S76.5 / S127.5.
    let part = out(&a, "part");
    let max = a.print_layers().map(|l| l.max[part]).fold(0.0, f32::max);
    assert_eq!(max, 50.0);
    // M106 P2 S102 at layer 1 = 40 % aux.
    let aux = out(&a, "aux");
    assert_eq!(a.layers.iter().find(|l| l.layer == 1).unwrap().max[aux], 40.0);
    // T in M104 is the physical nozzle: filament 1 (PETG) is on T1, filament 2 (PLA) on T0.
    assert_eq!(a.filament(0).unwrap().nozzle, 1);
    assert_eq!(a.filament(1).unwrap().nozzle, 0);
    let c = &a.changes[0];
    assert_eq!(c.after[out(&a, "nozzle0")], 220.0, "PLA nozzle at PLA temperature after the change");
    assert_eq!(c.before[out(&a, "nozzle1")], 250.0, "PETG nozzle at PETG temperature before the change");
    assert_eq!(c.before[part], 30.0);
    assert_eq!(c.after[part], 0.0, "this PLA profile prints the interface without fan");
}

#[test]
fn sample1_unknown_commands_and_checks() {
    let a = sample("ams_ht_plate_1.gcode");
    let unknown: Vec<&str> = a.unknown.iter().map(|u| u.cmd.as_str()).collect();
    for cmd in ["M620.10", "M620.11", "M620.15", "SYNC", "M632", "M633"] {
        assert!(unknown.contains(&cmd), "{cmd} is reported as unrecognised");
    }
    for cmd in ["M106", "M104", "G1", "M620", "M73"] {
        assert!(!unknown.contains(&cmd), "{cmd} is known");
    }
    assert_eq!(status(&a, "supports"), Status::Fine);
    assert_eq!(status(&a, "interface"), Status::Fine);
    assert_eq!(status(&a, "brim"), Status::Look);
    assert_eq!(status(&a, "swaps"), Status::Fine);
}

// ---------------------------------------------------------------- sample 2

#[test]
fn sample2_structure() {
    let a = sample("project_plate_2.gcode");
    assert_eq!(a.layer_count(), 602);
    assert_eq!(a.changes.len(), 28);
    assert_eq!(a.pair_counts(), vec![((0, 1), 14), ((1, 0), 14)]);
    assert_eq!(a.cfg("support_type"), "normal(manual)");
    assert_eq!(a.cfg("brim_type"), "brim_ears");
    assert_eq!(a.filaments_of(Group::Interface), vec![1]);
    assert_eq!(status(&a, "supports"), Status::Fine);
    assert_eq!(status(&a, "interface"), Status::Fine);
    // This PLA profile runs the part fan at 100 % on the interface.
    let part = out(&a, "part");
    assert_eq!(a.changes[0].after[part], 100.0);
    assert_eq!(a.changes[0].before[part], 30.0);
}

// ---------------------------------------------------------------- synthetic

const HEAD: &str = "; HEADER_BLOCK_START\n; BambuStudio 02.09.02.65\n; total layer number: 3\n; filament_density: 1.25,1.25\n; filament_diameter: 1.75,1.75\n; HEADER_BLOCK_END\n\n; CONFIG_BLOCK_START\n; enable_support = 1\n; filament_map = 1,2\n; physical_extruder_map = 1,0\n; filament_type = PETG;PLA\n; printable_area = 0x0,256x0,256x256,0x256\n; initial_layer_print_height = 0.2\n; CONFIG_BLOCK_END\n\n; EXECUTABLE_BLOCK_START\nM83\nM106 P2 S0\n;VT0 H-1\n; MACHINE_START_GCODE_END\n";

fn square(x: f64, y: f64, size: f64, e: f64) -> String {
    format!("G1 X{x} Y{y} F6000\nG1 X{} Y{y} E{e}\nG1 X{} Y{} E{e}\nG1 X{x} Y{} E{e}\nG1 X{x} Y{y} E{e}\n", x + size, x + size, y + size, y + size)
}

fn layer(n: u32, body: &str) -> String {
    format!("; CHANGE_LAYER\n; Z_HEIGHT: {}\n; LAYER_HEIGHT: 0.2\nM73 L{n}\n{body}", n as f64 * 0.2)
}

#[test]
fn no_supports_is_missing() {
    let mut g = String::from(HEAD);
    for n in 1..=3 {
        g.push_str(&layer(n, &format!("; FEATURE: Outer wall\n{}", square(50.0, 50.0, 20.0, 1.0))));
    }
    let a = parse(&g);
    assert_eq!(a.layer_count(), 3);
    assert_eq!(status(&a, "supports"), Status::Missing);
    assert_eq!(status(&a, "interface"), Status::Missing);
    assert_eq!(status(&a, "brim"), Status::Look);
    assert!(a.changes.is_empty());
}

#[test]
fn interface_in_model_filament_needs_a_look() {
    let mut g = String::from(HEAD);
    g.push_str(&layer(1, &format!("; FEATURE: Outer wall\n{}; FEATURE: Support\n{}", square(50.0, 50.0, 20.0, 1.0), square(100.0, 50.0, 10.0, 1.0))));
    // Layer 2: interface printed with the model filament, then a real change to filament 2.
    g.push_str(&layer(2, &format!("; FEATURE: Support interface\n{}M620 S1A\nM106 P1 S0\nT1 H-1\nM621 S1A\n; FEATURE: Support\n{}", square(100.0, 50.0, 10.0, 1.0), square(100.0, 50.0, 10.0, 1.0))));
    let a = parse(&g);
    assert_eq!(a.changes.len(), 1);
    assert_eq!((a.changes[0].from, a.changes[0].to), (0, 1));
    assert_eq!(a.filaments_of(Group::Interface), vec![0]);
    assert_eq!(status(&a, "supports"), Status::Fine);
    assert_eq!(status(&a, "interface"), Status::Look);
}

#[test]
fn fan_changes_are_tracked_per_layer() {
    let mut g = String::from(HEAD);
    g.push_str(&layer(1, &format!("M106 S0\n; FEATURE: Outer wall\n{}", square(50.0, 50.0, 20.0, 1.0))));
    g.push_str(&layer(2, &format!("; FEATURE: Outer wall\nM106 S127.5\n{}M106 S255\n{}M106 P3 S51\nM145 P0\nM106 P7 S10\n", square(50.0, 50.0, 20.0, 1.0), square(50.0, 50.0, 20.0, 1.0))));
    let a = parse(&g);
    let part = out(&a, "part");
    let l2 = a.layers.iter().find(|l| l.layer == 2).unwrap();
    assert_eq!((l2.min[part], l2.max[part], l2.start[part], l2.end[part]), (0.0, 100.0, 0.0, 100.0));
    assert_eq!(l2.end[out(&a, "exhaust")], 20.0);
    assert_eq!(l2.end[out(&a, "duct")], 0.0);
    assert!(a.unknown.iter().any(|u| u.cmd == "M106 P7"), "a fan index outside the mapping is reported");
    let events: Vec<f32> = a.events.iter().filter(|e| e.out == part && e.layer == 2).map(|e| e.new).collect();
    assert_eq!(events, vec![50.0, 100.0]);
}

#[test]
fn shelf_in_mid_air_is_flagged_and_supported_shelf_is_not() {
    let shelf = |with_support: bool| {
        let mut g = String::from(HEAD);
        let sup = if with_support { format!("; FEATURE: Support\n{}{}{}", square(82.0, 52.0, 26.0, 1.0), square(88.0, 58.0, 14.0, 1.0), square(92.0, 62.0, 6.0, 1.0)) } else { String::new() };
        g.push_str(&layer(1, &format!("; FEATURE: Outer wall\n{}{sup}", square(50.0, 50.0, 30.0, 1.0))));
        g.push_str(&layer(2, &format!("; FEATURE: Outer wall\n{}{sup}", square(50.0, 50.0, 30.0, 1.0))));
        // Layer 3: the part suddenly extends 30 mm to the right.
        let mut body = String::from("; FEATURE: Outer wall\n");
        body.push_str(&square(50.0, 50.0, 30.0, 1.0));
        body.push_str("; FEATURE: Bridge\n");
        let mut y = 51.0;
        while y < 80.0 {
            body.push_str(&format!("G1 X80 Y{y} F6000\nG1 X110 Y{y} E1\n"));
            y += 1.0;
        }
        g.push_str(&layer(3, &body));
        parse(&g)
    };
    let bare = shelf(false);
    let patches = bare.geometry.serious();
    assert_eq!(patches.len(), 1, "one unsupported shelf");
    assert_eq!(patches[0].layer, 3);
    assert!(patches[0].area > 600.0, "area {}", patches[0].area);
    assert!(patches[0].reach > 20.0, "reach {}", patches[0].reach);
    assert!(patches[0].mostly_bridge());
    assert_eq!(status(&bare, "overhangs"), Status::Missing, "large overhang and no supports at all");

    let held = shelf(true);
    assert!(held.geometry.patches.iter().all(|p| !p.severe()), "supports underneath: nothing severe");
    assert_ne!(status(&held, "overhangs"), Status::Missing);
}

#[test]
fn tall_thin_wall_is_a_bed_contact_risk() {
    let mut g = String::from(HEAD);
    for n in 1..=150 {
        g.push_str(&layer(n, "; start printing object, unique label id: 7\n; FEATURE: Outer wall\nG1 X50 Y50 F6000\nG1 X90 Y50 E1.3\nG1 X90 Y50.8 E0.03\nG1 X50 Y50.8 E1.3\nG1 X50 Y50 E0.03\n; stop printing object, unique label id: 7\n"));
    }
    let a = parse(&g);
    let c = a.geometry.contacts.iter().find(|c| c.object == 7).unwrap();
    assert!((c.height - 30.0).abs() < 0.01, "height {}", c.height);
    assert!(c.width < 2.0 && c.length > 30.0, "footprint {} x {}", c.width, c.length);
    assert!(c.very_risky());
    assert_eq!(status(&a, "contact"), Status::Look);
}

// ---------------------------------------------------------------- files

#[test]
fn three_mf_with_two_plates_and_plain_gcode() {
    let dir = std::env::temp_dir().join(format!("printcheck-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let gcode = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/trimmed/ams_ht_plate_1.gcode")).unwrap();

    let three = dir.join("two plates.gcode.3mf");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&three).unwrap());
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("Metadata/plate_1.gcode", opt).unwrap();
        z.write_all(&gcode).unwrap();
        z.start_file("Metadata/plate_3.gcode", opt).unwrap();
        z.write_all(&gcode).unwrap();
        z.start_file("Metadata/slice_info.config", opt).unwrap();
        z.write_all(b"<config><plate><metadata key=\"index\" value=\"1\"/><object identify_id=\"457\" name=\"Tray &amp; lid\" skipped=\"false\" /></plate><plate><metadata key=\"index\" value=\"3\"/><object identify_id=\"457\" name=\"Other\" skipped=\"false\" /></plate></config>").unwrap();
        z.start_file("Metadata/plate_1.json", opt).unwrap();
        z.write_all(br#"{"bbox_objects":[{"bbox":[28.0,120.0,254.0,245.0],"name":"Tray & lid"},{"bbox":[0,0,1,1],"name":"wipe_tower"}]}"#).unwrap();
        z.finish().unwrap();
    }
    let out_dir = dir.join("job");
    let plates = printcheck::source::extract_plates(&three, &out_dir, "two plates").unwrap();
    assert_eq!(plates.iter().map(|p| p.index).collect::<Vec<_>>(), vec![1, 3]);
    assert_eq!(plates[0].meta.object_names.get(&457).map(|s| s.as_str()), Some("Tray & lid"));
    assert_eq!(plates[1].meta.object_names.get(&457).map(|s| s.as_str()), Some("Other"));
    assert_eq!(plates[0].meta.object_boxes.len(), 1);
    for p in &plates {
        let a = analyze(BufReader::new(std::fs::File::open(&p.gcode).unwrap()), &Mapping::builtin(), p.meta.clone()).unwrap();
        assert_eq!(a.layer_count(), 172);
        assert_eq!(a.changes.len(), 12);
        let files = printcheck::report::write_plate(&out_dir, &a).unwrap();
        assert!(files.iter().any(|f| f == &format!("plate_{}_summary.md", p.index)));
    }
    assert_eq!(a_name(&plates[0]), "Tray & lid");

    // A plain .gcode is moved, not copied.
    let plain = dir.join("plain.gcode");
    std::fs::write(&plain, &gcode).unwrap();
    let out2 = dir.join("job2");
    let plates = printcheck::source::extract_plates(&plain, &out2, "plain").unwrap();
    assert_eq!(plates.len(), 1);
    assert!(!plain.exists(), "the plain G-code left its original place");
    assert!(plates[0].gcode.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn a_name(p: &printcheck::source::Plate) -> String {
    let a = analyze(BufReader::new(std::fs::File::open(&p.gcode).unwrap()), &Mapping::builtin(), p.meta.clone()).unwrap();
    a.objects.iter().find(|o| o.id == 457).unwrap().name.clone()
}

#[test]
fn mapping_file_can_be_edited() {
    let text = printcheck::mapping::DEFAULT_MAPPING.replace("label = \"Auxiliary fan\"", "label = \"Left side fan\"").replace("\"Support interface\" = \"interface\"", "\"Support interface\" = \"support\"");
    let map = Mapping::parse(&text).unwrap();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/trimmed/ams_ht_plate_1.gcode");
    let a = analyze(BufReader::new(std::fs::File::open(path).unwrap()), &map, PlateMeta::default()).unwrap();
    assert_eq!(a.outputs[out(&a, "aux")].label, "Left side fan");
    assert_eq!(a.mm_of(Group::Interface), 0.0);
    assert!(Mapping::parse("this is not toml [").is_err());
}

#[test]
fn trimming_keeps_structure() {
    let dir = std::env::temp_dir().join(format!("printcheck-trim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/trimmed/ams_ht_plate_1.gcode");
    let dst = dir.join("t.gcode");
    let (total, kept) = printcheck::trim::trim_file(&src, &dst, 1).unwrap();
    assert!(kept < total);
    let a = analyze(BufReader::new(std::fs::File::open(&dst).unwrap()), &Mapping::builtin(), PlateMeta::default()).unwrap();
    assert_eq!(a.layer_count(), 172);
    assert_eq!(a.changes.len(), 12);
    let _ = std::fs::remove_dir_all(&dir);
}
