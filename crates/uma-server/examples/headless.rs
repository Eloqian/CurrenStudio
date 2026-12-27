//! Windowless assembly of the live engine and its control API, for recorded
//! device sessions. Every input still comes from the engine's own flows.
//! Usage: headless <config.json> <preflight.json>, with CURREN_CONTROL_TOKEN
//! set. The second file is the output of `uma-desktop --preflight-json`: a
//! recorded session loads what the desktop loads, or does not start.
use std::{env, net::Ipv4Addr, path::PathBuf, sync::Arc};
use uma_engine::{
    EngineService, RuntimeResourcePaths, UafOnnxProvider, load_config_file,
    load_uaf_solver, UAF_MODEL_FILENAME,
};
use uma_server::{ServerSecurityConfig, build_router_with_security};

fn main() {
    let level = if std::env::var_os("CURREN_FRAME_LOG").is_some() {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    tracing_subscriber::fmt().with_ansi(false).with_max_level(level).init();
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let (Some(config), Some(report)) = (args.next(), args.next()) else {
        panic!("usage: headless <config.json> <preflight.json>");
    };
    let report = std::fs::read(report).expect("read preflight report");
    let report: serde_json::Value = serde_json::from_slice(&report).expect("preflight report");
    let paths = &report["resolved_paths"];
    let path = |key: &str| paths[key].as_str().map(PathBuf::from);
    let token = env::var("CURREN_CONTROL_TOKEN").expect("set CURREN_CONTROL_TOKEN");
    let cfg = load_config_file(&config).expect("load config");
    let port = cfg.server.control_api_port;
    let choice = cfg.scenario_extras.uaf_search();
    let engine = Arc::new(EngineService::new(cfg));
    engine.set_vision_checkpoint_dir(config.parent().expect("config directory"));
    engine.set_config_path(config);
    let sidecars: RuntimeResourcePaths = serde_json::from_value(paths.clone()).expect("sidecar paths");
    let ort = sidecars.ort_dll.clone();
    engine.load_game_data(&path("game_data").expect("preflight game_data path"))
        .expect("load bundled game data");
    engine.attach_runtime_resources(sidecars);
    let ready = engine.snapshot().sidecars_ready;
    assert!(
        ready.ocr_engine && ready.game_catalog,
        "incomplete components: {ready:?}"
    );
    let models = path("skill_models").expect("skill models");
    engine.load_and_attach_skill_models(&models).expect("load skill models");
    let solver = load_uaf_solver(&models, choice, ort.as_deref(), UafOnnxProvider::Cpu);
    engine.attach_uaf_solver(Some(solver));
    if let Some(dir) = env::var_os("CURREN_UAF_RECORD_DIR").map(PathBuf::from) {
        engine.record_uaf_session(&dir).expect("new local UAF recording");
        let provenance = serde_json::json!({
            "breeder": engine.uaf_model_ready().then(|| uma_engine::sha256_file(&models.join(UAF_MODEL_FILENAME)).expect("read UAF model digest")),
            "binary": uma_engine::sha256_file(&env::current_exe().unwrap()).unwrap(),
        });
        std::fs::write(dir.join("models.json"), provenance.to_string()).expect("record model versions");
    }
    let refs = path("vision_refs").expect("vision references");
    engine
        .attach_verified_vision_bundle(&refs)
        .expect("vision bundle");
    let vm = engine
        .resolve_target_instance(None)
        .expect("target instance");
    engine
        .connect_configured_capture(Some(vm.index))
        .expect("attach capture");

    let security = Arc::new(ServerSecurityConfig::with_token(token));
    let router = build_router_with_security(engine, security);
    tokio::runtime::Runtime::new()
        .expect("tokio runtime")
        .block_on(async {
            let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                .await
                .expect("bind control port");
            axum::serve(listener, router).await.expect("serve");
        });
}
