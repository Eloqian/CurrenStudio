use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

const VISION_REFS_DIRS: [&str; 3] = ["vision_refs", "data/vision_refs", "resources/vision_refs"];
const REQUIRED_VISION_FILES: &[&str] = &[
    "scene_signatures.json",
    "control_layouts.json",
    "support_signatures.json",
    "trainee_signatures.json",
    "partner_portrait_signatures.json",
    "skill_title_signatures.json",
    "uaf_roi_layout.json",
    "uaf_cn_lexicon.json",
];

#[derive(serde::Deserialize)]
struct VisionManifest {
    schema_version: u32,
    entries: Vec<VisionManifestEntry>,
}

#[derive(serde::Deserialize)]
struct VisionManifestEntry {
    relative_path: String,
    sha256: String,
}

fn valid_vision_refs_dir(dir: &Path) -> bool {
    let Ok(raw) = std::fs::read(dir.join("manifest.json")) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_slice::<VisionManifest>(&raw) else {
        return false;
    };
    if manifest.schema_version != 1 || manifest.entries.is_empty() {
        return false;
    }
    let mut seen = HashSet::new();
    for entry in &manifest.entries {
        let rel = Path::new(&entry.relative_path);
        let mut comps = rel.components();
        let single_normal = matches!(
            (comps.next(), comps.next()),
            (Some(Component::Normal(_)), None)
        );
        if !single_normal || !seen.insert(entry.relative_path.as_str()) {
            return false;
        }
        let file = dir.join(rel);
        let Ok(actual) = uma_engine::sha256_file(&file) else {
            return false;
        };
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            return false;
        }
    }
    REQUIRED_VISION_FILES
        .iter()
        .all(|name| seen.contains(*name))
}

pub(super) fn find_verified_vision_refs_in(bases: &[PathBuf]) -> Option<PathBuf> {
    bases
        .iter()
        .flat_map(|base| VISION_REFS_DIRS.map(|rel| base.join(rel)))
        .find(|dir| valid_vision_refs_dir(dir))
}

#[test]
fn incomplete_vision_refs_never_shadows_verified_bundle() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let root = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("vision-refs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let incomplete = root.join("first/vision_refs");
    let complete = root.join("second/resources/vision_refs");
    std::fs::create_dir_all(&incomplete).unwrap();
    std::fs::create_dir_all(&complete).unwrap();
    for name in ["scene_signatures.json", "support_signatures.json"] {
        std::fs::copy(source.join(name), incomplete.join(name)).unwrap();
    }
    for entry in std::fs::read_dir(&source).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::copy(entry.path(), complete.join(entry.file_name())).unwrap();
        }
    }
    let bases = [root.join("first"), root.join("second")];
    assert_eq!(find_verified_vision_refs_in(&bases), Some(complete.clone()));
    // Tampering a required companion file invalidates the bundle.
    std::fs::write(complete.join("uaf_roi_layout.json"), b"{}").unwrap();
    assert_eq!(find_verified_vision_refs_in(&bases), None);
    std::fs::remove_dir_all(root).unwrap();
}
