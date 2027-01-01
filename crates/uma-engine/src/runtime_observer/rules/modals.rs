use super::*;

fn has_standings_retry_label(mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> bool {
    (uma_vision::AnchoredRegion {
        corners: [0.08, 0.885, 0.49, 0.955],
        zone: uma_core::AnchorZone::Bottom,
    })
    .pixels(mapper)
    .is_some_and(|rect| {
        boxes
            .iter()
            .any(|b| confident_in_rect(b, rect, 0.85) && b.text.trim() == "重新挑战")
    })
}

/// On the CN Asahi Hai results the place labels end at the portraits, 21% across
/// the screen. Read the row as a whole: OCR can split 第9名 anywhere and see 9
/// as a question mark. This never supplies a finish position or a tap target.
fn is_rank_mark(mark: &OcrTextBox, boxes: &[OcrTextBox], mapper: &ViewportMapper) -> bool {
    if !mark.text.contains(['?', '？']) {
        return false;
    }
    let column = uma_vision::AnchoredRegion {
        corners: [0.0, 0.45, 0.21, 0.88],
        zone: uma_core::AnchorZone::Scale,
    };
    let Some(area) = column.pixels(mapper) else { return false };
    if !mark.centered_in(area) {
        return false;
    }
    let y = mark.rect_px.y + mark.rect_px.height / 2;
    let mut row: Vec<_> = boxes.iter().filter(|b| {
        let r = b.rect_px;
        b.centered_in(area) && (r.y + r.height / 2).abs_diff(y) <= r.height / 2
    }).collect();
    row.sort_unstable_by_key(|b| b.rect_px.x);
    let mut label = String::new();
    for b in row {
        if b.text.contains(['第', '名']) && b.confident_text(0.90).is_none() {
            return false;
        }
        label.extend(b.text.split_whitespace());
    }
    let Some(rank) = label.strip_prefix('第').and_then(|s| s.strip_suffix('名')) else {
        return false;
    };
    (1..=2).contains(&rank.chars().count())
        && rank.chars().all(|c| c.is_ascii_digit() || matches!(c, '?' | '？'))
}

impl RuleControlLayout {
    pub(in crate::runtime_observer) fn observe_universal_fallback(
        scene: SceneId,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
    ) {
        Self::default().observe_modal(scene, controls, frame, mapper, boxes);
    }

    pub(in crate::runtime_observer) fn observe_modal(
        &self,
        scene: SceneId,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
    ) {
        if !matches!(
            scene,
            SceneId::FactorConfirm
                | SceneId::RaceResult
                | SceneId::SystemModal
                | SceneId::ConnectionError
                | SceneId::VeteranRoster
        ) {
            return;
        }
        if scene == SceneId::VeteranRoster {
            controls.veteran_screen = uma_vision::observe_veteran_screen(frame, mapper, boxes);
            return;
        }
        // Race-loss screens show Tazuna's coaching tips ("技能不足", "耐力不足",
        // "选择场地适应性更高的比赛吧") in the top 10% banner; modal dialogs overlay below it.
        let body_boxes: Vec<OcrTextBox>;
        let modal_boxes = if scene == SceneId::RaceResult {
            let banner_bottom = mapper.stage.y.saturating_add(mapper.stage.height / 10);
            // The items won stand below their heading. A lone mark there is the
            // pattern of a picture. A question would cover the heading.
            let items = boxes.iter().find(|b| b.confident_text(0.90) == Some("获得道具")).map(|b| b.rect_px.y + b.rect_px.height);
            // The standings name every runner, and a name such as 宝石榍石 is not game wording.
            let names = (boxes.iter().filter(|b| b.text.starts_with("人气第")).count() >= 2)
                .then_some(uma_vision::AnchoredRegion { corners: [0.36, 0.50, 0.78, 0.875], zone: uma_core::AnchorZone::Scale })
                .and_then(|list| list.pixels(mapper));
            body_boxes = boxes
                .iter()
                .filter(|b| !names.is_some_and(|list| b.centered_in(list) || is_rank_mark(b, boxes, mapper)))
                .filter(|b| b.rect_px.y.saturating_add(b.rect_px.height / 2) >= banner_bottom)
                .filter(|b| !(b.text.trim() == "?" && items.is_some_and(|y| b.rect_px.y >= y)))
                .cloned()
                .collect();
            body_boxes.as_slice()
        } else {
            boxes
        };
        let protected = uma_vision::structural_screen::has_protected_modal_text(modal_boxes);
        if protected {
            controls.continue_button = None;
            controls.dismiss_notice = None;
            controls.alarm_button = None;
            if scene == SceneId::SystemModal {
                controls.prep_modal = crate::vision_prep::modal::observe(frame, mapper, boxes);
            }
        } else if let Some(tap) = controls.continue_button
            && uma_vision::universal_modal::has_modal_choice(
                frame,
                mapper,
                modal_boxes,
                tap,
                scene == SceneId::RaceResult
                    && (controls.alarm_button.is_some() || has_standings_retry_label(mapper, boxes)),
            )
        {
            controls.continue_button = None;
        }
        if scene == SceneId::SystemModal
            && let Some(menu) =
                uma_vision::structural_screen::probe_career_menu_modal(frame, mapper, boxes)
        {
            controls.career_menu_formation = menu.formation;
            controls.continue_button = None;
            controls.dismiss_notice = Some(menu.close);
            return;
        }
        controls.race.goal_places_missing = uma_vision::race_list_scan::observe_goal_places_missing(boxes);
        use uma_vision::UniversalScreenHit as U;
        use uma_vision::universal_modal::{
            AUTH_HOLD_TAG, DOWNLOAD_TAG, FACTOR_CHOICE_TAG, GOAL_FANS_TAG, RESUME_CAREER_TAG, REWARD_ADVANCE_TAG, SKIP_CONFIRM_TAG, SUMMER_REST_TAG,
        };
        match uma_vision::structural_screen::classify_modal_ocr(frame, mapper, boxes) {
            Some(U::Maintenance { tag: AUTH_HOLD_TAG }) => {
                controls.account_takeover_detected = true
            }
            // Both buttons of a lost connection are free, whatever its text or the page behind it says.
            Some(U::ConnectionError { tap, .. } | U::SafeAdvance {
                tap,
                tag: REWARD_ADVANCE_TAG | RESUME_CAREER_TAG | SKIP_CONFIRM_TAG | SUMMER_REST_TAG
                    | FACTOR_CHOICE_TAG | GOAL_FANS_TAG | DOWNLOAD_TAG,
            }) => controls.continue_button = Some(tap),
            Some(
                U::SafeAdvance { tap, .. }
                | U::ReturnHome { tap, .. },
            ) => {
                if !protected {
                    controls.continue_button = Some(tap);
                }
            }
            Some(
                hit @ (U::FactorConfirmAccept { .. } | U::FactorConfirmReroll { .. }),
            ) => {
                controls.factor_modal = Some(hit);
                if matches!(hit, U::FactorConfirmAccept { tag: uma_vision::factor_scan::CHOICE_CONFIRM_TAG, .. }) {
                    controls.factor_screen = self.factor_result.as_ref().and_then(|layout| {
                        uma_vision::factor_scan::observe_choice_confirm(frame, mapper, layout, boxes)
                    });
                } else if matches!(hit, U::FactorConfirmAccept { .. }) {
                    controls.factor_screen =
                        uma_vision::universal_modal::factor_confirm_identity(frame, mapper, boxes)
                            .map(confirm_identity);
                }
            }
            Some(U::SafeDismiss { tag: 21, tap }) => {
                controls.continue_button = None;
                controls.dismiss_notice = Some(tap);
            }
            Some(U::SafeDismiss { tap, .. } | U::SafeClose { tap, .. }) => {
                controls.dismiss_notice = Some(tap);
            }
            Some(U::StaminaModal { .. } | U::Maintenance { .. }) => controls.continue_button = None,
            Some(U::Loading) | None => {}
        }
        if scene == SceneId::FactorConfirm || controls.factor_modal.is_some() {
            controls.continue_button = None;
        }
    }

    pub(in crate::runtime_observer) fn observe_alarm(
        &self,
        controls: &mut ObservedControls,
        frame: &Frame,
        mapper: &ViewportMapper,
        boxes: &[OcrTextBox],
        confidence: f32,
    ) {
        /// Inside of the bubble 每天1次免费机会 over the number of clocks. Measured on four recorded prompts of
        /// 24, 25 and 27 December 2026: it covers 290,688 to 541,722 of 720x1280, and 55 to 63 in 100 points of
        /// this part are pink. Without a free retry not one is.
        const FREE_RETRY_BUBBLE: uma_vision::AnchoredRegion = uma_vision::AnchoredRegion {
            corners: [0.4167, 0.5422, 0.7389, 0.5602],
            zone: uma_core::AnchorZone::Scale,
        };
        use crate::scenarios::alarm_policy::RETRIES_PER_CAREER;
        let region = uma_vision::AnchoredRegion {
            corners: [0.05, 0.18, 0.95, 0.90],
            zone: uma_core::AnchorZone::Scale,
        };
        let Some(bounds) = region.pixels(mapper) else {
            return;
        };
        let prompt = boxes.iter().filter(|b| b.centered_in(bounds));
        // The buttons are solid before the text has faded in. Until then a pale
        // bubble says nothing about today's free retry, so nothing is decided.
        if let Some(line) = prompt.clone().find(|b| b.text.contains("闹钟进行") || b.text.contains("挑战次数"))
            && !uma_vision::universal_modal::is_solid_text(frame, line.rect_px)
        {
            controls.alarm_button = None;
            controls.continue_button = None;
            controls.dismiss_notice = None;
            return;
        }
        let stock = self.alarm_remaining.and_then(|r| r.pixels(mapper));
        if let Some(rect) = stock
            && let Some(rem) = prompt
                .clone()
                .filter(|b| confident_in_rect(b, rect, confidence))
                .find_map(|b| b.text.split_once("还剩").map(|(_, rest)| rest))
                .and_then(|rest| rest.trim().strip_suffix('次'))
                .and_then(|d| d.trim().parse::<u8>().ok())
                .filter(|&r| r <= RETRIES_PER_CAREER)
        {
            controls.alarm.used_in_run = Some(RETRIES_PER_CAREER - rem);
        }
        let purchase = prompt.clone().any(|b| {
            let t = b.text.split_whitespace().collect::<String>();
            ["闹钟不足", "购买闹钟", "萝卜", "宝石"]
                .iter()
                .any(|m| t.contains(m))
        });
        if !purchase {
            let clocks = uma_vision::AnchoredRegion { corners: [0.55, 0.575, 0.84, 0.615], zone: uma_core::AnchorZone::Scale }.pixels(mapper);
            let retry = self.alarm_button.as_ref()
                .and_then(|s| uma_vision::probe_button(frame, mapper, s, boxes, confidence));
            controls.alarm.free_daily_available =
                crate::resource_ocr::free_alarm_available(stock, prompt.clone())
                || retry.as_ref().is_some_and(|h| {
                    crate::AlarmControls::free_alarm_badge(h.bounds_px, prompt)
                        // The pink bubble is only drawn while today's free retry is left.
                        || uma_vision::uaf_badge_shown(frame, mapper, FREE_RETRY_BUBBLE) == Some(true)
                            && !clocks.is_some_and(|r| boxes.iter().any(|b| b.centered_in(r) && crate::resource_ocr::clocks_go_down(&b.text)))
                });
            controls.alarm_button = retry.map(|h| (h.tap_center.0 as i32, h.tap_center.1 as i32));
            return;
        }
        controls.alarm.purchase_prompt = true;
        controls.alarm_button = None;
        controls.continue_button = None;
        if !prompt
            .clone()
            .any(|b| b.confident_text(0.85).is_some_and(|t| t.contains("闹钟")))
        {
            return;
        }
        let stage = mapper.stage;
        let mut cancels = prompt.clone().filter(|b| {
            let r = b.rect_px;
            b.confident_text(confidence) == Some("取消")
                && r.x + r.width / 2 < stage.x + stage.width / 2
                && r.y + r.height / 2 > stage.y + stage.height / 2
                && uma_vision::is_white_button(frame, r)
        });
        controls.alarm.cancel_button = cancels
            .next()
            .filter(|_| cancels.next().is_none())
            .map(|b| daily_bind::rect_center(b.rect_px));
    }
}

// A position is printed one-based. Without a position require a full fingerprint.
// Never use a price, a bare number or a conflicting row as a candidate index.
fn confirm_identity(
    cues: Vec<uma_vision::universal_modal::FactorIdentityCue<'_>>,
) -> uma_vision::ObservedFactorScreen {
    let mut fs = uma_vision::ObservedFactorScreen {
        unreadable_row: cues.is_empty(),
        ..Default::default()
    };
    for cue in cues {
        let text = cue.text.trim();
        if let Some((a, b)) = text.split_once('/')
            && let (Ok(index), Ok(count)) = (a.trim().parse::<u8>(), b.trim().parse::<u8>())
            && (1..=count).contains(&index)
            && fs.carousel_index.is_none()
        {
            fs.carousel_index = Some(index - 1);
            fs.carousel_count = Some(count);
            continue;
        }
        let stars = text.matches('★').count();
        if !(1..=3).contains(&stars) || text.chars().any(char::is_numeric) {
            fs.unreadable_row = true;
            continue;
        }
        match (cue.blue_stat, cue.red_tag) {
            (Some(stat), None) if fs.blue_stat.is_none() => {
                fs.blue_stat = Some(stat);
                fs.blue_stars = stars as u8;
            }
            (None, Some(tag)) if fs.red_tag.is_none() => {
                fs.red_tag = Some(tag.into());
                fs.red_stars = stars as u8;
            }
            _ => fs.unreadable_row = true,
        }
    }
    fs
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::{PixelFormat, StageRect};

    #[test]
    fn a_won_item_read_as_a_question_mark_keeps_the_next_button_of_a_result() {
        let frame = Frame {
            frame_id: 1, width: 180, height: 320, captured_at_ms: 0, format: PixelFormat::Rgba8,
            bytes: [255u8; 4].repeat(180 * 320).into(),
        };
        let mapper = ViewportMapper::from_size(180, 320).unwrap();
        let read = |text: &str, y| OcrTextBox {
            text: text.into(), confidence: 0.767, rect_px: StageRect { x: 40, y, width: 38, height: 12 },
        };
        let heading = OcrTextBox { confidence: 0.98, ..read("获得道具", 110) };
        let observe = |boxes: &[OcrTextBox]| {
            let mut controls = ObservedControls { continue_button: Some((1, 2)), ..Default::default() };
            RuleControlLayout::default().observe_race_result(&mut controls, &frame, &mapper, boxes, 0.9);
            controls.continue_button.is_some()
        };
        // The shoes won in the last final.
        assert!(observe(&[heading.clone(), read("?", 150)]));
        assert!(!observe(&[read("?", 150)]));
        assert!(!observe(&[heading.clone(), read("?", 60)]));
        assert!(!observe(&[heading, read("继续?", 150)]));
        // The third runner of a debut race.
        let at = |text: &str, x, y| OcrTextBox {
            text: text.into(), confidence: 1.0, rect_px: StageRect { x, y, width: 25, height: 7 },
        };
        let standings = [at("人气第1", 146, 180), at("人气第4", 146, 216), at("宝石石", 79, 243)];
        assert!(observe(&standings));
        assert!(!observe(&standings[1..]), "one label is no list");
        assert!(!observe(&[standings[0].clone(), standings[1].clone(), at("消耗宝石", 79, 120)]));
    }

    #[test]
    fn only_a_question_mark_in_the_place_of_a_rank_digit_keeps_the_standings_buttons() {
        let (width, height) = (360, 640);
        let mut frame = Frame {
            frame_id: 1, width, height, captured_at_ms: 0, format: PixelFormat::Rgba8,
            bytes: [255u8; 4].repeat((width * height) as usize).into(),
        };
        let mapper = ViewportMapper::from_size(width, height).unwrap();
        let pixels = std::sync::Arc::make_mut(&mut frame.bytes);
        for y in 570..608 {
            for x in 186..326 {
                let i = 4 * (y * width as usize + x);
                pixels[i..i + 4].copy_from_slice(&[108, 201, 10, 255]);
            }
        }
        let label = |text: &str, x, y, width| OcrTextBox {
            text: text.into(), confidence: 0.98, rect_px: StageRect { x, y, width, height: 12 },
        };
        let observe = |rows: &[OcrTextBox]| {
            let mut c = ObservedControls { continue_button: Some((256, 589)), ..Default::default() };
            RuleControlLayout::default().observe_race_result(&mut c, &frame, &mapper, rows, 0.90);
            (c.alarm_button, c.continue_button)
        };
        // The ninth runner's numeral was a separate OCR box between 第 and 名.
        let mut rows = vec![
            label("重新挑战", 88, 583, 60), label("下一页", 232, 583, 46),
            label("人气第12", 291, 380, 45), label("人气第1", 294, 451, 36), label("人气第7", 294, 523, 36),
            label("第", 23, 512, 13), label("名", 57, 512, 11),
        ];
        let both = (Some((118, 589)), Some((256, 589)));
        assert_eq!(observe(&rows), both);
        for text in ["?", "？"] {
            rows.push(label(text, 39, 513, 11));
            assert_eq!(observe(&rows), both);
            for cue in ["是否使用闹钟？", "消耗宝石", "放弃", "确认", "?", "？"] {
                rows.push(label(cue, 120, 240, 50));
                assert_eq!(observe(&rows), (None, None), "{cue}");
                rows.pop();
            }
            rows.pop();
        }
        for cue in [label("?", 39, 460, 11), label("?", 84, 513, 11), label("确定?", 39, 513, 11)] {
            rows.push(cue);
            assert_eq!(observe(&rows), (None, None));
            rows.pop();
        }
        // The recognizer can combine the number with either neighbour, or read the whole row.
        let row = |parts: &[&str]| {
            let mut list = rows[..5].to_vec();
            for (i, token) in parts.iter().enumerate().rev() {
                list.push(label(token, 20 + i as u32 * 13, 512, 12));
            }
            observe(&list)
        };
        for parts in [
            &["第?名"][..], &["第", "？名"], &["第?", "名"], &["第 ？ 名"],
            &["第1?名"], &["第", "?1", "名"], &["第1", "?", "名"], &["第", "1", "？", "名"],
        ] {
            assert_eq!(row(parts), both, "{parts:?}");
        }
        for parts in [
            &["第?", "确认", "名"][..], &["第", "使用?", "名"], &["第", "?", "名", "？"],
            &["第123?名"], &["第?名吗"], &["名", "?", "第"], &["第1名", "?"], &["？名"],
        ] {
            assert_eq!(row(parts), (None, None), "{parts:?}");
        }
        let mut uncertain = rows[..5].to_vec();
        uncertain.push(OcrTextBox { confidence: 0.70, ..label("第?名", 23, 512, 45) });
        assert_eq!(observe(&uncertain), (None, None));
        rows.push(label("?", 39, 513, 11));
        let single_row: Vec<_> = rows.iter().filter(|b| !matches!(b.text.as_str(), "人气第12" | "人气第1")).cloned().collect();
        assert_eq!(observe(&single_row), (None, None), "one label is not a standings list");
        rows.retain(|b| b.text != "名");
        assert_eq!(observe(&rows), (None, None), "no closing rank label");
    }
}
