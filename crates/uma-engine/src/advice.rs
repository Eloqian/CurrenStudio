//! Public advice for the specific committed UAF observation that was scored.
use serde::{Deserialize, Serialize};
use uma_brain::{ActionAdvice, DecisionCandidate, DecisionSource, UafDecision};
use uma_core::{SnapshotIdentity, UafAction, UafConsultationKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionAdvice {
    pub identity: SnapshotIdentity,
    pub input_rev: u64,
    pub source: DecisionSource,
    pub engine: String,
    pub action: ActionAdvice,
    pub candidates: Vec<DecisionCandidate>,
    pub elapsed_ms: f64,
}

fn action(train: i32, kind: &str, label: &str) -> ActionAdvice {
    ActionAdvice {
        train,
        kind: kind.into(),
        label: label.into(),
    }
}

fn uaf_action_label(act: UafAction) -> ActionAdvice {
    match act {
        UafAction::Train { consultation, slot } => {
            let mut a = action(
                i32::from(slot),
                &format!("train_{slot}"),
                ["速度", "耐力", "力量", "毅力", "智力"]
                    .get(usize::from(slot))
                    .copied()
                    .unwrap_or("未知"),
            );
            if consultation != UafConsultationKind::None {
                a.kind.push_str(&format!("_xt{}", consultation.code()));
                a.label.push_str("（相谈）");
            }
            a
        }
        UafAction::Rest => action(6, "rest", "休息"),
        UafAction::Outing => action(8, "outing", "普通外出"),
        UafAction::Race => action(9, "race", "比赛"),
    }
}

pub(crate) fn uaf_summary(
    identity: &SnapshotIdentity,
    input_rev: u64,
    dec: &UafDecision,
) -> DecisionAdvice {
    let candidates = dec
        .top_candidates
        .iter()
        .take(5)
        .map(|c| {
            let a = uaf_action_label(c.action);
            DecisionCandidate {
                action_key: a.kind,
                label: a.label,
                train: a.train,
                score: c.score,
                stdev: dec.value_stdev,
                raw_rating_mean: Some(dec.value_mean),
            }
        })
        .collect();
    DecisionAdvice {
        identity: identity.clone(),
        input_rev,
        source: DecisionSource::Model,
        engine: dec.source.engine_label(),
        action: uaf_action_label(dec.action),
        candidates,
        elapsed_ms: dec.elapsed_ms,
    }
}
