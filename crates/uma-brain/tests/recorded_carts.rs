//! The last shop visit of two recorded careers, planned payment by payment with the
//! settings of those runs. Titles, prices and discounts are the recorded ones.
use uma_brain::{
    BreederContext, BreederPriors, MissingAptitudePolicy, ScannedSkillOffer, SkillShopVisit,
    discounted_cost, plan_vision_breeding_skills,
};
use uma_core::{FactorTargetConfig, SkillPrefConfig};

#[path = "fixtures/game_data.rs"]
mod data;
use data::packaged_catalog;

/// Title, price (0 when learned), discount.
type Row = (&'static str, u32, u8);

/// 24 December, 2238 points, shop opened at 11:49.
const YA: &[Row] = &[
    ("精诚所至，金石为开", 180, 10), ("胜利者☆飞扑", 180, 10), ("逆时针○", 54, 40), ("东京赛场○", 81, 10),
    ("路况不佳○", 58, 35), ("夏季优俊少女○", 81, 10), ("擅长外道○", 81, 10), ("弯道能手○", 108, 40),
    ("迅疾如风", 306, 0), ("直线能手", 136, 20), ("位置感", 72, 40), ("回避失速优俊少女", 0, 0),
    ("全神贯注", 153, 10), ("最后冲刺", 0, 0), ("稳步紧追", 180, 0), ("准备突围", 126, 30),
    ("超越架势", 126, 30), ("准备外道超越", 144, 20), ("紧追不舍", 144, 10), ("深呼吸", 96, 40),
    ("领跑踌躇", 117, 10), ("中距离直线○", 60, 40), ("束缚", 112, 30), ("长距离直线◎", 0, 0), ("长距离弯道◎", 0, 0),
    ("赶超能手", 0, 0), ("追击", 128, 20), ("吞噬体力", 128, 20), ("领跑直线○", 78, 40),
    ("危险回避", 77, 30), ("轻巧舞步", 108, 10), ("营养补给", 144, 20), ("居中弯道○", 91, 30),
    ("后追直线○", 91, 30), ("登山家", 0, 0), ("孤狼", 70, 0), ("尾流", 96, 40), ("游戏到此为止！", 0, 0),
    ("拼死决心", 304, 10), ("不遗余力", 160, 0), ("正面较量", 144, 20), ("泰然自若", 153, 10),
    ("我行我素", 0, 0), ("气焰万丈", 240, 20), ("斗争心", 112, 30), ("拼尽全力", 126, 30),
    ("最高档位", 126, 30), ("锐利脚步", 0, 0), ("满溢的热情", 117, 35), ("开始行动", 0, 0),
    ("翻涌的热情", 0, 0), ("永不言弃", 252, 20), ("坚定之心", 108, 40), ("抢占先机", 272, 30),
    ("初期能手", 160, 0), ("点燃青春·智", 140, 30), ("比赛的真谛·心", 120, 20), ("爆热的闪耀！", 360, 10),
    ("燃烧之魂", 180, 10),
];

/// 24 December, 1555 points, shop opened at 10:53.
const XD: &[Row] = &[
    ("胜利者☆飞扑", 180, 10), ("逆时针◎", 71, 35), ("中山赛场○", 81, 10), ("盛冈赛场◎", 0, 0),
    ("良场地◎", 99, 10), ("路况不佳○", 81, 10), ("弯道能手○", 126, 30), ("弯道加速○", 108, 40),
    ("迅疾如风", 306, 0), ("直线能手", 136, 20), ("直线恢复", 0, 0), ("位置感", 72, 40),
    ("回避失速优俊少女", 0, 0), ("全神贯注", 153, 10), ("最后冲刺", 0, 0), ("疾步", 162, 10),
    ("稳步紧追", 180, 0), ("向前抢位", 117, 35), ("超越架势", 117, 35), ("准备外道超越", 144, 20),
    ("紧追不舍", 144, 10), ("深呼吸", 0, 0), ("中距离直线○", 60, 40), ("长距离直线◎", 0, 0),
    ("赶超能手", 0, 0), ("追击", 128, 20), ("领跑直线○", 78, 40), ("营养补给", 144, 20),
    ("居中弯道◎", 0, 0), ("后追直线○", 91, 30), ("登山家", 0, 0), ("优俊少女爱好者", 0, 0),
    ("打基础", 70, 30), ("孤狼", 70, 0), ("尾流", 96, 40), ("游戏到此为止！", 112, 30),
    ("拼死决心", 304, 10), ("不遗余力", 160, 0), ("泰然自若", 153, 10), ("我行我素", 0, 0),
    ("气焰万丈", 224, 20), ("斗争心", 96, 40), ("马力全开", 112, 30), ("最高档位", 126, 30),
    ("锐利脚步", 0, 0), ("满溢的热情", 0, 0), ("开始行动", 0, 0), ("翻涌的热情", 0, 0),
    ("情绪提升", 200, 0), ("永不言弃", 306, 30), ("坚定之心", 180, 0), ("抢占先机", 272, 30),
    ("初期能手", 160, 0), ("比赛的真谛·耐", 0, 0), ("比赛的真谛·心", 90, 40), ("爆热的闪耀！", 320, 30),
    ("燃烧之魂", 180, 10),
];

/// The settings of both runs.
fn wishes() -> SkillPrefConfig {
    let recovery = [200352, 200382, 200742, 201692, 201492, 202072, 201202, 200562];
    let guide = [
        200012, 200011, 201581, 200492, 200192, 200191, 201172, 201171, 200462, 200152, 200151, 201182, 201181,
        201611, 201661, 210101, 210261, 200752, 201392, 201391, 201382, 201381, 202472, 202152, 202612, 202622,
        201591, 201412, 202662, 202452, 202562, 200512, 210061, 201601,
    ];
    SkillPrefConfig {
        skill_priorities: recovery.map(|id| (id, 3)).into_iter().chain(guide.map(|id| (id, 2))).collect(),
        banned_skill_ids: vec![200441, 200442, 200481, 200482, 200761, 200762],
        skip_unknown_skills: true,
        ..Default::default()
    }
}

struct Visit {
    /// What was paid for, in order.
    cart: Vec<(String, u32)>,
    points: u32,
    /// Factors to expect in one roll: of the wished skills and of all others.
    factors: (f64, f64),
}

impl Visit {
    fn bought(&self, name: &str) -> bool {
        self.cart.iter().any(|(n, _)| n == name)
    }
}

fn visit(list: &[Row], mut points: u32, prefs: &SkillPrefConfig, targets: &FactorTargetConfig) -> Visit {
    let cat = packaged_catalog();
    let priors = BreederPriors::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/models/breeder_priors_v1.json")).unwrap();
    let mut ctx = BreederContext { missing_aptitude_policy: MissingAptitudePolicy::DegradeToBreederFactorOnly, ..Default::default() };
    ctx.score_factors(cat, &priors, targets, prefs);
    let mut rows: Vec<_> = list.iter().map(|&(name, cost, off)| {
        let skill = cat.find_skill_by_ocr(name, cost > 0).unwrap_or_else(|| panic!("{name}"));
        (skill, cost, off)
    }).collect();
    let mut cart = Vec::new();
    loop {
        let offers: Vec<_> = rows.iter().map(|&(skill, cost, off)| ScannedSkillOffer {
            name_ocr: skill.name.clone(), cost: (cost > 0).then_some(cost), hint_discount_pct: Some(off),
            acquired: cost == 0, buyable_now: cost > 0,
        }).collect();
        let turn = SkillShopVisit { turn: Some(78), post_career: true };
        let plan = plan_vision_breeding_skills(cat, points, &offers, &priors, &ctx, prefs, turn).unwrap();
        if plan.selected_skill_ids.is_empty() {
            break;
        }
        for id in plan.selected_skill_ids {
            let i = rows.iter().position(|(s, ..)| s.id == id).unwrap();
            let (skill, cost, off) = rows[i];
            points -= cost;
            cart.push((skill.name.clone(), cost));
            // The row turns into the next ring. A gold skill no longer includes the white one.
            rows[i] = match cat.ring(skill, '○', '◎') {
                Some(next) => (next, discounted_cost(next.cost as u32, off).unwrap(), off),
                None => (skill, 0, off),
            };
            for row in rows.iter_mut().filter(|r| r.1 > cost && cat.bundled_white_skill(r.0.id).is_some_and(|w| w.id == id)) {
                row.1 -= cost;
            }
        }
    }
    let mut owned = std::collections::BTreeMap::new();
    for &(skill, cost, _) in &rows {
        let first = cat.ring(skill, '◎', '○').filter(|_| cost > 0);
        if cost > 0 && first.is_none() || skill.group_id == 0 || skill.id >= 900_000 {
            continue;
        }
        let chance = match (skill.rarity, first.is_none() && skill.name.ends_with('◎')) {
            (2, _) => 0.40,
            (_, true) => 0.25,
            _ => 0.20,
        };
        let best: &mut f64 = owned.entry(skill.group_id).or_default();
        *best = best.max(chance);
    }
    let mut factors = (0.0, 0.0);
    for (group, chance) in owned {
        let wished = prefs.wished_skills().any(|id| cat.skill_by_id(id).is_some_and(|s| s.group_id == group));
        *(if wished { &mut factors.0 } else { &mut factors.1 }) += chance;
    }
    Visit { cart, points, factors }
}

/// The carts are printed with `--nocapture`.
fn show(career: &str, visit: &Visit) {
    println!("{career}: {} skills, {} points left, wished factors {:.2}, others {:.2}\n  {:?}",
        visit.cart.len(), visit.points, visit.factors.0, visit.factors.1, visit.cart);
}

#[test]
fn the_last_visit_buys_wishes_and_their_gold_versions_and_no_second_ring() {
    let none = FactorTargetConfig::default();
    let ya = visit(YA, 2238, &wishes(), &none);
    show("ya/yb", &ya);
    let xd = visit(XD, 1555, &wishes(), &none);
    show("xd", &xd);
    // 最高档位, 全神贯注 and 泰然自若 double the chance of a wished factor.
    for name in ["最高档位", "全神贯注", "泰然自若"] {
        assert!(ya.bought(name) && xd.bought(name), "{name}");
    }
    assert!(ya.bought("深呼吸") && ya.bought("满溢的热情") && ya.bought("居中弯道○"));
    assert!(xd.bought("马力全开") && xd.bought("打基础") && xd.bought("游戏到此为止！"));
    for visit in [&ya, &xd] {
        assert!(visit.cart.iter().all(|(name, _)| !name.ends_with('◎')), "{:?}", visit.cart);
        assert!(visit.points < 60, "{}", visit.points);
    }
    // The carts that were really bought left 2.95 and 3.75 wished factors to expect.
    assert!((ya.factors.0 - 3.50).abs() < 1e-9 && (xd.factors.0 - 4.50).abs() < 1e-9);
}

#[test]
fn a_second_ring_is_offered_for_the_recorded_price() {
    let cat = packaged_catalog();
    let visit = SkillShopVisit { turn: Some(78), post_career: true };
    // The gold versions have a price of their own.
    const GOLD: [u32; 3] = [200034, 200064, 201393];
    // Points left after the payment, what ○ took and what ◎ was then offered for.
    for (points, first, paid, offered) in [
        (98, "长距离弯道○", 70, 77), (94, "长距离弯道○", 60, 66), (191, "长距离弯道○", 70, 77), (799, "长距离弯道○", 70, 77),
        (677, "居中弯道○", 117, 126), (98, "东京赛场○", 81, 99), (98, "中山赛场○", 81, 99), (98, "京都赛场○", 81, 99),
    ] {
        let base = cat.find_skill_by_ocr(first, true).unwrap();
        let ring = cat.ring(base, '○', '◎').unwrap();
        let prefs = SkillPrefConfig { skill_priorities: [(ring.id, 2)].into(), banned_skill_ids: GOLD.into(), ..Default::default() };
        let least = cat.min_unlocked_followup_cost(base.id, paid, &prefs, visit).unwrap();
        assert_eq!((least, least <= points), (offered, offered <= points), "{first} for {paid}");
    }
    // Never above the price, whatever the discount rounds away.
    let prices = ["札幌赛场○", "东京赛场○", "长距离弯道○", "跟前诀窍○", "居中弯道○"];
    for (first, off) in prices.iter().flat_map(|&first| (0..=60).step_by(5).map(move |off| (first, off))) {
        let base = cat.find_skill_by_ocr(first, true).unwrap();
        let ring = cat.ring(base, '○', '◎').unwrap();
        let [paid, offered] = [base, ring].map(|s| discounted_cost(s.cost as u32, off).unwrap());
        let prefs = SkillPrefConfig { must_buy_skill_ids: vec![ring.id], banned_skill_ids: GOLD.into(), ..Default::default() };
        let least = cat.min_unlocked_followup_cost(base.id, paid, &prefs, visit).unwrap();
        assert!(least <= offered && offered <= least + 2, "{} at {off}: {least} {offered}", ring.name);
    }
}
