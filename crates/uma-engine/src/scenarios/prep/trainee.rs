//! Look through the trainee list for the configured outfit and tap it. The name in
//! the page header proves the choice, a portrait only says where to tap.
use super::navigation::CONTINUE_RETRY_FRAMES;
use super::*;

/// Two seconds of capture. A header that has not changed by then never took the tap.
const PICK_LOST_FRAMES: u64 = 40;

#[derive(Debug, Clone)]
pub struct TraineeGrid {
    /// The cards on the page, without their height on the screen.
    pub page: String,
    /// Height of the first row. It changes while the list moves.
    pub top: i32,
    /// Cards that look like the configured trainee, the best first, with their place on the page.
    pub hits: Vec<(usize, Point)>,
    /// A card could not be read. The effect of a touch covers it for a moment.
    pub unread: bool,
    pub later: ListSwipe,
    /// More pages than the whole list can have.
    pub page_limit: u8,
}

#[derive(Debug)]
pub(super) struct Pick {
    page: String,
    place: usize,
    /// The name shown before the tap.
    header: Option<u32>,
    repeated: bool,
}

#[derive(Debug, Default)]
pub(super) struct Search {
    pages: Vec<String>,
    rewind: bool,
    scrolled: Option<u64>,
    /// Height of the first row, and since when it is there.
    still: Option<(i32, u64)>,
    pick: Option<(u64, Pick)>,
    /// Cards that turned out to be another trainee.
    refused: Vec<(String, usize)>,
}

impl Search {
    pub(super) fn scrolled(&mut self, frame_id: u64, page: String, rewind: bool) {
        if rewind != self.rewind {
            self.pages.clear();
            self.rewind = rewind;
        }
        self.pages.push(page);
        self.scrolled = Some(frame_id);
        self.still = None;
        self.pick = None;
    }

    pub(super) fn tapped(&mut self, frame_id: u64, pick: Pick) {
        self.pick = Some((frame_id, pick));
    }

    /// The frame since which the list stands still. None while it moves after a swipe.
    fn still_since(&mut self, frame_id: u64, top: i32) -> Option<u64> {
        // The antialiased edge of a frame can be read one pixel apart.
        if let Some((_, since)) = self.still.filter(|(seen, _)| seen.abs_diff(top) <= 1) {
            return Some(since);
        }
        self.still = Some((top, frame_id));
        self.scrolled.is_none().then_some(frame_id)
    }

    /// What the header says about the last tap. None when the search goes on.
    fn judge(&mut self, frame_id: u64, header: Option<u32>) -> Option<ActionIntent> {
        let (sent, pick) = self.pick.as_ref()?;
        let waited = frame_id.saturating_sub(*sent);
        let changed = header.is_some() && pick.header.is_some() && header != pick.header;
        if waited < if changed { CONTINUE_RETRY_FRAMES } else { PICK_LOST_FRAMES } {
            return Some(wait("await selected trainee header"));
        }
        if !changed && !pick.repeated {
            return None;
        }
        if header.is_none() {
            return Some(wait("await selected trainee header"));
        }
        let (_, pick) = self.pick.take()?;
        self.refused.push((pick.page, pick.place));
        None
    }
}

impl PrepDeckState {
    pub(super) fn trainee(&mut self, obs: &PrepObservation) -> ActionIntent {
        let frame_id = self.frame_id;
        let search = &mut self.trainee;
        let Some(grid) = &obs.trainee_grid else {
            return wait("await trainee list");
        };
        // A tap on a moving list only stops it.
        let Some(since) = search.still_since(frame_id, grid.top) else {
            return wait("await trainee grid movement");
        };
        if let Some(intent) = search.judge(frame_id, obs.observed_trainee_id) {
            return intent;
        }
        let refused = |place| search.refused.iter().any(|(page, p)| *page == grid.page && *p == place);
        if let Some(&(place, point)) = grid.hits.iter().find(|(place, _)| !refused(*place)) {
            let pick = Pick {
                page: grid.page.clone(),
                place,
                header: obs.observed_trainee_id,
                repeated: search.pick.is_some(),
            };
            return self.propose(tap(point, "select configured trainee"), Dispatch::Trainee(pick));
        }
        if grid.unread && frame_id.saturating_sub(since) < CONTINUE_RETRY_FRAMES {
            return wait("await covered trainee card");
        }
        let seen = search.pages.contains(&grid.page);
        if seen && search.scrolled.is_some_and(|id| frame_id.saturating_sub(id) < CONTINUE_RETRY_FRAMES) {
            return wait("await trainee grid movement");
        }
        if search.pages.len() >= usize::from(grid.page_limit) || (seen && search.rewind) {
            return stop("configured trainee unavailable");
        }
        // The list opens at the selected trainee. Turn around once at the end.
        let rewind = search.rewind || seen;
        let mut swipe = grid.later;
        if rewind {
            std::mem::swap(&mut swipe.from, &mut swipe.to);
        }
        let reason = if rewind { "rewind trainee grid" } else { "search trainee grid" };
        self.propose(swipe.intent(reason), Dispatch::TraineePage(grid.page.clone(), rewind))
    }
}
