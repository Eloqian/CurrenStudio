use super::*;
use crate::{ShopCurrency, ShopEvidence};

#[derive(Debug, Clone, Deserialize)]
pub struct SaleLayout {
    pub identity: AnchoredRegion,
    pub entry: Option<ButtonSpec>,
    pub back: Option<ButtonSpec>,
    pub balance: Option<AnchoredRegion>,
    #[serde(default)]
    pub terms: Vec<RowTerms>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RowTerms {
    coins: ColorMarker,
    premium: ColorMarker,
    quantity: AnchoredRegion,
    stock: AnchoredRegion,
}

pub(super) struct Evidence<'a> {
    pub frame: &'a Frame,
    pub mapper: &'a ViewportMapper,
    pub boxes: &'a [OcrTextBox],
    pub confidence: f32,
}

pub(super) fn signature(text: &str) -> u64 {
    // FNV-1a over the exact UTF-8 bytes keeps persisted sale identities stable.
    text.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

impl Evidence<'_> {
    fn text(&self, r: AnchoredRegion) -> Option<String> {
        join_region_text(self.mapper, r, self.boxes, self.confidence)
            .filter(|s| !s.trim().is_empty())
    }

    pub(super) fn identity(&self, region: AnchoredRegion) -> Option<(u64, Point)> {
        Some((
            signature(&self.text(region)?),
            rect_center(region.pixels(self.mapper)?),
        ))
    }

    pub(super) fn point(&self, b: &ButtonSpec) -> Option<Point> {
        probe_point(self.frame, self.mapper, b, self.boxes, self.confidence)
    }

    pub(super) fn number(&self, region: AnchoredRegion) -> Option<u32> {
        let raw = self.text(region)?;
        let digits = raw.trim();
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    }

    pub fn bind(
        &self,
        cfg: &DailySceneLayout,
        obs: &mut OwnedDailyObservation,
        c: &mut ObservedControls,
    ) {
        self.terms(obs.scene, cfg, c);
        self.activities(obs.scene, cfg, c);
        match obs.scene {
            SceneId::LimitedShop => self.shop(cfg, obs, c),
            SceneId::SystemModal
                if uma_vision::universal_modal::is_limited_shop_notice(self.boxes) =>
            {
                if let Some(sale) = cfg.sale.as_ref()
                    && matches!(
                        uma_vision::structural_screen::classify_modal_ocr(
                            self.frame,
                            self.mapper,
                            self.boxes
                        ),
                        Some(uma_vision::UniversalScreenHit::SafeDismiss {
                            tag: uma_vision::universal_modal::LIMITED_SHOP_TAG,
                            ..
                        })
                    )
                    && let Some((id, _)) = self.identity(sale.identity)
                    && let Some(pt) = sale.entry.as_ref().and_then(|b| self.point(b))
                    && obs.dismiss_modal != Some(pt)
                {
                    c.daily_choices
                        .get_or_insert_default()
                        .push((DailyChoice::SaleNotice(id), pt));
                }
            }
            SceneId::GachaMain | SceneId::GachaResult => {
                if let Some((signature, pt)) = cfg.banner_identity.and_then(|r| self.identity(r)) {
                    let choices = c.daily_choices.get_or_insert_default();
                    let count = cfg
                        .draw_count
                        .and_then(|r| self.number(r))
                        .and_then(|n| u8::try_from(n).ok());
                    let zero_tickets = cfg
                        .zero_ticket_indicator
                        .as_ref()
                        .is_some_and(|b| self.point(b).is_some());
                    choices.push((
                        DailyChoice::Banner {
                            signature,
                            frame: self.frame.frame_id,
                            count,
                            zero_tickets,
                        },
                        pt,
                    ));
                    if let Some(next) = cfg.next_banner.as_ref().and_then(|b| self.point(b)) {
                        choices.push((DailyChoice::NextBanner, next));
                    }
                }
            }
            _ => {}
        }
    }

    fn quote(&self, sale: &SaleLayout, idx: usize) -> Option<ShopEvidence> {
        let terms = sale.terms.get(idx)?;
        let currency = match (
            terms.coins.observe(self.frame, self.mapper)?,
            terms.premium.observe(self.frame, self.mapper)?,
        ) {
            (true, false) => ShopCurrency::Coins,
            (false, true) => ShopCurrency::Premium,
            _ => return None,
        };
        Some(ShopEvidence::Quote {
            currency,
            balance: self.number(sale.balance?)?,
            stock: self.number(terms.stock)?,
            quantity: self.number(terms.quantity)?,
        })
    }

    fn shop(
        &self,
        cfg: &DailySceneLayout,
        obs: &mut OwnedDailyObservation,
        c: &mut ObservedControls,
    ) {
        let (next, at_bottom) =
            next_page_scroll(self.frame, self.mapper, cfg.scroll_viewport, cfg.scrollbar);
        c.next_daily_page = next;
        let mut unreadable = cfg.shop_rows.is_empty();
        let mut names = Vec::new();
        let choices = c.daily_choices.get_or_insert_default();
        if let Some(back) = cfg
            .sale
            .as_ref()
            .and_then(|s| s.back.as_ref())
            .and_then(|b| self.point(b))
        {
            choices.push((DailyChoice::Shop(ShopEvidence::ReturnToParent), back));
        }
        for (idx, row) in cfg.shop_rows.iter().enumerate() {
            let Some(item_name) = self.text(row.name_region) else {
                unreadable = true;
                continue;
            };
            names.push(item_name.clone());
            let purchased = row
                .sold_out_marker
                .as_ref()
                .is_some_and(|m| m.observe(self.frame, self.mapper) == Some(true))
                || row
                    .sold_out_button
                    .as_ref()
                    .is_some_and(|s| self.point(s).is_some())
                || ["已售罄", "已购买", "已兑换"]
                    .iter()
                    .any(|s| item_name.contains(s));
            let price = self.text(row.price_region).and_then(|t| {
                let digits = t.replace([',', '，'], "");
                digits.parse::<u32>().ok()
            });
            let (Some(price), Some(target)) = (price, self.point(&row.buy_button)) else {
                unreadable |= !purchased;
                continue;
            };
            if !purchased {
                if let Some(quote) = cfg.sale.as_ref().and_then(|sale| self.quote(sale, idx)) {
                    choices.push((DailyChoice::Shop(quote), target))
                } else {
                    unreadable = true
                }
            }
            obs.shop_offers.push(ShopOffer {
                item_name,
                price,
                purchased,
                target,
            });
        }
        if let Some((sale, pt)) = cfg.sale.as_ref().and_then(|s| self.identity(s.identity)) {
            let page = signature(&names.join("\n"));
            choices.push((
                DailyChoice::Shop(ShopEvidence::Page {
                    sale,
                    page,
                    at_bottom,
                    unreadable,
                }),
                pt,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voucher_veto() {
        let frame = Frame {
            width: 180,
            height: 320,
            format: uma_core::PixelFormat::Rgba8,
            frame_id: 1,
            captured_at_ms: 0,
            bytes: [255u8; 4].repeat(180 * 320).into(),
        };
        let mapper = ViewportMapper::from_size(180, 320).unwrap();
        for token in ["招募券", "Voucher", "TICKET"] {
            let boxes = ["免费招募确认", "招募消耗0", token].map(|s| OcrTextBox {
                text: s.into(),
                confidence: 1.0,
                rect_px: StageRect {
                    x: 10,
                    y: 10,
                    width: 20,
                    height: 10,
                },
            });
            let mut c = ObservedControls::default();
            assert!(populate_daily(
                SceneId::GachaMain,
                true,
                None,
                Some(DailyTaskKind::FreeGacha),
                &frame,
                &mapper,
                &boxes,
                0.9,
                &mut c
            ));
            assert_eq!(c.daily_choices, Some(Vec::new()));
            assert!(c.daily.unwrap().confirm_button.is_none());
        }
    }
}
