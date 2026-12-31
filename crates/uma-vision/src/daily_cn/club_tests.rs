use super::super::test_page::Page;

const GREEN: [u8; 3] = [130, 210, 30];

fn hall() -> Page {
    let mut page = Page::blank();
    page.read("社团", [632, 42, 45, 26], 0.99);
    page.read("请输入信息", [243, 1080, 110, 28], 0.99);
    page
}

/// A member's request whose button is at `y`.
fn request(page: &mut Page, y: u32, button: &str, given: &str, sender: &str) {
    request_for(page, "长距离跑鞋", y, button, given, sender);
}

fn request_for(page: &mut Page, item: &str, y: u32, button: &str, given: &str, sender: &str) {
    page.read(item, [273, y - 52, 24 * item.chars().count() as u32, 26], 0.99);
    page.read(button, [579, y - 16, 68, 33], 0.99);
    page.read(given, [276, y - 2, 103, 29], 0.99);
    page.read(sender, [155, y + 42, 187, 27], 0.99);
}

#[test]
fn a_request_is_read_with_its_member_but_not_the_message_age() {
    for sender in ["测试零三57分前", "测试零三2小时前"] {
        let mut page = hall();
        request(&mut page, 800, "捐赠", "已捐赠0个", sender);
        page.with(|p| {
            let rows = p.shoe_requests();
            let [Some(row)] = rows.as_slice() else { panic!("one readable row") };
            assert_eq!((row.shoe, row.member.as_str(), row.given), (4, "测试零三", 0));
        });
    }
}

#[test]
fn a_half_read_request_is_reported_and_a_served_one_is_not() {
    let mut page = hall();
    request(&mut page, 800, "捐赠", "已捐", "测试零三57分前");
    request(&mut page, 900, "已捐赠", "已捐赠2个", "测试员甲乙24分前");
    page.with(|p| assert!(matches!(p.shoe_requests().as_slice(), [None])));
}

#[test]
fn a_pennant_is_no_shoe_request_but_a_misread_shoe_stays_unread() {
    for pennant in ["全国初级优俊优胜锦旗", "全国育成杯女士经典赛优胜锦旗"] {
        let mut page = hall();
        request_for(&mut page, pennant, 750, "捐赠", "已捐赠0个", "测试零三57分前");
        page.with(|p| assert!(p.shoe_requests().is_empty()));
        request(&mut page, 940, "捐赠", "已捐赠0个", "测试员甲乙24分前");
        page.with(|p| {
            let rows = p.shoe_requests();
            let [Some(row)] = rows.as_slice() else { panic!("the shoe request alone") };
            assert_eq!((row.shoe, row.member.as_str()), (4, "测试员甲乙"));
        });
    }
    for unknown in ["短距高跑鞋", "未知道具"] {
        let mut page = hall();
        request_for(&mut page, unknown, 800, "捐赠", "已捐赠0个", "锦旗爱好者57分前");
        page.with(|p| assert!(matches!(p.shoe_requests().as_slice(), [None]), "{unknown}"));
    }
}

#[test]
fn a_refused_request_is_known_by_all_its_texts() {
    let texts = [
        ("道具捐赠请求", [260, 362, 190, 36]),
        ("距离上次请求未满8小时", [149, 523, 391, 38]),
        ("无法发送请求", [211, 600, 221, 40]),
        ("确定", [320, 816, 82, 39]),
    ];
    let notice = |missing: Option<usize>| {
        let mut page = Page::blank();
        for (i, (text, at)) in texts.into_iter().enumerate() {
            if missing != Some(i) {
                page.read(text, at, 0.99);
            }
        }
        page.with(|p| (p.shoe_request_refused(), p.club_dialog()))
    };
    assert_eq!(notice(None), (Some((361, 835)), true));
    for missing in 0..texts.len() {
        assert_eq!(notice(Some(missing)), (None, false), "{missing}");
    }
}

#[test]
fn a_donation_needs_its_green_button() {
    let dialog = |green: bool| {
        let mut page = Page::blank();
        if green {
            page.paint([450, 885, 280, 70], GREEN);
        }
        page.read("捐赠确认", [295, 312, 130, 38], 0.99);
        page.read("长距离跑鞋", [161, 449, 124, 29], 0.99);
        page.read("持有数", [295, 768, 64, 24], 0.99);
        page.read("27,296", [385, 766, 84, 28], 0.99);
        page.read("取消", [162, 902, 80, 36], 0.99);
        page.read("捐赠", [480, 902, 80, 36], 0.99);
        page.with(|p| p.shoe_donation().map(|d| (d.shoe, d.held, d.confirm, d.cancel)))
    };
    assert_eq!(dialog(true), Some((4, 27_296, (520, 920), (202, 920))));
    assert_eq!(dialog(false), None);
}

#[test]
fn the_request_list_and_the_open_request_share_a_title_only() {
    let titled = || {
        let mut page = Page::blank();
        page.read("道具捐赠请求", [263, 48, 195, 36], 0.99);
        page
    };
    let mut list = titled();
    list.read("短距离跑鞋", [160, 193, 124, 32], 0.99);
    list.read("长距离跑鞋", [160, 622, 124, 29], 0.99);
    list.read("请选择需求道具", [281, 1095, 159, 30], 0.99);
    list.with(|p| {
        assert_eq!(p.requestable_shoes(), Some(vec![(1, (222, 209)), (4, (222, 636))]));
        assert_eq!(p.open_shoe_request(), None);
    });
    for (item, shoe) in [("长距离跑鞋", Some(4)), ("东京英里赛优胜锦旗", None)] {
        let mut open = titled();
        open.read("当前道具捐赠请求状况", [241, 124, 241, 27], 0.99);
        open.read(item, [162, 175, 122, 26], 0.99);
        open.read("关闭", [319, 1164, 83, 39], 0.99);
        open.with(|p| {
            assert_eq!(p.requestable_shoes(), None);
            assert_eq!(p.open_shoe_request(), Some((shoe, (360, 1183))));
            assert_eq!(p.ended_shoe_request(), None);
            assert!(p.club_dialog());
        });
    }
    for notice in ["规定时间已到，道具捐赠请求结束", "捐赠已达上限，道具捐赠请求结束"] {
        let mut ended = titled();
        ended.read("长距离跑鞋", [162, 175, 122, 26], 0.99);
        ended.read(notice, [180, 1092, 363, 27], 0.99);
        ended.read("关闭", [319, 1164, 82, 39], 0.99);
        ended.with(|p| {
            assert_eq!((p.requestable_shoes(), p.open_shoe_request()), (None, None));
            assert_eq!(p.ended_shoe_request(), Some((360, 1183)));
            assert!(p.club_dialog());
        });
    }
}

#[test]
fn posting_needs_the_whole_confirmation() {
    let dialog = |sentence: &str| {
        let mut page = Page::blank();
        page.paint([380, 795, 280, 75], GREEN);
        page.read("请求确认", [295, 396, 130, 38], 0.99);
        page.read("长距离跑鞋", [161, 490, 124, 29], 0.99);
        page.read(sentence, [216, 664, 279, 27], 0.99);
        page.read("取消", [162, 818, 80, 36], 0.99);
        page.read("确定", [478, 816, 82, 39], 0.99);
        page.with(|p| p.shoe_request_confirm())
    };
    assert_eq!(dialog("发送选中道具的捐赠请求。"), Some((4, (519, 835))));
    assert_eq!(dialog("取消选中道具的捐赠请求。"), None);
}

#[test]
fn only_the_pennant_list_offers_a_switch_to_shoes() {
    for (left, right, expected) in [
        (false, true, Some((202, 136))), (true, false, None), (false, false, None), (true, true, None),
    ] {
        let mut page = Page::blank();
        if left { page.paint([17, 117, 343, 40], GREEN); }
        if right { page.paint([360, 117, 343, 40], GREEN); }
        page.read("跑鞋", [168, 120, 69, 33], 0.99);
        page.with(|p| assert_eq!(p.inactive_shoes_tab(), None));
        page.read("优胜锦旗", [480, 119, 103, 35], 0.99);
        page.with(|p| assert_eq!(p.inactive_shoes_tab(), expected));
    }
}
