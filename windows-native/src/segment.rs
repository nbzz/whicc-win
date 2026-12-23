//! Project cumulative model hypotheses onto short, stable reading units.
//! The decoder keeps its acoustic context across visual line breaks.
#[derive(Default)]
pub struct Segmenter {
    previous: String,
    sealed: String,
}

// Only split between characters in scripts that don't require spaces.
// A non-ASCII letter may also be part of an Arabic, Cyrillic or accented word.
pub(crate) fn compact(c: char) -> bool {
    matches!(c as u32,0x3040..=0x30ff|0x3400..=0x9fff|0xf900..=0xfaff|0x20000..=0x323af)
}
pub(crate) fn units(c: char) -> usize {
    if matches!(c as u32,0x300..=0x36f|0x64b..=0x65f|0x93a..=0x94f) {
        0
    } else if compact(c) || matches!(c as u32,0x3000..=0x303f|0xac00..=0xd7af|0xff01..=0xff60) {
        3
    } else {
        1
    }
}
fn sentence(s: &str, rest: &str) -> bool {
    // Keep closing quotes, repeated marks and emoji variation selectors
    // attached to the sentence instead of translating them on their own.
    const CLOSE: &[char] = &['”', '’', '」', '』', '》', '）', ')', ']', '"', '\u{fe0f}'];
    if rest.starts_with(CLOSE) || rest.starts_with(['?', '!', '？', '！', '。', '…', '؟', '।', '॥'])
    {
        return false;
    }
    let s = s.trim_end_matches(CLOSE);
    if s.ends_with("...") || s.ends_with('…') {
        return rest.trim_start().starts_with(char::is_uppercase);
    }
    if s.ends_with(['。', '！', '？', '!', '?', '؟', '।', '॥', '۔']) {
        return true;
    }
    if !s.ends_with('.') || !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let word = s.split_whitespace().last().unwrap_or_default();
    if word.len() == 2
        && word.starts_with(|c: char| c.is_ascii_uppercase())
        && rest.trim_start().starts_with(char::is_uppercase)
    {
        return false;
    }
    !matches!(
        word,
        "Mr."
            | "Dr."
            | "Mrs."
            | "Ms."
            | "Prof."
            | "St."
            | "vs."
            | "e.g."
            | "i.e."
            | "No."
            | "Fig."
            | "Jr."
            | "Sr."
            | "Gen."
            | "Lt."
    ) && !(word.len() <= 5 && word.chars().filter(|c| *c == '.').count() > 1)
}
fn boundary(s: &str, stable: usize, done: bool) -> Option<usize> {
    let mut width = 0;
    let total = s.chars().map(units).sum::<usize>();
    let mut natural = None;
    let mut space = None;
    let mut fallback = None;
    let mut hard = None;
    let mut strong = None;
    for (i, ch) in s.char_indices() {
        width += units(ch);
        let at = i + ch.len_utf8();
        if at > stable || width > 104 {
            break;
        }
        let rest = &s[at..];
        let prefix = &s[..at];
        if sentence(prefix, rest) && !rest.trim().is_empty() {
            strong = Some(at);
            break;
        }
        // A short tail at the next acoustic endpoint would otherwise become
        // a separate one-word translation. Keep enough context on each side.
        if total - width < 9 {
            continue;
        }
        if width >= 39
            && !rest.trim_start().starts_with("not ")
            && ("，、；：،؛".contains(ch)
                || (",;:".contains(ch) && rest.starts_with(char::is_whitespace)))
        {
            natural = Some(at);
            if width >= 68 && !rest.trim().is_empty() {
                break;
            }
        }
        if width >= 54
            && ch.is_whitespace()
            && rest.split_whitespace().next().is_some_and(|t| {
                matches!(
                    t,
                    "and"
                        | "but"
                        | "which"
                        | "while"
                        | "when"
                        | "because"
                        | "so"
                        | "where"
                        | "that"
                        | "then"
                )
            })
        {
            natural = Some(at);
        }
        let next = rest.chars().next().unwrap_or(' ');
        if width >= 55 && !".,!?;:，。！？、；：）”".contains(next) {
            if ch.is_whitespace() || (compact(ch) && compact(next)) {
                fallback = Some(at);
                let prev = prefix.split_whitespace().next_back().unwrap_or_default();
                let weak = matches!(
                    prev,
                    "a" | "an"
                        | "the"
                        | "this"
                        | "that"
                        | "these"
                        | "those"
                        | "my"
                        | "his"
                        | "her"
                        | "its"
                        | "our"
                        | "your"
                        | "their"
                        | "for"
                        | "and"
                        | "with"
                        | "of"
                        | "in"
                        | "to"
                        | "at"
                        | "on"
                        | "from"
                        | "by"
                        | "or"
                        | "as"
                        | "not"
                        | "is"
                        | "are"
                        | "was"
                        | "will"
                        | "be"
                        | "can"
                        | "so"
                        | "if"
                        | "but"
                        | "we"
                        | "you"
                        | "he"
                        | "she"
                        | "it"
                ) || prev.ends_with(|c: char| c.is_ascii_digit());
                if !weak
                    && !prefix.ends_with([
                        '的', '与', '在', '把', '被', '给', '对', '是', '和', '（', '“', '《',
                    ])
                {
                    space = Some(at);
                }
            }
            if ch.is_ascii_alphanumeric() && next.is_ascii_alphanumeric() {
                hard = Some(at);
            }
        }
    }
    let at = strong.or_else(|| {
        if total >= 96 {
            natural.or(space).or(fallback).or(hard)
        } else if total >= 68 {
            natural
        } else {
            None
        }
    })?;
    let tail = s[at..].trim();
    if tail.is_empty() || done && strong.is_none() && tail.chars().map(units).sum::<usize>() < 14 {
        return None;
    }
    Some(at)
}
impl Segmenter {
    pub fn update(&mut self, text: &str, done: bool) -> Vec<(String, bool)> {
        let text = text.trim();
        if !done && (text.is_empty() || text == self.previous) {
            return vec![];
        }
        let text = if text.is_empty() {
            self.previous.clone()
        } else {
            text.to_owned()
        };
        let offset = if text.starts_with(&self.sealed) {
            self.sealed.len()
        } else {
            // The engine revised an already sealed prefix. Recover its trailing
            // anchor near the previous split, not a distant repeated phrase.
            let n = self.sealed.chars().count();
            let tail: String = self.sealed.chars().skip(n.saturating_sub(14)).collect();
            let approx = text.char_indices().nth(n).map_or(text.len(), |x| x.0);
            text.match_indices(&tail)
                .map(|(i, _)| i + tail.len())
                .min_by_key(|i| i.abs_diff(approx))
                .filter(|i| i.abs_diff(approx) <= 64)
                .unwrap_or(approx)
        };
        let stable = if done {
            text.len()
        } else {
            self.previous
                .bytes()
                .zip(text.bytes())
                .take_while(|(a, b)| a == b)
                .count()
        };
        let mut out = vec![];
        let mut start = offset;
        while let Some(split) = boundary(&text[start..], stable.saturating_sub(start), done) {
            let sentence = text[start..start + split].trim();
            if sentence.is_empty() {
                break;
            }
            out.push((sentence.to_owned(), true));
            start += split;
            start += text[start..].len() - text[start..].trim_start().len();
        }
        let tail = text[start..].trim();
        if !tail.is_empty() || done && out.is_empty() {
            out.push((tail.to_owned(), done));
        }
        if done {
            self.sealed.clear();
            self.previous.clear();
        } else {
            self.sealed = text[..start].to_owned();
            self.previous = text;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn punctuation_must_survive_a_revision() {
        let mut s = Segmenter::default();
        assert_eq!(s.update("Wait. Five", false).len(), 1);
        assert_eq!(s.update("Wait, five seconds.", false).len(), 1);
        assert_eq!(
            s.update("Wait, five seconds. Go!", false),
            vec![("Wait, five seconds.".into(), true), ("Go!".into(), false)]
        );
        assert!(s.update("Wait, five seconds. Go!", false).is_empty());
        assert_eq!(
            s.update("Wait, five seconds. Go!", true),
            vec![("Go!".into(), true)]
        );
    }
    #[test]
    fn multilingual_words_and_final_punctuation() {
        for text in ["كيف حالك؟ أنا بخير.", "यह अच्छा है। हम तैयार हैं।"]
        {
            assert_eq!(Segmenter::default().update(text, true).len(), 2);
        }
        for word in ["приветствие", "العربية", "हिन्दुस्तान", "하늘에서", "éléphant"]
        {
            let input = std::iter::repeat_n(word, 20).collect::<Vec<_>>().join(" ");
            let parts = Segmenter::default().update(&input, true);
            assert!(parts.len() > 1);
            assert_eq!(
                parts
                    .iter()
                    .map(|p| p.0.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                input
            );
        }
    }
    #[test]
    fn numbers_and_acronyms() {
        let mut s = Segmenter::default();
        let out = s.update("Dr. Lee is in the U.S. today at 3.14 meters. Next.", true);
        assert_eq!(out.len(), 2);
        assert!(out[0].0.ends_with("meters."));
        assert_eq!(s.update("不要停。继续向前！", true).len(), 2);
    }
    #[test]
    fn closing_quotes_questions_and_decimals_stay_intact() {
        for (input, first) in [
            ("他说：“准备好了吗？！”随后出发。", "他说：“准备好了吗？！”"),
            ("She said, \"Go!\" Now we wait.", "She said, \"Go!\""),
            (
                "Did J. Smith call at 7:30?! We need to know.",
                "Did J. Smith call at 7:30?!",
            ),
            (
                "See Fig. 8.2 in the book. Next.",
                "See Fig. 8.2 in the book.",
            ),
        ] {
            let parts = Segmenter::default().update(input, true);
            assert_eq!(parts.len(), 2, "{parts:?}");
            assert_eq!(parts[0].0, first);
        }
    }
    #[test]
    fn avoid_stranding_a_determiner() {
        let text="Quietly checking details near base control operators handled telemetry before sending the first confirmed measurement back home";
        let out = Segmenter::default().update(text, true);
        assert_eq!(out.len(), 2);
        assert!(!out[0].0.ends_with(" the"));
        assert_eq!(format!("{} {}", out[0].0, out[1].0), text);
    }
    #[test]
    fn keep_short_tail_attached() {
        let mut segmenter = Segmenter::default();
        let sentence="The mission team confirms that this flight will return safely to Earth at the end of this mission";
        segmenter.update(sentence, false);
        let out = segmenter.update(sentence, true);
        assert!(out.iter().all(|(s, _)| s.len() >= 14));
        assert_eq!(
            out.into_iter()
                .map(|(s, _)| s)
                .collect::<Vec<_>>()
                .join(" "),
            sentence
        );
    }
    #[test]
    fn words_survive_long_utterance() {
        let phrase="The vehicle crosses the upper atmosphere and proceeds toward lunar orbit while the crew watches the instruments. ";
        let all = phrase.repeat(6);
        let mut s = Segmenter::default();
        let mut result = vec![];
        for end in (5..all.len()).step_by(5) {
            result.extend(
                s.update(&all[..end], false)
                    .into_iter()
                    .filter(|(_, done)| *done),
            );
        }
        result.extend(s.update(&all, true));
        assert_eq!(
            result
                .iter()
                .map(|t| t.0.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            all.trim()
        );
        assert!(result.iter().all(|t| t.0.len() <= 104));
    }
}
