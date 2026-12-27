//! Local OCR, catalog and support-card data, followed by skill and factor planning.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::warn;
use uma_brain::PurchaseStep;
use uma_vision::OcrEngine;

use crate::EngineService;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuntimeResourcePaths {
    pub ort_dll: Option<PathBuf>,
    pub ocr_models: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeReadiness {
    pub uaf_model: bool,
    pub skill_models: bool,
    pub ocr_engine: bool,
    pub game_catalog: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillPlanSummary {
    pub total_cost: u32,
    pub score: f64,
    pub purchase_order: Vec<PurchaseStep>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degradation_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degradation_detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Text recognition did not start, and without it nothing can.
pub const TEXT_RECOGNITION_MISSING: &str = "text_recognition_missing";

fn load_ocr(paths: &RuntimeResourcePaths) -> Result<OcrEngine, String> {
    let dll = paths.ort_dll.as_deref().ok_or("no usable ONNX Runtime")?;
    let models = paths.ocr_models.as_deref().ok_or("no folder with the models")?;
    if let Some(name) = ["det.onnx", "rec.onnx", "keys.txt"].into_iter().find(|name| !models.join(name).is_file()) {
        return Err(format!("{name} is missing"));
    }
    let dll = std::path::absolute(dll).map_err(|err| err.to_string())?;
    OcrEngine::load(&dll, models).map_err(|err| err.to_string())
}

impl EngineService {
    pub fn attach_runtime_resources(&self, paths: RuntimeResourcePaths) {
        let (ocr, missing) = match load_ocr(&paths) {
            Ok(ocr) => (Some(ocr), None),
            Err(reason) => {
                warn!(public_event = "Text recognition did not start", %reason, "text recognition did not start");
                (None, Some(reason))
            }
        };
        let reader = ocr.as_ref()
            .and_then(|_| load_ocr(&paths).ok())
            .and_then(crate::runtime_loop::burst::ReadAhead::spawn);

        let ready = ocr.is_some();
        {
            let mut rt = self.runtime.lock().expect("runtime mutex poisoned");
            rt.clear_ocr_cache();
            rt.ocr = ocr;
            rt.text_recognition_missing = missing;
            rt.burst.reader = reader;
        }
        self.runtime_views
            .write()
            .expect("runtime views poisoned")
            .sidecars_ready
            .ocr_engine = ready;
        self.notify_state_change();
    }

    pub fn load_game_data(&self, dir: &Path) -> Result<(), String> {
        use uma_brain::game_data::{GameData, TABLES};
        let files = uma_vision::read_catalog_members(dir, &TABLES).map_err(|e| e.to_string())?;
        let GameData { cards, catalog } = GameData::decode(&files)?;
        let catalog = Arc::new(catalog);
        let _step = self.frame_step.lock().expect("frame step poisoned");
        {
            let mut runtime = self.runtime.lock().expect("runtime mutex poisoned");
            runtime.catalog = Some(Arc::clone(&catalog));
            runtime.card_db = Some(cards);
        }
        *self.catalog.write().expect("catalog poisoned") = Some(catalog);
        self.runtime_views
            .write()
            .expect("runtime views poisoned")
            .sidecars_ready
            .game_catalog = true;
        self.notify_state_change();
        Ok(())
    }
}
