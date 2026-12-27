//! Pictures of the game, downloaded once as a pack of their own. Neither the repository nor the release holds them.
//! They lie in `art_pack/<version>` beside the settings. Pictures the player put into `skill_icons` and
//! `card_art` are never touched and are shown first.

mod fetch;
mod source;
#[cfg(test)]
mod tests;
mod unpack;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::EngineService;
pub use source::ArtPackSource;

const FOLDER: &str = "art_pack";
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtPackState {
    /// Nothing was started, or this program has no address to ask.
    #[default]
    None,
    Loading,
    Ready,
    Failed,
    /// The player switched the download off.
    Off,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtPackStatus {
    pub state: ArtPackState,
    /// The installed pack. An older one is shown in every state until the new one is complete.
    pub version: Option<u32>,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub reason_code: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("not reachable: {0}")]
    Unreachable(String),
    #[error("not the expected file: {0}")]
    WrongFile(String),
    #[error("not saved: {0}")]
    NotSaved(String),
    #[error("switched off meanwhile")]
    Stopped,
}

impl From<reqwest::Error> for Failure {
    fn from(error: reqwest::Error) -> Self {
        Self::Unreachable(format!("{error:?}"))
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::NotSaved(error.to_string())
    }
}

#[derive(Default)]
struct Shared {
    place: Option<(PathBuf, ArtPackSource)>,
    /// Number of the latest download. An earlier one that is still running changes nothing any more.
    job: u64,
    status: ArtPackStatus,
}

#[derive(Default)]
pub(crate) struct ArtPack {
    shared: Mutex<Shared>,
    /// Held while a pack is written, so two downloads never write into one folder.
    installing: Mutex<()>,
}

impl ArtPack {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().expect("art pack poisoned")
    }

    pub(crate) fn status(&self) -> ArtPackStatus {
        self.shared().status.clone()
    }

    pub(crate) fn picture(&self, folder: &str, file: &str) -> Option<Vec<u8>> {
        let path = {
            let shared = self.shared();
            unpack::folder(&shared.place.as_ref()?.0, shared.status.version?).join(folder).join(file)
        };
        std::fs::read(path).ok()
    }
}

struct Job {
    pack: Arc<ArtPack>,
    id: u64,
    root: PathBuf,
    source: ArtPackSource,
    changed: Box<dyn Fn() + Send>,
}

impl Job {
    /// False once a later job or the player's switch took over.
    fn update(&self, change: impl FnOnce(&mut ArtPackStatus)) -> bool {
        let mut shared = self.pack.shared();
        let current = shared.job == self.id;
        if current {
            change(&mut shared.status);
        }
        current
    }

    async fn try_address(&self, address: &str) -> Result<(), Failure> {
        let told = std::cell::Cell::new(None::<Instant>);
        let pack = fetch::download(address, &self.source, |received| {
            let current = self.update(|status| status.received_bytes = received);
            if current && told.get().is_none_or(|at| at.elapsed() >= PROGRESS_EVERY) {
                told.set(Some(Instant::now()));
                (self.changed)();
            }
            current
        })
        .await?;
        let _installing = self.pack.installing.lock().expect("art pack install poisoned");
        if !self.update(|_| {}) {
            return Err(Failure::Stopped);
        }
        unpack::install(&pack, &self.root, self.source.version)
    }

    async fn fetch(&self) -> Result<(), Failure> {
        let mut addresses: Vec<&String> = self.source.addresses.iter().collect();
        let mut last = Failure::Stopped;
        for wait in std::iter::once(Duration::ZERO).chain(self.source.retry_waits.iter().copied()) {
            tokio::time::sleep(wait).await;
            let mut again = Vec::new();
            for address in addresses {
                if !self.update(|status| status.received_bytes = 0) {
                    return Err(Failure::Stopped);
                }
                match self.try_address(address).await {
                    Err(failure @ (Failure::Unreachable(_) | Failure::WrongFile(_))) => {
                        tracing::info!(address, %failure, "picture pack not loaded");
                        // The same address would give the same wrong file.
                        if matches!(failure, Failure::Unreachable(_)) {
                            again.push(address);
                        }
                        last = failure;
                    }
                    done => return done,
                }
            }
            if again.is_empty() {
                break;
            }
            addresses = again;
        }
        Err(last)
    }

    fn run(self) {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(Failure::from)
            .and_then(|runtime| runtime.block_on(self.fetch()));
        let (state, reason) = match &result {
            Ok(()) => (ArtPackState::Ready, None),
            Err(Failure::Stopped) => return,
            Err(Failure::Unreachable(_)) => (ArtPackState::Failed, Some("art_pack_unreachable")),
            Err(Failure::WrongFile(_)) => (ArtPackState::Failed, Some("art_pack_wrong_file")),
            Err(Failure::NotSaved(_)) => (ArtPackState::Failed, Some("art_pack_not_saved")),
        };
        // Switched off while the last files were written: the pack is complete all the same.
        if result.is_ok() {
            self.pack.shared().status.version = Some(self.source.version);
        }
        self.update(|status| {
            status.state = state;
            status.reason_code = reason.map(str::to_owned);
        });
        (self.changed)();
        match result {
            Ok(()) => tracing::info!(public_event = "Picture pack ready", version = self.source.version, "picture pack ready"),
            Err(failure) => tracing::warn!(public_event = "Picture pack not loaded", %failure, "picture pack not loaded"),
        }
    }
}

impl EngineService {
    /// Called once at the start, after the settings path is known. Returns at once, the work has its own thread.
    pub fn start_art_pack(&self, source: ArtPackSource) {
        let settings = self.runtime.lock().expect("runtime mutex poisoned").config_path.clone();
        let Some(root) = settings.as_deref().and_then(Path::parent).map(|dir| dir.join(FOLDER)) else { return };
        {
            let mut shared = self.art_pack.shared();
            shared.status.version = unpack::installed(&root);
            shared.place = Some((root, source));
        }
        self.fetch_art_pack();
    }

    /// Brings the download in line with the setting. It also starts a failed one again.
    pub fn fetch_art_pack(&self) {
        let wanted = self.config.read().expect("config rwlock poisoned").ops.download_pictures;
        let job = {
            let mut shared = self.art_pack.shared();
            let Shared { place, job, status } = &mut *shared;
            let state = match place {
                _ if !wanted => ArtPackState::Off,
                None => ArtPackState::None,
                Some((_, source)) if status.version.is_some_and(|version| version >= source.version) => ArtPackState::Ready,
                Some((_, source)) if source.addresses.is_empty() => ArtPackState::None,
                Some(_) if status.state == ArtPackState::Loading => return,
                Some(_) => ArtPackState::Loading,
            };
            *job += 1;
            let start = place.as_ref().filter(|_| state == ArtPackState::Loading);
            *status = ArtPackStatus {
                state,
                version: status.version,
                total_bytes: start.map_or(0, |(_, source)| source.size),
                ..ArtPackStatus::default()
            };
            start.map(|(root, source)| (*job, root.clone(), source.clone()))
        };
        self.notify_state_change();
        let Some((id, root, source)) = job else { return };
        let (tx, seq) = (Arc::clone(&self.state_watch_tx), Arc::clone(&self.state_rev_seq));
        let changed = Box::new(move || {
            let _ = tx.send(seq.fetch_add(1, Ordering::AcqRel) + 1);
        });
        let job = Job { pack: Arc::clone(&self.art_pack), id, root, source, changed };
        std::thread::Builder::new().name("art-pack".into()).spawn(move || job.run()).expect("start the art pack thread");
    }
}
