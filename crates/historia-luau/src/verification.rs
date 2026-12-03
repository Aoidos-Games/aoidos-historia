//! 通过实际会话推进采集脚本可执行行和命中次数。

use std::collections::BTreeMap;
use std::error::Error;

use historia_core::{Id, Intent, Phase, Session};

use crate::{Scenario, Script};

const MAX_STEPS: usize = 1_024;

/// 从新会话开始，按待处理事件顺序推进，并按给定次序消费玩家选项。
///
/// # Errors
/// 包构建、规则执行或选择序列不匹配时返回诊断。脚本始终经过正式的会话入口。
pub fn measure_coverage(
    scenario: &Scenario,
    choices: &[&str],
) -> Result<BTreeMap<u32, u64>, Box<dyn Error>> {
    let mut session = Session::new(scenario.world.clone())?;
    let mut script = Script::with_coverage(scenario)?;
    let mut remaining = choices.iter();
    for _ in 0..MAX_STEPS {
        let intent = match &session.snapshot().phase {
            Phase::Running => session.next_event_minute().map(Intent::AdvanceTo),
            Phase::AwaitingChoice {
                instance, choice, ..
            } => {
                let option = remaining
                    .next()
                    .ok_or_else(|| format!("覆盖率用例缺少选择 {choice} 的选项"))?;
                Some(Intent::Choose {
                    instance: *instance,
                    option: Id::new(*option)?,
                })
            }
            Phase::Ended { .. } => None,
        };
        let Some(intent) = intent else {
            if let Some(unused) = remaining.next() {
                return Err(format!("覆盖率用例包含未消费选项 {unused}").into());
            }
            return Ok(script.coverage().clone());
        };
        session.apply(intent, &mut script)?;
    }
    Err(format!("覆盖率用例超过 {MAX_STEPS} 步").into())
}
