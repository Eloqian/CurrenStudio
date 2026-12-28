//! Fetches a newer version of the program and hands its installer to the desktop program.
//! A version counts only when its maker signed it: `tools/sign_release.py` writes `update.json` for every release.
//! The installer lies in `update` beside the settings until the new version has started.

mod signed;
mod source;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::download::{self, Expected, Failure};
use crate::parity_ops::parse_semver;
use crate::{ControlError, EngineService, SessionRunStatus, sha256_file};
pub use source::UpdateSource;

const FOLDER: &str = "update";
/// Holds the version that is being installed. The next start compares it with its own.
const PENDING: &str = "installing.txt";
const DESCRIPTION: &str = "update.json";
const DESCRIPTION_LIMIT: usize = 4096;
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    #[default]
    None,
    Loading,
    /// The installer is there and signed.
    Ready,
    /// The program is about to close.
    Installing,
    /// This is the first start of a version that was installed from within the program.
    Installed,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// The version the state is about.
    pub version: Option<String>,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub reason_code: Option<String>,
    /// False for a copy that was not installed, and in the browser window. They are updated by hand.
    pub can_install: bool,
}

/// Starts the installer and closes the program.
pub type InstallUpdate = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

struct Place {
    root: PathBuf,
    source: UpdateSource,
    install: InstallUpdate,
}

#[derive(Debug, Clone)]
struct Setup {
    file: PathBuf,
    sha256: String,
}

#[derive(Default)]
struct Shared {
    place: Option<Arc<Place>>,
    /// Number of the latest download. An earlier one that is still running changes nothing any more.
    job: u64,
    status: UpdateStatus,
    setup: Option<Setup>,
}

#[derive(Default)]
pub(crate) struct SelfUpdate(Mutex<Shared>);

impl SelfUpdate {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().expect("self update poisoned")
    }

    pub(crate) fn status(&self) -> UpdateStatus {
        self.shared().status.clone()
    }

    pub(crate) fn closes_program(&self) -> bool {
        self.shared().status.state == UpdateState::Installing
    }
}

impl Shared {
    fn set(&mut self, state: UpdateState, version: Option<String>, reason: Option<&str>) {
        self.setup = None;
        self.status = UpdateStatus {
            state,
            version,
            reason_code: reason.map(str::to_owned),
            can_install: self.place.is_some(),
            ..UpdateStatus::default()
        };
    }
}

fn newer(version: &str, than: &str) -> bool {
    matches!((parse_semver(version), parse_semver(than)), (Some(a), Some(b)) if a > b)
}

fn setup_name(version: &str) -> String {
    format!("CurrenStudio-{version}-setup.exe")
}

/// What the last installation left: its result, and installers that are of no use any more.
fn tidy(root: &Path, current: &str) -> Option<String> {
    let pending = root.join(PENDING);
    let tried = std::fs::read_to_string(&pending).ok().filter(|version| parse_semver(version).is_some());
    let _ = std::fs::remove_file(pending);
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let version = name.to_str().and_then(|n| n.strip_prefix("CurrenStudio-")).and_then(|n| n.split_once("-setup.exe"));
        if let Some((version, rest)) = version
            && (!rest.is_empty() || !newer(version, current))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    tried
}

struct Job {
    update: Arc<SelfUpdate>,
    id: u64,
    place: Arc<Place>,
    version: String,
    changed: Box<dyn Fn() + Send>,
}

impl Job {
    /// False once a later job or the player took over.
    fn update(&self, change: impl FnOnce(&mut Shared)) -> bool {
        let mut shared = self.update.shared();
        let current = shared.job == self.id;
        if current {
            change(&mut shared);
        }
        current
    }

    async fn try_address(&self, address: &str) -> Result<Setup, Failure> {
        let address = format!("{address}/v{}", self.version);
        let description = download::small(&format!("{address}/{DESCRIPTION}"), DESCRIPTION_LIMIT).await?;
        let release = signed::read(&description, &self.place.source.key, &self.version)?;
        let name = setup_name(&self.version);
        let setup = Setup { file: self.place.root.join(&name), sha256: release.sha256 };
        // Fetched before, by a program that was closed since.
        if sha256_file(&setup.file).is_ok_and(|sha256| sha256 == setup.sha256) {
            return Ok(setup);
        }
        if !self.update(|shared| (shared.status.received_bytes, shared.status.total_bytes) = (0, release.size)) {
            return Err(Failure::Stopped);
        }
        let told = std::cell::Cell::new(None::<Instant>);
        let expected = Expected { size: release.size, sha256: &setup.sha256 };
        let data = download::download(&format!("{address}/{name}"), expected, |received| {
            let current = self.update(|shared| shared.status.received_bytes = received);
            if current && told.get().is_none_or(|at| at.elapsed() >= PROGRESS_EVERY) {
                told.set(Some(Instant::now()));
                (self.changed)();
            }
            current
        })
        .await?;
        std::fs::create_dir_all(&self.place.root)?;
        let part = self.place.root.join(format!("{name}.{}", self.id));
        std::fs::write(&part, data)?;
        std::fs::rename(part, &setup.file)?;
        Ok(setup)
    }

    fn run(self) {
        let source = &self.place.source;
        let result = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(Failure::from).and_then(|runtime| {
            runtime.block_on(download::first_good(&source.addresses, &source.retry_waits, async |address: &str| self.try_address(address).await))
        });
        match &result {
            Ok(_) => tracing::info!(public_event = "Update ready", version = self.version, "update ready"),
            Err(failure) => tracing::warn!(public_event = "Update not loaded", version = self.version, %failure, "update not loaded"),
        }
        let version = Some(self.version.clone());
        self.update(|shared| match result {
            Ok(setup) => {
                shared.set(UpdateState::Ready, version, None);
                shared.setup = Some(setup);
            }
            Err(Failure::Stopped) => {}
            Err(Failure::Unreachable(_)) => shared.set(UpdateState::Failed, version, Some("update_unreachable")),
            Err(Failure::WrongFile(_)) => shared.set(UpdateState::Failed, version, Some("update_wrong_file")),
            Err(Failure::NotSaved(_)) => shared.set(UpdateState::Failed, version, Some("update_not_saved")),
        });
        (self.changed)();
    }
}

impl EngineService {
    /// Called once at the start by an installed program, after the settings path is known.
    pub fn start_updates(&self, source: UpdateSource, install: InstallUpdate) {
        let settings = self.runtime.lock().expect("runtime mutex poisoned").config_path.clone();
        let Some(root) = settings.as_deref().and_then(Path::parent).map(|dir| dir.join(FOLDER)) else { return };
        let tried = tidy(&root, &source.current);
        {
            let mut shared = self.self_update.shared();
            let installed = tried.as_ref().is_some_and(|version| !newer(version, &source.current));
            shared.place = Some(Arc::new(Place { root, source, install }));
            match tried {
                None => shared.set(UpdateState::None, None, None),
                Some(version) if installed => shared.set(UpdateState::Installed, Some(version), None),
                Some(version) => shared.set(UpdateState::Failed, Some(version), Some("update_not_installed")),
            }
        }
        self.notify_state_change();
    }

    /// The page moved into a browser window, which the program cannot close for an update.
    pub fn end_updates(&self) {
        {
            let mut shared = self.self_update.shared();
            shared.job += 1;
            shared.place = None;
            shared.set(UpdateState::None, None, None);
        }
        self.notify_state_change();
    }

    /// Fetches this version in the background. Nothing happens when it is already there or on its way.
    pub fn fetch_update(&self, version: &str) -> Result<(), ControlError> {
        let [major, minor, patch] = parse_semver(version).ok_or_else(|| ControlError::InvalidRequest("not a version".into()))?;
        let version = format!("{major}.{minor}.{patch}");
        let (id, place) = {
            let mut shared = self.self_update.shared();
            let place = Arc::clone(shared.place.as_ref().ok_or(ControlError::Update("update_manual_only"))?);
            if !newer(&version, &place.source.current) {
                return Err(ControlError::InvalidRequest("not a newer version".into()));
            }
            let UpdateStatus { state, version: known, .. } = &shared.status;
            if *state == UpdateState::Installing
                || matches!(state, UpdateState::Loading | UpdateState::Ready) && known.as_ref() == Some(&version)
            {
                return Ok(());
            }
            shared.job += 1;
            shared.set(UpdateState::Loading, Some(version.clone()), None);
            (shared.job, place)
        };
        self.notify_state_change();
        let (tx, seq) = (Arc::clone(&self.state_watch_tx), Arc::clone(&self.state_rev_seq));
        let changed = Box::new(move || {
            let _ = tx.send(seq.fetch_add(1, Ordering::AcqRel) + 1);
        });
        let job = Job { update: Arc::clone(&self.self_update), id, place, version, changed };
        std::thread::Builder::new().name("self-update".into()).spawn(move || job.run()).expect("start the update thread");
        Ok(())
    }

    /// Ends a download. What is already there stays.
    pub fn cancel_update(&self) {
        {
            let mut shared = self.self_update.shared();
            if shared.status.state != UpdateState::Loading {
                return;
            }
            shared.job += 1;
            shared.set(UpdateState::None, None, None);
        }
        self.notify_state_change();
    }

    /// Installs the fetched version and closes the program. Refused while anything plays or watches the game.
    pub fn install_update(&self) -> Result<(), ControlError> {
        // Every start of a run, a tool or the follow mode takes this reservation, and is refused from `Installing` on.
        let device = self.reserve_device().map_err(|_| ControlError::DeviceBusy)?;
        let now = self.snapshot();
        if matches!(now.run_status, SessionRunStatus::Running | SessionRunStatus::Paused { .. }) || now.follow.is_some() || now.active_tool.is_some() {
            return Err(ControlError::SessionConflict);
        }
        let (place, setup, version) = {
            let mut shared = self.self_update.shared();
            let (UpdateState::Ready, Some(setup), Some(place), Some(version)) =
                (shared.status.state, shared.setup.clone(), shared.place.clone(), shared.status.version.clone())
            else {
                return Err(ControlError::Update("update_not_ready"));
            };
            shared.status.state = UpdateState::Installing;
            (place, setup, version)
        };
        drop(device);
        self.notify_state_change();
        let result = self.hand_over(&place, &setup, &version);
        if let Err(ControlError::Update(reason)) = &result {
            let _ = std::fs::remove_file(place.root.join(PENDING));
            self.self_update.shared().set(UpdateState::Failed, Some(version), Some(reason));
            self.notify_state_change();
        }
        result
    }

    fn hand_over(&self, place: &Place, setup: &Setup, version: &str) -> Result<(), ControlError> {
        // It may have lain there for days.
        if !sha256_file(&setup.file).is_ok_and(|sha256| sha256 == setup.sha256) {
            return Err(ControlError::Update("update_wrong_file"));
        }
        std::fs::write(place.root.join(PENDING), version).map_err(|_| ControlError::Update("update_not_saved"))?;
        (place.install)(&setup.file).map_err(|error| {
            tracing::warn!(public_event = "Update not started", %error, "update not started");
            ControlError::Update("update_not_started")
        })
    }
}
