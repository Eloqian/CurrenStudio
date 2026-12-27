use super::*;
use crate::{
    CommittedAlerts, ExtendedAlertTopic as Topic, OpsDecision, OpsNotice, SessionRunStatus,
    WebhookNotifier,
};
use uma_vision::universal_modal as modal;
use uma_core::NotificationConfig;

const SERVER_DOWN_SUBPAGE: u16 = 0xF800 + modal::SERVER_DOWN_TAG;

pub(crate) struct Notices {
    pub config: NotificationConfig,
    sent: Arc<tokio::sync::Mutex<CommittedAlerts>>,
    transition: u64,
}

impl Notices {
    pub fn new(config: NotificationConfig) -> Self {
        Self {
            config,
            sent: Default::default(),
            transition: 0,
        }
    }

    pub fn send(
        &self,
        topic: Topic,
        occurrence: String,
        title: String,
        body: String,
        now_ms: u64,
    ) {
        if !WebhookNotifier::has_channel(&self.config) {
            return;
        }
        let cfg = self.config.clone();
        let sent = Arc::clone(&self.sent);
        std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                let notifier = WebhookNotifier::new(&cfg);
                if let Err(error) = sent
                    .lock()
                    .await
                    .dispatch_titled(
                        &notifier,
                        topic,
                        &occurrence,
                        &title,
                        &body,
                        now_ms,
                        cfg.notify_lifecycle,
                    )
                    .await
                {
                    tracing::warn!(%error, "notification failed");
                }
            });
        });
    }
}

pub(crate) struct OpsFrame<'a> {
    pub screen: &'a ScreenSnapshot,
    pub subpage: Option<u16>,
    pub button: Option<(i32, i32)>,
    pub login_exit: bool,
    pub takeover: bool,
    pub crashed: bool,
    pub pending: bool,
    pub now_ms: u64,
    pub delay: u64,
}

/// Dialogs of the client that the script never answers.
fn held_notice(subpage: Option<u16>) -> Option<OpsNotice> {
    Some(OpsNotice::Held(match subpage?.checked_sub(0xF800)? {
        modal::MAINTENANCE_TAG => crate::MAINTENANCE,
        modal::CLIENT_UPDATE_TAG => crate::CLIENT_UPDATE,
        modal::CONFLICT_HOLD_TAG => crate::CONFLICT_UNREAD,
        modal::PARENT_GONE_TAG => crate::PARENT_GONE,
        modal::SAVE_VOID_TAG => crate::SAVE_VOID,
        _ => return None,
    }))
}

impl RuntimeController {
    pub(crate) fn notify_lifecycle(&mut self, status: &SessionRunStatus, now: u64) {
        if !self.notices.config.notify_lifecycle {
            return;
        }
        let Some((topic, title, body)) = crate::parity_ops::format_lifecycle_notice(
            status,
            self.daily.is_some(),
            self.parity.last_run_summary.as_deref(),
        ) else {
            return;
        };
        self.notices.transition += 1;
        self.notices.send(
            topic,
            format!("transition-{}", self.notices.transition),
            title,
            body,
            now,
        );
    }

    fn hold_daily(&mut self, now_ms: u64) {
        if let Some(daily) = &mut self.daily {
            daily.hold(now_ms);
        }
    }

    pub(crate) fn ops_intent(&mut self, f: OpsFrame<'_>) -> (Option<String>, Option<ActionIntent>) {
        let screen = f.screen;
        let minutes = ((f.now_ms / 60_000) as i64 + self.tz_offset_minutes).rem_euclid(1440);
        let hhmm = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        let notice = match (screen.scene, f.subpage) {
            _ if f.takeover && f.login_exit && !f.pending => OpsNotice::LoginConflict,
            _ if f.takeover => OpsNotice::Takeover,
            (_, Some(AUTH_HOLD_SUBPAGE)) => OpsNotice::Credential,
            _ if let Some(held) = held_notice(f.subpage) => held,
            (_, Some(SERVER_DOWN_SUBPAGE)) => OpsNotice::ServerDown,
            (_, Some(0xF807)) => OpsNotice::ReturnToTitle,
            _ if self.universal_loading => OpsNotice::Loading,
            (SceneId::ConnectionError, _) | (_, Some(0xF806)) => match OpsNotice::retry(f.delay) {
                Ok(retry) => retry,
                Err(reason) => {
                    return (
                        None,
                        Some(ActionIntent::Stop {
                            reason: reason.into(),
                        }),
                    );
                }
            },
            (SceneId::DownloadPrompt, _) => OpsNotice::Update,
            (SceneId::Unknown, _) => OpsNotice::Unknown,
            (SceneId::StartupLogo | SceneId::TitleStart, _) => OpsNotice::Starting,
            _ => OpsNotice::Connected,
        };
        let decision = self
            .ops
            .decide_notice(&hhmm, f.now_ms, notice, f.crashed, f.pending);
        let label = match &decision {
            Ok(OpsDecision::Continue) => None,
            Ok(d) => Some(format!("{d:?}")),
            Err(reason) => Some((*reason).to_owned()),
        };
        match decision {
            Ok(OpsDecision::RelaunchGame) if !f.crashed => self.recovery.note_outage(),
            // The page behind the dialog and its spinner did not stall while the line was down.
            Ok(OpsDecision::WaitForGame | OpsDecision::Relogin | OpsDecision::ReturnToTitle
                | OpsDecision::ReloginCooldown { .. }) if !f.crashed => {
                self.router.skip_watchdog_time(self.recovery.gap_ms);
                self.hold_daily(f.now_ms);
            }
            // Nothing is done during a rest, an update or a maintenance, so the page has no reason to move.
            Ok(OpsDecision::ScheduledBreak | OpsDecision::WaitForUpdate | OpsDecision::WaitForServer) => {
                self.router.note_sweep_progress(f.now_ms);
                self.vision_sweeper.reset();
                self.hold_daily(f.now_ms);
            }
            _ => {}
        }
        self.recovery.on_ops_decision(label.as_deref());
        if matches!(
            label.as_deref(),
            Some(
                "ScheduledBreak"
                    | "IdleSleep"
                    | "WaitForUpdate"
                    | "AccountTakeoverPaused"
            )
        ) {
            self.reset_scene_history();
        }
        let intent = label.as_ref().map(|reason| match decision {
            Ok(OpsDecision::Relogin | OpsDecision::ReturnToTitle)
                if screen.stable
                    && screen.confidence > 0.0
                    && let Some((x, y)) = f.button =>
            {
                ActionIntent::Tap {
                    x,
                    y,
                    reason: if decision == Ok(OpsDecision::ReturnToTitle) {
                        "return to title"
                    } else {
                        "relogin"
                    }
                    .into(),
                }
            }
            Ok(
                OpsDecision::IdleSleep
                | OpsDecision::AccountTakeoverPaused,
            )
            | Err(_) => ActionIntent::Stop {
                reason: reason.clone(),
            },
            Ok(OpsDecision::WaitForServer) => ActionIntent::Wait { ms: 0, reason: crate::WAIT_SERVER_MAINTENANCE.into() },
            _ => ActionIntent::Wait {
                ms: 0,
                reason: reason.clone(),
            },
        });
        (label, intent)
    }
}
