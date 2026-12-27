//! Observed training selection and ambiguity tests.
use super::*;
use uma_vision::ScannedRow;

impl ObservedControls {
    /// Only a unique highlighted facility authorizes reading the selected tile.
    pub(in crate::runtime_observer) fn bind_training_tiles(&mut self, rows: &[ScannedRow]) -> Option<usize> {
        let mut highlights = rows.iter().filter(|row| row.is_selected == Some(true));
        let slot = highlights.next().map(|row| row.row_index).filter(|slot| {
            *slot < 5 && highlights.next().is_none() && rows.iter().filter(|row| row.row_index == *slot).count() == 1
        });
        self.selected_training = slot.map(|index| index as i32);
        if slot.is_none() {
            self.selected_tile_detail = None;
        }
        slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::{AnchorZone, PixelFormat, StageRect};
    use uma_vision::{AnchoredRegion, HsvRange};

    #[test]
    fn uaf_tile_selection_requires_one_unambiguous_highlight() {
        let row = |row_index, is_selected| ScannedRow {
            row_index, bounds_px: StageRect { x: 0, y: 0, width: 20, height: 10 },
            text: None, badges: vec![], is_selected, tap_center: (10, 5),
        };
        let mut controls = ObservedControls::default();
        assert_eq!(controls.bind_training_tiles(&[row(1, Some(false)), row(4, Some(true))]), Some(4));
        for rows in [
            vec![row(4, None)],
            vec![row(5, Some(true))],
            vec![row(0, Some(true)), row(1, Some(true))],
            vec![row(1, Some(true)), row(1, Some(false))],
        ] {
            controls.selected_tile_detail = Some(Default::default());
            assert_eq!(controls.bind_training_tiles(&rows), None);
            assert_eq!(controls.selected_training, None);
            assert!(controls.selected_tile_detail.is_none());
        }
    }

    #[test]
    fn ordinary_restrictions_require_a_unique_calibrated_marker() {
        let mapper = ViewportMapper::from_size(90, 160).unwrap();
        let mut bytes = [255u8; 4].repeat(90 * 160);
        for row in bytes.as_chunks_mut::<360>().0 {
            row[..120].fill(0);
        }
        let frame = Frame {
            frame_id: 1,
            captured_at_ms: 1,
            width: 90,
            height: 160,
            bytes: bytes.into(),
            format: PixelFormat::Rgba8,
        };
        let spec = || ButtonSpec {
            region: AnchoredRegion {
                corners: [0.10, 0.30, 0.90, 0.38],
                zone: AnchorZone::Scale,
            },
            background: HsvRange {
                hue_deg: [0., 360.],
                saturation: [0., 0.1],
                value: [0.9, 1.],
            },
            min_coverage: 0.5,
            min_contrast: 0.5,
            expected_label: None,
        };
        let mut layout = RuleControlLayout::default();
        let read = |layout: &RuleControlLayout| {
            let mut c = ObservedControls::default();
            layout.observe(
                &mut c,
                &HudObservation::default(),
                &frame,
                &mapper,
                &[],
                0.9,
            );
            (c.restriction, c.restriction_conflict)
        };
        assert_eq!(read(&layout), (None, false));
        layout.only_training[2] = Some(spec());
        assert_eq!(read(&layout), (Some(TrainingRestriction::Only(2)), false));
        layout.unrestricted_training = Some(spec());
        assert_eq!(read(&layout), (None, true));
        layout.only_training[2] = None;
        assert_eq!(
            read(&layout),
            (Some(TrainingRestriction::Unrestricted), false)
        );
    }
}
