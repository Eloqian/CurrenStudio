//! Deterministic native `显示设置 → 筛选` popup automation and calibrated CN geometry.

use uma_core::{
    ActionIntent, AnchorZone, LegacyBlueStat, LegacyFavoriteMark, LegacyNativeFilterConfig,
    LegacyRedAptitude, LegacyStarFloor, SceneId, ViewportMapper, viewport::CANONICAL_HEIGHT,
    viewport::CANONICAL_WIDTH,
};

use super::ListSwipe;
use super::prep::LegacyList;
use super::{tap, wait};
use crate::flow::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyFilterTab {
    Sort,
    Filter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyFilterSection {
    TopFactors,
    MiddleUnique,
    BottomFavorites,
}

impl LegacyFilterSection {
    const ALL: [Self; 3] = [Self::TopFactors, Self::MiddleUnique, Self::BottomFavorites];

    const fn index(self) -> usize {
        match self {
            Self::TopFactors => 0,
            Self::MiddleUnique => 1,
            Self::BottomFavorites => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyToggleControl {
    pub checked: bool,
    pub target: Point,
}

#[derive(Debug, Clone, Default)]
pub struct LegacyFilterModalObservation {
    pub active_tab: Option<LegacyFilterTab>,
    pub active_list: Option<LegacyList>,
    pub visible_section: Option<LegacyFilterSection>,
    pub filter_tab_button: Option<Point>,
    pub reset_button: Option<Point>,
    pub confirm_button: Option<Point>,
    pub scroll_down: Option<ListSwipe>,
    pub scroll_up: Option<ListSwipe>,
    pub blue_stats: [Option<LegacyToggleControl>; 5],
    pub blue_stars: [Option<LegacyToggleControl>; 3],
    pub blue_include_ancestors: Option<LegacyToggleControl>,
    pub red_aptitudes: [Option<LegacyToggleControl>; 10],
    pub red_stars: [Option<LegacyToggleControl>; 3],
    pub red_include_ancestors: Option<LegacyToggleControl>,
    pub unique_picker_button: Option<Point>,
    pub unique_selected_trainee_id: Option<u32>,
    pub unique_stars: [Option<LegacyToggleControl>; 3],
    pub unique_include_ancestors: Option<LegacyToggleControl>,
    pub favorite_marks: [Option<LegacyToggleControl>; 16],
    pub unique_picker_open: bool,
    pub unique_target_button: Option<Point>,
    pub unique_picker_confirm_button: Option<Point>,
}

/// Calibrated CN 2.0.2 normalized `[0..1]` anchors for the in-game `显示设置 → 筛选` popup.
pub struct LegacyFilterModalGeometry;

impl LegacyFilterModalGeometry {
    pub const FILTER_TAB_NORM: (f64, f64) = (0.735, 0.106);
    pub const RESET_FLOATING_NORM: (f64, f64) = (0.742, 0.830);
    pub const RESET_INLINE_NORM: (f64, f64) = (0.742, 0.808);
    pub const CANCEL_NORM: (f64, f64) = (0.281, 0.923);
    pub const CONFIRM_NORM: (f64, f64) = (0.719, 0.923);
    pub const SCROLL_DOWN_FROM: (f64, f64) = (0.500, 0.720);
    pub const SCROLL_DOWN_TO: (f64, f64) = (0.500, 0.250);
    pub const SCROLL_UP_FROM: (f64, f64) = (0.500, 0.250);
    pub const SCROLL_UP_TO: (f64, f64) = (0.500, 0.720);
    pub const UNIQUE_PICKER_NORM: (f64, f64) = (0.852, 0.365);

    const COL_X: [f64; 3] = [0.090, 0.400, 0.710];

    pub fn to_point(mapper: &ViewportMapper, norm_x: f64, norm_y: f64) -> Point {
        mapper.to_device(
            norm_x * f64::from(CANONICAL_WIDTH),
            norm_y * f64::from(CANONICAL_HEIGHT),
            AnchorZone::Scale,
        )
    }

    pub fn blue_stat_norm(stat: LegacyBlueStat) -> (f64, f64) {
        let idx = stat.index();
        (Self::COL_X[idx % 3], if idx < 3 { 0.205 } else { 0.259 })
    }

    pub fn blue_star_norm(floor: LegacyStarFloor) -> (f64, f64) {
        (Self::COL_X[star_index(floor)], 0.334)
    }

    pub fn blue_ancestors_norm() -> (f64, f64) {
        (0.095, 0.393)
    }

    pub fn red_aptitude_norm(apt: LegacyRedAptitude) -> (f64, f64) {
        const ROW_Y: [f64; 4] = [0.530, 0.584, 0.638, 0.692];
        let idx = apt.index();
        (Self::COL_X[idx % 3], ROW_Y[idx / 3])
    }

    pub fn red_star_norm(floor: LegacyStarFloor) -> (f64, f64) {
        (Self::COL_X[star_index(floor)], 0.775)
    }

    pub fn red_ancestors_norm() -> (f64, f64) {
        (0.095, 0.834)
    }

    pub fn unique_star_norm(floor: LegacyStarFloor) -> (f64, f64) {
        (Self::COL_X[star_index(floor)], 0.425)
    }

    pub fn unique_ancestors_norm() -> (f64, f64) {
        (0.095, 0.484)
    }

    pub fn favorite_mark_norm(mark: LegacyFavoriteMark) -> (f64, f64) {
        const ROW_Y: [f64; 6] = [0.368, 0.422, 0.476, 0.530, 0.584, 0.638];
        let idx = mark.grid_index();
        (Self::COL_X[idx % 3], ROW_Y[idx / 3])
    }

    pub fn swipe(mapper: &ViewportMapper, from: (f64, f64), to: (f64, f64)) -> ListSwipe {
        ListSwipe {
            from: Self::to_point(mapper, from.0, from.1),
            to: Self::to_point(mapper, to.0, to.1),
            duration_ms: 280,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAction {
    Reset { list_idx: usize },
    Confirm { list_idx: usize },
}

/// Tracks per-run native legacy filter progress for Own (`0`) and Friend (`1`) rosters.
#[derive(Debug, Default)]
pub struct LegacyFilterState {
    run_id: Option<String>,
    reset_done: [bool; 2],
    section_confirmed: [[bool; 3]; 2],
    applied: [bool; 2],
    pending: Option<(PendingAction, &'static str)>,
}

impl LegacyFilterState {
    pub fn sync_run(&mut self, run_id: &str, scene: SceneId) {
        if self.run_id.as_deref() != Some(run_id) || scene == SceneId::PrepScenario {
            *self = Self {
                run_id: Some(run_id.to_owned()),
                ..Self::default()
            };
        }
    }

    pub fn revert_unsent(&mut self, intent: &ActionIntent) {
        let Some((pending_kind, expected_reason)) = self.pending.take() else {
            return;
        };
        let matches = matches!(intent, ActionIntent::Tap { reason, .. } if reason == expected_reason);
        if !matches {
            return;
        }
        match pending_kind {
            PendingAction::Reset { list_idx } => {
                self.reset_done[list_idx] = false;
                self.section_confirmed[list_idx] = [false; 3];
            }
            PendingAction::Confirm { list_idx } => {
                self.applied[list_idx] = false;
            }
        }
    }

    pub fn decide(
        &mut self,
        list: LegacyList,
        cfg: &LegacyNativeFilterConfig,
        filter_button: Option<Point>,
        modal: Option<&LegacyFilterModalObservation>,
    ) -> Option<ActionIntent> {
        self.pending = None;
        if !cfg.is_active() {
            return None;
        }
        let li = list.index();
        if self.applied[li] && modal.is_none() {
            return None;
        }
        let Some(m) = modal else {
            return Some(filter_button.map_or_else(
                || wait("await legacy filter button"),
                |p| tap(p, "open native legacy filter"),
            ));
        };
        if m.unique_picker_open {
            let Some(target) = cfg.unique_trainee_id else {
                return Some(wait("await configured unique factor trainee"));
            };
            return Some(if m.unique_selected_trainee_id == Some(target) {
                m.unique_picker_confirm_button.map_or_else(
                    || wait("await unique factor confirm button"),
                    |p| tap(p, "confirm unique factor trainee"),
                )
            } else {
                m.unique_target_button.map_or_else(
                    || wait("await unique factor trainee option"),
                    |p| tap(p, "select unique factor trainee"),
                )
            });
        }

        if m.active_tab != Some(LegacyFilterTab::Filter) {
            return Some(m.filter_tab_button.map_or_else(
                || wait("await legacy filter tab"),
                |p| tap(p, "switch to legacy filter tab"),
            ));
        }
        if cfg.reset_before_apply && !self.reset_done[li] {
            return Some(match m.reset_button {
                Some(p) => {
                    const REASON: &str = "reset native legacy filter";
                    self.reset_done[li] = true;
                    self.section_confirmed[li] = [false; 3];
                    self.pending = Some((PendingAction::Reset { list_idx: li }, REASON));
                    tap(p, REASON)
                }
                None => wait("await legacy filter reset button"),
            });
        }
        if let Some(sec) = m.visible_section
            && first_diff_in_section(cfg, m, sec).is_none()
            && section_is_satisfied(cfg, m, sec)
        {
            self.section_confirmed[li][sec.index()] = true;
        }

        for sec in LegacyFilterSection::ALL {
            if let Some((pt, reason)) = first_diff_in_section(cfg, m, sec) {
                self.section_confirmed[li][sec.index()] = false;
                return Some(tap(pt, reason));
            }
            if section_needs_visit(cfg, sec) && !self.section_confirmed[li][sec.index()] {
                if m.visible_section == Some(sec) {
                    return Some(wait("await controls inside legacy filter section"));
                }
                return Some(scroll_toward(m, sec));
            }
        }

        Some(match m.confirm_button {
            Some(p) => {
                const REASON: &str = "confirm native legacy filter";
                self.applied[li] = true;
                self.pending = Some((PendingAction::Confirm { list_idx: li }, REASON));
                tap(p, REASON)
            }
            None => wait("await legacy filter confirm button"),
        })
    }
}

const fn star_index(floor: LegacyStarFloor) -> usize {
    match floor {
        LegacyStarFloor::Any => 0,
        LegacyStarFloor::AtLeast2 => 1,
        LegacyStarFloor::Only3 => 2,
    }
}

fn section_needs_visit(cfg: &LegacyNativeFilterConfig, sec: LegacyFilterSection) -> bool {
    match sec {
        LegacyFilterSection::TopFactors => {
            !cfg.blue_stats.is_empty()
                || cfg.blue_min_stars != LegacyStarFloor::Any
                || cfg.blue_include_ancestors
                || !cfg.red_aptitudes.is_empty()
                || cfg.red_min_stars != LegacyStarFloor::Any
                || cfg.red_include_ancestors
        }
        LegacyFilterSection::MiddleUnique => {
            cfg.unique_trainee_id.is_some()
                || cfg.unique_min_stars != LegacyStarFloor::Any
                || cfg.unique_include_ancestors
        }
        LegacyFilterSection::BottomFavorites => !cfg.favorite_marks.is_empty(),
    }
}

fn checkboxes_satisfied(
    controls: &[Option<LegacyToggleControl>],
    indices: impl Iterator<Item = usize>,
) -> bool {
    let mut all_present = true;
    for idx in indices {
        all_present &= controls.get(idx).and_then(|c| *c).is_some_and(|c| c.checked);
    }
    all_present
}

fn star_satisfied(controls: &[Option<LegacyToggleControl>; 3], desired: LegacyStarFloor) -> bool {
    desired == LegacyStarFloor::Any
        || controls[star_index(desired)].is_some_and(|c| c.checked)
}

fn section_is_satisfied(
    cfg: &LegacyNativeFilterConfig,
    m: &LegacyFilterModalObservation,
    sec: LegacyFilterSection,
) -> bool {
    match sec {
        LegacyFilterSection::TopFactors => {
            checkboxes_satisfied(&m.blue_stats, cfg.blue_stats.iter().map(|s| s.index()))
                && star_satisfied(&m.blue_stars, cfg.blue_min_stars)
                && (!cfg.blue_include_ancestors
                    || m.blue_include_ancestors.is_some_and(|c| c.checked))
                && checkboxes_satisfied(
                    &m.red_aptitudes,
                    cfg.red_aptitudes.iter().map(|a| a.index()),
                )
                && star_satisfied(&m.red_stars, cfg.red_min_stars)
                && (!cfg.red_include_ancestors
                    || m.red_include_ancestors.is_some_and(|c| c.checked))
        }
        LegacyFilterSection::MiddleUnique => {
            cfg.unique_trainee_id
                .is_none_or(|id| m.unique_selected_trainee_id == Some(id))
                && star_satisfied(&m.unique_stars, cfg.unique_min_stars)
                && (!cfg.unique_include_ancestors
                    || m.unique_include_ancestors.is_some_and(|c| c.checked))
        }
        LegacyFilterSection::BottomFavorites => checkboxes_satisfied(
            &m.favorite_marks,
            cfg.favorite_marks.iter().map(|mk| mk.grid_index()),
        ),
    }
}

fn first_checkbox_diff(
    controls: &[Option<LegacyToggleControl>],
    desired: impl Fn(usize) -> bool,
) -> Option<Point> {
    controls.iter().enumerate().find_map(|(idx, slot)| {
        let ctrl = (*slot)?;
        (ctrl.checked != desired(idx)).then_some(ctrl.target)
    })
}

fn first_star_diff(
    controls: &[Option<LegacyToggleControl>; 3],
    desired: LegacyStarFloor,
) -> Option<Point> {
    let ctrl = controls[star_index(desired)]?;
    (!ctrl.checked).then_some(ctrl.target)
}

fn first_toggle_diff(slot: Option<LegacyToggleControl>, desired: bool) -> Option<Point> {
    let ctrl = slot?;
    (ctrl.checked != desired).then_some(ctrl.target)
}

fn first_diff_in_section(
    cfg: &LegacyNativeFilterConfig,
    m: &LegacyFilterModalObservation,
    sec: LegacyFilterSection,
) -> Option<(Point, &'static str)> {
    match sec {
        LegacyFilterSection::TopFactors => {
            if let Some(p) = first_checkbox_diff(&m.blue_stats, |idx| {
                cfg.blue_stats.iter().any(|s| s.index() == idx)
            }) {
                return Some((p, "toggle legacy blue factor"));
            }
            if let Some(p) = first_star_diff(&m.blue_stars, cfg.blue_min_stars) {
                return Some((p, "set legacy blue star floor"));
            }
            if let Some(p) = first_toggle_diff(m.blue_include_ancestors, cfg.blue_include_ancestors)
            {
                return Some((p, "toggle legacy blue ancestors"));
            }
            if let Some(p) = first_checkbox_diff(&m.red_aptitudes, |idx| {
                cfg.red_aptitudes.iter().any(|a| a.index() == idx)
            }) {
                return Some((p, "toggle legacy red factor"));
            }
            if let Some(p) = first_star_diff(&m.red_stars, cfg.red_min_stars) {
                return Some((p, "set legacy red star floor"));
            }
            first_toggle_diff(m.red_include_ancestors, cfg.red_include_ancestors)
                .map(|p| (p, "toggle legacy red ancestors"))
        }
        LegacyFilterSection::MiddleUnique => {
            if cfg.unique_trainee_id.is_some()
                && m.unique_selected_trainee_id != cfg.unique_trainee_id
            {
                return Some((
                    m.unique_picker_button?,
                    "open unique factor trainee picker",
                ));
            }
            if let Some(p) = first_star_diff(&m.unique_stars, cfg.unique_min_stars) {
                return Some((p, "set legacy unique star floor"));
            }
            first_toggle_diff(m.unique_include_ancestors, cfg.unique_include_ancestors)
                .map(|p| (p, "toggle legacy unique ancestors"))
        }
        LegacyFilterSection::BottomFavorites => first_checkbox_diff(&m.favorite_marks, |idx| {
            cfg.favorite_marks.iter().any(|mark| mark.grid_index() == idx)
        })
        .map(|p| (p, "toggle legacy favorite mark")),
    }
}

fn scroll_toward(m: &LegacyFilterModalObservation, target: LegacyFilterSection) -> ActionIntent {
    let cur = m.visible_section.unwrap_or(LegacyFilterSection::TopFactors);
    if cur.index() < target.index() {
        m.scroll_down.map_or_else(
            || wait("await legacy filter downward scroll"),
            |s| s.intent("scroll legacy filter down"),
        )
    } else {
        m.scroll_up.map_or_else(
            || wait("await legacy filter upward scroll"),
            |s| s.intent("scroll legacy filter up"),
        )
    }
}
