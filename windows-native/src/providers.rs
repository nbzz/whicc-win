use crate::{
    i18n::{error, tr},
    Settings,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Security::Credentials::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Backend {
    #[default]
    Local,
    Studio,
    Ollama,
    Magpie,
    Bilibili,
    DeepSeek,
    Qwen,
    Kimi,
    SiliconFlow,
    OpenAI,
    Gemini,
    OpenRouter,
    DeepLFree,
    DeepLPro,
    Custom,
}
use Backend::*;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub model: String,
    pub base: String,
}

impl Backend {
    pub const ALL: &'static [Self] = &[
        Local,
        Studio,
        Ollama,
        Magpie,
        Bilibili,
        DeepSeek,
        Qwen,
        Kimi,
        SiliconFlow,
        OpenAI,
        Gemini,
        OpenRouter,
        DeepLFree,
        DeepLPro,
        Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Local => tr("mt.local"),
            Studio => "LM Studio",
            Ollama => "Ollama",
            Magpie => "Magpie",
            Bilibili => tr("api.bili"),
            DeepSeek => "DeepSeek",
            Qwen => "Qwen · DashScope",
            Kimi => "Kimi · Moonshot",
            SiliconFlow => "SiliconFlow",
            OpenAI => "OpenAI",
            Gemini => "Google Gemini",
            OpenRouter => "OpenRouter",
            DeepLFree => "DeepL API Free",
            DeepLPro => "DeepL API Pro",
            Custom => tr("api.custom"),
        }
    }
    pub fn api(self) -> bool {
        self != Local
    }
    pub fn deepl(self) -> bool {
        matches!(self, DeepLFree | DeepLPro)
    }
    pub fn preset(self) -> &'static Profile {
        static PRESETS: std::sync::LazyLock<std::collections::BTreeMap<Backend, Profile>> =
            std::sync::LazyLock::new(|| {
                serde_json::from_str(include_str!("../providers.json"))
                    .expect("invalid API presets")
            });
        &PRESETS[&self]
    }
    pub fn profile(self, s: &Settings) -> Profile {
        if let Some(saved) = s.profiles.get(&self) {
            return saved.clone();
        }
        let mut p = self.preset().clone();
        if self == Studio {
            // Old installations only stored a port. A saved profile takes priority.
            if s.studio_port != 1234 {
                p.base = format!("http://127.0.0.1:{}/v1", s.studio_port);
            }
            if let Ok(model) = std::env::var("WHICC_LM_MODEL") {
                p.model = model;
            }
        }
        p
    }
    pub fn remote(self, base: &str) -> bool {
        match self {
            Local => false,
            Studio | Ollama => !crate::magpie::loopback(base),
            _ => true,
        }
    }
    pub fn accepts_key(self) -> bool {
        self.api() && self != Bilibili
    }
    pub fn notice(self, dialog: bool, base: &str) -> &'static str {
        tr(match self {
            Magpie if dialog => "api.magpie_privacy",
            Magpie => "api.magpie_notice",
            Bilibili if base == self.preset().base => "api.bili_notice",
            _ if !self.remote(base) => "api.local",
            _ if base.starts_with("http://") && !crate::magpie::loopback(base) => "api.lan",
            _ if dialog => "api.notice",
            _ => "api.remote",
        })
    }
    fn vault_id(self, p: &Profile) -> Vec<u16> {
        // Scope new keys to both provider and base, even if the preset changes.
        let suffix = p.base.as_str();
        format!("whicc/translation/{self:?}{suffix}")
            .encode_utf16()
            .chain([0])
            .collect()
    }
    fn legacy_id(self) -> Vec<u16> {
        format!("whicc/translation/{self:?}")
            .encode_utf16()
            .chain([0])
            .collect()
    }
    // Bind the secret to the exact API base even if a settings file is edited.
    pub fn saved_key(self, p: &Profile) -> Option<String> {
        if !self.accepts_key() {
            return None;
        }
        Self::read_key(self.vault_id(p), p).or_else(|| {
            if !matches!(self, Magpie | Studio | Ollama) {
                Self::read_key(self.legacy_id(), p)
            } else {
                None
            }
        })
    }
    fn read_key(id: Vec<u16>, p: &Profile) -> Option<String> {
        unsafe {
            let mut ptr = std::ptr::null_mut();
            if CredReadW(id.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                return None;
            }
            let c = &*ptr;
            let key = if c.CredentialBlob.is_null() {
                None
            } else {
                let raw =
                    std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
                bound_key(raw, &p.base).map(str::to_owned)
            };
            CredFree(ptr.cast());
            key
        }
    }
    pub fn save_key(self, p: &Profile, key: &str) -> Result<()> {
        ensure!(self.accepts_key() && valid_key(key), error("error.key"));
        let mut id = self.vault_id(p);
        let mut blob = format!("{}\n{}", p.base, key).into_bytes();
        ensure!(
            blob.len() <= CRED_MAX_CREDENTIAL_BLOB_SIZE as usize,
            error("error.key")
        );
        let c = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: id.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlob: blob.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            ..Default::default()
        };
        let ok = unsafe { CredWriteW(&c, 0) };
        blob.fill(0);
        ensure!(ok != 0, error("error.vault"));
        Ok(())
    }
    pub fn remove_key(self, p: &Profile) -> Result<()> {
        ensure!(self.accepts_key(), error("error.key"));
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
        let mut ids = vec![self.vault_id(p)];
        if !matches!(self, Magpie | Studio | Ollama)
            && Self::read_key(self.legacy_id(), p).is_some()
        {
            ids.push(self.legacy_id());
        }
        for id in ids {
            unsafe {
                ensure!(
                    CredDeleteW(id.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                        || GetLastError() == ERROR_NOT_FOUND,
                    error("error.vault")
                );
            }
        }
        Ok(())
    }
}
// Enumerate only whicc's namespace. Never return secret values to the UI or CLI.
pub fn credentials() -> Result<Vec<(Backend, String)>> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    let filter: Vec<_> = "whicc/translation/*".encode_utf16().chain([0]).collect();
    let mut count = 0;
    let mut entries = std::ptr::null_mut();
    let mut result = Vec::new();
    unsafe {
        if CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut entries) == 0 {
            ensure!(GetLastError() == ERROR_NOT_FOUND, error("error.vault"));
            return Ok(result);
        }
        for i in 0..count as usize {
            let c = &**entries.add(i);
            if c.Type != CRED_TYPE_GENERIC || c.CredentialBlob.is_null() {
                continue;
            }
            let raw = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let Some((base, _)) = std::str::from_utf8(raw)
                .ok()
                .and_then(|s| s.split_once('\n'))
            else {
                continue;
            };
            let Ok(name) = windows::core::PCWSTR(c.TargetName).to_string() else {
                continue;
            };
            for &b in Backend::ALL {
                if !b.accepts_key() {
                    continue;
                }
                if (name == format!("whicc/translation/{b:?}{base}")
                    || name == format!("whicc/translation/{b:?}"))
                    && Profile::input_base(base, b).as_deref().ok() == Some(base)
                {
                    result.push((b, base.to_owned()));
                    break;
                }
            }
        }
        CredFree(entries.cast());
    }
    result.sort();
    result.dedup();
    Ok(result)
}

pub fn valid_key(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic())
}
fn bound_key<'a>(raw: &'a [u8], base: &str) -> Option<&'a str> {
    let (url, key) = std::str::from_utf8(raw).ok()?.split_once('\n')?;
    (url == base && valid_key(key)).then_some(key)
}
impl Profile {
    pub fn input_base(input: &str, b: Backend) -> Result<String> {
        if b == Magpie {
            return crate::magpie::normalize(input);
        }
        let raw = input.trim().trim_end_matches('/');
        let expanded;
        let raw = if matches!(b, Studio | Ollama) && !raw.contains("://") {
            expanded = format!("http://{raw}");
            &expanded
        } else {
            raw
        };
        let suffix = if b.deepl() {
            "/translate"
        } else {
            "/chat/completions"
        };
        let base = raw
            .strip_suffix(suffix)
            .unwrap_or(raw)
            .trim_end_matches('/');
        let mut url = reqwest::Url::parse(base).ok().context(error("error.url"))?;
        ensure!(
            url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && !raw.contains(['@', '\\', '?', '#'])
                && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
                && url.port() != Some(0)
                && raw.len() <= 512
                && crate::magpie::allowed_transport(&url)
                && !url.path().ends_with("/chat/completions")
                && !url.path().ends_with("/translate"),
            error("error.url")
        );
        if matches!(b, Studio | Ollama) && url.path() == "/" {
            url.set_path("/v1");
        }
        Ok(url.as_str().trim_end_matches('/').to_string())
    }
    pub fn studio_port(&self) -> Option<u16> {
        let port = self
            .base
            .strip_prefix("http://127.0.0.1:")?
            .strip_suffix("/v1")?;
        port.parse().ok()
    }
    pub fn validate(&self, b: Backend) -> Result<()> {
        ensure!(
            b.deepl()
                || (!self.model.trim().is_empty()
                    && self.model.len() <= 256
                    && !self.model.chars().any(char::is_control)),
            error("error.model")
        );
        ensure!(
            Self::input_base(&self.base, b)? == self.base,
            error("error.url")
        );
        Ok(())
    }
    pub fn needs_key(&self, b: Backend) -> bool {
        if b == Magpie {
            return !crate::magpie::loopback(&self.base);
        }
        b.accepts_key()
            && !matches!(b, Studio | Ollama)
            && !crate::magpie::loopback(&self.base)
            && !(b == Custom && self.base.starts_with("http://"))
    }
}

// DeepL uses different Chinese script codes from the local translation model.
pub fn deepl_language(target: &str) -> Result<String> {
    let code = crate::locales::TARGETS
        .iter()
        .find(|v| v.0 == target)
        .context(error("error.target"))?
        .1;
    Ok(match code {
        "zh" => "ZH-HANS".into(),
        "zh-TR" => "ZH-HANT".into(),
        "en" => "EN-US".into(),
        "pt" => "PT-PT".into(),
        "tl" => "TL".into(),
        "nb" | "no" => "NB".into(),
        other if other.contains('-') => anyhow::bail!(error("error.target")),
        other => other.to_ascii_uppercase(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_http_to_local_networks_and_require_clean_bases() {
        let mut p = Profile {
            base: String::new(),
            model: "example".into(),
        };
        for bad in [
            "http://example.org",
            "http://localhost.example.org/v1",
            "https://example.org?key=x",
            "https://a:b@example.org",
            "https://example.org/#x",
            "file:///tmp",
            "https://example.org/v1/chat/completions",
            "",
        ] {
            p.base = bad.into();
            assert!(p.validate(Custom).is_err(), "{bad}");
        }
        for good in [
            "https://example.org/v1",
            "http://localhost:8080/v1",
            "http://127.0.0.1:1234",
            "http://[::1]:8080/v1",
        ] {
            p.base = good.into();
            p.validate(Custom).unwrap();
        }
        assert_eq!(
            bound_key(b"https://a/v1\nsample", "https://a/v1"),
            Some("sample")
        );
        assert_eq!(bound_key(b"https://a/v1\nsample", "https://b/v1"), None);
    }
    #[test]
    fn shared_magpie_keeps_the_address_without_serializing_secrets() {
        let mut s = Settings {
            backend: Magpie,
            ..Default::default()
        };
        let mut p = Magpie.profile(&s);
        assert!(!p.needs_key(Magpie));
        let id = Magpie.vault_id(&p);
        p.base = "http://192.168.1.42:3425/v1".into();
        p.model = "group/live".into();
        p.validate(Magpie).unwrap();
        assert!(p.validate(Custom).is_ok());
        assert!(p.needs_key(Magpie));
        assert_ne!(id, Magpie.vault_id(&p));
        s.profiles.insert(Magpie, p.clone());
        let saved = serde_json::to_value(&s).unwrap();
        assert!(saved["profiles"]["Magpie"].get("key").is_none());
        let restored: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(Magpie.profile(&restored).base, p.base);
    }
    #[test]
    fn editable_presets_restore_after_serialization() {
        let mut s = Settings::default();
        for &b in Backend::ALL.iter().filter(|b| b.api()) {
            let default = b.preset();
            if !matches!(b, Magpie | Custom) {
                default.validate(b).unwrap();
            }
            let p = Profile {
                base: "https://relay.example/v1".into(),
                model: "demo".into(),
            };
            p.validate(b).unwrap();
            assert_ne!(b.vault_id(&p), b.vault_id(default));
            s.profiles.insert(b, p);
        }
        let restored: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        for &b in s.profiles.keys() {
            assert_eq!(b.profile(&restored).base, "https://relay.example/v1");
        }
        assert!(!Bilibili.accepts_key());
        assert_eq!(
            Profile::input_base("https://proxy.example/openai/v1/chat/completions/", OpenAI)
                .unwrap(),
            "https://proxy.example/openai/v1"
        );
        assert_eq!(
            Profile::input_base("https://proxy.example/v2/translate", DeepLPro).unwrap(),
            "https://proxy.example/v2"
        );
        assert_eq!(
            Profile::input_base("http://192.168.1.99:11434", Ollama).unwrap(),
            "http://192.168.1.99:11434/v1"
        );
        assert_eq!(
            Studio
                .profile(&Settings {
                    studio_port: 5555,
                    ..Default::default()
                })
                .base,
            "http://127.0.0.1:5555/v1"
        );
        assert_eq!(deepl_language("繁体中文").unwrap(), "ZH-HANT");
        assert_eq!(deepl_language("中文").unwrap(), "ZH-HANS");
        let saved = serde_json::to_value(s).unwrap();
        assert!(saved["profiles"]["DeepSeek"].get("key").is_none());
    }
}
