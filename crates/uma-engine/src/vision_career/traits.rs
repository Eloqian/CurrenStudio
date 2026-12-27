use crate::ObservedControls;

pub(crate) fn sync_persisted_traits(
    max_vital: &mut Option<u16>,
    is_qie_zhe: &mut Option<bool>,
    b: &mut crate::vision_career::VisionTurnBundle,
    controls: &ObservedControls,
) -> bool {
    let mut changed = false;
    fn sync_opt<T: Copy + PartialEq>(persisted: &mut Option<T>, obs: Option<T>, dst: &mut Option<T>, changed: &mut bool) {
        if let Some(v) = obs { *persisted = Some(v); }
        let next = obs.or(*persisted);
        if next.is_some() && *dst != next {
            *dst = next;
            *changed = true;
        }
    }
    sync_opt(max_vital, controls.max_vital_reading(), &mut b.max_vital, &mut changed);
    sync_opt(is_qie_zhe, controls.observed_is_qie_zhe, &mut b.is_qie_zhe, &mut changed);
    changed
}
