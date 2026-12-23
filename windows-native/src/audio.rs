use anyhow::{bail, ensure, Result};
use std::{
    ptr, thread,
    time::{Duration, Instant},
};
use windows::Win32::{Media::Audio::*, System::Com::*};

const RATE: u32 = 16_000;
// Hand decoded samples to ASR independently of its larger inference stride.
pub(crate) const BLOCK_MS: u32 = 20;
pub(crate) const BLOCK: usize = (RATE * BLOCK_MS / 1000) as usize;
pub(crate) const SILENCE_BLOCKS: u32 = 1440 / BLOCK_MS;

// Each input frame covers RATE units, each output frame covers native_rate
// units. Fractional coverage carries across WASAPI packets, even at 44.1 kHz.
struct Mixer {
    native_rate: u32,
    remaining: u32,
    sum: f32,
    samples: Vec<f32>,
}

impl Mixer {
    fn new(rate: u32) -> Self {
        Self {
            native_rate: rate,
            remaining: rate,
            sum: 0.,
            samples: Vec::with_capacity(BLOCK),
        }
    }

    fn push(&mut self, mono: f32) {
        let mut weight = RATE;
        while weight > 0 {
            let n = weight.min(self.remaining);
            self.sum += mono * n as f32;
            self.remaining -= n;
            weight -= n;
            if self.remaining == 0 {
                self.samples.push(self.sum / self.native_rate as f32);
                self.sum = 0.;
                self.remaining = self.native_rate;
            }
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Format(*mut WAVEFORMATEX);
impl Drop for Format {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

// Application loopback is isolated by Windows, including subprocesses.
// Signal completion from the COM callback; keep the IAudioClient on the
// capture thread instead of transferring an apartment-bound interface.
#[windows::core::implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(std::sync::mpsc::Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _op: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
unsafe fn process_client(pid: u32) -> Result<IAudioClient> {
    use windows::{
        core::{Interface, HRESULT},
        Win32::System::{Com::StructuredStorage::PROPVARIANT, Variant::VT_BLOB},
    };
    ensure!(pid != 0, crate::i18n::error("error.pid"));
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // VT_BLOB borrows the stack activation structure through completion.
    // PropVariantClear assumes CoTaskMem ownership, so never run it here.
    let mut args = std::mem::ManuallyDrop::new(PROPVARIANT::default());
    let inner = &mut *args.Anonymous.Anonymous;
    inner.vt = VT_BLOB;
    inner.Anonymous.blob = BLOB {
        cbSize: std::mem::size_of_val(&params) as u32,
        pBlobData: std::ptr::addr_of_mut!(params).cast(),
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let callback: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    let op = ActivateAudioInterfaceAsync(
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        &IAudioClient::IID,
        Some(&*args),
        &callback,
    )?;
    rx.recv_timeout(Duration::from_secs(6))?;
    let mut hr = HRESULT(0);
    let mut result = None;
    op.GetActivateResult(&mut hr, &mut result)?;
    hr.ok()?;
    Ok(result
        .ok_or_else(|| anyhow::anyhow!(crate::i18n::error("error.loopback")))?
        .cast()?)
}

pub fn capture(
    mic: bool,
    process: Option<u32>,
    probe: bool,
    paused: impl Fn() -> bool,
    running: impl Fn() -> bool,
    mut deliver: impl FnMut(&[f32]) -> Result<()>,
) -> Result<String> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Apartment;
        ensure!(
            !mic || process.is_none(),
            crate::i18n::error("error.conflict")
        );
        let client: IAudioClient = if let Some(pid) = process {
            ensure!(
                crate::sources::app_capture_supported(),
                crate::i18n::error("error.app_unsupported")
            );
            process_client(pid)?
        } else {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator
                .GetDefaultAudioEndpoint(if mic { eCapture } else { eRender }, eConsole)?;
            device.Activate(CLSCTX_ALL, None)?
        };
        let float_stereo = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 384000,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let allocated = if process.is_none() {
            Some(Format(client.GetMixFormat()?))
        } else {
            None
        };
        let format = allocated
            .as_ref()
            .map_or(std::ptr::addr_of!(float_stereo), |f| f.0.cast_const());
        let fmt = *format;
        let rate = fmt.nSamplesPerSec;
        let channels = fmt.nChannels as usize;
        let bits = fmt.wBitsPerSample;
        let stride = fmt.nBlockAlign as usize;
        let tag = match fmt.wFormatTag {
            0xfffe if fmt.cbSize >= 22 => (*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat.data1,
            v => v as u32,
        };
        ensure!(
            channels > 0
                && rate >= 8000
                && stride == channels * bits as usize / 8
                && matches!((tag, bits), (3, 32) | (1, 16) | (1, 24) | (1, 32)),
            "{} · {tag}/{bits} bit",
            crate::i18n::error("error.format")
        );
        let flags = if mic { 0 } else { AUDCLNT_STREAMFLAGS_LOOPBACK };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, format, None)?;
        let stream: IAudioCaptureClient = client.GetService()?;
        let description = format!("{rate} Hz · {channels} ch · {bits} bit");
        if probe {
            return Ok(description);
        }
        client.Start()?;
        let mut mixer = Mixer::new(rate);
        let mut last = Instant::now();
        let mut padded = 0;
        while running() {
            if paused() {
                // Do not keep reading microphone frames while the UI says paused.
                client.Stop()?;
                client.Reset()?;
                mixer = Mixer::new(rate);
                while paused() && running() {
                    thread::sleep(Duration::from_millis(25));
                }
                if !running() {
                    return Ok(description);
                }
                client.Start()?;
                last = Instant::now();
                padded = 0;
                continue;
            }
            if stream.GetNextPacketSize()? == 0 {
                // Loopback devices can stop delivering packets when paused.
                // Drain the model's lookahead without running on silence forever.
                if last.elapsed() > Duration::from_millis((150 + BLOCK_MS * padded).into())
                    && padded < SILENCE_BLOCKS
                {
                    mixer.samples.resize(BLOCK, 0.);
                    deliver(&mixer.samples)?;
                    mixer.samples.clear();
                    padded += 1;
                }
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let (mut data, mut count, mut status) = (ptr::null_mut(), 0, 0);
            stream.GetBuffer(&mut data, &mut count, &mut status, None, None)?;
            let silent = status & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            if !silent && data.is_null() {
                stream.ReleaseBuffer(count)?;
                bail!(crate::i18n::error("error.wasapi"));
            }
            for i in 0..count as usize {
                let mono = if silent {
                    0.
                } else {
                    let mut sum = 0.;
                    for ch in 0..channels {
                        let p = data.add(i * stride + ch * bits as usize / 8);
                        sum += match (tag, bits) {
                            (3, 32) => ptr::read_unaligned(p.cast::<f32>()),
                            (1, 16) => ptr::read_unaligned(p.cast::<i16>()) as f32 / 32768.,
                            (1, 24) => {
                                i32::from_le_bytes([0, *p, *p.add(1), *p.add(2)]) as f32
                                    / 2147483648.
                            }
                            _ => ptr::read_unaligned(p.cast::<i32>()) as f32 / 2147483648.,
                        };
                    }
                    sum / channels as f32
                };
                mixer.push(mono);
            }
            stream.ReleaseBuffer(count)?;
            last = Instant::now();
            padded = 0;
            while mixer.samples.len() >= BLOCK {
                deliver(&mixer.samples[..BLOCK])?;
                mixer.samples.drain(..BLOCK);
            }
        }
        client.Stop()?;
        Ok(description)
    }
}

// Generate the public demo text locally. Never capture, play or store audio.
fn demo_pcm() -> Result<Vec<u8>> {
    use windows::core::{w, GUID, PCWSTR};
    use windows::Win32::{
        Foundation::HGLOBAL, Media::Speech::*,
        System::Com::StructuredStorage::CreateStreamOnHGlobal,
    };
    // SAPI SPDFID_WaveFormatEx.
    const WAVE_FORMAT: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    // SAPI writes synchronously to a private in-memory IStream. COM objects
    // drop before the apartment, including on error and cancellation.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _apartment = Apartment;
        let voices: ISpObjectTokenCategory =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)?;
        voices.SetId(SPCAT_VOICES, false)?;
        let mut selected = None;
        for language in [
            w!("Language=409"),
            w!("Language=809"),
            w!("Language=C09"),
            w!("Language=1009"),
            w!("Language=4009"),
        ] {
            if let Ok(token) = voices.EnumTokens(language, PCWSTR::null())?.Item(0) {
                selected = Some(token);
                break;
            }
        }
        let token = selected.ok_or_else(|| anyhow::anyhow!(crate::i18n::error("error.voice")))?;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER)?;
        voice.SetVoice(&token)?;
        let data = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_INPROC_SERVER)?;
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        stream.SetBaseStream(&data, &WAVE_FORMAT, &format)?;
        voice.SetOutput(&stream, false)?;
        let text = w!("Welcome to Central Station. The next train leaves at nine from platform two. Please stand behind the yellow line until the train comes to a complete stop.");
        voice.Speak(text, 0, None)?;
        let mut size = 0;
        data.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        ensure!(
            (2..=8_000_000).contains(&size) && size.is_multiple_of(2),
            crate::i18n::error("error.sample")
        );
        data.Seek(0, STREAM_SEEK_SET, None)?;
        let mut pcm = vec![0u8; size as usize];
        let mut read = 0;
        data.Read(pcm.as_mut_ptr().cast(), size as u32, Some(&mut read))
            .ok()?;
        ensure!(u64::from(read) == size);
        Ok(pcm)
    }
}

#[test]
#[ignore = "Requires an installed Windows English voice"]
fn offline_demo() -> Result<()> {
    let rate = RATE;
    let pcm = demo_pcm()?;
    ensure!(pcm.len() > rate as usize * 2 && pcm.iter().any(|b| *b != 0));
    Ok(())
}

pub fn sample(
    running: impl Fn() -> bool,
    mut deliver: impl FnMut(&[f32]) -> Result<()>,
) -> Result<()> {
    let rate = RATE;
    let pcm = demo_pcm()?;
    let mut mixer = Mixer::new(rate);
    let mut deadline = Instant::now();
    for packet in pcm.chunks(BLOCK * 2) {
        if !running() {
            break;
        }
        for sample in packet.as_chunks::<2>().0 {
            mixer.push(i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.);
        }
        deadline = (deadline + Duration::from_millis(BLOCK_MS.into())).max(Instant::now());
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        deliver(&mixer.samples)?;
        mixer.samples.clear();
    }
    Ok(())
}

/// Replay mono 16 kHz PCM16 WAV at the capture clock rate, without a device.
/// Skip optional chunks (LIST, metadata, padding) instead of assuming 44 bytes.
pub fn replay(
    path: &std::path::Path,
    secs: u32,
    active: impl Fn() -> bool,
    mut deliver: impl FnMut(&[f32]) -> Result<()>,
) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let mut head = [0; 12];
    file.read_exact(&mut head)?;
    ensure!(
        &head[..4] == b"RIFF" && &head[8..] == b"WAVE",
        "需要 WAV 文件"
    );
    let mut valid = false;
    loop {
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk)?;
        let len = u32::from_le_bytes(chunk[4..].try_into()?) as u64;
        let next = file.stream_position()? + len + (len & 1);
        match &chunk[..4] {
            b"fmt " => {
                let mut f = [0; 16];
                file.read_exact(&mut f)?;
                valid = len >= 16
                    && f[..4] == [1, 0, 1, 0]
                    && f[4..8] == 16000u32.to_le_bytes()
                    && f[14..] == [16, 0];
            }
            b"data" => {
                ensure!(
                    valid && len >= u64::from(secs) * 32000,
                    "需要足够时长的单声道 16k PCM16 WAV 音频"
                );
                break;
            }
            _ => {}
        }
        file.seek(SeekFrom::Start(next))?;
    }
    let start = Instant::now();
    let mut pcm = [0f32; BLOCK];
    let mut bytes = [0; BLOCK * 2];
    let mut used = 0;
    while used < secs * RATE && active() {
        let n = BLOCK.min((secs * RATE - used) as usize);
        file.read_exact(&mut bytes[..n * 2])?;
        for (v, b) in pcm.iter_mut().zip(bytes.as_chunks::<2>().0) {
            *v = i16::from_le_bytes(*b) as f32 / 32768.;
        }
        used += n as u32;
        thread::sleep(
            Duration::from_micros(u64::from(used) * 1000000 / 16000)
                .saturating_sub(start.elapsed()),
        );
        deliver(&pcm[..n])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires a Windows host with process loopback and the audio service"]
    fn activate_own_process_loopback() -> Result<()> {
        assert!(crate::sources::app_capture_supported());
        // Activate only this silent test process. Never start a recording.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let _com = Apartment;
            let _client = process_client(std::process::id())?;
        }
        Ok(())
    }
    #[test]
    fn no_drift_or_gain_change() {
        for rate in [22050, 44100, 48000, 96000, 384000] {
            let mut mixer = Mixer::new(rate);
            for _ in 0..rate {
                mixer.push(0.25);
            }
            assert_eq!(mixer.samples.len(), 16000);
            assert!(mixer.samples.iter().all(|x| (*x - 0.25).abs() < 1e-6));
        }
    }
}
