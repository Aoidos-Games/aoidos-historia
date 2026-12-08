//! 跨平台标准用户目录解析（Windows / macOS / Linux）。

use std::env;
use std::path::PathBuf;

/// 返回当前系统的应用配置目录（如 `<config_base>/<app_name>`）。
///
/// 环境变量缺失、非绝对路径或当前系统不受支持时返回 `None`。
pub fn config_dir(app_name: &str) -> Option<PathBuf> {
    config_dir_for(env::consts::OS, app_name, |name| {
        env::var_os(name).map(PathBuf::from)
    })
}

/// 返回当前系统的应用数据目录（如 `<data_base>/<app_name>`）。
///
/// 环境变量缺失、非绝对路径或当前系统不受支持时返回 `None`。
pub fn data_dir(app_name: &str) -> Option<PathBuf> {
    data_dir_for(env::consts::OS, app_name, |name| {
        env::var_os(name).map(PathBuf::from)
    })
}

/// 按指定操作系统与环境变量查询函数解析应用配置目录。
///
/// - Windows：`%APPDATA%\<app_name>`
/// - macOS：`$HOME/Library/Application Support/<app_name>`
/// - Linux：`$XDG_CONFIG_HOME/<app_name>` 或 `$HOME/.config/<app_name>`
pub fn config_dir_for(
    os: &str,
    app_name: &str,
    lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let absolute = |name| lookup(name).filter(|path| path.is_absolute());
    let base = match os {
        "windows" => absolute("APPDATA")?,
        "macos" => absolute("HOME")?
            .join("Library")
            .join("Application Support"),
        "linux" => absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")))?,
        _ => return None,
    };
    Some(base.join(app_name))
}

/// 按指定操作系统与环境变量查询函数解析应用数据目录。
///
/// - Windows：`%LOCALAPPDATA%\<app_name>`
/// - macOS：`$HOME/Library/Application Support/<app_name>`
/// - Linux：`$XDG_DATA_HOME/<app_name>` 或 `$HOME/.local/share/<app_name>`
pub fn data_dir_for(
    os: &str,
    app_name: &str,
    lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let absolute = |name| lookup(name).filter(|path| path.is_absolute());
    let base = match os {
        "windows" => absolute("LOCALAPPDATA")?,
        "macos" => absolute("HOME")?
            .join("Library")
            .join("Application Support"),
        "linux" => absolute("XDG_DATA_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".local").join("share")))?,
        _ => return None,
    };
    Some(base.join(app_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute_fixture(name: &str) -> PathBuf {
        #[cfg(windows)]
        let base = PathBuf::from(r"C:\aoidos-test");
        #[cfg(not(windows))]
        let base = PathBuf::from("/aoidos-test");
        base.join(name)
    }

    #[test]
    fn resolves_config_and_data_directories_for_all_platforms() {
        let home = absolute_fixture("aoidos-home");
        let appdata = absolute_fixture("aoidos-roaming");
        let local_appdata = absolute_fixture("aoidos-local");
        let xdg_config = absolute_fixture("aoidos-xdg-config");
        let xdg_data = absolute_fixture("aoidos-xdg-data");

        let lookup = |key: &str| match key {
            "HOME" => Some(home.clone()),
            "APPDATA" => Some(appdata.clone()),
            "LOCALAPPDATA" => Some(local_appdata.clone()),
            "XDG_CONFIG_HOME" => Some(xdg_config.clone()),
            "XDG_DATA_HOME" => Some(xdg_data.clone()),
            _ => None,
        };

        assert_eq!(
            config_dir_for("windows", "aoidos-historia", lookup),
            Some(appdata.join("aoidos-historia"))
        );
        assert_eq!(
            data_dir_for("windows", "aoidos-historia", lookup),
            Some(local_appdata.join("aoidos-historia"))
        );
        assert_eq!(
            config_dir_for("macos", "aoidos-historia", lookup),
            Some(
                home.join("Library")
                    .join("Application Support")
                    .join("aoidos-historia")
            )
        );
        assert_eq!(
            data_dir_for("macos", "aoidos-historia", lookup),
            Some(
                home.join("Library")
                    .join("Application Support")
                    .join("aoidos-historia")
            )
        );
        assert_eq!(
            config_dir_for("linux", "aoidos-historia", lookup),
            Some(xdg_config.join("aoidos-historia"))
        );
        assert_eq!(
            data_dir_for("linux", "aoidos-historia", lookup),
            Some(xdg_data.join("aoidos-historia"))
        );
        assert_eq!(config_dir_for("freebsd", "aoidos-historia", lookup), None);
        assert_eq!(data_dir_for("freebsd", "aoidos-historia", lookup), None);
    }

    #[test]
    fn linux_falls_back_to_home_when_xdg_is_missing_or_relative() {
        let home = absolute_fixture("aoidos-home-fallback");
        let relative = PathBuf::from("relative/xdg");

        assert_eq!(
            config_dir_for("linux", "aoidos-historia", |key| match key {
                "XDG_CONFIG_HOME" => Some(relative.clone()),
                "HOME" => Some(home.clone()),
                _ => None,
            }),
            Some(home.join(".config").join("aoidos-historia"))
        );
        assert_eq!(
            data_dir_for("linux", "aoidos-historia", |key| match key {
                "XDG_DATA_HOME" => Some(relative.clone()),
                "HOME" => Some(home.clone()),
                _ => None,
            }),
            Some(home.join(".local").join("share").join("aoidos-historia"))
        );
    }
}
