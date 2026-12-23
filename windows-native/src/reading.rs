//! Presentation only. Never feed filtered drafts back into ASR, MT or history.
use crate::captions::{Mode, Pair};
use std::{
    borrow::Cow,
    collections::VecDeque,
    time::{Duration, Instant},
};

// Choose a visual run once, when the next source starts. A pause in the
// decoder is not necessarily a paragraph break. Never wait for more tokens or
// change the ID, source or timing the translator receives.
pub(crate) fn continue_run(rows: &VecDeque<Pair>, next: &str) -> Option<u64> {
    let prev = rows.back()?;
    let last = prev
        .source
        .trim_end_matches(['”', '’', '」', '』', '》', '）', ')', ']', '"']);
    if last.ends_with(['!', '?', '！', '？', '؟', '।', '॥'])
        || next.starts_with(['—', '–', '•'])
        || next.starts_with("- ")
    {
        return None;
    }
    let width = |s: &str| s.chars().map(crate::segment::units).sum::<usize>();
    // Even a two-word fragment can acquire a full stop during slow dictation.
    let tiny = width(last) <= 18 && last.split_whitespace().count() <= 2;
    if last.ends_with(['.', '。', '۔', '…']) && !tiny {
        return None;
    }
    // Bound the amount of text that a new hypothesis can cause to reflow.
    let mut used = 0;
    for row in rows.iter().rev().take_while(|p| p.run == prev.run) {
        used += width(&row.source) + 1;
        if used >= 60 {
            return None;
        }
    }
    Some(prev.run)
}

fn append_part(body: &mut String, part: &str) {
    let part = part.trim();
    if let (Some(a), Some(b)) = (body.chars().next_back(), part.chars().next()) {
        body.push_str(crate::article::separator(a, b));
    }
    body.push_str(part);
}

// Recompose from authoritative fragments in ID order on every revision.
// Keep the raw scroll cursor: stepping back one segment hides exactly that
// segment, even if it previously shared a line with its predecessor.
pub(crate) fn visual_runs(rows: &VecDeque<Pair>, scroll: usize) -> Cow<'_, VecDeque<Pair>> {
    let end = rows.len().saturating_sub(scroll);
    let Some(first) = rows
        .iter()
        .take(end)
        .position(|p| p.run != 0 && p.run != p.id)
    else {
        return Cow::Borrowed(rows);
    };
    let mut out: VecDeque<Pair> = rows.iter().take(first).cloned().collect();
    for (i, p) in rows.iter().enumerate().skip(first) {
        if let Some(prev) = out
            .back_mut()
            .filter(|prev| i < end && p.run != 0 && prev.run == p.run)
        {
            append_part(&mut prev.source, &p.source);
            append_part(&mut prev.translated, &p.translated);
            prev.complete &= p.complete;
            prev.committed &= p.committed;
        } else {
            out.push_back(p.clone());
        }
    }
    Cow::Owned(out)
}

#[derive(Default)]
struct Draft {
    shown: String,
    pending: Option<Instant>,
}

// Find a UTF-8 boundary before the last three words, eight CJK characters,
// or a mix. Use the boundary for comparison only; never splice hypotheses.
fn tail(text: &str) -> usize {
    let mut cost = 0;
    let mut word = false;
    for (i, ch) in text.char_indices().rev() {
        if crate::segment::compact(ch) {
            cost += 3;
            word = false;
        } else if ch.is_whitespace() || ch.is_ascii_punctuation() {
            word = false;
        } else if !word {
            cost += 8;
            word = true;
        }
        if cost > 24 {
            return i + ch.len_utf8();
        }
    }
    0
}
impl Draft {
    // Streaming MT often restarts at token zero. A shorter draft is not a
    // deletion. Never combine fragments from two different hypotheses.
    fn translation(&mut self, text: &str, complete: bool) {
        if text == self.shown {
            return;
        }
        if complete || text.is_empty() || text.starts_with(&self.shown) {
            text.clone_into(&mut self.shown);
            return;
        }
        let prefix = self
            .shown
            .chars()
            .zip(text.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let changed = self.shown.chars().skip(prefix).collect::<String>();
        let revised = changed.chars().count();
        let Some(gain) = text.chars().skip(prefix).count().checked_sub(revised) else {
            return;
        };
        // Preserve a closed clause against speculative rewrites. Allow a
        // substantial continuation through even on a wholesale rephrase.
        let closed =
            changed.contains(['。', '！', '？', '!', '?', '；', ';']) || changed.contains(". ");
        if (!closed && revised <= 6) || gain >= (2 * revised).clamp(8, 16) {
            text.clone_into(&mut self.shown);
        }
    }
    fn update(&mut self, text: &str, final_text: bool, now: Instant) -> Option<Instant> {
        if !final_text && !text.is_empty() && !text.starts_with(&self.shown) {
            let deep = !text.starts_with(&self.shown[..tail(&self.shown)]);
            let rollback = self.shown.starts_with(text)
                || text.chars().count() + 2 < self.shown.chars().count();
            if deep || rollback {
                // One deadline per correction burst, never per token.
                let wait = Duration::from_millis(if deep { 220 } else { 120 });
                let due = *self.pending.get_or_insert(now) + wait;
                if now < due {
                    return Some(due);
                }
            }
        }
        self.pending = None;
        if self.shown != text {
            text.clone_into(&mut self.shown);
        }
        None
    }
}
#[derive(Default)]
struct Line {
    id: u64,
    source: Draft,
    target: Draft,
    until: Option<Instant>,
    pending_final: Option<Instant>,
}
#[derive(Default)]
pub struct Reader {
    lines: VecDeque<Line>,
    mode: Option<Mode>,
    head: Option<u64>,
    wake: Option<Instant>,
}
impl Reader {
    pub fn due(&mut self, now: Instant) -> bool {
        if self.wake.is_some_and(|time| now >= time) {
            self.wake = None;
            return true;
        }
        false
    }
    pub fn frame<'a>(
        &mut self,
        rows: &'a VecDeque<Pair>,
        mode: Mode,
        now: Instant,
    ) -> (Cow<'a, VecDeque<Pair>>, bool) {
        if self.mode != Some(mode) || rows.is_empty() {
            self.lines.clear();
            self.head = None;
            self.mode = Some(mode);
        }
        self.wake = None;
        let previous_head = self.head;
        self.head = rows
            .iter()
            .rev()
            .take(2)
            .find(|p| mode != Mode::Translated || !p.translated.is_empty())
            .map(|p| p.id);
        let mut output = Cow::Borrowed(rows);
        let mut protect = false;
        // Only the current sentence and its immediate predecessor may affect
        // live pacing. Never replay a queue after a burst or a slow translation.
        self.lines
            .retain(|l| rows.iter().rev().take(2).any(|p| p.id == l.id));
        for (offset, p) in rows.iter().rev().take(2).enumerate() {
            let known = self.lines.iter().position(|l| l.id == p.id);
            let line = if let Some(i) = known {
                &mut self.lines[i]
            } else {
                self.lines.push_back(Line {
                    id: p.id,
                    ..Default::default()
                });
                self.lines.back_mut().unwrap()
            };
            let src = line.source.update(&p.source, p.committed, now);
            line.target.translation(&p.translated, p.complete);
            if let Some(due) = src {
                self.wake = Some(self.wake.map_or(due, |t| t.min(due)));
            }
            if src.is_some() || line.target.shown != p.translated {
                let row = &mut output.to_mut()[rows.len() - 1 - offset];
                row.source.clone_from(&line.source.shown);
                row.translated.clone_from(&line.target.shown);
            }
            let (done, body) = if mode == Mode::Original {
                (p.committed, &p.source)
            } else {
                (p.complete, &p.translated)
            };
            // When ASR seals a sentence just before MT finishes, reserve a
            // short grace period for the draft already on screen. A result
            // arriving after this window must never take back the viewport.
            if body.is_empty() {
                line.until = None;
                line.pending_final = None;
                continue;
            }
            if !done {
                line.until = None;
                if offset == 1 && p.committed && previous_head == Some(p.id) {
                    line.pending_final.get_or_insert(now);
                }
                if let Some(start) = line.pending_final {
                    let due = start + Duration::from_millis(350);
                    if due > now {
                        protect = true;
                        self.wake = Some(self.wake.map_or(due, |t| t.min(due)));
                    }
                }
                continue;
            }
            if line.until.is_none() {
                let pending = line.pending_final.take();
                let timely = pending
                    .is_some_and(|start| now.duration_since(start) < Duration::from_millis(350));
                let ms = if offset == 0 || previous_head == Some(p.id) || timely {
                    (650 + body.chars().take(40).count() as u64 * 32).clamp(900, 1600)
                } else {
                    0
                };
                let deadline = now + Duration::from_millis(ms);
                line.until = Some(pending.map_or(deadline, |start| {
                    deadline.min(start + Duration::from_millis(1600))
                }));
            }
            if offset == 1 {
                let due = line.until.unwrap();
                if due > now {
                    protect = true;
                    self.wake = Some(self.wake.map_or(due, |t| t.min(due)));
                }
            }
        }
        (output, protect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(id: u64, s: &str, t: &str) -> Pair {
        Pair {
            id,
            source: s.into(),
            translated: t.into(),
            ..Default::default()
        }
    }
    #[test]
    fn pauses_preserve_text_order_and_the_raw_history_cursor() {
        use crate::captions::Captions;
        let mut c = Captions::default();
        let t = Instant::now();
        let mut req = vec![];
        for (i, s) in ["I", "would like", "to go", "home."].iter().enumerate() {
            req.push(
                c.observe(s, true, t + Duration::from_millis(1500 * i as u64))
                    .unwrap(),
            );
            let shown = visual_runs(&c.rows, 0);
            assert_eq!(shown.len(), 1);
            assert!(shown[0].source.ends_with(s));
        }
        assert_eq!(c.rows.len(), 4);
        assert_eq!(visual_runs(&c.rows, 1)[0].source, "I would like to go");
        for (i, s) in [(0, "我"), (2, "回"), (1, "想"), (3, "家。")] {
            assert!(c.apply(&req[i], s, true));
        }
        let group = visual_runs(&c.rows, 0);
        assert_eq!(group[0].source, "I would like to go home.");
        assert_eq!(group[0].translated, "我想回家。");
        assert_eq!(c.rows[2].source, "to go");
        c.observe("After a long break", true, t + Duration::from_secs(10));
        assert_eq!(visual_runs(&c.rows, 0).len(), 2);
    }

    #[test]
    fn closed_sentences_and_short_pauses() {
        let mut c = crate::captions::Captions::default();
        let t = Instant::now();
        for s in [
            "This is a complete sentence.",
            "Are you?",
            "Yes",
            "indeed",
            "今日は",
            "晴れです",
        ] {
            c.observe(s, true, t);
        }
        let g = visual_runs(&c.rows, 0);
        assert_eq!(g.len(), 3);
        assert_eq!(g[2].source, "Yes indeed今日は晴れです");
    }

    #[test]
    fn revision_does_not_duplicate_a_joined_fragment() {
        let mut c = crate::captions::Captions::default();
        let t = Instant::now();
        c.observe("We", true, t);
        c.observe("can leave", false, t + Duration::from_secs(1));
        assert_eq!(visual_runs(&c.rows, 0)[0].source, "We can leave");
        c.observe("cannot leave", true, t + Duration::from_secs(2));
        assert_eq!(visual_runs(&c.rows, 0)[0].source, "We cannot leave");
    }

    #[test]
    fn immediate_suffix_and_bounded_prefix_revision() {
        let t = Instant::now();
        for (first, tail, early) in [
            (
                "The launch will take place at five",
                "The launch will take place at six",
                "Our flight will take place at six",
            ),
            (
                "今天下午我们在中央车站等你",
                "今天下午我们在中央车站等我",
                "明天下午我们在中央车站等我",
            ),
        ] {
            let mut d = Draft::default();
            assert_eq!(d.update(first, false, t), None);
            assert_eq!(d.update(tail, false, t), None);
            assert_eq!(d.shown, tail);
            assert!(d.update(early, false, t).is_some());
            assert_eq!(d.shown, tail);
            let longer = format!("{early}!");
            assert!(d
                .update(&longer, false, t + Duration::from_millis(150))
                .is_some());
            assert_eq!(
                d.update(&longer, false, t + Duration::from_millis(220)),
                None
            );
            assert_eq!(d.shown, longer);
            assert!(d
                .update(first, false, t + Duration::from_millis(230))
                .is_some());
            d.update(first, true, t + Duration::from_millis(231));
            assert_eq!(d.shown, first);
        }
    }
    #[test]
    fn draft_rollback_expires_even_without_new_input() {
        let t = Instant::now();
        let mut r = Reader::default();
        let mut rows = VecDeque::from([pair(1, "Plane", "飞机")]);
        let _ = r.frame(&rows, Mode::Both, t);
        rows[0].source = "Plan".into();
        let (display, _) = r.frame(&rows, Mode::Both, t);
        assert_eq!(display[0].source, "Plane");
        assert_eq!(rows[0].source, "Plan");
        assert!(!r.due(t + Duration::from_millis(119)));
        assert!(r.due(t + Duration::from_millis(120)));
        assert_eq!(
            r.frame(&rows, Mode::Both, t + Duration::from_millis(120)).0[0].source,
            "Plan"
        );
    }
    #[test]
    fn translation_restarts_and_closed_clauses_are_stable() {
        let mut d = Draft::default();
        for s in ["起", "起飞了。前往月球", "起飞了。飞向月球"] {
            d.translation(s, false);
            assert_eq!(d.shown, s);
        }
        for s in ["起飞了。飞向", "起飞啦。飞向月球", "火箭已重新进入轨道"] {
            d.translation(s, false);
            assert_eq!(d.shown, "起飞了。飞向月球");
        }
        let growth = "火箭正飞向月球，接下来我们将会看到飞船与助推器分离的画面。";
        d.translation(growth, false);
        assert_eq!(d.shown, growth);
        d.translation("已分离。", true);
        assert_eq!(d.shown, "已分离。");
        d.translation("", false);
        assert_eq!(d.shown, "");
    }
    #[test]
    fn protect_one_final_without_replaying_late_history() {
        let t = Instant::now();
        let mut r = Reader::default();
        let mut rows = VecDeque::from([pair(1, "one", "一")]);
        rows[0].complete = true;
        let _ = r.frame(&rows, Mode::Both, t);
        rows.push_back(pair(2, "two", "二"));
        assert!(r.frame(&rows, Mode::Both, t + Duration::from_millis(10)).1);
        assert!(r.due(t + Duration::from_millis(900)));
        assert!(!r.frame(&rows, Mode::Both, t + Duration::from_millis(910)).1);
        rows.push_back(pair(3, "three", "三"));
        assert!(!r.frame(&rows, Mode::Both, t + Duration::from_secs(1)).1);
        rows[1].complete = true;
        assert!(!r.frame(&rows, Mode::Both, t + Duration::from_secs(2)).1);
        assert_eq!(r.lines.len(), 2);
    }
    #[test]
    fn late_final_cannot_rewind_the_live_pair() {
        for (delay, expected) in [(180, true), (490, false)] {
            let t = Instant::now();
            let mut rows = VecDeque::from([pair(1, "first", "第一")]);
            let mut reader = Reader::default();
            let _ = reader.frame(&rows, Mode::Both, t);
            rows[0].committed = true;
            rows.push_back(pair(2, "next", ""));
            assert!(reader.frame(&rows, Mode::Both, t).1);
            rows[0].complete = true;
            rows[0].translated = "第一句".into();
            assert_eq!(
                reader
                    .frame(&rows, Mode::Both, t + Duration::from_millis(delay))
                    .1,
                expected
            );
            assert!(
                !reader
                    .frame(&rows, Mode::Both, t + Duration::from_millis(1601))
                    .1
            );
        }
    }
}
