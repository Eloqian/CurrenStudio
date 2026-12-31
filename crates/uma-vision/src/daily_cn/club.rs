//! CN club room: the message list with its shoe requests.
use super::{DailyPage, Point, center};
use crate::{is_green_button, is_white_button};

/// Shoes by the distance they are for, numbered from one as in the settings.
const SHOES: [&str; 5] = ["短距离跑鞋", "英里跑鞋", "中距离跑鞋", "长距离跑鞋", "泥地跑鞋"];

pub(super) fn shoe(name: &str) -> Option<u8> {
    (1..).zip(SHOES).find_map(|(n, s)| (s == name).then_some(n))
}

/// A member's request that can still be donated to.
pub struct ShoeRequest {
    pub shoe: u8,
    pub member: String,
    /// Shoes already given to this request by the player.
    pub given: u32,
    pub donate: Point,
}

/// The dialog that gives shoes away. It names the shoe but not the member.
pub struct ShoeDonation {
    pub shoe: u8,
    /// Pairs the player owns.
    pub held: u32,
    pub confirm: Point,
    pub cancel: Point,
}

impl DailyPage<'_> {
    pub fn shoe_donation(&self) -> Option<ShoeDonation> {
        self.label([0.35, 0.24, 0.65, 0.28], "捐赠确认")?;
        let cancel = self.label([0.1, 0.7, 0.45, 0.74], "取消")?;
        self.label([0.38, 0.59, 0.52, 0.63], "持有数")?;
        let confirm = self.label([0.55, 0.7, 0.9, 0.74], "捐赠")?;
        is_green_button(self.frame, confirm.rect_px).then_some(())?;
        Some(ShoeDonation {
            shoe: shoe(&self.line([0.2, 0.35, 0.7, 0.378])?)?,
            held: self.line([0.52, 0.59, 0.8, 0.63])?.replace([',', '，'], "").parse().ok()?,
            confirm: center(confirm),
            cancel: center(cancel),
        })
    }

    /// The notice that a donation arrived, with its close button.
    pub fn shoes_donated(&self) -> Option<Point> {
        self.label([0.35, 0.305, 0.65, 0.345], "捐赠成功")?;
        self.label([0.35, 0.63, 0.65, 0.675], "关闭").map(center)
    }

    /// The list of shoes that can be asked for. Choosing one is not yet a request.
    pub fn requestable_shoes(&self) -> Option<Vec<(u8, Point)>> {
        self.label([0.3, 0.035, 0.7, 0.07], "道具捐赠请求")?;
        self.label([0.3, 0.85, 0.7, 0.885], "请选择需求道具")?;
        let list = self.area([0.2, 0.14, 0.45, 0.78])?;
        let named = |b: &crate::OcrTextBox| Some((shoe(b.confident_text(0.90)?)?, center(b)));
        Some(self.boxes.iter().filter(|b| b.centered_in(list)).filter_map(named).collect())
    }

    /// On the request list, the selected tab is green. The other tab is white.
    /// On the 22 December recording the two labels are at (202,136) and (531,136) on 720×1280.
    pub fn inactive_shoes_tab(&self) -> Option<Point> {
        let shoes = self.label([0.05, 0.085, 0.48, 0.13], "跑鞋")?;
        self.label([0.52, 0.085, 0.95, 0.13], "优胜锦旗")?;
        // Sample the fill beside the words. Padding the full label includes the white panel.
        let left = self.area([0.12, 0.105, 0.17, 0.108])?;
        let right = self.area([0.57, 0.105, 0.62, 0.108])?;
        (is_white_button(self.frame, left) && is_green_button(self.frame, right))
            .then(|| center(shoes))
    }

    /// The dialog that posts the request for the chosen shoe, with its confirm button.
    pub fn shoe_request_confirm(&self) -> Option<(u8, Point)> {
        self.label([0.35, 0.305, 0.65, 0.345], "请求确认")?;
        self.label([0.25, 0.515, 0.75, 0.545], "发送选中道具的捐赠请求。")?;
        self.label([0.15, 0.635, 0.45, 0.67], "取消")?;
        let confirm = self.label([0.6, 0.635, 0.85, 0.67], "确定")?;
        is_green_button(self.frame, confirm.rect_px).then_some(())?;
        Some((shoe(&self.line([0.2, 0.38, 0.7, 0.408])?)?, center(confirm)))
    }

    /// What the round button opens instead while a request is out: its shoe, with the close button.
    /// The player can have asked for a pennant by hand. That has no shoe, but it is just as open.
    pub fn open_shoe_request(&self) -> Option<(Option<u8>, Point)> {
        self.label([0.3, 0.035, 0.7, 0.07], "道具捐赠请求")?;
        self.label([0.3, 0.09, 0.7, 0.125], "当前道具捐赠请求状况")?;
        let close = self.label([0.4, 0.9, 0.6, 0.95], "关闭")?;
        Some((self.line([0.2, 0.132, 0.7, 0.162]).and_then(|name| shoe(&name)), center(close)))
    }

    /// What it opens once after a request ran out: the shoes received, with the close button.
    pub fn ended_shoe_request(&self) -> Option<Point> {
        self.label([0.3, 0.035, 0.7, 0.07], "道具捐赠请求")?;
        self.label([0.2, 0.845, 0.8, 0.88], "规定时间已到，道具捐赠请求结束")
            .or_else(|| self.label([0.2, 0.845, 0.8, 0.88], "捐赠已达上限，道具捐赠请求结束"))?;
        self.label([0.4, 0.9, 0.6, 0.95], "关闭").map(center)
    }

    /// The notice that the last request was sent less than 8 hours ago, with its only button.
    /// It is not recorded yet, so all its known texts are asked for.
    pub fn shoe_request_refused(&self) -> Option<Point> {
        self.label([0.35, 0.25, 0.65, 0.37], "道具捐赠请求")?;
        let body = [0.15, 0.37, 0.85, 0.55];
        (self.says(body, "距离上次请求未满8小时") && self.says(body, "无法发送请求")).then_some(())?;
        self.label([0.35, 0.55, 0.65, 0.78], "确定").map(center)
    }

    /// The round button beside the message box that asks the club for an item.
    pub fn shoe_request_menu(&self) -> Option<Point> {
        let r = self.area([0.125, 0.835, 0.205, 0.875])?;
        self.club_hall().then_some(((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32))
    }

    pub(super) fn club_dialog(&self) -> bool {
        self.shoe_donation().is_some() || self.shoes_donated().is_some()
            || self.requestable_shoes().is_some()
            || self.shoe_request_confirm().is_some()
            || self.open_shoe_request().is_some()
            || self.ended_shoe_request().is_some()
            || self.shoe_request_refused().is_some()
    }

    /// The club room: its own menu above, the message box below.
    pub fn club_hall(&self) -> bool {
        self.label([0.85, 0.03, 0.97, 0.056], "社团").is_some()
            && self.label([0.32, 0.84, 0.6, 0.87], "请输入信息").is_some()
    }

    /// The shoe requests on screen, `None` for one that cannot be read yet. Everything in a row hangs off its button.
    pub fn shoe_requests(&self) -> Vec<Option<ShoeRequest>> {
        let Some(buttons) = self.area([0.77, 0.54, 0.94, 0.77]) else {
            return Vec::new();
        };
        self.boxes
            .iter()
            .filter(|b| b.centered_in(buttons) && b.text.starts_with('捐'))
            .filter_map(|button| {
                let y = f64::from(center(button).1) / f64::from(self.frame.height);
                let item = self.line([0.36, y - 0.053, 0.75, y - 0.028]);
                // Members also ask for pennants. Any other name can be a misread shoe.
                (!item.as_ref().is_some_and(|name| name.ends_with("锦旗"))).then_some((button, y, item))
            })
            .map(|(button, y, item)| {
                if button.confident_text(0.90) != Some("捐赠") || !is_white_button(self.frame, button.rect_px) {
                    return None;
                }
                let given = self.line([0.36, y - 0.003, 0.56, y + 0.02])?;
                let sender = self.line([0.2, y + 0.028, 0.7, y + 0.053])?;
                Some(ShoeRequest {
                    shoe: shoe(&item?)?,
                    member: member(&sender)?.to_owned(),
                    given: given.strip_prefix("已捐赠")?.strip_suffix('个')?.parse().ok()?,
                    donate: center(button),
                })
            })
            .collect()
    }
}

/// The name without the age of the message, which changes while it is read.
fn member(sender: &str) -> Option<&str> {
    let rest = sender.strip_suffix('前')?.trim_end_matches(|c: char| !c.is_ascii_digit());
    let name = rest.trim_end_matches(|c: char| c.is_ascii_digit());
    (!name.is_empty() && name.len() < rest.len()).then_some(name)
}

#[cfg(test)]
#[path = "club_tests.rs"]
mod tests;
