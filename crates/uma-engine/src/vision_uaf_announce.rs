//! Follow the conditions through the text of the events, so that the trainee
//! page is opened only when an announcement was missed or left something open.
use crate::vision_career::VisionCareerTracker;
use crate::vision_uaf_conditions::UafConditions;
use uma_core::SceneId;
use uma_vision::event_panel::{ConditionNews, EventPanel, condition_news};
use uma_vision::trainee_conditions::{CHARMING, CLUMSY, POSITIVE, PRACTICE_GOOD};

/// The game holds an announcement for 0.9 s or longer. A stretch of this length
/// without a picture, or with a text that was not read, can hide one.
const BLIND_MS: u64 = 800;
/// No event gets from a page of the turn to the end of an announcement in this time.
const PAGE_MS: u64 = 2_000;

#[derive(Debug, Default)]
pub(crate) struct EventText {
    last_ms: u64,
    /// When a page of the turn was last recognised.
    page_ms: u64,
    panel: Option<Shown>,
    /// A panel came after the last page of the turn. `true` once an effect was read.
    event: Option<bool>,
    /// An announcement may have passed unread since that page.
    missed: bool,
    /// An event asked for a choice and its result has not been read yet.
    asked: bool,
    /// The player acts and taps through the texts. The conditions on record then stay in use.
    pub(crate) by_hand: bool,
    /// They were kept although a text went unread.
    stale: bool,
    /// Whether the infirmary was lit when they were known.
    ill: Option<bool>,
}

#[derive(Debug)]
struct Shown {
    text: EventPanel,
    /// The last picture without an unread effect.
    since_ms: u64,
    read: bool,
}

impl EventText {
    fn blind(&mut self, ms: u64) -> bool {
        let last = std::mem::replace(&mut self.last_ms, ms);
        ms.saturating_sub(last) >= BLIND_MS && ms.saturating_sub(self.page_ms) >= PAGE_MS
    }

    /// Lines arrive one by one, so an announcement can outlast several texts.
    fn show(&mut self, text: Option<EventPanel>, before: u64, ms: u64) {
        let since_ms = match self.panel.take() {
            Some(old) if !old.read => {
                self.missed |= ms.saturating_sub(old.since_ms) >= BLIND_MS;
                old.since_ms
            }
            _ => before,
        };
        self.panel = text.map(|text| Shown { read: !text.has_effects(), text, since_ms });
    }

    pub(crate) fn note_page(&mut self) {
        self.page_ms = self.last_ms;
    }

    /// Whether a condition may have changed unnoticed since the last page of the turn.
    /// Without an event between two pages of one turn a pause hides nothing.
    fn settle(&mut self, next_turn: bool) -> bool {
        let event = self.event.take();
        let missed = std::mem::take(&mut self.missed);
        let asked = std::mem::take(&mut self.asked);
        asked || if next_turn { missed || event != Some(true) } else { missed && event.is_some() }
    }
}

impl UafConditions {
    /// `None` when the line leaves the model's three values open.
    fn after(self, line: &str, by_hand: bool) -> Option<Self> {
        use ConditionNews::{Cured, Gained, Held, Unclear};
        let Some(news) = condition_news(line) else {
            // 积极乐观 is consumed by preventing a loss. Only an explicit
            // rise rules that out. Automatic play still verifies the status.
            if self.positive && line.contains("干劲") {
                let message = line.strip_suffix(['。', '！', '!']).unwrap_or(line);
                return (by_hand && matches!(message, "干劲有所提高" | "干劲上升了")).then_some(self);
            }
            return Some(self);
        };
        match news {
            Gained(CHARMING) | Held(CHARMING) => Some(Self { charming: true, ..self }),
            Cured(CHARMING) => Some(Self { charming: false, ..self }),
            Gained(POSITIVE) | Held(POSITIVE) => Some(Self { positive: true, ..self }),
            Cured(POSITIVE) => Some(Self { positive: false, ..self }),
            Gained(CLUMSY) if self.failure_bias == 0 => Some(Self { failure_bias: 2, ..self }),
            Held(CLUMSY) if self.failure_bias == 2 => Some(self),
            Cured(CLUMSY) if self.failure_bias == 2 => Some(Self { failure_bias: 0, ..self }),
            // The text does not tell the two levels of 善于练习 apart.
            Gained(CLUMSY | PRACTICE_GOOD) | Held(CLUMSY | PRACTICE_GOOD) | Cured(CLUMSY | PRACTICE_GOOD) | Unclear => None,
            Gained(_) | Held(_) | Cured(_) => Some(self),
        }
    }
}

fn is_turn_page(scene: SceneId) -> bool {
    matches!(scene, SceneId::CultivationLobby | SceneId::Training | SceneId::SkillPurchase | SceneId::RaceEntry
        | SceneId::UafConsultation | SceneId::UafSportOverview)
}

impl VisionCareerTracker {
    /// The automatic career looks for itself, so it takes over nothing that is in doubt.
    pub(crate) fn end_by_hand(&mut self) {
        let text = &mut self.uaf.event_text;
        text.by_hand = false;
        if std::mem::take(&mut text.stale) {
            self.forget_conditions();
        }
    }

    pub(crate) fn conditions_read(&mut self) {
        let text = &mut self.uaf.event_text;
        (text.stale, text.ill) = (false, None);
    }

    fn forget_conditions(&mut self) {
        if let Some(b) = &mut self.bundle && b.conditions.take().is_some() {
            b.input_rev += 1;
        }
    }

    /// The infirmary lights up with the first bad condition and goes out with the last. That is
    /// a change for certain, unlike a text that went by.
    pub(crate) fn observe_infirmary(&mut self, lit: Option<bool>) {
        let text = &mut self.uaf.event_text;
        let Some(lit) = lit.filter(|_| text.by_hand) else { return };
        if text.ill.replace(lit).is_some_and(|before| before != lit) {
            text.ill = None;
            self.forget_conditions();
        }
    }

    /// Runs on every picture, settled or not. `read` gives the effects of a new text that stands still.
    pub(crate) fn observe_event_text(
        &mut self, ms: u64, panel: Option<EventPanel>,
        read: impl FnOnce(&EventPanel) -> Option<Vec<String>>,
    ) {
        let text = &mut self.uaf.event_text;
        let before = text.last_ms;
        text.missed |= text.blind(ms);
        if panel.is_some() {
            text.event.get_or_insert(false);
        }
        let still = panel.as_ref().zip(text.panel.as_ref()).is_some_and(|(new, old)| new.same_text(&old.text));
        if !still {
            text.show(panel, before, ms);
        }
        let Some(b) = self.bundle.as_mut() else { return };
        if still && (b.conditions.is_some() || text.by_hand)
            && let Some(shown) = text.panel.as_mut().filter(|p| !p.read)
            && let Some(lines) = read(&shown.text)
        {
            shown.read = true;
            text.event = Some(true);
            text.asked = false;
            let Some(known) = b.conditions else { return };
            let next = lines.iter().try_fold(known, |c, line| c.after(line, text.by_hand));
            if next != Some(known) {
                b.conditions = next;
                b.input_rev += 1;
            }
        }
    }

    /// `turn` is the date on this page, if it can be read.
    pub(crate) fn observe_event_page(&mut self, scene: SceneId, turn: Option<u16>) {
        let text = &mut self.uaf.event_text;
        if is_turn_page(scene) {
            text.note_page();
        }
        let next_turn = self.bundle.as_ref().zip(turn).map(|(b, turn)| b.turn != turn);
        let due = match next_turn {
            Some(true) => text.settle(true),
            Some(false) if matches!(scene, SceneId::CultivationLobby | SceneId::Training) => text.settle(false),
            _ => false,
        };
        // A new turn can open with a choice of its own.
        text.asked |= scene == SceneId::EventChoice;
        if due && text.by_hand && next_turn.is_some() {
            text.stale = true;
        } else if due {
            self.forget_conditions();
        }
    }
}

#[cfg(test)]
#[path = "vision_uaf_announce_tests.rs"]
mod tests;
