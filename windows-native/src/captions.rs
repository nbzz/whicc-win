use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Original,
    Translated,
    #[default]
    Both,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Pair {
    pub id: u64,
    // Display-only grouping. Never use this as a request or history ID.
    #[serde(skip)]
    pub(crate) run: u64,
    pub revision: u32,
    pub source: String,
    pub translated: String,
    pub committed: bool,
    pub complete: bool,
    #[serde(skip)]
    pub(crate) displayed_revision: u32,
    #[serde(skip)]
    pub(crate) valid_from: u32,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub previous: Option<String>,
    pub id: u64,
    pub revision: u32,
    pub text: String,
    pub committed: bool,
}

#[derive(Default)]
pub struct Captions {
    pub rows: VecDeque<Pair>,
    serial: u64,
    last_end: Option<Instant>,
    changed: Option<Instant>,
    requested: Option<(Instant, usize)>,
}

impl Captions {
    pub fn clear(&mut self) {
        // Do not reuse IDs while a worker may still be returning old text.
        self.rows.clear();
        self.last_end = None;
        self.changed = None;
        self.requested = None;
    }

    fn active(&mut self, text: &str, now: Instant) -> &mut Pair {
        if self.rows.back().is_none_or(|r| r.committed) {
            self.serial += 1;
            let run = self
                .last_end
                .take()
                .filter(|last| now.saturating_duration_since(*last) < Duration::from_secs(3))
                .and_then(|_| crate::reading::continue_run(&self.rows, text))
                .unwrap_or(self.serial);
            if self.rows.len() == 120 {
                self.rows.pop_front();
            }
            self.rows.push_back(Pair {
                id: self.serial,
                run,
                ..Pair::default()
            });
        }
        self.rows.back_mut().unwrap()
    }

    // Each snapshot replaces the entire active utterance. Silence on the
    // Windows audio device is not evidence of an ASR sentence boundary.
    pub fn observe(&mut self, text: &str, done: bool, now: Instant) -> Option<Request> {
        let text = text.trim();
        if !text.is_empty() {
            let row = self.active(text, now);
            if row.source != text {
                if !text.starts_with(&row.source) {
                    // Keep this utterance visible until its replacement is ready.
                    // valid_from still blocks late tokens from the superseded source.
                    row.valid_from = row.revision + 1;
                }
                row.source = text.to_owned();
                row.revision += 1;
                self.changed = Some(now);
            }
        }
        if done {
            self.last_end = Some(now);
            self.commit()
        } else {
            self.tick(now)
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<Request> {
        self.changed?;
        let p = self.rows.back()?;
        if self.requested.is_some_and(|(t, revision)| {
            revision == p.revision as usize || now.duration_since(t) < Duration::from_millis(310)
        }) {
            return None;
        }
        if p.source.chars().count() < 3
            && now.duration_since(self.changed?) < Duration::from_millis(400)
        {
            return None;
        }
        self.requested = Some((now, p.revision as usize));
        self.request(false)
    }

    fn request(&mut self, committed: bool) -> Option<Request> {
        let p = self.rows.back_mut()?;
        let text = p.source.trim().to_string();
        if text.is_empty() || p.committed {
            return None;
        }
        p.committed = committed;
        if committed {
            p.revision += 1;
        }
        Some(Request {
            previous: None,
            id: p.id,
            revision: p.revision,
            text,
            committed,
        })
    }

    pub fn commit(&mut self) -> Option<Request> {
        self.changed = None;
        self.requested = None;
        self.request(true)
    }

    // Replacing a translator does not restart capture. Invalidate in-flight
    // responses and schedule missing history newest first, one row at a time.
    pub fn refresh(&mut self, clear: bool) -> VecDeque<Request> {
        self.requested = None;
        let mut backlog = VecDeque::new();
        for p in self.rows.iter_mut().rev() {
            p.revision += 1;
            p.valid_from = p.revision;
            if clear {
                p.translated.clear();
                p.displayed_revision = 0;
                p.complete = false;
            }
            if p.committed && !p.complete {
                backlog.push_back(Request {
                    previous: None,
                    id: p.id,
                    revision: p.revision,
                    text: p.source.clone(),
                    committed: true,
                });
            }
        }
        backlog
    }
    pub fn apply(&mut self, req: &Request, text: &str, done: bool) -> bool {
        let Some(p) = self.rows.iter_mut().rev().find(|p| p.id == req.id) else {
            return false;
        };
        // A slow translation of a still-valid prefix can be shown while
        // the source grows. Never let it overwrite a newer translation or
        // reuse a response across a correction, target change or final.
        let prefix = !p.committed
            && !req.committed
            && req.revision < p.revision
            && req.revision >= p.valid_from
            && p.source.starts_with(&req.text);
        if p.complete
            || req.revision < p.displayed_revision
            || (!prefix && req.revision != p.revision)
            || text.trim().is_empty()
        {
            return false;
        }
        // Do not replace a readable draft with the first token of its revision.
        // A completed revision may legitimately be shorter.
        if !done
            && req.revision > p.displayed_revision
            && text.trim().chars().count() < p.translated.chars().count()
        {
            return false;
        }
        p.displayed_revision = req.revision;
        p.translated = text.trim().to_string();
        p.complete = done && req.committed;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correction_holds_draft_without_accepting_stale_tokens() {
        let mut c = Captions::default();
        let now = Instant::now();
        let prev = c.observe("Hello", true, now).unwrap();
        assert!(c.apply(&prev, "你好", true));
        let draft = c.observe("I like trains", false, now).unwrap();
        assert!(c.apply(&draft, "我喜欢火车", true));
        let final_req = c.observe("I like planes.", true, now).unwrap();
        assert!(!c.apply(&draft, "过期", true));
        assert!(!c.apply(&final_req, "我", false));
        assert_eq!(c.rows.back().unwrap().translated, "我喜欢火车");
        assert!(c.apply(&final_req, "我爱飞机", true));
        assert_eq!(c.rows.back().unwrap().translated, "我爱飞机");
        assert_eq!(c.rows.front().unwrap().translated, "你好");
    }
    #[test]
    fn stream_and_late_translation() {
        let mut c = Captions::default();
        let now = Instant::now();
        let first = c.observe("Starship", false, now).unwrap();
        assert!(c.observe("Starship", false, now).is_none());
        let updated = c
            .observe("Starlink", false, now + Duration::from_secs(1))
            .unwrap();
        assert!(!c.apply(&first, "过期", true));
        assert!(c.apply(&updated, "星链", true));
        let done = c.observe("Starlink", true, now).unwrap();
        let next = c.observe("Altitude 1.25", true, now).unwrap();
        assert!(c.apply(&next, "高度 1.25", true));
        assert!(!c.apply(&done, "星", false));
        assert!(c.apply(&done, "星链", true));
        assert_eq!(c.rows[0].translated, "星链");
        assert_eq!(c.rows[1].source, "Altitude 1.25");
        c.clear();
        c.observe("再来", false, now);
        assert!(!c.apply(&next, "迟到", true));
    }
    #[test]
    fn changing_translation_keeps_history_and_rejects_late_work() {
        let mut c = Captions::default();
        let now = Instant::now();
        let first = c.observe("First", true, now).unwrap();
        c.apply(&first, "第一句", true);
        let old = c.observe("Second", true, now).unwrap();
        let next = c.refresh(false);
        assert_eq!(next.len(), 1);
        assert!(!c.apply(&old, "旧请求", true));
        assert!(c.apply(&next[0], "第二句", true));
        let new_lang = c.refresh(true);
        assert_eq!(new_lang[0].text, "Second");
        assert_eq!(new_lang[1].text, "First");
        assert!(c.rows.iter().all(|p| p.translated.is_empty()));
    }
    #[test]
    fn growing_input_can_receive_a_slow_valid_prefix() {
        let now = Instant::now();
        let mut c = Captions::default();
        let old = c.observe("We are", false, now).unwrap();
        let fresh = c
            .observe("We are ready", false, now + Duration::from_millis(340))
            .unwrap();
        assert!(c.apply(&old, "我们", true));
        assert!(c.apply(&fresh, "我们准备好了", true));
        assert!(!c.apply(&old, "旧消息", true));
        c.refresh(true);
        c.observe("We are ready to start", false, now + Duration::from_secs(2));
        assert!(!c.apply(&fresh, "目标语言已改变", true));
    }

    #[test]
    fn no_false_endpoint() {
        let mut c = Captions::default();
        let t = Instant::now();
        c.observe("字", false, t);
        assert!(!c.tick(t + Duration::from_secs(5)).unwrap().committed);
        c.observe("字幕", false, t);
        assert_eq!(c.observe("", true, t).unwrap().text, "字幕");
        assert!(c.observe("", true, t).is_none());
        assert_eq!(c.rows.len(), 1);
    }
    #[test]
    fn bounded_history() {
        let mut c = Captions::default();
        for _ in 0..5000 {
            c.observe("点火。", true, Instant::now());
        }
        assert_eq!(c.rows.len(), 120);
        assert_eq!(c.rows[0].id, 4881);
    }
}
