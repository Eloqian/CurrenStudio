//! Live MuMu 12 NX dual-DLL capture probe and optional reversible touch verifier.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use uma_core::{DevicePort, Frame};
use uma_device::{
    MuMuIpcSession, candidate_ipc_dlls, list_mumu_instances, probe_dll, save_frame_png,
};

struct ProbeArgs {
    vm_filter: Option<i32>,
    save_dir: Option<PathBuf>,
    reversible_touch: bool,
}

fn parse_args() -> ProbeArgs {
    let mut args = std::env::args().skip(1);
    let mut out = ProbeArgs {
        vm_filter: None,
        save_dir: None,
        reversible_touch: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vm" => {
                if let Some(v) = args.next() {
                    out.vm_filter = v.parse().ok();
                }
            }
            "--save-dir" => {
                if let Some(v) = args.next() {
                    out.save_dir = Some(PathBuf::from(v));
                }
            }
            "--reversible-touch" => out.reversible_touch = true,
            _ => {}
        }
    }
    out
}

fn fmt_percentile(sorted: &[f64], p: f64) -> String {
    if sorted.is_empty() {
        return "N/A".to_string();
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    format!("{:.2}ms", sorted[idx.min(sorted.len() - 1)])
}

fn mean_abs_rgb_diff(a: &Frame, b: &Frame) -> f64 {
    if a.width != b.width || a.height != b.height || a.bytes.len() != b.bytes.len() {
        return 255.0;
    }
    let mut sum = 0u64;
    let mut n = 0u64;
    for (pa, pb) in a
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.bytes.as_chunks::<4>().0.iter())
        .step_by(8)
    {
        sum += pa[0].abs_diff(pb[0]) as u64;
        sum += pa[1].abs_diff(pb[1]) as u64;
        sum += pa[2].abs_diff(pb[2]) as u64;
        n += 3;
    }
    if n == 0 {
        0.0
    } else {
        sum as f64 / n as f64
    }
}

fn dll_tag(dll: &Path) -> &'static str {
    let text = dll.to_string_lossy();
    if text.contains("nx_main") {
        "nx_main"
    } else if text.contains("nx_device") {
        "nx_device"
    } else {
        "other"
    }
}

fn benchmark_capture(
    dll: &Path,
    root: &Path,
    index: i32,
    save_dir: Option<&Path>,
) -> bool {
    println!("  -> Capturing read-only with {}", dll.display());
    let session = match MuMuIpcSession::connect(dll, root, index, "", 0) {
        Ok(s) => s,
        Err(e) => {
            println!("     connect failed: {e}");
            return false;
        }
    };

    let raw_default_id = session.query_display_id_for("default", 0);
    let raw_uma_id = session.query_display_id_for("com.bilibili.umamusu", 0);
    println!("     get_display_id(\"default\")={raw_default_id}, get_display_id(\"com.bilibili.umamusu\")={raw_uma_id}");

    for _ in 0..5 {
        if let Err(e) = session.capture_rgba_top_down() {
            println!("     warmup failed: {e}");
            return false;
        }
    }

    let mut sdk_times = Vec::with_capacity(30);
    let mut flip_times = Vec::with_capacity(30);
    let mut total_times = Vec::with_capacity(30);
    let mut last_sample = None;

    for i in 0..30 {
        match session.capture_rgba_top_down() {
            Ok(sample) => {
                sdk_times.push(sample.sdk_ms);
                flip_times.push(sample.flip_ms);
                total_times.push(sample.total_ms);
                if i == 29 {
                    last_sample = Some(sample);
                }
            }
            Err(e) => {
                println!("     capture #{i} failed: {e}");
                return false;
            }
        }
    }

    let Some(sample) = last_sample else {
        return false;
    };
    let mut h = Sha256::new();
    h.update(&sample.frame.bytes);
    let last_hash = hex::encode(h.finalize());
    let non_black = sample
        .frame
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(97)
        .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
        .count();

    if let Some(dir) = save_dir {
        let out_path = dir.join(format!("vm{index}_{}.png", dll_tag(dll)));
        if let Err(e) = save_frame_png(&out_path, &sample.frame) {
            println!("     save_frame_png warning: {e}");
        } else {
            println!("     saved {}", out_path.display());
        }
    }

    sdk_times.sort_by(|a, b| a.total_cmp(b));
    flip_times.sort_by(|a, b| a.total_cmp(b));
    total_times.sort_by(|a, b| a.total_cmp(b));
    println!(
        "     OK: display_id={}, {}x{}, sdk P50={} P95={} | flip P50={} P95={} | total P50={} P95={} | nonblack={} sha256={:.16}",
        sample.display_id,
        sample.frame.width,
        sample.frame.height,
        fmt_percentile(&sdk_times, 0.50),
        fmt_percentile(&sdk_times, 0.95),
        fmt_percentile(&flip_times, 0.50),
        fmt_percentile(&flip_times, 0.95),
        fmt_percentile(&total_times, 0.50),
        fmt_percentile(&total_times, 0.95),
        non_black,
        last_hash,
    );
    true
}

fn wait_settled_baseline(session: &MuMuIpcSession) -> Result<Frame, String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut prev = session
        .capture_rgba_top_down()
        .map_err(|e| e.to_string())?
        .frame;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(80));
        let curr = session
            .capture_rgba_top_down()
            .map_err(|e| e.to_string())?
            .frame;
        if mean_abs_rgb_diff(&prev, &curr) < 1.5 {
            return Ok(curr);
        }
        prev = curr;
    }
    Ok(prev)
}

fn poll_until_diff(
    session: &MuMuIpcSession,
    baseline: &Frame,
    timeout: Duration,
    want_above: Option<f64>,
    want_below: Option<f64>,
) -> Result<(Option<f64>, f64, Frame), String> {
    let start = Instant::now();
    let mut peak = 0.0f64;
    let mut last_frame = session
        .capture_rgba_top_down()
        .map_err(|e| e.to_string())?
        .frame;
    loop {
        let diff = mean_abs_rgb_diff(baseline, &last_frame);
        peak = peak.max(diff);
        let matched = want_above.is_some_and(|t| diff > t) || want_below.is_some_and(|t| diff < t);
        if matched {
            return Ok((Some(start.elapsed().as_secs_f64() * 1000.0), peak, last_frame));
        }
        if start.elapsed() >= timeout {
            return Ok((None, peak, last_frame));
        }
        std::thread::sleep(Duration::from_millis(12));
        last_frame = session
            .capture_rgba_top_down()
            .map_err(|e| e.to_string())?
            .frame;
    }
}

fn run_reversible_touch_test(dll: &Path, root: &Path, index: i32, save_dir: Option<&Path>) {
    println!("\n=== Reversible Touch Verification on VM {index} ({}) ===", dll.display());
    let session = match MuMuIpcSession::connect(dll, root, index, "", 0) {
        Ok(s) => s,
        Err(e) => {
            println!("  connect failed: {e}");
            return;
        }
    };
    let baseline = match wait_settled_baseline(&session) {
        Ok(f) => f,
        Err(e) => {
            println!("  baseline capture failed: {e}");
            return;
        }
    };
    let w = baseline.width as i32;
    let h = baseline.height as i32;
    println!("  Baseline settled: {w}x{h}");
    if let Some(dir) = save_dir {
        let _ = save_frame_png(&dir.join(format!("vm{index}_before.png")), &baseline);
    }

    let mut swipe_submits = Vec::new();
    let mut open_confirms = Vec::new();
    let mut tap_downs = Vec::new();
    let mut tap_ups = Vec::new();
    let mut revert_confirms = Vec::new();
    let mut failed_cycles = 0usize;

    for cycle in 1..=3 {
        let t_sw = Instant::now();
        if let Err(e) = session.swipe_device_px(w / 2, 8, w / 2, h / 3, 160) {
            println!("  Cycle {cycle} swipe open failed: {e}");
            failed_cycles += 1;
            continue;
        }
        let swipe_ms = t_sw.elapsed().as_secs_f64() * 1000.0;
        swipe_submits.push(swipe_ms);

        let (open_ms_opt, peak_diff, _) =
            match poll_until_diff(&session, &baseline, Duration::from_millis(1500), Some(8.0), None)
            {
                Ok(v) => v,
                Err(e) => {
                    println!("  Cycle {cycle} open poll error: {e}");
                    failed_cycles += 1;
                    continue;
                }
            };
        let Some(open_ms) = open_ms_opt else {
            println!("  Cycle {cycle}: open confirm timed out (peak_diff={peak_diff:.2}); aborting cycle without tapping");
            failed_cycles += 1;
            continue;
        };
        open_confirms.push(open_ms);
        std::thread::sleep(Duration::from_millis(180));
        let settled_open = session.capture_rgba_top_down().ok().map(|s| s.frame);
        if cycle == 1
            && let (Some(dir), Some(open_frame)) = (save_dir, settled_open.as_ref())
        {
            let _ = save_frame_png(&dir.join(format!("vm{index}_shade_open.png")), open_frame);
        }

        let tap_timing = match session.tap_device_px_timed(w / 2, h - 36, 20) {
            Ok(t) => t,
            Err(e) => {
                println!("  Cycle {cycle} revert tap failed: {e}");
                failed_cycles += 1;
                continue;
            }
        };
        tap_downs.push(tap_timing.down_ms);
        tap_ups.push(tap_timing.up_ms);

        let (rev_ms_opt, _, mut rev_frame) =
            match poll_until_diff(&session, &baseline, Duration::from_millis(1000), None, Some(6.0))
            {
                Ok(v) => v,
                Err(e) => {
                    println!("  Cycle {cycle} revert poll error: {e}");
                    failed_cycles += 1;
                    continue;
                }
            };
        let mut revert_method = "tap";
        let mut revert_ms = rev_ms_opt;
        if revert_ms.is_none() {
            revert_method = "KEY_BACK";
            let _ = session.press_key(4); // Android KEYCODE_BACK
            if let Ok((kb_ms, _, kb_frame)) =
                poll_until_diff(&session, &baseline, Duration::from_millis(1000), None, Some(6.0))
            {
                revert_ms = kb_ms;
                rev_frame = kb_frame;
            }
        }
        if let Some(ms) = revert_ms {
            revert_confirms.push(ms);
        } else {
            failed_cycles += 1;
        }
        let final_diff = mean_abs_rgb_diff(&baseline, &rev_frame);
        if cycle == 1
            && let Some(dir) = save_dir
        {
            let _ = save_frame_png(&dir.join(format!("vm{index}_reverted.png")), &rev_frame);
        }
        println!(
            "  Cycle {cycle}: swipe_submit={swipe_ms:.2}ms open_confirm={open_ms:.2}ms (peak_diff={peak_diff:.2}) | tap_down={:.2}ms tap_up={:.2}ms | revert={revert_ms:?}ms ({revert_method}) final_diff={final_diff:.2}",
            tap_timing.down_ms, tap_timing.up_ms
        );
        std::thread::sleep(Duration::from_millis(120));
    }

    for v in [
        &mut swipe_submits,
        &mut open_confirms,
        &mut tap_downs,
        &mut tap_ups,
        &mut revert_confirms,
    ] {
        v.sort_by(|a, b| a.total_cmp(b));
    }
    println!(
        "  Summary (failed_cycles={failed_cycles}): tap_sdk_down P50={} P95={} | tap_sdk_up P50={} P95={} | open_confirm P50={} P95={} | revert_confirm P50={} P95={}",
        fmt_percentile(&tap_downs, 0.50),
        fmt_percentile(&tap_downs, 0.95),
        fmt_percentile(&tap_ups, 0.50),
        fmt_percentile(&tap_ups, 0.95),
        fmt_percentile(&open_confirms, 0.50),
        fmt_percentile(&open_confirms, 0.95),
        fmt_percentile(&revert_confirms, 0.50),
        fmt_percentile(&revert_confirms, 0.95),
    );
}

fn main() {
    let args = parse_args();
    let mumu_root = Path::new(r"C:\Program Files\Netease\MuMuPlayer-12.0");
    println!("=== MuMu Root: {} ===", mumu_root.display());

    let dlls = candidate_ipc_dlls(mumu_root);
    println!("Found {} candidate IPC DLL(s):", dlls.len());
    for dll in &dlls {
        match probe_dll(dll) {
            Ok(rep) => println!(
                "  [{}] size={} B | sha256={} | required_ok={} | resolved={}/{}",
                rep.path,
                rep.size_bytes,
                rep.sha256,
                rep.all_required_ok,
                rep.total_resolved,
                rep.symbols.len()
            ),
            Err(e) => println!("  [{}] probe error: {e}", dll.display()),
        }
    }

    println!("\n=== MuMuManager Discovery ===");
    let instances = match list_mumu_instances(mumu_root) {
        Ok(list) => list,
        Err(e) => {
            println!("  Discovery error: {e}");
            return;
        }
    };
    for vm in &instances {
        println!(
            "  index={} name={:?} android={} process_started={} android_started={}",
            vm.index, vm.name, vm.android_version, vm.is_process_started, vm.is_android_started
        );
    }

    let running: Vec<_> = instances
        .iter()
        .filter(|v| v.is_android_started)
        .filter(|v| args.vm_filter.is_none_or(|f| v.index == f))
        .collect();
    if running.is_empty() {
        println!("\nNo matching running MuMu VM detected right now.");
        return;
    }

    println!("\n=== Read-Only Live Capture Benchmark (Zero Input) ===");
    for vm in running {
        println!("VM index={} ({}):", vm.index, vm.name);
        let mut first_ok_dll: Option<&Path> = None;
        for dll in &dlls {
            if benchmark_capture(dll, mumu_root, vm.index, args.save_dir.as_deref())
                && first_ok_dll.is_none()
            {
                first_ok_dll = Some(dll.as_path());
            }
        }
        if args.reversible_touch
            && let Some(dll) = first_ok_dll
        {
            run_reversible_touch_test(dll, mumu_root, vm.index, args.save_dir.as_deref());
        }
    }
}
