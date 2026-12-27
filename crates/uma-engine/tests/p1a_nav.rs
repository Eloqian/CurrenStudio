use std::sync::{Arc, Mutex};
use uma_core::{
    AnchorZone, AppConfig, DeviceError, DeviceInfo, DevicePort, Frame, InputLease, PixelFormat, SceneId, StageRect, ViewportMapper,
};
use uma_engine::{AnchoredRegion, EngineService, ObservedControls, SessionRunStatus};
use uma_vision::OcrTextBox;

#[derive(Default)]
struct Recorder(Mutex<Vec<(i32, i32)>>);

impl DevicePort for Recorder {
    fn device_info(&self) -> DeviceInfo {
        unreachable!()
    }

    fn capture_frame(&self) -> Result<Frame, DeviceError> {
        unreachable!()
    }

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
}

#[test]
fn prep_scenario_confirm_ripple_does_not_repeat_dispatch() {
    let service = EngineService::new(AppConfig {
        ..Default::default()
    });
    let recorder = Arc::new(Recorder::default());
    let journal = std::env::current_exe()
        .unwrap()
        .with_extension(format!("{}.ledger", std::process::id()));
    service.attach_device(recorder.clone(), &journal).unwrap();
    service.set_input_lease(InputLease::Auto);
    service.set_run_status(SessionRunStatus::Running);
    let mapper = ViewportMapper::from_size(180, 320).unwrap();
    let mut frame = Frame {
        frame_id: 1,
        captured_at_ms: 1000,
        width: 180,
        height: 320,
        format: PixelFormat::Rgba8,
        bytes: vec![255; 180 * 320 * 4].into(),
    };
    for (i, px) in Arc::make_mut(&mut frame.bytes)
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .take(180 * 120)
        .enumerate()
    {
        px[..3].fill(((i * 37 + i / 180) % 251) as u8);
    }
    service
        .register_vision_reference(
            SceneId::PrepScenario,
            AnchoredRegion {
                zone: AnchorZone::Scale,
                corners: [0.0, 0.0, 1.0, 0.35],
            },
            &frame,
            &mapper,
        )
        .unwrap();
    service.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        continue_button: Some((126, 286)),
        prep_ocr_boxes: vec![OcrTextBox {
            text: "U.A.F".into(),
            confidence: 0.98,
            rect_px: StageRect {
                x: 75,
                y: 55,
                width: 30,
                height: 10,
            },
        }],
        ..Default::default()
    })));
    for (ms, stable, expected) in [
        (1000, true, 1),
        (1250, true, 1),
        (1500, true, 1),
        (1750, true, 1),
        (2199, true, 1),
        (2200, false, 1),
        (2600, true, 2),
    ] {
        frame.captured_at_ms = ms;
        let red = if frame.frame_id.is_multiple_of(2) {
            150
        } else {
            80
        };
        let pixels = Arc::make_mut(&mut frame.bytes);
        for y in 270..302 {
            for x in 110..142 {
                let offset = (180 * y + x) * 4;
                pixels[offset..offset + 3].copy_from_slice(&[red, 220, 30]);
            }
        }
        service.step_observed_frame(&frame, &mapper, stable, ms);
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec![(126, 286); expected],
            "{ms}ms"
        );
        frame.frame_id += 1;
    }
    drop(service);
    std::fs::remove_file(journal).unwrap();
}
