fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some()
        && let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR")
    {
        let root = std::path::Path::new(&manifest);
        let dist = root.join("../../frontend/dist");
        for p in [dist.clone(), dist.join("index.html"), dist.join("assets")] {
            if p.exists() {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
        for icon in ["icons/icon.ico", "icons/128x128.png", "icons/32x32.png"] {
            let p = root.join(icon);
            if p.is_file() {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
    }
    tauri_build::build();
}
