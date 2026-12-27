//! Integration tests for Wave 3A runtime AI model loading, fail-closed SHA-256 verification,
//! `SkillPlanSummary` telemetry serialization, polish guards, and ORT init ordering.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use uma_brain::{BreederContext, BreederError, BreederOption, BreederPriors, MissingAptitudePolicy, ObservedAptitudes, PurchaseStep, UafOnnxProvider, UafSolver};
use uma_core::AppConfig;
use uma_engine::{
    EngineService, BREEDER_PRIORS_FILE, SkillPlanSummary,
    load_uaf_solver, sha256_file, verify_optional_model_sha256, verify_skill_models_dir,
};

fn repo_models_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/models")
}

fn copy_models_to(dst: &Path) {
    let src = repo_models_dir();
    let _ = std::fs::remove_dir_all(dst);
    std::fs::create_dir_all(dst).unwrap();
    std::fs::copy(src.join("manifest.json"), dst.join("manifest.json")).unwrap();
    std::fs::copy(src.join(BREEDER_PRIORS_FILE), dst.join(BREEDER_PRIORS_FILE)).unwrap();
}

#[test]
fn skill_models_manifest_verification_and_engine_fail_closed() {
    let real = repo_models_dir();
    verify_skill_models_dir(&real).expect("shipped resources/models must pass SHA-256");

    let engine = EngineService::new(AppConfig::default());
    assert!(!engine.skill_models_loaded());

    // Breeding data loads without ORT.
    engine.load_and_attach_skill_models(&real).unwrap();
    assert!(engine.skill_models_loaded());

    // Tampered manifest/file must fail closed and detach previously attached models.
    let tmp = std::env::temp_dir().join(format!("uma_w3a_tamper_{}", std::process::id()));
    copy_models_to(&tmp);
    let bin = tmp.join(BREEDER_PRIORS_FILE);
    let mut bytes = std::fs::read(&bin).unwrap();
    bytes[16] ^= 0x5A;
    std::fs::write(&bin, &bytes).unwrap();
    assert!(verify_skill_models_dir(&tmp).is_err());
    assert!(engine.load_and_attach_skill_models(&tmp).is_err());
    assert!(!engine.skill_models_loaded());

    // Missing manifest also fails closed.
    copy_models_to(&tmp);
    std::fs::remove_file(tmp.join("manifest.json")).unwrap();
    assert!(verify_skill_models_dir(&tmp).is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn optional_uaf_sha256_sidecar_and_manifest_checks_fail_closed() {
    let tmp = std::env::temp_dir().join(format!("uma_w3a_uaf_sha_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let model = tmp.join("uaf_shared_r9.onnx");
    std::fs::write(&model, b"fake-onnx-payload").unwrap();
    assert!(verify_optional_model_sha256(&model).is_ok());

    let digest = sha256_file(&model).unwrap();
    std::fs::write(tmp.join("uaf_shared_r9.onnx.sha256"), format!("{digest}  uaf_shared_r9.onnx\n")).unwrap();
    assert!(verify_optional_model_sha256(&model).is_ok());

    std::fs::write(tmp.join("uaf_shared_r9.onnx.sha256"), format!("{}\n", "0".repeat(64))).unwrap();
    assert!(verify_optional_model_sha256(&model).is_err());
    std::fs::remove_file(tmp.join("uaf_shared_r9.onnx.sha256")).unwrap();

    // Without the ORT DLL the solver holds no model and says why.
    std::fs::write(tmp.join("uaf_shared_r9.onnx.sha256"), &digest).unwrap();
    let solver = load_uaf_solver(&tmp, uma_core::UafSearchProfile::default(), None, UafOnnxProvider::Cpu);
    assert!(!solver.has_model());
    assert_eq!(solver.missing_model(), Some("uaf_ort_dll_missing"));

    // Sibling manifest entry mismatch fails closed.
    let manifest = json!({
        "schema_version": 1,
        "entries": [{
            "id": "uaf_shared_r9", "kind": "skill_model", "scenario": "uaf",
            "relative_path": "uaf_shared_r9.onnx", "sha256": "f".repeat(64),
            "source": "test", "license": "GPL-3.0-only"
        }]
    });
    std::fs::write(tmp.join("manifest.json"), manifest.to_string()).unwrap();
    assert!(verify_optional_model_sha256(&model).is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn skill_plan_summary_serde_omits_empty_telemetry_and_serializes_snake_case() {
    let bare = SkillPlanSummary {
        total_cost: 90,
        score: 120.0,
        purchase_order: vec![PurchaseStep { skill_id: 200012, cost: 90 }],
        note: "ok".into(),
        ..Default::default()
    };
    let bare_val = serde_json::to_value(&bare).unwrap();
    assert!(bare_val.get("planner_used").is_none());
    assert!(bare_val.get("degradation_reason").is_none());
    assert!(bare_val.get("warnings").is_none());

    let rich = SkillPlanSummary {
        degradation_reason: Some("missing_visual_aptitude_factor_only".into()),
        warnings: vec!["WarningCode::MissingVisualAptitude:surface_aptitude".into()],
        ..bare
    };
    let rich_val = serde_json::to_value(&rich).unwrap();
    assert_eq!(rich_val["degradation_reason"], "missing_visual_aptitude_factor_only");
    assert_eq!(rich_val["warnings"], json!(["WarningCode::MissingVisualAptitude:surface_aptitude"]));
    let round: SkillPlanSummary = serde_json::from_value(rich_val).unwrap();
    assert_eq!(round.warnings.len(), 1);
}

#[test]
fn breeder_rejects_non_finite_factor_utility() {
    let priors = BreederPriors::load(&repo_models_dir().join("breeder_priors_v1.json")).unwrap();
    let opts = vec![BreederOption {
        option_id: "o1".into(), family_id: "20001".into(), final_skill_id: 200012,
        group_id: 20001, rarity: 1, cost: 90, is_double_circle: false,
        is_inherited_unique: false, is_negative: false, race_bashin: None,
    }];
    let ctx = BreederContext {
        budget_pt: 200,
        target_group_weights: HashMap::from([(20001, f64::NAN)]),
        aptitudes: ObservedAptitudes::default(),
        missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly,
        ..Default::default()
    };
    assert_eq!(priors.plan(&opts, &ctx).unwrap_err(), BreederError::Invalid("factor utility must be finite"));


}

#[test]
fn empty_uaf_solver_uses_rules() {
    let s = UafSolver::default();
    assert!(!s.has_model());
}

#[test]
#[ignore = "requires CURREN_DATA_DIR and CURREN_ORT_DLL (and optional CURREN_OCR_MODELS)"]
fn ort_init_order_ocr_then_skill_models_then_uaf_solver() {
    let dll = PathBuf::from(std::env::var("CURREN_ORT_DLL").expect("CURREN_ORT_DLL"));
    if let Ok(ocr_dir) = std::env::var("CURREN_OCR_MODELS") {
        let _ocr = uma_vision::OcrEngine::load(&dll, Path::new(&ocr_dir)).expect("OcrEngine::load first");
    }
    let engine = EngineService::new(AppConfig::default());
    engine.load_and_attach_skill_models(&repo_models_dir()).unwrap();
    assert!(engine.skill_models_loaded());

    let models = PathBuf::from(std::env::var_os("CURREN_DATA_DIR").unwrap()).join("resources/models");
    let solver = load_uaf_solver(&models, uma_core::UafSearchProfile::Fast, Some(&dll), UafOnnxProvider::Cpu);
    assert!(solver.has_model());
    engine.attach_uaf_solver(Some(Arc::clone(&solver)));
    assert!(engine.uaf_model_ready());
    assert_eq!(solver.revision(), Some("r9"));
}

#[test]
fn upgrading_a_skill_directory_does_not_need_the_retired_onnx() {
    let dir = std::env::temp_dir().join(format!("uma-prior-upgrade-{}", std::process::id()));
    copy_models_to(&dir);
    let path = dir.join("manifest.json");
    let mut manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["entries"].as_array_mut().unwrap().push(json!({
        "id":"uaf_breeder", "kind":"skill_model", "scenario":"uaf", "relative_path":"uaf_breeder.onnx",
        "source":"legacy", "license":"GPL-3.0-only", "sha256":"1".repeat(64)
    }));
    std::fs::write(&path, manifest.to_string()).unwrap();
    assert_eq!(verify_skill_models_dir(&dir).unwrap().entries.len(), 1);
    let network = dir.join("uaf_shared_r9.onnx");
    std::fs::write(&network, b"r83").unwrap();
    std::fs::write(dir.join("uaf_shared_r9.onnx.sha256"), sha256_file(&network).unwrap()).unwrap();
    verify_optional_model_sha256(&network).unwrap();
    std::fs::write(dir.join(BREEDER_PRIORS_FILE), b"changed").unwrap();
    assert!(verify_skill_models_dir(&dir).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
