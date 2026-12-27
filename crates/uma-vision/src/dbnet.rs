use uma_core::StageRect;

/// PP-OCR DB head returns a shrunk probability mask. Expand each 8-connected
/// component by area * unclip_ratio / perimeter before mapping to source pixels.
pub(crate) fn text_regions(prob: &[f32], w: usize, h: usize, src: StageRect) -> Vec<StageRect> {
    let mut foreground: Vec<_> = prob.iter().map(|&p| p >= 0.3).collect();
    let mut boxes = Vec::new();
    let mut stack = Vec::new();
    for seed in 0..prob.len() {
        if !std::mem::take(&mut foreground[seed]) {
            continue;
        }
        stack.push(seed);
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        let mut sum = 0.0;
        let mut count = 0usize;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
            sum += prob[i];
            count += 1;
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = ny * w + nx;
                    if std::mem::take(&mut foreground[j]) {
                        stack.push(j);
                    }
                }
            }
        }
        let (bw, bh) = (right - left, bottom - top);
        if bw.min(bh) < 3 || sum / (count as f32) < 0.6 {
            continue;
        }
        let pad = 1.5 * (bw * bh) as f64 / (2 * (bw + bh)) as f64;
        let scale = |lo, hi, size, native: u32| {
            let ratio = native as f64 / size as f64;
            let start = ((lo as f64 - pad).max(0.0) * ratio).floor() as u32;
            let end = (((hi as f64 + pad) * ratio).ceil() as u32).min(native);
            (start, end.saturating_sub(start))
        };
        let (x, width) = scale(left, right, w, src.width);
        let (y, height) = scale(top, bottom, h, src.height);
        if width > 0 && height > 0 {
            boxes.push(StageRect {
                x: src.x + x,
                y: src.y + y,
                width,
                height,
            });
        }
    }
    boxes.sort_by_key(|r| (r.y, r.x));
    boxes
}
