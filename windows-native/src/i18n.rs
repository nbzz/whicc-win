//! Only the UI thread chooses a display language. Workers emit stable English
//! diagnostics so even a previously stored error can be shown in a new locale.
use std::cell::Cell;
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

struct Catalog {
    code: &'static str,
    name: &'static str,
    strings: &'static [(&'static str, &'static str)],
}
include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

impl Catalog {
    fn get(&self, key: &str) -> Option<&'static str> {
        self.strings
            .binary_search_by_key(&key, |v| v.0)
            .ok()
            .map(|i| self.strings[i].1)
    }
}
fn find(tag: &str) -> Option<&'static Catalog> {
    CATALOGS.iter().find(|c| c.code.eq_ignore_ascii_case(tag))
}
fn english() -> &'static Catalog {
    find("en").unwrap()
}
fn resolve(tag: &str) -> &'static Catalog {
    if let Some(c) = find(tag) {
        return c;
    }
    let lower = tag.to_ascii_lowercase();
    let mut parts = lower.split(['-', '_']);
    let language = parts.next().unwrap_or_default();
    let base = if language == "zh" {
        let parts = parts.collect::<Vec<_>>();
        if parts.contains(&"hant")
            || (!parts.contains(&"hans") && parts.iter().any(|s| matches!(*s, "tw" | "hk" | "mo")))
        {
            "zh-TW"
        } else {
            "zh-CN"
        }
    } else {
        language
    };
    find(base).unwrap_or_else(english)
}
fn system() -> &'static Catalog {
    let mut buffer = [0u16; 85];
    let n = unsafe {
        LCIDToLocaleName(
            GetUserDefaultUILanguage().into(),
            buffer.as_mut_ptr(),
            buffer.len() as _,
            0,
        )
    };
    if n <= 1 {
        return english();
    }
    resolve(&String::from_utf16_lossy(&buffer[..n as usize - 1]))
}
thread_local! {static ACTIVE:Cell<&'static Catalog>=Cell::new(english());}
pub fn select(preference: &str) -> bool {
    let c = if preference == "system" {
        system()
    } else {
        resolve(preference)
    };
    ACTIVE.with(|current| current.replace(c).code != c.code)
}
pub fn valid(tag: &str) -> bool {
    tag == "system" || find(tag).is_some()
}
pub fn source_sample() -> &'static str {
    let source = if code() == "en" {
        find("zh-CN").unwrap()
    } else {
        english()
    };
    source.get("style.sample").unwrap()
}
pub fn code() -> &'static str {
    ACTIVE.get().code
}
pub fn tr(key: &str) -> &'static str {
    ACTIVE.get().get(key).unwrap_or_else(|| {
        debug_assert!(false, "unknown UI key {key}");
        "?"
    })
}
pub fn count(key: &str, n: impl std::fmt::Display) -> String {
    tr(key).replace("{n}", &n.to_string())
}
pub fn language(key: &str) -> &'static str {
    tr(&format!("language.{key}"))
}
pub fn choice(i: usize) -> Option<&'static str> {
    if i == 0 {
        Some("system")
    } else {
        CATALOGS.get(i - 1).map(|c| c.code)
    }
}
pub fn label(preference: &str) -> String {
    if let Some(c) = find(preference) {
        return c.name.to_owned();
    }
    format!("{} · {}", tr("general.system"), ACTIVE.get().name)
}
pub fn choices(preference: &str) -> Vec<(String, bool)> {
    let automatic = format!("{} · {}", tr("general.system"), system().name);
    std::iter::once((automatic, find(preference).is_none()))
        .chain(
            CATALOGS
                .iter()
                .map(|c| (c.name.to_owned(), c.code == preference)),
        )
        .collect()
}
pub fn error(key: &str) -> &'static str {
    english().get(key).expect("unknown diagnostic")
}
pub fn diagnostic(raw: &str) -> String {
    if raw.is_empty() || code() == "en" {
        return raw.to_owned();
    }
    for &(key, text) in english().strings {
        if key.starts_with("error.") {
            if let Some(tail) = raw.strip_prefix(text) {
                if tail.is_empty() {
                    return tr(key).to_owned();
                }
                if let Some(detail) = tail.strip_prefix(" · ") {
                    return format!("{} · {}", tr(key), diagnostic(detail));
                }
                if tail.starts_with(": ") {
                    return format!("{}{tail}", tr(key));
                }
            }
        }
    }
    raw.to_owned()
}
#[cfg(test)]
pub fn supported() -> impl Iterator<Item = &'static str> {
    CATALOGS.iter().map(|c| c.code)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_is_independent_and_backward_compatible() {
        let mut settings: crate::Settings =
            serde_json::from_str(r#"{"language":"fr-CA","target":"日语"}"#).unwrap();
        assert_eq!(settings.ui_language, "system");
        for tag in supported() {
            settings.ui_language = tag.into();
            let roundtrip: crate::Settings =
                serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
            assert_eq!(roundtrip.ui_language, tag);
            assert_eq!(roundtrip.language, "fr-CA");
            assert_eq!(roundtrip.target, "日语");
            select(tag);
            assert!(choices(tag)[0].0.ends_with(system().name));
        }
    }
    #[test]
    fn windows_language_matching() {
        for (tag, want) in [
            ("zh-Hant-HK", "zh-TW"),
            ("zh-SG", "zh-CN"),
            ("zh-MO", "zh-TW"),
            ("zh-Hans-HK", "zh-CN"),
            ("ko-KR", "ko"),
            ("ja-JP", "ja"),
            ("en-GB", "en"),
            ("und", "en"),
        ] {
            assert_eq!(resolve(tag).code, want);
        }
        select("system");
        assert_eq!(code(), system().code);
    }
    #[test]
    fn complete_packs_and_diagnostics() {
        for (i, c) in CATALOGS.iter().enumerate() {
            select(c.code);
            assert_eq!(choice(i + 1), Some(c.code));
            assert_eq!(
                choices(c.code)
                    .iter()
                    .filter(|(_, selected)| *selected)
                    .count(),
                1
            );
            for &(_, code, _) in crate::locales::SOURCES
                .iter()
                .chain(crate::locales::TARGETS)
            {
                assert!(!language(code).is_empty());
            }
            let raw = format!(
                "{} · {}",
                error("error.interrupted"),
                error("error.disconnected")
            );
            assert_eq!(
                diagnostic(&raw),
                format!("{} · {}", tr("error.interrupted"), tr("error.disconnected"))
            );
            assert_eq!(diagnostic("HTTP 500"), "HTTP 500");
        }
    }
}
