use super::*;
use crate::captions::Pair;
use crate::paint::{Canvas, View};
use std::{collections::VecDeque, ptr::null_mut};
use windows_sys::Win32::Graphics::Gdi::*;

// Use the very same DirectWrite surface as WM_PAINT without opening a
// window or capturing the user's desktop.
fn image(
    canvas: &Canvas,
    name: &str,
    w: i32,
    h: i32,
    render: impl FnOnce(f32, f32) -> windows::core::Result<()>,
) -> Result<()> {
    surface(canvas, w, h, 1., Some(name), render).map(|_| ())
}

fn surface(
    canvas: &Canvas,
    w: i32,
    h: i32,
    scale: f32,
    name: Option<&str>,
    render: impl FnOnce(f32, f32) -> windows::core::Result<()>,
) -> Result<Vec<u8>> {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        ensure!(!dc.is_null());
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
        let mut ptr = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        ensure!(!bitmap.is_null() && !ptr.is_null());
        let old = SelectObject(dc, bitmap);
        let result = canvas.frame(dc, w, h, scale, render);
        if name.is_some() && w == 1036 {
            ui::logo(dc, 1.);
        }
        GdiFlush();
        let mut pixels =
            std::slice::from_raw_parts(ptr.cast::<u8>(), (w * h * 4) as usize).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        result?;
        ensure!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[1] > 120)
                .count()
                > 80,
            "no glyphs"
        );
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let alpha = pixel[3] as u16;
            for (c, bg) in pixel.iter_mut().zip([104u16, 54, 24]) {
                *c = (*c as u16 + bg * (255 - alpha) / 255).min(255) as u8;
            }
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let Some(name) = name else { return Ok(pixels) };
        fs::create_dir_all("target/previews")?;
        let file = fs::File::create(format!("target/previews/{name}.png"))?;
        let mut encoder = png::Encoder::new(file, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(Vec::new())
}

#[test]
fn api_configuration_in_all_languages() -> Result<()> {
    for tag in i18n::supported() {
        i18n::select(tag);
        let c = Canvas::new()?;
        for &backend in Backend::ALL.iter().filter(|b| b.api()) {
            let mut hits = vec![];
            let s = Settings {
                backend,
                ..Default::default()
            };
            let status = panel::Status {
                tab: 3,
                has_key: true,
                api_status: i18n::tr("api.sample").into(),
                ..Default::default()
            };
            let name = if backend == Backend::DeepSeek {
                format!("api_{tag}")
            } else {
                format!("api_{backend:?}_{tag}")
            };
            surface(
                &c,
                1036,
                786,
                1.,
                matches!(
                    backend,
                    Backend::DeepSeek | Backend::Bilibili | Backend::Magpie
                )
                .then_some(name.as_str()),
                |w, h| panel::panel(&c, &s, &status, &mut hits, w, h),
            )?;
            use panel::Action;
            assert_eq!(
                panel::hit(&hits, 910., 216.),
                if backend == Backend::Custom {
                    Action::None
                } else {
                    Action::ResetApi
                }
            );
            assert_eq!(
                panel::hit(&hits, 910., 258.),
                if backend == Backend::Magpie {
                    Action::RefreshApi
                } else {
                    Action::None
                }
            );
            assert_eq!(
                panel::hit(&hits, 910., 300.),
                if backend.accepts_key() {
                    Action::DeleteApi
                } else {
                    Action::None
                }
            );
            assert_eq!(panel::hit(&hits, 890., 430.), panel::Action::ApplyApi);
            assert_eq!(panel::hit(&hits, 710., 430.), panel::Action::TestApi);
            let overflow = c.overflow.take();
            assert!(overflow.is_empty(), "{tag} {backend:?} {overflow:?}");
        }
    }
    Ok(())
}
#[test]
fn localized_panels_fit() -> Result<()> {
    let mut overflow = Vec::new();
    for tag in i18n::supported() {
        i18n::select(tag);
        let c = Canvas::new()?;
        let cfg = Settings {
            ui_language: tag.into(),
            asr_path: Some("speech.gguf".into()),
            mt_path: Some("translation.gguf".into()),
            ..Default::default()
        };
        for tab in 0..8 {
            let mut hits = Vec::new();
            let status = panel::Status {
                tab,
                active: true,
                ready: true,
                has_mt: true,
                waiting: 12,
                ..Default::default()
            };
            let name = format!("ui_{tag}_{tab}");
            surface(
                &c,
                1036,
                786,
                1.,
                matches!(tab, 0 | 4 | 6 | 7).then_some(name.as_str()),
                |w, h| panel::panel(&c, &cfg, &status, &mut hits, w, h),
            )?;
            if tab == 6 {
                assert_eq!(
                    panel::hit(&hits, 900., 148.),
                    panel::Action::Choose(panel::Field::UiLanguage)
                );
            }
            if tab == 7 {
                for (x, url) in [
                    (350., "https://github.com/nbzz/whicc-win"),
                    (610., "https://github.com/nbzz"),
                    (810., "mailto:wiseteng@gmail.com"),
                ] {
                    let action = panel::hit(&hits, x, 175.);
                    assert_eq!(action, panel::Action::OpenLink(url));
                    assert!(action.is_button());
                }
            }
            for item in c.overflow.take() {
                overflow.push(format!("{tag} {tab}: {item}"));
            }
        }
    }
    assert!(overflow.is_empty(), "{}", overflow.join("\n"));
    Ok(())
}

#[test]
fn weight_and_shadow_change_glyphs_without_changing_other_controls() -> Result<()> {
    let c = Canvas::new()?;
    let mut s: Settings = serde_json::from_str(r#"{"font":26,"opacity":84}"#)?;
    assert_eq!((s.font_weight, s.shadow), (400, TextShadow::Off));
    let draw = |s: &Settings| {
        surface(&c, 1036, 786, 1., None, |w, h| {
            panel::panel(
                &c,
                s,
                &panel::Status {
                    tab: 4,
                    ..Default::default()
                },
                &mut vec![],
                w,
                h,
            )
        })
    };
    let base = draw(&s)?;
    // Check both bundled variable faces across the complete menu.
    let mut previous: Option<Vec<u8>> = None;
    for (weight, _) in panel::FONT_WEIGHTS {
        s.font_weight = weight;
        let img = draw(&s)?;
        if let Some(prev) = previous {
            for y in [128, 166] {
                let band = y * 1036 * 4..(y + 38) * 1036 * 4;
                assert!(
                    prev[band.clone()] != img[band],
                    "adjacent weights look identical at {weight}, y={y}"
                );
            }
        }
        previous = Some(img);
    }
    s.font_weight = 700;
    let bold = draw(&s)?;
    s.shadow = TextShadow::Strong;
    let shaded = draw(&s)?;
    for y in [128, 166] {
        let band = y * 1036 * 4..(y + 38) * 1036 * 4;
        assert!(
            base[band.clone()] != bold[band.clone()],
            "weight did not affect preview line at {y}"
        );
        assert!(
            bold[band.clone()] != shaded[band],
            "shadow did not affect preview line at {y}"
        );
    }
    assert!(base[..110 * 1036 * 4] == shaded[..110 * 1036 * 4]);
    let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&s)?)?;
    assert_eq!((saved.font_weight, saved.shadow), (700, TextShadow::Strong));
    image(&c, "appearance_styled", 1036, 786, |w, h| {
        panel::panel(
            &c,
            &saved,
            &panel::Status {
                tab: 4,
                ..Default::default()
            },
            &mut vec![],
            w,
            h,
        )
    })?;
    Ok(())
}
#[test]
fn live_text_effects_all_layouts() -> Result<()> {
    let c = Canvas::new()?;
    let rows = VecDeque::from([Pair {
        source: "The train leaves at nine.".into(),
        translated: "列车九点发车。".into(),
        committed: true,
        complete: true,
        ..Default::default()
    }]);
    for (mode, centered, article) in [
        (Mode::Both, false, false),
        (Mode::Original, true, false),
        (Mode::Translated, true, false),
        (Mode::Translated, false, true),
    ] {
        let mut cfg = Settings {
            mode,
            centered,
            article,
            font: 28,
            opacity: 35,
            ..Default::default()
        };
        let render = |cfg: &Settings| {
            surface(&c, 1040, 236, 1.25, None, |w, h| {
                let view = View {
                    protect_previous: false,
                    settings: cfg,
                    rows: &rows,
                    hint: "",
                    scroll: 0,
                    hovered: false,
                };
                if article {
                    c.article(w, h, &view, &article::compose(&rows))?;
                } else {
                    c.caption(w, h, &view)?;
                }
                Ok(())
            })
        };
        let regular = render(&cfg)?;
        cfg.font_weight = 700;
        let mut last = render(&cfg)?;
        assert!(
            regular != last,
            "unchanged live weight {mode:?} article={article}"
        );
        for shadow in [TextShadow::Light, TextShadow::Medium, TextShadow::Strong] {
            cfg.shadow = shadow;
            let result = render(&cfg)?;
            assert!(result != last, "unchanged shadow {shadow:?} for {mode:?}");
            last = result;
        }
    }
    Ok(())
}

#[test]
fn toolbar_tip_actions_are_localized() {
    use panel::Action::*;
    for tag in i18n::supported() {
        i18n::select(tag);
        let mut s = Settings::default();
        let tip = |s: &Settings, a, active, paused| panel::toolbar_tip(a, s, active, paused);
        for a in [
            CycleContent,
            CycleLayout,
            Pause,
            Pin,
            Tab(0),
            MinHud,
            Hide,
            Live,
        ] {
            assert!(!tip(&s, a, true, false).is_empty());
        }
        assert_eq!(
            tip(&s, CycleContent, true, false),
            i18n::tr("tip.translated")
        );
        assert_ne!(tip(&s, Pause, false, false), tip(&s, Pause, true, false));
        assert_ne!(tip(&s, Pause, true, true), tip(&s, Pause, true, false));
        let old = tip(&s, Pin, true, false);
        s.pinned = !s.pinned;
        assert_ne!(old, tip(&s, Pin, true, false));
        s.mode = Mode::Translated;
        s.centered = true;
        assert_eq!(tip(&s, CycleLayout, true, false), i18n::tr("tip.article"));
    }
}
#[test]
fn audio_capture_availability() -> Result<()> {
    use panel::{Action, Field, Status};
    use picker::Picker;
    let cfg = Settings::default();
    for tag in i18n::supported() {
        i18n::select(tag);
        let c = Canvas::new()?;
        let mut picker = Picker::with_app_capture(Field::Audio, &cfg, &c, false);
        assert!(picker.processes.is_empty());
        assert_eq!(picker.choice(Some(0)), Some("system"));
        assert_eq!(picker.choice(Some(1)), Some("mic"));
        assert_eq!(picker.choice(Some(2)), None);
        picker.step(100);
        assert_eq!(picker.choice(None), Some("mic"));
        picker.step(-1);
        assert_eq!(picker.choice(None), Some("system"));
        for hot in [Action::None, Action::AppUnavailable] {
            let mut hits = vec![];
            let status = Status {
                tab: 1,
                hot,
                ..Default::default()
            };
            let name = format!("audio_legacy_{tag}_{hot:?}");
            image(&c, &name, 1036, 786, |w, h| {
                panel::settings_page(&c, &cfg, &status, &mut hits, w, h, Some(&picker))
            })?;
            assert_eq!(panel::hit(&hits, 302., 342.), Action::AppUnavailable);
            assert_eq!(panel::hit(&hits, 302., 238.), Action::Pick(0));
            assert_eq!(panel::hit(&hits, 302., 290.), Action::Pick(1));
            assert!(c.overflow.take().is_empty(), "overflow {name}");
        }
        picker.filter(i18n::tr("audio.app"));
        assert_eq!(picker.choice(None), None);
        assert_eq!(
            i18n::diagnostic(i18n::error("error.app_unsupported")),
            i18n::tr("error.app_unsupported")
        );
    }
    let c = Canvas::new()?;
    let enabled = Picker::with_app_capture(Field::Audio, &cfg, &c, true);
    for (i, p) in enabled.processes.iter().enumerate() {
        assert_eq!(
            enabled.choice(Some(i + 2)),
            Some(p.pid.to_string().as_str())
        );
    }
    Ok(())
}

#[test]
fn toolbar_modes_fit() -> Result<()> {
    use panel::Action;
    for tag in i18n::supported() {
        i18n::select(tag);
        let c = Canvas::new()?;
        for mode in [Mode::Both, Mode::Translated, Mode::Original] {
            for (centered, article) in [(false, false), (true, false), (false, true)] {
                if article && mode != Mode::Translated {
                    continue;
                }
                let cfg = Settings {
                    mode,
                    centered,
                    article,
                    ..Default::default()
                };
                let name = format!("bar_{tag}_{mode:?}_{centered}_{article}");
                image(&c, &name, panel::BAR_WIDTH as i32, 48, |_, _| {
                    let mut hits = vec![];
                    panel::toolbar(
                        &c,
                        &cfg,
                        &panel::Status {
                            active: true,
                            ..Default::default()
                        },
                        &mut hits,
                    )?;
                    assert_eq!(panel::hit(&hits, 36., 24.), Action::CycleContent);
                    assert_eq!(panel::hit(&hits, 76., 24.), Action::CycleLayout);
                    assert_eq!(panel::hit(&hits, 311., 24.), Action::Hide);
                    Ok(())
                })?;
                assert!(c.overflow.take().is_empty(), "{name}");
                let prefix = panel::FEEDBACK_WIDTH;
                let offset = prefix + panel::HISTORY_WIDTH;
                let label = panel::feedback_label(&cfg);
                assert!(label.contains(panel::mode_name(mode)));
                assert!(label.contains(i18n::tr(if article {
                    "layout.article"
                } else if centered {
                    "layout.center"
                } else {
                    "layout.left"
                })));
                image(
                    &c,
                    &format!("{name}_feedback"),
                    (panel::BAR_WIDTH + offset) as i32,
                    48,
                    |_, _| {
                        let mut hits = vec![];
                        panel::toolbar(
                            &c,
                            &cfg,
                            &panel::Status {
                                feedback: true,
                                scroll: 2,
                                active: true,
                                ..Default::default()
                            },
                            &mut hits,
                        )?;
                        assert_eq!(panel::hit(&hits, prefix + 50., 24.), Action::Live);
                        assert_eq!(panel::hit(&hits, offset + 29., 24.), Action::CycleContent);
                        assert_eq!(panel::hit(&hits, offset + 76., 24.), Action::CycleLayout);
                        Ok(())
                    },
                )?;
                assert!(c.overflow.take().is_empty(), "{name} feedback");
                surface(
                    &c,
                    (panel::BAR_WIDTH + prefix) as i32,
                    48,
                    1.,
                    None,
                    |_, _| {
                        let mut hits = vec![];
                        panel::toolbar(
                            &c,
                            &cfg,
                            &panel::Status {
                                feedback: true,
                                feedback_right: true,
                                ..Default::default()
                            },
                            &mut hits,
                        )?;
                        assert_eq!(panel::hit(&hits, 29., 24.), Action::CycleContent);
                        assert_eq!(panel::hit(&hits, 76., 24.), Action::CycleLayout);
                        Ok(())
                    },
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn render_states() -> Result<()> {
    use panel::{Action, Status};
    let c = Canvas::new()?;
    let mut s = Settings {
        language: "en-US".into(),
        backend: Backend::Studio,
        ..Settings::default()
    };
    for (i, name) in [
        "home",
        "audio",
        "asr",
        "mt",
        "appearance",
        "keys",
        "general",
        "about",
    ]
    .iter()
    .enumerate()
    {
        let v = Status {
            tab: i,
            seconds: 138,
            active: true,
            ready: true,
            waiting: 2,
            level: 59,
            ..Default::default()
        };
        let mut hits = vec![];
        image(&c, name, 1036, 786, |w, h| {
            panel::panel(&c, &s, &v, &mut hits, w, h)
        })?;
        if i == 0 {
            assert_eq!(panel::hit(&hits, 931., 732.), Action::Toggle);
        }
        if i == 4 {
            assert_eq!(panel::hit(&hits, 870., 340.), Action::Content(Mode::Both));
        }
    }
    for (field, name) in [
        (panel::Field::Target, "languages"),
        (panel::Field::Family, "fonts"),
    ] {
        let p = picker::Picker::new(field, &s, &c);
        let mut hits = vec![];
        image(&c, name, 1036, 786, |w, h| {
            panel::settings_page(&c, &s, &Status::default(), &mut hits, w, h, Some(&p))
        })?;
        assert_eq!(panel::hit(&hits, 303., 237.), Action::Pick(0));
        assert!(!hits.iter().any(|(a, _)| *a == Action::Toggle));
    }
    image(&c, "start", 1036, 786, |w, h| {
        panel::panel(
            &c,
            &Settings::default(),
            &Status::default(),
            &mut vec![],
            w,
            h,
        )
    })?;
    image(&c, "translation", 1036, 786, |w, h| {
        let mut cfg = Settings {
            mt_path: Some(models::preferred()),
            ..Settings::default()
        };
        cfg.glossaries
            .insert("中文".into(), "terminology.zh.tsv".into());
        let mut hits = vec![];
        panel::panel(
            &c,
            &cfg,
            &Status {
                tab: 3,
                ..Default::default()
            },
            &mut hits,
            w,
            h,
        )?;
        assert_eq!(
            panel::hit(&hits, 750., 223.),
            Action::Choose(panel::Field::Weights)
        );
        assert_eq!(panel::hit(&hits, 951., 511.), Action::Context);
        assert_eq!(panel::hit(&hits, 734., 585.), Action::BrowseTerms);
        assert_eq!(panel::hit(&hits, 905., 581.), Action::ClearTerms);
        Ok(())
    })?;
    image(&c, "toolbar_modes", panel::BAR_WIDTH as i32, 48, |_, _| {
        let mut hits = vec![];
        panel::toolbar(
            &c,
            &s,
            &Status {
                hot: Action::CycleContent,
                ..Default::default()
            },
            &mut hits,
        )?;
        assert_eq!(panel::hit(&hits, 29., 24.), Action::CycleContent);
        assert_eq!(panel::hit(&hits, 76., 24.), Action::CycleLayout);
        Ok(())
    })?;
    image(&c, "toolbar", panel::BAR_WIDTH as i32, 48, |_, _| {
        panel::toolbar(
            &c,
            &s,
            &Status {
                active: true,
                hot: Action::Tab(0),
                ..Default::default()
            },
            &mut vec![],
        )
    })?;
    image(
        &c,
        "history_toolbar",
        panel::bar_width(true) as i32,
        48,
        |_, _| {
            let mut hits = vec![];
            panel::toolbar(
                &c,
                &s,
                &Status {
                    scroll: 12,
                    active: true,
                    hot: Action::Live,
                    ..Default::default()
                },
                &mut hits,
            )?;
            assert_eq!(panel::hit(&hits, 57., 22.), Action::Live);
            assert_eq!(panel::hit(&hits, 145., 22.), Action::CycleContent);
            assert_eq!(panel::hit(&hits, 192., 22.), Action::CycleLayout);
            assert_eq!(panel::hit(&hits, 239., 22.), Action::Pause);
            Ok(())
        },
    )?;
    s.font = 24;
    let mut rows = VecDeque::from([
        Pair {
            source: "The train is arriving.".into(),
            translated: "列车即将进站。".into(),
            ..Default::default()
        },
        Pair {
            source: "Welcome to Central Station. The next train leaves at nine from platform two."
                .into(),
            translated: "欢迎来到中央车站。下一班列车将于九点从二号站台发车。".into(),
            ..Default::default()
        },
        Pair {
            source: "Please stand behind the yellow line until the train comes to a complete stop."
                .into(),
            translated: "请站在黄色安全线后方，等列车完全停稳后再上车。".into(),
            ..Default::default()
        },
    ]);
    let technical = VecDeque::from([
        Pair {
            source: "The launch window opens at 9:30 a.m. and lasts for 45 minutes.".into(),
            translated: "发射窗口于上午 9:30 开启，持续 45 分钟。".into(),
            committed: true,
            complete: true,
            ..Default::default()
        },
        Pair {
            source: "Mission control is waiting for a signal from the spacecraft.".into(),
            translated: "任务控制中心正在等待航天器传回信号。".into(),
            committed: true,
            complete: true,
            ..Default::default()
        },
    ]);
    for (name, center, w, h) in [
        ("wrapped_history", false, 676, 295),
        ("wrapped_center", true, 687, 176),
    ] {
        s.centered = center;
        image(&c, name, w, h, |w, h| {
            c.caption(
                w,
                h,
                &View {
                    protect_previous: false,
                    settings: &s,
                    rows: &technical,
                    hint: "",
                    scroll: 0,
                    hovered: false,
                },
            )
            .map(|_| ())
        })?;
    }
    for (name, center, mode, w, h) in [
        ("history", false, Mode::Both, 960, 210),
        ("split_history", false, Mode::Both, 960, 210),
        ("split_tall", true, Mode::Both, 680, 300),
        ("translated", false, Mode::Translated, 960, 108),
        ("original", false, Mode::Original, 960, 108),
        ("center_history", true, Mode::Both, 960, 286),
        ("center", true, Mode::Both, 960, 126),
        ("center_en", true, Mode::Original, 960, 88),
        ("center_zh", true, Mode::Translated, 960, 88),
        ("wrap", true, Mode::Both, 565, 210),
    ] {
        s.centered = center;
        s.mode = mode;
        s.split_bilingual = name.starts_with("split_");
        if name == "center" {
            let row = rows.back_mut().unwrap();
            row.source = "Please stand behind the yellow line until the train stops.".into();
            row.translated = "列车停稳前，请站在黄色安全线后方。".into();
        }
        image(&c, name, w, h, |w, h| {
            c.caption(
                w,
                h,
                &View {
                    protect_previous: false,
                    settings: &s,
                    rows: &rows,
                    hint: "",
                    scroll: 0,
                    hovered: false,
                },
            )
            .map(|_| ())
        })?;
    }
    Ok(())
}
#[test]
fn language_order_and_wrapping_at_multiple_dpis() -> Result<()> {
    let c = Canvas::new()?;
    let rows = VecDeque::from([
        Pair {
            source: "Stage separation confirmed. Both vehicles are on the correct trajectory."
                .into(),
            translated: "两级已顺利分离，飞行轨迹正常。".into(),
            committed: true,
            complete: true,
            ..Default::default()
        },
        Pair {
            source: "Telemetry shows the second stage is now accelerating toward orbit.".into(),
            translated: "遥测数据显示，第二级正在加速入轨。".into(),
            committed: true,
            complete: true,
            ..Default::default()
        },
    ]);
    for (scale, width, font) in [
        (1., 450, 14),
        (1., 450, 18),
        (1.25, 640, 24),
        (1.5, 850, 32),
        (2., 960, 42),
        (1., 1540, 72),
    ] {
        for centered in [true, false] {
            for (mode, split_bilingual) in [
                (Mode::Both, false),
                (Mode::Both, true),
                (Mode::Original, false),
                (Mode::Translated, false),
            ] {
                let cfg = Settings {
                    centered,
                    mode,
                    split_bilingual,
                    font,
                    ..Settings::default()
                };
                let h = font as i32 * 15;
                let w = (width as f32 * scale) as i32;
                let img = surface(&c, w, (h as f32 * scale) as i32, scale, None, |w, h| {
                    c.caption(
                        w,
                        h,
                        &View {
                            protect_previous: false,
                            settings: &cfg,
                            rows: &rows,
                            hint: "",
                            scroll: 0,
                            hovered: false,
                        },
                    )
                    .map(|_| ())
                })?;
                let mut bands = vec![];
                for scan in img.chunks_exact(w as usize * 4) {
                    let mut white = 0;
                    let mut yellow = 0;
                    for px in scan.as_chunks::<4>().0 {
                        if px[0] > 215 && px[1] > 190 {
                            if px[2] > 214 {
                                white += 1;
                            } else if px[2] < 180 {
                                yellow += 1;
                            }
                        }
                    }
                    assert!(white == 0 || yellow == 0, "two languages overlapped");
                    if white + yellow > 0 && bands.last() != Some(&(white > 0)) {
                        bands.push(white > 0);
                    }
                }
                let expected = match mode {
                    Mode::Both if split_bilingual => vec![true, false],
                    Mode::Both => vec![true, false, true, false],
                    Mode::Original => vec![true],
                    Mode::Translated => vec![false],
                };
                assert_eq!(bands, expected, "scale={scale} center={centered} {mode:?}");
            }
        }
    }
    Ok(())
}
#[test]
fn hit_targets_follow_the_visible_page() -> Result<()> {
    use panel::{Action, Field, Status};
    let c = Canvas::new()?;
    let cfg = Settings::default();
    for tab in 0..8 {
        let view = Status {
            tab,
            active: true,
            ready: true,
            ..Default::default()
        };
        let mut hits = vec![];
        surface(&c, 1295, 983, 1.25, None, |w, h| {
            panel::panel(&c, &cfg, &view, &mut hits, w, h)
        })?;
        for (action, [x, y, w, h]) in &hits {
            assert!(x >= &0. && y >= &0. && x + w <= 1036.1 && y + h <= 786.5);
            assert_eq!(
                panel::hit(&hits, x + w * 0.5, y + h * 0.5),
                *action,
                "tab {tab}"
            );
        }
        let has = |key| hits.iter().any(|(a, _)| a == &key);
        assert_eq!(has(Action::Choose(Field::Audio)), tab <= 1);
        assert_eq!(has(Action::Clear), tab == 6);
        assert_eq!(has(Action::Pause), tab == 0);
        assert_eq!(has(Action::Toggle), tab == 0);
        assert_eq!(has(Action::Slider), tab == 4);
        assert_eq!(has(Action::ResetHud), tab == 6);
    }
    Ok(())
}
#[test]
fn article_scroll_hover_and_dpi() -> Result<()> {
    use panel::{Action, Status};
    let c = Canvas::new()?;
    let cfg = Settings {
        mode: Mode::Translated,
        article: true,
        ..Settings::default()
    };
    let mut targets = vec![];
    image(&c, "appearance_article", 1036, 786, |w, h| {
        panel::panel(
            &c,
            &cfg,
            &Status {
                tab: 4,
                ..Default::default()
            },
            &mut targets,
            w,
            h,
        )
    })?;
    assert_eq!(panel::hit(&targets, 632., 266.), Action::Article);
    let rows: VecDeque<Pair> = [
        "今晚我们要观测一颗卫星。",
        "它会从西南方向升起，穿过夜空，再向东北方落下。",
        "肉眼看到的那一点亮光，其实是太阳光在卫星表面的反射。",
        "它距离我们有多远？",
        "答案取决于卫星运行的轨道，也取决于我们观察它的时间。",
        "现在，请把目光移向右边的屏幕。",
        "图中的蓝线代表地球表面，白线是卫星的飞行轨迹。",
        "从这里可以看到，卫星飞过地平线时，我们与它之间的距离还在不断缩短。",
        "再过两分钟，它就会到达我们头顶。",
        "接下来，请留意右下角的数字。",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, t)| Pair {
        id: i as u64 + 1,
        source: "NEVER SHOW SOURCE".into(),
        translated: t.into(),
        committed: true,
        complete: true,
        ..Default::default()
    })
    .collect();
    let body = article::compose(&rows);
    for (scale, w, h) in [
        (1., 960, 172),
        (1.25, 810, 215),
        (1.5, 930, 261),
        (2., 960, 370),
    ] {
        let render = |scroll, hovered, name| {
            let mut limit = 0;
            let px = surface(&c, w, h, scale, name, |width, height| {
                limit = c.article(
                    width,
                    height,
                    &View {
                        protect_previous: false,
                        settings: &cfg,
                        rows: &rows,
                        hint: "",
                        scroll,
                        hovered,
                    },
                    &body,
                )?;
                Ok(())
            })?;
            Ok::<_, anyhow::Error>((limit, px))
        };
        let (max, live) = render(0, false, None)?;
        assert!(max > 0);
        let (_, hover) = render(0, true, None)?;
        let (_, back) = render(1, true, None)?;
        let (_, oldest) = render(max, true, None)?;
        assert_ne!(live, hover);
        assert_ne!(hover, back);
        assert_eq!(oldest, render(usize::MAX, true, None)?.1);
        let stride = w as usize * 4;
        for (l, r) in live.chunks(stride).zip(hover.chunks(stride)) {
            let end = stride - (scale * 16.) as usize * 4;
            assert_eq!(l[..end], r[..end], "hover must not move text");
        }
        if scale == 1. {
            render(0, false, Some("article"))?;
            render(2, true, Some("article_back"))?;
        }
    }
    Ok(())
}
#[test]
fn article_history_rollover_leaves_the_visible_page_in_place() -> Result<()> {
    let c = Canvas::new()?;
    let cfg = Settings {
        mode: Mode::Translated,
        article: true,
        ..Default::default()
    };
    let rows: VecDeque<_> = (1..=120)
        .map(|id| Pair {
            id,
            translated: format!(
                "这里是第{id}句，当前一段字幕应保持稳定，滚动时也不要把原文插入其中。"
            ),
            complete: true,
            committed: true,
            ..Default::default()
        })
        .collect();
    let body = article::compose(&rows);
    let view = |article: &str, scroll: usize| {
        surface(&c, 820, 172, 1., None, |w, h| {
            c.article(
                w,
                h,
                &View {
                    protect_previous: false,
                    settings: &cfg,
                    rows: &rows,
                    hint: "",
                    scroll,
                    hovered: false,
                },
                article,
            )
            .map(|_| ())
        })
    };
    let live = view(&body, 0)?;
    let suffix = body.split_once('\n').unwrap().1;
    assert_eq!(live, view(suffix, 0)?);
    assert_ne!(live, view(&body, 1)?);
    assert_ne!(view(&body, usize::MAX)?, view(suffix, usize::MAX)?);
    Ok(())
}

#[test]
fn bilingual_tracks_do_not_reflow_each_other_or_jump_on_commit() -> Result<()> {
    let c = Canvas::new()?;
    for centered in [true, false] {
        let cfg = Settings {
            mode: Mode::Both,
            split_bilingual: true,
            centered,
            font: 23,
            ..Settings::default()
        };
        let render = |rows: &VecDeque<Pair>, scroll| {
            surface(&c, 600, 240, 1., None, |w, h| {
                c.caption(
                    w,
                    h,
                    &View {
                        protect_previous: false,
                        settings: &cfg,
                        rows,
                        hint: "",
                        scroll,
                        hovered: false,
                    },
                )
                .map(|_| ())
            })
        };
        let mut rows = VecDeque::from([Pair {
            source: "First sentence.".into(),
            translated: "上一句。".into(),
            committed: true,
            complete: true,
            ..Default::default()
        }]);
        let first = render(&rows, 0)?;
        // In a tall window the same sentence must stay close to the midline.
        let ink: Vec<_> = first
            .as_chunks::<{ 600 * 4 }>()
            .0
            .iter()
            .map(|line| {
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|px| px[0] > 180 && px[1] > 150)
            })
            .collect();
        let last_source = ink[..120].iter().rposition(|&lit| lit).unwrap();
        let first_translation = 120 + ink[120..].iter().position(|&lit| lit).unwrap();
        let gap = first_translation - last_source - 1;
        assert!(gap <= 24, "excessive gap: {gap}px");
        rows.push_back(Pair {
            source: "This is a long sentence about language learning today.".into(),
            ..Default::default()
        });
        let pending = render(&rows, 0)?;
        let half = pending.len() / 2;
        rows[1].translated = "我以前每天学十个新单词，到了第二天却忘掉二十个单词。".into();
        let draft = render(&rows, 0)?;
        assert!(pending[..half] == draft[..half]);
        assert!(pending[half..] != draft[half..]);
        rows[1].committed = true;
        rows[1].complete = true;
        assert!(render(&rows, 0)? == draft);
        assert!(render(&rows, 1)? == first);
        rows[1].source = "Revised.".into();
        assert!(render(&rows, 0)?[half..] == draft[half..]);
    }
    Ok(())
}

#[test]
fn protect_previous_across_asymmetric_wraps() -> Result<()> {
    let c = Canvas::new()?;
    let first = Pair {
        id: 1,
        source: "A train arrives.".into(),
        translated: "列车进站。".into(),
        complete: true,
        committed: true,
        ..Default::default()
    };
    let next = Pair {
        id: 2,
        source: "The next train departs in five minutes from the station near the airport.".into(),
        translated: "下一班列车将于五分钟后从机场附近的车站发车，请准备上车。".into(),
        ..Default::default()
    };
    for centered in [true, false] {
        for (mode, split_bilingual) in [
            (Mode::Both, true),
            (Mode::Both, false),
            (Mode::Original, false),
            (Mode::Translated, false),
        ] {
            let cfg = Settings {
                mode,
                split_bilingual,
                centered,
                font: 23,
                ..Default::default()
            };
            let render = |rows: &VecDeque<Pair>, protect_previous, h| {
                surface(&c, 485, h, 1., None, |w, h| {
                    c.caption(
                        w,
                        h,
                        &View {
                            settings: &cfg,
                            rows,
                            scroll: 0,
                            hovered: false,
                            hint: "",
                            protect_previous,
                        },
                    )
                    .map(|_| ())
                })
            };
            let one = VecDeque::from([first.clone()]);
            let both = VecDeque::from([first.clone(), next.clone()]);
            let h = if mode == Mode::Both { 116 } else { 66 };
            if !split_bilingual {
                assert!(render(&one, false, h)? != render(&both, true, h)?);
                assert!(render(&both, true, h)? == render(&both, false, h)?);
            } else {
                let mut preview = both.clone();
                preview[1].translated.clear();
                let pending = render(&preview, true, h)?;
                let old = render(&one, false, h)?;
                let half = old.len() / 2;
                assert!(pending[..half] != old[..half]);
                // A pending source must not dim or move the previous translation.
                assert!(pending[half..] == old[half..]);
                assert!(render(&both, true, h)? == render(&both, false, h)?);
            }
            if split_bilingual {
                // With two lines on each side, the old pair and the start of
                // the incoming pair share the same screen until the hold expires.
                let held = render(&both, true, 210)?;
                let old = render(&one, false, 210)?;
                let live = render(&both, false, 210)?;
                for half in [0..485 * 105 * 4, 485 * 105 * 4..held.len()] {
                    assert!(held[half.clone()] != old[half.clone()]);
                    assert!(held[half.clone()] != live[half]);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn slow_phrases_share_the_same_pixels_as_one_sentence() -> Result<()> {
    let c = Canvas::new()?;
    let mut slow = crate::captions::Captions::default();
    let now = std::time::Instant::now();
    for (i, (text, translation)) in [("We", "我们"), ("are ready", "准备好"), ("to go", "出发了")]
        .into_iter()
        .enumerate()
    {
        let req = slow
            .observe(
                text,
                true,
                now + std::time::Duration::from_millis(i as u64 * 1400),
            )
            .unwrap();
        slow.apply(&req, translation, true);
    }
    let sentence = VecDeque::from([Pair {
        id: 50,
        source: "We are ready to go".into(),
        translated: "我们准备好出发了".into(),
        committed: true,
        complete: true,
        ..Default::default()
    }]);
    for centered in [false, true] {
        for (mode, split_bilingual) in [
            (Mode::Both, true),
            (Mode::Both, false),
            (Mode::Original, false),
            (Mode::Translated, false),
        ] {
            let cfg = Settings {
                mode,
                split_bilingual,
                centered,
                ..Default::default()
            };
            let frame = |rows: &VecDeque<Pair>| {
                surface(&c, 800, 210, 1., None, |w, h| {
                    c.caption(
                        w,
                        h,
                        &View {
                            settings: &cfg,
                            rows,
                            scroll: 0,
                            hovered: false,
                            hint: "",
                            protect_previous: true,
                        },
                    )
                    .map(|_| ())
                })
            };
            assert!(frame(&slow.rows)? == frame(&sentence)?);
        }
    }
    Ok(())
}

#[test]
fn live_history_does_not_return_on_contraction() -> Result<()> {
    let c = Canvas::new()?;
    let cfg = Settings {
        mode: Mode::Both,
        split_bilingual: true,
        font: 23,
        ..Default::default()
    };
    let render = |rows: &VecDeque<Pair>| {
        surface(&c, 520, 180, 1., None, |w, h| {
            c.caption(
                w,
                h,
                &View {
                    protect_previous: false,
                    settings: &cfg,
                    rows,
                    hint: "",
                    scroll: 0,
                    hovered: false,
                },
            )
            .map(|_| ())
        })
    };
    let mut rows = VecDeque::from([
        Pair {
            id: 1,
            source: "First.".into(),
            translated: "第一句。".into(),
            complete: true,
            ..Default::default()
        },
        Pair {
            id: 2,
            source: "Second.".into(),
            translated: "第二句。".into(),
            ..Default::default()
        },
    ]);
    let first = render(&rows)?;
    rows[1].source =
        "This sentence will wrap over a number of lines and push the first row out.".into();
    let long = render(&rows)?;
    rows[1].source = "Second.".into();
    let short = render(&rows)?;
    let half = first.len() / 2;
    assert!(long[half..] == first[half..] && short[half..] == first[half..]);
    assert!(short[..half] != first[..half]);
    c.reset_wraps();
    assert!(render(&rows)? == first);
    Ok(())
}

#[test]
fn article_hold_preserves_last_visible_lines_of_long_text() -> Result<()> {
    let c = Canvas::new()?;
    let cfg = Settings {
        mode: Mode::Translated,
        article: true,
        font: 23,
        ..Default::default()
    };
    let mut rows = VecDeque::from([Pair {
        id: 6,
        complete: true,
        translated:
            "开头。\n第二行中文，测试日语と英語。第三句比前面的句子长得多。最后一行已经显示。"
                .into(),
        ..Default::default()
    }]);
    let render = |rows: &VecDeque<Pair>, protect_previous| {
        surface(&c, 280, 100, 1., None, |w, h| {
            c.article(
                w,
                h,
                &View {
                    settings: &cfg,
                    rows,
                    scroll: 0,
                    hovered: false,
                    hint: "",
                    protect_previous,
                },
                &article::compose(rows),
            )
            .map(|_| ())
        })
    };
    let first = render(&rows, false)?;
    rows.push_back(Pair {
        id: 7,
        translated: "接下来另一段内容正在出现。".into(),
        ..Default::default()
    });
    assert!(first == render(&rows, true)?);
    assert!(first != render(&rows, false)?);
    Ok(())
}
