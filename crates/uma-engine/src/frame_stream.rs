//! Single-encode immutable frame broadcaster with length-1 `drop-stale` semantics (P1-6).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use bytes::{BufMut, Bytes, BytesMut};
use jpeg_encoder::{ColorType, Encoder};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uma_core::{Frame, PixelFormat};

pub const PREVIEW_MAX_LONG_EDGE: u32 = 768;
pub const PREVIEW_JPEG_QUALITY: u8 = 68;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameHeader {
    pub instance_id: String,
    pub frame_id: u64,
    pub publish_seq: u64,
    pub width: u32,
    pub height: u32,
    pub viewport_ver: u64,
    pub captured_at_ms: u64,
    pub mime: String,
}

#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub header: FrameHeader,
    pub bytes: Bytes,
    pub ws_payload: Bytes,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrameStreamMetrics {
    pub encoded_frames: u64,
    pub dropped_frames: u64,
    pub last_frame_id: Option<u64>,
    pub last_publish_seq: u64,
    pub last_bytes: usize,
    pub encode_ms_last: f64,
    pub active_subscribers: usize,
}

pub struct FrameBroadcaster {
    tx: watch::Sender<Option<Arc<EncodedFrame>>>,
    next_publish_seq: AtomicU64,
    metrics: Arc<RwLock<FrameStreamMetrics>>,
}

impl Default for FrameBroadcaster {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameBroadcaster {
    pub fn new() -> Self {
        let (tx, _rx) = watch::channel(None);
        Self {
            tx,
            next_publish_seq: AtomicU64::new(0),
            metrics: Arc::new(RwLock::new(FrameStreamMetrics::default())),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<EncodedFrame>>> {
        self.tx.subscribe()
    }

    pub fn record_dropped(&self, count: u64) {
        if count > 0 {
            self.metrics
                .write()
                .expect("frame metrics poisoned")
                .dropped_frames += count;
        }
    }

    pub fn has_subscribers(&self) -> bool {
        self.tx.receiver_count() > 0
    }

    pub fn metrics(&self) -> FrameStreamMetrics {
        let mut snap = self.metrics.read().expect("frame metrics poisoned").clone();
        snap.active_subscribers = self.tx.receiver_count();
        snap
    }

    /// Encodes `frame` ONCE to JPEG and publishes it atomically over the latest-wins watch channel.
    pub fn publish_frame(
        &self,
        instance_id: &str,
        viewport_ver: u64,
        frame: Arc<Frame>,
        jpeg_quality: u8,
    ) -> Result<Arc<EncodedFrame>, String> {
        self.encode_and_publish(instance_id, viewport_ver, frame, jpeg_quality, None)
    }

    /// Encodes a downscaled preview frame ONLY when at least one WebSocket preview subscriber is attached.
    pub fn publish_preview_if_subscribed(
        &self,
        instance_id: &str,
        viewport_ver: u64,
        frame: Arc<Frame>,
        jpeg_quality: u8,
    ) -> Result<Option<Arc<EncodedFrame>>, String> {
        if !self.has_subscribers() {
            return Ok(None);
        }
        self.encode_and_publish(
            instance_id,
            viewport_ver,
            frame,
            jpeg_quality,
            Some(PREVIEW_MAX_LONG_EDGE),
        )
        .map(Some)
    }

    fn encode_and_publish(
        &self,
        instance_id: &str,
        viewport_ver: u64,
        frame: Arc<Frame>,
        jpeg_quality: u8,
        max_long_edge: Option<u32>,
    ) -> Result<Arc<EncodedFrame>, String> {
        let expected_len = frame
            .expected_byte_len()
            .ok_or_else(|| "frame dimensions overflow byte length".to_string())?;
        if frame.bytes.len() < expected_len {
            return Err(format!(
                "truncated frame buffer: {} < {}",
                frame.bytes.len(),
                expected_len
            ));
        }

        let started = Instant::now();
        let downscale_cap = max_long_edge.filter(|&edge| edge > 0 && frame.width.max(frame.height) > edge);
        let est_cap = if downscale_cap.is_some() { 32 * 1024 } else { (expected_len / 8).max(4096) };
        let mut jpeg_buf = Vec::with_capacity(est_cap);
        let encoder = Encoder::new(&mut jpeg_buf, jpeg_quality.clamp(30, 95));

        if let Some(edge) = downscale_cap {
            let (enc_w, enc_h, rgb) = downscale_rgb_preview(&frame, edge)?;
            encoder
                .encode(&rgb, enc_w, enc_h, ColorType::Rgb)
                .map_err(|e| format!("JPEG preview encode failed: {e}"))?;
        } else {
            let width_u16 = u16::try_from(frame.width)
                .map_err(|_| format!("frame width {} exceeds JPEG u16 limit", frame.width))?;
            let height_u16 = u16::try_from(frame.height)
                .map_err(|_| format!("frame height {} exceeds JPEG u16 limit", frame.height))?;
            match frame.format {
                PixelFormat::Rgba8 => {
                    encoder
                        .encode(&frame.bytes[..expected_len], width_u16, height_u16, ColorType::Rgba)
                        .map_err(|e| format!("JPEG RGBA encode failed: {e}"))?;
                }
                PixelFormat::Bgr8 => {
                    let mut rgb = Vec::with_capacity(expected_len);
                    for px in frame.bytes[..expected_len].as_chunks::<3>().0 {
                        rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                    }
                    encoder
                        .encode(&rgb, width_u16, height_u16, ColorType::Rgb)
                        .map_err(|e| format!("JPEG BGR encode failed: {e}"))?;
                }
            }
        }

        let encode_ms = started.elapsed().as_secs_f64() * 1000.0;
        let publish_seq = self.next_publish_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let header = FrameHeader {
            instance_id: instance_id.to_string(),
            frame_id: frame.frame_id,
            publish_seq,
            width: frame.width,
            height: frame.height,
            viewport_ver,
            captured_at_ms: frame.captured_at_ms,
            mime: "image/jpeg".to_string(),
        };
        let raw_bytes = Bytes::from(jpeg_buf);
        let ws_payload = pack_atomic_ws_payload(&header, &raw_bytes)?;
        let encoded = Arc::new(EncodedFrame {
            header,
            bytes: raw_bytes,
            ws_payload,
        });

        let byte_len = encoded.bytes.len();
        self.tx.send_replace(Some(Arc::clone(&encoded)));
        {
            let mut m = self.metrics.write().expect("frame metrics poisoned");
            m.encoded_frames += 1;
            m.last_frame_id = Some(frame.frame_id);
            m.last_publish_seq = publish_seq;
            m.last_bytes = byte_len;
            m.encode_ms_last = encode_ms;
            m.active_subscribers = self.tx.receiver_count();
        }
        Ok(encoded)
    }
}

/// Packs `[u32 BE header_len][UTF-8 JSON FrameHeader][JPEG bytes]` into one atomic WS binary message.
pub fn encode_atomic_ws_payload(frame: &EncodedFrame) -> Result<Bytes, String> {
    Ok(frame.ws_payload.clone())
}

fn pack_atomic_ws_payload(header: &FrameHeader, jpeg: &[u8]) -> Result<Bytes, String> {
    let header_bytes =
        serde_json::to_vec(header).map_err(|e| format!("header serialize failed: {e}"))?;
    let header_len = u32::try_from(header_bytes.len())
        .map_err(|_| "frame header length exceeds u32".to_string())?;
    let mut out = BytesMut::with_capacity(4 + header_bytes.len() + jpeg.len());
    out.put_u32(header_len);
    out.put_slice(&header_bytes);
    out.put_slice(jpeg);
    Ok(out.freeze())
}

pub fn decode_atomic_ws_payload(raw: &[u8]) -> Result<(FrameHeader, &[u8]), String> {
    if raw.len() < 4 {
        return Err("atomic frame payload shorter than 4 bytes".to_string());
    }
    let header_len = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    if raw.len() < 4 + header_len {
        return Err("truncated atomic frame header".to_string());
    }
    let header: FrameHeader = serde_json::from_slice(&raw[4..4 + header_len])
        .map_err(|e| format!("invalid FrameHeader JSON: {e}"))?;
    Ok((header, &raw[4 + header_len..]))
}

fn preview_dimensions(src_w: u32, src_h: u32, max_long_edge: u32) -> (u32, u32) {
    let long_edge = src_w.max(src_h);
    if long_edge <= max_long_edge || max_long_edge == 0 {
        return (src_w, src_h);
    }
    if src_w >= src_h {
        let dst_h = ((u64::from(src_h) * u64::from(max_long_edge) + u64::from(src_w) / 2)
            / u64::from(src_w))
            .max(1) as u32;
        (max_long_edge, dst_h)
    } else {
        let dst_w = ((u64::from(src_w) * u64::from(max_long_edge) + u64::from(src_h) / 2)
            / u64::from(src_h))
            .max(1) as u32;
        (dst_w, max_long_edge)
    }
}

fn downscale_rgb_preview(frame: &Frame, max_long_edge: u32) -> Result<(u16, u16, Vec<u8>), String> {
    let (dst_w, dst_h) = preview_dimensions(frame.width, frame.height, max_long_edge);
    let enc_w = u16::try_from(dst_w)
        .map_err(|_| format!("preview width {dst_w} exceeds JPEG u16 limit"))?;
    let enc_h = u16::try_from(dst_h)
        .map_err(|_| format!("preview height {dst_h} exceeds JPEG u16 limit"))?;
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let (dw, dh) = (dst_w as usize, dst_h as usize);
    let (bpp, r_off, g_off, b_off) = match frame.format {
        PixelFormat::Rgba8 => (4usize, 0usize, 1usize, 2usize),
        PixelFormat::Bgr8 => (3usize, 2usize, 1usize, 0usize),
    };
    let stride = sw * bpp;
    let src = &frame.bytes;
    let mut rgb = Vec::with_capacity(dw * dh * 3);
    for dy in 0..dh {
        let y0 = (dy * sh) / dh;
        let y1 = (y0 + 1).min(sh.saturating_sub(1));
        let row0 = y0 * stride;
        let row1 = y1 * stride;
        for dx in 0..dw {
            let x0 = (dx * sw) / dw;
            let x1 = (x0 + 1).min(sw.saturating_sub(1));
            let (p00, p01, p10, p11) = (
                row0 + x0 * bpp,
                row0 + x1 * bpp,
                row1 + x0 * bpp,
                row1 + x1 * bpp,
            );
            for off in [r_off, g_off, b_off] {
                let sum = u16::from(src[p00 + off])
                    + u16::from(src[p01 + off])
                    + u16::from(src[p10 + off])
                    + u16::from(src[p11 + off])
                    + 2;
                rgb.push((sum >> 2) as u8);
            }
        }
    }
    Ok((enc_w, enc_h, rgb))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_rgba_frame(frame_id: u64, color: [u8; 4]) -> Arc<Frame> {
        let width = 32u32;
        let height = 32u32;
        let mut bytes = vec![0u8; (width * height * 4) as usize];
        for px in bytes.as_chunks_mut::<4>().0 {
            *px = color;
        }
        Arc::new(Frame {
            frame_id,
            width,
            height,
            format: PixelFormat::Rgba8,
            captured_at_ms: frame_id * 33,
            bytes: Arc::from(bytes),
        })
    }

    #[tokio::test]
    async fn single_encode_atomic_payload_and_drop_stale_latest_wins() {
        let broadcaster = FrameBroadcaster::new();
        let mut rx = broadcaster.subscribe();

        for id in 1..=5u64 {
            let encoded = broadcaster
                .publish_frame(
                    "mumu-2",
                    1,
                    synthetic_rgba_frame(id, [(id * 40) as u8, 120, 200, 255]),
                    80,
                )
                .unwrap();
            assert!(encoded.bytes.starts_with(&[0xFF, 0xD8]));
            assert!(encoded.bytes.ends_with(&[0xFF, 0xD9]));
        }

        // Slow subscriber wakes up only once and receives frame #5 directly (1..4 dropped)
        rx.changed().await.unwrap();
        let latest = rx.borrow_and_update().clone().expect("latest frame present");
        assert_eq!(latest.header.frame_id, 5);
        assert_eq!(latest.header.publish_seq, 5);

        let payload = encode_atomic_ws_payload(&latest).unwrap();
        let (decoded_hdr, img) = decode_atomic_ws_payload(&payload).unwrap();
        assert_eq!(decoded_hdr, latest.header);
        assert_eq!(img, latest.bytes.as_ref());
        assert_eq!(broadcaster.metrics().encoded_frames, 5);

        // Late subscriber arriving when active count dropped to 0 still observes frame #5 immediately.
        drop(rx);
        let late_rx = broadcaster.subscribe();
        assert_eq!(
            late_rx.borrow().as_ref().unwrap().header.frame_id,
            5
        );
    }

    fn jpeg_sof_dimensions(jpeg: &[u8]) -> Option<(u16, u16)> {
        let mut i = 2usize;
        while i + 8 < jpeg.len() {
            if jpeg[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = jpeg[i + 1];
            if marker == 0xD8 || marker == 0xD9 || marker == 0x00 || (0xD0..=0xD7).contains(&marker) {
                i += 2;
                continue;
            }
            let seg_len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
            if matches!(marker, 0xC0..=0xC2) && i + 9 <= jpeg.len() {
                let h = u16::from_be_bytes([jpeg[i + 5], jpeg[i + 6]]);
                let w = u16::from_be_bytes([jpeg[i + 7], jpeg[i + 8]]);
                return Some((w, h));
            }
            if seg_len < 2 {
                break;
            }
            i += 2 + seg_len;
        }
        None
    }

    #[test]
    fn preview_skips_when_unsubscribed_and_downscales_4k_when_subscribed() {
        let broadcaster = FrameBroadcaster::new();
        let (w, h) = (1080u32, 1920u32);
        let big = Arc::new(Frame {
            frame_id: 9,
            width: w,
            height: h,
            format: PixelFormat::Rgba8,
            captured_at_ms: 900,
            bytes: Arc::from(vec![180u8; (w * h * 4) as usize]),
        });

        assert!(
            broadcaster
                .publish_preview_if_subscribed("mumu-2", 1, Arc::clone(&big), PREVIEW_JPEG_QUALITY)
                .unwrap()
                .is_none()
        );
        assert_eq!(broadcaster.metrics().encoded_frames, 0);

        let _rx = broadcaster.subscribe();
        let encoded = broadcaster
            .publish_preview_if_subscribed("mumu-2", 1, big, PREVIEW_JPEG_QUALITY)
            .unwrap()
            .expect("subscriber triggers preview encode");
        assert_eq!(encoded.header.width, 1080);
        assert_eq!(encoded.header.height, 1920);
        assert_eq!(jpeg_sof_dimensions(&encoded.bytes), Some((432, 768)));
        assert_eq!(broadcaster.metrics().encoded_frames, 1);
    }
}
