//! Standalone decisions use recognized controls on a settled frame. Callers
//! dispatch the returned intent and supply the next cold observation.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::ScrollGesture;
use crate::daily_flow::{button, wait};
use crate::flow::Point;
use serde::{Deserialize, Serialize};
use uma_core::{ActionIntent, SceneId};

pub(super) fn stop(reason: &str) -> ActionIntent {
    ActionIntent::Stop { reason: reason.into() }
}

#[derive(Default)]
pub struct AutoStoryReadFlow {
    complete: bool,
}

impl AutoStoryReadFlow {
    pub fn decide(
        &mut self,
        scene: SceneId,
        complete: bool,
        advance: Option<Point>,
        skip: Option<Point>,
    ) -> ActionIntent {
        self.complete |= scene == SceneId::StoryReader && complete;
        if self.complete {
            return stop("story reader stopped");
        }
        if scene != SceneId::StoryReader {
            return wait("await story reader");
        }
        button(skip.or(advance), "advance story")
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberFanDelta {
    #[serde(rename = "name")]
    pub member: String,
    pub fans: u64,
    pub delta: Option<i128>,
}

/// Opaque account and club keys plus the local game day of the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClubAuditScope<'a> {
    pub account: &'a str,
    pub club: &'a str,
    pub cn_day: u32,
}

#[derive(Default)]
pub struct ClubFanAuditFlow {
    complete: bool,
    previous: BTreeMap<String, u64>,
    current: BTreeMap<String, u64>,
    last_rows: Vec<String>,
}

impl ClubFanAuditFlow {
    pub fn scoped(
        scope: ClubAuditScope<'_>,
        prior: Option<(ClubAuditScope<'_>, &[MemberFanDelta])>,
    ) -> Self {
        let mut audit = Self::default();
        if let Some((old, rows)) = prior
            && old == scope
            && !scope.account.trim().is_empty()
            && !scope.club.trim().is_empty()
        {
            for row in rows {
                if audit.previous.insert(row.member.clone(), row.fans).is_some() {
                    audit.previous.clear();
                    break;
                }
            }
        }
        audit
    }

    /// Pass last_page only when the bottom of the roster was observed.
    pub fn decide(
        &mut self,
        scene: SceneId,
        rows: &[(String, u64)],
        next: Option<ScrollGesture>,
        last_page: bool,
    ) -> ActionIntent {
        if self.complete {
            return stop("club fan audit stopped");
        }
        if scene != SceneId::ClubMembers {
            return wait("await club members");
        }
        if rows.is_empty() || (!last_page && next.is_none()) {
            return stop("club roster incomplete or boundary unreadable");
        }
        let mut keys = BTreeSet::new();
        if rows.iter().any(|(key, _)| key.trim().is_empty() || !keys.insert(key.trim())) {
            return stop("ambiguous club member identity");
        }
        // Only a contiguous suffix of the preceding page can reappear at the top.
        let overlap =
            self.last_rows.iter().position(|key| *key == rows[0].0).map_or(0, |i| self.last_rows.len() - i);
        if overlap >= rows.len() {
            return stop("club roster did not advance");
        }
        for (i, (name, fans)) in rows.iter().enumerate() {
            if i < overlap {
                if self.last_rows[self.last_rows.len() - overlap + i] != *name
                    || self.current.get(name) != Some(fans)
                {
                    return stop("ambiguous club member overlap");
                }
            } else if self.current.contains_key(name) {
                return stop("ambiguous club member identity");
            }
        }
        self.current.extend(rows[overlap..].iter().cloned());
        self.last_rows = rows.iter().map(|(key, _)| key.clone()).collect();
        self.complete = last_page;
        if self.complete {
            return stop("club fan audit complete");
        }
        next.expect("non-final page has a gesture").intent("scroll club members")
    }
    pub fn members(&self) -> Vec<MemberFanDelta> {
        self.current
            .iter()
            .map(|(member, &fans)| MemberFanDelta {
                member: member.clone(),
                fans,
                delta: self.previous.get(member).map(|&old| i128::from(fans) - i128::from(old)),
            })
            .collect()
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.members()).expect("serializable fan totals")
    }
    pub fn to_csv(&self) -> String {
        let mut csv = String::from("member,fans,delta\r\n");
        for row in self.members() {
            writeln!(
                csv,
                "{},{},{}\r",
                csv_escape_cell(&row.member),
                row.fans,
                row.delta.map(|d| d.to_string()).unwrap_or_default()
            )
            .expect("write to string");
        }
        csv
    }
}

fn csv_escape_cell(raw: &str) -> String {
    let trimmed = raw.trim_start_matches([' ', '\t', '\r', '\n']);
    let safe = if matches!(trimmed.as_bytes().first(), Some(b'=' | b'+' | b'-' | b'@')) {
        format!("'{raw}")
    } else {
        raw.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}
