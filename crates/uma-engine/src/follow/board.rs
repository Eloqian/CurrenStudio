//! The five trainings side by side, as far as this turn has shown them.
use crate::CommittedSnapshot;
use crate::vision_career::VisionCareerTracker;
use serde::{Deserialize, Serialize};
use uma_core::{SceneId, UafSportColor};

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
}

/// None until something of this turn's trainings has been seen.
pub(super) fn of(tracker: &VisionCareerTracker, game: &CommittedSnapshot, scene: SceneId) -> Option<[FollowTile; 5]> {
    if !matches!(scene, SceneId::Training | SceneId::CultivationLobby | SceneId::UafConsultation) {
        return None;
    }
    let bundle = tracker.turn_bundle(game)?;
    let history = &tracker.uaf.history;
    let tiles: [FollowTile; 5] = std::array::from_fn(|slot| {
        let mut tile = FollowTile {
            color: history.training_colors[slot],
            level_gain: history.level_gain(slot, bundle.turn),
            open: bundle.target_mask & (1 << slot) != 0,
            ..Default::default()
        };
        if let Some(seen) = &bundle.tiles[slot] {
            (tile.gains, tile.skill_points, tile.failure_rate) = (seen.stat_gains, seen.skill_pt_gain, seen.fail_rate);
            tile.vitality = seen.vital_delta_pct.map(|pct| pct.round() as i16);
            tile.partners = seen.partners.iter().filter(|p| p.occupied).map(|p| FollowPartner {
                card_type: p.card_type.filter(|_| p.npc_slot.is_none()),
                bond: p.bond_pct,
                hint: p.has_hint == Some(true),
                friendship: p.is_rainbow == Some(true),
            }).collect();
        }
        tile
    });
    tiles.iter().any(|tile| tile.color.is_some() || tile.gains.iter().any(Option::is_some)).then_some(tiles)
}
