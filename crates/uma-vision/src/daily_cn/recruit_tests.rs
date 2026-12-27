use super::super::test_page::Page;

const LIT: [u8; 3] = [156, 222, 24];
const UNLIT: [u8; 3] = [121, 64, 22];

impl Page {
    /// A banner with eight dots and its single draw at the given price.
    fn banner(lit: &[u32], price: &str, confidence: f32) -> Self {
        let mut page = Page::blank();
        for i in 0..8 {
            page.paint([243 + 32 * i, 858, 10, 10], if lit.contains(&i) { LIT } else { UNLIT });
        }
        page.paint([360, 960, 180, 100], [130, 210, 30]);
        page.read("招募", [51, 17, 80, 48], 0.99);
        page.read("还剩1次免费机会！", [373, 932, 150, 27], 0.99);
        page.read("招募1次！", [386, 975, 120, 35], 0.99);
        page.read(price, [461, 1022, 50, 28], confidence);
        page
    }
}

fn index(page: &Page) -> Option<(u8, u8)> {
    page.with(|p| p.carousel().map(|c| (c.index, c.count)))
}

#[test]
fn a_turning_carousel_is_not_a_shorter_one() {
    assert_eq!(index(&Page::banner(&[5], "免费", 0.99)), Some((5, 8)));
    // The dots of both banners are lit for a moment.
    for turning in [[0, 1], [1, 2], [6, 7]] {
        assert_eq!(index(&Page::banner(&turning, "免费", 0.99)), None);
    }
}

#[test]
fn a_banner_is_settled_once_its_prices_are_legible() {
    for (price, confidence) in [("免贝", 0.97), ("免费", 0.88)] {
        assert_eq!(index(&Page::banner(&[5], price, confidence)), None);
    }
    assert!(index(&Page::banner(&[5], "1500", 0.99)).is_some());
}

#[test]
fn only_a_draw_priced_as_free_is_offered() {
    let free = |page: &Page| page.with(|p| p.free_draw());
    assert_eq!(free(&Page::banner(&[5], "免费", 0.99)), Some((446, 992)));
    assert_eq!(free(&Page::banner(&[5], "1500", 0.99)), None);
    let mut orange = Page::banner(&[5], "免费", 0.99);
    orange.paint([360, 960, 180, 100], [240, 160, 30]);
    assert_eq!(free(&orange), None);
}

#[test]
fn the_dialog_must_state_a_free_last_chance() {
    let dialog = |terms: &str, left: &str| {
        let mut page = Page::blank();
        page.paint([420, 800, 180, 70], [130, 210, 30]);
        page.read("招募确认", [294, 396, 131, 38], 0.99);
        page.read("进行1次", [313, 569, 94, 29], 0.99);
        page.read(terms, [91, 598, 539, 28], 0.99);
        page.read(left, [312, 749, 196, 27], 0.92);
        page.read("取消", [162, 818, 80, 36], 0.99);
        page.read("进行招募！", [444, 817, 135, 38], 0.99);
        page.with(|p| p.recruit_confirm())
    };
    assert!(dialog("每日1次免费的3周年庆典协助卡招募", "剩余1次》剩余0次").is_some());
    assert!(dialog("消耗1500个胡萝卜进行招募", "剩余1次》剩余0次").is_none());
    assert!(dialog("每日1次免费的3周年庆典协助卡招募", "20272》18772").is_none());
}
