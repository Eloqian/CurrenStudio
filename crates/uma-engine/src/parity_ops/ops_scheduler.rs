use std::time::Instant;
use uma_core::{OpsConfig, SceneId, ScheduledBreakConfig};

mod network;
pub(crate) mod post_run;
use network::Episode;
pub(crate) use network::{
    CLIENT_UPDATE, CONFLICT_UNREAD, HELD_NOTICES, MAINTENANCE, OpsNotice, PARENT_GONE, SAVE_VOID, WAIT_SERVER_MAINTENANCE,
};

fn minutes(time: &str) -> Result<u16, &'static str> {
    let bytes = time.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[..2].iter().chain(&bytes[3..]).all(u8::is_ascii_digit)
    {
        return Err("expected HH:MM");
    }
    let hour = (bytes[0] - b'0') * 10 + bytes[1] - b'0';
    let minute = (bytes[3] - b'0') * 10 + bytes[4] - b'0';
    if hour >= 24 || minute >= 60 {
        return Err("invalid clock time");
    }
    Ok(u16::from(hour) * 60 + u16::from(minute))
}

fn break_window(window: &ScheduledBreakConfig) -> Result<Option<(u16, u16)>, &'static str> {
    if !window.enabled {
        return Ok(None);
    }
    let start = minutes(&window.start_hhmm)?;
    let end = minutes(&window.end_hhmm)?;
    if start == end {
        return Err("scheduled break endpoints must differ");
    }
    Ok(Some((start, end)))
}

pub fn in_scheduled_break(
    window: &ScheduledBreakConfig,
    now_hhmm: &str,
) -> Result<bool, &'static str> {
    let Some((start, end)) = break_window(window)? else {
        return Ok(false);
    };
    let now = minutes(now_hhmm)?;
    Ok(if start < end {
        (start..end).contains(&now)
    } else {
        now >= start || now < end
    })
}

/// Validate both profile activation and live edits before publishing settings.
pub fn validate_ops_config(config: &OpsConfig) -> Result<(), &'static str> {
    break_window(&config.scheduled_break)?;
    OpsNotice::retry(config.network_retry_delay_secs)?;
    let cycle = &config.periodic_break;
    if cycle.enabled && (cycle.run_minutes == 0 || cycle.rest_minutes == 0) {
        return Err("periodic run and rest durations must be positive");
    }
    if config.sleep_after_minutes == Some(0) {
        return Err("idle duration must be positive or disabled");
    }
    if let Some(url) = config
        .notifications
        .webhook_url
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        crate::parity_ops::validate_webhook_url(url)?;
    }
    if let Some(token) = config
        .notifications
        .pushplus_token
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        crate::parity_ops::validate_pushplus_token(token)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpsDecision {
    Continue,
    ScheduledBreak,
    IdleSleep,
    WaitForUpdate,
    WaitForServer,
    ReloginCooldown { remaining_ms: u64 },
    Relogin,
    ReturnToTitle,
    RelaunchGame,
    WaitForGame,
    AccountTakeoverPaused,
}

/// Event methods take actual activity and rewards. Repeated screen polls
/// never imply new activity or another carrot drop.
pub struct OpsPolicyState {
    config: OpsConfig,
    work_clock: Option<Instant>,
    run_start_ms: u64,
    last_activity_ms: u64,
    scheduled_rest: bool,
    network: Option<Episode>,
    /// When to ask the servers again during a maintenance.
    server_look_ms: Option<u64>,
    /// Nothing has shown yet that the game is still logged in since the last start.
    login_unproven: bool,
}

impl OpsPolicyState {
    /// Until live work starts, callers can inject deterministic elapsed milliseconds.
    pub fn new(config: &OpsConfig, now_ms: u64) -> Self {
        Self {
            config: config.clone(),
            work_clock: None,
            run_start_ms: now_ms,
            last_activity_ms: now_ms,
            scheduled_rest: false,
            network: None,
            server_look_ms: None,
            login_unproven: false,
        }
    }

    /// Start or resume work. A pause or time spent at the desktop cannot age the new interval.
    pub fn start_work(&mut self) {
        self.work_clock = Some(Instant::now());
        self.reset_interval(0);
        self.scheduled_rest = false;
        self.network = None;
        self.server_look_ms = None;
        self.login_unproven = true;
    }

    /// The server answered. A login conflict from now on is a new login elsewhere.
    pub(crate) fn note_online(&mut self) {
        self.login_unproven = false;
    }

    #[cfg(test)]
    pub(crate) fn use_injected_time(&mut self) { self.work_clock = None; }

    fn elapsed_ms(&self, injected_ms: u64) -> u64 {
        crate::watchdog::elapsed_ms(self.work_clock, injected_ms)
    }

    fn reset_interval(&mut self, now_ms: u64) {
        self.run_start_ms = now_ms;
        self.last_activity_ms = now_ms;
    }

    pub fn update_config(&mut self, config: &OpsConfig) {
        self.config = config.clone();
    }

    pub fn note_activity(&mut self, now_ms: u64) {
        self.last_activity_ms = self.elapsed_ms(now_ms);
    }

    fn resting(&mut self, now_hhmm: &str, now_ms: u64) -> Result<bool, &'static str> {
        if in_scheduled_break(&self.config.scheduled_break, now_hhmm)? {
            self.scheduled_rest = true;
            return Ok(true);
        }
        if std::mem::take(&mut self.scheduled_rest) {
            self.reset_interval(now_ms);
        }
        let cycle = &self.config.periodic_break;
        if cycle.enabled {
            let elapsed = now_ms.saturating_sub(self.run_start_ms);
            let run_ms = u64::from(cycle.run_minutes) * 60_000;
            if elapsed >= run_ms + u64::from(cycle.rest_minutes) * 60_000 {
                self.reset_interval(now_ms);
            } else if elapsed >= run_ms {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn decide(
        &mut self,
        now_hhmm: &str,
        now_ms: u64,
        scene: SceneId,
        crashed: bool,
    ) -> Result<OpsDecision, &'static str> {
        self.decide_with_takeover(now_hhmm, now_ms, scene, crashed, false)
    }

    pub fn decide_with_takeover(
        &mut self,
        now_hhmm: &str,
        now_ms: u64,
        scene: SceneId,
        crashed: bool,
        account_takeover: bool,
    ) -> Result<OpsDecision, &'static str> {
        let notice = match scene {
            _ if account_takeover => OpsNotice::Takeover,
            SceneId::ConnectionError => OpsNotice::retry(self.config.network_retry_delay_secs)?,
            SceneId::DownloadPrompt => OpsNotice::Update,
            SceneId::Unknown => OpsNotice::Unknown,
            _ => OpsNotice::Connected,
        };
        self.decide_notice(now_hhmm, now_ms, notice, crashed, false)
    }

    pub(crate) fn decide_notice(
        &mut self,
        now_hhmm: &str,
        now_ms: u64,
        notice: OpsNotice,
        crashed: bool,
        pending_receipt: bool,
    ) -> Result<OpsDecision, &'static str> {
        use OpsDecision::*;
        let now_ms = self.elapsed_ms(now_ms);
        // The account was used elsewhere before this start, and the start asks for it back.
        let notice = if notice == OpsNotice::LoginConflict && self.login_unproven {
            OpsNotice::ReturnToTitle
        } else { notice };
        match notice {
            OpsNotice::Takeover | OpsNotice::LoginConflict => return Ok(AccountTakeoverPaused),
            // From the title page on the script logs in itself.
            OpsNotice::Starting => self.login_unproven = false,
            OpsNotice::Credential => return Err("authentication requires operator review"),
            OpsNotice::Held(reason) => return Err(reason),
            OpsNotice::Connected => self.server_look_ms = None,
            _ => {}
        }

        if self.resting(now_hhmm, now_ms)? {
            // The time of an outage does not run while nothing is tried.
            self.network = None;
            return Ok(ScheduledBreak);
        }
        if notice == OpsNotice::Update {
            return Ok(WaitForUpdate);
        }
        if notice == OpsNotice::ServerDown {
            return self.server_down(now_ms, pending_receipt);
        }
        if crashed {
            if pending_receipt {
                return Err("resolve pending receipt before game recovery");
            }
            return match notice {
                _ if self.config.auto_relaunch_game => Ok(RelaunchGame),
                OpsNotice::Loading | OpsNotice::Unknown => {
                    Err("loading stalled, manual recovery required")
                }
                _ => Ok(WaitForGame),
            };
        }
        if let Some(decision) = self.network_decision(notice, now_ms, pending_receipt)? {
            return Ok(decision);
        }
        if let Some(minutes @ 1..) = self.config.sleep_after_minutes
            && now_ms.saturating_sub(self.last_activity_ms) >= u64::from(minutes) * 60_000
        {
            return Ok(IdleSleep);
        }
        Ok(Continue)
    }
}

#[cfg(test)]
mod tests;
