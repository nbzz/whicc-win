use crate::i18n::{self, tr};
use crate::{captions::Mode, paint::*, Backend, Settings};
use windows::core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    None,
    Tab(usize),
    Min,
    Max,
    CloseSettings,
    Exit,
    Show,
    Hide,
    MinHud,
    Toggle,
    Pause,
    Pin,
    Follow,
    AutoShow,
    Demo,
    Clear,
    Live,
    ResetHud,
    Swap,
    Layout(bool),
    SplitBilingual(bool),
    Article,
    Context,
    BrowseTerms,
    ClearTerms,
    RetryMt,
    CopyMt,
    Credentials,
    SaveKey,
    BrowseEngine,
    DefaultEngine,
    Reveal(bool),
    OpenLink(&'static str),
    EditApi(i32),
    ResetApi,
    RefreshApi,
    DeleteApi,
    ApplyApi,
    TestApi,
    Content(Mode),
    Choose(Field),
    BrowseAsr,
    BrowseMt,
    DefaultAsr,
    DefaultMt,
    Slider,
    CycleContent,
    CycleLayout,
    Swatch(Field, usize),
    Pick(usize),
    AppUnavailable,
    Cancel,
    Page(isize),
    ResetStyle,
}
use Action::*;
impl Action {
    pub fn is_button(self) -> bool {
        matches!(
            self,
            CopyMt
                | Exit
                | Page(_)
                | Cancel
                | Credentials
                | SaveKey
                | BrowseEngine
                | DefaultEngine
                | Reveal(_)
                | OpenLink(_)
                | Show
                | Pause
                | Demo
                | Toggle
                | ResetStyle
                | BrowseAsr
                | DefaultAsr
                | ResetApi
                | RefreshApi
                | DeleteApi
                | TestApi
                | ApplyApi
                | BrowseMt
                | DefaultMt
                | BrowseTerms
                | ClearTerms
                | RetryMt
                | Clear
                | ResetHud
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    UiLanguage,
    Audio,
    Source,
    Target,
    Family,
    Size,
    Weight,
    Shadow,
    SourceColor,
    TargetColor,
    Device,
    Response,
    Service,
    Position,
    Weights,
}
use Field::*;

pub const NAV: [&str; 8] = [
    "nav.live",
    "nav.audio",
    "nav.asr",
    "nav.mt",
    "nav.style",
    "nav.keys",
    "nav.general",
    "nav.about",
];
const ICONS: [&str; 8] = [
    "\u{e01c}", "\u{e050}", "\u{e029}", "\u{e8e2}", "\u{e23c}", "\u{e312}", "\u{e8b8}", "\u{e88e}",
];
use crate::locales::{source_name, swapped, target_label};
pub const COLORS: [u32; 10] = [
    WHITE, 0xffe5a3, 0x8ccbff, 0x98efca, 0xffb9d4, 0xc7b6ff, 0xffaf85, 0xcdd5df, 0x80f5ff, 0xff928e,
];
const COLOR_NAMES: [&str; 10] = [
    "color.white",
    "color.gold",
    "color.blue",
    "color.mint",
    "color.pink",
    "color.purple",
    "color.orange",
    "color.grey",
    "color.cyan",
    "color.coral",
];
pub const FONT_WEIGHTS: [(u16, &str); 7] = [
    (300, "weight.light"),
    (400, "weight.regular"),
    (500, "weight.medium"),
    (600, "weight.semi"),
    (700, "weight.bold"),
    (800, "weight.extra"),
    (900, "weight.black"),
];
pub const SHADOWS: [(crate::TextShadow, &str); 4] = [
    (crate::TextShadow::Off, "shadow.off"),
    (crate::TextShadow::Light, "shadow.light"),
    (crate::TextShadow::Medium, "shadow.medium"),
    (crate::TextShadow::Strong, "shadow.strong"),
];
pub const SIZES: [u32; 18] = [
    14, 16, 18, 20, 22, 23, 24, 26, 28, 30, 32, 36, 40, 42, 48, 54, 60, 72,
];
fn target_name(s: &Settings) -> &str {
    target_label(&s.target)
}
pub fn opacity_dx(opacity: u32) -> f32 {
    (opacity.clamp(10, 100) - 10) as f32 * 242. / 90.
}
pub fn opacity_at(x: f32) -> u32 {
    (10. + (x - 733.) * 90. / 242.).round().clamp(10., 100.) as u32
}
pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Original => tr("mode.original"),
        Mode::Translated => tr("mode.translated"),
        Mode::Both => tr("mode.both"),
    }
}
fn layout_name(center: bool) -> &'static str {
    if center {
        tr("layout.center")
    } else {
        tr("layout.flow")
    }
}
pub fn audio_name(mic: bool) -> &'static str {
    if mic {
        tr("audio.input")
    } else {
        tr("audio.output")
    }
}
pub fn position(pin: bool) -> &'static str {
    if pin {
        tr("window.top")
    } else {
        tr("window.normal")
    }
}
fn asr_name() -> &'static str {
    if std::env::var_os("WHICC_ASR_WORKER").is_some() {
        tr("asr.external")
    } else {
        "Nemotron 3.5 ASR"
    }
}
pub fn response(fast: bool) -> &'static str {
    if fast {
        tr("asr.fast")
    } else {
        tr("asr.balanced")
    }
}
pub fn device(cpu: bool) -> &'static str {
    if cpu {
        "CPU"
    } else {
        "NVIDIA CUDA"
    }
}
pub fn service(b: Backend) -> &'static str {
    b.name()
}

#[derive(Default)]
pub struct Status {
    pub feedback: bool,
    pub feedback_right: bool,
    pub scroll: usize,
    pub tab: usize,
    pub hot: Action,
    pub copy_progress: Option<u8>,
    pub copied: bool,
    pub pressed: Action,
    pub edit_id: i32,
    pub has_key: bool,
    pub visible: bool,
    pub active: bool,
    pub ready: bool,
    pub paused: bool,
    pub demo: bool,
    pub seconds: u64,
    pub level: u32,
    pub waiting: usize,
    pub has_mt: bool,
    pub failed: String,
    pub mt_error: String,
    pub draft: Option<Backend>,
    pub api_status: String,
    pub api_failed: bool,
    pub history: usize,
    pub maximized: bool,
}
const LINE: u32 = 0xd6e1ef;
const GREEN: u32 = 0x11845c;
const ORANGE: u32 = 0xb45b00;
const RED: u32 = 0xba2519;
pub type Hits = Vec<(Action, [f32; 4])>;
pub fn hit(hits: &Hits, x: f32, y: f32) -> Action {
    hits.iter()
        .rev()
        .find(|(_, [a, b, w, h])| x >= *a && x < a + w && y >= *b && y < b + h)
        .map(|t| t.0)
        .unwrap_or_default()
}
pub const BAR_WIDTH: f32 = 341.;
pub const FEEDBACK_WIDTH: f32 = 202.;
pub fn feedback_label(s: &Settings) -> String {
    let layout = if s.reading_article() {
        tr("layout.article")
    } else if s.centered {
        tr("layout.center")
    } else {
        tr("layout.left")
    };
    format!("{}  ·  {}", mode_name(s.mode), layout)
}
pub const HISTORY_WIDTH: f32 = 116.;
pub fn bar_width(history: bool) -> f32 {
    BAR_WIDTH + if history { HISTORY_WIDTH } else { 0. }
}
pub fn next_toolbar_action(action: Action, s: &Settings) -> Action {
    match action {
        CycleContent => Content(match s.mode {
            Mode::Both => Mode::Translated,
            Mode::Translated => Mode::Original,
            Mode::Original => Mode::Both,
        }),
        CycleLayout if s.reading_article() => Layout(false),
        CycleLayout if s.centered && s.mode == Mode::Translated => Article,
        CycleLayout => Layout(!s.centered),
        _ => action,
    }
}
pub fn toolbar_tip(a: Action, s: &Settings, active: bool, paused: bool) -> &'static str {
    tr(match next_toolbar_action(a, s) {
        Content(Mode::Both) => "tip.both",
        Content(Mode::Original) => "tip.original",
        Content(Mode::Translated) => "tip.translated",
        Layout(false) => "tip.left",
        Layout(true) => "tip.center",
        Article => "tip.article",
        Pause if !active => "tip.start",
        Pause if paused => "tip.resume",
        Pause => "tip.pause",
        Pin if s.pinned => "tip.unpin",
        Pin => "tip.pin",
        Tab(0) => "tip.settings",
        MinHud => "tip.min",
        Hide if active && !paused => "tip.hide",
        Hide => "btn.hide",
        Live => "tip.live",
        _ => return "",
    })
}
pub fn toolbar(c: &Canvas, s: &Settings, v: &Status, hits: &mut Hits) -> Result<()> {
    let buttons = bar_width(v.scroll > 0);
    let space = if v.feedback { FEEDBACK_WIDTH } else { 0. };
    let prefix = if v.feedback_right { 0. } else { space };
    let width = buttons + space;
    let extra = buttons + prefix - BAR_WIDTH;
    c.rect(0., 0., width, 48., 10., 0x525762)?;
    c.rect(1., 1., width - 2., 46., 9., 0x25272c)?;
    if v.feedback {
        let left = if v.feedback_right { buttons } else { 0. };
        let failed = !v.mt_error.is_empty() && s.mode != Mode::Original;
        let label = if failed {
            tr("error.mt_stop").to_owned()
        } else {
            feedback_label(s)
        };
        c.label(
            &label,
            14.,
            [left + 4., 0., space - 8., 48.],
            if failed { 0xffb98a } else { 0xa6d9ff },
            false,
            true,
        )?;
        c.rect(
            if v.feedback_right { buttons } else { prefix },
            13.,
            1.,
            22.,
            0.,
            0x545960,
        )?;
    }
    if v.scroll > 0 {
        let rect = [prefix + 6., 5., 112., 38.];
        hits.push((Live, rect));
        c.rect(
            prefix + 6.,
            5.,
            112.,
            38.,
            6.,
            if v.hot == Live { 0x365370 } else { 0x2e3e50 },
        )?;
        c.label(
            &if s.reading_article() {
                tr("hud.live").into()
            } else {
                format!("{} · {}", tr("hud.live"), v.scroll)
            },
            14.,
            rect,
            0xa6d9ff,
            false,
            true,
        )?;
    }
    // Material Icons: forum, chat, language. Show the current state.
    let content = match s.mode {
        Mode::Both => "\u{e0bf}",
        Mode::Original => "\u{e0b7}",
        Mode::Translated => "\u{e894}",
    };
    let layout = if s.reading_article() {
        "\u{e235}"
    } else if s.centered {
        "\u{e234}"
    } else {
        "\u{e236}"
    };
    let buttons = [
        (CycleContent, content, 21.),
        (CycleLayout, layout, 22.),
        (
            Pause,
            if v.paused || !v.active {
                "\u{e037}"
            } else {
                "\u{e034}"
            },
            21.,
        ),
        (Pin, "\u{f08d}", 15.),
        (Tab(0), "\u{e8b8}", 21.),
        (MinHud, "\u{e15b}", 21.),
        (Hide, "\u{e5cd}", 21.),
    ];
    for (i, (a, icon, size)) in buttons.into_iter().enumerate() {
        let x = extra + 6. + 47. * i as f32;
        let rect = [x, 5., 46., 38.];
        hits.push((a, rect));
        if v.hot == a {
            c.rect(
                x,
                5.,
                46.,
                38.,
                6.,
                if a == Hide { 0xb43424 } else { 0x474c53 },
            )?;
        }
        let pin = a == Pin && s.pinned;
        c.icon(icon, size, rect, if pin { 0x8ccbff } else { WHITE })?;
        if pin {
            c.rect(x + 16., 39., 14., 2., 1., 0x8ccbff)?;
        }
    }
    c.rect(241. + extra, 13., 1., 22., 0., 0x545960)
}

struct Form<'a> {
    c: &'a Canvas,
    s: &'a Settings,
    v: &'a Status,
    hits: &'a mut Hits,
}
#[cfg(test)]
pub fn panel(c: &Canvas, s: &Settings, v: &Status, hits: &mut Hits, w: f32, h: f32) -> Result<()> {
    settings_page(c, s, v, hits, w, h, Option::None)
}
pub fn settings_page(
    c: &Canvas,
    s: &Settings,
    v: &Status,
    hits: &mut Hits,
    w: f32,
    h: f32,
    picker: Option<&crate::picker::Picker>,
) -> Result<()> {
    let mut f = Form { c, s, v, hits };
    c.rect(0., 0., w, h, 0., 0xf4f6f9)?;
    c.rect(0., 48., 220., h - 48., 0., 0xecf1f7)?;
    c.write("Inter", "whicc", 13., [46., 0., 90., 45.], INK, true, false)?;
    for (i, (a, t)) in [
        (Min, "\u{e15b}"),
        (Max, if v.maximized { "\u{e3e0}" } else { "\u{e3c6}" }),
        (CloseSettings, "\u{e5cd}"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = w - 138. + i as f32 * 46.;
        let rect = [x, 0., 46., 46.];
        f.hits.push((a, rect));
        if v.hot == a {
            c.rect(
                x,
                0.,
                46.,
                46.,
                0.,
                if a == CloseSettings { RED } else { 0xdce4ef },
            )?;
        }
        c.icon(
            t,
            16.,
            rect,
            if v.hot == CloseSettings && a == CloseSettings {
                WHITE
            } else {
                INK
            },
        )?;
    }
    for (i, y) in [69., 137., 183., 229., 275., 321., 387., 433.]
        .into_iter()
        .enumerate()
    {
        let a = Tab(i);
        f.hits.push((a, [12., y, 196., 41.]));
        if v.tab == i || v.hot == a {
            c.rect(
                12.,
                y,
                196.,
                41.,
                6.,
                if v.tab == i { 0xdae5f1 } else { 0xe2eaf3 },
            )?;
        }
        if v.tab == i {
            c.rect(12., y + 11., 3., 19., 1.5, ACCENT)?;
        }
        c.icon(ICONS[i], 19., [22., y, 28., 41.], INK)?;
        c.label(tr(NAV[i]), 14., [57., y, 149., 41.], INK, v.tab == i, false)?;
    }
    for y in [123., 376.] {
        c.rect(22., y, 176., 1., 0., LINE)?;
    }
    let (txt, rgb) = if !v.failed.is_empty() {
        (tr("status.error"), RED)
    } else if !v.active {
        (tr("status.idle"), MUTED)
    } else if v.paused {
        (tr("status.paused"), ORANGE)
    } else if !v.ready {
        (tr("status.loading"), ACCENT)
    } else if v.demo {
        (tr("status.demo"), GREEN)
    } else {
        (tr("status.live"), GREEN)
    };
    f.button(Exit, tr("btn.exit"), 16., h - 116., 188., false)?;
    c.rect(22., h - 52., 8., 8., 4., rgb)?;
    c.label(txt, 14., [40., h - 67., 80., 38.], rgb, true, false)?;
    let t = v.seconds;
    c.write(
        "Inter",
        &format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60),
        13.,
        [122., h - 67., 92., 38.],
        MUTED,
        false,
        false,
    )?;
    if let Some(p) = picker {
        return p.draw(c, f.hits, v);
    }
    c.label(
        tr(NAV[v.tab]),
        25.,
        [248., 55., 550., 46.],
        INK,
        true,
        false,
    )?;
    match v.tab {
        0 => f.home(),
        4 => f.appearance(),
        _ => f.details(),
    }
}

impl Form<'_> {
    fn box_at(&self, [x, y, w, h]: [f32; 4], r: f32, edge: u32, bg: u32) -> Result<()> {
        self.c.rect(x, y, w, h, r, edge)?;
        self.c.rect(x + 1., y + 1., w - 2., h - 2., r - 1., bg)
    }
    fn card(&self, y: f32, h: f32, hot: bool) -> Result<()> {
        self.box_at(
            [248., y, 756., h],
            7.,
            LINE,
            if hot { 0xf9fbff } else { WHITE },
        )
    }
    fn button(&mut self, a: Action, t: &str, x: f32, y: f32, w: f32, primary: bool) -> Result<()> {
        debug_assert!(a.is_button());
        let b = [x, y, w, 36.];
        self.hits.push((a, b));
        draw_button(self.c, self.v, a, t, b, primary, true)
    }
}
pub fn field_frame(c: &Canvas, [x, y, w, h]: [f32; 4], focused: bool, hot: bool) -> Result<()> {
    c.rect(
        x,
        y,
        w,
        h,
        5.,
        if focused {
            ACCENT
        } else if hot {
            0x95abc4
        } else {
            0xcbd8ea
        },
    )?;
    c.rect(x + 1., y + 1., w - 2., h - 2., 4., WHITE)?;
    if focused {
        c.rect(x + 3., y + h - 2., w - 6., 2., 1., ACCENT)?;
    }
    Ok(())
}
pub fn draw_button(
    c: &Canvas,
    v: &Status,
    a: Action,
    t: &str,
    b: [f32; 4],
    primary: bool,
    enabled: bool,
) -> Result<()> {
    let hot = enabled && v.hot == a;
    let [x, y, w, h] = b;
    c.rect(x, y, w, h, 5., if primary { ACCENT } else { 0xcbd8ea })?;
    c.rect(
        x + 1.,
        y + 1.,
        w - 2.,
        h - 2.,
        4.,
        match (primary, hot) {
            (true, true) if v.pressed == a => 0x115d9f,
            (false, true) if v.pressed == a => 0xdce8f6,
            (true, true) => 0x1975c6,
            (true, false) => ACCENT,
            (false, true) => 0xeef4fb,
            _ => WHITE,
        },
    )?;
    c.label(
        t,
        14.,
        b,
        if !enabled {
            0x9faaba
        } else if primary {
            WHITE
        } else {
            INK
        },
        false,
        true,
    )
}
impl Form<'_> {
    fn dropdown(&mut self, field: Field, t: &str, x: f32, y: f32, w: f32) -> Result<()> {
        let a = Choose(field);
        let r = [x, y, w, 36.];
        self.hits.push((a, r));
        field_frame(self.c, r, false, self.v.hot == a)?;
        let offset = if matches!(field, SourceColor | TargetColor) {
            self.box_at(
                [x + 12., y + 8., 20., 20.],
                4.,
                LINE,
                if field == SourceColor {
                    self.s.source_color
                } else {
                    self.s.color
                },
            )?;
            43.
        } else {
            12.
        };
        self.c.label(
            t,
            14.,
            [x + offset, y, w - offset - 32., 36.],
            INK,
            false,
            false,
        )?;
        self.c
            .icon("\u{e5cf}", 20., [x + w - 31., y, 28., 36.], INK)
    }
    fn input(&mut self) -> Result<()> {
        let c = self.c;
        self.card(119., 108., false)?;
        c.icon(ICONS[1], 20., [264., 131., 28., 38.], INK)?;
        c.label(
            tr("audio.source"),
            15.,
            [304., 131., 155., 38.],
            INK,
            false,
            false,
        )?;
        self.dropdown(
            Audio,
            if self.v.demo && self.v.active {
                tr("audio.demo")
            } else if let Some(process) = &self.s.process {
                &process.label
            } else {
                audio_name(self.s.mic)
            },
            686.,
            133.,
            298.,
        )?;
        c.label(
            tr("audio.level"),
            13.,
            [304., 181., 76., 30.],
            MUTED,
            false,
            false,
        )?;
        c.rect(379., 194., 600., 5., 2., 0xdae4ee)?;
        if self.v.level > 0 {
            c.rect(
                379.,
                194.,
                6. * self.v.level.min(100) as f32,
                5.,
                2.,
                0x158572,
            )?;
        }
        Ok(())
    }
    fn home(&mut self) -> Result<()> {
        self.input()?;
        let (s, v, c) = (self.s, self.v, self.c);
        c.label(
            tr("home.source"),
            15.,
            [248., 250., 200., 30.],
            INK,
            false,
            false,
        )?;
        c.label(
            tr("home.target"),
            15.,
            [659., 250., 200., 30.],
            INK,
            false,
            false,
        )?;
        if v.active && !v.demo {
            c.label(
                tr("home.restart"),
                13.,
                [365., 250., 228., 30.],
                MUTED,
                false,
                true,
            )?;
        }
        self.dropdown(Source, source_name(s), 248., 286., 345.)?;
        self.dropdown(Target, target_name(s), 659., 286., 345.)?;
        let can_swap = swapped(s).is_some();
        if can_swap {
            self.hits.push((Swap, [603., 284., 46., 40.]));
        } else {
            c.label(
                tr("home.no_swap"),
                13.,
                [774., 250., 230., 30.],
                MUTED,
                false,
                true,
            )?;
        }
        c.icon(
            "\u{e8d4}",
            20.,
            [603., 284., 46., 40.],
            if !can_swap {
                0xa4b0bf
            } else if v.hot == Swap {
                ACCENT
            } else {
                INK
            },
        )?;
        c.label(
            tr("home.services"),
            16.,
            [248., 349., 212., 36.],
            INK,
            true,
            false,
        )?;
        let (asr, asr_color) = if !v.failed.is_empty() {
            (tr("status.failed"), RED)
        } else if !v.active {
            (tr("status.stopped"), MUTED)
        } else if v.paused {
            (tr("status.paused"), ORANGE)
        } else if v.ready {
            (tr("status.listening"), GREEN)
        } else {
            (tr("status.loading"), ACCENT)
        };
        let pending = i18n::count("status.pending", v.waiting);
        let (mt, mt_color) = if s.mode == Mode::Original {
            (tr("status.off"), MUTED)
        } else if !v.mt_error.is_empty() {
            (tr("status.unavailable"), RED)
        } else if !v.active {
            (tr("status.stopped"), MUTED)
        } else if v.waiting > 0 {
            (pending.as_str(), ORANGE)
        } else if v.has_mt {
            (tr("status.connected"), GREEN)
        } else {
            (tr("status.waiting"), MUTED)
        };
        for (i, y, name, t, rgb) in [
            (
                2,
                392.,
                format!("{}   ·   {}", asr_name(), device(s.cpu)),
                asr,
                asr_color,
            ),
            (
                3,
                478.,
                if s.backend.api() {
                    let p = s.backend.profile(s);
                    format!(
                        "{}   ·   {}",
                        s.backend.name(),
                        if p.model.is_empty() || s.backend.deepl() || s.backend == Backend::Custom {
                            p.base
                        } else {
                            p.model
                        }
                    )
                } else {
                    format!("llama.cpp   ·   {}", crate::models::name(&s.mt_file()))
                },
                mt,
                mt_color,
            ),
        ] {
            self.card(y, 82., v.hot == Tab(i))?;
            self.hits.push((Tab(i), [248., y, 756., 82.]));
            c.icon(ICONS[i], 20., [264., y, 28., 82.], INK)?;
            c.label(
                tr(NAV[i]),
                15.,
                [305., y + 13., 300., 29.],
                INK,
                true,
                false,
            )?;
            c.label(&name, 13., [305., y + 42., 495., 26.], MUTED, false, false)?;
            c.rect(822., y + 37., 8., 8., 4., rgb)?;
            c.label(t, 14., [841., y, 118., 82.], rgb, false, false)?;
            c.icon("\u{e5cc}", 20., [963., y, 26., 82.], MUTED)?;
        }
        self.card(583., 72., v.hot == Tab(4))?;
        self.hits.push((Tab(4), [248., 583., 756., 72.]));
        c.icon(ICONS[0], 20., [264., 583., 28., 72.], INK)?;
        c.label(tr(NAV[4]), 15., [305., 583., 180., 72.], INK, false, false)?;
        c.label(
            &format!(
                "{}   ·   {}",
                if s.reading_article() {
                    tr("layout.article")
                } else {
                    layout_name(s.centered)
                },
                mode_name(s.mode)
            ),
            14.,
            [625., 583., 336., 72.],
            MUTED,
            false,
            true,
        )?;
        c.icon("\u{e5cc}", 20., [963., 583., 26., 72.], MUTED)?;
        let err = if v.failed.is_empty() {
            &v.mt_error
        } else {
            &v.failed
        };
        c.label(err, 13., [249., 660., 753., 30.], RED, false, false)?;
        c.rect(248., 693., 756., 1., 0., LINE)?;
        self.button(
            Show,
            if v.visible {
                tr("btn.hide")
            } else {
                tr("btn.show")
            },
            248.,
            716.,
            155.,
            false,
        )?;
        if v.active {
            self.button(
                Pause,
                if v.paused {
                    tr("btn.resume")
                } else {
                    tr("btn.pause")
                },
                746.,
                716.,
                122.,
                false,
            )?;
        } else {
            self.button(Demo, tr("btn.play"), 746., 716., 122., false)?;
        }
        self.button(
            Toggle,
            if v.active {
                tr("btn.stop")
            } else {
                tr("btn.start")
            },
            882.,
            716.,
            122.,
            true,
        )
    }

    fn row(&self, y: f32, t: &str) -> Result<()> {
        self.card(y, 61., false)?;
        self.c
            .label(t, 15., [266., y, 370., 61.], INK, false, false)
    }
    fn radio(&mut self, x: f32, y: f32, a: Action, t: &str, checked: bool) -> Result<()> {
        self.hits.push((a, [x - 5., y, 123., 61.]));
        let c = self.c;
        c.rect(
            x,
            y + 21.,
            18.,
            18.,
            9.,
            if checked || self.v.hot == a {
                ACCENT
            } else {
                MUTED
            },
        )?;
        let i = if checked { 5. } else { 1. };
        c.rect(
            x + i,
            y + 21. + i,
            18. - 2. * i,
            18. - 2. * i,
            9. - i,
            WHITE,
        )?;
        c.label(t, 14., [x + 27., y, 100., 61.], INK, false, false)
    }
    fn switch(&mut self, y: f32, a: Action, on: bool) -> Result<()> {
        self.hits.push((a, [890., y, 105., 61.]));
        self.c.label(
            if on {
                tr("switch.on")
            } else {
                tr("switch.off")
            },
            14.,
            [897., y, 43., 61.],
            INK,
            false,
            false,
        )?;
        self.c.rect(
            942.,
            y + 19.,
            44.,
            22.,
            11.,
            if self.v.hot == a {
                if on {
                    0x1975c6
                } else {
                    MUTED
                }
            } else if on {
                ACCENT
            } else {
                0x828895
            },
        )?;
        self.c
            .rect(if on { 967. } else { 945. }, y + 22., 16., 16., 8., WHITE)
    }
    fn palette(&mut self, field: Field, y: f32, value: u32) -> Result<()> {
        let mut name = Option::None;
        for (i, rgb) in COLORS.into_iter().enumerate() {
            let x = 419. + i as f32 * 36.;
            let a = Swatch(field, i);
            self.hits.push((a, [x - 3., y + 10., 36., 41.]));
            let active = value == rgb;
            if active {
                name = Some(tr(COLOR_NAMES[i]));
            }
            if active || self.v.hot == a {
                self.c.rect(
                    x - 1.,
                    y + 14.,
                    32.,
                    32.,
                    16.,
                    if active { ACCENT } else { MUTED },
                )?;
                self.c.rect(x + 1., y + 16., 28., 28., 14., WHITE)?;
            }
            self.box_at([x + 3., y + 18., 24., 24.], 12., 0xb9c6d8, rgb)?;
            if active {
                self.c
                    .icon("\u{e5ca}", 16., [x + 3., y + 18., 24., 24.], INK)?;
            }
        }
        let text = if let Some(name) = name {
            tr("color.more").replace("{name}", name)
        } else {
            format!("{}  #{value:06X}", tr("color.custom"))
        };
        self.dropdown(field, &text, 792., y + 12., 194.)
    }
    fn appearance(&mut self) -> Result<()> {
        let (s, c) = (self.s, self.c);
        self.button(ResetStyle, tr("style.reset"), 853., 61., 151., false)?;
        let both = s.mode == Mode::Both;
        let preview_color = {
            let mix = |shift: u32| {
                let fg = (PAPER >> shift) & 255;
                let bg = (0x35465a_u32 >> shift) & 255;
                ((fg * s.opacity + bg * (100 - s.opacity)) / 100) << shift
            };
            mix(16) | mix(8) | mix(0)
        };
        c.rect(248., 114., 756., 107., 9., preview_color)?;
        let limit = if both {
            28.
        } else if s.reading_article() {
            34.
        } else {
            38.
        };
        let font = (s.font as f32).min(limit);
        if font < s.font as f32 {
            c.label(
                tr("style.scale"),
                13.,
                [702., 63., 137., 42.],
                MUTED,
                false,
                true,
            )?;
        }
        if s.mode != Mode::Translated {
            c.subtitle_sample(
                s,
                i18n::source_sample(),
                font,
                [274., if both { 128. } else { 148. }, 704., 40.],
                s.source_color,
            )?;
        }
        if s.mode != Mode::Original {
            c.subtitle_sample(
                s,
                if s.reading_article() {
                    tr("style.paragraph")
                } else {
                    tr("style.sample")
                },
                font,
                [274., if both { 166. } else { 148. }, 704., 40.],
                s.color,
            )?;
        }
        for (i, t) in [
            tr("style.layout"),
            tr("style.content"),
            tr("style.window"),
            tr("style.font"),
            tr("style.original"),
            tr("style.translated"),
            tr("style.opacity"),
            tr("style.follow"),
        ]
        .iter()
        .enumerate()
        {
            self.row(240. + 65. * i as f32, t)?;
        }
        if both {
            for (x, split, key) in [(416., false, "layout.pairs"), (546., true, "layout.split")] {
                self.radio(
                    x,
                    240.,
                    SplitBilingual(split),
                    tr(key),
                    s.split_bilingual == split,
                )?;
            }
            c.rect(692., 256., 1., 29., 0., 0xd5dfeb)?;
        }
        if s.mode == Mode::Translated {
            self.radio(
                602.,
                240.,
                Article,
                tr("layout.article"),
                s.reading_article(),
            )?;
        }
        for center in [false, true] {
            self.radio(
                if center { 854. } else { 728. },
                240.,
                Layout(center),
                layout_name(center),
                !s.reading_article() && s.centered == center,
            )?;
        }
        for (i, m) in [Mode::Original, Mode::Translated, Mode::Both]
            .into_iter()
            .enumerate()
        {
            self.radio(
                602. + 126. * i as f32,
                305.,
                Content(m),
                mode_name(m),
                s.mode == m,
            )?;
        }
        self.dropdown(Position, position(s.pinned), 796., 382., 190.)?;
        self.dropdown(Family, &s.family, 334., 447., 178.)?;
        self.dropdown(Size, &format!("{} px", s.font), 522., 447., 94.)?;
        c.label(
            tr("style.weight"),
            15.,
            [630., 435., 57., 61.],
            INK,
            false,
            false,
        )?;
        let weight = FONT_WEIGHTS
            .iter()
            .find(|p| p.0 == s.font_weight)
            .map_or("weight.regular", |p| p.1);
        self.dropdown(Weight, tr(weight), 688., 447., 113.)?;
        c.label(
            tr("style.shadow"),
            15.,
            [814., 435., 65., 61.],
            INK,
            false,
            false,
        )?;
        let shadow = SHADOWS
            .iter()
            .find(|p| p.0 == s.shadow)
            .map_or("shadow.off", |p| p.1);
        self.dropdown(Shadow, tr(shadow), 880., 447., 106.)?;
        self.palette(SourceColor, 500., s.source_color)?;
        self.palette(TargetColor, 565., s.color)?;
        c.label(
            &format!("{}%", s.opacity),
            15.,
            [674., 630., 54., 61.],
            INK,
            false,
            false,
        )?;
        self.hits.push((Slider, [721., 636., 275., 48.]));
        let dx = opacity_dx(s.opacity);
        c.rect(733., 658., 242., 4., 2., LINE)?;
        c.rect(733., 658., dx, 4., 2., ACCENT)?;
        self.box_at([723. + dx, 650., 20., 20.], 10., LINE, WHITE)?;
        c.rect(727. + dx, 654., 12., 12., 6., ACCENT)?;
        self.switch(695., Follow, s.follow_pause)
    }
    fn detail(&self, y: f32, title: &str, description: &str) -> Result<()> {
        self.card(y, 84., false)?;
        self.c
            .label(title, 15., [268., y + 10., 710., 29.], INK, true, false)?;
        self.c.label(
            description,
            14.,
            [268., y + 39., 710., 30.],
            MUTED,
            false,
            false,
        )
    }
    fn file_row(&mut self, engine: bool, y: f32) -> Result<()> {
        let s = self.s;
        let p = if engine {
            s.engine()
        } else {
            Some(s.mt_file())
        };
        self.card(y, 78., false)?;
        self.c.label(
            tr(if engine {
                "files.engine"
            } else {
                "files.weights"
            }),
            15.,
            [266., y + 7., 145., 26.],
            INK,
            true,
            false,
        )?;
        let path = p
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| tr("files.choose").into());
        let chars = path.chars().collect::<Vec<_>>();
        let short = if chars.len() > 46 {
            format!(
                "{}…{}",
                chars[..12].iter().collect::<String>(),
                chars[chars.len() - 31..].iter().collect::<String>()
            )
        } else {
            path
        };
        let meta = p
            .as_ref()
            .and_then(|p| p.metadata().ok())
            .filter(|m| m.is_file());
        let exists = meta.is_some();
        if let Some(meta) = meta {
            let bytes = meta.len() as f64;
            let size = if bytes < 1048576. {
                format!("{:.1} KiB", bytes / 1024.)
            } else if bytes >= 1073741824. {
                format!("{:.2} GiB", bytes / 1073741824.)
            } else {
                format!("{:.1} MiB", bytes / 1048576.)
            };
            let size = if p
                .as_ref()
                .is_some_and(|path| path.iter().any(|v| v.eq_ignore_ascii_case(".lmstudio")))
            {
                format!("LM Studio   ·   {size}")
            } else {
                size
            };
            self.c
                .label(&size, 13., [413., y + 7., 287., 26.], MUTED, false, false)?;
        }
        self.c.label(
            &short,
            13.,
            [266., y + 35., 427., 33.],
            if exists { MUTED } else { ORANGE },
            false,
            false,
        )?;
        if exists {
            self.button(
                Reveal(engine),
                tr("files.locate"),
                722.,
                y + 21.,
                124.,
                false,
            )?;
        }
        self.button(
            if engine { BrowseEngine } else { BrowseMt },
            tr("files.change"),
            852.,
            y + 21.,
            132.,
            false,
        )
    }
    fn details(&mut self) -> Result<()> {
        let (s, v, c) = (self.s, self.v, self.c);
        match v.tab {
            1 => {
                self.input()?;
                self.detail(245., tr("audio.system"), tr("audio.system_info"))?;
                self.detail(337., tr("audio.mic"), tr("audio.mic_info"))?;
                let info = if crate::sources::app_capture_supported() {
                    "audio.app_info"
                } else {
                    "error.app_unsupported"
                };
                self.detail(429., tr("audio.app"), tr(info))?;
                self.button(Demo, tr("audio.play"), 248., 537., 172., false)?;
            }
            2 => {
                self.detail(
                    119.,
                    asr_name(),
                    if std::env::var_os("WHICC_ASR_WORKER").is_some() {
                        tr("asr.configured")
                    } else if s.asr_file().is_file() {
                        tr("asr.found")
                    } else {
                        tr("asr.missing")
                    },
                )?;
                self.row(211., tr("asr.device"))?;
                self.dropdown(Device, device(s.cpu), 686., 223., 298.)?;
                self.row(280., tr("home.source"))?;
                self.dropdown(Source, source_name(s), 686., 292., 298.)?;
                if std::env::var_os("WHICC_ASR_WORKER").is_none() {
                    self.row(349., tr("asr.response"))?;
                    self.dropdown(Response, response(s.fast_asr), 686., 361., 298.)?;
                    c.label(
                        tr("asr.fast_info"),
                        13.,
                        [251., 412., 720., 36.],
                        MUTED,
                        false,
                        false,
                    )?;
                }
                if std::env::var_os("WHICC_ASR_WORKER").is_none() {
                    self.detail(
                        457.,
                        tr("asr.model"),
                        &s.asr_file()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                    )?;
                    self.button(BrowseAsr, tr("btn.gguf"), 248., 557., 168., false)?;
                    if s.asr_path.is_some() {
                        self.button(DefaultAsr, tr("btn.reset"), 428., 557., 120., false)?;
                    }
                }
                c.label(&v.failed, 14., [248., 614., 750., 32.], RED, false, false)?;
            }
            3 => {
                let b = v.draft.unwrap_or(s.backend);
                c.label(
                    &format!("{}  ·  {}", tr("api.current"), service(s.backend)),
                    14.,
                    [460., 55., 362., 46.],
                    if b == s.backend { MUTED } else { ORANGE },
                    false,
                    true,
                )?;
                self.button(Credentials, tr("files.vault"), 840., 61., 144., false)?;
                self.card(119., 61., false)?;
                c.label(
                    tr("nav.mt"),
                    15.,
                    [264., 119., 108., 61.],
                    INK,
                    false,
                    false,
                )?;
                self.dropdown(Service, service(b), 372., 131., 252.)?;
                c.label(
                    tr("home.target"),
                    15.,
                    [642., 119., 120., 61.],
                    INK,
                    false,
                    false,
                )?;
                self.dropdown(Target, target_name(s), 763., 131., 221.)?;
                if b.api() {
                    self.card(188., 215., false)?;
                    let gateway = b == Backend::Magpie;
                    for (id, y, label, enabled) in [
                        (211, 198., tr("api.base"), true),
                        (
                            if gateway { 219 } else { 213 },
                            240.,
                            tr(if gateway {
                                "api.magpie_model"
                            } else {
                                "api.model"
                            }),
                            !b.deepl() && b != Backend::Bilibili,
                        ),
                        (
                            215,
                            282.,
                            if gateway {
                                tr("api.gateway_short")
                            } else {
                                "API Key"
                            },
                            b.accepts_key(),
                        ),
                    ] {
                        c.label(label, 15., [266., y, 162., 36.], INK, false, false)?;
                        let rect = [432., y, 408., 36.];
                        if enabled {
                            self.hits.push((EditApi(id), rect));
                        }
                        field_frame(c, rect, v.edit_id == id, v.hot == EditApi(id))?;
                        if id == 219 {
                            self.hits.push((EditApi(0), [805., y, 35., 36.]));
                            c.icon("\u{e5cf}", 20., [809., y, 28., 36.], INK)?;
                        }
                    }
                    if b != Backend::Custom {
                        self.button(
                            ResetApi,
                            tr(if b == Backend::Magpie {
                                "api.detect"
                            } else {
                                "btn.reset"
                            }),
                            852.,
                            198.,
                            132.,
                            false,
                        )?;
                    }
                    if b == Backend::Magpie {
                        self.button(RefreshApi, tr("api.refresh"), 852., 240., 132., false)?;
                    }
                    if v.has_key && b.accepts_key() {
                        self.button(DeleteApi, tr("api.delete"), 852., 282., 132., false)?;
                    }
                    if b.accepts_key() {
                        self.button(SaveKey, tr("files.save_key"), 496., 411., 138., false)?;
                    }
                    self.button(TestApi, tr("api.test"), 644., 411., 154., false)?;
                    self.button(ApplyApi, tr("api.apply"), 808., 411., 176., true)?;
                    c.label(
                        &v.api_status,
                        13.,
                        [250., 451., 737., 26.],
                        if v.api_failed { RED } else { MUTED },
                        false,
                        false,
                    )?;
                } else {
                    self.row(190., tr("mt.model"))?;
                    self.dropdown(
                        Weights,
                        &crate::models::name(&s.mt_file()),
                        636.,
                        202.,
                        348.,
                    )?;
                    self.button(BrowseMt, tr("btn.gguf"), 248., 265., 168., false)?;
                    if s.mt_path.is_some() {
                        self.button(DefaultMt, tr("btn.reset"), 428., 265., 120., false)?;
                    }
                    c.label(
                        if s.mt_file().is_file() {
                            tr("mt.info")
                        } else {
                            tr("mt.missing")
                        },
                        13.,
                        [250., 310., 742., 28.],
                        MUTED,
                        false,
                        false,
                    )?;
                    self.file_row(true, 349.)?;
                }
                self.row(482., tr("mt.context"))?;
                self.switch(482., Context, s.context)?;
                if b.deepl() {
                    self.detail(551., tr("mt.glossary"), tr("api.deepl"))?;
                } else {
                    self.row(551., tr("mt.glossary"))?;
                    let term = s.glossaries.get(&s.target);
                    let filename = term
                        .and_then(|p| p.file_name())
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|| tr("mt.none").to_owned());
                    c.label(
                        &format!("{}   ·   {}", target_name(s), filename),
                        14.,
                        [367., 551., 331., 61.],
                        MUTED,
                        false,
                        false,
                    )?;
                    self.button(BrowseTerms, tr("mt.choose"), 714., 563., 134., false)?;
                    if term.is_some() {
                        self.button(ClearTerms, tr("btn.remove"), 860., 563., 124., false)?;
                    }
                    c.label(
                        tr("mt.glossary_info"),
                        13.,
                        [250., 623., 744., 29.],
                        MUTED,
                        false,
                        false,
                    )?;
                }
                if !v.mt_error.is_empty() {
                    c.label(&v.mt_error, 14., [248., 670., 738., 35.], RED, false, false)?;
                    self.button(RetryMt, tr("btn.retry"), 248., 718., 132., false)?;
                } else if v.active {
                    c.label(
                        tr("mt.restart"),
                        13.,
                        [250., 675., 734., 31.],
                        MUTED,
                        false,
                        false,
                    )?;
                }
            }
            5 => {
                self.detail(119., tr("keys.title"), tr("keys.info"))?;
                for (i, (name, key)) in [
                    (tr("keys.start"), "Ctrl + Enter"),
                    (tr("keys.pause"), "Space"),
                    (tr("keys.show"), "Ctrl + L"),
                    (tr("keys.style"), "Ctrl + ,"),
                    (tr("keys.history"), tr("keys.wheel")),
                    (tr("keys.latest"), "End"),
                    (tr("keys.page"), "Page Up、Page Down / Home"),
                    (tr("btn.hide"), "Esc"),
                    (tr("btn.exit"), "Ctrl + Q"),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 211. + i as f32 * 62.;
                    self.row(y, name)?;
                    c.label(key, 14., [758., y, 226., 61.], MUTED, false, true)?;
                }
            }
            6 => {
                self.row(119., tr("general.language"))?;
                self.dropdown(UiLanguage, &i18n::label(&s.ui_language), 666., 131., 318.)?;
                c.label(
                    tr("general.hint"),
                    13.,
                    [250., 183., 750., 32.],
                    MUTED,
                    false,
                    false,
                )?;
                self.row(232., tr("general.show"))?;
                self.switch(232., AutoShow, s.auto_show)?;
                self.row(301., &i18n::count("general.history", v.history))?;
                self.button(Clear, tr("general.clear"), 852., 313., 132., false)?;
                self.row(370., tr("general.reset"))?;
                self.button(ResetHud, tr("btn.reset"), 852., 382., 132., false)?;
                self.card(439., 80., false)?;
                c.label(
                    tr("general.storage"),
                    15.,
                    [266., 447., 320., 26.],
                    INK,
                    true,
                    false,
                )?;
                c.label(
                    tr("general.privacy"),
                    13.,
                    [266., 473., 560., 38.],
                    MUTED,
                    false,
                    false,
                )?;
                self.button(Credentials, tr("files.vault"), 840., 461., 144., false)?;
                self.file_row(true, 528.)?;
                self.file_row(false, 614.)?;
                if let Some(progress) = v.copy_progress {
                    c.label(
                        &format!("{}   {progress}%", tr("files.copying")),
                        14.,
                        [700., 705., 284., 36.],
                        ACCENT,
                        false,
                        true,
                    )?;
                } else if s.mt_file().is_file() {
                    self.button(CopyMt, tr("files.copy"), 799., 705., 185., false)?;
                    if v.copied {
                        c.label(
                            tr("files.copied"),
                            13.,
                            [572., 705., 222., 36.],
                            GREEN,
                            false,
                            true,
                        )?;
                    }
                }
                if s.engine_path.is_some() {
                    self.button(DefaultEngine, tr("files.auto"), 248., 705., 158., false)?;
                }
                if s.mt_path.is_some() {
                    self.button(DefaultMt, tr("files.default_mt"), 418., 705., 150., false)?;
                }
            }
            _ => {
                self.card(119., 84., false)?;
                let repo = env!("CARGO_PKG_REPOSITORY");
                for (x, width, title, text, url) in [
                    (268., 296., "about.project", repo, repo),
                    (
                        586.,
                        132.,
                        "about.author",
                        "Cyberteng",
                        "https://github.com/nbzz",
                    ),
                    (
                        744.,
                        240.,
                        "about.email",
                        "wiseteng@gmail.com",
                        "mailto:wiseteng@gmail.com",
                    ),
                ] {
                    c.label(tr(title), 15., [x, 129., width, 29.], INK, true, false)?;
                    let action = OpenLink(url);
                    self.hits.push((action, [x - 6., 158., width + 12., 34.]));
                    if v.hot == action || v.pressed == action {
                        c.rect(
                            x - 6.,
                            158.,
                            width + 12.,
                            34.,
                            5.,
                            if v.pressed == action {
                                0xd6e9fb
                            } else {
                                0xedf5fc
                            },
                        )?;
                    }
                    c.label(text, 14., [x, 158., width, 34.], ACCENT, false, false)?;
                }
                self.detail(
                    211.,
                    concat!("whicc   ·   Windows   ", env!("CARGO_PKG_VERSION")),
                    tr("about.summary"),
                )?;
                self.detail(303., tr("about.local"), tr("about.info"))?;
                self.detail(395.,tr("about.fonts"),"Rust · Win32 · DirectWrite · Noto Sans SC · Inter · Material Icons · Font Awesome")?;
                self.detail(487., tr("about.license"), "MIT + NO CLAUDE (MITNC-1.0)")?;
            }
        }
        if v.active && (1..=2).contains(&v.tab) {
            c.label(
                tr("asr.restart"),
                13.,
                [248., 701., 740., 36.],
                MUTED,
                false,
                false,
            )?;
        }
        Ok(())
    }
}
