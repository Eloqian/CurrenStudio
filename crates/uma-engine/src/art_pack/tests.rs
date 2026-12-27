use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Router, routing::get};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use uma_core::AppConfig;

use super::*;
use crate::ArtKind;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\npack";
const WEBP: &[u8] = b"RIFF\x04\0\0\0WEBPpack";

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("curren-art-pack-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, path: &str, data: &[u8]) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    fn packs(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.0.join(FOLDER)).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries.map(|entry| entry.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn engine(&self) -> EngineService {
        let engine = EngineService::new(AppConfig::default());
        engine.set_config_path(self.0.join("config.json"));
        engine
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        writer.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn good_pack() -> Vec<u8> {
    zip(&[("skill_icons/20011.png", PNG), ("card_art/trainees/100101.webp", WEBP), ("card_art/supports/30183.webp", WEBP)])
}

fn source(pack: &[u8], addresses: Vec<String>) -> ArtPackSource {
    ArtPackSource {
        version: 2,
        size: pack.len() as u64,
        sha256: hex::encode(Sha256::digest(pack)),
        addresses,
        retry_waits: vec![Duration::from_millis(10); 2],
    }
}

/// Answers every request, counted from 0, and returns its address and the number of requests.
async fn serve(answer: impl Fn(usize) -> Response + Clone + Send + Sync + 'static) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/pack.zip", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let app = Router::new().route("/pack.zip", get(move || {
        let response = answer(count.fetch_add(1, Ordering::SeqCst));
        async move { response }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, asked)
}

fn whole(pack: &[u8]) -> Response {
    pack.to_vec().into_response()
}

/// Sends the parts without saying how much will come. An error in the end cuts the connection.
fn parts(parts: Vec<Result<Bytes, std::io::Error>>) -> Response {
    Response::new(Body::from_stream(futures_util::stream::iter(parts)))
}

async fn unused_address() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    format!("http://{}/pack.zip", listener.local_addr().unwrap())
}

async fn settled(engine: &EngineService) -> ArtPackStatus {
    let mut changes = engine.subscribe_state_changes();
    let end = async {
        loop {
            changes.borrow_and_update();
            let status = engine.snapshot().art_pack;
            if status.state != ArtPackState::Loading {
                return status;
            }
            changes.changed().await.unwrap();
        }
    };
    tokio::time::timeout(Duration::from_secs(20), end).await.expect("the download never ended")
}

fn failed(reason: &str, version: Option<u32>) -> ArtPackStatus {
    ArtPackStatus { state: ArtPackState::Failed, version, reason_code: Some(reason.into()), ..ArtPackStatus::default() }
}

fn assert_failed(status: ArtPackStatus, reason: &str, version: Option<u32>) {
    let numbers = ArtPackStatus { received_bytes: 0, total_bytes: 0, ..status };
    assert_eq!(numbers, failed(reason, version));
}

#[tokio::test]
async fn pictures_appear_without_a_restart_and_the_players_own_come_first() {
    let folder = Folder::new();
    folder.write("skill_icons/20012.png", b"own");
    folder.write("card_art/supports/30183.webp", b"own");
    let pack = good_pack();
    let sent = pack.clone();
    let (address, asked) = serve(move |_| whole(&sent)).await;
    let engine = folder.engine();
    assert_eq!(engine.snapshot().art_pack, ArtPackStatus::default());
    assert_eq!(engine.skill_icon(20011), None);
    let source = source(&pack, vec![address]);
    engine.start_art_pack(source.clone());
    let size = pack.len() as u64;
    let ready = ArtPackStatus { state: ArtPackState::Ready, version: Some(2), received_bytes: size, total_bytes: size, reason_code: None };
    assert_eq!(settled(&engine).await, ready);
    assert_eq!(engine.skill_icon(20011).as_deref(), Some(PNG));
    assert_eq!(engine.catalog_art(ArtKind::Trainees, 100_101).as_deref(), Some(WEBP));
    assert_eq!(engine.catalog_art(ArtKind::Supports, 30183).as_deref(), Some(&b"own"[..]));
    assert_eq!(engine.skill_icon(20012).as_deref(), Some(&b"own"[..]));
    assert_eq!(engine.skill_icon(20013), None);

    // The next start finds it. So does a program that wants an older pack.
    for version in [2, 1] {
        let next = folder.engine();
        next.start_art_pack(ArtPackSource { version, ..source.clone() });
        assert_eq!(next.snapshot().art_pack.state, ArtPackState::Ready);
        assert_eq!(next.skill_icon(20011).as_deref(), Some(PNG));
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_newer_pack_replaces_the_older_one_only_when_it_is_complete() {
    let folder = Folder::new();
    folder.write("art_pack/1/skill_icons/20011.png", b"old");
    folder.write("art_pack/1/complete", b"");
    // Left behind by a program that was closed while it unpacked.
    folder.write("art_pack/2/skill_icons/1.png", b"half");
    let pack = good_pack();
    let sent = pack.clone();
    let (address, _) = serve(move |n| if n == 0 { whole(b"something else") } else { whole(&sent) }).await;
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![address]));
    assert_failed(settled(&engine).await, "art_pack_wrong_file", Some(1));
    assert_eq!(engine.skill_icon(20011).as_deref(), Some(&b"old"[..]));

    engine.fetch_art_pack();
    assert_eq!(settled(&engine).await.version, Some(2));
    assert_eq!(engine.skill_icon(20011).as_deref(), Some(PNG));
    assert_eq!(engine.skill_icon(1), None);
    assert_eq!(folder.packs(), ["2"]);
}

#[tokio::test]
async fn a_wrong_file_is_refused_and_not_asked_for_again() {
    let pack = good_pack();
    let mut changed = pack.clone();
    changed[40] ^= 1;
    let longer = [&pack[..], b"more"].concat();
    let endless = longer.clone();
    type Answer = Box<dyn Fn() -> Response + Send + Sync>;
    let answers: [(&str, Answer); 3] = [
        ("wrong hash", Box::new(move || whole(&changed))),
        ("too large", Box::new(move || whole(&longer))),
        ("too large without saying so", Box::new(move || parts(vec![Ok(endless.clone().into()), Ok(Bytes::from_static(b"and more"))]))),
    ];
    for (name, answer) in answers {
        let folder = Folder::new();
        let answer: Arc<Answer> = Arc::new(answer);
        let (address, asked) = serve(move |_| answer()).await;
        let engine = folder.engine();
        engine.start_art_pack(source(&pack, vec![address]));
        assert_failed(settled(&engine).await, "art_pack_wrong_file", None);
        assert_eq!((asked.load(Ordering::SeqCst), folder.packs().len()), (1, 0), "{name}");
    }
}

#[tokio::test]
async fn a_cut_off_download_is_tried_a_few_times() {
    let folder = Folder::new();
    let pack = good_pack();
    let half = Bytes::copy_from_slice(&pack[..pack.len() / 2]);
    let (address, asked) = serve(move |n| {
        if n % 2 == 0 { parts(vec![Ok(half.clone()), Err(std::io::Error::other("cut"))]) } else { parts(vec![Ok(half.clone())]) }
    }).await;
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![address]));
    assert_failed(settled(&engine).await, "art_pack_unreachable", None);
    assert_eq!(asked.load(Ordering::SeqCst), 3);
    assert_eq!(folder.packs(), [""; 0]);
}

#[tokio::test]
async fn a_server_in_trouble_is_asked_again_and_the_mirror_steps_in() {
    let pack = good_pack();
    let sent = pack.clone();
    let (busy, asked) = serve(move |n| if n < 2 { StatusCode::BAD_GATEWAY.into_response() } else { whole(&sent) }).await;
    let folder = Folder::new();
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![busy]));
    assert_eq!(settled(&engine).await.state, ArtPackState::Ready);
    assert_eq!(asked.load(Ordering::SeqCst), 3);

    let sent = pack.clone();
    let (mirror, asked) = serve(move |_| whole(&sent)).await;
    let (wrong, _) = serve(|_| whole(b"a login page")).await;
    let folder = Folder::new();
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![unused_address().await, wrong, mirror]));
    assert_eq!(settled(&engine).await.state, ArtPackState::Ready);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn offline_ends_quietly_and_can_be_tried_again() {
    let folder = Folder::new();
    let pack = good_pack();
    let engine = folder.engine();
    let started = Instant::now();
    engine.start_art_pack(source(&pack, vec![unused_address().await]));
    assert!(started.elapsed() < Duration::from_secs(1), "the start waited for the download");
    assert_failed(settled(&engine).await, "art_pack_unreachable", None);
    engine.fetch_art_pack();
    assert_eq!(engine.snapshot().art_pack.state, ArtPackState::Loading);
    assert_failed(settled(&engine).await, "art_pack_unreachable", None);
}

#[tokio::test]
async fn a_redirect_is_followed() {
    let pack = good_pack();
    let sent = pack.clone();
    let (file, _) = serve(move |_| whole(&sent)).await;
    let (address, _) = serve(move |_| axum::response::Redirect::temporary(&file).into_response()).await;
    let folder = Folder::new();
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![address]));
    assert_eq!(settled(&engine).await.state, ArtPackState::Ready);
}

#[tokio::test]
async fn an_address_that_is_neither_https_nor_local_is_not_asked() {
    let folder = Folder::new();
    let engine = folder.engine();
    engine.start_art_pack(source(&good_pack(), vec!["http://example.invalid/pack.zip".into(), "file:///pack.zip".into()]));
    assert_failed(settled(&engine).await, "art_pack_wrong_file", None);
}

#[tokio::test]
async fn the_setting_stops_a_running_download_and_starts_it_again() {
    let folder = Folder::new();
    let pack = good_pack();
    let (sent, first) = (pack.clone(), Bytes::copy_from_slice(&pack[..10]));
    // The first answer never ends.
    let (address, asked) = serve(move |n| {
        use futures_util::StreamExt;
        let start = futures_util::stream::iter([Ok::<_, std::io::Error>(first.clone())]);
        if n == 0 { Response::new(Body::from_stream(start.chain(futures_util::stream::pending()))) } else { whole(&sent) }
    }).await;
    let engine = folder.engine();
    engine.start_art_pack(source(&pack, vec![address]));
    let mut changes = engine.subscribe_state_changes();
    while engine.snapshot().art_pack.received_bytes != 10 {
        changes.changed().await.unwrap();
    }
    // A second start does not disturb the running one.
    engine.fetch_art_pack();
    assert_eq!(engine.snapshot().art_pack.received_bytes, 10);

    let switch = |on: bool| {
        let mut config = engine.config_snapshot();
        config.ops.download_pictures = on;
        engine.update_config(config).unwrap();
    };
    switch(false);
    assert_eq!(engine.snapshot().art_pack, ArtPackStatus { state: ArtPackState::Off, ..ArtPackStatus::default() });
    engine.fetch_art_pack();
    assert_eq!(engine.snapshot().art_pack.state, ArtPackState::Off);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    switch(true);
    assert_eq!(settled(&engine).await.state, ArtPackState::Ready);
    // Switched off, the pictures that are there stay.
    switch(false);
    assert_eq!((engine.snapshot().art_pack.version, engine.skill_icon(20011).as_deref()), (Some(2), Some(PNG)));
}

#[test]
fn without_an_address_nothing_is_downloaded() {
    let folder = Folder::new();
    let engine = folder.engine();
    engine.start_art_pack(source(&good_pack(), Vec::new()));
    assert_eq!(engine.snapshot().art_pack, ArtPackStatus::default());
}

#[test]
fn only_pictures_with_their_expected_names_are_unpacked() {
    let mut packs = vec![("not a zip".to_owned(), b"PK".to_vec())];
    for name in [
        "../config.json", "skill_icons/../../config.json", "skill_icons/..\\..\\1.png", "/skill_icons/1.png", "C:/skill_icons/1.png",
        "C:\\1.png", "skill_icons\\1.png", "skill_icons/", "skill_icons/1.png/", "skill_icons/1.png:stream", "skill_icons/01.png", "skill_icons/+1.png",
        "skill_icons/CON.png", "skill_icons/4294967296.png", "skill_icons/1.exe", "skill_icons/1.webp", "card_art/1.webp", "card_art/skills/1.webp", "complete",
    ] {
        packs.push((name.into(), zip(&[("skill_icons/20011.png", PNG), (name, PNG)])));
    }
    for (name, pack) in packs {
        let folder = Folder::new();
        folder.write("art_pack/1/complete", b"");
        folder.write("config.json", b"settings");
        let root = folder.0.join(FOLDER);
        let result = unpack::install(&pack, &root, 2);
        assert!(matches!(result, Err(Failure::WrongFile(_))), "{name}: {result:?}");
        assert_eq!(unpack::installed(&root), Some(1), "{name}");
        assert_eq!(folder.packs(), ["1"], "{name}");
        assert_eq!(std::fs::read(folder.0.join("config.json")).unwrap(), b"settings", "{name}");
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2, "{name}");
    }
}

#[test]
fn a_disk_that_cannot_be_written_is_told_apart() {
    let folder = Folder::new();
    folder.write(FOLDER, b"a file where the folder should be");
    let result = unpack::install(&good_pack(), &folder.0.join(FOLDER), 2);
    assert!(matches!(result, Err(Failure::NotSaved(_))), "{result:?}");
}
