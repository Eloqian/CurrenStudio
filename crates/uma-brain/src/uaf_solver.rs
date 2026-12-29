//! Dynamic-loaded `ort` CPU/DirectML ONNX solver for U.A.F. with strict `reward_contract_json`
//! validation.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uma_core::UafAction;

use crate::objective::ObjectiveSpec;
use crate::uaf_input::{
    UAF_NN_V2_CARD_DIM, UAF_NN_V2_CARD_NUM, UAF_NN_V2_CONTRACT_VERSION,
    UAF_NN_V2_GLOBAL_DIM, UAF_NN_V2_INPUT_DIM, UAF_NN_V2_LEGAL_MASK_OFFSET,
    UAF_NN_V2_OUTPUT_DIM, UAF_NN_V2_POLICY_DIM, UAF_NN_V2_SCHEMA_VERSION, UAF_NN_V2_VALUE_DIM,
    UafTurnInput, encode_uaf_nn_v2, legal_action_mask,
};
use crate::uaf_search::{UafSearch, ask};
use crate::uaf_decision::{UafCandidate, UafDecision, UafDecisionSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UafOnnxProvider {
    #[default]
    Auto,
    Cpu,
    DirectMl,
}

#[derive(Debug, Error)]
pub enum UafSolverError {
    #[error("uaf onnx model not found: {0}")]
    MissingModel(String),
    #[error("uaf onnx runtime library not found: {0}")]
    MissingRuntime(String),
    #[error("uaf onnx runtime error: {0}")]
    Runtime(#[from] ort::Error),
    #[error("uaf onnx io shape mismatch: {0}")]
    IoShapeMismatch(String),
    #[error("uaf onnx missing reward_contract_json metadata")]
    MissingContract,
    #[error("uaf onnx invalid reward contract: {0}")]
    InvalidContract(String),
    #[error("uaf onnx non-finite inference output")]
    NonFiniteOutput,
    #[error("uaf onnx session lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UafContractIo {
    pub input_dim: usize,
    pub global_dim: usize,
    pub card_dim: usize,
    pub card_num: usize,
    pub policy_dim: usize,
    pub value_dim: usize,
    #[serde(default = "default_legal_offset")]
    pub legal_mask_offset: usize,
    #[serde(default = "default_true")]
    pub policy_logits_masked_in_graph: bool,
    #[serde(default = "default_illegal_logit")]
    pub illegal_logit_value: f64,
}

fn default_legal_offset() -> usize { UAF_NN_V2_LEGAL_MASK_OFFSET }
fn default_true() -> bool { true }
fn default_illegal_logit() -> f64 { -1e9 }
fn default_linear() -> String { "linear".into() }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UafContractSearch {
    pub policy_temperature: f64,
    pub expected_search_stdev: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UafValueNorm {
    #[serde(default = "default_linear")]
    pub transform: String,
    pub mean_shift: f64,
    pub mean_scale: f64,
    pub stdev_shift: f64,
    pub stdev_scale: f64,
    pub value_shift: f64,
    pub value_scale: f64,
    #[serde(default)]
    pub calibrated: bool,
}

impl UafValueNorm {
    pub fn denormalize(&self, z_mean: f64, z_stdev: f64, z_val: f64) -> (f64, f64, f64) {
        (
            self.mean_shift + self.mean_scale * z_mean,
            (self.stdev_shift + self.stdev_scale * z_stdev).max(0.0),
            self.value_shift + self.value_scale * z_val,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UafRewardContract {
    pub contract_version: String,
    pub schema_version: String,
    pub track: String,
    /// Release identifier checked against the local search worker.
    #[serde(default)]
    pub revision: Option<String>,
    pub io: UafContractIo,
    pub search: UafContractSearch,
    pub value_norm: UafValueNorm,
}

impl UafRewardContract {
    pub fn from_json_str(raw: &str) -> Result<Self, UafSolverError> {
        let c: Self = serde_json::from_str(raw)
            .map_err(|e| UafSolverError::InvalidContract(e.to_string()))?;
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<(), UafSolverError> {
        if self.contract_version != UAF_NN_V2_CONTRACT_VERSION {
            return Err(UafSolverError::InvalidContract(format!(
                "unsupported_contract_version: {}",
                self.contract_version
            )));
        }
        if self.schema_version != UAF_NN_V2_SCHEMA_VERSION {
            return Err(UafSolverError::InvalidContract(format!(
                "unsupported_schema_version: {} (expected {UAF_NN_V2_SCHEMA_VERSION})",
                self.schema_version
            )));
        }
        if self.track != "shared" {
            return Err(UafSolverError::InvalidContract(format!(
                "unsupported_track: {}",
                self.track
            )));
        }
        if self.io.input_dim != UAF_NN_V2_INPUT_DIM
            || self.io.global_dim != UAF_NN_V2_GLOBAL_DIM
            || self.io.card_dim != UAF_NN_V2_CARD_DIM
            || self.io.card_num != UAF_NN_V2_CARD_NUM
            || self.io.policy_dim != UAF_NN_V2_POLICY_DIM
            || self.io.value_dim != UAF_NN_V2_VALUE_DIM
            || self.io.legal_mask_offset != UAF_NN_V2_LEGAL_MASK_OFFSET
        {
            return Err(UafSolverError::InvalidContract("io_dim_mismatch".into()));
        }
        if !(self.search.policy_temperature.is_finite()
            && self.search.policy_temperature > 0.0
            && self.search.expected_search_stdev.is_finite()
            && self.search.expected_search_stdev > 0.0)
        {
            return Err(UafSolverError::InvalidContract("invalid_search_scale".into()));
        }
        if self.value_norm.transform != "linear" {
            return Err(UafSolverError::InvalidContract(format!(
                "unsupported_value_transform: {}",
                self.value_norm.transform
            )));
        }
        let vn = &self.value_norm;
        if ![vn.mean_scale, vn.stdev_scale, vn.value_scale]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
            || ![vn.mean_shift, vn.stdev_shift, vn.value_shift]
                .iter()
                .all(|v| v.is_finite())
        {
            return Err(UafSolverError::InvalidContract("invalid_value_norm".into()));
        }
        Ok(())
    }

}

pub struct UafOnnxSolver {
    session: Mutex<Session>,
    provider: String,
    contract: UafRewardContract,
}

impl std::fmt::Debug for UafOnnxSolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UafOnnxSolver")
            .field("provider", &self.provider)
            .field("contract_version", &self.contract.contract_version)
            .field("schema_version", &self.contract.schema_version)
            .field("track", &self.contract.track)
            .finish()
    }
}

fn ensure_runtime(runtime_dll: Option<&Path>) -> Result<(), UafSolverError> {
    if let Some(path) = runtime_dll {
        if !path.is_absolute() || !path.is_file() {
            return Err(UafSolverError::MissingRuntime(path.display().to_string()));
        }
        let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        // Accept Ok(false) when OcrEngine has already initialized ORT process-wide.
        let _ = ort::init_from(&canon)?.with_telemetry(false).commit();
    }
    Ok(())
}

fn build_session(
    model_path: &Path,
    provider: UafOnnxProvider,
) -> Result<(Session, &'static str), UafSolverError> {
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| (n.get() / 2).clamp(1, 4));
    if matches!(provider, UafOnnxProvider::Auto | UafOnnxProvider::DirectMl) {
        let dml = ort::ep::DirectML::default()
            .with_device_id(0)
            .build()
            .error_on_failure();
        let attempt = Session::builder()
            .and_then(|b| b.with_intra_threads(threads))
            .and_then(|b| b.with_inter_threads(1))
            .and_then(|b| b.with_memory_pattern(false))
            .and_then(|b| b.with_parallel_execution(false))
            .and_then(|b| b.with_execution_providers([dml]))
            .and_then(|b| b.commit_from_file(model_path));
        match attempt {
            Ok(sess) => return Ok((sess, "dml")),
            Err(err) if provider == UafOnnxProvider::DirectMl => return Err(err.into()),
            Err(_) => {}
        }
    }
    let sess = Session::builder()?
        .with_intra_threads(threads)?
        .with_inter_threads(1)?
        .commit_from_file(model_path)?;
    Ok((sess, "cpu"))
}

impl UafOnnxSolver {
    /// Load a validated `uaf_nn_v2.1` ONNX session. Note: if running alongside `OcrEngine`,
    /// initialize `OcrEngine` first so both share the process-wide ORT dynamic library.
    pub fn load(
        model_path: &Path,
        runtime_dll: Option<&Path>,
        provider: UafOnnxProvider,
    ) -> Result<Self, UafSolverError> {
        if !model_path.is_file() {
            return Err(UafSolverError::MissingModel(model_path.display().to_string()));
        }
        ensure_runtime(runtime_dll)?;
        let (session, active_provider) = build_session(model_path, provider)?;
        let in_shape = session
            .inputs()
            .first()
            .and_then(|o| o.dtype().tensor_shape())
            .ok_or_else(|| UafSolverError::IoShapeMismatch("missing input tensor".into()))?;
        let out_shape = session
            .outputs()
            .first()
            .and_then(|o| o.dtype().tensor_shape())
            .ok_or_else(|| UafSolverError::IoShapeMismatch("missing output tensor".into()))?;
        if in_shape.len() != 2 || in_shape[1] != UAF_NN_V2_INPUT_DIM as i64 {
            return Err(UafSolverError::IoShapeMismatch(format!(
                "input shape {:?} != [*, {UAF_NN_V2_INPUT_DIM}]",
                &**in_shape
            )));
        }
        if out_shape.len() != 2 || out_shape[1] != UAF_NN_V2_OUTPUT_DIM as i64 {
            return Err(UafSolverError::IoShapeMismatch(format!(
                "output shape {:?} != [*, {UAF_NN_V2_OUTPUT_DIM}]",
                &**out_shape
            )));
        }
        let raw_contract = {
            let meta = session.metadata()?;
            meta.custom("reward_contract_json")
                .filter(|s| !s.trim().is_empty())
                .ok_or(UafSolverError::MissingContract)?
        };
        let contract = UafRewardContract::from_json_str(&raw_contract)?;
        Ok(Self {
            session: Mutex::new(session),
            provider: active_provider.to_owned(),
            contract,
        })
    }

    pub fn contract(&self) -> &UafRewardContract {
        &self.contract
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn evaluate_raw(
        &self,
        features: &[f32; UAF_NN_V2_INPUT_DIM],
    ) -> Result<[f32; UAF_NN_V2_OUTPUT_DIM], UafSolverError> {
        let tensor = Tensor::from_array(([1usize, UAF_NN_V2_INPUT_DIM], features.to_vec()))?;
        let mut guard = self.session.lock().map_err(|_| UafSolverError::LockPoisoned)?;
        let outputs = guard.run(ort::inputs![tensor])?;
        let first = outputs
            .values()
            .next()
            .ok_or_else(|| UafSolverError::IoShapeMismatch("missing output value".into()))?;
        let (shape, data) = first.try_extract_tensor::<f32>()?;
        if shape.len() != 2 || shape[0] != 1 || shape[1] != UAF_NN_V2_OUTPUT_DIM as i64 {
            return Err(UafSolverError::IoShapeMismatch(format!(
                "runtime output shape {:?} != [1, {UAF_NN_V2_OUTPUT_DIM}]",
                &**shape
            )));
        }
        if !data.iter().all(|v| v.is_finite()) {
            return Err(UafSolverError::NonFiniteOutput);
        }
        let mut out = [0.0f32; UAF_NN_V2_OUTPUT_DIM];
        out.copy_from_slice(data);
        Ok(out)
    }
}

/// The validated UAF breeding model, or the reason why there is none.
#[derive(Debug)]
pub struct UafSolver {
    model: Option<UafOnnxSolver>,
    search: Option<Arc<dyn UafSearch>>,
    missing: String,
}

impl Default for UafSolver {
    fn default() -> Self {
        Self::without_model("uaf_model_unattached")
    }
}

impl UafSolver {
    pub fn without_model(reason: impl Into<String>) -> Self {
        Self { model: None, search: None, missing: reason.into() }
    }

    pub fn from_model(model: UafOnnxSolver) -> Self {
        Self { model: Some(model), search: None, missing: String::new() }
    }

    /// Let the search choose. The network stays for the numbers shown beside it.
    #[must_use]
    pub fn with_search(mut self, search: Arc<dyn UafSearch>) -> Self {
        self.search = Some(search);
        self
    }

    pub fn set_search(&self, settings: uma_core::UafSearchSettings) {
        if let Some(search) = &self.search {
            search.set_search(settings);
        }
    }

    pub fn load(
        model_path: &Path,
        runtime_dll: Option<&Path>,
        provider: UafOnnxProvider,
    ) -> Self {
        match UafOnnxSolver::load(model_path, runtime_dll, provider) {
            Ok(model) => Self::from_model(model),
            Err(err) => Self::without_model(format!("uaf_onnx_unavailable: {err}")),
        }
    }

    /// The release the attached network names itself.
    pub fn revision(&self) -> Option<&str> {
        self.model.as_ref()?.contract().revision.as_deref()
    }

    pub fn has_model(&self) -> bool {
        self.model.is_some()
    }

    /// Why there is no network to decide with.
    pub fn missing_model(&self) -> Option<&str> {
        self.model.is_none().then_some(self.missing.as_str())
    }

    pub fn solve_nn(&self, input: &UafTurnInput, spec: &ObjectiveSpec) -> Result<UafDecision, String> {
        let Some(model) = self.model.as_ref() else { return Err(self.missing.clone()) };
        let unconfirmed = input.unconfirmed_for_shared();
        if !unconfirmed.is_empty() {
            return Err(format!("uaf_input_incomplete:{}", unconfirmed.join(",")));
        }
        // The calendar owns the race action.
        let mut legal = legal_action_mask(input);
        if let Some(race) = UafAction::Race.to_index() { legal[race] = false; }
        if !legal.iter().any(|&ok| ok) { return Err("uaf_no_legal_actions".into()); }
        let t0 = Instant::now();
        let features = encode_uaf_nn_v2(input, spec, &legal);
        let found = self.search.as_deref()
            .map(|s| ask(s, input, &features, &legal).map(|reply| (s.revision(), reply))).transpose()?;
        let raw = model.evaluate_raw(&features).map_err(|err| format!("uaf_onnx_eval_error: {err}"))?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let max_logit = (0..UAF_NN_V2_POLICY_DIM)
            .filter(|&i| legal[i])
            .map(|i| raw[i])
            .fold(f32::NEG_INFINITY, f32::max);
        let mut probs = [0.0f32; UAF_NN_V2_POLICY_DIM];
        let mut sum = 0.0f64;
        for i in 0..UAF_NN_V2_POLICY_DIM {
            if legal[i] {
                let w = f64::from(raw[i] - max_logit).exp();
                probs[i] = w as f32;
                sum += w;
            }
        }
        if sum > 0.0 && sum.is_finite() {
            for p in &mut probs {
                *p = (f64::from(*p) / sum) as f32;
            }
        }
        let (mean, stdev, value) = model.contract().value_norm.denormalize(
            f64::from(raw[UAF_NN_V2_POLICY_DIM]),
            f64::from(raw[UAF_NN_V2_POLICY_DIM + 1]),
            f64::from(raw[UAF_NN_V2_POLICY_DIM + 2]),
        );
        let mut ranked: Vec<(usize, f32)> = (0..UAF_NN_V2_POLICY_DIM)
            .filter(|&i| legal[i])
            .map(|i| (i, probs[i]))
            .collect();
        ranked.sort_by(|a, b| raw[b.0].total_cmp(&raw[a.0]));
        let chosen = ranked
            .first()
            .and_then(|&(i, _)| UafAction::from_index(i))
            .ok_or_else(|| "uaf_no_legal_actions".to_owned())?;
        let top_candidates = ranked
            .into_iter()
            .filter_map(|(i, policy_prob)| {
                Some(UafCandidate {
                    action: UafAction::from_index(i)?,
                    policy_prob,
                    score: f64::from(raw[i]),
                    behind: None,
                })
            })
            .collect();
        let network = UafDecision {
            forecast: None,
            source: UafDecisionSource::OnnxModel {
                provider: model.provider().to_owned(),
                track: model.contract().track.clone(),
                contract_version: model.contract().contract_version.clone(),
                schema_version: model.contract().schema_version.clone(),
            },
            action: chosen,
            value_mean: mean,
            value_stdev: stdev,
            value,
            top_candidates,
            elapsed_ms,
        };
        match found {
            Some((revision, reply)) => reply.decide(revision, network),
            None => Ok(network),
        }
    }
}

#[cfg(test)]
#[path = "uaf_shared_tests.rs"]
mod shared_tests;
