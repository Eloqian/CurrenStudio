use super::*;
use std::sync::Arc;

const OWNER: &str =
    "mTopFocusedDisplayId=0\nDisplay: mDisplayId=0\n  init=1x2 320dpi cur=1x2 app=1x2\n  mCurrentFocus=Window{abc u0 game.one/.Main}";

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&vec![0; (4 * width * height) as usize])
        .unwrap();
    bytes
}

#[derive(Default)]
struct Backend {
    focus: Option<String>,
    after_capture: Option<String>,
    fail_capture: bool,
    dimensions: (u32, u32),
    cancel_on_probe: Option<Arc<AtomicBool>>,
    sent: Vec<String>,
}

impl Backend {
    fn run(&mut self, args: &[&str]) -> Result<Vec<u8>, DeviceError> {
        match args {
            ["shell", "dumpsys", "window"] => {
                if let Some(cancel) = &self.cancel_on_probe {
                    cancel.store(true, Ordering::Release);
                }
                self.focus
                    .as_ref()
                    .map(|s| s.as_bytes().to_vec())
                    .ok_or(DeviceError::NotConnected)
            }
            ["exec-out", "screencap", "-p"] => {
                if self.fail_capture {
                    return Err(DeviceError::NotConnected);
                }
                if let Some(next) = self.after_capture.take() {
                    self.focus = Some(next);
                }
                Ok(png(self.dimensions.0, self.dimensions.1))
            }
            _ => {
                self.sent.push(args.join(" "));
                Ok(Vec::new())
            }
        }
    }
}

fn fixture() -> (AdbDeviceSession, Arc<Mutex<Backend>>) {
    let backend = Arc::new(Mutex::new(Backend {
        focus: Some(OWNER.into()),
        dimensions: (1, 2),
        ..Default::default()
    }));
    let mock = backend.clone();
    let session = AdbDeviceSession {
        command: Box::new(move |args, _| mock.lock().unwrap().run(args)),
        package_name: "game.one".into(),
        surface: Mutex::new(Surface::Preview),
        app_cloned_index: None,
        timeout: Duration::ZERO,
    };
    (session, backend)
}

fn tap(session: &AdbDeviceSession, id: u64) -> Result<(), DeviceError> {
    session.dispatch_frame_input(
        id,
        &ActionIntent::Tap {
            x: 4,
            y: 9,
            reason: String::new(),
        },
        &AtomicBool::new(false),
    )
}

#[test]
fn ambiguous_focus_never_authorizes_capture_or_contact() {
    for invalid in [
        None,
        Some(OWNER.replace("game.one", "game.one.extra")),
        Some(OWNER.replace("u0", "u10")),
        Some(OWNER.replace("abc", "def").replace("Id=0", "Id=3")),
        Some(OWNER.replace("mDisplayId=0", "mDisplayId=2")),
        Some(OWNER.replace("Display: mDisplayId=0", "")),
        Some(OWNER.replace("mTopFocusedDisplayId=0", "")),
        Some(format!("{OWNER}\nmCurrentFocus=null")),
        Some("mTopFocusedDisplayId=0\nmFocusedApp=game.one".into()),
    ] {
        let (session, mock) = fixture();
        let session = session.with_app_cloned_index(0);
        let (owned, trusted) = session.capture_frame_with_trust().unwrap();
        assert!(trusted);
        mock.lock().unwrap().focus = invalid;
        assert!(
            tap(&session, owned.frame_id)
                .unwrap_err()
                .is_definitive_pre_contact()
        );
        let (preview, trusted) = session.capture_frame_with_trust().unwrap();
        assert!(!trusted);
        mock.lock().unwrap().focus = Some(OWNER.into());
        assert!(
            tap(&session, preview.frame_id)
                .unwrap_err()
                .is_definitive_pre_contact()
        );
        assert!(mock.lock().unwrap().sent.is_empty());
    }
}

#[test]
fn same_window_rotation_or_resize_revokes_the_capture_before_contact() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    for size in ["2x1", "2x4"] {
        let id = session.capture_frame().unwrap().frame_id;
        mock.lock().unwrap().focus = Some(OWNER.replace("cur=1x2", &format!("cur={size}")));
        assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
        assert!(!session.capture_frame_with_trust().unwrap().1);
        mock.lock().unwrap().focus = Some(OWNER.into());
        assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
    }
    assert!(mock.lock().unwrap().sent.is_empty());
}

#[test]
fn missing_display_size_requires_a_matching_fresh_png_header() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    mock.lock().unwrap().focus = Some(OWNER.replace("cur=1x2", ""));
    let id = session.capture_frame().unwrap().frame_id;
    mock.lock().unwrap().dimensions = (2, 1);
    assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
    assert!(mock.lock().unwrap().sent.is_empty());
    let id = session.capture_frame().unwrap().frame_id;
    tap(&session, id).unwrap();
}

#[test]
fn focus_change_during_capture_and_errors_revoke_the_previous_frame() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    mock.lock().unwrap().after_capture = Some(OWNER.replace("abc", "def"));
    assert!(!session.capture_frame_with_trust().unwrap().1);
    let id = session.capture_frame().unwrap().frame_id;
    mock.lock().unwrap().fail_capture = true;
    assert!(session.capture_frame().is_err());
    assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
    assert!(
        session
            .press_key(4)
            .unwrap_err()
            .is_definitive_pre_contact()
    );
    assert!(mock.lock().unwrap().sent.is_empty());
}

#[test]
fn only_latest_owned_frame_can_dispatch_once_even_across_reconnects() {
    let first = fixture()
        .0
        .with_app_cloned_index(0)
        .capture_frame()
        .unwrap();
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    let prev = session.capture_frame().unwrap().frame_id;
    let id = session.capture_frame().unwrap().frame_id;
    assert!(first.frame_id < prev && prev < id);
    for stale in [first.frame_id, prev] {
        assert!(
            tap(&session, stale)
                .unwrap_err()
                .is_definitive_pre_contact()
        );
    }
    tap(&session, id).unwrap();
    assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
    assert_eq!(mock.lock().unwrap().sent, ["shell input -d 0 tap 4 9"]);
}

#[test]
fn cancellation_during_probe_rejects_before_input() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    let id = session.capture_frame().unwrap().frame_id;
    let cancelled = Arc::new(AtomicBool::new(false));
    mock.lock().unwrap().cancel_on_probe = Some(cancelled.clone());
    let action = ActionIntent::LongPress {
        x: 1,
        y: 2,
        duration_ms: 300,
        reason: String::new(),
    };
    let err = session
        .dispatch_frame_input(id, &action, &cancelled)
        .unwrap_err();
    assert!(err.is_definitive_pre_contact());
    assert!(cancelled.load(Ordering::Acquire));
    assert!(mock.lock().unwrap().sent.is_empty());
}

#[test]
fn missing_owner_and_unsupported_clones_cannot_act_on_the_primary_install() {
    for (package, clone) in [("", Some(0)), ("game.one", None), ("game.one", Some(1))] {
        let (mut session, mock) = fixture();
        session.package_name = package.into();
        session.app_cloned_index = clone;
        let (frame, trusted) = session.capture_frame_with_trust().unwrap();
        assert!(!trusted);
        assert!(
            tap(&session, frame.frame_id)
                .unwrap_err()
                .is_definitive_pre_contact()
        );
        assert!(session.relaunch_app("game.one").is_err());
        assert!(session.launch_game(ServerRegion::Cn).is_err());
        assert!(session.force_stop_game(ServerRegion::Cn).is_err());
        assert!(mock.lock().unwrap().sent.is_empty());
    }
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    let id = session.capture_frame().unwrap().frame_id;
    assert!(session.relaunch_app("game.two").is_err());
    session.relaunch_app("").unwrap();
    assert!(tap(&session, id).unwrap_err().is_definitive_pre_contact());
    assert_eq!(
        mock.lock().unwrap().sent,
        [
            "shell am force-stop --user 0 game.one",
            "shell am start --user 0 -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -p game.one",
        ]
    );
}

#[test]
fn raw_contacts_also_require_a_verified_capture() {
    let (mut session, mock) = fixture();
    session.package_name.clear();
    session.surface = Mutex::new(Surface::Standalone);
    for result in [
        session.tap_device_px(1, 2),
        session.swipe_device_px(1, 2, 3, 4, 200),
        session.long_press_device_px(1, 2, 400),
        session.press_key(4),
    ] {
        assert!(result.unwrap_err().is_definitive_pre_contact());
    }
    assert!(mock.lock().unwrap().sent.is_empty());
}

#[test]
fn verified_gestures_are_scoped_to_the_captured_display() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    session.capture_frame().unwrap();
    session.swipe_device_px(1, 2, 3, 4, 200).unwrap();
    session.capture_frame().unwrap();
    session.long_press_device_px(1, 2, 400).unwrap();
    session.capture_frame().unwrap();
    session.press_key(4).unwrap();
    assert_eq!(
        mock.lock().unwrap().sent,
        [
            "shell input -d 0 swipe 1 2 3 4 200",
            "shell input -d 0 swipe 1 2 1 2 400",
            "shell input -d 0 keyevent 4",
        ]
    );
}

#[test]
fn close_requires_the_verified_primary_surface_and_rechecks_focus() {
    let (adb, backend) = fixture();
    let mut adb = adb.with_app_cloned_index(2);
    assert!(!adb.capture_frame_with_trust().unwrap().1);
    assert!(adb.verified_close_target().is_none());
    assert!(adb.close_connected_app().is_err());
    adb = adb.with_app_cloned_index(0);
    assert!(adb.verified_close_target().is_none());
    assert!(adb.capture_frame_with_trust().unwrap().1);
    assert_eq!(adb.verified_close_target(), Some((-1, "game.one".into(), 0)));
    backend.lock().unwrap().focus = None;
    assert!(matches!(adb.close_connected_app(), Err(DeviceError::PreContactRejected(_))));
    assert!(backend.lock().unwrap().sent.is_empty());
    backend.lock().unwrap().focus = Some(OWNER.into());
    assert!(adb.capture_frame_with_trust().unwrap().1);
    adb.close_connected_app().unwrap();
    assert!(adb.verified_close_target().is_none());
    assert_eq!(backend.lock().unwrap().sent, ["shell am force-stop --user 0 game.one"]);
}

#[test]
fn controlled_drag_keeps_one_contact_through_the_endpoint_hold() {
    let (session, mock) = fixture();
    let session = session.with_app_cloned_index(0);
    for ms in [299, 300] {
        session.capture_frame().unwrap();
        session.swipe_device_px(10, 100, 30, 20, ms).unwrap();
    }
    let backend = mock.lock().unwrap();
    assert_eq!(backend.sent.len(), 2);
    assert_eq!(backend.sent[0], "shell input -d 0 swipe 10 100 30 20 299");
    let drag = &backend.sent[1];
    assert_eq!(drag.matches("motionevent DOWN").count(), 1);
    assert_eq!(drag.matches("motionevent UP").count(), 1);
    assert!(drag.contains("trap 'input -d 0 motionevent UP $x $y || exit 1' EXIT"));
    assert_eq!(drag.matches("motionevent MOVE").count(), 7);
    assert!(drag.contains("motionevent MOVE 30 20"));
    assert!(drag.ends_with("motionevent MOVE 30 20; x=30; y=20; sleep 0.450"));
}
