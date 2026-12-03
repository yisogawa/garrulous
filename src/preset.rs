use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::project::{
    PRESET_DIR, refuse_links, remove_file, shown, usage, validate_file_name, walk_files, write_file,
};
use crate::skeleton::{self, FileSet};

pub const DEFAULT: &str = "default";

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Builtin,
    User,
}

pub struct Preset {
    pub name: String,
    pub origin: Origin,
    pub files: FileSet,
}

fn preset_files(dir: &Path) -> Vec<PathBuf> {
    walk_files(dir)
        .into_iter()
        .filter_map(|path| path.strip_prefix(dir).ok().map(Path::to_path_buf))
        .filter(|rel| {
            !rel.iter()
                .next()
                .is_some_and(|top| top.to_string_lossy().starts_with('.'))
        })
        .collect()
}

pub fn read(dir: &Path) -> Result<FileSet> {
    preset_files(dir)
        .into_iter()
        .map(|rel| {
            let path = dir.join(&rel);
            let contents =
                std::fs::read(&path).with_context(|| format!("cannot read: {}", shown(&path)))?;
            Ok((rel, contents))
        })
        .collect()
}

pub fn replace(dir: &Path, files: &FileSet) -> Result<()> {
    for rel in files.keys() {
        refuse_links(dir, rel)?;
    }
    for rel in preset_files(dir) {
        if !files.contains_key(&rel) {
            let path = dir.join(&rel);
            remove_file(&path)?;
            for parent in path.ancestors().skip(1).take_while(|p| *p != dir) {
                if std::fs::remove_dir(parent).is_err() {
                    break;
                }
            }
        }
    }
    for (rel, contents) in files {
        write_file(&dir.join(rel), contents)?;
    }
    Ok(())
}

pub fn home_dir() -> Option<PathBuf> {
    match std::env::var_os("GARRULOUS_HOME") {
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ => Some(std::env::home_dir()?.join(".garrulous")),
    }
}

pub fn user_dir(name: &str) -> Option<PathBuf> {
    Some(home_dir()?.join("presets").join(name))
}

fn user_names() -> Vec<String> {
    let Some(presets) = home_dir().map(|home| home.join("presets")) else {
        return vec![];
    };
    let mut names: Vec<String> = std::fs::read_dir(presets)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn builtin() -> Preset {
    Preset {
        name: DEFAULT.to_string(),
        origin: Origin::Builtin,
        files: skeleton::files()
            .into_iter()
            .filter_map(|(rel, contents)| {
                Some((rel.strip_prefix(PRESET_DIR).ok()?.to_path_buf(), contents))
            })
            .collect(),
    }
}

fn user_preset(name: &str) -> Result<Option<Preset>> {
    let Some(dir) = user_dir(name).filter(|dir| dir.is_dir()) else {
        return Ok(None);
    };
    Ok(Some(Preset {
        name: name.to_string(),
        origin: Origin::User,
        files: read(&dir)?,
    }))
}

pub fn load(name: &str) -> Result<Preset> {
    validate_file_name("preset name", name)?;
    if let Some(preset) = user_preset(name)? {
        return Ok(preset);
    }
    if name == DEFAULT {
        return Ok(builtin());
    }
    Err(usage(format!(
        "preset `{name}` not found (available: {})\n  -> list: garrulous preset list",
        available().join(", ")
    )))
}

fn available() -> Vec<String> {
    let mut names = user_names();
    names.push(DEFAULT.to_string());
    names.sort();
    names.dedup();
    names
}

pub fn listed() -> Vec<Preset> {
    available()
        .iter()
        .filter_map(|name| load(name).ok())
        .collect()
}

pub fn is_known(files: &FileSet) -> bool {
    builtin().files == *files
        || user_names()
            .iter()
            .filter_map(|name| user_preset(name).ok().flatten())
            .any(|preset| preset.files == *files)
}

pub fn shadows_builtin(name: &str) -> bool {
    name == DEFAULT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> FileSet {
        names
            .iter()
            .map(|name| (PathBuf::from(name), name.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn replace_drops_stale_files_and_keeps_hidden_ones() {
        let dir = std::env::temp_dir().join(format!("garrulous-preset-{}", std::process::id()));
        replace(&dir, &set(&["Logo.svg", "old/a.css", "b.css"])).unwrap();
        write_file(&dir.join(".git/config"), "x").unwrap();
        replace(&dir, &set(&["logo.svg", "b.css"])).unwrap();
        let found = read(&dir).unwrap();
        let git = dir.join(".git/config").exists();
        let old = dir.join("old").exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, set(&["logo.svg", "b.css"]));
        assert!(git);
        assert!(!old);
    }
}
