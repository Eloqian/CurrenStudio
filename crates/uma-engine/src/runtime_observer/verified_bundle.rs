//! Desktop bootstrap validates the whole pack before publishing either consumer.
use super::*;
use uma_vision::{AssetKind, AssetManifest, SceneRecognizer, load_and_verify_manifest};

pub(super) struct ReferenceFiles<'a> {
    dir: &'a Path,
    manifest: Option<AssetManifest>,
}

impl<'a> ReferenceFiles<'a> {
    pub(super) fn calibration(dir: &'a Path) -> Self {
        Self {
            dir,
            manifest: None,
        }
    }

    fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        let path = self.dir.join(name);
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let raw = read_text_file(&path)?;
        if let Some(manifest) = &self.manifest {
            let mut entries = manifest
                .entries
                .iter()
                .filter(|e| e.kind == AssetKind::Template && e.relative_path == name);
            let entry = entries
                .next()
                .filter(|_| entries.next().is_none())
                .ok_or_else(|| format!("expected exactly one verified template for {name}"))?;
            // Bind the bytes being parsed to the verified digest, even if the file
            // was replaced after the directory scan.
            let hash = uma_device::mumu_probe_report::sha256_bytes(raw.as_bytes());
            if !entry.sha256.eq_ignore_ascii_case(&hash) {
                return Err(format!("{name} changed after manifest verification"));
            }
        }
        serde_json::from_str(&raw)
            .map(Some)
            .map_err(|e| format!("parse {name}: {e}"))
    }

    pub(super) fn scenes(&self) -> Result<Option<SceneSignatureBundle>, String> {
        self.read("scene_signatures.json")
    }

    pub(super) fn observer(&self) -> Result<DefaultFrameObserver, String> {
        let Some(mut layouts) = self.read::<std::collections::HashMap<SceneId, SceneControlLayout>>("control_layouts.json")? else {
            return Ok(DefaultFrameObserver::default());
        };
        // The final confirmation and the retained veteran details, a SystemModal, print
        // the same factor rows.
        if let Some(rows) = layouts.get(&SceneId::FactorResult).and_then(|l| l.rules.factor_result.clone()) {
            for scene in [SceneId::FactorConfirm, SceneId::SystemModal] {
                layouts.entry(scene).or_default().rules.factor_result.get_or_insert_with(|| rows.clone());
            }
        }
        if let Some(shop) = layouts.get_mut(&SceneId::SkillPurchase).and_then(|l| l.skill_shop.as_mut()) {
            shop.title_index = self.read("skill_title_signatures.json")?.map(Arc::new);
        }
        let uaf_layout = self.read::<uma_vision::UafRoiLayout>("uaf_roi_layout.json")?;
        if let Some(layout) = &uaf_layout {
            layout.validate()?;
        }
        let uaf_lexicon = self.read::<uma_vision::UafLexicon>("uaf_cn_lexicon.json")?;
        if let Some(lexicon) = &uaf_lexicon {
            lexicon.validate()?;
        }
        Ok(DefaultFrameObserver {
            layouts,
            support_index: self.read("support_signatures.json")?,
            trainee_index: self.read("trainee_signatures.json")?,
            partner_index: self.read("partner_portrait_signatures.json")?,
            uaf_layout,
            uaf_lexicon,
        })
    }
}

impl EngineService {
    /// Called during startup before a capture worker is attached. The lower-level
    /// loaders also serve calibration tools with independent, incomplete fixtures.
    pub fn attach_verified_vision_bundle(&self, dir: &Path) -> Result<usize, String> {
        let manifest = load_and_verify_manifest(dir).map_err(|e| e.to_string())?;
        let files = ReferenceFiles {
            dir,
            manifest: Some(manifest),
        };
        let bundle = files.scenes()?.ok_or("missing scene signatures")?;
        let mut recognizer = SceneRecognizer::default();
        let count = recognizer.load_signature_bundle(&bundle)?;
        let observer = files.observer()?;
        if count == 0 || observer.layouts.is_empty() {
            return Err("empty vision references or control layouts".into());
        }

        let _step = self.frame_step.lock().expect("frame step poisoned");
        let observer = observer.attach(self);
        self.runtime
            .lock()
            .expect("runtime mutex poisoned")
            .scene_recognizer = recognizer;
        *self.frame_observer.write().expect("frame observer poisoned") = Some(observer);
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tampered_or_unlisted_vision_inputs_never_attach() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
        let dir =
            std::env::temp_dir().join(format!("vision-pack-{}", crate::committer::boot_nonce()));
        fs::create_dir(&dir).unwrap();
        let mut manifest = load_and_verify_manifest(&source).unwrap();
        for entry in &manifest.entries {
            fs::copy(
                source.join(&entry.relative_path),
                dir.join(&entry.relative_path),
            )
            .unwrap();
        }
        let save = |m: &uma_vision::AssetManifest| {
            fs::write(dir.join("manifest.json"), serde_json::to_vec(m).unwrap()).unwrap()
        };
        let svc = EngineService::new(AppConfig::default());
        let reject = || {
            assert!(svc.attach_verified_vision_bundle(&dir).is_err());
            assert!(svc.frame_observer.read().unwrap().is_none());
            assert!(
                !svc.runtime
                    .lock()
                    .unwrap()
                    .scene_recognizer
                    .has_references()
            );
        };
        reject();
        save(&manifest);
        let layout = dir.join("control_layouts.json");
        let verified = ReferenceFiles {
            dir: &dir,
            manifest: Some(load_and_verify_manifest(&dir).unwrap()),
        };
        fs::write(&layout, "{}").unwrap();
        assert!(verified.observer().is_err());
        reject();
        let entry = manifest
            .entries
            .iter_mut()
            .find(|e| e.relative_path == "control_layouts.json")
            .unwrap();
        entry.sha256 = uma_vision::sha256_file(&layout).unwrap();
        save(&manifest);
        reject();
        fs::copy(source.join("control_layouts.json"), &layout).unwrap();
        manifest = load_and_verify_manifest(&source).unwrap();
        manifest
            .entries
            .retain(|e| e.relative_path != "support_signatures.json");
        save(&manifest);
        reject();
        assert!(svc.attach_verified_vision_bundle(&source).unwrap() > 0);
        assert!(svc.frame_observer.read().unwrap().is_some());
        assert!(
            svc.runtime
                .lock()
                .unwrap()
                .scene_recognizer
                .has_references()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
