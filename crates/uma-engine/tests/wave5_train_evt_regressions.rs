use uma_brain::event_advisor::ObservedEvent;
use uma_brain::{EventAdvisor, EventQuery, GameCatalog};
use uma_core::{EventChoiceConfig, EventRewardMode, StageRect};
use uma_vision::{ButtonHit, OcrTextBox, button_probe::event_choice_rows};

fn button(slot: u32) -> ButtonHit {
    let y = 20 * slot;
    ButtonHit {
        bounds_px: StageRect {
            x: 0,
            y,
            width: 40,
            height: 16,
        },
        tap_center: (20, y + 8),
        label: None,
    }
}

#[test]
fn event_rows_keep_padding_and_wrapped_labels_separate_from_ordinals() {
    let part = |y, text: &str| OcrTextBox {
        text: text.into(),
        confidence: 0.95,
        rect_px: StageRect {
            x: 2,
            y,
            width: 10,
            height: 4,
        },
    };
    let boxes = [part(49, "line"), part(41, "second")];
    for n in 1..=5 {
        let start = 5 - n;
        let mut hits: Vec<_> = (0..5)
            .map(|i| (i >= start).then(|| button(i as u32)))
            .collect();
        let span = Some(start..5);
        assert!(event_choice_rows(&hits, None, &boxes, 0.9).is_none());
        let rows = event_choice_rows(&hits, span.clone(), &boxes, 0.9).unwrap();
        assert_eq!(rows.len(), n);
        assert_eq!((rows[0].slot, rows[0].ordinal), (start, 0));
        let q = EventQuery {
            available_choices: rows.iter().map(|r| r.ordinal).collect(),
            ..Default::default()
        };
        let decision = EventAdvisor::advise_observed(
            &GameCatalog::default(),
            &q,
            &[],
            &EventChoiceConfig::default(),
            EventRewardMode::AlwaysSecond,
            ObservedEvent {
                row_count: Some(rows.len()),
                ..Default::default()
            },
        );
        let chosen = &rows[decision.select_index.unwrap() as usize];
        assert_eq!(chosen.slot, start + usize::from(n > 1));
        assert_eq!(chosen.tap.1, (20 * chosen.slot + 8) as i32);
        if n == 4 {
            assert_eq!(chosen.label.as_deref(), Some("secondline"));
            assert_eq!(rows[0].label, None);
        }
        for lost in start..5 {
            hits[lost] = None;
            assert!(event_choice_rows(&hits, span.clone(), &boxes, 0.9).is_none());
            hits[lost] = Some(button(lost as u32));
        }
        if start > 0 {
            hits[0] = Some(button(0));
            assert!(event_choice_rows(&hits, span, &boxes, 0.9).is_none());
        }
    }
}

