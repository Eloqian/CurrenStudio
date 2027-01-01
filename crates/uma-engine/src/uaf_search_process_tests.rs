use super::*;
use uma_brain::UafSearchMeta;
use uma_core::UafSearchProfile;

const READY: &str = r#"{"device":"cpu","interface_version":1,"model_sha256":"AB","profile":"full","revision":"r82","schema":"uaf_nn_v2.1","status":"ready","threads":2}"#;

#[test]
fn only_the_expected_program_and_network_are_accepted() {
    for (own, other) in [("r82", "r83"), ("r83", "r82")] {
        let line = READY.replace("r82", own);
        check_ready(&line, "ab", own, "full").unwrap();
        assert_eq!(check_ready(&line, "cd", own, "full").unwrap_err(), "uaf_search_other_network");
        assert_eq!(check_ready(&line, "ab", own, "fast").unwrap_err(), "uaf_search_other_profile: full");
        assert_eq!(check_ready(&line, "ab", other, "full").unwrap_err(), format!("uaf_search_version: {own} 1 uaf_nn_v2.1"));
        for (from, to) in [("version\":1", "version\":2"), ("v2.1", "v3"), ("ready", "busy")] {
            assert!(check_ready(&line.replace(from, to), "ab", own, "full").unwrap_err().starts_with("uaf_search_version"));
        }
    }
}

#[test]
fn only_a_complete_answer_to_this_question_gives_an_action() {
    let ok = r#"{"action":33,"elapsed_ms":8771,"id":"a","input_rev":0,"prior":3,"rollouts":7168,"status":"ok","turn0":0}"#;
    assert_eq!(parse_reply(ok, "a"), Ok(Some(UafSearchReply { forecast: None, action: 33, behind: Vec::new(), race_loss: None, rollouts: 7168, elapsed_ms: 8771 })));
    assert_eq!(parse_reply(ok, "b").unwrap_err(), "uaf_search_other_question");
    assert_eq!(parse_reply(r#"{"id":"a","status":"timeout","elapsed_ms":20000}"#, "a"), Ok(None));
    assert_eq!(parse_reply(r#"{"id":"a","status":"missing","missing":["heat","vital"]}"#, "a").unwrap_err(),
        "uaf_input_incomplete:heat,vital");
    assert_eq!(parse_reply(r#"{"id":"a","status":"invalid","error":"seed"}"#, "a").unwrap_err(), "uaf_search_invalid: seed");
    assert!(parse_reply(r#"{"id":"a","status":"ok"}"#, "a").is_err());
}

#[test]
fn a_forecast_uses_the_last_common_round_and_keeps_negative_gains() {
    let line = r#"{"action":50,"elapsed_ms":4,"id":"a","prior":51,"rollouts":9,"status":"ok","stages":[
        {"ids":[51,50,1],"forecast":[22,24,23],"rank_score":[95,100,80]},
        {"ids":[50,51],"forecast":[27,26],"rank_score":[100,96]}]}"#;
    let reply = parse_reply(line, "a").unwrap().unwrap();
    let forecast = reply.forecast.unwrap();
    assert_eq!(forecast.baseline, 26.);
    assert_eq!(forecast.gains.iter().map(|(a, gain)| (a.to_index().unwrap(), *gain)).collect::<Vec<_>>(),
        [(50, 4.), (51, 0.), (1, -15.)]);
    let short = parse_reply(&line.replace("[27,26]", "[27]"), "a").unwrap().unwrap();
    assert!(short.forecast.is_none());
    assert_eq!(short.behind, reply.behind);
    assert_eq!(short.action, reply.action);
}

/// 26 December, turn 30, as the program answered: rest against the outing.
#[test]
fn every_action_is_compared_in_the_last_round_it_reached() {
    let line = r#"{"action":50,"elapsed_ms":4047,"id":"a","prior":51,"rollouts":9,"status":"ok","stages":[
        {"n":128,"ids":[51,50,1],"value":[1.0,2.0,3.0],"rank_score":[95.0,100.0,-39.0]},
        {"n":2048,"ids":[50,51],"value":[1.0,2.0],"rank_score":[100.0,96.0]}]}"#;
    assert_eq!(parse_reply(line, "a").unwrap().unwrap().behind, [(50, 0.), (51, 4.), (1, 139.)]);
}

#[test]
#[cfg(windows)]
fn a_program_that_ends_at_once_is_reported() {
    let root = std::env::var_os("SystemRoot").expect("SystemRoot");
    let other = Path::new(&root).join("System32/where.exe");
    assert_eq!(UafSearchProcess::start(&other, "ab", "r82", UafSearchProfile::Full.into()).unwrap_err(), "uaf_search_exited");
    assert!(UafSearchProcess::start(Path::new("no-such-program.exe"), "ab", "r82", UafSearchProfile::Full.into()).unwrap_err().starts_with("uaf_search_start"));
}

fn test_process() -> (UafSearchProcess, Receiver<Event>) {
    let (events, inbox) = channel();
    let state = Mutex::new(SearchState { settings: UafSearchProfile::Fast.into(), asked: None });
    (UafSearchProcess { revision: "r83", events, state }, inbox)
}

fn request(turn: f32) -> UafSearchRequest {
    UafSearchRequest { race: false, features: vec![turn], meta: UafSearchMeta {
        uma_id: 1, support_ids: Vec::new(), skill_pt: 0, comp_color_wins: Vec::new(), repeat_pairs: Vec::new(), missing: Vec::new(),
    } }
}

/// 25 December: one refused board was sent nine times, always with the same answer.
#[test]
fn a_refused_board_is_not_sent_again_and_a_missing_answer_is() {
    for (reason, sent) in [("uaf_search_invalid: stats/caps", 1), ("uaf_search_no_answer", 2)] {
        let (search, inbox) = test_process();
        let mut asked = 0;
        let mut poll = |turn| {
            let known = search.poll(&request(turn));
            for event in inbox.try_iter() {
                if let Event::Ask(job) = event {
                    asked += 1;
                    let _ = job.answer.send(Err(reason.to_owned()));
                }
            }
            known
        };
        assert_eq!((poll(1.), poll(1.)), (None, Some(Err(reason.to_owned()))));
        for _ in 0..2 { poll(1.); }
        assert_eq!(asked, sent, "{reason}");
    }
}

#[test]
fn a_profile_change_discards_pending_unread_and_cached_answers() {
    let request = request(1.);
    let answer = Ok(UafSearchReply { forecast: None, action: 50, behind: vec![], race_loss: None, rollouts: 1, elapsed_ms: 1 });
    for (sent, read) in [(false, false), (true, false), (true, true)] {
        let (search, inbox) = test_process();
        assert_eq!(search.poll(&request), None);
        let Event::Ask(old) = inbox.try_recv().unwrap() else { panic!() };
        if sent { old.answer.send(answer.clone()).unwrap(); }
        if read { assert_eq!(search.poll(&request), Some(answer.clone())); }
        let full = UafSearchProfile::Full.into();
        search.set_search(full);
        if !sent { let _ = old.answer.send(answer.clone()); }
        assert_eq!(search.poll(&request), None);
        assert!(matches!(inbox.try_recv(), Ok(Event::Settings(s)) if s == full));
        let Event::Ask(new) = inbox.try_recv().unwrap() else { panic!() };
        search.set_search(full);
        new.answer.send(answer.clone()).unwrap();
        assert_eq!(search.poll(&request), Some(answer.clone()));
        search.set_search(full);
        assert_eq!(search.poll(&request), Some(answer.clone()));
        assert!(inbox.try_recv().is_err());
        search.set_search(UafSearchSettings { threads: 1, ..full });
        assert_eq!(search.poll(&request), None);
    }
}

fn wait(search: &UafSearchProcess, request: &UafSearchRequest) -> Answer {
    loop {
        if let Some(answer) = search.poll(request) {
            return answer;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires CURREN_UAF_SEARCH_DIR with the program and example.jsonl"]
fn the_real_program_answers_repeats_and_drops_a_replaced_question() {
    let dir = PathBuf::from(std::env::var_os("CURREN_UAF_SEARCH_DIR").expect("CURREN_UAF_SEARCH_DIR"));
    let network = dir.join(crate::UAF_MODEL_FILENAME);
    let (own, other) = ("r9", "r82");
    let network = crate::sha256_file(&network).unwrap();
    let start = |revision, settings| UafSearchProcess::start(&dir.join("uaf-search.exe"), &network, revision, settings);
    let fast = UafSearchSettings::from(UafSearchProfile::Fast);
    assert!(start(own, UafSearchSettings { threads: 0, ..fast }).is_err());
    assert_eq!(start(other, fast).unwrap_err(), format!("uaf_search_version: {own} 1 uaf_nn_v2.1"));
    let search = start(own, fast).unwrap();
    assert_eq!(search.revision(), own);
    let text = std::fs::read_to_string(dir.join("example.jsonl")).unwrap();
    let requests: Vec<UafSearchRequest> = text.lines().take(3).map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let list = |key: &str| serde_json::from_value(v["meta"][key].clone()).unwrap();
        UafSearchRequest {
            race: false,
            features: serde_json::from_value(v["features"].clone()).unwrap(),
            meta: UafSearchMeta {
                uma_id: v["meta"]["uma_id"].as_u64().unwrap() as u32,
                support_ids: list("support_ids"), skill_pt: v["meta"]["skill_pt"].as_u64().unwrap() as u32,
                comp_color_wins: serde_json::from_value(v["meta"]["comp_color_wins"].clone()).unwrap(),
                repeat_pairs: serde_json::from_value(v["meta"]["repeat_pairs"].clone()).unwrap(),
                missing: Vec::new(),
            },
        }
    }).collect();
    let first = wait(&search, &requests[1]).unwrap();
    assert!(first.rollouts > 0);
    // The board changes while the search works: only the new question is answered.
    assert!(search.poll(&requests[0]).is_none());
    let begin = Instant::now();
    let next = wait(&search, &requests[1]).unwrap();
    assert_eq!((next.action, next.rollouts), (first.action, first.rollouts));
    assert!(begin.elapsed() < REPLY_LIMIT);
    let mut bad = requests[2].clone();
    bad.features[1078] = 0.0; // vital unread
    assert_eq!(wait(&search, &bad).unwrap_err(), "uaf_input_incomplete:vital");
    wait(&search, &requests[2]).unwrap();
    // The player changes the depth, once between two questions and once during one.
    search.set_search(UafSearchProfile::Full.into());
    let deeper = wait(&search, &requests[1]).unwrap();
    assert!(deeper.rollouts > first.rollouts, "{deeper:?} {first:?}");
    // Threads only change how long it takes.
    let full = UafSearchSettings::from(UafSearchProfile::Full);
    search.set_search(UafSearchSettings { threads: 1, ..full });
    let slow = wait(&search, &requests[1]).unwrap();
    assert_eq!((slow.action, slow.rollouts, &slow.behind), (deeper.action, deeper.rollouts, &deeper.behind));
    search.set_search(full);
    assert!(deeper.behind.len() > 1 && deeper.behind.contains(&(deeper.action, 0.)), "{deeper:?}");
    // The race is an extra number. The choice stays what it was.
    let raced = wait(&search, &UafSearchRequest { race: true, ..requests[2].clone() }).unwrap();
    let plain = wait(&search, &requests[2]).unwrap();
    assert_eq!((raced.action, &raced.behind, plain.race_loss), (plain.action, &plain.behind, None));
    assert!(raced.race_loss.is_some_and(f64::is_finite), "{raced:?}");
    assert!(search.poll(&requests[1]).is_none());
    search.set_search(UafSearchProfile::Fast.into());
    wait(&search, &requests[2]).unwrap();
    assert_eq!(wait(&search, &requests[1]).unwrap().rollouts, first.rollouts);
}
