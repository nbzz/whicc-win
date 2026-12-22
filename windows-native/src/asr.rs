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
        let mut bytes = [0u8; 1280 * 4];
        let mut force = false;
        let mut pcm = [0f32; 1280];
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
            if used > 0 {
                for (slot, data) in pcm.iter_mut().zip(bytes[..used].as_chunks::<4>().0) {
                    *slot = f32::from_le_bytes(*data);
                }
                api.check((api.stream_push_f32)(
                    rec.stream,
                    pcm.as_ptr(),
                    used / 4,
                    16000,
                ))?;
            }
            if used < bytes.len() {
                api.check((api.stream_finish)(rec.stream))?;
            } else if force {
                api.check((api.stream_force_endpoint)(rec.stream))?;
                force = false;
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
                // Display boundaries do not reset the decoder. Bound only
                // exceptionally long uninterrupted acoustic streams.
                force = !done && text.chars().count() >= 1200;
                if done || !text.is_empty() {
                    message(if done { "final" } else { "draft" }, &text)?;
                }
            }
            if used < bytes.len() {
                break;
            }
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
