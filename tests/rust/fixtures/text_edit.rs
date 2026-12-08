//! 修改临时包的测试文本，接受 Git 检出的两种换行。

use std::fs;
use std::io;
use std::path::Path;

use aoidos_platform::normalize_line_endings;

pub(super) fn replace_once(path: &Path, original: &str, replacement: &str) -> io::Result<()> {
    let raw = fs::read_to_string(path)?;
    let source = normalize_line_endings(&raw);
    assert_eq!(
        source.matches(original).count(),
        1,
        "{} 中应恰好有一处 {original:?}",
        path.display()
    );
    fs::write(path, source.replacen(original, replacement, 1))
}
