use super::*;

/// The same button read on another frame. Its measured centre can move by a few pixels.
fn same_tap(a: &ActionIntent, b: &ActionIntent) -> bool {
    match (a, b) {
        (
            ActionIntent::Tap { x: ax, y: ay, reason: a },
            ActionIntent::Tap { x: bx, y: by, reason: b },
        ) => a == b && ax.abs_diff(*bx) <= 12 && ay.abs_diff(*by) <= 12,
        _ => a == b,
    }
}

impl DailyRunner {
    pub(super) fn navigate(
        &mut self,
        scene: SceneId,
        point: Option<Point>,
        reason: &str,
    ) -> ActionIntent {
        let intent = button(point, reason);
        if self
            .schedule
            .watch
            .last_nav
            .as_ref()
            .is_some_and(|(s, a, at)| {
                *s == scene && same_tap(a, &intent) && self.now.saturating_sub(*at) < RESEND_MS
            })
        {
            return wait("await navigation successor");
        }
        self.offer(intent, Dispatch::Navigate(scene))
    }

    pub(super) fn offer(&mut self, intent: ActionIntent, owner: Dispatch) -> ActionIntent {
        if !matches!(
            intent,
            ActionIntent::Wait { .. } | ActionIntent::Stop { .. }
        ) {
            if !self.schedule.watch.action_allowed() {
                return self.pause("attempt cap reached");
            }
            self.proposal = Some((intent.clone(), owner));
        }
        intent
    }

    /// A dispatched tap that left no trace on the page. Replaying the state from
    /// before the tap reaches the same decision only if nothing was accepted.
    pub(super) fn dropped_tap(
        unproven: Option<&UnprovenTap>,
        parity: &mut DailyParityState,
        kind: DailyTaskKind,
        ctx: &DailyFrame<'_>,
    ) -> Option<Step> {
        let (sent, before, at) = unproven?;
        if ctx.now_ms.saturating_sub(*at) < RESEND_MS {
            return None;
        }
        let mut before = before.clone();
        match before.step(kind, ctx) {
            Step::Act(again) if same_tap(&again, sent) => {
                *parity = before;
                Some(Step::Act(again))
            }
            _ => None,
        }
    }

    pub fn note_dispatched(&mut self, intent: &ActionIntent) {
        let Some((proposed, owner)) = self.proposal.take() else {
            return;
        };
        if proposed != *intent {
            return;
        }
        match owner {
            Dispatch::Navigate(scene) => {
                self.unproven = None;
                self.schedule.watch.last_nav = Some((scene, proposed, self.now))
            }
            Dispatch::Task(kind) => {
                self.unproven = matches!(proposed, ActionIntent::Tap { .. })
                    .then(|| (proposed, self.parity.clone(), self.now));
                self.parity.dispatched(kind)
            }
            Dispatch::Visit(sale) => {
                self.schedule.interrupt(self.now);
                self.parity.shop.visit(sale)
            }
        }
        self.schedule.watch.dispatched();
        if let Some(i) = self.schedule.current {
            self.schedule.tasks[i].attempts += 1;
            if let ActionIntent::ConsumableTap {
                consumable,
                action_key,
                ..
            } = intent
            {
                self.pending = Some((i, *consumable, action_key.clone()))
            }
        }
    }

    /// Called only after the executor has reconciled the matching dispatched key.
    pub fn mark_consumable_reconciled(&mut self) {
        if let Some((i, kind, _)) = self.pending.take() {
            self.schedule.tasks[i].consumed_count += 1;
            match kind {
                ConsumableKind::UseStaminaItem => self.parity.arena.reconciled(),
                ConsumableKind::BuyShopItem => self.parity.shop.reconcile(),
                _ => {}
            }
            self.schedule.watch.progress(self.now);
            self.verified_seq += 1;
            if let Some((cfg, policy)) = self.refresh.take() {
                self.refresh_config(&cfg, &policy)
            }
        }
    }

    pub(crate) fn pending_key(&self) -> Option<&str> {
        self.pending.as_ref().map(|(_, _, key)| key.as_str())
    }

    /// Only a matching ledger resolution can release this dispatch.
    pub(crate) fn resolve_pending(&mut self, action_key: &str, completed: bool) -> bool {
        if self.pending_key() != Some(action_key) {
            return false;
        }
        if completed {
            self.mark_consumable_reconciled();
        } else if let Some((idx, _, _)) = self.pending.take() {
            self.parity.cancel_spend(self.schedule.tasks[idx].kind);
            self.apply_queued_policy();
            self.pause("reviewed daily spend not applied");
        }
        true
    }
}
