//! Integration tests for MuMu multi-instance disambiguation.

use uma_core::DeviceError;
use uma_device::{
    MuMuTargetSelector, parse_manager_info_json, parse_manager_setting_json, select_mumu_instance,
};

#[test]
fn mumu_setting_string_root_bool_and_three_tier_disambiguation() {
    let info_json = r#"{
      "0": {
        "android_version": "12.0",
        "index": "0",
        "is_android_started": true,
        "is_main": true,
        "is_process_started": true,
        "name": "MuMu安卓设备",
        "adb_host_ip": "127.0.0.1",
        "adb_port": 16384
      },
      "2": {
        "android_version": "12.0",
        "index": "2",
        "is_android_started": true,
        "is_main": false,
        "is_process_started": true,
        "name": "MuMu安卓设备",
        "adb_host_ip": "127.0.0.1",
        "adb_port": 16448
      }
    }"#;
    let mut instances = parse_manager_info_json(info_json).unwrap();
    let s0 = parse_manager_setting_json(r#"{"player_name":"Instance-A","root_permission":"true"}"#).unwrap();
    let s2 = parse_manager_setting_json(r#"{"player_name":"Instance-B","root_permission":"false"}"#).unwrap();
    assert_eq!(s0.root_permission, Some(true));
    assert_eq!(s2.root_permission, Some(false));
    instances[0].player_name = s0.player_name;
    instances[0].root_permission = s0.root_permission;
    instances[1].player_name = s2.player_name;
    instances[1].root_permission = s2.root_permission;

    let ambig = select_mumu_instance(&instances, &MuMuTargetSelector::default()).unwrap_err();
    assert!(matches!(ambig, DeviceError::InvalidInput(msg) if msg.contains("ambiguous") && msg.contains("#0") && msg.contains("#2")));

    let by_name = select_mumu_instance(
        &instances,
        &MuMuTargetSelector {
            index: None,
            player_name: Some("Instance-B".into()),
        },
    )
    .unwrap();
    assert_eq!(by_name.index, 2);
    assert_eq!(by_name.adb_serial().as_deref(), Some("127.0.0.1:16448"));

    let mismatch = select_mumu_instance(
        &instances,
        &MuMuTargetSelector {
            index: Some(0),
            player_name: Some("Instance-B".into()),
        },
    )
    .unwrap_err();
    assert!(matches!(mismatch, DeviceError::InvalidInput(_)));

    instances[1].is_android_started = false;
    let single = select_mumu_instance(&instances, &MuMuTargetSelector::default()).unwrap();
    assert_eq!(single.index, 0);
}
