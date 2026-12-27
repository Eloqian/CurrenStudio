use uma_core::*;
use uma_vision::*;

pub fn region(x: i32, y: i32, w: i32, h: i32) -> AnchoredRegion {
    AnchoredRegion {
        corners: [
            x as f64 / 720.,
            y as f64 / 1280.,
            (x + w) as f64 / 720.,
            (y + h) as f64 / 1280.,
        ],
        zone: AnchorZone::Center,
    }
}
pub fn slot(index: usize) -> AnchoredRegion {
    region(
        45 + 220 * (index % 3) as i32,
        250 + 180 * (index / 3) as i32,
        180,
        80,
    )
}
pub fn center(r: StageRect) -> (i32, i32) {
    ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32)
}
pub fn banner() -> AnchoredRegion {
    region(40, 25, 300, 96)
}
fn hue(h: f32) -> HsvRange {
    HsvRange {
        hue_deg: [h - 4., h + 4.],
        saturation: [0.95, 1.],
        value: [0.75, 1.],
    }
}
fn track() -> HsvRange {
    HsvRange {
        hue_deg: [0., 360.],
        saturation: [0., 0.03],
        value: [0.47, 0.53],
    }
}
pub fn button(index: usize) -> ButtonSpec {
    ButtonSpec {
        region: slot(index),
        background: hue(120.),
        min_coverage: 0.7,
        min_contrast: 0.35,
        expected_label: None,
    }
}
pub fn hud() -> HudLayout {
    HudLayout {
        energy_bar: Some(EnergyBar {
            region: region(60, 155, 400, 16),
            filled: hue(120.),
            track: track(),
        }),
        mood_indicator: Some(MoodIndicator {
            region: region(535, 150, 80, 28),
            colors: [
                hue(240.),
                hue(180.),
                hue(120.),
                hue(60.),
                HsvRange {
                    hue_deg: [356., 4.],
                    ..hue(120.)
                },
            ],
        }),
        ..Default::default()
    }
}
pub fn row(index: usize) -> RowBand {
    let y = 870 + 100 * index as i32;
    RowBand {
        region: region(50, y, 610, 68),
        badges: vec![(
            "discount".into(),
            ColorMarker {
                region: region(490, y + 16, 32, 24),
                present: hue(60.),
                absent: track(),
            },
        )],
        selected: Some(ColorMarker {
            region: region(570, y + 16, 24, 24),
            present: hue(120.),
            absent: track(),
        }),
        selected_label_region: None,
        unselected_label_region: None,
    }
}
pub fn render(m: &ViewportMapper, scene: SceneId, energy: i32, mood: i32, page: i32) -> Frame {
    let mut bytes = vec![255; (m.raw_width * m.raw_height * 4) as usize];
    let mut paint = |area: AnchoredRegion, rgb: [u8; 3]| {
        let r = area.pixels(m).unwrap();
        let line = [rgb[0], rgb[1], rgb[2], 255].repeat(r.width as usize);
        for y in r.y..r.y + r.height {
            let offset = 4 * (y * m.raw_width + r.x) as usize;
            bytes[offset..offset + line.len()].copy_from_slice(&line);
        }
    };
    let color = match scene {
        SceneId::Home => [40, 64, 180],
        SceneId::Outing => [196, 55, 43],
        _ => [59, 124, 80],
    };
    paint(banner(), color);
    paint(region(75, 32, 40, 75), [240; 3]);
    paint(region(60, 155, 400, 16), [128; 3]);
    if energy > 0 {
        paint(region(60, 155, 4 * energy, 16), [0, 210, 0]);
    }
    paint(
        region(535, 150, 80, 28),
        [
            [0, 0, 210],
            [0, 210, 210],
            [0, 210, 0],
            [210, 210, 0],
            [210, 0, 0],
        ][(mood - 1) as usize],
    );
    let active = match scene {
        SceneId::Home => 1,
        SceneId::SkillPurchase => 0,
        _ => 2,
    };
    paint(slot(active), [0, 210, 0]);
    paint(region(45 + 220 * active as i32 + 65, 275, 44, 25), [255; 3]);
    for index in 0..3 {
        let band = row(index);
        paint(band.region, [215; 3]);
        // The sale badge belongs to the fifth catalog entry across two pages.
        paint(
            band.badges[0].1.region,
            if scene == SceneId::SkillPurchase && page * 3 + index as i32 == 4 {
                [210, 210, 0]
            } else {
                [128; 3]
            },
        );
        paint(
            band.selected.unwrap().region,
            if index == page.rem_euclid(3) as usize {
                [0, 210, 0]
            } else {
                [128; 3]
            },
        );
    }
    Frame {
        width: m.raw_width,
        height: m.raw_height,
        format: PixelFormat::Rgba8,
        frame_id: 0,
        captured_at_ms: 0,
        bytes: bytes.into(),
    }
}
