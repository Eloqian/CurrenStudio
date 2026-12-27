//! CN recruit page: a carousel of banners, each with its own draw buttons.
use super::{DailyPage, Point, center};
use crate::is_green_button;
use crate::region::Crop;

const TITLE: [f64; 4] = [0.05, 0.01, 0.2, 0.055];

/// The dots below the carousel. One of them is lit.
pub struct Carousel {
    pub index: u8,
    pub count: u8,
    pub next: Point,
}

impl DailyPage<'_> {
    /// The single draw whose own price reads "free". The caption, title and price must share a column,
    /// because paid and ticket draws stand right beside it.
    pub fn free_draw(&self) -> Option<Point> {
        let price = self.label([0.03, 0.79, 0.97, 0.83], "免费")?;
        let x = f64::from(center(price).0) / f64::from(self.frame.width);
        let column = |top, bottom| [x - 0.09, top, x + 0.05, bottom];
        let caption = self.line(column(0.722, 0.755))?;
        let title = self.label(column(0.755, 0.79), "招募1次！")?;
        (caption.trim_end_matches(['!', '！']) == "还剩1次免费机会" && is_green_button(self.frame, title.rect_px))
            .then(|| center(title))
    }

    /// The dialog of the daily free draw. It names the draw as free and shows the last chance being used.
    pub fn recruit_confirm(&self) -> Option<Point> {
        self.label([0.3, 0.3, 0.7, 0.35], "招募确认")?;
        self.label([0.1, 0.63, 0.45, 0.68], "取消")?;
        let left = self.line([0.38, 0.58, 0.78, 0.61])?;
        let free = self.line([0.38, 0.44, 0.62, 0.466])? == "进行1次"
            && self.line([0.05, 0.467, 0.95, 0.49])?.starts_with("每日1次免费的")
            && left.starts_with("剩余1次")
            && left.ends_with("剩余0次");
        let go = self.label([0.55, 0.63, 0.9, 0.68], "进行招募！")?;
        (free && is_green_button(self.frame, go.rect_px)).then(|| center(go))
    }

    /// The way forward through a draw that has been made. The first page is the reveal, which has only its
    /// skip button in common with other films, so only the second one, the result, proves a draw.
    pub fn recruit_advance(&self) -> Option<(u8, Point)> {
        if self.home().is_some() || self.label(TITLE, "招募").is_some() {
            return None;
        }
        let result = || {
            self.label([0.35, 0.22, 0.65, 0.28], "招募结果")?;
            let ok = self.label([0.35, 0.68, 0.65, 0.74], "确定")?;
            is_green_button(self.frame, ok.rect_px).then(|| (2, center(ok)))
        };
        result().or_else(|| crate::chrome::skip_icon(self.frame, self.mapper).map(|p| (1, p)))
    }

    /// The draw buttons fade in after the dots have moved. While a price is still garbled, a free one could be
    /// missed. The reader never reports the lone "1" of a ticket draw, so an empty price is accepted.
    fn draws_legible(&self) -> Option<bool> {
        let row = self.area([0.03, 0.755, 0.97, 0.79])?;
        let mut titles = self.boxes.iter().filter(|b| b.centered_in(row)).peekable();
        titles.peek()?;
        Some(titles.all(|title| {
            let x = f64::from(center(title).0) / f64::from(self.frame.width);
            title.confident_text(0.90).is_some()
                && self.area([x - 0.01, 0.79, x + 0.1, 0.83]).is_some_and(|column| {
                    self.boxes.iter().filter(|b| b.centered_in(column)).all(|b| {
                        b.confident_text(0.90)
                            .is_some_and(|t| t == "免费" || t.bytes().all(|c| c.is_ascii_digit()))
                    })
                })
        }))
    }

    pub fn carousel(&self) -> Option<Carousel> {
        self.label(TITLE, "招募")?;
        if !self.draws_legible()? {
            return None;
        }
        let r = self.area([0.1, 0.6727, 0.9, 0.6758])?;
        let crop = Crop::new(self.frame, r)?;
        let y = r.height / 2;
        let lit = |[r, g, b]: [f32; 3]| g > 190. && r < 190. && b < 90.;
        let unlit = |[r, g, b]: [f32; 3]| (80. ..140.).contains(&r) && g < 80. && b < 60.;
        // Dots are one pitch apart and centred, whatever their number.
        let pitch = f64::from(self.frame.width) * 0.0445;
        let mid = f64::from(r.width) / 2.0;
        (2..=16u8).rev().find_map(|count| {
            let at = |i: i32| {
                let x = mid + (f64::from(i) - f64::from(count - 1) / 2.0) * pitch;
                crop.rgb((x.round() as u32).min(r.width - 1), y)
            };
            // Two dots are lit while the page turns. The inner dots alone must not pass for a shorter row.
            if [-1, i32::from(count)].into_iter().any(|i| lit(at(i)) || unlit(at(i))) {
                return None;
            }
            let mut index = None;
            for i in 0..count {
                if lit(at(i.into())) {
                    if index.replace(i).is_some() {
                        return None;
                    }
                } else if !unlit(at(i.into())) {
                    return None;
                }
            }
            let next = self.area([0.92, 0.57, 0.965, 0.625])?;
            Some(Carousel {
                index: index?,
                count,
                next: ((next.x + next.width / 2) as i32, (next.y + next.height / 2) as i32),
            })
        })
    }
}

#[cfg(test)]
#[path = "recruit_tests.rs"]
mod tests;
