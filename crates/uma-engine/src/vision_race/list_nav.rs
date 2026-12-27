//! The scroll bar shows a list boundary. Only without one does a dispatched
//! swipe that leaves the strip where it was: a lost swipe looks the same.
use super::*;

mod advise;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ScanCoverage {
    #[default]
    Loading,
    Inconclusive,
    Incomplete,
    LostTarget,
    Complete,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ScanPass {
    #[default]
    FindBottom,
    FindTop,
    Relocate,
}

pub(super) struct RaceScroll {
    frame: Frame,
    sigs: Vec<CardSig>,
}

#[derive(Default)]
pub(super) struct ListNav {
    pub coverage: ScanCoverage,
    pub pending_select: Option<(CardSig, u64)>,
    pub pending_scroll: Option<RaceScroll>,
    pub exit_proposed: bool,
    proposed_scroll: Option<RaceScroll>,
    rows: Vec<ScannedRaceEntry>,
    pass: ScanPass,
    swipes: u8,
    pub current_fans: Option<u32>,
    /// The last picture with an unread card since the last swipe, and how many there were.
    unread: Option<(u64, u8)>,
}

/// Whether the thumb covers the point at this height of the scroll bar. Both
/// thumb and track have a violet tint.
fn thumb_at(frame: &Frame, mapper: &ViewportMapper, y: f64) -> Option<bool> {
    let spot = AnchoredRegion { corners: [0.9708, y - 0.001, 0.9736, y + 0.001], zone: AnchorZone::Scale }.pixels(mapper)?;
    let i = (spot.y * frame.width + spot.x) as usize * frame.channels();
    match frame.bytes.get(i..i + 3)? {
        &[_, g, b] if b < g.saturating_add(6) => None,
        [95..=155, 95..=150, 110..=170] => Some(true),
        [195..=226, 195..=224, 205..=232] => Some(false),
        _ => None,
    }
}

/// Whether the thumb touches the top and the bottom of the scroll bar.
fn scroll_bar(frame: &Frame, mapper: &ViewportMapper) -> Option<(bool, bool)> {
    Some((thumb_at(frame, mapper, 0.5469)?, thumb_at(frame, mapper, 0.7875)?))
}

impl ListNav {
    fn follow_scroll_bar(&mut self, (top, bottom): (bool, bool)) {
        match self.pass {
            ScanPass::FindBottom if bottom => {
                self.pass = ScanPass::FindTop;
                self.swipes = 0;
                self.coverage = ScanCoverage::Incomplete;
            }
            ScanPass::FindTop if top => self.coverage = ScanCoverage::Complete,
            _ => {}
        }
    }

    pub fn scroll_dispatched(&mut self) {
        if let Some(scroll) = self.proposed_scroll.take() {
            self.pending_scroll = Some(scroll);
            self.swipes += 1;
            self.unread = None;
        }
    }

    /// Whether the next picture is awaited because a card has no readable course line.
    /// A card that stays unread is given up here. After the next swipe it stands elsewhere.
    fn awaits_card(&mut self, unread: bool, frame_id: u64) -> bool {
        if !unread {
            self.unread = None;
            return false;
        }
        let seen = match self.unread {
            Some((last, seen)) if last == frame_id => seen,
            Some((_, seen)) => seen.saturating_add(1),
            None => 1,
        };
        self.unread = Some((frame_id, seen));
        seen <= MAX_UNREAD_PICTURES
    }

    fn swipe(&mut self, frame: &Frame, list: &ObservedRaceList, sigs: Vec<CardSig>) -> ActionIntent {
        let Some(r) = list.list_rect_px else {
            return wait("await race list viewport");
        };
        let x = (r.x + r.width / 2) as i32;
        let y_hi = (r.y + r.height * 78 / 100) as i32;
        let y_lo = (r.y + r.height * 22 / 100) as i32;
        let (y1, y2, reason) = match self.pass {
            ScanPass::FindBottom | ScanPass::Relocate => (y_hi, y_lo, "scroll race list down"),
            ScanPass::FindTop => (y_lo, y_hi, "scroll race list up"),
        };
        self.proposed_scroll = Some(RaceScroll {
            frame: frame.clone(),
            sigs,
        });
        ActionIntent::Swipe {
            x1: x,
            y1,
            x2: x,
            y2,
            duration_ms: SWIPE_DURATION_MS,
            reason: reason.into(),
        }
    }

    fn observe_scroll(&mut self, frame: &Frame, mapper: &ViewportMapper, sigs: &[CardSig], bar_readable: bool) -> bool {
        let Some(prev) = self.pending_scroll.take() else {
            if self.coverage == ScanCoverage::Loading {
                self.coverage = ScanCoverage::Incomplete;
            }
            return false;
        };
        let cfg = ScrollTrackConfig::new(AnchoredRegion {
            corners: [0.060, 0.555, 0.940, 0.790],
            zone: AnchorZone::Scale,
        });
        let delta = measure_strip_scroll(&prev.frame, frame, mapper, &cfg);
        let stationary = delta.is_some_and(|d| d.at_boundary) && prev.sigs == sigs;
        let moved = delta.is_some_and(|d| !d.at_boundary);
        if stationary {
            match self.pass {
                ScanPass::FindBottom | ScanPass::FindTop if bar_readable => self.coverage = ScanCoverage::Inconclusive,
                // A handoff can start anywhere. Only the return sweep covers rows above it.
                ScanPass::FindBottom => {
                    self.pass = ScanPass::FindTop;
                    self.swipes = 0;
                    self.coverage = ScanCoverage::Incomplete;
                }
                ScanPass::FindTop => self.coverage = ScanCoverage::Complete,
                ScanPass::Relocate => self.coverage = ScanCoverage::LostTarget,
            }
        } else if self.pass != ScanPass::Relocate {
            self.coverage = if moved || prev.sigs != sigs {
                ScanCoverage::Incomplete
            } else {
                ScanCoverage::Inconclusive
            };
        }
        moved
    }

    fn record(&mut self, mut entry: ScannedRaceEntry) -> bool {
        if let Some(prev) = self.rows.iter_mut().find(|row| row.key == entry.key) {
            // A partial overlap can crop the reward on the second view.
            entry.expected_fans = entry.expected_fans.or(prev.expected_fans);
            *prev = entry;
            false
        } else {
            self.rows.push(entry);
            true
        }
    }

    fn relocate(
        &mut self,
        frame: &Frame,
        list: &ObservedRaceList,
        sigs: Vec<CardSig>,
        unresolved: bool,
    ) -> ActionIntent {
        if self.pass != ScanPass::Relocate {
            self.pass = ScanPass::Relocate;
            self.swipes = 0;
        }
        if self.swipes >= MAX_SCAN_SWIPES || self.coverage == ScanCoverage::LostTarget {
            self.coverage = ScanCoverage::LostTarget;
            return stop(if unresolved {
                "unresolved race offer: unreadable fan reward after backtrack"
            } else {
                "lost race target after backtrack"
            });
        }
        self.swipe(frame, list, sigs)
    }
}

impl VisionRaceController {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn drive_race_list(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        router: &mut ScenarioRouter,
        ctx: &ScenarioContext<'_>,
        list: &ObservedRaceList,
        paid_race: Option<bool>,
        catalog: Option<&GameCatalog>,
        now_ms: u64,
    ) -> ActionIntent {
        if self.last_list_frame.is_some_and(|f| ctx.screen.frame_id <= f) {
            return wait("await race list settlement");
        }
        if self.enter_cooling_down(now_ms) {
            return wait("await race entry transition");
        }
        self.list.exit_proposed = false;
        self.proposed_entry = None;
        let turn = ctx.game.turn;
        let sigs: Vec<_> = list.cards.iter().map(|c| card_sig(c, turn, catalog)).collect();
        if list.is_race_day || list.cards.iter().any(|c| c.is_goal) {
            let mut goals = list.cards.iter().filter(|c| c.is_goal || list.cards.len() == 1);
            let Some(card) = goals.next().filter(|_| goals.next().is_none()) else {
                return wait("await unique goal race card");
            };
            let id = catalog
                .and_then(|cat| match_card_to_catalog(card, turn, cat))
                .or_else(|| {
                    (list.is_race_day
                        && !card.is_unavailable
                        && card.surface.is_some()
                        && card.distance_m.is_some()
                        && paid_race == Some(false))
                    .then(|| 900_000 + u32::from(turn))
                });
            return self.select_or_register(list, card, id, paid_race, ctx, catalog);
        }
        if self.declined {
            return list.back_button.map_or_else(
                || wait("await race back button"),
                |back| tap(back, "exit race list after declined warning"),
            );
        }
        if sigs.is_empty() || sigs.iter().any(|sig| sig.name.is_empty()) {
            if self.list.pass != ScanPass::Relocate {
                self.list.coverage = ScanCoverage::Loading;
            }
            return wait("await readable race list");
        }
        if self.list.awaits_card(list.unread_card, ctx.screen.frame_id) {
            return wait("await readable race card");
        }
        if let Some((sel, sent_ms)) = &self.list.pending_select {
            let settled = list
                .cards
                .iter()
                .zip(&sigs)
                .any(|(c, sig)| sig == sel && c.is_selected);
            if !settled && now_ms.saturating_sub(*sent_ms) < SELECT_ACK_MS {
                return wait("await race selection");
            }
            self.list.pending_select = None;
        }
        let bar = scroll_bar(frame, mapper);
        let mut progress = self.list.observe_scroll(frame, mapper, &sigs, bar.is_some());
        if let Some(ends) = bar {
            self.list.follow_scroll_bar(ends);
        }
        for card in &list.cards {
            progress |= self.list.record(ScannedRaceEntry::read(card, turn, catalog));
        }
        if progress {
            router.note_sweep_progress(now_ms);
        }
        self.list.current_fans = list.current_fans.or(self.list.current_fans);
        let cfg = &ctx.config.races;
        let dated = !cfg.target_races_by_turn.is_empty();
        self.note_listed_deficit(list.goal_fans_remaining, dated);
        // Until the first win every list offers maiden races. A whole list without one
        // means that the win is there and the debut rank was misread.
        if self.list.coverage == ScanCoverage::Complete && self.list.rows.iter().all(ScannedRaceEntry::is_no_maiden) {
            self.first_win.record_known(&ctx.game.identity, false);
        }
        let turn0 = turn.checked_sub(1);
        let first_today = catalog.and_then(|db| {
            uma_brain::race_planner::scheduled_target(cfg, db, turn0?)
        });
        let priorities = self.priorities(ctx, list, first_today, catalog);
        let plan = choose_row(&self.list.rows, cfg, &priorities);
        // Targets scheduled on other days cannot outrank a visible choice today.
        let early_hit = (dated || (!priorities.fan_goal
            && !priorities.follow_reservations
            && priorities.objective.is_none()
            && !priorities.first_win))
            && plan
                .as_ref()
                .ok()
                .copied()
                .flatten()
                .is_some_and(|row| {
                    sigs.contains(&row.key)
                        && row.catalog_id.is_some()
                        && row.catalog_id == first_today
                });
        let early_skip = dated && !priorities.fan_goal && !priorities.first_win && priorities.objective.is_none()
            && matches!(plan, Ok(None))
            && (first_today.is_some_and(|id| self.list.rows.iter().any(|r| r.catalog_id == Some(id)))
                || (first_today.is_none() && turn0.is_some_and(|d| cfg.skipped_dates.contains(&d))));
        if early_skip {
            self.list.coverage = ScanCoverage::Complete;
        }
        if !early_hit
            && !matches!(
                self.list.coverage,
                ScanCoverage::Complete | ScanCoverage::LostTarget
            )
        {
            if self.list.swipes >= MAX_SCAN_SWIPES {
                return stop("incomplete race list: scan limit reached without verified boundary");
            }
            return self.list.swipe(frame, list, sigs);
        }
        match plan {
            Err(OfferError::UnresolvedIdentity) => stop("unresolved race offer: no verified race identity"),
            Err(OfferError::MissingFans) => wait("await current fan count"),
            Err(OfferError::AmbiguousReservation) => stop("ambiguous active race reservations"),
            Err(OfferError::UnreadableReward) => self.list.relocate(frame, list, sigs, true),
            Ok(Some(row)) => {
                if let Some((card, _)) = list.cards.iter().zip(&sigs).find(|(_, key)| **key == row.key) {
                    return self.select_or_register(list, card, row.catalog_id, paid_race, ctx, catalog);
                }
                self.list.relocate(frame, list, sigs, false)
            }
            Ok(None)
                if self.list.coverage != ScanCoverage::Complete || self.list.pass == ScanPass::Relocate =>
            {
                self.list.coverage = ScanCoverage::LostTarget;
                stop("lost race target during backtrack")
            }
            Ok(None) if self.enter_cooling_down(now_ms) => wait("await race entry transition"),
            Ok(None) => {
                let Some(back) = list.back_button else {
                    return wait("await race back button");
                };
                self.list.exit_proposed = true;
                tap(back, "exit race list: no eligible race")
            }
        }
    }
}

#[test]
fn handoff_at_bottom_scans_up_and_only_skips_after_both_boundaries() {
    use crate::runtime_tests::{proposal, screen};
    use crate::{StateCommitter, Watchdog};
    use uma_core::{AppConfig, PixelFormat, StageRect, StateSource};
    use uma_vision::{OcrTextBox, observe_race_list};

    let mut frame = Frame {
        frame_id: 0,
        width: 180,
        height: 320,
        format: PixelFormat::Rgba8,
        captured_at_ms: 0,
        bytes: (0..320)
            .flat_map(|y| [((y * y * 173 + y * 31) % 251) as u8; 180 * 4])
            .collect(),
    };
    let mapper = ViewportMapper::from_size(frame.width, frame.height).unwrap();
    let label = |text: &str, x, y| OcrTextBox {
        text: text.into(),
        confidence: 0.99,
        rect_px: StageRect {
            x,
            y,
            width: 20,
            height: 6,
        },
    };
    let labels = [
        label("赛事一览", 5, 4),
        label("返回", 10, 300),
        label("草地1600米", 100, 190),
        label("春季杯", 20, 190),
    ];
    let mut list = observe_race_list(&frame, &mapper, &labels).unwrap();
    list.back_button = Some((20, 303));
    let game = StateCommitter::new("test", StateSource::Vision)
        .commit(proposal("scan"))
        .unwrap();
    let mut cfg = AppConfig::default();
    cfg.races.enable_optional_g1 = false;
    cfg.races.enable_fan_farming = false;
    let mut router = ScenarioRouter::new(Default::default(), Watchdog::new(5000, 20000, 60000, 0));
    let mut ctrl = VisionRaceController::default();
    let mut scr = screen(SceneId::RaceEntry);
    ctrl.sync_turn(&ScenarioContext::new(&game, &scr, &cfg, 0));
    ctrl.list.coverage = ScanCoverage::Complete;
    ctrl.clear_uncommitted();

    for id in 1..=4 {
        frame.frame_id = id;
        scr.frame_id = id;
        if id == 3 {
            std::sync::Arc::make_mut(&mut frame.bytes).rotate_right(180 * 4 * 16);
            list.cards[0].name_ocr = "秋季杯".into();
        }
        let now = id * 500;
        let ctx = ScenarioContext::new(&game, &scr, &cfg, now);
        let intent = ctrl.drive_race_list(&frame, &mapper, &mut router, &ctx, &list, None, None, now);
        assert!(!ctrl.is_turn_skipped("scan", game.turn));
        if id < 4 {
            assert_ne!(ctrl.list.coverage, ScanCoverage::Complete);
            assert!(matches!(intent, ActionIntent::Swipe { y1, y2, .. } if (y1 < y2) == (id > 1)));
        } else {
            assert_eq!(ctrl.list.coverage, ScanCoverage::Complete);
            assert!(matches!(intent, ActionIntent::Tap { x: 20, y: 303, .. }));
        }
        ctrl.note_dispatched(id, now, &intent);
    }
    assert!(ctrl.is_turn_skipped("scan", game.turn));
}

#[test]
fn a_misread_artwork_title_neither_hides_nor_blocks_the_planned_race() {
    use crate::runtime_tests::{proposal, screen};
    use uma_core::{AppConfig, PixelFormat, StateSource};
    let frame = Frame { frame_id: 1, width: 180, height: 320, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: vec![200; 180 * 320 * 4].into() };
    let mapper = ViewportMapper::from_size(180, 320).unwrap();
    let mut db = GameCatalog::default();
    db.set_races_for_test(vec![uma_brain::CatalogRaceCourse {
        id: 1007, name: "广播协会英里杯".into(), turns: vec![32], grade: "GⅠ".into(), surface: "草地".into(),
        distance: 1600, track: "东京赛场".into(), ..Default::default()
    }]);
    let mut p = proposal("list");
    p.turn = 33;
    let game = crate::StateCommitter::new("test", StateSource::Vision).commit(p).unwrap();
    let mut cfg = AppConfig::default();
    cfg.races.target_races_by_turn = [(32, 1007)].into();
    // Both readings come from the same page of a real career.
    for title in ["摇协会英里杯", "播协会英里杯"] {
        let card = ObservedRaceCard {
            name_ocr: title.into(), grade: Some(ObservedRaceGrade::G1), surface: Some("草地".into()), distance_m: Some(1600),
            distance_type: Some("英里".into()), track_prefix: Some("东京".into()), expected_fans: Some(10_500), expected_points: None,
            aptitude_stars: 2, aptitude_marks: Some(2), surface_grade: None, distance_grade: None, is_selected: true,
            is_goal: false, is_reserved: false, is_unavailable: false, tap_center: (90, 195),
        };
        let list = ObservedRaceList {
            current_fans: Some(43_717), goal_fans_remaining: Some(0), is_race_day: false,
            selected_preview_name: Some("播协会TO英里杯".into()), cards: vec![card], unread_card: false,
            enter_button: Some((90, 271)), back_button: Some((22, 308)), list_rect_px: None, scroll_strip_px: None,
        };
        let mut router = ScenarioRouter::new(Default::default(), crate::Watchdog::new(5000, 20000, 60000, 0));
        let mut ctrl = VisionRaceController::default();
        let scr = screen(SceneId::RaceEntry);
        let ctx = ScenarioContext::new(&game, &scr, &cfg, 1000);
        ctrl.sync_turn(&ctx);
        let intent = ctrl.drive_race_list(&frame, &mapper, &mut router, &ctx, &list, Some(false), Some(&db), 1000);
        assert!(matches!(intent, ActionIntent::Tap { x: 90, y: 271, .. }), "{title}: {intent:?}");
    }
}

#[test]
fn the_scroll_bar_ends_each_pass_without_a_wasted_swipe() {
    let picture = |thumb: std::ops::Range<usize>| {
        let mut bytes = vec![245u8; 720 * 1280 * 4];
        for y in 695..1014 {
            for x in 697..704 {
                let c = if thumb.contains(&y) { [125, 120, 142] } else { [212, 210, 220] };
                bytes[(y * 720 + x) * 4..][..3].copy_from_slice(&c);
            }
        }
        Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 0, bytes: bytes.into() }
    };
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let mut nav = ListNav::default();
    let ends = |thumb| scroll_bar(&picture(thumb), &mapper).unwrap();
    nav.follow_scroll_bar(ends(780..930));
    assert!(nav.pass == ScanPass::FindBottom);
    nav.follow_scroll_bar(ends(846..1014));
    assert!(nav.pass == ScanPass::FindTop && nav.coverage != ScanCoverage::Complete);
    nav.follow_scroll_bar(ends(696..865));
    assert_eq!(nav.coverage, ScanCoverage::Complete);
}
