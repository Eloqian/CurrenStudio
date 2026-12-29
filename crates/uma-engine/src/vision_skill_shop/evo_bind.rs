//! Bind the list, modal and completion independently. Only a list row can establish a choice.

use std::{cmp::Reverse, collections::BTreeSet};
use uma_brain::{CatalogSkill, GameCatalog, SkillFit};
use uma_core::{SceneId, SkillPrefConfig};
use uma_vision::skill_scan::ScrollbarState::{Bar, NoBar, Unknown};

use crate::{ObservedControls, ScenarioContext, scenarios::{ScenarioOption, StayGold}};

#[cfg(test)]
#[path = "evo_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "evo_modal_tests.rs"]
mod modal_tests;

#[cfg(test)]
#[path = "evo_stay_tests.rs"]
mod stay_tests;

/// Evolved skills are never for sale, which separates them from namesakes. Some of their titles
/// end in a star, and the reader can take that for the mark of a grade.
pub(crate) fn evolved_skill<'a>(cat: &'a GameCatalog, label: &str) -> Option<&'a CatalogSkill> {
    match cat.exact_skill_peers(label).as_slice() {
        [skill] => Some(*skill),
        [] => cat.find_skill_by_ocr(label, false).filter(|s| s.cost <= 0).or_else(|| {
            match cat.exact_skill_peers(label.trim().strip_suffix(['○', '◎', '×'])?).as_slice() {
                [skill] => Some(*skill).filter(|s| s.cost <= 0 && s.name.ends_with(['☆', '★'])),
                _ => None,
            }
        }),
        _ => None,
    }
}

/// How much the player wants an evolution, then how its limits go with the settings.
pub(crate) type EvolutionRank = (i32, Option<SkillFit>);

pub(crate) fn evolution_rank(cat: &GameCatalog, prefs: &SkillPrefConfig, id: u32) -> EvolutionRank {
    // `wish_rank` counts from the most wanted skill down.
    let wish = prefs.wish_rank(id).map_or_else(
        || i32::from(prefs.skill_priorities.get(&id).copied().unwrap_or(0).min(0)),
        |place| 10 - place as i32,
    );
    (wish, cat.skill_fit(prefs, id))
}

/// The radio list an evolution belongs to. The evolutions of one gold skill of a
/// trainee exclude each other and differ only in the last two digits of their id,
/// although the data gives each its own group.
fn choice_family(skill: &CatalogSkill) -> i32 {
    if !of_scenario(skill.id) { (skill.id / 100) as i32 } else { skill.group_id }
}

/// The evolutions of a trainee carry her number in front.
pub(crate) fn of_scenario(id: u32) -> bool {
    id < 100_000_000
}

/// Marks 不进化 among the choices of a gold skill. No skill has an id this high.
const KEEPS_GOLD: u32 = 1 << 31;

pub(crate) fn is_evolution(id: u32) -> bool {
    id < KEEPS_GOLD
}

fn modal_notice(line: &str) -> bool {
    matches!(
        line,
        "技能进化" | "技能进化确认" | "无法恢复" | "进化前" | "进化条件"
    ) || (line.contains("进化")
        && (line.starts_with("是否")
            || line.starts_with("确定要")
            || line.ends_with("吗？")
            || [
                "以下技能",
                "下列技能",
                "无法",
                "不可",
                "技能已进化",
                "已成功进化",
                "进化成功",
                "进化完成",
                "已完成进化",
                "进化后将",
                "进化后会",
                "进化后，",
            ]
            .iter()
            .any(|word| line.contains(word))))
}

/// Modal OCR may deliver "base → target" as one, two or three boxes.
/// The 进化后 heading has the same role as an arrow. Resolve each destination
/// exactly once, including on the independently observed completion.
pub(crate) fn resolve_evolved_skill_ids(labels: &[String], cat: &GameCatalog) -> Vec<u32> {
    let mut lines = labels
        .iter()
        .map(|s| s.trim())
        .filter(|line| line.contains('→') || !modal_notice(line))
        .map(|line| if line == "进化后" { "→" } else { line })
        .peekable();
    let mut ids = BTreeSet::new();
    while let Some(mut line) = lines.next() {
        if !line.is_empty()
            && !line.contains('→')
            && let Some(arrow) = lines.next_if(|s| s.starts_with('→'))
        {
            line = arrow;
        }
        let label = match line.split_once('→') {
            Some((_, target)) if target.trim().is_empty() => lines.next().unwrap_or_default(),
            Some((_, target)) => target.trim(),
            None => line,
        };
        if label.contains('→') {
            return Vec::new();
        }
        let Some(skill) = evolved_skill(cat, label) else {
            return Vec::new();
        };
        if !ids.insert(skill.id) {
            return Vec::new();
        }
    }
    ids.into_iter().collect()
}

/// Preserve singleton journal keys and make multi-row keys independent of OCR order.
pub(crate) fn evolution_key(ids: &BTreeSet<u32>) -> String {
    let suffix = ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    format!("evolve-{suffix}")
}

pub(crate) fn bind_skill_evolution(
    ctx: &mut ScenarioContext<'_>,
    controls: &ObservedControls,
    catalog: Option<&GameCatalog>,
) {
    ctx.skill_list.career_completion = controls.career_completion;
    ctx.skill_list.factor_order.clone_from(&controls.factor_order);
    if ctx.screen.scene != SceneId::SkillEvolution {
        return;
    }
    ctx.flow_input.continue_button = None;
    let list = &mut ctx.skill_list;
    list.evolution_rows.clear();
    list.evolution_unfinished = true;
    list.evolution_stay = None;
    list.evolution_scroll_up = None;
    list.evolution_list_confirm = None;
    list.evolution.clear();
    list.evolution_checked.clear();
    list.evolution_select_tap = None;
    list.evolution_confirm = None;
    list.evolution_skip = None;
    list.evolution_complete = None;
    list.evolution_go_on = None;
    list.evolution_back = None;
    list.scenario_options.clear();
    list.scenario_left = None;
    list.scenario_unread = false;
    list.scroll = None;
    let Some(evo) = controls.skill_evolution.as_ref() else {
        return;
    };
    // Reconciliation runs before binding. Dismissing a pending completion
    // would discard the only frame that can prove the dispatched portfolio.
    if ctx.awaiting_receipt {
        return;
    }
    if evo.is_complete_modal {
        list.evolution_complete = evo.confirm_tap;
        return;
    }
    let prefs = &ctx.config.skill_prefs;
    // What the player ticked before 继续 stays.
    let by_hand = ctx.config.prep.stop_before_skills;
    if evo.is_scenario_page {
        (list.evolution_go_on, list.evolution_back) = (evo.confirm_tap, evo.skip_tap);
        list.scenario_left = evo.scenario_left;
        list.scenario_unread = evo.has_unreadable_row;
        for opt in &evo.options {
            let Some((cat, skill)) = catalog.and_then(|cat| Some((cat, evolved_skill(cat, &opt.label)?))) else {
                list.scenario_unread = true;
                continue;
            };
            // The gold skill works everywhere, its evolution only within limits. One that is of no use
            // to the player's distances, styles or ground would be a loss.
            let (wish, fit) = evolution_rank(cat, prefs, skill.id);
            let wanted = !by_hand && !prefs.skip_skill_evolution && !prefs.banned_skill_ids.contains(&skill.id)
                && (wish > 0 || wish == 0 && fit.is_some_and(|fit| fit > SkillFit::No));
            list.scenario_options.push(ScenarioOption { id: skill.id, checked: opt.checked, wanted, target: opt.target });
        }
        return;
    }
    if evo.is_skip_confirm_modal {
        if prefs.skip_skill_evolution {
            list.evolution_skip = evo.confirm_tap;
        }
        return;
    }
    // Nothing evolves on this page, so skipping goes on through it.
    if evo.keeps_all {
        list.evolution_back = evo.skip_tap;
        list.evolution_confirm = evo.confirm_tap.map(|tap| (BTreeSet::new(), tap));
        return;
    }
    if prefs.skip_skill_evolution && !by_hand && evo.skip_tap.is_some() {
        list.evolution_skip = evo.skip_tap;
        return;
    }
    if evo.is_confirm_modal {
        list.evolution_back = evo.skip_tap;
        let Some(cat) = catalog else { return };
        let ids = resolve_evolved_skill_ids(&evo.modal_skill_labels, cat);
        if !ids.is_empty() && (by_hand || !ids.iter().any(|id| prefs.banned_skill_ids.contains(id))) {
            list.evolution_confirm = evo.confirm_tap.map(|tap| (ids.into_iter().collect(), tap));
        }
        return;
    }
    // Every gold skill stays, and all of them are on this page. No title is needed for that, and
    // what earlier pictures showed does not count.
    if prefs.skip_skill_evolution && !by_hand && evo.scrollbar == NoBar
        && (evo.evolution_ticked.is_some() || !evo.opt_outs.is_empty())
    {
        list.evolution_stay = Some(StayGold {
            select: evo.opt_outs.iter().find(|keep| !keep.checked).map(|keep| keep.target),
            confirm: evo.confirm_tap.filter(|_| evo.evolution_ticked == Some(false)),
        });
        return;
    }
    if evo.has_unreadable_row {
        return;
    }
    // A paginated picker needs both scrollbar evidence and usable swipe geometry.
    match evo.scrollbar {
        Unknown if evo.list_rect_px.is_some() => return,
        Bar {
            at_bottom: false, ..
        } if evo.list_rect_px.is_none() => return,
        _ => {}
    }

    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for opt in &evo.options {
        let Some((cat, skill)) = catalog.and_then(|cat| Some((cat, evolved_skill(cat, &opt.label)?))) else {
            return;
        };
        if !seen.insert(skill.id) {
            return;
        }
        let rank = if by_hand && opt.checked { (i32::MAX, None) } else { evolution_rank(cat, prefs, skill.id) };
        rows.push((rank, skill, opt));
    }
    rows.sort_by_key(|row| Reverse(row.0));
    for (rank, skill, opt) in rows {
        let id = skill.id;
        list.evolution_rows
            .push((id, choice_family(skill), rank, opt.target));
        if opt.checked {
            list.evolution_checked.insert(id);
        }
        // 不进化 is taken only when nothing else of its gold skill may be.
        for keep in evo.opt_outs.iter().filter(|keep| keep.after == opt.label) {
            let family = choice_family(skill);
            let id = KEEPS_GOLD | family.unsigned_abs();
            let rank = (if by_hand && keep.checked { i32::MAX } else { i32::MIN }, None);
            list.evolution_rows.push((id, family, rank, keep.target));
            list.evolution.insert(id);
            if keep.checked {
                list.evolution_checked.insert(id);
            }
        }
        if rank.0 == i32::MAX || !prefs.skip_skill_evolution && !prefs.banned_skill_ids.contains(&id) {
            list.evolution.insert(id);
            if !opt.checked && evo.scrollbar == NoBar && evo.options.len() == 1 {
                list.evolution_select_tap = Some(opt.target);
            }
        }
    }
    // What the player chose must not be chosen anew because a row was missed. A gold skill without
    // a tick is open only when its 不进化 was read as well, and none is while the way on is.
    let whole = |family: i32| {
        let of_family = || list.evolution_rows.iter().filter(|row| row.1 == family);
        of_family().any(|row| list.evolution_checked.contains(&row.0))
            || evo.confirm_tap.is_none() && of_family().any(|row| !is_evolution(row.0))
    };
    if by_hand && evo.scrollbar == NoBar && !list.evolution_rows.iter().all(|row| whole(row.1)) {
        list.evolution_rows.clear();
        list.evolution.clear();
        list.evolution_checked.clear();
        list.evolution_select_tap = None;
        return;
    }
    let has_row_evidence = !evo.options.is_empty() || !evo.disabled_labels.is_empty();
    if let Bar { at_top, at_bottom } = evo.scrollbar
        && let Some(rect) = evo.list_rect_px
    {
        let x = (rect.x + rect.width / 2) as i32;
        let y = |percent: u32| (rect.y + rect.height * percent / 100) as i32;
        let swipe = |from, to| crate::scenarios::ListSwipe {
            from: (x, y(from)),
            to: (x, y(to)),
            duration_ms: super::navigation::SWIPE_DURATION_MS,
        };
        list.scroll = (has_row_evidence && !at_bottom).then(|| swipe(84, 18));
        list.evolution_scroll_up = (!at_top).then(|| swipe(18, 84));
    }
    list.evolution_unfinished = !evo.verified_list_end();
    if has_row_evidence && (!list.evolution_unfinished || list.scroll.is_some()) {
        list.evolution_list_confirm = evo.confirm_tap;
        list.evolution_skip = evo.skip_tap;
    }
}
