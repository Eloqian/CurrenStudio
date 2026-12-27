use super::{OpsDecision::*, post_run::*, *};
use uma_core::{InputLease, PeriodicBreakConfig};

fn window(start: &str, end: &str) -> ScheduledBreakConfig {
    ScheduledBreakConfig {
        enabled: true,
        start_hhmm: start.into(),
        end_hhmm: end.into(),
    }
}

#[test]
fn half_open_breaks() {
    for start in ["05:00", "22:00"] {
        let interval = window(start, "06:00");
        assert_eq!(in_scheduled_break(&interval, start), Ok(true));
        assert_eq!(in_scheduled_break(&interval, "05:59"), Ok(true));
        assert_eq!(in_scheduled_break(&interval, "06:00"), Ok(false));
        assert_eq!(in_scheduled_break(&interval, "06:01"), Ok(false));
        assert_eq!(in_scheduled_break(&interval, "04:59"), Ok(start == "22:00"));
    }
    assert_eq!(
        in_scheduled_break(&window("22:00", "06:00"), "21:59"),
        Ok(false)
    );
    assert_eq!(validate_ops_config(&OpsConfig::default()), Ok(()));
    for start in ["", "6:00", "24:00", "22:60", "06:00"] {
        let cfg = OpsConfig {
            scheduled_break: window(start, "06:00"),
            ..Default::default()
        };
        assert!(validate_ops_config(&cfg).is_err());
    }
}

#[test]
fn fresh_work_intervals() {
    let mut cfg = OpsConfig {
        periodic_break: PeriodicBreakConfig {
            enabled: true,
            run_minutes: 60,
            rest_minutes: 15,
        },
        sleep_after_minutes: Some(5),
        scheduled_break: window("22:00", "06:00"),
        ..Default::default()
    };
    let mut ops = OpsPolicyState::new(&cfg, 0);
    let home = SceneId::Home;
    let minute = 60_000;
    ops.note_activity(59 * minute);
    assert_eq!(ops.decide("11:59", 59 * minute, home, false), Ok(Continue));
    assert_eq!(
        ops.decide("12:00", 60 * minute, home, false),
        Ok(ScheduledBreak)
    );
    assert_eq!(ops.decide("12:15", 75 * minute, home, false), Ok(Continue));
    assert_eq!(ops.decide("12:20", 80 * minute, home, false), Ok(IdleSleep));
    assert_eq!(
        ops.decide("21:59", 135 * minute, home, false),
        Ok(ScheduledBreak)
    );
    assert_eq!(
        ops.decide("22:00", 136 * minute, home, false),
        Ok(ScheduledBreak)
    );
    assert_eq!(ops.decide("06:00", 616 * minute, home, false), Ok(Continue));
    assert_eq!(
        ops.decide("06:05", 621 * minute, home, false),
        Ok(IdleSleep)
    );
    ops.start_work();
    assert_eq!(ops.decide("11:00", u64::MAX, home, false), Ok(Continue));
    ops.note_activity(0);
    assert_eq!(ops.decide("09:00", 0, home, false), Ok(Continue));
    cfg.periodic_break.rest_minutes = 0;
    assert!(validate_ops_config(&cfg).is_err());
    cfg.periodic_break = Default::default();
    cfg.sleep_after_minutes = Some(0);
    assert!(validate_ops_config(&cfg).is_err());
}


#[test]
fn acknowledged_retry() {
    let cfg = OpsConfig {

        ..Default::default()
    };
    let mut ops = OpsPolicyState::new(&cfg, 0);
    let error = SceneId::ConnectionError;
    assert_eq!(ops.decide("12:00", 0, error, false), Ok(Relogin));
    // Re-observing an unissued proposal never consumes an attempt.
    for _ in 0..5 {
        assert_eq!(ops.decide("12:00", 1, error, false), Ok(Relogin));
    }
    for (ms, backoff) in [(1, 1000), (1001, 2000), (3001, 4000)] {
        ops.note_network_dispatched(ms);
        assert_eq!(
            ops.decide("12:00", ms, SceneId::Unknown, false),
            Ok(WaitForGame)
        );
        assert_eq!(ops.decide("12:00", ms + 1, error, false), Ok(WaitForGame));
        assert_eq!(
            ops.decide_notice("12:00", ms + 2, OpsNotice::Loading, false, false),
            Ok(WaitForGame)
        );
        if ms < 3001 {
            assert_eq!(
                ops.decide("12:00", ms + 3, error, false),
                Ok(ReloginCooldown {
                    remaining_ms: backoff - 3
                })
            );
            assert_eq!(ops.decide("12:00", ms + backoff, error, false), Ok(Relogin));
        }
    }
    assert_eq!(ops.decide("12:00", 8000, error, false), Ok(Relogin));
    assert_eq!(
        ops.decide("12:00", 9199, SceneId::Home, false),
        Ok(WaitForGame)
    );
    assert_eq!(
        ops.decide("12:00", 9200, SceneId::Home, false),
        Ok(Continue)
    );
    assert_eq!(ops.decide("12:00", 9300, error, false), Ok(Relogin));
}

#[test]
fn network_holds() {
    let mut ops = OpsPolicyState::new(&OpsConfig::default(), 0);
    let retry = OpsNotice::Retry { delay_secs: 2 };
    let mut decide = |ms, notice, pending| ops.decide_notice("12:00", ms, notice, false, pending);
    assert!(decide(0, OpsNotice::ReturnToTitle, true).is_err());
    // A pending payment does not hold back the dialog's own retry.
    assert_eq!(
        decide(1, retry, true),
        Ok(ReloginCooldown { remaining_ms: 2000 })
    );
    assert_eq!(decide(2001, retry, false), Ok(Relogin));
    assert_eq!(
        decide(2002, OpsNotice::ReturnToTitle, false),
        Ok(ReturnToTitle)
    );
    assert_eq!(
        decide(2003, OpsNotice::Takeover, false),
        Ok(AccountTakeoverPaused)
    );
    assert_eq!(decide(2004, OpsNotice::Update, false), Ok(WaitForUpdate));
    assert!(decide(2005, OpsNotice::Credential, false).is_err());
    assert!(decide(2006, OpsNotice::Held(MAINTENANCE), false).is_err());
}

#[test]
fn a_long_outage_restarts_only_when_nothing_is_open() {
    let limit = 30 * 60_000;
    let retry = OpsNotice::Retry { delay_secs: 0 };
    for (auto, pending, expected) in [
        (true, false, Ok(RelaunchGame)),
        (true, true, Err("network recovery timed out")),
        (false, false, Err("network recovery timed out")),
    ] {
        let mut ops = OpsPolicyState::new(&OpsConfig { auto_relaunch_game: auto, ..Default::default() }, 0);
        let mut decide = |ms, notice| ops.decide_notice("12:00", ms, notice, false, pending);
        assert_eq!(decide(0, retry), Ok(Relogin));
        // The title opens without the server. Only the dialog tells that the line is still down.
        assert_eq!(decide(limit - 1, OpsNotice::Starting), Ok(Continue));
        assert_eq!(decide(limit, OpsNotice::Unknown), Ok(Continue));
        assert_eq!(decide(limit, retry), expected);
        ops.note_relaunched();
        assert_eq!(ops.decide_notice("12:00", limit + 1, retry, false, pending), Ok(Relogin));
    }
    // Neither is a break, in which nothing is tried.
    let mut ops = OpsPolicyState::new(&OpsConfig { scheduled_break: window("13:00", "14:00"), ..Default::default() }, 0);
    for (hhmm, ms, expected) in [("12:59", 0, Relogin), ("13:00", 60_000, ScheduledBreak), ("14:00", 3_660_000, Relogin)] {
        assert_eq!(ops.decide_notice(hhmm, ms, retry, false, false), Ok(expected), "{hhmm}");
    }
    // A configured first pause is not part of the outage.
    let mut ops = OpsPolicyState::new(&OpsConfig::default(), 0);
    let slow = OpsNotice::Retry { delay_secs: 3_600 };
    assert_eq!(ops.decide_notice("12:00", 0, slow, false, false), Ok(ReloginCooldown { remaining_ms: 3_600_000 }));
    assert_eq!(ops.decide_notice("12:00", 3_600_000, slow, false, false), Ok(Relogin));
}

#[test]
fn stalled_loading() {
    let cfg = OpsConfig {
        auto_relaunch_game: true,
        ..Default::default()
    };
    let no_restart = OpsConfig { auto_relaunch_game: false, ..Default::default() };
    let mut ops = OpsPolicyState::new(&no_restart, 0);
    assert!(ops.decide("08:00", 5, SceneId::Unknown, true).is_err());
    ops.update_config(&cfg);
    assert!(
        ops.decide_notice("08:00", 6, OpsNotice::Loading, true, true)
            .is_err()
    );
    assert_eq!(
        ops.decide_notice("08:00", 7, OpsNotice::Loading, true, false),
        Ok(RelaunchGame)
    );
}

fn boundary() -> RunBoundary<'static> {
    RunBoundary {
        receipt_pending: false,
        committed: None,
        target_reached: false,
        batch_complete: false,
        unix_ms: 10,
        lease: InputLease::Auto,
        verified_app: None,
    }
}

#[test]
fn terminal_once() {
    use PostRunDecision::*;
    use StopReason::*;
    use TerminalAction::*;
    let mut policy = PostRunPolicy {
        stop_at_unix_ms: Some(10),
        ..Default::default()
    };
    let mut state = PostRunState::default();
    let mut edge = RunBoundary {
        target_reached: true,
        receipt_pending: true,
        ..boundary()
    };
    assert_eq!(state.decide(&policy, &edge), WaitForReceipt);
    edge.receipt_pending = false;
    assert_eq!(state.decide(&policy, &edge), Finish(Target, KeepOpen));
    assert_eq!(state.decide(&policy, &edge), AlreadyFinished);
    policy.action = Idle;
    edge.target_reached = false;
    assert_eq!(
        PostRunState::default().decide(&policy, &edge),
        Finish(Time, Idle)
    );
    policy.action = CloseApp;
    assert_eq!(
        PostRunState::default().decide(&policy, &edge),
        Finish(CloseUnauthorized, Pause)
    );
    let app = VerifiedApp {
        instance_index: 1,
        package: "test.client",
        clone_index: 3,
    };
    edge.verified_app = Some(app);
    assert_eq!(
        PostRunState::default().decide(&policy, &edge),
        Close(Time, app)
    );
    edge.lease = InputLease::HudReadOnly;
    assert_eq!(
        PostRunState::default().decide(&policy, &edge),
        Finish(CloseUnauthorized, Pause)
    );
}

#[test]
fn committed_outcomes() {
    use PostRunDecision::{Continue, Finish};
    use StopReason::*;
    use TerminalAction::*;
    let policy = PostRunPolicy {
        max_consecutive_errors: std::num::NonZeroU32::new(2),
        ..Default::default()
    };
    let mut edge = boundary();
    let mut state = PostRunState::default();
    for event in [(1, false), (1, false), (2, true), (3, false)] {
        edge.committed = Some(event);
        assert_eq!(state.decide(&policy, &edge), Continue);
    }
    edge.committed = Some((4, false));
    assert_eq!(state.decide(&policy, &edge), Finish(ErrorLimit, KeepOpen));
}

#[test]
fn a_maintenance_with_an_open_payment_needs_the_player_and_other_holds_always_do() {
    let mut ops = OpsPolicyState::new(&Default::default(), 0);
    let mut decide = |now, notice, pending| ops.decide_notice("12:00", now, notice, false, pending);
    assert_eq!(decide(0, OpsNotice::ServerDown, true), Err(MAINTENANCE));
    assert_eq!(decide(1_000, OpsNotice::ServerDown, false), Ok(WaitForServer));
    assert_eq!(decide(600_999, OpsNotice::ServerDown, false), Ok(WaitForServer));
    assert_eq!(decide(601_000, OpsNotice::ServerDown, false), Ok(ReturnToTitle));
    for reason in HELD_NOTICES {
        assert_eq!(decide(602_000, OpsNotice::Held(reason), false), Err(reason));
    }
}
