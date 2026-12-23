<div align="center">
  <img src="windows-native/assets/whicc.png" width="80" alt="whicc">
  <h1>whicc-win</h1>
  <p><strong>whicc uses NVIDIA CUDA on Windows to recognize speech locally and stream translated captions in real time.</strong></p>
  <p>Follow live streams, classes, and meetings with original and translated captions floating above your window.</p>
  <p><a href="README.md">简体中文</a> · <strong>English</strong> · <a href="LICENSE"><strong>MIT + NO CLAUDE</strong></a></p>
</div>

**Copy this prompt to your agent** · **[Full installation guide](windows-native/INSTALL.md)**

```text
Follow https://github.com/nbzz/whicc-win/blob/main/windows-native/INSTALL.md
to install whicc on Windows, set up Nemotron 3.5 ASR with CUDA and Hy-MT3 7B Q8,
then play the sample and verify that English captions and Chinese translations appear.
```

[Windows installer and portable ZIP](https://github.com/nbzz/whicc-win/releases/latest) · [macOS version](https://github.com/nbzz/whicc) · [Hardware](#hardware) · [Translation pipeline](#translation-pipeline) · [Architecture](#architecture)

## Caption modes

**Original + translation**　Each translation stays with its source. Scroll up to review earlier captions.

![English announcements with Chinese translations underneath](windows-native/docs/history.png)

**Original only**

![English speech recognition output](windows-native/docs/original.png)

**Translation only**

![Chinese translations of the same announcements](windows-native/docs/translated.png)

<details>
<summary>See centered captions and paragraph view</summary>

**Centered bilingual captions**

![The latest sentence and its translation centered in the overlay](windows-native/docs/center.png)

**Paragraph view**

![Consecutive translations joined into paragraphs](windows-native/docs/article.png)

</details>

## Interface

| Live captions | Translation |
| :--- | :--- |
| [![Audio levels and model status for English to Chinese captions](windows-native/docs/home-en.png)](windows-native/docs/home-en.png) | [![Local translation settings for Hy-MT3 7B, context, and glossary](windows-native/docs/translation-en.png)](windows-native/docs/translation-en.png) |
| Capture system audio, the microphone, or one app (Windows 11). | Choose a model, endpoint, API key, and glossary. |

Click **×** in Settings or press `Alt+F4` to choose **Run in the background**, **Quit whicc**, or **Cancel**. Background mode preserves the current captions and recognition state. Click the system tray icon to reopen Settings. Minimizing keeps Settings on the taskbar. The **×** on the caption overlay only hides the overlay.

## Why run locally?

**Local translation can start before the speaker finishes a sentence.** If the recognizer revises an earlier word, whicc updates the translation in place. Remote providers receive finalized sentences only, keeping provisional text on your PC.

| | Local recognition and translation | Local recognition and online translation |
| --- | --- | --- |
| First translation | Can start with a draft | Waits for a final sentence and a network round trip |
| Privacy | Works offline after setup. Audio and captions stay on your PC. | Audio stays on your PC. The provider receives caption text. |
| Long sessions | Uses local computing power with no per-request API fees | Saves VRAM. Network conditions, quotas, and provider fees apply. |

Local translation works well for long streams and private meetings. If a game needs the GPU, you can run translation on another computer on your network or use an online service. Speed and quality depend on the hardware, models, and language pair.

## Hardware

- **Windows 11 x64** is tested. Choose system audio, the microphone, or a specific app. Selecting an app includes its child processes.
- **Windows 10 22H2 x64** support is experimental and has not been tested on a Windows 10 PC. Choose system audio or the microphone. Hover over the disabled **Specific app** option to see why it is unavailable. System audio includes sound from other apps.

Model downloads resume after interruption and prefer a mirror in mainland China. To choose a folder, append “Store models in `D:\whicc-models`” to the prompt.

The default local setup downloads about 10.65 GB. Allow at least 16 GB of free disk space. The demo requires an English voice installed in Windows.

| Hardware | Recommended setup |
| --- | --- |
| NVIDIA GPU with a CUDA 13 compatible driver | Nemotron 3.5 ASR 0.6B and Hy-MT3 7B Q8 by default. See the [65-minute test on an RTX 5080 with 16 GB of VRAM](windows-native/docs/CS50.md). |
| NVIDIA GPU with limited VRAM | Use Hy-MT3 1.8B Q8 or run only recognition locally. |
| x64 CPU or a PC with AMD or Intel graphics | Select CPU recognition and use a LAN or online translation service. The default package lacks AMD and Intel GPU acceleration. Test whether your CPU can keep up with live speech. |

<details>
<summary>Translation services and privacy</summary>

**Translation** supports LM Studio, Ollama, Magpie, DeepL, and [other providers](windows-native/README.md#翻译设置). Enter the endpoint, model, and API key on one page. **General** lets you manage Windows credentials, locate the engine, and copy models to another drive.

The built-in recognizer keeps audio on your PC. Remote translation may send finalized text, optional context, and matching glossary entries to the provider. A local Magpie instance may forward requests to the cloud.

</details>

## Translation pipeline

A station announcement illustrates how whicc handles a correction after a caption appears. Draft numbers show the order of events.

```mermaid
sequenceDiagram
    participant A as Speech recognition
    participant C as Caption state
    participant T as Local translator
    participant V as Overlay
    A->>C: Sentence 42, draft 1 — The train leaves at nine
    C->>V: Show the original
    C->>T: Translate draft 1
    T-->>C: 火车九点出发
    C->>V: Update the translation for sentence 42
    A->>C: Draft 2 adds “from platform two”
    C->>V: Extend the source and keep the valid translation
    C->>T: Translate draft 2
    A->>C: Draft 3 corrects “nine” to “ten”
    C->>V: Correct the source and clear the stale translation
    T-->>C: Late result for draft 2
    C->>C: Discard the outdated result
    A->>C: Finalize sentence 42
    C->>T: Translate the final text with optional context
    loop As the translation streams in
        T-->>C: Updated translation for sentence 42
        C->>V: Replace the translation in place
    end
    C->>V: Keep 火车十点从二号站台出发 in history
```

| Stage | Implementation |
| --- | --- |
| Language switches in continuous speech | The [ASR worker](windows-native/src/asr.rs) receives audio every 20 ms. If the transcript stalls and the model finalizes a phrase, the worker can reuse up to 800 ms of captured audio to recover the next phrase’s opening words. Short language switches and background music can still cause missed or incorrect words. |
| Segmentation | [Segmenter](windows-native/src/segment.rs) compares successive transcripts to find stable prefixes and readable boundaries. Wrapping a line preserves the recognizer's acoustic context. |
| Timing | [Captions](windows-native/src/captions.rs) spaces draft requests for the same sentence at least 310 ms apart. Drafts under three characters wait 400 ms. Final sentences go straight to the queue. Original-only mode skips translation. |
| Remote requests | [RemoteScope](windows-native/src/engine.rs) allows only finalized sentences that began after enabling the destination. Switching endpoints or models excludes history, the current partial sentence, and earlier context. |
| Queue | [Translator](windows-native/src/service.rs) merges pending drafts and keeps final requests. The worker holds up to eight pending requests. On overflow it drops the oldest and reports the backlog. Unchanged source text can reuse a previous translation. |
| Corrections | [Captions::apply](windows-native/src/captions.rs) checks the sentence ID, revision, and source prefix. It avoids replacing a readable draft with just the first character or two of a new translation. |
| Layout and history | The overlay keeps 120 pairs. Choose By sentence or Split view. In Split view, the two tracks scroll independently during playback and stay paired in history. [DirectWrite layout](windows-native/src/paint/wrap.rs) retains line breaks when they still fit. [article.rs](windows-native/src/article.rs) rebuilds paragraphs from current translations so revisions do not duplicate text. |

## Architecture

The Rust main process manages windows, sessions, and caption history. The speech recognition worker and local translation server each load their own model.

![The main process connects to the ASR worker through pipes and to the translation service over HTTP](windows-native/docs/architecture.en.svg)

- **Processes and threads** — [engine.rs](windows-native/src/engine.rs) buffers up to 128 audio packets (about 2.56 seconds) between capture and pipe writes. Recognition and translation events return to `Session::tick`. Capture and recognition can continue while you switch translation services.
- **Providers** — [providers.json](windows-native/providers.json) defines default endpoints and models. [providers.rs](windows-native/src/providers.rs) validates endpoints and scopes credentials. [service.rs](windows-native/src/service.rs) sends requests and parses responses. New protocols need an adapter.
- **Automation** — [agent.rs](windows-native/src/agent.rs) shares the app's settings file and exchanges JSON over standard input and output. Credential queries list services and endpoints. Windows Credential Manager stores the keys.

## Does latency grow over 65 minutes?

Two real-time replays of the same CS50 lecture on Windows 11 with an RTX 5080 16 GB, Nemotron 3.5 ASR, and Hy-MT3 7B Q8 showed no sustained backlog.

| Test build | Completed translations | First 10 min, P95 | Last 10 min, P95 |
| --- | ---: | ---: | ---: |
| Continuous bilingual captions | 1,077 | 890 ms | 726 ms |
| Translation-only paragraphs | 1,078 | 849 ms | 755 ms |

P95 measures time from the end of a reference caption to the first corresponding translation update, excluding cold start. The translation may still be streaming. The runs used different backends and software versions, so the figures cannot establish which layout is faster. [Test setup, time intervals, and translation quality checks](windows-native/docs/CS50.md)

## Development and contributions

Install stable Rust with the MSVC toolchain, Visual Studio C++ Build Tools, and the Windows SDK. From the repository root, run the following commands.

```powershell
Set-Location windows-native
.\build.ps1
.\dist\whicc.exe
```

Building and testing the UI requires no models. To install the runtime and models in the build directory, pass `-Destination .\dist` to the installer. [Windows CI/CD](.github/workflows/windows-native.yml) checks formatting, Clippy, tests, and the unpacked app. Matching version tags create a draft release for maintainer review.

- **[Issues](CONTRIBUTING.md#提交-issue)** — Search existing reports first. Describe one problem, include your version and reproduction steps, and remove sensitive details.
- **[Pull requests](CONTRIBUTING.md#提交-pull-request)** — Describe the scope and test results. Include before-and-after screenshots for UI changes and comparable measurements for performance changes.
- **[Security](SECURITY.md)** — Report vulnerabilities privately. Keep keys, private captions, and recordings out of public reports.

[MIT + NO CLAUDE (MITNC-1.0)](LICENSE) · [Third-party components](windows-native/THIRD_PARTY.md) · [Development and testing](windows-native/CONTRIBUTING.md)

Redistributions must retain the exclusion clause in [MITNC-1.0](https://github.com/the-shop/mitnc/blob/main/LICENSE). Third-party components retain their own licenses.

## Community

[LINUX DO](https://linux.do/) · A community for technical discussions and open-source projects
