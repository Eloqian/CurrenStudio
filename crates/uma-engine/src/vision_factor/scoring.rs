use super::*;
use uma_brain::{FactorPolicy, FactorRoll, compare_rolls, factor_key};
use uma_core::FactorTargetConfig;

fn red_tag_group(tag: &str) -> Option<u32> {
    Some(match tag.trim().to_ascii_lowercase().as_str() {
        "turf" => 11,
        "dirt" => 12,
        "front" => 21,
        "pace" => 22,
        "late" => 23,
        "end" => 24,
        "sprint" => 31,
        "mile" => 32,
        "medium" => 33,
        "long" => 34,
        numeric => numeric
            .parse()
            .ok()
            .filter(|n| matches!(n, 11..=12 | 21..=24 | 31..=34))?,
    })
}

const STARS: std::ops::RangeInclusive<u8> = 1..=3;
const URA_GROUP: u32 = 30_001;
/// White groups are numbered in the order the names appear, below the green range.
const WHITE_GROUPS: u32 = 40_000;
const GREEN_GROUP: u32 = 100_000;

/// What was read of a card. An unread white row brings no points. Without its blue and red
/// factor a card cannot be compared.
fn encode_roll(
    lottery_id: u32,
    fs: &ObservedFactorScreen,
    factor_tags: &mut BTreeMap<u32, String>,
) -> Option<FactorRoll> {
    let blue = u32::from(fs.blue_stat.filter(|&stat| stat <= 4 && STARS.contains(&fs.blue_stars))?) + 1;
    let red = red_tag_group(fs.red_tag.as_deref()?).filter(|_| STARS.contains(&fs.red_stars))?;
    let mut factor_ids = vec![blue * 100 + u32::from(fs.blue_stars), red * 100 + u32::from(fs.red_stars)];
    if STARS.contains(&fs.green_stars) {
        factor_ids.push(GREEN_GROUP * 100 + u32::from(fs.green_stars));
        if let Some(label) = &fs.green_label {
            factor_tags.entry(GREEN_GROUP).or_insert_with(|| label.clone());
        }
    }
    for w in &fs.white_factors {
        let key = factor_key(&w.name);
        if key.is_empty() || !STARS.contains(&w.stars) {
            continue;
        }
        let known = factor_tags.range(..GREEN_GROUP).find(|(_, name)| factor_key(name) == key).map(|(&group, _)| group);
        let group = known.unwrap_or(if key == "ura" || key.starts_with("ura决赛") {
            URA_GROUP
        } else {
            WHITE_GROUPS + factor_tags.len() as u32
        });
        // No factor is on a card twice, so one of two equal names was misread.
        if factor_ids.iter().any(|id| id / 100 == group) {
            continue;
        }
        factor_tags.entry(group).or_insert_with(|| w.name.clone());
        factor_ids.push(group * 100 + u32::from(w.stars));
    }
    Some(FactorRoll { lottery_id, factor_ids })
}

/// Every roll that can be compared with its points, the best one first.
pub(super) fn rank(
    observed: &BTreeMap<u8, ObservedFactorScreen>,
    targets: &FactorTargetConfig,
) -> Vec<ScoredRoll> {
    let mut factor_tags = BTreeMap::new();
    let rolls: Vec<_> = observed
        .iter()
        .filter_map(|(&idx, fs)| encode_roll(u32::from(idx), fs, &mut factor_tags))
        .collect();
    let policy = FactorPolicy { targets: targets.clone(), factor_tags };
    compare_rolls(&rolls, &policy).unwrap_or_default()
}
