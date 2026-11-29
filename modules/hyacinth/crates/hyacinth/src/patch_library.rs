//! Named patches live outside a DAW session so another instrument can load them.
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn library_dir() -> io::Result<PathBuf> {
    application_patch_dir("Hyacinth")
}
pub(crate) fn application_patch_dir(application: &str) -> io::Result<PathBuf> {
    let env = |name| std::env::var_os(name).map(PathBuf::from);
    let root = if cfg!(target_os = "macos") {
        env("HOME").map(|p| p.join("Library/Application Support"))
    } else if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|p| p.join(".local/share")))
    }
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Cannot locate the user patch directory",
        )
    })?;
    Ok(root.join(application).join("Patches"))
}
fn file(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || name.starts_with('.')
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Use a patch name of 1–80 characters without slashes or reserved filename characters.",
        ));
    }
    Ok(dir.join(format!("{name}.json")))
}
pub fn list() -> io::Result<Vec<String>> {
    list_at(&library_dir()?)
}
pub(crate) fn list_at(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(names),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            if let Some(s) = path.file_stem().and_then(|s| s.to_str()) {
                names.push(s.to_owned());
            }
        }
    }
    names.sort_by_key(|s| s.to_lowercase());
    Ok(names)
}
pub fn load<T: DeserializeOwned>(name: &str) -> io::Result<T> {
    load_at(&library_dir()?, name)
}
pub(crate) fn load_at<T: DeserializeOwned>(dir: &Path, name: &str) -> io::Result<T> {
    const MAX_PATCH_BYTES: u64 = 1_000_000;
    let path = file(dir, name)?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_PATCH_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PATCH_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Patch file is too large",
        ));
    }
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn save<T: Serialize>(name: &str, patch: &T, replace: bool) -> io::Result<()> {
    save_at(&library_dir()?, name, patch, replace)
}
pub(crate) fn save_at<T: Serialize>(
    dir: &Path,
    name: &str,
    patch: &T,
    replace: bool,
) -> io::Result<()> {
    let path = file(dir, name)?;
    fs::create_dir_all(dir)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = dir.join(format!(
        ".patch-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let out = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        serde_json::to_writer_pretty(&out, patch)?;
        out.sync_all()?;
        if replace {
            fs::rename(&temp, &path)?;
        } else {
            fs::hard_link(&temp, &path)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyacinth_dsp::graph::{factory_graphs, GraphPatch};
    #[test]
    fn named_patches_round_trip_and_require_explicit_replacement() {
        let dir = std::env::temp_dir().join(format!(
            "hyacinth-patches-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut graphs = factory_graphs();
        let a = graphs.remove(0);
        let b = graphs.remove(0);
        save_at(&dir, "My patch", &a, false).unwrap();
        assert_eq!(
            save_at(&dir, "My patch", &b, false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        let path = file(&dir, "My patch").unwrap();
        assert_eq!(
            GraphPatch::from_json(&fs::read_to_string(&path).unwrap()).unwrap(),
            a
        );
        save_at(&dir, "My patch", &b, true).unwrap();
        assert_eq!(
            GraphPatch::from_json(&fs::read_to_string(&path).unwrap()).unwrap(),
            b
        );
        assert!(file(&dir, "../other").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
