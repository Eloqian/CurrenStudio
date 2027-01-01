//! The five trainings side by side, as far as this turn has shown them.
use super::FollowPicture;
use crate::CommittedSnapshot;
use crate::runtime_parity::state::RuntimeController;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use uma_core::{SceneId, UafSportColor};
use uma_vision::{ObservedPartner, card_matcher::{THUMBNAIL_SIDE, partner_thumbnail}};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowTile {
    pub color: Option<UafSportColor>,
    /// Levels its own sport gains.
    pub level_gain: Option<u8>,
    /// Null when unread, also for a stat the training does not raise.
    pub gains: [Option<u16>; 5],
    pub skill_points: Option<u16>,
    pub failure_rate: Option<u8>,
    /// Change of the vitality bar in percent.
    pub vitality: Option<i16>,
    pub partners: Vec<FollowPartner>,
    /// The game offers this training on this turn.
    pub open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowPartner {
    /// 0 to 4 follow the stats, 5 means friend and 6 means group. Null for people without a card.
    pub card_type: Option<u8>,
    pub bond: Option<u8>,
    pub hint: bool,
    pub friendship: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Base64 JPEG from the local training preview. Never included in diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<String>,
}

/// A confirmed person keeps one picture for this turn, even on another training.
/// Cleared together with the training board and whenever the deck changes.
#[derive(Debug, Default)]
pub(super) struct Portraits {
    deck: [Option<u32>; 6],
    images: [Option<String>; 9],
}

fn portrait(picture: &FollowPicture, slot: usize, row: usize, partner: &ObservedPartner) -> Option<String> {
    let controls = &picture.controls;
    let shown = controls.selected_tile_detail.as_ref().filter(|d| d.slot == slot)?;
    // The tracker can retain an earlier reading during a flash or a switch.
    if shown.partners.get(row)?.portrait_vector.as_ref()? != partner.portrait_vector.as_ref()? {
        return None;
    }
    let rgb = partner_thumbnail(&picture.frame, &picture.mapper, *controls.partner_portraits.get(row)?)?;
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 86)
        .encode(&rgb, THUMBNAIL_SIDE, THUMBNAIL_SIDE, jpeg_encoder::ColorType::Rgb).ok()?;
    Some(STANDARD.encode(bytes))
}

impl Portraits {
    fn identity<'a>(&self, p: &ObservedPartner, catalog: Option<&'a uma_brain::GameCatalog>) -> Option<(usize, &'a str)> {
        match (p.deck_slot, p.npc_slot) {
            (Some(s), None) => {
                let card = catalog?.support_card_by_id((*self.deck.get(s)?)?)?;
                Some((s, card.character_name.as_deref()?))
            }
            (None, Some(s)) => {
                let name = *["秋川理事长", "乙名史记者", "都留岐凉花"].get(s)?;
                Some((6 + s, name))
            }
            _ => None,
        }
    }

    pub(super) fn board(
        &mut self, rt: &RuntimeController, game: &CommittedSnapshot, scene: SceneId, picture: Option<&FollowPicture>,
    ) -> Option<[FollowTile; 5]> {
        if !matches!(scene, SceneId::Training | SceneId::CultivationLobby | SceneId::UafConsultation) {
            return None;
        }
        let tracker = &rt.vision_tracker;
        let bundle = tracker.turn_bundle(game)?;
        let history = &tracker.uaf.history;
        let deck = tracker.deck_slots.each_ref().map(|s| s.as_ref()?.card_id);
        if self.deck != deck || tracker.uaf.career_doubted {
            self.deck = deck;
            self.images = Default::default();
        }
        let picture = picture.filter(|p| scene == SceneId::Training && p.scene == scene);
        let tiles: [FollowTile; 5] = std::array::from_fn(|slot| {
            let mut tile = FollowTile {
                color: history.training_colors[slot],
                level_gain: history.level_gain(slot, bundle.turn),
                open: bundle.target_mask & (1 << slot) != 0,
                ..Default::default()
            };
            if let Some(seen) = &bundle.tiles[slot] {
                (tile.gains, tile.skill_points, tile.failure_rate) = (seen.stat_gains, seen.skill_pt_gain, seen.fail_rate);
                // The UI adds this to the rounded current bar. Round the endpoint, not the loss.
                tile.vitality = seen.vital_delta_pct.map(|delta| match bundle.lobby_vital_pct {
                    Some(start) => (start + delta).round() as i16 - start.round() as i16,
                    None => delta.round() as i16,
                });
                for (row, p) in seen.partners.iter().enumerate().filter(|(_, p)| p.occupied) {
                    let mut person = FollowPartner {
                        card_type: p.card_type.filter(|_| p.npc_slot.is_none()),
                        bond: p.bond_pct,
                        hint: p.has_hint == Some(true),
                        friendship: crate::vision_assemble::friendship_training(p, slot),
                        name: None,
                        portrait: None,
                    };
                    if !tracker.uaf.career_doubted && bundle.swept_mask & (1 << slot) != 0
                        && let Some((index, name)) = self.identity(p, rt.catalog.as_deref())
                    {
                        person.name = Some(name.into());
                        let image = &mut self.images[index];
                        if image.is_none() && let Some(picture) = picture {
                            *image = portrait(picture, slot, row, p);
                        }
                        person.portrait.clone_from(image);
                    }
                    tile.partners.push(person);
                }
            }
            tile
        });
        tiles.iter().any(|tile| tile.color.is_some() || tile.gains.iter().any(Option::is_some)).then_some(tiles)
    }
}

#[test]
fn a_preview_rounds_the_result_once_even_if_the_bar_starts_between_ticks() {
    let mut rt = RuntimeController::from_config(&Default::default());
    let mut p = crate::runtime_tests::proposal("run");
    p.turn = 26;
    let game = crate::StateCommitter::new("test", uma_core::StateSource::Vision).commit(p).unwrap();
    let page = crate::ObservedControls {
        hud_turn: Some(uma_vision::VisionTurnObservation {
            turn: Some(26), vital_pct: Some(64.53674), ..Default::default()
        }),
        ..Default::default()
    };
    rt.vision_tracker.observe_frame("test", game.identity.source_epoch, "run", game.scenario, SceneId::CultivationLobby, &page);
    let b = rt.vision_tracker.bundle.as_mut().unwrap();
    b.tiles[4] = Some(uma_vision::ObservedTileDetail {
        slot: 4, stat_gains: [13, 0, 0, 0, 52].map(Some), vital_delta_pct: Some(-9.265176), ..Default::default()
    });
    let start = b.vital_pct_rounded().unwrap() as i16;
    let tiles = Portraits::default().board(&rt, &game, SceneId::Training, None).unwrap();
    assert_eq!(start + tiles[4].vitality.unwrap(), 55);
    assert_eq!(tiles[0].vitality, None);
}
