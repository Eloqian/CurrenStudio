//! Desktop discovery and post-OCR startup attachment for breeding skill data and U.A.F. ONNX models.

use std::path::{Path, PathBuf};

use tracing::warn;
use uma_engine::{
    EngineService,
    UafOnnxProvider, load_uaf_solver,
};

use crate::preflight::PreflightReport;

/// Attaches verified Skill AI models and optional U.A.F. ONNX solver(s) strictly AFTER
/// `EngineService::attach_runtime_resources` (so `OcrEngine::load` has already initialized shared ORT).
pub(crate) fn attach_runtime_ai_models(engine: &EngineService, report: &mut PreflightReport) {
    let ort_dll = crate::preflight::runtime_library(report);
    if let Some(dir) = report.resolved_paths.get("skill_models").map(PathBuf::from) {
        if let Err(err) = engine.load_and_attach_skill_models(&dir) {
            warn!("Skipped Skill AI models after preflight ({}): {err}", dir.display());
        }
    } else {
        engine.attach_skill_models(None);
    }

    let choice = engine.config_snapshot().scenario_extras.uaf_search();
    let solver = report.resolved_paths.get("skill_models").map(|models|
        load_uaf_solver(Path::new(models), choice, ort_dll.as_deref(), UafOnnxProvider::Cpu));
    report.uaf_model_found = solver.as_ref().is_some_and(|solver| solver.has_model());
    if solver.is_some() && !report.uaf_model_found {
        report.missing_hints.push("uaf_solver_model_unattached".into());
    }
    engine.attach_uaf_solver(solver);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use uma_engine::BREEDER_PRIORS_FILE;

    use crate::preflight::{SearchRoots, run_preflight_with_roots};

    fn copy_real_models(dst: &Path) {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models");
        std::fs::create_dir_all(dst).unwrap();
        std::fs::copy(src.join("manifest.json"), dst.join("manifest.json")).unwrap();
        std::fs::copy(src.join(BREEDER_PRIORS_FILE), dst.join(BREEDER_PRIORS_FILE)).unwrap();
    }

    #[test]
    fn preflight_verifies_skill_models_sha256_and_detects_uaf_models() {
        let base = std::env::temp_dir().join(format!("uma_preflight_models_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let models = base.join("resources/models");
        copy_real_models(&models);

        let roots = SearchRoots::new(None, Some(&base), None, None, None);
        let ok_rep = run_preflight_with_roots(true, &roots);
        assert!(ok_rep.skill_models_found);
        assert!(!ok_rep.uaf_model_found);
        assert!(ok_rep.resolved_paths.contains_key("skill_models"));

        // Tamper one byte in the breeding priors -> preflight must reject via SHA-256.
        let onnx = models.join(BREEDER_PRIORS_FILE);
        let orig = std::fs::read(&onnx).unwrap();
        let mut tampered = orig.clone();
        tampered[0] ^= 0xFF;
        std::fs::write(&onnx, &tampered).unwrap();
        let bad_rep = run_preflight_with_roots(true, &roots);
        assert!(!bad_rep.skill_models_found);
        assert!(!bad_rep.resolved_paths.contains_key("skill_models"));
        std::fs::write(&onnx, &orig).unwrap();

        // Inject CRLF into the breeding priors -> raw LF-byte SHA-256 must fail closed.
        let meta = models.join(BREEDER_PRIORS_FILE);
        let meta_orig = std::fs::read_to_string(&meta).unwrap();
        std::fs::write(&meta, format!("{meta_orig}\r\n")).unwrap();
        let crlf_rep = run_preflight_with_roots(true, &roots);
        assert!(!crlf_rep.skill_models_found);
        std::fs::write(&meta, &meta_orig).unwrap();

        let mut report = run_preflight_with_roots(true, &roots);
        assert_eq!(Path::new(&report.resolved_paths["uaf_model"]), models.join(uma_engine::UAF_MODEL_FILENAME));
        super::attach_runtime_ai_models(&uma_engine::EngineService::new(Default::default()), &mut report);
        assert!(!report.uaf_model_found);
        assert!(report.missing_hints.iter().any(|hint| hint == "uaf_solver_model_unattached"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
