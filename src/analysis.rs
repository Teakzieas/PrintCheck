//! Streaming G-code analysis. Reads the file once, line by line, and never
//! holds more than one line of it in memory.

use crate::geometry::{self, GeoBuilder, Geometry, Kind};
use crate::mapping::Mapping;
use anyhow::Result;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::BufRead;

// ---------------------------------------------------------------- groups

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Group {
    Model,
    Support,
    Interface,
    Brim,
    Skirt,
    Tower,
    Custom,
}

pub const GROUPS: [Group; 7] = [
    Group::Model,
    Group::Support,
    Group::Interface,
    Group::Brim,
    Group::Skirt,
    Group::Tower,
    Group::Custom,
];

impl Group {
    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn label(self) -> &'static str {
        match self {
            Group::Model => "model",
            Group::Support => "support",
            Group::Interface => "support interface",
            Group::Brim => "brim",
            Group::Skirt => "skirt",
            Group::Tower => "prime tower",
            Group::Custom => "custom",
        }
    }
    pub fn parse(s: &str) -> Option<Group> {
        Some(match s {
            "model" => Group::Model,
            "support" => Group::Support,
            "interface" => Group::Interface,
            "brim" => Group::Brim,
            "skirt" => Group::Skirt,
            "tower" => Group::Tower,
            "custom" => Group::Custom,
            _ => return None,
        })
    }
    /// Part of what ends up on the plate as the print (not purge, not start/end G-code).
    pub fn is_print(self) -> bool {
        !matches!(self, Group::Tower | Group::Custom)
    }
    pub fn is_support(self) -> bool {
        matches!(self, Group::Support | Group::Interface)
    }
}

// ---------------------------------------------------------------- model

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutputKind {
    Fan,
    Duct,
    Temp,
}

#[derive(Clone, Debug)]
pub struct OutputDef {
    pub key: String,
    pub label: String,
    pub kind: OutputKind,
    /// Duct state names by value.
    pub states: BTreeMap<i64, String>,
}

impl OutputDef {
    pub fn unit(&self) -> &'static str {
        match self.kind {
            OutputKind::Fan => "%",
            OutputKind::Duct => "",
            OutputKind::Temp => "C",
        }
    }
    pub fn fmt(&self, v: f32) -> String {
        if v.is_nan() {
            return "-".into();
        }
        match self.kind {
            OutputKind::Fan => format!("{}%", trim_float(v as f64, 1)),
            OutputKind::Temp => format!("{} C", trim_float(v as f64, 0)),
            OutputKind::Duct => self
                .states
                .get(&(v as i64))
                .cloned()
                .unwrap_or_else(|| format!("state {}", v as i64)),
        }
    }
}

pub fn trim_float(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Start,
    Print,
    End,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub line: u64,
    pub layer: u32,
    pub phase: Phase,
    /// Minutes since the start of the print.
    pub t: f64,
    /// Position inside the layer, 0..1.
    pub frac: f32,
    pub out: usize,
    pub old: f32,
    pub new: f32,
    /// Index into `Analysis::features`, if an extrusion type was active.
    pub feature: Option<usize>,
    /// Index into `Analysis::changes` if this happened as part of a filament change.
    pub change: Option<usize>,
    pub comment: String,
    naive: f64,
}

#[derive(Clone, Debug)]
pub struct FilamentChange {
    pub line: u64,
    pub layer: u32,
    pub t: f64,
    pub frac: f32,
    pub from: u32,
    pub to: u32,
    pub before: Vec<f32>,
    pub after: Vec<f32>,
    pub from_group: Option<Group>,
    pub to_group: Option<Group>,
    pub from_feature: String,
    pub to_feature: String,
    /// Set when one of the two filaments is only ever used for supports.
    pub material_switch: bool,
    naive: f64,
}

impl FilamentChange {
    /// True when the print goes from support material to model material or back.
    pub fn crosses_support(&self) -> bool {
        self.material_switch
            || match (self.from_group, self.to_group) {
                (Some(a), Some(b)) => a.is_support() != b.is_support(),
                _ => false,
            }
    }
}

#[derive(Clone, Debug)]
pub struct LayerStat {
    pub layer: u32,
    pub z: f64,
    pub line: u64,
    pub t_start: f64,
    pub t_end: f64,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
    pub start: Vec<f32>,
    pub end: Vec<f32>,
    /// Filament that was active at the start of the layer.
    pub filament_start: Option<u32>,
    /// Filaments that extruded in this layer.
    pub filaments: Vec<u32>,
    /// Net filament extruded per group, in mm of filament.
    pub mm: [f64; 7],
    naive_start: f64,
    naive_end: f64,
}

#[derive(Clone, Debug)]
pub struct FeatureStat {
    pub name: String,
    pub group: Group,
    pub mapped: bool,
    pub kind: Kind,
    pub mm_by_filament: BTreeMap<u32, f64>,
    pub layers: Vec<u32>,
    pub count: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ObjectStat {
    pub id: u32,
    pub name: String,
    pub mm: [f64; 7],
    pub support_layers: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct FilamentInfo {
    /// 0-based index as used by `T<n>`.
    pub index: u32,
    pub kind: String,
    pub colour: String,
    pub preset: String,
    /// Physical nozzle this filament prints from.
    pub nozzle: u32,
    pub mm: f64,
    pub grams: f64,
    pub mm_by_group: [f64; 7],
}

#[derive(Clone, Debug)]
pub struct UnknownCmd {
    pub cmd: String,
    pub count: u64,
    pub first_line: u64,
    pub example: String,
    pub contexts: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BrimRegion {
    pub object: u32,
    pub mm: f64,
    pub bbox: [f64; 4],
}

#[derive(Clone, Debug, Default)]
pub struct PlateMeta {
    pub source_name: String,
    pub plate: u32,
    pub object_names: HashMap<u32, String>,
    /// Object name and XY bounding box [x0, y0, x1, y1] from the 3MF.
    pub object_boxes: Vec<(String, [f64; 4])>,
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub meta: PlateMeta,
    pub slicer: String,
    pub printer: String,
    pub line_count: u64,
    pub header_layers: Option<u32>,
    pub total_min: Option<f64>,
    pub config: BTreeMap<String, String>,
    pub header: BTreeMap<String, String>,
    pub outputs: Vec<OutputDef>,
    pub layers: Vec<LayerStat>,
    pub events: Vec<Event>,
    pub changes: Vec<FilamentChange>,
    pub features: Vec<FeatureStat>,
    pub objects: Vec<ObjectStat>,
    pub filaments: Vec<FilamentInfo>,
    pub unknown: Vec<UnknownCmd>,
    pub brims: Vec<BrimRegion>,
    pub first_filament: Option<u32>,
    pub has_object_labels: bool,
    pub geometry: Geometry,
}

impl Analysis {
    /// Layers of the actual print (without the start and end G-code pseudo layers).
    pub fn print_layers(&self) -> impl Iterator<Item = &LayerStat> {
        let n = self.layer_count();
        self.layers.iter().filter(move |l| l.layer >= 1 && l.layer <= n)
    }
    pub fn layer_count(&self) -> u32 {
        self.layers.iter().map(|l| l.layer).filter(|l| *l < END_LAYER).max().unwrap_or(0)
    }
    pub fn cfg(&self, key: &str) -> &str {
        self.config.get(key).map(|s| s.as_str()).unwrap_or("")
    }
    pub fn mm_of(&self, g: Group) -> f64 {
        self.features.iter().filter(|f| f.group == g).map(|f| f.mm_by_filament.values().sum::<f64>()).sum()
    }
    pub fn layers_of(&self, g: Group) -> Vec<u32> {
        let mut v: Vec<u32> = self.features.iter().filter(|f| f.group == g).flat_map(|f| f.layers.iter().copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    pub fn filaments_of(&self, g: Group) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .features
            .iter()
            .filter(|f| f.group == g)
            .flat_map(|f| f.mm_by_filament.iter().filter(|(_, mm)| **mm > 0.0).map(|(k, _)| *k))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    pub fn filament(&self, idx: u32) -> Option<&FilamentInfo> {
        self.filaments.iter().find(|f| f.index == idx)
    }
    /// "1 (PETG)" style name. Filaments are shown 1-based, as in Bambu Studio.
    pub fn filament_name(&self, idx: u32) -> String {
        match self.filament(idx) {
            Some(f) if !f.kind.is_empty() => format!("{} ({})", idx + 1, f.kind),
            _ => format!("{}", idx + 1),
        }
    }
    pub fn grams(&self, filament: u32, mm: f64) -> f64 {
        let d = list_f64(self.header.get("filament_diameter").map(|s| s.as_str()).unwrap_or(""), filament as usize).unwrap_or(1.75);
        let rho = list_f64(self.header.get("filament_density").map(|s| s.as_str()).unwrap_or(""), filament as usize).unwrap_or(1.25);
        mm * std::f64::consts::PI * (d / 2.0) * (d / 2.0) * rho / 1000.0
    }
    pub fn pair_counts(&self) -> Vec<((u32, u32), usize)> {
        let mut m: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for c in &self.changes {
            *m.entry((c.from, c.to)).or_default() += 1;
        }
        m.into_iter().collect()
    }
}

/// Pseudo layer number used for everything after the end-of-print marker.
pub const END_LAYER: u32 = u32::MAX;

/// Turns a sorted list of layers into "3-8, 12, 40-44".
pub fn ranges(layers: &[u32]) -> String {
    if layers.is_empty() {
        return "none".into();
    }
    let mut out = Vec::new();
    let mut a = layers[0];
    let mut b = a;
    for &l in &layers[1..] {
        if l == b + 1 {
            b = l;
        } else if l != b {
            out.push((a, b));
            a = l;
            b = l;
        }
    }
    out.push((a, b));
    let total = out.len();
    let mut s: Vec<String> = out
        .iter()
        .take(12)
        .map(|(a, b)| if a == b { format!("{a}") } else { format!("{a}-{b}") })
        .collect();
    if total > 12 {
        s.push(format!("... ({} ranges, last layer {})", total, out[total - 1].1));
    }
    s.join(", ")
}

/// Splits a Bambu config list ("a;b;c" or "a,b,c", optionally quoted).
pub fn split_list(v: &str) -> Vec<String> {
    let sep = if v.contains(';') { ';' } else { ',' };
    v.split(sep).map(|s| s.trim().trim_matches('"').to_string()).collect()
}

fn list_f64(v: &str, i: usize) -> Option<f64> {
    split_list(v).get(i).and_then(|s| s.parse().ok())
}

// ---------------------------------------------------------------- parser

struct Parser<'a> {
    map: &'a Mapping,
    a: Analysis,
    // lookup tables
    fan_by_cmd: HashMap<(String, i64), (usize, f64)>,
    fan_default: HashMap<String, i64>,
    duct_by_cmd: HashMap<String, (usize, String)>,
    temp_cmds: Vec<String>,
    temp_by_nozzle: HashMap<u32, usize>,
    feature_idx: HashMap<String, usize>,
    object_idx: HashMap<u32, usize>,
    filament_nozzle: Vec<u32>,
    maps_ready: bool,
    // state
    section: u8, // 0 none, 1 header, 2 config, 3 executable
    line: u64,
    phase: Phase,
    saw_print_start: bool,
    layer: u32,
    cur: Vec<f32>,
    lmin: Vec<f32>,
    lmax: Vec<f32>,
    lstart: Vec<f32>,
    layer_open: Option<LayerStat>,
    feature: Option<usize>,
    object: u32,
    filament: Option<u32>,
    // motion
    x: f64,
    y: f64,
    z: f64,
    feed: f64,
    relative_e: bool,
    last_e: f64,
    retract_debt: f64,
    naive: f64,
    anchors: Vec<(f64, f64)>,
    // filament change tracking
    since_print: Vec<usize>,
    pending_change: Option<usize>,
    last_print_state: Vec<f32>,
    last_print_group: Option<Group>,
    last_print_feature: String,
    state_dirty: bool,
    in_change_block: bool,
    // unknown commands
    recent_unknown: VecDeque<(u64, String, String)>,
    near_until: u64,
    unknown: BTreeMap<String, UnknownCmd>,
    brim: HashMap<u32, BrimRegion>,
    geo: Option<GeoBuilder>,
}

const NEAR_LINES: u64 = 8;

pub fn analyze<R: BufRead>(mut reader: R, map: &Mapping, meta: PlateMeta) -> Result<Analysis> {
    let mut p = Parser::new(map, meta);
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        p.line += 1;
        let l = trim_bytes(&buf);
        if l.is_empty() {
            continue;
        }
        if l[0] == b';' {
            p.comment(l);
        } else if p.section == 3 || p.section == 0 {
            p.command(l);
        }
    }
    Ok(p.finish())
}

fn trim_bytes(b: &[u8]) -> &[u8] {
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

impl<'a> Parser<'a> {
    fn new(map: &'a Mapping, meta: PlateMeta) -> Self {
        let mut outputs = Vec::new();
        let mut fan_by_cmd = HashMap::new();
        let mut fan_default = HashMap::new();
        for f in &map.fan {
            let cmd = f.command.to_uppercase();
            fan_by_cmd.insert((cmd.clone(), f.index), (outputs.len(), f.max_value));
            if f.default {
                fan_default.insert(cmd, f.index);
            }
            outputs.push(OutputDef { key: f.key.clone(), label: f.label.clone(), kind: OutputKind::Fan, states: BTreeMap::new() });
        }
        let mut duct_by_cmd = HashMap::new();
        for d in &map.duct {
            duct_by_cmd.insert(d.command.to_uppercase(), (outputs.len(), d.param.to_uppercase()));
            let states = d.states.iter().filter_map(|(k, v)| k.parse::<i64>().ok().map(|k| (k, v.clone()))).collect();
            outputs.push(OutputDef { key: d.key.clone(), label: d.label.clone(), kind: OutputKind::Duct, states });
        }
        let n = outputs.len();
        Parser {
            map,
            a: Analysis {
                meta,
                slicer: String::new(),
                printer: String::new(),
                line_count: 0,
                header_layers: None,
                total_min: None,
                config: BTreeMap::new(),
                header: BTreeMap::new(),
                outputs,
                layers: Vec::new(),
                events: Vec::new(),
                changes: Vec::new(),
                features: Vec::new(),
                objects: Vec::new(),
                filaments: Vec::new(),
                unknown: Vec::new(),
                brims: Vec::new(),
                first_filament: None,
                has_object_labels: false,
                geometry: Geometry::default(),
            },
            fan_by_cmd,
            fan_default,
            duct_by_cmd,
            temp_cmds: map.temperature.commands.iter().map(|c| c.to_uppercase()).collect(),
            temp_by_nozzle: HashMap::new(),
            feature_idx: HashMap::new(),
            object_idx: HashMap::new(),
            filament_nozzle: Vec::new(),
            maps_ready: false,
            section: 0,
            line: 0,
            phase: Phase::Start,
            saw_print_start: false,
            layer: 0,
            cur: vec![f32::NAN; n],
            lmin: vec![f32::NAN; n],
            lmax: vec![f32::NAN; n],
            lstart: vec![f32::NAN; n],
            layer_open: None,
            feature: None,
            object: 0,
            filament: None,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            feed: 0.0,
            relative_e: true,
            last_e: 0.0,
            retract_debt: 0.0,
            naive: 0.0,
            anchors: Vec::new(),
            since_print: Vec::new(),
            pending_change: None,
            last_print_state: vec![f32::NAN; n],
            last_print_group: None,
            last_print_feature: String::new(),
            state_dirty: true,
            in_change_block: false,
            recent_unknown: VecDeque::new(),
            near_until: 0,
            unknown: BTreeMap::new(),
            brim: HashMap::new(),
            geo: None,
        }
    }

    // ------------------------------------------------------------ comments

    fn comment(&mut self, l: &[u8]) {
        let s = String::from_utf8_lossy(l);
        let s = s.as_ref();
        match self.section {
            0 | 3 => {
                if self.section == 0 {
                    if s.starts_with("; HEADER_BLOCK_START") {
                        self.section = 1;
                        return;
                    }
                    if s.starts_with("; CONFIG_BLOCK_START") {
                        self.section = 2;
                        return;
                    }
                    if s.starts_with("; EXECUTABLE_BLOCK_START") {
                        self.section = 3;
                        self.open_layer();
                        return;
                    }
                }
                self.exec_comment(s);
            }
            1 => {
                if s.starts_with("; HEADER_BLOCK_END") {
                    self.section = 0;
                } else if let Some((k, v)) = s[1..].split_once(':') {
                    let k = k.trim();
                    let v = v.trim();
                    if k == "total layer number" {
                        self.a.header_layers = v.parse().ok();
                    }
                    self.a.header.insert(k.to_string(), v.to_string());
                } else if s.contains("BambuStudio") || s.contains("OrcaSlicer") {
                    self.a.slicer = s[1..].trim().to_string();
                }
            }
            2 => {
                if s.starts_with("; CONFIG_BLOCK_END") {
                    self.section = 0;
                } else if let Some((k, v)) = s[1..].split_once(" = ") {
                    self.a.config.insert(k.trim().to_string(), v.trim().to_string());
                } else if let Some(k) = s[1..].strip_suffix(" =") {
                    self.a.config.insert(k.trim().to_string(), String::new());
                }
            }
            _ => {}
        }
    }

    fn exec_comment(&mut self, s: &str) {
        let map: &'a Mapping = self.map;
        let m = &map.markers;
        if s.starts_with(m.layer_change.as_str()) {
            if !self.saw_print_start && self.phase == Phase::Start {
                self.phase = Phase::Print;
            }
            if self.phase == Phase::Print {
                self.layer += 1;
                self.open_layer();
            }
        } else if let Some(v) = s.strip_prefix(m.z_height.as_str()) {
            if let (Some(l), Ok(z)) = (self.layer_open.as_mut(), v.trim().parse::<f64>()) {
                l.z = z;
            }
        } else if let Some(v) = s.strip_prefix(m.feature.as_str()) {
            let name = v.trim().to_string();
            let idx = match self.feature_idx.get(&name) {
                Some(i) => *i,
                None => {
                    let mapped = self.map.features.get(&name).and_then(|g| Group::parse(g));
                    let i = self.a.features.len();
                    let group = mapped.unwrap_or(Group::Model);
                    let g = &self.map.geometry;
                    let kind = if g.outer_wall.contains(&name) {
                        Kind::OuterWall
                    } else if g.overhang_wall.contains(&name) {
                        Kind::OverhangWall
                    } else if g.bridge.contains(&name) {
                        Kind::Bridge
                    } else {
                        match group {
                            Group::Model => Kind::Model,
                            Group::Support => Kind::Support,
                            Group::Interface => Kind::Interface,
                            Group::Brim => Kind::Brim,
                            _ => Kind::Ignore,
                        }
                    };
                    self.a.features.push(FeatureStat {
                        name: name.clone(),
                        group,
                        mapped: mapped.is_some(),
                        kind,
                        mm_by_filament: BTreeMap::new(),
                        layers: Vec::new(),
                        count: 0,
                    });
                    self.feature_idx.insert(name, i);
                    i
                }
            };
            self.a.features[idx].count += 1;
            self.feature = Some(idx);
        } else if let Some(v) = s.strip_prefix(m.object_start.as_str()) {
            self.object = v.trim().parse().unwrap_or(0);
            self.a.has_object_labels = true;
        } else if s.starts_with(m.object_stop.as_str()) {
            self.object = 0;
        } else if s.starts_with(m.print_start.as_str()) {
            self.saw_print_start = true;
            self.phase = Phase::Print;
        } else if s.starts_with(m.print_end.as_str()) {
            self.phase = Phase::End;
            self.layer = END_LAYER;
            self.feature = None;
            self.open_layer();
        } else if s.starts_with("; EXECUTABLE_BLOCK_START") {
            self.section = 3;
            if self.layer_open.is_none() {
                self.open_layer();
            }
        } else if !m.initial_filament.is_empty() && s.starts_with(m.initial_filament.as_str()) {
            let digits: String = s[m.initial_filament.len()..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>() {
                if n < 1000 {
                    self.filament = Some(n);
                }
            }
        }
    }

    // ------------------------------------------------------------ layers

    fn open_layer(&mut self) {
        self.close_layer();
        let n = self.cur.len();
        self.lmin = self.cur.clone();
        self.lmax = self.cur.clone();
        self.lstart = self.cur.clone();
        self.layer_open = Some(LayerStat {
            layer: self.layer,
            z: 0.0,
            line: self.line,
            t_start: 0.0,
            t_end: 0.0,
            min: vec![f32::NAN; n],
            max: vec![f32::NAN; n],
            start: Vec::new(),
            end: Vec::new(),
            filament_start: self.filament,
            filaments: Vec::new(),
            mm: [0.0; 7],
            naive_start: self.naive,
            naive_end: self.naive,
        });
    }

    fn close_layer(&mut self) {
        if let Some(mut l) = self.layer_open.take() {
            if let Some(g) = self.geo.as_mut() {
                if l.layer != END_LAYER {
                    g.end_layer(l.layer, l.z);
                }
            }
            l.min = self.lmin.clone();
            l.max = self.lmax.clone();
            l.start = self.lstart.clone();
            l.end = self.cur.clone();
            l.naive_end = self.naive;
            self.a.layers.push(l);
        }
    }

    // ------------------------------------------------------------ outputs

    fn nozzle_output(&mut self, nozzle: u32) -> usize {
        if let Some(i) = self.temp_by_nozzle.get(&nozzle) {
            return *i;
        }
        let i = self.a.outputs.len();
        self.a.outputs.push(OutputDef {
            key: format!("nozzle{nozzle}"),
            label: format!("Nozzle T{nozzle} temperature"),
            kind: OutputKind::Temp,
            states: BTreeMap::new(),
        });
        self.cur.push(f32::NAN);
        self.lmin.push(f32::NAN);
        self.lmax.push(f32::NAN);
        self.lstart.push(f32::NAN);
        self.last_print_state.push(f32::NAN);
        self.temp_by_nozzle.insert(nozzle, i);
        i
    }

    fn set_output(&mut self, out: usize, val: f32, comment: &str) {
        let old = self.cur[out];
        if old == val {
            return;
        }
        self.cur[out] = val;
        self.state_dirty = true;
        if self.lmin[out].is_nan() || val < self.lmin[out] {
            self.lmin[out] = val;
        }
        if self.lmax[out].is_nan() || val > self.lmax[out] {
            self.lmax[out] = val;
        }
        let idx = self.a.events.len();
        self.a.events.push(Event {
            line: self.line,
            layer: self.layer,
            phase: self.phase,
            t: 0.0,
            frac: 0.0,
            out,
            old,
            new: val,
            feature: self.feature,
            change: self.pending_change,
            comment: comment.to_string(),
            naive: self.naive,
        });
        if self.pending_change.is_none() {
            self.since_print.push(idx);
        }
        // Unknown commands just before this change are "near" it.
        let line = self.line;
        while let Some((l, cmd, raw)) = self.recent_unknown.pop_front() {
            if l + NEAR_LINES >= line {
                self.record_unknown(l, &cmd, &raw, "next to a fan, duct or temperature change");
            }
        }
        self.near_until = line + NEAR_LINES;
    }

    fn record_unknown(&mut self, line: u64, cmd: &str, raw: &str, ctx: &str) {
        let e = self.unknown.entry(cmd.to_string()).or_insert_with(|| UnknownCmd {
            cmd: cmd.to_string(),
            count: 0,
            first_line: line,
            example: raw.chars().take(100).collect(),
            contexts: Vec::new(),
        });
        e.count += 1;
        if !e.contexts.iter().any(|c| c == ctx) {
            e.contexts.push(ctx.to_string());
        }
    }

    // ------------------------------------------------------------ commands

    fn ensure_maps(&mut self) {
        if self.maps_ready {
            return;
        }
        self.maps_ready = true;
        let fmap: Vec<i64> = split_list(self.a.cfg("filament_map")).iter().filter_map(|s| s.parse().ok()).collect();
        let pmap: Vec<i64> = split_list(self.a.cfg("physical_extruder_map")).iter().filter_map(|s| s.parse().ok()).collect();
        self.filament_nozzle = fmap
            .iter()
            .map(|e| {
                let logical = (*e - 1).max(0) as usize;
                pmap.get(logical).copied().unwrap_or(logical as i64).max(0) as u32
            })
            .collect();
    }

    fn nozzle_of(&mut self, filament: u32) -> u32 {
        self.ensure_maps();
        self.filament_nozzle.get(filament as usize).copied().unwrap_or(0)
    }

    fn command(&mut self, l: &[u8]) {
        if l.len() > 2 && l[0] == b'G' && (b'0'..=b'3').contains(&l[1]) && l[2] == b' ' {
            self.motion(l);
            return;
        }
        let s = String::from_utf8_lossy(l);
        let (code, comment) = match s.split_once(';') {
            Some((c, m)) => (c.trim(), m.trim()),
            None => (s.trim(), ""),
        };
        let mut it = code.split_whitespace();
        let cmd = match it.next() {
            Some(c) => c.to_uppercase(),
            None => return,
        };
        let params: Vec<(char, &str)> = it
            .filter_map(|t| {
                let mut ch = t.chars();
                ch.next().map(|c| (c.to_ascii_uppercase(), ch.as_str()))
            })
            .collect();
        let num = |letter: char| -> Option<f64> {
            params.iter().find(|(c, _)| *c == letter).and_then(|(_, v)| {
                let end = v
                    .char_indices()
                    .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || (*i == 0 && (*c == '-' || *c == '+'))))
                    .map(|(i, _)| i)
                    .unwrap_or(v.len());
                v[..end].parse::<f64>().ok()
            })
        };

        // Tool / filament selection.
        if cmd.len() > 1 && cmd.starts_with('T') && cmd[1..].bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = cmd[1..].parse::<u32>() {
                if n < 1000 {
                    self.select_filament(n);
                }
            }
            return;
        }

        match cmd.as_str() {
            "G0" | "G1" | "G2" | "G3" => {
                self.motion(l);
                return;
            }
            "M82" => self.relative_e = false,
            "M83" => self.relative_e = true,
            "G92" => {
                if let Some(e) = num('E') {
                    self.last_e = e;
                }
            }
            "G4" => {
                if let Some(s) = num('S') {
                    self.naive += s;
                } else if let Some(p) = num('P') {
                    self.naive += p / 1000.0;
                }
            }
            "M73" => {
                if let (Some(_), Some(r)) = (num('P'), num('R')) {
                    self.anchors.push((self.naive, r));
                }
            }
            _ => {}
        }

        // Fans.
        if let Some(default_idx) = self.fan_default.get(&cmd).copied().or_else(|| {
            if self.fan_by_cmd.keys().any(|(c, _)| *c == cmd) {
                Some(i64::MIN)
            } else {
                None
            }
        }) {
            let idx = num('P').map(|v| v as i64).unwrap_or(default_idx);
            match self.fan_by_cmd.get(&(cmd.clone(), idx)).copied() {
                Some((out, max)) => {
                    let s = num('S').unwrap_or(max);
                    let pct = ((s / max * 1000.0).round() / 10.0) as f32;
                    self.set_output(out, pct, comment);
                }
                None => {
                    let name = format!("{cmd} P{idx}");
                    let line = self.line;
                    self.record_unknown(line, &name, &s, "fan index that is not in the mapping");
                }
            }
            return;
        }
        if cmd == "M107" {
            if let Some((out, _)) = self.fan_default.get("M106").and_then(|i| self.fan_by_cmd.get(&("M106".to_string(), *i))).copied() {
                self.set_output(out, 0.0, comment);
            }
            return;
        }
        // Ducting.
        if let Some((out, param)) = self.duct_by_cmd.get(&cmd).cloned() {
            if let Some(v) = param.chars().next().and_then(|c| num(c)) {
                self.set_output(out, v as f32, comment);
            }
            return;
        }
        // Nozzle temperature.
        if self.temp_cmds.iter().any(|c| *c == cmd) {
            if let Some(temp) = num('S') {
                let nozzle = match num('T') {
                    Some(t) => {
                        let t = t.max(0.0) as u32;
                        if self.map.temperature.tool_param == "filament" {
                            self.nozzle_of(t)
                        } else {
                            t
                        }
                    }
                    None => {
                        let f = self.filament.unwrap_or(0);
                        self.nozzle_of(f)
                    }
                };
                let out = self.nozzle_output(nozzle);
                self.set_output(out, temp as f32, comment);
            }
            return;
        }
        // Filament change block.
        let map: &'a Mapping = self.map;
        let m = &map.markers;
        if cmd == m.change_begin.to_uppercase() && num('S').is_some() {
            self.in_change_block = true;
            return;
        }
        if cmd == m.change_end.to_uppercase() {
            self.in_change_block = false;
            return;
        }
        // Unknown commands.
        if !self.map.is_known(&cmd) {
            let line = self.line;
            if self.in_change_block && self.phase == Phase::Print {
                self.record_unknown(line, &cmd, &s, "inside a filament change");
            } else if line <= self.near_until {
                self.record_unknown(line, &cmd, &s, "next to a fan, duct or temperature change");
            } else {
                if self.recent_unknown.len() >= 16 {
                    self.recent_unknown.pop_front();
                }
                self.recent_unknown.push_back((line, cmd, s.to_string()));
            }
        }
    }

    fn select_filament(&mut self, n: u32) {
        let prev = self.filament;
        self.filament = Some(n);
        if self.phase != Phase::Print {
            return;
        }
        let from = match prev {
            Some(p) if p != n => p,
            _ => return,
        };
        let ci = self.a.changes.len();
        self.a.changes.push(FilamentChange {
            line: self.line,
            layer: self.layer,
            t: 0.0,
            frac: 0.0,
            from,
            to: n,
            before: self.last_print_state.clone(),
            after: Vec::new(),
            from_group: self.last_print_group,
            to_group: None,
            from_feature: self.last_print_feature.clone(),
            to_feature: String::new(),
            material_switch: false,
            naive: self.naive,
        });
        for i in self.since_print.drain(..) {
            self.a.events[i].change = Some(ci);
        }
        self.pending_change = Some(ci);
    }

    // ------------------------------------------------------------ motion

    fn motion(&mut self, l: &[u8]) {
        let (mut nx, mut ny, mut nz) = (self.x, self.y, self.z);
        let mut e: Option<f64> = None;
        let (mut ai, mut aj) = (0.0f64, 0.0f64);
        let code = l[1];
        let mut i = 2;
        let n = l.len();
        while i < n {
            let c = l[i];
            if c == b';' {
                break;
            }
            if c.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            let letter = c.to_ascii_uppercase();
            i += 1;
            let st = i;
            while i < n && !l[i].is_ascii_whitespace() && l[i] != b';' {
                i += 1;
            }
            if !matches!(letter, b'X' | b'Y' | b'Z' | b'E' | b'F' | b'I' | b'J') {
                continue;
            }
            let v = match std::str::from_utf8(&l[st..i]).ok().and_then(|s| s.parse::<f64>().ok()) {
                Some(v) => v,
                None => continue,
            };
            match letter {
                b'X' => nx = v,
                b'Y' => ny = v,
                b'Z' => nz = v,
                b'E' => e = Some(v),
                b'F' => self.feed = v,
                b'I' => ai = v,
                b'J' => aj = v,
                _ => {}
            }
        }
        let dist = ((nx - self.x).powi(2) + (ny - self.y).powi(2) + (nz - self.z).powi(2)).sqrt();
        let (x0, y0) = (self.x, self.y);
        let moved_xy = nx != x0 || ny != y0;
        self.x = nx;
        self.y = ny;
        self.z = nz;
        let de = match e {
            Some(v) if self.relative_e => v,
            Some(v) => {
                let d = v - self.last_e;
                self.last_e = v;
                d
            }
            None => 0.0,
        };
        if self.feed > 0.0 {
            let len = if dist > 0.0 { dist } else { de.abs() };
            self.naive += len / (self.feed / 60.0);
        }
        if moved_xy && self.phase == Phase::Print && self.layer >= 1 {
            self.geometry_move(code, x0, y0, nx, ny, ai, aj, de);
        }
        if de < 0.0 {
            self.retract_debt -= de;
            return;
        }
        if de == 0.0 {
            return;
        }
        let mut net = de;
        if self.retract_debt > 0.0 {
            let pay = self.retract_debt.min(net);
            self.retract_debt -= pay;
            net -= pay;
        }
        if net <= 0.0 {
            return;
        }
        self.extrude(net, dist > 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn geometry_move(&mut self, code: u8, x0: f64, y0: f64, x1: f64, y1: f64, i: f64, j: f64, de: f64) {
        if self.geo.is_none() {
            // Bed size from "printable_area = 0x0,256x0,256x256,0x256".
            let (mut bw, mut bh) = (256.0f64, 256.0f64);
            let area = self.a.cfg("printable_area").to_string();
            let pts: Vec<(f64, f64)> = area.split(',').filter_map(|p| p.trim().split_once('x')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect();
            if !pts.is_empty() {
                bw = pts.iter().map(|p| p.0).fold(0.0, f64::max).max(64.0);
                bh = pts.iter().map(|p| p.1).fold(0.0, f64::max).max(64.0);
            }
            let mut g = GeoBuilder::new(bw, bh);
            let first = self.a.cfg("initial_layer_print_height").parse::<f64>().unwrap_or(0.2);
            let dia = split_list(self.a.header.get("filament_diameter").map(|s| s.as_str()).unwrap_or("")).first().and_then(|s| s.parse::<f64>().ok()).unwrap_or(1.75);
            g.set_first_layer(first, dia);
            self.geo = Some(g);
        }
        let kind = match self.feature {
            Some(f) => self.a.features[f].kind,
            None => Kind::Ignore,
        };
        let (object, layer) = (self.object, self.layer);
        let z = self.layer_open.as_ref().map(|l| l.z).unwrap_or(self.z);
        let g = self.geo.as_mut().unwrap();
        if de <= 0.0 {
            g.travel();
            return;
        }
        if code == b'2' || code == b'3' {
            let pts = geometry::arc_points(x0, y0, x1, y1, i, j, code == b'2');
            let n = pts.len().max(1) as f64;
            let (mut px, mut py) = (x0, y0);
            for (qx, qy) in pts {
                g.extrude(kind, object, layer, z, px, py, qx, qy, de / n);
                px = qx;
                py = qy;
            }
        } else {
            g.extrude(kind, object, layer, z, x0, y0, x1, y1, de);
        }
    }

    fn extrude(&mut self, mm: f64, moving: bool) {
        let fidx = match self.feature {
            Some(f) => f,
            None => return,
        };
        let filament = self.filament.unwrap_or(0);
        if self.a.first_filament.is_none() && self.phase == Phase::Print {
            self.a.first_filament = Some(filament);
        }
        let layer = self.layer;
        let group;
        {
            let f = &mut self.a.features[fidx];
            group = f.group;
            *f.mm_by_filament.entry(filament).or_default() += mm;
            if self.phase == Phase::Print && f.layers.last() != Some(&layer) {
                f.layers.push(layer);
            }
        }
        if let Some(l) = self.layer_open.as_mut() {
            l.mm[group.idx()] += mm;
            if !l.filaments.contains(&filament) {
                l.filaments.push(filament);
            }
        }
        if self.phase != Phase::Print {
            return;
        }
        if group.is_print() {
            let oi = match self.object_idx.get(&self.object) {
                Some(i) => *i,
                None => {
                    let i = self.a.objects.len();
                    self.a.objects.push(ObjectStat { id: self.object, ..Default::default() });
                    self.object_idx.insert(self.object, i);
                    i
                }
            };
            let o = &mut self.a.objects[oi];
            o.mm[group.idx()] += mm;
            if group.is_support() && o.support_layers.last() != Some(&layer) {
                o.support_layers.push(layer);
            }
            if group == Group::Brim && moving {
                let (x, y, obj) = (self.x, self.y, self.object);
                let b = self.brim.entry(obj).or_insert_with(|| BrimRegion { object: obj, mm: 0.0, bbox: [x, y, x, y] });
                b.mm += mm;
                b.bbox[0] = b.bbox[0].min(x);
                b.bbox[1] = b.bbox[1].min(y);
                b.bbox[2] = b.bbox[2].max(x);
                b.bbox[3] = b.bbox[3].max(y);
            }
            // This is "printing": resolve a pending filament change, remember the state.
            if let Some(ci) = self.pending_change.take() {
                let name = self.a.features[fidx].name.clone();
                let c = &mut self.a.changes[ci];
                c.after = self.cur.clone();
                c.to_group = Some(group);
                c.to_feature = name;
            }
            if !self.since_print.is_empty() {
                self.since_print.clear();
            }
            if self.state_dirty {
                self.last_print_state.clone_from(&self.cur);
                self.state_dirty = false;
            }
            if self.last_print_group != Some(group) || self.last_print_feature.is_empty() {
                self.last_print_group = Some(group);
            }
            let fname = &self.a.features[fidx].name;
            if &self.last_print_feature != fname {
                self.last_print_feature = fname.clone();
            }
        }
    }

    // ------------------------------------------------------------ finish

    fn finish(mut self) -> Analysis {
        self.close_layer();
        let n = self.a.outputs.len();
        let pad = |v: &mut Vec<f32>| v.resize(n, f32::NAN);
        for l in &mut self.a.layers {
            pad(&mut l.min);
            pad(&mut l.max);
            pad(&mut l.start);
            pad(&mut l.end);
        }
        let final_state = self.cur.clone();
        for c in &mut self.a.changes {
            if c.after.is_empty() {
                c.after = final_state.clone();
            }
            pad(&mut c.before);
            pad(&mut c.after);
        }

        // Time: pin the move-based estimate to the slicer's M73 remaining-time values.
        let total = self.anchors.iter().map(|(_, r)| *r).fold(f64::NAN, f64::max);
        let anchors: Vec<(f64, f64)> = if total.is_nan() {
            Vec::new()
        } else {
            let mut v: Vec<(f64, f64)> = vec![(0.0, 0.0)];
            for (naive, r) in &self.anchors {
                let el = total - r;
                if let Some(last) = v.last() {
                    if *naive > last.0 && el >= last.1 {
                        v.push((*naive, el));
                    }
                }
            }
            v
        };
        let to_min = |naive: f64| -> f64 {
            if anchors.len() < 2 {
                return naive / 60.0;
            }
            let i = anchors.partition_point(|(n, _)| *n <= naive);
            if i == 0 {
                return 0.0;
            }
            if i >= anchors.len() {
                return anchors[anchors.len() - 1].1;
            }
            let (n0, t0) = anchors[i - 1];
            let (n1, t1) = anchors[i];
            if n1 <= n0 {
                t0
            } else {
                t0 + (t1 - t0) * (naive - n0) / (n1 - n0)
            }
        };
        if !total.is_nan() {
            self.a.total_min = Some(total);
        }
        let mut bounds: HashMap<u32, (f64, f64)> = HashMap::new();
        for l in &mut self.a.layers {
            l.t_start = to_min(l.naive_start);
            l.t_end = to_min(l.naive_end);
            bounds.insert(l.layer, (l.naive_start, l.naive_end));
        }
        let frac = |layer: u32, naive: f64| -> f32 {
            match bounds.get(&layer) {
                Some((a, b)) if b > a => (((naive - a) / (b - a)).clamp(0.0, 1.0)) as f32,
                _ => 0.0,
            }
        };
        for e in &mut self.a.events {
            e.t = to_min(e.naive);
            e.frac = frac(e.layer, e.naive);
        }
        for c in &mut self.a.changes {
            c.t = to_min(c.naive);
            c.frac = frac(c.layer, c.naive);
        }

        // Filaments.
        self.ensure_maps();
        let mut used: BTreeMap<u32, [f64; 7]> = BTreeMap::new();
        for f in &self.a.features {
            for (fi, mm) in &f.mm_by_filament {
                used.entry(*fi).or_insert([0.0; 7])[f.group.idx()] += mm;
            }
        }
        for c in &self.a.changes {
            used.entry(c.from).or_insert([0.0; 7]);
            used.entry(c.to).or_insert([0.0; 7]);
        }
        let kinds = split_list(self.a.cfg("filament_type"));
        let colours = split_list(self.a.cfg("filament_colour"));
        let presets = split_list(self.a.cfg("filament_settings_id"));
        let mut filaments = Vec::new();
        for (idx, by_group) in &used {
            let mm: f64 = by_group.iter().sum();
            let i = *idx as usize;
            filaments.push(FilamentInfo {
                index: *idx,
                kind: kinds.get(i).cloned().unwrap_or_default(),
                colour: colours.get(i).cloned().unwrap_or_default(),
                preset: presets.get(i).cloned().unwrap_or_default(),
                nozzle: self.filament_nozzle.get(i).copied().unwrap_or(0),
                mm,
                grams: self.a.grams(*idx, mm),
                mm_by_group: *by_group,
            });
        }
        self.a.filaments = filaments;
        // A filament that never prints model is support material.
        let support_only = |a: &Analysis, f: u32| a.filament(f).map(|fi| fi.mm_by_group[Group::Model.idx()] <= 0.0 && (fi.mm_by_group[Group::Support.idx()] + fi.mm_by_group[Group::Interface.idx()]) > 0.0).unwrap_or(false);
        let flags: Vec<bool> = self.a.changes.iter().map(|c| support_only(&self.a, c.from) != support_only(&self.a, c.to)).collect();
        for (c, f) in self.a.changes.iter_mut().zip(flags) {
            c.material_switch = f;
        }

        // Nozzle labels that say which filament they carry.
        for (nozzle, out) in &self.temp_by_nozzle {
            let on: Vec<String> = self.a.filaments.iter().filter(|f| f.nozzle == *nozzle).map(|f| self.a.filament_name(f.index)).collect();
            if !on.is_empty() {
                self.a.outputs[*out].label = format!("Nozzle T{nozzle} temp (filament {})", on.join(", "));
            }
        }

        // Objects: names, and brim that was printed outside an object label.
        for o in &mut self.a.objects {
            o.name = self.a.meta.object_names.get(&o.id).cloned().unwrap_or_default();
        }
        self.a.objects.sort_by_key(|o| o.id);
        let mut brims: Vec<BrimRegion> = self.brim.into_values().collect();
        brims.sort_by_key(|b| b.object);
        self.a.brims = brims;

        if let Some(g) = self.geo.take() {
            self.a.geometry = g.finish();
        }
        self.a.printer = self.a.cfg("printer_model").to_string();
        self.a.line_count = self.line;
        let mut unknown: Vec<UnknownCmd> = self.unknown.into_values().collect();
        unknown.sort_by(|a, b| a.first_line.cmp(&b.first_line));
        self.a.unknown = unknown;
        self.a
    }
}
