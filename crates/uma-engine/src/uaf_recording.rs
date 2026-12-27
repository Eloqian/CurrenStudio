//! Opt-in, local UAF replay. Never part of diagnostic exports or the control API.
//! Keep raw pixels on the writing thread only for actions and state transitions.
use crate::EngineService;
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{
        Arc, OnceLock,
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};
use uma_core::Frame;

pub(crate) struct UafRecording {
    queue: Option<SyncSender<(Frame, Value)>>,
    first_missing: Arc<OnceLock<u64>>,
    worker: Option<JoinHandle<()>>,
}

impl EngineService {
    /// Opt in with a fresh directory outside the source tree before connecting a device.
    pub fn record_uaf_session(&self, dir: &Path) -> Result<(), String> {
        self.diagnostics
            .uaf
            .set(UafRecording::new(dir)?)
            .map_err(|_| "a UAF recording is already in progress".to_owned())
    }
}

impl UafRecording {
    fn new(dir: &Path) -> Result<Self, String> {
        fs::create_dir(dir).map_err(|e| e.to_string())?;
        let mut file = File::create_new(dir.join("events.jsonl")).map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::sync_channel::<(Frame, Value)>(16);
        let dir = dir.to_owned();
        let first_missing = Arc::new(OnceLock::<u64>::new());
        let gap = Arc::clone(&first_missing);
        let worker = thread::Builder::new()
            .name("uaf-replay".into())
            .spawn(move || {
                let mut last = None;
                let mut after_action = false;
                let mut image = 0u64;
                let mut reported = false;
                for (frame, mut event) in rx {
                    if !reported && let Some(&id) = gap.get() {
                        event["incomplete_from"] = id.into();
                        reported = true;
                    }
                    let acted = !event["dispatch"].is_null();
                    let receipt = !event["receipt"].is_null();
                    let stable = event["stable"] == true;
                    let state = (
                        event["turn"].as_u64(),
                        event["revision"].as_u64(),
                        event["scene"].as_str().map(str::to_owned),
                        event["selected"].as_i64(),
                        event["subpage"].as_u64(),
                    );
                    if acted
                        || receipt
                        || (stable && (after_action || last.as_ref() != Some(&state)))
                    {
                        image += 1;
                        let name = format!("{image:06}-{}.png", frame.frame_id);
                        match uma_device::save_frame_png(&dir.join(&name), &frame) {
                            Ok(()) => event["image"] = name.into(),
                            Err(e) => {
                                tracing::error!(%e, "cannot save UAF replay frame");
                                event["image_error"] = e.to_string().into();
                            }
                        }
                    }
                    if stable {
                        last = Some(state);
                        after_action = false;
                    }
                    after_action |= acted;
                    let mut line = event.to_string().into_bytes();
                    line.push(b'\n');
                    if let Err(e) = file.write_all(&line) {
                        tracing::error!(%e, "cannot write UAF replay");
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            queue: Some(tx),
            first_missing,
            worker: Some(worker),
        })
    }

    pub(crate) fn push(&self, frame: &Frame, event: Value) {
        if let Some(tx) = self.queue.as_ref()
            && tx.try_send((frame.clone(), event)).is_err()
            && self.first_missing.set(frame.frame_id).is_ok()
        {
            tracing::error!(
                frame_id = frame.frame_id,
                "UAF recording incomplete, writer unavailable"
            );
        }
    }
}

impl Drop for UafRecording {
    fn drop(&mut self) {
        self.queue.take();
        if let Some(writer) = self.worker.take() {
            let _ = writer.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uaf_replay_records_first_gap_instead_of_blocking_dispatch() {
        let (tx, _rx) = mpsc::sync_channel(0);
        let sink = UafRecording {
            queue: Some(tx),
            first_missing: Default::default(),
            worker: None,
        };
        let mut frame = Frame {
            frame_id: 41,
            width: 1,
            height: 1,
            format: uma_core::PixelFormat::Rgba8,
            bytes: vec![0; 4].into(),
            captured_at_ms: 10,
        };
        sink.push(&frame, json!({}));
        frame.frame_id += 1;
        sink.push(&frame, json!({}));
        assert_eq!(sink.first_missing.get(), Some(&41));
    }

    #[test]
    fn uaf_replay_keeps_input_and_receipt_frames_and_every_tick_without_clobbering() {
        let root = std::env::temp_dir().join(format!(
            "uaf-replay-{}-{}",
            std::process::id(),
            crate::runtime_loop::unix_now_ms()
        ));
        let sink = UafRecording::new(&root).unwrap();
        assert!(UafRecording::new(&root).is_err());
        for i in 1..=7 {
            let frame = Frame {
                frame_id: i,
                width: 8,
                height: 12,
                format: uma_core::PixelFormat::Rgba8,
                bytes: vec![i as u8; 8 * 12 * 4].into(),
                captured_at_ms: i,
            };
            sink.push(
                &frame,
                json!({
                    "turn":1,"revision":1,"scene":"training","frame_id":i,
                    "stable":i!=4, "dispatch":(i==3).then_some("sent"),
                    "receipt":(i==6).then_some("ok"),
                }),
            );
        }
        drop(sink);
        let raw = fs::read_to_string(root.join("events.jsonl")).unwrap();
        let saved = raw
            .lines()
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(saved.len(), 7);
        let mut frames = Vec::new();
        for line in saved {
            if let Some(name) = line["image"].as_str() {
                let path = root.join(name);
                let frame = uma_device::load_frame_png(&path).unwrap();
                frames.push(frame.bytes[0]);
                fs::remove_file(path).unwrap();
            }
        }
        assert_eq!(frames, [1, 3, 5, 6]);
        fs::remove_file(root.join("events.jsonl")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
