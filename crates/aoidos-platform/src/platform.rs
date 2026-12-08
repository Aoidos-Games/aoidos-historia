//! 跨平台基础抽象：可移植相对路径、目录包含边界、换行规范化与系统标准目录。
//!
//! 本 crate 仅依赖 Rust 标准库，屏蔽 Windows、macOS 与 Linux 在路径分隔符、
//! 符号链接边界、行尾格式和标准用户目录上的差异。

pub mod dirs;
pub mod fs;
pub mod path;
pub mod text;

pub use dirs::{config_dir, config_dir_for, data_dir, data_dir_for};
pub use fs::{
    ContainmentError, canonical_directory, contained_path, exists_without_following,
    same_canonical_path,
};
pub use path::{PortablePath, PortablePathError, display_portable_path};
pub use text::normalize_line_endings;
