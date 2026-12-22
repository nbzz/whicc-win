//! A searchable settings subpage. The native single-line edit handles IME,
//! clipboard and selection. IDs remain stable while filtering and paging.
use crate::i18n::{self, tr};
use crate::{
    locales::{target_label, SOURCES, TARGETS},
    paint::*,
    panel::{Action, Field, Hits, SIZES},
    Settings,
};
use windows::core::Result;
use Field::*;
pub const PAGE: usize = 9;
pub const EDIT: [f32; 4] = [295., 134., 681., 20.];

struct Item {
    value: String,
    name: String,
    detail: String,
    search: String,
    disabled: bool,
}
impl Item {
    fn new(value: &str, name: &str, detail: &str, aliases: &str) -> Self {
        Self {
            value: value.into(),
            disabled: false,
            name: name.into(),
            detail: detail.into(),
            search: format!("{name} {detail} {aliases} {value}").to_lowercase(),
        }
    }
}
pub struct Picker {
    pub field: Field,
    all: Vec<Item>,
    pub processes: Vec<crate::sources::AppSource>,
    matches: Vec<usize>,
    cursor: usize,
    first: usize,
    selected: String,
}
impl Picker {
    pub fn new(field: Field, s: &Settings, canvas: &Canvas) -> Self {
        Self::with_app_capture(field, s, canvas, crate::sources::app_capture_supported())
    }
    pub(crate) fn with_app_capture(
        field: Field,
        s: &Settings,
        canvas: &Canvas,
        supported: bool,
    ) -> Self {
        let mut processes = vec![];
        let (all, selected): (Vec<_>, String) = match field {
            Audio => {
                if supported {
                    processes = crate::sources::list();
                }
                let mut items = vec![
                    Item::new(
                        "system",
                        crate::panel::audio_name(false),
                        tr("picker.all"),
                        tr("picker.speaker"),
                    ),
                    Item::new(
                        "mic",
                        crate::panel::audio_name(true),
                        tr("picker.record"),
                        "microphone",
                    ),
                ];
                if !supported {
                    let mut disabled = Item::new(
                        "app",
                        tr("audio.app"),
                        tr("audio.app_disabled"),
                        tr("picker.app"),
                    );
                    disabled.disabled = true;
                    items.push(disabled);
                }
                for p in &processes {
                    items.push(Item::new(
                        &p.pid.to_string(),
                        &p.label,
                        tr("picker.app"),
                        "",
                    ));
                }
                let current = s
                    .process
                    .as_ref()
                    .map(|p| p.pid.to_string())
                    .unwrap_or_else(|| if s.mic { "mic".into() } else { "system".into() });
                (items, current)
            }
            Source => (
                SOURCES
                    .iter()
                    .map(|&(name, locale, target)| {
                        let aliases = TARGETS
                            .iter()
                            .find(|l| l.0 == target)
                            .map_or("自动识别", |l| l.2);
                        Item::new(
                            locale,
                            i18n::language(locale),
                            locale,
                            &format!("{name} {target} {aliases}"),
                        )
                    })
                    .collect(),
                s.language.clone(),
            ),
            Target => (
                TARGETS
                    .iter()
                    .map(|&(name, code, aliases)| {
                        Item::new(name, target_label(name), code, aliases)
                    })
                    .collect(),
                s.target.clone(),
            ),
            Family => (
                canvas
                    .families()
                    .into_iter()
                    .map(|FontFamily { name, local, alias }| {
                        let display = if local.is_empty() {
                            name.clone()
                        } else {
                            format!("{local}   ·   {name}")
                        };
                        Item::new(&name, &display, "", &alias)
                    })
                    .collect(),
                s.family.clone(),
            ),
            Size => (
                SIZES.iter().copied().map(Item::number).collect(),
                s.font.to_string(),
            ),
            _ => unreachable!(),
        };
        let mut p = Self {
            field,
            all,
            processes,
            selected,
            cursor: 0,
            first: 0,
            matches: vec![],
        };
        p.filter("");
        p
    }
    pub fn filter(&mut self, query: &str) {
        let q = query.trim().to_lowercase();
        self.cursor = 0;
        self.first = 0;
        if matches!(self.field, Size) {
            let (base, range) = (SIZES.len(), 14..=72);
            self.all.truncate(base);
            if !q.is_empty() {
                self.matches.clear();
                if let Ok(n) = q.parse::<u32>() {
                    if range.contains(&n) {
                        self.all.push(Item::number(n));
                        self.matches.push(base);
                    }
                }
                return;
            }
            if !self.all.iter().any(|i| i.value == self.selected) {
                if let Ok(n) = self.selected.parse() {
                    self.all.push(Item::number(n));
                }
            }
        }
        self.matches = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, row)| q.split_whitespace().all(|t| row.search.contains(t)))
            .map(|(i, _)| i)
            .collect();
        if q.is_empty() {
            self.cursor = self
                .matches
                .iter()
                .position(|&i| self.all[i].value == self.selected)
                .unwrap_or(0);
            self.first = (self.cursor / PAGE) * PAGE;
        } else {
            self.matches.sort_by_key(|&i| {
                let row = &self.all[i];
                if row.disabled {
                    return 3;
                }
                if row.value.eq_ignore_ascii_case(&q)
                    || row.detail.eq_ignore_ascii_case(&q)
                    || row.name.to_lowercase() == q
                {
                    0
                } else if row.search.starts_with(&q) || row.detail.to_lowercase().starts_with(&q) {
                    1
                } else {
                    2
                }
            });
        }
    }
    pub fn step(&mut self, delta: isize) {
        self.cursor = self.cursor.saturating_add_signed(delta).min(
            self.matches
                .iter()
                .rposition(|&i| !self.all[i].disabled)
                .unwrap_or(0),
        );
        self.first = (self.cursor / PAGE) * PAGE;
    }
    pub fn choice(&self, idx: Option<usize>) -> Option<&str> {
        self.matches
            .get(idx.unwrap_or(self.cursor))
            .filter(|&&i| !self.all[i].disabled)
            .map(|&i| self.all[i].value.as_str())
    }
    pub fn draw(&self, c: &Canvas, hits: &mut Hits, v: &crate::panel::Status) -> Result<()> {
        let hot = v.hot;
        use Action::{Cancel, Page, Pick};
        let (title, help) = match self.field {
            Audio if self.all.iter().any(|row| row.disabled) => {
                (tr("picker.audio"), tr("picker.audio_basic"))
            }
            Audio => (tr("picker.audio"), tr("picker.audio_hint")),
            Family => (tr("picker.font"), tr("picker.font_hint")),
            Source => (tr("picker.source"), tr("picker.source_hint")),
            Target => (tr("picker.target"), tr("picker.target_hint")),
            Size => (tr("picker.size"), tr("picker.size_hint")),
            _ => unreachable!(),
        };
        c.label(title, 24., [248., 55., 320., 46.], INK, true, false)?;
        c.label(help, 13., [556., 58., 450., 42.], MUTED, false, true)?;
        crate::panel::field_frame(c, [248., 124., 756., 36.], true, false)?;
        c.icon(
            if matches!(self.field, Size) {
                "\u{e3c9}"
            } else {
                "\u{e8b6}"
            },
            20.,
            [257., 119., 33., 47.],
            MUTED,
        )?;
        let n = self.matches.len();
        c.label(
            &i18n::count("picker.count", n),
            13.,
            [250., 174., 130., 32.],
            MUTED,
            false,
            false,
        )?;
        c.label(
            tr("picker.keys"),
            13.,
            [729., 174., 275., 32.],
            MUTED,
            false,
            true,
        )?;
        c.rect(248., 212., 756., 468., 7., WHITE)?;
        if n == 0 {
            c.label(
                if matches!(self.field, Size) {
                    tr("picker.range")
                } else {
                    tr("picker.none")
                },
                15.,
                [248., 328., 756., 48.],
                MUTED,
                false,
                true,
            )?;
        }
        for (offset, &i) in self.matches.iter().skip(self.first).take(PAGE).enumerate() {
            let row = &self.all[i];
            let index = self.first + offset;
            let action = Pick(index);
            let y = 212. + offset as f32 * 52.;
            let area = [248., y, 756., 52.];
            if row.disabled {
                // Hover-only hit region. No Pick index, selection mark or focus background.
                hits.push((Action::AppUnavailable, area));
                let dim = 0x85898f;
                c.label(&row.name, 15., [297., y, 439., 52.], dim, false, false)?;
                c.label(&row.detail, 14., [740., y, 238., 52.], dim, false, true)?;
                if hot == Action::AppUnavailable {
                    c.rect(278., y + 54., 696., 42., 6., 0xc9cdd2)?;
                    c.rect(279., y + 55., 694., 40., 5., 0xf8f9fb)?;
                    c.label(
                        tr("error.app_unsupported"),
                        14.,
                        [292., y + 55., 668., 40.],
                        INK,
                        false,
                        false,
                    )?;
                }
                continue;
            }
            hits.push((action, area));
            if self.cursor == index || hot == action {
                c.rect(
                    252.,
                    y + 2.,
                    748.,
                    48.,
                    5.,
                    if index == self.cursor {
                        0xe3eefb
                    } else {
                        0xf0f4f8
                    },
                )?;
            }
            if row.value == self.selected {
                c.icon("\u{e5ca}", 20., [258., y, 30., 52.], ACCENT)?;
            }
            c.label(&row.name, 15., [297., y, 439., 52.], INK, false, false)?;
            if self.field == Family {
                c.write(
                    &row.value,
                    tr("picker.sample"),
                    19.,
                    [738., y, 240., 52.],
                    INK,
                    false,
                    true,
                )?;
            } else {
                c.label(&row.detail, 14., [740., y, 238., 52.], MUTED, false, true)?;
            }
        }
        let pages = n.div_ceil(PAGE).max(1);
        c.label(
            &format!("{} / {pages}", self.first / PAGE + 1),
            14.,
            [373., 705., 90., 42.],
            INK,
            false,
            true,
        )?;
        for (action, label, x, enabled) in [
            (Page(-1), tr("picker.prev"), 248., self.first > 0),
            (Page(1), tr("picker.next"), 468., self.first + PAGE < n),
            (Cancel, tr("picker.back"), 882., true),
        ] {
            let rect = [x, 708., 122., 36.];
            if enabled {
                hits.push((action, rect));
            }
            crate::panel::draw_button(c, v, action, label, rect, false, enabled)?;
        }
        Ok(())
    }
}
impl Item {
    fn number(n: u32) -> Self {
        let value = n.to_string();
        Self::new(&value, &value, "px", "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localized_search_keeps_model_identifiers() {
        let c = Canvas::new().unwrap();
        let s = Settings::default();
        for tag in i18n::supported() {
            i18n::select(tag);
            let mut source = Picker::new(Source, &s, &c);
            source.filter(i18n::language("fr-CA"));
            assert_eq!(source.choice(None), Some("fr-CA"), "{tag}");
            let mut target = Picker::new(Target, &s, &c);
            for query in [i18n::language("ja"), "日语", "ja", "Japanese"] {
                target.filter(query);
                assert_eq!(target.choice(None), Some("日语"), "{tag} {query}");
            }
        }
    }
    #[test]
    fn search_rows_are_stable() {
        let c = Canvas::new().unwrap();
        let s = Settings::default();
        let mut p = Picker::new(Target, &s, &c);
        for (query, value) in [
            ("zh", "中文"),
            ("en", "英语"),
            ("zh-tr", "繁体中文"),
            ("Cantonese", "粤语"),
            ("萨克语", "阿拉伯字母哈萨克语"),
        ] {
            p.filter(query);
            assert_eq!(p.choice(None), Some(value));
        }
        p.filter("");
        p.step(999);
        assert_eq!(p.choice(None), Some(TARGETS.last().unwrap().0));
        p.filter("xyzzy");
        assert!(p.choice(None).is_none());
        let mut p = Picker::new(Source, &s, &c);
        p.filter("en-gb");
        assert_eq!(p.choice(None), Some("en-GB"));
        let mut p = Picker::new(Family, &s, &c);
        println!("{} font families", p.all.len());
        assert!(p.all.len() > 2);
        p.filter("Inter");
        assert_eq!(p.choice(None), Some("Inter"));
        p.filter("思源黑体");
        assert_eq!(p.choice(None), Some("Noto Sans SC"));
        {
            let (field, good, bad) = (Size, "31", "73");
            let mut p = Picker::new(field, &s, &c);
            p.filter(good);
            assert_eq!(p.choice(None), Some(good));
            for q in ["0", "-1", "x", bad] {
                p.filter(q);
                assert!(p.choice(None).is_none());
            }
            p.filter("");
            assert!(p.choice(None).is_some());
        }
    }
}
