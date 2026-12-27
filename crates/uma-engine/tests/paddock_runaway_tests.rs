//! Synthetic OCR, native pixels and dispatched input. No model or game assets required.
use std::sync::{Arc, Mutex};

use serde_json::json;
use uma_core::RunningStyle::{self, End, Front, Late, Pace, Runaway};
use uma_core::{
    AnchorZone, AppConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease, PixelFormat, SceneId, StageRect, ViewportMapper,
};
use uma_engine::runtime_observer::PaddockNavigation::{self, GoToRace, ViewResults};
use uma_engine::{EngineService, ObservedControls, SceneControlLayout, SessionRunStatus};
use uma_vision::paddock_style::observe_paddock_with_calibration;
use uma_vision::{
    AnchoredRegion, ColorMarker, HsvRange, ObservedPaddock, OcrTextBox, VisionTurnObservation,
    observe_paddock,
};

const GREEN: [u8; 4] = [90, 220, 30, 255];
const STYLES: [RunningStyle; 5] = [End, Late, Pace, Front, Runaway];
const NAMES: [&str; 5] = ["后追", "居中", "跟前", "领跑", "大差距领跑"];

fn mapper() -> ViewportMapper {
    ViewportMapper::from_size(360, 640).unwrap()
}

fn paint(f: &mut Frame, x: u32, y: u32, w: u32, h: u32, color: [u8; 4]) {
    let bytes = Arc::make_mut(&mut f.bytes);
    for row in y..y + h {
        let i = 4 * (row * f.width + x) as usize;
        bytes[i..i + 4 * w as usize]
            .as_chunks_mut::<4>()
            .0
            .fill(color);
    }
}

fn frame(scene: SceneId) -> Frame {
    let mut f = Frame {
        frame_id: 1,
        captured_at_ms: 100,
        width: 360,
        height: 640,
        format: PixelFormat::Rgba8,
        bytes: [70, 70, 70, 255].repeat(360 * 640).into(),
    };
    // Separate scene signatures above the paddock.
    let x = match scene {
        SceneId::RaceEntry => 0,
        SceneId::RaceResult => 120,
        SceneId::AlarmPrompt => 240,
        _ => unreachable!(),
    };
    paint(&mut f, x, 0, 120, 64, [255; 4]);
    f
}

fn label(text: &str, cx: u32, cy: u32, width: u32) -> OcrTextBox {
    OcrTextBox {
        text: text.into(),
        confidence: 0.98,
        rect_px: StageRect {
            x: cx - width / 2,
            y: cy - 6,
            width,
            height: 12,
        },
    }
}

type Screen = (Frame, Vec<OcrTextBox>);

fn picker(n: usize, active: &[RunningStyle]) -> Screen {
    let mut f = frame(SceneId::RaceEntry);
    let mut boxes = vec![label("更改战术", 180, 220, 80), label("确定", 260, 450, 32)];
    paint(&mut f, 200, 430, 120, 40, GREEN);
    for i in 0..n {
        let x = 60 + 240 * i as u32 / (n as u32 - 1);
        boxes.push(label(NAMES[i], x, 370, 40));
        let color = if active.contains(&STYLES[i]) {
            GREEN
        } else {
            [250; 4]
        };
        paint(&mut f, x - 26, 352, 52, 36, color);
    }
    (f, boxes)
}

fn view(n: usize, active: RunningStyle) -> Screen {
    let mut f = frame(SceneId::RaceEntry);
    let mut boxes = vec![label("更改战术", 280, 374, 60)];
    paint(&mut f, 225, 358, 110, 32, GREEN);
    for i in 0..n {
        let x = if n == 5 {
            237 + 24 * i as u32
        } else {
            240 + 30 * i as u32
        };
        boxes.push(label(NAMES[i], x, 340, 20));
        if STYLES[i] == active {
            paint(&mut f, x - 10, 328, 20, 26, [255; 4]);
        }
        if i >= 3 {
            boxes.push(label(
                if STYLES[i] == active { "1人" } else { "0人" },
                x,
                354,
                14,
            ));
        }
    }
    (f, boxes)
}

fn observe((f, boxes): &Screen) -> Option<ObservedPaddock> {
    observe_paddock(f, &mapper(), boxes, None)
}

fn selected(hit: Option<ObservedPaddock>) -> Option<RunningStyle> {
    let Some(ObservedPaddock::StyleModal { selected_style, .. }) = hit else {
        panic!("expected picker, got {hit:?}");
    };
    selected_style
}

#[test]
fn exact_aliases_and_segmented_ocr_keep_front_and_runaway_distinct() {
    for name in ["大差距领跑", " 大 差距\n领 跑 ", "大逃", "大领跑"] {
        let mut page = picker(5, &[Runaway]);
        for (b, text) in page.1[2..].iter_mut().zip(["追", "差", "先行", "逃", name]) {
            b.text = text.into();
        }
        assert_eq!(selected(observe(&page)), Some(Runaway));
    }
    let mut wrapped = picker(5, &[Runaway]);
    wrapped.1.pop();
    wrapped
        .1
        .extend([label("领跑", 300, 377, 20), label("大差距", 300, 363, 30)]);
    assert_eq!(selected(observe(&wrapped)), Some(Runaway));
    let mut page = picker(5, &[Front]);
    page.1.pop();
    page.1
        .extend([label("领跑", 312, 370, 16), label("大差距", 292, 370, 24)]);
    page.1.reverse();
    let Some(ObservedPaddock::StyleModal {
        selected_style,
        style_buttons,
        ..
    }) = observe(&page)
    else {
        panic!("segmented picker");
    };
    assert_eq!(selected_style, Some(Front));
    assert_eq!(
        style_buttons[3..],
        [(Front, (240, 370)), (Runaway, (300, 370))]
    );
}

#[test]
fn partial_duplicate_conflicting_and_nonexact_labels_are_not_pickers() {
    let mut page = picker(4, &[Front]);
    page.1.push(page.1[2].clone());
    assert!(observe(&page).is_none());
    page.1.pop();
    for name in ["领跑奖励", "大逃", "跟前", "先行领跑", ""] {
        page.1[5].text = name.into();
        assert!(observe(&page).is_none(), "{name}");
    }
    page.1.pop();
    assert!(observe(&page).is_none());
    let mut page = picker(5, &[Pace]);
    page.1[6].rect_px = page.1[5].rect_px;
    assert!(observe(&page).is_none());
    page.1.pop();
    assert!(observe(&page).is_none(), "clipped fifth button");
}

#[test]
fn missing_calibration_requires_one_green_border_or_fill() {
    for n in [4, 5] {
        assert_eq!(selected(observe(&picker(n, &[]))), None);
        for &s in &STYLES[..n] {
            assert_eq!(selected(observe(&picker(n, &[s]))), Some(s));
        }
        assert_eq!(selected(observe(&picker(n, &[Front, End]))), None);
        let mut border = picker(n, &[End]);
        paint(&mut border.0, 36, 354, 48, 32, [255; 4]);
        assert_eq!(selected(observe(&border)), Some(End));
    }
}

#[test]
fn calibration_uses_only_the_matching_geometry_and_rejects_ambiguous_markers() {
    let marker = |corners| ColorMarker {
        region: AnchoredRegion {
            corners,
            zone: AnchorZone::Scale,
        },
        present: HsvRange {
            hue_deg: [65., 125.],
            saturation: [0.45, 1.],
            value: [0.65, 1.],
        },
        absent: HsvRange {
            hue_deg: [0., 360.],
            saturation: [0., 0.15],
            value: [0., 0.5],
        },
    };
    let on = marker([0.6, 0.68, 0.8, 0.71]);
    let off = marker([0.1, 0.2, 0.2, 0.3]);
    let read = |n, race| {
        let layout: SceneControlLayout = serde_json::from_value(json!({"race":race})).unwrap();
        let r = layout.rules.race;
        let (f, boxes) = picker(n, &[Pace]);
        selected(observe_paddock_with_calibration(
            &f,
            &mapper(),
            &boxes,
            None,
            r.picker_markers.as_ref(),
            r.picker_markers_5.as_ref(),
        ))
    };
    let both =
        json!({"picker_markers":[on, off, off, off], "picker_markers_5":[on, off, off, off, off]});
    assert_eq!(read(5, both.clone()), Some(Runaway));
    assert_eq!(read(4, both), Some(Front));
    assert_eq!(read(5, json!({})), Some(Pace));
    assert_eq!(
        read(5, json!({"picker_markers":[on, off, off, off]})),
        Some(Pace)
    );
    assert_eq!(
        read(5, json!({"picker_markers_5":[on, on, off, off, off]})),
        None
    );
}

#[test]
fn active_main_bar_uses_slot_count_and_ocr_labels() {
    for n in [4, 5] {
        for &s in &STYLES[..n] {
            let page = view(n, s);
            assert!(
                matches!(observe(&page), Some(ObservedPaddock::PaddockView {
                current_style, .. }) if current_style == s),
                "{n} {s:?}"
            );
        }
    }
    let mut page = view(5, Runaway);
    page.1.retain(|b| b.text == "更改战术");
    page.1.push(label("大逃", 333, 340, 20));
    assert!(matches!(
        observe(&page),
        Some(ObservedPaddock::PaddockView {
            current_style: Runaway,
            ..
        })
    ));
    paint(&mut page.0, 299, 328, 20, 26, [255; 4]);
    assert!(observe(&page).is_none());
}

#[test]
fn five_spaced_runner_counts_verify_the_bar_when_names_are_missing() {
    let mut page = view(5, Runaway);
    page.1
        .retain(|b| b.text == "更改战术" || b.text.ends_with('人'));
    for x in [237, 261, 285] {
        page.1.push(label("3人", x, 354, 14));
    }
    assert!(matches!(
        observe(&page),
        Some(ObservedPaddock::PaddockView {
            current_style: Runaway,
            front_runners: Some(1),
            ..
        })
    ));
    page.1.push(label("领跑", 333, 340, 20));
    assert!(
        observe(&page).is_none(),
        "Front label contradicts the fifth count"
    );
}

#[derive(Default)]
struct Device(Mutex<Vec<(i32, i32)>>);

impl DevicePort for Device {
    fn tap_device_px(&self, x: i32, y: i32) -> Result<(), DeviceError> {
        self.0.lock().unwrap().push((x, y));
        Ok(())
    }

    fn swipe_device_px(&self, _: i32, _: i32, _: i32, _: i32, _: u32) -> Result<(), DeviceError> {
        unreachable!()
    }

    fn press_key(&self, _: i32) -> Result<(), DeviceError> {
        unreachable!()
    }

    fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            backend: "test".into(),
            instance_index: 0,
            display_id: 0,
            dll_path: None,
            dll_sha256: None,
        }
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }
}

struct Replay {
    service: EngineService,
    device: Arc<Device>,
    journal: Journal,
}

struct Journal(std::path::PathBuf);

impl Drop for Journal {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Replay {
    fn new(single: Option<RunningStyle>) -> Self {
        let mut cfg = AppConfig {
            ..Default::default()
        };
        cfg.races.preferred_style = Runaway;
        cfg.races.single_front_style = single;
        let service = EngineService::new(cfg);
        let device = Arc::new(Device::default());
        let path = std::env::current_exe().unwrap().with_file_name(format!(
            "paddock-{}-{:?}.jsonl",
            std::process::id(),
            std::thread::current().id()
        ));
        service.attach_device(device.clone(), &path).unwrap();
        let region = AnchoredRegion {
            corners: [0., 0., 1., 0.095],
            zone: AnchorZone::Scale,
        };
        for scene in [
            SceneId::RaceEntry,
            SceneId::RaceResult,
            SceneId::AlarmPrompt,
        ] {
            service
                .register_vision_reference(scene, region, &frame(scene), &mapper())
                .unwrap();
        }
        service.set_input_lease(InputLease::Auto);
        service
            .try_set_run_status(SessionRunStatus::Running)
            .unwrap();
        Self {
            service,
            device,
            journal: Journal(path),
        }
    }

    fn step(
        &self,
        id: u64,
        (mut f, boxes): Screen,
        nav: Option<PaddockNavigation>,
        tap: Option<(i32, i32)>,
    ) {
        f.frame_id = id;
        f.captured_at_ms = id * 100;
        self.service
            .set_frame_observer(Some(Arc::new(move |f, m, _, scene| {
                let paddock = (scene == SceneId::RaceEntry)
                    .then(|| observe_paddock(f, m, &boxes, None).unwrap());
                ObservedControls {
                    hud_turn: Some(VisionTurnObservation {
                        turn: Some(25),
                        ..Default::default()
                    }),
                    paddock,
                    paddock_navigation: nav,
                    ..Default::default()
                }
            })));
        self.service
            .step_observed_frame(&f, &mapper(), true, f.captured_at_ms);
        let taps = std::mem::take(&mut *self.device.0.lock().unwrap());
        assert_eq!(
            taps,
            tap.as_slice(),
            "frame {id}: {:?}",
            self.service.snapshot().latest_flow_intent
        );
        assert_eq!(std::fs::metadata(&self.journal.0).unwrap().len(), 0);
    }
}

const OPEN: Option<(i32, i32)> = Some((280, 374));
const CONFIRM: Option<(i32, i32)> = Some((260, 450));
const RESULTS: Option<PaddockNavigation> = Some(ViewResults((80, 550)));
const GO: Option<PaddockNavigation> = Some(GoToRace((260, 550)));

#[test]
fn pre_unlock_front_is_verified_and_race_retry_rechecks_availability() {
    let r = Replay::new(None);
    r.step(1, view(4, Pace), RESULTS, OPEN);
    r.step(2, picker(4, &[Pace]), None, Some((300, 370)));
    r.step(3, picker(4, &[Front]), None, CONFIRM);
    r.step(4, view(4, Front), None, None);
    r.step(5, view(4, Front), RESULTS, Some((80, 550)));
    r.step(6, (frame(SceneId::RaceResult), vec![]), None, None);
    r.step(7, (frame(SceneId::AlarmPrompt), vec![]), None, None);
    r.step(8, view(5, Front), GO, OPEN);
    r.step(9, picker(5, &[Front]), None, Some((300, 370)));
}

#[test]
fn five_button_confirm_requires_fresh_selection_and_matching_main_readback() {
    let r = Replay::new(None);
    r.step(1, view(5, Front), GO, OPEN);
    r.step(2, picker(5, &[Front]), None, Some((300, 370)));
    r.step(2, picker(5, &[Runaway]), None, None);
    r.step(3, picker(5, &[Runaway, Front]), None, None);
    r.step(4, picker(5, &[Runaway]), None, CONFIRM);
    r.step(4, view(5, Runaway), GO, None);
    r.step(5, picker(5, &[Runaway]), None, None);
    r.step(6, view(5, Front), RESULTS, OPEN);
    r.step(7, view(5, Front), GO, None);
    r.step(8, view(5, Runaway), GO, Some((260, 550)));
}

#[test]
fn handoff_invalidates_both_pending_target_and_pre_unlock_fallback() {
    let r = Replay::new(None);
    r.step(1, picker(4, &[Front]), None, CONFIRM);
    r.service.set_input_lease(InputLease::HudReadOnly);
    r.step(2, view(4, Front), GO, None);
    r.service.set_input_lease(InputLease::Auto);
    r.step(3, view(5, Front), GO, OPEN);
    r.step(4, picker(5, &[Runaway]), None, CONFIRM);
    r.step(5, view(5, Runaway), RESULTS, Some((80, 550)));
}

#[test]
fn only_runaway_counts_as_a_single_front_runner() {
    let r = Replay::new(Some(Pace));
    r.step(1, view(5, Runaway), GO, OPEN);
    r.step(2, picker(5, &[Runaway]), None, Some((180, 370)));
    r.step(3, picker(5, &[Pace]), None, CONFIRM);
    r.step(4, view(5, Pace), GO, Some((260, 550)));
}

#[test]
fn sparse_runaway_bar_cannot_authorize_front_without_picker_geometry() {
    let r = Replay::new(None);
    let mut cfg = r.service.config_snapshot();
    cfg.races.preferred_style = Front;
    r.service.update_config(cfg).unwrap();
    let sparse = |active| {
        let mut page = view(5, active);
        page.1.retain(|b| b.text == "更改战术" || b.text.ends_with('人'));
        assert_eq!(page.1.len(), 3);
        assert!(matches!(observe(&page), Some(ObservedPaddock::PaddockView {
            current_style: RunningStyle::Auto, front_runners: None, ..
        })));
        page
    };
    r.step(1, sparse(Runaway), GO, OPEN);
    r.step(2, picker(5, &[Runaway]), None, Some((240, 370)));
    r.step(3, picker(5, &[Front]), None, CONFIRM);
    r.step(4, sparse(Runaway), GO, OPEN);
    r.step(5, picker(5, &[Front]), None, CONFIRM);
    r.step(6, sparse(Front), GO, Some((260, 550)));
}
