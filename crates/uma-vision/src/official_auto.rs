//! Pages of the game's own automatic career, 自主训练养成. Every text comes from the client.
//! Recorded: both tabs of 最终确认, the running page, the dialog with the remaining time, the bubble
//! while it runs, the question about the race plan. Not recorded: the question of the start (one on
//! 24 Dec did not show it), everything after the end. Those pages are bound by their client texts only, so a page that differs stays unknown.
use crate::color_probe::{hsv, samples};
use crate::region::Crop;
use crate::{AnchoredRegion, OcrTextBox, is_green_button, is_white_button};
use uma_core::{AnchorZone, Frame, OfficialPolicy, StageRect, ViewportMapper};

type Point = (i32, i32);
const CONFIDENCE: f32 = 0.90;
const TITLE: &str = "自主训练养成";
const RUNNING: &str = "自主训练中";
const FINISHED: &str = "自主训练养成完成";
const STORED_PLANS: &str = "我的参赛计划";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CareerTab {
    Manual,
    Automatic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartTabs {
    /// The green tab. None while the two contradict each other.
    pub active: Option<CareerTab>,
    pub manual: Point,
    pub automatic: Point,
    /// Circles of the 自主训练方针, and which one is chosen.
    pub policies: Vec<(OfficialPolicy, Point)>,
    pub policy: Option<OfficialPolicy>,
    /// 编辑 beside 参赛计划.
    pub edit_plan: Option<Point>,
}

/// 我的参赛计划 with its number and 启用. The button above that one overwrites the plan and is never bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPlan {
    pub number: u8,
    /// Where its title stands, to tell a list at rest from a moving one.
    pub y: i32,
    pub load: Option<Point>,
}

/// A finger's way through the list, a little less than one plan, clear of every button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanList {
    pub upper: Point,
    pub lower: Point,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfficialPage {
    Start(StartTabs),
    StartQuestion { accept: Option<Point>, cancel: Option<Point> },
    /// Whether to read a stored plan, with the number of that plan.
    RacePlanQuestion { number: Option<u8>, accept: Option<Point>, cancel: Option<Point> },
    /// The calendar behind 编辑, with the way to the stored plans.
    RacePlan { stored: Option<Point>, close: Option<Point> },
    /// The plans the player has stored, those in view.
    StoredPlans { plans: Vec<StoredPlan>, list: PlanList, close: Option<Point> },
    /// 启用 over a schedule that is not empty: this plan would replace the current races, not a stored plan.
    PlanOverwrite { number: Option<u8>, accept: Option<Point>, cancel: Option<Point> },
    /// 参加的赛事设定完成, the answer to 启用. It also names the races that could not be booked.
    PlanLoaded { close: Option<Point> },
    /// Opened from home. Its 删除数据 is never bound.
    Dialog { remaining_secs: Option<u32>, cancel: Option<Point>, open: Option<Point> },
    /// The career plays on its own page.
    Running { remaining_secs: u32 },
    /// Over: the finished dialog or the result list.
    Finished { confirm: Option<Point> },
    HomeRunning,
    HomeFinished,
}

impl OfficialPage {
    /// One dialog after another is progress, though the scene stays the same.
    pub const fn tag(&self) -> u16 {
        match self {
            Self::Start(_) | Self::HomeRunning | Self::HomeFinished => 0,
            Self::StartQuestion { .. } => 1,
            Self::RacePlanQuestion { .. } => 2,
            Self::Dialog { .. } => 3,
            Self::Running { .. } => 4,
            Self::Finished { .. } => 5,
            Self::RacePlan { .. } => 6,
            Self::StoredPlans { .. } => 7,
            Self::PlanLoaded { .. } => 8,
            Self::PlanOverwrite { .. } => 9,
        }
    }
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '?' | '？' | '!' | '！' | '.' | '·' | '…' | '。' | '“' | '”' | '"')).collect()
}

fn union(a: StageRect, b: StageRect) -> StageRect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    StageRect {
        x, y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

/// `b` continues `a`, on the same line or on the line below.
fn follows(a: StageRect, b: StageRect) -> bool {
    let gap = |end: u32, start: u32| start + a.height / 2 >= end && start < end + a.height;
    let same_line = (a.y + a.height / 2).abs_diff(b.y + b.height / 2) <= a.height / 2;
    let below = a.x < b.x + b.width && b.x < a.x + a.width;
    same_line && gap(a.x + a.width, b.x) || below && b.y > a.y && gap(a.y + a.height, b.y)
}

struct Reader<'a> {
    frame: &'a Frame,
    mapper: &'a ViewportMapper,
    boxes: &'a [OcrTextBox],
}

impl Reader<'_> {
    fn texts(&self) -> impl Iterator<Item = (String, StageRect)> + '_ {
        self.boxes.iter().filter_map(|b| Some((compact(b.confident_text(CONFIDENCE)?), b.rect_px)))
    }

    /// Exactly this label, in one piece or in two.
    fn label(&self, wanted: &str, place: impl Fn(StageRect) -> bool) -> Option<StageRect> {
        let texts: Vec<_> = self.texts().filter(|(_, r)| place(*r)).collect();
        texts.iter().find(|(text, _)| text == wanted).map(|(_, r)| *r).or_else(|| {
            texts.iter().find_map(|(head, a)| {
                let rest = wanted.strip_prefix(head.as_str()).filter(|_| !head.is_empty())?;
                texts.iter().find(|(tail, b)| tail == rest && follows(*a, *b)).map(|(_, b)| union(*a, *b))
            })
        })
    }

    fn has(&self, wanted: &str) -> bool {
        self.label(wanted, |_| true).is_some()
    }

    /// The only button with this label in the lower half.
    fn button(&self, wanted: &str, green: bool) -> Option<Point> {
        self.button_rect(wanted, green).map(center)
    }

    fn button_rect(&self, wanted: &str, green: bool) -> Option<StageRect> {
        let half = self.mapper.stage.y + self.mapper.stage.height / 2;
        let mut hits = self.texts().filter(|(text, r)| {
            text == wanted && r.y > half
                && if green { is_green_button(self.frame, *r) } else { is_white_button(self.frame, *r) }
        });
        let (_, rect) = hits.next()?;
        hits.next().is_none().then_some(rect)
    }

    /// 还有 0:35:58 beside 剩余时间. The clock in front of it is read as a stray sign.
    fn remaining(&self) -> Option<u32> {
        let label = self.label("剩余时间", |_| true)?;
        let beside = |r: StageRect| center(r).1.abs_diff(center(label).1) <= 2 * label.height;
        let mut read = self.texts().filter(|(_, r)| beside(*r)).filter_map(|(text, rect)| {
            let (_, time) = ["还有", "剩余"].iter().find_map(|word| text.split_once(word))?;
            if !time.is_empty() {
                return seconds(time);
            }
            self.texts().find(|(_, r)| r.x > rect.x && follows(rect, *r)).and_then(|(time, _)| seconds(&time))
        });
        let first = read.next()?;
        read.all(|other| other == first).then_some(first)
    }

    fn tabs(&self) -> Option<StartTabs> {
        let stage = self.mapper.stage;
        let row = AnchoredRegion { corners: [0.0, 0.12, 1.0, 0.24], zone: AnchorZone::Scale }.pixels(self.mapper)?;
        let in_row = |r: StageRect| (row.y..row.y + row.height).contains(&(r.y + r.height / 2));
        let manual = self.label("普通养成", in_row)?;
        let automatic = self.label(TITLE, |r| in_row(r) && r.x > manual.x + manual.width)?;
        // The strip is low, so only the ground of the label itself belongs to the tab.
        let active = match [manual, automatic].map(|r| lit(self.frame, r, 40, 40)) {
            [Some(true), Some(false)] => Some(CareerTab::Manual),
            [Some(false), Some(true)] => Some(CareerTab::Automatic),
            _ => None,
        };
        let mut tabs = StartTabs {
            active, manual: center(manual), automatic: center(automatic), policies: Vec::new(), policy: None, edit_plan: None,
        };
        tabs.edit_plan = self.label("参赛计划", |r| r.y > automatic.y).and_then(|plan| {
            let beside = |r: StageRect| r.x > plan.x + plan.width && center(r).1.abs_diff(center(plan).1) <= 2 * plan.height;
            self.label("编辑", beside).filter(|&r| is_white_button(self.frame, r)).map(center)
        });
        let Some(header) = self.label("自主训练方针", |r| r.y > automatic.y) else { return Some(tabs) };
        let below = |r: StageRect| r.y > header.y + header.height / 2 && r.y < header.y + stage.height * 16 / 100;
        let mut chosen = Vec::new();
        for (policy, label) in [
            (OfficialPolicy::Balanced, "重视平衡"), (OfficialPolicy::Stamina, "重视耐力"), (OfficialPolicy::Sprint, "重视短途赛"),
        ] {
            // The circle stands left of its two lines.
            let Some(text) = self.label(label, below) else { continue };
            let (width, height) = (stage.width / 10, stage.height * 55 / 1000);
            let Some(x) = text.x.checked_sub(width + stage.width / 100) else { continue };
            let circle = StageRect { x, y: (text.y + text.height / 2).saturating_sub(height / 2), width, height };
            tabs.policies.push((policy, center(circle)));
            // The chosen circle is taken to be filled green, the others are grey rings on white.
            chosen.push((policy, lit(self.frame, circle, 15, 90)));
        }
        // A choice counts only when all three circles agree on it.
        let on: Vec<_> = chosen.iter().filter(|(_, on)| *on == Some(true)).collect();
        if let [(policy, _)] = on[..] && chosen.len() == 3 && chosen.iter().all(|(_, on)| on.is_some()) {
            tabs.policy = Some(*policy);
        }
        Some(tabs)
    }
}

impl Reader<'_> {
    fn first_plan(&self) -> Option<u8> {
        self.stored_plans().first().map(|plan| plan.number)
    }

    fn stored_plans(&self) -> Vec<StoredPlan> {
        let height = self.mapper.stage.height;
        self.texts().filter_map(|(text, title)| {
            // Below the list stands the name of the plan that the game offers by itself.
            let number = text.strip_prefix(STORED_PLANS).filter(|_| title.y < height * 82 / 100)?.parse().ok()?;
            let own = |r: StageRect| (height * 5 / 100..height * 14 / 100).contains(&r.y.saturating_sub(title.y));
            let load = self.label("启用", own).filter(|&r| is_green_button(self.frame, r)).map(center);
            Some(StoredPlan { number, y: center(title).1, load })
        }).collect()
    }
}

fn center(r: StageRect) -> Point {
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}

/// Green, or pale without any green. The two shares are percent of the place.
pub(crate) fn lit(frame: &Frame, rect: StageRect, green_share: u32, pale_share: u32) -> Option<bool> {
    let crop = Crop::new(frame, rect)?;
    let (mut green, mut pale, mut total) = (0, 0, 0);
    for color in samples(&crop).map(hsv) {
        green += u32::from((65.0..=125.0).contains(&color.h_deg) && color.s >= 0.45 && color.v >= 0.65);
        pale += u32::from(color.s <= 0.15 && color.v >= 0.70);
        total += 1;
    }
    match (green * 100, pale * 100) {
        (green, _) if green >= total * green_share => Some(true),
        (green, pale) if green <= total && pale >= total * pale_share => Some(false),
        _ => None,
    }
}

fn seconds(text: &str) -> Option<u32> {
    let mut parts = text.split([':', '：']);
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    let read = |part: &str, len: std::ops::RangeInclusive<usize>, max: u32| {
        (len.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())?
            .filter(|&n| n < max)
    };
    // A career takes about 50 minutes, so two hours or more is a misread digit.
    let total = read(hours, 1..=2, 2)? * 3600 + read(minutes, 2..=2, 60)? * 60 + read(seconds, 2..=2, 60)?;
    parts.next().is_none().then_some(total)
}

/// The two tabs of 最终确认, on the page that the caller knows by its title.
pub fn start_tabs(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<OfficialPage> {
    Reader { frame, mapper, boxes }.tabs().map(OfficialPage::Start)
}

/// The bubble over 养成 on home. While something else is there, nothing is said.
pub fn home_bubble(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<OfficialPage> {
    let page = Reader { frame, mapper, boxes };
    if page.has(FINISHED) {
        Some(OfficialPage::HomeFinished)
    } else {
        page.has(RUNNING).then_some(OfficialPage::HomeRunning)
    }
}

/// A dialog of the automatic career, by its title or its question.
pub fn dialog(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<OfficialPage> {
    let page = Reader { frame, mapper, boxes };
    let cancel = || page.button("取消", false);
    if page.has("自主训练养成开始确认") {
        return Some(OfficialPage::StartQuestion { accept: page.button("确定", true), cancel: cancel() });
    }
    // The first is the one on the screen, the other stands in the client as well.
    if page.has("确定要读取我的参赛计划吗") || page.has("要载入这份我的参赛计划吗") {
        return Some(OfficialPage::RacePlanQuestion { number: page.first_plan(), accept: page.button("确定", true), cancel: cancel() });
    }
    if page.has("当前比赛预约信息将被覆盖是否确认执行") {
        return Some(OfficialPage::PlanOverwrite { number: page.first_plan(), accept: page.button("启用", true), cancel: cancel() });
    }
    if page.has("参加的赛事设定完成") && page.has("已读取我的参赛计划") {
        return Some(OfficialPage::PlanLoaded { close: page.button("关闭", false) });
    }
    let title = |r: StageRect| r.y < mapper.stage.y + mapper.stage.height / 10;
    if page.label("参赛计划", title).is_some() {
        return Some(OfficialPage::RacePlan { stored: page.button(STORED_PLANS, true), close: page.button("关闭", false) });
    }
    if page.label(STORED_PLANS, title).is_some() {
        let stage = mapper.stage;
        let at = |y: u32| ((stage.x + stage.width * 30 / 100) as i32, (stage.y + stage.height * y / 100) as i32);
        return Some(OfficialPage::StoredPlans {
            plans: page.stored_plans(), list: PlanList { upper: at(49), lower: at(70) }, close: page.button("关闭", false),
        });
    }
    let confirm = || page.button_rect("确定", true).or_else(|| page.button_rect("确定", false));
    let open = page.button("前往养成", true);
    if page.has("自主训练养成结果") {
        return Some(OfficialPage::Finished { confirm: confirm().map(center) });
    }
    // The bubble on home has the same text, and it stands below the button of a dialog there.
    let owned = confirm().filter(|button| page.label(FINISHED, |r| r.y < button.y).is_some()).map(center);
    if let Some(at) = open.filter(|_| page.has(FINISHED)).or(owned) {
        return Some(OfficialPage::Finished { confirm: Some(at) });
    }
    (open.is_some() && page.has(TITLE) && page.has("剩余时间"))
        .then(|| OfficialPage::Dialog { remaining_secs: page.remaining(), cancel: cancel(), open })
}

/// The page on which the career plays. It has no title, only 剩余时间 with a time at the bottom,
/// so ask only when no other page was recognised.
pub fn running_page(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<OfficialPage> {
    let bottom = mapper.stage.y + mapper.stage.height * 80 / 100;
    let boxes: Vec<_> = boxes.iter().filter(|b| b.rect_px.y >= bottom).cloned().collect();
    let page = Reader { frame, mapper, boxes: &boxes };
    page.remaining().map(|remaining_secs| OfficialPage::Running { remaining_secs })
}

#[cfg(test)]
#[path = "official_auto_tests.rs"]
mod tests;
