use super::{BuffTier, CatalogEventChoice, CatalogEventOutcome, EventQuery, GameCatalog};
use crate::game_catalog::CatalogSkill;

/// A bad condition, or a taught skill that works against the trainee.
const HARM: i64 = -140;
const MAX_HINT_LV: i64 = 5;
/// A card's story and its outings can all still come while a whole year is left.
const STORY_TURNS: i64 = 24;

/// What a point of energy and of bond is worth, in hundredths of a point of score. A stat point is
/// worth 90 at the lowest priority. R9's search judged up to 865 boards again with 20 energy, 5
/// bond, one mood level, 40 skill points or 25 stat points more. In stat points, energy is worth 0.8
/// in the first year, 1.2 in the second and 2 in the third, bond 1.35, 0.55 and 0.3, a mood level
/// 17 (126 boards) and a skill point 0.45.
struct Worth {
    energy: i64,
    bond: i64,
}

const MOOD: i64 = 1600;

impl Worth {
    fn on(turn: Option<u16>, turns_left: Option<u16>) -> Self {
        let (energy, bond) = match turn {
            Some(t) if t <= 24 => (75, 120),
            Some(t) if t <= 48 => (110, 50),
            Some(t) if t <= 60 => (180, 30),
            Some(_) => (180, 0),
            None => (110, 50),
        };
        // The last trainings need little of it.
        Self { energy: if turns_left.is_some_and(|n| n <= 2) { 70 } else { energy }, bond }
    }
}

/// In hundredths of a point of score.
fn score_stats(out: &CatalogEventOutcome, query: &EventQuery) -> i64 {
    let mut attributed = 0i64;
    let mut score = 0i64;
    for (i, &delta) in out.stats.iter().enumerate() {
        attributed += i64::from(delta);
        if delta == 0 {
            continue;
        }
        let mut weight = query
            .stat_priorities
            .map_or(100i64, |p| 75 + 15 * i64::from(p[i].min(5)));
        let eff = if delta > 0 {
            let capped = match (query.five_status, query.five_status_limit) {
                (Some(cur), Some(lim)) => delta.min((i32::from(lim[i]) - i32::from(cur[i])).max(0)),
                _ => delta,
            };
            if let Some(cur) = query.five_status {
                if let Some(targets) = query.stat_targets
                    && targets[i] > 0
                    && cur[i] >= targets[i]
                {
                    weight /= 2;
                } else if let Some(lim) = query.five_status_limit
                    && cur[i].saturating_add(100) >= lim[i]
                {
                    weight = weight * 60 / 100;
                }
            }
            capped
        } else {
            delta
        };
        score = score.saturating_add(i64::from(eff) * weight);
    }
    score.saturating_add(100 * out.stats_sum.saturating_sub(attributed))
}

fn score_hint(skill: &CatalogSkill, hint_lv: i64, catalog: &GameCatalog, query: &EventQuery) -> i64 {
    if query.banned_skill_ids.contains(&skill.id) {
        0
    } else if query.curated_skill_ids.contains(&skill.id) {
        let base = if skill.rarity >= 2 { 70 } else { 45 };
        base + 8 * hint_lv.max(1)
    } else if skill.rarity >= 2 {
        35 + 6 * hint_lv.max(1)
    } else if query.curated_skill_ids.iter().any(|id| {
        !query.banned_skill_ids.contains(id)
            && catalog.skill_by_id(*id).is_some_and(|gold| {
                gold.rarity == 2 && gold.cost > 0 && crate::skill_match::precedes(skill, gold)
            })
    }) {
        // A prerequisite discounts part of the curated purchase path.
        30 + 5 * hint_lv.max(1)
    } else {
        unasked_hint(hint_lv)
    }
}

/// A skill nobody asked for only gets cheaper. An estimate: about 15 skill points for a hint.
fn unasked_hint(hint_lv: i64) -> i64 {
    6 + hint_lv
}

fn score_outcome(
    out: &CatalogEventOutcome,
    catalog: &GameCatalog,
    prefer_energy: bool,
    query: &EventQuery,
    avoid_skill_hints: bool,
) -> (bool, i64) {
    let max_turn = query.scenario.map_or(78, |s| s.max_turn());
    let rem_turns = query.turn.map(|t| max_turn.saturating_sub(t));
    let max_v = i32::from(query.max_vital.unwrap_or(100));
    let eff_energy = if out.energy_delta > 0 {
        query.vital.map_or(out.energy_delta, |v| {
            let v_abs = (i32::from(v) * max_v + 50) / 100;
            out.energy_delta.min((max_v - v_abs).max(0))
        })
    } else {
        out.energy_delta
    };
    let eff_mood = if out.mood_delta > 0 && query.mood == Some(5) {
        0
    } else {
        out.mood_delta
    };
    let worth = Worth::on(query.turn, rem_turns);
    // An unread turn counts as the middle of the career.
    let turns_left = i64::from(rem_turns.unwrap_or(max_turn / 2));
    // A higher maximum fills nothing now but helps at every later rest. A point is worth half
    // of what energy is worth over the career at the start, and nothing at the end.
    let max_energy = 60 * i64::from(out.max_energy_delta) * turns_left / 78;
    let story = 90 * turns_left.min(STORY_TURNS) / STORY_TURNS;
    let recovery = if prefer_energy {
        worth.energy * i64::from(eff_energy) + max_energy + MOOD * i64::from(eff_mood)
    } else {
        0
    };
    let buff_bonus = match out.buff_tier {
        BuffTier::Cutler => {
            if rem_turns.is_some_and(|r| r <= 4) {
                150
            } else {
                400
            }
        }
        BuffTier::Charm => match query.turn {
            Some(t) if t <= 24 => 180,
            Some(t) if t <= 40 => 100,
            Some(_) => 25,
            None => 60,
        },
        BuffTier::PracticeGood => match query.turn {
            Some(t) if t <= 48 => 90,
            Some(_) => 30,
            None => 60,
        },
        BuffTier::Good => 40,
        BuffTier::Bad => HARM,
        BuffTier::None => {
            if out.has_bad_buff {
                HARM
            } else if out.has_good_buff {
                40
            } else {
                0
            }
        }
    };
    let hint_lv = i64::from(out.hint_lv.clamp(0, 5));
    let learned = || {
        out.learned_skills
            .iter()
            .filter_map(|name| catalog.skills.values().find(|s| s.name == *name))
    };
    let learns_harm = learned().any(|s| s.rate < 0);
    let hint_score = if avoid_skill_hints {
        if out.has_skill_hint || !out.skill_names.is_empty() || learned().any(|s| s.rate > 0) {
            -40
        } else {
            0
        }
    } else {
        out.skill_names
            .iter()
            .filter_map(|name| catalog.resolve_event_skill_hint(name))
            .map(|sk| score_hint(sk, hint_lv, catalog, query))
            .max()
            .unwrap_or_else(|| {
                if out.has_skill_hint {
                    unasked_hint(hint_lv)
                } else {
                    0
                }
            })
            // A taught skill costs nothing, so it is worth at least its best hint.
            .saturating_add(
                learned()
                    .filter(|s| s.rate > 0)
                    .map(|sk| score_hint(sk, MAX_HINT_LV, catalog, query))
                    .sum(),
            )
    };
    // A breeder buys more skills with them, and every skill can become a factor.
    let skill_points = i64::from(out.skill_pt) * if query.is_breeder { 54 } else { 40 };
    let measured = skill_points + worth.bond * i64::from(out.bond_delta) + recovery;
    let total = score_stats(out, query)
        .saturating_add(measured + 50)
        .div_euclid(100)
        .saturating_add(hint_score)
        .saturating_add(buff_bonus)
        .saturating_add(if learns_harm { HARM } else { 0 })
        .saturating_add(if out.cures_illness && query.has_illness == Some(true) {
            120
        } else {
            0
        })
        .saturating_add(if out.ends_chain { -story } else { 0 })
        .saturating_add(if out.opens_outings { story } else { 0 })
        .saturating_add(if out.unique_lv_up { 30 } else { 0 });
    let avoids_loss = out.energy_delta >= 0
        && out.mood_delta >= 0
        && out.stats_sum >= 0
        && !out.has_bad_buff
        && !learns_harm
        && out.buff_tier != BuffTier::Bad;
    (avoids_loss, total)
}

pub(super) fn score(
    choice: &CatalogEventChoice,
    catalog: &GameCatalog,
    prefer_energy: bool,
    query: &EventQuery,
    avoid_skill_hints: bool,
) -> (bool, i64) {
    let (s_safe, s_val) = score_outcome(
        &choice.success_outcome(),
        catalog,
        prefer_energy,
        query,
        avoid_skill_hints,
    );
    if let Some(fail) = &choice.failure {
        let (f_safe, f_val) = score_outcome(fail, catalog, prefer_energy, query, avoid_skill_hints);
        let blended = (2 * s_val + 3 * f_val) / 5;
        return (prefer_energy && s_safe && f_safe, blended);
    }
    (prefer_energy && s_safe, s_val)
}
