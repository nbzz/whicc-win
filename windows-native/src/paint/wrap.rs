//! Retain soft breaks in the displayed copy only. DirectWrite remains the
//! authority on word boundaries, glyph width, overflow and line count.
use super::*;
use std::cell::RefCell;

type Paragraph = (IDWriteTextLayout, f32, f32);
#[derive(Default)]
pub(super) struct WrapCache(RefCell<VecDeque<Entry>>);
struct Entry {
    id: u64,
    source: bool,
    width: f32,
    size: f32,
    weight: u16,
    family: String,
    centered: bool,
    text: String,
    breaks: Vec<usize>,
    paragraph: Paragraph,
}

// Map DirectWrite's UTF-16 line lengths back to byte offsets in the original.
// Only synthetic newlines are removed. Explicit line breaks bypass this cache.
fn cuts(p: &Paragraph, text: &str) -> Result<Vec<usize>> {
    let lines = (p.1 / p.2).round() as usize;
    if lines <= 1 {
        return Ok(Vec::new());
    }
    let mut metrics = vec![DWRITE_LINE_METRICS::default(); lines];
    let mut n = 0;
    unsafe {
        p.0.GetLineMetrics(Some(&mut metrics), &mut n)?;
    }
    let mut chars = text.chars();
    let mut offset = 0;
    let mut result = Vec::new();
    for line in metrics.iter().take(n.saturating_sub(1) as usize) {
        let mut units = (line.length - line.newlineLength) as usize;
        while units > 0 {
            let Some(ch) = chars.next() else {
                return Ok(Vec::new());
            };
            units = units.saturating_sub(ch.len_utf16());
            offset += ch.len_utf8();
        }
        result.push(offset);
    }
    Ok(result)
}

// Map an old line start through a single edit. Never join two hypotheses,
// split a Latin word, or manufacture a boundary inside an emoji cluster.
fn anchors(old: &str, breaks: &[usize], new: &str, natural: &[usize]) -> Vec<usize> {
    let prefix = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let mut keep = Vec::new();
    for (i, &cut) in breaks.iter().enumerate() {
        let pos = if cut < prefix {
            cut
        } else if cut >= old.len() - suffix && suffix > 0 {
            new.len() - (old.len() - cut)
        } else {
            continue;
        };
        if pos == 0
            || pos >= new.len()
            || (i > 0 && natural.get(i - 1).is_none_or(|&prev| prev >= pos))
        {
            continue;
        }
        let next = natural.get(i).copied().unwrap_or(new.len());
        if next <= pos || new[pos..next].chars().take(9).count() > 8 {
            continue;
        }
        let before = new[..pos].chars().next_back().unwrap();
        let after = new[pos..].chars().next().unwrap();
        if (before.is_whitespace() && after.is_alphanumeric())
            || (crate::segment::compact(before) && crate::segment::compact(after))
        {
            keep.push(pos);
        }
    }
    keep
}

impl Canvas {
    pub fn reset_wraps(&self) {
        self.wraps.0.borrow_mut().clear();
        self.bands.replace(Default::default());
    }

    pub(super) fn caption_line(
        &self,
        pair: &Pair,
        source: bool,
        width: f32,
        size: f32,
        cfg: &Settings,
    ) -> Result<Paragraph> {
        let text = if source {
            &pair.source
        } else {
            &pair.translated
        };
        if text.is_empty() || text.contains(['\r', '\n']) {
            return self.paragraph(text, width, size, cfg);
        }
        let family = subtitle_family(cfg, text);
        let mut cache = self.wraps.0.borrow_mut();
        let prev = cache
            .iter()
            .position(|e| e.id == pair.id && e.source == source)
            .and_then(|i| cache.remove(i))
            .filter(|e| {
                e.width == width
                    && e.size == size
                    && e.weight == cfg.font_weight
                    && e.family == family
                    && e.centered == cfg.centered
            });
        if let Some(e) = prev.as_ref().filter(|e| e.text == *text) {
            let result = e.paragraph.clone();
            cache.push_back(prev.unwrap());
            return Ok(result);
        }
        let mut paragraph = self.paragraph(text, width, size, cfg)?;
        let mut breaks = cuts(&paragraph, text)?;
        if let Some(old) = prev.filter(|e| !e.breaks.is_empty()) {
            let keep = anchors(&old.text, &old.breaks, text, &breaks);
            if !keep.is_empty() {
                let mut display = text.to_owned();
                for &pos in keep.iter().rev() {
                    display.insert(pos, '\n')
                }
                let trial = self.paragraph(&display, width, size, cfg)?;
                // Reject extra lines or cascading reflow on overflow.
                if trial.1 <= paragraph.1
                    || (trial.1 == old.paragraph.1 && breaks.len() + 1 == old.breaks.len())
                {
                    let mapped = cuts(&trial, text)?;
                    if keep.iter().all(|pos| mapped.contains(pos)) {
                        paragraph = trial;
                        breaks = mapped;
                    }
                }
            }
        }
        if cache.len() >= 32 {
            cache.pop_front();
        }
        cache.push_back(Entry {
            id: pair.id,
            source,
            width,
            size,
            weight: cfg.font_weight,
            family: family.to_owned(),
            centered: cfg.centered,
            text: text.clone(),
            breaks,
            paragraph: paragraph.clone(),
        });
        Ok(paragraph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_width_before_same_suffix() {
        let a = "The spacecraft approached the moon today.";
        let b = "The craft approached the moon today.";
        assert_eq!(
            anchors(
                a,
                &[a.find("moon").unwrap()],
                b,
                &[b.find("today").unwrap()]
            ),
            vec![b.find("moon").unwrap()]
        );
        assert!(anchors(a, &[a.find("moon").unwrap()], b, &[b.find("the").unwrap()]).is_empty());
        assert!(anchors("hello", &[2], "hello world", &[6]).is_empty());
        assert!(anchors("🚀飞往月球", &[10], "🚀飞往月球了", &[13]) == [10]);
    }
    #[test]
    fn directwrite_preserves_a_real_break_and_resets_on_resize() -> Result<()> {
        let c = Canvas::new()?;
        let cfg = Settings::default();
        let mut p = Pair {
            id: 12,
            source: "WWWW fly to the moon today".into(),
            ..Default::default()
        };
        let mut verified = false;
        for w in (140..300).step_by(4) {
            c.reset_wraps();
            let a = c.caption_line(&p, true, w as f32, 22., &cfg)?;
            let old = cuts(&a, &p.source)?;
            let revised = p.source.replace("WWWW", "WWW");
            let free = c.paragraph(&revised, w as f32, 22., &cfg)?;
            let natural = cuts(&free, &revised)?;
            if old.len() != 1 || natural.len() != 1 || natural[0] < old[0] {
                continue;
            }
            p.source = revised;
            let b = c.caption_line(&p, true, w as f32, 22., &cfg)?;
            assert_eq!(cuts(&b, &p.source)?, [old[0] - 1]);
            p.committed = true;
            assert_eq!(
                cuts(&c.caption_line(&p, true, w as f32, 22., &cfg)?, &p.source)?,
                [old[0] - 1]
            );
            assert!(cuts(&c.caption_line(&p, true, 640., 22., &cfg)?, &p.source)?.is_empty());
            verified = true;
            break;
        }
        assert!(verified);
        Ok(())
    }
}
