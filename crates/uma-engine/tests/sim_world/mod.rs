mod harness;
mod renderer;
mod world;

// Keep frame observations alive throughout the router call.
macro_rules! route {
    ($sim:expr,$cfg:expr,|$ctx:ident| {$($body:tt)*}) => {{
        let observation=$sim.view();
        let mut $ctx=observation.context($cfg);
        $($body)*
        $sim.decide(&$ctx)
    }};
}

mod career;
mod daily;
mod economy;
mod ops;
mod prep;
mod results;
mod skill_shop;
mod standalone;
mod vision;

pub use harness::{Counts, Size};
pub const SIZES: [Size; 2] = [(720, 1280), (2160, 3840)];
pub struct Suite {
    pub name: &'static str,
    pub run: fn(Size) -> Counts,
}
pub const SUITES: [Suite; 6] = [
    Suite { name: "uaf_training_and_factor_selection", run: results::training },
    Suite {
        name: "extended_prep_flow",
        run: prep::run,
    },
    Suite {
        name: "pure_vision_multires_closure",
        run: vision::run,
    },
    Suite {
        name: "daily_seven_tasks_and_reset",
        run: daily::run,
    },
    Suite {
        name: "story_and_club_tools",
        run: standalone::run,
    },
    Suite {
        name: "ops_profiles_adb_webhook_chaos",
        run: ops::run,
    },
];
pub fn run_suite(suite: &Suite) -> Counts {
    let mut total = Counts::default();
    for size in SIZES {
        total += (suite.run)(size);
    }
    total
}
