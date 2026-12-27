//! A trainee is identified by one complete outfit title and its character
//! in the same header. Support cards and parents are outside these bands.
use super::{bracketed_title, strip_norm};
use uma_brain::GameCatalog;
use uma_core::{AnchorZone, Frame, SceneId, StageRect, ViewportMapper};
use uma_vision::{AnchoredRegion, OcrEngine, OcrTextBox};

const LABEL: f32 = 0.85;

pub(crate) fn identify(
    scene: SceneId,
    catalog: &GameCatalog,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<u32> {
    let corners = match scene {
        SceneId::PrepTrainee => [0.04, 0.29, 0.60, 0.36],
        SceneId::PrepConfirm => [0.23, 0.25, 0.70, 0.33],
        // Only called for a positively identified status panel.
        SceneId::SystemModal => [0.46, 0.105, 0.90, 0.163],
        _ => return None,
    };
    let header = AnchoredRegion { corners, zone: AnchorZone::Scale }.pixels(mapper)?;
    identify_header(header, catalog, frame, boxes, ocr)
}

fn identify_header(
    header: StageRect,
    catalog: &GameCatalog,
    frame: &Frame,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<u32> {
    let labels = boxes.iter().filter(|b| b.centered_in(header));
    let mut titles = labels
        .clone()
        .filter_map(|b| Some((b, bracketed_title(&b.text)?)));
    let (hit, title) = titles.next()?;
    if titles.next().is_some() {
        return None;
    }
    if hit.confident_text(LABEL).is_none() {
        // The two thin brackets can dominate a short label's mean score.
        // Re-read only the enclosed text, independently of the name below.
        let r = hit.rect_px;
        let inset = r.height.div_ceil(3);
        let line = StageRect {
            x: r.x + inset,
            width: r.width.checked_sub(2 * inset)?,
            ..r
        };
        let read = ocr?.recognize_roi(frame, line).ok()??;
        if read.confident_text(LABEL)? != title {
            return None;
        }
    }
    let card = nearly_titled(catalog, title)?;
    let mut matched = false;
    for label in labels.filter_map(|b| b.confident_text(LABEL)) {
        let name = character_label(label);
        if matches_character(card, name) {
            matched = true;
        } else if names_another(catalog, name) {
            return None;
        } else {
            matched |= card.character_name.as_deref().is_some_and(|own| nearly(&strip_norm(own), &strip_norm(name)));
        }
    }
    matched.then_some(card.id)
}

/// The outfit with this title. No two of the catalog share one.
fn titled<'a>(catalog: &'a GameCatalog, title: &str) -> Option<&'a uma_brain::CatalogCard> {
    let title = strip_norm(title);
    catalog.trainees().find(|card| !title.is_empty() && strip_norm(&card.name) == title)
}

/// The same with one character read wrongly, as long as only one outfit is that close.
fn nearly_titled<'a>(catalog: &'a GameCatalog, title: &str) -> Option<&'a uma_brain::CatalogCard> {
    titled(catalog, title).or_else(|| {
        let title = strip_norm(title);
        let mut close = catalog.trainees().filter(|card| nearly(&strip_norm(&card.name), &title));
        close.next().filter(|_| close.next().is_none())
    })
}

/// Shorter names differ by a single character from too many others.
fn nearly(name: &str, read: &str) -> bool {
    name.chars().count() > 2 && read.chars().count() > 2 && uma_brain::within_one_edit(name, read)
}

fn character_label(text: &str) -> &str {
    text.rsplit_once([']', '］', '】']).map_or(text, |(_, name)| name.trim())
}

fn matches_character(card: &uma_brain::CatalogCard, name: &str) -> bool {
    let name = strip_norm(name);
    !name.is_empty() && (card.character_name.as_deref().is_some_and(|own| strip_norm(own) == name) || strip_norm(&card.nickname) == name)
}

fn names_another(catalog: &GameCatalog, name: &str) -> bool {
    catalog.trainees().any(|other| matches_character(other, name))
}

/// Evidence must describe the same outfit. A conflict (including during a
/// selection animation) cannot authorize either identity.
pub(crate) fn corroborate(
    scene: SceneId,
    header: Option<u32>,
    frame: &Frame,
    mapper: &ViewportMapper,
    index: Option<&uma_vision::CardSignatureIndex>,
) -> Option<u32> {
    use uma_vision::card_matcher::match_portrait;
    let portrait = index.and_then(|index| match scene {
        // PrepTrainee displays a 3D stage bust + green name ribbon rather than a 2D square portrait.
        SceneId::PrepConfirm => match_portrait(
            frame,
            mapper,
            AnchoredRegion {
                corners: [0.055, 0.24, 0.215, 0.33],
                zone: AnchorZone::Scale,
            },
            index,
        )
        .map(|(id, _)| id),
        _ => None,
    });
    agree(header, portrait)
}

fn agree(header: Option<u32>, portrait: Option<u32>) -> Option<u32> {
    match (header, portrait) {
        (Some(a), Some(b)) if a != b => None,
        _ => header.or(portrait),
    }
}

pub(crate) fn identify_formation(
    region: AnchoredRegion,
    portrait: Option<u32>,
    catalog: &GameCatalog,
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    ocr: Option<&OcrEngine>,
) -> Option<u32> {
    let region = region.pixels(mapper)?;
    let header = identify_header(region, catalog, frame, boxes, ocr);
    let id = agree(header, portrait)?;
    let card = catalog.trainee_by_id(id)?;
    // Even a partial header can contradict the portrait on a transition frame.
    for text in boxes.iter().filter(|b| b.centered_in(region)).filter_map(|b| b.confident_text(LABEL))
    {
        // A title that is no known one was misread and says nothing.
        if bracketed_title(text).and_then(|title| titled(catalog, title)).is_some_and(|other| other.id != id) {
            return None;
        }
        let name = character_label(text);
        if !matches_character(card, name) && names_another(catalog, name) {
            return None;
        }
    }
    Some(id)
}

impl crate::vision_career::VisionCareerTracker {
    pub(crate) fn observe_trainee(&mut self, scene: SceneId, controls: &crate::ObservedControls) {
        // A new selection invalidates the previous outfit even if its OCR is incomplete.
        // PrepConfirm only overwrites when positively read so post-click fade-out frames never wipe uma_id.
        if matches!(scene, SceneId::PrepScenario | SceneId::PrepTrainee)
            || controls.observed_uma_id.is_some()
        {
            self.uma_id = controls.observed_uma_id;
        }
        // The bubbles fade before the page does, so an unread frame proves nothing.
        // Leaving the page still needs a reading of the pair shown at that moment.
        match scene {
            SceneId::PrepScenario | SceneId::PrepTrainee => self.zhong_ma_blue = None,
            SceneId::PrepLegacy if controls.prep_legacy_blue.is_some() => {
                self.zhong_ma_blue = controls.prep_legacy_blue;
            }
            _ => {}
        }
        self.prep_legacy_grades = match scene {
            SceneId::PrepLegacy => self.uma_id.zip(controls.prep_legacy_aptitudes),
            SceneId::PrepDeck | SceneId::PrepConfirm | SceneId::StaminaRecovery => {
                self.prep_legacy_grades
            }
            _ => None,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_tests::{proposal, screen};
    use crate::vision_prep::{
        bind_vision_prep,
        tests::{b, mk},
    };
    use crate::{ObservedControls, ScenarioContext, StateCommitter};
    use uma_core::{AppConfig, StateSource};

    /// Texts and places of 26 December, 22:04. The recognition knows neither ê nor the spaces.
    #[test]
    fn a_title_read_without_its_accents_and_spaces_names_the_outfit() {
        let card = |id: u32, name: &str, character: &str| uma_brain::CatalogCard {
            id, name: name.into(), character_id: id / 100, nickname: String::new(),
            character_name: Some(character.into()), card_type: None, rarity: None,
        };
        let mut catalog = GameCatalog::default();
        catalog.set_trainee_cards_for_test(vec![
            card(107601, "Saisir le rêve", "樱花桂冠"), card(103203, "Σ Experiment", "爱丽速子"),
            card(100201, "无声无瑕", "无声铃鹿"),
        ]);
        let frame = mk(720, 1280, &[]);
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let region = AnchoredRegion { corners: [0.23, 0.21, 0.70, 0.29], zone: AnchorZone::Scale };
        let read = |title: &str, name: &str, portrait| {
            let boxes = [b(title, [0.2556, 0.2289, 0.5014, 0.25], 720, 1280), b(name, [0.2528, 0.2547, 0.3944, 0.2789], 720, 1280)];
            identify_formation(region, portrait, &catalog, &frame, &mapper, &boxes, None)
        };
        assert_eq!(read("[Saisirlereve]", "樱花桂冠", None), Some(107601));
        // A title that cannot be read does not refute the portrait, another outfit's title does.
        assert_eq!(read("[ZExperiment]", "爱丽速子", Some(103203)), Some(103203));
        // One character more or less names it as well, unless the name below is another's.
        assert_eq!(read("[ZExperiment]", "爱丽速子", None), Some(103203));
        assert_eq!(read("[无声无暇]", "无声铃廉", None), Some(100201));
        assert_eq!(read("[无声无暇]", "爱丽速子", None), None);
        assert_eq!(read("[无色无暇]", "无声铃鹿", None), None);
        assert_eq!(read("[无声无瑕]", "无声铃鹿", Some(107601)), None);
    }

    #[test]
    fn confirm_requires_current_outfit_and_character_above_the_parents() {
        let mut catalog = GameCatalog::default();
        catalog.set_trainee_cards_for_test(vec![uma_brain::CatalogCard {
            id: 100201,
            name: "[无声无瑕]".into(),
            character_id: 1002,
            nickname: "铃鹿".into(),
            character_name: Some("无声铃鹿".into()),
            card_type: None,
            rarity: None,
        }]);
        let game = StateCommitter::new("test", StateSource::Vision)
            .commit(proposal("prep"))
            .unwrap();
        let cfg = AppConfig::default();
        let scr = screen(SceneId::PrepConfirm);
        let frame = mk(360, 640, &[]);
        let mapper = ViewportMapper::from_size(360, 640).unwrap();
        let read = |boxes, id| {
            let mut ctx = ScenarioContext::new(&game, &scr, &cfg, 0);
            let c = ObservedControls {
                prep_ocr_boxes: boxes,
                observed_uma_id: id,
                ..Default::default()
            };
            bind_vision_prep(&mut ctx, &frame, &mapper, &c, Some(&catalog));
            ctx.prep.observed_trainee_id
        };
        let outfit = b("[无声无瑕]", [0.24, 0.26, 0.40, 0.29], 360, 640);
        let name = b("无声铃鹿", [0.24, 0.29, 0.40, 0.32], 360, 640);
        let parent = b("无声铃鹿", [0.24, 0.43, 0.40, 0.46], 360, 640);
        let other = b("[浪间翠玉]", [0.48, 0.26, 0.60, 0.29], 360, 640);
        assert_eq!(read(vec![], Some(100201)), Some(100201));
        assert_eq!(read(vec![outfit.clone(), parent.clone()], None), None);
        assert_eq!(read(vec![outfit.clone(), other, name.clone()], None), None);
        assert_eq!(read(vec![name.clone()], None), None);
        assert_eq!(read(vec![outfit, name, parent], None), Some(100201));
    }

}
