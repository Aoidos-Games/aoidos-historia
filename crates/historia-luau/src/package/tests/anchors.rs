mod checkpoint;

use super::*;

pub(super) use super::{managed_path, scene_root};
use crate::{Script, ScriptPhase};
use historia_core::{ApplyError, Intent, Phase};
use yuki_platform::staging::Staging;

const ANCHORS: &str = r#"
[[anchor]]
id = "crossing"
title_key = "scene.title"
choice = "reply"
offer_event = "arrive"
window = { opens = 10, closes = 12, nominal = 10 }
requires = [{ kind = "fact_at_least", fact = "visits", minimum = 0 }]
on_expire = { outcome = "replacement" }
on_invalid = { policy = "system", outcome = "replacement" }
evidence = [{ fiction = true, note = "虚构验证数据" }]

[[anchor.outcomes]]
id = "stay"
option = "stay"
event = "take-route"

[[anchor.outcomes]]
id = "leave"
option = "leave"
event = "leave-route"

[[anchor.outcomes]]
id = "replacement"
event = "stand-in"
"#;

fn world() -> String {
    WORLD.replace(
        r#"events = ["arrive", "leave"]"#,
        r#"events = ["arrive", "leave", "take-route", "leave-route", "stand-in"]"#,
    )
}

fn set_api(root: &Path, version: u32) {
    fs::write(
        root.join(MANIFEST_FILE),
        manifest("1.0.0", SCENE_ENTRY)
            .replace("api_version = 1", &format!("api_version = {version}")),
    )
    .expect("write API version");
}

fn assert_anchor_error(root: &Path, detail: &str) {
    let error = load(root).expect_err("invalid anchors.toml must be rejected");
    let actual = error.to_string();
    assert!(actual.contains(ANCHORS_FILE), "{actual}");
    assert!(actual.contains(detail), "expected {detail:?}, got {actual}");
}

#[test]
fn only_v3_manages_anchor_source_and_hashes_its_original_bytes() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    fs::write(scene_root(&root).join(WORLD_FILE), world()).expect("write anchor world");
    let path = scene_root(&root).join(ANCHORS_FILE);
    for version in [1, 2] {
        set_api(&root, version);
        let before = source_digest(&root, None).expect("hash legacy package");
        fs::write(&path, [0xff]).expect("write unmanaged invalid bytes");
        let (scenario, sources) = load_with_sources(&root, None).expect("load legacy package");
        assert_eq!(scenario.content_digest(), before, "api_version {version}");
        assert_eq!(
            source_digest(&root, None).expect("hash legacy sources"),
            before
        );
        assert_eq!(sources.anchors(), None);
        assert!(
            !sources
                .paths()
                .iter()
                .any(|path| *path == managed_path(ANCHORS_FILE))
        );
        assert_eq!(scenario.world.schedule.len(), 2);
        fs::remove_file(&path).expect("remove unmanaged file");
    }

    set_api(&root, 3);
    let before = source_digest(&root, None).expect("hash v3 package without optional anchor file");
    assert_eq!(
        load(&root)
            .expect("anchors file is optional")
            .content_digest(),
        before
    );
    let anchor_bytes = ANCHORS.replace('\n', "\r\n");
    fs::write(&path, &anchor_bytes).expect("write anchor source with CRLF");
    let (scenario, sources) = load_with_sources(&root, None).expect("load v3 package");
    let digest = scenario.content_digest();
    assert_ne!(digest, before, "optional managed file must change digest");
    assert_eq!(sources.anchors(), Some(anchor_bytes.as_str()));
    assert!(
        sources
            .paths()
            .iter()
            .any(|path| *path == managed_path(ANCHORS_FILE))
    );
    assert_eq!(
        load(&root).expect("load v3 runtime").content_digest(),
        digest
    );
    assert_eq!(source_digest(&root, None).expect("hash v3 sources"), digest);
    fs::write(&path, ANCHORS).expect("write same anchors with LF");
    assert_ne!(
        source_digest(&root, None).expect("hash edited bytes"),
        digest
    );

    let schedule = &scenario.world.schedule;
    assert_eq!(
        (schedule[0].event.as_str(), schedule[0].minute),
        ("anchor-crossing-open", Minute(10))
    );
    assert_eq!(
        (schedule[1].event.as_str(), schedule[1].minute),
        ("anchor-crossing-close", Minute(12))
    );
    assert_eq!(schedule[2].event.as_str(), "arrive");
    assert_eq!(
        scenario
            .world
            .facts
            .get(&Id::new("anchor-crossing-state").expect("valid ID")),
        Some(&Fact::Integer(0))
    );
}

#[test]
fn story_advance_crosses_silent_boundaries_and_keeps_the_offer_eligible() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(ANCHORS_FILE), ANCHORS).expect("write anchors");
    let mut scheduled = world()
        .replace(
            "event = \"arrive\"\nminute = 10",
            "event = \"arrive\"\nminute = 11",
        )
        .replace(
            "event = \"leave\"\nminute = 10",
            "event = \"leave\"\nminute = 13",
        );
    scheduled.push_str("\n[[schedule]]\nevent = \"leave\"\nminute = 15\n");
    fs::write(scene_root(&root).join(WORLD_FILE), scheduled).expect("write story schedule");
    fs::write(
        scene_root(&root).join("script files/main.luau"),
        "return function() return {} end",
    )
    .expect("write rules");
    let scenario = load(&root).expect("load valid anchors");
    let mut session = scenario.new_session(0).expect("start session");
    let mut script = Script::new(&scenario).expect("assemble rules");

    assert_eq!(session.next_event_minute(), Some(Minute(10)));
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("open boundary and reach offer");
    assert_eq!(session.snapshot().minute, Minute(11));
    let Phase::AwaitingChoice {
        instance, choice, ..
    } = session.snapshot().phase.clone()
    else {
        panic!("故事推进应到达锚点选项");
    };
    assert_eq!(choice.as_str(), "reply");
    assert!(matches!(
        session.apply(Intent::AdvanceToStoryPoint, &mut script),
        Err(ApplyError::Domain(DomainError::AdvanceUnavailable))
    ));

    session
        .apply(
            Intent::Choose {
                instance,
                option: Id::new("stay").expect("valid option ID"),
            },
            &mut script,
        )
        .expect("settle anchor");
    assert_eq!(session.next_event_minute(), Some(Minute(12)));
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("process close before the next story event");
    assert_eq!(session.snapshot().minute, Minute(13));
    assert_eq!(session.next_event_minute(), Some(Minute(15)));
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("advance to the remaining story event");
    assert_eq!(session.snapshot().minute, Minute(15));
    assert_eq!(session.next_event_minute(), None);
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("empty queue stays at the current minute");
    assert_eq!(session.snapshot().minute, Minute(15));
}

#[test]
fn story_advance_stops_at_the_moment_from_an_expired_anchor() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(ANCHORS_FILE), ANCHORS).expect("write anchors");
    fs::write(
        scene_root(&root).join(WORLD_FILE),
        world().replace("minute = 10", "minute = 14"),
    )
    .expect("set authored events after the window");
    fs::write(
        scene_root(&root).join("locales/zh-Hans.toml"),
        format!("{DEFAULT_CATALOG}\n\"moment.stand-in\" = \"代办已经出发。\""),
    )
    .expect("write fallback moment");
    fs::write(
        scene_root(&root).join("script files/main.luau"),
        r#"return function(event)
            if event.event == "stand-in" then
                return { { kind = "RecordMoment", key = "moment.stand-in" } }
            end
            return {}
        end"#,
    )
    .expect("write rules");
    let scenario = load(&root).expect("load valid anchors");
    let mut session = scenario.new_session(0).expect("start session");
    let mut script = Script::new(&scenario).expect("assemble rules");

    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("stop when the fallback records a moment");
    assert_eq!(session.snapshot().minute, Minute(12));
    assert_eq!(session.snapshot().timeline.len(), 1);
    assert_eq!(session.snapshot().timeline[0].key, "moment.stand-in");
    assert_eq!(session.next_event_minute(), Some(Minute(14)));
}

#[test]
fn new_world_conditions_require_v3_in_conditional_and_random_rules() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    for rule in [
        "[[conditional]]\nid = \"ready\"\nevent = \"arrive\"",
        "[[random.next]]\nweight = 1\nevent = \"arrive\"",
    ] {
        for condition in [
            r#"{ kind = "fact_at_least", fact = "visits", minimum = -2147483648 }"#,
            r#"{ kind = "fact_at_most", fact = "visits", maximum = 2147483647 }"#,
            r#"{ kind = "relationship_at_most", person = "friend", maximum = 1 }"#,
            r#"{ kind = "minute_before", minute = 4294967295 }"#,
        ] {
            fs::write(
                scene_root(&root).join(WORLD_FILE),
                format!("{WORLD}\n{rule}\nconditions = [{condition}]\n"),
            )
            .expect("write world condition");
            set_api(&root, 2);
            assert!(
                matches!(load(&root), Err(PackageError::Invalid { path, detail })
                if path.ends_with(WORLD_FILE) && detail.contains("requires api_version = 3")),
                "{rule}: {condition}"
            );
            set_api(&root, 3);
            load(&root).expect("v3 must accept the valid condition");
        }
    }
}

#[test]
fn any_and_not_conditions_require_api_version_four_in_world_and_anchors() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let any_cond = r#"{ kind = "any", conditions = [{ kind = "fact_is", fact = "ready", value = true }, { kind = "fact_at_least", fact = "visits", minimum = 2 }] }"#;
    let not_cond =
        r#"{ kind = "not", condition = { kind = "fact_is", fact = "ready", value = true } }"#;

    for rule in [
        "[[conditional]]\nid = \"combinator-rule\"\nevent = \"arrive\"",
        "[[random.pool]]\nevent = \"arrive\"\nweight = 1",
    ] {
        for condition in [any_cond, not_cond] {
            fs::write(
                scene_root(&root).join(WORLD_FILE),
                format!("{WORLD}\n{rule}\nconditions = [{condition}]\n"),
            )
            .expect("write combinator condition");
            set_api(&root, 3);
            assert!(
                matches!(load(&root), Err(PackageError::Invalid { path, detail })
                if path.ends_with(WORLD_FILE) && detail.contains("requires api_version = 4")),
                "{rule}: {condition}"
            );
            set_api(&root, 4);
            load(&root).expect("v4 must accept any/not conditions");
        }
    }

    // 空 any 条件在 v4 也会被领域校验拒绝。
    fs::write(
        scene_root(&root).join(WORLD_FILE),
        format!(
            "{WORLD}\n[[conditional]]\nid = \"empty-any\"\nevent = \"arrive\"\nconditions = [{{ kind = \"any\", conditions = [] }}]\n"
        ),
    )
    .expect("write empty any condition");
    set_api(&root, 4);
    assert!(matches!(
        load(&root),
        Err(PackageError::Domain { path, source: DomainError::InvalidConditionalTrigger { error, .. } })
            if path.ends_with(WORLD_FILE) && matches!(*error, DomainError::EmptyAnyCondition)
    ));

    // 嵌套深度上限沿用 historia_core::MAX_CONDITION_DEPTH，超限时保留触发规则上下文。
    let nest_not = |levels: usize| {
        let mut expr = r#"{ kind = "fact_is", fact = "ready", value = true }"#.to_owned();
        for _ in 0..levels {
            expr = format!(r#"{{ kind = "not", condition = {expr} }}"#);
        }
        expr
    };
    fs::write(
        scene_root(&root).join(WORLD_FILE),
        format!(
            "{WORLD}\n[[conditional]]\nid = \"max-depth\"\nevent = \"arrive\"\nconditions = [{}]\n",
            nest_not(historia_core::MAX_CONDITION_DEPTH)
        ),
    )
    .expect("write max-depth condition");
    set_api(&root, 4);
    load(&root).expect("condition at MAX_CONDITION_DEPTH should load");

    fs::write(
        scene_root(&root).join(WORLD_FILE),
        format!(
            "{WORLD}\n[[conditional]]\nid = \"too-deep\"\nevent = \"arrive\"\nconditions = [{}]\n",
            nest_not(historia_core::MAX_CONDITION_DEPTH + 1)
        ),
    )
    .expect("write too-deep condition");
    assert!(matches!(
        load(&root),
        Err(PackageError::Domain {
            path,
            source: DomainError::InvalidConditionalTrigger { trigger, error },
        }) if path.ends_with(WORLD_FILE)
            && trigger.as_str() == "too-deep"
            && matches!(
                *error,
                DomainError::ConditionDepthExceeded {
                    limit: historia_core::MAX_CONDITION_DEPTH
                }
            )
    ));

    // 锚点 requires 同样按 api_version = 4 门控。
    fs::write(scene_root(&root).join(WORLD_FILE), world()).expect("write anchor world");
    let anchor_toml = ANCHORS.replace(
        r#"requires = [{ kind = "fact_at_least", fact = "visits", minimum = 0 }]"#,
        &format!("requires = [{any_cond}, {not_cond}]"),
    );
    fs::write(scene_root(&root).join(ANCHORS_FILE), anchor_toml).expect("write v4 anchors");
    set_api(&root, 3);
    assert!(matches!(
        load(&root),
        Err(PackageError::Invalid { path, detail })
            if path.ends_with(ANCHORS_FILE) && detail.contains("requires api_version = 4")
    ));
    set_api(&root, 4);
    load(&root).expect("v4 anchors must accept any/not requires");
}

#[test]
fn anchors_require_known_choices_outcomes_catalog_keys_and_valid_windows() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(WORLD_FILE), world()).expect("write anchor world");
    let path = scene_root(&root).join(ANCHORS_FILE);
    for (original, replacement, expected) in [
        (
            "id = \"crossing\"",
            "id = \"bad anchor\"",
            "anchor.id: invalid ID",
        ),
        (
            "title_key = \"scene.title\"",
            "title_key = \"missing\"",
            "unknown title_key",
        ),
        (
            "choice = \"reply\"",
            "choice = \"misspelled\"",
            "unknown choice misspelled",
        ),
        (
            "offer_event = \"arrive\"",
            "offer_event = \"unknown\"",
            "offer_event: unknown event",
        ),
        ("closes = 12", "closes = 10", "opens < closes"),
        ("nominal = 10", "nominal = 9", "opens <= nominal < closes"),
        ("nominal = 10", "nominal = 12", "opens <= nominal < closes"),
        ("nominal = 10", "nominal = 4294967296", "4294967296"),
        (
            "fact = \"visits\"",
            "fact = \"absent\"",
            "requires[0]: undeclared fact absent",
        ),
        (
            "fact = \"visits\"",
            "fact = \"ready\"",
            "requires[0]: value type differs for fact ready",
        ),
        (
            "{ kind = \"fact_at_least\", fact = \"visits\", minimum = 0 }",
            "{ kind = \"relationship_at_most\", person = \"stranger\", maximum = 0 }",
            "requires[0]: undeclared person stranger",
        ),
        (
            "event = \"take-route\"",
            "event = \"typo\"",
            "outcomes.event: unknown event typo",
        ),
        (
            "option = \"stay\"",
            "option = \"skip\"",
            "unknown option skip",
        ),
        (
            "option = \"stay\"",
            "option = \"leave\"",
            "duplicate outcome option leave",
        ),
        (
            "option = \"stay\"",
            "",
            "missing an outcome for option stay",
        ),
        (
            "id = \"leave\"",
            "id = \"stay\"",
            "duplicate outcome ID stay",
        ),
        (
            "on_expire = { outcome = \"replacement\" }",
            "on_expire = { outcome = \"absent\" }",
            "on_expire: unknown outcome absent",
        ),
        (
            "policy = \"system\", outcome = \"replacement\"",
            "policy = \"system\", outcome = \"absent\"",
            "on_invalid: unknown outcome absent",
        ),
        (
            "policy = \"system\", outcome = \"replacement\"",
            "policy = \"end\", key = \"missing\"",
            "on_invalid: unknown ending key",
        ),
        (
            "policy = \"system\", outcome = \"replacement\"",
            "policy = \"end\", key = \"scene.title\", outcome = \"replacement\"",
            "unknown field",
        ),
        (
            "event = \"leave-route\"",
            "event = \"take-route\"",
            "event take-route has conflicting anchor roles",
        ),
        (
            "offer_event = \"arrive\"",
            "offer_event = \"stand-in\"",
            "event stand-in has conflicting anchor roles",
        ),
    ] {
        fs::write(&path, ANCHORS.replace(original, replacement)).expect("write invalid anchors");
        assert_anchor_error(&root, expected);
    }
    let (without_outcomes, _) = ANCHORS
        .split_once("[[anchor.outcomes]]")
        .expect("defined outcomes");
    fs::write(
        &path,
        without_outcomes.replace("evidence =", "outcomes = []\nevidence ="),
    )
    .expect("write empty outcomes");
    assert_anchor_error(&root, "outcomes must contain at least one entry");

    fs::write(&path, format!("{ANCHORS}\n{ANCHORS}")).expect("write duplicate IDs");
    assert_anchor_error(&root, "duplicate anchor ID");
}

#[test]
fn validates_evidence_and_accepts_explicit_drafts() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(WORLD_FILE), world()).expect("write anchor world");
    let path = scene_root(&root).join(ANCHORS_FILE);
    let original = r#"{ fiction = true, note = "虚构验证数据" }"#;
    for (replacement, expected) in [
        ("", "at least one entry"),
        (
            r#"{ fiction = true, note = " " }"#,
            "require a nonblank note",
        ),
        (
            r#"{ claim = "claim", status = "verified" }"#,
            "requires nonblank claim and source",
        ),
        (r#"{ claim = "claim", source = "source" }"#, "and status"),
        (
            r#"{ claim = "claim", source = "source", status = "disputed" }"#,
            "require a nonblank note",
        ),
        (
            r#"{ claim = "claim", source = "source", status = "unknown" }"#,
            "unknown variant",
        ),
    ] {
        fs::write(&path, ANCHORS.replace(original, replacement)).expect("write invalid evidence");
        assert_anchor_error(&root, expected);
    }
    for valid in [
        r#"{ claim = "claim", source = "draft source", status = "pending" }"#,
        r#"{ claim = "claim", source = "source", status = "verified" }"#,
        r#"{ claim = "claim", source = "source", status = "disputed", note = "conflict" }"#,
    ] {
        fs::write(&path, ANCHORS.replace(original, valid)).expect("write valid evidence");
        load(&root).expect("evidence satisfies declared status requirements");
    }
}

#[test]
fn rejects_world_collisions_and_direct_dispatch_of_outcome_events() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(ANCHORS_FILE), ANCHORS).expect("write anchors");
    for (world, expected) in [
        (
            world().replace("visits = 0", "visits = 0\nanchor-crossing-state = 2"),
            "anchor-crossing-state collides",
        ),
        (
            world().replace("\"stand-in\"]", "\"stand-in\", \"anchor-crossing-open\"]"),
            "anchor-crossing-open collides",
        ),
        (
            world().replace("event = \"leave\"", "event = \"stand-in\""),
            "outcome event stand-in is already scheduled",
        ),
        (
            format!(
                "{}\n[[conditional]]\nid = \"start-outcome\"\nevent = \"stand-in\"\nconditions = [{{ kind = \"minute_at_least\", minute = 0 }}]\n",
                world()
            ),
            "outcome event stand-in is already scheduled",
        ),
        (
            format!(
                "{}\n[[random.outcome]]\nevent = \"stand-in\"\nweight = 1\n",
                world()
            ),
            "outcome event stand-in is already scheduled",
        ),
    ] {
        fs::write(scene_root(&root).join(WORLD_FILE), world).expect("write conflicting world");
        assert_anchor_error(&root, expected);
    }
}

#[test]
fn anchors_cannot_share_choice_offer_or_outcome_control() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(
        scene_root(&root).join(WORLD_FILE),
        world().replace("reply = [", "another = [\"stay\", \"leave\"]\nreply = ["),
    )
    .expect("write second choice");
    fs::write(
        scene_root(&root).join("locales/zh-Hans.toml"),
        format!("{DEFAULT_CATALOG}\n\"choice.another\" = \"选择\""),
    )
    .expect("write second prompt");
    let another = ANCHORS.replace("id = \"crossing\"", "id = \"second\"");
    let other_choice = another.replace("choice = \"reply\"", "choice = \"another\"");
    let other_offer = other_choice.replace("offer_event = \"arrive\"", "offer_event = \"leave\"");
    for (conflict, expected) in [
        (another, "choice reply is already controlled"),
        (other_choice, "event arrive has conflicting anchor roles"),
        (
            other_offer,
            "event leave-route has conflicting anchor roles",
        ),
    ] {
        fs::write(
            scene_root(&root).join(ANCHORS_FILE),
            format!("{ANCHORS}\n{conflict}"),
        )
        .expect("write colliding anchor declarations");
        assert_anchor_error(&root, expected);
    }
}

#[test]
fn luau_cannot_write_or_dispatch_managed_anchor_state() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 4);
    fs::write(
        scene_root(&root).join(WORLD_FILE),
        world().replace(
            "event = \"leave\"\nminute = 10",
            "event = \"leave\"\nminute = 0",
        ),
    )
    .expect("schedule unrelated event before the window");
    fs::write(scene_root(&root).join(ANCHORS_FILE), ANCHORS).expect("write valid anchors");
    for (command, target) in [
        (
            r#"{ kind = "SetFact", fact = "anchor-crossing-state", value = 2 }"#,
            "anchor-crossing-state",
        ),
        (
            r#"{ kind = "AdjustFact", fact = "anchor-crossing-state", delta = 1 }"#,
            "anchor-crossing-state",
        ),
        (
            r#"{ kind = "ScheduleEvent", event = "anchor-crossing-close", minute = 0 }"#,
            "anchor-crossing-close",
        ),
        (
            r#"{ kind = "ScheduleEvent", event = "stand-in", minute = 0 }"#,
            "stand-in",
        ),
        (r#"{ kind = "OfferChoice", choice = "reply" }"#, "reply"),
    ] {
        fs::write(
            scene_root(&root).join("script files/main.luau"),
            format!(
                r#"return function()
                return {{ {{ kind = "SetFact", fact = "visits", value = 1 }}, {command} }}
                end"#
            ),
        )
        .expect("write attempted override");
        let scenario = load(&root).expect("load scenario with runtime-only rule check");
        let mut script = Script::new(&scenario).expect("compile script");
        let mut session = scenario.new_session(0).expect("start session");
        let before = session.checkpoint();
        let error = session
            .apply(Intent::AdvanceTo(Minute(0)), &mut script)
            .expect_err("managed state changes must be rejected");
        assert!(
            matches!(&error, ApplyError::Rules { event, error }
                if event.as_str() == "leave"
                && error.phase == ScriptPhase::Decode
                && error.technical_detail().contains(target)),
            "{error}"
        );
        assert_eq!(session.checkpoint(), before, "{command}");
    }
}
