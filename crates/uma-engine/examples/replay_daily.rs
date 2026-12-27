//! Read-only calibration. Accept a JSON line of task settings and local PNG
//! paths on stdin. Each captured frame can specify its actual timestamp,
//! stability and dispatched tap. A plain path is a synthetic settled frame.
//! No device is attached and no live input can be sent.
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead},
    path::{Path, PathBuf},
};
use uma_core::{AppConfig, SceneId, ViewportMapper};
use uma_engine::{
    DailyRunner, DefaultFrameObserver, EngineService, RuntimeResourcePaths, daily_flow::DailyControls,
};
use uma_vision::OcrEngine;

fn main() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(replay)
        .unwrap()
        .join()
        .unwrap();
}

fn replay() {
    let data = PathBuf::from(env::var_os("CURREN_DATA_DIR").expect("set CURREN_DATA_DIR"));
    let dll = data.join("sidecars/onnxruntime.dll");
    let models = data.join("ocr");
    let mut ocr = OcrEngine::load(&dll, &models).unwrap();
    let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let mut cfg = AppConfig::default();
        let mut tasks = serde_json::to_value(&cfg.daily).unwrap();
        for value in tasks.as_object_mut().unwrap().values_mut() {
            if value.is_boolean() {
                *value = json!(false);
            }
        }
        tasks[request["task"].as_str().unwrap()] = json!(true);
        if let Some(options) = request["options"].as_object() {
            for (k, v) in options {
                tasks[k] = v.clone();
            }
        }
        cfg.daily = serde_json::from_value(tasks).unwrap();
        let mut runner = DailyRunner::with_parity(&cfg.daily, &cfg.parity.daily);
        let engine = EngineService::new(cfg);
        engine.attach_runtime_resources(RuntimeResourcePaths {
            ort_dll: Some(dll.clone()),
            ocr_models: Some(models.clone())
        });
        engine.load_vision_references_from_dir(&refs).unwrap();
        let layout = DefaultFrameObserver::load_layouts_from_dir(&refs).unwrap();
        let supported = runner
            .active_task()
            .is_some_and(|k| layout.daily_layout_available(k));
        let observe = layout.attach(&engine);
        engine.start_daily_suite(None).unwrap();
        let mut previous = 0;
        for (i, item) in request["frames"].as_array().unwrap().iter().enumerate() {
            let path = Path::new(item.as_str().or_else(|| item["path"].as_str()).unwrap());
            let mut f = uma_device::load_frame_png(path).unwrap();
            f.frame_id = i as u64 + 1;
            let synthetic = item.is_string();
            f.captured_at_ms = if synthetic {
                f.frame_id * 1100
            } else {
                item["ms"].as_u64().unwrap()
            };
            let stable = synthetic || item["stable"] == true;
            assert!(f.captured_at_ms >= previous);
            previous = f.captured_at_ms;
            let mapper = ViewportMapper::detect_from_rgba(f.width, f.height, &f.bytes).unwrap();
            let scene = if stable {
                engine.recognize_frame(&f, &mapper)
            } else {
                SceneId::Unknown
            };
            let c = observe(&f, &mapper, stable, scene);
            let daily = c.daily.as_ref();
            let act = daily.map(|d| {
                runner.decide_at(
                    f.captured_at_ms,
                    &d.as_borrowed(),
                    &DailyControls {
                        choices: c.daily_choices.as_deref(),
                        next_page: c.next_daily_page,
                    },
                    &c.parity,
                )
            });
            let matched = matches!(&act, Some(uma_core::ActionIntent::Tap { x, y, .. })
                if item["dispatched"] == json!([x, y]));
            let advance = matched || (synthetic && request["dispatch"] == true);
            if let Some(intent) = act.as_ref()
                && advance
            {
                runner.note_dispatched(intent);
            }
            let mut result = json!({
                "file":path.file_name().unwrap().to_string_lossy(),"supported":supported,
                "ms":f.captured_at_ms,"stable":stable,"synthetic":synthetic,"matched":matched,
                "scene":scene,"known":scene != SceneId::Unknown,"intent":act,
                "progress":runner.progress(),"obs":format!("{daily:?}"),
                "choices":format!("{:?}",c.daily_choices),
            });
            if request["ocr"] == true {
                result["ocr"] = Value::Array(
                    ocr.recognize(&f)
                        .unwrap()
                        .into_iter()
                        .map(|b| {
                            let r = b.rect_px;
                            json!([b.text, r.x, r.y, r.width, r.height, b.confidence])
                        })
                        .collect(),
                );
            }
            println!("{result}");
        }
    }
}
