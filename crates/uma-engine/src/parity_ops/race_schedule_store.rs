//! Stores named reusable race schedules alongside profiles without changing `AppConfig`.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::profile_store::{check_profile_entry, valid_profile_slug};
use crate::ControlError;

const FILE_NAME: &str = "race_schedules.json";

pub type RaceSchedulesMap = BTreeMap<String, BTreeMap<u16, u32>>;

pub struct RaceScheduleStore {
    file: PathBuf,
}

impl RaceScheduleStore {
    pub fn new(base: impl AsRef<Path>) -> Self {
        Self {
            file: base.as_ref().join(FILE_NAME),
        }
    }

    pub fn list(&self) -> Result<RaceSchedulesMap, ControlError> {
        check_profile_entry(&self.file, false)?;
        let raw = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(RaceSchedulesMap::new()),
            Err(e) => return Err(ControlError::Storage(e.to_string())),
        };
        serde_json::from_str(&raw).map_err(|e| ControlError::Storage(e.to_string()))
    }

    fn write(&self, map: &RaceSchedulesMap) -> Result<(), ControlError> {
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent).map_err(|e| ControlError::Storage(e.to_string()))?;
        }
        check_profile_entry(&self.file, false)?;
        let bytes = serde_json::to_vec_pretty(map).map_err(|e| ControlError::Internal(e.to_string()))?;
        let tmp = self.file.with_file_name(format!("{FILE_NAME}.{}.tmp", std::process::id()));
        fs::write(&tmp, bytes).map_err(|e| ControlError::Storage(e.to_string()))?;
        if let Err(err) = fs::rename(&tmp, &self.file) {
            if self.file.exists() {
                let _ = fs::remove_file(&self.file);
                if let Err(retry_err) = fs::rename(&tmp, &self.file) {
                    let _ = fs::remove_file(&tmp);
                    return Err(ControlError::Storage(retry_err.to_string()));
                }
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(ControlError::Storage(err.to_string()));
            }
        }
        Ok(())
    }

    pub fn save(&self, name: &str, turns: BTreeMap<u16, u32>) -> Result<RaceSchedulesMap, ControlError> {
        if !valid_profile_slug(name) {
            return Err(ControlError::InvalidProfile("Invalid schedule name".into()));
        }
        if turns.is_empty() {
            return Err(ControlError::InvalidRequest("Race schedule is empty".into()));
        }
        let mut map = self.list()?;
        let existing_key = map
            .keys()
            .find(|k| k.eq_ignore_ascii_case(name))
            .cloned();
        if let Some(old) = existing_key && old != name {
            map.remove(&old);
        }
        map.insert(name.to_owned(), turns);
        self.write(&map)?;
        Ok(map)
    }

    pub fn delete(&self, name: &str) -> Result<RaceSchedulesMap, ControlError> {
        if !valid_profile_slug(name) {
            return Err(ControlError::InvalidProfile("Invalid schedule name".into()));
        }
        let mut map = self.list()?;
        if map.remove(name).is_none() {
            return Err(ControlError::ProfileNotFound);
        }
        self.write(&map)?;
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_overwrites_case_insensitively_and_deletes_chinese_schedules() {
        let dir = std::env::temp_dir().join(format!("curren-race-schedules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = RaceScheduleStore::new(&dir);
        assert!(store.list().unwrap().is_empty());

        let turns = BTreeMap::from([(22, 1001), (45, 1018)]);
        let after = store.save("中长 G1", turns.clone()).unwrap();
        assert_eq!(after["中长 G1"], turns);

        assert!(store.save("empty", BTreeMap::new()).is_err());
        assert!(store.save("../bad", turns.clone()).is_err());

        let turns2 = BTreeMap::from([(69, 1018)]);
        store.save("Mile", turns.clone()).unwrap();
        let renamed = store.save("mile", turns2.clone()).unwrap();
        assert!(!renamed.contains_key("Mile"));
        assert_eq!(renamed["mile"], turns2);

        let left = store.delete("中长 G1").unwrap();
        assert!(!left.contains_key("中长 G1"));
        assert!(matches!(store.delete("absent"), Err(ControlError::ProfileNotFound)));
        fs::remove_dir_all(&dir).unwrap();
    }
}
