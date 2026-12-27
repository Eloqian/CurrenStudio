//! Standalone environment preflight (WebView2, MSVC CRT, non-admin user, PMv2 DPI, sidecars).

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use serde::{Deserialize, Serialize};

mod crt;
mod roots;
pub(crate) use roots::SearchRoots;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub elevated_admin: bool,
    pub dpi_pmv2_enabled: bool,
    pub webview2_detected: bool,
    pub webview2_version: Option<String>,
    /// The Visual C++ runtime is there and new enough.
    pub msvc_crt_loadable: bool,
    pub game_data_found: bool,
    pub ort_dll_found: bool,
    /// Text recognition runs. Like the game data and the network, its files alone do not count.
    pub ocr_models_found: bool,
    pub scene_signatures_found: bool,
    pub support_signatures_found: bool,
    #[serde(default)]
    pub skill_models_found: bool,
    #[serde(default)]
    pub uaf_model_found: bool,
    pub resolved_paths: BTreeMap<String, String>,
    #[serde(default)]
    pub missing_hints: Vec<String>,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process_handle: *mut c_void,
        desired_access: u32,
        token_handle: *mut *mut c_void,
    ) -> i32;
    fn GetTokenInformation(
        token_handle: *mut c_void,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

fn is_process_elevated() -> bool {
    #[cfg(windows)]
    {
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;
        let mut token: *mut c_void = null_mut();
        // SAFETY: Opens current process token read-only to check TokenElevation DWORD.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) == 0 {
                return false;
            }
            let mut elevated: u32 = 0;
            let mut returned: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TOKEN_ELEVATION_CLASS,
                (&raw mut elevated).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
                &raw mut returned,
            );
            CloseHandle(token);
            ok != 0 && elevated != 0
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn user_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("CurrenStudio"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|p| p.join("curren-studio"))
    }
}

pub fn find_first_path_in(bases: &[PathBuf], rel_candidates: &[&str]) -> Option<PathBuf> {
    for base in bases {
        for rel in rel_candidates {
            let p = base.join(rel);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

#[path = "preflight_paths.rs"]
mod paths;

pub fn run_preflight(dpi_pmv2_enabled: bool) -> PreflightReport {
    run_preflight_with_roots(
        dpi_pmv2_enabled,
        &SearchRoots::discover(),
    )
}

pub(crate) fn run_preflight_with_roots(
    dpi_pmv2_enabled: bool,
    roots: &SearchRoots,
) -> PreflightReport {
    let bases = &roots.data;
    // Asks Microsoft's loader, which also finds a runtime installed for this user only.
    let webview2_version = tauri::webview_version().ok();
    let msvc_crt_loadable = crt::usable();

    let ort_dll = roots.native_file(&["onnxruntime.dll", "libonnxruntime.so"]);
    let ocr_models = find_first_path_in(bases, &["ocr", "data/ocr", "resources/ocr"]);
    let skill_models = roots.packaged("models")
        .filter(|dir| uma_engine::verify_skill_models_dir(dir).is_ok());
    let uaf_model = skill_models.as_ref().map(|dir| dir.join(uma_engine::UAF_MODEL_FILENAME));
    let vision_refs = paths::find_verified_vision_refs_in(bases);
    let scene_signatures = vision_refs.as_ref().map(|d| d.join("scene_signatures.json"));
    let support_signatures = vision_refs.as_ref().map(|d| d.join("support_signatures.json"));

    let game_data = roots.packaged("game_data");

    let mut resolved_paths = BTreeMap::new();
    for (key, maybe) in [
        ("game_data", &game_data),
        ("ort_dll", &ort_dll),
        ("ocr_models", &ocr_models),
        ("skill_models", &skill_models),
        ("uaf_model", &uaf_model),
        ("vision_refs", &vision_refs),
        ("scene_signatures", &scene_signatures),
        ("support_signatures", &support_signatures),
    ] {
        if let Some(p) = maybe {
            resolved_paths.insert(key.to_string(), p.display().to_string());
        }
    }
    let missing_hints = [
        (ort_dll.is_none(), "ort_missing"),
        (ocr_models.is_none(), "ocr_models_missing"),
        (game_data.is_none(), "game_data_missing"),
        (scene_signatures.is_none(), "scene_signatures_missing"),
        (support_signatures.is_none(), "support_signatures_missing"),
        (skill_models.is_none(), "skill_data_missing"),
        (uaf_model.is_none(), "uaf_solver_model_unattached"),
    ].into_iter().filter(|(missing, _)| *missing).map(|(_, code)| code.to_string()).collect();

    PreflightReport {
        elevated_admin: is_process_elevated(),
        dpi_pmv2_enabled,
        webview2_detected: webview2_version.is_some(),
        webview2_version,
        msvc_crt_loadable,
        game_data_found: false,
        ort_dll_found: ort_dll.is_some(),
        ocr_models_found: false,
        skill_models_found: skill_models.is_some(),
        uaf_model_found: false,
        scene_signatures_found: scene_signatures.is_some(),
        support_signatures_found: support_signatures.is_some(),
        resolved_paths,
        missing_hints,
    }
}

/// ONNX Runtime, unless loading it could end the program.
pub(crate) fn runtime_library(report: &PreflightReport) -> Option<PathBuf> {
    report.resolved_paths.get("ort_dll").filter(|_| report.msvc_crt_loadable).map(PathBuf::from)
}

/// Complete both the desktop and diagnostic preflight against the same engine.
pub fn attach_resources(engine: &uma_engine::EngineService, report: &mut PreflightReport) {
    if let Some(dir) = report.resolved_paths.get("game_data") {
        match engine.load_game_data(Path::new(dir)) {
            Ok(()) => report.game_data_found = true,
            Err(error) => {
                tracing::warn!(%error, "Invalid bundled game data");
                report.missing_hints.push("game_data_invalid".into());
            }
        }
    }
    if !report.msvc_crt_loadable {
        report.missing_hints.push("msvc_crt_missing_or_old".into());
    }
    engine.attach_runtime_resources(uma_engine::RuntimeResourcePaths {
        ort_dll: runtime_library(report),
        ocr_models: report.resolved_paths.get("ocr_models").map(PathBuf::from),
    });
    report.ocr_models_found = engine.snapshot().sidecars_ready.ocr_engine;
    if !report.ocr_models_found {
        report.missing_hints.push(uma_engine::TEXT_RECOGNITION_MISSING.into());
    }
    crate::model_bootstrap::attach_runtime_ai_models(engine, report);
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_engine::EngineService;

    #[test]
    fn preflight_reports_distinct_missing_components() {
        let roots = SearchRoots::new(None, None, None, None, None);
        let report = run_preflight_with_roots(true, &roots);
        assert_eq!(report.missing_hints, [
            "ort_missing", "ocr_models_missing", "game_data_missing", "scene_signatures_missing",
            "support_signatures_missing", "skill_data_missing", "uaf_solver_model_unattached",
        ]);
    }

    #[test]
    fn preflight_detects_runtime_dependencies_on_host() {
        let rep = run_preflight(true);
        assert!(rep.msvc_crt_loadable);
        assert!(rep.dpi_pmv2_enabled);
    }

    #[test]
    fn game_data_is_ready_only_after_all_members_load() {
        let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let roots = SearchRoots::new(None, Some(&package), None, None, None);
        let mut rep = run_preflight_with_roots(true, &roots);
        let engine = EngineService::new(Default::default());
        attach_resources(&engine, &mut rep);
        assert!(rep.game_data_found && engine.snapshot().sidecars_ready.game_catalog);
        assert!(!rep.missing_hints.iter().any(|hint| hint.starts_with("game_data_")));

        let tmp = std::env::temp_dir().join(format!("invalid-game-data-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("resources/game_data")).unwrap();
        let roots = SearchRoots::new(None, Some(&tmp), None, None, None);
        let mut rep = run_preflight_with_roots(true, &roots);
        let engine = EngineService::new(Default::default());
        attach_resources(&engine, &mut rep);
        assert!(!rep.game_data_found && !engine.snapshot().sidecars_ready.game_catalog);
        assert!(!rep.ocr_models_found && rep.missing_hints.iter().any(|hint| hint == uma_engine::TEXT_RECOGNITION_MISSING));
        assert!(rep.missing_hints.iter().any(|hint| hint == "game_data_invalid"));
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
