//! A painted page for the reader tests.
use super::DailyPage;
use crate::OcrTextBox;
use std::sync::Arc;
use uma_core::{Frame, PixelFormat, StageRect, ViewportMapper};

const W: u32 = 720;
const H: u32 = 1280;

pub struct Page(Vec<u8>, Vec<OcrTextBox>);

impl Page {
    pub fn blank() -> Self {
        Self([240; 3].repeat((W * H) as usize), Vec::new())
    }

    pub fn paint(&mut self, [x, y, w, h]: [u32; 4], [r, g, b]: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                let i = ((row * W + col) * 3) as usize;
                self.0[i..i + 3].copy_from_slice(&[b, g, r]);
            }
        }
    }

    pub fn read(&mut self, text: &str, [x, y, width, height]: [u32; 4], confidence: f32) {
        self.1.push(OcrTextBox { text: text.into(), confidence, rect_px: StageRect { x, y, width, height } });
    }

    pub fn with<T>(&self, read: impl FnOnce(&DailyPage<'_>) -> T) -> T {
        let frame = Frame {
            frame_id: 1,
            width: W,
            height: H,
            format: PixelFormat::Bgr8,
            captured_at_ms: 0,
            bytes: Arc::from(self.0.as_slice()),
        };
        let mapper = ViewportMapper::from_size(W, H).unwrap();
        read(&DailyPage { frame: &frame, mapper: &mapper, boxes: &self.1 })
    }
}
