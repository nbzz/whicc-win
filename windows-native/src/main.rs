#![windows_subsystem = "windows"]

mod agent;
mod alignment;
mod article;
mod asr;
mod audio;
mod captions;
mod engine;
mod i18n;
mod provider_dialog;
mod providers;
use providers::Backend;
mod language;
mod locales;
mod magpie;
mod metrics;
mod models;
mod paint;
mod panel;
mod picker;
mod reading;
#[cfg(test)]
mod render_tests;
mod segment;
mod service;
mod sources;
mod ui;
mod video;

use anyhow::{ensure, Result};
use captions::Mode;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum TextShadow {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    #[serde(skip)]
    rounds: u32,
    #[serde(skip)]
    video: Option<std::sync::Arc<video::Video>>,
    #[serde(skip)]
    replay: Option<(PathBuf, u32)>,
    asr_path: Option<PathBuf>,
    engine_path: Option<PathBuf>,
    mt_path: Option<PathBuf>,
    context: bool,
    #[serde(default)]
    glossaries: std::collections::BTreeMap<String, PathBuf>,
    #[serde(skip)]
    process: Option<sources::AppSource>,
    cpu: bool,
    fast_asr: bool,
    placement: Option<ui::Placement>,
    mode: Mode,
    split_bilingual: bool,
    article: bool,
    centered: bool,
    font: u32,
    font_weight: u16,
    shadow: TextShadow,
    color: u32,
    source_color: u32,
    family: String,
    pinned: bool,
    follow_pause: bool,
    opacity: u32,
    auto_show: bool,
    studio_port: u16,
    mic: bool,
    backend: Backend,
    profiles: std::collections::BTreeMap<Backend, providers::Profile>,
    ui_language: String,
    language: String,
    target: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            rounds: 1,
            video: None,
            replay: None,
            asr_path: None,
            engine_path: None,
            mt_path: None,
            context: true,
            glossaries: Default::default(),
            process: None,
            cpu: false,
            fast_asr: false,
            placement: None,
            mode: Mode::Both,
            split_bilingual: false,
            article: false,
            centered: false,
            font: 23,
            font_weight: 400,
            shadow: TextShadow::Off,
            color: 0xffe5a3,
            source_color: 0xffffff,
            family: "Noto Sans SC".into(),
            pinned: true,
            follow_pause: true,
            opacity: 96,
            auto_show: true,
            studio_port: 1234,
            mic: false,
            backend: Backend::Local,
            profiles: Default::default(),
            ui_language: "system".into(),
            language: "auto".into(),
            target: "中文".into(),
        }
    }
}
impl Settings {
    fn reading_article(&self) -> bool {
        self.mode == Mode::Translated && !self.centered && self.article
    }
    fn asr_file(&self) -> PathBuf {
        self.asr_path.clone().unwrap_or_else(asr::weights)
    }
    fn engine(&self) -> Option<PathBuf> {
        self.engine_path.clone().or_else(models::server)
    }
    fn mt_file(&self) -> PathBuf {
        self.mt_path.clone().unwrap_or_else(models::preferred)
    }
}
fn resource(rel: &str) -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            let local = parent.join(rel);
            if local.exists() {
                return local;
            }
        }
    }
    root().join("windows-native").join(rel)
}
fn root() -> PathBuf {
    if let Some(p) = env::var_os("WHICC_ROOT") {
        return p.into();
    }
    if let Ok(path) = env::current_exe() {
        if let Some(dir) = path
            .ancestors()
            .find(|d| d.join("windows-native/Cargo.toml").exists())
        {
            return dir.to_owned();
        }
    }
    // A portable install may be launched from any working directory.
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default()
}

fn self_test(rounds: u32, replay: Option<(PathBuf, u32)>) -> Result<serde_json::Value> {
    let duration = replay.as_ref().map(|p| p.1);
    let mut s = engine::Session::start(
        &Settings {
            rounds,
            replay,
            ..Settings::default()
        },
        true,
    )?;
    let now = Instant::now();
    let mut peak = 0;
    let mut longest = 0;
    let mut finalized = 0;
    let mut last_id = 0;
    while !s.complete() {
        s.tick();
        peak = peak.max(
            s.captions
                .rows
                .iter()
                .filter(|p| p.committed && !p.complete)
                .count(),
        );
        for p in &s.captions.rows {
            longest = longest.max(p.source.chars().count());
            if p.id > last_id && p.complete {
                ensure!(p.id == last_id + 1, "missing translation");
                finalized += 1;
                last_id = p.id;
            }
        }
        if let Some(e) = s.error.as_ref().or(s.mt_error.as_ref()) {
            anyhow::bail!("{e}");
        }
        ensure!(
            now.elapsed() < Duration::from_secs(80 + duration.unwrap_or(rounds * 16) as u64),
            "sample timed out"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    ensure!(
        finalized >= 2 * rounds
            && s.captions
                .rows
                .iter()
                .all(|p| p.complete && !p.translated.is_empty()),
        "incomplete sample"
    );
    if let Some(seconds) = duration {
        return Ok(
            serde_json::json!({"seconds":seconds,"device":s.device,"elapsed_ms":now.elapsed().as_millis(),
            "pairs":finalized,"peak_waiting":peak,"max_chars":longest,"history":s.captions.rows.len(),
            "first_text_ms":s.first_source.map(|v|v.as_millis()),"first_translation_ms":s.first_translation.map(|v|v.as_millis())}),
        );
    }
    Ok(
        serde_json::json!({"device":s.device,"source_ms":s.first_source.map(|v|v.as_millis()),
        "translation_ms":s.first_translation.map(|v|v.as_millis()),"rows":s.captions.rows.iter().rev().take(4).rev().collect::<Vec<_>>(),"elapsed_ms":now.elapsed().as_millis(),"pairs":finalized,"rounds":rounds}),
    )
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--agent") {
        agent::run();
    }
    if let [_, cmd, lang, gpu] = &args[..] {
        if cmd == "--asr-worker" {
            asr::worker(&lang.to_string_lossy(), if gpu == "cpu" { -1 } else { 0 });
            return;
        }
    }
    if let [_, cmd, wav, secs, file] = &args[..] {
        if cmd == "--video-test" || cmd == "--track-test" {
            let n = secs.to_string_lossy().parse::<u32>().unwrap_or_default();
            if !(5..=10800).contains(&n) {
                std::process::exit(2);
            }
            report_to(
                file,
                ui::run_video(std::sync::Arc::new(video::Video::new(
                    wav.into(),
                    n,
                    cmd == "--track-test",
                ))),
            );
        }
        if cmd == "--replay-test" {
            let n = secs.to_string_lossy().parse::<u32>().unwrap_or_default();
            if !(1..=7200).contains(&n) {
                std::process::exit(2);
            }
            report_to(file, self_test(1, Some((wav.into(), n))));
        }
    }
    if let [_, cmd, input, file] = &args[..] {
        if cmd == "--summarize-test" {
            report_to(file, metrics::read(std::path::Path::new(input)));
        }
    }
    if let [_, cmd, file] = &args[..] {
        let report = if cmd == "--doctor" {
            Ok(models::diagnose(&ui::settings()))
        } else if cmd == "--quality-test" {
            service::Translator::quality_test()
        } else if cmd == "--window-test" {
            ui::run(false, true, 1)
        } else if cmd == "--ui-test" {
            ui::run(true, true, 1)
        } else if cmd == "--ui-soak-test" {
            ui::run(true, true, 10)
        } else if cmd == "--switch-test" {
            switch_test()
        } else if cmd == "--self-test" {
            self_test(1, None)
        } else if cmd == "--soak-test" {
            self_test(36, None)
        } else if cmd == "--probe" {
            audio::capture(false, None, true, || false, || false, |_| Ok(()))
                .map(serde_json::Value::String)
        } else {
            std::process::exit(2)
        };
        report_to(file, report);
    }
    if let Err(e) = ui::run(args.get(1).is_some_and(|a| a == "--demo"), false, 1) {
        ui::alert(&e.to_string());
    }
}
fn report_to(file: &std::ffi::OsStr, report: Result<serde_json::Value>) -> ! {
    let result = match &report {
        Ok(v) => v.clone(),
        Err(e) => serde_json::json!({"error":format!("{e:#}")}),
    };
    let write = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(file)
        .and_then(|f| serde_json::to_writer_pretty(f, &result).map_err(std::io::Error::other));
    std::process::exit(if report.is_ok() && write.is_ok() {
        0
    } else {
        1
    });
}

/// Exercise a real ASR stream and two translator lifetimes using only fixture audio.
fn switch_test() -> Result<serde_json::Value> {
    let mut cfg = Settings {
        mode: Mode::Original,
        ..Settings::default()
    };
    let mut session = engine::Session::start(&cfg, true)?;
    let mut phase = 0;
    let mut first = None;
    let start = Instant::now();
    loop {
        session.tick();
        if let Some(e) = session.error.as_ref().or(session.mt_error.as_ref()) {
            anyhow::bail!("{e}");
        }
        ensure!(
            start.elapsed() < Duration::from_secs(90),
            "mode switch test timed out"
        );
        let rows = &session.captions.rows;
        if let Some(id) = first {
            ensure!(rows.front().is_some_and(|p| p.id == id), "lost history");
        }
        match phase {
            0 if rows.iter().any(|p| p.committed) => {
                ensure!(!session.translating());
                first = rows.front().map(|p| p.id);
                session.pause();
                std::thread::sleep(Duration::from_millis(480));
                session.pause();
                cfg.mode = Mode::Both;
                session.set_translation(&cfg, false);
                phase += 1;
            }
            1 if rows.front().is_some_and(|p| p.complete) => {
                cfg.mode = Mode::Original;
                session.set_translation(&cfg, false);
                ensure!(!session.translating());
                phase += 1;
            }
            2 if rows.len() >= 3 => {
                cfg.mode = Mode::Translated;
                session.set_translation(&cfg, false);
                phase += 1;
            }
            3 if session.complete() => {
                ensure!(
                    rows.len() >= 3 && rows.iter().all(|p| p.complete && !p.translated.is_empty())
                );
                return Ok(
                    serde_json::json!({"mode_changes":phase,"first_id":first,"paired":rows.len(),"device":session.device}),
                );
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
