//! MuMu multi-instance disambiguation helpers on `EngineService`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use uma_device::{MuMuInstanceInfo, MuMuTargetSelector, find_mumu_manager, select_mumu_instance};

use crate::EngineService;

impl EngineService {
    /// MuMu may be installed anywhere. Without a manager under the configured folder, take the
    /// folder of the MuMu that runs and save it like any other setting.
    pub(crate) fn locate_mumu(&self, running: impl FnOnce() -> Option<PathBuf>) -> Result<(), String> {
        if find_mumu_manager(Path::new(&self.config_snapshot().device.mumu_root)).is_some() {
            return Ok(());
        }
        let Some(root) = running() else { return Ok(()) };
        let _save = self.config_write_lock.lock().expect("config write lock poisoned");
        let mut next = self.config_snapshot();
        next.device.mumu_root = root.to_string_lossy().into_owned();
        self.apply_config_locked(next).map(drop).map_err(|e| e.to_string())
    }

    pub fn list_instances(&self) -> Result<Vec<MuMuInstanceInfo>, String> {
        self.locate_mumu(uma_device::running_mumu_root)?;
        self.known_instances()
    }

    fn known_instances(&self) -> Result<Vec<MuMuInstanceInfo>, String> {
        let root = self
            .config
            .read()
            .expect("config rwlock poisoned")
            .device
            .mumu_root
            .clone();
        uma_device::list_mumu_instances(Path::new(&root)).map_err(|e| e.to_string())
    }

    pub fn resolve_target_instance(
        &self,
        override_index: Option<i32>,
    ) -> Result<MuMuInstanceInfo, String> {
        self.target_among(&self.list_instances()?, override_index)
    }

    fn target_among(
        &self,
        instances: &[MuMuInstanceInfo],
        override_index: Option<i32>,
    ) -> Result<MuMuInstanceInfo, String> {
        let dev_cfg = self
            .config
            .read()
            .expect("config rwlock poisoned")
            .device
            .clone();
        select_target(instances, &dev_cfg, override_index)
    }

    pub(crate) fn vm_for_serial(
        &self,
        root: &Path,
        serial: &str,
    ) -> Result<Option<VmTarget>, String> {
        let listed = match find_mumu_manager(root) {
            Some(_) => self.known_instances(),
            None => Err("MuMuManager.exe not found".into()),
        };
        match_serial(serial, listed)
    }

    /// Relocation leaves the old temp copy intact. Resolve each filename once
    /// through the same migration path used by direct ADB connections.
    /// When the VM endpoint is unknown (missing manager or ADB port), scan all
    /// local emulator journals so IPC cannot bypass an unresolved historical spend.
    pub(crate) fn legacy_journals(
        &self,
        vm_journal: &Path,
        endpoint: Option<&str>,
    ) -> std::io::Result<BTreeSet<PathBuf>> {
        let temp = std::env::temp_dir();
        let current = vm_journal.parent().unwrap_or(&temp);
        let mut paths = BTreeSet::new();
        for dir in BTreeSet::from([current, temp.as_path()]) {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if let Some(serial) = name.to_str().and_then(journal_serial)
                    && endpoint.map_or_else(
                        || is_local_serial(&serial),
                        |ep| same_endpoint(&serial, ep),
                    )
                    && entry.file_type()?.is_file()
                {
                    paths.insert(self.device_ledger_path(&entry.path())?);
                }
            }
        }
        Ok(paths)
    }

    pub(crate) fn resolve_vm_target(&self, index: Option<i32>) -> Result<VmTarget, String> {
        let cfg = self.config_snapshot().device;
        if find_mumu_manager(Path::new(&cfg.mumu_root)).is_some() {
            VmTarget::from_instance(&self.target_among(&self.known_instances()?, index)?)
        } else {
            let index = index.filter(|&i| i >= 0).unwrap_or(cfg.instance_index);
            if index < 0 {
                return Err("未指定 MuMu 实例索引且未找到 MuMuManager.exe".into());
            }
            Ok(VmTarget {
                index,
                serial: None,
            })
        }
    }
}

/// A VM owns one durable spend journal. Its ADB endpoint is a transport address only.
pub(crate) struct VmTarget {
    pub index: i32,
    pub serial: Option<String>,
}

impl VmTarget {
    pub(crate) fn from_instance(vm: &MuMuInstanceInfo) -> Result<Self, String> {
        if !vm.is_android_started {
            return Err(format!(
                "MuMu 实例 #{} ({}) 未启动，拒绝回退连接其他实例",
                vm.index,
                vm.effective_name()
            ));
        }
        Ok(Self {
            index: vm.index,
            serial: vm.adb_serial(),
        })
    }

    pub(crate) fn adb_endpoint(&self) -> Result<&str, String> {
        self.serial
            .as_deref()
            .ok_or_else(|| format!("No verified ADB endpoint for VM #{}", self.index))
    }

    pub(crate) fn identity(&self) -> (String, PathBuf) {
        let index = self.index;
        (
            format!("mumu-{index}"),
            format!("curren_studio_ledger_mumu_{index}.jsonl").into(),
        )
    }
}

const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

fn local_port(serial: &str) -> Option<&str> {
    let (host, port) = serial.trim().rsplit_once(':')?;
    LOOPBACK
        .iter()
        .any(|h| host.eq_ignore_ascii_case(h))
        .then_some(port)
}

fn is_local_serial(serial: &str) -> bool {
    local_port(serial).is_some() || serial.trim().starts_with("emulator-")
}

pub(crate) fn same_endpoint(a: &str, b: &str) -> bool {
    a == b || local_port(a).is_some_and(|p| Some(p) == local_port(b))
}

fn match_serial(
    serial: &str,
    listed: Result<Vec<MuMuInstanceInfo>, String>,
) -> Result<Option<VmTarget>, String> {
    let local = is_local_serial(serial);
    let instances = match listed {
        Ok(instances) => instances,
        Err(e) if local => return Err(format!("Cannot verify local ADB endpoint: {e}")),
        Err(_) => return Ok(None),
    };
    let mut matches = instances
        .iter()
        .filter(|vm| vm.adb_serial().is_some_and(|s| same_endpoint(serial, &s)));
    match (matches.next(), matches.next()) {
        (_, Some(_)) => Err("Multiple MuMu instances share this ADB endpoint".into()),
        (Some(vm), None) => VmTarget::from_instance(vm).map(Some),
        (None, None) if local => Err("No verified MuMu owner for local ADB alias".into()),
        _ => Ok(None),
    }
}

fn journal_serial(name: &str) -> Option<String> {
    let key = name
        .strip_prefix("uma_studio_ledger_adb_")?
        .strip_suffix(".jsonl")?;
    let (pairs, rest) = key.as_bytes().as_chunks::<2>();
    if !rest.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

/// Non-VM devices and pre-unification ADB sessions used a serial-scoped file.
pub(crate) fn adb_journal(serial: &str) -> PathBuf {
    let key: String = serial.bytes().map(|b| format!("{b:02x}")).collect();
    std::env::temp_dir().join(format!("uma_studio_ledger_adb_{key}.jsonl"))
}

fn select_target(
    instances: &[MuMuInstanceInfo],
    dev_cfg: &uma_core::DeviceSettings,
    override_index: Option<i32>,
) -> Result<MuMuInstanceInfo, String> {
    let explicit_override = override_index.filter(|&i| i >= 0);
    let selector = MuMuTargetSelector {
        index: explicit_override
            .or_else(|| (dev_cfg.instance_index >= 0).then_some(dev_cfg.instance_index)),
        player_name: if explicit_override.is_some() {
            None
        } else {
            dev_cfg.instance_player_name.clone()
        },
    };
    select_mumu_instance(instances, &selector)
        .cloned()
        .map_err(|e| e.to_string())
}

#[test]
fn explicit_vm_selects_its_own_endpoint_and_preserves_ipc_identity() {
    let instances = uma_device::parse_manager_info_json(
        r#"{
        "1":{"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16416},
        "3":{"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16480},
        "4":{"is_android_started":true}
    }"#,
    )
    .unwrap();
    let settings = uma_core::DeviceSettings {
        instance_index: 1,
        ..Default::default()
    };
    let select = |i| {
        VmTarget::from_instance(&select_target(&instances, &settings, Some(i)).unwrap()).unwrap()
    };
    let target = select(3);
    assert_eq!(target.adb_endpoint().unwrap(), "127.0.0.1:16480");
    assert_eq!(
        target.identity(),
        ("mumu-3".into(), "curren_studio_ledger_mumu_3.jsonl".into())
    );
    assert_ne!(target.identity(), select(1).identity());
    assert!(select(4).adb_endpoint().is_err());
}

#[test]
fn serial_aliases_share_the_ipc_journal() {
    let vms = uma_device::parse_manager_info_json(
        r#"{"1":{"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16416}}"#,
    )
    .unwrap();
    for serial in ["127.0.0.1:16416", " localhost:16416 ", "[::1]:16416"] {
        let vm = match_serial(serial, Ok(vms.clone())).unwrap().unwrap();
        assert_eq!(
            vm.identity(),
            ("mumu-1".into(), "curren_studio_ledger_mumu_1.jsonl".into())
        );
        let journal = adb_journal(serial.trim());
        let decoded = journal_serial(journal.file_name().unwrap().to_str().unwrap()).unwrap();
        assert!(same_endpoint(&decoded, vm.adb_endpoint().unwrap()));
    }
}

#[test]
fn ambiguous_or_unverified_local_serial_is_rejected() {
    let vms = uma_device::parse_manager_info_json(
        r#"{
            "1":{"is_android_started":true,"adb_host_ip":"127.0.0.1","adb_port":16416},
            "2":{"is_android_started":true,"adb_host_ip":"localhost","adb_port":16416}
        }"#,
    )
    .unwrap();
    assert!(match_serial("localhost:16416", Ok(vms)).is_err());
    for alias in [
        "emulator-5554",
        "127.0.0.1:16416",
        "localhost:16416",
        "[::1]:16416",
    ] {
        assert!(match_serial(alias, Ok(vec![])).is_err());
        assert!(match_serial(alias, Err("manager unavailable".into())).is_err());
    }
}

#[test]
fn missing_manager_rejects_local_endpoints_but_allows_usb() {
    let service = EngineService::new(Default::default());
    let root = std::env::temp_dir().join(crate::committer::boot_nonce());
    for serial in [
        "127.0.0.1:16480",
        "LOCALHOST:16480",
        "[::1]:16480",
        "emulator-5554",
    ] {
        assert!(matches!(service.vm_for_serial(&root, serial),
            Err(e) if e.contains("MuMuManager.exe not found")));
    }
    assert!(service.vm_for_serial(&root, "USB12345").unwrap().is_none());
}

#[test]
fn external_usb_serial_keeps_its_own_journal() {
    for listed in [Ok(vec![]), Err("manager unavailable".into())] {
        assert!(match_serial("USB12345", listed).unwrap().is_none());
    }
}

#[test]
fn legacy_discovery_matches_exact_usb_serial_and_deduplicates_temp_copy() {
    let svc = EngineService::new(Default::default());
    let serial = format!("USB-{}", crate::committer::boot_nonce());
    let root = std::env::temp_dir().join(&serial);
    let dir = root.join("ledger");
    std::fs::create_dir_all(&dir).unwrap();
    svc.set_config_path(root.join("config.json"));
    let source = adb_journal(&serial);
    let dest = dir.join(source.file_name().unwrap());
    std::fs::write(&source, "original").unwrap();
    let discover = |s: &str| svc.legacy_journals(&dir.join("vm.jsonl"), Some(s)).unwrap();
    assert!(discover(&serial.to_lowercase()).is_empty());
    assert_eq!(discover(&serial), BTreeSet::from([dest.clone()]));
    std::fs::write(&dest, "reviewed").unwrap();
    assert_eq!(discover(&serial), BTreeSet::from([dest.clone()]));
    assert_eq!(std::fs::read_to_string(dest).unwrap(), "reviewed");
    std::fs::remove_file(source).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_missing_install_folder_is_taken_from_the_running_mumu_and_saved() {
    let base = std::env::temp_dir().join(format!("curren-mumu-{}", crate::committer::boot_nonce()));
    let installed = base.join("MuMu 12");
    std::fs::create_dir_all(installed.join("nx_main")).unwrap();
    std::fs::write(installed.join("nx_main/MuMuManager.exe"), "").unwrap();
    let mut cfg = uma_core::AppConfig::default();
    cfg.device.mumu_root = base.join("elsewhere").to_string_lossy().into_owned();
    let svc = EngineService::new(cfg.clone());
    let path = base.join("config.json");
    svc.set_config_path(path.clone());
    svc.locate_mumu(|| None).unwrap();
    assert_eq!(svc.config_snapshot().device.mumu_root, cfg.device.mumu_root);
    assert!(!path.exists());
    svc.locate_mumu(|| Some(installed.clone())).unwrap();
    for saved in [svc.config_snapshot(), crate::load_config_file(&path).unwrap()] {
        assert_eq!(Path::new(&saved.device.mumu_root), installed);
    }
    // A folder that holds the manager is never replaced.
    svc.locate_mumu(|| panic!("the configured folder is valid")).unwrap();
    std::fs::remove_dir_all(base).unwrap();
}
