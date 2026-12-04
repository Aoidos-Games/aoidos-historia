//! 剧本目录加载与 Luau 规则宿主。

mod locale;
mod package;
mod scene;
mod script;
#[cfg(test)]
mod test_support;
mod verification;
pub mod workshop;

pub use locale::{locale_preferences, normalize_locale};
pub use package::{
    PackageError, Scenario, ScenarioSummary, choice_key, discover, load, option_key,
};
pub use script::{Script, ScriptError, ScriptPhase};
pub use verification::{
    RunEvent, RunMoment, RunReport, RunStop, drive_scenario, measure_coverage,
    measure_coverage_with_seed, run_scenario,
};
