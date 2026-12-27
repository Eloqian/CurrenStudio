//! Public status codes used by both HTTP snapshots and daily checkpoint records.
use serde::{Deserialize, Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DailyTaskStatus {
    Pending,
    Active,
    SkippedNoWork,
    Deferred { due_ms: u64, #[serde(rename = "detail", alias = "reason")] reason: String },
    Completed,
    SkippedNoTickets,
    /// Closed by the game for now. Starting the dailies again looks once more.
    SkippedClosed,
    Unavailable { #[serde(rename = "detail", alias = "reason")] reason: String },
    Paused { #[serde(rename = "detail", alias = "reason")] reason: String },
}

impl Serialize for DailyTaskStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let (status, reason) = match self {
            Self::Pending => ("pending", None),
            Self::Active => ("active", None),
            Self::Completed => ("completed", None),
            Self::SkippedNoWork => ("skipped_no_work", Some(("no_work", "No eligible work."))),
            Self::SkippedNoTickets => ("skipped_no_tickets", Some(("no_tickets", "No tickets remain."))),
            Self::SkippedClosed => ("skipped_closed", Some(("weekly_count", "Closed while the week is being counted."))),
            Self::Deferred { reason, .. } => ("deferred", Some(("task_deferred", reason.as_str()))),
            Self::Unavailable { reason } => {
                let code = if reason == "uncalibrated_daily_layout" { "uncalibrated_daily_layout" } else { "task_unavailable" };
                ("unavailable", Some((code, reason.as_str())))
            }
            Self::Paused { reason } => ("paused", Some((match reason.as_str() {
                "account_login_takeover_detected" => "account_takeover",
                "daily phase deadline" | "daily suite deadline" => "daily_deadline",
                "daily no progress" => "daily_no_progress",
                "attempt cap reached" => "daily_attempt_limit",
                "reviewed daily spend not applied" => "consumable_receipt_pending",
                "sale policy changed" => "daily_policy_changed",
                "shop price changed" | "invalid shop total" | "unverified free draw identity or debit" => "unknown_cost",
                _ => "action_failed",
            }, reason.as_str()))),
        };
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("status", status)?;
        if let Some((code, detail)) = reason {
            map.serialize_entry("reason_code", code)?;
            map.serialize_entry("detail", detail)?;
        }
        if let Self::Deferred { due_ms, .. } = self {
            map.serialize_entry("due_ms", due_ms)?;
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_reasons_and_persisted_status_round_trip() {
        for (status, expected) in [
            (DailyTaskStatus::SkippedNoTickets, json!({"status":"skipped_no_tickets","reason_code":"no_tickets","detail":"No tickets remain."})),
            (DailyTaskStatus::SkippedClosed, json!({"status":"skipped_closed","reason_code":"weekly_count","detail":"Closed while the week is being counted."})),
            (DailyTaskStatus::Paused { reason: "daily no progress".into() }, json!({"status":"paused","reason_code":"daily_no_progress","detail":"daily no progress"})),
            (DailyTaskStatus::Deferred { due_ms: 123, reason: "no shoes".into() }, json!({"status":"deferred","reason_code":"task_deferred","detail":"no shoes","due_ms":123})),
        ] {
            assert_eq!(serde_json::to_value(&status).unwrap(), expected);
            assert_eq!(serde_json::from_value::<DailyTaskStatus>(expected).unwrap(), status);
        }
    }
}
