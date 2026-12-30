//! The list of a recorded career, 60 rows after the last race, read and bought from
//! on a simulated screen. Row height, the pixels a drag loses, where a title is cut
//! off and where the sort bar cuts a price are measured on recorded pages.
use super::{opt_tests::blank_frame, *};
use crate::ObservedControls;
use uma_core::StageRect;
use uma_vision::{ObservedScrollbar, SkillShopCard};

/// Title, price (0 when learned), discount.
mod faults;

const ROWS: [(&str, u32, u8); 60] = [
    ("Shadow Break", 0, 0), ("精诚所至，金石为开", 180, 10), ("胜利者☆飞扑", 140, 30), ("∴win Q.E.D.", 120, 40),
    ("逆时针○", 0, 0), ("中山赛场○", 0, 0), ("大井赛场○", 0, 0), ("路况不佳◎", 99, 10), ("春季优俊少女◎", 99, 10), ("晴天○", 0, 0),
    ("擅长内道◎", 99, 10), ("迅疾如风", 306, 0), ("直线能手", 136, 20), ("直线恢复", 0, 0), ("位置感", 0, 0), ("回避失速优俊少女", 0, 0),
    ("全神贯注", 153, 10), ("最后冲刺", 0, 0), ("稳步紧追", 180, 0), ("向前抢位", 117, 35), ("超越架势", 108, 40),
    ("准备外道超越", 144, 20), ("深呼吸", 0, 0), ("领跑者", 117, 10), ("中距离直线○", 0, 0), ("长距离直线○", 0, 0), ("赶超能手", 0, 0),
    ("追击", 104, 35), ("危险回避", 88, 20), ("领跑的骄傲", 126, 30), ("随势而动", 126, 30), ("营养补给", 144, 20),
    ("后追直线○", 91, 30), ("跟前诀窍○", 88, 20), ("登山家", 0, 0), ("孤狼", 0, 0), ("尾流", 112, 30), ("游戏到此为止！", 0, 0),
    ("拼死决心", 304, 10), ("不遗余力", 160, 0), ("泰然自若", 153, 10), ("我行我素", 0, 0), ("气焰万丈", 288, 20), ("斗争心", 160, 0),
    ("无畏之心", 162, 10), ("马力全开", 112, 30), ("拼尽全力", 126, 30), ("最高档位", 144, 20), ("锐利脚步", 0, 0),
    ("满溢的热情", 0, 0), ("开始行动", 0, 0), ("翻涌的热情", 0, 0), ("情绪☆嗨爆↑", 360, 20), ("情绪提升", 200, 0), ("永不言弃", 234, 30),
    ("坚定之心", 108, 40), ("抢占先机", 272, 30), ("初期能手", 160, 0), ("爆热的闪耀！", 360, 10), ("燃烧之魂", 180, 10),
];
const SCAN: &str = "scan skill shop page";
const ROW_PX: i32 = 181;
const FIRST_Y: i32 = 567;
/// 1110 of 1248 recorded drags lose 17 px. In a slow picture the list notices the finger later.
fn lost_px(drag: usize) -> i32 {
    if drag % 8 == 5 { [24, 32, 41, 51, 61][drag / 8 % 5] } else { 17 }
}

/// The shipped entries of these skills. The whole catalog makes the test slow.
fn catalog() -> &'static GameCatalog {
    static CATALOG: std::sync::OnceLock<GameCatalog> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let all = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap().catalog;
        let mut skills: Vec<_> = ROWS.iter().flat_map(|row| all.exact_skill_peers(row.0)).collect();
        skills.extend(skills.clone().iter().filter_map(|s| all.ring(s, '○', '◎')));
        skills.sort_by_key(|s| s.id);
        skills.dedup_by_key(|s| s.id);
        GameCatalog::from_parts(vec![], skills.into_iter().cloned().collect())
    })
}

#[derive(Clone)]
struct Row {
    title: String,
    price: u32,
    off: u8,
}

struct Game {
    rows: Vec<Row>,
    offset: i32,
    points: u32,
    cart: Vec<usize>,
    bought: Vec<String>,
    /// Every n-th title of a page stays unread.
    blur: usize,
    /// A row whose title stays unread at this height.
    unread_at: Option<(usize, i32)>,
    drags: Vec<(String, i32)>,
    /// A cart with more skills than this has a checkout page nobody can read.
    clear_cart: usize,
    /// These take one point more than the row says.
    dear: Vec<&'static str>,
    summary: Option<crate::SkillPlanSummary>,
}

impl Game {
    fn new(rows: usize, points: u32) -> Self {
        let rows = ROWS[..rows].iter().map(|&(title, price, off)| Row { title: title.into(), price, off }).collect();
        Self { rows, offset: 0, points, cart: Vec::new(), bought: Vec::new(), blur: 0, unread_at: None, drags: Vec::new(),
            clear_cart: usize::MAX, dear: Vec::new(), summary: None }
    }

    fn end(&self) -> i32 {
        (self.rows.len() as i32 - 1) * ROW_PX + FIRST_Y - 830
    }

    fn y(&self, row: usize) -> i32 {
        FIRST_Y + row as i32 * ROW_PX - self.offset + if self.rows[row].price == 0 { 4 } else { 0 }
    }

    fn page(&self) -> ObservedSkillShop {
        let mut cards = Vec::new();
        for (i, row) in self.rows.iter().enumerate().filter(|&(i, _)| (480..=966).contains(&self.y(i))) {
            let y = self.y(i);
            let staged = self.cart.contains(&i);
            let state = match row.price {
                0 => SkillPlusState::Acquired,
                p if staged || p > self.points => SkillPlusState::Disabled,
                _ => SkillPlusState::Available,
            };
            let read = y >= 535 && self.unread_at != Some((i, y)) && (self.blur == 0 || !(i + self.drags.len()).is_multiple_of(self.blur));
            let cost = if y >= 945 { row.price % 100 } else { row.price };
            cards.push(SkillShopCard {
                name_ocr: match (read, row.title.as_str()) {
                    (false, _) => String::new(),
                    (true, "全神贯注") => "考试加成全神贯注".into(), // as recorded, with its label
                    (true, title) => title.into(),
                },
                confidence: if read { 0.97 } else { 0.0 },
                cost: (cost >= 20).then_some(cost),
                state,
                gold: Some(catalog().find_skill_by_ocr(&row.title, row.price > 0).is_some_and(|s| s.rarity == 2)),
                hint_discount_pct: (row.off > 0).then_some(row.off),
                card_y_norm: f64::from(y) / 1280.0,
                plus_tap: (read && state == SkillPlusState::Available).then_some((650, y)),
                minus_tap: staged.then_some((517, y)),
            });
        }
        let mut shop = super::opt_tests::bar_shop(self.points, cards, ObservedScrollbar {
            has_bar: true, at_top: self.offset <= 10, at_bottom: self.offset >= self.end() - 10,
            thumb_y_norm: Some(self.offset as f32 / self.end() as f32),
        }, (!self.cart.is_empty()).then_some((360, 1082)));
        shop.reset_tap = shop.confirm_tap.map(|_| (620, 1082));
        shop.list_rect_px = Some(StageRect { x: 32, y: 467, width: 657, height: 545 });
        settle_titles(&mut shop, Some(catalog()));
        shop
    }

    fn drag(&mut self, y1: i32, y2: i32, reason: &str) {
        assert!((51..=1229).contains(&y1) && (51..=1229).contains(&y2), "off the screen: {y1} {y2}");
        assert!((467..1012).contains(&y1), "outside the list: {y1}");
        let moved = ((y1 - y2).abs() - lost_px(self.drags.len())).max(0);
        self.offset = (self.offset + moved * (y1 - y2).signum()).clamp(0, self.end());
        self.drags.push((reason.into(), y1 - y2));
    }

    fn price(&self, row: usize) -> u32 {
        self.rows[row].price + u32::from(self.dear.contains(&self.rows[row].title.as_str()))
    }

    /// Rows keep their place. A first ring turns into the second.
    fn pay(&mut self, cat: &GameCatalog) {
        for i in std::mem::take(&mut self.cart) {
            let row = &mut self.rows[i];
            self.bought.push(row.title.clone());
            let skill = cat.find_skill_by_ocr(&row.title, true).unwrap();
            if let Some(next) = cat.ring(skill, '○', '◎') {
                row.price = uma_brain::discounted_cost(next.cost as u32, row.off).unwrap();
                row.title.clone_from(&next.name);
            } else {
                row.price = 0;
            }
        }
    }

    /// Returns the rows the visit knew when it stopped reading the whole list.
    fn visit(&mut self, prefs: &SkillPrefConfig, phase: SkillVisitPhase) -> Vec<(String, Option<u32>, Option<u8>, bool)> {
        let cat = catalog();
        let post = phase == SkillVisitPhase::PostCareer;
        let mut g = super::opt_tests::vision_game(self.points);
        g.turn = if post { 78 } else { 31 };
        let mut ctrl = VisionSkillShopController::default();
        if !post {
            ctrl.observe_visit_phase(&g, SceneId::CultivationLobby, false, false);
        }
        ctrl.observe_visit_phase(&g, SceneId::SkillPurchase, post, false);
        let (mut frame, mapper) = (blank_frame(1, 0).0, ViewportMapper::from_size(720, 1280).unwrap());
        (frame.width, frame.height, frame.bytes) = (720, 1280, vec![0; 720 * 1280 * 4].into());
        let mut known = Vec::new();
        for id in 1..1_500 {
            (frame.frame_id, frame.captured_at_ms) = (id, id * 1_000);
            let opening = self.points + self.cart.iter().map(|&i| self.price(i)).sum::<u32>();
            if matches!(ctrl.phase, ShopPhase::AwaitingModal) {
                let controls = ObservedControls {
                    skill_modal: Some(SkillModal::Checkout {
                        before: opening, after: self.points,
                        labels: if self.cart.len() > self.clear_cart { vec!["?".into()] } else { self.cart.iter().map(|&i| self.rows[i].title.clone()).collect() },
                    }),
                    ..Default::default()
                };
                let pay = ctrl.confirm_batch(&g, &controls, Some(cat), (520, 1182));
                if let ActionIntent::Stop { reason } = &pay {
                    assert!(self.cart.len() > self.clear_cart, "{reason}");
                    assert!(ctrl.start_over(reason) || ctrl.go_on_alone(), "{reason}");
                    continue;
                }
                assert!(matches!(pay, ActionIntent::ConsumableTap { .. }), "{pay:?}");
                ctrl.note_dispatched(id, &g, &pay);
                self.pay(cat);
                continue;
            }
            let ctx = ShopContext { visit_phase: phase, ..ShopContext::breeding_fixture() };
            let (act, _) = ctrl.decide_with_track(&frame, &mapper, &g, id, &self.page(), Some(cat), prefs, false, ctx);
            ctrl.note_dispatched(id, &g, &act);
            let planned = matches!(ctrl.phase, ShopPhase::Staging | ShopPhase::Locating { .. } | ShopPhase::AwaitingStage(_) | ShopPhase::Exit(_));
            if planned && known.is_empty() {
                known = ctrl.scanned.iter().map(|r| {
                    (r.offer.name_ocr.clone(), r.offer.cost, r.offer.hint_discount_pct, r.offer.acquired)
                }).collect();
            }
            match act {
                ActionIntent::Swipe { y1, y2, reason, .. } => self.drag(y1, y2, &reason),
                ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop" => {
                    self.summary = ctrl.take_latest_plan_summary();
                    return known;
                }
                ActionIntent::Tap { reason, .. } if reason == "reset unowned skill cart" => {
                    self.points = opening;
                    self.cart.clear();
                }
                ActionIntent::Tap { y, reason, .. } if reason.starts_with("stage skill") => {
                    let row = (0..self.rows.len()).find(|&i| self.y(i) == y).expect("a tap on a row");
                    assert!((535..945).contains(&y), "the button is covered at {y}");
                    self.points -= self.price(row);
                    self.cart.push(row);
                }
                ActionIntent::Tap { .. } | ActionIntent::Wait { .. } => {}
                other => panic!("{other:?} after {:?}", self.drags),
            }
        }
        panic!("the visit does not end: {:?}", self.drags);
    }

    fn count(&self, reason: &str) -> usize {
        self.drags.iter().filter(|(r, _)| r == reason).count()
    }
}

fn truth(rows: usize) -> Vec<(String, Option<u32>, Option<u8>, bool)> {
    ROWS[..rows].iter().map(|&(title, price, off)| {
        (title.into(), (price > 0).then_some(price), (off > 0).then_some(off), price == 0)
    }).collect()
}

const TARGET: &str = "scroll skill shop to target";
const AGAIN: &str = "read skill row again";

fn wishes(levels: &[(u32, i8)]) -> SkillPrefConfig {
    SkillPrefConfig { skill_priorities: levels.iter().copied().collect(), skip_unknown_skills: true, ..Default::default() }
}

/// 追击 first, then the three second rings and 危险回避, 向前抢位 last.
fn recorded_wishes() -> SkillPrefConfig {
    wishes(&[(201212, 3), (200161, 2), (200171, 2), (200251, 2), (201262, 2), (200592, 1)])
}

#[test]
fn a_missed_plus_can_follow_its_quote_across_the_list_only_once() {
    let mut prefs = wishes(&[(201212, 3)]);
    prefs.min_pt_to_buy = 0;
    prefs.must_buy_skill_ids = vec![201212];
    let mut g = super::opt_tests::vision_game(120);
    g.turn = 78;
    let (mut frame, mapper) = (blank_frame(1, 0).0, ViewportMapper::from_size(720, 1280).unwrap());
    (frame.width, frame.height, frame.bytes) = (720, 1280, vec![0; 720 * 1280 * 4].into());
    // Covered by the sort bar, below, above, back at the very top, late selection during the scroll.
    for (shift, late) in [(950, false), (985, false), (465, false), (0, false), (950, true), (0, true)] {
        let mut shop = Game::new(60, 120);
        let mut ctrl = VisionSkillShopController::default();
        ctrl.observe_visit_phase(&g, SceneId::SkillPurchase, true, false);
        let (mut taps, mut drags, mut confirmed) = (0, 0, false);
        let mut first = None;
        for id in 1..220 {
            (frame.frame_id, frame.captured_at_ms) = (id, id * 1_000);
            let ctx = ShopContext { visit_phase: SkillVisitPhase::PostCareer, ..ShopContext::breeding_fixture() };
            let (act, progress) = ctrl.decide_with_track(&frame, &mapper, &g, id, &shop.page(), Some(catalog()), &prefs, false, ctx);
            ctrl.note_dispatched(id, &g, &act);
            if taps > 0 && !late { assert!(!progress, "only a confirmed selection advances the visit"); }
            match act {
                ActionIntent::Swipe { y1, y2, reason, .. } => {
                    shop.drag(y1, y2, &reason);
                    if taps > 0 {
                        assert_eq!(reason, TARGET);
                        drags += 1;
                        if late && drags == 1 {
                            shop.cart.push(27);
                            shop.points -= shop.price(27);
                        }
                    }
                }
                ActionIntent::Tap { reason, y, .. } if reason == "stage skill: 追击" => {
                    assert_eq!(y, shop.y(27));
                    assert!((535..945).contains(&y));
                    taps += 1;
                    if first.replace(id).is_none() {
                        shop.offset = if shift == 0 { 0 } else { shop.offset + y - shift };
                    }
                }
                ActionIntent::Tap { reason, .. } if late && reason == "confirm vision skill purchase" => {
                    confirmed = true;
                    break;
                }
                ActionIntent::Wait { .. } => {}
                other => panic!("{other:?}"),
            }
            if first.is_some_and(|at| id >= at + 20) { break; }
        }
        assert!(drags > 0, "lost the row at {shift}");
        assert_eq!((taps, confirmed), if late { (1, true) } else { (2, false) }, "at {shift}");
    }
}

#[test]
fn one_scan_reads_every_row_and_a_visit_takes_far_fewer_drags_than_recorded() {
    use SkillVisitPhase::{MidCareer, PostCareer};
    // Rows, points, and the drags of the recorded visit to a list of this length.
    for (rows, points, phase, recorded) in [
        (36, 445, MidCareer, 68), (43, 434, MidCareer, 60), (54, 426, MidCareer, 162), (60, 747, PostCareer, 135),
    ] {
        let mut game = Game::new(rows, points);
        let known = game.visit(&recorded_wishes(), phase);
        assert_eq!(known, truth(rows), "{rows} rows");
        // Two new rows per drag after the first page of three.
        assert!(game.count(SCAN) <= (rows - 3).div_ceil(2) + 1, "{rows} rows: {:?}", game.drags);
        assert_eq!(game.count(AGAIN), 0, "{rows} rows: {:?} {:?}", game.drags, known);
        assert!(game.drags.len() * 10 <= recorded * 6, "{rows} rows: {} drags", game.drags.len());
    }
}

#[test]
fn only_wishes_are_bought_before_the_career_ends_and_the_rest_is_spent_after_it() {
    let mut mid = Game::new(60, 747);
    mid.visit(&recorded_wishes(), SkillVisitPhase::MidCareer);
    mid.bought.sort();
    let mut expected = ["危险回避", "向前抢位", "擅长内道◎", "春季优俊少女◎", "路况不佳◎", "追击"];
    expected.sort_unstable();
    assert_eq!(mid.bought, expected);
    assert_eq!(mid.points, 747 - (88 + 117 + 99 + 99 + 99 + 104));

    let mut end = Game::new(60, 747);
    end.visit(&recorded_wishes(), SkillVisitPhase::PostCareer);
    assert!(expected.iter().all(|&wish| end.bought.iter().any(|b| b == wish)));
    assert!(end.bought.len() > expected.len() && end.points < 100, "{:?} {}", end.bought, end.points);

    let mut poor = Game::new(60, 200);
    poor.visit(&recorded_wishes(), SkillVisitPhase::MidCareer);
    assert!(poor.bought.contains(&"追击".to_owned()), "the highest priority first: {:?}", poor.bought);
}

/// The points of a finished career are gone with it, so a cart nobody can prove is
/// bought skill by skill, and only what fails on its own stays behind.
#[test]
fn a_cart_that_cannot_be_proven_after_the_career_is_bought_one_skill_per_payment() {
    let sorted = |mut titles: Vec<String>| { titles.sort(); titles };
    let mut sound = Game::new(60, 747);
    sound.visit(&recorded_wishes(), SkillVisitPhase::PostCareer);
    assert_eq!(sound.summary.unwrap().degradation_reason.as_deref(), Some("missing_visual_aptitude_factor_only"));

    let mut blurred = Game::new(60, 747);
    blurred.clear_cart = 1;
    blurred.visit(&recorded_wishes(), SkillVisitPhase::PostCareer);
    assert_eq!(blurred.bought[0], "追击", "the highest priority first");
    assert_eq!((sorted(blurred.bought.clone()), blurred.points), (sorted(sound.bought.clone()), sound.points));
    assert_eq!(blurred.summary.unwrap().degradation_detail, Some(blurred.points.to_string()));

    // One of them never takes the price it shows. A must-buy skill is no exception.
    let mut must = recorded_wishes();
    must.must_buy_skill_ids = vec![201212];
    for prefs in [recorded_wishes(), must] {
        let mut game = Game::new(60, 747);
        (game.clear_cart, game.dear) = (1, vec!["追击"]);
        game.visit(&prefs, SkillVisitPhase::PostCareer);
        assert!(!game.bought.contains(&"追击".to_owned()) && game.bought.len() >= 6, "{:?}", game.bought);
        assert!(["危险回避", "向前抢位"].iter().all(|&wish| game.bought.iter().any(|b| b == wish)));
        assert!(game.points < 100, "{}", game.points);
    }

    // Nothing can be proven: every skill is tried, none is paid for and the career goes on.
    let mut hopeless = Game::new(60, 747);
    hopeless.dear = ROWS.iter().filter(|row| row.1 > 0).map(|row| row.0).collect();
    hopeless.visit(&recorded_wishes(), SkillVisitPhase::PostCareer);
    assert_eq!((hopeless.bought.len(), hopeless.points), (0, 747));
    let summary = hopeless.summary.unwrap();
    assert_eq!((summary.degradation_reason.as_deref(), summary.degradation_detail.as_deref()), (Some("skill_points_unspent"), Some("747")));
}

#[test]
fn unread_titles_cost_single_drags_not_another_scan() {
    for (rows, phase) in [(43, SkillVisitPhase::MidCareer), (60, SkillVisitPhase::PostCareer)] {
        let mut sharp = Game::new(rows, 747);
        sharp.visit(&recorded_wishes(), phase);
        for blur in [7, 37] {
            let mut game = Game::new(rows, 747);
            game.blur = blur;
            let known = game.visit(&recorded_wishes(), phase);
            // A row for sale is known in full, or its price is known and it is left alone.
            for (row, real) in known.iter().zip(truth(rows)) {
                assert!(*row == real || row.0.is_empty() && (row.1, row.2, row.3) == (real.1, real.2, real.3), "{row:?} {real:?}");
            }
            // An unread title at the lower end shortens one drag. A second scan would double the number.
            assert!(game.count(SCAN) * 2 <= sharp.count(SCAN) * 3, "{:?}", game.drags);
            for wish in &sharp.bought[..4] {
                assert!(game.bought.contains(wish), "{wish} with blur {blur}: {:?}", game.bought);
            }
        }
    }
}

#[test]
fn a_wished_second_ring_is_bought_in_the_same_visit_without_another_scan() {
    // Row 33 offers 跟前诀窍○. The list shows ◎ only once ○ is paid.
    let mut game = Game::new(60, 300);
    game.visit(&wishes(&[(201531, 2)]), SkillVisitPhase::MidCareer);
    assert_eq!(game.bought, ["跟前诀窍○", "跟前诀窍◎"]);
    assert!(game.count(SCAN) <= 30);
    assert!(game.count(AGAIN) + game.count(TARGET) <= 8, "{:?}", game.drags);
}

#[test]
fn a_second_ring_is_looked_for_only_when_the_points_reach_its_price() {
    // 跟前诀窍 takes 88 of 110 points for ○, so 104 of 130 for ◎. 追击 is six rows further up.
    for (left, second) in [(103, false), (104, true)] {
        let mut game = Game::new(60, 88 + 104 + left);
        game.visit(&wishes(&[(201212, 3), (201532, 2), (201531, 1)]), SkillVisitPhase::MidCareer);
        assert_eq!(game.bought.len(), 2 + usize::from(second), "{left} points left: {:?}", game.bought);
        assert_eq!((game.bought.contains(&"跟前诀窍◎".into()), game.count(AGAIN) > 0), (second, second), "{:?}", game.drags);
    }
}

#[test]
fn a_must_buy_ring_pair_is_bought_after_the_career() {
    let prefs = SkillPrefConfig { must_buy_skill_ids: vec![201532, 201531], ..wishes(&[]) };
    let mut game = Game::new(60, 300);
    game.visit(&prefs, SkillVisitPhase::PostCareer);
    assert!(["跟前诀窍○", "跟前诀窍◎"].iter().all(|&ring| game.bought.iter().any(|b| b == ring)), "{:?}", game.bought);
}

#[test]
fn a_white_skill_with_a_gold_namesake_is_bought_when_the_card_is_white() {
    let mut game = Game::new(60, 300);
    game.visit(&wishes(&[(202152, 2)]), SkillVisitPhase::MidCareer);
    assert_eq!((game.bought, game.points), (vec!["马力全开".to_owned()], 300 - 112));
    let mut game = Game::new(60, 300);
    game.visit(&wishes(&[(201061, 2)]), SkillVisitPhase::MidCareer);
    assert!(game.bought.is_empty(), "the gold one is not on this list");
}

#[test]
fn the_last_row_is_read_again_at_the_only_other_height_it_can_reach() {
    // 燃烧之魂 ends the list. It is seen on the last page only and cannot move further up.
    let soul = catalog().find_skill_by_ocr(ROWS[59].0, true).unwrap().id;
    let mut game = Game::new(60, 300);
    game.unread_at = Some((59, 830));
    game.visit(&wishes(&[(soul, 3)]), SkillVisitPhase::MidCareer);
    assert_eq!(game.bought, [ROWS[59].0]);
}

fn opened() -> VisionSkillShopController {
    let mut ctrl = VisionSkillShopController::default();
    ctrl.observe_visit_phase(&super::opt_tests::vision_game(300), SceneId::SkillPurchase, true, false);
    ctrl
}

/// A page of the list that never answers a drag.
fn stuck_page(ctrl: &mut VisionSkillShopController, at_ms: u64) -> (ActionIntent, bool) {
    let mut game = Game::new(20, 300);
    game.offset = 100;
    let mut frame = blank_frame(at_ms, 0).0;
    (frame.width, frame.height, frame.captured_at_ms, frame.bytes) = (720, 1280, at_ms, vec![0; 720 * 1280 * 4].into());
    let g = super::opt_tests::vision_game(300);
    let decided = ctrl.decide_with_track(&frame, &ViewportMapper::from_size(720, 1280).unwrap(), &g, at_ms, &game.page(),
        Some(catalog()), &recorded_wishes(), false, ShopContext::breeding_fixture());
    ctrl.note_dispatched(at_ms, &g, &decided.0);
    decided
}

#[test]
fn a_lost_drag_back_is_repeated() {
    let mut ctrl = opened();
    ctrl.phase = ShopPhase::Scanning;
    ctrl.pending_scroll = Some(ScanAnchor {
        frame: blank_frame(1, 0).0, thumb: Some(0.0), returning_from: Some(0.01), travel_px: Some(379),
    });
    (ctrl.last_sent_frame, ctrl.sent_ms) = (Some(1), 1);
    assert!(matches!(stuck_page(&mut ctrl, 500).0, ActionIntent::Wait { .. }));
    let (again, progress) = stuck_page(&mut ctrl, 2_500);
    assert!(matches!(again, ActionIntent::Swipe { y1, y2, .. } if y2 > y1) && !progress, "{again:?}");
}

#[test]
fn rereading_a_list_that_ignores_the_drags_is_no_progress() {
    let mut ctrl = opened();
    ctrl.list_end_px = 3_000;
    ctrl.begin_looks(vec![state::Look { y: 3_400.0, tries: 0 }]);
    // The first page is known, so its titles tell that the list stands still.
    ctrl.upsert_visible(&Game::new(20, 300).page(), 1280, Some(catalog())).unwrap();
    stuck_page(&mut ctrl, 1);
    for at_ms in [1_000, 2_000, 3_000] {
        let (act, progress) = stuck_page(&mut ctrl, at_ms);
        assert!(matches!(&act, ActionIntent::Swipe { reason, .. } if reason == AGAIN) && !progress, "{act:?} hides a dead screen from the watchdog");
    }
}
