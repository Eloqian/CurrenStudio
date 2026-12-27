use super::*;
use crate::daily_flow::{DailyControls, DailyLayoutIssue};
use crate::{
    DailyRunner, DailyTaskStatus, DefaultFrameObserver, EngineService,
    OwnedDailyObservation,
};
use std::path::Path;
use uma_core::{ActionIntent, AppConfig, DailyTaskConfig, PixelFormat, StageRect, ViewportMapper};

fn frame() -> Frame {
    Frame {
        width: 180,
        height: 320,
        format: PixelFormat::Rgba8,
        frame_id: 7,
        captured_at_ms: 42,
        bytes: [60, 210, 40, 255].repeat(180 * 320).into(),
    }
}

fn labels(texts: &[&str]) -> Vec<OcrTextBox> {
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| OcrTextBox {
            text: t.to_string(),
            confidence: 0.99,
            rect_px: StageRect {
                x: 50,
                y: 40 + i as u32 * 20,
                width: 60,
                height: 16,
            },
        })
        .collect()
}

fn observed(scene: SceneId, texts: &[&str]) -> ObservedControls {
    let frame = frame();
    let boxes = labels(texts);
    let probe = Probe {
        frame: &frame,
        boxes: &boxes,
        confidence: 0.9,
    };
    let mut controls = ObservedControls {
        daily: Some(OwnedDailyObservation {
            scene,
            stable: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    probe.bind(scene, &mut controls, None);
    controls
}

#[test]
fn unreadable_selection_pages_neither_dispatch_nor_succeed() {
    let engine = EngineService::new(AppConfig::default());
    let cfg = DailyTaskConfig {
        team_trials: false,
        daily_races: false,
        legend_race: false,
        club_shoes: false,
        claim_presents: false, claim_missions: false,
        free_gacha: true,
        ..Default::default()
    };
    engine.start_daily_suite(Some(cfg.clone())).unwrap();
    let refs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/vision_refs");
    let observer = DefaultFrameObserver::load_layouts_from_dir(&refs)
        .unwrap()
        .attach(&engine);
    let frame = frame();
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    assert!(
        observer(&frame, &mapper, false, SceneId::Home)
            .daily
            .is_none()
    );
    let home = observer(&frame, &mapper, true, SceneId::Home);
    assert!(home.daily.unwrap().layout_issue.is_none());
    let mut runner = DailyRunner::new(&cfg);
    {
        let scene = SceneId::GachaMain;
        let c = observer(&frame, &mapper, true, scene);
        let daily = c.daily.as_ref().unwrap().as_borrowed();
        let controls = DailyControls {
            choices: c.daily_choices.as_deref(),
            ..Default::default()
        };
        assert!(matches!(
            runner.decide_with_parity(&daily, &controls, &c.parity),
            ActionIntent::Wait { .. }
        ));
    }
    assert!(!runner.is_complete());
    for progress in runner.progress() {
        assert!(!matches!(progress.status, DailyTaskStatus::Completed));
        assert_eq!((progress.attempts, progress.consumed_count), (0, 0));
    }
}

#[test]
fn daily_claims_are_scoped_to_semantic_evidence() {
    let p = observed(SceneId::PresentsMissions, &["无可领取的礼物"]).parity;
    assert!(p.presents_claimed && !p.missions_claimed);
    let p = observed(SceneId::PresentsMissions, &["无可领取的任务奖励"]).parity;
    assert!(p.missions_claimed && !p.presents_claimed);
    let p = observed(SceneId::LegendRace, &["选择参赛赛马娘", "降序"]).parity;
    assert_eq!(p.legend_sort.unwrap().current_order, SortOrder::Descending);
    let p = observed(SceneId::StoryReader, &["全部剧情已读完"]).parity;
    assert!(matches!(
        p.side_story.unwrap().terminal,
        Some(StoryTerminalState::AllComplete)
    ));
}

#[test]
fn free_draw_and_title_observations_respect_ambiguous_charge() {
    let frame = frame();
    let boxes = labels(&["免费招募确认", "招募消耗0", "选择称号", "称号2"]);
    let probe = Probe {
        frame: &frame,
        boxes: &boxes,
        confidence: 0.9,
    };
    for issue in [None, Some(DailyLayoutIssue::AmbiguousCharge)] {
        let mut c = ObservedControls {
            daily: Some(OwnedDailyObservation {
                layout_issue: issue,
                confirm_button: Some((70, 80)),
                ..Default::default()
            }),
            daily_choices: Some(vec![(DailyChoice::FreeDraw, (1, 2))]),
            ..Default::default()
        };
        probe.gacha(&mut c);
        if issue.is_none() {
            let gacha = c.parity.free_gacha.unwrap();
            assert!(gacha.confirm_dialog_open && gacha.confirm_says_free);
            assert_eq!(
                (gacha.confirm_currency_cost, gacha.free_button),
                (Some(0), Some((1, 2)))
            );
        } else {
            assert!(c.parity.free_gacha.is_none());
        }
    }
}

#[test]
fn zero_cost_draw_requires_an_exact_unambiguous_quote() {
    let frame = frame();
    for (texts, expected) in [
        (vec!["招募消耗：0"], Some(0)),
        (vec!["招募消耗：1500"], Some(1500)),
        (vec!["招募消耗0", "所需宝石150"], None),
        (vec!["招募消耗0.5"], None),
        (vec!["免费"], None),
    ] {
        let boxes = labels(&texts);
        let probe = Probe {
            frame: &frame,
            boxes: &boxes,
            confidence: 0.9,
        };
        assert_eq!(probe.draw_cost(), expected);
    }
}

#[test]
fn tp_receipt_requires_a_success_message() {
    let frame = frame();
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    for (text, expected) in [
        ("是否恢复TP", None),
        ("TP已恢复", Some("tp-SystemModal-ok")),
    ] {
        let mut observed = ObservedControls::default();
        super::super::daily_bind::populate_daily(
            SceneId::SystemModal,
            true,
            None,
            None,
            &frame,
            &mapper,
            &labels(&[text]),
            0.9,
            &mut observed,
        );
        assert_eq!(observed.daily.unwrap().receipt.as_deref(), expected);
    }
}

