use std::error::Error;
use std::fs;

use historia_core::Phase;
use historia_luau::load;

use crate::scenario_source::LocalScenarios;
use yuki_platform::staging::Staging;

use super::*;
use crate::session_host::tests::wait_for_host;

#[test]
fn preview_keeps_the_host_transition_and_rolled_back_callback_separate()
-> Result<(), Box<dyn Error>> {
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/anchor-window"
    ));
    let scratch = Staging::create(&std::env::temp_dir(), "historia-preview-anchor")?;
    let scene = scratch.path().join("scenes/main");
    fs::create_dir_all(scene.join("locales"))?;
    for file in [
        "scenario.toml",
        "scenes/main/world.toml",
        "scenes/main/anchors.toml",
        "scenes/main/locales/en.toml",
        "scenes/main/locales/zh-Hans.toml",
        "scenes/main/locales/zh-Hant.toml",
    ] {
        fs::copy(fixture.join(file), scratch.path().join(file))?;
    }
    fs::write(
        scene.join("main.luau"),
        r#"
return function(event)
    if event.event == "approve-permit" then
        return { { kind = "RecordMoment", key = "moment.unlisted" } }
    end
    return {}
end
"#,
    )?;
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    assert_eq!(
        host.preview_prepared(Arc::new(load(scratch.path())?), true)?,
        Page::Loading
    );
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::AdvanceTo("6".to_owned()), Page::InSession);
    host.wait_for_simulation()?;
    let before = host.test_checkpoint()?;
    let Phase::AwaitingChoice { instance, .. } = before.snapshot.phase else {
        return Err("缺少锚点选择".into());
    };
    host.handle(
        &Action::Choose(instance, Id::new("stamp")?),
        Page::InSession,
    );
    host.wait_for_simulation()?;

    let trace = host.take_preview_trace_update().ok_or("缺少试玩轨迹")?;
    let parent = trace
        .iter()
        .position(|line| line == "6 · offer-permit ← – · Host · Rolled back")
        .ok_or("缺少已回滚的宿主选择轨迹")?;
    assert_eq!(trace[parent + 1], "  permit → stamp");
    assert!(trace[parent + 2].starts_with("  1 SetFact {"));
    assert_eq!(
        trace[parent + 3],
        "6 · approve-permit ← offer-permit · Rolled back"
    );
    assert!(trace[parent + 4].starts_with("  1 RecordMoment {"));
    assert_eq!(
        host.error.as_deref(),
        Some(
            "Invalid event command · approve-permit #1 · Unknown message key · \"moment.unlisted\""
        )
    );
    assert_eq!(host.test_checkpoint()?, before);
    Ok(())
}

#[test]
fn preview_batches_bound_details_and_preserve_the_seed() {
    let mut console = PreviewConsole::default();
    console.start_run(7);
    let mut batch = TraceBatch::default();
    for index in 0..=TRACE_DETAILS {
        batch.record(&[], Some(format!("错误 {index} {}", "界".repeat(1025))));
    }
    assert_eq!(batch.trace.len(), TRACE_DETAILS);
    console.append(batch);
    let mut last = TraceBatch::default();
    last.record(&[], Some("最后一条".to_owned()));
    console.append(last);
    let lines = console
        .take_trace_update(UiLocale::English)
        .unwrap_or_default();
    assert_eq!(lines.len(), TRACE_DETAILS + 1);
    assert_eq!(lines[0], "#1 · seed 7");
    assert!(lines[1].starts_with("Rolled back · 错误 2 "));
    assert_eq!(lines[1].chars().count(), MAX_TRACE_CHARACTERS + 1);
    assert_eq!(lines[TRACE_DETAILS], "Rolled back · 最后一条");
}
