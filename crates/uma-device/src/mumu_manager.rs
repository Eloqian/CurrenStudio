//! MuMuPlayer 12 instance discovery & multi-instance disambiguation via MuMuManager.exe.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::background_command::background_command;
use uma_core::DeviceError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuMuInstanceInfo {
    pub index: i32,
    pub name: String,
    #[serde(default)]
    pub player_name: Option<String>,
    #[serde(default)]
    pub root_permission: Option<bool>,
    pub android_version: String,
    pub is_main: bool,
    pub is_process_started: bool,
    pub is_android_started: bool,
    pub pid: Option<u32>,
    pub main_wnd: Option<String>,
    pub render_wnd: Option<String>,
    pub adb_host_ip: Option<String>,
    pub adb_port: Option<u16>,
}

impl MuMuInstanceInfo {
    /// Prefers persistent `setting.player_name` over cached `info.name` (often `"MuMu安卓设备"`).
    pub fn effective_name(&self) -> &str {
        self.player_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.name.trim())
    }

    pub fn adb_serial(&self) -> Option<String> {
        let host = self.adb_host_ip.as_deref()?.trim();
        let port = self.adb_port.filter(|&p| p > 0)?;
        if host.is_empty() {
            None
        } else {
            Some(format!("{host}:{port}"))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuMuInstanceSetting {
    pub player_name: Option<String>,
    pub root_permission: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MuMuTargetSelector {
    pub index: Option<i32>,
    pub player_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawMuMuVm {
    #[serde(default)]
    index: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    android_version: String,
    #[serde(default)]
    is_main: bool,
    #[serde(default)]
    is_process_started: bool,
    #[serde(default)]
    is_android_started: bool,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    main_wnd: Option<String>,
    #[serde(default)]
    render_wnd: Option<String>,
    #[serde(default)]
    adb_host_ip: Option<String>,
    #[serde(default)]
    adb_port: Option<u16>,
}

/// Parses optional hex HWND strings (`"008814F0"` or `"0x008814F0"`) reported by MuMuManager.
pub fn parse_hwnd_hex(raw: Option<&str>) -> Option<isize> {
    let trimmed = raw?.trim();
    let hex_part = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex_part.is_empty() {
        return None;
    }
    let val = usize::from_str_radix(hex_part, 16).ok()?;
    if val == 0 {
        None
    } else {
        Some(val as isize)
    }
}

pub fn find_mumu_manager(mumu_root: &Path) -> Option<PathBuf> {
    for rel in [r"nx_main\MuMuManager.exe", r"shell\MuMuManager.exe"] {
        let p = mumu_root.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_mumu_adb(mumu_root: &Path) -> Option<PathBuf> {
    for rel in [
        r"nx_main\adb.exe",
        r"shell\adb.exe",
        r"nx_device\12.0\shell\adb.exe",
    ] {
        let p = mumu_root.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn candidate_ipc_dlls(mumu_root: &Path) -> Vec<PathBuf> {
    let candidates = [
        r"nx_main\sdk\external_renderer_ipc.dll",
        r"nx_device\12.0\shell\sdk\external_renderer_ipc.dll",
        r"shell\sdk\external_renderer_ipc.dll",
    ];
    candidates
        .into_iter()
        .map(|rel| mumu_root.join(rel))
        .filter(|p| p.is_file())
        .collect()
}

fn parse_flexible_bool(val: &Value) -> Option<bool> {
    match val {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        Value::Number(n) => match n.as_i64() {
            Some(1) => Some(true),
            Some(0) => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Parses `MuMuManager.exe setting -v <index> -a` output (`root_permission` may be string `"true"`).
pub fn parse_manager_setting_json(raw: &str) -> Result<MuMuInstanceSetting, DeviceError> {
    let doc: Value = serde_json::from_str(raw)
        .map_err(|e| DeviceError::Io(format!("failed to parse MuMuManager setting JSON: {e}")))?;
    let player_name = doc
        .get("player_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let root_permission = doc.get("root_permission").and_then(parse_flexible_bool);
    Ok(MuMuInstanceSetting {
        player_name,
        root_permission,
    })
}

pub fn query_mumu_instance_setting(
    mgr: &Path,
    index: i32,
) -> Result<MuMuInstanceSetting, DeviceError> {
    let idx_str = index.to_string();
    let output = background_command(mgr)
        .args(["setting", "-v", &idx_str, "-a"])
        .output()
        .map_err(|e| DeviceError::Io(format!("failed to run {}: {e}", mgr.display())))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DeviceError::Io(format!(
            "MuMuManager setting exited with {}: {stderr}",
            output.status
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_manager_setting_json(&stdout)
}

pub fn parse_manager_info_json(raw: &str) -> Result<Vec<MuMuInstanceInfo>, DeviceError> {
    let map: BTreeMap<String, RawMuMuVm> = serde_json::from_str(raw)
        .map_err(|e| DeviceError::Io(format!("failed to parse MuMuManager JSON: {e}")))?;

    let mut out = Vec::with_capacity(map.len());
    for (key, vm) in map {
        let idx_str = if vm.index.is_empty() {
            key.as_str()
        } else {
            vm.index.as_str()
        };
        let index: i32 = idx_str.parse().map_err(|e| {
            DeviceError::InvalidInput(format!("invalid VM index '{idx_str}': {e}"))
        })?;
        out.push(MuMuInstanceInfo {
            index,
            name: vm.name,
            player_name: None,
            root_permission: None,
            android_version: vm.android_version,
            is_main: vm.is_main,
            is_process_started: vm.is_process_started,
            is_android_started: vm.is_android_started,
            pid: vm.pid,
            main_wnd: vm.main_wnd,
            render_wnd: vm.render_wnd,
            adb_host_ip: vm.adb_host_ip,
            adb_port: vm.adb_port,
        });
    }
    out.sort_by_key(|v| v.index);
    Ok(out)
}

pub fn list_mumu_instances(mumu_root: &Path) -> Result<Vec<MuMuInstanceInfo>, DeviceError> {
    let mgr = find_mumu_manager(mumu_root).ok_or_else(|| {
        DeviceError::Io(format!(
            "MuMuManager.exe not found under {}",
            mumu_root.display()
        ))
    })?;
    let output = background_command(&mgr)
        .args(["info", "-v", "all"])
        .output()
        .map_err(|e| DeviceError::Io(format!("failed to run {}: {e}", mgr.display())))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DeviceError::Io(format!(
            "MuMuManager exited with {}: {stderr}",
            output.status
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut instances = parse_manager_info_json(&stdout)?;
    for vm in &mut instances {
        if let Ok(setting) = query_mumu_instance_setting(&mgr, vm.index) {
            vm.player_name = setting.player_name;
            vm.root_permission = setting.root_permission;
        }
    }
    Ok(instances)
}

/// Resolves a single MuMu instance by `(index -> player_name -> single running VM)`, never defaulting to VM 0.
pub fn select_mumu_instance<'a>(
    instances: &'a [MuMuInstanceInfo],
    selector: &MuMuTargetSelector,
) -> Result<&'a MuMuInstanceInfo, DeviceError> {
    let wanted_name = selector
        .player_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(target_idx) = selector.index.filter(|&i| i >= 0) {
        let vm = instances
            .iter()
            .find(|vm| vm.index == target_idx)
            .ok_or_else(|| {
                DeviceError::InvalidInput(format!("configured MuMu instance #{target_idx} not found"))
            })?;
        if let Some(name) = wanted_name
            && vm.effective_name() != name
            && vm.name.trim() != name
        {
            return Err(DeviceError::InvalidInput(format!(
                "MuMu instance #{target_idx} name '{}' does not match configured player_name '{name}'",
                vm.effective_name()
            )));
        }
        return Ok(vm);
    }

    if let Some(name) = wanted_name {
        let matches: Vec<&MuMuInstanceInfo> = instances
            .iter()
            .filter(|vm| {
                vm.player_name.as_deref().map(str::trim) == Some(name)
                    || (vm.player_name.is_none() && vm.name.trim() == name)
            })
            .collect();
        return match matches.as_slice() {
            [only] => Ok(*only),
            [] => Err(DeviceError::InvalidInput(format!(
                "no MuMu instance matching player_name '{name}'"
            ))),
            many => {
                let ids: Vec<String> = many.iter().map(|v| format!("#{}", v.index)).collect();
                Err(DeviceError::InvalidInput(format!(
                    "multiple MuMu instances match player_name '{name}': {}; configure explicit instance_index",
                    ids.join(", ")
                )))
            }
        };
    }

    let running: Vec<&MuMuInstanceInfo> = instances
        .iter()
        .filter(|vm| vm.is_android_started)
        .collect();
    match running.as_slice() {
        [only] => Ok(*only),
        [] => Err(DeviceError::InvalidInput(
            "no running MuMu instance found; start a VM or configure instance_index/instance_player_name".into(),
        )),
        many => {
            let desc: Vec<String> = many
                .iter()
                .map(|vm| {
                    let adb = vm.adb_serial().unwrap_or_else(|| "unknown".into());
                    format!("#{} '{}' (adb={adb})", vm.index, vm.effective_name())
                })
                .collect();
            Err(DeviceError::InvalidInput(format!(
                "ambiguous MuMu instances running: [{}]; specify instance_index or instance_player_name",
                desc.join(", ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_instance_manager_json() {
        let sample = r#"{
          "1": {
            "android_version": "15.0",
            "index": "1",
            "is_android_started": false,
            "is_main": false,
            "is_process_started": false,
            "name": "VM-One"
          },
          "2": {
            "android_version": "12.0",
            "index": "2",
            "is_android_started": true,
            "is_main": false,
            "is_process_started": true,
            "name": "VM-Two",
            "pid": 11096,
            "main_wnd": "008814F0",
            "render_wnd": "010B1474",
            "adb_host_ip": "127.0.0.1",
            "adb_port": 16416
          }
        }"#;
        let parsed = parse_manager_info_json(sample).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].index, 1);
        assert!(!parsed[0].is_android_started);
        assert_eq!(parsed[0].pid, None);
        assert_eq!(parsed[1].index, 2);
        assert!(parsed[1].is_android_started);
        assert_eq!(parsed[1].pid, Some(11096));
        assert_eq!(parse_hwnd_hex(parsed[1].main_wnd.as_deref()), Some(0x008814F0));
        assert_eq!(parse_hwnd_hex(parsed[1].render_wnd.as_deref()), Some(0x010B1474));
        assert_eq!(parse_hwnd_hex(Some("0")), None);
        assert_eq!(parsed[1].adb_port, Some(16416));
        assert_eq!(parsed[1].adb_serial().as_deref(), Some("127.0.0.1:16416"));
    }
}
