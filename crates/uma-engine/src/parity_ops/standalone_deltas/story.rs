use super::super::standalone_flows::stop;
use super::*;
use uma_vision::skill_scan::ScrollbarState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoryTerminalState {
    ChapterRead,
    CategoryComplete,
    AllComplete,
    LockedChapter,
}

#[derive(Debug, Clone, Copy)]
pub struct SideStoryEntry {
    pub target: Point,
    pub has_unclaimed_carrot: bool,
    pub unread: bool,
    pub locked: bool,
}

#[derive(Debug, Clone)]
pub struct SideStoryObs<'a> {
    pub frame_id: u64,
    pub entries: &'a [SideStoryEntry],
    pub confirm_modal_button: Option<Point>,
    pub scrollbar: ObservedScrollbar,
    pub content_sig: Option<u64>,
    pub scroll_down: Option<ScrollGesture>,
    pub terminal: Option<StoryTerminalState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideStoryOutcome {
    Act(ActionIntent),
    Terminal(StoryTerminalState),
    ReachedBottom,
    ConfirmTimeout,
}

/// Calibrated controls for this frame. An empty category filter permits manual entry.
#[derive(Debug, Clone, Copy, Default)]
pub struct StoryNavigation {
    pub category: Option<StoryCategory>,
    pub return_to_list: Option<Point>,
    pub next_category: Option<(StoryCategory, Point)>,
    pub playback: Option<Point>,
}

#[derive(Debug, Clone, Copy)]
enum Dispatch {
    Open { reward: bool, page: Option<u64>, target: Point },
    Confirm,
    Scroll(Option<u64>),
    Return,
    Switch,
}

#[derive(Debug, Clone)]
pub struct SideStoryScanner {
    cfg: SideStoryConfig,
    opened: Option<(Option<u64>, Point)>,
    category: Option<StoryCategory>,
    covered: Vec<StoryCategory>,
    local_carrot_hits: u8,
    consecutive_misses: u8,
    carrot_pass_marked: bool,
    awaiting_confirm: Option<u8>,
    scroll_steps: u16,
    unknown_boundaries: u16,
    before_scroll: Option<u64>,
    last_frame: Option<u64>,
    pending: Option<(ActionIntent, Dispatch)>,
    returning: bool,
    switching: bool,
    saw_top: bool,
}

impl SideStoryScanner {
    /// Without an active tool override the scanner has no authority to read.
    pub fn new(cfg: &SideStoryConfig) -> Self {
        Self {
            cfg: SideStoryConfig {
                carrot_confirm_max_retries: cfg.carrot_confirm_max_retries.clamp(1, 20),
                consecutive_carrot_hit_threshold: cfg.consecutive_carrot_hit_threshold.clamp(1, 10),
                max_scroll_steps: cfg.max_scroll_steps.clamp(1, 1000),
                ..cfg.clone()
            },
            opened: None,
            category: None,
            covered: Vec::new(),
            local_carrot_hits: 0,
            consecutive_misses: 0,
            carrot_pass_marked: false,
            awaiting_confirm: None,
            scroll_steps: 0,
            unknown_boundaries: 0,
            before_scroll: None,
            last_frame: None,
            pending: None,
            returning: false,
            switching: false,
            saw_top: false,
        }
    }

    pub const fn carrot_pass_marked(&self) -> bool {
        self.carrot_pass_marked
    }

    pub const fn local_carrot_hits(&self) -> u8 {
        self.local_carrot_hits
    }

    fn offer(&mut self, intent: ActionIntent, dispatch: Dispatch) -> SideStoryOutcome {
        self.pending = Some((intent.clone(), dispatch));
        SideStoryOutcome::Act(intent)
    }

    pub fn note_dispatched(&mut self, intent: &ActionIntent) {
        let Some((action, dispatch)) = self.pending.take() else { return };
        if action != *intent {
            return;
        }
        if matches!(dispatch, Dispatch::Open { reward: false, .. } | Dispatch::Scroll(_)) {
            self.consecutive_misses = self.consecutive_misses.saturating_add(1);
            if self.consecutive_misses >= 2 {
                self.local_carrot_hits = 0;
            }
        }
        match dispatch {
            Dispatch::Open { reward, page, target } => {
                self.opened = Some((page, target));
                self.awaiting_confirm = Some(0);
                if reward {
                    self.consecutive_misses = 0;
                    self.local_carrot_hits = self.local_carrot_hits.saturating_add(1);
                    self.carrot_pass_marked |= self.local_carrot_hits > self.cfg.consecutive_carrot_hit_threshold;
                }
            }
            Dispatch::Confirm => self.awaiting_confirm = None,
            Dispatch::Scroll(sig) => {
                self.scroll_steps += 1;
                self.before_scroll = sig;
            }
            Dispatch::Return => self.returning = true,
            Dispatch::Switch => self.switching = true,
        }
    }

    pub fn step(&mut self, obs: &SideStoryObs<'_>) -> SideStoryOutcome {
        self.step_with_navigation(StoryNavigation::default(), obs)
    }

    pub fn step_with_navigation(&mut self, nav: StoryNavigation, obs: &SideStoryObs<'_>) -> SideStoryOutcome {
        use SideStoryOutcome::{Act, ConfirmTimeout, ReachedBottom, Terminal};
        use StoryTerminalState::{AllComplete, CategoryComplete, ChapterRead, LockedChapter};

        if self.last_frame.is_some_and(|f| obs.frame_id <= f) {
            return Act(wait("await fresh story frame"));
        }
        self.last_frame = Some(obs.frame_id);
        self.pending = None;
        if nav.playback.is_some() || !obs.entries.is_empty() || obs.confirm_modal_button.is_some()
            || obs.terminal.is_some() || obs.scrollbar.effective_state() != ScrollbarState::Unknown
        {
            self.unknown_boundaries = 0;
        }
        let categories = &self.cfg.enabled_categories;
        if self.category != nav.category {
            self.category = nav.category;
            self.opened = None;
            self.awaiting_confirm = None;
            self.before_scroll = None;
            self.scroll_steps = 0;
            self.returning = false;
            self.switching = false;
            self.saw_top = false;
        }
        if !categories.is_empty() && !nav.category.is_some_and(|c| categories.contains(&c)) {
            return Act(wait("await selected story category"));
        }
        if nav.category.is_some_and(|c| self.covered.contains(&c)) {
            return self.next(nav);
        }
        if let Some(term) = obs.terminal {
            self.awaiting_confirm = None;
            match term {
                ChapterRead | LockedChapter => {
                    if self.returning {
                        return Act(wait("await chapter list"));
                    }
                    let Some(p) = nav.return_to_list else {
                        return Act(stop("missing story chapter return control"));
                    };
                    return self.offer(tap(p, "return to story list"), Dispatch::Return);
                }
                CategoryComplete => return self.finish(nav, Terminal(term)),
                AllComplete => return Terminal(term),
            }
        }
        self.returning = false;
        if let Some(p) = nav.playback
            && obs.confirm_modal_button.is_none()
        {
            self.awaiting_confirm = None;
            return Act(tap(p, "advance story"));
        }
        if let Some(retries) = self.awaiting_confirm {
            if let Some(p) = obs.confirm_modal_button {
                return self.offer(tap(p, "confirm story entry"), Dispatch::Confirm);
            }
            if retries >= self.cfg.carrot_confirm_max_retries {
                return ConfirmTimeout;
            }
            self.awaiting_confirm = Some(retries + 1);
            return Act(wait("await story confirm modal"));
        }
        if obs.confirm_modal_button.is_some() {
            return Act(wait("unowned story confirmation"));
        }
        if let Some(sig) = self.before_scroll.take()
            && obs.content_sig.is_none_or(|now| now == sig)
        {
            return Act(stop("story scroll movement unverified"));
        }
        let state = obs.scrollbar.effective_state();
        self.saw_top |= matches!(state, ScrollbarState::Bar { at_top: true, .. });
        let unlocked = || obs.entries.iter().filter(|e| !e.locked);
        if let Some((page, target)) = self.opened.take()
            && page == obs.content_sig
            && unlocked().any(|e| {
                e.target == target && (e.unread || (self.cfg.prioritize_carrot_rewards && e.has_unclaimed_carrot))
            })
        {
            return Act(stop("story entry did not change after return"));
        }
        if self.cfg.prioritize_carrot_rewards
            && let Some(e) = unlocked().find(|e| e.has_unclaimed_carrot)
        {
            return self.offer(
                tap(e.target, "open side story carrot reward"),
                Dispatch::Open { reward: true, page: obs.content_sig, target: e.target },
            );
        }
        if let Some(e) = unlocked().find(|e| e.unread) {
            return self.offer(
                tap(e.target, "open unread side story"),
                Dispatch::Open { reward: false, page: obs.content_sig, target: e.target },
            );
        }
        match state {
            ScrollbarState::Bar { .. } if nav.category.is_some() && !self.saw_top => {
                Act(stop("story category start unverified"))
            }
            ScrollbarState::NoBar | ScrollbarState::Bar { at_bottom: true, .. } => self.finish(nav, ReachedBottom),
            ScrollbarState::Unknown => {
                if self.unknown_boundaries >= self.cfg.max_scroll_steps {
                    return Act(stop("story list boundary unreadable"));
                }
                self.unknown_boundaries += 1;
                Act(wait("await verified story list boundary"))
            }
            ScrollbarState::Bar { .. } if self.scroll_steps >= self.cfg.max_scroll_steps => {
                Act(stop("story scroll limit exhausted"))
            }
            ScrollbarState::Bar { .. } if obs.content_sig.is_none() => Act(stop("missing story page identity")),
            ScrollbarState::Bar { .. } => match obs.scroll_down {
                Some(scroll) => {
                    self.offer(scroll.intent("scroll side story list"), Dispatch::Scroll(obs.content_sig))
                }
                None => Act(stop("missing story scroll gesture")),
            },
        }
    }

    fn finish(&mut self, nav: StoryNavigation, outcome: SideStoryOutcome) -> SideStoryOutcome {
        if let Some(category) = nav.category {
            self.covered.push(category);
            if self.cfg.enabled_categories.iter().any(|c| !self.covered.contains(c)) {
                return self.next(nav);
            }
        }
        outcome
    }

    fn next(&mut self, nav: StoryNavigation) -> SideStoryOutcome {
        if !self.switching
            && let Some((category, point)) = nav.next_category
            && self.cfg.enabled_categories.contains(&category)
            && !self.covered.contains(&category)
        {
            return self.offer(tap(point, "open next story category"), Dispatch::Switch);
        }
        SideStoryOutcome::Act(wait("await next enabled story category"))
    }
}
