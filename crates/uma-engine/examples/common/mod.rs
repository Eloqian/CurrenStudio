use std::path::{Path, PathBuf};

pub fn packaged_resources() -> PathBuf {
    std::env::var_os("CURREN_INSTALL_ROOT")
        .filter(|root| !root.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .join("resources")
}
