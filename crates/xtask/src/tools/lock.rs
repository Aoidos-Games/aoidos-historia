//! 固定的工具版本与 Luau 官方资产的 SHA-256。

pub(super) const STYLUA: &str = "2.6.0";
pub(super) const LUAU_LSP: &str = "1.70.1";
pub(super) const LUAU: &str = "0.740";
pub(super) const LLVM_COV: &str = "0.9.1";
pub(super) const CARGO_DENY: &str = "0.22.3";
pub(crate) const NIGHTLY: &str = "nightly-2026-11-19";

pub(super) struct Asset {
    pub(super) repository: &'static str,
    pub(super) archive: &'static str,
    pub(super) sha256: &'static str,
}

pub(super) fn luau_lsp() -> Option<Asset> {
    let (archive, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "aarch64") => (
            "luau-lsp-linux-arm64.zip",
            "6062345b95124ca937b8c324b74bc3fddb1d6919ba133c58f8b17945ce1acbc2",
        ),
        ("linux", "x86_64") => (
            "luau-lsp-linux-x86_64.zip",
            "1a2ea1ae4f98f8946cefd970a4b54853e11ab4775e6932faa7f60cf920346567",
        ),
        ("macos", "aarch64" | "x86_64") => (
            "luau-lsp-macos.zip",
            "7d3936e8dec6dc77547abd061d2e950da392562a5f94858b880f23dba50d84cd",
        ),
        ("windows", "x86_64") => (
            "luau-lsp-win64.zip",
            "64225b9738102a30de6ee09fb28e5a3827edc402ecf2a6364af570312468159f",
        ),
        _ => return None,
    };
    Some(Asset {
        repository: "JohnnyMorganz/luau-lsp",
        archive,
        sha256,
    })
}

pub(super) fn luau() -> Option<Asset> {
    let (archive, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            "luau-ubuntu.zip",
            "7d4035db01816f977f6e4c42e3d5e8ef4235d95e9afe63a3c38905b42dde60f2",
        ),
        ("macos", "aarch64") => (
            "luau-macos.zip",
            "8414763743116cbc2533ee7c932d41ba66bd25ea7c2353bc7eed2934b60b6715",
        ),
        ("windows", "x86_64") => (
            "luau-windows.zip",
            "be676d9a1092b3d5ee36be5f5f11e2af1976911c32f5644a052548dc7c66bb9c",
        ),
        _ => return None,
    };
    Some(Asset {
        repository: "luau-lang/luau",
        archive,
        sha256,
    })
}
