//! 合成会话只改变内存中的副本。加载的包摘要和规模夹具摘要分别报告。

use std::collections::BTreeMap;

use historia_core::{
    Condition, ConditionalTrigger, Fact, Id, Minute, Moment, Phase, Schedule, SessionCheckpoint,
    TriggerRules, WeightedEvent, World,
};
use historia_luau::Scenario;
use yuki_xtask::tools::sha256_bytes;

use super::{INTENTS, SEED, Scale};
use crate::Result;

const ENTRY: &str = r#"
return function(event, context)
    local tick = event.event == "tick"
    local previous = if tick then event.minute - 1 else event.minute
    assert(context.facts.f0 == previous)
    assert(context.relationships.p0 == nil or context.relationships.p0 == previous)

    local commands = { { kind = "RecordMoment", key = event.event } }
    if tick then
        table.insert(commands, { kind = "AdjustFact", fact = "f0", delta = 1 })
        if context.relationships.p0 ~= nil then
            table.insert(commands, { kind = "AdjustRelationship", person = "p0", delta = 1 })
        end
        if event.minute == 6 or event.minute == 12 then
            table.insert(commands, { kind = "DrawEvent", pool = "lottery" })
        elseif event.minute == 16 then
            table.insert(commands, { kind = "EndSession", key = "finish" })
        end
    end
    return commands
end
"#;

pub(super) struct Fixture {
    pub scenario: Scenario,
    pub initial: SessionCheckpoint,
    pub expected: SessionCheckpoint,
    pub digest: String,
}

impl Fixture {
    pub fn new(base: &Scenario, scale: Scale) -> Result<Self> {
        let mut scenario = base.clone();
        scenario.api_version = 4;
        scenario.source = ENTRY.to_owned();
        scenario.world = world(scale)?;
        scenario.triggers = triggers(scale)?;
        let mut initial = scenario.new_session(SEED)?.checkpoint();
        initial.snapshot.timeline = vec![moment(0, "history"); scale.timeline];

        // 内容涵盖命令、声明、条件、权重和完整起点。原始包的摘要仅标识模板。
        let mut content = format!(
            "api={}\n{ENTRY}\n{:?}\n{:?}\n",
            scenario.api_version, scenario.world, scenario.triggers
        )
        .into_bytes();
        serde_json::to_writer(&mut content, &initial)?;
        let digest = sha256_bytes(&content);
        let expected = expected_result(initial.clone(), scale)?;
        Ok(Self {
            scenario,
            initial,
            expected,
            digest,
        })
    }
}

fn world(scale: Scale) -> Result<World> {
    let protagonist = Id::new("hero")?;
    let relationships = (0..scale.relationships)
        .map(|i| Ok((Id::new(format!("p{i}"))?, 0)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let facts = (0..scale.facts)
        .map(|i| Ok((Id::new(format!("f{i}"))?, Fact::Integer(0))))
        .collect::<Result<_>>()?;
    let events = ["tick", "first", "second", "left", "right"]
        .into_iter()
        .map(Id::new)
        .collect::<std::result::Result<_, _>>()?;
    let schedule = (1..=INTENTS)
        .map(|i| {
            Ok(Schedule {
                event: Id::new("tick")?,
                minute: Minute(i),
            })
        })
        .collect::<Result<_>>()?;
    Ok(World {
        people: relationships
            .keys()
            .chain([&protagonist])
            .cloned()
            .collect(),
        protagonist,
        facts,
        relationships,
        events,
        schedule,
        choices: BTreeMap::new(),
        messages: [
            "history", "tick", "first", "second", "left", "right", "finish",
        ]
        .map(String::from)
        .into(),
    })
}

fn dormant(index: usize, scale: Scale) -> Result<Condition> {
    Ok(Condition::FactAtLeast {
        fact: Id::new(format!("f{}", index % scale.facts))?,
        minimum: i32::MAX,
    })
}

fn triggers(scale: Scale) -> Result<TriggerRules> {
    let mut conditional = Vec::with_capacity(scale.rules);
    for i in 0..scale.rules {
        // 末尾两条在同一次提交命中，按声明顺序与按 ID 排序会得到相反的结果。
        let (id, event, condition) = match scale.rules - i {
            2 => (
                Id::new("z_first")?,
                "first",
                Condition::FactAtLeast {
                    fact: Id::new("f0")?,
                    minimum: 4,
                },
            ),
            1 => (
                Id::new("a_second")?,
                "second",
                Condition::MinuteAtLeast(Minute(4)),
            ),
            _ => (Id::new(format!("rule{i}"))?, "first", dormant(i, scale)?),
        };
        conditional.push(ConditionalTrigger {
            id,
            event: Id::new(event)?,
            conditions: vec![condition],
        });
    }

    // 仅末尾两项合格，规模加大时仍取同样的两张票。空池不消费随机数。
    let mut candidates = Vec::with_capacity(scale.pool);
    for i in 0..scale.pool {
        let remaining = scale.pool - i;
        candidates.push(WeightedEvent {
            event: Some(Id::new(if remaining == 1 { "right" } else { "left" })?),
            weight: 1,
            conditions: if remaining > 2 {
                vec![dormant(i, scale)?]
            } else {
                vec![]
            },
        });
    }
    Ok(TriggerRules {
        conditional,
        pools: [(Id::new("lottery")?, candidates)].into(),
    })
}

fn moment(minute: u32, key: &str) -> Moment {
    Moment {
        minute: Minute(minute),
        key: key.to_owned(),
    }
}

// 独立写出已知走法的检查点，不以待测实现跑出的首个样本充当期望值。
fn expected_result(mut result: SessionCheckpoint, scale: Scale) -> Result<SessionCheckpoint> {
    let snapshot = &mut result.snapshot;
    snapshot.minute = Minute(INTENTS);
    snapshot.phase = Phase::Ended {
        key: "finish".to_owned(),
    };
    let ticks = i32::try_from(INTENTS)?;
    snapshot.facts.insert(Id::new("f0")?, Fact::Integer(ticks));
    if scale.relationships != 0 {
        snapshot.relationships.insert(Id::new("p0")?, ticks);
    }
    result.pending.clear();
    for minute in 1..=INTENTS {
        snapshot.timeline.push(moment(minute, "tick"));
        if minute == 4 {
            if scale.rules >= 2 {
                snapshot.timeline.push(moment(minute, "first"));
                result.triggered.insert(Id::new("z_first")?);
            }
            if scale.rules >= 1 {
                snapshot.timeline.push(moment(minute, "second"));
                result.triggered.insert(Id::new("a_second")?);
            }
        }
        if scale.pool != 0 && matches!(minute, 6 | 12) {
            let key = if minute == 6 || scale.pool == 1 {
                "right"
            } else {
                "left"
            };
            snapshot.timeline.push(moment(minute, key));
        }
    }
    // 版本 1、种子 7 的两次抽票依次为 1、0。单候选也消费两次。
    if scale.pool != 0 {
        result.rng.as_mut().ok_or("随机池缺少初始状态")?.state = 4_354_685_564_936_845_361;
    }
    result.next_sequence +=
        u64::try_from(scale.rules.min(2))? + if scale.pool == 0 { 0 } else { 2 };
    Ok(result)
}
