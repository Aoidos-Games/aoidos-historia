//! 跨平台可移植相对路径。
//!
//! 逻辑相对路径（如剧本包内的脚本或资源路径）始终使用 `/` 作为分隔符，
//! 不允许反斜杠、盘符冒号、控制字符、绝对路径或父目录跳转（`..`）。

use std::error::Error;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

/// 始终使用 `/` 分隔、且限定在相对根目录内的逻辑路径。
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PortablePath(String);

/// 解析或构造 [`PortablePath`] 失败时的错误。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortablePathError {
    detail: String,
}

impl fmt::Display for PortablePathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.detail)
    }
}

impl Error for PortablePathError {}

fn validate_segment(segment: &str) -> Result<(), PortablePathError> {
    if segment.contains(['\\', ':']) || segment.chars().any(char::is_control) {
        return Err(PortablePathError {
            detail: format!("path must be a portable relative path: {segment:?}"),
        });
    }
    Ok(())
}

impl PortablePath {
    /// 解析逻辑相对路径字符串，折叠 `.` 并规范化为 `/` 分隔。
    ///
    /// # Errors
    /// 路径包含 `\`、`:`、控制字符、绝对前缀、`..` 或不含普通路径段时返回错误。
    pub fn parse(raw: &str) -> Result<Self, PortablePathError> {
        validate_segment(raw)?;
        Self::from_relative_path(Path::new(raw))
    }

    /// 从宿主机相对路径转换为规范的 `/` 分隔可移植路径。
    ///
    /// 在 Windows 上会自动把反斜杠分隔的相对路径折叠为 `/`；若路径非 UTF-8、
    /// 普通路径段包含 `\` / `:` / 控制字符、包含绝对前缀、`..` 或为空则返回错误。
    ///
    /// # Errors
    /// 路径包含非 UTF-8 段、非法字符、绝对前缀、`..` 或为空时返回错误。
    pub fn from_relative_path(path: &Path) -> Result<Self, PortablePathError> {
        let mut segments = Vec::new();
        for component in path.components() {
            match component {
                Component::Normal(part) => {
                    let text = part.to_str().ok_or_else(|| PortablePathError {
                        detail: "path must be valid UTF-8".to_owned(),
                    })?;
                    validate_segment(text)?;
                    segments.push(text);
                }
                Component::CurDir => {}
                Component::Prefix(_) | Component::RootDir | Component::ParentDir => {
                    return Err(PortablePathError {
                        detail: format!(
                            "path must stay relative without parent traversal: {}",
                            path.display()
                        ),
                    });
                }
            }
        }
        if segments.is_empty() {
            return Err(PortablePathError {
                detail: "path must not be empty".to_owned(),
            });
        }
        Ok(Self(segments.join("/")))
    }

    /// 返回规范化后的 `/` 分隔字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 返回最后一段路径的扩展名（不含 `.`）。
    pub fn extension(&self) -> Option<&str> {
        let file_name = self.0.rsplit('/').next()?;
        let (stem, ext) = file_name.rsplit_once('.')?;
        if stem.is_empty() || ext.is_empty() {
            return None;
        }
        Some(ext)
    }

    /// 按路径段边界判断是否位于 `prefix` 目录内（或与其相等）。
    pub fn starts_with_dir(&self, prefix: &Self) -> bool {
        self.0 == prefix.0
            || self
                .0
                .strip_prefix(&prefix.0)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// 拼接另一段可移植相对路径。
    pub fn join(&self, child: &Self) -> Self {
        Self(format!("{}/{}", self.0, child.0))
    }

    /// 转为宿主机原生分隔符的相对 [`PathBuf`]。
    pub fn to_host_path(&self) -> PathBuf {
        self.0.split('/').collect()
    }

    /// 拼接到宿主机根目录，返回宿主机 [`PathBuf`]。
    pub fn join_to(&self, root: &Path) -> PathBuf {
        let mut target = root.to_path_buf();
        for segment in self.0.split('/') {
            target.push(segment);
        }
        target
    }
}

impl AsRef<str> for PortablePath {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for PortablePath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for PortablePath {
    type Err = PortablePathError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

/// 将任意 [`Path`] 格式化为 `/` 分隔字符串，供诊断与清单序列化统一使用。
///
/// 相对路径会折叠 `.` 并保留 `..`；含绝对根或盘符前缀的路径保留原前缀并将 `\` 转为 `/`。
pub fn display_portable_path(path: &Path) -> String {
    let mut formatted = String::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                if !formatted.is_empty() {
                    formatted.push('/');
                }
                formatted.push_str(&part.to_string_lossy());
            }
            Component::ParentDir => {
                if !formatted.is_empty() {
                    formatted.push('/');
                }
                formatted.push_str("..");
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => {
                return path.to_string_lossy().replace('\\', "/");
            }
        }
    }
    if formatted.is_empty() {
        path.to_string_lossy().replace('\\', "/")
    } else {
        formatted
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_portable_relative_paths() {
        let parsed: PortablePath = "./scenes/story//rules/./main.luau"
            .parse()
            .expect("valid portable path");
        assert_eq!(parsed.as_str(), "scenes/story/rules/main.luau");
        assert_eq!(parsed.to_string(), "scenes/story/rules/main.luau");
        assert_eq!(parsed.extension(), Some("luau"));

        let dir = PortablePath::parse("scenes/story").expect("dir");
        let sibling = PortablePath::parse("scenes/sto").expect("sibling");
        assert!(parsed.starts_with_dir(&dir));
        assert!(!parsed.starts_with_dir(&sibling));

        let joined = dir.join(&PortablePath::parse("main.luau").expect("file"));
        assert_eq!(joined.as_str(), "scenes/story/main.luau");
        assert_eq!(
            joined.to_host_path(),
            Path::new("scenes").join("story").join("main.luau")
        );
        let root = Path::new("pkg-root");
        assert_eq!(
            joined.join_to(root),
            root.join("scenes").join("story").join("main.luau")
        );
    }

    #[test]
    fn rejects_platform_specific_or_escaping_paths() {
        for (invalid, expected_fragment) in [
            ("", "must not be empty"),
            (".", "must not be empty"),
            ("./", "must not be empty"),
            ("/etc/passwd", "without parent traversal"),
            ("../secret.luau", "without parent traversal"),
            ("scenes/../secret.luau", "without parent traversal"),
            (r"scenes\story\main.luau", "portable relative path"),
            ("C:main.luau", "portable relative path"),
            ("scenes/story/main\0.luau", "portable relative path"),
            ("scenes/story/main\n.luau", "portable relative path"),
        ] {
            let error = PortablePath::parse(invalid)
                .expect_err(&format!("expected rejection for {invalid:?}"));
            assert!(
                error.to_string().contains(expected_fragment),
                "unexpected error for {invalid:?}: {error}"
            );
        }
    }

    #[test]
    fn converts_and_validates_host_relative_paths() {
        let host = Path::new("scenes")
            .join("story")
            .join("rules")
            .join("main.luau");
        let portable = PortablePath::from_relative_path(&host).expect("host relative");
        assert_eq!(portable.as_str(), "scenes/story/rules/main.luau");

        for (invalid, expected_fragment) in [
            (Path::new(""), "must not be empty"),
            (Path::new("."), "must not be empty"),
            (Path::new("../secret.luau"), "without parent traversal"),
            (Path::new("/abs/main.luau"), "without parent traversal"),
            (
                Path::new("scenes/main.luau:stream"),
                "portable relative path",
            ),
            (Path::new("scenes/bad\n.luau"), "portable relative path"),
        ] {
            let error = PortablePath::from_relative_path(invalid)
                .expect_err(&format!("expected rejection for {}", invalid.display()));
            assert!(
                error.to_string().contains(expected_fragment),
                "unexpected error for {}: {error}",
                invalid.display()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn from_relative_path_rejects_backslash_and_non_utf8_on_unix() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let backslash = PortablePath::from_relative_path(Path::new(r"scenes\story\main.luau"))
            .expect_err("backslash in unix segment must fail");
        assert!(
            backslash.to_string().contains("portable relative path"),
            "{backslash}"
        );

        let non_utf8 = Path::new(OsStr::from_bytes(b"scenes/\xff/main.luau"));
        let utf8_err =
            PortablePath::from_relative_path(non_utf8).expect_err("non-utf8 segment must fail");
        assert!(utf8_err.to_string().contains("valid UTF-8"), "{utf8_err}");
    }

    #[test]
    fn display_portable_path_preserves_parent_and_root_components() {
        let nested = Path::new("scenes")
            .join("story")
            .join("rules")
            .join("main.luau");
        assert_eq!(
            display_portable_path(&nested),
            "scenes/story/rules/main.luau"
        );
        assert_eq!(display_portable_path(Path::new("./a/b")), "a/b");
        assert_eq!(
            display_portable_path(Path::new("../secret/main.luau")),
            "../secret/main.luau"
        );
        assert_eq!(display_portable_path(Path::new("..")), "..");
        assert_eq!(
            display_portable_path(Path::new("/abs/main.luau")),
            "/abs/main.luau"
        );
    }
}
