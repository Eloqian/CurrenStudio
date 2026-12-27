use uma_core::{ActionIntent, LegacyBlueStat, LegacyNativeFilterConfig, PrepConfig, SceneId};
use uma_engine::scenarios::*;

fn decide(
    state: &mut PrepDeckState,
    scene: SceneId,
    cfg: &PrepConfig,
    obs: &PrepObservation,
) -> ActionIntent {
    PrepFlow::decide_with_state(scene, cfg, obs, 0, &mut LegacyFilterState::default(), state)
}

fn assert_tap(intent: &ActionIntent, point: (i32, i32)) {
    assert!(
        matches!(intent, ActionIntent::Tap { x, y, .. } if (*x,*y) == point),
        "{intent:?}"
    );
}

fn waited(intent: ActionIntent) {
    assert!(matches!(intent, ActionIntent::Wait { .. }), "{intent:?}");
}

fn filter() -> LegacyNativeFilterConfig {
    LegacyNativeFilterConfig { reset_before_apply: false, blue_stats: vec![LegacyBlueStat::Speed], ..Default::default() }
}

/// The two parent cards. `None` is a slot with the plus.
fn summary(frame_id: u64, occupied: [bool; 2]) -> PrepObservation {
    let complete = occupied == [true; 2];
    PrepObservation {
        frame_id,
        run_id: Some("run".into()),
        legacy_summary: Some(LegacySummary {
            openers: [Some((1, 1)), Some((2, 1))],
            occupied,
            incomplete: !complete,
            recommend: (!complete).then_some((3, 1)),
        }),
        confirm_button: complete.then_some((4, 1)),
        ..Default::default()
    }
}

fn roster(frame_id: u64, list: LegacyList) -> PrepObservation {
    PrepObservation {
        frame_id,
        run_id: Some("run".into()),
        legacy_list: Some(list),
        legacy_tabs: [Some((11, 9)), Some((12, 9))],
        legacy_candidates: vec![(1, 2), (2, 2), (3, 2)],
        legacy_back: Some((9, 9)),
        guest_allowance: Some(3),
        ..Default::default()
    }
}

/// The parent page, picture by picture, with its filter already applied by hand.
struct Parents {
    cfg: PrepConfig,
    state: PrepDeckState,
    filter: LegacyFilterState,
}

impl Parents {
    fn new(own: bool, guest: bool) -> Self {
        let set = |on: bool| if on { filter() } else { Default::default() };
        let cfg = PrepConfig { legacy_self_filter: set(own), legacy_friend_filter: set(guest), ..Default::default() };
        Self { cfg, state: Default::default(), filter: Default::default() }
    }

    fn look(&mut self, obs: &PrepObservation) -> ActionIntent {
        let intent = PrepFlow::decide_with_state(SceneId::PrepLegacy, &self.cfg, obs, 0, &mut self.filter, &mut self.state);
        self.state.note_dispatched(obs.frame_id, &intent);
        intent
    }

    fn taps(&mut self, obs: &PrepObservation, point: (i32, i32)) {
        assert_tap(&self.look(obs), point);
    }

    /// The filter of a list is set through its own dialog, which other tests cover.
    fn filtered(&mut self, list: LegacyList) {
        let mut obs = roster(0, list);
        obs.legacy_filter_button = Some((8, 8));
        self.look(&obs);
        let toggle = LegacyToggleControl { checked: true, target: (0, 0) };
        let off = LegacyToggleControl { checked: false, target: (0, 0) };
        let mut modal = LegacyFilterModalObservation {
            active_list: Some(list), active_tab: Some(LegacyFilterTab::Filter),
            visible_section: Some(LegacyFilterSection::TopFactors), confirm_button: Some((8, 9)),
            ..Default::default()
        };
        modal.blue_stats = [Some(off); 5];
        modal.blue_stats[LegacyBlueStat::Speed.index()] = Some(toggle);
        modal.blue_stars = [Some(toggle), Some(off), Some(off)];
        modal.blue_include_ancestors = Some(off);
        for _ in 0..12 {
            if matches!(self.look(&PrepObservation { legacy_filter_modal: Some(modal.clone()), ..roster(0, list) }),
                ActionIntent::Tap { x: 8, y: 9, .. }) { return; }
        }
        panic!("the filter was not applied");
    }
}

#[test]
fn a_pair_the_game_accepts_is_kept_and_only_a_gap_is_filled_automatically() {
    let decide = |obs: &_| PrepFlow::decide(SceneId::PrepLegacy, &PrepConfig::default(), obs, 0);
    assert_tap(&decide(&summary(1, [true; 2])), (4, 1));
    assert_tap(&decide(&summary(1, [true, false])), (3, 1));
}

/// Two veterans of the same trainee look alike in the list. The frame around the tapped one decides.
#[test]
fn the_tapped_portrait_is_taken_once_the_game_frames_it() {
    let mut page = Parents::new(true, false);
    page.taps(&summary(1, [true; 2]), (1, 1));
    page.filtered(LegacyList::Own);
    let mut list = roster(2, LegacyList::Own);
    page.taps(&list, (1, 2));
    // Another portrait is still framed, then ours, but 决定 is not lit yet.
    for (frame, framed, decide) in [(3, Some(1), Some((5, 2))), (4, Some(0), None)] {
        (list.frame_id, list.legacy_highlight, list.legacy_decide) = (frame, framed, decide);
        waited(page.look(&list));
    }
    (list.frame_id, list.legacy_decide) = (5, Some((5, 2)));
    page.taps(&list, (5, 2));
    waited(page.look(&list));
    // The second parent stays as it is.
    page.taps(&summary(6, [true; 2]), (4, 1));
}

#[test]
fn without_a_borrow_left_the_second_parent_is_an_own_one_that_can_be_chosen() {
    let mut page = Parents::new(false, true);
    page.taps(&summary(1, [true, false]), (2, 1));
    let mut guests = roster(2, LegacyList::Friend);
    guests.guest_allowance = Some(0);
    page.taps(&guests, (11, 9));
    // The first veteran is the first parent already, and the game does not frame it again.
    let mut own = roster(3, LegacyList::Own);
    page.taps(&own, (1, 2));
    own.frame_id = 42;
    waited(page.look(&own));
    own.frame_id = 43;
    page.taps(&own, (2, 2));
    (own.frame_id, own.legacy_highlight, own.legacy_decide) = (44, Some(1), Some((5, 2)));
    page.taps(&own, (5, 2));
    page.taps(&summary(45, [true; 2]), (4, 1));
}

#[test]
fn without_a_borrow_left_a_filled_second_slot_is_left_as_it_is() {
    let mut page = Parents::new(false, true);
    page.taps(&summary(1, [true; 2]), (2, 1));
    let mut guests = roster(2, LegacyList::Friend);
    guests.guest_allowance = Some(0);
    page.taps(&guests, (9, 9));
    page.taps(&summary(3, [true; 2]), (4, 1));
}

#[test]
fn an_empty_guest_list_leads_to_the_own_one_and_an_empty_own_list_is_named() {
    let mut page = Parents::new(false, true);
    page.taps(&summary(1, [true, false]), (2, 1));
    page.filtered(LegacyList::Friend);
    let empty = |frame, list| PrepObservation { legacy_candidates: vec![], ..roster(frame, list) };
    // It can still load.
    for frame in [2, 41, 42] { waited(page.look(&empty(frame, LegacyList::Friend))); }
    page.taps(&empty(43, LegacyList::Friend), (11, 9));
    let intent = page.look(&empty(44, LegacyList::Own));
    assert!(matches!(&intent, ActionIntent::Stop { reason } if reason == "no own parent passes the filter"), "{intent:?}");
}

fn swipe() -> ListSwipe {
    ListSwipe {
        from: (5, 9),
        to: (5, 3),
        duration_ms: 300,
    }
}

/// A lost tap on the arrow is sent again. The common spacing of taps keeps two of them apart.
#[test]
fn the_carousel_is_turned_until_the_scenario_is_in_front() {
    let cfg = PrepConfig { event_difficulty_tier: 2, ..Default::default() };
    let mut obs = PrepObservation { scenario_arrow: Some((8, 3)), ..Default::default() };
    for _ in 0..9 {
        assert_tap(&PrepFlow::decide(SceneId::PrepScenario, &cfg, &obs, 0), (8, 3));
    }
    obs.scenario_button = Some((3, 4));
    assert_tap(&PrepFlow::decide(SceneId::PrepScenario, &cfg, &obs, 0), (3, 4));
}

#[test]
fn an_unread_deck_preset_is_looked_at_again() {
    let cfg = PrepConfig { deck_preset: Some(2), ..Default::default() };
    let mut obs = PrepObservation { confirm_button: Some((5, 6)), ..Default::default() };
    waited(PrepFlow::decide(SceneId::PrepDeck, &cfg, &obs, 0));
    obs.observed_deck_preset = Some(2);
    assert_tap(&PrepFlow::decide(SceneId::PrepDeck, &cfg, &obs, 0), (5, 6));
}

fn picker(id: u32) -> PrepObservation {
    PrepObservation {
        frame_id: 1,
        friend_picker_open: true,
        friend_picker_page_sig: Some("page".into()),
        friend_picker_scroll: Some(swipe()),
        friend_picker_refresh: Some((7, 7)),
        observed_friend_supports: vec![FriendSupport {
            card_id: Some(id),
            mlb: true,
            is_friend: true,
            already_in_deck: false,
            target: (2, 3),
            selected: false,
        }],
        ..Default::default()
    }
}

#[test]
fn an_own_pick_is_only_undone_by_the_plus_or_another_card() {
    let cfg = PrepConfig {
        borrow_card_id: Some(11),
        require_mlb_friend: true,
        prefer_friend_only: true,
        ..Default::default()
    };
    let mut st = PrepDeckState::default();
    let next = |s: &mut PrepDeckState, o: &_| decide(s, SceneId::PrepDeck, &cfg, o);
    let mut deck = PrepObservation {
        frame_id: 2,
        observed_borrow_card_id: Some(11),
        confirm_button: Some((1, 9)),
        friend_slot_button: Some((7, 4)),
        ..Default::default()
    };
    // Without a pick of our own the slot itself has to show what the settings ask for.
    let _proposal = next(&mut st, &picker(11));
    assert_tap(&next(&mut st, &deck), (7, 4));
    (deck.observed_borrow_mlb, deck.observed_borrow_is_friend) = (Some(true), Some(true));
    assert_tap(&next(&mut st, &deck), (1, 9));
    deck.borrow_duplicate = true;
    assert_tap(&next(&mut st, &deck), (7, 4));
    deck.borrow_duplicate = false;
    deck.observed_borrow_card_id = None;
    assert_tap(&next(&mut st, &deck), (7, 4));

    let pick = next(&mut st, &picker(11));
    st.note_dispatched(1, &pick);
    waited(next(&mut st, &picker(11)));
    // The row was checked when it was tapped. An unread slot or a misread diamond changes nothing.
    for (id, mlb) in [(None, None), (Some(11), None), (Some(11), Some(false))] {
        (deck.observed_borrow_card_id, deck.observed_borrow_mlb) = (id, mlb);
        assert_tap(&next(&mut st, &deck), (1, 9));
    }
    deck.observed_borrow_card_id = Some(12);
    assert_tap(&next(&mut st, &deck), (7, 4));
    (deck.observed_borrow_card_id, deck.friend_slot_empty) = (None, true);
    assert_tap(&next(&mut st, &deck), (7, 4));
}

#[test]
fn fallback_uses_current_page_and_dispatch_is_the_only_refresh_debit() {
    let mut cfg = PrepConfig {
        borrow_card_id: Some(11),
        fallback_borrow_card_ids: vec![22],
        max_friend_picker_refreshes: 1,
        ..Default::default()
    };
    let mut st = PrepDeckState::default();
    let mut page = picker(33);
    let next = |cfg: &_, o: &_, state: &mut PrepDeckState| decide(state, SceneId::PrepDeck, cfg, o);
    for _ in 0..2 {
        assert!(matches!(next(&cfg, &page, &mut st), ActionIntent::Swipe { .. }));
    }
    assert_tap(&next(&cfg, &page, &mut st), (7, 7));
    let refresh = next(&cfg, &page, &mut st);
    assert_tap(&refresh, (7, 7));
    st.note_dispatched(1, &refresh);
    // The list from before the refresh is not judged again.
    waited(next(&cfg, &page, &mut st));
    page.friend_picker_page_sig = Some("refreshed page".into());
    for _ in 0..2 {
        assert!(matches!(next(&cfg, &page, &mut st), ActionIntent::Swipe { .. }));
    }
    page.observed_friend_supports[0].card_id = Some(22);
    assert_tap(&next(&cfg, &page, &mut st), (2, 3));
    cfg.fallback_borrow_card_ids.clear();
    page.friend_picker_refresh = None;
    for _ in 0..2 {
        assert!(matches!(next(&cfg, &page, &mut st), ActionIntent::Swipe { .. }));
    }
    // The button cools down. That says nothing about the card.
    waited(next(&cfg, &page, &mut st));
    cfg.max_friend_picker_refreshes = 0;
    assert!(matches!(next(&cfg, &page, &mut st), ActionIntent::Stop { .. }));
}

#[test]
fn grid_is_bounded_and_rechecks_selected_header() {
    let cfg = PrepConfig {
        trainee_id: Some(42),
        ..Default::default()
    };
    let mut state = PrepDeckState::default();
    let mut obs = PrepObservation {
        confirm_button: Some((3, 4)),
        ..Default::default()
    };
    let next = |s: &mut PrepDeckState, o: &_| decide(s, SceneId::PrepTrainee, &cfg, o);
    let grid = |page: u64, hits| {
        Some(TraineeGrid { page: page.to_string(), top: 5, hits, unread: false, later: swipe(), page_limit: 9 })
    };
    for page in 1..=9 {
        obs.trainee_grid = grid(page, vec![]);
        // The first picture after a swipe does not show yet whether the list rests.
        obs.frame_id = 2 * page;
        let first = next(&mut state, &obs);
        assert_eq!(matches!(first, ActionIntent::Swipe { .. }), page == 1);
        obs.frame_id += 1;
        let intent = next(&mut state, &obs);
        assert!(matches!(intent, ActionIntent::Swipe { .. }));
        assert!(state.note_dispatched(obs.frame_id, &intent));
    }
    obs.frame_id = 20;
    obs.trainee_grid = grid(10, vec![]);
    waited(next(&mut state, &obs));
    obs.frame_id += 1;
    assert!(matches!(next(&mut state, &obs), ActionIntent::Stop { .. }));
    obs.trainee_grid = grid(10, vec![(0, (4, 2))]);
    let pick = next(&mut state, &obs);
    assert_tap(&pick, (4, 2));
    state.note_dispatched(obs.frame_id, &pick);
    obs.frame_id += 1;
    waited(next(&mut state, &obs));
    obs.observed_trainee_id = Some(42);
    assert_tap(&next(&mut state, &obs), (3, 4));
}

/// 23 December, 09:11:48: a list that was not visible was reported as a missing trainee.
#[test]
fn an_unread_header_or_list_is_no_missing_trainee() {
    let cfg = PrepConfig { trainee_id: Some(42), ..Default::default() };
    let mut state = PrepDeckState::default();
    let mut obs = PrepObservation::default();
    for frame in 1..200 {
        obs.frame_id = frame;
        waited(decide(&mut state, SceneId::PrepTrainee, &cfg, &obs));
    }
    obs.trainee_grid = Some(TraineeGrid {
        page: "one".into(), top: 5, hits: vec![(0, (4, 2))], unread: false, later: swipe(), page_limit: 9,
    });
    let mut taps = 0;
    for frame in 200..400 {
        obs.frame_id = frame;
        let intent = decide(&mut state, SceneId::PrepTrainee, &cfg, &obs);
        assert!(!matches!(intent, ActionIntent::Stop { .. }), "{intent:?}");
        taps += u32::from(state.note_dispatched(frame, &intent) || matches!(intent, ActionIntent::Tap { .. }));
    }
    assert_eq!(taps, 2, "a lost tap is sent once more");
}
