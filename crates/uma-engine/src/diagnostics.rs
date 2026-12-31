//! Bounded, in-memory recorder of public engine diagnostics.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uma_core::SceneId;

use crate::{EnginePublicSnapshot, StallLevel};

/// Supply engine-generated action labels and notes suitable for public export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticEvent {
    pub ts_ms: u64,
    pub instance_id: Option<String>,
    pub run_id: Option<String>,
    pub commit_seq: Option<u64>,
    pub scene: SceneId,
    pub action_summary: String,
    pub stall_level: StallLevel,
    pub note: String,
}

const CAPACITY: usize = 256;

#[derive(Default)]
struct EventLog {
    recent: VecDeque<DiagnosticEvent>,
    evicted: u64,
}

enum RecorderMsg {
    Event(DiagnosticEvent),
    Flush(Sender<()>),
    Shutdown,
}

#[path = "uaf_recording.rs"]
mod uaf_recording;
pub(crate) use uaf_recording::UafRecording;

pub struct DiagnosticRecorder {
    pub(crate) uaf: std::sync::OnceLock<UafRecording>,
    tx: SyncSender<RecorderMsg>,
    worker: RwLock<Option<JoinHandle<()>>>,
    events: Arc<Mutex<EventLog>>,
    dropped_count: AtomicU64,
}

impl Default for DiagnosticRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagnosticRecorder {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(CAPACITY);
        let events = Arc::new(Mutex::new(EventLog::default()));
        let ring = Arc::clone(&events);
        let worker = thread::Builder::new()
            .name("uma-diag-recorder".into())
            .spawn(move || {
                for message in rx {
                    match message {
                        RecorderMsg::Event(event) => {
                            let mut ring = ring.lock().expect("diagnostic ring poisoned");
                            if ring.recent.len() == CAPACITY {
                                ring.recent.pop_front();
                                ring.evicted += 1;
                            }
                            ring.recent.push_back(event);
                        }
                        RecorderMsg::Flush(done) => {
                            let _ = done.send(());
                        }
                        RecorderMsg::Shutdown => break,
                    }
                }
            })
            .expect("start diagnostic recorder");
        Self {
            uaf: Default::default(),
            tx,
            worker: RwLock::new(Some(worker)),
            events,
            dropped_count: AtomicU64::new(0),
        }
    }

    /// Producers never wait for ring space, exports, or shutdown.
    pub fn record(&self, event: DiagnosticEvent) {
        if let Ok(worker) = self.worker.try_read()
            && worker.is_some()
            && self.tx.try_send(RecorderMsg::Event(event)).is_ok()
        {
            return;
        }
        self.dropped_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Submissions rejected by a full or closed queue. Ring eviction is normal retention.
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count.load(Ordering::Relaxed)
    }

    /// Includes previously accepted submissions, in receive order, also after shutdown.
    pub fn snapshot_events(&self) -> Vec<DiagnosticEvent> {
        self.flushed().recent.iter().cloned().collect()
    }

    fn flushed(&self) -> std::sync::MutexGuard<'_, EventLog> {
        let worker = self.worker.read().expect("diagnostic worker poisoned");
        if worker.is_some() {
            let (done, flushed) = mpsc::channel();
            self.tx
                .send(RecorderMsg::Flush(done))
                .expect("recorder running");
            flushed.recv().expect("flush diagnostic queue");
        }
        self.events.lock().expect("diagnostic ring poisoned")
    }

    pub fn clear(&self) {
        *self.flushed() = EventLog::default();
    }

    pub fn export_bundle_json(&self, snapshot: &EnginePublicSnapshot) -> Value {
        self.export_with_career(snapshot, Value::Null)
    }

    pub(crate) fn export_with_career(&self, snapshot: &EnginePublicSnapshot, career: Value) -> Value {
        let (events, evicted) = {
            let log = self.flushed();
            (log.recent.clone(), log.evicted)
        };
        let mut bundle = json!({
            "program_version": env!("CARGO_PKG_VERSION"),
            "exported_at_ms": crate::runtime_loop::unix_now_ms(),
            "dropped_events": self.dropped_count(),
            "evicted_events": evicted,
            "engine_snapshot": snapshot,
            "events": events,
        });
        // Follow-mode event titles and option labels are verbatim OCR.
        if let Some(event) = bundle.pointer_mut("/engine_snapshot/follow/event") {
            *event = Value::Null;
        }
        // Training portraits are local frame crops. Only the readings belong in a diagnostic.
        if let Some(board) = bundle.pointer_mut("/engine_snapshot/follow/board").and_then(Value::as_array_mut) {
            for tile in board {
                if let Some(partners) = tile["partners"].as_array_mut() {
                    for partner in partners {
                        if let Some(row) = partner.as_object_mut() { row.remove("portrait"); }
                    }
                }
            }
        }
        if !career.is_null() {
            bundle["career"] = career;
        }
        drop_folders(&mut bundle);
        bundle
    }

    pub fn shutdown(&self) {
        let mut worker = self.worker.write().expect("diagnostic worker poisoned");
        if let Some(handle) = worker.take() {
            self.tx
                .send(RecorderMsg::Shutdown)
                .expect("recorder running");
            handle.join().expect("join diagnostic recorder");
        }
    }
}

impl Drop for DiagnosticRecorder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Players pass the bundle on. Of every full path in its texts only the file name stays.
fn drop_folders(value: &mut Value) {
    match value {
        Value::String(text) => *text = without_folders(text),
        Value::Array(items) => items.iter_mut().for_each(drop_folders),
        Value::Object(fields) => fields.values_mut().for_each(drop_folders),
        _ => {}
    }
}

/// Where a drive letter is followed by a colon and a slash. The letters of https:// stand together.
fn next_drive(text: &str) -> Option<usize> {
    text.match_indices(':').find_map(|(colon, _)| {
        let mut before = text[..colon].chars().rev();
        (before.next().is_some_and(|c| c.is_ascii_alphabetic()) && !before.next().is_some_and(char::is_alphanumeric)
            && text[colon + 1..].starts_with(['\\', '/']))
        .then(|| colon - 1)
    })
}

fn without_folders(text: &str) -> String {
    let Some(start) = next_drive(text) else { return text.to_owned() };
    let mut out = text[..start].trim_end_matches(['\\', '?']).to_owned();
    let mut rest = &text[start + 2..];
    loop {
        let next = next_drive(rest);
        let part = &rest[..next.unwrap_or(rest.len())];
        // None of these can be in a Windows path. The path ends there, or with the last slash before it.
        let (path, after) = part.split_at(part.find([':', '"', '<', '>', '|', '*', '?', '\n']).unwrap_or(part.len()));
        out.push_str(path.rsplit(['\\', '/']).next().unwrap_or_default());
        out.push_str(after);
        let Some(next) = next else { return out };
        rest = &rest[next + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_names_files_but_no_folders() {
        for (text, wanted) in [
            (r"cannot read C:\homes\some one\a b\config.json: denied", "cannot read config.json: denied"),
            (r#"Io("\\?\D:\\games\\MuMu\\nx_main\\x.dll")"#, r#"Io("x.dll")"#),
            ("E:/资料/一 二/ocr, then d:/x/y.txt", "ocr, then y.txt"),
            ("C:/a/one.txt: missing, D:\\b\\two.txt", "one.txt: missing, two.txt"),
            ("https://example.invalid/a/b 12:30 vitality: 5/100", "https://example.invalid/a/b 12:30 vitality: 5/100"),
        ] {
            let mut bundle = json!({ "a": [{ "b": text }], "n": 1 });
            drop_folders(&mut bundle);
            assert_eq!(bundle, json!({ "a": [{ "b": wanted }], "n": 1 }));
        }
        let bundle = DiagnosticRecorder::new().export_bundle_json(&crate::EngineService::new(Default::default()).snapshot());
        assert_eq!(bundle["program_version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn public_export_omits_follow_ocr_without_changing_the_live_event() {
        let mut snap = crate::EngineService::new(Default::default()).snapshot();
        snap.follow = Some(crate::follow::FollowStatus {
            event: Some(crate::follow::FollowEvent {
                id: None,
                name: "private_title".into(),
                options: vec![crate::follow::FollowEventOption { label: "private_name".into(), answer: None }],
            }),
            ..Default::default()
        });
        let mut board: [crate::follow::FollowTile; 5] = Default::default();
        board[0].partners.push(crate::follow::FollowPartner {
            card_type: Some(0), hint: true, friendship: false, bond: Some(18),
            name: Some("角色".into()), portrait: Some("private_thumbnail".into()),
        });
        snap.follow.as_mut().unwrap().board = Some(board);
        let bundle = DiagnosticRecorder::new().export_bundle_json(&snap);
        let partner = &bundle["engine_snapshot"]["follow"]["board"][0]["partners"][0];
        assert_eq!(partner["bond"], 18);
        assert!(partner.get("portrait").is_none());
        assert!(snap.follow.as_ref().unwrap().board.as_ref().unwrap()[0].partners[0].portrait.is_some());
        assert!(bundle["engine_snapshot"]["follow"]["event"].is_null());
        assert!(!bundle.to_string().contains("private_"));
        assert_eq!(snap.follow.unwrap().event.unwrap().name, "private_title");
    }

    #[test]
    fn full_queue_counts_every_rejected_event_while_consumer_is_stalled() {
        let recorder = DiagnosticRecorder::new();
        let held_ring = recorder.events.lock().unwrap();
        let event = DiagnosticEvent {
            ts_ms: 0,
            instance_id: None,
            run_id: None,
            commit_seq: None,
            scene: SceneId::Unknown,
            action_summary: String::new(),
            stall_level: StallLevel::Healthy,
            note: String::new(),
        };
        thread::scope(|scope| {
            let (done, submitted) = mpsc::channel();
            let producer = &recorder;
            scope.spawn(move || {
                for _ in 0..1000 {
                    producer.record(event.clone());
                }
                let _ = done.send(());
            });
            let result = submitted.recv_timeout(std::time::Duration::from_secs(5));
            drop(held_ring);
            result.expect("producer must finish with the consumer stalled");
        });
        // The consumer can hold one event outside the full channel.
        let accepted = 1000 - recorder.dropped_count();
        assert!((CAPACITY as u64..=CAPACITY as u64 + 1).contains(&accepted));
        recorder.shutdown();
        assert_eq!(recorder.snapshot_events().len(), CAPACITY);
        let bundle = recorder.export_bundle_json(&crate::EngineService::new(Default::default()).snapshot());
        assert_eq!(bundle["evicted_events"], accepted - CAPACITY as u64);
        assert_eq!(bundle["dropped_events"], 1000 - accepted);
    }
}
