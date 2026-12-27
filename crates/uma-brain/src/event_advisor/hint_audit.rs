use super::*;
use std::collections::BTreeMap;

#[test]
fn shipped_event_hints() {
    let cat = crate::game_data::fixture::packaged_catalog();
    let mut ids = BTreeMap::new();
    for multi in [false, true] {
        let mut named = 0;
        let mut resolved = 0;
        let mut outcomes = 0;
        let mut known = 0;
        let mut ocr_resolved = 0;
        let mut ocr_known = 0;
        for event in cat
            .events
            .values()
            .filter(|e| !multi || e.choices.len() > 1)
        {
            for choice in event.choices.iter().flatten() {
                for names in std::iter::once(&choice.skill_names)
                    .chain(choice.failure.iter().map(|f| &f.skill_names))
                    .filter(|names| !names.is_empty())
                {
                    outcomes += 1;
                    let before = (ocr_resolved, resolved);
                    for name in names {
                        named += 1;
                        let (ocr, hint) = *ids.entry(name).or_insert_with(|| {
                            (
                                cat.find_skill_by_ocr(name, true).is_some(),
                                cat.resolve_event_skill_hint(name).is_some(),
                            )
                        });
                        ocr_resolved += usize::from(ocr);
                        resolved += usize::from(hint);
                    }
                    ocr_known += usize::from(ocr_resolved > before.0);
                    known += usize::from(resolved > before.1);
                }
            }
        }
        println!(
            "multi={multi} names={ocr_resolved}->{resolved}/{named} outcomes={ocr_known}->{known}/{outcomes}"
        );
        assert!(resolved * 100 > named * 85 && known * 100 > outcomes * 85);
    }
    for &(title, aliases) in skill_aliases::ALIASES {
        for alias in aliases {
            assert_eq!(
                cat.resolve_event_skill_hint(alias).map(|s| s.name.as_str()),
                Some(title),
                "{alias}"
            );
        }
    }
    let mut query = EventQuery {
        event_id: Some(830173001),
        available_choices: vec![0, 1],
        curated_skill_ids: vec![200381],
        ..Default::default()
    };
    let choose =
        |q: &EventQuery| EventAdvisor::advise(cat, q, &EventChoiceConfig::default()).select_index;
    assert_eq!(choose(&query), Some(1));
    query.banned_skill_ids.push(200381);
    assert_eq!(choose(&query), Some(0));
}
