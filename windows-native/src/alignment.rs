//! Score an optional sidecar *after* inference. Times are relative to SRT cue
//! ends, not forced word alignment. The reference never reaches either model.
use crate::captions::Pair;
use serde_json::{json, Value};
use std::path::Path;

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect()
}
fn ts(text: &str) -> Option<u64> {
    let n = text
        .trim()
        .split([':', ',', '.'])
        .map(|s| s.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    match n.as_slice() {
        [h, m, s, ms] if *h < 24 && *m < 60 && *s < 60 && *ms < 1000 => {
            Some(((h * 60 + m) * 60 + s) * 1000 + ms)
        }
        _ => None,
    }
}
fn reference(text: &str, limit: u64) -> (Vec<String>, Vec<(usize, u64)>) {
    let mut tokens = vec![];
    let mut ends = vec![];
    for cue in text.replace('\r', "").split("\n\n") {
        let mut lines = cue.lines();
        let Some((_, end)) = lines.find_map(|s| s.split_once("-->")) else {
            continue;
        };
        let Some(end) = ts(end) else { continue };
        if end > limit {
            continue;
        }
        let before = tokens.len();
        for line in lines {
            tokens.extend(words(line));
        }
        if tokens.len() > before {
            ends.push((tokens.len() - 1, end));
        }
    }
    (tokens, ends)
}
// Token edit distance with monotone traceback. Only exact matches serve
// as timing anchors; a missing final token is never given a zero delay.
fn align(a: &[String], b: &[String]) -> (usize, Vec<Option<usize>>) {
    let w = b.len() + 1;
    // Keep one distance row and a two-bit path per cell. An hour of fast
    // speech would otherwise require hundreds of MiB for the traceback.
    let mut d: Vec<u32> = (0..w as u32).collect();
    let mut path = vec![0u8; (a.len() * b.len()).div_ceil(4)];
    for i in 1..=a.len() {
        let mut diag = d[0];
        d[0] = i as u32;
        for j in 1..w {
            let above = d[j];
            let sub = diag + u32::from(a[i - 1] != b[j - 1]);
            let best = sub.min(1 + d[j - 1].min(above));
            let direction = if sub == best {
                0
            } else if above + 1 == best {
                1
            } else {
                2
            };
            let p = (i - 1) * b.len() + j - 1;
            path[p / 4] |= direction << (2 * (p % 4));
            d[j] = best;
            diag = above;
        }
    }
    let (mut i, mut j) = (a.len(), b.len());
    let mut map = vec![None; i];
    while i > 0 && j > 0 {
        let p = (i - 1) * b.len() + j - 1;
        match (path[p / 4] >> (2 * (p % 4))) & 3 {
            0 => {
                if a[i - 1] == b[j - 1] {
                    map[i - 1] = Some(j - 1);
                }
                i -= 1;
                j -= 1;
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    (d[b.len()] as usize, map)
}
fn summarize(mut a: Vec<i64>) -> Value {
    if a.is_empty() {
        return Value::Null;
    }
    a.sort_unstable();
    json!({"p50":a[(a.len()-1)/2],"p95":a[(95*a.len()).div_ceil(100)-1],"max":a.last(),"n":a.len()})
}
pub fn score(path: &Path, secs: u32, events: &[(u64, Pair)], rows: &[&(u64, Pair)]) -> Value {
    let file = path.with_extension("srt");
    if std::fs::metadata(&file).map_or(true, |m| m.len() > 512000) {
        return Value::Null;
    }
    let Ok(srt) = std::fs::read_to_string(file) else {
        return Value::Null;
    };
    let (reference, ends) = reference(&srt, secs as u64 * 1000);
    let mut hyp = vec![];
    let mut times = vec![];
    for (_, row) in rows {
        let group: Vec<_> = events.iter().filter(|e| e.1.id == row.id).collect();
        let target = words(&row.source);
        let drafts: Vec<_> = group.iter().map(|e| words(&e.1.source)).collect();
        for (i, word) in target.into_iter().enumerate() {
            let index = drafts
                .iter()
                .rposition(|d| d.get(i) != Some(&word))
                .map_or(0, |k| k + 1);
            let (t, p) = group[index];
            let mt = group[index..]
                .iter()
                .find(|e| e.1.displayed_revision >= p.revision && !e.1.translated.is_empty())
                .map(|e| e.0);
            times.push((*t, mt));
            hyp.push(word);
        }
    }
    if reference.is_empty() || hyp.len().saturating_mul(reference.len()) > 500_000_000 {
        return Value::Null;
    }
    let (edits, map) = align(&reference, &hyp);
    let mut src = vec![];
    let mut mt = vec![];
    let mut cues = vec![];
    for &(i, t) in &ends {
        if let Some(j) = map[i] {
            let (a, b) = times[j];
            src.push(a as i64 - t as i64);
            cues.push(json!({"end_ms":t,"source_lag":a as i64-t as i64,"translation_lag":b.map(|m|m as i64-t as i64)}));
            if let Some(b) = b {
                mt.push(b as i64 - t as i64);
            }
        }
    }
    json!({"matched_cues":cues,"cue_count":ends.len(),"reference_words":reference.len(),"hypothesis_words":hyp.len(),"token_edits":edits,
        "source_vs_cue_end_ms":summarize(src),"translation_revision_vs_cue_end_ms":summarize(mt)})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_anchor() {
        let (a,t)=reference("1\r\n00:00:01,200 --> 00:00:03,200\r\nHi, there!\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,330\r\nHello.",5400);
        assert_eq!(t, [(1, 3200), (2, 5330)]);
        let (e, map) = align(&a, &words("Hi hello"));
        assert_eq!(e, 1);
        assert_eq!(map, [Some(0), None, Some(1)]);
    }
}
