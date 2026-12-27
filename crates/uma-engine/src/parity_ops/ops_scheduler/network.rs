use super::{OpsDecision, OpsPolicyState};
use crate::scenarios::NAV_ANSWER_MS;

/// Most lines come back within minutes. After this long the game is opened again once.
const OUTAGE_LIMIT_MS: u64 = 30 * 60_000;
/// The pauses between attempts double up to this one.
const MAX_PAUSE_MS: u64 = 60_000;

/// Between two looks at a server that is down. A maintenance takes hours.
const SERVER_LOOK_MS: u64 = 10 * 60_000;

/// The fixed text of the wait for the servers. Watchdog and recovery know it by this name.
pub(crate) const WAIT_SERVER_MAINTENANCE: &str = "await server maintenance";

pub(crate) const MAINTENANCE: &str = "maintenance requires operator review";
pub(crate) const CLIENT_UPDATE: &str = "client update requires operator";
pub(crate) const CONFLICT_UNREAD: &str = "login conflict without a readable text";
pub(crate) const PARENT_GONE: &str = "borrowed parent is no longer offered";
pub(crate) const SAVE_VOID: &str = "saved career ended by maintenance";
/// Dialogs that a person has to settle. They get a second look before the session stops.
pub(crate) const HELD_NOTICES: [&str; 5] = [MAINTENANCE, CLIENT_UPDATE, CONFLICT_UNREAD, PARENT_GONE, SAVE_VOID];

/// Keep the observed action distinct from credential, maintenance and loading notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpsNotice {
    Connected,
    /// The start pages open without the server, so they do not end an outage.
    Starting,
    Unknown,
    Loading,
    Retry { delay_secs: u32 },
    ReturnToTitle,
    Update,
    /// The dialog of a maintenance with its way back to the title in sight.
    ServerDown,
    /// One of `HELD_NOTICES`.
    Held(&'static str),
    Credential,
    Takeover,
    /// The same with its way back to the title in sight and no payment open.
    LoginConflict,
}

impl OpsNotice {
    pub(crate) fn retry(seconds: u64) -> Result<Self, &'static str> {
        let delay_secs = u32::try_from(seconds).map_err(|_| "network retry delay exceeds u32")?;
        Ok(Self::Retry { delay_secs })
    }
}

pub(super) struct Episode {
    started_ms: u64,
    next_ms: u64,
    /// The dialog, its spinner or an attempt.
    trouble_ms: u64,
    attempts: u32,
    awaiting_loading: bool,
}

impl OpsPolicyState {
    /// Only confirmed dispatch consumes an attempt. The backoff also bounds
    /// the wait for a spinner that may have disappeared between captures.
    /// Returns whether this was another login of a maintenance.
    pub(crate) fn note_network_dispatched(&mut self, now_ms: u64) -> bool {
        let now_ms = self.elapsed_ms(now_ms);
        if let Some(look) = &mut self.server_look_ms {
            *look = now_ms + SERVER_LOOK_MS;
        }
        if let Some(ep) = &mut self.network {
            let pause = 1_000u64.saturating_mul(2u64.saturating_pow(ep.attempts)).min(MAX_PAUSE_MS);
            ep.next_ms = now_ms.saturating_add(pause);
            ep.trouble_ms = now_ms;
            ep.attempts = ep.attempts.saturating_add(1);
            ep.awaiting_loading = true;
        }
        self.server_look_ms.is_some()
    }

    /// The game was opened again, so the line gets the whole time once more.
    pub(crate) fn note_relaunched(&mut self) {
        self.network = None;
    }

    /// Only another login shows whether the servers are back, and the dialog leads to it.
    pub(super) fn server_down(&mut self, now_ms: u64, pending_receipt: bool) -> Result<OpsDecision, &'static str> {
        // The title drops an open payment, and no page tells whether it was taken.
        if pending_receipt {
            return Err(MAINTENANCE);
        }
        self.network = None;
        let look = *self.server_look_ms.get_or_insert(now_ms + SERVER_LOOK_MS);
        Ok(if now_ms >= look { OpsDecision::ReturnToTitle } else { OpsDecision::WaitForServer })
    }

    pub(super) fn network_decision(
        &mut self,
        notice: OpsNotice,
        now_ms: u64,
        pending_receipt: bool,
    ) -> Result<Option<OpsDecision>, &'static str> {
        use OpsDecision::*;
        let dialog_delay = match notice {
            // 重试 sends the game's own open request again. The payment stays
            // pending and is settled by its own receipt.
            OpsNotice::Retry { delay_secs } => Some(u64::from(delay_secs) * 1_000),
            // The title drops that request, and no page tells that a payment was not taken.
            OpsNotice::ReturnToTitle if pending_receipt => {
                return Err("resolve pending receipt before network recovery");
            }
            OpsNotice::ReturnToTitle => Some(0),
            _ => None,
        };
        if let Some(delay) = dialog_delay {
            let first_ms = now_ms.saturating_add(delay);
            self.network.get_or_insert(Episode {
                started_ms: first_ms,
                next_ms: first_ms,
                trouble_ms: now_ms,
                attempts: 0,
                awaiting_loading: false,
            });
        }
        let Some(ep) = &mut self.network else {
            return Ok(None);
        };
        if dialog_delay.is_some() || notice == OpsNotice::Loading {
            ep.trouble_ms = now_ms;
        }
        if notice == OpsNotice::Connected {
            // The page behind the dialog shows for a moment before the spinner and
            // again before the next dialog. It answers neither the attempt nor the outage.
            if now_ms < ep.trouble_ms.saturating_add(NAV_ANSWER_MS) {
                return Ok(Some(WaitForGame));
            }
            if ep.attempts == 0 || now_ms >= ep.next_ms {
                self.network = None;
            }
            return Ok(None);
        }
        if notice == OpsNotice::Starting || notice == OpsNotice::Unknown && now_ms >= ep.next_ms {
            return Ok(None);
        }
        if dialog_delay.is_some() && now_ms.saturating_sub(ep.started_ms) >= OUTAGE_LIMIT_MS {
            return if self.config.auto_relaunch_game && !pending_receipt {
                Ok(Some(RelaunchGame))
            } else {
                Err("network recovery timed out")
            };
        }
        if notice == OpsNotice::Loading || now_ms >= ep.next_ms {
            ep.awaiting_loading = false;
        }
        if ep.awaiting_loading || matches!(notice, OpsNotice::Unknown | OpsNotice::Loading) {
            return Ok(Some(WaitForGame));
        }
        let remaining_ms = ep.next_ms.saturating_sub(now_ms);
        Ok(Some(if remaining_ms > 0 {
            ReloginCooldown { remaining_ms }
        } else if notice == OpsNotice::ReturnToTitle {
            ReturnToTitle
        } else {
            Relogin
        }))
    }
}

#[test]
fn missed_spinner_still_allows_every_confirmed_attempt() {
    use OpsDecision::*;
    use uma_core::SceneId::{ConnectionError, Unknown};

    let mut ops = OpsPolicyState::new(&Default::default(), 0);
    for (sent, next) in [
        (0, 1_000), (1_000, 3_000), (3_000, 7_000), (7_000, 15_000), (15_000, 31_000), (31_000, 63_000),
        (63_000, 123_000), (123_000, 183_000),
    ] {
        assert_eq!(
            ops.decide("12:00", sent, ConnectionError, false),
            Ok(Relogin)
        );
        ops.note_network_dispatched(sent);
        assert_eq!(
            ops.decide("12:00", next - 1, ConnectionError, false),
            Ok(WaitForGame)
        );
        assert_eq!(
            ops.decide("12:00", next - 1, Unknown, false),
            Ok(WaitForGame)
        );
    }
}

#[test]
fn animated_connection_notices_reach_three_dispatches_without_spinner_taps() {
    use crate::{
        EngineService, FlowInput, SessionRunStatus, runtime_loop::recovery::RecoveryDevice,
    };
    use std::sync::{Arc, atomic::Ordering};
    use uma_core::{Frame, InputLease, PixelFormat, StageRect, ViewportMapper};
    use uma_vision::{OcrTextBox, UniversalScreenHit as Hit};

    let svc = EngineService::new(Default::default());
    let device = Arc::new(RecoveryDevice::default());
    let path = std::env::temp_dir().join(format!(
        "p1a-network-{}.jsonl",
        crate::committer::boot_nonce()
    ));
    svc.attach_device(device.clone(), &path).unwrap();
    svc.set_input_lease(InputLease::Auto);
    svc.try_set_run_status(SessionRunStatus::Running).unwrap();
    // Drive the same policy with injected monotonic times.
    svc.runtime.lock().unwrap().ops.use_injected_time();
    let mapper = ViewportMapper::from_size(90, 160).unwrap();
    let label = |text: &str, x, y| OcrTextBox {
        text: text.into(),
        confidence: 1.0,
        rect_px: StageRect {
            x,
            y,
            width: 20,
            height: 8,
        },
    };
    for (ms, loading, taps) in [
        (10, false, 1),
        (120, true, 1),
        (245, true, 1),
        (1009, false, 1),
        (1400, false, 2),
        (1600, true, 2),
        (3009, false, 2),
        (3900, false, 3),
    ] {
        let (color, labels) = if loading {
            ([ms as u8, 30, 30, 255], vec![label("连接中...", 35, 72)])
        } else {
            (
                [120, 220, 30, 255],
                vec![label("网络错误", 35, 48), label("重试", 56, 108)],
            )
        };
        let frame = Frame {
            frame_id: ms,
            captured_at_ms: ms,
            width: 90,
            height: 160,
            format: PixelFormat::Rgba8,
            bytes: color.repeat(90 * 160).into(),
        };
        let continue_button = {
            let mut rt = svc.runtime.lock().unwrap();
            rt.cached_ocr_frame = Some((frame.clone(), Arc::new(labels)));
            match rt.animation_notice(&frame, &mapper) {
                Some(Hit::Loading) if loading => None,
                Some(Hit::ConnectionError { tap, tag: 6 }) if !loading => Some(tap),
                unexpected => panic!("unexpected probe at {ms}: {unexpected:?}"),
            }
        };
        let controls = FlowInput {
            continue_button,
            ..Default::default()
        };
        svc.step_settled_observation(&frame, &mapper, true, &controls, None, ms);
        assert_eq!(device.taps.load(Ordering::Relaxed), taps, "at {ms}");
        assert_eq!(svc.runtime.lock().unwrap().universal_loading, loading);
    }
    drop(svc);
    std::fs::remove_file(path).unwrap();
}
