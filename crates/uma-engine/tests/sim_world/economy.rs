use super::harness::Delta;
use std::collections::BTreeMap;
use uma_core::{DeviceError, SceneId, SceneId::*};

/// Game-side tariffs, inventories and rewards. Only the physical control and
/// current board state reach this function. The executor's ledger is independent.
pub fn activate(
    scene: SceneId,
    slot: usize,
    b: &BTreeMap<&str, i32>,
) -> Result<Vec<Delta>, DeviceError> {
    let changes = match (scene, slot) {
        (Training, 0..=4) => {
            let gain = [
                "speed_gains",
                "stamina_gains",
                "power_gains",
                "guts_gains",
                "wit_gains",
            ][slot];
            vec![
                ("turn", i32::from(b["turn"] < b["turn_limit"])),
                ("pt", b["training_pt"]),
                ("trainings", 1),
                (gain, 1),
            ]
        }
        (FactorResult, 1) => vec![("free_rolls", -1), ("lottery", 1), ("marked", -b["marked"])],
        (FactorConfirm, 2) => vec![("rolls", -1), ("tp", -10), ("lottery", 1)],
        (StaminaRecovery, 1) => vec![("drinks", -1), ("rp", 1)],
        (StaminaRecovery, 2) => vec![("drinks", -1), ("tp", 30)],
        (StaminaRecovery, 3) => vec![("carrots", -10), ("tp", 30)],
        (LimitedShop, 1) => vec![("coins", -15), ("books", 1)],
        _ => {
            return Err(DeviceError::InvalidInput(format!(
                "no purchase at {scene:?} slot {slot}"
            )));
        }
    };
    Ok(changes)
}
