#[path = "../tests/sim_world/mod.rs"]
mod sim_world;

fn main() {
    let mut total = sim_world::Counts::default();
    let mut passed = 0;
    for suite in &sim_world::SUITES {
        if let Ok(counts) = std::panic::catch_unwind(|| sim_world::run_suite(suite)) {
            println!(
                "PASS {:32} {:4} steps  {:4} gestures",
                suite.name, counts.steps, counts.gestures
            );
            total += counts;
            passed += 1;
        } else {
            eprintln!("FAIL {}", suite.name);
        }
    }
    let sizes: Vec<_> = sim_world::SIZES
        .iter()
        .map(|(w, h)| format!("{w}x{h}"))
        .collect();
    println!(
        "suites_passed: {passed} / {} | {} steps | {} gestures | {}",
        sim_world::SUITES.len(),
        total.steps,
        total.gestures,
        sizes.join(", ")
    );
    println!(
        "{}",
        serde_json::json!({"suites_passed":passed,"suites_total":sim_world::SUITES.len(),
        "total_steps_simulated":total.steps,"total_gestures_verified":total.gestures,"resolutions_tested":sizes})
    );
    if passed != sim_world::SUITES.len() {
        std::process::exit(1);
    }
}
