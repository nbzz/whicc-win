//! Reflow translated segments without changing the ASR/translation units.
//! A revision always replaces its previous text. Never append to a transcript.
use crate::captions::Pair;
use std::collections::VecDeque;

fn east_asian(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x323af)
}
pub(crate) fn separator(left: char, right: char) -> &'static str {
    if east_asian(left)
        || east_asian(right)
        || "([{“‘«/—-".contains(left)
        || ".,!?:;)]}”’»%/،؛؟۔।॥".contains(right)
    {
        ""
    } else {
        " "
    }
}

pub fn compose(rows: &VecDeque<Pair>) -> String {
    let mut text = String::new();
    let mut last = None;
    let mut new_paragraph = false;
    for row in rows {
        let part = row.translated.trim();
        let Some(first) = part.chars().next() else {
            continue;
        };
        let just_broke = new_paragraph;
        if let Some(prev) = last {
            if new_paragraph {
                text.push('\n');
            } else {
                text.push_str(separator(prev, first));
            }
        }
        // Some servers break one sentence over several lines. Layout is ours.
        let mut lines = part.lines().map(str::trim).filter(|t| !t.is_empty());
        if let Some(line) = lines.next() {
            text.push_str(line);
        }
        for line in lines {
            if let (Some(left), Some(right)) = (text.chars().next_back(), line.chars().next()) {
                text.push_str(separator(left, right));
            }
            text.push_str(line);
        }
        last = text.chars().next_back();
        // Derive breaks from immutable ids, so dropping the oldest caption
        // does not reflow every other paragraph. Finish the current sentence.
        let closed = part
            .trim_end_matches(['”', '’', '」', '）', '"'])
            .ends_with(['。', '！', '？', '.', '!', '?', '؟', '۔', '।', '॥']);
        new_paragraph =
            row.complete && row.id != 0 && (row.id.is_multiple_of(6) || row.id % 6 == 5 && closed);
        if just_broke {
            new_paragraph = false;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(id: u64, t: &str) -> Pair {
        Pair {
            id,
            translated: t.into(),
            source: "PRIVATE SOURCE".into(),
            complete: true,
            ..Default::default()
        }
    }
    #[test]
    fn incremental_translation_replaces_and_never_leaks_original() {
        let mut rows = VecDeque::from([pair(1, "欢迎。"), pair(2, "列车"), pair(3, "")]);
        assert_eq!(compose(&rows), "欢迎。列车");
        rows[1].translated = "火车已到站。".into();
        assert_eq!(compose(&rows), "欢迎。火车已到站。");
    }
    #[test]
    fn boundaries_and_history_are_stable() {
        let mut rows: VecDeque<_> = (1..=15).map(|i| pair(i, "Next stop.")).collect();
        let first = compose(&rows);
        assert_eq!(first.lines().count(), 3);
        rows.pop_front();
        assert!(first.ends_with(&compose(&rows)));
        assert_eq!(
            compose(&VecDeque::from([
                pair(2, "We met"),
                pair(3, "at six.\nThanks!")
            ])),
            "We met at six. Thanks!"
        );
        assert_eq!(
            compose(&VecDeque::from([
                pair(1, "東京に"),
                pair(2, "着きました。")
            ])),
            "東京に着きました。"
        );
    }
}
