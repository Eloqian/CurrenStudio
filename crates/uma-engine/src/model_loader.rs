//! Verified local runtime AI model discovery and loading (Skill AI + U.A.F. ONNX).
//!
//! Callers sharing a process with `uma-vision::OcrEngine` MUST initialize `OcrEngine::load`
//! strictly before calling `load_uaf_solver`,
//! because `ort` 2.0 `load-dynamic` permits only one global runtime initialization and
//! `OcrEngine::load` rejects externally initialized ORT.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::{info, warn};
pub use uma_brain::UafOnnxProvider;
use uma_brain::{BreederPriors, UafSolver};
use uma_core::UafSearchSettings;
use uma_vision::{
    AssetKind, AssetManifest, load_and_verify_skill_manifest, sha256_file,
};

use crate::EngineService;

/// Shipped factor probabilities used by the breeding skill planner.
pub const BREEDER_PRIORS_FILE: &str = "breeder_priors_v1.json";

pub const UAF_MODEL_FILENAME: &str = "uaf_shared_r9.onnx";
const SEARCH_PROGRAM: &str = "uaf-search-r9/uaf-search.exe";
const REVISION: &str = "r9";
/// A career does not start without a verified model and search program.
pub const UAF_MODEL_MISSING: &str = "uaf_solver_model_unattached";

/// Skill purchases need the priors table regardless of the installed search profile.
pub fn verify_skill_models_dir(dir: &Path) -> Result<AssetManifest, String> {
    let manifest = load_and_verify_skill_manifest(dir).map_err(|error| error.to_string())?;
    let mut entries = manifest.entries.iter()
        .filter(|e| e.id == "breeder_priors_v1" || e.relative_path == BREEDER_PRIORS_FILE);
    let valid = entries.next().is_some_and(|e| e.id == "breeder_priors_v1"
        && e.relative_path == BREEDER_PRIORS_FILE && e.kind == AssetKind::SkillModel && e.scenario.is_none());
    if !valid || entries.next().is_some() {
        return Err(format!("missing, invalid or duplicate model entry: {BREEDER_PRIORS_FILE}"));
    }
    Ok(manifest)
}

pub fn load_breeder_priors(dir: &Path) -> Result<Arc<BreederPriors>, String> {
    verify_skill_models_dir(dir)?;
    BreederPriors::load(&dir.join(BREEDER_PRIORS_FILE))
        .map(Arc::new)
        .map_err(|error| format!("load {BREEDER_PRIORS_FILE}: {error}"))
}

fn sidecar_sha256_path(file: &Path) -> PathBuf {
    let mut os: OsString = file.as_os_str().to_os_string();
    os.push(".sha256");
    PathBuf::from(os)
}

/// Verify the sidecar and any manifest declaration. Only installed UAF
/// drop-ins may use a verified sidecar beside a Skill AI manifest.
pub fn verify_optional_model_sha256(file: &Path) -> Result<(), String> {
    let sidecar = sidecar_sha256_path(file);
    let has_sidecar = sidecar.is_file();
    if has_sidecar {
        let raw = std::fs::read_to_string(&sidecar)
            .map_err(|e| format!("read {}: {e}", sidecar.display()))?;
        let expected = raw
            .split_whitespace()
            .next()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("malformed sha256 sidecar: {}", sidecar.display()))?;
        let actual = sha256_file(file).map_err(|e| e.to_string())?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "sha256 mismatch for {} (expected {expected}, got {actual})",
                file.display()
            ));
        }
    }
    let dir = file.parent().unwrap_or_else(|| Path::new("."));
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let manifest = load_and_verify_skill_manifest(dir).map_err(|e| e.to_string())?;
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("invalid model filename")?;
    let root = dir.join(".").canonicalize().map_err(|e| e.to_string())?;
    let model = file.canonicalize().map_err(|e| e.to_string())?;
    if model != root.join(name) {
        return Err(format!("model path escapes or aliases manifest member: {name}"));
    }
    let mut member = None;
    for entry in &manifest.entries {
        let path = dir.join(&entry.relative_path).canonicalize()
            .map_err(|e| format!("invalid manifest path {}: {e}", entry.relative_path))?;
        if !path.starts_with(&root) {
            return Err(format!("asset path escapes manifest root: {}", entry.relative_path));
        }
        if path.as_os_str().eq_ignore_ascii_case(model.as_os_str()) {
            if entry.relative_path != name || member.is_some() {
                return Err(format!("aliased or duplicate manifest member: {name}"));
            }
            member = Some(entry);
        }
    }
    let Some(entry) = member else {
        if has_sidecar && name == UAF_MODEL_FILENAME {
            return Ok(());
        }
        return Err(format!("model missing from manifest: {name}"));
    };
    if manifest.entries.iter().filter(|e| e.id == entry.id).count() != 1 {
        return Err(format!("duplicate model manifest id: {}", entry.id));
    }
    let actual = sha256_file(&model).map_err(|e| e.to_string())?;
    if !actual.eq_ignore_ascii_case(&entry.sha256) {
        return Err(format!(
            "manifest sha256 mismatch for {name} (expected {}, got {actual})",
            entry.sha256
        ));
    }
    Ok(())
}

/// All hosts resolve the same verified pair after OCR initialized ORT.
/// A failure is retained for the start check, never converted to a network-only decision.
pub fn load_uaf_solver(
    models: &Path, search: impl Into<UafSearchSettings>, ort_dll: Option<&Path>, provider: UafOnnxProvider,
) -> Arc<UafSolver> {
    let search = search.into();
    let load = || -> Result<UafSolver, String> {
        let path = models.join(UAF_MODEL_FILENAME);
        if !path.is_file() || !sidecar_sha256_path(&path).is_file() {
            return Err(format!("uaf_shared_model_or_checksum_missing: {UAF_MODEL_FILENAME}"));
        }
        let dll = ort_dll.ok_or("uaf_ort_dll_missing")?;
        verify_optional_model_sha256(&path)?;
        let dll = std::path::absolute(dll).map_err(|e| format!("uaf_ort_path_error: {e}"))?;
        let solver = UafSolver::load(&path, Some(&dll), provider);
        if let Some(reason) = solver.missing_model() {
            return Err(reason.to_owned());
        }
        if solver.revision() != Some(REVISION) {
            return Err(format!("uaf_shared_other_release: {}", solver.revision().unwrap_or("none")));
        }
        let search = start_uaf_search(&path, search)?;
        Ok(solver.with_search(Arc::new(search)))
    };
    Arc::new(load().unwrap_or_else(|reason| {
        warn!("UAF model unavailable: {reason}");
        UafSolver::without_model(reason)
    }))
}

fn start_uaf_search(
    model: &Path, search: UafSearchSettings,
) -> Result<crate::uaf_search_process::UafSearchProcess, String> {
    let exe = model.with_file_name(SEARCH_PROGRAM);
    let expected = std::fs::read_to_string(sidecar_sha256_path(&exe)).ok().filter(|_| exe.is_file())
        .ok_or_else(|| format!("uaf_search_program_or_checksum_missing: {SEARCH_PROGRAM}"))?;
    let actual = sha256_file(&exe).map_err(|err| err.to_string())?;
    if expected.split_whitespace().next().is_none_or(|sum| !sum.eq_ignore_ascii_case(&actual)) {
        return Err(format!("uaf_search_program_changed: {SEARCH_PROGRAM}"));
    }
    let network = sha256_file(model).map_err(|err| err.to_string())?;
    crate::uaf_search_process::UafSearchProcess::start(&exe, &network, REVISION, search)
}

impl EngineService {
    /// Attaches or detaches verified Skill AI models on `RuntimeController`.
    pub fn attach_skill_models(&self, models: Option<Arc<BreederPriors>>) {
        let loaded = models.is_some();
        self.runtime.lock().expect("runtime mutex poisoned").skill_models = models;
        self.runtime_views.write().expect("runtime views poisoned").sidecars_ready.skill_models = loaded;
        self.notify_state_change();
    }

    /// Verifies `manifest.json` SHA-256 and attaches Skill AI models. On failure, clears any
    /// previously attached Skill AI models (fail closed) so callers degrade explicitly.
    pub fn load_and_attach_skill_models(&self, dir: &Path) -> Result<(), String> {
        match load_breeder_priors(dir) {
            Ok(models) => {
                info!(dir = %dir.display(), "Attached verified breeding skill priors");
                self.attach_skill_models(Some(models));
                Ok(())
            }
            Err(err) => {
                warn!(dir = %dir.display(), "Skill AI models rejected (fail closed): {err}");
                self.attach_skill_models(None);
                Err(err)
            }
        }
    }

    pub fn skill_models_loaded(&self) -> bool {
        self.runtime.lock().expect("runtime mutex poisoned").skill_models.is_some()
    }

    pub fn uaf_model_ready(&self) -> bool {
        self.solve_runtime().uaf_solver().is_some_and(|solver| solver.has_model())
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::UafSearchProfile;
    use serde_json::json;

    #[test]
    fn installed_drop_in_checks_sidecar_beside_skill_manifest() {
        let root = std::env::temp_dir().join(format!("uma-uaf-drop-{}", std::process::id()));
        let dir = root.join("models");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(UAF_MODEL_FILENAME);
        std::fs::write(&file, b"model").unwrap();
        std::fs::write(dir.join("table.bin"), b"table").unwrap();
        let manifest = json!({"schema_version":1,"entries":[{
            "id":"table","relative_path":"table.bin","sha256":sha256_file(&dir.join("table.bin")).unwrap(),
            "kind":"skill_model","source":"test","license":"GPL-3.0-only"
        }]});
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        assert!(verify_optional_model_sha256(&file).is_err());
        std::fs::write(sidecar_sha256_path(&file), sha256_file(&file).unwrap()).unwrap();
        verify_optional_model_sha256(&file).unwrap();
        std::fs::write(&file, b"changed").unwrap();
        assert!(verify_optional_model_sha256(&file).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_or_damaged_r83_never_selects_an_old_model() {
        let dir = std::env::temp_dir().join(format!("uma-uaf-shared-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join(UAF_MODEL_FILENAME);
        std::fs::write(dir.join("uaf_shared_r82.onnx"), b"previous").unwrap();
        std::fs::write(dir.join("uaf_breeder.onnx"), b"classic").unwrap();
        let load = || load_uaf_solver(&dir, UafSearchProfile::Fast, Some(Path::new("unused.dll")), UafOnnxProvider::Cpu);
        let missing = "uaf_shared_model_or_checksum_missing: uaf_shared_r9.onnx";
        assert_eq!(load().missing_model(), Some(missing));
        std::fs::write(&model, b"network").unwrap();
        assert_eq!(load().missing_model(), Some(missing));
        std::fs::write(sidecar_sha256_path(&model), "0".repeat(64)).unwrap();
        assert!(load().missing_model().unwrap().contains("sha256 mismatch"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_search_program_is_named_even_when_its_checksum_is_left() {
        let dir = std::env::temp_dir().join(format!("uma-uaf-search-gone-{}", std::process::id()));
        let exe = dir.join(SEARCH_PROGRAM);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        let start = || start_uaf_search(&dir.join(UAF_MODEL_FILENAME), UafSearchProfile::Fast.into()).unwrap_err();
        let missing = "uaf_search_program_or_checksum_missing: uaf-search-r9/uaf-search.exe";
        assert_eq!(start(), missing);
        std::fs::write(sidecar_sha256_path(&exe), "0".repeat(64)).unwrap();
        assert_eq!(start(), missing);
        std::fs::write(&exe, b"program").unwrap();
        assert_eq!(start(), "uaf_search_program_changed: uaf-search-r9/uaf-search.exe");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires CURREN_ORT_DLL and CURREN_UAF_SHARED"]
    fn a_renamed_r82_network_is_refused_before_the_search_starts() {
        let var = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
        let dir = std::env::temp_dir().join(format!("uma-uaf-release-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(UAF_MODEL_FILENAME);
        std::fs::copy(var("CURREN_UAF_SHARED"), &path).unwrap();
        std::fs::write(sidecar_sha256_path(&path), sha256_file(&path).unwrap()).unwrap();
        let solver = load_uaf_solver(&dir, UafSearchProfile::Fast, Some(&var("CURREN_ORT_DLL")), UafOnnxProvider::Cpu);
        assert_eq!(solver.missing_model(), Some("uaf_shared_other_release: r82"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uaf_manifest_requires_one_canonical_unambiguous_member() {
        let dir = std::env::temp_dir().join(format!("uma_uaf_members_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join(UAF_MODEL_FILENAME);
        std::fs::write(&model, b"model").unwrap();
        let digest = sha256_file(&model).unwrap();
        let entry = |name: &str, id: &str| json!({
            "id": id, "relative_path": name, "sha256": digest,
            "kind": "skill_model", "source": "test", "license": "GPL-3.0-only"
        });
        let verify = |entries: Vec<serde_json::Value>| {
            let manifest = json!({"schema_version": 1, "entries": entries});
            std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
            verify_optional_model_sha256(&model)
        };
        let valid = entry(UAF_MODEL_FILENAME, "uaf");
        verify(vec![valid.clone()]).unwrap();
        assert!(verify(vec![]).is_err());
        assert!(verify(vec![valid.clone(), valid.clone()]).is_err());
        let mut conflict = valid.clone();
        conflict["sha256"] = "f".repeat(64).into();
        assert!(verify(vec![valid.clone(), conflict]).is_err());
        for alias in ["./uaf_shared_r9.onnx", "UAF_SHARED_R9.ONNX", r".\uaf_shared_r9.onnx"] {
            assert!(verify(vec![entry(alias, "uaf")]).is_err());
            assert!(verify(vec![valid.clone(), entry(alias, "alias")]).is_err());
        }
        std::fs::write(dir.join("other.onnx"), b"model").unwrap();
        assert!(verify(vec![valid, entry("other.onnx", "uaf")]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
