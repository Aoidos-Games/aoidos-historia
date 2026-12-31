use super::*;

#[test]
fn callback_share_handles_zero_and_fractional_totals() {
    assert_eq!(share(Duration::ZERO, Duration::ZERO), 0.0);
    assert_eq!(share(Duration::from_secs(1), Duration::from_secs(8)), 12.5);
}

#[cfg(not(miri))]
mod with_vm {
    #![allow(clippy::expect_used, reason = "检查故意构造的不一致走法及其诊断")]

    use super::*;
    use crate::performance::{FIXTURE, FIXTURE_SCENE};
    use std::path::Path;

    fn fixture(size: usize) -> Result<Fixture> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(FIXTURE);
        let base = historia_luau::load_scene_named(&path, Some(FIXTURE_SCENE))?;
        Fixture::new(
            &base,
            Scale {
                name: "small",
                facts: 1 + size,
                relationships: size,
                rules: size,
                pool: size,
                timeline: size,
            },
        )
    }

    #[test]
    #[ignore = "本地按需核对性能夹具与实际 VM 走法"]
    fn recovery_and_timing_cover_empty_single_and_ordered_triggers() -> Result {
        for (size, callbacks) in [(0, 16), (1, 19), (4, 20)] {
            let fixture = fixture(size)?;
            verify_recovery(&fixture)?;
            let mut session = fixture.scenario.restore_session(fixture.initial.clone())?;
            let mut script = TimedScript {
                script: Script::new(&fixture.scenario)?,
                callbacks: Timer::new(),
            };
            let mut samples = Samples::default();
            samples.measure(&mut session, &mut script)?;
            verify_result(&fixture, &session.checkpoint())?;
            assert_eq!(samples.callbacks.calls, callbacks, "规模 {size} 的回调数");
            assert_eq!(samples.intents.len(), 16);
            assert_eq!(samples.first.len(), 1);
            assert_eq!(samples.frames.len(), 2);
            assert_eq!(samples.routes.len(), 1);
        }
        Ok(())
    }

    #[test]
    #[ignore = "本地按需核对性能夹具与实际 VM 走法"]
    fn rejects_changed_event_order_even_with_the_same_ending() -> Result {
        let mut fixture = fixture(4)?;
        let first = fixture.initial.snapshot.timeline.len() + 4;
        fixture.expected.snapshot.timeline.swap(first, first + 1);
        let error = verify_recovery(&fixture).expect_err("调换两个同分钟事件应拒绝");
        assert!(error.to_string().contains("事件顺序"), "{error}");
        Ok(())
    }

    #[test]
    #[ignore = "本地按需核对性能夹具与实际 VM 走法"]
    fn rejects_wrong_random_state_with_the_same_snapshot() -> Result {
        let fixture = fixture(4)?;
        let mut actual = fixture.expected.clone();
        actual.rng = fixture.initial.rng.clone();
        let error = verify_result(&fixture, &actual).expect_err("只核对可见快照会漏掉随机状态错误");
        assert!(error.to_string().contains("终态与预期不同"), "{error}");
        Ok(())
    }
}
