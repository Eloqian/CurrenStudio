use serde::{Deserialize, Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionRunStatus {
    Idle,
    Running,
    Paused { #[serde(rename = "detail")] reason: String, missing: Vec<crate::follow::FollowMissing> },
    Complete,
}

impl SessionRunStatus {
    /// Every new career needs a free place among the trained characters.
    pub(crate) const VETERAN_ROSTER_FULL: &'static str = "veteran_roster_full";

    pub fn paused(reason: impl Into<String>) -> Self {
        Self::Paused { reason: reason.into(), missing: Vec::new() }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Paused { .. } => "paused",
            Self::Complete => "complete",
        }
    }
}

pub(crate) fn reason_code(reason: &str) -> &'static str {
    match reason {
        "User paused" | "manual" => "user_paused",
        "Capture disconnected" | "Trusted capture unavailable for 90 seconds" => "capture_disconnected",
        crate::runtime_parity::STANDALONE_CAPTURE_CHANGED | "Capture target changed. Start a new session to authorize input." => "capture_changed",
        "account_login_takeover_detected" | "AccountTakeoverPaused" | crate::CONFLICT_UNREAD => "account_takeover",
        crate::MAINTENANCE => "server_maintenance",
        crate::CLIENT_UPDATE => "game_update_required",
        crate::PARENT_GONE => "borrowed_parent_gone",
        crate::SAVE_VOID => "career_save_void",
        "paid_prompt" => "paid_prompt",
        "consumable receipt pending" | "daily receipt pending" => "consumable_receipt_pending",
        crate::runtime_parity::DAILY_POLICY_CHANGED => "daily_policy_changed",
        "daily phase deadline" | "daily suite deadline" => "daily_deadline",
        "daily no progress" => "daily_no_progress",
        "attempt cap reached" => "daily_attempt_limit",
        "daily suite partially complete" | "daily suite unavailable" => "daily_incomplete",
        "critical_stall_requires_restart_or_pause" | "download_progress_stalled" => "watchdog_stall",
        crate::scenarios::RACE_PLAN_MISSING => crate::scenarios::RACE_PLAN_MISSING,
        "target three-star factors reached" => "factor_target_reached",
        "event choice unknown" => "observation_incomplete",
        "configured trainee unavailable" => "trainee_missing",
        SessionRunStatus::VETERAN_ROSTER_FULL => SessionRunStatus::VETERAN_ROSTER_FULL,
        "configured borrow support card not found in friend list" => "borrow_card_missing",
        "no own parent passes the filter" | "preserve setup: parent slot empty" => "parent_missing",
        "consecutive race requires explicit approval" | "stop before start" | "stop before factors" | "stop before skills" | "stop before inheritance" | crate::scenarios::CRANE_GAME => "operator_required",
        _ if reason.starts_with("uaf_input_incomplete:") => "uaf_input_incomplete",
        _ if reason.starts_with(crate::runtime_loop::emulator::EMULATOR_RESTART_FAILED) => "emulator_restart_failed",
        _ if reason.starts_with(crate::TEXT_RECOGNITION_MISSING) => crate::TEXT_RECOGNITION_MISSING,
        _ if reason.starts_with(crate::UAF_MODEL_MISSING) => crate::UAF_MODEL_MISSING,
        _ if reason.starts_with(crate::RACE_SCHEDULE_INVALID) => crate::RACE_SCHEDULE_INVALID,
        _ => "action_failed",
    }
}

/// A career stop caused by what one picture showed, as opposed to a user stop
/// point, a payment, a used-up allowance or a finished run.
pub(crate) fn stop_needs_proof(reason: &str) -> bool {
    matches!(
        reason_code(reason),
        "action_failed" | "observation_incomplete" | "uaf_input_incomplete"
            | "borrow_card_missing" | "parent_missing" | "trainee_missing"
    ) && !matches!(
        reason,
        "batch complete" | "post-run idle" | "unsupported scenario"
            | "uaf_input_incomplete:uaf_search_no_answer"
    ) || reason == "consecutive race requires explicit approval"
        || crate::HELD_NOTICES.contains(&reason)
}

impl Serialize for SessionRunStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("state", self.label())?;
        if let Self::Paused { reason, missing } = self {
            let code = reason_code(reason);
            map.serialize_entry("reason_code", code)?;
            map.serialize_entry("detail", reason)?;
            map.serialize_entry("missing", missing)?;
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_pause_reason_preserves_the_english_diagnostic_and_stable_code() {
        for (detail, code) in [
            ("User paused", "user_paused"),
            ("Capture disconnected", "capture_disconnected"),
            ("Trusted capture unavailable for 90 seconds", "capture_disconnected"),
            ("account_login_takeover_detected", "account_takeover"),
            ("paid_prompt", "paid_prompt"),
            ("consumable receipt pending", "consumable_receipt_pending"),
            ("daily suite deadline", "daily_deadline"),
            ("event choice unknown", "observation_incomplete"),
            ("critical_stall_requires_restart_or_pause", "watchdog_stall"),
            ("emulator restart failed: launch not finished after 120s", "emulator_restart_failed"),
            ("uaf_solver_model_unattached: uaf_shared_model_or_checksum_missing: uaf_shared_r9.onnx", "uaf_solver_model_unattached"),
            ("veteran_roster_full", "veteran_roster_full"),
            ("race_schedule_invalid: 缺少赛事数据，无法按日期安排比赛", "race_schedule_invalid"),
            ("daily suite partially complete", "daily_incomplete"),
            ("daily suite unavailable", "daily_incomplete"),
            ("Unexpected input failure", "action_failed"),
        ] {
            let status = SessionRunStatus::paused(detail);
            let wire = json!({"state":"paused","reason_code":code,"detail":detail,"missing":[]});
            assert_eq!(serde_json::to_value(&status).unwrap(), wire);
            assert_eq!(serde_json::from_value::<SessionRunStatus>(wire).unwrap(), status);
        }
    }

    #[test]
    fn a_stop_the_player_can_settle_is_named_and_still_looked_at_twice() {
        for (detail, code) in [
            ("configured borrow support card not found in friend list", "borrow_card_missing"),
            ("no own parent passes the filter", "parent_missing"),
            ("preserve setup: parent slot empty", "parent_missing"),
            ("configured trainee unavailable", "trainee_missing"),
            ("consecutive race requires explicit approval", "operator_required"),
        ] {
            assert_eq!(reason_code(detail), code);
            assert!(stop_needs_proof(detail), "{detail}");
        }
        for (detail, code) in crate::HELD_NOTICES.into_iter()
            .zip(["server_maintenance", "game_update_required", "account_takeover", "borrowed_parent_gone", "career_save_void"])
        {
            assert_eq!(reason_code(detail), code);
            assert!(stop_needs_proof(detail), "{detail}");
        }
        assert!(!stop_needs_proof("stop before start"));
    }
}
