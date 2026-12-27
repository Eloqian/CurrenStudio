use super::*;
use crate::factor_price::{RerollPrice, reroll_price};

#[derive(Default)]
pub(super) struct Offer {
    pub tap: Option<(i32, i32)>,
    pub remaining: Option<u32>,
    pub price: Option<RerollPrice>,
}

pub(super) fn observe(frame: &Frame, layout: &FactorResultLayout, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Offer {
    // Migrate the bundled bottom strip while keeping calibrated profiles intact.
    let mut strip = layout.reroll_region;
    if strip.zone == AnchorZone::Bottom && strip.corners == [0.085, 0.87, 0.49, 0.96] {
        strip.corners = [0.085, 0.84, 0.49, 0.98];
    }
    let Some(region) = strip.pixels(mapper) else {
        return Offer::default();
    };
    scoped(Some(frame), region, boxes)
}

fn scoped(frame: Option<&Frame>, region: StageRect, boxes: &[OcrTextBox]) -> Offer {
    let offers = boxes.iter().filter(|b| b.centered_in(region));
    let mut buttons = offers
        .clone()
        .filter(|b| matches!(b.confident_text(0.90), Some("重新获得因子" | "再次获得因子")));
    let Some(button) = buttons.next().filter(|_| buttons.next().is_none()) else {
        return Offer::default();
    };
    // The count and quote belong to this button's column, inside the calibrated offer ROI.
    let column = StageRect {
        x: button.rect_px.x,
        width: button.rect_px.width,
        ..region
    };
    let aligned = offers.clone().all(|b| b.centered_in(column));
    let local = offers.filter(|b| b.centered_in(column));
    let mut attempts = local.clone().filter_map(|b| {
        let text = b.confident_text(0.85)?.trim_end_matches(['!', '！', '。']);
        text.strip_prefix("还可重新获得")
            .or_else(|| text.strip_prefix("剩余"))?
            .strip_suffix('次')?
            .trim()
            .parse::<u32>()
            .ok()
    });
    Offer {
        tap: Some(rect_center_i32(button.rect_px)),
        remaining: attempts.next().filter(|_| attempts.next().is_none()),
        // A positive quote must be local. A conflicting fragment anywhere inside
        // the offer ROI still invalidates it, including off-centre currency text.
        price: if aligned { offer_price(frame, local) } else { None },
    }
}

/// The pass footer describes a subscription. Its expiration is not a quote.
/// Require a separate, explicit zero-TP price in the same button column.
fn offer_price<'a>(
    frame: Option<&Frame>,
    rows: impl Iterator<Item = &'a OcrTextBox> + Clone,
) -> Option<RerollPrice> {
    let mut pass = None;
    let mut expiry = None;
    for row in rows.clone() {
        match row.confident_text(0.90) {
            Some("重新获得因子通行证生效中") if pass.is_none() => pass = Some(row),
            Some(s) if expiry.is_none() && crate::factor_price::positive_pass_days(s) => expiry = Some(row),
            _ => {}
        }
    }
    let label = |wanted: fn(&str) -> bool| rows.clone().find(|b| b.confident_text(0.90).is_some_and(wanted));
    if let (Some(ribbon), Some(extra)) =
        (label(|s| s == crate::factor_price::EVENT_RIBBON), label(crate::factor_price::daily_extra))
    {
        let rest = rows.filter(|r| !std::ptr::eq(*r, ribbon) && !std::ptr::eq(*r, extra));
        return reroll_price(frame, rest).filter(|price| price.tp == Some(0) && price.free);
    }
    let (Some(pass), Some(expiry)) = (pass, expiry) else {
        return reroll_price(frame, rows);
    };
    if pass.rect_px.y >= expiry.rect_px.y {
        return None;
    }
    let price = reroll_price(frame, rows.filter(|r| !std::ptr::eq(*r, pass) && !std::ptr::eq(*r, expiry)))?;
    (price.tp == Some(0) && price.free).then_some(price)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_requires_unique_active_control_and_local_evidence() {
        let region = StageRect {
            x: 0,
            y: 100,
            width: 120,
            height: 60,
        };
        let label = |text: &str, x, y| OcrTextBox {
            text: text.into(),
            confidence: 0.99,
            rect_px: StageRect {
                x,
                y,
                width: 40,
                height: 10,
            },
        };
        let button = label("重新获得因子", 20, 120);
        let free = label("免费", 20, 140);
        let mut boxes = vec![
            button.clone(),
            label("还可重新获得2次", 20, 100),
            label("免费", 20, 10),
        ];
        let offer = scoped(None, region, &boxes);
        assert_eq!(offer.remaining, Some(2));
        assert!(offer.price.is_none());
        boxes.push(free);
        assert!(scoped(None, region, &boxes).price.unwrap().free);
        boxes.push(label("需要", 75, 140));
        assert!(scoped(None, region, &boxes).price.is_none());
        boxes.push(button);
        assert!(scoped(None, region, &boxes).tap.is_none());
    }

    #[test]
    fn daily_event_extra_needs_its_bubble_ribbon_and_a_zero_price() {
        let label = |text: &str, y| OcrTextBox {
            text: text.into(), confidence: 0.99,
            rect_px: StageRect { x: 4, y, width: 60, height: 8 },
        };
        let rows = |text: [&str; 3]| [label(text[0], 0), label(text[1], 10), label(text[2], 20)];
        let free = |text| offer_price(None, rows(text).iter()).is_some_and(|p| p.free && p.tp == Some(0));
        assert!(free(["每天可额外重新获得1次！", "训练值消耗0", "活动中"]));
        for text in [
            ["每天可额外重新获得0次！", "训练值消耗0", "活动中"],
            ["每天可额外重新获得1次！", "训练值消耗30", "活动中"],
            ["每天可额外重新获得1次！", "消耗5宝石", "活动中"],
            ["每天可额外重新获得1次！", "训练值消耗0", "需要"],
        ] {
            assert!(!free(text), "{text:?}");
        }
    }

    #[test]
    fn active_pass_footer_cannot_supply_or_override_a_quote() {
        let label = |text: &str, y| OcrTextBox {
            text: text.into(), confidence: 0.99,
            rect_px: StageRect { x: 4, y, width: 60, height: 8 },
        };
        let mut rows = [
            label("训练值消耗0", 10),
            label("重新获得因子通行证生效中", 20),
            label("还剩26天截止", 30),
        ];
        assert_eq!(offer_price(None, rows.iter()).unwrap().tp, Some(0));
        assert!(offer_price(None, rows[1..].iter()).is_none());
        for text in ["训练值消耗30", "消耗5宝石", "免费", "训练值消耗"] {
            rows[0].text = text.into();
            assert!(offer_price(None, rows.iter()).is_none(), "{text}");
        }
        rows[0].text = "训练值消耗0".into();
        rows[2].text = "还剩0天截止".into();
        assert!(offer_price(None, rows.iter()).is_none());
    }
}
