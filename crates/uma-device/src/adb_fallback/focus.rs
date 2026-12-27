#[derive(PartialEq, Eq)]
pub(super) struct Window {
    pub token: String,
    pub dimensions: Option<(u32, u32)>,
}

/// Require one unambiguous foreground window on the same default display as
/// screencap. A stale activity record or an adjacent package is not evidence.
pub(super) fn owner(dump: &str, package: &str) -> Option<Window> {
    let mut top = None;
    let mut display = None;
    let mut focus = None;
    let mut dimensions = None;
    for line in dump.lines().map(str::trim) {
        if let Some(id) = line.strip_prefix("mTopFocusedDisplayId=") {
            if top.replace(id).is_some() {
                return None;
            }
        } else if let Some(header) = line.strip_prefix("Display: mDisplayId=") {
            display = Some(header.split_whitespace().next()?);
        } else if display == Some("0") && line.starts_with("init=") {
            // cur= is rotation-aware. init= describes the physical display.
            for size in line
                .split_whitespace()
                .filter_map(|s| s.strip_prefix("cur="))
            {
                let (w, h) = size.split_once('x')?;
                if dimensions
                    .replace((w.parse().ok()?, h.parse().ok()?))
                    .is_some()
                {
                    return None;
                }
            }
        } else if let Some(window) = line.strip_prefix("mCurrentFocus=")
            && (display != Some("0") || focus.replace(window).is_some())
        {
            return None;
        }
    }
    let window = focus?.strip_prefix("Window{")?.strip_suffix('}')?;
    let mut fields = window.split_whitespace();
    let _token = fields.next()?;
    let user = fields.next()?;
    let (owner, activity) = fields.next()?.split_once('/')?;
    (top == Some("0")
        && user == "u0"
        && owner == package
        && !activity.is_empty()
        && fields.next().is_none())
    .then(|| Window {
        token: window.to_owned(),
        dimensions,
    })
}
