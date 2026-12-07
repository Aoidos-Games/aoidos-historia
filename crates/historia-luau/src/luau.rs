//! 剧本目录加载与 Luau 规则宿主。

mod anchors;
mod locale;
mod package;
mod scene;
mod script;
#[cfg(test)]
mod test_support;
mod verification;

pub use locale::{locale_preferences, normalize_locale};
pub use package::{
    ANCHORS_FILE, LOCALE_DIR, MANIFEST_FILE, MAX_TEXT_BYTES, PackageError, PackageSources,
    SCENE_FILE, SCENES_DIR, SCHEMA_VERSION, STAGING_DIR, Scenario, ScenarioSummary, TomlError,
    WORLD_FILE, choice_key, discover, load, load_all, load_scene, load_scene_named,
    load_with_sources, option_key, source_digest,
};
pub use scene::{Placement, Prefab, Scene};
pub use script::{Script, ScriptError, ScriptPhase};
pub use verification::{
    RunEvent, RunMoment, RunReport, RunStop, drive_scenario, measure_coverage,
    measure_coverage_with_seed, run_scenario,
};
