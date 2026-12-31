//! Scene templates using 24x24 zero-mean unit-norm luminance + mean HSV signatures.
use serde::{Deserialize, Serialize};
use crate::{AnchoredRegion, HsvColor, RgbMean, region::Crop};
use uma_core::{Frame, SceneId, ViewportMapper};

pub const SCENE_SIG_SCHEMA_VERSION: u32 = 1;
pub const SCENE_SIG_SIDE: usize = 24;
pub const SCENE_SIG_LEN: usize = SCENE_SIG_SIDE * SCENE_SIG_SIDE;
pub const SCENE_SIG_FORMAT: &str = "unit_luma_24x24_hsv_f32_v1";
/// Indices `0xF000..=0xFFFF` are reserved for structural/OCR subpage tags.
pub const MAX_SCENE_TEMPLATES: usize = 0xF000;

/// Wave P2: bind this to continue_button / primary_action on a settled logo.
/// In scenarios/mod.rs include StartupLogo in the TitleStart navigation arm.
/// In daily_flow.rs share the S::TitleStart arm with S::StartupLogo.
pub fn startup_logo_tap(scene: SceneId, mapper: &ViewportMapper) -> Option<(i32, i32)> {
    (scene == SceneId::StartupLogo && mapper.pillarbox_verified)
        .then(|| mapper.to_device(360., 640., uma_core::AnchorZone::Center))
}

pub fn is_prep_page(scene: SceneId) -> bool {
    matches!(scene, SceneId::PrepScenario | SceneId::PrepTrainee | SceneId::PrepLegacy
        | SceneId::PrepDeck | SceneId::PrepConfirm)
}

const SIDE: usize = SCENE_SIG_SIDE;
const SAMPLES: usize = SCENE_SIG_LEN;

#[derive(Debug, Clone, PartialEq)]
struct Signature {
    unit_luma: [f32; SAMPLES],
    hsv: HsvColor,
}

/// Serializable 24x24 normalized luminance + mean HSV signature for one region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneSignature {
    pub hsv: HsvColor,
    pub unit_luma: Vec<f32>,
}

/// One anchored region paired with its compiled numeric signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionSignature {
    pub region: AnchoredRegion,
    pub hsv: HsvColor,
    pub unit_luma: Vec<f32>,
}

/// Composite scene template preserving exact 0-based order for subpage tagging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneSignatureTemplate {
    pub scene: SceneId,
    pub regions: Vec<RegionSignature>,
}

/// Versioned standalone scene signature bundle (zero raw image files required at runtime).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneSignatureBundle {
    pub version: u32,
    pub side: usize,
    pub format: String,
    pub templates: Vec<SceneSignatureTemplate>,
}

impl SceneSignature {
    pub fn from_frame(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> Option<Self> {
        let sig = Signature::read(frame, mapper, region)?;
        Some(Self {
            hsv: sig.hsv,
            unit_luma: sig.unit_luma.to_vec(),
        })
    }

    fn validate(&self) -> Result<Signature, &'static str> {
        if self.unit_luma.len() != SAMPLES || self.unit_luma.iter().any(|v| !v.is_finite()) {
            return Err("invalid scene signature unit_luma length or non-finite value");
        }
        let h = self.hsv;
        if !h.h_deg.is_finite()
            || !h.s.is_finite()
            || !h.v.is_finite()
            || !(0.0..=360.0).contains(&h.h_deg)
            || !(0.0..=1.0).contains(&h.s)
            || !(0.0..=1.0).contains(&h.v)
        {
            return Err("invalid scene signature hsv color");
        }
        let norm = self.unit_luma.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !norm.is_finite() || (norm - 1.0).abs() > 1e-3 {
            return Err("scene signature unit_luma is not unit-normalized");
        }
        let unit_luma: [f32; SAMPLES] = self
            .unit_luma
            .as_slice()
            .try_into()
            .map_err(|_| "invalid scene signature unit_luma length")?;
        Ok(Signature { unit_luma, hsv: h })
    }
}

impl Signature {
    fn read(frame: &Frame, mapper: &ViewportMapper, region: AnchoredRegion) -> Option<Self> {
        if (frame.width, frame.height) != (mapper.raw_width, mapper.raw_height) {
            return None;
        }
        let crop = Crop::new(frame, region.pixels(mapper)?)?;
        let mut sum = [0.0; 3];
        let mut luma: [f32; SAMPLES] = std::array::from_fn(|i| {
            let rgb = crop.sample(i % SIDE, i / SIDE, SIDE, SIDE);
            for c in 0..3 {
                sum[c] += rgb[c];
            }
            0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]
        });
        let mean = luma.iter().sum::<f32>() / SAMPLES as f32;
        for v in &mut luma {
            *v -= mean;
        }
        let norm = luma.iter().map(|v| v * v).sum::<f32>().sqrt();
        // Contrast below one grayscale code value cannot identify a template.
        if norm < (SAMPLES as f32).sqrt() {
            return None;
        }
        let [r, g, b] = sum.map(|v| v / SAMPLES as f32);
        Some(Self {
            unit_luma: luma.map(|v| v / norm),
            hsv: RgbMean { r, g, b }.to_hsv(),
        })
    }

    fn matches(&self, other: &Self) -> bool {
        let (a, b) = (self.hsv, other.hsv);
        let hue = (a.h_deg - b.h_deg).abs();
        if (a.s - b.s).abs() > 0.1
            || (a.v - b.v).abs() > 0.1
            || (a.s.min(b.s) > 0.1 && hue.min(360.0 - hue) > 12.0)
        {
            return false;
        }
        self.unit_luma
            .iter()
            .zip(other.unit_luma.iter())
            .map(|(a, b)| a * b)
            .sum::<f32>()
            >= 0.90
    }
}

fn parse_compiled_regions(
    regions: &[RegionSignature],
) -> Result<Vec<(AnchoredRegion, Signature)>, &'static str> {
    if regions.is_empty() {
        return Err("empty composite reference regions");
    }
    regions
        .iter()
        .map(|item| {
            let [l, t, r, b] = item.region.corners;
            if !item.region.corners.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || l >= r
                || t >= b
            {
                return Err("invalid scene signature region corners");
            }
            let sig = SceneSignature {
                hsv: item.hsv,
                unit_luma: item.unit_luma.clone(),
            }
            .validate()?;
            Ok((item.region, sig))
        })
        .collect()
}

#[derive(Default)]
pub struct SceneRecognizer {
    templates: Vec<(SceneId, Vec<(AnchoredRegion, Signature)>)>,
}

impl SceneRecognizer {
    pub fn has_references(&self) -> bool {
        !self.templates.is_empty()
    }

    pub fn add_reference(
        &mut self,
        scene: SceneId,
        region: AnchoredRegion,
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> Result<(), &'static str> {
        self.add_composite_reference(scene, &[region], frame, mapper)
    }

    pub fn add_composite_reference(
        &mut self,
        scene: SceneId,
        regions: &[AnchoredRegion],
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> Result<(), &'static str> {
        if regions.is_empty() {
            return Err("empty composite reference regions");
        }
        if self.templates.len() >= MAX_SCENE_TEMPLATES {
            return Err("scene template capacity exceeded");
        }
        let pairs = regions
            .iter()
            .map(|&region| {
                Signature::read(frame, mapper, region)
                    .map(|sig| (region, sig))
                    .ok_or("invalid or flat reference region")
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.templates.push((scene, pairs));
        Ok(())
    }

    pub fn add_compiled_template(
        &mut self,
        scene: SceneId,
        regions: &[RegionSignature],
    ) -> Result<(), &'static str> {
        if self.templates.len() >= MAX_SCENE_TEMPLATES {
            return Err("scene template capacity exceeded");
        }
        let pairs = parse_compiled_regions(regions)?;
        self.templates.push((scene, pairs));
        Ok(())
    }

    pub fn load_signature_bundle(
        &mut self,
        bundle: &SceneSignatureBundle,
    ) -> Result<usize, &'static str> {
        if bundle.version != SCENE_SIG_SCHEMA_VERSION
            || bundle.side != SCENE_SIG_SIDE
            || bundle.format != SCENE_SIG_FORMAT
        {
            return Err("unsupported scene signature bundle schema");
        }
        if self.templates.len().saturating_add(bundle.templates.len()) > MAX_SCENE_TEMPLATES {
            return Err("scene template capacity exceeded");
        }
        let parsed = bundle
            .templates
            .iter()
            .map(|tpl| parse_compiled_regions(&tpl.regions).map(|pairs| (tpl.scene, pairs)))
            .collect::<Result<Vec<_>, _>>()?;
        let count = parsed.len();
        self.templates.extend(parsed);
        Ok(count)
    }

    /// Distinct matching labels are ambiguous. Multiple references for the same label are fine.
    pub fn recognize(&self, frame: &Frame, mapper: &ViewportMapper) -> SceneId {
        self.recognize_with_template(frame, mapper).0
    }

    /// Returns `(scene, Some(template_idx))` when unambiguous, allowing subpage progress tracking.
    pub fn recognize_with_template(
        &self,
        frame: &Frame,
        mapper: &ViewportMapper,
    ) -> (SceneId, Option<u16>) {
        let mut matched: Option<(SceneId, u16)> = None;
        for (idx, (scene, pairs)) in self.templates.iter().enumerate() {
            if pairs.iter().all(|(region, reference)| {
                Signature::read(frame, mapper, *region).is_some_and(|s| reference.matches(&s))
            }) {
                if matched.is_some_and(|(previous, _)| previous != *scene) {
                    return (SceneId::Unknown, None);
                }
                matched.get_or_insert((*scene, idx as u16));
            }
        }
        matched.map_or((SceneId::Unknown, None), |(s, idx)| (s, Some(idx)))
    }
}

mod rank;
pub use rank::{PLACE_BADGE, concert_next, is_goal_report, is_race_rank_overlay, is_race_standings, observe_race_rank, observe_settled_rank, parse_race_rank};

#[cfg(test)]
mod tests {
    use super::*;
    use uma_core::StageRect;

    fn ocr_box(text: &str, confidence: f32, x: u32, y: u32) -> crate::OcrTextBox {
        crate::OcrTextBox {
            text: text.into(),
            confidence,
            rect_px: StageRect {
                x,
                y,
                width: 40,
                height: 40,
            },
        }
    }

    #[test]
    fn race_rank_overlay_accepts_any_placement_and_rejects_other_screens() {
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        assert!(is_race_rank_overlay(
            &mapper,
            &[ocr_box("第", 1.0, 240, 790), ocr_box("1名", 0.64, 340, 790)],
            0.9,
        ));
        assert!(is_race_rank_overlay(
            &mapper,
            &[ocr_box("第12名", 0.95, 320, 790), ocr_box("点击", 0.92, 340, 1020)],
            0.9,
        ));
        assert!(!is_race_rank_overlay(
            &mapper,
            &[
                ocr_box("第", 1.0, 240, 790),
                ocr_box("1名", 0.95, 340, 790),
                ocr_box("初级新人战", 0.99, 320, 30),
            ],
            0.9,
        ));
        assert!(!is_race_rank_overlay(
            &mapper,
            &[
                ocr_box("第", 1.0, 240, 790),
                ocr_box("1名", 0.95, 340, 790),
                ocr_box("点击", 0.92, 340, 1020),
                ocr_box("a", 0.5, 300, 790),
                ocr_box("b", 0.5, 310, 790),
                ocr_box("c", 0.5, 320, 790),
            ],
            0.9,
        ));
        assert!(!is_race_rank_overlay(
            &mapper,
            &[ocr_box("第", 0.85, 240, 790), ocr_box("1名", 0.95, 340, 790)],
            0.9,
        ));
    }

    #[test]
    fn composite_reference_requires_all_regions_to_match() {
        use std::sync::Arc;
        use uma_core::{AnchorZone, PixelFormat};

        let (w, h) = (64u32, 64u32);
        let make_frame = |right_invert: bool| {
            let mut bytes = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let stripe = if (x + y) % 8 < 4 { 40u8 } else { 220u8 };
                    let v = if right_invert && x >= 32 { 255 - stripe } else { stripe };
                    let idx = ((y * w + x) * 4) as usize;
                    bytes[idx] = v;
                    bytes[idx + 1] = v;
                    bytes[idx + 2] = v;
                    bytes[idx + 3] = 255;
                }
            }
            Frame {
                frame_id: 1,
                width: w,
                height: h,
                format: PixelFormat::Rgba8,
                captured_at_ms: 0,
                bytes: Arc::from(bytes),
            }
        };

        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let left = AnchoredRegion { corners: [0.05, 0.1, 0.45, 0.9], zone: AnchorZone::Scale };
        let right = AnchoredRegion { corners: [0.55, 0.1, 0.95, 0.9], zone: AnchorZone::Scale };
        let ref_frame = make_frame(false);
        let partial_frame = make_frame(true);

        let mut rec = SceneRecognizer::default();
        assert_eq!(rec.add_composite_reference(SceneId::Training, &[], &ref_frame, &mapper), Err("empty composite reference regions"));
        rec.add_composite_reference(SceneId::Training, &[left, right], &ref_frame, &mapper).unwrap();
        assert_eq!(rec.recognize(&ref_frame, &mapper), SceneId::Training);
        assert_eq!(rec.recognize(&partial_frame, &mapper), SceneId::Unknown);
    }

    #[test]
    fn recognize_with_template_distinguishes_subpages_and_rejects_scene_conflict() {
        use std::sync::Arc;
        use uma_core::{AnchorZone, PixelFormat};

        let (w, h) = (64u32, 64u32);
        let make_frame = |mode: u8| {
            let mut bytes = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let stripe = if (x + y) % 8 < 4 { 40u8 } else { 220u8 };
                    let v = match (mode, x < 32) {
                        (0, true) => stripe,
                        (0, false) => 128,
                        (1, true) => 128,
                        (1, false) => stripe,
                        (_, _) => stripe,
                    };
                    let idx = ((y * w + x) * 4) as usize;
                    bytes[idx] = v;
                    bytes[idx + 1] = v;
                    bytes[idx + 2] = v;
                    bytes[idx + 3] = 255;
                }
            }
            Frame {
                frame_id: 1,
                width: w,
                height: h,
                format: PixelFormat::Rgba8,
                captured_at_ms: 0,
                bytes: Arc::from(bytes),
            }
        };

        let mapper = ViewportMapper::from_size(w, h).unwrap();
        let left = AnchoredRegion { corners: [0.05, 0.1, 0.45, 0.9], zone: AnchorZone::Scale };
        let right = AnchoredRegion { corners: [0.55, 0.1, 0.95, 0.9], zone: AnchorZone::Scale };
        let (sub0, sub1, both) = (make_frame(0), make_frame(1), make_frame(2));

        let mut rec = SceneRecognizer::default();
        rec.add_reference(SceneId::RaceResult, left, &sub0, &mapper).unwrap();
        rec.add_reference(SceneId::RaceResult, right, &sub1, &mapper).unwrap();
        assert_eq!(rec.recognize_with_template(&sub0, &mapper), (SceneId::RaceResult, Some(0)));
        assert_eq!(rec.recognize_with_template(&sub1, &mapper), (SceneId::RaceResult, Some(1)));

        rec.add_reference(SceneId::RaceEntry, right, &sub1, &mapper).unwrap();
        assert_eq!(rec.recognize_with_template(&sub1, &mapper), (SceneId::Unknown, None));
        assert_eq!(rec.recognize_with_template(&both, &mapper), (SceneId::Unknown, None));
    }

    #[test]
    fn signature_bundle_round_trip_preserves_order_and_rejects_invalid() {
        use std::sync::Arc;
        use uma_core::{AnchorZone, PixelFormat};

        let (mut bytes, mapper) = (vec![0u8; 64 * 64 * 4], ViewportMapper::from_size(64, 64).unwrap());
        for i in 0..(64 * 64usize) {
            let v = if ((i % 64) + (i / 64)) % 8 < 4 { 30u8 } else { 230u8 };
            bytes[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
        let frame = Frame { frame_id: 1, width: 64, height: 64, format: PixelFormat::Rgba8, captured_at_ms: 0, bytes: Arc::from(bytes) };
        let region = AnchoredRegion { corners: [0.1, 0.1, 0.9, 0.9], zone: AnchorZone::Scale };
        let sig = SceneSignature::from_frame(&frame, &mapper, region).unwrap();
        let tpl = SceneSignatureTemplate { scene: SceneId::Home, regions: vec![RegionSignature { region, hsv: sig.hsv, unit_luma: sig.unit_luma }] };
        let bundle = SceneSignatureBundle { version: SCENE_SIG_SCHEMA_VERSION, side: SCENE_SIG_SIDE, format: SCENE_SIG_FORMAT.into(), templates: vec![tpl.clone()] };
        let rt: SceneSignatureBundle = serde_json::from_str(&serde_json::to_string(&bundle).unwrap()).unwrap();
        let mut rec = SceneRecognizer::default();
        assert_eq!(rec.load_signature_bundle(&rt), Ok(1));
        assert_eq!(rec.recognize_with_template(&frame, &mapper), (SceneId::Home, Some(0)));
        assert_eq!(rec.add_compiled_template(SceneId::Home, &tpl.regions), Ok(()));
        assert_eq!(rec.recognize_with_template(&frame, &mapper), (SceneId::Home, Some(0)));

        for mutate in [
            (|b: &mut SceneSignatureBundle| b.version = 99) as fn(&mut _),
            |b| b.side = 16,
            |b| b.templates[0].regions.clear(),
            |b| b.templates[0].regions[0].unit_luma = vec![0.0; SCENE_SIG_LEN],
            |b| b.templates[0].regions[0].unit_luma[0] = f32::NAN,
        ] {
            let mut bad = bundle.clone();
            mutate(&mut bad);
            assert!(rec.load_signature_bundle(&bad).is_err());
        }
    }
}
