use super::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use std::fs;
use tower::ServiceExt;

#[test]
fn corrupt_config_stops_startup_and_can_be_replaced_after_renaming() {
    let dir = std::env::temp_dir().join(format!("curren-config-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("curren-studio.config.json");
    let corrupt = br#"{"server":"#;
    fs::write(&path, corrupt).unwrap();
    assert!(startup_config(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), corrupt);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let backup = dir.join("previous.json");
    fs::rename(&path, &backup).unwrap();
    let mut corrected = startup_config(&path).unwrap();
    corrected.server.control_api_port = 0;
    fs::write(&path, corrected.to_json_pretty().unwrap()).unwrap();
    assert_eq!(startup_config(&path).unwrap().server.control_api_port, 0);
    assert_eq!(fs::read(backup).unwrap(), corrupt);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_installed_program_never_keeps_settings_in_its_own_folder() {
    let root = std::env::temp_dir().join(format!("curren-installed-{}", std::process::id()));
    let [program, cwd, user] = ["program", "cwd", "user"].map(|name| root.join(name));
    for dir in [&program, &cwd, &user] {
        fs::create_dir_all(dir).unwrap();
    }
    let find = || find_config(Some(&program), Some(&cwd), Some(&user));
    assert_eq!(find(), user.join(CONFIG_NAME));
    fs::write(cwd.join(CONFIG_NAME), "{}").unwrap();
    assert_eq!(find(), cwd.join(CONFIG_NAME));
    fs::write(program.join(CONFIG_NAME), "{}").unwrap();
    assert_eq!(find(), program.join(CONFIG_NAME));
    fs::write(program.join(UNINSTALLER), "").unwrap();
    assert_eq!(find(), user.join(CONFIG_NAME));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn configured_port_conflict_returns_the_display_message() {
    let first = bind_loopback(0).await.unwrap();
    let port = first.local_addr().unwrap().port();
    assert_eq!(bind_loopback(port).await.unwrap_err(),
        format!("本机端口 {port} 已被占用。请关闭占用该端口的程序后再打开。"));
}

#[tokio::test]
async fn loopback_bootstrap_exchanges_the_session_control_token() {
    let cfg = AppConfig::default();
    let listener = bind_loopback(0).await.unwrap();
    let addr = listener.local_addr().unwrap();
    assert_eq!(addr.ip(), Ipv4Addr::LOCALHOST);
    let security = Arc::new(ServerSecurityConfig::local_random());
    let gate = local_bootstrap(addr, security.clone(), preflight::run_preflight(true));
    let code = gate.issue_launch_code();
    let api =
        uma_server::build_router_with_security(Arc::new(EngineService::new(cfg.clone())), security.clone());
    let bootstrap = gate.info();
    assert_eq!(bootstrap["api_base_url"], format!("http://{addr}"));
    assert_eq!(
        bootstrap["ws_control_url"],
        format!("ws://{addr}/ws/control")
    );
    assert_eq!(bootstrap["ws_frames_url"], format!("ws://{addr}/ws/frames"));
    assert!(bootstrap.get("read_only_token").is_none());
    let request = Request::post("/api/config")
        .header("x-uma-token", bootstrap["control_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&cfg).unwrap()))
        .unwrap();
    assert_eq!(api.oneshot(request).await.unwrap().status(), StatusCode::OK);
    assert_eq!(gate.exchange(&code).unwrap()["control_token"], bootstrap["control_token"]);
}
