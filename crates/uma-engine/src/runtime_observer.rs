//! Configuration I/O, scene template loading, frame-control observers, and runtime service controls.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::Deserialize;

use uma_brain::{RaceTurnContext, RuleTraining, TrainingRestriction};
use uma_core::{Frame, SceneId, ViewportMapper};
use uma_device::read_text_file;

use crate::flow::{FlowInput, TurnOption};
pub use crate::vision_race::PaddockNavigation;
use crate::EngineService;

mod observation;
mod trainee;
pub use observation::ObservedControls;

pub type FrameObserver =
    Arc<dyn Fn(&Frame, &ViewportMapper, bool, SceneId) -> ObservedControls + Send + Sync>;

/// Scene-specific evidence supplied by a calibrated layout. No implicit tap targets.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SceneControlLayout {
    pub account_id_region: Option<uma_vision::AnchoredRegion>,
    pub hud: uma_vision::HudLayout,
    pub advance: Option<uma_vision::ButtonSpec>,
    pub advance_variants: Vec<uma_vision::ButtonSpec>,
    pub dismiss: Option<uma_vision::ButtonSpec>,
    pub dismiss_variants: Vec<uma_vision::ButtonSpec>,
    pub skill_acquired_close: Option<uma_vision::ButtonSpec>,
    pub training_entry: Option<uma_vision::ButtonSpec>,
    pub training_entry_variants: Vec<uma_vision::ButtonSpec>,
    pub skill_open: Option<uma_vision::ButtonSpec>,
    /// A compulsory race day shows only two large buttons, with the skills on the left.
    pub skill_open_variants: Vec<uma_vision::ButtonSpec>,
    pub skill_shop: Option<uma_vision::SkillShopLayout>,
    pub deck_grid: Option<uma_vision::DeckGridLayout>,
    pub selected_tile: Option<uma_vision::SelectedTileLayout>,
    pub stability_regions: Vec<uma_vision::AnchoredRegion>,
    /// Five training rows in stat order, or member/name-total rows on ClubMembers.
    pub rows: Vec<uma_vision::RowBand>,
    pub end_of_roster: Option<uma_vision::ButtonSpec>,
    pub daily: Option<daily_bind::DailySceneLayout>,
    pub standalone: Option<standalone_bind::StandaloneSceneLayout>,
    #[serde(flatten)]
    pub rules: RuleControlLayout,
}

#[derive(Default)]
pub struct DefaultFrameObserver {
    pub layouts: std::collections::HashMap<SceneId, SceneControlLayout>,
    pub support_index: Option<uma_vision::CardSignatureIndex>,
    pub trainee_index: Option<uma_vision::CardSignatureIndex>,
    pub partner_index: Option<uma_vision::CardSignatureIndex>,
    pub uaf_layout: Option<uma_vision::UafRoiLayout>,
    pub uaf_lexicon: Option<uma_vision::UafLexicon>,
}

impl DefaultFrameObserver {
    pub fn attach(self, engine: &EngineService) -> FrameObserver {
        let available = crate::DailyTaskKind::ALL.into_iter().filter(|&k| self.daily_layout_available(k)).collect();
        let Self {
            mut layouts,
            support_index,
            trainee_index,
            partner_index,
            mut uaf_layout,
            uaf_lexicon,
        } = self;
        if let Some(training) = layouts.get_mut(&SceneId::Training) {
            training.hud.mood_preview = training.selected_tile.as_ref().and_then(|t| t.energy_preview.clone());
            if let (Some(uaf), Some(tile)) = (&mut uaf_layout, &training.selected_tile) {
                uaf.training.partners.clone_from(&tile.partners);
            }
        }
        let trainee_index = trainee_index.map(Arc::new);
        let support_index = support_index.map(Arc::new);
        let uaf_layout = uaf_layout.map(Arc::new);
        let uaf_lexicon = uaf_lexicon.map(Arc::new);
        let stability_regions: std::collections::HashMap<_, _> = layouts.iter()
            .filter(|(_, layout)| !layout.stability_regions.is_empty())
            .map(|(&scene, layout)| (scene, layout.stability_regions.clone()))
            .collect();
        {
            let mut rt = engine.runtime.lock().expect("runtime mutex poisoned");
            rt.daily_layouts = Some(available);
            rt.stability_regions = stability_regions;
            rt.partner_index = partner_index.map(Arc::new);
            rt.uaf_layout = uaf_layout.clone();
            rt.uaf_lexicon = uaf_lexicon.clone();
        }
        let runtime = Arc::clone(&engine.runtime);

        let executor = Arc::clone(&engine.executor);
        Arc::new(move |frame, mapper, stable, scene| {
            let mut controls = ObservedControls::default();
            let (cached, skip_home_fast) = {
                let mut rt = runtime.lock().expect("runtime mutex poisoned");
                if !stable {
                    return controls;
                }
                let cached = (rt.ocr.is_some() || rt.cached_ocr_frame.is_some()).then(|| rt.recognize_ocr_cached(frame));
                let skip_home = scene == SceneId::Home && (rt.daily.is_some() || rt.standalone.is_some());
                (cached, skip_home)
            };
            let boxes = cached.as_ref().map_or(&[][..], |rows| rows.as_slice());
            if uma_vision::universal_modal::is_takeover_or_auth_modal(boxes) {
                controls.account_takeover_detected = true;
                controls.login_exit = uma_vision::universal_modal::login_conflict_exit(boxes);
                controls.daily = Some(OwnedDailyObservation {
                    scene, stable, account_takeover_detected: true, ..Default::default()
                });
                return controls;
            }
            if scene == SceneId::Unknown {
                return controls;
            }
            controls.parity.official_auto = match scene {
                SceneId::PrepConfirm => uma_vision::official_auto::start_tabs(frame, mapper, boxes),
                SceneId::Home => uma_vision::official_auto::home_bubble(frame, mapper, boxes),
                SceneId::SystemModal => {
                    let rt = runtime.lock().expect("runtime mutex poisoned");
                    let page = rt.official_dialog(frame, mapper, boxes).or_else(|| rt.official_running(frame, mapper, boxes));
                    if page.is_some() {
                        controls.parity.official_auto = page;
                        return controls;
                    }
                    None
                }
                _ => None,
            };
            if matches!(scene, SceneId::CultivationLobby | SceneId::Training) {
                controls.career_menu_button = uma_vision::chrome::probe_chrome(frame, mapper)
                    .clear_career_bar().and_then(|bar| bar.menu_tap);
            }
            if !skip_home_fast && let Some(layout) = layouts.get(&scene)
                && layout.account_id_region.is_none()
                && let Some(mut fast) = fast_paths::try_observe_fast(
                    scene, layout, frame, mapper,
                    fast_paths::FastObsCtx {
                        runtime: &runtime,
                        boxes,
                    },
                )
            {
                fast.career_menu_button = controls.career_menu_button;
                fast.parity.official_auto = controls.parity.official_auto;
                return fast;
            }
            let (active_daily_task, entry, catalog) = {
                let rt = runtime.lock().expect("runtime mutex poisoned");
                (rt.daily.as_ref().and_then(crate::DailyRunner::active_task),
                    rt.daily.as_ref().and_then(crate::DailyRunner::entry_scene), rt.catalog.clone())
            };
            let bind_parity = |controls: &mut ObservedControls| {
                if let (Some(obs), Some(entry)) = (&mut controls.daily, entry) {
                    daily_bind::check_entry(obs, entry, &layouts);
                }
                if matches!(scene, SceneId::SystemModal | SceneId::StaminaRecovery) {
                    let exec = executor.lock().expect("executor mutex poisoned");
                    controls.retain_pending_tp(exec.as_ref().and_then(|ex| ex.ledger().active()));
                }
                if let Some(layout) = layouts.get(&scene) {
                    let read = |region: Option<uma_vision::AnchoredRegion>| {
                        let rect = region?.pixels(mapper)?;
                        let mut hits = boxes.iter().filter(|b| b.centered_in(rect));
                        let value = hits.next()?.confident_text(CONFIDENCE)?;
                        hits.next().is_none().then_some(value)
                    };
                    controls.parity.account_id = read(layout.account_id_region).and_then(controls::trainer_id);
                }
                let probe = parity_bind::Probe { frame, boxes, confidence: CONFIDENCE };
                probe.bind(scene, controls, catalog.as_deref());
                if scene == SceneId::RaceResult && active_daily_task.is_none() {
                    controls.parity.race_jewels = uma_vision::race_jewels::observed_jewels(
                        frame, mapper, boxes, CONFIDENCE, runtime.lock().expect("runtime mutex poisoned").ocr.as_ref(),
                    );
                }
                if scene == SceneId::DailyMenu && active_daily_task.is_none() {
                    // A career never goes through the races menu. The way on is back home.
                    controls.continue_button = uma_vision::daily_cn::DailyPage { frame, mapper, boxes }.home();
                }
            };
            let resolve_evo = |controls: &mut ObservedControls| {
                if let Some(evo) = controls.skill_evolution.as_ref().filter(|e| e.is_complete_modal)
                    && let Some(cat) = catalog.as_deref()
                {
                    controls.evolved_skill_ids = crate::vision_skill_shop::resolve_evolved_skill_ids(&evo.modal_skill_labels, cat);
                }
            };
            const CONFIDENCE: f32 = 0.9;
            let observe_uaf = |controls: &mut ObservedControls| {
                if let Some(ul) = uaf_layout.as_deref()
                {
                    let rt = runtime.lock().expect("runtime mutex poisoned");
                    crate::vision_career_uaf::observe_uaf_controls(scene, frame, mapper, ul, uaf_lexicon.as_deref(), boxes, CONFIDENCE, rt.ocr.as_ref(), controls);
                    crate::vision_uaf_badge::read_consultation_badge(frame, mapper, ul, boxes, CONFIDENCE, controls);
                }
            };
            let observe_trainee = |controls: &mut ObservedControls| {
                if scene == SceneId::EventChoice {
                    trainee::observe_event_picture(frame, mapper, controls, trainee_index.as_deref());
                }
                if matches!(scene, SceneId::PrepTrainee | SceneId::PrepConfirm | SceneId::PrepLegacy
                    | SceneId::SkillPurchase | SceneId::SystemModal)
                {
                    let rt = runtime.lock().expect("runtime mutex poisoned");
                    trainee::observe_with_index(scene, frame, mapper, boxes, &rt, controls, trainee_index.as_deref());
                }
            };
            if matches!(
                scene,
                SceneId::PrepScenario | SceneId::PrepTrainee | SceneId::PrepLegacy
                    | SceneId::PrepDeck | SceneId::PrepConfirm | SceneId::StaminaRecovery
                    | SceneId::SystemModal
            ) {
                controls.prep_ocr_boxes = boxes.to_vec();
                if !matches!(scene, SceneId::PrepScenario | SceneId::StaminaRecovery) {
                    controls.trainee_index.clone_from(&trainee_index);
                    controls.support_index.clone_from(&support_index);
                }
            }
            let Some(layout) = layouts.get(&scene) else {
                RuleControlLayout::observe_uncalibrated_scene(scene, &mut controls, frame, mapper, boxes, CONFIDENCE);
                controls.read_reroll_cost(frame, mapper, &runtime);
                observe_uaf(&mut controls);
                resolve_evo(&mut controls);
                observe_trainee(&mut controls);
                daily_bind::populate_daily(scene, stable, None, active_daily_task, frame, mapper, boxes, CONFIDENCE, &mut controls);
                standalone_bind::populate_standalone(&standalone_bind::StandaloneBindCtx {
                    scene, layout: None, end_of_roster: None, expected_legacy_rows: 0, scanned_rows: &[],
                    frame, mapper, boxes, confidence: CONFIDENCE,
                }, &mut controls);
                bind_parity(&mut controls);
                return controls;
            };
            let point = |spec: &uma_vision::ButtonSpec| {
                let (x, y) =
                    uma_vision::probe_button(frame, mapper, spec, boxes, CONFIDENCE)?.tap_center;
                Some((i32::try_from(x).ok()?, i32::try_from(y).ok()?))
            };
            controls.continue_button = layout
                .advance
                .as_ref()
                .and_then(point)
                .or_else(|| layout.advance_variants.iter().find_map(point));
            controls.dismiss_notice = layout
                .dismiss
                .as_ref()
                .and_then(point)
                .or_else(|| layout.dismiss_variants.iter().find_map(point));
            controls.skill_acquired_close = layout.skill_acquired_close.as_ref().and_then(point);
            controls.training_entry = layout.training_entry.iter()
                .chain(&layout.training_entry_variants).find_map(point);
            controls.skill_open = layout.skill_open.iter()
                .chain(&layout.skill_open_variants).find_map(point);
            if let Some(grid) = &layout.deck_grid {
                let slots = uma_vision::observe_deck_grid(
                    frame,
                    mapper,
                    grid,
                    support_index.as_deref(),
                );
                controls.deck_slots = Some(slots);
            }
            observe_uaf(&mut controls);
            let race_day = layout.rules.race_day_buttons(&layout.skill_open_variants, frame, mapper, boxes, CONFIDENCE);
            let mut hud = {
                let rt = runtime.lock().expect("runtime mutex poisoned");
                layout.hud.observe_boxes_with_ocr(frame, mapper, boxes, rt.ocr.as_ref(), CONFIDENCE, race_day)
            };
            if let [Some(c0), Some(c1), Some(c2), Some(c3), Some(c4)] = hud.turn.five_status_caps {
                controls.observed_caps = Some([c0, c1, c2, c3, c4]);
            }
            match scene {
                SceneId::Training | SceneId::CultivationLobby => {
                    layout.rules.observe(&mut controls, &hud, frame, mapper, boxes, CONFIDENCE);
                }
                SceneId::EventChoice => layout.rules.observe_event_choice(&mut controls, frame, mapper, boxes, CONFIDENCE),
                SceneId::RaceEntry => layout.rules.observe_race_entry(&mut controls, frame, mapper, boxes, CONFIDENCE, runtime.lock().expect("runtime mutex poisoned").ocr.as_ref()),
                SceneId::RaceResult => layout.rules.observe_race_result(&mut controls, frame, mapper, boxes, CONFIDENCE),
                SceneId::AlarmPrompt => layout.rules.observe_alarm(&mut controls, frame, mapper, boxes, CONFIDENCE),
                SceneId::SkillPurchase => RuleControlLayout::observe_skill_purchase(layout.skill_shop.as_ref(), &mut controls, &mut hud.turn, frame, mapper, boxes, runtime.lock().expect("runtime mutex poisoned").ocr.as_ref()),
                SceneId::FactorResult => layout.rules.observe_factor_result(&mut controls, frame, mapper, boxes),
                SceneId::CareerPlayback | SceneId::SkillEvolution | SceneId::Outing | SceneId::StoryReader | SceneId::StartupLogo => {
                    RuleControlLayout::observe_uncalibrated_scene(scene, &mut controls, frame, mapper, boxes, CONFIDENCE);
                }
                _ => layout.rules.observe_modal(scene, &mut controls, frame, mapper, boxes),
            }
            controls.read_reroll_cost(frame, mapper, &runtime);
            resolve_evo(&mut controls);
            observe_trainee(&mut controls);
            daily_bind::populate_daily(scene, stable, layout.daily.as_ref(), active_daily_task, frame, mapper, boxes, CONFIDENCE, &mut controls);
            controls.hud_turn = Some(hud.turn);
            let bands = &layout.rows;
            // UAF cards sit at three heights, which fixed bands cannot follow.
            let uaf_rows = uaf_layout.as_deref()
                .filter(|_| scene == SceneId::Training)
                .and_then(|uaf| uma_vision::uaf_training_rows(
                    frame, mapper, uaf, uaf_lexicon.as_deref().map(|l| &l.sports_names), boxes));
            let sport_cards = uaf_rows.is_some();
            let rows = uaf_rows.unwrap_or_else(|| uma_vision::scan_rows(frame, mapper, bands, boxes, CONFIDENCE));
            for row in &rows {
                if matches!(scene, SceneId::Training | SceneId::CultivationLobby)
                    && let Some(train) = hud.training.get(row.row_index)
                    && (row.text.is_some()
                        || row.is_selected.is_some()
                        || train.stat_gains.iter().any(Option::is_some))
                {
                    controls.turn_options.push(TurnOption {
                        train: row.row_index as i32,
                        target: (row.tap_center.0 as i32, row.tap_center.1 as i32),
                        visual_score: train.stat_gains.iter().map(|g| g.map(i32::from)).sum(),
                        consumes: None,
                    });
                }
            }
            if scene == SceneId::Training {
                if controls.restriction.is_none() && !controls.restriction_conflict
                    && let Some(enabled) = uma_vision::training_scan::goldship_restrict_check(frame, mapper, bands)
                {
                    controls.restriction = if enabled.iter().all(|&on| on) {
                        Some(TrainingRestriction::Unrestricted)
                    } else {
                        enabled.iter().position(|&on| on).map(|i| TrainingRestriction::Only(i as u8))
                    };
                }
                let sel_slot = controls.bind_training_tiles(&rows);
                if let Some(sel_slot) = sel_slot
                    && let Some(tile_layout) = layout.selected_tile.as_ref()
                {
                    // Sport cards replace the facilities and have no facility level to read.
                    let no_facility = sport_cards.then(|| uma_vision::SelectedTileLayout {
                        facility_level: None, facility_level_header: None, ..tile_layout.clone()
                    });
                    let tile_layout = no_facility.as_ref().unwrap_or(tile_layout);
                    let rt = runtime.lock().expect("runtime mutex poisoned");
                    if rt.follow.is_some() {
                        controls.partner_portraits = tile_layout.partners.iter().map(|slot| slot.portrait).collect();
                    }
                    controls.selected_tile_detail = Some(uma_vision::observe_selected_tile(
                        sel_slot,
                        frame,
                        mapper,
                        tile_layout,
                        boxes,
                        CONFIDENCE,
                        uma_vision::TilePartnerRefs {
                            rows: bands,
                            deck_vectors: &rt.vision_tracker.deck_vectors,
                            npc_vectors: &Default::default(),
                            ocr: rt.ocr.as_ref(),
                            five_status: controls.hud_turn.as_ref().map_or([None; 5], |h| h.five_status),
                        },
                    ));
                }
            }
            standalone_bind::populate_standalone(&standalone_bind::StandaloneBindCtx {
                scene, layout: layout.standalone.as_ref(), end_of_roster: layout.end_of_roster.as_ref(),
                expected_legacy_rows: bands.len(), scanned_rows: &rows,
                frame, mapper, boxes, confidence: CONFIDENCE,
            }, &mut controls);
            bind_parity(&mut controls);
            controls
        })
    }
}

#[path = "runtime_observer/parity_bind.rs"]
mod parity_bind;
mod controls;
mod daily_bind;
mod fast_paths;
mod rules;
mod standalone_bind;
mod tp_result;
#[cfg(test)]
mod binders_tests;
#[cfg(test)]
mod w3b_calibration_tests;
pub(crate) use controls::map_source_for_config;
pub use uma_vision::universal_modal::is_account_takeover_text;
pub(crate) use controls::{config_body, parse_config};
pub use controls::{OwnedDailyObservation, load_config_file, save_config_file};
pub use daily_bind::DailySceneLayout;
pub use rules::{RaceCalibration, RaceEvidence, RuleControlLayout, RuleTileBadges};
pub use standalone_bind::StandaloneSceneLayout;
