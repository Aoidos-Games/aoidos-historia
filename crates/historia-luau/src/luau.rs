//! 剧本目录加载与 Luau 规则宿主。

mod locale;
mod package;
mod script;
mod verification;
pub mod workshop;

pub use locale::{locale_preferences, normalize_locale};
pub use package::{
    PackageError, Scenario, ScenarioSummary, choice_key, discover, load, option_key,
};
pub use script::{Script, ScriptError, ScriptPhase};
pub use verification::measure_coverage;
