pub mod sim_world;

macro_rules! suite_tests {
    ($($name:ident),+) => {$(
        #[test]
        fn $name(){
            let suite=sim_world::SUITES.iter().find(|s|s.name==stringify!($name)).unwrap();
            sim_world::run_suite(suite);
        }
    )+};
}
suite_tests!(
    uaf_training_and_factor_selection,
    extended_prep_flow,
    pure_vision_multires_closure,
    daily_seven_tasks_and_reset,
    story_and_club_tools,
    ops_profiles_adb_webhook_chaos
);
