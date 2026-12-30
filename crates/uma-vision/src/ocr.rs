//! CPU PP-OCRv4 inference. Initialize this module before any other process-wide ORT consumer.
use ort::{session::Session, value::Tensor};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}};
use uma_core::{Frame, StageRect};

use crate::{dbnet::text_regions, region::Crop};

mod stock;

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Runtime(#[from] ort::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrTextBox {
    pub text: String,
    /// Mean CTC probability of emitted symbols.
    pub confidence: f32,
    pub rect_px: StageRect,
}

impl OcrTextBox {
    /// On the label's line, past its right edge.
    pub fn right_of(&self, label: StageRect) -> bool {
        let r = self.rect_px;
        r.x >= label.x + label.width
            && (r.y + r.height / 2).abs_diff(label.y + label.height / 2) <= label.height / 2
    }

    pub fn centered_in(&self, r: StageRect) -> bool {
        let t = self.rect_px;
        t.width > 0
            && t.height > 0
            && (r.x..r.x.saturating_add(r.width)).contains(&t.x.saturating_add(t.width / 2))
            && (r.y..r.y.saturating_add(r.height)).contains(&t.y.saturating_add(t.height / 2))
    }

    pub fn confident_text(&self, min: f32) -> Option<&str> {
        let text = self.text.trim();
        ((0.0..=1.0).contains(&min) && (min..=1.0).contains(&self.confidence) && !text.is_empty())
            .then_some(text)
    }
}

pub(crate) fn single_label(rect: StageRect, boxes: &[OcrTextBox], min: f32) -> Option<&str> {
    let mut hits = boxes
        .iter()
        .filter(|b| b.centered_in(rect))
        .filter_map(|b| b.confident_text(min));
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

/// The text printed on one line. The detector can split a label into pieces
/// that share a glyph (赛事一 + 一览).
pub(crate) fn line_label(rect: StageRect, boxes: &[OcrTextBox], min: f32) -> Option<String> {
    let mut hits: Vec<_> = boxes
        .iter()
        .filter(|b| b.centered_in(rect) && b.confident_text(min).is_some())
        .collect();
    hits.sort_by_key(|b| b.rect_px.x);
    let line = hits.first()?.rect_px;
    let middle = |r: StageRect| r.y + r.height / 2;
    let mut right = line.x;
    let mut text = String::new();
    for b in hits {
        if middle(b.rect_px).abs_diff(middle(line)) > line.height / 2 {
            return None;
        }
        let mut piece = b.text.split_whitespace().collect::<String>();
        if b.rect_px.x < right && text.chars().next_back().is_some_and(|c| piece.starts_with(c)) {
            piece.remove(0);
        }
        text.push_str(&piece);
        right = b.rect_px.x + b.rect_px.width;
    }
    Some(text)
}

/// Buttons print two-character words with a gap (更 改), and the detector sometimes cuts there.
/// Two single characters that touch on one line are one word.
fn rejoin_words(boxes: &mut Vec<OcrTextBox>) {
    let single = |b: &OcrTextBox| {
        let mut chars = b.text.trim().chars();
        matches!((chars.next(), chars.next()), (Some('\u{4e00}'..='\u{9fff}'), None))
    };
    let follows = |a: StageRect, b: StageRect| {
        let near = a.height.min(b.height) / 6;
        b.x > a.x && (a.x + a.width).abs_diff(b.x) <= near
            && a.y.abs_diff(b.y) <= near && (a.y + a.height).abs_diff(b.y + b.height) <= near
    };
    let mut i = 0;
    while i < boxes.len() {
        let next = single(&boxes[i]).then(|| {
            boxes.iter().position(|b| single(b) && follows(boxes[i].rect_px, b.rect_px))
        }).flatten();
        if let Some(j) = next {
            let b = boxes[j].clone();
            let a = &mut boxes[i];
            a.text = format!("{}{}", a.text.trim(), b.text.trim());
            a.confidence = a.confidence.min(b.confidence);
            let (y, end) = (a.rect_px.y.min(b.rect_px.y), (a.rect_px.y + a.rect_px.height).max(b.rect_px.y + b.rect_px.height));
            a.rect_px = StageRect { x: a.rect_px.x, y, width: b.rect_px.x + b.rect_px.width - a.rect_px.x, height: end - y };
            boxes.remove(j);
            if j < i {
                continue;
            }
        }
        i += 1;
    }
}

/// A partial read is positive evidence for the returned lines only. It cannot
/// establish that any other text or control is absent.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrFrameResult {
    pub boxes: Vec<OcrTextBox>,
    pub failed_regions: usize,
    pub complete: bool,
}

impl OcrFrameResult {
    fn read_regions(
        regions: impl IntoIterator<Item = StageRect>,
        mut read: impl FnMut(StageRect) -> Result<Option<OcrTextBox>, OcrError>,
    ) -> Self {
        let mut boxes = Vec::new();
        let mut failed_regions = 0;
        for rect in regions {
            match read(rect) {
                Ok(Some(line)) => boxes.push(line),
                Ok(None) => {}
                Err(_) => failed_regions += 1,
            }
        }
        Self {
            boxes,
            failed_regions,
            complete: failed_regions == 0,
        }
    }
}

// Retaining one shared immutable capture makes allocation identity exact even
// if a new stream reuses every piece of frame metadata. No pixel copy or hash.
struct CachedRead {
    frame: Frame,
    result: OcrFrameResult,
}

impl CachedRead {
    fn complete(frame: &Frame, result: &OcrFrameResult) -> Option<Self> {
        result.complete.then(|| Self {
            frame: frame.clone(),
            result: result.clone(),
        })
    }

    fn matches(&self, frame: &Frame) -> bool {
        let prev = &self.frame;
        prev.frame_id == frame.frame_id
            && prev.captured_at_ms == frame.captured_at_ms
            && prev.width == frame.width
            && prev.height == frame.height
            && prev.format == frame.format
            && Arc::ptr_eq(&prev.bytes, &frame.bytes)
    }

    /// The detector has independently located this region in the new frame.
    /// Only skip the line model if its entire input crop is byte-identical.
    fn unchanged_line(&self, frame: &Frame, rect: StageRect) -> Option<OcrTextBox> {
        let old = &self.frame;
        if (old.width, old.height, old.format) != (frame.width, frame.height, frame.format) {
            return None;
        }
        let line = self.result.boxes.iter().find(|b| b.rect_px == rect)?;
        let stride = frame.width as usize * frame.channels();
        let width = rect.width as usize * frame.channels();
        let left = rect.x as usize * frame.channels();
        for y in rect.y..rect.y + rect.height {
            let start = y as usize * stride + left;
            if old.bytes.get(start..start + width)? != frame.bytes.get(start..start + width)? {
                return None;
            }
        }
        Some(line.clone())
    }
}

pub struct OcrEngine {
    det: Session,
    rec: Vec<Mutex<Session>>,
    keys: Vec<String>,
    last_full: Option<CachedRead>,
}

fn load_runtime(path: &Path) -> Result<(), OcrError> {
    static LOADED: Mutex<Option<PathBuf>> = Mutex::new(None);
    if !path.is_absolute() {
        return Err(OcrError::Invalid(
            "expected an absolute runtime library path",
        ));
    }
    let path = path.canonicalize()?;
    let mut loaded = LOADED
        .lock()
        .map_err(|_| OcrError::Invalid("runtime initialization interrupted"))?;
    if let Some(existing) = loaded.as_ref() {
        return if *existing == path {
            Ok(())
        } else {
            Err(OcrError::Invalid("a different runtime is already loaded"))
        };
    }
    if !ort::init_from(&path)?.with_telemetry(false).commit() {
        return Err(OcrError::Invalid("ORT was already initialized externally"));
    }
    *loaded = Some(path);
    Ok(())
}

impl OcrEngine {
    /// The package directory contains det.onnx, rec.onnx and keys.txt.
    pub fn load(runtime: &Path, package: &Path) -> Result<Self, OcrError> {
        load_runtime(runtime)?;
        let cpus = std::thread::available_parallelism().map_or(2, |n| n.get());
        let threads = (cpus / 2).clamp(2, 4);
        let read_model = |name, intra| -> ort::Result<Session> {
            Session::builder()?
                .with_intra_threads(intra)?
                .commit_from_file(package.join(name))
        };
        let raw = std::fs::read_to_string(package.join("keys.txt"))?;
        let mut keys: Vec<_> = raw
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::to_owned)
            .collect();
        if keys.is_empty() || keys.iter().any(String::is_empty) {
            return Err(OcrError::Invalid("empty CTC dictionary or token"));
        }
        keys.push(" ".into());
        // Short independent lines cost more to synchronize between CPU cores
        // than to evaluate in separate sessions. Bound the total parallelism.
        let lanes = (cpus / 2).clamp(1, 8);
        let rec = (0..lanes)
            .map(|_| read_model("rec.onnx", 1).map(Mutex::new))
            .collect::<ort::Result<_>>()?;
        Ok(Self {
            det: read_model("det.onnx", threads)?,
            rec,
            keys,
            last_full: None,
        })
    }

    pub fn recognize_roi(
        &self,
        frame: &Frame,
        rect: StageRect,
    ) -> Result<Option<OcrTextBox>, OcrError> {
        self.recognize_line(0, frame, rect)
    }

    fn recognize_line(
        &self,
        lane: usize,
        frame: &Frame,
        rect: StageRect,
    ) -> Result<Option<OcrTextBox>, OcrError> {
        let crop = Crop::new(frame, rect).ok_or(OcrError::Invalid("invalid frame or OCR crop"))?;
        let width = (rect.width as usize * 48)
            .div_ceil(rect.height as usize)
            .clamp(1, 2048);
        // Right padding matches the training line canvas. Wider lines keep their aspect ratio.
        let tensor = input(&crop, width, 48, width.max(320), [0.5; 3], [0.5; 3])?;
        // Lines read side by side each find a session of their own.
        let mut session = (0..self.rec.len())
            .find_map(|i| self.rec[(lane + i) % self.rec.len()].try_lock().ok())
            .map_or_else(|| self.rec[lane].lock(), Ok)
            .map_err(|_| OcrError::Invalid("recognition session interrupted"))?;
        let outputs = session.run(ort::inputs![tensor])?;
        let output = outputs
            .values()
            .next()
            .ok_or(OcrError::Invalid("missing recognition output"))?;
        let (shape, scores) = output.try_extract_tensor::<f32>()?;
        let [1, _, classes] = **shape else {
            return Err(OcrError::Invalid("expected NTC recognition output"));
        };
        if classes != self.keys.len() as i64 + 1 {
            return Err(OcrError::Invalid(
                "model classes do not match keys.txt plus blank and space",
            ));
        }
        let mut text = String::new();
        let mut previous = 0;
        let mut sum = 0.0;
        let mut count = 0;
        for row in scores.chunks_exact(classes as usize) {
            let (token, &score) = row
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            if !score.is_finite() || !(-1e-4..=1.0 + 1e-4).contains(&score) {
                return Err(OcrError::Invalid("invalid CTC probability"));
            }
            let prob = score.clamp(0.0, 1.0);
            if token != 0 && token != previous {
                text.push_str(&self.keys[token - 1]);
                sum += prob;
                count += 1;
            }
            previous = token;
        }
        Ok((count > 0).then(|| OcrTextBox {
            text,
            confidence: sum / count as f32,
            rect_px: rect,
        }))
    }

    /// Drop the retained capture on stream, transform or model changes.
    pub fn clear_cache(&mut self) {
        self.last_full = None;
    }

    /// Strict compatibility API. Incomplete passes cannot represent a full screen.
    pub fn recognize(&mut self, frame: &Frame) -> Result<Vec<OcrTextBox>, OcrError> {
        let result = self.recognize_checked(frame)?;
        if !result.complete {
            return Err(OcrError::Invalid("incomplete OCR region recognition"));
        }
        Ok(result.boxes)
    }

    /// Detection failures propagate. Independent line failures preserve sibling boxes.
    pub fn recognize_checked(&mut self, frame: &Frame) -> Result<OcrFrameResult, OcrError> {
        if let Some(hit) = self.last_full.as_ref().filter(|hit| hit.matches(frame)) {
            return Ok(hit.result.clone());
        }
        let previous = self.last_full.take();
        let rect = StageRect {
            x: 0,
            y: 0,
            width: frame.width,
            height: frame.height,
        };
        let crop = Crop::new(frame, rect).ok_or(OcrError::Invalid("invalid OCR frame"))?;
        let scale = (960.0 / f64::from(rect.width.max(rect.height))).min(1.0);
        let side = |n| ((f64::from(n) * scale / 32.0).round() as usize).max(1) * 32;
        let (w, h) = (side(rect.width), side(rect.height));
        let tensor = input(&crop, w, h, w, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225])?;
        let boxes = {
            let outputs = self.det.run(ort::inputs![tensor])?;
            let output = outputs
                .values()
                .next()
                .ok_or(OcrError::Invalid("missing detection output"))?;
            let (shape, prob) = output.try_extract_tensor::<f32>()?;
            let [1, 1, height, width] = **shape else {
                return Err(OcrError::Invalid("expected N1HW detection output"));
            };
            if height <= 0 || width <= 0 {
                return Err(OcrError::Invalid("empty detection map"));
            }
            text_regions(prob, width as usize, height as usize, rect)
        };
        let mut result = self.read_lines(frame, &boxes, previous.as_ref())?;
        rejoin_words(&mut result.boxes);
        stock::separate_arrow(frame, &mut result.boxes, |r| self.recognize_roi(frame, r).ok().flatten());
        self.last_full = CachedRead::complete(frame, &result);
        Ok(result)
    }

    fn read_lines(
        &self,
        frame: &Frame,
        boxes: &[StageRect],
        previous: Option<&CachedRead>,
    ) -> Result<OcrFrameResult, OcrError> {
        let read = |lane, rect| match previous.and_then(|old| old.unchanged_line(frame, rect)) {
            Some(line) => Ok(Some(line)),
            None => self.recognize_line(lane, frame, rect),
        };
        let lanes = self.rec.len().min(boxes.len().div_ceil(4));
        if lanes <= 1 {
            return Ok(OcrFrameResult::read_regions(boxes.iter().copied(), |rect| read(0, rect)));
        }
        // Every lane takes the next line, because long lines take longer. The results go back
        // into detector order, and a failed region anywhere keeps the frame incomplete.
        let next = AtomicUsize::new(0);
        let work = |lane| {
            std::iter::from_fn(|| {
                let i = next.fetch_add(1, Ordering::Relaxed);
                boxes.get(i).map(|&rect| (i, read(lane, rect)))
            }).collect::<Vec<_>>()
        };
        let mut lines = std::thread::scope(|scope| {
            let jobs: Vec<_> = (1..lanes).map(|lane| scope.spawn(move || work(lane))).collect();
            let mut lines = work(0);
            for job in jobs {
                lines.extend(job.join().map_err(|_| OcrError::Invalid("OCR worker failed"))?);
            }
            Ok::<_, OcrError>(lines)
        })?;
        lines.sort_by_key(|&(i, _)| i);
        let mut lines = lines.into_iter().map(|(_, line)| line);
        Ok(OcrFrameResult::read_regions(boxes.iter().copied(), |_| lines.next().expect("one result a region")))
    }
}

/// Both models take planar BGR. Padding is zero in normalized tensor space.
fn input(
    crop: &Crop<'_>,
    w: usize,
    h: usize,
    stride: usize,
    mean: [f32; 3],
    std: [f32; 3],
) -> ort::Result<Tensor<f32>> {
    let plane = stride * h;
    let mut data = vec![0.0; plane * 3];
    let columns: Vec<_> = (0..w).map(|x| Crop::axis(x, w, crop.rect().width)).collect();
    for y in 0..h {
        let row = Crop::axis(y, h, crop.rect().height);
        for (x, &column) in columns.iter().enumerate() {
            let rgb = crop.between(column, row);
            for c in 0..3 {
                data[c * plane + y * stride + x] = (rgb[2 - c] / 255.0 - mean[c]) / std[c];
            }
        }
    }
    Tensor::from_array(([1, 3, h, stride], data))
}

#[cfg(test)]
mod tests;
