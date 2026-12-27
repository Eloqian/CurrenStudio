//! `uaf_nn_v2.1` (`1,634`-dim) feature encoder matching `uaf_nn_input_v2.cpp` 1:1.

use uma_core::{uaf_completed_tournaments, uaf_next_tournament_target};

use crate::objective::{ObjectiveSpec, gain_to_internal, to_display, to_internal_u32};
use super::{
    UAF_BASIC_STATUS_LIMIT_INTERNAL, UAF_NN_V2_CARD_DIM, UAF_NN_V2_GLOBAL_DIM,
    UAF_NN_V2_GLOBAL_V1_DIM, UAF_NN_V2_INPUT_DIM, UAF_NN_V2_LEGAL_MASK_OFFSET,
    UAF_NN_V2_POLICY_DIM, UafGuest, UafRaceSchedule, UafTurnInput,
};

pub(super) fn color_total_exact(input: &UafTurnInput, color: usize) -> bool {
    (0..5).all(|t| {
        let idx = color * 5 + t;
        input.state.sport_levels[idx].is_some() && input.sport_level_age[idx] == 0
    })
}

/// Encode `input` into the exact `1,634`-dim `uaf_nn_v2.1` tensor.
pub fn encode_uaf_nn_v2(
    input: &UafTurnInput,
    spec: &ObjectiveSpec,
    legal: &[bool; UAF_NN_V2_POLICY_DIM],
) -> [f32; UAF_NN_V2_INPUT_DIM] {
    let mut buf = [0.0f32; UAF_NN_V2_INPUT_DIM];
    let turn0 = usize::from(input.turn.saturating_sub(1).min(77));
    let mut c = 0usize;

    // [0..6] search param
    buf[c] = (f64::from(input.max_radical_factor.max(0.0)) + 1.0).ln() as f32;
    c += 6;
    debug_assert_eq!(c, UAF_NN_V2_LEGAL_MASK_OFFSET);

    // [6..59] isLegal[53]
    for (i, &ok) in legal.iter().enumerate() {
        buf[c + i] = if ok { 1.0 } else { 0.0 };
    }
    c += UAF_NN_V2_POLICY_DIM;

    buf[c] = if input.is_link_uma { 1.0 } else { 0.0 };
    c += 1;
    buf[c + turn0] = 1.0;
    c += 78;
    for (i, &r) in input.is_racing_turn.iter().enumerate() {
        buf[c + i] = if r { 1.0 } else { 0.0 };
    }
    c += 78;
    for i in 0..5 {
        buf[c + i] = f32::from(input.five_status_bonus[i]) * 0.05;
    }
    c += 5;
    if let Some(ev) = input.event_strength {
        buf[c] = f32::from(ev - 20) * 0.2;
    }
    c += 1;
    let vitality = input.vital.zip(input.max_vital);
    if let Some((v, mv)) = vitality {
        buf[c] = (f32::from(v) - 50.0) * 0.02;
        buf[c + 1] = (f32::from(mv) - 100.0) * 0.1;
    }
    c += 2;
    if let Some(m) = input.mood.filter(|m| (1..=5).contains(m)) {
        buf[c + usize::from(m - 1)] = 1.0;
    }
    c += 5;

    let mut stats_int = [0i32; 5];
    for i in 0..5 {
        if let Some(d) = input.stats_disp[i] {
            stats_int[i] = to_internal_u32(d) as i32;
            buf[c + i] = stats_int[i] as f32 * 0.003;
        }
    }
    c += 5;
    let mut limits_int = UAF_BASIC_STATUS_LIMIT_INTERNAL;
    for i in 0..5 {
        if let Some(d) = input.caps_disp[i] {
            limits_int[i] = to_internal_u32(d) as i32;
            buf[c + i] = (limits_int[i] - UAF_BASIC_STATUS_LIMIT_INTERNAL[i]) as f32 * 0.01;
        }
    }
    c += 5;
    let sp_term = input.skill_pt.map_or(0.0, |sp| input.pt_score_rate * sp as f32);
    let obs_skill = input.skill_score.map_or(sp_term, |s| s + sp_term);
    buf[c] = obs_skill * 0.0002;
    buf[c + 1] = input.pt_score_rate - 2.0;
    c += 2;
    if input.conditions_known {
        if input.failure_rate_bias < 0 { buf[c] = f32::from(input.failure_rate_bias) * 0.5; }
        if input.failure_rate_bias > 0 { buf[c + 1] = f32::from(input.failure_rate_bias) * 0.5; }
        if input.is_ai_jiao { buf[c + 2] = 1.0; }
        if input.is_positive_thinking { buf[c + 3] = 1.0; }
    }
    c += 4;
    if let Some(blue) = input.zhong_ma_blue {
        for i in 0..5 { buf[c + i] = f32::from(blue[i]) * 0.1; }
    }
    c += 5;
    if let Some(ex) = input.zhong_ma_extra {
        for i in 0..5 { buf[c + i] = f32::from(ex[i]) * 0.03; }
        buf[c + 5] = f32::from(ex[5]) * 0.01;
    }
    c += 6;
    buf[c] = input.saihou * 0.03;
    c += 1;

    // [257..284] 3 NPCs, fixed stride 9
    for p in 0..3 {
        if p == 2 && input.friend.kind != 0 { break; }
        let base = c + p * 9;
        if let Some(fr) = input.npcs[p].friendship {
            buf[base] = f32::from(fr) * 0.01;
            buf[base + 1] = if fr >= 40 { 1.0 } else { 0.0 };
            buf[base + 2] = if fr >= 60 { 1.0 } else { 0.0 };
            buf[base + 3] = if fr >= 80 { 1.0 } else { 0.0 };
        }
        for tr in 0..5 {
            if input.npcs[p].at_train[tr] { buf[base + 4 + tr] = 1.0; }
        }
    }
    c += 27;

    // [284..299] training colors
    for i in 0..5 {
        if let Some(col) = input.state.training_colors[i] {
            buf[c + i * 3 + col.index()] = 1.0;
        }
    }
    c += 15;

    // [299..419] 15 sport levels
    let target_lv = uaf_next_tournament_target(input.turn);
    let mut obs_color_total = [0i32; 3];
    for color in 0..3 {
        for t in 0..5 {
            if let Some(raw_lv) = input.state.sport_levels[color * 5 + t] {
                let lv = raw_lv.min(100);
                obs_color_total[color] += i32::from(lv);
                buf[c] = f32::from(lv) * 0.02;
                buf[c + 1 + usize::from((lv / 10).min(5))] = 1.0;
                buf[c + 7] = if lv >= target_lv { 1.0 } else { 0.0 };
            }
            c += 8;
        }
    }

    // [419] last_turn_not_train (gated by [583])
    buf[c] = if input.last_turn_not_train == Some(true) { 1.0 } else { 0.0 };
    c += 1;
    // [420..424] consultations_remaining
    if let Some(rem) = input.state.consultations_remaining.filter(|&r| r <= 3) {
        buf[c + usize::from(rem)] = 1.0;
    }
    c += 4;
    // [424..442] buff_num (gated by [577..579])
    for bn in input.buff_num {
        if let Some(n) = bn {
            buf[c + usize::from(n.min(5))] = 1.0;
        }
        c += 6;
    }
    // [442..456] scenario friend (stage/outings/guyou gated by [1084])
    if (1..=2).contains(&input.friend.kind) && input.friend.deck_slot.is_some() {
        buf[c + usize::from(input.friend.kind - 1)] = 1.0;
        if input.friend.stage_known {
            buf[c + 2 + usize::from(input.friend.stage.min(2))] = 1.0;
            buf[c + 5 + usize::from(input.friend.outings_used.min(5))] = 1.0;
            buf[c + 13] = if input.friend.guyou_effective { 1.0 } else { 0.0 };
        }
        buf[c + 11] = 2.0 * (input.friend.vital_bonus - 1.0);
        buf[c + 12] = 4.0 * (input.friend.status_bonus - 1.0);
    }
    c += 14;

    // [456..495] color totals (sidebar-observed or exact sum; zeroed when unknown)
    let mut color_total_known = [false; 3];
    for color in 0..3 {
        let exact = color_total_exact(input, color);
        let obs_tot = input.state.color_totals[color];
        let known = obs_tot.is_some() || exact;
        color_total_known[color] = known;
        if known {
            let lvt = obs_tot.map_or(obs_color_total[color], i32::from).clamp(0, 500);
            let lv50 = (lvt / 50).min(10);
            let rem = 50 * (lv50 + 1) - lvt;
            buf[c] = 0.004 * lvt as f32;
            buf[c + 1] = 0.02 * rem as f32;
            buf[c + 2 + lv50 as usize] = 1.0;
        }
        c += 13;
    }

    // [495..516] confirmed tournament losses (zero fabrication)
    let finished = uaf_completed_tournaments(input.turn);
    let (mut confirmed_comps, mut confirmed_wins) = (0i32, [0i32; 3]);
    let (mut have_lose, mut have_big_lose, mut have_lose_col) = (false, false, [false; 3]);
    for wins in input.comp_color_wins.iter().take(finished).flatten() {
        confirmed_comps += 1;
        let mut tot = 0i32;
        for color in 0..3 {
            let w = i32::from(wins[color].min(5));
            confirmed_wins[color] += w;
            tot += w;
            if w < 5 { have_lose = true; have_lose_col[color] = true; }
        }
        if tot < 12 { have_big_lose = true; }
    }
    for cw in confirmed_wins {
        if confirmed_comps > 0 {
            let losses = (confirmed_comps * 5 - cw).clamp(0, 6) as usize;
            buf[c + losses] = 1.0;
        }
        c += 7;
    }
    buf[c] = input.training_bonus.map_or(0.0, |tb| f32::from(tb) * 0.02);
    c += 1;

    // [517..577] training values, loss flags, multipliers
    // One training mask covers values, failure, level gain, shine, multiplier and hint mean.
    let tiles = input.tiles.map(|tile| tile.filter(|t| t.is_complete()));
    for tile in &tiles {
        if let Some(t) = tile {
            // The page prints display points. The simulator adds its forecast to the internal
            // stat and only then applies the cap. An unread stat stops the turn before this.
            for j in 0..5 {
                let gain = input.stats_disp[j].map_or(t.stat_gains[j], |stat| gain_to_internal(stat, t.stat_gains[j]));
                buf[c + j] = gain as f32 * 0.02;
            }
            buf[c + 5] = t.sp_gain as f32 * 0.02;
            buf[c + 6] = t.vital_change as f32 * 0.05;
        }
        c += 7;
    }
    for t in &tiles { buf[c] = t.map_or(0.0, |v| f32::from(v.fail_rate) * 0.02); c += 1; }
    for t in &tiles { buf[c] = t.and_then(|v| v.level_gain).map_or(0.0, |g| f32::from(g) * 0.2); c += 1; }
    for t in &tiles { buf[c] = if t.is_some_and(|v| v.shining) { 1.0 } else { 0.0 }; c += 1; }
    buf[c] = if have_lose { 1.0 } else { 0.0 }; c += 1;
    buf[c] = if have_big_lose { 1.0 } else { 0.0 }; c += 1;
    for fl in have_lose_col { buf[c] = if fl { 1.0 } else { 0.0 }; c += 1; }
    for t in &tiles { buf[c] = t.and_then(|v| v.card_multiplier).map_or(0.0, |m| m - 1.0); c += 1; }

    // [577..587] 10 pure-vision UAF observability channels (uaf_nn_v2.1)
    for b in input.buff_num { buf[c] = if b.is_some() { 1.0 } else { 0.0 }; c += 1; }
    for i in 0..3 {
        let active = input.state.heat_active[i].or_else(|| input.buff_num[i].map(|n| n > 0));
        buf[c] = if active == Some(true) { 1.0 } else { 0.0 };
        c += 1;
    }
    buf[c] = if input.last_turn_not_train.is_some() { 1.0 } else { 0.0 }; c += 1;
    for k in color_total_known { buf[c] = if k { 1.0 } else { 0.0 }; c += 1; }
    debug_assert_eq!(c, UAF_NN_V2_GLOBAL_V1_DIM);

    // Part 2A [587..625]: track & objective conditioning (38)
    c = encode_objective_and_calendar(
        &mut buf, c, input, spec, turn0, &stats_int, &limits_int,
    );

    // Part 2C [1035..1100]: pure-vision observable masks & permutation-invariant hint/consult state
    for lv in input.state.sport_levels { buf[c] = if lv.is_some() { 1.0 } else { 0.0 }; c += 1; }
    for idx in 0..15 {
        buf[c] = if input.state.sport_levels[idx].is_some() {
            (f32::from(input.sport_level_age[idx]) / 12.0).min(1.0)
        } else {
            1.0
        };
        c += 1;
    }
    for color in 0..3 { buf[c] = if color_total_exact(input, color) { 1.0 } else { 0.0 }; c += 1; }
    for (k, cw) in input.comp_color_wins.iter().enumerate() { buf[c] = if k < finished && cw.is_some() { 1.0 } else { 0.0 }; c += 1; }
    for (k, cw) in input.comp_color_wins.iter().enumerate() {
        buf[c] = if k < finished && let Some(w) = cw {
            f32::from(w[0].min(5) + w[1].min(5) + w[2].min(5)) / 15.0
        } else { 0.0 };
        c += 1;
    }
    for flag in [
        vitality.is_some(), input.conditions_known, input.skill_score.is_some(),
        input.event_strength.is_some(), input.zhong_ma_blue.is_some(),
        input.zhong_ma_extra.is_some(), input.friend.stage_known, input.training_bonus.is_some(),
    ] {
        buf[c] = if flag { 1.0 } else { 0.0 }; c += 1;
    }
    for t in &tiles { buf[c] = if t.is_some() { 1.0 } else { 0.0 }; c += 1; }
    buf[c] = if input.cards.iter().any(|card| card.guest.is_some()) { 1.0 } else { 0.0 }; c += 1;
    for tr in 0..5 {
        let (mut sum, mut cnt) = (0.0f32, 0u32);
        if tiles[tr].is_some() {
            for card in &input.cards {
                if card.at_train[tr] && card.is_hint {
                    sum += card.desired_hint_weight;
                    cnt += 1;
                }
            }
        }
        buf[c] = if cnt > 0 { sum / cnt as f32 } else { 0.0 };
        c += 1;
    }
    let deck_hint_sum: f32 = input.cards.iter().map(|card| card.desired_hint_weight).sum();
    buf[c] = deck_hint_sum / 6.0; c += 1;
    buf[c] = input.desired_hint_score / 20.0; c += 1;
    buf[c] = (f32::from(input.consulted_steps) / 3.0).min(1.0); c += 1;
    debug_assert_eq!(c, UAF_NN_V2_GLOBAL_DIM);

    // Part 3 [1100..1634]: 6 support card tokens (6 * 89)
    for (idx, card) in input.cards.iter().enumerate() {
        let cb = &mut buf[UAF_NN_V2_GLOBAL_DIM + idx * UAF_NN_V2_CARD_DIM..];
        if let Some(fr) = card.friendship {
            cb[0] = f32::from(fr) / 100.0;
            cb[1] = if fr >= 80 { 1.0 } else { 0.0 };
            cb[2] = if fr >= 100 { 1.0 } else { 0.0 };
        }
        cb[3] = if card.is_hint { 1.0 } else { 0.0 };
        cb[4] = if card.guest.is_some() { 1.0 } else { 0.0 };
        let is_scenario_friend = input.friend.deck_slot == Some(idx)
            || (card.card_params[5] >= 0.5 && card.guest.is_none());
        cb[5] = match card.guest {
            // The search draws what is not visible anew for every future it plays.
            Some(UafGuest::Unseen) => -1.0 / 3.0,
            Some(UafGuest::Passion) => 1.0,
            None if !input.friend.stage_known && is_scenario_friend => 0.0,
            None => f32::from(card.stage) / 3.0,
        };
        cb[6] = card.desired_hint_weight;
        for tr in 0..5 {
            cb[7 + tr] = if card.at_train[tr] { 1.0 } else { 0.0 };
        }
        cb[12..89].copy_from_slice(&card.card_params);
    }
    buf
}

fn encode_objective_and_calendar(
    buf: &mut [f32; UAF_NN_V2_INPUT_DIM],
    mut c: usize,
    input: &UafTurnInput,
    spec: &ObjectiveSpec,
    turn0: usize,
    stats_int: &[i32; 5],
    limits_int: &[i32; 5],
) -> usize {
    buf[c + 2] = 1.0; // Keep the training contract's three objective channels.
    c += 3;
    let inherits = i32::from(turn0 <= 29) + i32::from(turn0 <= 53);
    let reach: [i32; 5] = std::array::from_fn(|i| match input.zhong_ma_blue {
        Some(blue) => limits_int[i] + inherits * (2 * i32::from(blue[i]) + 7),
        None => limits_int[i] + inherits * 7,
    });
    for i in 0..5 { buf[c + i] = f32::from(spec.requested_targets_disp[i]) / 1600.0; }
    c += 5;
    for i in 0..5 { buf[c + i] = if spec.requested_targets_disp[i] > 0 { 1.0 } else { 0.0 }; }
    c += 5;
    for i in 0..5 {
        if spec.requested_targets_disp[i] > 0 {
            let disp = to_display(stats_int[i].clamp(0, u16::MAX as i32) as u16);
            buf[c + i] = ((f64::from(spec.requested_targets_disp[i]) - disp) / 1000.0).clamp(-1.5, 2.0) as f32;
        }
    }
    c += 5;
    for i in 0..5 { buf[c + i] = (to_display(reach[i].clamp(0, u16::MAX as i32) as u16) / 1800.0) as f32; }
    c += 5;
    for i in 0..5 {
        let rdisp = to_display(reach[i].clamp(0, u16::MAX as i32) as u16);
        buf[c + i] = if f64::from(spec.requested_targets_disp[i]) <= rdisp { 1.0 } else { 0.0 };
    }
    c += 5;
    for i in 0..5 { buf[c + i] = (spec.stat_weights[i] * spec.terminal_priorities[i] * 0.5) as f32; }
    c += 5;
    buf[c] = (78 - turn0) as f32 / 78.0; c += 1;
    buf[c] = (spec.deficit_penalty_weight / 10.0) as f32; c += 1;
    buf[c] = spec.overflow_discount as f32; c += 1;
    buf[c] = (spec.skill_pt_weight_scale * 0.5) as f32; c += 1;
    buf[c] = f32::from(input.breeder_target_g1_wins) / 20.0; c += 1;

    if let Some(sched) = &input.schedule {
        for t in 0..78 { buf[c + t] = if sched.slot_type[t] == 2 { 1.0 } else { 0.0 }; }
        c += 78;
        for t in 0..78 { buf[c + t] = if sched.slot_type[t] == 3 { 1.0 } else { 0.0 }; }
        c += 78;
        for t in 0..78 { buf[c + t] = UafRaceSchedule::grade_norm(sched.grade[t]); }
        c += 78;
        for t in 0..78 { buf[c + t] = UafRaceSchedule::distance_norm(sched.distance_type[t]); }
        c += 78;
        for t in 0..78 { buf[c + t] = if sched.surface[t] == 2 { 1.0 } else { 0.0 }; }
        c += 78;
    } else {
        c += 390;
    }
    let sched = input.schedule.as_ref();
    buf[c] = sched.and_then(|s| s.turns_to_next(turn0, true)).map_or(1.0, |d| (d as f32 / 24.0).min(1.0)); c += 1;
    buf[c] = sched.and_then(|s| s.turns_to_next(turn0, false)).map_or(1.0, |d| (d as f32 / 24.0).min(1.0)); c += 1;
    buf[c] = if sched.is_some_and(|s| s.slot_type[turn0] == 2) { 1.0 } else { 0.0 }; c += 1;
    buf[c] = if sched.is_some_and(|s| s.slot_type[turn0] >= 2 && s.grade[turn0] == 1) { 1.0 } else { 0.0 }; c += 1;
    buf[c] = sched.map_or(0.0, |s| s.count_remaining(turn0, 2) as f32 / 25.0); c += 1;
    buf[c] = sched.map_or(0.0, |s| s.count_remaining(turn0, 1) as f32 / 15.0); c += 1;
    buf[c] = f32::from(input.requested_races_hit) / 25.0; c += 1;
    buf[c] = f32::from(input.requested_races_missed) / 10.0; c += 1;
    buf[c] = (f32::from(input.consecutive_race_turns) / 4.0).min(2.0); c += 1;
    buf[c] = f32::from(input.g1_wins) / 20.0; c += 1;
    buf[c] = f32::from(input.g2g3_wins) / 20.0; c += 1;
    buf[c] = input.affinity_score / 50.0; c += 1;
    buf[c] = f32::from(input.race_losses) / 10.0; c += 1;
    buf[c] = input.missed_race_penalty / 2000.0; c += 1;
    if let Some(lock) = input.locked_training_id.filter(|&l| l < 5) {
        buf[c] = 1.0;
        buf[c + 1 + usize::from(lock)] = 1.0;
    }
    c + 6
}
