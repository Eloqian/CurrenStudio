use super::*;
pub(super) fn parse_rp_region(
    mapper: &ViewportMapper,
    region: AnchoredRegion,
    boxes: &[OcrTextBox],
    conf: f32,
) -> Option<u32> {
    let raw = join_region_text(mapper, region, boxes, conf).or_else(|| {
        let r = region.pixels(mapper)?;
        let mut hits = boxes.iter().filter(|b| {
            let x = b.rect_px;
            x.x < r.x + r.width
                && x.x + x.width > r.x
                && x.y < r.y + r.height
                && x.y + x.height > r.y
                && b.confident_text(conf).is_some_and(|t| t.contains('/'))
        });
        let h = hits.next()?;
        hits.next()
            .is_none()
            .then(|| h.confident_text(conf).unwrap_or("").to_owned())
    })?;
    let stripped = match raw.rfind([':', '：']) {
        Some(i) => {
            let after = &raw[i + raw[i..].chars().next()?.len_utf8()..];
            if after.len() >= 2 && after.as_bytes()[..2].iter().all(u8::is_ascii_digit) {
                &after[2..]
            } else {
                after
            }
        }
        None => raw.as_str(),
    };
    parse_count_u32(stripped).filter(|&rp| rp <= 99)
}
