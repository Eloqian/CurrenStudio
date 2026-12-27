//! A cell can contain several OCR boxes, including repeated or contradictory labels.

fn unique<T: Eq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

fn stars(segment: &str) -> Option<u8> {
    let mut digits = segment.char_indices().filter(|(_, c)| c.is_numeric());
    let (i, digit @ '1'..='3') = digits.next()? else { return None };
    let adjacent = [segment[..i].chars().next_back(), segment[i + 1..].chars().next()];
    if digits.next().is_some() || adjacent.into_iter().flatten()
        .any(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.' | '/'))
    {
        return None;
    }
    Some(digit as u8 - b'0')
}

const COLORS: [char; 4] = ['蓝', '红', '绿', '白'];

// A label without a color can contradict a tagged label but cannot authorize it.
fn segments(text: &str) -> impl Iterator<Item = (Option<char>, &str)> + Clone {
    let colors = text.chars().filter(|c| COLORS.contains(c)).map(Some);
    std::iter::once(None).chain(colors).zip(text.split(COLORS))
}

pub(super) fn read<T: Eq>(
    boxes: &[&super::OcrTextBox],
    color: char,
    parse_label: fn(&str) -> Option<T>,
) -> (Option<u8>, Option<T>) {
    // A missing or malformed occurrence disagrees with every valid reading. Never
    // borrow a digit from the next factor, even when both share one OCR box.
    let fields = boxes.iter().flat_map(|b| {
        segments(&b.text).map(move |(tag, value)| (tag, value, b.confident_text(0.75).is_some()))
    }).filter(|(tag, _, _)| tag.is_none_or(|c| c == color));
    let counts = fields.clone().filter(|(tag, _, _)| tag.is_some())
        .map(|(_, value, confident)| if confident { stars(value) } else { None });
    // The shared parsers return the first hit. Probe each one-to-three-character
    // label separately so adjacent labels in one box cannot hide a conflict.
    let mut labeled = false;
    let labels = fields.flat_map(|(tag, value, confident)| {
        value.char_indices().filter_map(move |(start, _)| {
            let tail = &value[start..];
            let label = tail.char_indices().take(3)
                .find_map(|(i, c)| parse_label(&tail[..i + c.len_utf8()]))?;
            Some((tag, confident.then_some(label)))
        })
    }).map(|(tag, label)| {
        labeled |= tag.is_some();
        label
    });
    let tag = unique(labels).flatten().filter(|_| labeled);
    (unique(counts).flatten(), tag)
}
