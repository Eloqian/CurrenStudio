use super::*;
use crate::{ClaimOutcome, ClaimTab, ClubEvidence, CollectionEvidence as Collection, ArenaEvidence, RaceEvidence as Race, RecruitEvidence, ScrollGesture, ShopEvidence as Shop};
use uma_vision::daily_cn::DailyPage;

/// Scenes whose controls are read from the page itself, not from static regions.
pub(super) const READS: [SceneId; 4] =
    [SceneId::TeamTrials, SceneId::LegendRace, SceneId::LimitedShop, SceneId::GachaMain];

pub(super) fn entry(
    scene: SceneId,
    active: Option<DailyTaskKind>,
    hits: &[(DailyTaskKind, Point)],
    frame: &Frame,
    mapper: &ViewportMapper,
    boxes: &[OcrTextBox],
) -> Option<(DailyTaskKind, Point)> {
    use DailyTaskKind as K;
    let Some(task) = active else {
        return (hits.len() == 1).then(|| hits[0]);
    };
    let page = DailyPage {
        frame,
        mapper,
        boxes,
    };
    if scene == SceneId::Home && task == K::LimitedShop {
        return Some((task, page.shop_entry()?));
    }
    if scene == SceneId::DailyMenu {
        if let Some(back) = page.event_back() {
            return Some((task, back));
        }
        if let Some([race, legend]) = page.schedule() {
            return match task {
                K::DailyRaces => Some((task, race)),
                K::LegendRace => Some((task, legend)),
                _ => None,
            };
        }
        if task == K::TeamTrials && let Some(tile) = page.arena_entry() {
            return Some((task, tile));
        }
    }
    let route = if scene == SceneId::DailyMenu && task == K::LegendRace {
        K::DailyRaces
    } else {
        task
    };
    let mut candidates = hits.iter().filter(|(k, _)| *k == route);
    let (_, target) = candidates.next()?;
    candidates.next().is_none().then_some((task, *target))
}

/// Drags the list from the lower to the upper edge of the band.
fn scroll(page: &DailyPage<'_>, band: [f64; 4]) -> Option<ScrollGesture> {
    let r = page.area(band)?;
    let x = (r.x + r.width / 2) as i32;
    Some(ScrollGesture {
        from: (x, (r.y + r.height) as i32),
        to: (x, r.y as i32),
        duration_ms: 420,
    })
}

pub(super) fn bind(
    task: DailyTaskKind,
    page: &DailyPage<'_>,
    obs: &mut OwnedDailyObservation,
    controls: &mut ObservedControls,
) {
    use DailyTaskKind as K;
    // An unknown page may be a known one still sliding in, so it is not left.
    if obs.scene != SceneId::Unknown {
        obs.home_button = obs.home_button.or_else(|| page.home());
    }
    match (task, obs.scene) {
        (K::DailyRaces | K::LegendRace, SceneId::DailyMenu) => {
            if page.schedule_exhausted(task == K::LegendRace) {
                obs.tickets_remaining = Some(0);
            }
        }
        (K::TeamTrials, SceneId::TeamTrials) => {
            // The lobby button is the only one its static layout knows.
            if let Some(p) = obs.primary_action {
                controls
                    .daily_choices
                    .get_or_insert_default()
                    .push((DailyChoice::Arena(ArenaEvidence::Enter), p));
            }
            if page.arena_closed() {
                controls.daily_choices = Some(vec![(DailyChoice::Arena(ArenaEvidence::Closed), (0, 0))]);
            }
            obs.rp_remaining = page.arena_rp();
            if let Some(p) = page.arena_versus() {
                controls.daily_choices = Some(vec![(DailyChoice::Arena(ArenaEvidence::Versus), p)]);
            }
            if let Some(p) = page.arena_items() {
                controls.daily_choices = Some(vec![(DailyChoice::Arena(ArenaEvidence::Items), p)]);
            }
            if let Some((step, p)) = page.arena_advance() {
                controls.daily_choices = Some(vec![(DailyChoice::Arena(ArenaEvidence::Advance(step)), p)]);
            } else if let Some(p) = page.arena_skip() {
                controls.daily_choices = Some(vec![(DailyChoice::Arena(ArenaEvidence::Skip), p)]);
            }
            if let Some(rows) = page.arena_opponents() {
                let choices = controls.daily_choices.get_or_insert_default();
                choices.extend((1..).zip(rows).map(|(slot, p)| (DailyChoice::Opponent(slot), p)));
            }
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some(d) = page.shoe_donation() => {
            let confirm = ClubEvidence::ConfirmOffer { shoe: d.shoe, held: d.held };
            controls.daily_choices =
                Some(vec![(DailyChoice::Club(confirm), d.confirm), (DailyChoice::Club(ClubEvidence::CancelOffer), d.cancel)]);
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some(items) = page.requestable_shoes() => {
            controls.daily_choices = Some(if let Some(p) = page.inactive_shoes_tab() {
                vec![(DailyChoice::Club(ClubEvidence::RequestShoesTab), p)]
            } else {
                items.into_iter().map(|(shoe, p)| (DailyChoice::Club(ClubEvidence::RequestItem(shoe)), p)).collect()
            });
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some((shoe, p)) = page.shoe_request_confirm() => {
            controls.daily_choices = Some(vec![(DailyChoice::Club(ClubEvidence::ConfirmRequest(shoe)), p)]);
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some((shoe, p)) = page.open_shoe_request() => {
            controls.daily_choices = Some(vec![(DailyChoice::Club(ClubEvidence::Requested(shoe)), p)]);
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some(p) = page.ended_shoe_request() => {
            controls.daily_choices = Some(vec![(DailyChoice::Club(ClubEvidence::Ended), p)]);
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some(p) = page.shoe_request_refused() => {
            controls.daily_choices = Some(vec![(DailyChoice::Club(ClubEvidence::Refused), p)]);
        }
        (K::ClubShoes, SceneId::ClubHall) if let Some(p) = page.shoes_donated() => {
            controls.daily_choices = Some(vec![(DailyChoice::Club(ClubEvidence::Gave), p)]);
        }
        (K::ClubShoes, SceneId::ClubHall) => {
            let member = ClubEvidence::Member { active_request: None, cooldown_ms: None };
            let rows = page.shoe_requests();
            // Nothing on the open room is left to read.
            let end = (page.club_hall() && rows.iter().all(Option::is_some))
                .then_some((DailyChoice::Club(ClubEvidence::End), (0, 0)));
            let offers = rows.into_iter().filter_map(|row| match row {
                Some(r) if r.given > 0 => None,
                Some(r) => {
                    let recipient = evidence::signature(&r.member);
                    Some((DailyChoice::Club(ClubEvidence::Offer { shoe: r.shoe, recipient }), r.donate))
                }
                None => Some((DailyChoice::Club(ClubEvidence::Unread), (0, 0))),
            });
            let mut choices = vec![(DailyChoice::Club(member), (0, 0))];
            choices.extend(offers);
            choices.extend(end);
            choices.extend(page.shoe_request_menu().map(|p| (DailyChoice::Club(ClubEvidence::RequestMenu), p)));
            controls.daily_choices = Some(choices);
        }
        (K::FreeGacha, SceneId::GachaMain) => {
            if let Some(dots) = page.carousel() {
                // Only the arrow and a button that says free are offered here, so prices elsewhere do not block.
                obs.layout_issue = None;
                let free = page.free_draw();
                let banner = DailyChoice::Banner {
                    signature: u64::from(dots.index),
                    frame: page.frame.frame_id,
                    count: free.map(|_| 1),
                    zero_tickets: false,
                };
                let mut choices = vec![(banner, dots.next), (DailyChoice::NextBanner, dots.next)];
                if let Some(p) = free {
                    obs.paid_retry_required = false;
                    choices.push((DailyChoice::FreeDraw, p));
                }
                controls.daily_choices = Some(choices);
            } else if let Some(p) = page.recruit_confirm() {
                obs.layout_issue = None;
                obs.paid_retry_required = false;
                controls.daily_choices = Some(vec![(DailyChoice::Recruit(RecruitEvidence::Confirm), p)]);
            } else if let Some((step, p)) = page.recruit_advance() {
                obs.layout_issue = None;
                obs.paid_retry_required = false;
                controls.daily_choices = Some(vec![(DailyChoice::Recruit(RecruitEvidence::Advance(step)), p)]);
            }
        }
        (K::LimitedShop, SceneId::LimitedShop) => {
            if let Some(menu) = page.shop_menu() {
                let item = match menu.sale {
                    Some(p) => (Shop::OpenSale, p),
                    None => (Shop::Menu, (0, 0)),
                };
                controls.daily_choices =
                    Some([item, (Shop::ReturnToParent, menu.back)].map(|(e, p)| (DailyChoice::Shop(e), p)).into());
                controls.next_daily_page = scroll(page, [0.03, 0.45, 0.97, 0.72]);
            } else if let Some(sale) = page.sale_page() {
                let list = |corners| Some(AnchoredRegion { corners, zone: AnchorZone::Scale });
                let (next, at_bottom) = next_page_scroll(
                    page.frame,
                    page.mapper,
                    list([0.03, 0.375, 0.95, 0.715]),
                    list([0.966, 0.378, 0.982, 0.705]),
                );
                controls.next_daily_page = next;
                let names: Vec<_> = sale.rows.iter().map(|r| r.name.as_str()).collect();
                let view = Shop::Page {
                    sale: u64::from(sale.upcoming),
                    page: evidence::signature(&names.join("\n")),
                    at_bottom,
                    unreadable: false,
                };
                controls.daily_choices =
                    Some([view, Shop::ReturnToParent].map(|e| (DailyChoice::Shop(e), sale.back)).into());
                obs.shop_offers = sale
                    .rows
                    .into_iter()
                    .map(|r| ShopOffer {
                        item_name: r.name,
                        price: r.price,
                        purchased: r.left.is_none_or(|n| n == 0),
                        target: r.select,
                    })
                    .collect();
            }
        }
        (K::PresentsAndMissions, SceneId::Home) => {
            if let Some(p) = page.missions_entry() {
                controls.daily_choices.get_or_insert_default().push((
                    DailyChoice::Collection(Collection::Open(ClaimTab::Daily)),
                    p,
                ));
            }
        }
        (K::PresentsAndMissions, SceneId::PresentsMissions) => {
            if let Some((close, claim, empty)) = page.gifts() {
                obs.home_button = Some(close);
                let mut choices = vec![(DailyChoice::Collection(Collection::CloseGifts), close)];
                if empty {
                    choices.push((
                        DailyChoice::Collection(Collection::Outcome(
                            ClaimTab::Gifts,
                            ClaimOutcome::Empty,
                        )),
                        close,
                    ));
                } else if let Some(p) = claim {
                    choices.push((
                        DailyChoice::Collection(Collection::Claim(ClaimTab::Gifts)),
                        p,
                    ));
                }
                controls.daily_choices = Some(choices);
            } else if let Some(strip) = page.missions() {
                let tabs = [
                    ClaimTab::Daily,
                    ClaimTab::Main,
                    ClaimTab::Title,
                    ClaimTab::Limited,
                ];
                let mut choices = vec![];
                for (i, &tab) in tabs.iter().take(strip.tabs.len()).enumerate() {
                    let item = if i == strip.selected {
                        if strip.claimable {
                            (Collection::Claim(tab), strip.button)
                        } else {
                            (Collection::Outcome(tab, ClaimOutcome::Empty), strip.button)
                        }
                    } else {
                        (Collection::Open(tab), strip.tabs[i])
                    };
                    choices.push((DailyChoice::Collection(item.0), item.1));
                }
                choices.push((
                    DailyChoice::Collection(Collection::MissionStrip {
                        limited: strip.tabs.len() == 4,
                    }),
                    strip.button,
                ));
                controls.daily_choices = Some(choices);
            }
        }
        (K::DailyRaces, SceneId::DailyRace) | (K::LegendRace, SceneId::LegendRace)
            if page.label([0.0, 0.0, 0.32, 0.06], "日常赛事").is_some()
                || page.label([0.0, 0.0, 0.32, 0.06], "日常传奇赛事").is_some() =>
        {
            obs.tickets_remaining = page.remaining([0.84, 0.004, 0.96, 0.036]);
            if task == K::DailyRaces {
                let choices = controls.daily_choices.get_or_insert_default();
                let rows = page.difficulties();
                if !rows.is_empty() {
                    let bar = AnchoredRegion { corners: [0.966, 0.487, 0.982, 0.792], zone: AnchorZone::Scale };
                    let edge = match probe_skill_scrollbar(page.frame, page.mapper, Some(bar)).effective_state() {
                        ScrollbarState::Bar { at_top, at_bottom } => Some((at_top, at_bottom)),
                        ScrollbarState::NoBar => Some((true, true)),
                        ScrollbarState::Unknown => None,
                    };
                    choices.extend(edge.map(|(top, bottom)| (DailyChoice::RaceEvidence(Race::List { top, bottom }), (0, 0))));
                    controls.next_daily_page = scroll(page, [0.03, 0.50, 0.94, 0.78]);
                }
                for row in rows {
                    let (kind, level) = (row.kind, row.level);
                    let cue = if row.open { Race::Difficulty { kind, level } } else { Race::Locked { kind, level } };
                    choices.push((DailyChoice::RaceEvidence(cue), row.at));
                }
            } else if let Some((race, back)) = page.legend_races() {
                controls.daily_choices = Some(
                    [(Race::LegendCard, race), (Race::Cancel, back)]
                        .map(|(cue, p)| (DailyChoice::RaceEvidence(cue), p))
                        .into(),
                );
            } else if let Some(grid) = page.legend_grid()
                && let [(first, at), .., (last, _)] = grid.tiles[..]
            {
                let view = Race::Grid { first, last, at_bottom: grid.at_bottom };
                let mut choices = vec![(DailyChoice::RaceEvidence(view), at)];
                choices.extend(
                    grid.tiles.iter().map(|&(slot, p)| (DailyChoice::Legend { slot, limited: false }, p)),
                );
                controls.daily_choices = Some(choices);
                controls.next_daily_page = scroll(page, [0.03, 0.46, 0.94, 0.72]);
            }
        }
        (K::LegendRace, SceneId::LegendRace) => {
            if let Some((step, p)) = page.legend_advance() {
                controls.daily_choices =
                    Some(vec![(DailyChoice::RaceEvidence(Race::LegendAdvance(step)), p)]);
            }
            let dialog = page.legend_detail().map(|at| (Race::LegendDetail, at));
            if let Some((cue, (enter, cancel))) =
                dialog.or_else(|| page.legend_lineup().map(|at| (Race::LegendLineup, at)))
            {
                controls.daily_choices = Some(
                    [(cue, enter), (Race::Cancel, cancel)]
                        .map(|(cue, p)| (DailyChoice::RaceEvidence(cue), p))
                        .into(),
                );
            }
        }
        (K::DailyRaces, SceneId::DailyRace) => {
            if let Some((kind, level, p)) = page.runner_list() {
                controls
                    .daily_choices
                    .get_or_insert_default()
                    .push((DailyChoice::RaceEvidence(Race::Lineup { kind, level }), p));
            } else if let Some(entry) = page.quick_entry() {
                let (quantity, held) = (entry.quantity, entry.held);
                controls.daily_choices.get_or_insert_default().extend(
                    [
                        (Race::QuickEntry { quantity, held }, entry.enter),
                        (Race::Cancel, entry.cancel),
                        (Race::Fewer, entry.minus),
                        (Race::More, entry.plus),
                    ]
                    .map(|(cue, p)| (DailyChoice::RaceEvidence(cue), p)),
                );
            } else if let Some(race) = page.race_detail() {
                let (kind, level) = (race.kind, race.level);
                let choices = controls.daily_choices.get_or_insert_default();
                choices.push((DailyChoice::RaceEvidence(Race::Detail { kind, level }), race.enter));
                choices.push((DailyChoice::RaceEvidence(Race::Cancel), race.cancel));
                if let Some((on, p)) = race.multi {
                    choices.push((DailyChoice::RaceEvidence(Race::MultiEntry(on)), p));
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_club_room_ends_only_when_every_request_on_it_was_read() {
        let bytes = vec![255; 720 * 1280 * 4].into();
        let frame = Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 1, bytes };
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let line = |text: &str, [x, y, width, height]: [u32; 4]| OcrTextBox {
            text: text.into(), confidence: 0.99, rect_px: uma_core::StageRect { x, y, width, height },
        };
        let room = vec![line("社团", [632, 42, 45, 26]), line("请输入信息", [243, 1080, 110, 28])];
        let button = line("捐赠", [579, 784, 68, 33]);
        let request_for = |item: &str, given: &str| vec![
            button.clone(), line(item, [273, 748, 124, 26]),
            line(given, [276, 798, 103, 29]), line("测试零三57分前", [155, 842, 187, 27]),
        ];
        let request = |given: &str| request_for("长距离跑鞋", given);
        for (rows, ends) in [
            (vec![], true),
            (request("已捐赠0个"), true),
            (request("已捐赠2个"), true),
            (request("已捐"), false),
            (request_for("全国初级优俊优胜锦旗", "已捐赠0个"), true),
            (request_for("长距高跑鞋", "已捐赠0个"), false),
            (vec![button.clone()], false),
        ] {
            let read = |boxes: &[OcrTextBox]| {
                let mut obs = OwnedDailyObservation { scene: SceneId::ClubHall, stable: true, ..Default::default() };
                let mut controls = ObservedControls::default();
                bind(DailyTaskKind::ClubShoes, &DailyPage { frame: &frame, mapper: &mapper, boxes }, &mut obs, &mut controls);
                controls.daily_choices.unwrap().iter().any(|(c, _)| *c == DailyChoice::Club(ClubEvidence::End))
            };
            assert_eq!(read(&[room.clone(), rows.clone()].concat()), ends, "{rows:?}");
            assert!(!read(&rows), "the room itself was not read");
        }
    }

    #[test]
    fn a_closed_lobby_and_the_request_pages_replace_the_buttons_behind_them() {
        let bytes = vec![255; 720 * 1280 * 4].into();
        let frame = Frame { frame_id: 1, width: 720, height: 1280, format: uma_core::PixelFormat::Rgba8, captured_at_ms: 1, bytes };
        let mapper = ViewportMapper::from_size(720, 1280).unwrap();
        let line = |text: &str, [x, y, width, height]: [u32; 4]| OcrTextBox {
            text: text.into(), confidence: 0.99, rect_px: uma_core::StageRect { x, y, width, height },
        };
        let read = |task, scene, boxes: &[OcrTextBox]| {
            let mut obs = OwnedDailyObservation { scene, stable: true, primary_action: Some((360, 845)), ..Default::default() };
            let mut controls = ObservedControls::default();
            bind(task, &DailyPage { frame: &frame, mapper: &mapper, boxes }, &mut obs, &mut controls);
            controls.daily_choices.unwrap()
        };
        let mut lobby = vec![line("团队赛事", [300, 829, 120, 32]), line("统计中", [300, 460, 120, 50])];
        let arena = |lobby: &[OcrTextBox]| read(DailyTaskKind::TeamTrials, SceneId::TeamTrials, lobby);
        assert_eq!(arena(&lobby), [(DailyChoice::Arena(ArenaEvidence::Enter), (360, 845))]);
        lobby.push(line("统计期间", [300, 585, 120, 29]));
        assert_eq!(arena(&lobby), [(DailyChoice::Arena(ArenaEvidence::Closed), (0, 0))]);
        let notice = [
            line("道具捐赠请求", [260, 362, 190, 36]), line("距离上次请求未满8小时，", [149, 523, 391, 38]),
            line("无法发送请求。", [211, 600, 221, 40]), line("确定", [320, 816, 82, 39]),
        ];
        assert_eq!(read(DailyTaskKind::ClubShoes, SceneId::ClubHall, &notice),
            [(DailyChoice::Club(ClubEvidence::Refused), (361, 835))]);
        // A pennant the player asked for by hand.
        let open = [
            line("道具捐赠请求", [263, 48, 195, 36]), line("当前道具捐赠请求状况", [241, 124, 241, 27]),
            line("东京英里赛优胜锦旗", [162, 175, 220, 26]), line("关闭", [319, 1164, 83, 39]),
        ];
        assert_eq!(read(DailyTaskKind::ClubShoes, SceneId::ClubHall, &open),
            [(DailyChoice::Club(ClubEvidence::Requested(None)), (360, 1183))]);
    }
}
