use super::*;

impl crate::AlarmControls {
    /// Detect the affirmative free badge on a verified retry button. Plain
    /// quota text elsewhere in the dialog belongs to the stock/quota reader.
    pub fn free_alarm_badge<'a>(
        button: uma_core::StageRect,
        prompt: impl IntoIterator<Item = &'a uma_vision::OcrTextBox>,
    ) -> bool {
        let mut badge = false;
        for hit in prompt {
            let text = crate::resource_ocr::compact_label(&hit.text);
            if hit.centered_in(button)
                && hit.confident_text(0.90).is_some()
                && matches!(text.as_str(), "免费" | "今日免费" | "免费重试" | "免费再挑战" | "免费闹钟")
            {
                badge = true;
            } else if ["免费", "使用", "用完", "已用", "用尽", "耗尽", "不足", "不可用",
                "扣减", "宝石", "萝卜", "购买", "售价", "0次", "0/"]
                .iter()
                .chain(crate::resource_ocr::DEBITS)
                .any(|s| text.contains(s))
            {
                return false;
            }
        }
        badge
    }
}

/// Actions on the post-registration screen carry no authority to register a race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaddockNavigation {
    ViewResults((i32, i32)),
    GoToRace((i32, i32)),
}

impl PaddockNavigation {
    pub(crate) fn observe(
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[uma_vision::OcrTextBox],
        confidence: f32,
    ) -> Option<Self> {
        let bottom = AnchoredRegion {
            corners: [0.0, 0.78, 1.0, 1.0],
            zone: AnchorZone::Bottom,
        }
        .pixels(mapper)?;
        // Prefer viewing results when both actions are available.
        for label in ["查看结果", "前往赛事"] {
            let mut hits = boxes.iter().filter(|b| {
                b.centered_in(bottom)
                    && b.confident_text(confidence) == Some(label)
                    && (uma_vision::is_green_button(frame, b.rect_px)
                        || uma_vision::is_white_button(frame, b.rect_px))
            });
            if let Some(hit) = hits.next() {
                if hits.next().is_some() {
                    return None;
                }
                let r = hit.rect_px;
                let pt = ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32);
                return Some(if label == "查看结果" {
                    Self::ViewResults(pt)
                } else {
                    Self::GoToRace(pt)
                });
            }
        }
        None
    }

    pub(super) fn advance(
        self,
        router: &ScenarioRouter,
        ctx: &ScenarioContext<'_>,
    ) -> ActionIntent {
        let (point, reason) = match self {
            Self::ViewResults(pt) => (pt, "view paddock results"),
            Self::GoToRace(pt) => (pt, "proceed from paddock"),
        };
        if router.is_recent_nav_tap_with_frame(
            ctx.screen.scene,
            ctx.scene_subpage,
            point.0,
            point.1,
            ctx.now_ms,
            ctx.current_frame,
        ) {
            return wait("await paddock transition");
        }
        tap(point, reason)
    }
}

#[derive(Default)]
pub(super) struct StyleChange {
    single_front: bool,
    known_picker_has_runaway: Option<bool>,
    pub opening: bool,
    pub proposed: Option<RunningStyle>,
    pub selected: Option<RunningStyle>,
    pub awaiting_readback: Option<RunningStyle>,
    pub sent_ms: u64,
}

impl StyleChange {
    fn unanswered(&self, now_ms: u64) -> bool {
        now_ms >= self.sent_ms + crate::vision_factor::ANSWER_MS
    }

    fn resolve(&self, desired: RunningStyle) -> RunningStyle {
        if self.known_picker_has_runaway == Some(false) && desired == RunningStyle::Runaway {
            RunningStyle::Front
        } else {
            desired
        }
    }
}

#[test]
fn free_badge_requires_the_retry_button_and_uncontradicted_evidence() {
    use uma_core::StageRect;
    let button = StageRect { x: 180, y: 440, width: 150, height: 40 };
    let label = |t: &str, x| uma_vision::OcrTextBox {
        text: t.into(),
        confidence: 0.99,
        rect_px: StageRect { x, y: 446, width: 40, height: 18 },
    };
    let free = label("今日免费", 215);
    assert!(crate::AlarmControls::free_alarm_badge(button, [&free, &label("再次挑战", 260)]));
    for conflict in ["消耗10宝石", "还剩０次", "已用完", "使用1个闹钟", "购买闹钟"] {
        assert!(!crate::AlarmControls::free_alarm_badge(button, [&free, &label(conflict, 80)]));
    }
    assert!(!crate::AlarmControls::free_alarm_badge(button, [&label("免费", 60), &label("再次挑战", 260)]));
}

const APTITUDE_STYLES: [RunningStyle; 4] = [
    RunningStyle::Front,
    RunningStyle::Pace,
    RunningStyle::Late,
    RunningStyle::End,
];

fn front_style(style: RunningStyle) -> bool {
    matches!(style, RunningStyle::Front | RunningStyle::Runaway)
}

impl VisionRaceController {
    /// The style to change to, if the paddock does not show it already.
    pub(crate) fn advised_style(&self, ctx: &ScenarioContext<'_>, paddock: &ObservedPaddock) -> Option<&'static str> {
        let shown = match paddock {
            ObservedPaddock::PaddockView { current_style, .. } => Some(*current_style).filter(|s| *s != RunningStyle::Auto),
            ObservedPaddock::StyleModal { selected_style, .. } => *selected_style,
        }?;
        match self.desired_style(ctx).filter(|style| *style != shown)? {
            RunningStyle::Front => Some("front"),
            RunningStyle::Pace => Some("pace"),
            RunningStyle::Late => Some("late"),
            RunningStyle::End => Some("end"),
            RunningStyle::Runaway => Some("runaway"),
            RunningStyle::Auto => None,
        }
    }

    fn desired_style(&self, ctx: &ScenarioContext<'_>) -> Option<RunningStyle> {
        let races = &ctx.config.races;
        let override_style = self
            .active_entered_race(ctx.game)
            .and_then(|(id, _)| races.per_race_style_overrides.get(&id).copied());
        let situational = match ctx.game.turn {
            12 => races.debut_style,
            t if uma_brain::race_planner::is_finals_turn(ctx.game.scenario, t) => {
                races.finals_style
            }
            _ => None,
        };
        let explicit = match override_style
            .or(situational)
            .unwrap_or(races.preferred_style)
        {
            RunningStyle::Auto => {
                let grades = ctx.style_aptitudes.filter(|a| a.iter().any(|&g| g > 0))?;
                APTITUDE_STYLES
                    .into_iter()
                    .zip(grades)
                    .rev()
                    .max_by_key(|(_, grade)| *grade)?
                    .0
            }
            style => style,
        };
        if override_style.is_none()
            && front_style(explicit)
            && self.style.single_front
            && let Some(style) = races
                .single_front_style
                .filter(|s| *s != RunningStyle::Auto)
        {
            return Some(style);
        }
        Some(explicit)
    }

    pub(super) fn drive_paddock(
        &mut self,
        frame: &Frame,
        mapper: &ViewportMapper,
        ctx: &ScenarioContext<'_>,
        paddock: &ObservedPaddock,
    ) -> Option<ActionIntent> {
        if self
            .last_list_frame
            .is_some_and(|f| ctx.screen.frame_id <= f)
        {
            return Some(wait("await paddock transition"));
        }
        match paddock {
            ObservedPaddock::PaddockView {
                current_style,
                front_runners,
                change_button,
            } => {
                // No picker opened, or it is closed again.
                if self.style.unanswered(ctx.now_ms) {
                    self.style.opening = false;
                    self.style.selected = None;
                }
                if self.style.selected.is_some() {
                    return Some(wait("await verified running style selection"));
                }
                // A sparse main bar still identifies the change button. Resolve
                // the highlight only with this race's complete picker geometry.
                let current_style = if *current_style == RunningStyle::Auto {
                    self.style.known_picker_has_runaway
                        .and_then(|five| uma_vision::paddock_style::read_bar_with_picker_mapped(frame, mapper, five))
                } else {
                    Some(*current_style)
                };
                if let Some(target) = self.style.awaiting_readback {
                    if current_style == Some(target) {
                        self.style.awaiting_readback = None;
                        self.style.opening = false;
                        return None;
                    }
                    // A stale bar can also carry stale runner counts. Keep the
                    // confirmed target through a corrective reopen and wait
                    // for a new picker or a matching main view.
                    if !self.style.opening
                        && self.desired_style(ctx).map(|s| self.style.resolve(s)) == Some(target)
                    {
                        return Some(tap(*change_button, "open paddock strategy modal"));
                    }
                    return Some(wait("await verified paddock style"));
                }
                if self.style.opening {
                    return Some(wait("await paddock strategy modal"));
                }
                self.style.single_front = current_style.is_some_and(|s| {
                    *front_runners == Some(u8::from(front_style(s)))
                });
                let target = self.style.resolve(self.desired_style(ctx)?);
                (Some(target) != current_style)
                    .then(|| tap(*change_button, "open paddock strategy modal"))
            }
            ObservedPaddock::StyleModal {
                style_buttons,
                selected_style,
                confirm_button,
            } => {
                // The picker is still open, or still shows the old style.
                if self.style.unanswered(ctx.now_ms) {
                    self.style.selected = None;
                    self.style.awaiting_readback.take_if(|_| !self.style.opening);
                }
                if self.style.awaiting_readback.is_some() && !self.style.opening {
                    return Some(wait("await paddock style readback"));
                }
                // Only a complete normal picker establishes the pre-unlock fallback.
                // A fresh picker supersedes it, including on a race retry.
                let has = |s: &RunningStyle| style_buttons.iter().any(|(button, _)| button == s);
                let five = has(&RunningStyle::Runaway);
                self.style.known_picker_has_runaway = (style_buttons.len() == 4 + usize::from(five)
                    && APTITUDE_STYLES.iter().all(has)).then_some(five);
                let target = self.style.resolve(self.desired_style(ctx)?);
                let pt = style_buttons.iter().find(|(s, _)| *s == target)?.1;
                self.style.proposed = Some(target);
                if *selected_style == Some(target) {
                    return Some(tap(*confirm_button, "confirm race running style"));
                }
                if self.style.selected == Some(target) {
                    return Some(wait("await verified running style selection"));
                }
                Some(tap(pt, "select race running style"))
            }
        }
    }
}
