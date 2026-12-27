//! The game remembers what its borrow list is filtered by. A filter for other cards hides the
//! wanted one, and no refresh brings it back.
use super::*;

/// What the popup offers, in its own order: three rarities, then the seven card types.
pub(crate) const FILTERS: [&str; 10] = ["普通", "稀有", "超稀有", "速度", "耐力", "力量", "毅力", "智力", "友人", "小组"];

/// 显示设置, opened from the borrow list.
#[derive(Debug, Clone, Default)]
pub struct BorrowFilterPage {
    /// None while the name of a filter is not read, as on the tab for sorting.
    pub chips: [Option<LegacyToggleControl>; FILTERS.len()],
    pub tab: Option<Point>,
    pub confirm: Option<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Open,
    Tab,
    Toggle(usize, bool),
    Apply,
}

/// A tap the page did not answer is sent again after this many pictures.
const RETRY_FRAMES: u64 = 40;
/// A page that is still not as wanted by then is left as it is, and the list is searched anyway.
const MAX_TAPS: u8 = 20;

#[derive(Debug, Default)]
pub(super) struct BorrowFilter {
    /// The list has been filtered for the wanted cards, or it cannot be.
    done: bool,
    sent: Option<(Step, u64)>,
    taps: u8,
    unread_since: Option<u64>,
}

impl BorrowFilter {
    pub(super) fn sent(&mut self, frame: u64, step: Step) {
        self.sent = Some((step, frame));
        self.taps = self.taps.saturating_add(1);
        self.done |= step == Step::Apply;
    }

    fn waits(&self, frame: u64, step: Step) -> bool {
        self.sent.is_some_and(|(last, at)| last == step && frame.saturating_sub(at) < RETRY_FRAMES)
    }

    /// On the borrow list. None when it can be searched as it is.
    pub(super) fn open(&mut self, obs: &PrepObservation) -> Option<Result<(Point, Step), &'static str>> {
        if self.done || self.taps >= MAX_TAPS || obs.borrow_filter_wanted.is_none() {
            return None;
        }
        // Without the button the list is still opening.
        let button = obs.borrow_filter_button?;
        Some(if self.waits(obs.frame_id, Step::Open) { Err("await the filters of the friend support list") } else { Ok((button, Step::Open)) })
    }

    /// In the popup. The state of every filter is read again after every tap.
    pub(super) fn set(&mut self, page: &BorrowFilterPage, obs: &PrepObservation) -> Result<(Point, Step), &'static str> {
        const WAIT: &str = "await the filters of the friend support list";
        let frame = obs.frame_id;
        let next = match (obs.borrow_filter_wanted, page.chips) {
            (Some(wanted), chips) if self.taps < MAX_TAPS && chips.iter().all(Option::is_some) => {
                self.unread_since = None;
                chips.into_iter().flatten().zip(wanted).enumerate()
                    .find(|(_, (chip, want))| chip.checked != *want)
                    .map_or((page.confirm, Step::Apply), |(i, (chip, want))| (Some(chip.target), Step::Toggle(i, want)))
            }
            (Some(_), chips) if self.taps < MAX_TAPS
                && frame.saturating_sub(*self.unread_since.get_or_insert(frame)) < 2 * RETRY_FRAMES =>
            {
                if chips.iter().any(Option::is_some) {
                    return Err(WAIT);
                }
                (page.tab, Step::Tab)
            }
            _ => (page.confirm, Step::Apply),
        };
        match next {
            (Some(target), step) if !self.waits(frame, step) => Ok((target, step)),
            _ => Err(WAIT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::AppConfig;

    fn page(checked: [bool; 10]) -> BorrowFilterPage {
        BorrowFilterPage {
            chips: std::array::from_fn(|i| Some(LegacyToggleControl { checked: checked[i], target: (i as i32, 0) })),
            tab: Some((500, 1)), confirm: Some((500, 2)),
        }
    }

    /// 27 December: the list showed two guts cards, and it was refreshed for a speed card.
    #[test]
    fn a_list_filtered_for_other_cards_is_filtered_for_the_wanted_one_before_it_is_searched() {
        let cfg = uma_core::PrepConfig { borrow_card_id: Some(30178), ..AppConfig::default().prep };
        let mut wanted = [false; 10];
        (wanted[2], wanted[3]) = (true, true);
        let mut shown = [false; 10];
        (shown[2], shown[6]) = (true, true);
        let mut state = PrepDeckState::default();
        let (mut open, mut tab, mut said) = (false, false, Vec::new());
        for frame in 1..400 {
            let mut obs = PrepObservation {
                frame_id: frame, borrow_filter_wanted: Some(wanted), friend_picker_open: !open,
                friend_picker_page_sig: Some("two rows".into()), friend_picker_refresh: Some((7, 7)),
                borrow_filter_button: Some((6, 6)), ..Default::default()
            };
            if open {
                obs.borrow_filter = Some(if tab { page(shown) } else { BorrowFilterPage { chips: [None; 10], ..page(shown) } });
            }
            let intent = PrepFlow::decide_with_state(SceneId::PrepDeck, &cfg, &obs, 0, &mut LegacyFilterState::default(), &mut state);
            state.note_dispatched(frame, &intent);
            let ActionIntent::Tap { x, y, .. } = intent else { continue };
            said.push((x, y));
            match (x, y) {
                (6, 6) => open = true,
                (500, 1) => tab = true,
                (500, 2) => open = false,
                (7, 7) => break,
                (chip, 0) => shown[chip as usize] ^= true,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(said, [(6, 6), (500, 1), (3, 0), (6, 0), (500, 2), (7, 7)]);
        assert_eq!(shown, wanted);
    }

    #[test]
    fn a_popup_that_cannot_be_read_is_closed_and_the_list_searched_as_it_is() {
        let mut filter = BorrowFilter::default();
        let mut half = page([false; 10]);
        half.chips[4] = None;
        let look = |filter: &mut BorrowFilter, frame| {
            let obs = PrepObservation { frame_id: frame, borrow_filter_wanted: Some([true; 10]), borrow_filter_button: Some((6, 6)), ..Default::default() };
            let said = filter.set(&half, &obs);
            if let Ok((_, step)) = said { filter.sent(frame, step); }
            (said.ok().map(|(_, step)| step), filter.open(&obs).is_none())
        };
        assert_eq!(look(&mut filter, 1), (None, false));
        assert_eq!(look(&mut filter, 80), (None, false));
        assert_eq!(look(&mut filter, 81), (Some(Step::Apply), true));
    }
}
