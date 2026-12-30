use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::ControlError;
use uma_core::AppConfig;
use uma_device::write_file_atomic;

pub struct ProfileStore {
    directory: PathBuf,
}

// Up to 0.1.7 the two placeholders in a shared profile were resolved at read
// time. A local profile saved with the same values was indistinguishable.
fn resolve_legacy(cfg: &mut AppConfig, current: &AppConfig) -> bool {
    let device_changed = cfg.device != current.device || cfg.ops.device_backend != current.ops.device_backend;
    if !cfg.fill_default_device(current) {
        return false;
    }
    if cfg.ops.notifications == Default::default() && cfg.ops.notifications != current.ops.notifications {
        cfg.ops.notifications.clone_from(&current.ops.notifications);
        return true;
    }
    device_changed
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
    match error.kind() {
        ErrorKind::NotFound => ControlError::ProfileNotFound,
        ErrorKind::InvalidData => ControlError::InvalidConfig("profile is not UTF-8".into()),
        _ => ControlError::Storage(error.to_string()),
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
        Self::read(&self.path(name)?)
    }

    fn read(path: &Path) -> Result<AppConfig, ControlError> {
        let raw = fs::read_to_string(path).map_err(profile_io_error)?;
        let mut cfg = crate::runtime_observer::parse_config(&raw).map_err(ControlError::InvalidConfig)?;
        // No page shows this stop any more, so a profile must not bring it back.
        cfg.prep.stop_before_start = false;
        Ok(cfg)
    }

    /// Track explicit defaults per file. Other profiles, including new imports
    /// made by an older version, must keep their own interpretation.
    fn local_marker(path: &Path) -> Result<(PathBuf, bool), ControlError> {
        let marker = path.with_extension("curren-local-v1");
        check_profile_entry(&marker, false)?;
        match fs::read(&marker) {
            Ok(bytes) if bytes == b"1\n" => Ok((marker, true)),
            Ok(_) => Err(ControlError::Storage("Invalid local profile marker".into())),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok((marker, false)),
            Err(err) => Err(profile_io_error(err)),
        }
    }

    pub(crate) fn load_local(&self, name: &str, current: &AppConfig) -> Result<AppConfig, ControlError> {
        let path = self.path(name)?;
        let mut cfg = Self::read(&path)?;
        if cfg.device == Default::default() && !Self::local_marker(&path)?.1 {
            resolve_legacy(&mut cfg, current);
        }
        Ok(cfg)
    }

    /// An old reader rejects unknown fields. Keep the marker separate and write
    /// the old effective settings first, so interruption cannot turn a placeholder
    /// into an explicit clear. A non-default device already identifies a local file.
    pub(crate) fn save_local(&self, name: &str, config: &AppConfig, current: &AppConfig) -> Result<(), ControlError> {
        let path = self.path(name)?;
        let body = Self::body(config)?;
        if config.device != Default::default() {
            return write_file_atomic(&path, &body).map_err(ControlError::Storage);
        }
        let (marker, local) = Self::local_marker(&path)?;
        if !local {
            match Self::read(&path) {
                Ok(mut old) => {
                    if resolve_legacy(&mut old, current) {
                        write_file_atomic(&path, &Self::body(&old)?).map_err(ControlError::Storage)?;
                    }
                }
                Err(ControlError::ProfileNotFound | ControlError::InvalidConfig(_)) => {}
                Err(err) => return Err(err),
            }
            write_file_atomic(&marker, "1\n").map_err(ControlError::Storage)?;
        }
        let result = write_file_atomic(&path, &body).map_err(ControlError::Storage);
        if !local && result.is_err() {
            let _ = fs::remove_file(marker);
        }
        result
    }

    pub fn save(&self, name: &str, config: &AppConfig) -> Result<(), ControlError> {
        write_file_atomic(&self.path(name)?, &Self::body(config)?).map_err(ControlError::Storage)
    }

    /// The tray is a matter of the program. Left out, so that older versions can read the file.
    fn body(config: &AppConfig) -> Result<String, ControlError> {
        let mut config = config.clone();
        config.ops.close_to_tray = false;
        crate::runtime_observer::config_body(&config)
    }
    pub fn delete(&self, name: &str) -> Result<(), ControlError> {
        let path = self.path(name)?;
        let (marker, local) = Self::local_marker(&path)?;
        fs::remove_file(path).map_err(profile_io_error)?;
        if local {
            fs::remove_file(marker).map_err(profile_io_error)?;
        }
        Ok(())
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
        self.write_profiles(&profiles, None)
    }

    pub(crate) fn write_profiles(
        &self, profiles: &BTreeMap<String, AppConfig>, current: Option<&AppConfig>,
    ) -> Result<(), ControlError> {
        let mut names = BTreeSet::new();
        for name in profiles.keys() {
            self.path(name)?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(ControlError::InvalidProfile("Duplicate profile name".into()));
            }
        }
        for (name, config) in profiles {
            match current {
                Some(local) => self.save_local(name, config, local)?,
                None => self.save(name, config)?,
            }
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
