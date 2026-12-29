//! Plays a recorded career through the capture and follow path. Nothing is attached that
//! could take input. `tools/follow_replay.py` runs it and compares it with the recording.
//!
//! CURREN_FOLLOW_RUN  recorded run: config.json, video.jsonl, video/, frames.jsonl, frames/
//! CURREN_FOLLOW_DATA preflight report naming the installed resources
//! CURREN_FOLLOW_OUT  one JSON line for every change of the public state
//! CURREN_FOLLOW_SPAN optional `2026-12-24T20:54:00/2026-12-24T21:38:00`
use super::*;
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

/// Pictures decoded for each recorded second. Following looks at every third one
/// that comes while it is not reading.
const RATE: f64 = 60.0;
/// The recorder codes its colours with BT.601 and labels them BT.709, so strong ones come
/// out pale. This leads back to the colours on the screen.
const COLOURS: &str = "colorchannelmixer=rr=0.9136:rg=0.0785:rb=0.0079:gr=-0.1050:gg=1.1722:gb=-0.0671:br=0.0096:bg=0.0322:bb=0.9582";

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

/// The recorder tints greys a little, which are plain on the screen.
fn plain_greys(bytes: &[u8]) -> Arc<[u8]> {
    let mut bytes = bytes.to_vec();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let [r, g, b, _] = *pixel;
        let (low, high) = (r.min(g).min(b), r.max(g).max(b));
        if high - low <= if high >= 230 { 24 } else { 14 } {
            pixel[..3].fill(low + (high - low) / 2);
        }
    }
    bytes.into()
}

/// Milliseconds since the first of the month. A recording never crosses one.
fn stamp_ms(text: &str) -> u64 {
    let n = |range: std::ops::Range<usize>| text.get(range).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    ((n(8..10) * 24 + n(11..13)) * 60 + n(14..16)) * 60_000 + n(17..19) * 1_000 + n(20..23)
}

fn output(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().unwrap();
    assert!(out.status.success(), "{program} {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The recorder writes no times. The game draws all the time, so the pictures of one
/// file lie evenly between its start and its end.
fn play(path: &str, from: u64, to: u64, mut show: impl FnMut(u64, Vec<u8>)) {
    let probed = output("ffprobe", &["-v", "error", "-count_packets", "-show_entries",
        "stream=nb_read_packets", "-of", "csv=p=0", path]);
    let packets: f64 = probed.trim().trim_end_matches(',').parse().unwrap();
    let every = (packets / ((to - from) as f64 / 1_000.0) / RATE).round().max(1.0);
    let mut decoder = Command::new("ffmpeg")
        .args(["-v", "error", "-threads", "4", "-i", path, "-vf", &format!("select=not(mod(n\\,{every})),format=rgba,{COLOURS}"),
            "-fps_mode", "passthrough", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .stdout(Stdio::piped()).spawn().unwrap();
    let mut pictures = decoder.stdout.take().unwrap();
    let mut index = 0.0;
    loop {
        let mut bytes = vec![0; 720 * 1280 * 4];
        if pictures.read_exact(&mut bytes).is_err() {
            break;
        }
        show(from + ((to - from) as f64 * index * every / packets) as u64, bytes);
        index += 1.0;
    }
    decoder.wait().unwrap();
}

/// The service as the desktop sets it up, and what it showed last.
struct Replay {
    svc: EngineService,
    service: CaptureWorkerContext,
    generation: u64,
    mapper: Option<ViewportMapper>,
    ver: u64,
    id: u64,
    settling: Settling,
    shown: serde_json::Value,
    out: std::io::BufWriter<std::fs::File>,
}

impl Replay {
    fn open(run: &std::path::Path) -> Self {
        let report: serde_json::Value = serde_json::from_slice(&std::fs::read(var("CURREN_FOLLOW_DATA")).unwrap()).unwrap();
        let paths = &report["resolved_paths"];
        let path = |key: &str| PathBuf::from(paths[key].as_str().unwrap());
        let cfg = crate::load_config_file(&run.join("config.json")).unwrap();
        let choice = cfg.scenario_extras.uaf_search();
        let svc = EngineService::new(cfg);
        let sidecars: crate::RuntimeResourcePaths = serde_json::from_value(paths.clone()).unwrap();
        let ort = sidecars.ort_dll.clone();
        svc.load_game_data(&path("game_data")).unwrap();
        svc.attach_runtime_resources(sidecars);
        svc.load_and_attach_skill_models(&path("skill_models")).unwrap();
        let solver = crate::load_uaf_solver(&path("skill_models"), choice, ort.as_deref(), crate::UafOnnxProvider::Cpu);
        assert!(solver.has_model());
        svc.attach_uaf_solver(Some(solver));
        svc.attach_verified_vision_bundle(&path("vision_refs")).unwrap();
        svc.capture_state.write().unwrap().connected = true;
        svc.set_follow_enabled(true).unwrap();
        let service = svc.capture_worker_context();
        let generation = service.generation.load(Ordering::Acquire);
        Self {
            svc, service, generation, mapper: None, ver: 0, id: 0, settling: Settling::new(SceneId::Unknown),
            shown: serde_json::Value::Null,
            out: std::io::BufWriter::new(std::fs::File::create(var("CURREN_FOLLOW_OUT")).unwrap()),
        }
    }

    /// Shows one picture until the search has answered, and returns the time reading it took.
    fn look(&mut self, ms: u64, bytes: &Arc<[u8]>) -> u64 {
        let started = Instant::now();
        let mut searched = 0;
        loop {
            self.id += 1;
            let frame = Arc::new(Frame { frame_id: self.id, width: 720, height: 1280, captured_at_ms: ms,
                format: PixelFormat::Rgba8, bytes: Arc::clone(bytes) });
            if update_viewport(&frame, true, &mut self.mapper, &mut self.ver) {
                self.settling = Settling::new(SceneId::Unknown);
            }
            let Some(m) = self.mapper.as_ref().filter(|m| m.pillarbox_verified || m.is_full_width_landscape()) else { return 0 };
            let chrome = uma_vision::chrome::probe_chrome(&frame, m);
            let (scene, tid, rois) = self.service.scene_for_stability(&frame, m, &chrome, &mut self.settling);
            let settled = self.settling.update(&frame, m, scene, &rois);
            let stability = FrameStability { settled, animation_probe: false, chrome: Some(chrome) };
            (self.service.on_settled)(&frame, m, stability, Some((scene, tid)), self.generation);
            // The player looks at the page until the search has answered.
            let searching = self.svc.snapshot().follow.is_some_and(|f| f.phase == crate::follow::FollowPhase::Searching);
            if !searching || started.elapsed() > Duration::from_secs(20) {
                break;
            }
            searched = started.elapsed().as_millis() as u64;
            std::thread::sleep(Duration::from_millis(10));
        }
        let snap = self.svc.snapshot();
        let state = serde_json::json!({
            "scene": snap.capture.last_scene, "turn": snap.game.as_ref().map(|g| g.turn),
            "follow": snap.follow, "advice": snap.latest_ai_advice, "skills": snap.latest_skill_plan,
            "career": snap.career, "factors": snap.latest_factor_choice, "selected": shown_training(&self.svc), "board": board(&self.svc),
        });
        if state != self.shown {
            let row = serde_json::json!({"ms": ms, "wall": started.elapsed().as_millis() as u64,
                "searched": searched, "state": &state});
            writeln!(self.out, "{row}").unwrap();
            self.shown = state;
        }
        started.elapsed().as_millis() as u64 - searched
    }
}

fn span() -> (u64, u64) {
    let span = std::env::var("CURREN_FOLLOW_SPAN").unwrap_or_default();
    span.split_once('/').map_or((0, u64::MAX), |(a, b)| (stamp_ms(a), stamp_ms(b)))
}

#[test]
#[ignore = "needs a recorded career"]
fn replay_a_recorded_career() {
    let run = PathBuf::from(var("CURREN_FOLLOW_RUN"));
    let mut replay = Replay::open(&run);
    let (first, last) = span();
    let layout = replay.svc.runtime.lock().unwrap().uaf_layout.clone().unwrap();
    // The last decoded picture, the training on it, and the pictures that show its preview still.
    let mut before: Option<(Frame, Option<usize>, Vec<Frame>)> = None;
    let mut count = 0;
    let mut busy_until = 0;
    for line in std::fs::read_to_string(run.join("video.jsonl")).unwrap().lines() {
        let segment: serde_json::Value = serde_json::from_str(line).unwrap();
        let time = |key: &str| stamp_ms(segment[key].as_str().unwrap());
        if time("end") < first || time("start") > last {
            continue;
        }
        let file = run.join("video").join(segment["file"].as_str().unwrap());
        play(file.to_str().unwrap(), time("start"), time("end"), |ms, bytes| {
            if ms < first || ms > last {
                return;
            }
            let bytes: Arc<[u8]> = bytes.into();
            let frame = Frame { frame_id: 0, width: 720, height: 1280, captured_at_ms: ms,
                format: PixelFormat::Rgba8, bytes: Arc::clone(&bytes) };
            let m = ViewportMapper::from_size(720, 1280).unwrap();
            let selected = uma_vision::uaf_selected_training(&frame, &m, &layout);
            // The script leaves a training after a fifth of a second. A player looks at it
            // until it stands still, so its last picture stays for a moment.
            // The very last picture can show the next numbers beside the old selection.
            if let Some((.., mut still)) = before.take_if(|(_, slot, _)| slot.is_some() && *slot != selected) {
                still.pop();
                for picture in still.iter().skip(still.len().saturating_sub(3)) {
                    for _ in 0..2 {
                        replay.look(picture.captured_at_ms, &plain_greys(&picture.bytes));
                    }
                }
            }
            count += 1;
            // A page that has been read is read again twice a second here. The product does it
            // more often, but on a page that stands still there is nothing new to see.
            if count % 3 == 0 && ms >= busy_until {
                let took = replay.look(ms, &plain_greys(&bytes));
                let turn_page = matches!(replay.svc.snapshot().capture.last_scene, SceneId::Training | SceneId::CultivationLobby);
                busy_until = ms + if turn_page && took > 60 { took.max(500) } else { took };
            }
            let mut still = Vec::new();
            if let (Some((_, last, pictures)), Some(slot)) = (before.take(), selected)
                // The recorder's noise differs from picture to picture, so each one only has to
                // show the banner of this training in its place.
                && uma_vision::uaf_preview_still(&frame, &frame, &m, &layout, slot)
            {
                if last == selected {
                    still = pictures;
                }
                still.push(frame.clone());
                if still.len() > 4 {
                    still.remove(0);
                }
            }
            before = Some((frame, selected, still));
        });
        replay.out.flush().unwrap();
    }
}

/// The recorder's screenshots have the exact pixels, but only one in one and a half seconds.
#[test]
#[ignore = "needs a recorded career"]
fn replay_recorded_screenshots() {
    let run = PathBuf::from(var("CURREN_FOLLOW_RUN"));
    let mut replay = Replay::open(&run);
    let (first, last) = span();
    for line in std::fs::read_to_string(run.join("frames.jsonl")).unwrap().lines() {
        let picture: serde_json::Value = serde_json::from_str(line).unwrap();
        // `time` is when the file was written.
        let ms = stamp_ms(picture["time"].as_str().unwrap());
        if ms < first || ms > last {
            continue;
        }
        let file = run.join("frames").join(picture["file"].as_str().unwrap());
        let out = Command::new("ffmpeg").args(["-v", "error", "-i", file.to_str().unwrap(),
            "-pix_fmt", "rgba", "-f", "rawvideo", "-"]).output().unwrap();
        if out.stdout.len() != 720 * 1280 * 4 {
            continue;
        }
        let bytes: Arc<[u8]> = out.stdout.into();
        for shown in 0..3 {
            replay.look(ms + shown * 100, &bytes);
        }
    }
    replay.out.flush().unwrap();
}

/// What has been read of the trainings, for finding out why one is still missing.
fn board(svc: &EngineService) -> serde_json::Value {
    let rt = svc.runtime.lock().unwrap();
    let Some(b) = &rt.vision_tracker.bundle else { return serde_json::Value::Null };
    let history = &rt.vision_tracker.uaf.history;
    let tiles: Vec<_> = b.tiles.iter().zip(history.tile_level_gains).map(|(tile, level)| tile.as_ref().map(|t| {
        let partners: Vec<_> = t.partners.iter().map(|p| (p.deck_slot, p.npc_slot, p.bond_pct)).collect();
        serde_json::json!({"gains": t.stat_gains, "sp": t.skill_pt_gain, "fail": t.fail_rate,
            "vital": t.vital_delta_pct, "level": level, "partners": partners})
    })).collect();
    serde_json::json!({"tiles": tiles, "swept": b.swept_mask, "stats": b.stats, "caps": b.caps,
        "colors": history.training_colors, "levels": history.sport_levels, "totals": history.color_totals,
        "friend": [history.friend_stage, history.friend_outings_used], "last": format!("{:?}", history.pending_action),
        "conditions": b.conditions.is_some(), "swaps": [history.consultations_remaining, Some(history.consulted_steps_this_turn)],
        "open": b.enabled, "gained": history.tile_level_gains})
}

fn shown_training(svc: &EngineService) -> Option<i32> {
    let rt = svc.runtime.lock().unwrap();
    let controls = &rt.follow.as_ref()?.picture.as_ref()?.controls;
    controls.selected_training
}
