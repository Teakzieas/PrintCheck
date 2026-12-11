//! The command mapping: which G-code command means what. Loaded from
//! `config/mapping.toml` so it can be corrected without rebuilding.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_MAPPING: &str = include_str!("default_mapping.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct Markers {
    pub layer_change: String,
    pub z_height: String,
    pub feature: String,
    pub object_start: String,
    pub object_stop: String,
    pub print_start: String,
    pub print_end: String,
    #[serde(default)]
    pub initial_filament: String,
    pub change_begin: String,
    pub change_end: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FanDef {
    pub key: String,
    pub label: String,
    pub command: String,
    pub index: i64,
    #[serde(default)]
    pub default: bool,
    #[serde(default = "default_max")]
    pub max_value: f64,
}

fn default_max() -> f64 {
    255.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct DuctDef {
    pub key: String,
    pub label: String,
    pub command: String,
    pub param: String,
    #[serde(default)]
    pub states: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TempDef {
    pub commands: Vec<String>,
    #[serde(default = "default_tool_param")]
    pub tool_param: String,
}

fn default_tool_param() -> String {
    "physical_nozzle".into()
}

/// Which extrusion types matter for the overhang map.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GeometryDef {
    pub outer_wall: Vec<String>,
    pub overhang_wall: Vec<String>,
    pub bridge: Vec<String>,
}

impl Default for GeometryDef {
    fn default() -> Self {
        GeometryDef { outer_wall: vec!["Outer wall".into()], overhang_wall: vec!["Overhang wall".into()], bridge: vec!["Bridge".into()] }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Mapping {
    pub markers: Markers,
    #[serde(default)]
    pub fan: Vec<FanDef>,
    #[serde(default)]
    pub duct: Vec<DuctDef>,
    pub temperature: TempDef,
    #[serde(default)]
    pub features: BTreeMap<String, String>,
    #[serde(default)]
    pub commands: BTreeMap<String, String>,
    #[serde(default)]
    pub geometry: GeometryDef,
}

impl Mapping {
    pub fn builtin() -> Mapping {
        toml::from_str(DEFAULT_MAPPING).expect("built-in mapping is valid")
    }

    pub fn parse(text: &str) -> Result<Mapping> {
        toml::from_str(text).context("mapping.toml is not valid")
    }

    /// Loads the mapping file, writing the default one first if it is missing.
    /// A broken file falls back to the built-in mapping and returns the error text.
    pub fn load_or_create(path: &Path) -> (Mapping, Option<String>) {
        if !path.exists() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, DEFAULT_MAPPING);
            return (Mapping::builtin(), None);
        }
        match std::fs::read_to_string(path)
            .context("cannot read mapping.toml")
            .and_then(|t| Mapping::parse(&t))
        {
            Ok(m) => (m, None),
            Err(e) => (Mapping::builtin(), Some(format!("{e:#}"))),
        }
    }

    pub fn is_known(&self, cmd: &str) -> bool {
        self.commands.contains_key(cmd)
    }
}
