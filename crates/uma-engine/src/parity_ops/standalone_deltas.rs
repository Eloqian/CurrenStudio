//! Read the next visible story and preserve its scroll position.
use uma_core::ActionIntent;
use uma_vision::ObservedScrollbar;

use super::ScrollGesture;
use crate::daily_flow::{tap, wait};
use crate::flow::Point;

mod story;
pub use story::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoryCategory {
    #[default]
    Main,
    Character,
    Extra,
    Side,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SideStoryConfig {
    pub prioritize_carrot_rewards: bool,
    pub carrot_confirm_max_retries: u8,
    pub consecutive_carrot_hit_threshold: u8,
    pub max_scroll_steps: u16,
    pub enabled_categories: Vec<StoryCategory>,
}

impl Default for SideStoryConfig {
    fn default() -> Self {
        Self {
            prioritize_carrot_rewards: true,
            carrot_confirm_max_retries: 5,
            consecutive_carrot_hit_threshold: 2,
            max_scroll_steps: 120,
            enabled_categories: Vec::new(),
        }
    }
}
