//! Portable plain-value presets. Files and validation are used only by the editor.
use crate::{Controls, InputSource, SynthesisMode, LAB_CLIP_DEFAULT_OFFSETS};
use ifs_dsp::firmware::{FirmwareConfig, Node};
use nih_plug::prelude::*;
use serde_json::{json, Map, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_PRESET_BYTES: u64 = 128 * 1024;
const RETIRED_ENGINE_PARAMS: [&str; 6] = [
    "cnot_toggle_ui",
    "palette_enabled",
    "palette_r",
    "palette_g",
    "palette_b",
    "vision_mode",
];

pub(crate) fn is_retired_ultra_param(id: &str) -> bool {
    id
            .strip_prefix("engine_")
            .and_then(|id| id.rsplit_once('_'))
            .is_some_and(|(parameter, oscillator)| {
                matches!(oscillator, "1" | "2" | "3") && RETIRED_ENGINE_PARAMS.contains(&parameter)
            })
}

#[derive(Clone)]
pub(crate) struct Preset {
    pub name: String,
    pub parameters: Map<String, Value>,
    pub firmware: FirmwareConfig,
}

enum Parameter<'a> {
    Float(&'a FloatParam),
    Int(&'a IntParam),
    Bool(&'a BoolParam),
    Engine(&'a EnumParam<SynthesisMode>),
    Source(&'a EnumParam<InputSource>),
}
fn parameters(c: &Controls) -> [(&'static str, Parameter<'_>); 41] {
    use Parameter::*;
    [
        ("rate", Float(&c.rate)),
        ("feedback", Float(&c.feedback)),
        ("wet", Float(&c.wet)),
        ("gain", Float(&c.gain)),
        ("cnot", Float(&c.cnot)),
        ("source", Source(&c.source)),
        ("bypass", Bool(&c.bypass)),
        ("engine_mode", Engine(&c.mode)),
        ("icosik", Bool(&c.icosik)),
        ("icosik_amount", Float(&c.icosik_amount)),
        ("subhex", Bool(&c.subhex)),
        ("dyn_mode", Int(&c.dyn_mode)),
        ("lab_mode", Int(&c.lab_mode)),
        ("lab_clip_enabled", Bool(&c.lab_clip_enabled)),
        ("lab_clip_l", Float(&c.lab_clip_l)),
        ("lab_clip_a", Float(&c.lab_clip_a)),
        ("lab_clip_b", Float(&c.lab_clip_b)),
        ("color_order", Int(&c.color_order)),
        ("palette21", Bool(&c.palette21)),
        ("anna", Bool(&c.anna)),
        ("moth_mode", Int(&c.moth_mode)),
        ("midi_trigger", Bool(&c.midi_trigger)),
        ("octave_down", Bool(&c.octave_down)),
        ("transpose", Float(&c.transpose)),
        ("voice_limit", Int(&c.voice_limit)),
        ("glissando_ms", Float(&c.glissando_ms)),
        ("mpe", Bool(&c.mpe)),
        ("bend_range", Float(&c.bend_range)),
        ("mpe_bend_range", Float(&c.mpe_bend_range)),
        ("su3_rate", Float(&c.su3_rate)),
        ("su3_feedback", Float(&c.su3_feedback)),
        ("su3_mix", Float(&c.su3_mix)),
        ("su3_twist", Float(&c.su3_twist)),
        ("su3_drive", Float(&c.su3_drive)),
        ("su3_wet", Float(&c.su3_wet)),
        ("su3_level", Float(&c.su3_level)),
        ("engine_blend", Float(&c.engine_blend)),
        ("anna_amount", Float(&c.anna_amount)),
        ("palette21_amount", Float(&c.palette21_amount)),
        ("subhex_amount", Float(&c.subhex_amount)),
        ("transform_knobs", Bool(&c.transform_knobs)),
    ]
}
fn engine_index(value: SynthesisMode) -> i32 {
    if value == SynthesisMode::Su3 {
        1
    } else {
        0
    }
}
fn source_index(value: InputSource) -> i32 {
    match value {
        InputSource::Mid => 0,
        InputSource::Left => 1,
        InputSource::Right => 2,
        InputSource::Side => 3,
    }
}
impl Parameter<'_> {
    fn value(&self) -> Value {
        match self {
            Self::Float(p) => json!(p.value()),
            Self::Int(p) => json!(p.value()),
            Self::Bool(p) => json!(p.value()),
            Self::Engine(p) => json!(engine_index(p.value())),
            Self::Source(p) => json!(source_index(p.value())),
        }
    }
    fn validate(&self, v: &Value) -> bool {
        match self {
            Self::Float(p) => v.as_f64().is_some_and(|v| {
                v.is_finite()
                    && v >= p.preview_plain(0.0) as f64 - 1e-7
                    && v <= p.preview_plain(1.0) as f64 + 1e-7
            }),
            Self::Int(p) => v.as_i64().is_some_and(|v| {
                v >= i64::from(p.preview_plain(0.0)) && v <= i64::from(p.preview_plain(1.0))
            }),
            Self::Bool(_) => v.is_boolean(),
            Self::Engine(_) => v.as_i64().is_some_and(|v| (0..=1).contains(&v)),
            Self::Source(_) => v.as_i64().is_some_and(|v| (0..=3).contains(&v)),
        }
    }
    fn apply(&self, setter: &ParamSetter, v: &Value) {
        macro_rules! set {
            ($p:expr,$v:expr) => {{
                setter.begin_set_parameter($p);
                setter.set_parameter($p, $v);
                setter.end_set_parameter($p);
            }};
        }
        match self {
            Self::Float(p) => set!(*p, v.as_f64().unwrap() as f32),
            Self::Int(p) => set!(*p, v.as_i64().unwrap() as i32),
            Self::Bool(p) => set!(*p, v.as_bool().unwrap()),
            Self::Engine(p) => set!(
                *p,
                if v.as_i64() == Some(1) {
                    SynthesisMode::Su3
                } else {
                    SynthesisMode::Original
                }
            ),
            Self::Source(p) => set!(
                *p,
                [
                    InputSource::Mid,
                    InputSource::Left,
                    InputSource::Right,
                    InputSource::Side
                ][v.as_u64().unwrap() as usize]
            ),
        }
    }
}
fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 80
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
        && !matches!(name, "." | "..")
}
fn bounded(v: &Value, max: u8) -> Result<u8, String> {
    v.as_u64()
        .filter(|&n| n <= u64::from(max))
        .map(|n| n as u8)
        .ok_or_else(|| "Firmware selector is out of range".into())
}
fn array<'a>(v: &'a Value, n: usize) -> Result<&'a [Value], String> {
    v.as_array()
        .filter(|a| a.len() == n)
        .map(Vec::as_slice)
        .ok_or_else(|| "Firmware array has the wrong length".into())
}
impl Preset {
    pub fn capture(name: &str, c: &Controls) -> Result<Self, String> {
        if !valid_name(name) {
            return Err("Use a preset name of 1–80 characters without path separators.".into());
        }
        Ok(Self {
            name: name.trim().into(),
            parameters: parameters(c)
                .into_iter()
                .map(|(id, p)| (id.into(), p.value()))
                .collect(),
            firmware: c.firmware(),
        })
    }
    pub fn json(&self) -> Value {
        json!({"format":"color-distortion-preset","version":1,"name":self.name,"parameters":self.parameters,
        "firmware":{"nodes":self.firmware.nodes.map(|n|json!({"op":n.op,"a":n.a,"b":n.b})),"outputs":self.firmware.outputs,"feedback":self.firmware.feedback,"knobs":self.firmware.knobs}})
    }
    pub fn parse(v: &Value, c: &Controls) -> Result<Self, String> {
        if v["format"] != "color-distortion-preset" || v["version"].as_u64() != Some(1) {
            return Err("This is not a version 1 Color Distortion preset.".into());
        }
        let name = v["name"]
            .as_str()
            .filter(|n| valid_name(n))
            .ok_or("Invalid preset name")?;
        let mut values = v["parameters"]
            .as_object()
            .ok_or("Invalid preset parameters")?
            .clone();
        for id in RETIRED_ENGINE_PARAMS {
            values.remove(id);
        }
        let known = parameters(c);
        if values.len() > known.len() {
            return Err("Invalid preset parameters".into());
        }
        for (id, value) in &values {
            let p = known
                .iter()
                .find(|(key, _)| *key == id)
                .ok_or_else(|| format!("Unknown preset parameter: {id}"))?;
            if !p.1.validate(value) {
                return Err(format!("Invalid value for {id}"));
            }
        }
        let f = &v["firmware"];
        let nodes = array(&f["nodes"], 4)?
            .iter()
            .map(|n| {
                Ok(Node {
                    op: bounded(&n["op"], 8)?,
                    a: bounded(&n["a"], 9)?,
                    b: bounded(&n["b"], 9)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let outputs = array(&f["outputs"], 2)?;
        let knobs = array(&f["knobs"], 7)?;
        let firmware = FirmwareConfig {
            nodes: nodes.try_into().unwrap(),
            outputs: [bounded(&outputs[0], 9)?, bounded(&outputs[1], 9)?],
            feedback: bounded(&f["feedback"], 8)?,
            knobs: std::array::from_fn(|i| bounded(&knobs[i], 6).unwrap_or(255)),
        };
        if firmware.knobs.iter().any(|v| *v > 6) {
            return Err("Invalid knob assignment".into());
        }
        values.entry("color_order").or_insert_with(|| json!(0));
        values.entry("palette21").or_insert_with(|| json!(false));
        values.entry("anna").or_insert_with(|| json!(false));
        values.entry("moth_mode").or_insert_with(|| json!(0));
        let down = values.get("octave_down").and_then(Value::as_bool).unwrap_or(false);
        let transpose = values.get("transpose").and_then(Value::as_f64).unwrap_or(0.0);
        let offset = if down { 12.0 } else { 0.0 };
        values.insert("transpose".into(), json!((transpose - offset).max(-48.0)));
        values.insert("octave_down".into(), json!(false));
        for key in crate::TRANSFORM_AMOUNTS {
            values.entry(key).or_insert_with(|| json!(1.0));
        }
        values
            .entry("transform_knobs")
            .or_insert_with(|| json!(false));
        values.entry("glissando_ms").or_insert_with(|| json!(0.0));
        values
            .entry("lab_clip_enabled")
            .or_insert_with(|| json!(false));
        for (key, default) in ["lab_clip_l", "lab_clip_a", "lab_clip_b"]
            .into_iter()
            .zip(LAB_CLIP_DEFAULT_OFFSETS)
        {
            values.entry(key).or_insert_with(|| json!(default));
        }
        Ok(Self {
            name: name.into(),
            parameters: values,
            firmware,
        })
    }
    pub fn apply(&self, c: &Controls, setter: &ParamSetter) -> Result<(), String> {
        // Validate the complete payload first: a rejected file changes no parameters.
        let checked = Self::parse(&self.json(), c)?;
        for (id, p) in parameters(c) {
            if let Some(value) = checked.parameters.get(id) {
                p.apply(setter, value);
            }
        }
        c.apply_firmware(setter, checked.firmware);
        Ok(())
    }
    pub fn load(path: &Path, c: &Controls) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_PRESET_BYTES {
            return Err("Preset exceeds 128 KiB".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(MAX_PRESET_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_PRESET_BYTES {
            return Err("Preset exceeds 128 KiB".into());
        }
        Self::parse(
            &serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            c,
        )
    }
    pub fn save(&self, directory: &Path) -> Result<PathBuf, String> {
        if !valid_name(&self.name) {
            return Err("Invalid preset name".into());
        }
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let path = directory.join(format!("{}.json", self.name));
        let temp = directory.join(format!(".{}.{}.tmp", self.name, std::process::id()));
        let bytes = serde_json::to_vec_pretty(&self.json()).map_err(|e| e.to_string())?;
        fs::write(&temp, bytes).map_err(|e| e.to_string())?;
        fs::rename(&temp, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }
}
// Retain the existing library across the Color Distortion Original rename.
pub fn preset_directory() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("Library/Application Support/Color Distortion Ultra/Presets")
    }
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join("Color Distortion Ultra/Presets")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
            .join("Color Distortion Ultra/Presets")
    }
}
pub(crate) fn factory(_c: &Controls) -> Vec<Preset> {
    let defaults = Controls::for_variant();
    let mut normal = Preset::capture("Factory — Normal", &defaults).unwrap();
    normal.firmware = FirmwareConfig::default();
    normal.parameters.insert("rate".into(), json!(220.0));
    normal.parameters.insert("gain".into(), json!(0.08));
    normal.parameters.insert("wet".into(), json!(1.0));
    let mut cross = normal.clone();
    cross.name = "Factory — Bent crossfeed".into();
    cross.firmware.nodes[0] = Node { op: 2, a: 0, b: 5 };
    cross.firmware.nodes[1] = Node { op: 1, a: 1, b: 0 };
    cross.firmware.outputs = [6, 7];
    cross.firmware.feedback = 5;
    let mut fold = normal.clone();
    fold.name = "Factory — Bent fold".into();
    fold.firmware.nodes[0] = Node { op: 8, a: 0, b: 1 };
    fold.firmware.nodes[1] = Node { op: 7, a: 1, b: 0 };
    fold.firmware.nodes[2] = Node { op: 5, a: 6, b: 7 };
    fold.firmware.outputs = [8, 7];
    vec![normal, cross, fold]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_preset_resets_wiring_and_connected_examples_are_bent() {
        let c = Controls {
            fw_out_l: IntParam::new("Out", 9, IntRange::Linear { min: 0, max: 9 }),
            ..Controls::default()
        };
        let factory = factory(&c);
        assert_eq!(factory[0].firmware, FirmwareConfig::default());
        assert!(factory[1..]
            .iter()
            .all(|p| p.firmware.is_bent() && p.firmware.outputs.iter().any(|&source| source >= 6)));
    }
    #[test]
    fn presets_roundtrip_plain_values_and_wiring() {
        let c = Controls::default();
        for p in factory(&c) {
            let loaded = Preset::parse(&p.json(), &c).unwrap();
            assert_eq!(loaded.json(), p.json());
        }
    }

    #[test]
    fn engine_preset_transforms_and_pitch_settings_round_trip_with_legacy_defaults() {
        let c = Controls {
            palette21: BoolParam::new("21 Colors", true),
            anna: BoolParam::new("Anna", true),
            moth_mode: IntParam::new("Moth Dance", 2, IntRange::Linear { min: 0, max: 2 }),
            octave_down: BoolParam::new("Octave Down", true),
            glissando_ms: FloatParam::new(
                "Glissando",
                412.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 2000.0,
                },
            ),
            ..Controls::default()
        };
        let mut captured = Preset::capture("Transforms", &c).unwrap().json();
        assert_eq!(captured["parameters"]["palette21"], json!(true));
        assert_eq!(captured["parameters"]["octave_down"], json!(true));
        let loaded = Preset::parse(&captured, &c).unwrap();
        assert_eq!(loaded.parameters["palette21"], json!(true));
        assert_eq!(loaded.parameters["anna"], json!(true));
        assert_eq!(loaded.parameters["moth_mode"], json!(2));
        assert_eq!(loaded.parameters["octave_down"], json!(false));
        assert_eq!(loaded.parameters["transpose"], json!(-12.0));
        assert_eq!(loaded.parameters["glissando_ms"], json!(412.0));
        let params = captured["parameters"].as_object_mut().unwrap();
        for key in [
            "palette21",
            "anna",
            "moth_mode",
            "octave_down",
            "transpose",
            "glissando_ms",
        ] {
            params.remove(key);
        }
        let legacy = Preset::parse(&captured, &c).unwrap();
        assert_eq!(legacy.parameters["palette21"], json!(false));
        assert_eq!(legacy.parameters["anna"], json!(false));
        assert_eq!(legacy.parameters["moth_mode"], json!(0));
        assert_eq!(legacy.parameters["octave_down"], json!(false));
        assert_eq!(legacy.parameters["transpose"], json!(0.0));
        assert_eq!(legacy.parameters["glissando_ms"], json!(0.0));
    }
    #[test]
    fn engine_preset_lab_clip_round_trips_with_legacy_defaults() {
        let offset =
            |value, min, max| FloatParam::new("Offset", value, FloatRange::Linear { min, max });
        let c = Controls {
            lab_clip_enabled: BoolParam::new("Lab Clip", true),
            lab_clip_l: offset(-21.5, -100.0, 100.0),
            lab_clip_a: offset(-96.0, -128.0, 127.0),
            lab_clip_b: offset(87.5, -128.0, 127.0),
            ..Controls::default()
        };
        let mut captured = Preset::capture("Lab Clip", &c).unwrap().json();
        let explicit = Preset::parse(&captured, &c).unwrap();
        assert_eq!(explicit.parameters["lab_clip_enabled"], json!(true));
        assert_eq!(explicit.parameters["lab_clip_l"], json!(-21.5));
        assert_eq!(explicit.parameters["lab_clip_a"], json!(-96.0));
        assert_eq!(explicit.parameters["lab_clip_b"], json!(87.5));

        let params = captured["parameters"].as_object_mut().unwrap();
        for key in ["lab_clip_enabled", "lab_clip_l", "lab_clip_a", "lab_clip_b"] {
            params.remove(key);
        }
        let old = Preset::parse(&captured, &c).unwrap();
        assert_eq!(old.parameters["lab_clip_enabled"], json!(false));
        for (key, default) in ["lab_clip_l", "lab_clip_a", "lab_clip_b"]
            .into_iter()
            .zip(LAB_CLIP_DEFAULT_OFFSETS)
        {
            assert_eq!(old.parameters[key], json!(default));
        }
    }
    #[test]
    fn engine_presets_ignore_removed_color_map_and_vision_parameters() {
        let c = Controls::default();
        let original = Preset::capture("Test", &c).unwrap().json();
        let mut legacy = original.clone();
        legacy["parameters"]["palette_enabled"] = json!(true);
        legacy["parameters"]["palette_r"] = json!(0xA1B2C3);
        legacy["parameters"]["palette_g"] = json!(0);
        legacy["parameters"]["palette_b"] = json!(0xFFFFFF);
        legacy["parameters"]["vision_mode"] = json!(3);
        legacy["parameters"]["cnot_toggle_ui"] = json!(false);

        let loaded = Preset::parse(&legacy, &c).unwrap();
        assert_eq!(loaded.json(), original);

        legacy["parameters"]["vision_mode_extra"] = json!(2);
        assert!(Preset::parse(&legacy, &c).is_err());
    }

    #[test]
    fn validation_rejects_the_whole_bad_payload() {
        let c = Controls::default();
        let base = Preset::capture("Test", &c).unwrap();
        for edit in [0, 1, 2, 3, 4] {
            let mut v = base.json();
            match edit {
                0 => v["firmware"]["nodes"][0]["a"] = json!(10),
                1 => v["firmware"]["knobs"][0] = json!(7),
                2 => v["parameters"]["rate"] = json!(-1),
                3 => v["parameters"]["unknown"] = json!(1),
                _ => v["parameters"]["mpe"] = json!(1),
            };
            assert!(Preset::parse(&v, &c).is_err());
        }
    }
    #[test]
    fn user_preset_saves_loads_and_deletes() {
        let c = Controls::default();
        let dir = std::env::temp_dir().join(format!(
            "color-presets-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let p = Preset::capture("My patch", &c).unwrap();
        let path = p.save(&dir).unwrap();
        assert_eq!(Preset::load(&path, &c).unwrap().json(), p.json());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
