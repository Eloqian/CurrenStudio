//! What the points left after the wishes go to, on the packaged game data.
use uma_brain::{
    BreederContext, BreederPriors, GameCatalog, MissingAptitudePolicy, ScannedSkillOffer, SkillFit, SkillShopVisit,
    plan_vision_breeding_skills,
};
use uma_core::{
    FactorTargetConfig, RaceSurface, RunningStyle as Style, SkillBuyRule, SkillColor as Color, SkillDistance as Distance, SkillLeftoverRule, SkillPrefConfig,
};

#[path = "fixtures/game_data.rs"]
mod data;

fn catalog() -> &'static GameCatalog {
    data::packaged_catalog()
}

fn id(name: &str) -> u32 {
    catalog().find_skill_by_ocr(name, true).unwrap_or_else(|| panic!("{name}")).id
}

/// For a parent that runs late over medium and long distances.
fn late() -> SkillPrefConfig {
    let mut prefs = SkillPrefConfig::default();
    prefs.skill_types.styles = vec![Style::Late];
    prefs.skill_types.distances = vec![Distance::Medium, Distance::Long];
    prefs
}

/// Titles and prices, 0 for a learned skill. The names of what the plan pays for.
fn bought_with(targets: &FactorTargetConfig, points: u32, list: &[(&str, u32)], prefs: &SkillPrefConfig, post_career: bool) -> Vec<String> {
    let offers: Vec<_> = list.iter().map(|&(name, cost)| ScannedSkillOffer {
        name_ocr: name.into(), cost: (cost > 0).then_some(cost), hint_discount_pct: None, acquired: cost == 0, buyable_now: cost > 0,
    }).collect();
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let mut ctx = BreederContext { missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default() };
    ctx.score_factors(catalog(), &priors, targets, prefs);
    let visit = SkillShopVisit { turn: Some(if post_career { 78 } else { 31 }), post_career };
    let plan = plan_vision_breeding_skills(catalog(), points, &offers, &priors, &ctx, prefs, visit).unwrap();
    assert!(plan.unmatched_ocr.is_empty(), "{:?}", plan.unmatched_ocr);
    let mut names = plan.selected_names;
    names.sort_unstable();
    names
}

fn bought(points: u32, list: &[(&str, u32)], prefs: &SkillPrefConfig, post_career: bool) -> Vec<String> {
    bought_with(&FactorTargetConfig::default(), points, list, prefs, post_career)
}

#[test]
fn the_packaged_table_tells_color_and_limits() {
    let kind = |name: &str| {
        let kind = catalog().skill_kind(id(name)).unwrap();
        (kind.color, kind.styles.as_slice(), kind.distances.as_slice())
    };
    assert_eq!(kind("京都赛场○"), (Some(Color::Green), &[][..], &[][..]));
    assert_eq!(kind("居中诀窍○"), (Some(Color::Green), &[Style::Late][..], &[][..]));
    assert_eq!(kind("登山家"), (Some(Color::Yellow), &[][..], &[][..]));
    assert_eq!(kind("深呼吸"), (Some(Color::Blue), &[][..], &[Distance::Long][..]));
    assert_eq!(kind("紧追不放"), (Some(Color::Yellow), &[Style::Pace, Style::Late][..], &[][..]));
    assert_eq!(kind("将军"), (Some(Color::GoldYellow), &[Style::Pace, Style::Late][..], &[][..]));
    assert_eq!(kind("浑然忘我"), (Some(Color::GoldYellow), &[Style::Late][..], &[Distance::Long][..]));
    assert_eq!(kind("圆弧艺术家").0, Some(Color::GoldBlue));
    assert_eq!(kind("府中奇才").0, Some(Color::Green), "gold green is green");
    assert_eq!((kind("领跑踌躇").0, kind("迷魂术").0), (Some(Color::Red), Some(Color::GoldRed)));
    // Red skills name the style of the rivals, which is no limit of their own.
    assert_eq!(kind("领跑踌躇").1, []);
    assert_eq!((kind("大差距领跑").0, kind("大差距领跑").1), (None, &[Style::Front][..]));
    assert_eq!(kind("顺时针×").0, None, "harmful");
    // One effect needs the distance and the other works on every other one.
    assert_eq!(catalog().skill_kind(910271).unwrap().distances, []);
}

/// 101502, 101902 and 102001 each make one of two evolutions out of a gold skill.
#[test]
fn an_evolution_fits_by_distance_style_and_ground() {
    let fit = |prefs: &SkillPrefConfig, name: &str| {
        let evolved = catalog().exact_skill_peers(name).into_iter().find(|skill| skill.cost == 0).unwrap();
        catalog().skill_fit(prefs, evolved.id).unwrap()
    };
    let mut prefs = SkillPrefConfig::default();
    // Without a distance only the skill without a limit is sure to work.
    assert_eq!((fit(&prefs, "圆舞曲艺术家"), fit(&prefs, "降临于弯道的歌剧之王")), (SkillFit::Yes, SkillFit::Partly));
    assert_eq!((fit(&prefs, "超特急交稿！"), fit(&prefs, "热血沸腾起来啦！！")), (SkillFit::Yes, SkillFit::No));
    prefs.surface = RaceSurface::Dirt;
    assert_eq!(fit(&prefs, "热血沸腾起来啦！！"), SkillFit::Yes);
    prefs.skill_types.distances = vec![Distance::Long];
    assert_eq!((fit(&prefs, "疾速收杆"), fit(&prefs, "钓大鱼的心得")), (SkillFit::Yes, SkillFit::No));
    // Nothing is said about its style, and the distance is right.
    let late_and_long = id("浑然忘我");
    assert_eq!(catalog().skill_fit(&prefs, late_and_long), Some(SkillFit::Partly));
    prefs.skill_types.styles = vec![Style::Front];
    assert_eq!(catalog().skill_fit(&prefs, late_and_long), Some(SkillFit::No));
    // With several set, a skill for one of them is not as good as one for all.
    prefs.skill_types.distances = vec![Distance::Medium, Distance::Long];
    assert_eq!((fit(&prefs, "圆舞曲艺术家"), fit(&prefs, "降临于弯道的歌剧之王")), (SkillFit::Yes, SkillFit::Partly));
    prefs.skill_types.distances = vec![Distance::Mile, Distance::Medium];
    assert_eq!(fit(&prefs, "闪耀的较量"), SkillFit::Yes);
    prefs.skill_types.distances.clear();
    let front = id("大差距领跑");
    for (styles, wanted) in [
        // A runaway is a front runner.
        (vec![Style::Runaway], SkillFit::Yes), (vec![Style::Front, Style::Runaway], SkillFit::Yes),
        (vec![Style::Runaway, Style::Pace], SkillFit::Partly), (vec![Style::Pace], SkillFit::No),
    ] {
        prefs.skill_types.styles = styles;
        assert_eq!(catalog().skill_fit(&prefs, front), Some(wanted));
    }
    assert!(SkillFit::Yes > SkillFit::Partly && SkillFit::Partly > SkillFit::No);
    assert_eq!(catalog().skill_fit(&prefs, 1), None);
}

#[test]
fn the_page_gets_every_skill_that_is_sold() {
    let sold = catalog().shop_skills();
    let named = |name: &str| sold.iter().find(|skill| skill.name == name);
    assert_eq!(named("深呼吸").map(|skill| (skill.color, skill.distances)), Some((Color::Blue, &[Distance::Long][..])));
    assert!(named("浑然忘我").is_some() && named("京都赛场×").is_none() && named("Shadow Break").is_some());
    let ids: std::collections::BTreeSet<_> = sold.iter().map(|skill| skill.id).collect();
    assert!(ids.len() == sold.len() && sold.len() > 700, "{}", sold.len());
}

#[test]
fn ticked_types_come_before_cheap_greens() {
    let greens = [("京都赛场○", 81), ("东京赛场○", 81), ("春季优俊少女○", 81)];
    let list = [greens[0], greens[1], greens[2], ("坚定之心", 180), ("居中诀窍○", 99)];
    assert!(bought(180, &list, &late(), true).contains(&"居中诀窍○".into()), "green for the chosen style is ticked and leads yellow");
    assert_eq!(bought(279, &list, &late(), true), ["坚定之心", "居中诀窍○"]);
    assert_eq!(bought(180, &list[..4], &late(), true), ["坚定之心"], "one ticked skill before two greens");
    assert_eq!(bought(162, &list[..4], &late(), true).len(), 2, "nothing better can be paid");
}

#[test]
fn the_order_of_the_colors_decides_and_a_tick_can_be_taken_away() {
    let list = [("直线恢复", 170), ("登山家", 160), ("尾流", 160)];
    assert_eq!(bought(320, &[list[1], list[0]], &late(), true), ["直线恢复"], "blue before yellow");
    let mut yellow = late();
    let row = yellow.skill_types.order.remove(5);
    yellow.skill_types.order.insert(0, row);
    assert_eq!(bought(329, &list, &yellow, true), ["尾流", "登山家"]);
    let blue = yellow.skill_types.order.iter_mut().find(|row| row.color == Color::Blue).unwrap();
    blue.general = false;
    assert_eq!(bought(170, &list[..1], &yellow, true), ["直线恢复"], "not ticked, but nothing else is there");
}

#[test]
fn a_skill_for_another_style_or_distance_comes_last() {
    let list = [("领跑直线○", 78), ("京都赛场○", 90)];
    assert_eq!(bought(90, &list, &late(), true), ["京都赛场○"]);
    assert_eq!(bought(89, &list, &late(), true), ["领跑直线○"], "better than losing the points");
    assert_eq!(bought(90, &list, &SkillPrefConfig::default(), true), ["领跑直线○"], "any style, so it is ticked");
    let mut runaway = late();
    runaway.skill_types.styles = vec![Style::Runaway];
    assert_eq!(bought(90, &list, &runaway, true), ["领跑直线○"], "a runaway uses the skills of front runners");
    // Both limits have to fit: 浑然忘我 is for late runners over long distances.
    let mut medium = late();
    medium.skill_types.distances = vec![Distance::Medium];
    let gold = [("浑然忘我", 180), ("京都赛场○", 90)];
    assert_eq!(bought(180, &gold, &late(), true), ["浑然忘我"]);
    assert_eq!(bought(180, &gold, &medium, true), ["京都赛场○"]);
}

#[test]
fn a_banned_skill_is_never_bought_and_no_gold_one_brings_it_along() {
    let list = [("领跑直线○", 78), ("直线恢复", 170), ("最高档位", 324)];
    let mut prefs = late();
    prefs.banned_skill_ids = vec![id("领跑直线○"), id("直线恢复"), id("最高档位")];
    assert!(bought(5_000, &list, &prefs, true).is_empty());
    prefs.banned_skill_ids = vec![id("锐利脚步")];
    assert_eq!(bought(5_000, &list, &prefs, true), ["直线恢复", "领跑直线○"], "its price includes 锐利脚步");
    prefs.skill_priorities = [(id("最高档位"), 1)].into();
    assert_eq!(bought(324, &list, &prefs, true), ["最高档位"], "named by the player");
}

#[test]
fn a_gold_skill_counts_in_its_own_color_and_its_white_one_in_white() {
    // The gold one costs as much as two white ones, and gold yellow leads yellow.
    let list = [("锐利脚步", 162), ("最高档位", 324), ("登山家", 160)];
    assert_eq!(bought(324, &list, &late(), true), ["最高档位"]);
    let mut white = late();
    white.skill_types.order.iter_mut().filter(|row| row.color == Color::GoldYellow).for_each(|row| {
        (row.general, row.style, row.distance) = (false, false, false);
    });
    assert_eq!(bought(324, &list, &white, true), ["登山家", "锐利脚步"]);
    // Both rings of a green skill are one factor, so the second is no new skill of its type.
    let rings = [("居中诀窍◎", 121), ("坚定之心", 180), ("东京赛场○", 81)];
    assert_eq!(bought(180, &rings, &late(), true), ["坚定之心"]);
    assert_eq!(bought(121, &rings, &late(), true), ["东京赛场○"]);
}

#[test]
fn the_icon_tells_what_a_skill_does() {
    use uma_brain::SkillEffect::*;
    for (name, effect) in [
        ("顺时针○", StatSpeed), ("京都赛场○", StatStamina), ("良场地○", StatPower), ("晴天○", StatGuts), ("居中诀窍○", StatWit), ("幸运7", Stats),
        ("弯道能手○", Speed), ("弯道恢复○", Recovery), ("直线加速", Acceleration), ("位置感", Lane), ("专注力", Start), ("鹰眼", Vision),
        ("领跑踌躇", Slow), ("布局", NoAcceleration), ("领跑对策", Restless), ("领跑牵制", Drain), ("障眼法", Blind), ("闪耀之星", Special),
    ] {
        assert_eq!(catalog().skill_kind(id(name)).unwrap().effect, effect, "{name}");
    }
}

#[test]
fn end_only_skills_wait_for_the_end_and_then_come_after_the_wishes() {
    let list = [("登山家", 160), ("京都赛场○", 81), ("直线恢复", 170)];
    let mut prefs = late();
    prefs.end_only_skill_ids = vec![id("京都赛场○")];
    prefs.skill_priorities = [(id("登山家"), 1)].into();
    assert_eq!(bought(2_000, &list, &prefs, false), ["登山家"]);
    assert_eq!(bought(160, &list, &prefs, true), ["登山家"]);
    assert_eq!(bought(170, &list[1..], &prefs, true), ["京都赛场○"], "before every type");
    // Asked for twice: it still waits, and holds nothing up.
    prefs.must_buy_skill_ids = vec![id("京都赛场○")];
    assert!(!bought(2_000, &list, &prefs, false).contains(&"京都赛场○".to_string()));
    assert_eq!(bought(241, &list, &prefs, true), ["京都赛场○", "登山家"]);
}

#[test]
fn only_the_bans_count_when_the_software_chooses() {
    let list = [("登山家", 160), ("京都赛场○", 81), ("直线恢复", 170), ("锐利脚步", 162), ("最高档位", 324)];
    let mut free = SkillPrefConfig { buy_rule: SkillBuyRule::BestValue, ..late() };
    free.banned_skill_ids = vec![id("登山家")];
    let mut listed = free.clone();
    listed.must_buy_skill_ids = vec![id("直线恢复"), 999_999];
    listed.end_only_skill_ids = vec![id("京都赛场○")];
    listed.skill_priorities = [(id("最高档位"), 3), (id("登山家"), 3)].into();
    for post in [false, true] {
        for points in [81, 170, 330, 2_000] {
            let chosen = bought(points, &list, &free, post);
            assert!(!chosen.contains(&"登山家".to_string()));
            assert_eq!(bought(points, &list, &listed, post), chosen, "{points} points, after the career: {post}");
        }
    }
}

#[test]
fn the_solver_can_choose_what_the_points_left_after_the_list_go_to() {
    let greens = [("京都赛场○", 81), ("东京赛场○", 81), ("春季优俊少女○", 81)];
    let list = [greens[0], greens[1], greens[2], ("坚定之心", 180), ("登山家", 160), ("直线恢复", 170)];
    let mut prefs = late();
    prefs.leftover_rule = SkillLeftoverRule::BestValue;
    assert_eq!(bought(180, &list[..4], &prefs, true).len(), 2, "two cheap factors are worth more than one of a ticked type");
    // The list and the skills for the end still come first, even at a worse value.
    prefs.skill_priorities = [(id("坚定之心"), 1)].into();
    prefs.end_only_skill_ids = vec![id("直线恢复")];
    assert_eq!(bought(180, &list, &prefs, true), ["坚定之心"]);
    assert_eq!(bought(350, &list, &prefs, true), ["坚定之心", "直线恢复"]);
    let all = bought(350 + 81, &list, &prefs, true);
    assert!(all.len() == 3 && all.contains(&"坚定之心".into()) && all.contains(&"直线恢复".into()), "{all:?}");
    prefs.banned_skill_ids = greens.iter().map(|(name, _)| id(name)).collect();
    assert_eq!(bought(350 + 81, &list, &prefs, true), ["坚定之心", "直线恢复"], "a banned skill stays out");
    // During the career only the list counts.
    assert_eq!(bought(2_000, &list, &prefs, false), ["坚定之心"]);
}

#[test]
fn only_a_wished_gold_skill_brings_an_end_only_white_one_early() {
    let (white, gold) = (id("锐利脚步"), id("最高档位"));
    let list = [("锐利脚步", 162), ("最高档位", 324)];
    let mut prefs = late();
    prefs.end_only_skill_ids = vec![white];
    assert!(bought(2_000, &list, &prefs, false).is_empty(), "the gold one only stands for the white one");
    assert_eq!(bought(324, &list, &prefs, true), ["最高档位"]);
    prefs.skill_priorities = [(gold, 2)].into();
    assert_eq!(bought(2_000, &list, &prefs, false), ["最高档位"]);
    // The other way round the white one may be bought and the gold one waits.
    prefs.end_only_skill_ids = vec![gold];
    prefs.skill_priorities = [(white, 2)].into();
    assert_eq!(bought(2_000, &list, &prefs, false), ["锐利脚步"]);
}

#[test]
fn a_skill_without_a_factor_worth_anything_fills_nothing_up() {
    let targets = FactorTargetConfig { white_weights: [("尾流".into(), 5)].into(), white_weight: 0, ..Default::default() };
    let list = [("尾流", 160), ("登山家", 160), ("京都赛场○", 81)];
    assert_eq!(bought_with(&targets, 2_000, &list, &late(), true), ["尾流"]);
    let mut refused = late();
    refused.skill_priorities = [(id("登山家"), -4)].into();
    assert_eq!(bought(2_000, &list, &refused, true), ["京都赛场○", "尾流"]);
}
