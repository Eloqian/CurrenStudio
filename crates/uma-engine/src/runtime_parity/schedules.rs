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
