use super::{integer, parse_countdown};

fn turn_number(s: &str) -> Option<u16> {
    let current = if let Some((n, d)) = s.split_once('/') {
        let n = integer::<u16>(n)?;
        (n <= integer(d)?).then_some(n)?
    } else {
        integer(s)?
    };
    (current > 0).then_some(current)
}

pub(super) const RACE_DAY: &str = "比赛日";

pub(super) fn is_race_day(text: &str) -> bool {
    text.contains(RACE_DAY) || text.contains("比賽日")
}

/// The whole second word of 初级 出道前. A cut piece of another date never equals it.
pub(super) fn is_debut_word(text: &str) -> bool {
    text.trim() == "出道前"
}

/// The day of the race a finals goal names: URA总决赛预赛, 半决赛 or 决赛.
pub(super) fn finals_race_turn(goal: &str) -> Option<u16> {
    let compact: String = goal.chars().filter(|c| !c.is_whitespace()).collect();
    let (_, stage) = compact.split_once("总决赛")?;
    [("预赛", 74), ("半决赛", 76), ("决赛", 78)].into_iter()
        .find_map(|(name, turn)| stage.contains(name).then_some(turn))
}

/// One free turn stands before each race of the finals.
pub(super) fn finals_turn(race: u16, countdown: &str) -> Option<u16> {
    if is_race_day(countdown) {
        return Some(race);
    }
    (parse_countdown(countdown)? == 1).then_some(race - 1)
}

pub fn parse_cn_calendar(date: &str, countdown: Option<&str>) -> Option<u16> {
    if let Some(t) = turn_number(date.trim()) {
        return Some(t);
    }
    let compact: String = date.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("出道前") {
        let cd = countdown?.trim();
        if is_race_day(cd) {
            return Some(12);
        }
        let rem = parse_countdown(cd)?;
        return (1..=11).contains(&rem).then(|| 12 - rem);
    }
    if compact.contains("出道战") || compact.contains("出道赛") {
        return Some(12);
    }
    if compact.contains("预赛") || compact.contains("預賽") {
        let cd = countdown?.trim();
        return if is_race_day(cd) { Some(74) } else { (parse_countdown(cd) == Some(1)).then_some(73) };
    }
    if compact.contains("半决赛") || compact.contains("半決賽") {
        let cd = countdown?.trim();
        return if is_race_day(cd) { Some(76) } else { (parse_countdown(cd) == Some(1)).then_some(75) };
    }
    // Every stage of the finals has this heading. Without its stage the date is unknown.
    if compact.rsplit_once("总决赛").is_some_and(|(_, stage)| !stage.contains("决赛")) {
        return None;
    }
    if ["举办中", "舉辦中", "决赛", "決賽"].iter().any(|k| compact.contains(k)) {
        let cd = countdown?.trim();
        if is_race_day(cd) { return Some(78); }
        let rem = parse_countdown(cd)?;
        return (1..=5).contains(&rem).then(|| 78 - rem);
    }
    let (base, rest) = if let Some(r) = compact
        .strip_prefix("初级")
        .or_else(|| compact.strip_prefix("新秀级"))
        .or_else(|| compact.strip_prefix("新秀"))
    {
        (0u16, r)
    } else if let Some(r) = compact
        .strip_prefix("经典级")
        .or_else(|| compact.strip_prefix("经典"))
    {
        (24u16, r)
    } else {
        let r = compact
            .strip_prefix("资深级")
            .or_else(|| compact.strip_prefix("资深"))
            .or_else(|| compact.strip_prefix("高级"))?;
        (48u16, r)
    };
    let rest = rest.trim_start_matches(['级', '·', '・']);
    let (month_str, after_month) = rest.split_once('月')?;
    let month = integer::<u16>(month_str)?;
    if !(1..=12).contains(&month) || (base == 0 && month < 6) {
        return None;
    }
    let has_early = after_month.contains('前') || after_month.contains('上');
    let has_late = after_month.contains('后')
        || after_month.contains('後')
        || after_month.contains('下');
    if !(has_early ^ has_late) {
        return None;
    }
    let half = u16::from(has_late);
    Some(base + (month - 1) * 2 + 1 + half)
}
