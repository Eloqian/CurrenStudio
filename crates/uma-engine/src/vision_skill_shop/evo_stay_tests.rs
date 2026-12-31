//! The page of evolutions when every gold skill stays, or the player has chosen.
use super::bind_skill_evolution;
use crate::vision_skill_shop::opt_tests::vision_game;
use crate::{ObservedControls, ScenarioContext, ScenarioRouter, Watchdog};
use uma_core::{ActionIntent, AppConfig, SceneId};
use uma_vision::ObservedSkillEvolution;

/// The page a player was stuck on, on 29 December: 前进！世界marvelous计划☆ ends in a star.
#[test]
fn a_title_that_ends_in_a_star_does_not_hold_up_the_choice() {
    use uma_vision::{ObservedEvolutionOption, evo_scan::EvolutionOptOut, skill_scan::ScrollbarState};
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let game = vision_game(32);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let run = |skip: bool, reads: [&str; 3]| {
        let mut cfg = AppConfig::default();
        cfg.skill_prefs.skip_skill_evolution = skip;
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let mut ticked = None;
        reads.map(|read| {
            let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
            let picker = ObservedSkillEvolution {
                // An unread title is no option.
                options: (!read.is_empty()).then(|| ObservedEvolutionOption { label: read.into(), checked: ticked == Some(469), target: (64, 469) })
                    .into_iter().collect(),
                has_unreadable_row: read.is_empty(),
                opt_outs: vec![EvolutionOptOut { after: read.into(), checked: ticked == Some(603), target: (64, 603) }],
                evolution_ticked: Some(ticked == Some(469)),
                scrollbar: ScrollbarState::NoBar,
                confirm_tap: ticked.map(|_| (518, 1184)),
                ..Default::default()
            };
            bind_skill_evolution(&mut ctx, &ObservedControls { skill_evolution: Some(picker), ..Default::default() }, Some(&data.catalog));
            let proposal = router.propose(&ctx);
            router.note_evolution_dispatched(&proposal.identity, &proposal.intent);
            let ActionIntent::Tap { y, .. } = proposal.intent else { return None };
            ticked = Some(y).filter(|&y| y < 1000).or(ticked);
            Some(y)
        })
    };
    let title = "前进！世界marvelous计划";
    for end in ["", "☆", "○", "◎", "①"] {
        let read = format!("{title}{end}");
        assert_eq!(run(false, [&read; 3])[..2], [Some(469), Some(1184)], "{read}");
        assert_eq!(run(true, [&read; 3])[..2], [Some(603), Some(1184)], "{read}");
    }
    // Kept as it is, the skill needs no name. Without the setting a name that cannot be read is not guessed.
    for unread in ["前逃！世昇marvelaus计划", ""] {
        assert_eq!(run(true, [unread, title, unread])[..2], [Some(603), Some(1184)], "{unread}");
        assert_eq!(run(true, [title, unread, title])[..2], [Some(603), Some(1184)], "{unread}");
        assert_eq!(run(false, [unread; 3]), [None; 3], "{unread}");
    }
}

/// One page of the picker as a simulated game shows it. Each group has its evolutions and one
/// 不进化, and only one of them can be chosen.
struct Picker {
    groups: Vec<(Vec<(&'static str, i32)>, i32)>,
    chosen: Vec<Option<i32>>,
}

impl Picker {
    fn observed(&self, no_title: Option<i32>, no_row: Option<i32>) -> ObservedSkillEvolution {
        let mut evo = ObservedSkillEvolution {
            scrollbar: uma_vision::skill_scan::ScrollbarState::NoBar,
            confirm_tap: self.chosen.iter().all(Option::is_some).then_some((518, 1184)),
            evolution_ticked: Some(self.evolves()),
            ..Default::default()
        };
        for ((evolutions, keep), chosen) in self.groups.iter().zip(&self.chosen) {
            for &(name, y) in evolutions {
                if no_title == Some(y) { evo.has_unreadable_row = true; continue; }
                evo.options.push(uma_vision::ObservedEvolutionOption { label: name.into(), checked: *chosen == Some(y), target: (64, y) });
            }
            if no_row != Some(*keep) {
                let (name, y) = evolutions[evolutions.len() - 1];
                evo.opt_outs.push(uma_vision::evo_scan::EvolutionOptOut {
                    after: if no_title == Some(y) { String::new() } else { name.into() }, checked: *chosen == Some(*keep), target: (64, *keep),
                });
            }
        }
        evo
    }

    fn evolves(&self) -> bool {
        self.groups.iter().zip(&self.chosen).any(|((evolutions, _), chosen)| evolutions.iter().any(|e| Some(e.1) == *chosen))
    }

    /// Plays pictures half a second apart. The first ones miss a title or a row. Returns what was tapped.
    fn play(&mut self, cfg: &AppConfig, missed: usize, no_title: Option<i32>, no_row: Option<i32>, answers: bool) -> Vec<i32> {
        let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
        let game = vision_game(500);
        let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let mut taps = Vec::new();
        for frame in 0..9 {
            let page = if frame < missed { self.observed(no_title, no_row) } else { self.observed(None, None) };
            let mut ctx = ScenarioContext::new(&game, &screen, cfg, frame as u64 * 500);
            bind_skill_evolution(&mut ctx, &ObservedControls { skill_evolution: Some(page), ..Default::default() }, Some(&data.catalog));
            let proposal = router.propose(&ctx);
            router.note_evolution_dispatched(&proposal.identity, &proposal.intent);
            let ActionIntent::Tap { y, .. } = proposal.intent else { continue };
            taps.push(y);
            if y == 1184 { break; }
            for ((evolutions, keep), chosen) in self.groups.iter().zip(&mut self.chosen).filter(|_| answers) {
                if *keep == y || evolutions.iter().any(|e| e.1 == y) { *chosen = Some(y); }
            }
        }
        taps
    }
}

fn settings(skip: bool, by_hand: bool) -> AppConfig {
    let mut cfg = AppConfig::default();
    (cfg.skill_prefs.skip_skill_evolution, cfg.prep.stop_before_skills) = (skip, by_hand);
    cfg
}

/// Any single picture can miss a word. What it left out must not hold up the choice or turn it round.
#[test]
fn every_gold_skill_stays_whatever_the_first_pictures_miss() {
    let two = || vec![(vec![("一刀两断", 275)], 411), (vec![("饿狼獠牙", 826)], 962)];
    let shared = || vec![(vec![("笠松的大胃王", 275), ("饥饿的怪物", 450)], 645)];
    for groups in [two(), shared()] {
        let titles: Vec<_> = groups.iter().flat_map(|g| g.0.iter().map(|e| Some(e.1))).chain([None]).collect();
        let rows: Vec<_> = groups.iter().map(|g| Some(g.1)).chain([None]).collect();
        for missed in 1..=3 {
            for (&title, &row) in titles.iter().flat_map(|t| rows.iter().map(move |r| (t, r))) {
                // An evolution can be ticked already when the program starts.
                for before in [None, Some(275)] {
                    let mut chosen = vec![None; groups.len()];
                    chosen[0] = before;
                    let mut picker = Picker { groups: groups.clone(), chosen };
                    let taps = picker.play(&settings(true, false), missed, title, row, true);
                    assert_eq!(taps.last(), Some(&1184), "{title:?} {row:?} {missed} {before:?}: {taps:?}");
                    assert!(!picker.evolves() && !taps.iter().any(|y| titles.contains(&Some(*y))), "{taps:?}");
                }
            }
        }
    }
    // Without its title a shared 不进化 is enough as well.
    let mut picker = Picker { groups: shared(), chosen: vec![None] };
    assert_eq!(picker.play(&settings(true, false), 9, Some(275), None, true), [645, 1184]);
}

/// Tapping a radio button that is chosen does nothing.
#[test]
fn a_chosen_evolution_is_not_tapped_again_and_never_confirmed_against_the_setting() {
    let mut picker = Picker { groups: vec![(vec![("一刀两断", 275)], 411)], chosen: vec![Some(275)] };
    assert_eq!(picker.play(&settings(true, false), 9, None, Some(411), false), [0; 0]);
    let taps = picker.play(&settings(true, false), 0, None, None, false);
    assert!(taps.len() == 3 && taps.iter().all(|&y| y == 411), "repeated only after two seconds: {taps:?}");
}

/// The player chose 不进化 for the first gold skill and pressed 继续, with or without an answer for
/// the second. Pictures that miss that row, a title or the way on change nothing about it.
#[test]
fn the_choice_of_the_player_outlasts_pictures_that_miss_it() {
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let (game, screen, cfg) = (vision_game(500), crate::runtime_tests::screen(SceneId::SkillEvolution), settings(false, true));
    let one = || (vec![(vec![("一刀两断", 275)], 411)], vec![Some(411)]);
    let two = |second| (vec![(vec![("一刀两断", 275)], 411), (vec![("饿狼獠牙", 826)], 962)], vec![Some(411), second]);
    let shared = || (vec![(vec![("笠松的大胃王", 275), ("饥饿的怪物", 450)], 411)], vec![Some(411)]);
    for (groups, chosen) in [one(), two(None), two(Some(962)), two(Some(826)), shared()] {
        for missed in 0..=3 {
            for (title, no_confirm) in [(None, false), (None, true), (Some(275), false), (Some(275), true)] {
                let mut picker = Picker { groups: groups.clone(), chosen: chosen.clone() };
                let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
                let mut confirmed = false;
                for frame in 0..8 {
                    let mut page = if frame < missed { picker.observed(title, Some(411)) } else { picker.observed(None, None) };
                    if no_confirm && frame < missed { page.confirm_tap = None; }
                    let mut ctx = ScenarioContext::new(&game, &screen, &cfg, frame as u64 * 500);
                    ctx.skill_stop_answered = true;
                    bind_skill_evolution(&mut ctx, &ObservedControls { skill_evolution: Some(page), ..Default::default() }, Some(&data.catalog));
                    let proposal = router.propose(&ctx);
                    router.note_evolution_dispatched(&proposal.identity, &proposal.intent);
                    let ActionIntent::Tap { y, .. } = proposal.intent else { continue };
                    confirmed |= y == 1184;
                    for ((evolutions, keep), chosen) in picker.groups.iter().zip(&mut picker.chosen) {
                        if *keep == y || evolutions.iter().any(|e| e.1 == y) { *chosen = Some(y); }
                    }
                }
                let name = format!("{chosen:?} {missed} {title:?} {no_confirm}");
                assert!(confirmed, "{name}");
                for (before, after) in chosen.iter().zip(&picker.chosen).filter(|(before, _)| before.is_some()) {
                    assert_eq!(before, after, "{name}");
                }
            }
        }
    }
}

#[test]
fn the_mark_of_a_grade_is_dropped_only_for_an_evolved_title_with_a_star() {
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let find = |read: &str| super::evolved_skill(&data.catalog, read).map(|s| s.id);
    for end in ["", "☆", "○", "◎", "×"] {
        assert_eq!(find(&format!("前进！世界marvelous计划{end}")), Some(105501211), "{end}");
    }
    // A gold skill for sale, a misread title, and an evolved one without a star.
    assert_eq!(["府中奇才○", "一刀两段○", "一刀两断○"].map(find), [None; 3]);
}

/// The long title crosses the old colour probe. Exercise the reader as well as the chooser.
#[test]
#[ignore = "requires CURREN_EVOLUTION_SCREEN and CURREN_OCR_DLL/MODELS"]
fn real_long_title_picker_selects_the_radio_requested_by_the_player() {
    let path = |name| std::path::PathBuf::from(std::env::var_os(name).unwrap());
    let frame = uma_device::load_frame_png(&path("CURREN_EVOLUTION_SCREEN")).unwrap();
    let mapper = uma_core::ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let mut ocr = uma_vision::OcrEngine::load(&path("CURREN_OCR_DLL"), &path("CURREN_OCR_MODELS")).unwrap();
    let boxes = ocr.recognize(&frame).unwrap();
    let page = uma_vision::observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    assert_eq!(page.opt_outs.len(), 1, "{page:?}");
    assert_eq!(page.options.len(), 1, "{page:?}");
    assert_eq!(page.evolution_ticked, Some(false));
    let data = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    for (skip, target) in [(true, page.opt_outs[0].target), (false, page.options[0].target)] {
        let cfg = settings(skip, false);
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        let controls = ObservedControls { skill_evolution: Some(page.clone()), ..Default::default() };
        bind_skill_evolution(&mut ctx, &controls, Some(&data.catalog));
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let intent = router.propose(&ctx).intent;
        assert!(matches!(intent, ActionIntent::Tap { x, y, .. } if (x, y) == target), "{page:?} {intent:?}");
    }
}

/// A player got past an unread choice. Cancelling the summary returns to the scenario, whose
/// own Back leads to the choice. Going forward again would reopen that very same summary.
#[test]
fn skipping_an_unexpected_evolution_returns_to_the_choice_instead_of_looping() {
    let game = vision_game(500);
    let cfg = settings(true, false);
    let shop = crate::runtime_tests::screen(SceneId::SkillPurchase);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    router.decide(&ScenarioContext::new(&game, &shop, &cfg, 0));
    let mut see = |ms, page| {
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, ms);
        let controls = ObservedControls { skill_evolution: Some(page), ..Default::default() };
        bind_skill_evolution(&mut ctx, &controls, None);
        router.decide(&ctx).intent
    };
    let scenario = || ObservedSkillEvolution {
        is_scenario_page: true, skip_tap: Some((201, 1183)), confirm_tap: Some((519, 1183)), ..Default::default()
    };
    let summary = ObservedSkillEvolution {
        is_confirm_modal: true, modal_skill_labels: vec!["前进！世界marvelous计划☆".into()],
        skip_tap: Some((202, 1184)), confirm_tap: Some((519, 1183)), ..Default::default()
    };
    assert!(matches!(see(1000, scenario()), ActionIntent::Tap { x: 519, .. }));
    assert!(matches!(see(1700, summary), ActionIntent::Tap { x: 202, .. }));
    assert!(matches!(see(2200, scenario()), ActionIntent::Tap { x: 201, .. }));

    let mut picker = Picker { groups: vec![(vec![("前进！世界marvelous计划☆", 469)], 603)], chosen: vec![Some(469)] };
    assert!(matches!(see(2800, picker.observed(None, None)), ActionIntent::Tap { y: 603, .. }));
    picker.chosen[0] = Some(603);
    assert!(matches!(see(3400, picker.observed(None, None)), ActionIntent::Tap { x: 518, .. }));
    assert!(matches!(see(4000, scenario()), ActionIntent::Tap { x: 519, .. }));
    let stays = ObservedSkillEvolution {
        is_confirm_modal: true, keeps_all: true, skip_tap: Some((202, 1184)), confirm_tap: Some((519, 1183)), ..Default::default()
    };
    assert!(matches!(see(4700, stays), ActionIntent::Tap { x: 519, .. }));
}
