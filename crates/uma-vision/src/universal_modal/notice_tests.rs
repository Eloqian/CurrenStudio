//! Words and places as recorded on the Chinese client on 2026-12-23, unless a case says otherwise.
use super::*;
use crate::structural_screen::{classify_modal_ocr, classify_structural_modal_ocr};
use crate::universal_modal::{
    AUTH_HOLD_TAG, CLIENT_UPDATE_TAG, CONFLICT_HOLD_TAG, MAINTENANCE_TAG, PARENT_GONE_TAG, SAVE_VOID_TAG, SERVER_DOWN_TAG,
    classify_universal_screen, system_notice,
};
use crate::UniversalScreenHit as Hit;
use uma_core::{PixelFormat, StageRect};

const GREEN: [u8; 4] = [110, 200, 20, 255];
const WHITE: [u8; 4] = [250, 250, 250, 255];

fn page(paints: &[([f64; 4], [u8; 4])]) -> (Frame, ViewportMapper) {
    let mut bytes = [90, 90, 90, 255].repeat(720 * 1280);
    for ([x0, y0, x1, y1], color) in paints {
        for y in (y0 * 1280.) as usize..(y1 * 1280.) as usize {
            for x in (x0 * 720.) as usize..(x1 * 720.) as usize {
                bytes[4 * (y * 720 + x)..][..4].copy_from_slice(color);
            }
        }
    }
    let frame = Frame {
        frame_id: 1, width: 720, height: 1280, captured_at_ms: 0, format: PixelFormat::Rgba8, bytes: bytes.into(),
    };
    (frame, ViewportMapper::from_size(720, 1280).unwrap())
}

fn read(text: &str, [x0, y0, x1, y1]: [f64; 4]) -> OcrTextBox {
    let (x, y) = ((x0 * 720.) as u32, (y0 * 1280.) as u32);
    OcrTextBox {
        text: text.into(), confidence: 0.99,
        rect_px: StageRect { x, y, width: (x1 * 720.) as u32 - x, height: (y1 * 1280.) as u32 - y },
    }
}

fn everywhere(frame: &Frame, mapper: &ViewportMapper, boxes: &[OcrTextBox], expected: Option<Hit>) {
    for classify in [classify_universal_screen, classify_structural_modal_ocr, classify_modal_ocr] {
        assert_eq!(classify(frame, mapper, boxes), expected, "{boxes:?}");
    }
}

#[test]
fn news_about_maintenance_is_closed_and_the_maintenance_dialog_is_not() {
    let panel = [
        ([0.012, 0.025, 0.988, 0.073], GREEN), ([0.012, 0.073, 0.988, 0.976], WHITE),
        // The green bar of a paragraph, scrolled down to the end of the text.
        ([0.057, 0.845, 0.94, 0.865], GREEN),
    ];
    let (frame, mapper) = page(&panel);
    let article = [
        read("公告", [0.4514, 0.0352, 0.5500, 0.0680]),
        read("我们将于2026年12月23日进行预计8小时的版本更新维护，", [0.0792, 0.2539, 0.8778, 0.2750]),
        read("【维护内容】", [0.0806, 0.845, 0.2403, 0.865]),
        read("返回", [0.4444, 0.9117, 0.5556, 0.9375]),
    ];
    let close = Some(Hit::SafeDismiss { tap: (359, 1183), tag: NEWS_TAG });
    everywhere(&frame, &mapper, &article, close);
    // Headlines and sentences are free text. These are examples, not recordings.
    for words in ["服务器维护中断的补偿", "定期维护", "网络错误的说明", "正在下载", "重置次数的调整", "是否"] {
        let mut boxes = article.clone();
        boxes[1].text = words.into();
        everywhere(&frame, &mapper, &boxes, close);
        assert!(system_notice(&frame, &mapper, &boxes).is_none(), "{words}");
    }
    let mut conflict = article.clone();
    conflict[1].text = "已在其他设备登录".into();
    everywhere(&frame, &mapper, &conflict, Some(Hit::Maintenance { tag: AUTH_HOLD_TAG }));
    // A green button next to the exit asks something.
    let mut asks = panel.to_vec();
    asks.push(([0.60, 0.894, 0.95, 0.953], GREEN));
    let (frame, mapper) = page(&asks);
    let mut boxes = article.to_vec();
    boxes.push(read("前往", [0.70, 0.9117, 0.80, 0.9375]));
    assert!(news_page(&frame, &mapper, &boxes).is_none());

    let (frame, mapper) = page(&[
        ([0.012, 0.297, 0.988, 0.345], GREEN), ([0.012, 0.345, 0.988, 0.705], WHITE),
    ]);
    let down = [
        read("维护中", [0.4306, 0.3094, 0.5681, 0.3383]),
        read("服务器维护中，请您耐心等待。", [0.2667, 0.4773, 0.7264, 0.5008]),
        read("维护详情请查阅官方公告。", [0.2986, 0.5023, 0.6903, 0.5258]),
        read("返回标题页面", [0.3778, 0.6406, 0.6222, 0.6656]),
    ];
    everywhere(&frame, &mapper, &down, Some(Hit::ConnectionError { tap: (359, 835), tag: SERVER_DOWN_TAG }));
    // Without the button, or for one feature only, there is nothing to press.
    everywhere(&frame, &mapper, &down[..3], Some(Hit::Maintenance { tag: MAINTENANCE_TAG }));
    let mut feature = down.clone();
    (feature[0].text, feature[1].text) = ("功能维护".into(), "此功能维护中".into());
    everywhere(&frame, &mapper, &feature, Some(Hit::Maintenance { tag: MAINTENANCE_TAG }));
    // A newer client comes from the store, whatever else the dialog says.
    let mut update = down.clone();
    update[0].text = "应用程序版本更新".into();
    everywhere(&frame, &mapper, &update, Some(Hit::Maintenance { tag: CLIENT_UPDATE_TAG }));
}

/// Titles and texts from the client's own table. Only 218 was seen, and it gives the places.
fn client_dialog(title: &str, text: &[&str]) -> (Frame, ViewportMapper, Vec<OcrTextBox>) {
    let (frame, mapper) = page(&[
        ([0.012, 0.297, 0.988, 0.345], GREEN), ([0.012, 0.345, 0.988, 0.705], WHITE),
    ]);
    let mut boxes = vec![read(title, [0.38, 0.3094, 0.62, 0.3383]), read("返回标题页面", [0.3778, 0.6406, 0.6222, 0.6656])];
    boxes.extend(text.iter().zip([0.4773, 0.5023, 0.5273]).map(|(line, y)| read(line, [0.25, y, 0.75, y + 0.0235])));
    (frame, mapper, boxes)
}

#[test]
fn the_text_and_not_the_title_tells_a_lost_line_from_another_login() {
    const TITLE: &str = "连接冲突错误";
    let back = Some(Hit::ConnectionError { tap: (359, 835), tag: 7 });
    let (frame, mapper, lost) = client_dialog(TITLE, &["即将返回标题界面", "请在网络环境稳定后重试"]);
    everywhere(&frame, &mapper, &lost, back);
    let (_, _, login) = client_dialog(TITLE, &["已在其他设备登录，即将返回标题界面"]);
    everywhere(&frame, &mapper, &login, Some(Hit::Maintenance { tag: AUTH_HOLD_TAG }));
    // The text was read, but not well enough.
    for mut unread in [lost, login] {
        unread.iter_mut().skip(2).for_each(|b| b.confidence = 0.6);
        everywhere(&frame, &mapper, &unread, Some(Hit::Maintenance { tag: CONFLICT_HOLD_TAG }));
    }
}

#[test]
fn new_data_leads_back_to_the_title() {
    let (frame, mapper, boxes) = client_dialog("数据更新", &["检测到新的数据", "即将返回标题页面"]);
    everywhere(&frame, &mapper, &boxes, Some(Hit::ConnectionError { tap: (359, 835), tag: 7 }));
    let (_, _, other) = client_dialog("数据更新", &["养成数据"]);
    assert!(system_notice(&frame, &mapper, &other).is_none());
}

#[test]
fn a_parent_that_is_gone_and_a_void_save_are_held_by_title_and_text() {
    for (title, text, tag) in [
        ("继承错误", &["因出借继承优俊少女的训练员已更换优俊少女代表，", "无法借用", "即将返回标题页面"][..], PARENT_GONE_TAG),
        ("继承错误", &["未关注此训练员", "无法借用继承优俊少女", "即将返回标题页面"], PARENT_GONE_TAG),
        ("养成数据删除确认", &["养成功能维护前的养成数据", "无法继续使用", "请删除该养成数据"], SAVE_VOID_TAG),
    ] {
        let (frame, mapper, mut boxes) = client_dialog(title, text);
        everywhere(&frame, &mapper, &boxes, Some(Hit::Maintenance { tag }));
        // The player can ask for a deletion as well, and other errors share the title.
        boxes.truncate(2);
        assert!(system_notice(&frame, &mapper, &boxes).is_none(), "{title}");
    }
}

#[test]
fn only_the_named_renewal_notices_offer_a_safe_cancel() {
    // The two 30 December captures, with the positions normalized to the viewport.
    let header = ([0.012, 0.297, 0.988, 0.345], GREEN);
    let left = ([0.08, 0.62, 0.48, 0.685], WHITE);
    let right = ([0.52, 0.62, 0.92, 0.685], GREEN);
    let (frame, mapper) = page(&[header, left, right]);
    for (title, buy) in [("优俊月享", "购买"), ("每日能量礼包", "购买礼包")] {
        let boxes = [
            read(title, [0.37, 0.31, 0.63, 0.34]),
            read("现可购入", [0.43, 0.53, 0.57, 0.55]),
            read("取消", [0.2250, 0.6383, 0.3361, 0.6687]),
            read(buy, [0.64, 0.6383, 0.80, 0.6687]),
        ];
        let cancel = Some(Hit::SafeDismiss { tap: (201, 836), tag: PASS_NOTICE_TAG });
        everywhere(&frame, &mapper, &boxes, cancel);
        for (i, other) in [(0, "购买确认"), (1, "是否购买"), (2, "确定"), (3, "支付")] {
            let mut unknown = boxes.clone();
            unknown[i].text = other.into();
            assert_eq!(renewal_notice(&frame, &mapper, &unknown), None);
            let mut faint = boxes.clone();
            faint[i].confidence = 0.6;
            assert_eq!(renewal_notice(&frame, &mapper, &faint), None);
        }
        let mut mismatch = boxes.clone();
        mismatch[3].text = if buy == "购买" { "购买礼包" } else { "购买" }.into();
        assert_eq!(renewal_notice(&frame, &mapper, &mismatch), None);
        let (swapped, _) = page(&[header, (left.0, GREEN), (right.0, WHITE)]);
        everywhere(&swapped, &mapper, &boxes, None);
        let mut offset = boxes.clone();
        offset[0].rect_px.x = 5;
        everywhere(&frame, &mapper, &offset, None);
        let mut same_side = boxes.clone();
        same_side[2].rect_px.x = 370;
        let (side, _) = page(&[header, ([0.50, 0.62, 0.65, 0.685], WHITE), ([0.65, 0.62, 0.92, 0.685], GREEN)]);
        assert_eq!(renewal_notice(&side, &mapper, &same_side), None);
        for text in ["支付", "购买礼包", "确定"] {
            let mut conflict = boxes.to_vec();
            conflict.push(read(text, [0.82, 0.64, 0.89, 0.67]));
            everywhere(&frame, &mapper, &conflict, None);
        }
        for text in ["购买确认", "是否删除养成记录", "放弃养成"] {
            let mut conflict = boxes.to_vec();
            conflict.push(read(text, [0.34, 0.39, 0.66, 0.42]));
            everywhere(&frame, &mapper, &conflict, None);
        }
        let mut repeated = boxes.to_vec();
        repeated.push(boxes[2].clone());
        assert_eq!(renewal_notice(&frame, &mapper, &repeated), None);
    }
}

#[test]
fn the_notice_of_the_training_pass_is_closed_and_its_shop_is_not_opened() {
    // The words are known, the places are assumed.
    let (left, right) = (([0.08, 0.62, 0.48, 0.685], WHITE), ([0.52, 0.62, 0.92, 0.685], GREEN));
    let boxes = vec![
        read("训练通行证", [0.38, 0.3094, 0.62, 0.3383]), read("统计期间即将重置", [0.30, 0.40, 0.70, 0.4235]),
        read("现在可以购买高级通行证", [0.25, 0.45, 0.75, 0.4735]),
        read("关闭", [0.2250, 0.6383, 0.3361, 0.6687]), read("前往训练通行证", [0.60, 0.6383, 0.84, 0.6687]),
    ];
    let (frame, mapper) = page(&[left, right]);
    everywhere(&frame, &mapper, &boxes, Some(Hit::SafeDismiss { tap: (201, 836), tag: PASS_NOTICE_TAG }));
    for missing in [3, 4] {
        let mut boxes = boxes.clone();
        boxes.remove(missing);
        everywhere(&frame, &mapper, &boxes, None);
    }
    for owned in ["购买因子通行证", "前往", "前往赛事", "前往养成"] {
        let mut boxes = boxes.clone();
        boxes[4].text = owned.into();
        assert_ne!(classify_modal_ocr(&frame, &mapper, &boxes), Some(Hit::SafeDismiss { tap: (201, 836), tag: PASS_NOTICE_TAG }), "{owned}");
    }
    // Seen on the main page on 28 December. It asks nothing and names an exchange.
    let points = [
        read("兑换积分到期通知", [0.325, 0.3094, 0.677, 0.3383]), read("“3周年庆典 协助卡招募”中", [0.290, 0.430, 0.718, 0.453]),
        read("您持有至少200协助卡兑换积分", [0.264, 0.456, 0.733, 0.479]),
        read("招募开放期间结束后，兑换积分会转换为三叶草", [0.194, 0.575, 0.805, 0.594]), read("无法再兑换协助卡", [0.383, 0.596, 0.616, 0.614]),
        read("关闭", [0.2250, 0.6383, 0.3361, 0.6687]), read("前往招募", [0.6400, 0.6383, 0.8000, 0.6687]),
    ];
    everywhere(&frame, &mapper, &points, Some(Hit::SafeDismiss { tap: (201, 836), tag: PASS_NOTICE_TAG }));
    let (both_green, mapper) = page(&[(left.0, GREEN), right]);
    everywhere(&both_green, &mapper, &boxes, None);
}

#[test]
fn a_download_is_accepted_however_it_is_worded_and_never_for_a_price() {
    let panel = [
        ([0.012, 0.345, 0.988, 0.705], WHITE), ([0.52, 0.62, 0.92, 0.685], GREEN),
    ];
    let (frame, mapper) = page(&panel);
    let mut boxes = vec![
        read("数据下载", [0.4069, 0.3094, 0.5931, 0.3391]),
        read("下载附加数据", [0.4014, 0.4766, 0.6042, 0.4992]),
        read("(5.00GB)", [0.4069, 0.5023, 0.5931, 0.5258]),
        read("取消", [0.2250, 0.6383, 0.3361, 0.6687]),
        read("确定", [0.6625, 0.6367, 0.7778, 0.6695]),
    ];
    let accept = Some(Hit::SafeAdvance { tap: (518, 835), tag: DOWNLOAD_TAG });
    // Only the first wording is recorded.
    for words in ["下载附加数据", "需要下载追加数据，是否下载？", "将消耗数据流量，确认下载吗？"] {
        boxes[1].text = words.into();
        assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), accept, "{words}");
    }
    for price in ["消耗30TP", "支付6元", "需要10个萝卜", "购买后下载", "使用宝石"] {
        boxes[1].text = price.into();
        assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), None, "{price}");
    }
    boxes[1].text = "下载附加数据".into();
    // The page behind names the TP above the dialog.
    boxes.push(read("TP", [0.30, 0.03, 0.36, 0.05]));
    assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), accept);
    boxes.pop();
    let (two, mapper) = page(&[panel[0], panel[1], ([0.08, 0.62, 0.48, 0.685], GREEN)]);
    assert_eq!(classify_modal_ocr(&two, &mapper, &boxes), None);
}

#[test]
fn a_notice_that_asks_something_is_nobodys_to_answer() {
    let (frame, mapper) = page(&[([0.52, 0.62, 0.92, 0.685], GREEN)]);
    for title in ["今后不再提示", "剩余借用次数"] {
        let mut boxes = vec![read(title, [0.31, 0.45, 0.70, 0.49]), read("确定", [0.6625, 0.6367, 0.7778, 0.6695])];
        assert!(matches!(classify_modal_ocr(&frame, &mapper, &boxes), Some(Hit::SafeAdvance { .. })), "{title}");
        boxes.push(read("是否继续？", [0.30, 0.37, 0.70, 0.41]));
        assert_eq!(classify_modal_ocr(&frame, &mapper, &boxes), None, "{title}");
    }
}

#[test]
fn the_counter_is_read_from_the_line_that_names_the_download() {
    let (frame, mapper) = page(&[]);
    let line = |shown: &str, y: f64| [
        read(shown, [0.8097, y, 0.9597, y + 0.027]),
        read("正在下载数据", [0.0444, 0.8430, 0.2486, 0.8664]),
        read("网络状态不好的话，可能会花费一些时间。", [0.2514, 0.8914, 0.7514, 0.9156]),
    ];
    assert_eq!(classify_modal_ocr(&frame, &mapper, &line("7.21%", 0.8422)), Some(Hit::Loading));
    for (shown, expected) in [
        ("7.21%", Some(721)), ("80.41%", Some(8041)), ("100%", Some(10_000)), ("9.5%", Some(950)),
        ("100.01%", None), ("7.21", None), ("7.2l%", None), ("%", None), ("7.213%", None),
    ] {
        assert_eq!(download_progress(&line(shown, 0.8422)), expected, "{shown}");
    }
    assert_eq!(download_progress(&line("7.21%", 0.70)), None);
    // The title page starts the game with a counter of its own.
    let mut boot = line("7.21%", 0.8422);
    boot[1].text = "正在启动游戏".into();
    assert_eq!(download_progress(&boot), None);
    assert_eq!(classify_modal_ocr(&frame, &mapper, &boot), None);
}
