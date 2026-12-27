//! Compare only verified snapshots of the same account and club on the same game day.
use super::*;
use crate::daily_flow::wait;
use crate::runtime_parity::daily_persistence::server_day;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uma_core::ServerRegion;
use uma_device::{mumu_probe_report::sha256_bytes, write_file_atomic};

#[derive(Debug, Serialize)]
pub struct ClubAuditReport {
    pub members: Vec<MemberFanDelta>,
    pub csv: String,
    #[serde(skip)]
    scope: String,
}

#[derive(Serialize, Deserialize)]
struct History {
    scope: String,
    members: Vec<MemberFanDelta>,
}

pub(crate) struct ClubSession {
    directory: Option<PathBuf>,
    previous: Option<Arc<ClubAuditReport>>,
    active: Option<(String, ClubFanAuditFlow)>,
}

impl ClubSession {
    pub(super) fn new(
        config: Option<&Path>,
        previous: Option<Arc<ClubAuditReport>>,
    ) -> Self {
        Self {
            directory: config.and_then(Path::parent).map(|base| base.join("club")),
            previous,
            active: None,
        }
    }

    pub(super) fn decide(
        &mut self,
        scene: SceneId,
        obs: &StandaloneObservation,
        account: Option<&str>,
        now_ms: u64,
    ) -> ActionIntent {
        if scene != SceneId::ClubMembers {
            return wait("await club members");
        }
        let (Some(account), Some(club)) = (
            account.map(str::trim).filter(|s| !s.is_empty()),
            obs.club_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) else {
            return crate::scenarios::stop("club audit requires verified account and club");
        };
        let Ok(cn_day) = u32::try_from(server_day(ServerRegion::Cn, now_ms)) else {
            return crate::scenarios::stop("invalid club audit day");
        };
        let scope = ClubAuditScope {
            account,
            club,
            cn_day,
        };
        let key = sha256_bytes(format!("{}:{account}{club}", account.len()).as_bytes());
        let path = self
            .directory
            .as_ref()
            .map(|root| root.join(format!("{key}.json")));
        let key = format!("{key}-{cn_day}");
        if self.active.is_none() {
            let saved = match path.as_deref().map(std::fs::read) {
                Some(Ok(bytes)) => match serde_json::from_slice::<History>(&bytes) {
                    Ok(history) => Some(history),
                    Err(_) => return crate::scenarios::stop("invalid club audit history"),
                },
                Some(Err(err)) if err.kind() != std::io::ErrorKind::NotFound => {
                    return crate::scenarios::stop("unable to read club audit history");
                }
                _ => None,
            };
            let prior = saved
                .as_ref()
                .map(|h| (&h.scope, &h.members))
                .or_else(|| self.previous.as_ref().map(|h| (&h.scope, &h.members)))
                .filter(|(old, _)| **old == key)
                .map(|(_, members)| (scope, members.as_slice()));
            self.active = Some((key.clone(), ClubFanAuditFlow::scoped(scope, prior)));
        }
        let (owner, flow) = self.active.as_mut().expect("initialized audit");
        if *owner != key {
            return crate::scenarios::stop("club audit scope changed");
        }
        let intent = flow.decide(scene, &obs.members, obs.next_members, obs.last_members_page);
        if let ActionIntent::Stop { reason } = &intent
            && reason == "club fan audit complete"
            && let Some(path) = path
        {
            let history = History {
                scope: key,
                members: flow.members(),
            };
            let saved = serde_json::to_string(&history)
                .map_err(|err| err.to_string())
                .and_then(|json| write_file_atomic(&path, &json));
            if saved.is_err() {
                return crate::scenarios::stop("unable to persist club audit");
            }
        }
        intent
    }

    pub(crate) fn report(&self) -> ClubAuditReport {
        let (scope, flow) = self.active.as_ref().expect("completed audit");
        ClubAuditReport {
            scope: scope.clone(),
            members: flow.members(),
            csv: flow.to_csv(),
        }
    }
}
