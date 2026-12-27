use super::ObservedControls;

impl ObservedControls {
    pub(crate) fn tp_result_matches(&self, key: &str, value: &str) -> bool {
        use uma_vision::TpRecoveryItem::{Carrot, Drink};

        let Some(rest) = key.strip_prefix("prep-tp-") else { return false };
        let Some((kind, rest)) = rest.split_once('-') else { return false };
        let quantity = match (kind, self.tp_item) {
            ("drink", Some(Drink(n))) | ("carrot", Some(Carrot(n))) => Some(n),
            ("drink", None) => None,
            _ => return false,
        };
        let amount = value.parse::<u16>().ok().filter(|&v| v > 0);
        let Some((count, suffix)) = rest.split_once("-tp") else {
            // Earlier keys have just the turn after the item kind.
            return kind == "drink" && rest.parse::<u16>().is_ok() && (value == "ok" || amount.is_some());
        };
        let Some((tp, turn)) = suffix.split_once('-') else { return false };
        count.parse::<u32>().is_ok_and(|n| n > 0 && quantity.is_none_or(|seen| seen == n))
            && amount.is_some() && amount == tp.parse().ok() && turn.parse::<u16>().is_ok()
    }

    /// Keep conflicting or unreadable evidence visible for operator recovery.
    pub(super) fn retain_pending_tp(&mut self, tx: Option<&crate::ConsumableTx>) {
        let Some(tx) = tx.filter(|tx| tx.action_key.starts_with("prep-tp-")) else {
            return;
        };
        let Some(obs) = &self.daily else { return };
        let value = obs
            .receipt
            .as_deref()
            .and_then(|r| r.strip_prefix(&format!("tp-{:?}-", obs.scene)));
        if !value
            .is_some_and(|v| self.tp_result_matches(&tx.action_key, v))
        {
            self.dismiss_notice = None;
            self.continue_button = None;
            if let Some(obs) = &mut self.daily { obs.dismiss_modal = None; }
        }
    }
}
