//! Only explicit calibration and evidence from this frame can identify a tool step.
use super::*;
use crate::{OwnedSideStoryObs, ScrollGesture};
use crate::StoryCategory;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StoryLayout {
    categories: Vec<(StoryCategory, ColorMarker)>,
    return_to_list: Option<ButtonSpec>,
    next_category: Option<(StoryCategory, ButtonSpec)>,
    playback: Option<ButtonSpec>,
    viewport: Option<AnchoredRegion>,
    scrollbar: Option<AnchoredRegion>,
}

impl StandaloneBindCtx<'_> {
    fn token(&self, region: AnchoredRegion) -> Option<&str> {
        let rect = region.pixels(self.mapper)?;
        let mut hits = self.boxes.iter().filter(|b| b.centered_in(rect));
        let text = hits.next()?.confident_text(self.confidence)?;
        hits.next().is_none().then_some(text)
    }

    fn story(&self, l: &StoryLayout, c: &mut ObservedControls) {
        let nav = &mut c.parity.story_navigation;
        let mut categories = l
            .categories
            .iter()
            .filter(|(_, marker)| marker.observe(self.frame, self.mapper) == Some(true));
        nav.category = categories
            .next()
            .filter(|_| categories.next().is_none())
            .map(|(id, _)| *id);
        nav.next_category = l
            .next_category
            .as_ref()
            .and_then(|(id, button)| Some((*id, self.point(button)?)));
        nav.return_to_list = l.return_to_list.as_ref().and_then(|b| self.point(b));
        nav.playback = l.playback.as_ref().and_then(|b| self.point(b));
        let obs = c.parity.side_story.insert(OwnedSideStoryObs {
            frame_id: self.frame.frame_id,
            ..Default::default()
        });
        if let Some(gutter) = l.scrollbar {
            obs.scrollbar =
                uma_vision::probe_skill_scrollbar(self.frame, self.mapper, Some(gutter));
        }
        if let Some(r) = l.viewport.and_then(|v| v.pixels(self.mapper)) {
            let x = (r.x + r.width / 2) as i32;
            obs.scroll_down = Some(ScrollGesture {
                from: (x, (r.y + r.height * 82 / 100) as i32),
                to: (x, (r.y + r.height * 22 / 100) as i32),
                duration_ms: 420,
            });
            let labels: Vec<_> = self
                .boxes
                .iter()
                .filter(|b| b.centered_in(r))
                .map(|b| Some((b.rect_px.y, b.rect_px.x, b.confident_text(self.confidence)?)))
                .collect::<Option<_>>()
                .unwrap_or_default();
            if !labels.is_empty() {
                let mut labels = labels;
                labels.sort_unstable();
                obs.content_sig = Some(
                    labels
                        .into_iter()
                        .flat_map(|(_, _, s)| s.bytes().chain([0]))
                        .fold(0xcbf2_9ce4_8422_2325u64, |hash, b| {
                            (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
                        }),
                );
            }
        }
    }
}

pub(super) fn bind(ctx: &StandaloneBindCtx<'_>, c: &mut ObservedControls) {
    let Some(l) = ctx.layout else { return };
    if ctx.scene == SceneId::ClubMembers {
        c.standalone.club_id = l
            .club_identity
            .and_then(|r| ctx.token(r))
            .map(str::to_owned);
    }
    if let Some(story) = &l.story_navigation {
        ctx.story(story, c);
    }
}
