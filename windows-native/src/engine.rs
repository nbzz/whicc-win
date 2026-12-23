use crate::{
    audio,
    captions::{Captions, Mode, Request},
    service::{Translator, Workers},
    Settings,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{
    collections::{HashSet, VecDeque},
    env,
    io::{BufRead, BufReader, Write},
    process::{ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

pub enum Event {
    Ready(String),
    Text(String, bool),
    End,
    Error(String),
    Translation(Request, String, bool),
    TranslationError(Request, String),
}

struct Translation {
    tx: Sender<Request>,
    active: Arc<AtomicBool>,
    _workers: Workers,
}
impl Translation {
    fn new(cfg: &Settings, events: Sender<Event>) -> Result<Self> {
        let workers = Workers::new()?;
        let mt = Translator::open(cfg, &workers)?;
        let (tx, rx) = mpsc::channel();
        let active = Arc::new(AtomicBool::new(true));
        let on = active.clone();
        thread::spawn(move || mt.run(rx, events, on));
        Ok(Self {
            tx,
            active,
            _workers: workers,
        })
    }
}
impl Drop for Translation {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}
// A new remote destination sees only sentences that started after opt-in.
// Retrying the same destination must not move that boundary backwards.
#[derive(Default)]
struct RemoteScope {
    destination: Option<(crate::Backend, String, String)>,
    after: u64,
}
impl RemoteScope {
    fn update(&mut self, cfg: &Settings, captions: &Captions) {
        let next = (cfg.mode != Mode::Original && cfg.backend.api())
            .then(|| cfg.backend.profile(cfg))
            .filter(|p| cfg.backend.remote(&p.base))
            .map(|p| (cfg.backend, p.base, p.model));
        if self.destination != next {
            self.after = if next.is_some() {
                captions.rows.back().map_or(0, |p| p.id)
            } else {
                0
            };
            self.destination = next;
        }
    }
    fn allows(&self, r: &Request) -> bool {
        self.destination.is_none() || (r.committed && r.id > self.after)
    }
}
pub struct Session {
    remote: RemoteScope,
    pub captions: Captions,
    pub ready: bool,
    pub ended: bool,
    pub device: String,
    pub error: Option<String>,
    pub mt_error: Option<String>,
    pub first_source: Option<Duration>,
    pub first_translation: Option<Duration>,
    pub paused: Arc<AtomicBool>,
    pub level: Arc<AtomicU32>,
    origin: Instant,
    running: Arc<AtomicBool>,
    events: Receiver<Event>,
    jobs: Option<Translation>,
    tx: Sender<Event>,
    backlog: VecDeque<Request>,
    pending: HashSet<(u64, u32)>,
    _workers: Workers,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

#[derive(Deserialize)]
struct Message {
    kind: String,
    text: String,
}

#[derive(Clone)]
struct Input {
    mic: bool,
    process: Option<crate::sources::AppSource>,
    rounds: u32,
    replay: Option<(std::path::PathBuf, u32)>,
    video: Option<Arc<crate::video::Video>>,
}
// A process loopback stream can run forever with all-zero packets. Give
// the recognizer 1.44 s to flush, then stop feeding zeros. No threshold:
// even a very quiet voice is passed through intact.
#[derive(Default)]
struct SilenceGate(std::cell::Cell<u32>);
impl SilenceGate {
    fn pass(&self, peak: f32) -> bool {
        if peak > 0. {
            self.0.set(0);
            return true;
        }
        let n = self.0.get();
        if n >= audio::SILENCE_BLOCKS {
            return false;
        }
        self.0.set(n + 1);
        true
    }
}
fn capture(
    input: Input,
    paused: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    mut pipe: ChildStdin,
    tx: Sender<Event>,
) {
    let Input {
        mic,
        process,
        rounds,
        replay,
        video,
    } = input;
    let (samples, recv) = mpsc::sync_channel::<Vec<u8>>((2560 / audio::BLOCK_MS) as usize);
    thread::spawn(move || {
        while let Ok(packet) = recv.recv() {
            if pipe.write_all(&packet).is_err() {
                break;
            }
        }
    });
    let active = || running.load(Ordering::Acquire);
    let gate = SilenceGate::default();
    let deliver = |chunk: &[f32]| {
        let peak = chunk.iter().copied().map(f32::abs).fold(0., f32::max);
        level.store((peak.sqrt() * 100.).round() as u32, Ordering::Relaxed);
        while paused.load(Ordering::Relaxed) {
            if rounds == 0 || !active() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(25));
        }
        if rounds == 0 && !gate.pass(peak) {
            return Ok(());
        }
        let data = chunk.iter().flat_map(|v| v.to_le_bytes()).collect();
        samples.try_send(data).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => {
                anyhow::anyhow!(crate::i18n::error("error.lag"))
            }
            mpsc::TrySendError::Disconnected(_) => {
                anyhow::anyhow!(crate::i18n::error("error.disconnected"))
            }
        })
    };
    let result = if let Some(video) = video {
        video.capture(active, deliver)
    } else if let Some((file, secs)) = replay {
        audio::replay(&file, secs, active, deliver)
    } else if rounds > 0 {
        (|| {
            for i in 0..rounds {
                audio::sample(active, deliver)?;
                if i + 1 < rounds {
                    for _ in 0..1600 / audio::BLOCK_MS {
                        if !active() {
                            return Ok(());
                        }
                        deliver(&[0.; audio::BLOCK])?;
                        thread::sleep(Duration::from_millis(audio::BLOCK_MS.into()));
                    }
                }
            }
            Ok(())
        })()
    } else {
        let stream = audio::capture(
            mic,
            process.as_ref().map(|p| p.pid),
            false,
            || paused.load(Ordering::Relaxed),
            || active() && process.as_ref().is_none_or(|p| p.alive()),
            deliver,
        );
        if process.as_ref().is_some_and(|p| !p.alive()) {
            Err(anyhow::anyhow!(crate::i18n::error("error.app")))
        } else {
            stream.map(|_| ())
        }
    };
    if let Err(e) = result {
        let _ = tx.send(Event::Error(format!(
            "{} · {e:#}",
            crate::i18n::error("error.interrupted")
        )));
    }
}

impl Session {
    pub fn start(cfg: &Settings, sample: bool) -> Result<Self> {
        ensure!(
            sample || cfg.process.as_ref().is_none_or(|p| p.alive()),
            crate::i18n::error("error.app")
        );
        let workers = Workers::new()?;
        let (tx, rx) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let alive = running.clone();
        let paused = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let (hold, meter) = (paused.clone(), level.clone());
        let rounds = if sample { cfg.rounds } else { 0 };
        let replay = cfg.replay.clone();
        let custom = env::var_os("WHICC_ASR_WORKER");
        ensure!(
            custom.is_some() || cfg.asr_file().is_file(),
            crate::i18n::error("error.asr_file")
        );
        let mut cmd = Command::new(
            custom
                .map(std::path::PathBuf::from)
                .unwrap_or(env::current_exe()?),
        );
        if cfg.fast_asr {
            cmd.env("WHICC_RIGHT_CONTEXT", "1");
        }
        if let Some(path) = &cfg.asr_path {
            cmd.env("WHICC_ASR", path);
        }
        cmd.arg("--asr-worker")
            .arg(if sample { "auto" } else { &cfg.language })
            .arg(if cfg.cpu { "cpu" } else { "cuda" })
            .stdout(Stdio::piped())
            .stdin(Stdio::piped());
        let mut child = workers
            .spawn(&mut cmd)
            .context(crate::i18n::error("error.asr_start"))?;
        let stdout = child.stdout.take().unwrap();
        let mut stdin = child.stdin.take();
        let input = Input {
            mic: cfg.mic,
            process: cfg.process.clone(),
            rounds,
            replay,
            video: cfg.video.clone(),
        };
        let sender = tx.clone();
        thread::spawn(move || {
            let run = || -> Result<()> {
                let mut segments = crate::segment::Segmenter::default();
                for line in BufReader::new(stdout).lines() {
                    let m: Message = serde_json::from_str(&line?)?;
                    let e = match m.kind.as_str() {
                        "ready" => {
                            let pipe = stdin
                                .take()
                                .context(crate::i18n::error("error.duplicate"))?;
                            let flag = alive.clone();
                            let sink = tx.clone();
                            let (hold, meter, input) = (hold.clone(), meter.clone(), input.clone());
                            thread::spawn(move || capture(input, hold, meter, flag, pipe, sink));
                            Event::Ready(m.text)
                        }
                        "draft" | "final" => {
                            for (text, done) in segments.update(&m.text, m.kind == "final") {
                                if tx.send(Event::Text(text, done)).is_err() {
                                    return Ok(());
                                }
                            }
                            continue;
                        }
                        "error" => anyhow::bail!("{}", m.text),
                        "end" if sample => {
                            let _ = tx.send(Event::End);
                            return Ok(());
                        }
                        _ => anyhow::bail!(crate::i18n::error("error.exit")),
                    };
                    if tx.send(e).is_err() {
                        return Ok(());
                    }
                }
                anyhow::bail!(crate::i18n::error("error.early"))
            };
            if let Err(e) = run() {
                let _ = tx.send(Event::Error(e.to_string()));
            }
            let _ = child.wait();
        });
        let mut session = Self {
            remote: RemoteScope::default(),
            captions: Captions::default(),
            ready: false,
            ended: false,
            device: String::new(),
            error: None,
            mt_error: None,
            first_source: None,
            first_translation: None,
            paused,
            level,
            origin: Instant::now(),
            running,
            events: rx,
            jobs: None,
            tx: sender,
            backlog: VecDeque::new(),
            pending: HashSet::new(),
            _workers: workers,
        };
        session.set_translation(cfg, false);
        Ok(session)
    }
    pub fn pause(&self) {
        self.paused.fetch_xor(true, Ordering::AcqRel);
    }
    pub fn clear(&mut self) {
        self.captions.clear();
        self.backlog.clear();
        self.pending.clear();
    }
    pub fn set_translation(&mut self, cfg: &Settings, clear: bool) {
        self.jobs.take();
        self.mt_error = None;
        self.pending.clear();
        self.backlog = self.captions.refresh(clear);
        self.remote.update(cfg, &self.captions);
        self.backlog.retain(|r| self.remote.allows(r));
        if cfg.mode != Mode::Original {
            match Translation::new(cfg, self.tx.clone()) {
                Ok(t) => self.jobs = Some(t),
                Err(e) => self.mt_error = Some(e.to_string()),
            }
        }
    }
    fn send(&mut self, mut r: Request) {
        if !self.remote.allows(&r) {
            return;
        }
        if let Some(j) = &self.jobs {
            r.previous = self
                .captions
                .rows
                .iter()
                .rev()
                .find(|p| {
                    p.id > self.remote.after && p.id.checked_add(1) == Some(r.id) && p.committed
                })
                .map(|p| p.source.clone());
            if r.committed {
                self.pending.insert((r.id, r.revision));
            }
            if j.tx.send(r).is_err() {
                self.jobs.take();
                self.pending.clear();
                self.backlog.clear();
                self.mt_error = Some(crate::i18n::error("error.thread").into());
            }
        }
    }
    pub fn tick(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(e) = self.events.try_recv() {
            if !matches!(e, Event::Translation(..)) {
                dirty = true;
            }
            match e {
                Event::Ready(name) => {
                    self.ready = true;
                    self.origin = Instant::now();
                    self.device = name;
                }
                Event::Text(text, done) => {
                    if !text.trim().is_empty() {
                        self.first_source.get_or_insert(self.origin.elapsed());
                    }
                    if let Some(r) = self.captions.observe(&text, done, Instant::now()) {
                        self.send(r);
                    }
                }
                Event::End => {
                    self.ended = true;
                    if let Some(r) = self.captions.commit() {
                        self.send(r);
                    }
                }
                Event::Error(s) => {
                    self.error = Some(s);
                    break;
                }
                Event::Translation(r, text, done) => {
                    if done {
                        self.pending.remove(&(r.id, r.revision));
                    }
                    if self.captions.apply(&r, &text, done) {
                        dirty = true;
                        self.first_translation.get_or_insert(self.origin.elapsed());
                        self.mt_error = None;
                    }
                }
                Event::TranslationError(r, error) => {
                    self.pending.remove(&(r.id, r.revision));
                    if self
                        .captions
                        .rows
                        .iter()
                        .any(|p| p.id == r.id && p.revision == r.revision)
                    {
                        self.mt_error = Some(error);
                        if self.remote.destination.is_some() {
                            self.jobs.take();
                            self.pending.clear();
                            self.backlog.clear();
                        }
                    }
                }
            }
        }
        if let Some(r) = self.captions.tick(Instant::now()) {
            self.send(r);
        }
        if self.jobs.is_some() && self.pending.is_empty() && self.mt_error.is_none() {
            while let Some(r) = self.backlog.pop_front() {
                if self
                    .captions
                    .rows
                    .iter()
                    .any(|p| p.id == r.id && p.revision == r.revision)
                {
                    self.send(r);
                    break;
                }
            }
        }
        dirty
    }

    pub fn complete(&self) -> bool {
        self.ended && (self.jobs.is_none() || (self.pending.is_empty() && self.backlog.is_empty()))
    }
    pub fn waiting(&self) -> (usize, bool, bool) {
        (
            self.pending.len() + self.backlog.len(),
            self.mt_error.is_some(),
            self.first_translation.is_some(),
        )
    }
    pub fn translating(&self) -> bool {
        self.jobs.is_some()
    }
    pub fn translation_floor(&self) -> u64 {
        self.remote.after
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn remote_switch_excludes_history_drafts_and_previous_context() {
        use super::*;
        let mut rows = Captions::default();
        let old = rows.observe("local history", true, Instant::now()).unwrap();
        let mut scope = RemoteScope::default();
        let mut cfg = Settings {
            backend: crate::Backend::OpenAI,
            ..Default::default()
        };
        scope.update(&cfg, &rows);
        assert!(!scope.allows(&old));
        let new = rows.observe("new", true, Instant::now()).unwrap();
        scope.update(&cfg, &rows);
        assert!(scope.allows(&new) && !scope.allows(&old));
        assert_eq!(scope.after, old.id);
        cfg.mode = Mode::Original;
        scope.update(&cfg, &rows);
        cfg.mode = Mode::Both;
        scope.update(&cfg, &rows);
        assert!(!scope.allows(&new));
        let mut new = rows.observe("another", true, Instant::now()).unwrap();
        new.committed = false;
        assert!(!scope.allows(&new));
        new.committed = true;
        cfg.backend = crate::Backend::Qwen;
        scope.update(&cfg, &rows);
        assert!(!scope.allows(&new));
        cfg.backend = crate::Backend::Studio;
        scope.update(&cfg, &rows);
        assert!(scope.allows(&old));
        for b in [crate::Backend::Studio, crate::Backend::Ollama] {
            cfg.backend = b;
            cfg.profiles.insert(
                b,
                crate::providers::Profile {
                    base: "http://192.168.1.50:9000/v1".into(),
                    model: "demo".into(),
                },
            );
            scope.update(&cfg, &rows);
            assert!(!scope.allows(&old));
        }
    }
    #[test]
    fn silence_gate_does_not_clip_quiet_speech() {
        let gate = super::SilenceGate::default();
        assert!((0..crate::audio::SILENCE_BLOCKS).all(|_| gate.pass(0.)));
        assert!(!gate.pass(0.));
        assert!(gate.pass(0.00000001));
        assert!(gate.pass(0.));
    }
}
