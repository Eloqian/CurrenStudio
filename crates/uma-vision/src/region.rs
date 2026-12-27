use serde::{Deserialize, Serialize};
use uma_core::viewport::{CANONICAL_HEIGHT, CANONICAL_WIDTH};
use uma_core::{AnchorZone, Frame, PixelFormat, StageRect, ViewportMapper};

/// Inclusive corners in normalized canonical space. The anchor selects the tall-screen band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AnchoredRegion {
    pub corners: [f64; 4],
    pub zone: AnchorZone,
}

impl AnchoredRegion {
    pub(crate) fn crop<'a>(self, frame: &'a Frame, mapper: &ViewportMapper) -> Option<Crop<'a>> {
        if (frame.width, frame.height) != (mapper.raw_width, mapper.raw_height) {
            return None;
        }
        Crop::new(frame, self.pixels(mapper)?)
    }

    pub fn pixels(self, mapper: &ViewportMapper) -> Option<StageRect> {
        let [left, top, right, bottom] = self.corners;
        if !self.corners.iter().all(|v| (0.0..=1.0).contains(v)) || left >= right || top >= bottom {
            return None;
        }
        let point = |x, y| {
            mapper.to_device(
                x * CANONICAL_WIDTH as f64,
                y * CANONICAL_HEIGHT as f64,
                self.zone,
            )
        };
        let (x, y) = point(left, top);
        let (end_x, end_y) = point(right, bottom);
        let x = x as u32;
        let y = y as u32;
        let right = (end_x as u32 + 1).min(mapper.stage.x + mapper.stage.width);
        let bottom = (end_y as u32 + 1).min(mapper.stage.y + mapper.stage.height);
        (right > x && bottom > y).then(|| StageRect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

/// A checked crop shared by detection, recognition and template sampling.
pub(crate) struct Crop<'a> {
    frame: &'a Frame,
    rect: StageRect,
}

impl<'a> Crop<'a> {
    pub fn new(frame: &'a Frame, rect: StageRect) -> Option<Self> {
        (rect.width > 0
            && rect.height > 0
            && rect.x.checked_add(rect.width)? <= frame.width
            && rect.y.checked_add(rect.height)? <= frame.height
            && frame.bytes.len() >= frame.expected_byte_len()?)
        .then_some(Self { frame, rect })
    }

    /// The green channel of this place as a grey picture of its own.
    pub(crate) fn green(&self) -> Frame {
        let r = self.rect;
        let bytes: Vec<u8> = (0..r.height)
            .flat_map(|y| (0..r.width).flat_map(move |x| [self.rgb(x, y)[1] as u8; 3]))
            .collect();
        Frame { width: r.width, height: r.height, format: PixelFormat::Bgr8, bytes: bytes.into(), ..self.frame.clone() }
    }

    pub(crate) fn rect(&self) -> StageRect {
        self.rect
    }

    pub(crate) fn rgb(&self, x: u32, y: u32) -> [f32; 3] {
        let offset = ((self.rect.y + y) as usize * self.frame.width as usize
            + (self.rect.x + x) as usize)
            * self.frame.channels();
        let data = &self.frame.bytes[offset..offset + 3];
        match self.frame.format {
            PixelFormat::Rgba8 => [data[0], data[1], data[2]],
            PixelFormat::Bgr8 => [data[2], data[1], data[0]],
        }
        .map(f32::from)
    }

    /// Pixel-center bilinear resampling, with edge replication inside the crop.
    pub fn sample(&self, x: usize, y: usize, width: usize, height: usize) -> [f32; 3] {
        self.between(Self::axis(x, width, self.rect.width), Self::axis(y, height, self.rect.height))
    }

    /// The two source lines around target line `i` of `dst`, and how far it lies between them.
    pub(crate) fn axis(i: usize, dst: usize, src: u32) -> (u32, u32, f32) {
        let p = ((i as f64 + 0.5) * src as f64 / dst as f64 - 0.5).clamp(0.0, (src - 1) as f64);
        (p as u32, (p as u32 + 1).min(src - 1), p.fract() as f32)
    }

    pub(crate) fn between(&self, (x0, x1, dx): (u32, u32, f32), (y0, y1, dy): (u32, u32, f32)) -> [f32; 3] {
        let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(i, j)| self.rgb(i, j));
        std::array::from_fn(|i| {
            (a[i] * (1.0 - dx) + b[i] * dx) * (1.0 - dy) + (c[i] * (1.0 - dx) + d[i] * dx) * dy
        })
    }
}
