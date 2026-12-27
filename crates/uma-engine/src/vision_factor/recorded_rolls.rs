//! 41 rolls of 10 recorded careers, read by eye, under the scores of a breeding plan.
//! From left to right as on the page, so the original factors come last.
use super::choice_tests::catalog;
use super::*;

struct Career {
    chosen: usize,
    /// The roll that was kept in the recording, under other scores.
    kept: usize,
    totals: &'static [f64],
    /// Stat, aptitude and unique skill first, then the white factors, each with its stars.
    rolls: &'static [&'static str],
}

const FIRST: [&str; 12] = [
    "顺时针", "登山家", "回避失速优俊少女", "秋季优俊少女", "长距离直线", "长距离弯道", "加快步伐", "良场地", "翘尾巴",
    "游戏到此为止！", "比赛的真谛·耐", "太阳的睿智",
];
const SECOND: [&str; 12] = [
    "居中弯道", "居中直线", "马力全开", "优俊少女爱好者", "我行我素", "满溢的热情", "十万马力", "锐利脚步", "紧追不放",
    "开始行动", "翻涌的热情", "锁定",
];

#[rustfmt::skip]
const CAREERS: [Career; 10] = [
    Career { chosen: 3, kept: 0, totals: &[102.0, 72.5, 142.5, 145.0], rolls: &[
        "力量1 长距离2 固有1 全国冠军杯2 朝日杯未来锦标赛2 居中弯道2 孤狼1",
        "毅力1 泥地2 固有1 全国泥地德比1 川崎纪念1 逆时针1 中山赛场2 孤狼1",
        "毅力1 草地2 固有1 二月锦标赛2 皋月奖1 中山大奖赛2 希望锦标赛2 逆时针1 大井赛场1 长距离弯道2 打基础1 比赛的真谛·心1",
        "智力1 居中1 固有2 二月锦标赛1 英里冠军赛1 川崎纪念1 回避失速优俊少女2 超越架势2 打基础1 满溢的热情2",
    ] },
    Career { chosen: 3, kept: 2, totals: &[152.0, 233.0, 248.0, 267.0], rolls: &[
        "力量1 居中1 固有3 皋月奖1 广播协会英里杯2 帝王奖2 全国泥地德比1 东京赛场2 回避失速优俊少女1 中距离直线2 翻涌的热情2",
        "智力1 泥地1 固有2 广播协会英里杯2 维多利亚英里赛1 东京英里赛2 宝冢纪念2 中山大奖赛2 帝王奖1 英里冠军南部杯2 中山赛场2 直线恢复1 位置感1 长距离直线2 孤狼2 尾流2 我行我素3 U.A.F.剧本·自由项目2",
        "毅力1 长距离2 固有2 宝冢纪念2 天王奖（秋）2 全国杯3 英里冠军南部杯3 川崎纪念2 彻底盯紧2 长距离弯道2 领跑直线1 危险回避2 游戏到此为止！1 急弯1 满溢的热情1 翻涌的热情3",
        "毅力1 草地1 固有2 东京英里赛2 菊花奖1 东京赛场1 中距离直线1 长距离直线2 长距离弯道2 打基础2 我行我素3 锐利脚步2 满溢的热情2 U.A.F.剧本·自由项目2",
    ] },
    Career { chosen: 1, kept: 1, totals: &[85.0, 177.0, 112.5, 83.0, 155.5], rolls: &[
        "智力1 长距离2 固有1 二月锦标赛3 全国德比1 深呼吸2 长距离直线1",
        "速度2 长距离3 固有2 英里冠军赛1 直线恢复1 最后冲刺1 跟前诀窍1 开始行动2 翻涌的热情2",
        "智力1 居中2 固有1 全国德比1 全国泥地德比1 川崎纪念2 深呼吸2 赶超能手1 游戏到此为止！2",
        "耐力1 居中1 固有2 英里冠军赛2 川崎纪念1 直线恢复1 最后冲刺1 孤狼1",
        "毅力1 中距离2 固有2 皋月奖1 广播协会英里杯1 全国泥地德比1 位置感1 长距离弯道1 优俊少女爱好者3 游戏到此为止！1",
    ] },
    Career { chosen: 0, kept: 2, totals: &[274.5, 203.0, 197.5, 150.0], rolls: &[
        "毅力2 中距离2 固有2 天王奖（春）2 宝冢纪念2 天王奖（秋）2 英里冠军赛2 全国杯2 全国冠军杯3 希望锦标赛1 逆时针2 长距离直线3 领跑直线1 我行我素2 满溢的热情2 比赛的真谛·耐2",
        "力量1 草地1 固有2 二月锦标赛2 维多利亚英里赛1 宝冢纪念2 全国杯2 全国冠军杯2 路况不佳2 向前抢位3 长距离弯道3 赶超能手2 领跑直线2 盛冈赛场2 满溢的热情1",
        "力量2 中距离2 固有2 广播协会英里杯2 宝冢纪念2 希望锦标赛2 全国泥地德比2 英里冠军南部杯2 川崎纪念2 路况不佳2 向前抢位3 吞噬体力3 领跑直线1 孤狼2 斗争心2 翻涌的热情2",
        "耐力2 草地1 固有1 全国德比2 东京英里赛2 宝冢纪念2 全国杯1 中山大奖赛2 全国泥地德比2 东京赛场2 比赛的真谛·耐2",
    ] },
    Career { chosen: 2, kept: 2, totals: &[165.0, 232.5, 272.0, 187.5], rolls: &[
        "力量2 居中1 固有2 二月锦标赛2 广播协会英里杯2 全国德比1 东京英里赛3 路况不佳2 登山家2 锐利脚步2",
        "耐力2 泥地2 固有1 二月锦标赛2 皋月奖1 广播协会英里杯1 菊花奖2 全国冠军杯2 朝日杯未来锦标赛2 中山大奖赛1 帝王奖1 非标准距离2 路况不佳2 回避失速优俊少女2 长距离弯道2 斗争心2",
        "速度1 中距离3 固有1 天王奖（春）3 广播协会英里杯2 天王奖（秋）2 中山大奖赛2 全国泥地德比1 路况不佳1 深呼吸2 长距离直线2 追击2 居中弯道2 后追直线2 孤狼2 游戏到此为止！2 我行我素1",
        "毅力2 泥地2 固有2 菊花奖2 全国杯2 中山大奖赛2 全国泥地德比2 英里冠军南部杯2 逆时针2 中山赛场2 路况不佳3 回避失速优俊少女1 后追直线3 孤狼2 锐利脚步2",
    ] },
    Career { chosen: 0, kept: 3, totals: &[188.0, 135.0, 175.0, 105.0], rolls: &[
        "智力2 长距离2 固有2 皋月奖2 天王奖（秋）2 伊丽莎白女王杯3 中山赛场1 路况不佳1 大井赛场1 追击2 登山家2 游戏到此为止！2",
        "智力1 长距离2 固有3 全国德比2 中山大奖赛2 路况不佳2 直线恢复2 位置感2 大井赛场2 游戏到此为止！2",
        "力量2 中距离1 固有3 英里冠军赛1 全国泥地德比1 回避失速优俊少女2 追击2 后追直线1 跟前诀窍2 游戏到此为止！2",
        "耐力2 长距离2 固有2 伊丽莎白女王杯2 希望锦标赛1 满溢的热情2",
    ] },
    Career { chosen: 0, kept: 1, totals: &[231.5, 230.0, 204.5, 185.5], rolls: &[
        "力量1 草地2 固有2 广播协会英里杯2 东京英里赛1 宝冢纪念1 天王奖（秋）2 全国泥地德比2 东京赛场1 位置感2 深呼吸2 中距离直线2 跟前弯道2 优俊少女爱好者2 开始行动2 翻涌的热情2",
        "力量2 跟前1 固有2 广播协会英里杯2 天王奖（秋）2 全国冠军杯2 秋季优俊少女2 阴天3 直线恢复2 登山家1 优俊少女爱好者2 满溢的热情3",
        "毅力1 中距离2 固有1 全国冠军杯2 英里冠军南部杯2 深呼吸2 长距离弯道2 登山家2 我行我素2 比赛的真谛·耐2",
        "智力1 居中2 固有2 皋月奖2 广播协会英里杯2 中山大奖赛2 东京赛场1 春季优俊少女2 直线恢复2 最后冲刺1 深呼吸2 长距离直线2 长距离弯道2",
    ] },
    Career { chosen: 0, kept: 3, totals: &[297.0, 199.5, 120.5, 210.0], rolls: &[
        "耐力1 跟前3 固有2 皋月奖1 天王奖（春）3 全国德比2 全国冠军杯2 中山大奖赛2 逆时针1 晴天3 直线能手2 回避失速优俊少女2 中距离直线3 长距离直线2 居中弯道2 居中诀窍2 翻涌的热情2",
        "速度1 草地2 固有2 东京英里赛2 中山大奖赛2 帝王奖2 夏季优俊少女2 位置感2 长距离弯道2 居中弯道2 尾流2 盛冈赛场2 满溢的热情2",
        "速度2 中距离2 固有2 天王奖（秋）3 全国冠军杯2 朝日杯未来锦标赛3 逆时针2 位置感2 居中诀窍2 尾流1 满溢的热情1",
        "毅力1 草地3 固有2 皋月奖2 英里冠军赛1 希望锦标赛2 逆时针2 回避失速优俊少女1 长距离弯道2 居中诀窍2 满溢的热情2 翻涌的热情1",
    ] },
    Career { chosen: 1, kept: 2, totals: &[207.5, 325.0, 285.0, 190.5], rolls: &[
        "耐力2 中距离2 固有2 朝日杯未来锦标赛1 向前抢位2 中距离直线1 长距离直线2 优俊少女爱好者2 打基础1 盛冈赛场2 比赛的真谛·耐2",
        "力量1 泥地1 固有2 天王奖（春）2 广播协会英里杯1 维多利亚英里赛2 全国德比2 全国冠军杯3 英里冠军南部杯2 川崎纪念2 逆时针2 回避失速优俊少女2 深呼吸2 后追直线2 登山家2 优俊少女爱好者2 尾流2 翻涌的热情1 比赛的真谛·耐3",
        "速度3 中距离3 固有2 全国杯2 中山大奖赛2 帝王奖2 全国泥地德比2 英里冠军南部杯2 川崎纪念1 中山赛场2 弯道加速1 直线恢复2 位置感2 优俊少女爱好者3 打基础1 尾流3 盛冈赛场3 翻涌的热情2",
        "毅力1 跟前2 固有2 天王奖（春）2 全国德比2 天王奖（秋）3 伊丽莎白女王杯1 希望锦标赛2 良场地1 回避失速优俊少女2 向前抢位1 赶超能手2 斗争心2 盛冈赛场2 比赛的真谛·心1",
    ] },
    Career { chosen: 3, kept: 3, totals: &[157.5, 154.5, 157.0, 332.0], rolls: &[
        "智力1 草地2 固有2 二月锦标赛2 广播协会英里杯2 东京英里赛2 宝冢纪念2 逆时针2 擅长外道2 准备突围2 深呼吸2 赶超能手2 危险回避3 翻涌的热情2",
        "毅力2 草地2 固有1 东京英里赛2 全国冠军杯2 希望锦标赛2 擅长外道2 超越架势2 深呼吸1 束缚2 长距离弯道1 我行我素2",
        "速度1 居中1 固有2 宝冢纪念1 伊丽莎白女王杯1 全国杯2 准备突围1 束缚3 满溢的热情1 开始行动2 翻涌的热情2",
        "力量2 长距离2 固有2 二月锦标赛3 广播协会英里杯2 全国冠军杯2 中山大奖赛2 东京赛场2 擅长外道2 超越架势2 中距离直线1 赶超能手2 危险回避2 居中弯道1 后追直线1 登山家2 尾流1 游戏到此为止！1 满溢的热情2 翻涌的热情2 比赛的真谛·心2",
    ] },
];

fn scores() -> FactorTargetConfig {
    let white = |names: [&str; 12], points: u32| names.map(|name| (name.to_owned(), points));
    FactorTargetConfig {
        blue_weights: [50, 100, 100, 50, 50],
        red_weights: ["turf", "dirt", "front", "pace", "late", "end", "sprint", "mile", "medium", "long"]
            .map(|tag| (tag.to_owned(), if tag == "long" { 50 } else { 25 })).into(),
        white_weights: white(FIRST, 50).into_iter().chain(white(SECOND, 40)).collect(),
        ..Default::default()
    }
}

fn page(index: usize, count: usize, roll: &'static str) -> ObservedFactorScreen {
    let mut rows = roll.split(' ').map(|row| {
        let (name, stars) = row.split_at(row.len() - 1);
        (name, stars.parse::<u8>().unwrap())
    });
    let (stat, blue) = rows.next().unwrap();
    let stat = ["速度", "耐力", "力量", "毅力", "智力"].iter().position(|name| *name == stat).unwrap();
    let (aptitude, red) = rows.next().unwrap();
    let aptitude = match aptitude {
        "草地" => "turf",
        "泥地" => "dirt",
        "跟前" => "pace",
        "居中" => "late",
        "中距离" => "medium",
        "长距离" => "long",
        other => panic!("{other}"),
    };
    let (_, green_stars) = rows.next().unwrap();
    let white: Vec<_> = rows.collect();
    ObservedFactorScreen {
        green_stars, ..mk_roll(index as u8, count as u8, (stat as u8, blue), (aptitude, red), &white)
    }
}

#[test]
fn recorded_careers_keep_the_roll_with_the_highest_score() {
    let targets = scores();
    let catalog = catalog();
    let mut changed = Vec::new();
    for (career, Career { chosen, kept, totals, rolls }) in CAREERS.iter().enumerate() {
        let observed: BTreeMap<_, _> = rolls.iter().enumerate()
            .map(|(i, roll)| (i as u8, page(i, rolls.len(), roll))).collect();
        for row in observed.values().flat_map(|page| &page.white_factors) {
            let printed = catalog.factor_name(&row.name).unwrap();
            assert_eq!(uma_brain::factor_key(printed), uma_brain::factor_key(&row.name));
        }
        let mut ranked = scoring::rank(&observed, &targets);
        assert_eq!(ranked[0].lottery_id as usize, *chosen, "career {career}");
        ranked.sort_by_key(|roll| roll.lottery_id);
        assert!(ranked.iter().map(|roll| roll.score).eq(totals.iter().copied()), "career {career}");
        if chosen != kept {
            changed.push(career);
        }
    }
    assert_eq!(CAREERS.iter().map(|career| career.rolls.len()).sum::<usize>(), 41);
    // Named white factors outweigh one or two stars of blue and red.
    assert_eq!(changed, [0, 1, 3, 5, 6, 7, 8]);
}

#[test]
fn every_scored_white_name_is_a_printed_factor_except_one_gold_skill() {
    let catalog = catalog();
    let unknown: Vec<_> = FIRST.iter().chain(&SECOND).filter(|name| catalog.factor_name(name).is_none()).collect();
    // The factor belongs to its white skill, 阳之庇佑.
    assert_eq!(unknown, [&"太阳的睿智"]);
    assert_eq!(catalog.factor_name("阳之庇佑"), Some("阳之庇佑"));
}

#[test]
fn rolls_that_tie_in_everything_keep_the_leftmost() {
    let observed = (0..4).map(|i| (i, page(i.into(), 4, CAREERS[0].rolls[0]))).collect();
    assert_eq!(scoring::rank(&observed, &scores())[0].lottery_id, 0);
}
