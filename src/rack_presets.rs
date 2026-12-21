use nih_plug::{prelude::PluginState, wrapper::state::ParamValue};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const FORMAT: &str = "in-the-box-rack-preset";
const VERSION: u64 = 1;
const EXTENSION: &str = ".itb-rack.json";
const MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone,Copy,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
pub enum Usage {#[default] Unspecified, Either, AudioInput, MidiNotes}
impl Usage {pub fn label(self)->&'static str{match self{Self::Unspecified=>"Unspecified",Self::Either=>"Audio or MIDI",Self::AudioInput=>"External audio required",Self::MidiNotes=>"MIDI notes required"}}pub fn available(self,has_audio:bool)->bool{self!=Self::AudioInput||has_audio}}
pub fn usage(name:&str)->Usage{let read=||->Option<Usage>{let name=checked_name(name).ok()?;let bytes=fs::read(directory().ok()?.join(format!("{name}{EXTENSION}"))).ok()?;if bytes.len()>MAX_BYTES{return None;}let json:serde_json::Value=serde_json::from_slice(&bytes).ok()?;serde_json::from_value(json.get("usage")?.clone()).ok()};read().unwrap_or_default()}
pub fn save_with_usage(name:&str,state:&PluginState,usage:Usage)->Result<(),String>{save_in_with_usage(&directory()?,name,state,usage)}

fn user_path(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn directory() -> Result<PathBuf, String> {
    let root = if cfg!(target_os = "macos") {
        user_path("HOME").map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        user_path("APPDATA")
            .or_else(|| user_path("USERPROFILE").map(|home| home.join("AppData/Roaming")))
    } else {
        user_path("XDG_DATA_HOME")
            .or_else(|| user_path("HOME").map(|home| home.join(".local/share")))
    };
    root.map(|root| root.join("Mirror Prismals/In the Box/Rack Presets"))
        .ok_or_else(|| "Could not locate your rack presets folder.".to_owned())
}

fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a name for this rack preset.".into());
    }
    if name.len() > 120 {
        return Err("Choose a shorter rack preset name.".into());
    }
    if name.ends_with('.')
        || name
            .chars()
            .any(|character| character.is_control() || "<>:\"/\\|?*".contains(character))
    {
        return Err(
            "The rack preset name contains characters that cannot be used in a file name.".into(),
        );
    }
    // Keep names portable even when the same presets are copied between systems.
    let base = name
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    let windows_device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|number| {
                number.chars().count() == 1 && "123456789¹²³".contains(number)
            })
        });
    if windows_device {
        return Err("Choose a different rack preset name.".into());
    }
    Ok(name)
}

pub fn list() -> Result<Vec<String>, String> {
    list_in(&directory()?)
}

fn list_in(directory: &Path) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Could not list rack presets. {error}")),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not list rack presets. {error}"))?;
        if !entry.file_type().is_ok_and(|file_type| file_type.is_file()) {
            continue;
        }
        let file_name = entry.file_name();
        if let Some(name) = file_name
            .to_str()
            .and_then(|file| file.strip_suffix(EXTENSION))
        {
            if checked_name(name) == Ok(name) {
                names.push(name.to_owned());
            }
        }
    }
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    Ok(names)
}

pub fn load(name: &str) -> Result<PluginState, String> {
    load_from(&directory()?, name)
}

fn load_from(directory: &Path, name: &str) -> Result<PluginState, String> {
    let name = checked_name(name)?;
    let path = directory.join(format!("{name}{EXTENSION}"));
    let read_error = |error| format!("Could not read the rack preset. {error}");
    let metadata = fs::symlink_metadata(&path).map_err(read_error)?;
    if !metadata.is_file() {
        return Err("The rack preset must be a file.".into());
    }
    let too_large = || "This rack preset exceeds the size limit.".to_owned();
    if metadata.len() > MAX_BYTES as u64 {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(read_error)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let damaged = || "This rack preset is damaged or incomplete.".to_owned();
    let mut preset: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
    if preset.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
        return Err("Choose a whole-rack preset made for In the Box.".into());
    }
    if preset.get("version").and_then(serde_json::Value::as_u64) != Some(VERSION) {
        return Err("This rack preset format version is unsupported.".into());
    }
    let state = preset
        .as_object_mut()
        .and_then(|object| object.remove("state"))
        .ok_or_else(damaged)?;
    serde_json::from_value(state).map_err(|_| damaged())
}

pub fn save(name: &str, state: &PluginState) -> Result<(), String> {
    save_in(&directory()?, name, state)
}

fn save_in(directory: &Path, name: &str, state: &PluginState) -> Result<(), String> {save_in_with_usage(directory,name,state,Usage::Unspecified)}
fn save_in_with_usage(directory: &Path, name: &str, state: &PluginState, usage:Usage) -> Result<(), String> {
    let name = checked_name(name)?;
    if state
        .params
        .values()
        .any(|value| matches!(value, ParamValue::F32(value) if !value.is_finite()))
    {
        return Err("The rack has an invalid parameter value.".into());
    }
    let encode_error = |error| format!("Could not encode the rack preset. {error}");
    let state = serde_json::to_value(state).map_err(encode_error)?;
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "format": FORMAT,
        "version": VERSION,
        "usage": usage,
        "state": state,
    }))
    .map_err(encode_error)?;
    if bytes.len() > MAX_BYTES {
        return Err("The rack state exceeds the preset size limit.".into());
    }
    let write_error = |error| format!("Could not save the rack preset. {error}");
    fs::create_dir_all(directory).map_err(write_error)?;
    let path = directory.join(format!("{name}{EXTENSION}"));
    let (temporary, mut file) = temporary_file(directory).map_err(write_error)?;
    let result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    // Only publish a complete preset. A hard link also prevents another instance's save from
    // being replaced if both instances try to save the same name at once.
    let result = result.and_then(|()| fs::hard_link(&temporary, path));
    let _ = fs::remove_file(temporary);
    match result {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err("A rack preset already uses that name.".into())
        }
        result => result.map_err(write_error),
    }
}

fn temporary_file(directory: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(
            ".rack-preset-{}-{sequence}.tmp",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rack::Rack;
    use color_distortion_ultra::EmbeddedMode;
    use nih_plug::prelude::Params;
    use starried_dsp::params::{default_values, definition, encode_state, QPattern};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn whole_rack_preset_roundtrips_without_overwriting() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("itb-rack-preset-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let rack = Rack::new(EmbeddedMode::Instrument);
        let initial = rack.serialize_fields();
        let mut fields = initial.clone();
        let mut starried = default_values();
        starried[QPattern] = definition(QPattern).unwrap().normalized(3_825_119_687.);
        fields.insert(
            "star_state".into(),
            encode_state(&starried)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        );
        fields.insert("u1_ultra_preset_name".into(), "\"Soft pad\"".into());
        fields.insert("h1_hyacinth_ultra_preset".into(), "\"Long pluck\"".into());
        rack.deserialize_fields(&fields);
        let state = PluginState {
            version: env!("CARGO_PKG_VERSION").into(),
            params: [
                ("load1".into(), ParamValue::Bool(true)),
                ("loadh".into(), ParamValue::Bool(true)),
                ("loadrs".into(), ParamValue::Bool(true)),
                ("loadstar".into(), ParamValue::Bool(true)),
                ("module_order".into(), ParamValue::I32(54)),
            ]
            .into(),
            fields: rack.serialize_fields(),
        };
        let result = std::panic::catch_unwind(|| {
            assert_ne!(state.fields["star_state"], initial["star_state"]);
            assert_eq!(state.fields["u1_ultra_preset_name"], "\"Soft pad\"");
            assert_eq!(state.fields["h1_hyacinth_ultra_preset"], "\"Long pluck\"");
            save_in(&directory, "  A new rack  ", &state).unwrap();
            assert_eq!(list_in(&directory).unwrap(), ["A new rack"]);
            let saved = load_from(&directory, "A new rack").unwrap();
            assert_eq!(
                serde_json::to_value(saved).unwrap(),
                serde_json::to_value(&state).unwrap()
            );
            assert!(save_in(&directory, "A new rack", &state).is_err());
            assert!(save_in(&directory, "../escaped", &state).is_err());
            assert!(load_from(&directory, "..\\escaped").is_err());
        });
        fs::remove_dir_all(&directory).unwrap();
        result.unwrap();
    }
}

#[cfg(test)]mod usage_tests{use super::*;#[test]fn only_explicit_external_audio_requirements_disable_a_midi_instance(){assert!(!Usage::AudioInput.available(false));assert!(Usage::AudioInput.available(true));for usage in[Usage::Unspecified,Usage::Either,Usage::MidiNotes]{assert!(usage.available(false));assert!(usage.available(true));}}}
