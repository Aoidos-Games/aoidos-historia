use crate::Result;

use super::{Lines, parse_coverage};

#[test]
fn counts_distinct_lines_in_each_file() -> Result {
    let fixtures = ["alpha.luau", "beta.luau"].map(str::to_owned);
    let report = "TN:\r\nSF:beta.luau\r\nDA:4,1\r\nend_of_record\r\n\
                   SF:alpha.luau\r\nFNDA:0,unused\r\nDA:4,0\r\nDA:4,3\r\nDA:10,0\r\nend_of_record\r\n";

    let files = parse_coverage(report, &fixtures)?;

    assert_eq!(
        files,
        [
            Lines {
                executable: 2,
                covered: 1
            },
            Lines {
                executable: 1,
                covered: 1
            },
        ]
    );
    Ok(())
}

#[test]
fn applies_the_85_percent_minimum() -> Result {
    let fixtures = ["alpha.luau".to_owned()];
    let report = "SF:alpha.luau\nDA:1,1\nDA:2,0\nend_of_record\n";
    let files = parse_coverage(report, &fixtures)?;

    assert!(files[0].require_minimum().is_err());
    assert!(
        Lines {
            executable: 20,
            covered: 17
        }
        .require_minimum()
        .is_ok()
    );
    Ok(())
}

#[test]
fn rejects_empty_missing_and_incomplete_data() -> Result {
    let fixtures = ["alpha.luau", "beta.luau"].map(str::to_owned);
    for (case, report, target_fixtures, expected_fragment) in [
        (
            "空报告",
            "",
            &fixtures[..],
            "缺少 alpha.luau 的可执行行数据",
        ),
        (
            "无 DA 记录的夹具",
            "SF:alpha.luau\nend_of_record\n",
            &fixtures[..],
            "缺少 alpha.luau 的可执行行数据",
        ),
        (
            "缺少第二个夹具数据",
            "SF:alpha.luau\nDA:1,1\nend_of_record\n",
            &fixtures[..],
            "缺少 beta.luau 的可执行行数据",
        ),
        (
            "缺少 end_of_record",
            "SF:alpha.luau\nDA:1,1\n",
            &fixtures[..1],
            "缺少 end_of_record",
        ),
        (
            "未登记的夹具文件",
            "SF:other.luau\nDA:1,1\nend_of_record\n",
            &fixtures[..],
            "未登记的夹具文件 other.luau",
        ),
    ] {
        let error = parse_coverage(report, target_fixtures)
            .err()
            .ok_or_else(|| format!("{case} 应被拒绝"))?
            .to_string();
        assert!(
            error.contains(expected_fragment),
            "{case} 的错误应包含 {expected_fragment:?}，实际为：{error}"
        );
    }
    Ok(())
}

#[test]
fn checks_the_full_relative_source_path() {
    let fixture = "../../fixtures/positive/data.luau".to_owned();
    let report = "SF:../../fixtures/negative/data.luau\nDA:1,2\nend_of_record\n";
    assert!(parse_coverage(report, &[fixture]).is_err());
}
