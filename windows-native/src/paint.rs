use crate::{
    captions::{Mode, Pair},
    Settings, TextShadow,
};
use std::collections::VecDeque;
use windows::{
    core::{w, Interface, Result, PCWSTR},
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
};
use windows_numerics::Vector2;

fn subtitle_family<'a>(cfg: &'a Settings, text: &str) -> &'a str {
    if text.is_ascii() && cfg.family == "Noto Sans SC" {
        "Inter"
    } else {
        &cfg.family
    }
}

pub fn system_font() -> &'static str {
    match crate::i18n::code() {
        "ja" => "Yu Gothic UI",
        "ko" => "Malgun Gothic",
        "zh-TW" => "Microsoft JhengHei UI",
        "zh-CN" => "Microsoft YaHei UI",
        _ => "Segoe UI",
    }
}
fn display_locale() -> PCWSTR {
    match crate::i18n::code() {
        "zh-CN" => w!("zh-cn"),
        "zh-TW" => w!("zh-tw"),
        "ja" => w!("ja-jp"),
        "ko" => w!("ko-kr"),
        _ => w!("en-us"),
    }
}
fn color(rgb: u32) -> D2D1_COLOR_F {
    let channel = |n: u32| ((rgb >> n) & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.,
    }
}

// Cache only single-line UI labels. Live speech never goes into this map.
#[derive(Hash, PartialEq, Eq)]
struct LabelKey {
    family: String,
    text: String,
    size: u32,
    width: u32,
    weight: i32,
    center: bool,
}
type LabelCache = std::cell::RefCell<std::collections::HashMap<LabelKey, (IDWriteTextLayout, f32)>>;
#[derive(Clone)]
pub struct FontFamily {
    pub name: String,
    pub local: String,
    pub alias: String,
}
mod wrap;

// When a draft contracts, do not bring a row back from above the viewport.
// A new sentence, a settings change or explicit scrollback gets a fresh fit.
#[derive(PartialEq)]
struct BandKey {
    head: u64,
    width: f32,
    height: f32,
    size: f32,
    weight: u16,
    family: String,
    centered: bool,
}
type BandMemory = std::cell::RefCell<[Option<(BandKey, usize)>; 2]>;

pub struct Canvas {
    wraps: wrap::WrapCache,
    bands: BandMemory,
    #[cfg(test)]
    pub overflow: std::cell::RefCell<Vec<String>>,
    labels: LabelCache,
    families: std::cell::RefCell<Option<Vec<FontFamily>>>,
    rt: ID2D1DCRenderTarget,
    dw: IDWriteFactory,
    fonts: IDWriteFontCollection,
}

pub struct View<'a> {
    pub protect_previous: bool,
    pub settings: &'a Settings,
    pub rows: &'a VecDeque<Pair>,
    pub hint: &'a str,
    pub scroll: usize,
    pub hovered: bool,
}
pub const PAPER: u32 = 0x242528;
pub const INK: u32 = 0x172133;
pub const MUTED: u32 = 0x526278;
pub const ACCENT: u32 = 0x0067c0;
pub const WHITE: u32 = 0xffffff;

impl Canvas {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            })?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let f: IDWriteFactory5 = dw.cast()?;
            let builder = f.CreateFontSetBuilder()?;
            for name in [
                "Inter.ttf",
                "NotoSansSC.ttf",
                "MaterialIcons-Regular.ttf",
                "fa-solid-900.ttf",
            ] {
                let path = crate::resource("assets").join(name);
                let path: Vec<_> = path.to_string_lossy().encode_utf16().chain([0]).collect();
                builder.AddFontFile(&dw.CreateFontFileReference(PCWSTR(path.as_ptr()), None)?)?;
            }
            let fonts = f
                .CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?
                .cast()?;
            Ok(Self {
                rt,
                dw,
                fonts,
                labels: LabelCache::default(),
                wraps: Default::default(),
                bands: Default::default(),
                #[cfg(test)]
                overflow: Default::default(),
                families: Default::default(),
            })
        }
    }

    // Enumerate installed families only when opening the picker. Keep the
    // English name for persistence and the localized name for display/search.
    pub fn clear_families(&self) {
        self.families.take();
        self.labels.borrow_mut().clear();
    }
    pub fn families(&self) -> Vec<FontFamily> {
        if let Some(items) = self.families.borrow().as_ref() {
            return items.clone();
        }
        let mut list = vec![
            FontFamily {
                name: "Noto Sans SC".into(),
                local: match crate::i18n::code() {
                    "zh-CN" => "思源黑体",
                    "zh-TW" => "思源黑體",
                    _ => "",
                }
                .into(),
                alias: "思源黑体 思源黑體".into(),
            },
            FontFamily {
                name: "Inter".into(),
                local: String::new(),
                alias: String::new(),
            },
        ];
        unsafe {
            let mut collection = None;
            if self
                .dw
                .GetSystemFontCollection(&mut collection, true)
                .is_err()
            {
                return list;
            }
            let Some(collection) = collection else {
                return list;
            };
            for i in 0..collection.GetFontFamilyCount() {
                let Ok(names) = collection.GetFontFamily(i).and_then(|f| f.GetFamilyNames()) else {
                    continue;
                };
                let read = |locale: PCWSTR, fallback: bool| -> Option<String> {
                    let mut index = 0;
                    let mut exists = Default::default();
                    names.FindLocaleName(locale, &mut index, &mut exists).ok()?;
                    if !exists.as_bool() {
                        if !fallback {
                            return None;
                        }
                        index = 0;
                    }
                    let n = names.GetStringLength(index).ok()? as usize;
                    let mut buf = vec![0; n + 1];
                    names.GetString(index, &mut buf).ok()?;
                    Some(String::from_utf16_lossy(&buf[..n]))
                };
                let Some(name) = read(w!("en-us"), true) else {
                    continue;
                };
                if name.is_empty()
                    || name.starts_with('@')
                    || matches!(
                        name.as_str(),
                        "Inter" | "Noto Sans SC" | "Material Icons" | "Webdings" | "Symbol"
                    )
                    || name.starts_with("Wingdings")
                    || name.starts_with("Font Awesome")
                    || name.starts_with("Segoe MDL2")
                    || name.starts_with("Segoe Fluent Icons")
                {
                    continue;
                }
                let local = read(display_locale(), false)
                    .filter(|s| s != &name)
                    .unwrap_or_default();
                let alias = read(w!("zh-cn"), false)
                    .filter(|s| s != &name && s != &local)
                    .unwrap_or_default();
                list.push(FontFamily { name, local, alias });
            }
        }
        list[2..].sort_by_cached_key(|f| (f.local.is_empty(), f.name.to_lowercase()));
        list.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        self.families.replace(Some(list.clone()));
        list
    }

    pub fn frame(
        &self,
        dc: *mut std::ffi::c_void,
        width: i32,
        height: i32,
        scale: f32,
        draw: impl FnOnce(f32, f32) -> Result<()>,
    ) -> Result<()> {
        unsafe {
            self.rt.BindDC(
                HDC(dc),
                &RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
            )?;
            self.rt.SetDpi(96. * scale, 96. * scale);
            self.rt.BeginDraw();
            self.rt.Clear(None);
            let result = draw(width as f32 / scale, height as f32 / scale);
            self.rt.EndDraw(None, None)?;
            result
        }
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: u32) -> Result<()> {
        self.fill([x, y, w, h], r, rgb, 1.)
    }
    fn fill(&self, [x, y, w, h]: [f32; 4], r: f32, rgb: u32, a: f32) -> Result<()> {
        unsafe {
            let brush = self
                .rt
                .CreateSolidColorBrush(&D2D1_COLOR_F { a, ..color(rgb) }, None)?;
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        right: x + w,
                        top: y,
                        bottom: y + h,
                    },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn layout(
        &self,
        family: &str,
        text: &str,
        size: f32,
        width: f32,
        center: bool,
        weight: i32,
        locale: PCWSTR,
    ) -> Result<IDWriteTextLayout> {
        unsafe {
            let private = matches!(
                family,
                "Inter"
                    | "Noto Sans SC"
                    | "Material Icons"
                    | "Font Awesome 6 Free"
                    | "Font Awesome 6 Free Solid"
            );
            let name: Vec<_> = family.encode_utf16().chain([0]).collect();
            let fmt = self.dw.CreateTextFormat(
                PCWSTR(name.as_ptr()),
                if private { Some(&self.fonts) } else { None },
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                locale,
            )?;
            if center {
                fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            // Use the first strong letter, so punctuation and numbers in RTL
            // captions are placed by DirectWrite in the correct paragraph.
            if text.chars().find(|c| c.is_alphabetic()).is_some_and(
                |c| matches!(c as u32,0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc),
            ) {
                fmt.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            }
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?;
            self.dw.CreateTextLayout(
                &text.encode_utf16().collect::<Vec<_>>(),
                &fmt,
                width.max(1.),
                8192.,
            )
        }
    }
    fn text(
        &self,
        layout: &IDWriteTextLayout,
        x: f32,
        y: f32,
        rgb: u32,
        shadow: TextShadow,
    ) -> Result<()> {
        unsafe {
            if shadow != TextShadow::Off {
                // Reuse the shaped text and its line breaks. DIPs scale with
                // the render target. No blur surface or per-frame bitmap copy.
                let size = layout.cast::<IDWriteTextFormat>()?.GetFontSize();
                let unit = (size / 23.).clamp(0.75, 2.);
                let (offset, alpha) = match shadow {
                    TextShadow::Light => (0.85, 0.36),
                    TextShadow::Medium => (1.2, 0.65),
                    TextShadow::Strong => (1.65, 0.88),
                    TextShadow::Off => unreachable!(),
                };
                let shade = self.rt.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        a: alpha,
                        ..color(0)
                    },
                    None,
                )?;
                let origin = Vector2 {
                    X: x + offset * unit * 0.65,
                    Y: y + offset * unit,
                };
                self.rt
                    .DrawTextLayout(origin, layout, &shade, D2D1_DRAW_TEXT_OPTIONS_NONE);
                if shadow != TextShadow::Light {
                    shade.SetOpacity(0.34);
                    for (dx, dy) in [(-0.8, 0.), (0.8, 0.), (0., -0.8), (0., 0.8)] {
                        self.rt.DrawTextLayout(
                            Vector2 {
                                X: origin.X + dx * unit,
                                Y: origin.Y + dy * unit,
                            },
                            layout,
                            &shade,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                }
            }
            let brush = self.rt.CreateSolidColorBrush(&color(rgb), None)?;
            self.rt.DrawTextLayout(
                Vector2 { X: x, Y: y },
                layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    pub fn label(
        &self,
        t: &str,
        size: f32,
        area: [f32; 4],
        rgb: u32,
        bold: bool,
        center: bool,
    ) -> Result<()> {
        let family = if crate::i18n::code() == "zh-CN" {
            "Noto Sans SC"
        } else {
            system_font()
        };
        self.write(family, t, size, area, rgb, bold, center)
    }
    pub fn icon(&self, t: &str, size: f32, area: [f32; 4], rgb: u32) -> Result<()> {
        self.write(
            if t.starts_with(['\u{f58e}', '\u{f08d}']) {
                "Font Awesome 6 Free Solid"
            } else {
                "Material Icons"
            },
            t,
            size,
            area,
            rgb,
            false,
            true,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn write(
        &self,
        family: &str,
        t: &str,
        size: f32,
        area: [f32; 4],
        rgb: u32,
        bold: bool,
        center: bool,
    ) -> Result<()> {
        let weight = if family.starts_with("Font Awesome") {
            DWRITE_FONT_WEIGHT_BLACK
        } else if bold && family == "Noto Sans SC" {
            DWRITE_FONT_WEIGHT_MEDIUM
        } else if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        self.single_line(
            family,
            t,
            size,
            area,
            rgb,
            weight.0,
            center,
            TextShadow::Off,
        )
    }

    pub fn subtitle_sample(
        &self,
        cfg: &Settings,
        text: &str,
        size: f32,
        area: [f32; 4],
        rgb: u32,
    ) -> Result<()> {
        self.single_line(
            subtitle_family(cfg, text),
            text,
            size,
            area,
            rgb,
            cfg.font_weight.into(),
            cfg.centered,
            cfg.shadow,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn single_line(
        &self,
        family: &str,
        t: &str,
        size: f32,
        [x, y, w, h]: [f32; 4],
        rgb: u32,
        weight: i32,
        center: bool,
        shadow: TextShadow,
    ) -> Result<()> {
        let key = LabelKey {
            family: family.into(),
            text: t.into(),
            size: size.to_bits(),
            width: w.to_bits(),
            weight,
            center,
        };
        let cached = self.labels.borrow().get(&key).cloned();
        let (layout, height) = if let Some(pair) = cached {
            pair
        } else {
            let layout = self.layout(family, t, size, w, center, weight, display_locale())?;
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                layout.GetMetrics(&mut m)?;
                #[cfg(test)]
                if m.width > w + 0.5 {
                    self.overflow
                        .borrow_mut()
                        .push(format!("{t} ({:.1}/{w})", m.width));
                }
                if m.width > w && !center {
                    let sign = self.dw.CreateEllipsisTrimmingSign(&layout)?;
                    layout.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            ..Default::default()
                        },
                        &sign,
                    )?;
                }
            }
            let mut cache = self.labels.borrow_mut();
            if cache.len() >= 192 {
                cache.clear();
            }
            cache.insert(key, (layout.clone(), m.height));
            (layout, m.height)
        };
        unsafe {
            self.rt.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: x,
                    right: x + w,
                    top: y,
                    bottom: y + h,
                },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            let result = self.text(&layout, x, y + (h - height) * 0.5, rgb, shadow);
            self.rt.PopAxisAlignedClip();
            result
        }
    }

    // Committing a sentence must not change its line breaks.
    fn paragraph(
        &self,
        text: &str,
        width: f32,
        size: f32,
        cfg: &Settings,
    ) -> Result<(IDWriteTextLayout, f32, f32)> {
        let lh = (size * 1.42).round();
        let l = self.layout(
            subtitle_family(cfg, text),
            text,
            size,
            width,
            cfg.centered,
            cfg.font_weight.into(),
            // Keep caption shaping and wrapping independent of the settings UI.
            w!("zh-cn"),
        )?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            l.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                lh,
                (lh + size * 0.74) * 0.5,
            )?;
            l.GetMetrics(&mut m)?;
        }
        Ok((l, m.height.max(lh), lh))
    }
    /// Clip an integral number of lines. New text flows into the unused
    /// width of the last line, and only a line break moves the viewport.
    pub fn article(&self, w: f32, h: f32, v: &View, body: &str) -> Result<usize> {
        let cfg = v.settings;
        self.fill([0., 0., w, h], 11., PAPER, cfg.opacity as f32 / 100.)?;
        if body.is_empty() {
            self.label(v.hint, 18., [16., 0., w - 32., h], 0xe6e8ec, false, true)?;
            return Ok(0);
        }
        let size = cfg.font as f32;
        let lh = (size * 1.52).round();
        // At least one line per paragraph. While live, older paragraphs
        // cannot affect visible wrapping. Bound the cost of reshaping the
        // active draft even after the 120-row history is full. Scrollback
        // measures the entire frozen snapshot for the actual scrollbar.
        let capacity = (((h - 24.) / lh).floor() as usize).max(1);
        let body = if v.scroll == 0 {
            body.rmatch_indices('\n')
                .nth(capacity)
                .map_or(body, |(i, _)| &body[i + 1..])
        } else {
            body
        };
        let layout = self.layout(
            subtitle_family(cfg, body),
            body,
            size,
            w - 48.,
            false,
            cfg.font_weight.into(),
            w!("zh-cn"),
        )?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            layout.SetMaxHeight(1_000_000.)?;
            layout.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                lh,
                (lh + size * 0.74) * 0.5,
            )?;
            layout.GetMetrics(&mut metrics)?;
        }
        let lines = metrics.lineCount as usize;
        let last = lines.saturating_sub(capacity);
        let offset = v.scroll.min(last);
        let mut first = last - offset;
        if v.protect_previous && v.scroll == 0 && last > 0 && v.rows.len() >= 2 {
            // Measure the previous sentence inside the continuous paragraph.
            // DirectWrite counts UTF-16 units, not bytes or Unicode scalars.
            let tail = v
                .rows
                .iter()
                .rev()
                .take(2)
                .rev()
                .cloned()
                .collect::<VecDeque<_>>();
            let suffix = crate::article::compose(&tail);
            let current = crate::article::compose(&VecDeque::from([tail[1].clone()]));
            if let (Some(prefix), Some(before)) =
                (body.strip_suffix(&suffix), body.strip_suffix(&current))
            {
                let start = prefix.encode_utf16().count();
                let end = before.trim_end().encode_utf16().count();
                if !current.is_empty() && end > start {
                    let mut lengths = vec![DWRITE_LINE_METRICS::default(); lines];
                    let mut count = 0;
                    unsafe {
                        layout.GetLineMetrics(Some(&mut lengths), &mut count)?;
                    }
                    let mut pos = 0;
                    let mut anchor = None;
                    for (index, line) in lengths.iter().take(count as usize).enumerate() {
                        pos += line.length as usize;
                        if pos > start {
                            anchor.get_or_insert(index);
                        }
                        if pos >= end {
                            // A long previous sentence was already scrolling.
                            // Keep its visible tail instead of replaying its start.
                            first = first.min(
                                anchor
                                    .unwrap_or(index)
                                    .max((index + 1).saturating_sub(capacity)),
                            );
                            break;
                        }
                    }
                }
            }
        }
        let top = ((h - capacity as f32 * lh) * 0.5).max(0.);
        unsafe {
            self.rt.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 20.,
                    right: w - 20.,
                    top,
                    bottom: h - top,
                },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            let result = self.text(&layout, 24., top - first as f32 * lh, cfg.color, cfg.shadow);
            self.rt.PopAxisAlignedClip();
            result?;
        }
        if last > 0 && v.hovered {
            self.scrollbar(w, h, offset, last)?;
        }
        Ok(last)
    }
    fn scrollbar(&self, w: f32, h: f32, scroll: usize, last: usize) -> Result<()> {
        let thumb = (h * 0.31).clamp(24., 64.);
        let frac = scroll.min(last) as f32 / last.max(1) as f32;
        self.rect(
            w - 10.,
            (h - 44. - thumb) * (1. - frac) + 22.,
            4.,
            thumb,
            2.,
            if scroll > 0 { 0x8ccbff } else { 0xa6a8af },
        )
    }
    // Measure the old sentence in actual DirectWrite lines, including fallback
    // fonts. Never assume a translated line has the length of its source.
    fn reserve(&self, w: f32, v: &View) -> Result<Option<[(f32, f32); 2]>> {
        if !v.protect_previous || v.scroll != 0 || v.rows.len() < 2 {
            return Ok(None);
        }
        let cfg = v.settings;
        let previous = &v.rows[v.rows.len() - 2];
        if cfg.mode == Mode::Translated && v.rows.back().unwrap().translated.is_empty() {
            return Ok(None);
        }
        let mut heights = [(0., 0.); 2];
        for (i, height) in heights.iter_mut().enumerate() {
            if (i == 0 && cfg.mode == Mode::Translated) || (i == 1 && cfg.mode == Mode::Original) {
                continue;
            }
            let size = cfg.font as f32 + if cfg.centered { 2. - i as f32 } else { 0. };
            let (_, full, lh) = self.caption_line(previous, i == 0, w - 48., size, cfg)?;
            *height = (full, lh);
        }
        Ok(Some(heights))
    }

    pub fn caption(&self, w: f32, h: f32, v: &View) -> Result<f32> {
        let cfg = v.settings;
        self.fill([0., 0., w, h], 11., PAPER, cfg.opacity as f32 / 100.)?;
        let runs = crate::reading::visual_runs(v.rows, v.scroll);
        let joined = v.rows.back().is_some_and(|p| p.run != 0 && p.run != p.id);
        let v = &View {
            rows: &runs,
            protect_previous: v.protect_previous && !joined,
            ..*v
        };
        if cfg.mode == Mode::Both && cfg.split_bilingual {
            return self.split_caption(w, h, v);
        }
        self.bands.replace(Default::default());
        let gap = if cfg.centered { 6. } else { 4. };
        let primary = cfg.font as f32;
        let paired = cfg.mode == Mode::Both;
        let padding = if cfg.centered || !paired { 12. } else { 16. };
        let group_gap = if paired { 24. } else { 12. };
        let available = h - padding * 2.;
        let mut budget = available;
        if let Some([(source, sl), (target, tl)]) = self.reserve(w, v)? {
            let separator = if paired { gap } else { 0. };
            let minimum = sl + tl + separator;
            // Guarantee a live row on each track even in a very short HUD.
            if available + 0.01 >= minimum * 2. + group_gap {
                budget = (available - source - target - separator - group_gap).max(minimum);
            }
        }
        let mut preferred = 0f32;
        let mut groups = Vec::new();
        let mut total = 0.;
        for p in v.rows.iter().rev().skip(v.scroll) {
            let mut lines = Vec::new();
            let mut height = 0.;
            for (text, original) in [(&p.source, true), (&p.translated, false)] {
                if (original && cfg.mode == Mode::Translated)
                    || (!original && cfg.mode == Mode::Original)
                {
                    continue;
                }
                if text.is_empty() && cfg.mode != Mode::Both {
                    continue;
                }
                let size = primary
                    + if cfg.centered {
                        if original {
                            2.
                        } else {
                            1.
                        }
                    } else {
                        0.
                    };
                let (layout, full, lh) = self.caption_line(p, original, w - 48., size, cfg)?;
                lines.push((
                    layout,
                    full,
                    lh,
                    if original {
                        cfg.source_color
                    } else {
                        cfg.color
                    },
                    0f32,
                ));
                height += full;
            }
            if lines.is_empty() {
                continue;
            }
            if lines.len() > 1 {
                height += gap;
            }
            let minimum =
                lines.iter().map(|line| line.2).sum::<f32>() + if paired { gap } else { 0. };
            let limit = if groups.is_empty() {
                preferred = minimum * 2. + group_gap + 2. * padding;
                budget
            } else {
                let room = available - total - group_gap;
                if room + 0.01 < minimum
                    || (height > room + 0.01 && !(groups.len() == 1 && budget < available))
                {
                    break;
                }
                room
            };
            while height > limit + 0.01 {
                let Some((_, full, lh, _, skip)) = lines
                    .iter_mut()
                    .filter(|l| l.1 > l.2 + 0.5)
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                else {
                    break;
                };
                *full -= *lh;
                *skip += *lh;
                height -= *lh;
            }
            total += height + if groups.is_empty() { 0. } else { group_gap };
            groups.push((lines, height));
            if total >= available && groups.len() >= 2 {
                break;
            }
        }
        if groups.is_empty() {
            self.label(v.hint, 18., [16., 0., w - 32., h], 0xe6e8ec, false, true)?;
            return Ok(0.);
        }
        // Keep the newest baseline independent of how much history fits.
        let mut y = if cfg.centered && v.rows.len() == 1 {
            (h - total) * 0.5
        } else {
            h - total - padding
        };
        for (lines, height) in groups.iter().rev() {
            let mut top = y;
            for (layout, full, _, rgb, skip) in lines {
                unsafe {
                    self.rt.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 20.,
                            right: w - 20.,
                            top,
                            bottom: top + full,
                        },
                        D2D1_ANTIALIAS_MODE_ALIASED,
                    );
                    let left = if cfg.centered {
                        (w - layout.GetMaxWidth()) * 0.5
                    } else {
                        24.
                    };
                    let result = self.text(layout, left, top - skip, *rgb, cfg.shadow);
                    self.rt.PopAxisAlignedClip();
                    result?;
                }
                top += full + gap;
            }
            y += height + group_gap;
        }
        if v.hovered && (v.rows.len() > groups.len() || v.scroll > 0) {
            self.scrollbar(w, h, v.scroll, v.rows.len().saturating_sub(1))?;
        }
        Ok(preferred)
    }
    fn split_caption(&self, w: f32, h: f32, v: &View) -> Result<f32> {
        let cfg = v.settings;
        let gutter = 4.;
        let tracks = 2;
        let band = (h - gutter) / tracks as f32;
        let padding = 16.;
        let spacing = 6.;
        // Live tracks share a cursor only in scrollback. A pending source
        // previews the next sentence without evicting the last translation.
        let mut preferred = 0f32;
        let mut regions = Vec::new();
        let reserve = self.reserve(w, v)?;
        for track in 0..tracks {
            let original = track == 0;
            let size = cfg.font as f32
                + if !cfg.centered {
                    0.
                } else if original {
                    2.
                } else {
                    1.
                };
            let rgb = if original {
                cfg.source_color
            } else {
                cfg.color
            };
            let bottom = track as f32 * (band + gutter) + band;
            let mut used = 0.;
            let mut lines = Vec::new();
            for (index, p) in v.rows.iter().rev().skip(v.scroll).enumerate() {
                if !original && p.translated.is_empty() && v.scroll == 0 {
                    continue;
                }
                let (layout, full, lh) = self.caption_line(p, original, w - 48., size, cfg)?;
                // Size once by typography, not every time an extra word wraps.
                preferred = preferred.max((2. * lh + spacing + padding) * tracks as f32 + gutter);
                let gap = if lines.is_empty() { 0. } else { spacing };
                let available = band - used - gap;
                // The hold is a preference, never a reason to hide the new
                // sentence. Only reserve a previous row if it actually fits.
                let holding =
                    index == 0 && reserve.is_some_and(|r| r[track].0 + spacing + lh <= band + 0.01);
                let remaining = if holding {
                    band - reserve.unwrap()[track].0 - spacing
                } else {
                    available
                };
                if !lines.is_empty() && remaining + 0.01 < full {
                    break;
                }
                let shown = full.min(((remaining + 0.01) / lh).floor().max(1.) * lh);
                lines.push((layout, shown, full - shown, rgb));
                used += shown + gap;
                if shown < full && !holding {
                    break;
                }
            }
            let mut memory = self.bands.borrow_mut();
            if let Some(head) = v
                .rows
                .back()
                .filter(|p| v.scroll == 0 && p.id != 0 && (original || !p.translated.is_empty()))
            {
                let key = BandKey {
                    head: head.id,
                    width: w,
                    height: h,
                    size,
                    weight: cfg.font_weight,
                    family: cfg.family.clone(),
                    centered: cfg.centered,
                };
                if let Some((last, count)) = &memory[track] {
                    if *last == key {
                        lines.truncate(*count);
                    }
                }
                memory[track] = Some((key, lines.len()));
            } else {
                memory[track] = None;
            }
            regions.push((original, bottom, lines));
        }
        let visible = regions
            .iter()
            .map(|(_, _, lines)| lines.len())
            .min()
            .unwrap_or(0);
        let empty = regions.iter().all(|(_, _, lines)| lines.is_empty());
        for (original, bottom, mut lines) in regions {
            if v.scroll > 0 {
                lines.truncate(visible);
            }
            let used = lines.iter().map(|(_, shown, _, _)| *shown).sum::<f32>()
                + spacing * lines.len().saturating_sub(1) as f32;
            // Anchor both blocks at the seam. Spare height belongs outside
            // the text, even when only one language wraps onto another line.
            let mut y = if original {
                bottom
            } else {
                (bottom - band + used).min(bottom)
            };
            for (layout, shown, skip, rgb) in lines {
                let top = y - shown;
                unsafe {
                    self.rt.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: 20.,
                            right: w - 20.,
                            top: top.max(bottom - band),
                            bottom: y,
                        },
                        D2D1_ANTIALIAS_MODE_ALIASED,
                    );
                    let left = if cfg.centered {
                        (w - layout.GetMaxWidth()) * 0.5
                    } else {
                        24.
                    };
                    let result = self.text(&layout, left, top - skip, rgb, cfg.shadow);
                    self.rt.PopAxisAlignedClip();
                    result?;
                }
                y = top - spacing;
            }
        }
        if empty {
            self.label(v.hint, 18., [16., 0., w - 32., h], 0xe6e8ec, false, true)?;
        }
        if v.hovered && (v.rows.len() > visible || v.scroll > 0) {
            self.scrollbar(w, h, v.scroll, v.rows.len().saturating_sub(1))?;
        }
        Ok(preferred)
    }
}
