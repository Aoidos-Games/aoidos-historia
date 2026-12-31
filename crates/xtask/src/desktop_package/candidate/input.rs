//! 候选包离线验证命令的参数解析。

use std::path::Path;

use super::super::{Target, source};
use super::is_digest;
use crate::Result;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request<'a> {
    pub(super) source: &'a str,
    pub(super) version: &'a str,
    pub(super) dir: &'a Path,
    pub(super) action: Action<'a>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Action<'a> {
    Verify {
        target: Target,
        sha256: &'a str,
        unpacked: Option<&'a Path>,
    },
    Collect {
        out: &'a Path,
    },
    VerifySet {
        manifest: &'a Path,
        sha256: &'a str,
    },
}

pub(super) fn parse<'a>(args: &[&'a str]) -> Result<Request<'a>> {
    let [command, rest @ ..] = args else {
        return Err("缺少候选包子命令 verify、collect 或 verify-set".into());
    };
    let mut args = std::collections::BTreeMap::new();
    let (pairs, remainder) = rest.as_chunks::<2>();
    for &[flag, value] in pairs {
        if value.is_empty() || value.starts_with('-') {
            return Err(format!("{flag} 缺少参数值").into());
        }
        if args.insert(flag, value).is_some() {
            return Err(format!("重复选项 {flag}").into());
        }
    }
    if !remainder.is_empty() {
        return Err("参数缺少对应的值".into());
    }
    let mut take = |name: &str| {
        args.remove(name)
            .ok_or_else(|| format!("{command} 缺少 {name}"))
    };
    let dir = Path::new(take("--dir")?);
    let source_value = take("--source")?;
    if !source::is_full_sha(source_value) {
        return Err("--source 必须是 40 或 64 位小写完整 Git SHA".into());
    }
    let tag = take("--tag")?;
    let version = tag.strip_prefix('v').ok_or("--tag 必须以 v 开头")?;
    let parsed = semver::Version::parse(version).map_err(|_| "--tag 需要有效版本号")?;
    if !parsed.build.is_empty() {
        return Err("--tag 不允许包含 +build 元数据".into());
    }
    let digest = |value: &'a str| {
        is_digest(value)
            .then_some(value)
            .ok_or("--manifest-sha256 需要 64 位小写 SHA-256")
    };
    let action = match *command {
        "verify" => Action::Verify {
            target: Target::parse(take("--target")?)?,
            sha256: digest(take("--manifest-sha256")?)?,
            unpacked: args.remove("--unpacked").map(Path::new),
        },
        "collect" => Action::Collect {
            out: Path::new(take("--out")?),
        },
        "verify-set" => Action::VerifySet {
            manifest: Path::new(take("--manifest")?),
            sha256: digest(take("--manifest-sha256")?)?,
        },
        _ => return Err(format!("未知候选包子命令 {command}").into()),
    };
    if let Some((name, _)) = args.first_key_value() {
        return Err(format!("未知或不适用于 {command} 的选项 {name}").into());
    }
    Ok(Request {
        source: source_value,
        version,
        dir,
        action,
    })
}

#[cfg(test)]
mod tests {
    use super::{Action, parse};
    use crate::desktop_package::Target;

    fn common() -> [&'static str; 7] {
        [
            "verify",
            "--dir",
            "candidate dir",
            "--source",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--tag",
            "v1.2.3-rc.1",
        ]
    }

    #[test]
    fn verify_accepts_reordered_options_and_strips_tag_prefix() -> crate::Result {
        let mut args = common().to_vec();
        args.extend([
            "--manifest-sha256",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "--unpacked",
            "expanded",
            "--target",
            "x86_64-pc-windows-msvc",
        ]);
        let request = parse(&args)?;
        assert_eq!(request.version, "1.2.3-rc.1");
        assert_eq!(request.dir, std::path::Path::new("candidate dir"));
        assert!(matches!(
            request.action,
            Action::Verify {
                target: Target::WINDOWS,
                unpacked: Some(_),
                ..
            }
        ));
        Ok(())
    }

    #[test]
    fn collect_and_verify_set_require_their_own_options() -> crate::Result {
        let collect = [
            "collect",
            "--tag",
            "v1.2.3",
            "--source",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--dir",
            "input",
            "--out",
            "output",
        ];
        assert!(matches!(parse(&collect)?.action, Action::Collect { .. }));
        let verify_set = [
            "verify-set",
            "--manifest",
            "set.json",
            "--manifest-sha256",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "--dir",
            "input",
            "--source",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--tag",
            "v1.2.3",
        ];
        assert!(matches!(
            parse(&verify_set)?.action,
            Action::VerifySet { .. }
        ));
        Ok(())
    }

    #[test]
    fn rejects_missing_duplicate_cross_command_and_invalid_values() -> crate::Result {
        let mut base = common().to_vec();
        base.extend([
            "--target",
            "x86_64-pc-windows-msvc",
            "--manifest-sha256",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        ]);
        let reject = |args: &[&str], expected: &str| -> crate::Result {
            let err = parse(args).err().ok_or("未拒绝错误参数")?;
            assert!(err.to_string().contains(expected), "{args:?} {err}");
            Ok(())
        };
        reject(&common(), "--target")?;
        for (flag, expected) in [
            ("--dir", "重复"),
            ("--out", "不适用"),
            ("--manifest", "不适用"),
            ("--other", "不适用"),
        ] {
            let mut args = base.clone();
            args.extend([flag, "again"]);
            reject(&args, expected)?;
        }
        for (index, replacement, expected) in [
            (2, "", "--dir"),
            (4, "bad", "--source"),
            (6, "v1.2.3+build.5", "+build"),
            (6, "v01.2.3", "版本"),
            (6, "../invalid", "--tag"),
            (8, "unknown", "目标"),
            (10, "ABC", "--manifest-sha256"),
        ] {
            let mut args = base.clone();
            args[index] = replacement;
            reject(&args, expected)?;
        }
        Ok(())
    }
}
