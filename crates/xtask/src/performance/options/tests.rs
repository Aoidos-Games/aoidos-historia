use super::*;

#[test]
fn defaults_to_twenty_samples_and_both_scales() -> Result {
    let options = parse(&[])?;
    assert_eq!(options.samples, 20);
    assert_eq!(options.scales, vec![SMALL, MEDIUM]);
    Ok(())
}

#[test]
fn samples_accept_both_boundaries_and_arbitrary_order() -> Result {
    assert_eq!(parse(&["--samples", "1"])?.samples, 1);
    assert_eq!(
        parse(&["--scale", "none", "--samples", "1000"])?.samples,
        1000
    );
    Ok(())
}

#[test]
fn scale_choices_select_expected_runs() -> Result {
    assert!(parse(&["--scale", "none"])?.scales.is_empty());
    assert_eq!(parse(&["--scale", "small"])?.scales, vec![SMALL]);
    assert_eq!(parse(&["--scale", "medium"])?.scales, vec![MEDIUM]);
    Ok(())
}

#[test]
fn single_scale_overrides_any_subset_and_keeps_name() -> Result {
    let options = parse(&[
        "--timeline",
        "0",
        "--pool",
        "10000",
        "--scale",
        "small",
        "--facts",
        "1",
        "--relationships",
        "0",
        "--rules",
        "0",
    ])?;
    assert_eq!(
        options.scales,
        vec![Scale {
            name: "small",
            facts: 1,
            relationships: 0,
            rules: 0,
            pool: 10_000,
            timeline: 0,
        }]
    );
    Ok(())
}

#[test]
fn custom_scale_values_accept_each_documented_boundary() -> Result {
    let low = parse(&[
        "--scale",
        "small",
        "--facts",
        "1",
        "--relationships",
        "0",
        "--rules",
        "0",
        "--pool",
        "0",
        "--timeline",
        "0",
    ])?;
    assert_eq!(low.scales[0].facts, 1);
    assert_eq!(low.scales[0].relationships, 0);
    assert_eq!(low.scales[0].rules, 0);
    assert_eq!(low.scales[0].pool, 0);
    assert_eq!(low.scales[0].timeline, 0);
    let high = parse(&[
        "--scale",
        "medium",
        "--facts",
        "10000",
        "--relationships",
        "10000",
        "--rules",
        "10000",
        "--pool",
        "10000",
        "--timeline",
        "100000",
    ])?;
    assert_eq!(high.scales[0].facts, 10_000);
    assert_eq!(high.scales[0].relationships, 10_000);
    assert_eq!(high.scales[0].rules, 10_000);
    assert_eq!(high.scales[0].pool, 10_000);
    assert_eq!(high.scales[0].timeline, 100_000);
    Ok(())
}

#[test]
fn rejects_invalid_or_ambiguous_arguments() -> Result {
    for (args, fragment) in [
        (&["--samples", "0"][..], "--samples 应为 1 到 1000"),
        (&["--samples", "1001"][..], "--samples 应为 1 到 1000"),
        (&["--samples", "missing"][..], "--samples 应为 1 到 1000"),
        (&["--scale"][..], "缺少值"),
        (&["--scale", "huge"][..], "--scale 应为"),
        (&["--samples", "2", "--samples", "3"][..], "--samples 重复"),
        (
            &["--scale", "small", "--scale", "medium"][..],
            "--scale 重复",
        ),
        (
            &["--scale", "small", "--facts", "0"][..],
            "--facts 应为 1 到 10000",
        ),
        (
            &["--scale", "small", "--facts", "10001"][..],
            "--facts 应为 1 到 10000",
        ),
        (
            &["--scale", "small", "--timeline", "100001"][..],
            "--timeline 应为 0 到 100000",
        ),
        (
            &["--scale", "small", "--pool", "nope"][..],
            "--pool 应为 0 到 10000",
        ),
        (
            &["--scale", "small", "--pool", "0", "--pool", "1"][..],
            "--pool 重复",
        ),
        (&["--facts", "1"][..], "明确指定单档"),
        (&["--scale", "both", "--facts", "1"][..], "明确指定单档"),
        (&["--scale", "none", "--facts", "1"][..], "明确指定单档"),
        (&["--unknown", "5"][..], "未知参数"),
        (&["unexpected"][..], "未知参数"),
    ] {
        let error = parse(args)
            .err()
            .ok_or_else(|| format!("参数 {args:?} 应被拒绝"))?
            .to_string();
        assert!(
            error.contains(fragment),
            "参数 {args:?} 的错误应包含 {fragment:?}，实际为：{error}"
        );
    }
    Ok(())
}
