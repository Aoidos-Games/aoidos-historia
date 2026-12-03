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
fn rejects_empty_missing_and_incomplete_data() {
    let fixtures = ["alpha.luau", "beta.luau"].map(str::to_owned);
    assert!(parse_coverage("", &fixtures).is_err());
    assert!(parse_coverage("SF:alpha.luau\nend_of_record\n", &fixtures).is_err());
    assert!(parse_coverage("SF:alpha.luau\nDA:1,1\nend_of_record\n", &fixtures).is_err());
    assert!(parse_coverage("SF:alpha.luau\nDA:1,1\n", &fixtures[..1]).is_err());
    assert!(parse_coverage("SF:other.luau\nDA:1,1\nend_of_record\n", &fixtures).is_err());
}

#[test]
fn checks_the_full_relative_source_path() {
    let fixture = "../../fixtures/positive/data.luau".to_owned();
    let report = "SF:../../fixtures/negative/data.luau\nDA:1,2\nend_of_record\n";
    assert!(parse_coverage(report, &[fixture]).is_err());
}
