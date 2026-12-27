//! The filters of the borrow list, 显示设置 → 筛选.
use super::*;
use crate::scenarios::{BorrowFilterPage, FILTERS, LegacyToggleControl};

/// Every rarity and every type the wanted cards have. Without a wanted card nothing is filtered.
pub(super) fn wanted(asked: usize, cards: &[&CatalogCard]) -> Option<[bool; FILTERS.len()]> {
    let mut wanted = [false; FILTERS.len()];
    for card in cards {
        let rarity = usize::from(card.rarity?).checked_sub(1).filter(|&r| r < 3)?;
        let kind = usize::try_from(card.card_type?).ok().filter(|&t| t < 7)?;
        (wanted[rarity], wanted[3 + kind]) = (true, true);
    }
    (cards.len() == asked).then_some(wanted)
}

/// The button names what the list is sorted by. Its filter label stands to the left of it.
pub(super) fn button(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let named = labels(mapper, boxes, [0.54, 0.82, 0.81, 0.87])
        .find(|b| b.confident_text(0.80).is_some() && is_white_button(frame, b.rect_px))?;
    labels(mapper, boxes, [0.34, 0.82, 0.56, 0.87])
        .any(|b| b.confident_text(0.80).is_some_and(|t| t.starts_with("筛选")))
        .then(|| rect_center(named.rect_px))
}

pub(super) fn page(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<BorrowFilterPage> {
    labels(mapper, boxes, [0.2, 0.0, 0.8, 0.1]).find(|b| b.confident_text(0.85) == Some("显示设置"))?;
    let named = |area, text: &str| labels(mapper, boxes, area).find(|b| b.confident_text(0.85) == Some(text));
    // The box of a filter stands in one of three columns, left of its name.
    const COLUMNS: [f64; 3] = [0.097, 0.408, 0.719];
    // Names that also head a section or another tab are only taken from below the headings.
    let listed = named([0.0, 0.12, 0.4, 0.2], "稀有度").is_some() && named([0.0, 0.22, 0.4, 0.32], "擅长训练").is_some();
    let chips = FILTERS.map(|name| {
        let label = COLUMNS.iter().find_map(|&x| Some((x, named([x + 0.02, 0.19, x + 0.24, 0.48], name).filter(|_| listed)?)));
        let (x, label) = label?;
        let (_, y) = rect_center(label.rect_px);
        let (_, y) = mapper.to_canonical(0.0, f64::from(y), AnchorZone::Scale);
        let y = y / f64::from(CANONICAL_HEIGHT);
        let mark = region([x - 0.025, y - 0.014, x + 0.025, y + 0.014]).pixels(mapper)?;
        let (green, white) = checkbox_hsv_ratios(frame, mark);
        let checked = if green > 0.10 { true } else if green < 0.01 && white > 0.5 { false } else { return None };
        Some(LegacyToggleControl { checked, target: point(mapper, x, y) })
    });
    Some(BorrowFilterPage {
        chips,
        tab: named([0.48, 0.07, 0.97, 0.14], "筛选").map(|b| rect_center(b.rect_px)),
        confirm: named([0.48, 0.86, 0.96, 0.99], "确定").filter(|b| is_green_button(frame, b.rect_px)).map(|b| rect_center(b.rect_px)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision_prep::tests::{b, mk};

    #[test]
    fn the_popup_is_read_by_the_names_on_it() {
        for (w, h) in [(720, 1280), (1080, 1920)] {
            let mapper = ViewportMapper::from_size(w, h).unwrap();
            let at = [(70, 273), (294, 273), (518, 273), (70, 415), (294, 415), (518, 415), (70, 493), (294, 493), (518, 493), (70, 570)];
            let spot = |(x, y): (i32, i32), dx: f64| {
                let (x, y) = (f64::from(x) / 720.0 + dx, f64::from(y) / 1280.0);
                [x - 0.03, y - 0.016, x + 0.03, y + 0.016]
            };
            let mut paint: Vec<_> = at.iter().map(|&p| (spot(p, 0.0), [250, 250, 250, 255])).collect();
            for i in [2, 6] {
                paint[i].1 = [130, 215, 40, 255];
            }
            paint.push(([0.52, 0.9, 0.92, 0.95], [100, 220, 30, 255]));
            let frame = mk(w, h, &paint);
            let mut boxes: Vec<_> = at.iter().zip(FILTERS).map(|(&p, name)| b(name, spot(p, 0.09), w, h)).collect();
            boxes.extend([b("显示设置", [0.35, 0.03, 0.65, 0.07], w, h), b("稀有度", [0.05, 0.145, 0.25, 0.165], w, h),
                b("擅长训练", [0.05, 0.255, 0.3, 0.28], w, h), b("筛选", [0.68, 0.095, 0.78, 0.115], w, h), b("确定", [0.67, 0.915, 0.77, 0.935], w, h)]);
            let seen = page(&frame, &mapper, &boxes).unwrap();
            assert_eq!(seen.chips.map(|c| c.unwrap().checked), std::array::from_fn(|i| i == 2 || i == 6));
            assert!(seen.confirm.is_some() && seen.tab.is_some());
            // The tab for sorting has none of the names.
            boxes.retain(|b| b.text != "稀有度");
            assert!(page(&frame, &mapper, &boxes).unwrap().chips.iter().all(Option::is_none));
        }
    }
}
