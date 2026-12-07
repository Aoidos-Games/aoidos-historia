//! 核对工具链夹具与嵌入式 Luau 剧本的行覆盖率。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crate::paths::{self, Project};
use crate::tools::{Tool, install_lock};
use crate::{Result, command};

#[cfg(test)]
mod tests;

#[path = "../../../tests/rust/fixtures/toulon_routes.rs"]
mod toulon_routes;

const MINIMUM_PERCENT: u128 = 85;
const FIXTURES: &[&str] = &["tests/luau/fixtures/positive/toolchain/typed-function.luau"];
const COVERAGE_TIME: Duration = Duration::from_secs(60);

struct CoveragePaths {
    directory: PathBuf,
    report: PathBuf,
    summary: PathBuf,
    embedded: PathBuf,
}

pub(crate) fn run(project: &Project) -> Result {
    let _lock = install_lock(project, "luau-coverage")?;
    let output_paths = prepare_output_paths(project)?;
    let (fixture_files, total) = measure_toolchain_fixtures(project, &output_paths)?;
    let embedded = embedded_coverage(project)?;
    let (summary, measured) = render_coverage_summary(&fixture_files, &total, &embedded)?;

    fs::write(
        &output_paths.embedded,
        serde_json::to_vec_pretty(&embedded)?,
    )?;
    fs::write(&output_paths.summary, &summary)?;
    print!("{summary}");
    println!("报告目录：{}", output_paths.directory.display());
    verify_minimum_coverage(&total, &measured)
}

fn prepare_output_paths(project: &Project) -> Result<CoveragePaths> {
    let directory = project.root().join("target/luau-coverage");
    let report = directory.join("coverage.out");
    let summary = directory.join("summary.txt");
    let embedded = directory.join("scenarios.json");
    fs::create_dir_all(&directory)?;
    for path in [&report, &summary, &embedded] {
        paths::remove_file_if_exists(path)?;
    }
    Ok(CoveragePaths {
        directory,
        report,
        summary,
        embedded,
    })
}

fn measure_toolchain_fixtures(
    project: &Project,
    output_paths: &CoveragePaths,
) -> Result<(Vec<Lines>, Lines)> {
    let executable = Tool::Luau.install(project)?;
    let fixtures: Vec<_> = FIXTURES
        .iter()
        .map(|path| project.root().join(path))
        .collect();
    if fixtures.is_empty() {
        return Err("没有可执行的 Luau 覆盖率夹具".into());
    }
    // Luau 的 SF 使用长度有限的调试路径，相对路径可避开 checkout 路径的长度限制。
    let scripts: Vec<_> = FIXTURES
        .iter()
        .map(|path| format!("../../{path}"))
        .collect();
    let originals = fixtures
        .iter()
        .map(fs::read)
        .collect::<io::Result<Vec<_>>>()?;
    let result = command::timed(
        project
            .command(executable)
            .current_dir(&output_paths.directory)
            .args(["--coverage", "-O0"])
            .args(&scripts),
        COVERAGE_TIME,
    );
    for (fixture, original) in fixtures.iter().zip(originals) {
        if fs::read(fixture)? != original {
            return Err(format!("Luau 覆盖率检查改动了夹具 {}", fixture.display()).into());
        }
    }
    result?;

    let report = fs::read_to_string(&output_paths.report).map_err(|error| {
        format!(
            "无法读取 Luau 覆盖率报告 {}：{error}",
            output_paths.report.display()
        )
    })?;
    let files = parse_coverage(&report, &scripts)?;
    let total = files.iter().fold(Lines::default(), |mut acc, lines| {
        acc.covered += lines.covered;
        acc.executable += lines.executable;
        acc
    });
    Ok((files, total))
}

fn render_coverage_summary<'a>(
    fixture_files: &[Lines],
    total: &Lines,
    embedded: &'a BTreeMap<String, BTreeMap<u32, u64>>,
) -> Result<(String, Vec<(&'a str, Lines)>)> {
    let mut summary = format!(
        "Luau 行覆盖率（门槛 {MINIMUM_PERCENT}%）\n范围：标准 Luau CLI 以 -O0 执行仓库正向工具链夹具。\n"
    );
    for (path, lines) in FIXTURES.iter().zip(fixture_files) {
        writeln!(summary, "{path}  {}", lines.summary())?;
    }
    writeln!(summary, "工具链夹具合计  {}", total.summary())?;
    writeln!(summary, "\n范围：通过正式会话入口执行的内置剧本。")?;
    let mut measured = Vec::new();
    for (source, hits) in embedded {
        let lines = Lines {
            covered: hits.values().filter(|&&count| count > 0).count(),
            executable: hits.len(),
        };
        writeln!(summary, "{source}  {}", lines.summary())?;
        measured.push((source.as_str(), lines));
    }
    Ok((summary, measured))
}

fn verify_minimum_coverage(total: &Lines, measured: &[(&str, Lines)]) -> Result {
    total.require_minimum()?;
    for (source, lines) in measured {
        lines
            .require_minimum()
            .map_err(|error| format!("{source}：{error}"))?;
    }
    Ok(())
}

fn embedded_coverage(project: &Project) -> Result<BTreeMap<String, BTreeMap<u32, u64>>> {
    let mut report = BTreeMap::new();
    let toulon_paths = toulon_routes::ROUTES.map(|route| (toulon_routes::SEED, route.choices()));
    for entry in historia_luau::discover(&project.root().join("scenarios"))? {
        let entry = entry?;
        let scenario = historia_luau::load_scene(&entry.root, Some(&entry.scene_id))?;
        let paths: &[(u64, &[&str])] = match (scenario.id.as_str(), scenario.scene_id.as_str()) {
            ("verification", "ferry") => &[(0, &["stay"]), (0, &["leave"])],
            ("verification", "letter") => {
                &[(0, &["deliver"]), (1, &["deliver"]), (0, &["ask-neighbor"])]
            }
            ("napoleon", "toulon") => &toulon_paths,
            (package, scene) => {
                return Err(format!("内置剧本 {package} 场景 {scene} 缺少覆盖率选择序列").into());
            }
        };
        let source = entry.root.join(&scenario.entry_path);
        let source = source
            .strip_prefix(project.root())
            .unwrap_or(&source)
            .display()
            .to_string();
        let hits = report
            .entry(source)
            .or_insert_with(BTreeMap::<u32, u64>::new);
        for (seed, path) in paths {
            for (line, count) in historia_luau::measure_coverage_with_seed(&scenario, *seed, path)?
            {
                let total = hits.entry(line).or_default();
                *total = total.saturating_add(count);
            }
        }
    }
    if report.is_empty() {
        return Err("没有可采集覆盖率的内置剧本".into());
    }
    Ok(report)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Lines {
    covered: usize,
    executable: usize,
}

impl Lines {
    fn summary(&self) -> String {
        if self.executable == 0 {
            return "无可执行行".to_owned();
        }
        let percent = (self.covered as f64) * 100.0 / (self.executable as f64);
        format!("{}/{} ({percent:.2}%)", self.covered, self.executable)
    }

    fn require_minimum(&self) -> Result {
        if self.executable == 0 {
            return Err("Luau 覆盖率报告没有可执行行".into());
        }
        if (self.covered as u128) * 100 < (self.executable as u128) * MINIMUM_PERCENT {
            return Err(format!("Luau 行覆盖率低于 {MINIMUM_PERCENT}%：{}", self.summary()).into());
        }
        Ok(())
    }
}

fn parse_coverage(report: &str, fixtures: &[String]) -> Result<Vec<Lines>> {
    let mut sources = BTreeMap::new();
    for (index, path) in fixtures.iter().enumerate() {
        if sources.insert(path.as_str(), index).is_some() {
            return Err(format!("LCOV 夹具路径重复：{path}").into());
        }
    }

    let mut hits = vec![BTreeMap::new(); fixtures.len()];
    let mut source = None;
    for record in report.lines() {
        if let Some(path) = record.strip_prefix("SF:") {
            if source.is_some() {
                return Err("LCOV 缺少 end_of_record".into());
            }
            source = Some(
                *sources
                    .get(path)
                    .ok_or_else(|| format!("LCOV 出现未登记的夹具文件 {path}"))?,
            );
        } else if record == "end_of_record" {
            if source.take().is_none() {
                return Err("LCOV 缺少 SF 源文件记录".into());
            }
        } else if let Some(data) = record.strip_prefix("DA:") {
            let index = source.ok_or("LCOV 的 DA 行缺少 SF 源文件记录")?;
            let mut fields = data.split(',');
            let line = fields.next().and_then(|value| value.parse::<usize>().ok());
            let Some(line) = line.filter(|line| *line > 0) else {
                return Err(format!("LCOV 行号无效：{data}").into());
            };
            let count = fields
                .next()
                .ok_or("LCOV 的 DA 行缺少命中次数")?
                .parse::<u64>()?;
            // 同一源文件中的多个函数可以上报同一行，任一函数命中即计为覆盖。
            *hits[index].entry(line).or_insert(false) |= count > 0;
        }
    }
    if source.is_some() {
        return Err("LCOV 缺少 end_of_record".into());
    }

    fixtures
        .iter()
        .zip(hits)
        .map(|(fixture, hits)| {
            if hits.is_empty() {
                return Err(format!("LCOV 缺少 {fixture} 的可执行行数据").into());
            }
            Ok(Lines {
                executable: hits.len(),
                covered: hits.values().filter(|&&hit| hit).count(),
            })
        })
        .collect()
}
