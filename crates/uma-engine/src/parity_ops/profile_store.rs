use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::{save_config_file, ControlError};
use uma_core::AppConfig;

pub struct ProfileStore {
    directory: PathBuf,
}

pub fn valid_profile_slug(name: &str) -> bool {
    if name.is_empty() || name != name.trim() || name.ends_with('.') || name == "." || name.contains("..") {
        return false;
    }
    if !(1..=40).contains(&name.chars().count()) {
        return false;
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')) {
        return false;
    }
    let upper = name.to_ascii_uppercase();
    !matches!(
        upper.as_str(),
        "AUX" | "CON" | "PRN" | "NUL" | "IMPORT" | "EXPORT"
    )
        && !["COM", "LPT"].iter().any(|prefix| {
            upper
                .strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
}

// A linked profiles directory or linked JSON file could resolve outside the store.
pub(super) fn check_profile_entry(path: &Path, directory: bool) -> Result<(), ControlError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(ControlError::Storage("Linked profile path".into()));
                }
            }
            if (directory && meta.is_dir()) || (!directory && meta.is_file()) {
                Ok(())
            } else {
                Err(ControlError::Storage(format!("Unexpected profile path type: {}", path.display())))
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ControlError::Storage(e.to_string())),
    }
}

fn profile_io_error(error: std::io::Error) -> ControlError {
    if error.kind() == ErrorKind::NotFound {
        ControlError::ProfileNotFound
    } else {
        ControlError::Storage(error.to_string())
    }
}

impl ProfileStore {
    pub fn new(base: impl AsRef<Path>) -> Self {
        Self {
            directory: base.as_ref().join("profiles"),
        }
    }

    fn path(&self, name: &str) -> Result<PathBuf, ControlError> {
        if !valid_profile_slug(name) {
            return Err(ControlError::InvalidProfile("Invalid profile name".into()));
        }
        check_profile_entry(&self.directory, true)?;
        let path = self.directory.join(format!("{name}.json"));
        check_profile_entry(&path, false)?;
        Ok(path)
    }

    pub fn list(&self) -> Result<Vec<String>, ControlError> {
        check_profile_entry(&self.directory, true)?;
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(ControlError::Storage(e.to_string())),
        };
        let mut profiles = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| ControlError::Storage(e.to_string()))?.path();
            if path.extension().is_some_and(|ext| ext == "json")
                && let Some(name) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| valid_profile_slug(s))
            {
                check_profile_entry(&path, false)?;
                profiles.push(name.to_owned());
            }
        }
        profiles.sort();
        Ok(profiles)
    }

    pub fn load(&self, name: &str) -> Result<AppConfig, ControlError> {
        let raw = fs::read_to_string(self.path(name)?).map_err(profile_io_error)?;
        let mut cfg = crate::runtime_observer::parse_config(&raw).map_err(ControlError::InvalidConfig)?;
        // No page shows this stop any more, so a profile must not bring it back.
        cfg.prep.stop_before_start = false;
        Ok(cfg)
    }
    /// The tray is a matter of the program. Left out, so that older versions can read the file.
    pub fn save(&self, name: &str, config: &AppConfig) -> Result<(), ControlError> {
        let mut config = config.clone();
        config.ops.close_to_tray = false;
        save_config_file(&self.path(name)?, &config)
    }
    pub fn delete(&self, name: &str) -> Result<(), ControlError> {
        fs::remove_file(self.path(name)?).map_err(profile_io_error)
    }

    pub fn export_bundle(&self) -> Result<String, ControlError> {
        let mut profiles = BTreeMap::new();
        for name in self.list()? {
            let config = self.load(&name)?;
            profiles.insert(name, config);
        }
        serde_json::to_string_pretty(&profiles).map_err(|e| ControlError::Internal(e.to_string()))
    }

    /// Merge by name. Preflight every destination before the first atomic replacement.
    pub fn import_bundle(&self, json: &str) -> Result<(), ControlError> {
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(json).map_err(|e| ControlError::InvalidProfile(e.to_string()))?;
        let profiles = raw.into_iter().map(|(name, cfg)| Ok((name, AppConfig::from_value(cfg)?)))
            .collect::<Result<BTreeMap<_, _>, String>>().map_err(ControlError::InvalidProfile)?;
        self.write_profiles(&profiles)
    }

    pub(crate) fn write_profiles(&self, profiles: &BTreeMap<String, AppConfig>) -> Result<(), ControlError> {
        let mut names = BTreeSet::new();
        for name in profiles.keys() {
            self.path(name)?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(ControlError::InvalidProfile("Duplicate profile name".into()));
            }
        }
        for (name, config) in profiles {
            self.save(name, config)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_chinese_names_and_rejects_reserved_or_unsafe_names() {
        for ok in ["r9_trial", "种马长距离", "中长 32 场", "URA+G1（草）"] {
            assert!(valid_profile_slug(ok), "expected valid: {ok}");
        }
        for bad in [
            "", " ", " leading", "trailing ", "dot.", ".", "..", "../x", "a/b", "a\\b",
            "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "CON", "aux", "COM1", "IMPORT", "export",
            "零一二三四五六七八九零一二三四五六七八九零一二三四五六七八九零一二三四五六七八九一",
        ] {
            assert!(!valid_profile_slug(bad), "expected rejected: {bad}");
        }
    }
}
