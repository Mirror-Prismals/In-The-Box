//! Original VST3 preset container and keyed Starried state bytes.
use starried_dsp::params::*;
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
const UID: &[u8; 32] = b"78FBC0B1D5DF4C709658D789B4AF1601";
pub fn directory() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        home.join("Library/Audio/Presets/Starried")
    } else if cfg!(windows) {
        home.join("Documents/VST3 Presets/Mirror Prismals/Starried")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("Starried/Presets")
    }
}
pub fn list() -> Vec<PathBuf> {
    let mut v = fs::read_dir(directory())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| e.to_string_lossy().eq_ignore_ascii_case("vstpreset"))
                    .unwrap_or(false)
        })
        .collect::<Vec<_>>();
    v.sort_by(|a, b| {
        let aa = a.file_name().unwrap_or_default().to_string_lossy();
        let bb = b.file_name().unwrap_or_default().to_string_lossy();
        aa.to_lowercase()
            .cmp(&bb.to_lowercase())
            .then_with(|| aa.cmp(&bb))
    });
    v
}
pub fn encode(v: &Values) -> Result<Vec<u8>, String> {
    if !valid_values(v) {
        return Err("The preset contains invalid settings or engine order.".into());
    }
    let state = encode_state(v);
    let mut bytes = Vec::new();
    bytes.extend(b"VST3");
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(UID);
    bytes.extend((48u64 + state.len() as u64).to_le_bytes());
    bytes.extend(&state);
    bytes.extend(b"List");
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(b"Comp");
    bytes.extend(48u64.to_le_bytes());
    bytes.extend((state.len() as u64).to_le_bytes());
    Ok(bytes)
}
pub fn decode(b: &[u8]) -> Result<Values, String> {
    let bad = || "This VST3 preset is damaged or incomplete.".to_string();
    if b.len() < 76 || b.len() > 1024 * 1024 || &b[..4] != b"VST3" {
        return Err(bad());
    }
    let u32at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    if u32at(4) != 1 {
        return Err(bad());
    }
    if !b[8..40].eq_ignore_ascii_case(UID) {
        return Err("Choose a preset made for Starried.".into());
    }
    let at = u64at(40);
    if at < 48 || at > b.len() as u64 - 8 {
        return Err(bad());
    }
    let at = at as usize;
    if &b[at..at + 4] != b"List" {
        return Err(bad());
    }
    let count = u32at(at + 4) as usize;
    if count == 0 || count > 128 || count > (b.len() - at - 8) / 20 {
        return Err(bad());
    }
    let mut ids = HashSet::new();
    let mut state = None;
    for i in 0..count {
        let j = at + 8 + 20 * i;
        let id = &b[j..j + 4];
        let off = u64at(j + 4);
        let size = u64at(j + 12);
        if off < 48 || off > at as u64 || size > at as u64 - off || !ids.insert(id) {
            return Err(bad());
        }
        if id == b"Comp" {
            state = Some(&b[off as usize..(off + size) as usize]);
        }
    }
    let s = state.ok_or("The preset has no Starried settings.")?;
    if s.len() < 12 {
        return Err(bad());
    }
    let version = u32::from_le_bytes(s[4..8].try_into().unwrap());
    let count = u32::from_le_bytes(s[8..12].try_into().unwrap()) as usize;
    if !(1..=5).contains(&version) || count > ParamCapacity || s.len() != 12 + count * 12 {
        return Err(bad());
    }
    let mut seen = HashSet::new();
    for i in 0..count {
        let j = 12 + i * 12;
        let id = u32::from_le_bytes(s[j..j + 4].try_into().unwrap()) as usize;
        let val = f64::from_le_bytes(s[j + 4..j + 12].try_into().unwrap());
        let legacy = definition(id).is_some()
            || (100..=105).contains(&id)
            || (110..=111).contains(&id)
            || (120..=121).contains(&id)
            || (130..=135).contains(&id)
            || (143..=146).contains(&id)
            || (150..=156).contains(&id);
        if id >= ParamCapacity
            || !seen.insert(id)
            || !val.is_finite()
            || !(0.0..=1.0).contains(&val)
            || (if version < 4 {
                !legacy || id == Engine || (160..=162).contains(&id)
            } else {
                definition(id).is_none()
            })
        {
            return Err("The preset contains invalid settings or engine order.".into());
        }
    }
    decode_state(s).map_err(str::to_string)
}
pub fn load(path: &Path) -> Result<Values, String> {
    let size = path.metadata().map_err(|e| e.to_string())?.len();
    if size > 1024 * 1024 {
        return Err("This is not a complete Starried VST3 preset.".into());
    }
    decode(&fs::read(path).map_err(|e| e.to_string())?)
}
pub fn save(path: &Path, v: &Values) -> Result<(), String> {
    let data = encode(v)?;
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let name = path
        .file_name()
        .ok_or("Invalid preset name")?
        .to_string_lossy();
    let temporary = parent.join(format!(
        "{name}.tmp.{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        f.write_all(&data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temporary, path)
    })()
    .map_err(|e: std::io::Error| e.to_string());
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_roundtrip() {
        let mut v = default_values();
        v[SSelected] = 1.;
        v[SEnabled] = 1.;
        v[SMode] = 1.;
        v[SRightDelay] = 0.37;
        v[SPosition] = 0.;
        assert_eq!(decode(&encode(&v).unwrap()).unwrap(), v);
    }
    #[test]
    fn damaged_rejected() {
        let mut b = encode(&default_values()).unwrap();
        b[40] = 255;
        assert!(decode(&b).is_err());
    }
}
