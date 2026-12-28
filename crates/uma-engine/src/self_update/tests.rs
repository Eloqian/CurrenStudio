use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Path as Route;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Router, routing::get};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use uma_core::AppConfig;

use super::*;

const SETUP: &[u8] = b"installer";

fn maker() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn public(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_bytes())
}

fn description(key: &SigningKey, version: &str, setup: &[u8]) -> Vec<u8> {
    let signed = serde_json::json!({"version": version, "size": setup.len(), "sha256": hex::encode(Sha256::digest(setup))}).to_string();
    let signature = hex::encode(key.sign(signed.as_bytes()).to_bytes());
    serde_json::json!({"signed": signed, "signature": signature}).to_string().into_bytes()
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("curren-self-update-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(FOLDER)).unwrap();
        Self(dir)
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(self.0.join(FOLDER)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn write(&self, name: &str, data: &[u8]) {
        std::fs::write(self.0.join(FOLDER).join(name), data).unwrap();
    }

    /// Version 1.2.3 of the program. The list holds the installers it was asked to start.
    fn engine(&self, addresses: Vec<String>, answer: Result<(), String>) -> (EngineService, Arc<Mutex<Vec<PathBuf>>>) {
        let engine = EngineService::new(AppConfig::default());
        engine.set_config_path(self.0.join("config.json"));
        let started = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&started);
        let source = UpdateSource { key: public(&maker()), addresses, current: "1.2.3".into(), retry_waits: vec![Duration::from_millis(10)] };
        engine.start_updates(source, Box::new(move |setup| {
            list.lock().unwrap().push(setup.to_owned());
            answer.clone()
        }));
        (engine, started)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One release address. `answer` gets `version/file`. The number counts the installers that were asked for.
async fn serve(answer: impl Fn(&str) -> Response + Clone + Send + Sync + 'static) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let app = Router::new().route("/{version}/{file}", get(move |Route((version, file)): Route<(String, String)>| {
        if file.ends_with(".exe") {
            count.fetch_add(1, Ordering::SeqCst);
        }
        let response = answer(&format!("{version}/{file}"));
        async move { response }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, asked)
}

async fn release(description: Vec<u8>, setup: &'static [u8]) -> (String, Arc<AtomicUsize>) {
    serve(move |path| match path {
        "v1.3.0/update.json" => description.clone().into_response(),
        "v1.3.0/CurrenStudio-1.3.0-setup.exe" => setup.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }).await
}

async fn settled(engine: &EngineService) -> UpdateStatus {
    let mut changes = engine.subscribe_state_changes();
    let end = async {
        loop {
            changes.borrow_and_update();
            let status = engine.snapshot().update;
            if status.state != UpdateState::Loading {
                return status;
            }
            changes.changed().await.unwrap();
        }
    };
    tokio::time::timeout(Duration::from_secs(20), end).await.expect("the download never ended")
}

fn status(state: UpdateState, version: Option<&str>, reason: Option<&str>) -> UpdateStatus {
    UpdateStatus { state, version: version.map(Into::into), reason_code: reason.map(Into::into), can_install: true, ..UpdateStatus::default() }
}

fn code(result: Result<(), ControlError>) -> String {
    match result.unwrap_err() {
        ControlError::Update(code) => code.into(),
        other => format!("{other:?}"),
    }
}

#[tokio::test]
async fn a_signed_version_is_fetched_once_and_started_on_request() {
    let folder = Folder::new();
    let (address, asked) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, started) = folder.engine(vec![address.clone()], Ok(()));
    assert_eq!(code(engine.install_update()), "update_not_ready");
    engine.fetch_update("1.3.0").unwrap();
    assert_eq!(settled(&engine).await, status(UpdateState::Ready, Some("1.3.0"), None));
    assert_eq!(folder.files(), ["CurrenStudio-1.3.0-setup.exe"]);

    // Asked again, also by the next start of the program, it is not fetched again.
    engine.fetch_update("1.3.0").unwrap();
    let (engine, _) = (folder.engine(vec![address], Ok(())).0, started);
    engine.fetch_update("1.3.0").unwrap();
    assert_eq!(settled(&engine).await.state, UpdateState::Ready);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn installing_starts_the_file_and_the_next_start_tells_the_result() {
    let folder = Folder::new();
    let (address, _) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, started) = folder.engine(vec![address], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    settled(&engine).await;
    engine.install_update().unwrap();
    assert_eq!(engine.snapshot().update.state, UpdateState::Installing);
    assert_eq!(code(engine.install_update()), "DeviceBusy", "a second click does nothing");
    assert_eq!(engine.try_set_run_status(SessionRunStatus::Running).unwrap_err(), crate::DEVICE_TRANSITION_BUSY);
    assert_eq!(code(engine.set_follow_enabled(true)), "DeviceBusy");
    assert_eq!(*started.lock().unwrap(), [folder.0.join(FOLDER).join("CurrenStudio-1.3.0-setup.exe")]);

    // The old version is started again: the installation did not work. It says so once, and keeps the file.
    assert_eq!(folder.engine(vec![], Ok(())).0.snapshot().update, status(UpdateState::Failed, Some("1.3.0"), Some("update_not_installed")));
    assert_eq!(folder.engine(vec![], Ok(())).0.snapshot().update, status(UpdateState::None, None, None));
    assert_eq!(folder.files(), ["CurrenStudio-1.3.0-setup.exe"]);

    folder.write(PENDING, b"1.2.3");
    folder.write("CurrenStudio-1.2.3-setup.exe", b"installed");
    folder.write("CurrenStudio-1.4.0-setup.exe.2", b"half");
    folder.write("mine.txt", b"of the player");
    assert_eq!(folder.engine(vec![], Ok(())).0.snapshot().update, status(UpdateState::Installed, Some("1.2.3"), None));
    assert_eq!(folder.files(), ["CurrenStudio-1.3.0-setup.exe", "mine.txt"]);
}

#[tokio::test]
async fn nothing_that_the_maker_did_not_sign_is_kept() {
    let stranger = SigningKey::from_bytes(&[8; 32]);
    let mut changed = description(&maker(), "1.3.0", SETUP);
    let at = changed.windows(4).position(|w| w == b"size").unwrap();
    changed[at + 7] = b'8';
    for (name, file, setup) in [
        ("another key", description(&stranger, "1.3.0", SETUP), SETUP),
        ("changed after signing", changed, SETUP),
        ("an older release", description(&maker(), "1.2.0", SETUP), SETUP),
        ("another installer", description(&maker(), "1.3.0", SETUP), &b"different"[..]),
        ("a login page", b"<html>".to_vec(), SETUP),
        ("a very long page", vec![b' '; DESCRIPTION_LIMIT + 1], SETUP),
    ] {
        let folder = Folder::new();
        let (address, _) = release(file, setup).await;
        let (engine, started) = folder.engine(vec![address], Ok(()));
        engine.fetch_update("1.3.0").unwrap();
        assert_eq!(settled(&engine).await, status(UpdateState::Failed, Some("1.3.0"), Some("update_wrong_file")), "{name}");
        assert_eq!(code(engine.install_update()), "update_not_ready", "{name}");
        assert_eq!((folder.files().len(), started.lock().unwrap().len()), (0, 0), "{name}");
    }
}

#[tokio::test]
async fn a_mirror_steps_in_and_a_missing_network_is_named() {
    let folder = Folder::new();
    let (unsigned, _) = serve(|_| StatusCode::NOT_FOUND.into_response()).await;
    let (busy, _) = serve(|_| StatusCode::BAD_GATEWAY.into_response()).await;
    let (mirror, _) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, _) = folder.engine(vec![unsigned, busy.clone(), mirror], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    assert_eq!(settled(&engine).await.state, UpdateState::Ready);

    let (engine, _) = folder.engine(vec![busy], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    assert_eq!(settled(&engine).await, status(UpdateState::Failed, Some("1.3.0"), Some("update_unreachable")));
}

#[tokio::test]
async fn a_file_changed_on_the_disk_is_not_started() {
    let folder = Folder::new();
    let (address, asked) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, started) = folder.engine(vec![address], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    settled(&engine).await;
    folder.write("CurrenStudio-1.3.0-setup.exe", b"different");
    assert_eq!(code(engine.install_update()), "update_wrong_file");
    assert!(started.lock().unwrap().is_empty());
    // Trying again brings the right one.
    engine.fetch_update("1.3.0").unwrap();
    assert_eq!(settled(&engine).await.state, UpdateState::Ready);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn an_installer_that_does_not_start_leaves_the_program_as_it_was() {
    let folder = Folder::new();
    let (address, _) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, _) = folder.engine(vec![address], Err("blocked".into()));
    engine.fetch_update("1.3.0").unwrap();
    settled(&engine).await;
    assert_eq!(code(engine.install_update()), "update_not_started");
    assert_eq!(engine.snapshot().update, status(UpdateState::Failed, Some("1.3.0"), Some("update_not_started")));
    assert!(engine.reserve_device().is_ok(), "the program can be used again");
    assert_eq!(folder.files(), ["CurrenStudio-1.3.0-setup.exe"], "the next start must not report a failed installation");
}

#[tokio::test]
async fn nothing_is_installed_while_the_program_plays_or_watches() {
    let folder = Folder::new();
    let (address, _) = release(description(&maker(), "1.3.0", SETUP), SETUP).await;
    let (engine, started) = folder.engine(vec![address], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    settled(&engine).await;
    let paused = SessionRunStatus::paused("user_paused");
    for busy in [SessionRunStatus::Running, paused] {
        *engine.run_status.write().unwrap() = busy;
        assert_eq!(code(engine.install_update()), "SessionConflict");
    }
    *engine.run_status.write().unwrap() = SessionRunStatus::Idle;
    engine.runtime_views.write().unwrap().active_tool = Some("tool".into());
    assert_eq!(code(engine.install_update()), "SessionConflict");
    engine.runtime_views.write().unwrap().active_tool = None;
    engine.runtime_views.write().unwrap().follow = Some(Default::default());
    assert_eq!(code(engine.install_update()), "SessionConflict");
    assert!(started.lock().unwrap().is_empty());
    assert_eq!(engine.snapshot().update.state, UpdateState::Ready);
}

#[tokio::test]
async fn a_download_can_be_stopped() {
    let folder = Folder::new();
    let description = description(&maker(), "1.3.0", SETUP);
    let (address, asked) = serve(move |path| {
        if path.ends_with("update.json") {
            return description.clone().into_response();
        }
        let start = futures_util::stream::iter([Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"inst"))]);
        Response::new(axum::body::Body::from_stream(futures_util::StreamExt::chain(start, futures_util::stream::pending())))
    }).await;
    let (engine, _) = folder.engine(vec![address], Ok(()));
    engine.fetch_update("1.3.0").unwrap();
    let mut changes = engine.subscribe_state_changes();
    while engine.snapshot().update.received_bytes == 0 {
        changes.changed().await.unwrap();
    }
    let loading = engine.snapshot().update;
    assert_eq!((loading.state, loading.received_bytes, loading.total_bytes), (UpdateState::Loading, 4, 9));
    engine.cancel_update();
    assert_eq!(engine.snapshot().update, status(UpdateState::None, None, None));
    assert_eq!((asked.load(Ordering::SeqCst), folder.files().len()), (1, 0));
}

#[test]
fn only_a_newer_version_with_a_plain_number_is_asked_for() {
    let folder = Folder::new();
    let (engine, _) = folder.engine(vec![], Ok(()));
    for version in ["1.2.3", "1.2.2", "0.9.9", "1.3", "../1.3.0", "1.3.0/x", ""] {
        assert!(matches!(engine.fetch_update(version), Err(ControlError::InvalidRequest(_))), "{version:?}");
    }
    assert_eq!(engine.snapshot().update.state, UpdateState::None);
    engine.end_updates();
    assert_eq!(engine.snapshot().update, UpdateStatus::default(), "a browser window is updated by hand");
    assert_eq!(code(engine.fetch_update("1.3.0")), "update_manual_only");
    let unpacked = EngineService::new(AppConfig::default());
    assert_eq!(code(unpacked.fetch_update("1.3.0")), "update_manual_only");
    assert!(!unpacked.snapshot().update.can_install);
}

/// Written by `tools/sign_release.py` with the key of these tests.
#[test]
fn the_program_reads_what_the_signing_tool_writes() {
    let file = br#"{"signed": "{\"version\": \"9.8.7\", \"size\": 9, \"sha256\": \"9c0d294c05fc1d88d698034609bb81c0c69196327594e4c69d2915c80fd9850c\"}", "signature": "7420155a4509585f92cf89c7c69671fe9b473ff12805e00703615d60a52315f36ccdfc17bf121727e07a8edd2c0e1a52a876b490da9697dd7e728ae0cf1c0109"}"#;
    let release = signed::read(file, &public(&maker()), "9.8.7").unwrap();
    assert_eq!((release.size, release.sha256), (9, hex::encode(Sha256::digest(SETUP))));
    assert!(signed::read(file, &UpdateSource::published().key, "9.8.7").is_err());
}
