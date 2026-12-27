use super::{harness::*, renderer::*, world::*};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
use uma_core::{SceneId::*, *};
use uma_engine::*;
use uma_vision::*;

#[derive(Debug)]
struct Readout {
    energy: f32,
    mood: u8,
    button: usize,
    selected_row: usize,
}

fn observe(frame: &Frame, m: &ViewportMapper) -> Option<(Readout, (i32, i32))> {
    let values = hud().observe_frame(frame, m, None, 0.95).ok()?.turn;
    let buttons: Vec<_> = (0..3)
        .filter_map(|i| probe_button(frame, m, &button(i), &[], 0.95).map(|b| (i, b)))
        .collect();
    let [(index, hit)] = buttons.as_slice() else {
        return None;
    };
    let rows = scan_rows(frame, m, &[row(0), row(1), row(2)], &[], 0.95);
    let marked: Vec<_> = rows
        .iter()
        .filter(|r| r.is_selected == Some(true))
        .collect();
    let [selection] = marked.as_slice() else {
        return None;
    };
    Some((
        Readout {
            energy: values.vital_pct?,
            mood: values.mood?,
            button: *index,
            selected_row: selection.row_index,
        },
        (hit.tap_center.0 as i32, hit.tap_center.1 as i32),
    ))
}

pub fn run(size: Size) -> Counts {
    let dir = Scratch::new();
    let world = Arc::new(VirtualUmaWorld::new(
        size,
        Home,
        &[("energy", 40), ("page", 1)],
    ));
    let service = EngineService::new(AppConfig::default());
    service.switch_source(StateSource::Vision);
    let reference = ViewportMapper::from_size(720, 1280).unwrap();
    for scene in [Home, Outing] {
        // Reference artwork uses different HUD values and a fixed independent resolution.
        service
            .register_vision_reference(
                scene,
                banner(),
                &render(&reference, scene, 95, 1, 0),
                &reference,
            )
            .unwrap();
    }
    let mut blank = world.capture_frame().unwrap();
    blank.bytes = vec![255; blank.bytes.len()].into();
    assert!(observe(&blank, &world.mapper).is_none());
    assert_eq!(service.recognize_frame(&blank, &world.mapper), Unknown);
    let (send, receive) = mpsc::channel();
    service.set_frame_observer(Some(Arc::new(move |frame, m, stable, scene| {
        let mut controls = ObservedControls::default();
        if stable && let Some((read, target)) = observe(frame, m) {
            if scene == Home
                && read.mood == 4
                && read.selected_row == read.button
                && read.energy >= 39.
            {
                controls.continue_button = Some(target);
            }
            let _ = send.send((scene, read));
        }
        controls
    })));
    let point = world.point(1);
    world.state().encounter = Some(Encounter {
        hit: Gesture::Tap(point),
        next: Outing,
        navigation: Some(vec![("energy", 20), ("mood", 1), ("page", 1)]),
    });
    service
        .attach_device(world.clone(), &dir.0.join("vision-journal"))
        .unwrap();
    service.set_run_status(SessionRunStatus::Running);
    service.start_capture_with_device(0, world.clone());
    let receive_scene = |wanted| {
        let (scene, read) = receive
            .recv_timeout(Duration::from_secs(50))
            .expect("settled pixel observation");
        assert_eq!(scene, wanted);
        read
    };
    let before = receive_scene(Home);
    let after = receive_scene(Outing);
    service.disconnect_capture();
    assert!((before.energy - 40.).abs() < 0.5 && (after.energy - 60.).abs() < 0.5);
    assert_eq!((before.mood, before.button, before.selected_row), (4, 1, 1));
    assert_eq!((after.mood, after.button, after.selected_row), (5, 2, 2));
    assert_eq!(
        world.state().trace,
        [RecordedInput {
            scene: Home,
            turn: 1,
            gesture: Gesture::Tap(point)
        }]
    );
    let snapshot = service.snapshot();
    assert_eq!(snapshot.capture.last_scene, Outing);
    assert_eq!((snapshot.capture.width, snapshot.capture.height), size);
    Counts {
        steps: 2,
        gestures: world.state().trace.len(),
    }
}
