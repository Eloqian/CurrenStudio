//! Manifest-backed asset loader with provenance and SHA256 verification.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uma_core::ScenarioKind;

pub const SUPPORTED_MANIFEST_SCHEMA: u32 = 1;

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("failed to read asset file {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid manifest JSON: {0}")]
    ManifestParse(#[from] serde_json::Error),
    #[error("unsupported manifest schema version: {0}")]
    UnsupportedSchema(u32),
    #[error("asset path escapes root: {0}")]
    PathEscape(String),
    #[error("missing or ambiguous asset in package: {0}")]
    InvalidPackage(String),
    #[error("SHA256 mismatch for {id} ({path}): expected {expected}, got {actual}")]
    HashMismatch {
        id: String,
        path: String,
        expected: String,
        actual: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Template,
    Catalog,
    SkillModel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetEntry {
    pub id: String,
    pub kind: AssetKind,
    #[serde(default)]
    pub scenario: Option<ScenarioKind>,
    pub relative_path: String,
    pub sha256: String,
    pub source: String,
    pub license: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetManifest {
    pub schema_version: u32,
    pub entries: Vec<AssetEntry>,
}

pub fn sha256_file(path: &Path) -> Result<String, AssetError> {
    let bytes = fs::read(path).map_err(|e| AssetError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

fn read_manifest(root: &Path) -> Result<AssetManifest, AssetError> {
    let manifest_path = root.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path).map_err(|e| AssetError::Io {
        path: manifest_path.display().to_string(),
        source: e,
    })?;
    let manifest: AssetManifest = serde_json::from_str(&raw)?;
    if manifest.schema_version != SUPPORTED_MANIFEST_SCHEMA {
        return Err(AssetError::UnsupportedSchema(manifest.schema_version));
    }
    Ok(manifest)
}

pub fn load_and_verify_manifest(root: &Path) -> Result<AssetManifest, AssetError> {
    verify_manifest(root, read_manifest(root)?)
}

/// An older installation can keep its original manifest after retiring the
/// bundled UAF network. No remaining model or skill file depends on it.
pub fn load_and_verify_skill_manifest(root: &Path) -> Result<AssetManifest, AssetError> {
    let mut manifest = read_manifest(root)?;
    manifest.entries.retain(|entry| {
        !(entry.id == "uaf_breeder" && entry.relative_path == "uaf_breeder.onnx"
            && entry.kind == AssetKind::SkillModel && entry.scenario == Some(ScenarioKind::Uaf))
    });
    verify_manifest(root, manifest)
}

fn verify_manifest(root: &Path, manifest: AssetManifest) -> Result<AssetManifest, AssetError> {
    let canon_root = canonical(root)?;
    for entry in &manifest.entries {
        verify_entry(&canon_root, entry)?;
    }
    Ok(manifest)
}

pub(crate) fn canonical(path: &Path) -> Result<PathBuf, AssetError> {
    path.canonicalize().map_err(|source| AssetError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn member_path(root: &Path, entry: &AssetEntry) -> Result<PathBuf, AssetError> {
    let path = canonical(&root.join(&entry.relative_path))?;
    if !path.starts_with(root) {
        return Err(AssetError::PathEscape(entry.relative_path.clone()));
    }
    Ok(path)
}

/// Read catalog members atomically with respect to their checksums: the parser receives
/// the same bytes that were hashed, even if a local edit replaces a file concurrently.
pub fn read_catalog_members(root: &Path, expected: &[(&str, &str)]) -> Result<std::collections::BTreeMap<String, Vec<u8>>, AssetError> {
    let manifest = read_manifest(root)?;
    if manifest.entries.len() != expected.len() {
        return Err(AssetError::InvalidPackage("game data member count".into()));
    }
    let root = canonical(root)?;
    let mut files = std::collections::BTreeMap::new();
    for &(id, name) in expected {
        let entry = manifest.entries.iter().find(|e| e.id == id && e.relative_path == name && e.kind == AssetKind::Catalog
            && !e.source.trim().is_empty() && !e.license.trim().is_empty())
            .ok_or_else(|| AssetError::InvalidPackage(name.into()))?;
        let path = member_path(&root, entry)?;
        let bytes = fs::read(&path).map_err(|source| AssetError::Io {path: path.display().to_string(), source})?;
        let actual = hex::encode(Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            return Err(AssetError::HashMismatch {id:id.into(),path:name.into(),expected:entry.sha256.clone(),actual});
        }
        files.insert(name.to_owned(),bytes);
    }
    Ok(files)
}

fn verify_entry(root: &Path, entry: &AssetEntry) -> Result<(), AssetError> {
    let path = member_path(root, entry)?;
    let actual = sha256_file(&path)?;
    if !actual.eq_ignore_ascii_case(&entry.sha256) {
        return Err(AssetError::HashMismatch {
            id: entry.id.clone(),
            path: entry.relative_path.clone(),
            expected: entry.sha256.clone(),
            actual,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("uma_assets_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manifest_verifies_valid_assets_and_rejects_corruption() {
        let root = temp_dir("verify");
        let file = root.join("catalog.json");
        fs::write(&file, b"{\"skills\":[]}").unwrap();
        let digest = sha256_file(&file).unwrap();

        let manifest = AssetManifest {
            schema_version: 1,
            entries: vec![AssetEntry {
                id: "skills".into(),
                kind: AssetKind::Catalog,
                scenario: Some(ScenarioKind::Uaf),
                relative_path: "catalog.json".into(),
                sha256: digest,
                source: "official_db".into(),
                license: "local_reference".into(),
            }],
        };
        fs::write(
            root.join("manifest.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let loaded = load_and_verify_manifest(&root).unwrap();
        assert_eq!(loaded.entries.len(), 1);

        fs::write(&file, b"tampered").unwrap();
        let err = load_and_verify_manifest(&root).unwrap_err();
        assert!(matches!(err, AssetError::HashMismatch { .. }));

        let bad_schema = AssetManifest {
            schema_version: 99,
            entries: Vec::new(),
        };
        fs::write(
            root.join("manifest.json"),
            serde_json::to_string_pretty(&bad_schema).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            load_and_verify_manifest(&root),
            Err(AssetError::UnsupportedSchema(99))
        ));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn verify_shipped_skill_models_manifest() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/models");
        let manifest = load_and_verify_manifest(&dir).unwrap();
        assert_eq!(manifest.entries.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(),
            ["breeder_priors_v1"]);
        assert!(manifest.entries.iter().all(|e| e.kind == AssetKind::SkillModel));
        assert!(manifest.entries.iter().all(|e| e.license == "GPL-3.0-only"));
    }
}
