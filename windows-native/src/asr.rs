//! Native ASR worker. The ABI below is from NeMo Speech 0.3.1's release
//! include/nemo_speech/asr.h, not the potentially different main branch.
//! Only the worker process loads CUDA. A new session gets a fresh context.
use anyhow::{ensure, Context, Result};
use std::{
    env,
    ffi::{c_char, c_void, CStr, CString},
    io::{self, Read, Write},
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::System::LibraryLoader::*;
type Handle = *mut c_void;
#[repr(C)]
struct Backend {
    size: usize,
    gpu: i32,
}
#[repr(C)]
struct Model {
    size: usize,
    path: *const c_char,
    name: *const c_char,
}
#[repr(C)]
struct Streaming {
    size: usize,
    chunk: f32,
    left: f32,
    right: f32,
    lookahead: i32,
}
#[repr(C)]
struct Endpoint {
    size: usize,
    enabled: bool,
    vad: bool,
    stop_ms: i32,
}
#[repr(C)]
struct Config {
    size: usize,
    backend: *const Backend,
    model: *const Model,
    streaming: *const Streaming,
    decoder: Handle,
    vad: Handle,
    endpoint: *const Endpoint,
    post: Handle,
    diar: Handle,
    batching: Handle,
    salm: Handle,
}
#[repr(C)]
struct Options {
    size: usize,
    request: *const c_char,
    language: *const c_char,
    interim: bool,
    times: bool,
    punctuation: bool,
    verbatim: bool,
    filter: bool,
    stop_ms: i32,
    contexts: Handle,
    count: usize,
    alternatives: i32,
    diarization: bool,
    speakers: i32,
}

// The library is held until process exit. No native pointers escape this module.
macro_rules! bindings{
    ($($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api { $($name:unsafe extern "C" fn($($arg),*) -> $ret,)+ }
        impl Api {
            unsafe fn load()->Result<Self>{
                let dll=crate::service::path("WHICC_NEMO",crate::resource("runtime/nemo/bin"))
                    .join("nemo_speech_asr_c.dll");
                let path:Vec<_>=dll.to_string_lossy().encode_utf16().chain([0]).collect();
                let lib=LoadLibraryExW(path.as_ptr(),null_mut(),LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
                if lib.is_null() {return Err(io::Error::last_os_error()).context(crate::i18n::error("error.library"));}
                Ok(Self{$($name:{
                    let address=GetProcAddress(lib,concat!("nemo_speech_asr_",stringify!($name),"\0").as_ptr())
                        .context(format!("{} · {}",crate::i18n::error("error.api"),stringify!($name)))?;
                    std::mem::transmute::<unsafe extern "system" fn()->isize,unsafe extern "C" fn($($arg),*)->$ret>(address)
                },)+})
            }
        }
    }
}
bindings! {
    create(*const Config,*mut Handle)->i32;
    destroy(Handle)->();
    streaming_recognize(Handle,*const Options,*mut Handle)->i32;
    stream_push_f32(Handle,*const f32,usize,i32)->i32;
    stream_next(Handle,*mut Handle)->i32;
    stream_force_endpoint(Handle)->i32;
    stream_finish(Handle)->i32;
    stream_close(Handle)->();
    result_is_final(Handle)->bool;
    result_transcript(Handle,usize)->*const c_char;
    result_destroy(Handle)->();
    last_error()->*const c_char;
}
struct Recognizer {
    api: Api,
    model: Handle,
    stream: Handle,
}
impl Drop for Recognizer {
    fn drop(&mut self) {
        unsafe {
            if !self.stream.is_null() {
                (self.api.stream_close)(self.stream);
            }
            if !self.model.is_null() {
                (self.api.destroy)(self.model);
            }
        }
    }
}
impl Api {
    fn check(&self, status: i32) -> Result<()> {
        if status != 0 {
            let p = unsafe { (self.last_error)() };
            let msg = if p.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            };
            anyhow::bail!("NeMo {status} · {msg}");
        }
        Ok(())
    }
}

fn message(kind: &str, text: &str) -> Result<()> {
    let mut w = io::stdout().lock();
    writeln!(w, "{}", serde_json::json!({"kind":kind,"text":text}))?;
    w.flush()?;
    Ok(())
}

pub fn weights() -> PathBuf {
    let local = crate::models::model_file(crate::models::ASR);
    crate::service::path(
        "WHICC_ASR",
        if local.is_file() {
            local
        } else {
            PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("whicc/models/nvidia--nemotron-3.5-asr-streaming-0.6b")
                .join(crate::models::ASR)
        },
    )
}

// NeMo can finalize a phrase on token silence even while speech continues.
// Keep only a short suffix for that case. A real pause uses a clean split.
const QUIET_MS: usize = 750;
const TAIL_SAMPLES: usize = 800 * 16;

#[derive(Default)]
struct Progress {
    last: String,
    unchanged: usize,
    endpoint: bool,
}
impl Progress {
    fn update(&mut self, text: &str, done: bool) {
        if !text.is_empty() {
            self.endpoint = done;
            if self.last != text {
                self.last.clear();
                self.last.push_str(text);
                self.unchanged = 0;
            }
        }
    }

    // Ignore forced splits and short utterances
    // unless a natural endpoint actually follows a sustained decoding stall.
    fn recovery_len(&self, elapsed: usize, available: usize) -> usize {
        if !self.endpoint || elapsed <= 16000 || self.unchanged < 480 * 16 {
            return 0;
        }
        // A token becomes visible after its audio. Keep up to one 320 ms
        // inference step of preceding audio for the onset of the next word.
        available
            .min(self.unchanged.saturating_add(320 * 16))
            .min(TAIL_SAMPLES)
    }
}

#[derive(Default)]
struct Pause {
    peak_power: f32,
    quiet: usize,
    deep_quiet: usize,
    zeroes: usize,
    elapsed: usize,
}
impl Pause {
    fn observe(&mut self, packet: &[f32]) -> Option<usize> {
        for (i, frame) in packet.chunks(160).enumerate() {
            let power = frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32;
            self.elapsed += frame.len();
            self.peak_power = power.max(self.peak_power * 0.994);
            self.deep_quiet = if power <= self.peak_power * 0.0001 {
                self.deep_quiet + frame.len()
            } else {
                0
            };
            self.zeroes = if power == 0. {
                self.zeroes + frame.len()
            } else {
                0
            };
            self.quiet = if power <= self.peak_power * 0.0016 {
                self.quiet + frame.len()
            } else {
                0
            };
            // Allow a sustained quiet interval for soft word endings.
            // A digital cut can be much shorter than a natural pause.
            if self.elapsed >= 16000
                && self.peak_power > 0.
                && (self.quiet >= QUIET_MS * 16
                    || self.deep_quiet >= 520 * 16
                    || self.zeroes >= 50 * 16)
            {
                return Some(i * 160 + frame.len());
            }
        }
        None
    }
}

#[derive(Default)]
struct StreamState {
    pause: Pause,
    progress: Progress,
    recognized: bool,
    force: bool,
    after_pause: bool,
    padding: usize,
    peak: f32,
}

impl StreamState {
    // Give very faint sources some headroom at the beginning of a fresh
    // stream. Only reduce gain as louder audio arrives. Never look ahead,
    // clip, or change the level used to detect pauses or drive the meter.
    fn gain(&mut self, samples: &[f32]) -> f32 {
        self.peak = samples
            .iter()
            .copied()
            .map(f32::abs)
            .fold(self.peak, f32::max);
        (0.8 / self.peak.max(0.1)).max(1.)
    }

    fn skip_padding(&self, samples: &[f32], finish: bool) -> bool {
        self.after_pause && !finish && samples.iter().all(|&x| x == 0.)
    }

    // SAFETY: rec must own an open stream. A finished stream is drained
    // here and must be closed before pushing any more audio.
    unsafe fn push(&mut self, rec: &Recognizer, samples: &[f32], finish: bool) -> Result<()> {
        if self.skip_padding(samples, finish) {
            self.padding = (self.padding + samples.len()).min(1280);
            return Ok(());
        }
        self.after_pause = false;
        let api = &rec.api;
        unsafe {
            if !samples.is_empty() {
                // Retain up to one 80 ms encoder frame of real silence for
                // onset context. Audio has already arrived, so no extra wait.
                if self.padding != 0 {
                    let zeros = [0f32; 1280];
                    api.check((api.stream_push_f32)(
                        rec.stream,
                        zeros.as_ptr(),
                        self.padding,
                        16000,
                    ))?;
                    self.padding = 0;
                }
                let gain = self.gain(samples);
                let mut boosted = [0.; crate::audio::BLOCK];
                let samples = if gain > 1. {
                    for (v, &s) in boosted.iter_mut().zip(samples) {
                        *v = s * gain;
                    }
                    &boosted[..samples.len()]
                } else {
                    samples
                };
                api.check((api.stream_push_f32)(
                    rec.stream,
                    samples.as_ptr(),
                    samples.len(),
                    16000,
                ))?;
            }
            let forced = self.force;
            if finish {
                api.check((api.stream_finish)(rec.stream))?;
            } else if self.force {
                api.check((api.stream_force_endpoint)(rec.stream))?;
                self.force = false;
            }
            loop {
                let mut result = null_mut();
                api.check((api.stream_next)(rec.stream, &mut result))?;
                if result.is_null() {
                    break;
                }
                let done = (api.result_is_final)(result);
                let ptr = (api.result_transcript)(result, 0);
                let text = if ptr.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().trim().to_owned()
                };
                (api.result_destroy)(result);
                self.force = !done && text.chars().count() >= 1200;
                self.recognized |= !text.is_empty();
                self.progress.update(&text, done && !forced && !finish);
                if done || !text.is_empty() {
                    message(if done { "final" } else { "draft" }, &text)?;
                }
            }
        }
        Ok(())
    }
}

fn recognize(language: &str, gpu: i32) -> Result<()> {
    let path = weights();
    ensure!(path.is_file(), crate::i18n::error("error.asr_file"));
    let filename = CString::new(path.to_string_lossy().as_bytes())?;
    let locale = CString::new(language)?;
    let backend = Backend {
        size: size_of::<Backend>(),
        gpu,
    };
    let model = Model {
        size: size_of::<Model>(),
        path: filename.as_ptr(),
        name: null(),
    };
    let endpoint = Endpoint {
        size: size_of::<Endpoint>(),
        enabled: true,
        vad: false,
        stop_ms: 750,
    };
    let streaming = Streaming {
        size: size_of::<Streaming>(),
        chunk: 0.32,
        left: 0.0,
        right: 0.0,
        lookahead: env::var("WHICC_RIGHT_CONTEXT")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|n| matches!(n, 0 | 1 | 3 | 6))
            .unwrap_or(3),
    };
    let config = Config {
        size: size_of::<Config>(),
        backend: &backend,
        model: &model,
        streaming: &streaming,
        endpoint: &endpoint,
        decoder: null_mut(),
        vad: null_mut(),
        post: null_mut(),
        diar: null_mut(),
        batching: null_mut(),
        salm: null_mut(),
    };
    let opts = Options {
        size: size_of::<Options>(),
        request: null(),
        language: locale.as_ptr(),
        interim: true,
        times: false,
        punctuation: true,
        verbatim: false,
        filter: false,
        stop_ms: 750,
        contexts: null_mut(),
        count: 0,
        alternatives: 1,
        diarization: false,
        speakers: 0,
    };
    // SAFETY: configs and their C strings outlive recognizer and stream; every
    // result is copied before destruction. All calls occur on this thread.
    unsafe {
        let mut rec = Recognizer {
            api: Api::load()?,
            model: null_mut(),
            stream: null_mut(),
        };
        let api = &rec.api;
        api.check((api.create)(&config, &mut rec.model))?;
        api.check((api.streaming_recognize)(rec.model, &opts, &mut rec.stream))?;
        // CUDA may compile kernels on the first real push. Capture starts at
        // "ready", so exercise the streaming path on a disposable stream first.
        if gpu >= 0 {
            let silence = [0f32; 1280];
            for step in 0..=12 {
                if step == 12 {
                    api.check((api.stream_finish)(rec.stream))?;
                } else {
                    api.check((api.stream_push_f32)(
                        rec.stream,
                        silence.as_ptr(),
                        silence.len(),
                        16000,
                    ))?;
                }
                loop {
                    let mut result = null_mut();
                    api.check((api.stream_next)(rec.stream, &mut result))?;
                    if result.is_null() {
                        break;
                    }
                    (api.result_destroy)(result);
                }
            }
            (api.stream_close)(rec.stream);
            rec.stream = null_mut();
            api.check((api.streaming_recognize)(rec.model, &opts, &mut rec.stream))?;
        }
        message("ready", if gpu < 0 { "cpu" } else { "cuda" })?;
        let mut input = io::stdin().lock();
        let mut bytes = [0u8; crate::audio::BLOCK * 4];
        let mut pcm = [0f32; crate::audio::BLOCK];
        let mut history =
            std::collections::VecDeque::with_capacity(TAIL_SAMPLES + crate::audio::BLOCK);
        let mut state = StreamState::default();
        loop {
            let mut used = 0;
            while used < bytes.len() {
                let n = input.read(&mut bytes[used..])?;
                if n == 0 {
                    break;
                }
                used += n;
            }
            ensure!(used % 4 == 0, crate::i18n::error("error.frame"));
            for (slot, data) in pcm.iter_mut().zip(bytes[..used].as_chunks::<4>().0) {
                *slot = f32::from_le_bytes(*data);
            }
            let eof = used < bytes.len();
            let samples = &pcm[..used / 4];
            let split = if state.recognized && !eof {
                state.pause.observe(samples)
            } else {
                None
            };
            let end = split.unwrap_or(samples.len());
            state.progress.unchanged += end;
            state.push(&rec, &samples[..end], eof || split.is_some())?;
            if eof {
                break;
            }

            let next = if split.is_some() {
                &samples[end..]
            } else {
                // No lookahead. Count time in delivered samples, never wall
                // time, so pausing capture cannot trigger a replay.
                history.extend(samples.iter().copied());
                history.drain(..history.len().saturating_sub(TAIL_SAMPLES));
                let n = state
                    .progress
                    .recovery_len(state.pause.elapsed, history.len());
                if n == 0 {
                    continue;
                }
                let start = history.len() - n;
                &history.make_contiguous()[start..]
            };
            (api.stream_close)(rec.stream);
            rec.stream = null_mut();
            api.check((api.streaming_recognize)(rec.model, &opts, &mut rec.stream))?;
            state = StreamState {
                after_pause: split.is_some(),
                ..Default::default()
            };
            // Feed the suffix only once. Do not append it to history again.
            for frame in next.chunks(crate::audio::BLOCK) {
                state.push(&rec, frame, false)?;
            }
            history.clear();
        }
    }
    message("end", "")
}

pub fn worker(language: &str, gpu: i32) {
    if let Err(e) = recognize(language, gpu) {
        let _ = message("error", &format!("{e:#}"));
        std::process::exit(1);
    }
}
#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;
    #[test]
    fn hard_cut_splits_inside_packet_without_clipping_next_voice() {
        let mut p = Pause::default();
        assert_eq!(p.observe(&[0.3; 16000]), None);
        assert_eq!(p.observe(&[0.; 640]), None);
        let mut packet = [0.; 320];
        packet[160..].fill(0.02);
        let boundary = p.observe(&packet).unwrap();
        assert_eq!(&packet[boundary..], &[0.02; 160]);
    }

    #[test]
    fn natural_pause_requires_sustained_relative_quiet() {
        let mut p = Pause::default();
        assert_eq!(p.observe(&[0.25; 16000]), None);
        assert_eq!(p.observe(&[0.004; (QUIET_MS - 10) * 16]), None);
        assert_eq!(p.observe(&[0.1; 160]), None);
        assert_eq!(p.observe(&[0.002; QUIET_MS * 16]), Some(QUIET_MS * 16));
    }

    #[test]
    fn short_speech_and_idle_stream_do_not_reset_repeatedly() {
        let mut p = Pause::default();
        assert_eq!(p.observe(&[0.; 32000]), None);
        let mut p = Pause::default();
        assert_eq!(p.observe(&[0.1; 6400]), None);
        assert_eq!(p.observe(&[0.; 1600]), None);
    }

    #[test]
    fn only_skip_all_zero_padding_after_pause() {
        let mut s = StreamState::default();
        assert!(!s.skip_padding(&[0.; 320], false));
        s.after_pause = true;
        assert!(s.skip_padding(&[0.; 320], false));
        assert!(!s.skip_padding(&[0., 1e-9], false));
        assert!(!s.skip_padding(&[], true));
    }

    #[test]
    fn faint_input_has_bounded_gain_without_clipping_or_pumping() {
        let mut s = StreamState::default();
        assert_eq!(s.gain(&[0.]), 8.);
        assert_eq!(s.gain(&[0.003]), 8.);
        assert_eq!(s.gain(&[-0.4]), 2.);
        assert_eq!(s.gain(&[0.01]), 2.);
        assert_eq!(s.gain(&[1.]), 1.);
    }

    #[test]
    fn replay_only_covers_stalled_audio_after_a_native_endpoint() {
        let mut progress = Progress::default();
        progress.update("hello", false);
        progress.unchanged = 600 * 16;
        progress.update("hello", false);
        assert_eq!(progress.recovery_len(32000, 32000), 0);
        progress.update("hello", true);
        assert_eq!(progress.recovery_len(32000, 32000), TAIL_SAMPLES);
        assert_eq!(progress.recovery_len(32000, 320), 320);
        assert_eq!(progress.recovery_len(16000, 32000), 0);
        progress.unchanged = 32000;
        assert_eq!(progress.recovery_len(32000, 32000), TAIL_SAMPLES);
        progress.update("hola", false);
        assert_eq!(progress.recovery_len(32000, 32000), 0);
        assert_eq!(progress.unchanged, 0);
    }

    #[test]
    fn final_revision_or_short_gap_never_replays_the_last_word() {
        let mut progress = Progress::default();
        progress.update("good", false);
        progress.unchanged = 32000;
        progress.update("goodbye", true);
        assert_eq!(progress.recovery_len(32000, 32000), 0);
        progress.unchanged = 3200;
        assert_eq!(progress.recovery_len(32000, 32000), 0);
    }

    // Win64 layout from the pinned 0.3.1 header. Newer revisions of the
    // public header may add fields. Update both sides with the pinned DLL.
    #[test]
    fn release_abi() {
        use std::mem::offset_of;
        assert_eq!(size_of::<Backend>(), 16);
        assert_eq!(size_of::<Model>(), 24);
        assert_eq!(size_of::<Streaming>(), 24);
        assert_eq!(size_of::<Endpoint>(), 16);
        assert_eq!(size_of::<Config>(), 88);
        assert_eq!(offset_of!(Config, endpoint), 48);
        assert_eq!(offset_of!(Options, stop_ms), 32);
        assert_eq!(offset_of!(Options, contexts), 40);
        assert_eq!(size_of::<Options>(), 72);
    }
}
