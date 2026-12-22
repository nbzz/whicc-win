//! Known locations only. Model paths selected explicitly in the UI take
//! precedence. Never search the working directory for executable files.
use crate::{resource, root, Settings};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub const ASR: &str = "nemotron-3.5-asr-streaming-0.6b.q8_0.gguf";
pub const HY_7B: &str = "Hy-MT3-7B-Q8_0.gguf";
const SIZES: [&str; 2] = ["7B", "1.8B"];
pub fn backend_dir() -> PathBuf {
    PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default())
        .join(".lmstudio/extensions/backends")
}

pub fn server() -> Option<PathBuf> {
    if let Some(p) = env::var_os("WHICC_LLAMA") {
        return Some(p.into());
    }
    if let Some(p) = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("runtime/llama/llama-server.exe")))
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let base = backend_dir();
    if !base.is_absolute() {
        return None;
    }
    fs::read_dir(base)
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("llama.cpp-win-x86_64-nvidia-cuda12-")
        })
        .map(|e| e.path().join("llama-server.exe"))
        .filter(|p| p.is_file())
        .max()
}
pub fn configured_file(name: &str) -> Option<PathBuf> {
    let path = fs::read_to_string(resource("model-dir.txt")).ok()?;
    let dir = Path::new(path.trim());
    let file = dir.join(name);
    (dir.is_absolute() && file.is_file()).then_some(file)
}

pub fn model_file(name: &str) -> PathBuf {
    configured_file(name).unwrap_or_else(|| resource("models").join(name))
}

fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(p) = env::var_os("WHICC_GGUF") {
        paths.push(p.into());
    }
    for size in SIZES {
        let name = format!("Hy-MT3-{size}-Q8_0.gguf");
        let local = model_file(&name);
        let studio = PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default())
            .join(".lmstudio/models/tencent")
            .join(format!("Hy-MT3-{size}-GGUF"))
            .join(&name);
        for p in [local, studio, root().join("build/simul").join(&name)] {
            if p.is_file() && !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    paths
}
pub fn preferred() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        candidates()
            .into_iter()
            .next()
            .unwrap_or_else(|| model_file(HY_7B))
    })
    .clone()
}
pub fn options(s: &Settings) -> Vec<PathBuf> {
    let mut paths = candidates();
    let chosen = s.mt_file();
    if !paths.contains(&chosen) {
        paths.push(chosen);
    }
    paths
}
pub fn name(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace("-Q8_0", " · Q8")
}
pub fn diagnose(s: &Settings) -> serde_json::Value {
    let custom = env::var_os("WHICC_ASR_WORKER").map(PathBuf::from);
    let asr_path = s.asr_file();
    let mt = s.mt_file();
    let runtime = crate::service::path("WHICC_NEMO", resource("runtime/nemo/bin"))
        .join("nemo_speech_asr_c.dll");
    let asr = custom
        .as_ref()
        .map_or_else(|| asr_path.is_file() && runtime.is_file(), |w| w.is_file());
    let llama = s.engine().is_some_and(|p| p.is_file());
    let fonts = [
        "NotoSansSC.ttf",
        "Inter.ttf",
        "MaterialIcons-Regular.ttf",
        "fa-solid-900.ttf",
    ]
    .iter()
    .all(|file| resource("assets").join(file).is_file());
    serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"fonts":fonts,"asr_worker":custom.is_some(),"asr_file":asr_path.is_file(),"nemo_runtime":runtime.is_file(),
        "translation_model":name(&mt),"translation_file":mt.is_file(),"llama_server":llama,"original_files_ready":asr&&fonts,"bilingual_files_ready":asr&&fonts&&mt.is_file()&&llama})
}

// Copy a GGUF into a new file. Keep the source intact on every outcome.
pub fn copy_weights(
    src: &Path,
    dst: &Path,
    progress: &std::sync::atomic::AtomicU8,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    let mut input = fs::OpenOptions::new().read(true).share_mode(1).open(src)?;
    let size = input.metadata()?.len();
    if size < 4
        || !dst
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
    {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(dst)?;
    let result = (|| {
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut n = 0;
        loop {
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            if n == 0 && buffer.get(..4) != Some(b"GGUF") {
                return Err(Error::from(ErrorKind::InvalidData));
            }
            out.write_all(&buffer[..count])?;
            n += count as u64;
            progress.store(
                (n * 100 / size).min(99) as u8,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        out.sync_all()?;
        if n != size || out.metadata()?.len() != size {
            return Err(Error::from(ErrorKind::UnexpectedEof));
        }
        Ok(())
    })();
    drop(out);
    if result.is_err() {
        let _ = fs::remove_file(dst);
    }
    result
}
#[cfg(test)]
#[test]
fn copy_never_overwrites_or_removes_the_source() {
    let dir = env::temp_dir().join(format!("whicc-copy-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let src = dir.join("original.gguf");
    let dest = dir.join("new.gguf");
    let progress = std::sync::atomic::AtomicU8::new(0);
    fs::write(&src, b"GGUF example").unwrap();
    copy_weights(&src, &dest, &progress).unwrap();
    assert_eq!(fs::read(&src).unwrap(), fs::read(&dest).unwrap());
    assert!(copy_weights(&src, &dest, &progress).is_err());
    assert!(copy_weights(&src, &src, &progress).is_err());
    fs::remove_file(&dest).unwrap();
    fs::remove_file(&src).unwrap();
    fs::remove_dir(dir).unwrap();
}
