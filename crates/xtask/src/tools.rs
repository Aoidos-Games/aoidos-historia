//! 安装、验证和查找项目锁定的工具。

mod lock;

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::{Result, command, paths::Project};

pub(crate) use lock::NIGHTLY;

const DOWNLOAD_TIME: Duration = Duration::from_secs(300);
const INSTALL_TIME: Duration = Duration::from_secs(900);
static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    StyLua,
    LuauLsp,
    Luau,
    LlvmCov,
    CargoDeny,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::StyLua => "stylua",
            Self::LuauLsp => "luau-lsp",
            Self::Luau => "luau",
            Self::LlvmCov => "cargo-llvm-cov",
            Self::CargoDeny => "cargo-deny",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::StyLua => lock::STYLUA,
            Self::LuauLsp => lock::LUAU_LSP,
            Self::Luau => lock::LUAU,
            Self::LlvmCov => lock::LLVM_COV,
            Self::CargoDeny => lock::CARGO_DENY,
        }
    }

    fn asset(self) -> Result<Option<lock::Asset>> {
        let asset = match self {
            Self::Luau => lock::luau(),
            Self::LuauLsp => lock::luau_lsp(),
            Self::StyLua | Self::LlvmCov | Self::CargoDeny => return Ok(None),
        };
        asset.map(Some).ok_or_else(|| {
            format!(
                "No locked {} release for {} {}",
                self.name(),
                env::consts::OS,
                env::consts::ARCH
            )
            .into()
        })
    }

    fn identity(self) -> Result<String> {
        let source = self.asset()?.map_or_else(
            || format!("{}-{}", env::consts::OS, env::consts::ARCH),
            |asset| asset.sha256.to_owned(),
        );
        Ok(format!("{}-{source}", self.version()))
    }

    fn executable(self, directory: &Path) -> PathBuf {
        directory
            .join("bin")
            .join(format!("{}{}", self.name(), std::env::consts::EXE_SUFFIX))
    }

    pub(crate) fn resolve(self, project: &Project) -> Result<PathBuf> {
        let directory = project
            .cache()
            .join("tools")
            .join(self.name())
            .join(self.identity()?);
        self.validate(project, &directory).map_err(|error| {
            let recovery = match self {
                Self::LlvmCov => "cargo coverage",
                Self::Luau => "cargo luau-coverage",
                Self::CargoDeny => "cargo dependency-audit",
                _ => "cargo bootstrap",
            };
            format!(
                "{} {} in {}: {error}. Run `{recovery}`.",
                self.name(),
                self.version(),
                directory.display()
            )
            .into()
        })
    }

    fn validate(self, project: &Project, directory: &Path) -> Result<PathBuf> {
        let binary = self.executable(directory);
        let expected = fs::read_to_string(directory.join(".complete"))
            .map_err(|error| format!("installation marker unavailable: {error}"))?;
        verify_file(&binary, expected.trim())?;
        self.check_version(project, &binary)?;
        Ok(binary)
    }

    fn check_version(self, project: &Project, binary: &Path) -> Result {
        let mut check = project.command(binary);
        if matches!(self, Self::Luau) {
            // Luau CLI 没有版本查询；发布包摘要锁定版本，帮助输出确认覆盖率入口可用。
            let output = command::output(check.arg("--help"))?;
            if !String::from_utf8(output.stdout)?.contains("--coverage") {
                return Err(format!("{} does not expose --coverage", binary.display()).into());
            }
            return Ok(());
        }
        if matches!(self, Self::LlvmCov) {
            check.arg("llvm-cov");
        }
        let output = command::output(check.arg("--version"))?;
        let actual = String::from_utf8(output.stdout)?;
        if actual.split_whitespace().any(|word| word == self.version()) {
            return Ok(());
        }
        Err(format!(
            "expected {} {}, got {:?}",
            self.name(),
            self.version(),
            actual.trim()
        )
        .into())
    }

    pub(crate) fn install(self, project: &Project) -> Result<PathBuf> {
        let name = self.name();
        let identity = self.identity()?;
        let parent = project.cache().join("tools").join(name);
        let destination = parent.join(&identity);
        let _lock = install_lock(project, name)?;
        if let Ok(binary) = self.validate(project, &destination) {
            println!("{name} {} (cached)", self.version());
            return Ok(binary);
        }

        let staging = Staging::create(&parent, &identity)?;
        println!("Installing {name} {}", self.version());
        publish(staging, &destination, |staging| {
            let binary = self.executable(staging);
            match self.asset()? {
                Some(asset) => install_release(project, self.version(), &asset, &binary)?,
                None => self.install_cargo_tool(project, staging)?,
            }
            self.check_version(project, &binary)?;
            fs::write(staging.join(".complete"), sha256_file(&binary)?)?;
            Ok(())
        })?;
        println!("{name} {}", self.version());
        Ok(self.executable(&destination))
    }

    fn install_cargo_tool(self, project: &Project, staging: &Path) -> Result {
        let toolchain = project.rust_toolchain()?;
        let mut install = project.cargo();
        install
            .arg(format!("+{toolchain}"))
            .args([
                "install",
                "--locked",
                "--version",
                &format!("={}", self.version()),
                "--root",
            ])
            .arg(staging)
            .arg(self.name())
            .env(
                "CARGO_TARGET_DIR",
                project
                    .root()
                    .join("target/cargo-install")
                    .join(self.name()),
            );
        // Cargo 安装后会核对 PATH，只给安装进程追加本次暂存的 bin。
        let inherited_path = env::var_os("PATH").unwrap_or_default();
        let paths = env::split_paths(&inherited_path).chain([staging.join("bin")]);
        if let Ok(path) = env::join_paths(paths) {
            install.env("PATH", path);
        }
        if matches!(self, Self::StyLua) {
            install.args(["--features", "luau"]);
        }
        command::timed(&mut install, INSTALL_TIME)
    }
}

fn check_rust_host(project: &Project) -> Result {
    command::run(project.command("rustc").arg("--version"))?;
    command::run(project.cargo().arg("--version"))
}

pub(crate) fn bootstrap(project: &Project) -> Result {
    check_rust_host(project)?;
    command::run(project.cargo().args(["fmt", "--version"]))?;
    command::run(project.cargo().args(["clippy", "--version"]))?;
    command::timed(project.cargo().args(["fetch", "--locked"]), DOWNLOAD_TIME)?;
    Tool::LuauLsp.install(project)?;
    Tool::StyLua.install(project)?;
    Ok(())
}

/// 检查 `rustc` 与 `cargo` 可用性后，仅安装指定的单一项目工具。
pub(crate) fn bootstrap_tool(project: &Project, tool: Tool) -> Result {
    check_rust_host(project)?;
    tool.install(project)?;
    Ok(())
}

pub(crate) fn install_lock(project: &Project, name: &str) -> Result<File> {
    let locks = project.cache().join("locks");
    fs::create_dir_all(&locks)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(locks.join(format!("{name}.lock")))?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < INSTALL_TIME => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => {
                return Err(format!("Could not acquire {name} installation lock: {error}").into());
            }
        }
    }
}

fn install_release(project: &Project, version: &str, asset: &lock::Asset, binary: &Path) -> Result {
    let archive = ensure_release_archive(project, version, asset)?;
    extract_release_binary(project, &archive, binary)
}

fn ensure_release_archive(
    project: &Project,
    version: &str,
    asset: &lock::Asset,
) -> Result<PathBuf> {
    let archives = project.cache().join("archives");
    fs::create_dir_all(&archives)?;
    let archive = archives.join(format!("{}-{}", asset.sha256, asset.archive));
    if verify_file(&archive, asset.sha256).is_ok() {
        return Ok(archive);
    }

    let download = Staging::create(&archives, asset.archive)?;
    let partial = download.0.join("download.partial");
    let curl = if cfg!(windows) { "curl.exe" } else { "curl" };
    let url = format!(
        "https://github.com/{}/releases/download/{version}/{}",
        asset.repository, asset.archive
    );
    command::timed(
        project
            .command(curl)
            .args([
                "-q",
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--retry",
                "2",
                "--connect-timeout",
                "30",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--output",
            ])
            .arg(&partial)
            .arg(url),
        DOWNLOAD_TIME,
    )?;
    verify_file(&partial, asset.sha256)?;
    remove_entry(&archive)?;
    fs::rename(&partial, &archive)?;
    Ok(archive)
}

fn extract_release_binary(project: &Project, archive: &Path, binary: &Path) -> Result {
    let parent = binary
        .parent()
        .ok_or("Executable must have a parent directory")?;
    fs::create_dir_all(parent)?;
    let member = binary
        .file_name()
        .ok_or("Executable must have a file name")?;
    // 只将已验证归档中的固定成员写到暂存文件，归档不会决定输出路径。
    let mut extract = if cfg!(windows) {
        let mut tar = project.command("tar.exe");
        tar.arg("-xOf");
        tar
    } else {
        let mut unzip = project.command("unzip");
        unzip.arg("-p");
        unzip
    };
    command::timed(
        extract
            .arg(archive)
            .arg(member)
            .stdout(Stdio::from(File::create(binary)?)),
        DOWNLOAD_TIME,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(binary, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn verify_file(path: &Path, expected: &str) -> Result {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(format!("Expected a regular file at {}", path.display()).into());
    }
    let actual = sha256_file(path)?;
    if actual == expected {
        return Ok(());
    }
    Err(format!(
        "SHA-256 mismatch for {}: expected {expected}, got {actual}",
        path.display()
    )
    .into())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn remove_entry(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn publish(staging: Staging, destination: &Path, prepare: impl FnOnce(&Path) -> Result) -> Result {
    prepare(&staging.0)?;
    // 调用方已判定原目录失效。先完成新安装，以便中断后仍可重试。
    remove_entry(destination)?;
    fs::rename(&staging.0, destination)?;
    Ok(())
}

pub(crate) struct Staging(PathBuf);

impl Staging {
    pub(crate) fn create(parent: &Path, identity: &str) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        // 调度器意外退出后，外部进程可能仍在写入。重试使用独立目录。
        loop {
            let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".{identity}.staging.{}.{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = remove_entry(&self.0);
    }
}

#[cfg(all(test, not(miri)))]
mod tests;
