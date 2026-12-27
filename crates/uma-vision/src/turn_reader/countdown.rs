use super::integer;

/// Parse the whole countdown label. Each consumer applies its own range.
pub fn parse_countdown(cd: &str) -> Option<u16> {
    let s = cd.trim();
    let s = s
        .strip_prefix("剩余")
        .or_else(|| s.strip_prefix("剩餘"))
        .unwrap_or(s)
        .trim();
    let s = s
        .strip_suffix("回合")
        .or_else(|| s.strip_suffix("ターン"))
        .unwrap_or(s)
        .trim();
    integer::<u16>(s)
}

#[cfg(test)]
mod tests {
    use super::super::parse_cn_calendar;
    use super::parse_countdown;

    #[test]
    fn countdown_accepts_one_decorated_integer() {
        for text in ["3", "3回合", "剩余3回合", "剩餘 3 回合", "3ターン"] {
            assert_eq!(parse_countdown(text), Some(3));
        }
        for text in ["剩余", "3 4", "3回合4回合", "-3", "65536"] {
            assert_eq!(parse_countdown(text), None);
        }
    }

    #[test]
    fn calendar_checks_countdown_before_subtraction() {
        assert_eq!(parse_cn_calendar("出道前", Some("11")), Some(1));
        assert_eq!(parse_cn_calendar("决赛", Some("5")), Some(73));
        for n in [0, 12, 13, u16::MAX] {
            assert_eq!(parse_cn_calendar("出道前", Some(&n.to_string())), None);
        }
        for n in [0, 6, 79, u16::MAX] {
            assert_eq!(parse_cn_calendar("决赛", Some(&n.to_string())), None);
        }
    }
}
