use crate::{
    captions::{Mode, Pair},
    engine::Session,
    paint::{Canvas, View},
    Backend, Settings,
};
use anyhow::{ensure, Result};
use std::{
    cell::RefCell,
    collections::VecDeque,
    env, fs,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(super) fn config_file() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("WhiccNative/settings.json")
}
pub(super) fn settings() -> Settings {
    let mut cfg: Settings = fs::read(config_file())
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default();
    if !i18n::valid(&cfg.ui_language) {
        cfg.ui_language = "system".into();
    }
    cfg.font = cfg.font.clamp(14, 72);
    if !panel::FONT_WEIGHTS.iter().any(|w| w.0 == cfg.font_weight) {
        cfg.font_weight = Settings::default().font_weight;
    }
    if cfg.studio_port == 0 {
        cfg.studio_port = 1234;
    }
    if cfg.family.trim().is_empty() || cfg.family.contains('\0') {
        cfg.family = "Noto Sans SC".into();
    }
    cfg.color &= 0xffffff;
    cfg.source_color &= 0xffffff;
    cfg.opacity = cfg.opacity.clamp(10, 100);
    cfg
}

use crate::i18n::{self, tr};
use crate::panel::{self, Action, Field, Hits, Status, COLORS};
use crate::picker::{Picker, EDIT, PAGE};
use std::{
    cell::Cell,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETLIMITTEXT, EM_SETSEL};

#[derive(Clone, Copy, Default)]
struct Windows {
    main: HWND,
    hud: HWND,
    bar: HWND,
    tips: HWND,
    edit: HWND,
}
thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
    static HANDLES:Cell<Windows>=Cell::new(Windows::default());
}
fn handles() -> Windows {
    HANDLES.get()
}
fn with<T: Default>(f: impl FnOnce(&mut App) -> T) -> T {
    APP.with(|slot| {
        slot.try_borrow_mut()
            .ok()
            .and_then(|mut a| a.as_mut().map(f))
            .unwrap_or_default()
    })
}
mod close;
mod tray;
const GROW_HUD: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02a3;
#[derive(Default)]
struct ApiCheck {
    pending: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    result: Option<Result<(), String>>,
}
impl ApiCheck {
    fn begin(&mut self, cfg: Settings, key: Option<String>) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.result = None;
        std::thread::spawn(move || {
            let result = crate::service::Translator::probe(cfg, key).map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
    }
    fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        self.result = Some(match rx.try_recv() {
            Ok(value) => value,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(i18n::error("error.thread").into()),
        });
        self.pending = None;
        true
    }
    fn label(&self) -> String {
        match &self.result {
            Some(Ok(())) => tr("api.ok").into(),
            Some(Err(e)) => i18n::diagnostic(e),
            None if self.pending.is_some() => tr("api.testing").into(),
            None => tr("api.sample").into(),
        }
    }
}
struct ModelCopy {
    source: PathBuf,
    dest: PathBuf,
    progress: std::sync::Arc<std::sync::atomic::AtomicU8>,
    task: std::thread::JoinHandle<std::io::Result<()>>,
}
struct App {
    copy: Option<ModelCopy>,
    copied: bool,
    api: ApiCheck,
    draft: Option<Backend>,
    surfaces: [Option<Surface>; 2],
    fixed_height: bool,
    required_height: i32,
    cfg: Settings,
    canvas: Canvas,
    session: Option<Session>,
    last: VecDeque<Pair>,
    reader: crate::reading::Reader,
    presentation: crate::video::Presentation,
    problem: String,
    demo: bool,
    scroll: usize,
    article_snapshot: Option<String>,
    article_limit: usize,
    tab: usize,
    hot: Action,
    main_hits: Hits,
    bar_hits: Hits,
    tip_regions: Vec<([i32; 4], &'static str, Vec<u16>)>,
    began: Instant,
    elapsed: u64,
    hover: Option<Instant>,
    feedback: Option<Instant>,
    feedback_right: bool,
    picker: Option<Picker>,
    edit_font: HFONT,
    tray_status: Option<&'static str>,
    taskbar_created: u32,
    dragging: bool,
    slider: bool,
    pressed: Action,
    probe: bool,
    paint_error: bool,
    meter: u32,
    last_meter: Instant,
    focus: Option<usize>,
}
impl App {
    fn start(&mut self, sample: bool) {
        self.stop();
        self.presentation = Default::default();
        self.canvas.reset_wraps();
        self.reader = Default::default();
        self.last.clear();
        self.problem.clear();
        self.scroll = 0;
        self.article_snapshot = None;
        self.demo = sample;
        self.began = Instant::now();
        self.elapsed = 0;
        match Session::start(&self.cfg, sample) {
            Ok(s) => self.session = Some(s),
            Err(e) => self.problem = format!("{e:#}"),
        }
    }
    fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            self.last = std::mem::take(&mut s.captions.rows);
        }
        self.meter = 0;
    }
    fn tick(&mut self) -> bool {
        let Some(s) = &mut self.session else {
            return false;
        };
        let previous = s.captions.rows.back().map(|p| p.id).unwrap_or(0);
        let changed = s.tick();
        if self.scroll > 0 {
            let added = s
                .captions
                .rows
                .back()
                .map(|p| p.id.saturating_sub(previous))
                .unwrap_or(0);
            self.scroll = if !self.cfg.follow_pause && added > 0 {
                0
            } else if self.cfg.reading_article() {
                self.scroll
            } else {
                (self.scroll + added as usize).min(s.captions.rows.len().saturating_sub(1))
            };
        }
        if self.scroll == 0 {
            self.article_snapshot = None;
        }
        self.elapsed = self.began.elapsed().as_secs();
        if self.last_meter.elapsed() >= Duration::from_millis(48) {
            self.last_meter = Instant::now();
            self.meter = if s.paused.load(Ordering::Relaxed) {
                0
            } else {
                s.level
                    .swap(0, Ordering::Relaxed)
                    .max(self.meter.saturating_sub(6))
            };
        }
        if let Some(e) = s.error.take() {
            self.problem = e;
            self.stop();
        } else if self.demo && (s.complete() || s.ended && s.mt_error.is_some()) {
            if let Some(e) = s.mt_error.take() {
                self.problem = e;
            }
            self.stop();
        }
        changed
    }
    fn rows(&self) -> &VecDeque<Pair> {
        self.session
            .as_ref()
            .map(|s| &s.captions.rows)
            .unwrap_or(&self.last)
    }
    fn state(&self) -> Status {
        let s = self.session.as_ref();
        let h = handles();
        Status {
            feedback: self.feedback.is_some(),
            feedback_right: self.feedback_right,
            scroll: self.scroll,
            tab: self.tab,
            hot: self.hot,
            copy_progress: self
                .copy
                .as_ref()
                .map(|c| c.progress.load(Ordering::Relaxed)),
            copied: self.copied,
            pressed: self.pressed,
            edit_id: unsafe { crate::provider_dialog::focused(h.main) },
            has_key: self.tab == 3 && unsafe { crate::provider_dialog::has_key(h.main) },
            visible: unsafe { IsWindowVisible(h.hud) != 0 && IsIconic(h.hud) == 0 },
            active: s.is_some(),
            ready: s.is_some_and(|t| t.ready),
            demo: self.demo,
            level: self.meter,
            paused: s.is_some_and(|t| t.paused.load(Ordering::Relaxed)),
            draft: self.draft,
            api_status: self.api.label(),
            api_failed: matches!(self.api.result, Some(Err(_))),
            has_mt: self.rows().iter().any(|p| {
                p.id > s.map_or(0, Session::translation_floor) && !p.translated.is_empty()
            }),
            waiting: self
                .rows()
                .iter()
                .filter(|p| {
                    p.id > s.map_or(0, Session::translation_floor) && p.committed && !p.complete
                })
                .count(),
            history: self.rows().len(),
            seconds: self.elapsed,
            failed: i18n::diagnostic(&self.problem),
            mt_error: s
                .and_then(|t| t.mt_error.as_deref())
                .map(i18n::diagnostic)
                .unwrap_or_default(),
            maximized: unsafe { IsZoomed(h.main) != 0 },
        }
    }
    fn focus_next(&mut self, back: bool) {
        let len = self.main_hits.len();
        if len == 0 {
            return;
        }
        self.focus = Some(match (self.focus, back) {
            (Some(i), false) => (i + 1) % len,
            (Some(i), true) => (i + len - 1) % len,
            (None, false) => 3.min(len - 1),
            (None, true) => len - 1,
        });
    }
    fn focused(&self) -> Action {
        self.focus
            .and_then(|i| self.main_hits.get(i))
            .map(|p| p.0)
            .unwrap_or_default()
    }
    fn draw(
        &mut self,
        hwnd: HWND,
        dc: HDC,
        w: i32,
        h: i32,
        scale: f32,
    ) -> windows::core::Result<()> {
        let handles = handles();
        let v = self.state();
        let c = &self.canvas;
        if hwnd == handles.main {
            self.main_hits.clear();
            c.frame(dc, w, h, scale, |w, h| {
                panel::settings_page(
                    c,
                    &self.cfg,
                    &v,
                    &mut self.main_hits,
                    w,
                    h,
                    self.picker.as_ref(),
                )?;
                if let Some((_, [x, y, w, h])) =
                    self.focus.and_then(|i| self.main_hits.get(i)).copied()
                {
                    let rgb = crate::paint::ACCENT;
                    for (x, y, w, h) in [
                        (x, y, w, 2.),
                        (x, y + h - 2., w, 2.),
                        (x, y, 2., h),
                        (x + w - 2., y, 2., h),
                    ] {
                        c.rect(x, y, w, h, 1., rgb)?;
                    }
                }
                Ok(())
            })?;
            unsafe {
                logo(dc, scale);
            }
        } else if hwnd == handles.bar {
            self.bar_hits.clear();
            c.frame(dc, w, h, scale, |_, _| {
                panel::toolbar(c, &self.cfg, &v, &mut self.bar_hits)
            })?;
        } else {
            let mut cfg = self.cfg.clone();
            if !v.mt_error.is_empty() {
                cfg.mode = Mode::Original;
            }
            let hint = if !self.problem.is_empty() {
                tr("hud.error")
            } else if !v.active {
                tr("hud.start")
            } else if !v.ready {
                tr("hud.loading")
            } else if v.paused {
                tr("status.paused")
            } else if !self.rows().is_empty() {
                tr("hud.translating")
            } else if self.demo {
                tr("hud.sample")
            } else if cfg.process.is_some() {
                tr("hud.app")
            } else if cfg.mic {
                tr("hud.mic")
            } else {
                tr("hud.audio")
            };
            let raw = self
                .session
                .as_ref()
                .map(|s| &s.captions.rows)
                .unwrap_or(&self.last);
            let (rows, protect_previous) = if self.scroll == 0 && self.session.is_some() {
                self.reader.frame(raw, cfg.mode, Instant::now())
            } else {
                self.reader = Default::default();
                (std::borrow::Cow::Borrowed(raw), false)
            };
            let mut need = 0.;
            let mut article_limit = 0;
            c.frame(dc, w, h, scale, |w, h| {
                let view = View {
                    settings: &cfg,
                    rows: &rows,
                    protect_previous,
                    hint,
                    scroll: self.scroll,
                    hovered: unsafe { IsWindowVisible(handles.bar) != 0 },
                };
                if cfg.reading_article() {
                    let live;
                    let body = if let Some(s) = self.article_snapshot.as_deref() {
                        s
                    } else {
                        live = crate::article::compose(&rows);
                        &live
                    };
                    article_limit = c.article(w, h, &view, body)?;
                } else {
                    need = c.caption(w, h, &view)?;
                }
                Ok(())
            })?;
            if cfg.video.is_some() {
                self.presentation.frame(raw, &rows);
            }
            self.article_limit = article_limit;
            if cfg.reading_article() && self.scroll > article_limit {
                self.scroll = article_limit;
                if self.scroll == 0 {
                    self.article_snapshot = None;
                }
            }
            let target = (need * scale).ceil() as i32;
            self.required_height = target;
            if target > h + 1
                && !self.dragging
                && !self.fixed_height
                && self.scroll == 0
                && (!self.probe || self.cfg.video.is_some())
            {
                unsafe {
                    PostMessageW(hwnd, GROW_HUD, target as _, 0);
                }
            }
        }
        Ok(())
    }
    fn save(&mut self) {
        if self.probe {
            return;
        }
        let result = crate::agent::persist(&self.cfg);
        if let Err(e) = result {
            self.problem = format!("{} · {e}", i18n::error("error.save"));
        }
    }
    fn apply_choice(&mut self, field: Field, value: &str) {
        let s = &mut self.cfg;
        match field {
            Field::Family if s.family != value => s.family = value.into(),
            Field::Size => {
                let Ok(n) = value.parse() else { return };
                if !(14..=72).contains(&n) || s.font == n {
                    return;
                }
                s.font = n;
            }
            Field::Source if s.language != value => {
                s.language = value.into();
                if self.session.is_some() && !self.demo {
                    self.start(false);
                }
            }
            Field::Target if s.target != value => {
                self.api = ApiCheck::default();
                self.reader = Default::default();
                self.canvas.reset_wraps();
                s.target = value.into();
                self.scroll = 0;
                self.article_snapshot = None;
                if let Some(t) = &mut self.session {
                    t.set_translation(s, true);
                } else {
                    for pair in &mut self.last {
                        pair.translated.clear();
                        pair.complete = false;
                    }
                }
            }
            _ => return,
        }
        if matches!(field, Field::Size | Field::Family) {
            self.reset_layout();
        }
        self.save();
    }
    fn reset_layout(&mut self) {
        self.scroll = 0;
        self.article_snapshot = None;
        self.fixed_height = false;
        if let Some(p) = self.cfg.placement.as_mut() {
            p.manual_height = None;
        }
    }
    fn change(&mut self, action: Action, i: usize) {
        let history = self.scroll;
        let was_article = self.cfg.reading_article();
        let s = &mut self.cfg;
        let mut restart = false;
        let mut reload_mt = false;

        match action {
            Action::Tab(n) => {
                if n != 3 {
                    self.draft = None;
                    self.api = ApiCheck::default();
                }
                self.tab = n;
                self.focus = None;
                return;
            }
            Action::Toggle => {
                if self.session.is_some() {
                    self.stop();
                } else {
                    self.start(false);
                }
                return;
            }
            Action::Demo => {
                self.start(true);
                return;
            }
            Action::Pause => {
                if let Some(t) = &self.session {
                    t.pause();
                } else {
                    self.start(false);
                }
                return;
            }
            Action::Live => {
                self.scroll = 0;
                self.article_snapshot = None;
                return;
            }
            Action::Clear => {
                if let Some(t) = &mut self.session {
                    t.clear();
                }
                self.reader = Default::default();
                self.last.clear();
                self.scroll = 0;
                self.article_snapshot = None;
                return;
            }
            Action::Context => {
                s.context = !s.context;
                reload_mt = true;
            }
            Action::RetryMt => {
                reload_mt = true;
            }
            Action::Pin => s.pinned = !s.pinned,
            Action::Follow => s.follow_pause = !s.follow_pause,
            Action::AutoShow => s.auto_show = !s.auto_show,
            Action::Article => {
                s.centered = false;
                s.article = true;
            }
            Action::SplitBilingual(split) => s.split_bilingual = split,
            Action::Layout(center) => {
                s.article = false;
                s.centered = center;
                self.scroll = 0;
                self.article_snapshot = None;
            }
            Action::Content(m) => {
                let entering_original = s.mode != Mode::Original && m == Mode::Original;
                s.mode = m;
                reload_mt = self
                    .session
                    .as_ref()
                    .is_some_and(|t| entering_original || t.translating() != (m != Mode::Original));
            }
            Action::Swap => {
                self.api = ApiCheck::default();
                let Some((from, to)) = crate::locales::swapped(s) else {
                    return;
                };
                s.language = from.into();
                s.target = to.into();
                restart = true;
                if self.session.is_none() {
                    for p in &mut self.last {
                        p.translated.clear();
                        p.complete = false;
                    }
                }
            }
            Action::Swatch(Field::SourceColor, n) => s.source_color = COLORS[n],
            Action::Swatch(Field::TargetColor, n) => s.color = COLORS[n],
            Action::ResetStyle => {
                let defaults = Settings::default();
                s.family = defaults.family;
                s.font = defaults.font;
                s.font_weight = defaults.font_weight;
                s.shadow = defaults.shadow;
                s.opacity = defaults.opacity;
                s.color = defaults.color;
                s.source_color = defaults.source_color;
            }
            Action::Choose(f) => match f {
                Field::UiLanguage => {
                    let Some(code) = i18n::choice(i) else {
                        return;
                    };
                    s.ui_language = code.into();
                    i18n::select(code);
                    self.canvas.clear_families();
                }
                Field::Audio => {
                    s.mic = i == 1;
                    restart = !self.demo;
                }
                Field::Device => {
                    restart = s.cpu != (i == 1);
                    s.cpu = i == 1;
                }
                Field::Response => {
                    restart = s.fast_asr != (i == 1);
                    s.fast_asr = i == 1;
                }
                Field::Service => {
                    let Some(&backend) = Backend::ALL.get(i) else {
                        return;
                    };
                    self.api = ApiCheck::default();
                    reload_mt = s.backend != backend;
                    s.backend = backend;
                }
                Field::Weights => {
                    if let Some(weight) = crate::models::options(s).get(i) {
                        reload_mt = s.mt_file() != *weight;
                        s.mt_path = Some(weight.clone());
                    }
                }
                Field::Source
                | Field::Target
                | Field::Family
                | Field::Size
                | Field::SourceColor
                | Field::TargetColor => return,
                Field::Weight => s.font_weight = panel::FONT_WEIGHTS[i].0,
                Field::Shadow => s.shadow = panel::SHADOWS[i].0,
                Field::Position => s.pinned = i == 0,
            },
            _ => return,
        }
        if matches!(
            action,
            Action::Article | Action::Layout(_) | Action::Content(_) | Action::ResetStyle
        ) {
            self.reset_layout();
            // Article offsets count wrapped lines; ordinary offsets count pairs.
            if !was_article
                && !self.cfg.reading_article()
                && matches!(action, Action::Layout(_) | Action::Content(_))
            {
                self.scroll = history.min(self.rows().len().saturating_sub(1));
            }
        }
        if reload_mt {
            if let Some(t) = &mut self.session {
                t.set_translation(&self.cfg, false);
            }
        }
        self.save();
        if restart && self.session.is_some() {
            self.start(self.demo);
        }
    }
}

pub unsafe fn logo(dc: HDC, scale: f32) {
    let icon = LoadIconW(GetModuleHandleW(null()), 1usize as _);
    let side = (22. * scale).round() as i32;
    DrawIconEx(
        dc,
        (14. * scale) as i32,
        (11. * scale) as i32,
        icon,
        side,
        side,
        0,
        null_mut(),
        DI_NORMAL,
    );
}
fn choices(f: Field, s: &Settings) -> Vec<(String, bool)> {
    use Field::*;
    match f {
        UiLanguage => i18n::choices(&s.ui_language),
        Response => [false, true]
            .map(|fast| (panel::response(fast).into(), s.fast_asr == fast))
            .to_vec(),
        Device => [false, true]
            .map(|cpu| (panel::device(cpu).into(), cpu == s.cpu))
            .to_vec(),
        Service => Backend::ALL
            .iter()
            .map(|&b| (panel::service(b).into(), s.backend == b))
            .collect(),
        Weights => crate::models::options(s)
            .iter()
            .map(|p| (crate::models::name(p), *p == s.mt_file()))
            .collect(),
        Weight => panel::FONT_WEIGHTS
            .iter()
            .map(|&(n, label)| (format!("{}    {n}", tr(label)), n == s.font_weight))
            .collect(),
        Shadow => panel::SHADOWS
            .iter()
            .map(|&(v, label)| (tr(label).to_owned(), v == s.shadow))
            .collect(),
        Position => [true, false]
            .map(|p| (panel::position(p).into(), p == s.pinned))
            .to_vec(),
        Audio | Family | Source | Target | Size | SourceColor | TargetColor => {
            unreachable!()
        }
    }
}

unsafe fn select(field: Field) -> Option<usize> {
    let main = handles().main;
    if matches!(field, Field::SourceColor | Field::TargetColor) {
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        let initial = with(|a| {
            if field == Field::SourceColor {
                a.cfg.source_color
            } else {
                a.cfg.color
            }
        });
        let bgr = |rgb: u32| rgb.swap_bytes() >> 8;
        let mut palette = [0xffffff; 16];
        for (slot, rgb) in palette.iter_mut().zip(COLORS) {
            *slot = bgr(rgb);
        }
        let mut picker = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: main,
            rgbResult: bgr(initial),
            lpCustColors: palette.as_mut_ptr(),
            Flags: CC_FULLOPEN | CC_RGBINIT,
            ..Default::default()
        };
        if ChooseColorW(&mut picker) != 0 {
            with(|a| {
                if field == Field::SourceColor {
                    a.cfg.source_color = bgr(picker.rgbResult);
                } else {
                    a.cfg.color = bgr(picker.rgbResult);
                }
                a.save();
            });
            redraw();
        }
        return None;
    }
    let (items, area) = with(|a| {
        (
            if field == Field::Service {
                let mut cfg = a.cfg.clone();
                cfg.backend = a.draft.unwrap_or(cfg.backend);
                choices(field, &cfg)
            } else {
                choices(field, &a.cfg)
            },
            a.main_hits
                .iter()
                .find(|t| t.0 == Action::Choose(field))
                .map(|t| t.1)
                .unwrap_or_default(),
        )
    });
    popup(main, &items, area)
}
pub(super) unsafe fn popup(main: HWND, items: &[(String, bool)], area: [f32; 4]) -> Option<usize> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    for (i, (label, checked)) in items.iter().enumerate() {
        AppendMenuW(
            menu,
            if *checked { MF_CHECKED } else { MF_STRING },
            i + 1,
            wide(&label.replace('&', "&&")).as_ptr(),
        );
    }
    let scale = scale_for(main);
    let mut point = POINT {
        x: (area[0] * scale) as i32,
        y: ((area[1] + area[3]) * scale) as i32,
    };
    ClientToScreen(main, &mut point);
    let id = TrackPopupMenu(menu, TPM_RETURNCMD, point.x, point.y, 0, main, null());
    DestroyMenu(menu);
    (id as usize).checked_sub(1).filter(|n| *n < items.len())
}

unsafe fn bounds(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r);
    r
}
unsafe fn workarea(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    info.rcWork
}
unsafe fn scale_for(hwnd: HWND) -> f32 {
    let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    if hwnd != handles().main {
        return dpi;
    }
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    (r.right as f32 / 1036.)
        .min(r.bottom as f32 / 786.)
        .max(0.25)
}
#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
pub(crate) struct Placement {
    x: i32,
    bottom: i32,
    width: i32,
    manual_height: Option<i32>,
}
fn constrain(work: RECT, scale: f32, s: &Settings, p: Option<Placement>) -> (i32, i32, i32, i32) {
    let available_w = (work.right - work.left).max(1);
    let available_h = (work.bottom - work.top).max(1);
    let width = ((p.map_or(960, |p| p.width).max(370) as f32 * scale).round() as i32)
        .min((available_w - 24).max(1));
    let min_height = if s.mode == Mode::Both {
        s.font * 3 + 38
    } else {
        s.font * 2 + 26
    };
    let height = ((p
        .and_then(|p| p.manual_height)
        .unwrap_or_else(|| default_height(s))
        .max(min_height as i32) as f32
        * scale)
        .round() as i32)
        .min(available_h);
    let x = p
        .map_or(work.left + (available_w - width) / 2, |p| p.x)
        .clamp(work.left, work.right - width);
    let bottom = p
        .map_or(work.bottom - (80. * scale) as i32, |p| p.bottom)
        .clamp(work.top + height, work.bottom);
    (x, bottom - height, width, height)
}
unsafe fn restore(s: &Settings, work: RECT, dpi: f32) -> (i32, i32, i32, i32) {
    if let Some(p) = s.placement {
        let monitor = MonitorFromPoint(
            POINT {
                x: p.x,
                y: p.bottom.saturating_sub(1),
            },
            MONITOR_DEFAULTTONULL,
        );
        if !monitor.is_null() {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let (mut dx, mut dy) = (0, 0);
            if GetMonitorInfoW(monitor, &mut info) != 0
                && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) >= 0
                && dx > 0
            {
                return constrain(info.rcWork, dx as f32 / 96., s, Some(p));
            }
        }
    }
    constrain(work, dpi, s, None)
}
fn default_height(s: &Settings) -> i32 {
    if s.reading_article() {
        return (s.font as f32 * 1.52).round() as i32 * 4 + 32;
    }
    let base = match (s.centered, s.mode == Mode::Both) {
        (true, true) => 220,
        (true, false) => 116,
        (false, true) => 210,
        (false, false) => 108,
    };
    let min = if s.mode == Mode::Both {
        s.font * 3 + 38
    } else {
        s.font * 2 + 26
    };
    ((base as f32 * s.font as f32 / 23.).round() as i32).max(min as i32)
}
unsafe fn style_hud(resize: bool) {
    let h = handles();
    let (pin, height) = with(|a| (a.cfg.pinned, default_height(&a.cfg)));
    let z = if pin { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let r = bounds(h.hud);
    let work = workarea(h.hud);
    let height =
        ((height as f32 * scale_for(h.hud)).round() as i32).min((work.bottom - work.top).max(1));
    let y = (r.bottom - height)
        .max(work.top)
        .min((work.bottom - height).max(work.top));
    SetWindowPos(
        h.hud,
        z,
        r.left,
        y,
        r.right - r.left,
        height,
        SWP_NOACTIVATE
            | if resize {
                SWP_NOZORDER
            } else {
                SWP_NOSIZE | SWP_NOMOVE
            },
    );
    SetWindowPos(
        h.bar,
        z,
        0,
        0,
        0,
        0,
        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | if resize { SWP_NOZORDER } else { 0 },
    );
}
// Use the same per-monitor hit rectangles as the layered toolbar. Keep
// UTF-16 text alive until the corresponding native tool is removed.
unsafe fn sync_tips(h: Windows, scale: f32) {
    use windows_sys::Win32::UI::Controls::*;
    with(|a| {
        let active = a.session.is_some();
        let paused = a
            .session
            .as_ref()
            .is_some_and(|t| t.paused.load(Ordering::Relaxed));
        let mut tool = TTTOOLINFOW {
            // Use the v2 structure size for both inbox Comctl32 and v6.
            cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
            hwnd: h.bar,
            uFlags: TTF_SUBCLASS,
            ..Default::default()
        };

        while a.tip_regions.len() > a.bar_hits.len() {
            tool.uId = a.tip_regions.len();
            SendMessageW(
                h.tips,
                TTM_DELTOOLW,
                0,
                std::ptr::addr_of_mut!(tool) as LPARAM,
            );
            a.tip_regions.pop();
        }
        for (i, &(action, [x, y, w, height])) in a.bar_hits.iter().enumerate() {
            let rect = [x, y, x + w, y + height].map(|v| (v * scale).round() as i32);
            let label = panel::toolbar_tip(action, &a.cfg, active, paused);
            if a.tip_regions
                .get(i)
                .is_some_and(|r| r.0 == rect && r.1 == label)
            {
                continue;
            }
            tool.uId = i + 1;
            if i < a.tip_regions.len() {
                SendMessageW(
                    h.tips,
                    TTM_DELTOOLW,
                    0,
                    std::ptr::addr_of_mut!(tool) as LPARAM,
                );
            }
            let [left, top, right, bottom] = rect;
            tool.rect = RECT {
                left,
                top,
                right,
                bottom,
            };
            let mut text = wide(label);
            tool.lpszText = text.as_mut_ptr();
            SendMessageW(
                h.tips,
                TTM_ADDTOOLW,
                0,
                std::ptr::addr_of_mut!(tool) as LPARAM,
            );
            if i == a.tip_regions.len() {
                a.tip_regions.push((rect, label, text));
            } else {
                a.tip_regions[i] = (rect, label, text);
            }
        }
    });
}
unsafe fn bar_position(show: bool) {
    let h = handles();
    if !show {
        if IsWindowVisible(h.bar) != 0 {
            SendMessageW(h.tips, windows_sys::Win32::UI::Controls::TTM_POP, 0, 0);
            ShowWindow(h.bar, SW_HIDE);
            with(|a| a.hot = Action::None);
        }
        return;
    }
    let scale = scale_for(h.hud);
    let (w, b, gap) = (
        (with(|a| {
            panel::bar_width(a.scroll > 0)
                + if a.feedback.is_some() {
                    panel::FEEDBACK_WIDTH
                } else {
                    0.
                }
        }) * scale)
            .round() as i32,
        (48. * scale).round() as i32,
        (8. * scale) as i32,
    );
    let r = bounds(h.hud);
    let work = workarea(h.hud);
    // Resizing keeps the bottom edge fixed. Keep both cycle buttons under the pointer.
    let upper = r.top - gap - b;
    let lower = r.bottom + gap;
    let y = if lower + b <= work.bottom || upper < work.top {
        lower
    } else {
        upper
    };
    // At the left edge grow rightwards instead of pushing buttons away from the cursor.
    let (right, flipped) = with(|a| {
        let right = a.feedback.is_some() && r.right - w < work.left;
        let flipped = a.feedback_right != right;
        a.feedback_right = right;
        (right, flipped)
    });
    let anchor = r.right - w
        + if right {
            (panel::FEEDBACK_WIDTH * scale).round() as i32
        } else {
            0
        };
    let x = anchor.clamp(work.left, (work.right - w).max(work.left));
    if flipped {
        InvalidateRect(h.bar, null(), 0);
    }
    let y = y.clamp(work.top, (work.bottom - b).max(work.top));
    let last = bounds(h.bar);
    let visible = IsWindowVisible(h.bar) != 0;
    let resize = last.right - last.left != w || last.bottom - last.top != b;
    if !visible || resize || last.left != x || last.top != y {
        // Keep the existing layered bitmap while translating the window.
        // Reordering an already visible toolbar on every move stalls DWM.
        let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        flags |= if visible || with(|a| a.probe) {
            SWP_NOZORDER
        } else {
            SWP_SHOWWINDOW
        };
        if !resize {
            flags |= SWP_NOSIZE;
        }
        SetWindowPos(h.bar, HWND_TOP, x, y, w, b, flags);
        if resize || !visible {
            InvalidateRect(h.bar, null(), 0);
        }
    }
}
unsafe fn hover() {
    let h = handles();
    if IsWindowVisible(h.hud) == 0 || IsIconic(h.hud) != 0 {
        bar_position(false);
        return;
    }
    if with(|a| a.dragging) {
        return;
    }
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    let under = WindowFromPoint(p);
    let visible = IsWindowVisible(h.bar) != 0;
    let in_gap = visible && {
        let hud = bounds(h.hud);
        let bar = bounds(h.bar);
        (bar.left..bar.right).contains(&p.x)
            && ((bar.bottom..hud.top).contains(&p.y) || (hud.bottom..bar.top).contains(&p.y))
    };
    let show = with(|a| {
        if under == h.hud || under == h.bar || in_gap {
            a.hover = Some(Instant::now());
        }
        a.feedback.is_some()
            || a.hover
                .is_some_and(|t| t.elapsed() < Duration::from_millis(390))
    });
    bar_position(show);
    if visible != show {
        InvalidateRect(h.hud, null(), 0);
        InvalidateRect(h.bar, null(), 0);
    }
}
unsafe fn redraw() {
    let h = handles();
    for hwnd in [h.main, h.hud, h.bar] {
        if !hwnd.is_null() {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}
unsafe fn pick_file(owner: HWND, kind: Action) -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut path = vec![0u16; 32768];
    let filter = wide(if kind == Action::BrowseEngine {
        "llama-server.exe\0llama-server.exe\0"
    } else if kind == Action::BrowseTerms {
        "TSV (*.tsv, *.txt)\0*.tsv;*.txt\0"
    } else {
        "GGUF (*.gguf)\0*.gguf\0"
    });
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    let accepted = if kind == Action::CopyMt {
        let ext = wide("gguf");
        let title = wide(tr("files.copy_hint"));
        options.lpstrDefExt = ext.as_ptr();
        options.lpstrTitle = title.as_ptr();
        options.Flags &= !OFN_FILEMUSTEXIST;
        GetSaveFileNameW(&mut options)
    } else {
        GetOpenFileNameW(&mut options)
    };
    if accepted == 0 {
        return None;
    }
    let end = path.iter().position(|c| *c == 0)?;
    Some(PathBuf::from(OsString::from_wide(&path[..end])))
}
unsafe fn layout_edit() {
    let h = handles();
    if !with(|a| a.picker.is_some()) || IsIconic(h.main) != 0 {
        return;
    }
    let scale = scale_for(h.main);
    let [x, y, w, height] = EDIT.map(|v| (v * scale).round() as i32);
    let font = CreateFontW(
        -(14. * scale).round() as i32,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide(crate::paint::system_font()).as_ptr(),
    );
    if !font.is_null() {
        SendMessageW(h.edit, WM_SETFONT, font as _, 1);
        with(|a| {
            if !a.edit_font.is_null() {
                DeleteObject(a.edit_font);
            }
            a.edit_font = font;
        });
    }
    SetWindowPos(h.edit, HWND_TOP, x, y, w, height, SWP_NOACTIVATE);
}
unsafe fn open_picker(field: Field) {
    let h = handles();
    with(|a| {
        a.picker = Some(Picker::new(field, &a.cfg, &a.canvas));
        a.focus = None;
        a.hot = Action::None;
    });
    layout_edit();
    SetWindowTextW(h.edit, wide("").as_ptr());
    let cue = match field {
        Field::Audio if !crate::sources::app_capture_supported() => tr("cue.audio_basic"),
        Field::Audio => tr("cue.audio"),
        Field::Family => tr("cue.font"),
        Field::Size => tr("cue.size"),
        _ => tr("cue.language"),
    };
    SendMessageW(h.edit, EM_SETCUEBANNER, 1, wide(cue).as_ptr() as _);
    ShowWindow(h.edit, SW_SHOW);
    SetFocus(h.edit);
    InvalidateRect(h.main, null(), 0);
}
unsafe fn close_picker() {
    let h = handles();
    if with(|a| {
        a.hot = Action::None;
        a.picker.take().is_some()
    }) {
        ShowWindow(h.edit, SW_HIDE);
        SetFocus(h.main);
        InvalidateRect(h.main, null(), 0);
    }
}
unsafe fn pick(index: Option<usize>) {
    let choice = with(|a| {
        let p = a.picker.as_ref()?;
        let value = p.choice(index)?;
        let process = if p.field == Field::Audio && !matches!(value, "system" | "mic") {
            let pid = value.parse::<u32>().ok()?;
            Some(p.processes.iter().find(|app| app.pid == pid)?.clone())
        } else {
            None
        };
        Some((p.field, value.to_owned(), process))
    });
    let Some((field, value, process)) = choice else {
        return;
    };
    close_picker();
    let resize = with(|a| {
        let before = (a.cfg.font, a.cfg.family.clone());
        if field == Field::Audio {
            if a.cfg.mic != (value == "mic")
                || a.cfg.process.as_ref().map(|p| p.pid) != process.as_ref().map(|p| p.pid)
                || a.cfg.process.as_ref().is_some_and(|p| !p.alive())
            {
                a.cfg.process = process;
                a.change(Action::Choose(field), usize::from(value == "mic"));
            }
        } else {
            a.apply_choice(field, &value);
        }
        before.0 != a.cfg.font || before.1 != a.cfg.family
    });
    if resize {
        style_hud(true);
    }
    redraw();
}
unsafe fn picker_step(delta: isize) {
    with(|a| {
        if let Some(p) = &mut a.picker {
            p.step(delta);
            a.hot = Action::None;
        }
    });
    InvalidateRect(handles().main, null(), 0);
}
unsafe fn picker_key(key: WPARAM) -> bool {
    if !with(|a| a.picker.is_some()) {
        return false;
    }
    match key {
        27 => close_picker(),
        13 => pick(None),
        38 => picker_step(-1),
        40 => picker_step(1),
        33 => picker_step(-(PAGE as isize)),
        34 => picker_step(PAGE as isize),
        9 => picker_step(if GetKeyState(VK_SHIFT as i32) < 0 {
            -1
        } else {
            1
        }),
        65 if GetKeyState(VK_CONTROL as i32) < 0 => {
            SendMessageW(handles().edit, EM_SETSEL, 0, -1);
        }
        _ => return false,
    }
    true
}

unsafe fn refresh_language() {
    let h = handles();
    SetWindowTextW(h.hud, wide(tr("hud.title")).as_ptr());
    SetWindowTextW(h.bar, wide(tr("hud.bar")).as_ptr());
    redraw();
}
pub(super) fn api_changed() {
    with(|a| a.api = ApiCheck::default());
    unsafe {
        InvalidateRect(handles().main, null(), 0);
    }
}
pub(super) fn key_removed(b: Backend, base: &str) {
    with(|a| {
        if a.cfg.backend == b && b.profile(&a.cfg).base == base {
            a.cfg.backend = Backend::Local;
            a.draft = Some(b);
            if let Some(session) = &mut a.session {
                session.set_translation(&a.cfg, false);
            }
            a.save();
        }
    });
    api_changed();
}
unsafe fn configure_api(test: bool) -> Result<()> {
    let owner = handles().main;
    let mut cfg = with(|a| a.cfg.clone());
    let b = with(|a| a.draft).unwrap_or(cfg.backend);
    let (p, key) = crate::provider_dialog::fields(owner, b)?;
    if b == Backend::Studio {
        if let Some(port) = p.studio_port() {
            cfg.studio_port = port;
        }
    }
    cfg.backend = b;
    cfg.profiles.insert(b, p.clone());
    if test {
        with(|a| a.api.begin(cfg, key));
    } else {
        if let Some(k) = key {
            b.save_key(&p, &k)?;
        }
        crate::provider_dialog::clear(owner);
        with(|a| {
            a.cfg = cfg;
            a.api = ApiCheck::default();
            a.draft = Option::None;
            if let Some(session) = &mut a.session {
                session.set_translation(&a.cfg, false);
            }
            a.save();
        });
    }
    Ok(())
}
unsafe fn execute(action: Action) {
    use Action::*;
    if action == AppUnavailable {
        return;
    }
    let h = handles();
    let cycling = matches!(action, CycleContent | CycleLayout);
    let action = with(|a| panel::next_toolbar_action(action, &a.cfg));
    let mut i = 0;
    if matches!(action, Tab(_)) && with(|a| a.picker.is_some()) {
        close_picker();
    }
    match action {
        CopyMt => {
            if with(|a| a.copy.is_some()) {
                return;
            }
            let Some(dest) = pick_file(h.main, action) else {
                return;
            };
            let source = with(|a| a.cfg.mt_file());
            let progress = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
            let (src, to, p) = (source.clone(), dest.clone(), progress.clone());
            let task = std::thread::spawn(move || crate::models::copy_weights(&src, &to, &p));
            with(|a| {
                a.copy = Some(ModelCopy {
                    source,
                    dest,
                    progress,
                    task,
                });
                a.copied = false;
            });
        }
        Credentials => {
            let entries = match crate::providers::credentials() {
                Ok(e) => e,
                Err(e) => {
                    alert(&e.to_string());
                    return;
                }
            };
            if entries.is_empty() {
                alert(tr("files.empty"));
                return;
            }
            let items = entries
                .iter()
                .map(|(b, url)| (format!("{}   ·   {url}", b.name()), false))
                .collect::<Vec<_>>();
            let area = with(|a| {
                a.main_hits
                    .iter()
                    .find(|x| x.0 == Credentials)
                    .map(|x| x.1)
                    .unwrap_or_default()
            });
            if let Some(i) = popup(h.main, &items, area) {
                let (b, base) = &entries[i];
                crate::provider_dialog::clear(h.main);
                with(|a| {
                    a.change(Tab(3), 0);
                    a.draft = Some(*b);
                    a.api = ApiCheck::default();
                });
                InvalidateRect(h.main, null(), 0);
                UpdateWindow(h.main);
                crate::provider_dialog::set_base(h.main, base);
                crate::provider_dialog::focus(h.main, 215);
            }
            return;
        }
        SaveKey => {
            let b = with(|a| a.draft.unwrap_or(a.cfg.backend));
            match crate::provider_dialog::store_key(h.main, b) {
                Err(e) => with(|a| a.api.result = Some(Err(e.to_string()))),
                Ok(base) => with(|a| {
                    if a.cfg.backend == b && b.profile(&a.cfg).base == base {
                        if let Some(session) = &mut a.session {
                            session.set_translation(&a.cfg, false);
                        }
                    }
                }),
            }
            redraw();
            return;
        }
        OpenLink(url) => {
            let result = windows_sys::Win32::UI::Shell::ShellExecuteW(
                h.main,
                null(),
                wide(url).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            if result as isize <= 32 {
                alert(&format!("{}\n{url}", tr("about.open_failed")));
            }
            return;
        }
        Reveal(engine) => {
            let p = with(|a| {
                if engine {
                    a.cfg.engine()
                } else {
                    Some(a.cfg.mt_file())
                }
            });
            if let Some(p) = p.filter(|p| p.is_file()) {
                let exe =
                    PathBuf::from(env::var_os("WINDIR").unwrap_or_default()).join("explorer.exe");
                if !exe.is_absolute()
                    || std::process::Command::new(exe)
                        .arg("/select,")
                        .arg(p)
                        .spawn()
                        .is_err()
                {
                    alert(tr("files.missing"));
                }
            } else {
                alert(tr("files.missing"));
            }
            return;
        }
        BrowseEngine | DefaultEngine => {
            let path = if action == BrowseEngine {
                let Some(p) = pick_file(h.main, action) else {
                    return;
                };
                if crate::agent::validate_path(&p, true).is_err() {
                    alert(tr("files.choose"));
                    return;
                }
                Some(p)
            } else {
                Option::None
            };
            with(|a| {
                a.cfg.engine_path = path;
                a.save();
                if a.cfg.backend == Backend::Local {
                    if let Some(session) = &mut a.session {
                        session.set_translation(&a.cfg, false);
                    }
                }
            });
        }
        EditApi(id) => {
            crate::provider_dialog::focus(h.main, id);
            return;
        }
        ResetApi | RefreshApi | DeleteApi => {
            crate::provider_dialog::command(h.main, action);
            redraw();
            return;
        }
        ApplyApi | TestApi => {
            if let Err(e) = configure_api(action == TestApi) {
                with(|a| a.api.result = Some(Err(e.to_string())));
            }
            redraw();
            return;
        }
        Cancel => {
            close_picker();
            return;
        }
        Choose(
            field @ (Field::Audio | Field::Family | Field::Source | Field::Target | Field::Size),
        ) => {
            open_picker(field);
            return;
        }
        Pick(index) => {
            pick(Some(index));
            return;
        }
        Page(dir) => {
            picker_step(dir * PAGE as isize);
            SetFocus(h.edit);
            return;
        }
        None => return,
        CloseSettings => {
            use close::Choice;
            if IsWindowEnabled(h.main) == 0 {
                SetForegroundWindow(GetLastActivePopup(h.main));
                return;
            }
            close_picker();
            let probe = with(|a| a.probe);
            match close::ask(h.main, probe.then_some(Choice::Background)) {
                Ok(Choice::Background) => {}
                Ok(Choice::Quit) => return execute(Exit),
                Ok(Choice::Cancel) => return,
                Err(_) => {
                    if !probe {
                        alert(tr("close.failed"));
                    }
                    return;
                }
            }
            with(|a| {
                a.focus = Option::None;
                a.hot = Action::None;
            });
            if tray::sync(true) {
                ShowWindow(h.main, SW_HIDE);
            } else if !with(|a| a.probe) {
                ShowWindow(h.main, SW_MINIMIZE);
            }
            return;
        }
        Exit => {
            if with(|a| a.copy.is_some()) {
                alert(tr("files.copy_hint"));
                return;
            }
            DestroyWindow(h.main);
            return;
        }
        Min => {
            ShowWindow(h.main, SW_MINIMIZE);
        }
        Max => {
            ShowWindow(
                h.main,
                if IsZoomed(h.main) != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            );
        }
        Hide | MinHud | Show => {
            let hide = action != Show || IsWindowVisible(h.hud) != 0 && IsIconic(h.hud) == 0;
            if hide {
                with(|a| {
                    a.hover = Option::None;
                    a.feedback = Option::None;
                });
                SendMessageW(h.tips, windows_sys::Win32::UI::Controls::TTM_ACTIVATE, 1, 0);
                bar_position(false);
            }
            ShowWindow(
                h.hud,
                if action == MinHud {
                    SW_MINIMIZE
                } else if hide {
                    SW_HIDE
                } else if IsIconic(h.hud) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
        BrowseTerms | ClearTerms => {
            let choice = if action == BrowseTerms {
                let Some(path) = pick_file(h.main, BrowseTerms) else {
                    return;
                };
                if let Err(error) = crate::language::Glossary::read(Some(&path)) {
                    alert(&format!("{error}"));
                    return;
                }
                Some(path)
            } else {
                Option::None
            };
            with(|a| {
                if let Some(path) = choice {
                    a.cfg.glossaries.insert(a.cfg.target.clone(), path);
                } else {
                    a.cfg.glossaries.remove(&a.cfg.target);
                }
                if let Some(s) = &mut a.session {
                    s.set_translation(&a.cfg, false);
                }
                a.save();
            });
        }
        BrowseAsr | BrowseMt | DefaultAsr | DefaultMt => {
            let path = if matches!(action, BrowseAsr | BrowseMt) {
                let Some(file) = pick_file(h.main, action) else {
                    return;
                };
                Some(file)
            } else {
                Option::None
            };
            with(|a| {
                if matches!(action, BrowseAsr | DefaultAsr) {
                    a.cfg.asr_path = path;
                    if a.session.is_some() {
                        a.start(a.demo);
                    }
                } else {
                    a.copied = false;
                    a.cfg.mt_path = path;
                    if a.cfg.backend == Backend::Local {
                        if let Some(s) = &mut a.session {
                            s.set_translation(&a.cfg, false);
                        }
                    }
                }
                a.save();
            });
        }
        ResetHud => {
            let (x, y, w, height) = with(|a| {
                a.cfg.placement = Option::None;
                a.fixed_height = false;
                a.save();
                constrain(
                    workarea(h.main),
                    GetDpiForWindow(h.main).max(96) as f32 / 96.,
                    &a.cfg,
                    Option::None,
                )
            });
            SetWindowPos(
                h.hud,
                null_mut(),
                x,
                y,
                w,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        _ => {
            if let Choose(f) = action {
                let Some(n) = select(f) else { return };
                if f == Field::Service {
                    if let Some(&b) = Backend::ALL.get(n).filter(|b| b.api()) {
                        with(|a| {
                            a.draft = Some(b);
                            a.api = ApiCheck::default();
                        });
                        redraw();
                        return;
                    }
                }
                if f == Field::Service {
                    with(|a| a.draft = Option::None);
                }
                i = n;
            }
            if with(|a| match action {
                Content(m) => a.cfg.mode == m,
                Layout(center) => {
                    !a.cfg.reading_article() && a.cfg.centered == center && !a.cfg.article
                }
                Article => a.cfg.reading_article(),
                _ => false,
            }) {
                return;
            }
            with(|a| a.change(action, i));
            if cycling {
                with(|a| a.feedback = Some(Instant::now()));
                // The hover tip describes the *next* click. Do not show it
                // over the confirmation of the state just selected.
                SendMessageW(h.tips, windows_sys::Win32::UI::Controls::TTM_ACTIVATE, 0, 0);
            }
            if action == Choose(Field::UiLanguage) {
                refresh_language();
            }
            if matches!(action, Tab(_)) {
                tray::restore();
            }
            if matches!(action, Toggle | Demo)
                && with(|a| a.session.is_some() && (a.cfg.auto_show || action == Demo))
            {
                ShowWindow(
                    h.hud,
                    if IsIconic(h.hud) != 0 {
                        SW_RESTORE
                    } else {
                        SW_SHOWNOACTIVATE
                    },
                );
            }
            if matches!(action, Article | Layout(_) | Content(_) | ResetStyle) {
                with(|a| a.fixed_height = false);
                style_hud(true);
            }
            if matches!(action, Pin | Choose(Field::Position)) {
                style_hud(false);
            }
        }
    }
    if cycling {
        bar_position(true);
    }
    redraw();
    if cycling {
        UpdateWindow(h.bar);
    }
}

// D2D paints premultiplied BGRA. Only the panel background changes alpha;
// unlike a global layered-window alpha this leaves glyphs fully legible.
struct Surface {
    w: i32,
    h: i32,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);

        if old.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some(Self {
            w,
            h,
            dc,
            bitmap,
            old,
        })
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
unsafe fn paint_layer(hwnd: HWND, w: i32, h: i32, scale: f32) -> bool {
    let index = usize::from(hwnd == handles().bar);
    let Some(dc) = with(|a| {
        let cached = &mut a.surfaces[index];
        if cached.as_ref().is_none_or(|s| s.w != w || s.h != h) {
            *cached = Surface::new(w, h);
        }
        let dc = cached.as_ref()?.dc;
        a.draw(hwnd, dc, w, h, scale).ok()?;
        Some(dc)
    }) else {
        return false;
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        hwnd,
        null_mut(),
        null(),
        &SIZE { cx: w, cy: h },
        dc,
        &POINT::default(),
        0,
        &blend,
        ULW_ALPHA,
    ) != 0
}

fn point(l: LPARAM) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
fn scroll(n: i32) {
    with(|a| {
        let article = a.cfg.reading_article();
        let max = if article && a.scroll == 0 && a.article_limit > 0 {
            // The first redraw of a paused article measures the entire
            // snapshot and clamps Home/PageUp to its actual line count.
            usize::MAX
        } else if article {
            a.article_limit
        } else {
            a.rows().len().saturating_sub(1)
        };
        let next = a.scroll.saturating_add_signed(n as isize).min(max);
        if article && next > 0 && a.scroll == 0 {
            a.article_snapshot = Some(crate::article::compose(a.rows()));
        }
        if next == 0 {
            a.article_snapshot = None;
        }
        a.scroll = next;
    });
}
unsafe fn event(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let h = handles();
    if msg == WM_NCCALCSIZE {
        return 0;
    }
    if h.main.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    if hwnd == h.main && msg >= 0xc000 && with(|a| a.taskbar_created == msg) {
        if !tray::sync(true) && IsWindowVisible(h.main) == 0 {
            ShowWindow(h.main, SW_SHOWMINNOACTIVE);
        }
        return 0;
    }
    let scale = scale_for(hwnd);
    let mut area = RECT::default();
    GetClientRect(hwnd, &mut area);
    let at = |x: i32, y: i32| {
        with(|a| {
            panel::hit(
                if hwnd == h.bar {
                    &a.bar_hits
                } else {
                    &a.main_hits
                },
                x as f32 / scale,
                y as f32 / scale,
            )
        })
    };
    match msg {
        // Grow upward at line boundaries, never shrink between partial
        // results. A manual vertical resize takes precedence.
        GROW_HUD if hwnd == h.hud => {
            let r = bounds(hwnd);
            let work = workarea(hwnd);
            let height = (wp as i32).min((work.bottom - work.top) * 2 / 5);
            if height > r.bottom - r.top
                && !with(|a| a.fixed_height || a.dragging)
                && IsIconic(hwnd) == 0
            {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    (r.bottom - height).max(work.top),
                    r.right - r.left,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            return 0;
        }
        WM_ENTERSIZEMOVE if hwnd == h.hud => {
            with(|a| {
                a.dragging = true;
                a.hover = Some(Instant::now());
            });
            bar_position(true);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_WINDOWPOSCHANGED if hwnd == h.hud => {
            // WM_TIMER is low priority and can be starved by the native modal
            // move loop. Synchronize before returning from each position change.
            let flags = (*(lp as *const WINDOWPOS)).flags;
            if flags & SWP_HIDEWINDOW != 0 || IsIconic(hwnd) != 0 {
                bar_position(false);
            } else if flags & (SWP_NOMOVE | SWP_NOSIZE) != (SWP_NOMOVE | SWP_NOSIZE)
                && (IsWindowVisible(h.bar) != 0 || with(|a| a.dragging))
            {
                bar_position(true);
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_EXITSIZEMOVE if hwnd == h.hud => {
            with(|a| {
                a.dragging = false;
                a.hover = Some(Instant::now());
            });
            InvalidateRect(hwnd, null(), 0);
            InvalidateRect(h.main, null(), 0);
            if IsIconic(hwnd) == 0 {
                let r = bounds(hwnd);
                with(|a| {
                    a.cfg.placement = Some(Placement {
                        x: r.left,
                        bottom: r.bottom,
                        width: ((r.right - r.left) as f32 / scale).round() as i32,
                        manual_height: a
                            .fixed_height
                            .then(|| ((r.bottom - r.top) as f32 / scale).round() as i32),
                    });
                    a.save();
                });
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_SIZING if hwnd == h.hud => {
            if !matches!(wp, 1 | 2) {
                with(|a| a.fixed_height = true);
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_NCHITTEST => {
            let (x, y) = point(lp);
            let mut p = POINT { x, y };
            ScreenToClient(hwnd, &mut p);
            if hwnd == h.bar {
                return HTCLIENT as _;
            }
            if hwnd == h.main {
                return if p.y < (46. * scale) as i32 && at(p.x, p.y) == Action::None {
                    HTCAPTION
                } else {
                    HTCLIENT
                } as _;
            }
            let edge = (6. * scale) as i32;
            let row = if p.y < edge {
                0
            } else if p.y >= area.bottom - edge {
                2
            } else {
                1
            };
            let col = if p.x < edge {
                0
            } else if p.x >= area.right - edge {
                2
            } else {
                1
            };
            return [
                [HTTOPLEFT, HTTOP, HTTOPRIGHT],
                [HTLEFT, HTCLIENT, HTRIGHT],
                [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT],
            ][row][col] as _;
        }
        WM_GETMINMAXINFO => {
            let limits = &mut *(lp as *mut MINMAXINFO);
            if hwnd == h.hud {
                limits.ptMinTrackSize = POINT {
                    x: (370. * scale) as i32,
                    y: (with(|a| {
                        if a.cfg.mode == Mode::Both {
                            a.cfg.font * 3 + 38
                        } else {
                            a.cfg.font * 2 + 26
                        }
                    }) as f32
                        * scale) as i32,
                };
            }
            if hwnd == h.main {
                let r = workarea(hwnd);
                let mut m = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as _,
                    ..Default::default()
                };
                GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m);
                limits.ptMaxPosition = POINT {
                    x: r.left - m.rcMonitor.left,
                    y: r.top - m.rcMonitor.top,
                };
                limits.ptMaxSize = POINT {
                    x: r.right - r.left,
                    y: r.bottom - r.top,
                };
            }
            return 0;
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        WM_SETTINGCHANGE if hwnd == h.main => {
            if with(|a| a.cfg.ui_language == "system" && i18n::select("system")) {
                if with(|a| a.picker.is_some()) {
                    close_picker();
                }
                with(|a| a.canvas.clear_families());
                refresh_language();
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_FONTCHANGE if hwnd == h.main => {
            with(|a| a.canvas.clear_families());
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if area.right > 0 && area.bottom > 0 && IsIconic(hwnd) == 0 {
                let ok = if hwnd == h.main {
                    let (backend, hidden) = with(|a| {
                        let b = a.draft.unwrap_or(a.cfg.backend);
                        ((a.tab == 3 && b.api()).then_some(b), a.picker.is_some())
                    });
                    let mounted = crate::provider_dialog::sync(hwnd, backend, hidden, scale, |b| {
                        with(|a| b.profile(&a.cfg))
                    });
                    mounted.is_ok()
                        && with(|a| a.draw(hwnd, dc, area.right, area.bottom, scale).is_ok())
                } else {
                    paint_layer(hwnd, area.right, area.bottom, scale)
                };
                if !ok {
                    with(|a| {
                        a.paint_error = true;
                        if let Ok(c) = Canvas::new() {
                            a.canvas = c;
                        }
                    });
                }
            }
            EndPaint(hwnd, &ps);
            if hwnd == h.bar {
                sync_tips(h, scale);
            }
            return 0;
        }
        tray::REOPEN if hwnd == h.main => {
            tray::restore();
            return 0;
        }
        tray::CALLBACK if hwnd == h.main && wp == 1 => {
            match lp as u32 {
                WM_LBUTTONUP => tray::restore(),
                WM_RBUTTONUP => tray::menu(),
                _ => {}
            }
            return 0;
        }
        WM_TIMER if wp == 2 && hwnd == h.main => {
            if !tray::sync(false) && IsWindowVisible(h.main) == 0 {
                ShowWindow(h.main, SW_SHOWMINNOACTIVE);
            }
            return 0;
        }
        WM_TIMER => {
            let done = with(|a| {
                if a.copy.as_ref().is_some_and(|c| c.task.is_finished()) {
                    a.copy.take()
                } else {
                    None
                }
            });
            if let Some(c) = done {
                let result = c
                    .task
                    .join()
                    .unwrap_or_else(|_| Err(std::io::Error::other(tr("error.thread"))));
                if let Err(e) = result {
                    alert(&e.to_string());
                } else if with(|a| a.cfg.mt_file() == c.source) {
                    let saved = with(|a| {
                        let mut cfg = a.cfg.clone();
                        cfg.mt_path = Some(c.dest);
                        if let Err(e) = crate::agent::persist(&cfg) {
                            return Some(e);
                        }
                        a.cfg = cfg;
                        a.copied = true;
                        if a.cfg.backend == Backend::Local {
                            if let Some(s) = &mut a.session {
                                s.set_translation(&a.cfg, false);
                            }
                        }
                        None
                    });
                    if let Some(e) = saved {
                        alert(&e.to_string());
                    }
                }
                redraw();
            }
            if with(|a| {
                a.feedback
                    .is_some_and(|at| at.elapsed() >= Duration::from_millis(1600))
            }) {
                with(|a| a.feedback = None);
                SendMessageW(h.tips, windows_sys::Win32::UI::Controls::TTM_ACTIVATE, 1, 0);
                InvalidateRect(h.bar, null(), 0);
            }
            let (changed, main, bar) = with(|a| {
                let before = (a.elapsed, a.meter, a.session.is_some(), a.scroll);
                let ready = a.session.as_ref().is_some_and(|s| s.ready);
                let waiting = a.session.as_ref().map(|s| s.waiting());
                let api_changed = a.api.poll();
                let changed = a.tick() | a.reader.due(Instant::now());
                (
                    changed,
                    api_changed
                        || (a.copy.is_some() && a.tab == 6)
                        || before.0 != a.elapsed
                        || before.1 != a.meter && a.tab <= 1
                        || before.2 != a.session.is_some()
                        || ready != a.session.as_ref().is_some_and(|s| s.ready)
                        || waiting != a.session.as_ref().map(|s| s.waiting())
                        || changed && a.tab == 6,
                    before.2 != a.session.is_some() || before.3 != a.scroll,
                )
            });
            if main
                && IsWindowVisible(h.main) != 0
                && IsIconic(h.main) == 0
                && !with(|a| a.dragging)
            {
                InvalidateRect(h.main, null(), 0);
            }
            if changed {
                InvalidateRect(h.hud, null(), 0);
            }
            if bar {
                InvalidateRect(h.bar, null(), 0);
            }
            hover();
            return 0;
        }
        WM_COMMAND if hwnd == h.main && lp as HWND == h.edit && (wp >> 16) as u32 == EN_CHANGE => {
            let mut buf = [0u16; 121];
            let n = GetWindowTextW(h.edit, buf.as_mut_ptr(), buf.len() as i32);
            let query = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            with(|a| {
                if let Some(p) = &mut a.picker {
                    p.filter(&query);
                    a.hot = Action::None;
                }
            });
            InvalidateRect(h.main, null(), 0);
            return 0;
        }
        WM_SETFOCUS if hwnd == h.main && with(|a| a.picker.is_some()) => {
            SetFocus(h.edit);
            return 0;
        }
        WM_SIZE => {
            if hwnd == h.main {
                layout_edit();
            }
        }
        WM_MOUSEWHEEL if hwnd == h.main && with(|a| a.picker.is_some()) => {
            let delta = (wp >> 16) as i16;
            picker_step(-(delta.signum() as isize) * PAGE as isize);
            return 0;
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN => {
            let (x, y) = point(lp);
            if msg == WM_LBUTTONDOWN {
                if hwnd == h.bar {
                    SendMessageW(h.tips, windows_sys::Win32::UI::Controls::TTM_POP, 0, 0);
                }
                with(|a| a.focus = None);
            }
            if hwnd == h.hud {
                if msg == WM_LBUTTONDOWN {
                    ReleaseCapture();
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    let pos = (pt.x as u16 as usize) | ((pt.y as u16 as usize) << 16);
                    SendMessageW(h.hud, WM_NCLBUTTONDOWN, HTCAPTION as _, pos as _);
                }
                return 0;
            }
            let action = at(x, y);
            if hwnd == h.main && msg == WM_LBUTTONDOWN && action.is_button() {
                SetCapture(hwnd);
                with(|a| {
                    a.hot = action;
                    a.pressed = action;
                });
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            if hwnd == h.main
                && (with(|a| a.slider) || msg == WM_LBUTTONDOWN && action == Action::Slider)
            {
                if msg == WM_LBUTTONDOWN {
                    SetCapture(hwnd);
                }
                with(|a| {
                    a.slider = true;
                    a.cfg.opacity = panel::opacity_at(x as f32 / scale);
                });
                redraw();
                return 0;
            }
            if msg == WM_LBUTTONDOWN
                && hwnd == h.main
                && with(|a| a.picker.is_some())
                && (248.0..1004.).contains(&(x as f32 / scale))
                && (124.0..160.).contains(&(y as f32 / scale))
            {
                SetFocus(h.edit);
                return 0;
            }
            if msg == WM_LBUTTONDOWN {
                execute(action);
                return 0;
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as _,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                ..Default::default()
            };
            TrackMouseEvent(&mut track);
            if !with(|a| {
                let old = a.hot;
                a.hot = action;
                old != a.hot
            }) {
                return 0;
            }
        }
        WM_MOUSELEAVE => with(|a| a.hot = Action::None),
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if hwnd == h.main {
                let pressed = with(|a| std::mem::take(&mut a.pressed));
                if pressed != Action::None {
                    InvalidateRect(hwnd, null(), 0);
                    if msg == WM_LBUTTONUP {
                        ReleaseCapture();
                        let (x, y) = point(lp);
                        if at(x, y) == pressed {
                            execute(pressed);
                        }
                    }
                    return 0;
                }
            }
            if with(|a| {
                if a.slider {
                    a.slider = false;
                    a.save();
                    true
                } else {
                    false
                }
            }) {
                ReleaseCapture();
            }
            return 0;
        }
        WM_MOUSEWHEEL if hwnd != h.main => {
            InvalidateRect(h.bar, null(), 0);
            let steps = (wp >> 16) as i16;
            scroll(steps.signum() as i32);
            InvalidateRect(h.hud, null(), 0);
            return 0;
        }
        WM_KEYDOWN => {
            if lp & (1 << 30) != 0 && !matches!(wp, 38 | 40) {
                return 0;
            }
            if hwnd == h.main && picker_key(wp) {
                return 0;
            }
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if hwnd == h.main && !ctrl {
                let focus = with(|a| a.focused());
                if wp == 9 {
                    with(|a| a.focus_next(GetKeyState(VK_SHIFT as i32) < 0));
                    redraw();
                    return 0;
                }
                if focus == Action::Slider && matches!(wp, 37 | 39) {
                    with(|a| {
                        let delta = if wp == 37 { -1 } else { 1 };
                        a.cfg.opacity = a.cfg.opacity.saturating_add_signed(delta).clamp(10, 100);
                        a.save();
                    });
                    redraw();
                    return 0;
                }
                if matches!(wp, 13 | 32) && focus != Action::None {
                    execute(focus);
                    return 0;
                }
            }
            match (wp, ctrl) {
                (13, true) => execute(Action::Toggle),
                (32, _) => execute(Action::Pause),
                (76, true) => execute(Action::Show),
                (188, true) => execute(Action::Tab(4)),
                (27, _) => execute(Action::Hide),
                (38, _) => scroll(1),
                (40, _) => scroll(-1),
                (35, _) => scroll(i32::MIN),
                (36, _) => scroll(i32::MAX),
                (33, _) => scroll(3),
                (34, _) => scroll(-3),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            redraw();
            return 0;
        }
        WM_CLOSE => {
            execute(if hwnd == h.main {
                Action::CloseSettings
            } else {
                Action::Hide
            });
            return 0;
        }
        WM_DESTROY if hwnd == h.main => {
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            tray::remove();
            DestroyWindow(h.tips);
            DestroyWindow(h.bar);
            DestroyWindow(h.hud);
            PostQuitMessage(0);
            return 0;
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    InvalidateRect(hwnd, null(), 0);
    0
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    event(hwnd, msg, wp, lp)
}

pub fn run(demo: bool, probe: bool, rounds: u32) -> Result<serde_json::Value> {
    run_inner(demo, probe, rounds, None)
}
pub fn run_video(video: std::sync::Arc<crate::video::Video>) -> Result<serde_json::Value> {
    run_inner(true, true, 1, Some(video))
}
fn run_inner(
    demo: bool,
    probe: bool,
    rounds: u32,
    video: Option<std::sync::Arc<crate::video::Video>>,
) -> Result<serde_json::Value> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Only reactivate the same installation. Diagnostic windows never
        // redirect into a running session, including during automated tests.
        let name = if probe {
            wide("WhiccNativeProbe")
        } else {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            env::current_exe()?.hash(&mut hash);
            wide(&format!("WhiccNative-{:x}", hash.finish()))
        };
        if !probe && !demo {
            let previous = FindWindowW(name.as_ptr(), wide("whicc").as_ptr());
            if !previous.is_null() && PostMessageW(previous, tray::REOPEN, 0, 0) != 0 {
                return Ok(serde_json::Value::Null);
            }
        }
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: LoadIconW(instance, 1usize as _),
            ..Default::default()
        };

        let _lock = if probe {
            None
        } else {
            Some(crate::agent::lock(false)?)
        };
        let cfg = if probe {
            Settings {
                rounds,
                video: video.clone(),
                ..Settings::default()
            }
        } else {
            settings()
        };
        i18n::select(&cfg.ui_language);
        ensure!(RegisterClassW(&class) != 0, tr("error.register"));
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let dpi = GetDpiForSystem() as f32 / 96.;
        let sc = dpi
            .min((work.right - work.left - 24) as f32 / 1036.)
            .min((work.bottom - work.top - 24) as f32 / 786.);
        let width = (1036. * sc).round() as i32;
        let height = (786. * sc).round() as i32;
        let (hud_x, hud_y, hud_w, hud_h) = restore(&cfg, work, dpi);
        let fixed_height = cfg.placement.is_some_and(|p| p.manual_height.is_some());
        let make = |title: &str, ex, style, x, y, w, h| {
            CreateWindowExW(
                ex,
                name.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP | style,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        let main = make(
            "whicc",
            WS_EX_APPWINDOW,
            WS_CLIPCHILDREN | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
        );
        let z = if cfg.pinned { WS_EX_TOPMOST } else { 0 };
        let hud = make(
            tr("hud.title"),
            z | WS_EX_APPWINDOW | WS_EX_LAYERED,
            WS_THICKFRAME | WS_MINIMIZEBOX | WS_SYSMENU,
            hud_x,
            hud_y,
            hud_w,
            hud_h,
        );
        let bar = make(
            tr("hud.bar"),
            z | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            0,
            0,
            0,
            (panel::BAR_WIDTH * dpi) as i32,
            (48. * dpi) as i32,
        );
        ensure!(
            !main.is_null() && !hud.is_null() && !bar.is_null(),
            tr("error.window")
        );
        use windows_sys::Win32::UI::Controls::{
            InitCommonControlsEx, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, TOOLTIPS_CLASSW,
            TTDT_INITIAL, TTM_GETTOOLCOUNT, TTM_SETDELAYTIME, TTS_ALWAYSTIP, TTS_NOPREFIX,
        };
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        });
        let tips = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            bar,
            null_mut(),
            instance,
            null(),
        );
        ensure!(!tips.is_null(), tr("error.window"));
        SendMessageW(tips, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 420);
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            0,
            0,
            0,
            0,
            main,
            null_mut(),
            instance,
            null(),
        );
        ensure!(!edit.is_null(), tr("error.search"));
        SendMessageW(edit, EM_SETLIMITTEXT, 120, 0);
        let corner = 2i32;
        DwmSetWindowAttribute(
            main,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const i32).cast(),
            4,
        );
        let app = App {
            api: ApiCheck::default(),
            draft: None,
            surfaces: [None, None],
            cfg,
            canvas: Canvas::new()?,
            session: None,
            last: VecDeque::new(),
            reader: Default::default(),
            presentation: Default::default(),
            problem: String::new(),
            demo: false,
            scroll: 0,
            article_snapshot: None,
            article_limit: 0,
            tab: 0,
            hot: Action::None,
            main_hits: vec![],
            bar_hits: vec![],
            tip_regions: vec![],
            began: Instant::now(),
            elapsed: 0,
            hover: None,
            feedback: None,
            feedback_right: false,
            picker: None,
            edit_font: null_mut(),
            tray_status: None,
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            dragging: false,
            slider: false,
            copy: None,
            copied: false,
            pressed: Action::None,
            probe,
            paint_error: false,
            meter: 0,
            last_meter: Instant::now(),
            focus: None,
            fixed_height,
            required_height: 0,
        };
        APP.with_borrow_mut(|a| *a = Some(app));
        HANDLES.set(Windows {
            main,
            hud,
            bar,
            tips,
            edit,
        });
        let mut result = Ok(
            serde_json::json!({"window":"ok","pin_focus":"ok","close_hides":"ok","close_choices":"ok","pages":8,"layouts":7,"article_scroll":"ok","center_history":"ok","mode_feedback":"ok","picker":"ok","app_capture_supported":crate::sources::app_capture_supported(),"disabled_app_hover":"ok","synchronous_moves":240,"language_switch":"ok","toolbar_tips":8,"api_forms":Backend::ALL.iter().filter(|b|b.api()).count()}),
        );
        if probe {
            ensure!(!class.hIcon.is_null(), "缺少应用图标");
            let pinned = with(|a| a.cfg.pinned);
            for pin in [true, false, pinned] {
                with(|a| a.cfg.pinned = pin);
                style_hud(false);
                for state in [WA_ACTIVE, WA_INACTIVE] {
                    SendMessageW(main, WM_ACTIVATE, state as usize, 0);
                    for hwnd in [hud, bar] {
                        ensure!(
                            (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0) == pin,
                            "overlay lost pin"
                        );
                    }
                }
            }
            // Exercise real native command links without closing the probe.
            for choice in [
                close::Choice::Cancel,
                close::Choice::Background,
                close::Choice::Quit,
            ] {
                ensure!(
                    close::ask(main, Some(choice))? == choice,
                    "wrong close dialog action"
                );
            }
            SendMessageW(main, WM_CLOSE, 0, 0);
            ensure!(
                IsWindow(main) != 0 && IsWindow(hud) != 0,
                "closing settings destroyed the app"
            );
            SendMessageW(hud, WM_CLOSE, 0, 0);
            ensure!(
                IsWindow(main) != 0 && IsWindow(hud) != 0 && IsWindowVisible(bar) == 0,
                "closing overlay destroyed the app or left a toolbar"
            );
            probe_controls(handles())?;
            for tab in 0..8 {
                with(|a| a.change(Action::Tab(tab), 0));
                InvalidateRect(main, null(), 0);
                SendMessageW(main, WM_PAINT, 0, 0);
                ensure!(
                    with(|a| a.main_hits.len() >= 11
                        && panel::hit(&a.main_hits, 100., 83.) == Action::Tab(0)),
                    "主窗口绘制或命中测试失败"
                );
            }
            for m in [Mode::Original, Mode::Translated, Mode::Both] {
                for center in [false, true] {
                    with(|a| {
                        a.change(Action::Content(m), 0);
                        a.change(Action::Layout(center), 0);
                    });
                    style_hud(true);
                    InvalidateRect(hud, null(), 0);
                    SendMessageW(hud, WM_PAINT, 0, 0);
                }
            }
            with(|a| {
                a.change(Action::Content(Mode::Translated), 0);
                a.change(Action::Article, 0);
                a.last = (1..=16)
                    .map(|id| Pair {
                        id,
                        source: "Keep sources out".into(),
                        translated: format!("第{id}条字幕已经完成，现在可以向上翻阅之前的译文。"),
                        complete: true,
                        committed: true,
                        ..Default::default()
                    })
                    .collect();
            });
            style_hud(true);
            InvalidateRect(hud, null(), 0);
            SendMessageW(hud, WM_PAINT, 0, 0);
            SendMessageW(hud, WM_MOUSEWHEEL, 120 << 16, 0);
            ensure!(
                with(|a| a.scroll == 1 && a.article_snapshot.is_some()),
                "段落回看失败"
            );
            probe_languages(handles())?;
            SendMessageW(hud, WM_KEYDOWN, 35, 0);
            ensure!(
                with(|a| a.scroll == 0 && a.article_snapshot.is_none()),
                "段落回到最新失败"
            );
            with(|a| {
                a.change(Action::Layout(true), 0);
                a.change(Action::Content(Mode::Both), 0);
            });
            SendMessageW(hud, WM_MOUSEWHEEL, 120 << 16, 0);
            SendMessageW(hud, WM_PAINT, 0, 0);
            ensure!(
                with(|a| a.scroll == 1 && a.cfg.centered && !a.paint_error),
                "centered history failed"
            );
            for split in [true, false] {
                with(|a| a.change(Action::SplitBilingual(split), 0));
                SendMessageW(hud, WM_PAINT, 0, 0);
                ensure!(
                    with(|a| a.scroll == 1
                        && a.cfg.centered
                        && a.cfg.split_bilingual == split
                        && !a.paint_error),
                    "bilingual layout lost history"
                );
            }
            with(|a| {
                a.change(Action::Layout(false), 0);
                a.change(Action::Content(Mode::Original), 0);
            });
            ensure!(with(|a| a.scroll == 1), "lost history anchor");
            SendMessageW(hud, WM_KEYDOWN, 35, 0);
            ensure!(with(|a| a.scroll == 0), "return to live failed");
            with(|a| {
                a.change(Action::Clear, 0);
                a.change(Action::Layout(false), 0);
                a.change(Action::Content(Mode::Both), 0);
            });
            style_hud(true);
            InvalidateRect(bar, null(), 0);
            SendMessageW(bar, WM_PAINT, 0, 0);
            ensure!(
                with(|a| !a.paint_error && a.bar_hits.len() == 7),
                "浮窗绘制失败"
            );
            for history in [true, false] {
                with(|a| a.scroll = usize::from(history));
                bar_position(true);
                InvalidateRect(bar, null(), 0);
                SendMessageW(bar, WM_PAINT, 0, 0);
                ensure!(
                    SendMessageW(tips, TTM_GETTOOLCOUNT, 0, 0) == if history { 8 } else { 7 }
                        && with(|a| a.tip_regions.iter().all(|r| !r.1.is_empty())),
                    "toolbar tooltips history={history} win={} cache={} hits={}",
                    SendMessageW(tips, TTM_GETTOOLCOUNT, 0, 0),
                    with(|a| a.tip_regions.len()),
                    with(|a| a.bar_hits.len())
                );
                // Read what the common control actually stored, including Live.
                for id in 1..=if history { 8 } else { 7 } {
                    use windows_sys::Win32::UI::Controls::{TTM_GETTEXTW, TTTOOLINFOW};
                    let mut text = [0u16; 1024];
                    let mut info = TTTOOLINFOW {
                        cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
                        hwnd: bar,
                        uId: id,
                        lpszText: text.as_mut_ptr(),
                        ..Default::default()
                    };
                    SendMessageW(
                        tips,
                        TTM_GETTEXTW,
                        text.len(),
                        std::ptr::addr_of_mut!(info) as LPARAM,
                    );
                    ensure!(
                        with(|a| text.starts_with(&a.tip_regions[id - 1].2)),
                        "incorrect tooltip {id}"
                    );
                }
            }
            // Click the actual toolbar regions and repaint between transitions.
            for (x, mode, center, article) in [
                (29., Mode::Translated, false, false),
                (76., Mode::Translated, true, false),
                (76., Mode::Translated, false, true),
                (76., Mode::Translated, false, false),
                (29., Mode::Original, false, false),
                (76., Mode::Original, true, false),
                (29., Mode::Both, true, false),
                (76., Mode::Both, false, false),
            ] {
                let sc = scale_for(bar);
                let x = x + with(|a| {
                    if a.feedback.is_some() && !a.feedback_right {
                        panel::FEEDBACK_WIDTH
                    } else {
                        0.
                    }
                });
                let pos = ((24. * sc).round() as isize) << 16 | ((x * sc).round() as isize);
                SendMessageW(bar, WM_LBUTTONDOWN, 1, pos);
                SendMessageW(bar, WM_LBUTTONUP, 0, pos);
                SendMessageW(bar, WM_PAINT, 0, 0);
                ensure!(
                    with(|a| a.feedback.is_some()
                        && a.cfg.mode == mode
                        && a.cfg.centered == center
                        && a.cfg.reading_article() == article
                        && !a.paint_error),
                    "toolbar cycle failed"
                );
            }
            with(|a| a.feedback = Some(Instant::now() - Duration::from_secs(2)));
            SendMessageW(main, WM_TIMER, 1, 0);
            ensure!(
                with(|a| a.feedback.is_none()),
                "toolbar feedback did not expire"
            );
            if demo {
                result = match video {
                    Some(v) => exercise_video(handles(), &v),
                    None => exercise_demo(handles(), rounds),
                };
            }
            execute(Action::Exit);
        } else {
            ensure!(SetTimer(main, 1, 16, None) != 0, tr("error.timer"));
            ensure!(SetTimer(main, 2, 1000, None) != 0, tr("error.timer"));
            tray::sync(true);
            ShowWindow(main, SW_SHOWNORMAL);
            if demo {
                execute(Action::Demo);
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam == 81
                && GetKeyState(VK_CONTROL as i32) < 0
                && IsWindowEnabled(main) != 0
            {
                execute(Action::Exit);
                continue;
            }
            if crate::provider_dialog::keyboard(main, &msg) {
                continue;
            }
            if msg.hwnd == edit && msg.message == WM_KEYDOWN && picker_key(msg.wParam) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with(|a| {
            if !a.edit_font.is_null() {
                DeleteObject(a.edit_font);
            }
        });
        APP.with_borrow_mut(|a| *a = None);
        HANDLES.set(Windows::default());
        result
    }
}
// Exercise the real window procedures without opening a microphone, showing a
// window or saving preferences. Record only success, never the transcript.
unsafe fn probe_languages(h: Windows) -> Result<()> {
    let baseline = with(|a| a.cfg.clone());
    let items = i18n::choices(&baseline.ui_language);
    let original = items.iter().position(|v| v.1).unwrap();
    for index in (1..items.len()).chain([0, original]) {
        with(|a| a.change(Action::Choose(Field::UiLanguage), index));
        refresh_language();
        SendMessageW(h.hud, WM_PAINT, 0, 0);
        let mut title = [0u16; 128];
        let n = GetWindowTextW(h.hud, title.as_mut_ptr(), title.len() as i32);
        let tag = i18n::choice(index).unwrap();
        ensure!(
            String::from_utf16_lossy(&title[..n as usize]) == tr("hud.title")
                && (tag == "system" || i18n::code() == tag)
                && with(|a| a.cfg.ui_language == tag
                    && a.cfg.language == baseline.language
                    && a.cfg.target == baseline.target
                    && a.rows().len() == 16
                    && a.article_snapshot.is_some()
                    && a.scroll == 1
                    && !a.paint_error),
            "Language switch failed: {tag}"
        );
    }
    Ok(())
}

unsafe fn probe_controls(h: Windows) -> Result<()> {
    let baseline = with(|a| a.cfg.clone());
    for &b in Backend::ALL.iter().filter(|b| b.api()) {
        crate::provider_dialog::probe(h.main, b, b.profile(&baseline))?;
    }
    // Exercise the main window's actual painting and service selection path,
    // including temporarily hiding the controls behind the target picker.
    with(|a| a.change(Action::Tab(3), 0));
    for b in [Backend::Studio, Backend::Ollama] {
        with(|a| a.draft = Some(b));
        SendMessageW(h.main, WM_PAINT, 0, 0);
        let inline = GetDlgItem(h.main, 200);
        ensure!(!inline.is_null(), "missing inline settings");
        SetDlgItemTextW(inline, 211, wide("192.168.1.10:11434").as_ptr());
        SetDlgItemTextW(inline, 213, wide("test-model").as_ptr());
        open_picker(Field::Target);
        SendMessageW(h.main, WM_PAINT, 0, 0);
        ensure!(
            GetWindowLongW(inline, GWL_STYLE) as u32 & WS_VISIBLE == 0,
            "covered picker"
        );
        close_picker();
        SendMessageW(h.main, WM_PAINT, 0, 0);
        let (p, key) = crate::provider_dialog::fields(h.main, b)?;
        ensure!(
            p.base == "http://192.168.1.10:11434/v1"
                && p.model == "test-model"
                && key.is_none()
                && with(|a| a.cfg.backend == baseline.backend),
            "changed active service"
        );
        let scale = scale_for(h.main);
        let location =
            |x: f32| ((216. * scale).round() as isize) << 16 | (x * scale).round() as isize;
        for x in [740., 910.] {
            SendMessageW(h.main, WM_LBUTTONDOWN, 1, location(910.));
            ensure!(
                with(|a| a.pressed == Action::ResetApi),
                "missing button press"
            );
            SendMessageW(h.main, WM_PAINT, 0, 0);
            SendMessageW(h.main, WM_LBUTTONUP, 0, location(x));
            let expected = if x == 910. { &b.preset().base } else { &p.base };
            ensure!(
                with(|a| a.pressed == Action::None)
                    && &crate::provider_dialog::fields(h.main, b)?.0.base == expected,
                "button release"
            );
        }
    }
    with(|a| a.change(Action::Tab(0), 0));
    SendMessageW(h.main, WM_PAINT, 0, 0);
    ensure!(
        GetDlgItem(h.main, 200).is_null(),
        "leaked settings controls"
    );
    // Exercise the unavailable row with the same native events used by the real picker.
    open_picker(Field::Audio);
    with(|a| {
        a.picker = Some(Picker::with_app_capture(
            Field::Audio,
            &a.cfg,
            &a.canvas,
            false,
        ))
    });
    SendMessageW(h.main, WM_PAINT, 0, 0);
    let scale = scale_for(h.main);
    let row = ((342. * scale).round() as isize) << 16 | (460. * scale).round() as isize;
    SendMessageW(h.main, WM_MOUSEMOVE, 0, row);
    SendMessageW(h.main, WM_PAINT, 0, 0);
    ensure!(
        with(|a| a.hot == Action::AppUnavailable && !a.paint_error),
        "disabled app hover failed"
    );
    SendMessageW(h.main, WM_LBUTTONDOWN, 1, row);
    SendMessageW(h.main, WM_LBUTTONUP, 0, row);
    ensure!(with(|a| a.picker.is_some()), "disabled app click accepted");
    SetWindowTextW(h.edit, wide(tr("audio.app")).as_ptr());
    picker_key(13);
    ensure!(
        with(|a| a.picker.is_some() && a.cfg.process.is_none()),
        "disabled app key accepted"
    );
    close_picker();
    for (field, query, expected) in [
        (Field::Audio, "system", "system"),
        (Field::Source, "fr-ca", "fr-CA"),
        (Field::Target, "粤语", "粤语"),
        (Field::Family, "Inter", "Inter"),
        (Field::Size, "39", "39"),
    ] {
        execute(Action::Choose(field));
        SetWindowTextW(h.edit, wide(query).as_ptr());
        SendMessageW(h.main, WM_PAINT, 0, 0);
        ensure!(
            with(
                |a| a.picker.as_ref().and_then(|p| p.choice(None)) == Some(expected)
                    && panel::hit(&a.main_hits, 300., 237.) == Action::Pick(0)
            ),
            "搜索或命中测试失败 {field:?}"
        );
        picker_key(13);
        ensure!(
            with(|a| a.picker.is_none()
                && match field {
                    Field::Audio => !a.cfg.mic && a.cfg.process.is_none(),
                    Field::Source => a.cfg.language == expected,
                    Field::Target => a.cfg.target == expected,
                    Field::Family => a.cfg.family == expected,
                    Field::Size => a.cfg.font.to_string() == expected,
                    _ => false,
                }),
            "选择未生效 {field:?}"
        );
    }
    execute(Action::Choose(Field::Target));
    picker_key(34);
    picker_key(27);
    execute(Action::Swatch(Field::SourceColor, 3));
    execute(Action::Swatch(Field::TargetColor, 5));
    ensure!(
        with(|a| a.cfg.target == "粤语"
            && a.cfg.color == COLORS[5]
            && a.cfg.source_color == COLORS[3]),
        "取消或色板更新失败"
    );
    with(|a| {
        a.change(Action::Choose(Field::Weight), 4);
        a.change(Action::Choose(Field::Shadow), 2);
    });
    ensure!(
        with(|a| a.cfg.font_weight == 700
            && a.cfg.shadow == crate::TextShadow::Medium
            && choices(Field::Weight, &a.cfg)[4].1
            && choices(Field::Shadow, &a.cfg)[2].1),
        "字重或阴影选择失败"
    );
    execute(Action::ResetStyle);
    ensure!(
        with(|a| a.cfg.source_color == baseline.source_color
            && a.cfg.font == baseline.font
            && a.cfg.font_weight == baseline.font_weight
            && a.cfg.shadow == baseline.shadow
            && a.cfg.target == "粤语"),
        "重置样式影响其他设置"
    );
    with(|a| a.cfg = baseline.clone());
    style_hud(true);
    let initial = bounds(h.hud);
    let work = workarea(h.hud);
    let gap = (8. * scale_for(h.hud)) as i32;
    // No message pumping or timer ticks. The second HWND must follow
    // synchronously on every step, including the wider history toolbar.
    SendMessageW(h.hud, WM_ENTERSIZEMOVE, 0, 0);
    for step in 0..240 {
        with(|a| {
            a.cfg.centered = step >= 120;
            a.scroll = usize::from(step % 60 >= 30);
        });
        let x = initial.left + (step % 41) - 20;
        let y =
            work.top + (work.bottom - work.top - (initial.bottom - initial.top)) / 2 + step % 23;
        SetWindowPos(
            h.hud,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let r = bounds(h.hud);
        let b = bounds(h.bar);
        let expected_x = (r.right - (b.right - b.left))
            .clamp(work.left, (work.right - (b.right - b.left)).max(work.left));
        ensure!(
            b.left == expected_x && (b.bottom == r.top - gap || b.top == r.bottom + gap),
            "工具栏未同步 {step} · {},{} / {},{}",
            r.right,
            r.top,
            b.right,
            b.bottom
        );
    }
    SendMessageW(h.hud, WM_EXITSIZEMOVE, 0, 0);
    with(|a| {
        a.cfg = baseline;
        a.scroll = 0;
    });
    SetWindowPos(
        h.hud,
        null_mut(),
        initial.left,
        initial.top,
        0,
        0,
        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    Ok(())
}

unsafe fn exercise_demo(h: Windows, rounds: u32) -> Result<serde_json::Value> {
    use windows_sys::Win32::System::Threading::*;
    let gdi_before = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    let users_before = GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS);
    with(|a| {
        a.change(Action::Tab(0), 0);
        a.change(Action::Layout(false), 0);
        a.change(Action::SplitBilingual(true), 0);
        a.change(Action::Demo, 0);
    });
    // Exercise the close path during actual inference, not only while idle.
    SendMessageW(h.main, WM_CLOSE, 0, 0);
    ensure!(
        IsWindow(h.main) != 0 && IsWindow(h.hud) != 0 && with(|a| a.session.is_some()),
        "closing settings interrupted the demo: {}",
        with(|a| a.problem.clone())
    );
    let start = Instant::now();
    let mut frames = 0;
    let mut previous = None;
    let mut saw_partial = false;
    let mut saw_history = false;
    while with(|a| a.session.is_some()) {
        ensure!(
            start.elapsed() < Duration::from_secs(75 + u64::from(rounds) * 16),
            "界面测试超时"
        );
        SendMessageW(h.main, WM_TIMER, 1, 0);
        // Hidden HWNDs do not receive a normal invalidation region. Render
        // each distinct snapshot through the same WM_PAINT path as the user.
        let current = with(|a| {
            Some(
                a.rows()
                    .iter()
                    .rev()
                    .take(2)
                    .map(|p| (p.id, p.revision, p.translated.clone(), p.complete))
                    .collect::<Vec<_>>(),
            )
        });
        if current != previous {
            previous = current;
            for window in [h.main, h.hud, h.bar] {
                InvalidateRect(window, null(), 0);
                SendMessageW(window, WM_PAINT, 0, 0);
            }
            frames += 1;
        }
        if !saw_partial && with(|a| a.rows().iter().any(|p| !p.committed)) {
            saw_partial = true;
            SendMessageW(h.main, WM_KEYDOWN, 32, 0);
            ensure!(with(|a| a.state().paused), "暂停失败");
            SendMessageW(h.main, WM_KEYDOWN, 32, 0);
            ensure!(!with(|a| a.state().paused), "继续失败");
        }
        if !saw_history && with(|a| a.rows().len() >= 2) {
            SendMessageW(h.hud, WM_MOUSEWHEEL, 120 << 16, 0);
            ensure!(with(|a| a.scroll == 1), "历史滚动失败");
            SendMessageW(h.hud, WM_PAINT, 0, 0);
            SendMessageW(h.hud, WM_KEYDOWN, 35, 0);
            ensure!(with(|a| a.scroll == 0), "无法回到最新字幕");
            saw_history = true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let error = with(|a| a.problem.clone());
    ensure!(error.is_empty(), "{error}");
    ensure!(
        frames > 3
            && saw_partial
            && saw_history
            && with(|a| !a.paint_error && a.rows().iter().all(|p| p.complete)),
        "frames={frames} partial={saw_partial} history={saw_history} draw_error={} incomplete={}",
        with(|a| a.paint_error),
        with(|a| a.rows().iter().filter(|p| !p.complete).count())
    );
    let gdi = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    let users = GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS);
    ensure!(
        gdi <= gdi_before + 20 && users <= users_before + 10,
        "句柄增长过多 GDI {gdi_before}→{gdi}, USER {users_before}→{users}"
    );
    Ok(
        serde_json::json!({"streaming_ui":"ok","frames":frames,"rounds":rounds,"history":with(|a|a.rows().len()),"gdi":[gdi_before,gdi],"user":[users_before,users],"elapsed_ms":start.elapsed().as_millis()}),
    )
}
pub fn alert(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(&i18n::diagnostic(s)).as_ptr(),
            wide("whicc").as_ptr(),
            MB_ICONERROR,
        );
    }
}
unsafe fn exercise_video(h: Windows, video: &crate::video::Video) -> Result<serde_json::Value> {
    let article = std::env::var_os("WHICC_TEST_ARTICLE").is_some();
    with(|a| {
        a.change(Action::Tab(0), 0);
        a.cfg.context = std::env::var_os("WHICC_TEST_CONTEXT").is_some();
        if let Some(path) = std::env::var_os("WHICC_TEST_GLOSSARY") {
            a.cfg.glossaries.insert(a.cfg.target.clone(), path.into());
        }
        if article {
            a.change(Action::Content(Mode::Translated), 0);
            a.change(Action::Article, 0);
        } else {
            a.change(Action::Layout(false), 0);
            a.change(
                Action::SplitBilingual(std::env::var_os("WHICC_TEST_SPLIT").is_some()),
                0,
            );
        }
        a.change(Action::Demo, 0);
    });
    style_hud(true);
    let mut trace = crate::video::Trace::default();
    let mut progress = std::env::var_os("WHICC_TEST_PROGRESS")
        .map(std::fs::File::create_new)
        .transpose()?;
    let mut next_sample = 30000;
    let mut growths = 0;
    let mut short = 0;
    let mut height = 0;
    let start = Instant::now();
    while with(|a| a.session.is_some()) {
        ensure!(
            start.elapsed().as_secs() < video.seconds as u64 + 60,
            "回环测试超时"
        );
        SendMessageW(h.main, WM_TIMER, 1, 0);
        let ts = video.time();
        if ts >= next_sample {
            if let Some(file) = progress.as_mut() {
                use std::io::Write;
                let (id, pending) = with(|a| {
                    (
                        a.rows().back().map_or(0, |p| p.id),
                        a.rows()
                            .iter()
                            .filter(|p| p.committed && !p.complete)
                            .count(),
                    )
                });
                writeln!(
                    file,
                    "{ts},{},{id},{pending},{}",
                    video.blocks.load(std::sync::atomic::Ordering::Relaxed),
                    video.underruns.load(std::sync::atomic::Ordering::Relaxed)
                )?;
            }
            next_sample += 30000;
        }
        if with(|a| trace.sample(ts, a.rows())) {
            let paint = Instant::now();
            for hwnd in [h.hud, h.main] {
                InvalidateRect(hwnd, null(), 0);
                SendMessageW(hwnd, WM_PAINT, 0, 0);
            }
            let mut resize = MSG::default();
            if PeekMessageW(&mut resize, h.hud, GROW_HUD, GROW_HUD, PM_REMOVE) != 0 {
                let old = bounds(h.hud);
                DispatchMessageW(&resize);
                if old.top != bounds(h.hud).top {
                    growths += 1;
                }
                InvalidateRect(h.hud, null(), 0);
                SendMessageW(h.hud, WM_PAINT, 0, 0);
            }
            trace.painted(paint.elapsed().as_micros() as u64);
            let r = bounds(h.hud);
            height = height.max(r.bottom - r.top);
            if with(|a| a.required_height) > r.bottom - r.top + 1 {
                short += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let error = with(|a| a.problem.clone());
    ensure!(error.is_empty(), "{error}");
    ensure!(
        with(|a| !a.paint_error && a.rows().iter().all(|p| p.complete)),
        "回环字幕绘制失败或译文未完成"
    );
    let mut report = trace.report(video)?;
    report["model"] = serde_json::json!(crate::models::name(&crate::models::preferred()));
    report["presentation"] = with(|a| a.presentation.report());
    report["article"] = article.into();
    report["split"] = with(|a| a.cfg.split_bilingual).into();
    report["context"] = std::env::var_os("WHICC_TEST_CONTEXT").is_some().into();
    report["window"] = serde_json::json!({"growths":growths,"max_height_px":height,"preferred_height_misses":short,"scale":scale_for(h.hud)});
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slider_and_font_extremes() {
        for op in 10..=100 {
            assert_eq!(panel::opacity_at(733. + panel::opacity_dx(op)), op);
        }
        for font in [14, 23, 72] {
            for mode in [Mode::Both, Mode::Translated, Mode::Original] {
                let s = Settings {
                    font,
                    mode,
                    centered: true,
                    ..Default::default()
                };
                let size = constrain(
                    RECT {
                        left: 0,
                        right: 1920,
                        top: 0,
                        bottom: 1080,
                    },
                    1.,
                    &s,
                    None,
                );
                assert_eq!(size.3, default_height(&s));
            }
        }
    }
    #[test]
    fn restore_with_new_scale_and_disconnected_display() {
        let s = Settings::default();
        let work = RECT {
            left: -1440,
            top: -200,
            right: 0,
            bottom: 700,
        };
        assert_eq!(constrain(work, 1., &s, None), (-1200, 410, 960, 210));
        let p = Placement {
            x: 2300,
            bottom: -600,
            width: 720,
            manual_height: Some(250),
        };
        assert_eq!(constrain(work, 1.5, &s, Some(p)), (-1080, -200, 1080, 375));
    }
}
