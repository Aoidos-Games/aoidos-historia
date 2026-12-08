//! 跨平台文本换行符规范化。

use std::borrow::Cow;

/// 将文本中的 `\r\n` 与孤立 `\r` 统一规范化为 `\n`。
///
/// 不包含 `\r` 时零分配直接借用原字符串。
pub fn normalize_line_endings(input: &str) -> Cow<'_, str> {
    if !input.contains('\r') {
        return Cow::Borrowed(input);
    }
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            output.push('\n');
        } else {
            output.push(ch);
        }
    }
    Cow::Owned(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrows_lf_only_text_and_normalizes_crlf_and_cr() {
        let lf = "line1\nline2\n";
        assert!(matches!(normalize_line_endings(lf), Cow::Borrowed(text) if text == lf));

        assert_eq!(
            normalize_line_endings("a\r\nb\rc\r\n\r\n").as_ref(),
            "a\nb\nc\n\n"
        );
    }
}
