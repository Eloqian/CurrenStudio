//! Downstream lists share the same scrollbar contract as the skill shop.
use uma_vision::{ObservedScrollbar, skill_scan::ScrollbarState};

#[test]
fn legacy_edges_and_observed_thumbs_preserve_list_evidence() {
    use ScrollbarState::{Bar, NoBar, Unknown};
    assert_eq!(ScrollbarState::default(), Unknown);
    let mut edges = ObservedScrollbar::default();
    assert_eq!(edges.effective_state(), Unknown);
    edges.at_top = true;
    assert_eq!(
        edges.effective_state(),
        Bar {
            at_top: true,
            at_bottom: false
        }
    );
    edges.at_bottom = true;
    assert_eq!(edges.effective_state(), NoBar);
    edges.at_top = false;
    assert_eq!(
        edges.effective_state(),
        Bar {
            at_top: false,
            at_bottom: true
        }
    );

    let middle = ObservedScrollbar {
        has_bar: true,
        at_top: false,
        at_bottom: false,
        thumb_y_norm: Some(0.5),
    };
    assert_eq!(
        middle.effective_state(),
        Bar {
            at_top: false,
            at_bottom: false
        }
    );
}
