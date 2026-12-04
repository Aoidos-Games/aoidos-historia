//! 规范化语言标签，并为界面与剧本包提供一致的词条回退顺序。

const ENGLISH_FALLBACK: &str = "en";

/// 校验语言标签并将大小写与分隔符规范化，同时保留完整子标签。
pub fn normalize_locale(language: &str) -> Option<String> {
    if language.len() > 255 {
        return None;
    }
    let normalized = language.replace('_', "-");
    let subtags = normalized.split('-').collect::<Vec<_>>();
    let language = *subtags.first()?;
    let chinese_region_index = language.eq_ignore_ascii_case("zh").then(|| {
        let explicit_script = subtags.get(1).and_then(|tag| chinese_script(tag));
        if explicit_script.is_some() { 2 } else { 1 }
    });
    if language.is_empty()
        || language.len() > 8
        || !language.bytes().all(|byte| byte.is_ascii_alphabetic())
        || subtags.iter().enumerate().skip(1).any(|(index, tag)| {
            tag.is_empty()
                || (tag.len() > 8
                    && !(chinese_region_index == Some(index)
                        && tag.eq_ignore_ascii_case("singapore")))
                || !tag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return None;
    }
    Some(
        std::iter::once(language.to_ascii_lowercase())
            .chain(subtags.iter().skip(1).map(|tag| canonicalize_subtag(tag)))
            .collect::<Vec<_>>()
            .join("-"),
    )
}

/// 返回精确语言、适用脚本、通用语言和英文的查找顺序。
pub fn locale_preferences(language: &str) -> Option<Vec<String>> {
    let normalized = normalize_locale(language)?;
    let chinese = normalized == "zh" || normalized.starts_with("zh-");
    let mut preferences = vec![normalized.clone()];
    let mut candidate = normalized.as_str();
    while let Some((prefix, _)) = candidate.rsplit_once('-') {
        if chinese && prefix == "zh" {
            break;
        }
        preferences.push(prefix.to_owned());
        candidate = prefix;
    }
    if chinese {
        extend_chinese_preferences(&mut preferences, normalized.split('-').nth(1));
    }
    push_locale(&mut preferences, ENGLISH_FALLBACK.to_owned());
    Some(preferences)
}

pub(super) fn lookup<T>(
    language: &str,
    default: &str,
    mut resolve: impl FnMut(&str) -> Option<T>,
) -> Option<T> {
    let preferred = match locale_preferences(language) {
        Some(preferences) => preferences
            .iter()
            .map(String::as_str)
            .find_map(&mut resolve),
        None => resolve(ENGLISH_FALLBACK),
    };
    preferred.or_else(|| resolve(default))
}

fn extend_chinese_preferences(preferences: &mut Vec<String>, qualifier: Option<&str>) {
    let script = qualifier.and_then(chinese_script).unwrap_or_else(|| {
        let alias = qualifier.and_then(alias_region);
        if let Some(region) = alias {
            push_locale(preferences, format!("zh-{region}"));
        }
        match alias.or(qualifier) {
            Some("HK" | "TW" | "MO") => "zh-Hant",
            _ => "zh-Hans",
        }
    });
    push_locale(preferences, script.to_owned());
    push_locale(preferences, "zh".to_owned());
}

fn chinese_script(tag: &str) -> Option<&'static str> {
    if tag.eq_ignore_ascii_case("Hans") {
        Some("zh-Hans")
    } else if tag.eq_ignore_ascii_case("Hant") {
        Some("zh-Hant")
    } else {
        None
    }
}

fn alias_region(tag: &str) -> Option<&'static str> {
    match tag {
        "hongkong" => Some("HK"),
        "taiwan" => Some("TW"),
        "singapore" => Some("SG"),
        "macau" | "macao" => Some("MO"),
        "china" => Some("CN"),
        "malaysia" => Some("MY"),
        _ => None,
    }
}

fn canonicalize_subtag(tag: &str) -> String {
    if tag.len() == 4 && tag.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        let mut chars = tag.chars();
        return chars
            .next()
            .map(|first| {
                first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
            })
            .unwrap_or_default();
    }
    if (tag.len() == 2 && tag.bytes().all(|byte| byte.is_ascii_alphabetic()))
        || (tag.len() == 3 && tag.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return tag.to_ascii_uppercase();
    }
    tag.to_ascii_lowercase()
}

fn push_locale(preferences: &mut Vec<String>, locale: String) {
    if !preferences.iter().any(|candidate| candidate == &locale) {
        preferences.push(locale);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::{locale_preferences, normalize_locale};

    #[test]
    fn normalizes_locale_case_and_separators() {
        for (input, expected) in [
            ("zh-CN", "zh-CN"),
            ("zh-Hans-CN", "zh-Hans-CN"),
            ("en_US", "en-US"),
            ("EN", "en"),
        ] {
            assert_eq!(normalize_locale(input).as_deref(), Some(expected));
        }
        assert!(normalize_locale("zh-abcdefghx").is_none());
        assert!(normalize_locale("zh-singapore-singapore").is_none());
    }

    #[test]
    fn resolves_chinese_regions_scripts_and_aliases() {
        for (input, expected) in [
            ("zh", vec!["zh", "zh-Hans", "en"]),
            ("zh-CN", vec!["zh-CN", "zh-Hans", "zh", "en"]),
            ("zh-SG", vec!["zh-SG", "zh-Hans", "zh", "en"]),
            ("zh-HK", vec!["zh-HK", "zh-Hant", "zh", "en"]),
            (
                "zh-hongkong",
                vec!["zh-hongkong", "zh-HK", "zh-Hant", "zh", "en"],
            ),
            ("zh-TW", vec!["zh-TW", "zh-Hant", "zh", "en"]),
            (
                "zh-taiwan",
                vec!["zh-taiwan", "zh-TW", "zh-Hant", "zh", "en"],
            ),
            (
                "zh-singapore",
                vec!["zh-singapore", "zh-SG", "zh-Hans", "zh", "en"],
            ),
            ("zh-MO", vec!["zh-MO", "zh-Hant", "zh", "en"]),
            ("zh-macau", vec!["zh-macau", "zh-MO", "zh-Hant", "zh", "en"]),
            ("zh-macao", vec!["zh-macao", "zh-MO", "zh-Hant", "zh", "en"]),
            ("zh-china", vec!["zh-china", "zh-CN", "zh-Hans", "zh", "en"]),
            (
                "zh-malaysia",
                vec!["zh-malaysia", "zh-MY", "zh-Hans", "zh", "en"],
            ),
            ("zh-Hans-HK", vec!["zh-Hans-HK", "zh-Hans", "zh", "en"]),
            ("zh-Hant-CN", vec!["zh-Hant-CN", "zh-Hant", "zh", "en"]),
            (
                "zh-Hans-hongkong",
                vec!["zh-Hans-hongkong", "zh-Hans", "zh", "en"],
            ),
            (
                "zh-x-hongkong",
                vec!["zh-x-hongkong", "zh-x", "zh-Hans", "zh", "en"],
            ),
        ] {
            assert!(
                locale_preferences(input)
                    .is_some_and(|actual| { actual.iter().map(String::as_str).eq(expected) }),
                "{input}"
            );
        }
    }

    #[test]
    fn does_not_infer_english_sibling_locales() {
        assert!(
            locale_preferences("en-US")
                .is_some_and(|actual| { actual.iter().map(String::as_str).eq(["en-US", "en"]) })
        );
        assert!(
            locale_preferences("en-GB")
                .is_some_and(|actual| { actual.iter().map(String::as_str).eq(["en-GB", "en"]) })
        );
    }
}
