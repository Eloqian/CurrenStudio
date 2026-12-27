//! CN tournament pages, separate from ordinary race results and the lobby.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UafPrompt {
    Opening(Option<PixelPoint>),
    Concert(Option<PixelPoint>),
    TournamentCutin(PixelPoint),
    HeatCutin,
}

impl UafPrompt {
    fn tag(self) -> u16 {
        match self {
            Self::Opening(_) => UAF_SUBPAGE_TOURNAMENT_OPEN,
            Self::Concert(_) => UAF_SUBPAGE_CONCERT_PROMPT,
            Self::TournamentCutin(_) => UAF_SUBPAGE_TOURNAMENT_CUTIN,
            Self::HeatCutin => UAF_SUBPAGE_HEAT_CUTIN,
        }
    }
}

/// Scene recognition and the button observer share the same positive evidence.
pub fn observe_uaf_prompt(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: &UafLexicon, b: &[OcrTextBox], c: f32,
) -> Option<UafPrompt> {
    let open = &lay.tournament_open;
    let concert = &lay.concert_prompt;
    let button = |spec: &Option<ButtonSpec>| spec.as_ref().and_then(|s| btn_point(f, m, s, b, c));
    // A concert confirmation sits in front of any underlying page.
    if header(m, concert.header_region, &lex.concert_prompt.title, b, c) {
        return Some(UafPrompt::Concert(button(&concert.skip_button)));
    }
    if header(m, open.header_region, &lex.tournament.opening_title, b, c) {
        let last = || open.final_start_area.and_then(|r| r.pixels(m))
            .map(|r| ((r.x + r.width / 2) as i32, (r.y + r.height / 2) as i32));
        return Some(UafPrompt::Opening(button(&open.start_button).or_else(last)));
    }
    if open.cutin_marker.and_then(|r| r.observe(f, m)) == Some(true) {
        return button(&open.cutin_skip).map(UafPrompt::TournamentCutin);
    }
    (lay.heat_cutin_marker.and_then(|r| r.observe(f, m)) == Some(true)).then_some(UafPrompt::HeatCutin)
}

fn result_page<'a>(
    m: &ViewportMapper, lay: &'a UafRoiLayout, lex: &UafLexicon, b: &[OcrTextBox], c: f32,
) -> Option<&'a UafTournamentResultLayout> {
    let dialog = &lay.tournament_result;
    let summary = &lay.tournament_summary;
    if header(m, dialog.header_region, &lex.tournament.result_title, b, c) {
        Some(dialog)
    } else if header(m, summary.header_region, &lex.tournament.summary_title, b, c) {
        Some(summary)
    } else {
        None
    }
}

/// Scroll offsets change the visible rows. Match each badge to a unique sport
/// on its row, leaving off-screen, repeated and ambiguous entries unknown.
fn list_results(
    m: &ViewportMapper, list: AnchoredRegion, lex: &UafLexicon, b: &[OcrTextBox], c: f32,
) -> [Option<bool>; 15] {
    let Some(area) = list.pixels(m) else { return [None; 15] };
    let items: Vec<_> = b.iter().filter(|bx| bx.centered_in(area))
        .filter_map(|bx| Some((bx.rect_px, bx.confident_text(c)?))).collect();
    let names = &lex.sports_names;
    let labels: Vec<_> = [&names.blue, &names.red, &names.yellow].into_iter().flatten().collect();
    let sports: Vec<_> = items.iter().filter_map(|&(rect, text)| {
        let mut ids = labels.iter().enumerate()
            .filter(|(_, name)| !name.is_empty() && text.contains(name.as_str()))
            .map(|(i, _)| i);
        let id = ids.next()?;
        ids.next().is_none().then_some((rect, id))
    }).collect();
    let mut wins = [None; 15];
    let mut seen = [false; 15];
    for (rect, text) in items {
        let win = matches_any(text, &lex.tournament.win_badge_text);
        let lose = matches_any(text, &lex.tournament.lose_badge_text);
        if win == lose { continue; }
        // The badge is centred between the sport and its level below.
        let mut ids = sports.iter().filter(|(row, _)| rect.y < row.y + row.height && row.y < rect.y + rect.height);
        let Some(&(_, id)) = ids.next() else { continue };
        if ids.next().is_some() { continue; }
        wins[id] = (!seen[id]).then_some(win);
        seen[id] = true;
    }
    wins
}

pub fn observe_uaf_tournament_result(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: Option<&UafLexicon>, b: &[OcrTextBox], c: f32,
) -> UafTournamentResultObservation {
    let Some(lex) = lex else { return Default::default() };
    let Some(page) = result_page(m, lay, lex, b, c) else { return Default::default() };
    let total_wins = page.total_wins_region.and_then(|r| region_label(m, r, b, c)).and_then(|lbl| {
        parse_single_uint(lbl.split('/').next()?).filter(|&v| v <= 15).map(|v| v as u8)
    });
    let results = page.result_list.map(|r| list_results(m, r, lex, b, c)).unwrap_or([None; 15]);
    let advance_button = page.advance_button.as_ref().and_then(|s| btn_point(f, m, s, b, c));
    UafTournamentResultObservation { visible: true, total_wins, results, advance_button }
}

pub fn probe_uaf_scene_tag(
    f: &Frame, m: &ViewportMapper, lay: &UafRoiLayout, lex: &UafLexicon, b: &[OcrTextBox], c: f32,
) -> Option<(SceneId, u16)> {
    if let Some(tag) = consult_page(m, &lay.consultation_modal, &lex.consultation_modal, b, c) {
        return Some((SceneId::UafConsultation, tag));
    }
    if header(m, lay.sport_overview.header_region, &lex.sport_overview.title, b, c) {
        return Some((SceneId::UafSportOverview, UAF_SUBPAGE_OVERVIEW_LEVELS));
    }
    if header(m, lay.concert_prompt.header_region, &lex.concert_prompt.title, b, c) {
        return Some((SceneId::SystemModal, UAF_SUBPAGE_CONCERT_PROMPT));
    }
    if result_page(m, lay, lex, b, c).is_some() {
        return Some((SceneId::RaceResult, UAF_SUBPAGE_TOURNAMENT_RESULT));
    }
    if let Some(prompt) = observe_uaf_prompt(f, m, lay, lex, b, c) {
        return Some((SceneId::SystemModal, prompt.tag()));
    }
    training::is_training_page(m, &lay.training, &lex.training.title, b, c)
        .then_some((SceneId::Training, UAF_SUBPAGE_TRAINING))
}
