use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uma_core::{DeviceError, DevicePort, PixelFormat, ServerRegion};
use uma_device::AdbDeviceSession;

// Build a native fixture so argv and binary stdout exercise the same transport on Windows and Unix.
struct MockAdb {
    dir: PathBuf,
    exe: PathBuf,
}

impl MockAdb {
    fn build() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("uma adb mock {} {nonce} {seq}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join(format!("mock adb{}", env::consts::EXE_SUFFIX));
        let source = dir.join("main.rs");
        fs::write(
            &source,
            r#"
use std::{env, fs, io::Write};
fn main() {
    let path = env::current_exe().unwrap();
    let dir = path.parent().unwrap();
    let args: Vec<_> = env::args().skip(1).collect();
    let mut log = fs::OpenOptions::new().create(true).append(true).open(dir.join("argv")).unwrap();
    writeln!(log, "{}", args.join("|")).unwrap();
    if dir.join("offline").exists() { eprintln!("device offline"); std::process::exit(7); }
    if let Ok(raw) = fs::read_to_string(dir.join("sleep_ms")) {
        std::thread::sleep(std::time::Duration::from_millis(raw.trim().parse().unwrap_or(1500)));
    }
    if args[2..] == ["shell", "dumpsys", "window"] {
        println!("mTopFocusedDisplayId=0\nDisplay: mDisplayId=0\n  init=1x1 320dpi cur=1x1 app=1x1\nmCurrentFocus=Window{{app u0 local.test_game/.Main}}");
    }
    if args.get(2).map(String::as_str) == Some("exec-out") {
        std::io::stdout().write_all(&fs::read(dir.join("screen.png")).unwrap()).unwrap();
    }
}
"#,
        )
        .unwrap();
        let status = Command::new("rustc")
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap();
        assert!(status.success());
        Self { dir, exe }
    }

    fn session(&self, package: &str) -> AdbDeviceSession {
        AdbDeviceSession::new(self.exe.clone(), "mock device:5555".into(), package.into()).unwrap()
    }
}

impl Drop for MockAdb {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn native_process_receives_exact_device_and_lifecycle_arguments() {
    let mock = MockAdb::build();
    let session = mock.session("");
    assert!(matches!(session.tap_device_px(12, 34), Err(DeviceError::PreContactRejected(_))));
    assert!(!mock.dir.join("argv").exists());
    let mut encoder = png::Encoder::new(fs::File::create(mock.dir.join("screen.png")).unwrap(), 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&[0; 4]).unwrap();

    let connected = mock.session("local.test_game").with_app_cloned_index(0);
    let device: &dyn DevicePort = &connected;
    assert_eq!(device.device_info().backend, "adb_fallback");
    let mut expected = Vec::new();
    let mut gesture = |command: &str, send: &dyn Fn() -> Result<(), DeviceError>| {
        assert!(device.capture_frame_with_trust().unwrap().1);
        send().unwrap();
        expected.extend([
            "shell|dumpsys|window".to_owned(),
            "exec-out|screencap|-p".into(),
            "shell|dumpsys|window".into(),
            "shell|dumpsys|window".into(),
            format!("shell|input|-d|0|{command}"),
        ]);
    };
    gesture("tap|12|34", &|| device.tap_device_px(12, 34));
    gesture("swipe|10|20|30|40|239", &|| device.swipe_device_px(10, 20, 30, 40, 239));
    gesture("swipe|14|25|14|25|800", &|| device.long_press_device_px(14, 25, 800));
    gesture("keyevent|4", &|| device.press_key(4));
    for region in [ServerRegion::Cn, ServerRegion::Tw, ServerRegion::Jp] {
        session.launch_game(region).unwrap();
        session.force_stop_game(region).unwrap();
    }
    let custom = mock.session("local.test_game");
    custom.launch_game(ServerRegion::Cn).unwrap();
    custom.force_stop_game(ServerRegion::Jp).unwrap();
    for package in [
        "com.bilibili.umamusu",
        "com.komoe.kmumamusumegp",
        "jp.co.cygames.umamusume",
        "local.test_game",
    ] {
        expected.push(format!(
            "shell|monkey|-p|{package}|-c|android.intent.category.LAUNCHER|1"
        ));
        expected.push(format!("shell|am|force-stop|{package}"));
    }
    let log = fs::read_to_string(mock.dir.join("argv")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        expected
            .iter()
            .map(|s| format!("-s|mock device:5555|{s}"))
            .collect::<Vec<_>>()
    );
    fs::write(mock.dir.join("offline"), []).unwrap();
    assert!(matches!(device.press_key(3), Err(DeviceError::PreContactRejected(_))));
    for err in [
        session.launch_game(ServerRegion::Cn).unwrap_err(),
        device.capture_frame().unwrap_err(),
    ] {
        assert!(
            matches!(err, DeviceError::Io(s) if s.contains("device offline") && s.contains('7'))
        );
    }
}

#[test]
fn screencap_decodes_binary_png_and_rejects_broken_output() {
    let mock = MockAdb::build();
    let session = mock.session("");
    let path = mock.dir.join("screen.png");
    let mut previous_id = 0;
    for (color, raw, rgba) in [
        (png::ColorType::Rgb, vec![10, 13, 26], [10, 13, 26, 255]),
        (
            png::ColorType::GrayscaleAlpha,
            vec![90, 13],
            [90, 90, 90, 13],
        ),
        (png::ColorType::Grayscale, vec![32], [32, 32, 32, 255]),
        (png::ColorType::Rgba, vec![1, 2, 3, 4], [1, 2, 3, 4]),
    ] {
        let mut encoder = png::Encoder::new(fs::File::create(&path).unwrap(), 1, 1);
        encoder.set_color(color);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&raw)
            .unwrap();
        let frame = session.capture_frame().unwrap();
        assert_eq!(
            (frame.width, frame.height, frame.format),
            (1, 1, PixelFormat::Rgba8)
        );
        assert_eq!(frame.bytes.as_ref(), rgba);
        // Concurrent sessions draw from the same global frame sequence.
        assert!(frame.frame_id > previous_id);
        previous_id = frame.frame_id;
        assert!(frame.captured_at_ms > 0);
    }
    let png = fs::read(&path).unwrap();
    let mut zero_width = png.clone();
    zero_width[16..20].fill(0);
    for bad in [&[][..], b"no image", &zero_width, &png[..png.len() - 12]] {
        fs::write(&path, bad).unwrap();
        assert!(matches!(
            session.capture_frame(),
            Err(DeviceError::InvalidInput(_))
        ));
    }
    let log = fs::read_to_string(mock.dir.join("argv")).unwrap();
    assert_eq!(log.lines().count(), 8);
    assert!(
        log.lines()
            .all(|s| s == "-s|mock device:5555|exec-out|screencap|-p")
    );
}

#[test]
fn rejects_missing_paths_directories_blank_serial_and_invalid_remote_package() {
    let exe = env::current_exe().unwrap();
    for (path, serial, package) in [
        (exe.join("missing"), "d", ""),
        (exe.parent().unwrap().into(), "d", ""),
        (exe.clone(), "  ", ""),
        (exe.clone(), "d", "bad;echo"),
        (exe.clone(), "d", "bad..id"),
        (exe, "d\0", "com.example"),
    ] {
        assert!(matches!(
            AdbDeviceSession::new(path, serial.into(), package.into()),
            Err(DeviceError::InvalidInput(_))
        ));
    }
}

#[test]
fn timed_out_adb_command_returns_error_promptly() {
    let mock = MockAdb::build();
    fs::write(mock.dir.join("sleep_ms"), "1500").unwrap();
    let session = mock.session("").with_timeout(Duration::from_millis(200));
    let started = Instant::now();
    let err = session.capture_frame().unwrap_err();
    assert!(matches!(err, DeviceError::Io(ref msg) if msg.contains("timed out")), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(1));
}
