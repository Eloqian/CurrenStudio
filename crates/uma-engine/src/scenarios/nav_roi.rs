use uma_core::{ActionIntent, ConsumableKind, Frame, SceneId};

use crate::flow::Point;

#[derive(Debug, Clone, Copy)]
pub struct ListSwipe {
    pub from: Point,
    pub to: Point,
    pub duration_ms: u32,
}

impl ListSwipe {
    pub(crate) fn intent(self, reason: &str) -> ActionIntent {
        ActionIntent::Swipe {
            x1: self.from.0,
            y1: self.from.1,
            x2: self.to.0,
            y2: self.to.1,
            duration_ms: self.duration_ms,
            reason: reason.into(),
        }
    }
}

/// The dispatch callback has one u64 observation slot. Reserve one bit to
/// distinguish a blank replacement surface reusing the same capture ID.
/// Ignore the control itself and never compare pixels across live frames.
pub(crate) fn local_tap_roi_hash(frame: &Frame, cx: i32, cy: i32) -> Option<u64> {
    let bytes = frame.bytes.get(..frame.expected_byte_len()?)?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut samples = (0..h).step_by((h / 24).max(1)).flat_map(|y| {
        (0..w).step_by((w / 24).max(1)).filter_map(move |x| {
            if cx.abs_diff(x as i32) <= 16 && cy.abs_diff(y as i32) <= 16 {
                return None;
            }
            let i = (y * w + x) * frame.channels();
            Some(&bytes[i..i + 3])
        })
    });
    let first = samples.next()?;
    let blank = samples.all(|pixel| pixel == first);
    Some(frame.frame_id.checked_mul(2)? | u64::from(blank))
}

/// The page a tap was sent to, to tell whether the game has answered it.
#[derive(Debug, Clone)]
pub(crate) struct TappedPage {
    size: (u32, u32),
    samples: Vec<[u8; 3]>,
}

impl TappedPage {
    /// The game draws an effect around every touch, so that part is left out.
    fn samples((w, h): (u32, u32), frame: &Frame, (cx, cy): Point) -> Option<Vec<[u8; 3]>> {
        let bytes = frame.bytes.get(..frame.expected_byte_len()?)?;
        let near = w * 3 / 20;
        Some((0..32u32).flat_map(|j| (0..18u32).map(move |i| ((i * 2 + 1) * w / 36, (j * 2 + 1) * h / 64)))
            .filter(|&(x, y)| cx.abs_diff(x as i32) > near || cy.abs_diff(y as i32) > near)
            .map(|(x, y)| {
                let i = (y * w + x) as usize * frame.channels();
                [bytes[i], bytes[i + 1], bytes[i + 2]]
            }).collect())
    }

    pub(crate) fn new(frame: &Frame, tap: Point) -> Option<Self> {
        let size = (frame.width, frame.height);
        Some(Self { size, samples: Self::samples(size, frame, tap)? })
    }

    fn still_shown(&self, frame: &Frame, tap: Point) -> bool {
        if self.size != (frame.width, frame.height) {
            return false;
        }
        Self::samples(self.size, frame, tap).is_some_and(|now| {
            let same = now.iter().zip(&self.samples)
                .filter(|(a, b)| a.iter().zip(*b).all(|(a, b)| a.abs_diff(*b) <= 24)).count();
            same * 10 >= now.len() * 9
        })
    }
}

/// How long the game may take to answer a tap that leaves the page.
pub(crate) const ANSWER_MS: u64 = 1_200;

/// On these pages every button leads elsewhere. Until the game has answered one
/// of them, another tap would land on whatever opens next.
pub(crate) fn awaits_answer(
    last: Option<LastNavTap>, page: Option<&TappedPage>, scene: SceneId, now_ms: u64, frame: Option<&Frame>,
) -> bool {
    let Some((from, page_tag, x, y, sent_ms, _)) = last else { return false };
    if from != scene || now_ms.saturating_sub(sent_ms) >= ANSWER_MS {
        return false;
    }
    match scene {
        SceneId::CultivationLobby | SceneId::Outing | SceneId::UafSportOverview => true,
        // The star is set and the dialog closed on one page.
        SceneId::SystemModal if page_tag == Some(0xF315) => false,
        // One dialog can open another.
        SceneId::SystemModal | SceneId::StaminaRecovery => page.zip(frame).is_some_and(|(page, frame)| page.still_shown(frame, (x, y))),
        _ => false,
    }
}

pub(crate) type LastNavTap = (SceneId, Option<u16>, i32, i32, u64, Option<u64>);

struct PendingNavTransition {
    from_scene: SceneId,
    action_tag: Option<u16>,
    target: Point,
    sent_frame_id: Option<u64>,
    sent_ms: u64,
    expected_leave: bool,
}

impl From<LastNavTap> for PendingNavTransition {
    fn from((from_scene, action_tag, x, y, sent_ms, stamp): LastNavTap) -> Self {
        use SceneId::*;
        Self {
            from_scene,
            action_tag,
            target: (x, y),
            sent_frame_id: stamp.map(|id| id >> 1),
            sent_ms,
            expected_leave: matches!(
                from_scene,
                StartupLogo
                    | TitleStart
                    | Home
                    | DailyMenu
                    | CultivationLobby
                    | PrepScenario
                    | PrepTrainee
                    | PrepLegacy
                    | PrepDeck
                    | PrepConfirm
                    | RaceEntry
                    | SkillPurchase
                    | SystemModal
                    | UafConsultation
                    | UafSportOverview
                    | Outing
                    | EventChoice
            ),
        }
    }
}

pub(crate) fn is_recent_nav_tap(
    last: Option<LastNavTap>,
    scene: SceneId,
    subpage: Option<u16>,
    x: i32,
    y: i32,
    now_ms: u64,
    frame: Option<&Frame>,
) -> bool {
    let Some(last) = last else { return false };
    let pending = PendingNavTransition::from(last);
    let (lx, ly) = pending.target;
    // A template ID can flicker on the same page. Only independently identified
    // controls within a page may use a subpage change to select another action.
    if scene != pending.from_scene
        || (!pending.expected_leave && subpage != pending.action_tag)
        || lx.abs_diff(x) > 16
        || ly.abs_diff(y) > 16
    {
        return false;
    }
    if let (Some(sent), Some(frame)) = (pending.sent_frame_id, frame) {
        if frame.frame_id == sent {
            return local_tap_roi_hash(frame, lx, ly).is_none_or(|stamp| Some(stamp) == last.5);
        }
        if frame.frame_id < sent {
            return true;
        }
    }
    // A page that answers is acted on as soon as it is recognized. This only
    // decides when a control that is still there counts as missed by the tap.
    let retry_ms = match (pending.expected_leave, scene, pending.sent_frame_id, frame) {
        (true, _, _, _) => ANSWER_MS,
        // An unframed grid proposal is provisional. Its own preview state owns acknowledgement.
        (false, _, _, _) => 500,
    };
    now_ms.saturating_sub(pending.sent_ms) < retry_ms
}

pub(crate) fn button<T: PartialEq>(buttons: &[(T, Point)], id: T) -> Option<Point> {
    buttons.iter().find(|(key, _)| *key == id).map(|(_, p)| *p)
}

pub(crate) fn tap((x, y): Point, reason: &str) -> ActionIntent {
    ActionIntent::Tap {
        x,
        y,
        reason: reason.into(),
    }
}

pub(crate) fn navigate(target: Option<Point>, reason: &str) -> ActionIntent {
    target.map_or_else(|| wait("await observed control"), |p| tap(p, reason))
}

pub(crate) fn wait(reason: &str) -> ActionIntent {
    ActionIntent::Wait {
        ms: 0,
        reason: reason.into(),
    }
}

pub(crate) fn stop(reason: &str) -> ActionIntent {
    ActionIntent::Stop {
        reason: reason.into(),
    }
}

pub(crate) fn spend((x, y): Point, consumable: ConsumableKind, action_key: String) -> ActionIntent {
    ActionIntent::ConsumableTap {
        x,
        y,
        consumable,
        reason: action_key.clone(),
        action_key,
    }
}

#[test]
fn nav_retry_intervals_are_scoped_to_the_dispatched_action() {
    use SceneId::*;
    for scene in [
        StartupLogo,
        TitleStart,
        Home,
        CultivationLobby,
        PrepScenario,
        PrepTrainee,
        PrepLegacy,
        PrepDeck,
        PrepConfirm,
        RaceEntry,
        SkillPurchase,
        SystemModal,
    ] {
        let last = Some((scene, Some(1), 100, 200, 1000, None));
        let blocked = |now| is_recent_nav_tap(last, scene, Some(2), 103, 198, now, None);
        assert!(blocked(2199), "{scene:?}");
        assert!(!blocked(2200), "{scene:?}");
        assert!(!is_recent_nav_tap(
            last,
            Training,
            Some(1),
            100,
            200,
            1001,
            None
        ));
    }
    let last = Some((Training, None, 100, 200, 1000, None));
    assert!(is_recent_nav_tap(
        last, Training, None, 100, 200, 1499, None
    ));
    assert!(!is_recent_nav_tap(
        last, Training, None, 100, 200, 1500, None
    ));
}

#[test]
fn another_button_waits_until_the_tapped_dialog_has_changed() {
    let picture = |id, shade: u8| {
        let mut bytes = [shade, shade, shade, 255].repeat(180 * 320);
        // The touch effect itself is no answer.
        for y in 170..185 { for x in 50..65 { bytes[(y * 180 + x) * 4] = id as u8 * 90; } }
        Frame { frame_id: id, width: 180, height: 320, format: uma_core::PixelFormat::Rgba8, captured_at_ms: id, bytes: bytes.into() }
    };
    let (menu, same, next) = (picture(1, 240), picture(2, 240), picture(2, 120));
    let page = TappedPage::new(&menu, (57, 177));
    let waits = |scene, now, frame: &Frame| {
        awaits_answer(Some((scene, None, 57, 177, 1000, None)), page.as_ref(), scene, now, Some(frame))
    };
    assert!(waits(SceneId::SystemModal, 1100, &same));
    assert!(!waits(SceneId::SystemModal, 1100, &next));
    assert!(!waits(SceneId::SystemModal, 2200, &same));
    // The trainee in the lobby moves, so only another page counts there.
    assert!(waits(SceneId::CultivationLobby, 1100, &next));
    // A sport swap is chosen and confirmed on one page.
    assert!(!waits(SceneId::UafConsultation, 1100, &same));
}
