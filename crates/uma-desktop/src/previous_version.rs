//! Keeps the settings and saved schedules of the version used before.
//! An older program refuses unknown settings keys, so going back restores its own copy.
//! Spending records (ledger, daily) are intentionally excluded so an old copy never double-spends.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const RECORD: &str = "version.txt";
const SCHEDULES_FILE: &str = "race_schedules.json";

/// Returns the folder holding the backup when the version changed.
pub(crate) fn keep_settings(data: &Path, config: &Path, current: &str) -> io::Result<Option<PathBuf>> {
    let record = data.join(RECORD);
    let previous = match fs::read_to_string(&record) {
        Ok(text) => text.trim().to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    if previous == current {
        return Ok(None);
    }
    let named = !previous.is_empty()
        && previous.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && !previous.contains("..");
    let mut kept = None;
    if named && config.is_file() {
        let folder = data.join("backups").join(&previous);
        fs::create_dir_all(folder.join("profiles"))?;
        fs::copy(config, folder.join(config.file_name().unwrap_or_default()))?;
        let profiles = config.with_file_name("profiles");
        if profiles.is_dir() {
            for entry in fs::read_dir(profiles)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    fs::copy(entry.path(), folder.join("profiles").join(entry.file_name()))?;
                }
            }
        }
        let schedules = config.with_file_name(SCHEDULES_FILE);
        if schedules.is_file() {
            fs::copy(&schedules, folder.join(SCHEDULES_FILE))?;
        }
        kept = Some(folder);
    }
    fs::create_dir_all(data)?;
    fs::write(record, current)?;
    Ok(kept)
}

/// Restores the backup previously saved for `current` when a newer version's settings cannot be read.
pub(crate) fn restore_settings(data: &Path, config: &Path, current: &str) -> io::Result<bool> {
    let folder = data.join("backups").join(current);
    let kept = folder.join(config.file_name().unwrap_or_default());
    if !kept.is_file() {
        return Ok(false);
    }
    let profiles = config.with_file_name("profiles");
    let backup_profiles = folder.join("profiles");
    if backup_profiles.is_dir() {
        fs::create_dir_all(&profiles)?;
        for entry in fs::read_dir(backup_profiles)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), profiles.join(entry.file_name()))?;
            }
        }
    }
    let backup_schedules = folder.join(SCHEDULES_FILE);
    if backup_schedules.is_file() {
        fs::copy(backup_schedules, config.with_file_name(SCHEDULES_FILE))?;
    }
    fs::copy(kept, config)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backs_up_and_restores_settings_profiles_and_schedules() {
        let data = std::env::temp_dir().join(format!("curren-prev-v011-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let config = data.join("curren-studio.config.json");
        fs::create_dir_all(data.join("profiles")).unwrap();
        fs::write(&config, "old").unwrap();
        fs::write(data.join("profiles/方案.json"), "old plan").unwrap();
        fs::write(data.join(SCHEDULES_FILE), "{\"a\":{\"22\":1}}").unwrap();

        assert_eq!(keep_settings(&data, &config, "0.1.1").unwrap(), None);
        assert_eq!(keep_settings(&data, &config, "0.1.1").unwrap(), None);
        let kept = keep_settings(&data, &config, "0.2.0").unwrap().unwrap();
        assert_eq!(kept, data.join("backups/0.1.1"));

        fs::write(&config, "new").unwrap();
        fs::write(data.join("profiles/方案.json"), "new plan").unwrap();
        fs::write(data.join(SCHEDULES_FILE), "{\"b\":{\"45\":2}}").unwrap();

        assert!(keep_settings(&data, &config, "0.1.1").unwrap().is_some());
        assert!(restore_settings(&data, &config, "0.1.1").unwrap());
        assert_eq!(fs::read_to_string(&config).unwrap(), "old");
        assert_eq!(fs::read_to_string(data.join("profiles/方案.json")).unwrap(), "old plan");
        assert_eq!(fs::read_to_string(data.join(SCHEDULES_FILE)).unwrap(), "{\"a\":{\"22\":1}}");
        assert_eq!(fs::read_to_string(data.join("backups/0.2.0/curren-studio.config.json")).unwrap(), "new");

        fs::write(data.join(RECORD), "..\\..\\evil").unwrap();
        assert_eq!(keep_settings(&data, &config, "0.2.0").unwrap(), None);
        assert!(!restore_settings(&data, &config, "0.0.1").unwrap());
        fs::remove_dir_all(&data).unwrap();
    }
}
