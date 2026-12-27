/// Parses an integer count (supporting `X/Y`, commas, `剩余X次`, or plain digits) without zero-fill.
pub(crate) fn parse_count_u32(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if let Some((left, right)) = trimmed.split_once('/')
        && parse_first_u32(right).is_some()
    {
        return parse_last_u32(left);
    }
    parse_first_u32(trimmed)
}

fn parse_first_u32(s: &str) -> Option<u32> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let digits: String = s[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '，'))
        .filter(char::is_ascii_digit)
        .collect();
    (!digits.is_empty())
        .then(|| digits.parse::<u32>().ok())
        .flatten()
}

fn parse_last_u32(s: &str) -> Option<u32> {
    let end = s.rfind(|c: char| c.is_ascii_digit())? + 1;
    let prefix = &s[..end];
    let start = prefix
        .char_indices()
        .rev()
        .find(|&(_, c)| !(c.is_ascii_digit() || matches!(c, ',' | '，')))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let digits: String = prefix[start..]
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    (!digits.is_empty())
        .then(|| digits.parse::<u32>().ok())
        .flatten()
}
