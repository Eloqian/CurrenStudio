use super::*;
use uma_core::PixelFormat;

const W: u32 = 720;
const H: u32 = 1280;

const ORANGE: [u8; 3] = [255, 120, 20];
const BROWN: [u8; 3] = [121, 64, 22];

/// Bars of ink stand for lines: `(top, width)`.
fn screen(lines: &[(u32, u32)], rim: [u8; 3], floor: [u8; 3]) -> Option<EventPanel> {
    inked(&lines.iter().map(|&(y, w)| (y, w, ORANGE)).collect::<Vec<_>>(), rim, floor)
}

fn inked(lines: &[(u32, u32, [u8; 3])], rim: [u8; 3], floor: [u8; 3]) -> Option<EventPanel> {
    let mut bytes = vec![90u8; (W * H * 4) as usize];
    let mut fill = |x: std::ops::Range<u32>, y: std::ops::Range<u32>, [r, g, b]: [u8; 3]| {
        for y in y {
            for x in x.clone() {
                bytes[((y * W + x) * 4) as usize..][..4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    };
    fill(18..702, 934..1134, floor);
    fill(18..702, 1134..1138, rim);
    for &(top, width, ink) in lines {
        fill(74..74 + width, top..top + 26, ink);
    }
    let frame = Frame { width: W, height: H, format: PixelFormat::Rgba8, frame_id: 1, captured_at_ms: 0, bytes: bytes.into() };
    probe_event_panel(&frame, &ViewportMapper::from_size(W, H).unwrap())
}

const NARRATION: [u8; 3] = [225, 139, 255];
const PAPER: [u8; 3] = [250, 247, 245];

#[test]
fn the_rim_of_any_speaker_closes_a_panel_and_a_plain_page_has_none() {
    let panel = screen(&[(984, 200), (1020, 300)], NARRATION, PAPER).unwrap();
    assert_eq!(panel.lines.len(), 2);
    assert!(panel.lines[1].x < 74 && panel.lines[1].x + panel.lines[1].width > 374);
    assert!(panel.lines[1].y < 1020 && panel.lines[1].y + panel.lines[1].height > 1046);
    assert!(screen(&[(984, 200)], [104, 210, 93], PAPER).is_some());
    assert!(screen(&[(984, 200)], PAPER, PAPER).is_none());
    // A choice dims the panel. Its text was on show before.
    assert!(screen(&[(984, 200)], [112, 70, 128], [125, 123, 122]).is_none());
    assert!(screen(&[], NARRATION, PAPER).is_none());
}

#[test]
fn a_new_line_or_a_scrolled_list_is_another_text() {
    let one = screen(&[(984, 200)], NARRATION, PAPER).unwrap();
    assert!(one.same_text(&screen(&[(984, 200)], NARRATION, [246, 250, 243]).unwrap()));
    assert!(!one.same_text(&screen(&[(984, 200), (1020, 90)], NARRATION, PAPER).unwrap()));
    assert!(!one.same_text(&screen(&[(972, 200)], NARRATION, PAPER).unwrap()));
    // A line cut by the edge belongs to a list in motion. The others are still on show.
    let moving = screen(&[(945, 200), (984, 200)], NARRATION, PAPER).unwrap();
    assert_eq!(moving.lines.len(), 1);
    assert!(!moving.same_text(&one));
}

#[test]
fn only_lines_with_coloured_words_are_effects() {
    let panel = inked(&[(984, 200, BROWN), (1020, 300, ORANGE), (1056, 250, [30, 140, 230])], NARRATION, PAPER).unwrap();
    assert_eq!((panel.lines.len(), panel.effects.as_slice()), (3, &panel.lines[1..]));
    assert!(inked(&[(984, 200, BROWN)], NARRATION, PAPER).unwrap().effects.is_empty());
}

#[test]
fn announcements_name_their_condition() {
    use ConditionNews::*;
    for (line, want) in [
        ("获得了状态“拙于练习”", Some(Gained(CLUMSY))),
        ("获得了状态“善于练习○”", Some(Gained(PRACTICE_GOOD))),
        ("获得了状态“皮肤粗糙”", Some(Gained(3))),
        ("当前已成为“惹人喜爱”", Some(Held(CHARMING))),
        ("“皮肤粗糙”已改善", Some(Cured(3))),
        // A name that is not on the list may be a misread one.
        ("获得了状态“惹人喜受”", Some(Unclear)),
        ("成田白仁正为拙于练习", Some(Unclear)),
        ("理事长对训练的状态似乎很满意。", None),
        ("干劲有所下降", None),
        ("“直线恢复”的启发等级提升了2", None),
    ] {
        assert_eq!(condition_news(line), want, "{line}");
    }
}
