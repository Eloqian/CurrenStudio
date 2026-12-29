//! Only game catalogue IDs, numbers and recognition flags. In particular,
//! neither the frame, the partner vectors nor any OCR strings are retained.
use super::*;
use uma_vision::{ObservedTileDetail, skill_scan::ScrollbarState};

#[derive(Debug, Default, Serialize)]
pub(super) struct Page {
    turn: Option<u16>,
    frame_id: Option<u64>,
    scene: Option<SceneId>,
    hud_turn: Option<u16>,
    selected_training: Option<i32>,
    // May include a partial reading rejected by the sweeper.
    previews: [Option<Preview>; 5],
    last_outing_list: Option<Value>,
    last_evolution: Option<Value>,
    last_assembly: Option<Value>,
}

#[derive(Debug, Serialize)]
struct Preview {
    frame_id: u64,
    hud_turn: Option<u16>,
    selected: Option<i32>,
    detail: Tile,
}

#[derive(Debug, Serialize)]
struct Tile {
    slot: usize,
    stat_gains: [Option<u16>; 5],
    skill_pt_gain: Option<u16>,
    fail_rate: Option<u8>,
    facility_level: Option<u8>,
    vital_delta_pct: Option<f32>,
    partners: Vec<Partner>,
}

#[derive(Debug, Serialize)]
struct Partner {
    occupied: bool,
    card_type: Option<u8>,
    deck_slot: Option<usize>,
    npc_slot: Option<usize>,
    bond: Option<u8>,
    hint: Option<bool>,
    ring: Option<bool>,
    rainbow: Option<bool>,
    portrait_read: bool,
}

impl From<&ObservedTileDetail> for Tile {
    fn from(t: &ObservedTileDetail) -> Self {
        Self {
            slot: t.slot,
            stat_gains: t.stat_gains,
            skill_pt_gain: t.skill_pt_gain,
            fail_rate: t.fail_rate,
            facility_level: t.facility_level,
            vital_delta_pct: t.vital_delta_pct,
            partners: t
                .partners
                .iter()
                .map(|p| Partner {
                    occupied: p.occupied,
                    card_type: p.card_type,
                    deck_slot: p.deck_slot,
                    npc_slot: p.npc_slot,
                    bond: p.bond_pct,
                    hint: p.has_hint,
                    ring: p.ring,
                    rainbow: p.is_rainbow,
                    portrait_read: p.portrait_vector.is_some(),
                })
                .collect(),
        }
    }
}

fn scrollbar(state: ScrollbarState) -> Value {
    match state {
        ScrollbarState::Bar { at_top, at_bottom } => {
            json!({"visible": true, "at_top": at_top, "at_bottom": at_bottom})
        }
        ScrollbarState::NoBar => json!({"visible": false}),
        ScrollbarState::Unknown => Value::Null,
    }
}

impl Page {
    fn bind(&mut self, turn: Option<u16>) {
        if self.turn != turn {
            self.previews = Default::default();
            self.last_assembly = None;
            self.turn = turn;
        }
    }

    pub(super) fn observe(&mut self, screen: &ScreenSnapshot, controls: &ObservedControls, turn: Option<u16>) {
        self.bind(turn);
        self.frame_id = Some(screen.frame_id);
        self.scene = Some(screen.scene);
        self.hud_turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
        self.selected_training = controls.selected_training;
        if screen.scene == SceneId::Training {
            self.preview(screen.frame_id, controls);
        }
        if screen.scene == SceneId::Outing {
            let list = &controls.outing;
            self.last_outing_list = Some(json!({
                "frame_id": screen.frame_id, "turn": turn, "listed": list.friend_listed,
                "done": list.friend_done, "selectable": list.friend_tap.is_some(), "team_submenu": list.is_team_submenu,
            }));
        }
    }

    fn preview(&mut self, frame_id: u64, controls: &ObservedControls) {
        let hud_turn = controls.hud_turn.as_ref().and_then(|h| h.turn);
        if let Some(d) = &controls.selected_tile_detail
            && hud_turn.zip(self.turn).is_none_or(|(seen, current)| seen == current)
            && let Some(preview) = self.previews.get_mut(d.slot)
        {
            *preview = Some(Preview {
                frame_id,
                hud_turn,
                selected: controls.selected_training,
                detail: d.into(),
            });
        }
    }
}

impl VisionCareerTracker {
    pub(crate) fn trace_burst_preview(&mut self, frame_id: u64, controls: &ObservedControls) {
        self.trace.page.bind(self.bundle.as_ref().map(|b| b.turn));
        self.trace.page.preview(frame_id, controls);
    }

    pub(crate) fn trace_evolution(
        &mut self,
        frame_id: u64,
        page: &uma_vision::ObservedSkillEvolution,
        cfg: &uma_core::AppConfig,
    ) {
        self.trace.page.last_evolution = Some(json!({
            "frame_id": frame_id, "turn": self.bundle.as_ref().map(|b| b.turn),
            "skip_evolution": cfg.skill_prefs.skip_skill_evolution,
            "stop_before_skills": cfg.prep.stop_before_skills,
            "scrollbar": scrollbar(page.scrollbar), "unreadable_row": page.has_unreadable_row,
            "scenario": page.is_scenario_page, "confirm_modal": page.is_confirm_modal,
            "can_confirm": page.confirm_tap.is_some(), "can_skip": page.skip_tap.is_some(),
            "evolution_ticked": page.evolution_ticked,
            "options_checked": page.options.iter().map(|o| o.checked).collect::<Vec<_>>(),
            "opt_outs_checked": page.opt_outs.iter().map(|o| o.checked).collect::<Vec<_>>(),
            "missing_titles": page.opt_outs.iter().filter(|o| o.after.is_empty()).count(),
        }));
    }

    /// This is the automatic solver's candidate input, even if it could not be sent.
    pub(crate) fn trace_assembly(&mut self, input: &uma_brain::UafTurnInput, tier: &str) {
        let friend = &input.friend;
        let known = friend.deck_slot.is_some() && friend.stage_known;
        self.trace.page.last_assembly = Some(json!({
            "turn": input.turn, "input_rev": self.bundle.as_ref().map(|b| b.input_rev),
            "tier": tier, "consulted_steps": input.consulted_steps,
            "friend_slot": friend.deck_slot, "friend_known": friend.stage_known,
            "friend_stage": known.then_some(friend.stage), "outings_used": known.then_some(friend.outings_used),
            "unique_active": known.then_some(friend.guyou_effective),
            "card_multipliers": input.tiles.map(|t| t.and_then(|t| t.card_multiplier)),
            "npc_bonds": input.npcs.map(|n| n.friendship),
            "support_bonds": input.cards.map(|c| c.friendship),
        }));
    }

    pub(super) fn readings(&self) -> Value {
        let uaf = &self.uaf;
        let h = &uaf.history;
        let turn = self.bundle.as_ref().map(|b| b.turn);
        let deck: [_; 6] = std::array::from_fn(|i| {
            let card = self.deck_slots[i].as_ref();
            json!({
                "card_id": card.and_then(|s| s.card_id), "limit_break": card.and_then(|s| s.limit_break),
                "bond": self.card_bonds[i],
            })
        });
        let board = self.bundle.as_ref().map(|b| {
            json!({
                "input_rev": b.input_rev, "stats": b.stats, "caps": b.caps,
                "vital_pct": b.lobby_vital_pct, "max_vital": b.max_vital, "mood": b.mood, "skill_pt": b.skill_pt,
                "enabled": b.enabled, "target_mask": b.target_mask, "swept_mask": b.swept_mask,
                "unread_mask": b.unread_mask, "sweep_complete": b.sweep_complete,
                "tiles": b.tiles.each_ref().map(|tile| tile.as_ref().map(Tile::from)),
                "colors": h.training_colors, "level_gains": h.tile_level_gains,
            })
        });
        let friend = json!({
            "in_deck": crate::vision_career_uaf::deck_has_ryoka(&self.deck_slots),
            "slot": crate::vision_uaf_state::friend_slot(&self.deck_slots),
            "stage": h.friend_stage, "outings_used": h.friend_outings_used,
            "badge": h.friend_badge, "badge_seen": h.friend_badge_seen,
            "unlisted": h.friend_unlisted, "met": h.doubt.met, "friend_lost": h.doubt.lost,
            "unproven": turn.map(|t| self.friend_unproven(t)), "finished_by_badge": self.friend_finished(),
            "gap": h.doubt.gap, "evidence": uaf.evidence,
        });
        let tournaments = turn.map(|t| {
            uma_core::UAF_TOURNAMENT_TURNS_1BASED
                .into_iter()
                .zip(h.win_history)
                .take(uma_core::uaf_completed_tournaments(t))
                .map(|(day, results)| json!({"turn": day, "results": results}))
                .collect::<Vec<_>>()
        });
        json!({
            "turn": turn, "run_id": self.active_run.as_ref().map(|(_, _, run)| run),
            "tracking_from_turn1": self.started_from_turn1,
            "trainee_id": self.uma_id, "deck": deck, "deck_identified": self.deck_identified(),
            "deck_seen": uaf.deck_seen, "career_doubted": uaf.career_doubted,
            "npc_bonds": &self.card_bonds[6..], "blue_factors": self.zhong_ma_blue,
            "tournaments": tournaments, "tournament_wins_lost": turn.map(|t| h.wins_lost(t)),
            "sport_levels": h.sport_levels, "sport_level_last_turn": h.sport_level_last_turn,
            "levels_confirmed_turn": h.levels_confirmed_turn, "color_totals": h.color_totals,
            "friend": friend, "pending_action": h.pending_action, "doubted_action": uaf.doubted_action,
            "reviewing_previous_action": uaf.before_restored_action.is_some(),
            "previous_action": uaf.before_restored_action.as_ref().and_then(|h| h.pending_action.as_ref()),
            "read_again": uaf.reading.reread, "missing": uaf.reading.missing,
            "board": board, "page": self.trace.page,
        })
    }
}
