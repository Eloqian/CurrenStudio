//! CN shop: the menu of exchanges and the limited sale behind it.
use super::{DailyPage, Point, center};
use crate::is_white_button;

/// The menu of exchanges. The sale tile sits below the fold.
pub struct ShopMenu {
    pub sale: Option<Point>,
    pub back: Point,
}

impl DailyPage<'_> {
    pub fn shop_menu(&self) -> Option<ShopMenu> {
        self.label([0.0, 0.0, 0.2, 0.05], "商店")?;
        let back = self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        if !is_white_button(self.frame, back.rect_px) {
            return None;
        }
        let grid = self.area([0.03, 0.37, 0.97, 0.80])?;
        let tiles = || {
            self.boxes
                .iter()
                .filter(|b| b.centered_in(grid))
                .filter_map(|b| Some((b, b.confident_text(0.90)?)))
        };
        if tiles().filter(|(_, t)| t.ends_with("兑换")).count() < 3 {
            return None;
        }
        let sale = tiles().find(|(_, t)| *t == "限时特卖").map(|(b, _)| center(b));
        Some(ShopMenu { sale, back: center(back) })
    }
}

pub struct SaleRow {
    pub name: String,
    pub price: u32,
    /// Exchanges left. None once the row no longer counts them.
    pub left: Option<u32>,
    pub select: Point,
}

pub struct SalePage {
    /// Sales still to come today, which tells one sale from the next.
    pub upcoming: u32,
    pub coins: u32,
    pub back: Point,
    pub rows: Vec<SaleRow>,
}

fn times(text: &str) -> Option<u32> {
    text.strip_prefix("剩余")?.strip_suffix('次')?.trim().parse().ok()
}

impl DailyPage<'_> {
    fn amount(&self, band: [f64; 4]) -> Option<u32> {
        self.line(band)?.replace([',', '，'], "").parse().ok()
    }

    pub fn sale_page(&self) -> Option<SalePage> {
        self.label([0.0, 0.0, 0.2, 0.05], "商店")?;
        self.label([0.72, 0.05, 0.92, 0.08], "今日开售数")?;
        let upcoming = times(&self.line([0.72, 0.08, 0.92, 0.10])?)?;
        let coins = self.amount([0.71, 0.77, 0.98, 0.80])?;
        let back = self.label([0.03, 0.82, 0.2, 0.87], "返回")?;
        let list = self.area([0.20, 0.375, 0.36, 0.72])?;
        let height = f64::from(self.frame.height);
        let mut rows = Vec::new();
        // "需要" marks the price line. Everything else in a row hangs off it.
        for mark in self.boxes.iter().filter(|b| b.centered_in(list) && b.text.trim() == "需要") {
            let y = f64::from(mark.rect_px.y + mark.rect_px.height / 2) / height;
            // A row cut off by the top edge was whole on the page before.
            if y - 0.042 < 0.37 {
                continue;
            }
            let Some(count) = self.line([0.36, y + 0.014, 0.55, y + 0.036]) else {
                continue;
            };
            let (Some(name), Some(price)) = (
                self.line([0.20, y - 0.042, 0.74, y - 0.018]),
                self.amount([0.36, y - 0.012, 0.55, y + 0.012]),
            ) else {
                return None;
            };
            let select = self.area([0.80, y - 0.03, 0.90, y + 0.005])?;
            rows.push(SaleRow {
                name,
                price,
                left: times(&count),
                select: (
                    (select.x + select.width / 2) as i32,
                    (select.y + select.height / 2) as i32,
                ),
            });
        }
        (!rows.is_empty()).then(|| SalePage { upcoming, coins, back: center(back), rows })
    }
}
