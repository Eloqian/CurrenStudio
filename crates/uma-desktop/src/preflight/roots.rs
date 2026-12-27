//! Native code has a narrower trust boundary than portable catalog and vision data.

use std::path::{Path, PathBuf};

pub(crate) struct SearchRoots {
    pub(super) data: Vec<PathBuf>,
    packaged_roots: Vec<PathBuf>,
    native_dirs: Vec<PathBuf>,
}

impl SearchRoots {
    pub(super) fn discover() -> Self {
        let configured = |name| {
            std::env::var(name)
                .ok()
                .map(|v| PathBuf::from(v.trim()))
                .filter(|p| !p.as_os_str().is_empty())
        };
        Self::new(
            configured("CURREN_DATA_DIR").as_deref(),
            configured("CURREN_INSTALL_ROOT").as_deref(),
            std::env::current_exe()
                .ok()
                .as_deref()
                .and_then(Path::parent),
            std::env::current_dir().ok().as_deref(),
            super::user_data_dir().as_deref(),
        )
    }

    pub(crate) fn new(
        data_dir: Option<&Path>,
        install: Option<&Path>,
        exe: Option<&Path>,
        cwd: Option<&Path>,
        user: Option<&Path>,
    ) -> Self {
        let mut data = Vec::new();
        let packaged_roots: Vec<_> = [install, exe].into_iter().flatten().map(Path::to_owned).collect();
        #[cfg(debug_assertions)]
        let mut packaged_roots = packaged_roots;
        let mut native_dirs = Vec::new();
        for dir in [data_dir, install, exe].into_iter().flatten() {
            data.push(dir.to_owned());
            if !dir.is_absolute() {
                continue;
            }
            let Ok(root) = dir.canonicalize() else {
                continue;
            };
            native_dirs.extend([root.join("sidecars"), root.join("bin"), root.clone()]);
            if Some(dir) == exe {
                let local = root.join("data");
                native_dirs.extend([local.join("sidecars"), local.join("bin"), local]);
            }
            #[cfg(debug_assertions)]
            if Some(dir) == install {
                native_dirs.push(root.join("native/build/Release"));
            }
        }
        if let Some(dir) = exe {
            data.push(dir.join("data"));
            #[cfg(debug_assertions)]
            if let Some(repo) = dir
                .ancestors()
                .skip(1)
                .take(2)
                .find(|p| p.join("Cargo.toml").is_file())
            {
                packaged_roots.push(repo.to_owned());
                data.push(repo.to_owned());
            }
        }
        if let Some(dir) = cwd {
            data.extend([dir.to_owned(), dir.join("data")]);
        }
        data.extend(user.map(Path::to_owned));
        Self { data, native_dirs, packaged_roots }
    }

    pub(super) fn packaged(&self, name: &str) -> Option<PathBuf> {
        self.packaged_roots.iter().map(|dir| dir.join("resources").join(name)).find(|dir| dir.exists())
    }

    pub(super) fn native_file(&self, names: &[&str]) -> Option<PathBuf> {
        self.native_dirs.iter().find_map(|dir| {
            names.iter().find_map(|name| {
                let file = dir.join(name);
                // Reject links or junctions that redirect a trusted candidate elsewhere.
                (file.is_file() && file.canonicalize().ok().as_ref() == Some(&file)).then_some(file)
            })
        })
    }
}

#[test]
fn only_explicit_install_and_exe_roots_supply_native_code() {
    use super::run_preflight_with_roots;
    use std::fs;
    let base = std::env::current_exe()
        .unwrap()
        .with_file_name(format!("native-roots-{}", std::process::id()));
    let cwd = base.join("cwd");
    let install = base.join("install");
    let app = base.join("app");
    let data = base.join("data");
    let names = [
        "onnxruntime.dll",
    ];
    for root in [&cwd, &install, &app, &data] {
        fs::create_dir_all(root.join("sidecars")).unwrap();
        for name in names {
            fs::write(root.join("sidecars").join(name), b"stub").unwrap();
        }
    }
    let inspect = |data, install, exe| {
        let roots = SearchRoots::new(data, install, exe, Some(&cwd), None);
        run_preflight_with_roots(true, &roots)
    };
    let untrusted = inspect(Some(Path::new(".")), None, None);
    assert!(!untrusted.ort_dll_found);
    for (report, root) in [
        (inspect(None, None, Some(&app)), &app),
        (inspect(None, Some(&install), Some(&app)), &install),
        (inspect(Some(&data), Some(&install), Some(&app)), &data),
    ] {
        for (key, name) in ["ort_dll"]
            .into_iter()
            .zip(names)
        {
            assert_eq!(
                Path::new(&report.resolved_paths[key]),
                root.join("sidecars").join(name).canonicalize().unwrap()
            );
        }
    }
    fs::remove_dir_all(base).unwrap();
}
