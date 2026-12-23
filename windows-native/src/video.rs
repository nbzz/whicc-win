//! Diagnostics only. ffmpeg decodes video frames to a null sink and audio
//! to a bounded WASAPI renderer. Only loopback PCM reaches the recognizer.
use crate::captions::Pair;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{Media::Audio::*, System::Com::*};

const RATE: usize = 16000;
const GAIN: f32 = 0.000001;
const MARK: usize = 3200;
const LEAD: usize = 4800;
const OFFSET: usize = LEAD + MARK + 3200;
#[derive(Debug)]
pub struct Video {
    pub path: PathBuf,
    pub seconds: u32,
    epoch: OnceLock<Instant>,
    pub played: OnceLock<Instant>,
    pub format: OnceLock<String>,
    pub pilot: AtomicU32,
    pub blocks: AtomicU32,
    pub underruns: AtomicU32,
    pub audio_only: bool,
}
impl Video {
    pub fn new(path: PathBuf, seconds: u32, audio_only: bool) -> Self {
        Self {
            path,
            seconds,
            epoch: OnceLock::new(),
            played: OnceLock::new(),
            format: OnceLock::new(),
            pilot: 0.into(),
            blocks: 0.into(),
            underruns: 0.into(),
            audio_only,
        }
    }
    pub fn time(&self) -> u64 {
        self.epoch
            .get()
            .map_or(0, |t| t.elapsed().as_millis() as u64)
    }
    pub fn capture(
        self: Arc<Self>,
        active: impl Fn() -> bool,
        mut deliver: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        let speaker = self.clone();
        let cancel = stop.clone();
        let player = thread::spawn(move || speaker.play(&cancel));
        let began = Instant::now();
        let mut input = Vec::new();
        let mut marker = None;
        let mut pos = 0;
        let mut skip = 0;
        let mut pending = Vec::new();
        let complete = std::cell::Cell::new(false);
        let isolated = std::env::var_os("WHICC_TEST_PROCESS").is_some();
        let result = crate::audio::capture(
            false,
            isolated.then(std::process::id),
            false,
            || false,
            || {
                active()
                    && !complete.get()
                    && began.elapsed().as_secs() < self.seconds as u64 + 18
                    && (!player.is_finished() || self.epoch.get().is_some())
            },
            |chunk| {
                let peak = chunk.iter().copied().map(f32::abs).fold(0., f32::max);
                ensure!(
                    peak <= GAIN * 3.,
                    "系统有其他声音，放弃本次测量（峰值 {:.2} μFS）",
                    peak * 1e6
                );
                if self.played.get().is_none() {
                    return Ok(());
                }
                if self.epoch.get().is_none() {
                    input.extend_from_slice(chunk);
                    for frame in chunk.as_chunks::<160>().0 {
                        let (mut x, mut y) = (0., 0.);
                        for (i, v) in frame.iter().enumerate() {
                            let phase = std::f32::consts::TAU * i as f32 / 20.;
                            x += phase.sin() * v;
                            y += phase.cos() * v;
                        }
                        let amplitude = x.hypot(y) / 80.;
                        if amplitude > GAIN * 0.006 && marker.is_none() {
                            marker = Some(pos);
                        }
                        if let Some(start) = marker {
                            if pos >= start + 160 && pos < start + MARK - 160 {
                                ensure!(amplitude > GAIN * 0.006, "回环同步信号失真");
                                self.pilot.store(amplitude.to_bits(), Ordering::Relaxed);
                            }
                            if pos >= start + MARK {
                                skip = start + OFFSET - LEAD;
                                break;
                            }
                        }
                        pos += 160;
                    }
                    ensure!(input.len() < RATE * 4, "未收到回环同步信号，峰值 {peak:e}");
                    if skip == 0 || input.len() < skip {
                        return Ok(());
                    }
                    let tail = input.len() - skip;
                    let _ = self
                        .epoch
                        .set(Instant::now() - Duration::from_secs_f64(tail as f64 / RATE as f64));
                    pending.extend_from_slice(&input[skip..]);
                } else {
                    pending.extend_from_slice(chunk);
                }
                let gain = 0.75 / f32::from_bits(self.pilot.load(Ordering::Relaxed));
                while pending.len() >= crate::audio::BLOCK {
                    let mut packet = [0f32; crate::audio::BLOCK];
                    for (v, s) in packet.iter_mut().zip(&pending) {
                        *v = (*s * gain).clamp(-1., 1.);
                    }
                    pending.drain(..crate::audio::BLOCK);
                    deliver(&packet)?;
                    let n = self.blocks.fetch_add(1, Ordering::Relaxed) + 1;
                    if n * crate::audio::BLOCK_MS >= self.seconds * 1000 + 960 {
                        complete.set(true);
                        break;
                    }
                }
                Ok(())
            },
        );
        stop.store(true, Ordering::Release);
        let played = player.join().map_err(|_| anyhow::anyhow!("播放线程失败"))?;
        let _ = self.format.set(result?);
        played?;
        ensure!(
            complete.get(),
            "未完整回收播放音频，采集 {} 帧",
            self.blocks.load(Ordering::Relaxed)
        );
        Ok(())
    }
    fn play(&self, stop: &AtomicBool) -> Result<()> {
        let mut cmd = Command::new("ffmpeg");
        cmd.creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-protocol_whitelist",
                "file,pipe",
                "-i",
            ])
            .arg(self.path.canonicalize()?);
        let seconds = self.seconds.to_string();
        if !self.audio_only {
            cmd.args(["-map", "0:v:0", "-t", &seconds, "-f", "null", "NUL"]);
        }
        cmd.args([
            "-map", "0:a:0", "-t", &seconds, "-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1",
        ]);
        let mut child = cmd.spawn().context("需要 ffmpeg")?;
        let mut out = child.stdout.take().unwrap();
        let (send, recv) = std::sync::mpsc::sync_channel(32);
        let count = self.seconds as usize * 5;
        let reader = thread::spawn(move || {
            for _ in 0..count {
                let mut block = vec![0u8; RATE * 4 / 5];
                if out.read_exact(&mut block).is_err() || send.send(block).is_err() {
                    break;
                }
            }
        });
        let run = (|| -> Result<()> {
            let mut pcm = Vec::from_iter((0..OFFSET).map(|i| {
                if (LEAD..LEAD + MARK).contains(&i) {
                    (std::f32::consts::TAU * (i - LEAD) as f32 / 20.).sin() * 0.75
                } else {
                    0.
                }
            }));
            let mut decoded = 0;
            let mut fill = |pcm: &mut Vec<f32>| -> Result<()> {
                if decoded < count {
                    let block = recv
                        .recv_timeout(Duration::from_secs(8))
                        .context("未能解码完整媒体，请检查时长和视频流")?;
                    pcm.extend(
                        block
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_le_bytes(*b).clamp(-1., 1.)),
                    );
                    decoded += 1;
                } else {
                    pcm.resize(pcm.len() + RATE / 5, 0.);
                }
                Ok(())
            };
            for _ in 0..5 {
                fill(&mut pcm)?;
            }
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                struct Com;
                impl Drop for Com {
                    fn drop(&mut self) {
                        unsafe { CoUninitialize() }
                    }
                }
                let _com = Com;
                let en: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let fmt = WAVEFORMATEX {
                    wFormatTag: 3,
                    nChannels: 1,
                    nSamplesPerSec: 16000,
                    nAvgBytesPerSec: 64000,
                    nBlockAlign: 4,
                    wBitsPerSample: 32,
                    cbSize: 0,
                };
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    1000000,
                    0,
                    &fmt,
                    None,
                )?;
                let stream: IAudioRenderClient = client.GetService()?;
                let capacity = client.GetBufferSize()?;
                let mut cursor = 0usize;
                while !stop.load(Ordering::Acquire)
                    && cursor < OFFSET + (self.seconds as usize + 2) * RATE
                {
                    let padding = client.GetCurrentPadding()?;
                    if padding == 0 && cursor > 0 {
                        self.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                    let free = capacity.saturating_sub(padding);
                    if free == 0 {
                        thread::sleep(Duration::from_millis(3));
                        continue;
                    }
                    while pcm.len() < free as usize {
                        fill(&mut pcm)?;
                    }
                    let target = stream.GetBuffer(free)?.cast::<f32>();
                    for (i, x) in pcm.drain(..free as usize).enumerate() {
                        *target.add(i) = if x.is_finite() { x * GAIN } else { 0. };
                    }
                    stream.ReleaseBuffer(free, 0)?;
                    if cursor == 0 {
                        let _ = self.played.set(Instant::now());
                        client.Start()?;
                    }
                    cursor += free as usize;
                }
                client.Stop()?;
            }
            Ok(())
        })();
        drop(recv);
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        run
    }
}

// Compare the input and presented drafts on the same painted frames.
// Only counters enter the report. Authoritative finals may always correct.
#[derive(Default)]
pub struct Presentation {
    last: std::collections::HashMap<u64, (String, String)>,
    first: usize,
    delayed: usize,
    rewrites: [usize; 2],
    shorter: [usize; 2],
    final_mismatch: usize,
}
impl Presentation {
    pub fn frame(
        &mut self,
        raw: &std::collections::VecDeque<Pair>,
        displayed: &std::collections::VecDeque<Pair>,
    ) {
        for (p, q) in raw.iter().zip(displayed).rev().take(2) {
            let (a, b) = self.last.entry(p.id).or_default();
            if a.is_empty() && !p.translated.is_empty() {
                self.first += 1;
                self.delayed += usize::from(q.translated.is_empty());
            }
            if p.complete {
                self.final_mismatch += usize::from(p.translated != q.translated);
            } else {
                for (i, (s, t)) in [(&*a, &p.translated), (&*b, &q.translated)]
                    .into_iter()
                    .enumerate()
                {
                    self.rewrites[i] += usize::from(!t.starts_with(s.as_str()));
                    self.shorter[i] += usize::from(t.chars().count() < s.chars().count());
                }
            }
            a.clone_from(&p.translated);
            b.clone_from(&q.translated);
        }
    }
    pub fn report(&self) -> Value {
        json!({"first":self.first,"first_deferred":self.delayed,
        "raw_draft_rewrites":self.rewrites[0],"presented_draft_rewrites":self.rewrites[1],
        "raw_draft_shrinks":self.shorter[0],"presented_draft_shrinks":self.shorter[1],
        "wrong_final":self.final_mismatch})
    }
}

#[derive(Default)]
pub struct Trace {
    events: Vec<(u64, Pair)>,
    peak: usize,
    paints: Vec<u64>,
}
impl Trace {
    pub fn sample(&mut self, t: u64, rows: &std::collections::VecDeque<Pair>) -> bool {
        let n = self.events.len();
        self.peak = self
            .peak
            .max(rows.iter().filter(|p| p.committed && !p.complete).count());
        for p in rows.iter().rev().take(8.max(self.peak + 2)) {
            if self
                .events
                .iter()
                .rev()
                .find(|e| e.1.id == p.id)
                .is_none_or(|e| {
                    e.1.revision != p.revision
                        || e.1.displayed_revision != p.displayed_revision
                        || e.1.translated != p.translated
                        || e.1.complete != p.complete
                })
            {
                self.events.push((t, p.clone()));
            }
        }
        self.events.len() != n
    }
    pub fn painted(&mut self, us: u64) {
        if let Some(last) = self.events.last() {
            let t = last.0;
            for e in self.events.iter_mut().rev().take_while(|e| e.0 == t) {
                e.0 += us / 1000;
            }
        }
        self.paints.push(us);
    }
    pub fn report(self, video: &Video) -> Result<Value> {
        let first = video.played.get().context("未播放")?;
        let origin = video.epoch.get().context("无回环时钟")?;
        let mut rows: Vec<_> = self.events.iter().filter(|(_, p)| p.complete).collect();
        rows.sort_by_key(|(_, p)| p.id);
        ensure!(!rows.is_empty(), "没有定稿字幕");
        let mut delays = vec![];
        let mut mt = vec![];
        let mut lengths = vec![];
        let mut corrections = 0;
        let mut read_speed = Vec::new();
        let score = crate::alignment::score(&video.path, video.seconds, &self.events, &rows);
        // Local review of explicitly selected benchmark material only. Never
        // include transcripts in regular metrics, live sessions or diagnostics.
        if let Some(path) = std::env::var_os("WHICC_TEST_REVIEW") {
            let file = std::fs::File::create_new(path)?;
            serde_json::to_writer(std::io::BufWriter::new(file), &rows)?;
        }
        let finalized = rows.iter().map(|(_, p)| p.clone()).collect();
        let runs = crate::reading::visual_runs(&finalized, 0);
        let mut missing = 0;
        let mut summaries = vec![];
        for (end, p) in &rows {
            let group: Vec<_> = self.events.iter().filter(|e| e.1.id == p.id).collect();
            let start = group[0].0;
            if let Some(next) = rows.iter().find(|(_, other)| other.id > p.id) {
                let ms = next.0.saturating_sub(*end);
                if let Some(rate) = (p.translated.chars().count() as u64 * 1000).checked_div(ms) {
                    read_speed.push(rate);
                }
            }
            let translated = group.iter().find(|e| !e.1.translated.is_empty()).unwrap().0;
            let committed = group.iter().find(|e| e.1.committed).unwrap().0;
            corrections += group
                .windows(2)
                .filter(|w| !w[1].1.source.starts_with(&w[0].1.source))
                .count();
            delays.push(translated - start);
            mt.push(*end - committed);
            lengths.push(p.source.chars().count() as u64);
            if translated >= committed {
                missing += 1;
            }
            summaries.push(json!({"id":p.id,"source_ms":start,"translation_ms":translated,"commit_ms":committed,"done_ms":end,"chars":p.source.chars().count(),"target_chars":p.translated.chars().count(),"sentence_end":p.source.ends_with(['.','?','!','。','？','！'])}));
        }
        Ok(
            json!({"process_loopback":std::env::var_os("WHICC_TEST_PROCESS").is_some(),"alignment":score,"seconds":video.seconds,"format":video.format.get(),"render_to_capture_ms":origin.duration_since(*first).as_millis().saturating_sub(700),
            "pilot_ufs":f32::from_bits(video.pilot.load(Ordering::Relaxed))*1e6,"underruns":video.underruns.load(Ordering::Relaxed),"blocks":video.blocks.load(Ordering::Relaxed),
            "pairs":rows.len(),"visual_runs":runs.len(),"translation_chars_per_next_commit_second":stats(read_speed),"peak_waiting":self.peak,"updates":self.paints.len(),"paint_us":stats(self.paints),"first_translation_after_source_ms":stats(delays),"translation_after_commit_ms":stats(mt),"chars":stats(lengths),"no_preview":missing,"corrections":corrections,"segments":summaries}),
        )
    }
}
fn stats(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let q = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
    json!({"p50":q(50),"p95":q(95),"max":q(100)})
}
