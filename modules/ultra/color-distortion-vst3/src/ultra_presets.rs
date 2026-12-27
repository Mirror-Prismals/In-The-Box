//! Whole-instrument patches for the Color Distortion Original editor. Disk access stays in the editor.
use crate::ultra_params::UltraControls;
use nih_plug::prelude::{GuiContext, ParamPtr, Params, PluginState};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const PATCH_FORMAT: &str = "color-distortion-ultra-preset";
const PACK_FORMAT: &str = "color-distortion-ultra-expansion";
const PATCH_EXTENSION: &str = "ultrapreset";
const MAX_PATCH_BYTES: u64 = 256 * 1024;
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
pub(crate) const PRESET_NAME_FIELD: &str = "ultra_preset_name";
static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExpansionKind {
    Factory,
    User,
    Pack,
}

pub(crate) struct Expansion {
    pub id: String,
    pub name: String,
    pub kind: ExpansionKind,
    pub presets: Vec<Preset>,
}

#[derive(Clone)]
pub(crate) struct Preset {
    pub name: String,
    pub category: String,
    pub description: String,
    pub voices: Option<u32>,
    pub usage: String,
    state: PluginState,
    path: Option<PathBuf>,
}

pub(crate) enum Plain {
    Float(f32),
    Int(i32),
    Bool(bool),
}

pub(crate) struct FactoryPreset {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub parameters: &'static [(&'static str, Plain)],
}

pub(crate) struct Library {
    pub expansions: Vec<Expansion>,
    pub warnings: Vec<String>,
    directory: Option<PathBuf>,
    schema: StateSchema,
    factory_warnings: Vec<String>,
}

#[derive(Clone, Copy)]
enum Bounds {
    Float(f32, f32),
    Integer(i32, i32),
    Boolean,
}

struct StateSchema {
    defaults: PluginState,
    bounds: BTreeMap<String, Bounds>,
}

/// Host state may predate the spectral controls. Use the same defaults as
/// the preset browser so loading it cannot inherit the previous filter.
pub(crate) fn restore_spectral_defaults(state: &mut PluginState, prefix: &str) {
    static DEFAULTS: std::sync::OnceLock<BTreeMap<String, nih_plug::wrapper::state::ParamValue>> =
        std::sync::OnceLock::new();
    let defaults = DEFAULTS.get_or_init(|| {
        StateSchema::new()
            .defaults
            .params
            .into_iter()
            .filter(|(id, _)| {
                [
                    "surprise_",
                    "thermal_",
                    "gravity_",
                    "temporal_",
                    "filter_surprise_",
                    "filter_thermal_",
                    "filter_gravity_",
                    "filter_temporal_",
                    "mod_spectral_target_",
                ]
                .iter()
                .any(|key| id.starts_with(key))
            })
            .collect()
    });
    for (id, value) in defaults {
        state
            .params
            .entry(format!("{prefix}{id}"))
            .or_insert_with(|| value.clone());
    }
}

impl StateSchema {
    fn new() -> Self {
        let parameters = UltraControls::default();
        let mut bounds = BTreeMap::new();
        let mut defaults = Map::new();
        for (id, pointer, _) in parameters.param_map() {
            // The pointers all belong to `parameters`, which is alive and stays in place
            // until all default values and bounds are read.
            let (value, bounds_for_id) = unsafe {
                let value = pointer.unmodulated_plain_value();
                let minimum = pointer.preview_plain(0.0);
                let maximum = pointer.preview_plain(1.0);
                match pointer {
                    ParamPtr::FloatParam(_) => {
                        (json!({"f32": value}), Bounds::Float(minimum, maximum))
                    }
                    ParamPtr::IntParam(_) | ParamPtr::EnumParam(_) => (
                        json!({"i32": value as i32}),
                        Bounds::Integer(minimum as i32, maximum as i32),
                    ),
                    ParamPtr::BoolParam(_) => (json!({"bool": value != 0.0}), Bounds::Boolean),
                }
            };
            bounds.insert(id.clone(), bounds_for_id);
            defaults.insert(id, value);
        }
        Self {
            defaults: serde_json::from_value(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "params": defaults,
                "fields": parameters.serialize_fields(),
            }))
            .expect("Color Distortion Original parameter defaults must form a valid plugin state"),
            bounds,
        }
    }

    fn decode(&self, value: &Value) -> Result<PluginState, String> {
        let params = value["params"]
            .as_object()
            .ok_or("Missing Color Distortion Original patch parameters")?;
        let mut state = self.defaults.clone();
        if let Some(version) = value["version"].as_str() {
            state.version = version.to_owned();
        }
        for (id, encoded) in params {
            if crate::presets::is_retired_ultra_param(id) {
                continue;
            }
            let bounds = self
                .bounds
                .get(id)
                .ok_or_else(|| format!("Unknown Color Distortion Original parameter {id}"))?;
            // Accept integer transpose values from older patches before float validation.
            let legacy_pitch = id.starts_with("engine_transpose_") && encoded["i32"].is_i64();
            let converted = legacy_pitch.then(|| json!({"f32": encoded["i32"]}));
            let encoded = converted.as_ref().unwrap_or(encoded);
            if !bounds.accepts(encoded) {
                return Err(format!("Invalid value for {id}"));
            }
            let value = serde_json::from_value(encoded.clone())
                .map_err(|_| format!("Invalid value for {id}"))?;
            state.params.insert(id.clone(), value);
        }
        for oscillator in 1..=3 {
            // The schema already contains the new defaults. Check the original
            // file so older patches with an oscillator source keep their sound.
            if !params.contains_key(&format!("osc_fm_source_{oscillator}")) {
                state.params.remove(&format!("osc_fm_source_{oscillator}"));
                crate::restore_fm_source(&mut state, "", oscillator);
            }
            let sine = format!("osc_ring_sine_{oscillator}");
            let has_ring_route = (1..=crate::ultra_params::MODULATION_ROUTE_COUNT).any(|route| {
                params.get(&format!("mod_target_{route}"))
                    .and_then(|target| target["i32"].as_u64()) == Some(29 + oscillator as u64)
            });
            if !params.contains_key(&sine)
                && (params.contains_key(&format!("osc_ring_amount_{oscillator}"))
                    || params.contains_key(&format!("osc_ring_source_{oscillator}"))
                    || has_ring_route)
            {
                state.params.insert(sine, nih_plug::wrapper::state::ParamValue::Bool(false));
            }
            crate::restore_transform_defaults(&mut state, |id| format!("engine_{id}_{oscillator}"));
        }
        if let Some(fields) = value.get("fields") {
            for (id, encoded) in fields.as_object().ok_or("Invalid Color Distortion Original patch fields")? {
                let serialized = encoded.as_str().ok_or("Invalid persisted Color Distortion Original field")?;
                if self.defaults.fields.contains_key(id) {
                    serde_json::from_str::<Value>(serialized)
                        .map_err(|_| format!("Invalid persisted value for {id}"))?;
                    state.fields.insert(id.clone(), serialized.to_owned());
                }
            }
        }
        Ok(state)
    }
}

impl Bounds {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Float(min, max) => value["f32"].as_f64().is_some_and(|number| {
                let number = number as f32;
                number.is_finite() && (min..=max).contains(&number)
            }),
            Self::Integer(min, max) => value["i32"]
                .as_i64()
                .is_some_and(|number| (i64::from(min)..=i64::from(max)).contains(&number)),
            Self::Boolean => value["bool"].is_boolean(),
        }
    }
}

impl Plain {
    fn encoded(&self) -> Value {
        match self {
            Self::Float(value) => json!({"f32": value}),
            Self::Int(value) => json!({"i32": value}),
            Self::Bool(value) => json!({"bool": value}),
        }
    }
}

impl Preset {
    fn new(
        name: &str,
        category: &str,
        description: &str,
        state: PluginState,
    ) -> Result<Self, String> {
        let name = name.trim();
        let category = category.trim();
        let description = description.trim();
        if !valid_name(name) {
            return Err("Use a preset name of 1–80 characters without path separators.".into());
        }
        if !valid_name(category) {
            return Err("Use a category of 1–80 characters.".into());
        }
        if description.chars().count() > 400
            || description
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err("Use a description of at most 400 characters.".into());
        }
        let voices = preset_voices(&state);
        Ok(Self {
            name: name.into(),
            category: category.into(),
            description: description.into(),
            voices,
            usage: "Unspecified".into(),
            state,
            path: None,
        })
    }

    fn from_file(path: &Path, schema: &StateSchema) -> Result<Self, String> {
        let value = read_document(path, MAX_PATCH_BYTES)?;
        check_format(&value, PATCH_FORMAT, "Color Distortion Original preset")?;
        let name = value["name"].as_str().ok_or("Missing preset name")?;
        let category = value
            .get("category")
            .map_or(Ok("Other"), |v| v.as_str().ok_or("Invalid preset category"))?;
        let description = value
            .get("description")
            .map_or(Ok(""), |v| v.as_str().ok_or("Invalid preset description"))?;
        let state = schema.decode(&value["state"])?;
        let mut preset = Self::new(name, category, description, state)?;
        preset.usage=value.get("usage").and_then(Value::as_str).filter(|s|["Unspecified","Either","AudioInput","MidiNotes"].contains(s)).unwrap_or("Unspecified").into();
        preset.path = Some(path.to_owned());
        Ok(preset)
    }

    fn from_factory(definition: &FactoryPreset, schema: &StateSchema) -> Result<Self, String> {
        let params: Map<_, _> = definition
            .parameters
            .iter()
            .map(|(id, value)| ((*id).to_owned(), value.encoded()))
            .collect();
        Self::new(
            definition.name,
            definition.category,
            definition.description,
            schema.decode(&json!({"params": params}))?,
        )
    }

    pub fn apply(&self, context: &dyn GuiContext) {
        let mut state = self.state.clone();
        state.fields.insert(
            PRESET_NAME_FIELD.to_owned(),
            Value::String(self.name.clone()).to_string(),
        );
        context.set_state(state);
    }

    fn save(&self, directory: &Path) -> Result<PathBuf, String> {
        let mut state = self.state.clone();
        state.fields.remove(PRESET_NAME_FIELD);
        let bytes = serde_json::to_vec_pretty(&json!({
            "format": PATCH_FORMAT,
            "version": 1,
            "name": self.name,
            "category": self.category,
            "description": self.description,
            "usage": self.usage,
            "state": state,
        }))
        .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_PATCH_BYTES {
            return Err("Color Distortion Original preset exceeds 256 KiB".into());
        }
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let path = directory.join(format!("{}.{PATCH_EXTENSION}", self.name));
        let (temporary, mut file) = create_temporary(directory)?;
        let write_result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        // Linking from the same directory publishes the complete file atomically without
        // overwriting another instance's concurrently saved patch.
        let result = write_result.and_then(|_| fs::hard_link(&temporary, &path));
        let _ = fs::remove_file(temporary);
        match result {
            Ok(()) => Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(format!(
                "A User preset named '{}' already exists.",
                self.name
            )),
            Err(e) => Err(format!("Could not save {}: {e}", self.name)),
        }
    }
}

impl Library {
    pub fn open(factory: &[FactoryPreset]) -> Self {
        let directory = crate::presets::preset_directory();
        Self::with_directory(factory, directory.is_absolute().then_some(directory))
    }

    fn with_directory(factory: &[FactoryPreset], directory: Option<PathBuf>) -> Self {
        let schema = StateSchema::new();
        let mut factory_warnings = Vec::new();
        let mut presets = Vec::new();
        for definition in factory {
            match Preset::from_factory(definition, &schema) {
                Ok(preset) => presets.push(preset),
                Err(error) => {
                    factory_warnings.push(format!("Factory preset '{}': {error}", definition.name))
                }
            }
        }
        sort_presets(&mut presets);
        let mut result = Self {
            expansions: vec![Expansion {
                id: "factory".into(),
                name: "Factory".into(),
                kind: ExpansionKind::Factory,
                presets,
            }],
            warnings: Vec::new(),
            directory,
            schema,
            factory_warnings,
        };
        result.refresh();
        result
    }

    pub fn refresh(&mut self) {
        self.expansions.truncate(1);
        self.warnings.clone_from(&self.factory_warnings);
        let presets = match &self.directory {
            Some(directory) => {
                scan_presets(&directory.join("User"), &self.schema, &mut self.warnings)
            }
            None => Vec::new(),
        };
        self.expansions.push(Expansion {
            id: "user".into(),
            name: "User".into(),
            kind: ExpansionKind::User,
            presets,
        });
        if let Some(directory) = &self.directory {
            let mut pack_ids = BTreeSet::from(["factory".to_owned(), "user".to_owned()]);
            let mut packs = Vec::new();
            for pack_dir in list_entries(&directory.join("Expansions"), true, &mut self.warnings) {
                let pack = scan_pack(&pack_dir, &self.schema, &mut self.warnings);
                match pack {
                    Ok(pack) if pack_ids.insert(pack.id.clone()) => packs.push(pack),
                    Ok(pack) => self
                        .warnings
                        .push(format!("Duplicate expansion ID '{}'", pack.id)),
                    Err(error) => self
                        .warnings
                        .push(format!("{}: {error}", pack_dir.display())),
                }
            }
            packs.sort_by_key(|p| p.name.to_lowercase());
            self.expansions.extend(packs);
        }
    }

    pub fn save_user(
        &mut self,
        context: &dyn GuiContext,
        name: &str,
        category: &str,
        description: &str,
    ) -> Result<(), String> {
        self.save_user_with_usage(context,name,category,description,"Unspecified")
    }
    pub fn save_user_with_usage(&mut self,context:&dyn GuiContext,name:&str,category:&str,description:&str,usage:&str)->Result<(),String>{
        if !["Unspecified","Either","AudioInput","MidiNotes"].contains(&usage){return Err("Invalid preset usage".into());}
        let directory = self
            .directory
            .as_ref()
            .ok_or("User preset location is unavailable")?
            .join("User");
        let captured = serde_json::to_value(context.get_state()).map_err(|e| e.to_string())?;
        let state = self.schema.decode(&captured)?;
        let mut preset = Preset::new(name, category, description, state)?;
        preset.usage=usage.into();
        preset.save(&directory)?;
        self.refresh();
        Ok(())
    }

    pub fn delete_user(&mut self, name: &str) -> Result<(), String> {
        let mut matches = self
            .expansions
            .iter()
            .filter(|expansion| expansion.kind == ExpansionKind::User)
            .flat_map(|expansion| &expansion.presets)
            .filter(|preset| preset.name == name)
            .filter_map(|preset| preset.path.as_ref());
        let path = matches.next().ok_or("User preset was not found")?;
        if matches.next().is_some() {
            return Err("More than one User preset has this name. Rename the files first.".into());
        }
        fs::remove_file(path).map_err(|e| format!("Could not delete {name}: {e}"))?;
        self.refresh();
        Ok(())
    }
}

fn preset_voices(state: &PluginState) -> Option<u32> {
    let mut max_voices = None;
    for lane in 1..=3 {
        let get = |prefix: &str| {
            state
                .params
                .get(&format!("{prefix}_{lane}"))
                .and_then(|value| serde_json::to_value(value).ok())
                .unwrap_or(Value::Null)
        };
        if get("osc_enabled")["bool"] == true
            && matches!(get("osc_trigger")["i32"].as_i64(), Some(1 | 2))
        {
            let limit = get("engine_voice_limit")["i32"].as_u64().unwrap_or(16) as u32;
            max_voices = Some(max_voices.unwrap_or(0).max(limit));
        }
    }
    max_voices
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name.chars().count() <= 80
        && !name.starts_with('.')
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
}

fn read_document(path: &Path, maximum_bytes: u64) -> Result<Value, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(maximum_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > maximum_bytes {
        return Err("File exceeds the allowed size".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn check_format(value: &Value, format: &str, what: &str) -> Result<(), String> {
    if value["format"] == format && value["version"].as_u64() == Some(1) {
        Ok(())
    } else {
        Err(format!("Expected a version 1 {what} file"))
    }
}

fn create_temporary(directory: &Path) -> Result<(PathBuf, File), String> {
    loop {
        let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(".ultra-{}-{sequence}.tmp", std::process::id()));
        match OpenOptions::new().create_new(true).write(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn list_entries(path: &Path, directories: bool, warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            warnings.push(format!("{}: {e}", path.display()));
            return Vec::new();
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        let result = entry.and_then(|entry| Ok((entry.file_type()?, entry.path())));
        match result {
            Ok((kind, path)) if directories && kind.is_dir() => paths.push(path),
            Ok((kind, path))
                if !directories
                    && kind.is_file()
                    && path.extension().and_then(|s| s.to_str()) == Some(PATCH_EXTENSION) =>
            {
                paths.push(path)
            }
            Ok(_) => (),
            Err(e) => warnings.push(format!("{}: {e}", path.display())),
        }
    }
    paths.sort();
    paths
}

fn scan_presets(directory: &Path, schema: &StateSchema, warnings: &mut Vec<String>) -> Vec<Preset> {
    let mut presets = Vec::new();
    for path in list_entries(directory, false, warnings) {
        match Preset::from_file(&path, schema) {
            Ok(preset) => presets.push(preset),
            Err(error) => warnings.push(format!("{}: {error}", path.display())),
        }
    }
    sort_presets(&mut presets);
    presets
}

fn sort_presets(presets: &mut [Preset]) {
    presets.sort_by_cached_key(|p| (p.category.to_lowercase(), p.name.to_lowercase()));
}

fn scan_pack(
    directory: &Path,
    schema: &StateSchema,
    warnings: &mut Vec<String>,
) -> Result<Expansion, String> {
    let manifest = read_document(&directory.join("pack.json"), MAX_MANIFEST_BYTES)?;
    check_format(&manifest, PACK_FORMAT, "Color Distortion Original expansion")?;
    let name = manifest["name"]
        .as_str()
        .map(str::trim)
        .filter(|name| valid_name(name))
        .ok_or("Invalid expansion name")?;
    let id = manifest["id"]
        .as_str()
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .ok_or("Use an expansion ID with lowercase ASCII letters, digits, and hyphens")?;
    Ok(Expansion {
        id: id.into(),
        name: name.into(),
        kind: ExpansionKind::Pack,
        presets: scan_presets(directory, schema, warnings),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::prelude::PluginApi;
    use std::sync::RwLock;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            loop {
                let sequence = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "color-distortion-ultra-presets-{}-{sequence}",
                    std::process::id(),
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("Could not create test directory: {e}"),
                }
            }
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct TestContext(RwLock<PluginState>);

    impl GuiContext for TestContext {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }

        fn request_resize(&self) -> bool {
            false
        }

        unsafe fn raw_begin_set_parameter(&self, _param: ParamPtr) {
            panic!("Loading a patch must not write host automation");
        }

        unsafe fn raw_set_parameter_normalized(&self, _param: ParamPtr, _normalized: f32) {
            panic!("Loading a patch must not write host automation");
        }

        unsafe fn raw_end_set_parameter(&self, _param: ParamPtr) {
            panic!("Loading a patch must not write host automation");
        }

        fn get_state(&self) -> PluginState {
            self.0.read().unwrap().clone()
        }

        fn set_state(&self, state: PluginState) {
            *self.0.write().unwrap() = state;
        }
    }

    #[test]
    fn legacy_fm_keeps_both_inputs_including_envelope_routes() {
        let schema = StateSchema::new();
        let state = schema.decode(&json!({"params": {
            "fm_depth_1": {"f32": 345.},
            "mod_target_1": {"i32": 38},
            "fm_depth_4": {"f32": -125.},
            "osc_fm_source_3": {"i32": 1}
        }})).unwrap();
        let params = serde_json::to_value(&state.params).unwrap();
        assert_eq!(params["osc_fm_source_1"], json!({"i32": 1}));
        assert_eq!(params["osc_fm_source_2"], json!({"i32": 0}));
        assert_eq!(params["osc_fm_source_3"], json!({"i32": 1}));
        assert_eq!(params["fm_depth_1"], json!({"f32": 345.}));
    }

    #[test]
    fn whole_instrument_presets_ignore_removed_color_map_and_vision_parameters() {
        let schema = StateSchema::new();
        let legacy = json!({
            "version": "0.2.15",
            "params": {
                "engine_color_order_1": {"i32": 2},
                "engine_cnot_toggle_ui_1": {"bool": true},
                "engine_transform_knobs_1": {"bool": true},
                "engine_cnot_1": {"f32": 0.4},
                "engine_palette_enabled_1": {"bool": true},
                "engine_palette_r_2": {"i32": 0xA1B2C3},
                "engine_palette_g_3": {"i32": 0xFFFFFF},
                "engine_palette_b_3": {"i32": 0},
                "engine_vision_mode_1": {"i32": 1},
                "engine_vision_mode_2": {"i32": 2},
                "engine_vision_mode_3": {"i32": 3},
            },
        });
        let loaded = schema.decode(&legacy).unwrap();
        let params = serde_json::to_value(&loaded.params).unwrap();
        assert_eq!(params["engine_color_order_1"], json!({"i32": 2}));
        assert!(!loaded.params.contains_key("engine_cnot_toggle_ui_1"));
        assert_eq!(params["engine_transform_knobs_1"], json!({"bool": true}));
        assert!(matches!(
            loaded.params["engine_cnot_1"],
            nih_plug::wrapper::state::ParamValue::F32(value) if value == 0.4
        ));
        assert!(!loaded
            .params
            .keys()
            .any(|id| id.starts_with("engine_palette_") || id.starts_with("engine_vision_mode_")));

        for unknown in ["engine_palette_r_4", "engine_vision_mode_4"] {
            let mut invalid = legacy.clone();
            invalid["params"][unknown] = json!({"i32": 0});
            assert!(schema.decode(&invalid).is_err());
        }
    }

    #[test]
    fn old_spectral_patches_retain_banks_and_routes() {
        let schema = StateSchema::new();
        for mode in ["filter_surprise", "filter_thermal", "filter_gravity", "filter_temporal"] {
            let mut legacy = json!({"params": {
                "filter_enabled_1": {"bool": true},
                "filter_cutoff_1": {"f32": 3200.0},
                "filter_surprise_2": {"bool": false},
                "filter_enabled_2": {"bool": true},
                "filter_comb_2": {"bool": true},
                "surprise_focus_1": {"f32": 0.4},
                "thermal_mix_2": {"f32": 0.5},
                "gravity_attack_1": {"f32": 0.2},
                "temporal_window_1": {"i32": 1},
                "mod_source_1": {"i32": 3},
                "mod_target_1": {"i32": 4},
                "mod_spectral_target_1": {"i32": 72},
                "mod_target_2": {"i32": 25},
                "mod_spectral_target_2": {"i32": 0}
            }});
            legacy["params"][format!("{mode}_1")] = json!({"bool": true});
            let patch = schema.decode(&legacy).unwrap();
            let p = serde_json::to_value(&patch.params).unwrap();
            assert_eq!(p["filter_enabled_1"], json!({"bool": true}));
            assert_eq!(p[format!("{mode}_1")], json!({"bool": true}));
            assert_eq!(p["surprise_focus_1"], json!({"f32": 0.4f32}));
            assert_eq!(p["thermal_mix_2"], json!({"f32": 0.5}));
            assert_eq!(p["gravity_attack_1"], json!({"f32": 0.2f32}));
            assert_eq!(p["temporal_window_1"], json!({"i32": 1}));
            assert_eq!(p["mod_spectral_target_1"], json!({"i32": 72}));
            assert_eq!(p["filter_cutoff_1"], json!({"f32": 3200.0}));
            assert_eq!(p["filter_enabled_2"], json!({"bool": true}));
            assert_eq!(p["filter_comb_2"], json!({"bool": true}));
            assert_eq!(p["filter_wet_2"], json!({"f32": 1.0}));
            assert_eq!(p["mod_source_1"], json!({"i32": 3}));
            assert_eq!(p["mod_target_1"], json!({"i32": 4}));
            assert_eq!(p["mod_circuit_target_1"], json!({"i32": 0}));
            assert_eq!(p["mod_target_2"], json!({"i32": 25}));
            assert!(patch.params.keys().eq(schema.defaults.params.keys()));
        }
        for unknown in [
            "thermal_window_3",
            "filter_gravity_3",
            "surprise_typo_1",
            "mod_spectral_target_17",
        ] {
            let mut invalid = json!({"params": {}});
            invalid["params"][unknown] = json!({"i32": 1});
            assert!(schema.decode(&invalid).is_err());
        }
    }

    #[test]
    fn rack_migration_is_slot_scoped_and_supplies_every_missing_circuit_default() {
        let schema = StateSchema::new();
        let mut state: PluginState = serde_json::from_value(json!({
            "version": "0.9.0", "fields": {}, "params": {
                "b_u2_filter_enabled_2": {"bool": true},
                "b_u2_filter_temporal_2": {"bool": true},
                "b_u2_temporal_window_2": {"i32": 1},
                "b_u2_filter_circuit_1": {"i32": 3},
                "b_u2_filter_oversample_1": {"bool": false},
                "b_u2_circuit_value_1_3_1": {"f32": 401.0},
                "b_u2_mod_circuit_target_16": {"i32": 121},
                "b_u2_mod_midi_pitch_source_16": {"i32": 3},
                "h1_temporal_window_2": {"i32": 1},
                "u2_filter_temporal_2": {"bool": true}
            }
        }))
        .unwrap();
        crate::restore_ultra_transform_defaults(&mut state, "b_u2_");
        let p = serde_json::to_value(&state.params).unwrap();
        assert_eq!(p["b_u2_filter_enabled_2"], json!({"bool": true}));
        assert_eq!(p["b_u2_temporal_window_2"], json!({"i32": 1}));
        assert_eq!(p["b_u2_filter_temporal_2"], json!({"bool": true}));
        assert_eq!(p["b_u2_filter_surprise_1"], json!({"bool": false}));
        assert_eq!(p["b_u2_mod_spectral_target_16"], json!({"i32": 0}));
        assert_eq!(p["h1_temporal_window_2"], json!({"i32": 1}));
        assert_eq!(p["u2_filter_temporal_2"], json!({"bool": true}));
        assert_eq!(p["b_u2_filter_circuit_1"], json!({"i32": 3}));
        assert_eq!(p["b_u2_filter_oversample_1"], json!({"bool": false}));
        assert_eq!(p["b_u2_filter_circuit_2"], json!({"i32": 0}));
        assert_eq!(p["b_u2_filter_oversample_2"], json!({"bool": true}));
        assert_eq!(p["b_u2_circuit_value_1_3_1"], json!({"f32": 401.0}));
        assert_eq!(p["b_u2_mod_circuit_target_16"], json!({"i32": 121}));
        assert_eq!(p["b_u2_mod_midi_pitch_source_16"], json!({"i32": 3}));
        assert_eq!(p["b_u2_mod_midi_pitch_source_1"], json!({"i32": 0}));
        for (id, default) in &schema.defaults.params {
            if id.starts_with("circuit_value_") && id != "circuit_value_1_3_1" {
                assert_eq!(
                    p[format!("b_u2_{id}")],
                    serde_json::to_value(default).unwrap(),
                    "{id}"
                );
            }
        }
        crate::restore_ultra_transform_defaults(&mut state, "b_u2_");
        assert_eq!(p, serde_json::to_value(&state.params).unwrap());
    }

    #[test]
    fn user_patch_round_trip_preserves_parameters_and_name() {
        let directory = TestDirectory::new();
        let mut library = Library::with_directory(&[], Some(directory.0.clone()));
        let state = library
            .schema
            .decode(&json!({
                "params": {
                    "osc_trigger_1": {"i32": 1},
                    "engine_voice_limit_1": {"i32": 1},
                    "engine_palette21_1": {"bool": true},
                    "engine_icosik_1": {"bool": true},
                    "engine_icosik_2": {"bool": true},
                    "engine_icosik_amount_2": {"f32": 0.25},
                    "engine_palette21_3": {"bool": true},
                    "engine_octave_down_2": {"bool": true},
                    "engine_transpose_3": {"i32": 7},
                    "engine_fw_n1_op_2": {"i32": 5},
                    "osc_ring_amount_3": {"f32": 0.43},
                    "osc_ring_sine_1": {"bool": true},
                    "osc_ring_rate_1": {"f32": 4.0},
                    "mod_source_7": {"i32": 3},
                    "filter_order": {"i32": 2},
                },
            }))
            .unwrap();
        let expected_params = serde_json::to_value(&state.params).unwrap();
        assert_eq!(expected_params["osc_ring_sine_3"], json!({"bool": false}));
        assert_eq!(expected_params["osc_ring_sine_1"], json!({"bool": true}));
        assert_eq!(expected_params["osc_ring_rate_1"], json!({"f32": 4.0}));
        assert_eq!(expected_params["engine_palette21_1"], json!({"bool": true}));
        assert_eq!(expected_params["engine_icosik_amount_1"], json!({"f32": 1.0}));
        assert_eq!(expected_params["engine_icosik_amount_2"], json!({"f32": 0.25}));
        assert_eq!(
            expected_params["engine_palette21_2"],
            json!({"bool": false})
        );
        assert_eq!(expected_params["engine_palette21_3"], json!({"bool": true}));
        for oscillator in 1..=3 {
            let id = format!("engine_transpose_{oscillator}");
            assert_eq!(expected_params[&id], json!({"f32": match oscillator { 2 => -12.0, 3 => 7.0, _ => 0.0 }}));
        }
        let gui = TestContext(RwLock::new(state));
        library
            .save_user(&gui, "Rustwood", "Bass", "Mono lead layer")
            .unwrap();
        assert!(library.save_user(&gui, "Rustwood", "Lead", "").is_err());
        gui.set_state(library.schema.defaults.clone());

        let reopened = Library::with_directory(&[], Some(directory.0.clone()));
        assert!(reopened.warnings.is_empty());
        let patch = &reopened.expansions[1].presets[0];
        assert_eq!(patch.category, "Bass");
        assert_eq!(patch.description, "Mono lead layer");
        assert_eq!(patch.voices, Some(1));
        patch.apply(&gui);
        let recalled = gui.get_state();
        assert_eq!(
            serde_json::to_value(&recalled.params).unwrap(),
            expected_params
        );
        assert_eq!(recalled.fields[PRESET_NAME_FIELD], "\"Rustwood\"");
        library.delete_user("Rustwood").unwrap();
        assert!(library.expansions[1].presets.is_empty());
    }

    #[test]
    fn pack_and_factory_patches_fill_missing_parameters_from_defaults() {
        let directory = TestDirectory::new();
        let pack_directory = directory.0.join("Expansions/side-a");
        fs::create_dir_all(&pack_directory).unwrap();
        fs::write(
            pack_directory.join("pack.json"),
            json!({
                "format": PACK_FORMAT, "version": 1, "id": "side-a", "name": "Side A",
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            pack_directory.join("Drone.ultrapreset"),
            json!({
                "format": PATCH_FORMAT, "version": 1, "name": "Drone",
                "state": {"params": {"osc_trigger_1": {"i32": 0}}},
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            pack_directory.join("Bad.ultrapreset"),
            json!({
                "format": PATCH_FORMAT, "version": 1, "name": "Corrupt",
                "state": {"params": {"filter_order": {"i32": 17}}},
            })
            .to_string(),
        )
        .unwrap();

        let factory = [FactoryPreset {
            name: "Test tone",
            category: "Keys",
            description: "",
            parameters: &[
                ("osc_trigger_1", Plain::Int(1)),
                ("engine_voice_limit_1", Plain::Int(8)),
            ],
        }];
        let mut library = Library::with_directory(&factory, Some(directory.0.clone()));
        assert_eq!(library.expansions[0].presets[0].voices, Some(8));
        assert_eq!(library.warnings.len(), 1);
        let expansion = &library.expansions[2];
        assert_eq!(expansion.kind, ExpansionKind::Pack);
        assert_eq!(expansion.id, "side-a");
        assert_eq!(expansion.presets.len(), 1);
        let drone = &expansion.presets[0];
        assert_eq!(drone.category, "Other");
        assert_eq!(drone.voices, None);
        assert_eq!(
            drone.state.params.len(),
            library.schema.defaults.params.len()
        );
        let factory_params =
            serde_json::to_value(&library.expansions[0].presets[0].state.params).unwrap();
        let pack_params = serde_json::to_value(&drone.state.params).unwrap();
        for parameter in ["palette21", "octave_down"] {
            for oscillator in 1..=3 {
                let id = format!("engine_{parameter}_{oscillator}");
                assert_eq!(factory_params[&id], json!({"bool": false}));
                assert_eq!(pack_params[&id], json!({"bool": false}));
            }
        }
        assert!(library.delete_user("Drone").is_err());
        assert!(pack_directory.join("Drone.ultrapreset").is_file());
    }
}

#[cfg(test)]mod usage_metadata_tests{use super::*;#[test]fn legacy_patches_remain_unclassified_and_tags_do_not_change_sound_parameters(){let schema=StateSchema::new();let state=schema.decode(&json!({"params":{}})).unwrap();let mut p=Preset::new("Input side","Utility","",state).unwrap();assert_eq!(p.usage,"Unspecified");let before=serde_json::to_value(&p.state).unwrap();p.usage="AudioInput".into();assert_eq!(serde_json::to_value(&p.state).unwrap(),before);}}
