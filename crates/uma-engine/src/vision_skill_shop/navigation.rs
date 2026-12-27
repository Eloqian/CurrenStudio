use super::{ActionIntent, ObservedSkillShop};
use uma_brain::GameCatalog;
use uma_core::StageRect;

pub(super) const SWIPE_DURATION_MS: u32 = 520;

// Heights of a row's button in thousandths of the list height. Between the first
// two the whole row can be read: its title is below the upper edge, and the sort
// bar that floats over the lower end does not touch the price yet. Under the bar
// a price loses its first digit (126 reads 26). Checked on 272 recorded pages.
const CLEAR_TOP: u32 = 135;
const CLEAR_BOTTOM: u32 = 868;
/// Where a drag sets down the row it brings into view.
const AIM_TOP: u32 = 143;
const AIM_BOTTOM: u32 = 855;
/// Where the finger goes down to show later rows or earlier ones.
const START_LOW: u32 = 880;
const START_HIGH: u32 = 120;
/// Where to drag when no row gives the distance.
const BLIND_SHIFT: u32 = 440;
const RESUME_SHIFT: u32 = 210;

pub(super) fn wait_act(reason: &str) -> ActionIntent {
    ActionIntent::Wait {
        ms: 0,
        reason: reason.into(),
    }
}

pub(super) fn tap_act((x, y): (i32, i32), reason: impl Into<String>) -> ActionIntent {
    ActionIntent::Tap {
        x,
        y,
        reason: reason.into(),
    }
}

/// A pink label right above the title of some rows. It is read as its first line.
const TITLE_LABEL: &str = "考试加成";

/// The printed title of every card. One that could be either of two skills is unread.
pub(crate) fn settle_titles(shop: &mut ObservedSkillShop, catalog: Option<&GameCatalog>) {
    for card in &mut shop.cards {
        settle_title(&mut card.name_ocr, card.gold, catalog);
    }
}

pub(crate) fn settle_title(title: &mut String, gold: Option<bool>, catalog: Option<&GameCatalog>) {
    if let Some(plain) = title.strip_prefix(TITLE_LABEL) {
        *title = plain.to_owned();
    }
    if let Some(catalog) = catalog {
        *title = catalog.settled_title(title, gold).unwrap_or_default().to_owned();
    }
}

/// The page without the prices and buttons under the sort bar.
pub(super) fn cleaned(shop: &ObservedSkillShop, screen: u32) -> ObservedSkillShop {
    let mut shop = shop.clone();
    if let Some(view) = ListView::new(&shop, screen) {
        let end = f64::from(view.at(CLEAR_BOTTOM));
        for card in shop.cards.iter_mut().filter(|c| c.card_y_norm * f64::from(screen) > end) {
            (card.cost, card.plus_tap) = (None, None);
        }
    }
    shop
}

/// A drag, how far the finger goes and how far the list should follow.
/// Positive numbers show later rows.
pub(super) struct Pull {
    pub intent: ActionIntent,
    pub travel: i32,
    pub shift: i32,
}

/// The visible part of the list on a screen of this height.
#[derive(Clone, Copy)]
pub(super) struct ListView {
    pub(super) list: StageRect,
    pub(super) screen: u32,
}

impl ListView {
    pub(super) fn new(shop: &ObservedSkillShop, screen: u32) -> Option<Self> {
        shop.list_rect_px.map(|list| Self { list, screen })
    }

    fn at(self, thousandths: u32) -> i32 {
        (self.list.y + self.list.height * thousandths / 1000) as i32
    }

    /// The list stands still until the finger has moved this far. 1110 of 1248
    /// recorded drags of 262 px moved it 245 px, the others up to 61 px less than the finger.
    fn slack(self) -> i32 {
        (self.screen * 13 / 1000) as i32
    }

    pub(super) fn middle(self) -> f64 {
        f64::from(self.list.y) + f64::from(self.list.height) * f64::from(CLEAR_TOP + CLEAR_BOTTOM) / 2000.0
    }

    /// Everything on a row with its button at this height can be read and touched.
    pub(super) fn clear(self, y: f64) -> bool {
        (f64::from(self.at(CLEAR_TOP))..=f64::from(self.at(CLEAR_BOTTOM))).contains(&y)
    }

    /// One drag. A distance beyond the screen is covered as far as the finger can go.
    pub(super) fn pull(self, shift: i32, reason: &str) -> Pull {
        let x = (self.list.x + self.list.width / 2) as i32;
        let screen = self.screen as i32;
        let (y1, room) = if shift > 0 {
            let y = self.at(START_LOW);
            (y, y - screen * 4 / 100)
        } else {
            let y = self.at(START_HIGH);
            (y, screen * 96 / 100 - y)
        };
        let length = (shift.abs() + self.slack()).min(room);
        let travel = length * shift.signum();
        Pull {
            intent: ActionIntent::Swipe {
                x1: x, y1, x2: x, y2: y1 - travel,
                duration_ms: SWIPE_DURATION_MS,
                reason: reason.into(),
            },
            travel,
            shift: (length - self.slack()) * shift.signum(),
        }
    }

    /// The next page. The lowest row that could be read moves to the top, so both
    /// pages show it in full. `rows` holds each row's height and whether its title counts.
    pub(super) fn next_page(self, rows: impl Iterator<Item = (f64, bool)>) -> Pull {
        let mut best = None;
        for (y, titled) in rows.filter(|&(y, _)| self.clear(y)) {
            let shift = y.round() as i32 - self.at(AIM_TOP);
            let far = shift > self.list.height as i32 / 5;
            best = best.max(far.then_some((titled, shift)));
        }
        let blind = (self.list.height * BLIND_SHIFT / 1000) as i32;
        self.pull(best.map_or(blind, |(_, shift)| shift), "scan skill shop page")
    }

    pub(super) fn resume(self) -> Pull {
        self.pull((self.list.height * RESUME_SHIFT / 1000) as i32, "scan from restored overlap")
    }

    pub(super) fn step_back(self) -> Pull {
        let blind = (self.list.height * BLIND_SHIFT / 1000) as i32;
        self.pull(-blind, "restore skill shop page overlap")
    }

    /// Bring the row at height `y` into the readable part. A row that is there but
    /// was not recognised goes to the other end. `room` is how far the list can move
    /// back and on. None when no drag would change the picture.
    pub(super) fn seek(self, y: f64, room: (i32, i32), reason: &str) -> Option<Pull> {
        let y = y.round() as i32;
        let (top, bottom) = (self.at(AIM_TOP), self.at(AIM_BOTTOM));
        let to = |aim: i32| (y - aim).clamp(-room.0, room.1);
        let shift = if self.clear(f64::from(y)) {
            // The first and the last row can only move one way.
            [to(top), to(bottom)].into_iter().max_by_key(|shift| shift.abs())?
        } else {
            to(if y < top { bottom } else { top })
        };
        (shift.abs() > self.slack()).then(|| self.pull(shift, reason))
    }

    pub(super) fn to_top(self) -> Pull {
        self.pull(-(self.screen as i32), "scroll skill shop to top")
    }
}
