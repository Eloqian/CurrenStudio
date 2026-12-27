use super::*;
use crate::{EngineService, ObservedControls, SessionRunStatus, StandaloneObservation};
use std::sync::Arc;
use uma_core::{AnchorZone, AppConfig, Frame, PixelFormat, SceneId, ViewportMapper};
use uma_vision::AnchoredRegion;

pub(crate) fn synthetic_textured_frame(frame_id: u64, width: u32, height: u32) -> Frame {
    let mut bytes = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let v = if ((x / 4) + (y / 4)) % 2 == 0 { 40u8 } else { 220u8 };
            let i = ((y * width + x) * 4) as usize;
            bytes[i] = v;
            bytes[i + 1] = v.wrapping_add(30);
            bytes[i + 2] = 255 - v;
            bytes[i + 3] = 255;
        }
    }
    Frame { frame_id, width, height, format: PixelFormat::Rgba8, captured_at_ms: frame_id, bytes: Arc::from(bytes) }
}

fn fixture(scene: SceneId) -> (EngineService, Frame, ViewportMapper) {
    let svc = EngineService::new(AppConfig::default());
    let frame = synthetic_textured_frame(1, 180, 320);
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    svc.register_vision_reference(
        scene,
        AnchoredRegion {
            corners: [0.05, 0.05, 0.95, 0.95],
            zone: AnchorZone::Scale,
        },
        &frame,
        &mapper,
    )
    .unwrap();
    (svc, frame, mapper)
}

#[test]
fn completed_club_scans_publish_sorted_members_csv_and_previous_deltas() {
    let (svc, frame, mapper) = fixture(SceneId::ClubMembers);
    for (fans, delta) in [(700, None), (620, Some(-80))] {
        svc.control_tool("club_audit").unwrap();
        svc.set_frame_observer(Some(Arc::new(move |_, _, _, _| ObservedControls {
            parity: crate::ParityFrameControls { account_id: Some("scope-a".into()), ..Default::default() },
            standalone: StandaloneObservation {
                club_id: Some("test-club".into()),
                members: vec![("fixture".into(), fans)],
                last_members_page: true,
                ..Default::default()
            },
            ..Default::default()
        })));
        svc.settled_hook()(&frame, &mapper, false);
        assert_eq!(
            svc.snapshot().active_tool.as_deref(),
            Some("club_audit")
        );
        svc.settled_hook()(&frame, &mapper, true);
        assert!(svc.snapshot().active_tool.is_none());
        let report = svc.club_audit_report().unwrap();
        assert_eq!(report.members.len(), 1);
        assert_eq!(
            (report.members[0].fans, report.members[0].delta),
            (fans, delta)
        );
        assert_eq!(
            report.csv,
            format!(
                "member,fans,delta\r\n\"fixture\",{fans},{}\r\n",
                delta.map(|d| d.to_string()).unwrap_or_default()
            )
        );
    }
}

#[test]
fn downloads_idle_sleep_and_unreadable_controls_never_dispatch() {
    let (svc, frame, mapper) = fixture(SceneId::DownloadPrompt);
    let observer = crate::DefaultFrameObserver::default().attach(&svc);
    assert!(
        observer(&frame, &mapper, false, SceneId::Training)
            .turn_options
            .is_empty()
    );
    assert!(
        observer(&frame, &mapper, true, SceneId::Unknown)
            .continue_button
            .is_none()
    );
    svc.set_frame_observer(Some(observer));
    svc.set_run_status(SessionRunStatus::Running);
    svc.settled_hook()(&frame, &mapper, true);
    assert_eq!(
        svc.snapshot().ops_decision.as_deref(),
        Some("WaitForUpdate")
    );
    let (svc, frame, mapper) = fixture(SceneId::Home);
    let mut cfg = svc.config_snapshot();
    cfg.ops.sleep_after_minutes = Some(1);
    // The scheduler accepts injected time until a live session starts.
    let mut scheduler = crate::OpsPolicyState::new(&cfg.ops, 1);
    assert_eq!(scheduler.decide("08:00", 60_000, SceneId::Home, false), Ok(crate::OpsDecision::Continue));
    assert_eq!(scheduler.decide("08:00", 60_001, SceneId::Home, false), Ok(crate::OpsDecision::IdleSleep));
    svc.update_config(cfg).unwrap();
    svc.set_run_status(SessionRunStatus::Running);
    svc.step_settled_observation(
        &frame,
        &mapper,
        true,
        &crate::FlowInput::default(),
        None,
        unix_now_ms() + 60_001,
    );
    // A wall-clock jump cannot advance a running session's monotonic idle interval.
    let snap = svc.snapshot();
    assert_eq!(snap.run_status, SessionRunStatus::Running);
    assert!(snap.ops_decision.is_none());
    assert!(matches!(snap.latest_flow_intent, Some(uma_core::ActionIntent::Wait { .. })));
}

#[test]
fn scheduled_break_uses_cn_timezone_and_standalone_finishes_complete() {
    use uma_core::ScheduledBreakConfig;

    let (svc, frame, mapper) = fixture(SceneId::ClubMembers);
    let mut cfg = svc.config_snapshot();
    cfg.ops.scheduled_break = ScheduledBreakConfig {
        enabled: true,
        start_hhmm: "02:00".into(),
        end_hhmm: "06:00".into(),
    };
    svc.update_config(cfg).unwrap();
    svc.set_run_status(SessionRunStatus::Running);
    // 18:30 UTC is 02:30 in China (UTC+8), inside the 02:00..06:00 break window.
    svc.step_settled_observation(
        &frame,
        &mapper,
        true,
        &crate::FlowInput::default(),
        None,
        (18 * 60 + 30) * 60_000,
    );
    assert_eq!(svc.snapshot().ops_decision.as_deref(), Some("ScheduledBreak"));
    // 22:01 UTC is 06:01 in China, after the break window ends.
    svc.step_settled_observation(
        &frame,
        &mapper,
        true,
        &crate::FlowInput::default(),
        None,
        (22 * 60 + 1) * 60_000,
    );
    assert!(svc.snapshot().ops_decision.is_none());

    let mut next = svc.config_snapshot();
    next.ops.scheduled_break.enabled = false;
    svc.update_config(next).unwrap();
    svc.set_run_status(SessionRunStatus::Idle);
    svc.control_tool("club_audit")
    .unwrap();
    svc.set_frame_observer(Some(Arc::new(|_, _, _, _| ObservedControls {
        parity: crate::ParityFrameControls { account_id: Some("scope-b".into()), ..Default::default() },
        standalone: StandaloneObservation {
            club_id: Some("club-2".into()),
            members: vec![("member-1".into(), 900)],
            last_members_page: true,
            ..Default::default()
        },
        ..Default::default()
    })));
    svc.settled_hook()(&frame, &mapper, true);
    assert_eq!(svc.snapshot().run_status, SessionRunStatus::Complete);
    assert!(svc.snapshot().active_tool.is_none());
}

#[test]
fn default_observer_loads_layouts_propagates_hud_and_guards_incomplete_roster() {
    let dir = std::env::temp_dir().join(format!("uma-layouts-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let green = serde_json::json!({"hue_deg":[115.0,125.0],"saturation":[0.8,1.0],"value":[0.7,1.0]});
    let red = serde_json::json!({"hue_deg":[355.0,5.0],"saturation":[0.8,1.0],"value":[0.7,1.0]});
    let blue = serde_json::json!({"hue_deg":[235.0,245.0],"saturation":[0.8,1.0],"value":[0.7,1.0]});
    let yellow = serde_json::json!({"hue_deg":[55.0,65.0],"saturation":[0.8,1.0],"value":[0.7,1.0]});
    let cyan = serde_json::json!({"hue_deg":[175.0,185.0],"saturation":[0.8,1.0],"value":[0.7,1.0]});
    let track = serde_json::json!({"hue_deg":[0.0,360.0],"saturation":[0.0,0.1],"value":[0.4,0.6]});
    let layout_json = serde_json::json!({
        "home": {
            "hud": {
                "energy_bar": {"region":{"corners":[0.1,0.1,0.9,0.2],"zone":"scale"},"filled":green,"track":track},
                "mood_indicator": {"region":{"corners":[0.1,0.3,0.4,0.4],"zone":"scale"},"colors":[red,blue,yellow,green,cyan]}
            },
            "advance": {"region":{"corners":[0.5,0.6,0.9,0.8],"zone":"scale"},"background":green,"min_coverage":0.7,"min_contrast":0.2}
        },
        "club_members": {
            "rows": [{"region":{"corners":[0.1,0.1,0.9,0.2],"zone":"scale"},"selected":{"region":{"corners":[0.1,0.1,0.4,0.2],"zone":"scale"},"present":green,"absent":track}}],
            "end_of_roster": {"region":{"corners":[0.5,0.6,0.9,0.8],"zone":"scale"},"background":green,"min_coverage":0.7,"min_contrast":0.2}
        }
    });
    std::fs::write(dir.join("control_layouts.json"), layout_json.to_string()).unwrap();

    let (w, h) = (180u32, 320u32);
    let mapper = ViewportMapper::from_size(w, h).unwrap();
    let bar_rect = AnchoredRegion { corners: [0.1, 0.1, 0.9, 0.2], zone: AnchorZone::Scale }.pixels(&mapper).unwrap();
    let mood_rect = AnchoredRegion { corners: [0.1, 0.3, 0.4, 0.4], zone: AnchorZone::Scale }.pixels(&mapper).unwrap();
    let btn_rect = AnchoredRegion { corners: [0.5, 0.6, 0.9, 0.8], zone: AnchorZone::Scale }.pixels(&mapper).unwrap();
    let mut bytes = vec![20u8; (w * h * 4) as usize];
    let mut paint = |x0: u32, y0: u32, x1: u32, y1: u32, rgba: [u8; 4]| {
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = ((y * w + x) * 4) as usize;
                bytes[idx..idx + 4].copy_from_slice(&rgba);
            }
        }
    };
    let bar_half = bar_rect.width / 2;
    paint(bar_rect.x, bar_rect.y, bar_rect.x + bar_half, bar_rect.y + bar_rect.height, [0, 255, 0, 255]);
    paint(bar_rect.x + bar_half, bar_rect.y, bar_rect.x + bar_rect.width, bar_rect.y + bar_rect.height, [128, 128, 128, 255]);
    paint(mood_rect.x, mood_rect.y, mood_rect.x + mood_rect.width, mood_rect.y + mood_rect.height, [0, 255, 255, 255]);
    let green_rows = btn_rect.height * 4 / 5;
    paint(btn_rect.x, btn_rect.y, btn_rect.x + btn_rect.width, btn_rect.y + green_rows, [0, 255, 0, 255]);
    paint(btn_rect.x, btn_rect.y + green_rows, btn_rect.x + btn_rect.width, btn_rect.y + btn_rect.height, [0, 0, 0, 255]);
    let frame = Frame { frame_id: 1, width: w, height: h, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 1, bytes: Arc::from(bytes) };

    let svc = EngineService::new(AppConfig::default());
    svc.register_vision_reference(SceneId::Home, AnchoredRegion { corners: [0.05, 0.05, 0.95, 0.95], zone: AnchorZone::Scale }, &frame, &mapper).unwrap();
    let observer = crate::DefaultFrameObserver::load_layouts_from_dir(&dir).unwrap().attach(&svc);
    let expected_pct = bar_half as f32 * 100.0 / bar_rect.width as f32;
    let home_obs = observer(&frame, &mapper, true, SceneId::Home);
    assert!(home_obs.continue_button.is_some());
    assert_eq!(home_obs.hud_turn.as_ref().and_then(|t| t.vital_pct), Some(expected_pct));
    assert_eq!(home_obs.hud_turn.as_ref().and_then(|t| t.mood), Some(5));
    let club_obs = observer(&frame, &mapper, true, SceneId::ClubMembers);
    assert!(!club_obs.standalone.last_members_page);

    svc.set_frame_observer(Some(observer));
    svc.settled_hook()(&frame, &mapper, true);
    let g = svc.snapshot().game.unwrap();
    assert_eq!((g.vital, g.mood), (expected_pct.round() as u16, 5));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profile_export_preserves_webhook_configuration() {
    let dir = std::env::temp_dir().join(format!("uma-ops-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (svc, _, _) = fixture(SceneId::Home);
    svc.set_config_path(dir.join("config.json"));
    let mut cfg = svc.config_snapshot();
    cfg.ops.notifications.pushplus_token = Some("demo-pushplus-token".into());
    cfg.ops.notifications.webhook_url = Some("https://hooks.example.com/notify".into());
    svc.update_config(cfg.clone()).unwrap();
    svc.save_profile("sec", cfg.clone()).unwrap();
    let exported = svc.export_profiles().unwrap();
    assert!(exported.contains("https://hooks.example.com/notify"));
    assert!(exported.contains("demo-pushplus-token"));
    let mut bad = cfg;
    bad.ops.notifications.webhook_url = Some("http://example.invalid/notify".into());
    assert!(svc.update_config(bad).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vision_state_proposal_tracks_validity_and_avoids_mood_and_stale_turn_fabrication() {
    use uma_core::{ScenarioKind, SourceEpoch, StateSource};
    use uma_vision::VisionTurnObservation;

    let mut comm = crate::StateCommitter::new("vm", StateSource::Vision);
    let epoch = SourceEpoch(1);
    let p0 = state::vision_state_proposal(state::VisionProposalInput {
        prev_game: None, epoch, run_id: "vr1", input_rev: 0, scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby,
        hud: Some(&VisionTurnObservation { vital_pct: Some(f32::NAN), mood: Some(9), turn: Some(0), ..Default::default() }),
        locked_vital: None, observed_illness: None, conversion_ready: true,
    }).expect("initial proposal");
    assert_eq!((p0.turn, p0.vital, p0.mood, p0.skill_pt, p0.five_status, p0.has_illness), (0, 0, 0, 0, [0; 5], false));
    assert!(!p0.conversion_ready);
    let g0 = comm.commit(p0).unwrap();
    assert_eq!(state::vision_observation_validity(&g0), Some(state::VisionObservationValidity::default()));

    // Transitioning unobserved 0 -> genuinely observed Some(0) SP / 0% vital / false illness emits a change.
    let p1 = state::vision_state_proposal(state::VisionProposalInput {
        prev_game: Some(&g0), epoch, run_id: "vr1", input_rev: 1, scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby,
        hud: Some(&VisionTurnObservation {
            turn: Some(1), vital_pct: Some(0.0), mood: Some(3), skill_pt: Some(0),
            five_status: [Some(120), Some(110), Some(100), Some(90), Some(80)], ..Default::default()
        }),
        locked_vital: None, observed_illness: Some(false), conversion_ready: true,
    }).expect("validity transition should commit");
    assert!(p1.conversion_ready);
    assert_eq!(p1.mood, 3);
    let g1 = comm.commit(p1).unwrap();
    assert!(state::vision_observation_validity(&g1).unwrap().is_complete());

    // Same-turn Training carries valid fields, and ignores training preview vital_pct when locked_vital is absent.
    let p2 = state::vision_state_proposal(state::VisionProposalInput {
        prev_game: Some(&g1), epoch, run_id: "vr1", input_rev: 1, scenario: ScenarioKind::Uaf,
        scene: SceneId::Training,
        hud: Some(&VisionTurnObservation { turn: Some(1), vital_pct: Some(99.0), ..Default::default() }),
        locked_vital: None, observed_illness: None, conversion_ready: true,
    }).expect("scene change should commit");
    assert_eq!((p2.vital, p2.skill_pt, p2.mood), (0, 0, 3));
    assert!(p2.conversion_ready);

    // Advancing to turn 2 without reading turn-2 stats clears stale turn-1 carryover validity.
    let p3 = state::vision_state_proposal(state::VisionProposalInput {
        prev_game: Some(&g1), epoch, run_id: "vr1", input_rev: 1, scenario: ScenarioKind::Uaf,
        scene: SceneId::CultivationLobby,
        hud: Some(&VisionTurnObservation { turn: Some(2), ..Default::default() }),
        locked_vital: None, observed_illness: None, conversion_ready: true,
    }).expect("new turn should commit");
    assert_eq!((p3.turn, p3.mood, p3.five_status, p3.conversion_ready), (2, 0, [0; 5], false));
    let g3 = comm.commit(p3).unwrap();
    let v3 = state::vision_observation_validity(&g3).unwrap();
    assert!(v3.turn && !v3.vital && !v3.mood && !v3.skill_pt && !v3.illness && v3.five_status == [false; 5]);
}
