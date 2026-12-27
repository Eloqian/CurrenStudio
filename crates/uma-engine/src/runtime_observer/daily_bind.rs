//! Cold pure-vision binders for `OwnedDailyObservation`, `daily_choices`, and `next_daily_page`.
//!
//! All probes are driven by optional normalized `DailySceneLayout` entries plus strict cold-OCR
//! classifiers (RP recovery, downloading overlay, paid-vs-free gacha/CM guard). Uncalibrated
//! scenes and unreadable values fail closed to `None` / empty / `false` (never zero-filled).

mod activities;
mod cn;
mod evidence;
mod recovery;
mod terms;
use evidence::{Evidence, SaleLayout};
use recovery::parse_rp_region;
use serde::Deserialize;
use uma_core::{AnchorZone, DailyRaceKind, Frame, SceneId, StageRect, ViewportMapper};
use uma_vision::skill_scan::ScrollbarState;
use uma_vision::{
    AnchoredRegion, ButtonSpec, ColorMarker, OcrTextBox,
    probe_button, probe_skill_scrollbar,
};

use crate::daily_flow::{
    DailyChoice, DailyLayoutIssue, DailyTaskKind, ShopOffer,
};

#[path = "daily_calibration.rs"]
mod calibration;
use crate::flow::Point;
use crate::parity_ops::ScrollGesture;
use crate::{ObservedControls, OwnedDailyObservation};
pub(super) use calibration::check_entry;

const PAID_TOKENS: &[&str] = &["胡萝卜", "萝卜", "宝石"];
const LOADING_TOKENS: &[&str] = &["正在下载", "正在更新", "下载中", "加载中", "正在加载"];

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DailyChoiceKindSpec {
    Opponent {
        slot: u8,
    },
    Race {
        race_kind: DailyRaceKind,
    },
    Legend {
        slot: u8,
        #[serde(default)]
        limited: bool,
    },
    RequestShoes,
    DonateShoes {
        shoe_type: u8,
    },
    OpenTab {
        tab: crate::ClaimTab,
    },
    ClaimTab {
        tab: crate::ClaimTab,
    },
    FreeDraw,
}

impl From<&DailyChoiceKindSpec> for DailyChoice {
    fn from(spec: &DailyChoiceKindSpec) -> Self {
        match *spec {
            DailyChoiceKindSpec::Opponent { slot } => Self::Opponent(slot),
            DailyChoiceKindSpec::Race { race_kind } => Self::Race(race_kind),
            DailyChoiceKindSpec::Legend { slot, limited } => Self::Legend { slot, limited },
            DailyChoiceKindSpec::RequestShoes => Self::RequestShoes,
            DailyChoiceKindSpec::DonateShoes { shoe_type } => Self::DonateShoes(shoe_type),
            DailyChoiceKindSpec::OpenTab { tab } => {
                Self::Collection(crate::CollectionEvidence::Open(tab))
            }
            DailyChoiceKindSpec::ClaimTab { tab } => {
                Self::Collection(crate::CollectionEvidence::Claim(tab))
            }
            DailyChoiceKindSpec::FreeDraw => Self::FreeDraw,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DailyChoiceSpec {
    #[serde(flatten)]
    pub choice: DailyChoiceKindSpec,
    pub button: ButtonSpec,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DailyTaskEntrySpec {
    pub task: DailyTaskKind,
    pub button: ButtonSpec,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShopRowSpec {
    pub name_region: AnchoredRegion,
    pub price_region: AnchoredRegion,
    pub buy_button: ButtonSpec,
    #[serde(default)]
    pub sold_out_marker: Option<ColorMarker>,
    #[serde(default)]
    pub sold_out_button: Option<ButtonSpec>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReceiptModalSpec {
    pub indicator: ButtonSpec,
    pub token_prefix: String,
    #[serde(default)]
    pub value_region: Option<AnchoredRegion>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DailySceneLayout {
    pub activities: Vec<activities::ActivityControl>,
    pub club_controls: Vec<terms::ClubSpec>,
    pub recovery_quotes: Vec<terms::RecoverySpec>,
    pub banner_identity: Option<AnchoredRegion>,
    pub draw_count: Option<AnchoredRegion>,
    pub zero_ticket_indicator: Option<ButtonSpec>,
    pub next_banner: Option<ButtonSpec>,
    pub sale: Option<SaleLayout>,
    pub downloading_indicator: Option<ButtonSpec>,
    pub tickets_region: Option<AnchoredRegion>,
    pub rp_region: Option<AnchoredRegion>,
    pub task_entries: Vec<DailyTaskEntrySpec>,
    pub primary_action: Option<ButtonSpec>,
    pub primary_action_variants: Vec<ButtonSpec>,
    pub confirm_button: Option<ButtonSpec>,
    pub confirm_button_variants: Vec<ButtonSpec>,
    pub home_button: Option<ButtonSpec>,
    pub home_button_variants: Vec<ButtonSpec>,
    pub dismiss_modal: Option<ButtonSpec>,
    pub shop_rows: Vec<ShopRowSpec>,
    pub paid_retry_indicator: Option<ButtonSpec>,
    pub paid_retry_variants: Vec<ButtonSpec>,
    pub free_draw_indicator: Option<ButtonSpec>,
    pub receipt_modal: Option<ReceiptModalSpec>,
    pub completed_indicator: Option<ButtonSpec>,
    pub completed_variants: Vec<ButtonSpec>,
    pub is_selection_page: bool,
    pub choices: Vec<DailyChoiceSpec>,
    pub scroll_viewport: Option<AnchoredRegion>,
    pub scrollbar: Option<AnchoredRegion>,
}

pub(super) fn probe_point(
    frame: &Frame,
    mapper: &ViewportMapper,
    spec: &ButtonSpec,
    boxes: &[OcrTextBox],
    confidence: f32,
) -> Option<Point> {
    let (x, y) = probe_button(frame, mapper, spec, boxes, confidence)?.tap_center;
    Some((i32::try_from(x).ok()?, i32::try_from(y).ok()?))
}

pub(super) fn probe_any(
    frame: &Frame,
    mapper: &ViewportMapper,
    primary: Option<&ButtonSpec>,
    variants: &[ButtonSpec],
    boxes: &[OcrTextBox],
    confidence: f32,
) -> Option<Point> {
    primary
        .and_then(|s| probe_point(frame, mapper, s, boxes, confidence))
        .or_else(|| {
            variants
                .iter()
                .find_map(|s| probe_point(frame, mapper, s, boxes, confidence))
        })
}

pub(super) fn rect_center(r: StageRect) -> Point {
    (
        r.x.saturating_add(r.width / 2) as i32,
        r.y.saturating_add(r.height / 2) as i32,
    )
}

pub(super) fn join_region_text(
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    boxes: &[OcrTextBox],
    confidence: f32,
) -> Option<String> {
    let rect = region.pixels(mapper)?;
    let mut hits: Vec<&OcrTextBox> = boxes
        .iter()
        .filter(|b| b.centered_in(rect) && b.confident_text(confidence).is_some())
        .collect();
    if hits.is_empty() {
        return None;
    }
    hits.sort_by_key(|b| (b.rect_px.y, b.rect_px.x));
    Some(
        hits.into_iter()
            .map(|b| b.text.trim())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

mod paging;
pub(super) use paging::next_page_scroll;
mod count;
pub(crate) use count::parse_count_u32;
fn has_any_ocr(boxes: &[OcrTextBox], min_conf: f32, needles: &[&str]) -> bool {
    boxes.iter().any(|b| {
        b.confident_text(min_conf)
            .is_some_and(|t| needles.iter().any(|n| t.contains(n)))
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn populate_daily(
    scene: SceneId,
    stable: bool,
    layout: Option<&DailySceneLayout>,
    active_task: Option<DailyTaskKind>,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    confidence: f32,
    controls: &mut ObservedControls,
) -> bool {
    let mut obs = controls.daily.take().unwrap_or(OwnedDailyObservation {
        scene,
        stable,
        account_takeover_detected: controls.account_takeover_detected,
        ..Default::default()
    });
    obs.scene = scene;
    obs.stable = stable;
    obs.dismiss_modal = controls.dismiss_notice;
    obs.downloading = scene == SceneId::DownloadPrompt || has_any_ocr(boxes, 0.85, LOADING_TOKENS);

    let mut paid_ambiguous = false;
    let mut neutral_banner = false;
    if let Some(cfg) = layout {
        if cfg
            .downloading_indicator
            .as_ref()
            .is_some_and(|s| probe_button(frame, mapper, s, boxes, confidence).is_some())
        {
            obs.downloading = true;
        }
        if let Some(pt) = cfg
            .dismiss_modal
            .as_ref()
            .and_then(|s| probe_point(frame, mapper, s, boxes, confidence))
        {
            obs.dismiss_modal.get_or_insert(pt);
        }
        obs.tickets_remaining = cfg
            .tickets_region
            .and_then(|r| join_region_text(mapper, r, boxes, confidence))
            .and_then(|t| parse_count_u32(&t));
        obs.rp_remaining = cfg
            .rp_region
            .and_then(|r| parse_rp_region(mapper, r, boxes, confidence));

        let entry_hits: Vec<(DailyTaskKind, Point)> = cfg
            .task_entries
            .iter()
            .filter_map(|e| {
                probe_point(frame, mapper, &e.button, boxes, confidence).map(|pt| (e.task, pt))
            })
            .collect();
        obs.task_entry = cn::entry(scene, active_task, &entry_hits, frame, mapper, boxes);

        let paid_hit = probe_any(
            frame,
            mapper,
            cfg.paid_retry_indicator.as_ref(),
            &cfg.paid_retry_variants,
            boxes,
            confidence,
        )
        .is_some();
        let free_hit = cfg
            .free_draw_indicator
            .as_ref()
            .is_some_and(|s| probe_button(frame, mapper, s, boxes, confidence).is_some());
        obs.paid_retry_required = paid_hit && !free_hit;
        let guarded_paid_scene = scene == SceneId::GachaMain;
        let has_paid_cfg = cfg.paid_retry_indicator.is_some()
            || !cfg.paid_retry_variants.is_empty()
            || cfg.free_draw_indicator.is_some();
        neutral_banner = scene == SceneId::GachaMain && !free_hit && !paid_hit;
        paid_ambiguous =
            guarded_paid_scene && free_hit == paid_hit && has_paid_cfg && !neutral_banner;
        if !paid_ambiguous && !neutral_banner {
            obs.primary_action = probe_any(
                frame,
                mapper,
                cfg.primary_action.as_ref(),
                &cfg.primary_action_variants,
                boxes,
                confidence,
            );
        }
        obs.confirm_button = probe_any(
            frame,
            mapper,
            cfg.confirm_button.as_ref(),
            &cfg.confirm_button_variants,
            boxes,
            confidence,
        );
        obs.home_button = probe_any(
            frame,
            mapper,
            cfg.home_button.as_ref(),
            &cfg.home_button_variants,
            boxes,
            confidence,
        );
        if cfg.is_selection_page || !cfg.choices.is_empty() {
            let mut found = Vec::new();
            for item in &cfg.choices {
                if matches!(item.choice, DailyChoiceKindSpec::FreeDraw)
                    && (!free_hit || obs.paid_retry_required || paid_ambiguous)
                {
                    continue;
                }
                if let Some(pt) = probe_point(frame, mapper, &item.button, boxes, confidence) {
                    found.push((DailyChoice::from(&item.choice), pt));
                }
            }
            // Emit Some(vec![]) on selection pages when unread so DailyRunner blocks generic confirm.
            controls.daily_choices = Some(found);
        }
    }

    if let Some(cfg) = layout {
        Evidence {
            frame,
            mapper,
            boxes,
            confidence,
        }
        .bind(cfg, &mut obs, controls);
    }
    controls.drink_offer = (scene == SceneId::StaminaRecovery).then(|| crate::vision_prep::drink_offer(boxes)).flatten();
    if matches!(scene, SceneId::SystemModal | SceneId::StaminaRecovery)
        && let Some(tp) = uma_vision::tp_recovery_result(frame, boxes)
    {
        controls.tp_item = tp.item;
        let value = tp.amount.map_or_else(|| "ok".to_owned(), |v| v.to_string());
        obs.receipt = Some(format!("tp-{scene:?}-{value}"));
    } else if let Some(rcpt) = layout.and_then(|l| l.receipt_modal.as_ref())
        && rcpt.token_prefix.trim() != "tp"
        && probe_button(frame, mapper, &rcpt.indicator, boxes, confidence).is_some()
    {
        let suffix = match rcpt.value_region {
            Some(r) => join_region_text(mapper, r, boxes, confidence)
                .and_then(|t| parse_count_u32(&t))
                .map(|v| v.to_string()),
            None => Some("ok".to_owned()),
        };
        let prefix = rcpt.token_prefix.trim();
        if !prefix.is_empty() {
            obs.receipt = suffix.map(|s| format!("{prefix}-{scene:?}-{s}"));
        }
    }
    if matches!(scene, SceneId::TitleStart | SceneId::StartupLogo) && obs.primary_action.is_none() {
        obs.primary_action = controls.continue_button;
    }
    if scene == SceneId::GachaMain && !obs.paid_retry_required {
        let in_band = |exact: bool, min_c: f32, needles: &[&str]| {
            (AnchoredRegion { corners: [0.04, 0.68, 0.96, 0.89], zone: AnchorZone::Bottom })
                .pixels(mapper)
                .is_some_and(|r| {
                    boxes.iter().any(|b| {
                        b.centered_in(r)
                            && b.confident_text(min_c).is_some_and(|t| {
                                if exact {
                                    needles.contains(&t)
                                } else {
                                    needles.iter().any(|n| t.contains(n))
                                }
                            })
                    })
                })
        };
        let mut has_paid = has_any_ocr(boxes, 0.80, PAID_TOKENS);
        has_paid |= boxes
            .iter()
            .filter_map(|b| b.confident_text(0.80))
            .any(|t| {
                let text = t.to_ascii_lowercase();
                ["券", "voucher", "ticket"]
                    .iter()
                    .any(|tag| text.contains(tag))
            });
        // Scoped to the lower draw-button band; strictly excludes the permanent top-right "付费" currency strip.
        has_paid |= in_band(false, 0.80, &["付费", "消耗"]) || in_band(true, 0.85, &["150", "1500"]);
        let has_free = has_any_ocr(boxes, 0.85, &["免费"]);
        if has_paid && has_free {
            paid_ambiguous = true;
            obs.primary_action = None;
        } else if has_paid && !has_free {
            obs.paid_retry_required = true;
        }
    }
    if paid_ambiguous {
        obs.confirm_button = None;
        controls.daily_choices = Some(Vec::new());
    } else if obs.paid_retry_required
        && let Some(choices) = &mut controls.daily_choices
    {
        choices.retain(|(c, _)| !matches!(c, DailyChoice::FreeDraw));
    }
    obs.layout_issue = calibration::uncalibrated_task(scene, layout)
        .map(DailyLayoutIssue::Uncalibrated)
        .or_else(|| paid_ambiguous.then_some(DailyLayoutIssue::AmbiguousCharge));
    if let Some(task) = active_task {
        cn::bind(task, &uma_vision::daily_cn::DailyPage { frame, mapper, boxes }, &mut obs, controls);
    }
    controls.daily = Some(obs);
    // Standalone draws still require affirmative free evidence.
    paid_ambiguous || neutral_banner
}
