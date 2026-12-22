//! Hy-MT request construction. No conversation/session is retained by the
//! client. Provide a single previous source when the user enables context.
use anyhow::{ensure, Context, Result};
use std::path::Path;

#[derive(Default)]
pub struct Glossary(Vec<(String, String)>);

impl Glossary {
    pub fn read(file: Option<&Path>) -> Result<Self> {
        let Some(path) = file else {
            return Ok(Self::default());
        };
        let meta = std::fs::metadata(path).context(crate::i18n::error("error.read"))?;
        ensure!(
            meta.is_file() && meta.len() <= 256 * 1024,
            crate::i18n::error("error.size")
        );
        Self::parse(&std::fs::read_to_string(path).context(crate::i18n::error("error.encoding"))?)
    }
    pub(crate) fn parse(s: &str) -> Result<Self> {
        let mut list = Vec::new();
        for (i, line) in s.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (a, b) = line
                .split_once('\t')
                .with_context(|| format!("{} · {}", crate::i18n::error("error.tab"), i + 1))?;
            let (a, b) = (a.trim(), b.trim());
            ensure!(
                [a, b].iter().all(|t| !t.is_empty()
                    && t.chars().count() <= 64
                    && !t.contains(char::is_control)),
                "{} · {}",
                crate::i18n::error("error.line"),
                i + 1
            );
            list.push((a.to_owned(), b.to_owned()));
            ensure!(list.len() <= 2048, crate::i18n::error("error.entries"));
        }
        ensure!(!list.is_empty(), crate::i18n::error("error.empty"));
        list.sort_by_key(|(key, _)| std::cmp::Reverse(key.len()));
        Ok(Self(list))
    }
    fn matches<'a>(&'a self, source: &str) -> Vec<(&'a str, &'a str)> {
        if self.0.is_empty() {
            return vec![];
        }
        let lower = source.to_ascii_lowercase();
        let mut selected = Vec::new();
        let mut spans = Vec::new();
        for (key, value) in &self.0 {
            let k = key.to_ascii_lowercase();
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            for (i, _) in lower.match_indices(&k) {
                let end = i + k.len();
                if k.starts_with(word) && lower[..i].ends_with(word)
                    || k.ends_with(word) && lower[end..].starts_with(word)
                    || spans.iter().any(|&(a, b)| a < end && b > i)
                {
                    continue;
                }
                selected.push((key.as_str(), value.as_str()));
                spans.push((i, end));
                break;
            }
            if selected.len() >= 6 {
                break;
            }
        }
        selected
    }
    pub fn prompt(&self, text: &str, target: &str, previous: Option<&str>) -> String {
        let terms = self.matches(text);
        // Hy-MT has a strong "not until" -> "直到…才" prior. A contrast
        // between a duration and a clock time can then lose the negation.
        // Disambiguate only in the prompt. Keep quoted ASR text unchanged.
        let rewritten;
        let contrast = text.split_once(", not ");
        let text = if let Some((left, right)) = contrast.filter(|(left, right)| {
            target == "中文"
                && right.starts_with("until ")
                && left.split_whitespace().next_back().is_some_and(|s| {
                    matches!(
                        s,
                        "hour"
                            | "hours"
                            | "minute"
                            | "minutes"
                            | "second"
                            | "seconds"
                            | "day"
                            | "days"
                            | "week"
                            | "weeks"
                    )
                })
        }) {
            rewritten = format!("{left}, rather than {right}");
            &rewritten
        } else {
            text
        };
        let previous = previous.filter(|_| contrast.is_none());
        let mut prompt = String::new();
        if !terms.is_empty() {
            prompt.push_str("参考下面的翻译：\n");
            for (k, v) in terms {
                prompt.push_str(&format!("{k} 翻译成 {v}\n"));
            }
        } else if let Some(prev) = previous.filter(|p| !p.is_empty()) {
            let tail = prev
                .char_indices()
                .rev()
                .nth(159)
                .map_or(prev, |(i, _)| &prev[i..]);
            return format!("〖背景信息〗\n{tail}\n请结合背景信息将以下文本翻译为{target}。\n〖待翻译文本〗\n{text}");
        }
        prompt.push_str(&format!(
            "将以下文本翻译为{target}，注意只需要输出翻译后的结果，不要额外解释：\n{text}"
        ));
        prompt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn longest_whole_term_and_per_target() {
        let g = Glossary::parse(
            "\u{feff}# 词汇\nrocket\t火箭\r\nRocket Lab\t火箭实验室\nAI\t人工智能\n天宫\tTiangong",
        )
        .unwrap();
        assert_eq!(
            g.matches("said Rocket LAB"),
            vec![("Rocket Lab", "火箭实验室")]
        );
        assert_eq!(g.matches("天宫一号"), vec![("天宫", "Tiangong")]);
        assert!(g
            .prompt("AI", "中文", Some("background"))
            .contains("人工智能"));
        assert!(!g.prompt("rainfall", "中文", None).contains("人工智能"));
        assert!(g
            .prompt("it", "中文", Some("the rocket"))
            .contains("the rocket"));
    }
    #[test]
    fn temporal_contrast_is_not_a_negative_until_clause() {
        let g = Glossary::default();
        let text = "It stayed on for one hour, not until two.";
        let contrast = g.prompt(text, "中文", Some("a clock"));
        assert!(contrast.ends_with("one hour, rather than until two."));
        assert!(!contrast.contains("a clock"));
        for unchanged in [
            "We will not leave until two.",
            "No, not until two.",
            "Wait one hour, not one day.",
        ] {
            assert!(g.prompt(unchanged, "中文", None).ends_with(unchanged));
        }
        assert!(g.prompt(text, "英语", None).ends_with(text));
    }
    #[test]
    fn reject_malformed_terms() {
        for bad in ["", "a\t", "\tb", "a\tb\tc", "x\n\ny", "## no terms"] {
            assert!(Glossary::parse(bad).is_err());
        }
    }
}
