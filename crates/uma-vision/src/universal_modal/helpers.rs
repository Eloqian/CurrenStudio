//! Shared modal evidence. Weak text can veto a tap, but cannot supply a control.
use super::{any_contains, box_center_i32, is_green_button, is_white_button, unique_label};
use crate::{OcrTextBox, UniversalScreenHit as Hit, region::Crop};
use uma_core::{Frame, StageRect, ViewportMapper};

pub const DATE_CHANGE_TAG: u16 = 5;
pub const LIMITED_SHOP_TAG: u16 = 13;
/// A maintenance without a known way on.
pub const MAINTENANCE_TAG: u16 = 27;
/// Operator pause, independent of retry policy or the availability of a button.
pub const AUTH_HOLD_TAG: u16 = 28;
pub const REWARD_ADVANCE_TAG: u16 = 29;
/// The servers are down, and the dialog has its button back to the title.
pub const SERVER_DOWN_TAG: u16 = 30;
/// The store has a newer client.
pub const CLIENT_UPDATE_TAG: u16 = 36;
/// 连接冲突错误 without the text that tells what happened.
pub const CONFLICT_HOLD_TAG: u16 = 37;
/// The trainer who lent the parent no longer offers it.
pub const PARENT_GONE_TAG: u16 = 38;
/// A maintenance ended the saved career, and the game wants it deleted.
pub const SAVE_VOID_TAG: u16 = 39;

/// Client dialogs 217 and 218 share this title. Only their text tells a lost line from another login.
const CONFLICT_TITLE: &str = "连接冲突";
const LOST_LINE: &str = "网络环境稳定后重试";
const BORROW: &[&str] = &["借用确认", "租借确认"];
const MODE: &str = "选择养成模式";
const DESTRUCTIVE: &[&str] = &["放弃", "删除", "重置", "解散", "解除", "覆盖", "注销"];
const QUESTION_WORDS: &[&str] = &["是否", "确认", "吗", "？"];
const DEBIT: &[&str] = &[
    "消耗",
    "花费",
    "支付",
    "充值",
    "扣除",
    "扣减",
    "购买",
    "需要",
    "售价",
    "报价",
    "单价",
    "价格",
    "付费",
    "移籍",
    "重随",
    "重新获得因子",
    "再次获得因子",
    "确定因子",
    "使用",
    "兑换",
];
/// Heads the score list of an exam at the left edge, below the event banner.
const EXAM_SCORE: &str = "获得分数";
const SETTLEMENT_TITLES: &[&str] = &[
    "获得报酬", "称号获取", "粉丝数获得", "解锁角色剧情", "剧情解锁", "养成等级", "育成完了", "评价", EXAM_SCORE,
];

pub(super) fn is_settlement_title_present(boxes: &[OcrTextBox]) -> bool {
    boxes.iter().any(|b| b.confident_text(0.90).is_some_and(|t| SETTLEMENT_TITLES.contains(&t)))
}

pub(super) const ITEMS: &[&str] = &[
    "因子",
    "训练值",
    "TP",
    "萝卜",
    "宝石",
    "金币",
    "马尼",
    "玛尼",
    "技能",
    "闹钟",
    "能量饮料",
    "回复饮料",
    "活力饮料",
    "回复药",
    "体力药",
];

pub(super) fn contains(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

#[derive(Default)]
pub(crate) struct ModalText {
    pub manual_lines: usize,
    pub resume: bool,
    pub question: bool,
    pub protected: bool,
    pub item_settlement: bool,
    pub modal_choice: bool,
    pub choice: bool,
}

impl ModalText {
    pub fn read(boxes: &[OcrTextBox]) -> Self {
        let mut flags = Self::default();
        let club = boxes.iter().find(|b| b.confident_text(0.90) == Some("所属社团")).map(|b| b.rect_px);
        for b in boxes {
            // Players name their clubs. The name beside this label is not game wording.
            if club.is_some_and(|c| b.rect_px.x >= c.x + c.width
                && (b.rect_px.y + b.rect_px.height / 2).abs_diff(c.y + c.height / 2) <= c.height / 2)
            {
                continue;
            }
            let text = b.text.split_whitespace().collect::<String>().to_ascii_uppercase();
            // The running event's name is on every career page and names no cost.
            if matches!(text.trim_end_matches(['！', '!']), "训练员技能考试" | "训练员技能考试挑战中") {
                continue;
            }
            // A rest costs its turn, which is not a payment. The mark before it can be read as "①".
            let text = text.replace("消耗回合", "");
            if contains(&text, DESTRUCTIVE) || contains(&text, BORROW) || text.contains(MODE) {
                flags.manual_lines += 1;
            }
            flags.resume |= matches!(text.as_str(), "继续养成" | "养成中断");
            // A bare lone ASCII '?' at sub-0.55 OCR confidence is icon noise on reward grids;
            // real question words, full-width '？', compound '?'-text, or >=0.55 '?' still veto.
            flags.question |= contains(&text, QUESTION_WORDS)
                || (text.contains('?') && (text != "?" || b.confidence >= 0.55));
            let debit = contains(&text, DEBIT);
            flags.protected |= debit || contains(&text, ITEMS);
            let modal_choice = debit
                || contains(
                    &text,
                    &["选择", "取消", "否", "限时特卖", "开始养成", "当前技能点数", "主页面"],
                );
            flags.modal_choice |= modal_choice;
            flags.choice |= modal_choice || text.contains("重新挑战");
        }
        // Item names can be receipts. Even weak debit or choice evidence still vetoes.
        if flags.protected && !flags.choice && !flags.question && flags.manual_lines == 0
            && !flags.resume && is_settlement_title_present(boxes)
        {
            flags.item_settlement = true;
            flags.protected = false;
        }
        flags
    }
}

pub fn has_protected_modal_text(boxes: &[OcrTextBox]) -> bool {
    let flags = ModalText::read(boxes);
    flags.manual_lines != 0 || flags.protected || flags.question || is_takeover_or_auth_modal(boxes)
        || any_contains(boxes, 0.90, &[CONFLICT_TITLE])
}

/// PrepFlow owns the pending guest, slot and allowance. This predicate never grants a tap.
pub fn is_borrow_confirm_modal(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, BORROW)
}

pub fn is_career_mode_select(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, &[MODE])
}

pub fn is_auto_select_legacy_modal(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, &["自动选择确认", "确认自动选择"])
        && any_contains(boxes, 0.85, &["继承优俊少女"])
}

pub fn is_limited_shop_notice(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, &["限时特卖"])
}

pub fn is_date_change_notice(boxes: &[OcrTextBox]) -> bool {
    any_contains(boxes, 0.85, &["日期变更", "日期变化"])
}

/// Only observed login-conflict wording is known. No retry or title button is required.
pub fn is_takeover_or_auth_modal(boxes: &[OcrTextBox]) -> bool {
    is_account_takeover_text(boxes, 0.90)
}

pub fn is_account_takeover_text(boxes: &[OcrTextBox], min_confidence: f32) -> bool {
    (0.0..=1.0).contains(&min_confidence) &&
    boxes.iter().filter_map(|b| b.confident_text(min_confidence)).any(|text| {
        contains(
            &text.to_ascii_lowercase(),
            &[
                "其他设备",
                "异地登录",
                "另一台设备",
                "别处登录",
                "重复登录",
                "其他终端",
                "another device",
                "他の端末",
            ],
        )
    })
}

/// The one button of the recorded login conflict. It only leads to the title page.
pub fn login_conflict_exit(boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let mut exits = boxes.iter().filter(|b| matches!(
        b.confident_text(0.90).map(str::trim), Some("返回标题页面" | "返回标题界面" | "返回标题")
    ));
    let rect = exits.next().filter(|_| exits.next().is_none() && is_account_takeover_text(boxes, 0.90))?.rect_px;
    Some(((rect.x + rect.width / 2) as i32, (rect.y + rect.height / 2) as i32))
}

pub enum SystemNotice {
    Auth,
    /// Only the player can settle it. The tag says what it is.
    Held(u16),
    Maintenance,
    Disconnected,
    Loading,
}

/// Every reader of these notices asks here, so the order is the same for all.
/// The news may write about maintenance, a new version or a lost connection.
pub fn system_notice(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<SystemNotice> {
    if is_takeover_or_auth_modal(boxes) {
        return Some(SystemNotice::Auth);
    }
    if super::notice::news_page(frame, mapper, boxes).is_some() {
        return None;
    }
    let has = |words: &[&str]| any_contains(boxes, 0.85, words);
    let titled = |title: &str| boxes.iter().any(|b| b.confident_text(0.90).is_some_and(|t| t.trim() == title));
    if any_contains(boxes, 0.90, &[CONFLICT_TITLE]) && !has(&[LOST_LINE]) {
        return Some(SystemNotice::Held(CONFLICT_HOLD_TAG));
    }
    if titled("继承错误") && has(&["无法借用"]) {
        return Some(SystemNotice::Held(PARENT_GONE_TAG));
    }
    if titled("养成数据删除确认") && has(&["养成功能维护前的养成数据"]) {
        return Some(SystemNotice::Held(SAVE_VOID_TAG));
    }
    if !any_contains(boxes, 0.80, &["重新获得因子", "当前技能点数", "训练", "赛事一览"]) {
        if has(&["版本更新", "请前往商店更新", "有新版本"]) {
            return Some(SystemNotice::Held(CLIENT_UPDATE_TAG));
        }
        if has(&["维护中", "服务器维护", "定期维护", "正在维护", "数据更新中"]) {
            return Some(SystemNotice::Maintenance);
        }
    }
    // The title 数据更新 alone would be too general.
    if has(&["通信错误", "连接错误", "网络错误", "连线错误", "连接已断开", "连接中断", "通信中断", "下载中断", LOST_LINE])
        || has(&["数据更新"]) && has(&["检测到新的数据"])
    {
        return Some(SystemNotice::Disconnected);
    }
    (has(&["连接中", "通信中", "Loading"]) || has(super::notice::DOWNLOADING)).then_some(SystemNotice::Loading)
}

/// The one button that leads back to the title page.
fn title_exit(frame: &Frame, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let exit = unique_label(boxes, 0.90, |b, t| {
        let r = b.rect_px;
        // The short form is known from the page layout only.
        r.y + r.height / 2 >= frame.height / 2 && matches!(t, "返回标题" | "返回标题页面" | "返回")
            && (is_green_button(frame, r) || is_white_button(frame, r))
    })?;
    Some(box_center_i32(exit.rect_px))
}

impl SystemNotice {
    pub fn hit(self, frame: &Frame, boxes: &[OcrTextBox]) -> Option<Hit> {
        match self {
            Self::Auth => Some(Hit::Maintenance { tag: AUTH_HOLD_TAG }),
            Self::Held(tag) => Some(Hit::Maintenance { tag }),
            Self::Maintenance => Some(
                match title_exit(frame, boxes).filter(|_| any_contains(boxes, 0.90, &["服务器维护中"])) {
                    Some(tap) => Hit::ConnectionError { tap, tag: SERVER_DOWN_TAG },
                    None => Hit::Maintenance { tag: MAINTENANCE_TAG },
                },
            ),
            Self::Loading => Some(Hit::Loading),
            Self::Disconnected => {
                if !boxes.iter().any(|b| b.confident_text(0.90) == Some("重试")) {
                    return Some(Hit::ConnectionError { tap: title_exit(frame, boxes)?, tag: 7 });
                }
                let retry = unique_label(boxes, 0.90, |b, t| {
                    let r = b.rect_px;
                    t == "重试" && r.y + r.height / 2 >= frame.height / 2
                        && r.x + r.width / 2 > frame.width * 45 / 100 && is_green_button(frame, r)
                })?;
                Some(Hit::ConnectionError { tap: box_center_i32(retry.rect_px), tag: 6 })
            }
        }
    }
}

/// Look beside a right-half affirmative control even if OCR missed the negative label.
/// A centered single button (~50% width) cannot sit beside a left cancel pill,
/// and a uniform light panel has no distinct white button edge.
pub fn has_left_white_pill(frame: &Frame, mapper: &ViewportMapper, action: StageRect) -> bool {
    let stage = mapper.stage;
    let cx = action.x.saturating_add(action.width / 2);
    if cx < stage.x.saturating_add(stage.width * 56 / 100) {
        return false;
    }
    white_pill(frame, mapper, action, 15, stage.height / 18)
}

/// The story receipt interrupts the trip Home after a career. Dismissing it
/// continues that trip without starting another career-return transaction.
pub(crate) fn story_home(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox]) -> Option<(i32, i32)> {
    let centered = |labels: &[&str], top, bottom| {
        let region = crate::AnchoredRegion {
            corners: [0.44, top, 0.56, bottom], zone: uma_core::AnchorZone::Center,
        }.pixels(mapper)?;
        unique_label(boxes, 0.90, |_, t| labels.contains(&t)).filter(|b| b.centered_in(region))
    };
    let title = centered(&["解锁角色剧情"], 0.29, 0.35)?;
    if !is_green_button(frame, title.rect_px) { return None; }
    centered(&["角色剧情已解锁", "现可解锁角色剧情"], 0.53, 0.59)?;
    let home = centered(&["前往主页"], 0.62, 0.69)?;
    let row = crate::AnchoredRegion {
        corners: [0.06, 0.62, 0.94, 0.69], zone: uma_core::AnchorZone::Center,
    }.pixels(mapper)?;
    if boxes.iter().filter(|b| b.centered_in(row) && !b.text.trim().is_empty()).count() != 1 {
        return None;
    }
    // The panel itself ends just below the button. Its shadow is not a button edge.
    white_pill(frame, mapper, home.rect_px, 40, mapper.stage.width / 14).then(|| box_center_i32(home.rect_px))
}

/// Sample a fifth of the page width inside the button at the label's height.
fn white_pill(frame: &Frame, mapper: &ViewportMapper, action: StageRect, left_percent: u32, radius: u32) -> bool {
    let stage = mapper.stage;
    let cy = action.y.saturating_add(action.height / 2);
    let half = (stage.height / 80).max(1);
    let band = StageRect {
        x: stage.x + stage.width * left_percent / 100,
        y: cy.saturating_sub(half),
        width: (stage.width * 20 / 100).max(1),
        height: half * 2,
    };
    if !is_white_button(frame, band) {
        return false;
    }
    // Check the edge as well as the fill: on light panels only a thin dark outline
    // may survive. Use the brightest inner row so dark lettering cannot hide it.
    let radius = radius.max(1);
    let y = cy.saturating_sub(radius);
    let Some(crop) =
        Crop::new(frame, StageRect { y, height: (cy + radius).min(frame.height).saturating_sub(y), ..band })
    else {
        return true;
    };
    let mut fill = 0.0_f32;
    let mut edge = 255.0_f32;
    for row in 0..crop.rect().height {
        let value = (0..16)
            .map(|i| {
                let [r, g, b] = crop.rgb((2 * i + 1) * band.width / 32, row);
                r.min(g).min(b)
            })
            .sum::<f32>()
            / 16.0;
        if (y + row).abs_diff(cy) <= half {
            fill = fill.max(value);
        } else {
            edge = edge.min(value);
        }
    }
    fill - edge >= 10.0
}

/// Login rewards have a centered two-line receipt above the calendar. In the
/// anniversary animation, the white background extends behind the skip icon.
pub(super) fn login_receipt(
    frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox],
) -> Option<Hit> {
    let item = login_reward_line(frame, boxes)?;
    // A reward can have a question mark in its name, such as [Balliamo?].
    let names = item.y..item.y + item.height * 5;
    let others: Vec<_> = boxes.iter().filter(|b| !names.contains(&b.rect_px.y)).cloned().collect();
    let text = ModalText::read(&others);
    if text.question || text.choice || boxes.iter().any(|b| {
        contains(&b.text, &["确定", "关闭", "前往", "领取", "同意"])
    }) {
        return None;
    }
    if boxes.iter().any(|b| b.rect_px.y > item.y && is_green_button(frame, b.rect_px)) {
        return None;
    }
    Some(Hit::SafeDismiss { tap: crate::chrome::skip_icon(frame, mapper)?, tag: super::LOGIN_RECEIPT_TAG })
}

/// The reward changes every day, so its line is known by its place under the heading.
pub(super) fn login_reward_line(frame: &Frame, boxes: &[OcrTextBox]) -> Option<StageRect> {
    let centered = |b: &OcrTextBox| {
        let r = b.rect_px;
        (r.x + r.width / 2).abs_diff(frame.width / 2) <= frame.width / 24
    };
    let header = unique_label(boxes, 0.95, |b, s| s == "获得了" && centered(b))?.rect_px;
    if !(frame.height / 2..frame.height * 7 / 10).contains(&header.y) {
        return None;
    }
    let under = header.y + header.height / 2..=header.y + header.height * 3 / 2;
    unique_label(boxes, 0.95, |b, s| !s.is_empty() && centered(b) && under.contains(&b.rect_px.y)).map(|b| b.rect_px)
}

/// The heading must stand alone. Even weak evidence of a second green action is ambiguous.
pub(super) fn is_reward_summary(
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
    advance: &OcrTextBox,
    item_settlement: bool,
) -> bool {
    let title = crate::AnchoredRegion { corners: [0.20, 0.0, 0.80, 0.35], zone: uma_core::AnchorZone::Top };
    title.pixels(mapper).is_some_and(|region| {
        unique_label(boxes, 0.90, |b, t| {
            (b.centered_in(region) || t == EXAM_SCORE)
                && ((item_settlement && SETTLEMENT_TITLES.contains(&t))
                    || (advance.text.trim() == "下一步" && t == "获得奖励"))
        }).is_some()
    })
        && !boxes.iter().any(|b| {
            !std::ptr::eq(b, advance)
                && b.rect_px.y + b.rect_px.height / 2 >= frame.height / 2
                && is_green_button(frame, b.rect_px)
        })
}
