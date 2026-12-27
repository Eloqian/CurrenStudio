//! The last visit from the page behind the shop on, with lost touches, misread pages
//! and restarts of the program.
use super::*;
use crate::ObservedControls;
use uma_core::AppConfig;

const HUB_OPEN: (i32, i32) = (200, 900);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { Hub, Shop, Checkout }

/// One fault in `n` chances, always the same for the same seed.
struct Dice(u64);

impl Dice {
    fn one_in(&mut self, n: u64) -> bool {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        n > 0 && (self.0 >> 33).is_multiple_of(n)
    }
}

#[derive(Default)]
struct Faults {
    lost: u64,
    title: u64,
    points: u64,
    restart: u64,
    /// As in `Game`.
    dear: Vec<&'static str>,
    /// The checkout page of a cart with more than one skill shows other points.
    clear_cart: usize,
    /// This title is never read.
    unread: &'static str,
}

fn play(seed: u64, points: u32, prefs: &SkillPrefConfig, faults: &Faults, first: Page) -> Game {
    let cat = catalog();
    let mut game = Game::new(60, points);
    (game.dear, game.clear_cart) = (faults.dear.clone(), faults.clear_cart);
    let mut dice = Dice(seed);
    let cfg = AppConfig { skill_prefs: prefs.clone(), ..Default::default() };
    let mut g = super::super::opt_tests::vision_game(points);
    // The shop itself does not tell the turn.
    g.turn = 70;
    let new_router = |now| crate::ScenarioRouter::new(crate::BatchPolicy::default(), crate::Watchdog::new(5_000, 20_000, 60_000, now));
    let (mut router, mut ctrl) = (new_router(0), VisionSkillShopController::default());
    let (mut frame, mapper) = (blank_frame(1, 0).0, ViewportMapper::from_size(720, 1280).unwrap());
    (frame.width, frame.height, frame.bytes) = (720, 1280, vec![0; 720 * 1280 * 4].into());
    let mut page = first;
    let mut painted = None;
    for id in 1..6_000u64 {
        let now = id * 700;
        (frame.frame_id, frame.captured_at_ms) = (id, now);
        if dice.one_in(faults.restart) {
            (router, ctrl) = (new_router(now), VisionSkillShopController::default());
        }
        // Every line of the list looks different, and an unmoved list looks the same.
        if painted.replace((page, game.offset)) != Some((page, game.offset)) {
            let mut bytes = Vec::with_capacity(720 * 1280 * 4);
            for y in 0..1280i64 {
                let at = if page == Page::Shop && (467..1012).contains(&y) { y + i64::from(game.offset) } else { -1 };
                let v = (at ^ 0x5bd1).wrapping_mul(0x5851_f42d_4c95_7f2d);
                let v = ((v ^ (v >> 29)).wrapping_mul(0x1405_b7ef_7678_14f3) >> 40) as u8;
                bytes.extend_from_slice(&[v, v, v, 255].repeat(720));
            }
            frame.bytes = bytes.into();
        }
        let mut c = ObservedControls::default();
        match page {
            Page::Hub => (c.skill_open, c.continue_button) = (Some(HUB_OPEN), Some((500, 1200))),
            Page::Shop => {
                let mut shop = game.page();
                for card in &mut shop.cards {
                    if dice.one_in(faults.title) || card.name_ocr == faults.unread {
                        (card.name_ocr, card.confidence, card.plus_tap, card.minus_tap) = (String::new(), 0.0, None, None);
                    }
                }
                if dice.one_in(faults.points) { shop.skill_pt = None; }
                c.skill_shop = Some(shop);
            }
            Page::Checkout => {
                let paid: u32 = game.cart.iter().map(|&i| game.price(i)).sum();
                let blind = game.cart.len() > game.clear_cart;
                let titles: Vec<String> = game.cart.iter()
                    .map(|&i| if dice.one_in(faults.title) || blind { String::new() } else { game.rows[i].title.clone() }).collect();
                (c.dismiss_notice, c.continue_button) = (Some((200, 1182)), Some((520, 1182)));
                c.skill_modal = Some(SkillModal::Review(uma_vision::skill_scan::SkillReview {
                    gold: vec![None; titles.len()], titles, top: true, bottom: true, thumb: None,
                    balance: Some((game.points + paid, game.points + u32::from(blind))), swipe: (360, 900, 500),
                }));
            }
        }
        let mut screen = crate::runtime_tests::screen(SceneId::SkillPurchase);
        screen.frame_id = id;
        let mut ctx = crate::ScenarioContext::new(&g, &screen, &cfg, now);
        ctx.current_frame = Some(&frame);
        let act = match ctrl.drive(&frame, &mapper, &g, &mut router, &ctx, &c, Some(cat), now) {
            Some((act, _)) => act,
            None => {
                assert_eq!(page, Page::Hub);
                if router.is_skills_finished_for(&g.identity, g.turn, true, skill_policy_signature(&cfg)) {
                    game.summary = ctrl.take_latest_plan_summary();
                    return game;
                }
                tap_act(HUB_OPEN, "open post-run skill purchase")
            }
        };
        if let ActionIntent::Stop { reason } = act {
            panic!("seed {seed}: {reason} with {:?}", game.bought);
        }
        if matches!(act, ActionIntent::Wait { .. }) { continue; }
        router.note_nav_dispatched_with_roi(SceneId::SkillPurchase, None, now, &act, Some(&frame));
        ctrl.note_dispatched(id, &g, &act);
        if matches!(&act, ActionIntent::Tap { reason, .. } if reason == "finish vision skill shop") {
            let post = ctrl.visit_phase() == SkillVisitPhase::PostCareer;
            router.mark_skills_finished_for(&g.identity, g.turn, post, skill_policy_signature(&cfg));
        }
        let payment = matches!(act, ActionIntent::ConsumableTap { .. });
        if payment {
            // Every skill that is paid for was planned, at this price.
            let mut cart: Vec<_> = game.cart.iter().map(|&i| (cat.find_skill_by_ocr(&game.rows[i].title, true).unwrap().id, game.price(i))).collect();
            cart.sort_unstable();
            assert_eq!(cart, ctrl.staged.iter().map(|(&id, &cost)| (id, cost)).collect::<Vec<_>>(), "seed {seed}");
        }
        // The lost payment has its own tests.
        if !payment && dice.one_in(faults.lost) { continue; }
        match (page, act) {
            (Page::Hub, _) => { page = Page::Shop; game.offset = 0; }
            (Page::Shop, ActionIntent::Swipe { y1, y2, reason, .. }) => game.drag(y1, y2, &reason),
            (Page::Shop, ActionIntent::Tap { x, y, reason }) => match reason.as_str() {
                "finish vision skill shop" | state::ASK_PHASE => {
                    assert!(game.cart.is_empty(), "seed {seed}: left with a cart");
                    page = Page::Hub;
                }
                "reset unowned skill cart" => {
                    game.points += game.cart.iter().map(|&i| game.price(i)).sum::<u32>();
                    game.cart.clear();
                }
                "confirm vision skill purchase" => page = Page::Checkout,
                stage if stage.starts_with("stage skill") => {
                    assert_eq!(x, 650);
                    let row = (0..game.rows.len()).find(|&i| game.y(i) == y).expect("a tap on a row");
                    if !game.cart.contains(&row) && game.price(row) <= game.points {
                        game.points -= game.price(row);
                        game.cart.push(row);
                    }
                }
                other => panic!("seed {seed}: {other}"),
            },
            (Page::Checkout, ActionIntent::ConsumableTap { .. }) => { game.pay(cat); page = Page::Shop; }
            (Page::Checkout, ActionIntent::Tap { .. }) => page = Page::Shop,
            (page, act) => panic!("seed {seed}: {act:?} on {page:?}"),
        }
    }
    panic!("seed {seed}: the visit does not end: {:?}", game.bought);
}

fn sorted(mut titles: Vec<String>) -> Vec<String> {
    titles.sort();
    titles
}

#[test]
fn lost_touches_misread_pages_and_restarts_buy_what_a_sound_visit_buys() {
    let clear = || Faults { clear_cart: usize::MAX, ..Default::default() };
    let sound = play(1, 747, &recorded_wishes(), &clear(), Page::Hub);
    assert!(sound.bought.len() == 7 && sound.points == 24, "{:?}", sound.bought);
    let sound = sorted(sound.bought);
    for (seed, first, faults) in [
        (12, Page::Hub, Faults { lost: 12, ..clear() }),
        (3, Page::Shop, Faults { title: 12, points: 20, ..clear() }),
        (7, Page::Hub, Faults { restart: 40, ..clear() }),
        (5, Page::Shop, Faults { lost: 25, title: 25, points: 40, restart: 100, ..clear() }),
    ] {
        assert_eq!(sorted(play(seed, 747, &recorded_wishes(), &faults, first).bought), sound, "seed {seed}");
    }
}

#[test]
fn must_buy_skills_keep_their_rank_when_skills_are_bought_one_by_one() {
    let id = |name: &str| catalog().find_skill_by_ocr(name, true).unwrap().id;
    let mut prefs = recorded_wishes();
    prefs.must_buy_skill_ids = vec![id("追击"), id("跟前诀窍○"), id("跟前诀窍◎")];
    let faults = Faults { clear_cart: 1, dear: vec!["追击"], ..Default::default() };
    let game = play(1, 500, &prefs, &faults, Page::Hub);
    assert_eq!(game.bought[..2], ["跟前诀窍○", "跟前诀窍◎"]);
    assert!(!game.bought.contains(&"追击".to_owned()) && game.points < 100, "{:?} {}", game.bought, game.points);
    assert_eq!(game.summary.unwrap().degradation_detail, Some(game.points.to_string()));
}

/// Whether it is for sale or learned, nobody can say that it is missing.
#[test]
fn a_must_buy_skill_whose_row_is_never_read_does_not_stop_a_finished_career() {
    for unread in ["追击", "我行我素"] {
        let must = catalog().acquired_title(unread).unwrap().id;
        let prefs = SkillPrefConfig { must_buy_skill_ids: vec![must], ..recorded_wishes() };
        let game = play(1, 500, &prefs, &Faults { clear_cart: usize::MAX, unread, ..Default::default() }, Page::Hub);
        assert!(game.points < 100, "{unread}: {:?} {}", game.bought, game.points);
    }
}
