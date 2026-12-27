//! Pages drawn from the client's layouts, 720x1280.
use super::*;
use uma_core::PixelFormat;

const WHITE: [u8; 4] = [250, 250, 250, 255];
const GREEN: [u8; 4] = [120, 205, 30, 255];

struct Page {
    pixels: Vec<u8>,
    boxes: Vec<OcrTextBox>,
}

impl Page {
    fn new() -> Self {
        Self { pixels: WHITE.repeat(720 * 1280), boxes: Vec::new() }
    }

    fn fill(&mut self, [x, y, w, h]: [usize; 4], color: [u8; 4]) {
        for row in y..y + h {
            for col in x..x + w {
                self.pixels[(row * 720 + col) * 4..][..4].copy_from_slice(&color);
            }
        }
    }

    /// Centred on `x`, `y`.
    fn text(&mut self, text: &str, x: u32, y: u32) {
        let width = text.chars().count() as u32 * 26;
        self.boxes.push(OcrTextBox {
            text: text.into(), confidence: 0.97, rect_px: StageRect { x: x - width / 2, y: y - 14, width, height: 28 },
        });
    }

    fn buttons(&mut self, y: u32, go: &str, live: bool) {
        self.text("取消", 197, y);
        self.fill([374, y as usize - 40, 293, 80], if live { GREEN } else { [170, 170, 170, 255] });
        self.text(go, 520, y);
    }

    fn read(&self) -> Option<FactorOrderPage> {
        let frame = Frame {
            width: 720, height: 1280, format: PixelFormat::Rgba8, frame_id: 1, captured_at_ms: 1,
            bytes: self.pixels.clone().into(),
        };
        factor_order_dialog(&frame, &ViewportMapper::from_size(720, 1280).unwrap(), &self.boxes)
    }
}

fn review(name: &str, button: &str, pass: bool) -> Page {
    let mut page = Page::new();
    page.text("确认指定因子", 360, 360);
    if pass { page.text(PASS_ACTIVE, 360, 509); }
    page.text("必定获得所指定的因子", 360, 601);
    page.text(name, 150, 676);
    page.text(button, 614, 680);
    page.buttons(900, "指定后结束", name != "未选择因子");
    page
}

/// Aptitudes below A on the recorded page.
const BLOCKED: [&str; 5] = ["泥地", "短距离", "英里", "领跑", "后追"];

fn list(chosen: &str) -> Page {
    let mut page = Page::new();
    page.text("变更指定因子", 360, 60);
    page.text("请选择1个想指定的因子", 360, 120);
    for (i, (_, name)) in ORDERABLE_FACTORS.iter().enumerate() {
        // Places as recorded. The dot is 32 wide and high.
        let (cell, top) = if i < 5 { (i, 234) } else { (i - 5, 538) };
        let (x, y) = ([69, 358][cell % 2], top + 99 * (cell / 2));
        page.text(name, x as u32 + 78, y as u32);
        page.fill([x - 22, y - 22, 44, 44], if BLOCKED.contains(name) { [139, 135, 143, 255] } else { [218, 217, 222, 255] });
        if *name == chosen {
            page.fill([x - 15, y - 15, 31, 31], [133, 207, 35, 255]);
        }
    }
    page.buttons(1190, "确定", !chosen.is_empty());
    page
}

#[test]
fn the_review_page_names_the_factor_and_whether_the_pass_pays() {
    let Some(FactorOrderPage::Review { chosen: None, pass: true, pick: Some(pick), go: None, cancel }) =
        review("未选择因子", "选择", true).read() else { panic!() };
    assert!((551..679).contains(&pick.0) && (656..704).contains(&pick.1), "{pick:?}");
    assert_eq!(cancel, (197, 900));
    assert!(matches!(review("力量", "变更", true).read(),
        Some(FactorOrderPage::Review { chosen: Some("power"), pass: true, go: Some((520, 900)), .. })));
    assert!(matches!(review("长距离", "变更", false).read(),
        Some(FactorOrderPage::Review { chosen: Some("long"), pass: false, .. })));
}

/// As read on the device: the game keeps the factor of the last career, with a badge beside it.
#[test]
fn the_factor_of_the_last_career_can_be_changed() {
    let mut page = Page::new();
    page.text(PASS_ACTIVE, 360, 474);
    page.text("必定获得所指定的因子", 360, 570);
    page.text("长距离", 123, 646);
    page.text("指定", 206, 647);
    page.text("更改", 615, 647);
    page.buttons(836, "确定", true);
    assert_eq!(page.read(), Some(FactorOrderPage::Review {
        chosen: Some("long"), pass: true, pick: Some((615, 647)), go: Some((520, 836)), cancel: (197, 836),
    }));
}

#[test]
fn every_factor_of_the_list_is_found_with_its_circle() {
    let Some(FactorOrderPage::List { rows, confirm: None, .. }) = list("").read() else { panic!() };
    assert_eq!(rows.iter().map(|r| r.factor).collect::<Vec<_>>(), ORDERABLE_FACTORS.map(|(key, _)| key));
    let open = |key: &str| ORDERABLE_FACTORS.iter().any(|(k, name)| *k == key && !BLOCKED.contains(name));
    assert!(rows.iter().all(|r| r.chosen == open(r.factor).then_some(false)), "{rows:?}");
    // The bead in front of a name can be read with it, or make the name unsure.
    let mut beads = list("力量");
    beads.boxes.iter_mut().for_each(|b| match b.text.as_str() {
        "力量" => { b.text = "●力量".into(); b.confidence = 0.78; }
        "长距离" => { b.rect_px.x += 26; b.rect_px.width -= 26; }
        _ => {}
    });
    let Some(FactorOrderPage::List { rows, .. }) = beads.read() else { panic!() };
    assert_eq!(rows.iter().find(|r| r.factor == "power").unwrap().chosen, Some(true));
    assert_eq!(rows.iter().find(|r| r.factor == "long").unwrap().chosen, Some(false));
    for (key, name) in ORDERABLE_FACTORS.into_iter().filter(|(_, name)| !BLOCKED.contains(name)) {
        let Some(FactorOrderPage::List { rows, confirm: Some((520, 1190)), cancel: (197, 1190) }) = list(name).read()
            else { panic!("{name}") };
        for row in rows {
            assert_eq!(row.chosen, open(row.factor).then_some(row.factor == key), "{name}: {row:?}");
        }
    }
}

#[test]
fn the_question_for_a_missing_factor_is_known() {
    let mut page = Page::new();
    page.text("指定因子确认", 360, 415);
    page.text("尚未指定因子", 360, 610);
    page.text("是否直接完成养成？", 354, 674);
    page.buttons(835, "确定", true);
    assert_eq!(page.read(), Some(FactorOrderPage::NotFixed { go: Some((520, 835)), cancel: (197, 835) }));
}

#[test]
fn other_dialogs_are_not_claimed() {
    let mut page = review("力量", "变更", true);
    page.boxes.retain(|b| b.text != "必定获得所指定的因子");
    assert_eq!(page.read(), None);
    let mut page = list("力量");
    page.boxes.retain(|b| b.text != "取消");
    assert_eq!(page.read(), None);
}

#[test]
fn only_the_ribbon_of_the_pass_makes_the_card_free() {
    let mapper = ViewportMapper::from_size(720, 1280).unwrap();
    let read = |texts: &[(&str, u32, u32)]| {
        let mut page = Page::new();
        page.text("指定因子后结束", 192, 786);
        for &(text, x, y) in texts { page.text(text, x, y); }
        order_card(&mapper, &page.boxes)
    };
    let card = |price| FactorOrderPage::Card { open: Some((192, 786)), price };
    assert_eq!(read(&[("100", 312, 613)]), card(OrderPrice::Paid));
    assert_eq!(read(&[("0", 312, 645), (PASS_ACTIVE, 192, 846)]), card(OrderPrice::Pass));
    // As read on the device: the ribbon lies higher, with the last day of the pass below it.
    assert_eq!(read(&[(PASS_ACTIVE, 192, 814), ("还剩29天截止", 193, 841)]), card(OrderPrice::Pass));
    assert_eq!(read(&[]), card(OrderPrice::Unread));
    assert_eq!(read(&[("0", 312, 645)]), card(OrderPrice::Unread));
}
