use super::*;
use crate::StandaloneObservation;
use uma_vision::{probe_skill_scrollbar, skill_scan::ScrollbarState};

impl StandaloneBindCtx<'_> {
    pub(super) fn point(&self, spec: &ButtonSpec) -> Option<crate::flow::Point> {
        probe_point(self.frame, self.mapper, spec, self.boxes, self.confidence)
    }

    // Keep a blank slot distinct from an uncertain OCR fragment.
    pub(super) fn text(&self, region: AnchoredRegion) -> Result<Option<String>, ()> {
        let rect = region.pixels(self.mapper).ok_or(())?;
        if self.boxes.iter().any(|b| b.centered_in(rect) && b.confident_text(self.confidence).is_none()) {
            return Err(());
        }
        Ok(join_region_text(self.mapper, region, self.boxes, self.confidence))
    }

    fn navigation(
        &self,
        viewport: Option<AnchoredRegion>,
        gutter: Option<AnchoredRegion>,
        end: Option<&ButtonSpec>,
    ) -> (Option<ScrollGesture>, bool) {
        // None would otherwise probe the skill shop's default gutter.
        let state = gutter.map_or(ScrollbarState::Unknown, |region| {
            probe_skill_scrollbar(self.frame, self.mapper, Some(region)).effective_state()
        });
        let end = end.and_then(|spec| self.point(spec)).is_some();
        match state {
            ScrollbarState::NoBar | ScrollbarState::Bar { at_bottom: true, .. } => (None, true),
            ScrollbarState::Unknown => (None, end),
            ScrollbarState::Bar { .. } if end => (None, false), // conflicting evidence
            ScrollbarState::Bar { .. } => {
                let next = viewport.and_then(|v| v.pixels(self.mapper)).map(|r| {
                    let x = (r.x + r.width / 2) as i32;
                    ScrollGesture {
                        from: (x, (r.y + r.height * 82 / 100) as i32),
                        to: (x, (r.y + r.height * 22 / 100) as i32),
                        duration_ms: 420,
                    }
                });
                (next, false)
            }
        }
    }

    // Blank trailing slots are allowed on the last page. A gap, partial token or
    // low-confidence text cannot be used as evidence of an empty slot.
    fn rows<T>(
        &self,
        specs: &[LabeledRosterRowSpec],
        last: bool,
        parse: impl Fn(&LabeledRosterRowSpec, String, &str) -> Option<T>,
    ) -> Option<Vec<T>> {
        let mut rows = Vec::new();
        for (index, spec) in specs.iter().enumerate() {
            let key = self.text(spec.key_region).ok()?;
            let value = self.text(spec.value_region).ok()?;
            if last && key.is_none() && value.is_none() {
                continue;
            }
            if rows.len() != index {
                return None;
            }
            let key = key?.trim().to_owned();
            if key.is_empty() {
                return None;
            }
            rows.push(parse(spec, key, &value?)?);
        }
        (!rows.is_empty()).then_some(rows)
    }
}

pub(super) fn club(ctx: &StandaloneBindCtx<'_>, out: &mut StandaloneObservation) {
    let (next, last) = ctx.navigation(
        ctx.layout.and_then(|s| s.members_scroll_viewport),
        ctx.layout.and_then(|s| s.members_scrollbar),
        ctx.end_of_roster,
    );
    let members = if let Some(st) = ctx.layout
        && !st.member_rows.is_empty()
    {
        ctx.rows(&st.member_rows, last, |_, key, raw| Some((key, parse_fan_count(raw)?)))
    } else if ctx.expected_legacy_rows > 0 && ctx.scanned_rows.len() == ctx.expected_legacy_rows {
        ctx.scanned_rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                if row.row_index != i {
                    return None;
                }
                parse_member_fans_row(row.text.as_deref()?)
            })
            .collect()
    } else {
        None
    };
    if let Some(rows) = members {
        out.members = rows;
        out.next_members = next;
        out.last_members_page = last;
    }
}
