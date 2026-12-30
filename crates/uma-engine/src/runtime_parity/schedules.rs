//! Named reusable race schedules and redacted single-profile share export.

use std::collections::BTreeMap;

use uma_core::AppConfig;

use crate::ControlError;
use crate::EngineService;
use crate::parity_ops::{RaceScheduleStore, RaceSchedulesMap};

impl EngineService {
    fn race_schedule_store(&self) -> Result<RaceScheduleStore, ControlError> {
        Ok(RaceScheduleStore::new(self.data_base_dir()?))
    }

    /// Exports one profile with notification credentials and local device paths reset.
    pub fn export_profile_for_share(&self, name: &str) -> Result<AppConfig, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        let store = self.profile_store()?;
        let mut cfg = match store.load(name) {
            Ok(loaded) => loaded,
            Err(ControlError::ProfileNotFound)
                if self.config_snapshot().ops.active_profile == name =>
            {
                self.config_snapshot()
            }
            Err(err) => return Err(err),
        };
        cfg.ops.active_profile = name.to_owned();
        cfg.ops.notifications = Default::default();
        cfg.ops.keep_program_settings(&Default::default());
        cfg.device = Default::default();
        Ok(cfg)
    }

    pub fn import_profiles(&self, bundle: &str) -> Result<Vec<String>, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        let store = self.profile_store()?;
        let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(bundle).map_err(|e| ControlError::InvalidProfile(e.to_string()))?;
        // A bundle cannot choose where this computer sends notifications.
        // The active file may be newer than its named copy.
        let current = self.config_snapshot();
        let mut configs = BTreeMap::new();
        for (name, value) in raw {
            let mut cfg = crate::runtime_observer::parse_config(&value.to_string())
                .map_err(|e| ControlError::InvalidConfig(format!("{name}.{e}")))?;
            let saved = if name.eq_ignore_ascii_case(&current.ops.active_profile) {
                None
            } else {
                match store.load(&name) {
                    Ok(local) => Some(local),
                    Err(ControlError::ProfileNotFound | ControlError::InvalidConfig(_)) => None,
                    Err(error) => return Err(error),
                }
            };
            cfg.ops.active_profile = name.clone();
            cfg.fill_shared_profile(saved.as_ref().unwrap_or(&current));
            cfg.ops.keep_program_settings(&current.ops);
            configs.insert(name, cfg);
        }
        store.write_profiles(&configs)?;
        if let Some((name, _)) = configs.iter().find(|(n, _)| n.eq_ignore_ascii_case(&current.ops.active_profile)) {
            self.apply_config_locked(self.load_profile_locked(name)?)?;
        }
        store.list()
    }

    pub fn list_race_schedules(&self) -> Result<RaceSchedulesMap, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.race_schedule_store()?.list()
    }

    pub fn save_race_schedule(
        &self,
        name: &str,
        turns: BTreeMap<u16, u32>,
    ) -> Result<RaceSchedulesMap, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.race_schedule_store()?.save(name, turns)
    }

    pub fn delete_race_schedule(&self, name: &str) -> Result<RaceSchedulesMap, ControlError> {
        let _guard = self
            .config_write_lock
            .lock()
            .expect("config write lock poisoned");
        self.race_schedule_store()?.delete(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_export_strips_secrets_and_local_device_paths() {
        let dir = std::env::temp_dir().join(format!("curren-share-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(AppConfig::default());
        svc.set_config_path(dir.join("config.json"));
        let mut cfg = AppConfig::default();
        cfg.ops.notifications.notify_3star_factor = true;
        cfg.ops.notifications.pushplus_token = Some("secret-token".into());
        cfg.ops.notifications.webhook_url = Some("https://hooks.example.com/secret".into());
        cfg.device.mumu_root = r"C:\secret\MuMu".into();
        cfg.device.instance_player_name = Some("PlayerSecret".into());
        cfg.races.target_races_by_turn.insert(22, 1001);
        let mut tray = AppConfig::default();
        tray.ops.close_to_tray = true;
        svc.update_config(tray).unwrap();
        svc.save_profile("种马长距离", cfg).unwrap();
        assert!(svc.load_profile("种马长距离").unwrap().ops.close_to_tray);

        let shared = svc.export_profile_for_share("种马长距离").unwrap();
        let default_device = uma_core::DeviceSettings::default();
        assert!(!shared.ops.notifications.notify_3star_factor && !shared.ops.close_to_tray);
        assert!(serde_json::to_value(&shared).unwrap().pointer("/ops/close_to_tray").is_none(), "0.1.3 has to read it");
        assert!(shared.ops.notifications.pushplus_token.is_none());
        assert!(shared.ops.notifications.webhook_url.is_none());
        assert_eq!(shared.device.mumu_root, default_device.mumu_root);
        assert!(shared.device.instance_player_name.is_none());
        assert_eq!(shared.races.target_races_by_turn.get(&22), Some(&1001));
        assert_eq!(shared.ops.active_profile, "种马长距离");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn import_keeps_local_delivery_and_a_cleared_profile_stays_off() {
        let dir = std::env::temp_dir().join(format!("curren-local-notify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(AppConfig::default());
        svc.set_config_path(dir.join("config.json"));
        let named = |token: &str| {
            let mut cfg = AppConfig::default();
            cfg.ops.notifications.pushplus_token = Some(token.into());
            cfg.ops.notifications.notify_lifecycle = true;
            cfg
        };
        svc.save_profile("default", named("old")).unwrap();
        svc.save_profile("off", AppConfig::default()).unwrap();
        svc.save_profile("own", named("first")).unwrap();
        svc.update_config(named("active")).unwrap();
        assert_eq!(svc.load_profile("off").unwrap().ops.notifications, Default::default());
        let mut foreign = named("external");
        foreign.ops.notifications.webhook_url = Some("https://example.com/external".into());
        foreign.device.instance_index = 4;
        foreign.policy.max_runs = 3;
        svc.import_profiles(&serde_json::json!({
            "default":foreign, "off":foreign, "own":foreign, "new":foreign,
        }).to_string()).unwrap();
        assert_eq!(svc.config_snapshot().ops.notifications, named("active").ops.notifications);
        for (name, expected) in [("default", Some("active")), ("new", Some("active")), ("own", Some("first")), ("off", None)] {
            let local = svc.load_profile(name).unwrap();
            assert_eq!(local.policy.max_runs, 3);
            assert_eq!(local.ops.notifications.pushplus_token.as_deref(), expected);
            assert!(local.ops.notifications.webhook_url.is_none());
            assert_eq!(local.ops.notifications.notify_lifecycle, expected.is_some());
            assert_eq!(svc.export_profile_for_share(name).unwrap().ops.notifications, Default::default());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_shared_profile_takes_the_emulator_and_the_notifications_in_use() {
        let dir = std::env::temp_dir().join(format!("curren-share-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let svc = EngineService::new(AppConfig::default());
        svc.set_config_path(dir.join("config.json"));
        let player = |instance_index: i32, token: &str| {
            let mut cfg = AppConfig::default();
            (cfg.device.instance_index, cfg.device.instance_player_name) = (instance_index, Some(token.into()));
            cfg.ops.notifications.pushplus_token = Some(token.into());
            cfg.ops.notifications.notify_lifecycle = true;
            cfg
        };
        let seen = |cfg: AppConfig| (cfg.device.instance_index, cfg.ops.notifications.pushplus_token.unwrap_or_default(), cfg.policy.max_runs);
        svc.save_profile("自己的", player(5, "own")).unwrap();
        svc.update_config(player(2, "mine")).unwrap();
        // What the export of another player holds.
        let mut shared = AppConfig::default();
        shared.policy.max_runs = 9;
        let bundle = |name: &str| serde_json::json!({ name: shared }).to_string();
        svc.import_profiles(&bundle("别人的")).unwrap();
        assert_eq!(seen(svc.load_profile("别人的").unwrap()), (2, "mine".into(), 9));
        // Over the profile in use, which applies it at once.
        svc.import_profiles(&bundle("default")).unwrap();
        assert_eq!(seen(svc.config_snapshot()), (2, "mine".into(), 9));
        // A profile with an emulator of its own keeps it.
        assert_eq!(seen(svc.load_profile("自己的").unwrap()), (5, "own".into(), 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
