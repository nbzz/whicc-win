//! One JSON request on stdin, one redacted response on stdout.
use crate::{
    providers::{self, Profile},
    ui::config_file,
    Backend, Settings,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};

pub fn lock(writer: bool) -> Result<fs::File> {
    let path = config_file();
    fs::create_dir_all(path.parent().unwrap())?;
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    if writer {
        f.try_lock()
    } else {
        f.try_lock_shared()
    }
    .context("settings busy; exit whicc before applying changes")?;
    Ok(f)
}
pub fn persist(s: &Settings) -> Result<()> {
    let path = config_file();
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Inspect,
    Default,
    SetKey {
        backend: Backend,
        base: String,
        key: String,
    },
    DeleteKey {
        backend: Backend,
        base: String,
    },
    Configure {
        backend: Backend,
        base: Option<String>,
        model: Option<String>,
        key: Option<String>,
        engine: Option<PathBuf>,
        weights: Option<PathBuf>,
        asr: Option<PathBuf>,
        source: Option<String>,
        target: Option<String>,
        mode: Option<crate::captions::Mode>,
        ui_language: Option<String>,
    },
}
pub fn validate_path(p: &std::path::Path, engine: bool) -> Result<()> {
    ensure!(
        p.is_absolute() && p.is_file(),
        "expected existing absolute file"
    );
    if engine {
        ensure!(
            p.file_name()
                .unwrap_or_default()
                .eq_ignore_ascii_case("llama-server.exe"),
            "expected llama-server.exe"
        )
    } else {
        ensure!(
            p.extension()
                .unwrap_or_default()
                .eq_ignore_ascii_case("gguf"),
            "expected GGUF"
        )
    }
    Ok(())
}
fn check_key(b: Backend, k: &str) -> Result<()> {
    ensure!(
        b.accepts_key() && providers::valid_key(k) && !k.contains("://"),
        "invalid API key"
    );
    Ok(())
}
fn named_file(paths: impl IntoIterator<Item = PathBuf>, name: &str) -> Option<PathBuf> {
    paths.into_iter().find(|p| {
        p.is_absolute()
            && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name))
            && p.is_file()
    })
}
fn default_profile(s: &mut Settings) -> Result<Value> {
    use crate::models;
    ensure!(
        std::env::var_os("WHICC_ASR_WORKER").is_none(),
        "unset WHICC_ASR_WORKER to use Nemotron"
    );
    let asr = named_file(
        [
            models::model_file(models::ASR),
            s.asr_file(),
            crate::asr::weights(),
        ],
        models::ASR,
    );
    let weights = named_file(
        models::configured_file(models::HY_7B)
            .into_iter()
            .chain(std::iter::once(s.mt_file()))
            .chain(models::options(s)),
        models::HY_7B,
    );
    let engine = named_file(
        s.engine().into_iter().chain(models::server()),
        "llama-server.exe",
    );
    let mut missing = vec![];
    if crate::models::diagnose(s)["nemo_runtime"] != true {
        missing.push("-Runtime");
    }
    if asr.is_none() {
        missing.push("-AsrModel");
    }
    if engine.is_none() {
        missing.push("-Llama");
    }
    if weights.is_none() {
        missing.push("-TranslationModel 7B");
    }
    ensure!(
        missing.is_empty(),
        "Missing components. Install-Whicc.ps1 {}",
        missing.join(" ")
    );
    s.backend = Backend::Local;
    s.cpu = false;
    s.asr_path = asr;
    s.mt_path = weights;
    s.engine_path = engine;
    let result = json!({"ok":true,"backend":s.backend,"device":"CUDA","asr":s.asr_path,"weights":s.mt_path,"engine":s.engine_path});
    persist(s)?;
    Ok(result)
}
fn handle(input: &[u8]) -> Result<Value> {
    let request: Request = serde_json::from_slice(input)
        .map_err(|_| anyhow::anyhow!("invalid request; see INSTALL.md"))?;
    let _lock = lock(!matches!(request, Request::Inspect))?;
    let path = config_file();
    let mut s: Settings = if path.try_exists()? {
        serde_json::from_slice(&fs::read(&path)?)
            .map_err(|_| anyhow::anyhow!("invalid settings"))?
    } else {
        Settings::default()
    };
    match request {
        Request::Default => return default_profile(&mut s),
        Request::Inspect => {
            let services = Backend::ALL
                .iter()
                .filter(|b| b.api())
                .map(|&b| json!({"backend":b,"profile":b.profile(&s)}))
                .collect::<Vec<_>>();
            let keys = providers::credentials().ok();
            return Ok(
                json!({"ok":true,"backend":s.backend,"device":if s.cpu{"CPU"}else{"CUDA"},"services":services,"vault_available":keys.is_some(),"credentials":keys,"engine":s.engine(),"weights":s.mt_file(),"asr":s.asr_file(),"source":s.language,"target":s.target,"mode":s.mode,"ui_language":s.ui_language}),
            );
        }
        Request::SetKey {
            backend: b,
            base,
            key,
        } => {
            check_key(b, &key)?;
            let p = Profile {
                base: Profile::input_base(&base, b)?,
                model: String::new(),
            };
            b.save_key(&p, &key)?;
        }
        Request::DeleteKey { backend: b, base } => {
            ensure!(b.accepts_key(), "provider has no keys");
            let p = Profile {
                base: Profile::input_base(&base, b)?,
                model: String::new(),
            };
            if s.backend == b && b.profile(&s).base == p.base && p.needs_key(b) {
                ensure!(b.saved_key(&p).is_some(), "key not found");
                s.backend = Backend::Local;
                persist(&s)?;
            }
            b.remove_key(&p)?;
        }
        Request::Configure {
            backend: b,
            base,
            model,
            key,
            engine,
            weights,
            asr,
            source,
            target,
            mode,
            ui_language,
        } => {
            for (v, dest, is_engine) in [
                (engine, &mut s.engine_path, true),
                (weights, &mut s.mt_path, false),
                (asr, &mut s.asr_path, false),
            ] {
                if let Some(p) = v {
                    if p.as_os_str().is_empty() {
                        *dest = None
                    } else {
                        validate_path(&p, is_engine)?;
                        *dest = Some(p);
                    }
                }
            }
            if let Some(t) = target {
                s.target = crate::locales::TARGETS
                    .iter()
                    .find(|l| l.0 == t || l.1 == t)
                    .context("invalid target")?
                    .0
                    .into();
            }
            if let Some(l) = source {
                ensure!(
                    crate::locales::SOURCES.iter().any(|it| it.1 == l),
                    "invalid source"
                );
                s.language = l;
            }
            if let Some(m) = mode {
                s.mode = m;
            }
            if let Some(l) = ui_language {
                ensure!(crate::i18n::valid(&l), "invalid UI language");
                s.ui_language = l;
            }
            s.backend = b;
            if b.api() {
                let mut p = b.profile(&s);
                if let Some(v) = base {
                    p.base = Profile::input_base(&v, b)?;
                }
                if let Some(m) = model {
                    ensure!(!b.deepl() && b != Backend::Bilibili, "fixed model");
                    p.model = m;
                }
                p.validate(b)?;
                if b.deepl() {
                    providers::deepl_language(&s.target)?;
                }
                if let Some(k) = &key {
                    check_key(b, k)?;
                    b.save_key(&p, k)?;
                } else {
                    ensure!(
                        !p.needs_key(b) || b.saved_key(&p).is_some(),
                        "missing key for address"
                    );
                }
                s.profiles.insert(b, p);
            } else {
                ensure!(
                    base.is_none() && model.is_none() && key.is_none(),
                    "local uses engine and weights"
                );
            }
            persist(&s)?;
        }
    }
    Ok(json!({"ok":true,"backend":s.backend}))
}
pub fn run() -> ! {
    let mut buf = Vec::new();
    let r = std::io::stdin()
        .take(65537)
        .read_to_end(&mut buf)
        .map_err(anyhow::Error::from)
        .and_then(|n| {
            ensure!(n <= 65536, "request too large");
            handle(&buf)
        });
    buf.fill(0);
    let failed = r.is_err();
    let out = r.unwrap_or_else(|e| json!({"ok":false,"error":e.to_string()}));
    let _ = writeln!(std::io::stdout(), "{out}");
    std::process::exit(if failed { 1 } else { 0 });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_input_and_web_keys_are_redacted() {
        let secret = "https://example.invalid/?k=private-test";
        assert!(check_key(Backend::Magpie, secret).is_err());
        assert!(!handle(br#"{"op":"configure","backend":"private-test"}"#)
            .unwrap_err()
            .to_string()
            .contains("private-test"));
        assert!(serde_json::from_str::<Request>(
            r#"{"op":"configure","backend":"Studio","typo":"x"}"#
        )
        .is_err());
    }
}
