use super::{bind_skill_evolution, resolve_evolved_skill_ids};
use crate::vision_skill_shop::{
    navigation::tap_act,
    opt_tests::{opt_catalog, vision_game},
};
use crate::{ConsumableLedger, ObservedControls, ScenarioContext, ScenarioRouter, Watchdog};
use uma_core::{
    ActionIntent, AppConfig, ConsumableKind, Frame, PixelFormat, SceneId, StageRect, ViewportMapper,
};
use uma_vision::{ObservedSkillEvolution, OcrTextBox, observe_skill_evolution};

fn modal(header: &str, prompt: &str, complete: bool) -> ObservedControls {
    let mut pixels = [30, 30, 30, 255].repeat(360 * 640);
    let mut boxes = vec![];
    let mut label = |text: &str, x, y, width| {
        boxes.push(OcrTextBox {
            text: text.into(),
            confidence: 0.98,
            rect_px: StageRect {
                x,
                y,
                width,
                height: 18,
            },
        })
    };
    label(header, 104, 122, 152);
    label(prompt, 64, 182, 236);
    if !prompt.contains("跳过") {
        label("王牌较量", 52, 256, 90);
        label("→", 173, 254, 20);
        label("正面较量", 208, 255, 90);
        label("顺时针○ → 短途齿轮", 56, 397, 238);
        if !complete {
            label("进化后将无法恢复原技能", 53, 445, 236);
        }
    }
    let mut button = |name, x: u32, color: [u8; 4]| {
        for y in 482..528 {
            for dx in x - 50..x + 50 {
                let i = ((y * 360 + dx) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&color);
            }
        }
        label(name, x - 20, 496, 40);
    };
    if complete {
        button("关闭", 180, [248, 248, 248, 255]);
    } else {
        button("取消", 90, [248, 248, 248, 255]);
        button("确定", 270, [100, 220, 30, 255]);
    }
    let frame = Frame {
        frame_id: 2,
        width: 360,
        height: 640,
        format: PixelFormat::Rgba8,
        captured_at_ms: 5,
        bytes: pixels.into(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let evo = observe_skill_evolution(&frame, &mapper, &boxes).unwrap();
    let mut controls = ObservedControls::default();
    if evo.is_complete_modal {
        controls.evolved_skill_ids =
            resolve_evolved_skill_ids(&evo.modal_skill_labels, &opt_catalog());
    }
    controls.skill_evolution = Some(evo);
    controls
}

#[test]
fn cn_evolution_confirmation_and_result_reconcile_only_the_destination_pair() {
    let g = vision_game(100);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 0);
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    ctx.skill_list.evolution = [200652, 201902].into();
    ctx.skill_list.evolution_checked = ctx.skill_list.evolution.clone();
    ctx.skill_list.evolution_list_confirm = Some((80, 120));
    assert_eq!(
        router.decide(&ctx).intent,
        tap_act((80, 120), "confirm checked evolution")
    );
    let prompt = modal("技能进化确认", "是否进化以下技能？", false);
    bind_skill_evolution(&mut ctx, &prompt, Some(&opt_catalog()));
    let ActionIntent::ConsumableTap {
        action_key,
        x: 270,
        y: 505,
        ..
    } = router.decide(&ctx).intent
    else {
        panic!("paired confirmation");
    };
    assert_eq!(action_key, "evolve-200652,201902");
    let mut ledger = ConsumableLedger::new();
    let id = ledger
        .begin_intended(
            ConsumableKind::PurchaseSkill,
            action_key,
            g.identity.commit_seq,
        )
        .unwrap()
        .tx_id;
    ledger.mark_dispatched(id).unwrap();
    let receipt = |c: &ObservedControls| {
        crate::runtime_parity::state::matching_receipt(
            ledger.active().unwrap(),
            None,
            &c.as_flow_input(),
            c,
            &g,
            &screen,
        )
    };
    assert!(receipt(&prompt).is_none());
    let mut completed = modal("技能进化完成", "以下技能已进化", true);
    assert_eq!(
        receipt(&completed).as_deref(),
        Some("evolve-settled-200652,201902")
    );
    completed
        .skill_evolution
        .as_mut()
        .unwrap()
        .is_skip_confirm_modal = true;
    assert!(receipt(&completed).is_none());
}

#[test]
fn skip_policy_uses_the_green_button_only_for_an_explicit_skip_prompt() {
    let g = vision_game(100);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let mut cfg = AppConfig::default();
    cfg.skill_prefs.skip_skill_evolution = true;
    let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 0);
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    for (message, x) in [("是否进化以下技能？", 90), ("是否跳过技能进化？", 270)]
    {
        let c = modal("技能进化", message, false);
        bind_skill_evolution(&mut ctx, &c, Some(&opt_catalog()));
        assert_eq!(
            router.decide(&ctx).intent,
            tap_act((x, 505), "skip skill evolution")
        );
    }
}

#[test]
fn mixed_ocr_box_boundaries_preserve_every_destination_and_reject_broken_pairs() {
    let catalog = opt_catalog();
    let resolve = |lines: &[&str]| {
        let labels = lines.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        resolve_evolved_skill_ids(&labels, &catalog)
    };
    assert_eq!(
        resolve(&["王牌较量→", "正面较量", "顺时针○", "→短途齿轮"]),
        [200652, 201902]
    );
    assert_eq!(
        resolve(&["进化前", "王牌较量", "进化后", "正面较量"]),
        [201902]
    );
    for lines in [
        vec!["王牌较量→正面较量", "顺时针○", "→"],
        vec!["王牌较量→正面较量", "→", "正面较量"],
        vec!["王牌较量→正面较量", "→", "未知"],
        vec!["王牌较量→", "→正面较量"],
        vec!["王牌较量→正面较量", ""],
    ] {
        assert!(resolve(&lines).is_empty(), "{lines:?}");
    }
}

#[test]
fn the_pages_behind_the_choice_lead_on_with_it_and_back_without_it() {
    let g = vision_game(100);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let cfg = AppConfig::default();
    let page = |evo: ObservedSkillEvolution| ObservedControls { skill_evolution: Some(evo), ..Default::default() };
    let scenario = page(ObservedSkillEvolution {
        is_scenario_page: true,
        confirm_tap: Some((80, 120)), skip_tap: Some((20, 120)), ..Default::default()
    });
    let mut summary = modal("技能进化确认", "是否进化以下技能？", false);
    summary.skill_evolution.as_mut().unwrap().skip_tap = Some((20, 90));
    let back = |at| tap_act(at, "go back to the evolution choice");
    for chosen in [true, false] {
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let mut ctx = ScenarioContext::new(&g, &screen, &cfg, 0);
        if chosen {
            ctx.skill_list.evolution = [200652, 201902].into();
            ctx.skill_list.evolution_checked = ctx.skill_list.evolution.clone();
            ctx.skill_list.evolution_list_confirm = Some((80, 120));
            let sent = router.decide(&ctx).intent;
            router.note_evolution_dispatched(&g.identity, &sent);
            // The page is still there and its button is read one pixel further.
            ctx.skill_list.evolution_list_confirm = Some((81, 120));
            router.decide(&ctx);
        }
        bind_skill_evolution(&mut ctx, &scenario, Some(&opt_catalog()));
        let expected = if chosen { tap_act((80, 120), "go on without a scenario evolution") } else { back((20, 120)) };
        assert_eq!(router.decide(&ctx).intent, expected);
        bind_skill_evolution(&mut ctx, &summary, Some(&opt_catalog()));
        let intent = router.decide(&ctx).intent;
        if chosen {
            assert!(matches!(&intent, ActionIntent::ConsumableTap { action_key, .. } if action_key == "evolve-200652,201902"), "{intent:?}");
        } else {
            assert_eq!(intent, back((20, 90)));
        }
    }
}

/// 100601: one gold skill with two evolutions. 101601: two gold skills with one each.
#[test]
fn two_evolutions_of_one_gold_skill_are_one_choice() {
    use uma_vision::{ObservedEvolutionOption, ObservedSkillEvolution, skill_scan::ScrollbarState};
    let skill = |id: u32, name: &str| uma_brain::CatalogSkill {
        id, name: name.into(), group_id: (id / 10) as i32, rarity: 6, rate: 1, grade: 633, cost: 0, display_order: 0, category: 1,
    };
    let game = crate::vision_skill_shop::opt_tests::vision_game(500);
    let page = crate::runtime_tests::screen(uma_core::SceneId::SkillEvolution);
    for (rows, priority, marked, exclusive, wanted) in [
        ([(100601111, "笠松的大胃王"), (100601121, "饥饿的怪物")], None, None, true, vec![100601121]),
        ([(100601111, "笠松的大胃王"), (100601121, "饥饿的怪物")], Some(100601111), Some(1), true, vec![100601111]),
        ([(101601111, "一刀两断"), (101601211, "饿狼獠牙")], None, None, false, vec![101601111, 101601211]),
    ] {
        let catalog = uma_brain::GameCatalog::from_parts(vec![], rows.map(|(id, name)| skill(id, name)).to_vec());
        let mut cfg = uma_core::AppConfig::default();
        cfg.skill_prefs.skill_priorities.extend(priority.map(|id| (id, 5)));
        let mut router = crate::ScenarioRouter::new(Default::default(), crate::Watchdog::new(5000, 20000, 60000, 0));
        let mut checked = [marked == Some(0), marked == Some(1)];
        let mut taps = 0;
        loop {
            let mut ctx = ScenarioContext::new(&game, &page, &cfg, 0);
            let options = rows.iter().zip(checked).enumerate().map(|(i, (row, checked))| ObservedEvolutionOption {
                label: row.1.into(), checked, target: (64, 468 + 100 * i as i32),
            }).collect();
            let evo = ObservedSkillEvolution { options, scrollbar: ScrollbarState::NoBar, confirm_tap: Some((518, 1182)), ..Default::default() };
            bind_skill_evolution(&mut ctx, &ObservedControls { skill_evolution: Some(evo), ..Default::default() }, Some(&catalog));
            let proposal = router.propose(&ctx);
            let uma_core::ActionIntent::Tap { y, .. } = proposal.intent else { panic!("{:?}", proposal.intent) };
            if y == 1182 { break; }
            router.note_evolution_dispatched(&proposal.identity, &proposal.intent);
            let row = ((y - 468) / 100) as usize;
            if exclusive { checked = [false; 2]; }
            checked[row] = true;
            taps += 1;
            assert!(taps <= 2, "the choice never settles");
        }
        let chosen: Vec<u32> = rows.iter().zip(checked).filter(|(_, on)| *on).map(|(row, _)| row.0).collect();
        assert_eq!(chosen, wanted);
    }
}

/// Two gold skills, one evolution each, as recorded on 25 December. 确定 lights up once both have an answer.
#[test]
fn a_gold_skill_without_a_wanted_evolution_is_kept_by_its_own_radio_button() {
    use uma_vision::{ObservedEvolutionOption, evo_scan::EvolutionOptOut, skill_scan::ScrollbarState};
    let names = [(101601111, "一刀两断"), (101601211, "饿狼獠牙")];
    let catalog = uma_brain::GameCatalog::from_parts(vec![], names.map(|(id, name)| uma_brain::CatalogSkill {
        id, name: name.into(), group_id: (id / 10) as i32, rarity: 6, rate: 1, grade: 633, cost: 0, display_order: 0, category: 1,
    }).to_vec());
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let page = |evo| ObservedControls { skill_evolution: Some(evo), ..Default::default() };
    for (skip, banned, answers) in [
        (true, vec![], [411, 962]),
        (false, vec![101601111, 101601211], [411, 962]),
        (false, vec![101601111], [411, 826]),
        (false, vec![], [275, 826]),
    ] {
        let mut cfg = AppConfig::default();
        cfg.skill_prefs.skip_skill_evolution = skip;
        cfg.skill_prefs.banned_skill_ids = banned;
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let mut ticked = [None; 2];
        for _ in 0..3 {
            let picker = ObservedSkillEvolution {
                options: names.iter().enumerate().map(|(i, (_, name))| ObservedEvolutionOption {
                    label: (*name).into(), checked: ticked[i] == Some([275, 826][i]), target: (64, [275, 826][i]),
                }).collect(),
                opt_outs: names.iter().enumerate().map(|(i, (_, name))| EvolutionOptOut {
                    after: (*name).into(), checked: ticked[i] == Some([411, 962][i]), target: (64, [411, 962][i]),
                }).collect(),
                scrollbar: ScrollbarState::NoBar,
                evolution_ticked: Some(ticked.contains(&Some(275)) || ticked.contains(&Some(826))),
                confirm_tap: ticked.iter().all(Option::is_some).then_some((518, 1184)),
                ..Default::default()
            };
            let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
            bind_skill_evolution(&mut ctx, &page(picker), Some(&catalog));
            let proposal = router.propose(&ctx);
            let ActionIntent::Tap { y, .. } = proposal.intent else { panic!("{:?}", proposal.intent) };
            router.note_evolution_dispatched(&proposal.identity, &proposal.intent);
            if y == 1184 { break; }
            ticked[usize::from(y > 500)] = Some(y);
        }
        assert_eq!(ticked, answers.map(Some), "skip {skip}");
        // The scenario offers its own next, without a tick.
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 5000);
        bind_skill_evolution(&mut ctx, &page(ObservedSkillEvolution {
            is_scenario_page: true, confirm_tap: Some((518, 1184)), skip_tap: Some((201, 1183)), ..Default::default()
        }), Some(&catalog));
        assert_eq!(router.decide(&ctx).intent, tap_act((518, 1184), "go on without a scenario evolution"));
    }
}

/// Recorded on 25 December: both gold skills stay as they are, so the summary has no pink card.
#[test]
fn a_summary_where_every_gold_skill_stays_is_confirmed_only_after_that_choice() {
    let (w, h) = (720u32, 1280u32);
    let page = |second: &str| {
        let mut pixels = [241, 241, 241, 255].repeat((w * h) as usize);
        for ([x0, y0, x1, y1], colour) in [
            ([34, 418, 686, 488], [255u8; 4]), ([34, 871, 686, 941], [255; 4]),
            ([693, 115, 697, 1024], [208, 208, 208, 255]), ([693, 115, 697, 733], [123, 121, 140, 255]),
            ([58, 1145, 345, 1222], [250, 250, 250, 255]), ([375, 1145, 662, 1222], [100, 220, 30, 255]),
        ] {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w as usize + x) * 4;
                    pixels[i..i + 4].copy_from_slice(&colour);
                }
            }
        }
        let boxes = [
            ("技能进化确认", 265, 49, 192, 36), ("迅疾如风", 157, 168, 100, 28), ("不进化", 44, 438, 80, 31),
            ("全神贯注", 158, 621, 99, 29), (second, 44, 891, 80, 31), ("剧本技能进化", 30, 1026, 163, 20),
            ("确定", 478, 1164, 82, 39), ("取消", 162, 1166, 80, 36),
        ].map(|(text, x, y, width, height)| OcrTextBox {
            text: text.into(), confidence: 0.98, rect_px: StageRect { x, y, width, height },
        });
        let frame = Frame { frame_id: 2, width: w, height: h, format: PixelFormat::Rgba8, captured_at_ms: 5, bytes: pixels.into() };
        observe_skill_evolution(&frame, &ViewportMapper::from_size(w, h).unwrap(), &boxes)
    };
    assert!(page("其他").is_none());
    let summary = ObservedControls { skill_evolution: page("不进化"), ..Default::default() };
    let game = vision_game(500);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    // 1 << 31 marks 不进化. A chosen evolution never matches this page.
    for (skip, chosen, expected) in [
        (false, None, Some(((202, 1184), "go back to the evolution choice"))),
        (true, None, Some(((202, 1184), "go back to the evolution choice"))),
        (false, Some(1u32 << 31), Some(((519, 1183), "confirm that every skill stays gold"))),
        (true, Some(1u32 << 31), Some(((519, 1183), "confirm that every skill stays gold"))),
        (false, Some(201902), None),
    ] {
        let mut cfg = AppConfig::default();
        cfg.skill_prefs.skip_skill_evolution = skip;
        let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        if let Some(id) = chosen {
            ctx.skill_list.evolution = [id].into();
            ctx.skill_list.evolution_checked = [id].into();
            ctx.skill_list.evolution_list_confirm = Some((518, 1184));
            let sent = router.decide(&ctx).intent;
            router.note_evolution_dispatched(&game.identity, &sent);
        }
        bind_skill_evolution(&mut ctx, &summary, Some(&opt_catalog()));
        let intent = router.decide(&ctx).intent;
        match expected {
            Some((at, reason)) => assert_eq!(intent, tap_act(at, reason)),
            None => assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}"),
        }
    }
}

/// With the data of the game: both evolutions of the scenario work on mile and medium only.
#[test]
fn the_evolutions_of_the_scenario_follow_the_switch_and_the_distances() {
    use uma_core::SkillDistance::{Long, Medium, Sprint};
    let package = uma_brain::game_data::GameData::decode(&crate::runtime_tests::game_data_files()).unwrap();
    let game = vision_game(100);
    let screen = crate::runtime_tests::screen(SceneId::SkillEvolution);
    let option = |label: &str, checked| uma_vision::ObservedEvolutionOption { label: label.into(), checked, target: (62, 321) };
    let page = ObservedControls {
        skill_evolution: Some(ObservedSkillEvolution {
            is_scenario_page: true, scenario_left: Some(2), confirm_tap: Some((518, 1184)), skip_tap: Some((201, 1183)),
            options: vec![option("尽我所能！", false), option("闪耀的较量", true)], ..Default::default()
        }),
        ..Default::default()
    };
    let wanted = |change: &dyn Fn(&mut AppConfig)| {
        let mut cfg = AppConfig::default();
        cfg.skill_prefs.skill_types.distances = vec![Medium];
        change(&mut cfg);
        let mut ctx = ScenarioContext::new(&game, &screen, &cfg, 0);
        bind_skill_evolution(&mut ctx, &page, Some(&package.catalog));
        let options = &ctx.skill_list.scenario_options;
        assert_eq!(options.iter().map(|o| (o.id, o.checked)).collect::<Vec<_>>(), [(407_031, false), (407_011, true)]);
        assert!(!ctx.skill_list.scenario_unread && ctx.skill_list.evolution_go_on.is_some());
        [options[0].wanted, options[1].wanted]
    };
    assert_eq!(wanted(&|_| {}), [true; 2]);
    assert_eq!(wanted(&|c| c.skill_prefs.skill_types.distances.clear()), [true; 2]);
    assert_eq!(wanted(&|c| c.skill_prefs.skill_types.distances = vec![Medium, Long]), [true; 2]);
    assert_eq!(wanted(&|c| c.skill_prefs.skill_types.distances = vec![Sprint, Long]), [false; 2]);
    assert_eq!(wanted(&|c| c.skill_prefs.skip_skill_evolution = true), [false; 2]);
    assert_eq!(wanted(&|c| c.skill_prefs.banned_skill_ids.push(407_031)), [false, true]);
    // The player sees to it.
    assert_eq!(wanted(&|c| c.prep.stop_before_skills = true), [false; 2]);
}
