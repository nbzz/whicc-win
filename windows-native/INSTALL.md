# whicc for Windows · 安装和使用

从 [GitHub Releases](https://github.com/nbzz/whicc-win/releases/latest) 下载 Windows x64 客户端。安装前请核对同名 `.sha256` 中的校验值。

- 双击 `.msi` 为当前用户安装，从开始菜单打开 whicc。默认位置为 `%LOCALAPPDATA%\Programs\whicc`，也可以选择其他可写目录。可从 Windows 设置的「已安装的应用」卸载。
- 将 `.zip` 完整解压到可写目录，保留 `assets`，双击 `whicc.exe`。

两个版本均未签名，不含模型和运行库。请在 `whicc.exe` 所在目录执行下方安装命令。卸载客户端不会删除另行下载的模型。

## 首次使用

界面默认跟随 Windows 显示语言。点左侧齿轮「常规 / General」后，在第一行「界面语言 / Display language」切换简体中文、繁體中文、English、日本語或 한국어。语言包随程序提供，选择后立即生效。识别语言和翻译目标语言在首页单独设置。

在程序目录中打开 PowerShell，按需选择一条命令。安装脚本只在显式选择组件时联网。先阅读 [依赖和授权](THIRD_PARTY.md)，确认显卡和驱动兼容 CUDA 13。不要把这些命令用于不受信任的压缩包。

| 用途 | 命令 | 大约下载量 |
| --- | --- | ---: |
| 仅识别 | `.\Install-Whicc.ps1 -Runtime -AsrModel` | 1.25 GB |
| 识别和本地混元 7B | `.\Install-Whicc.ps1 -Runtime -AsrModel -Llama -TranslationModel 7B` | 10.65 GB |
| 显存较少时用小模型 | `.\Install-Whicc.ps1 -Runtime -AsrModel -Llama -TranslationModel 1.8B` | 3.83 GB |

### 下载源与模型目录

默认按 Windows 区域格式或界面语言判断。中国大陆区域或简体中文优先 HF Mirror，其他地区优先 Hugging Face，失败时切换到另一源。运行库来自 GitHub。首次加载 CUDA 会先预热，再采集音频，请等到显示「识别中」。

```powershell
.\Install-Whicc.ps1 -Runtime -AsrModel -Llama -TranslationModel 7B -ModelDir 'D:\whicc 模型'
```

- 可选 `-Source Mirror` 优先镜像，`-Source Official` 仅用官方源。可用 `-MirrorUrl https://mirror.example.org` 优先尝试自建的 Hugging Face 兼容 HTTPS 镜像，再按 Source 回退。镜像请求会暴露所选模型名和 IP。
- 在同一目录重跑原命令会续传 `.partial`。不支持续传或校验失败时可能重新下载。只有 SHA-256 匹配才会启用文件。
- `-ModelDir` 指定本机磁盘目录，安装成功后路径保存在程序旁的 `model-dir.txt`。以后可省略此参数。更换位置时可先复制已有 GGUF 到新目录，重跑上述命令校验后重启并运行 Agent 的 `default`。保留旧文件，确认新路径可用后再自行清理。

建议 7B 方案预留至少 16 GB 磁盘空间。权重使用 Q8 量化。安装器需要 Windows 自带的 curl.exe，会检查文件 SHA-256。压缩文件缓存放在 `.downloads`，完整安装后可以自行清理缓存。遇到校验失败时不要运行该文件。下载仅用于本机，模型和第三方运行库各自适用上游许可。

已经有本机模型的用户只需安装缺少的组件。用 `-Runtime` 安装识别库。选择「语音识别」和「翻译服务」中的 GGUF 文件，或将它们放到程序旁的 `models` 目录。可选用已安装的 LM Studio CUDA 12 后端，或把兼容的 llama-server.exe 和依赖放在 `runtime\llama`。外部 LM Studio 服务需要在该软件中加载模型并开启 HTTP 服务。在 whicc 翻译页填写本机或局域网地址、模型 ID 和可选密钥，测试连接后点「保存并启用」。模型 ID 可通过环境变量 `WHICC_LM_MODEL` 指定。

## 选择翻译服务

默认使用本机 llama.cpp。若使用第三方接口，可以只安装识别模型与运行库。进入「翻译服务」，点击第一行的下拉框。

- 使用 Ollama 时，先在本机启动服务，在配置窗口填写已安装的模型 ID。
- 使用哔哩哔哩 Index-Translate 时，选择该服务并点击「保存并启用」，无需密钥或本地翻译模型。字幕文本会发送到 B 站的免费公开接口，可用性和限流由 B 站决定。
- 使用本机 Magpie 时，点「使用本机」读取本机端口。通常可以留空密钥，点击「刷新列表」后选择模型或路由组。
- 使用[局域网 Magpie](https://usemagpie.ai/docs/remote) 时，在运行 Magpie 的电脑上启用局域网共享，创建允许访问所需模型的网关密钥。进入 whicc 的「翻译服务 → Magpie」，粘贴共享地址（如 `http://192.168.1.20:3425`）和网关密钥，点「刷新列表」选择模型或路由组，再点「保存并启用」。HTTP 明文传输密钥和字幕，只在可信网络使用。网关可能转发到收费云端。
- 可选择 DeepSeek、Qwen、Kimi、SiliconFlow、OpenAI、Google Gemini、OpenRouter、DeepL API Free 或 Pro。请使用自己的 API 密钥，核对服务区域、模型 ID 和费用，点击「保存并启用」。需要更换或删除密钥时，在「翻译服务」页直接操作。
- Magpie 管理网页链接中的 `?k=` 用于登录管理界面。请单独创建网关密钥并填入密钥框。地址填写网关 IP 和端口。支持转发 `/v1` 的 Web 端口也可使用。
- 每个外部服务均可在「翻译服务」里修改地址。预设可恢复默认地址，Magpie 可切回本机。聊天接口使用基础地址，如 `https://example.org/v1`，程序自动追加 `/chat/completions`。地址变更后使用对应地址的密钥。仅本机和私有局域网 IP 允许 HTTP，请优先选择 HTTPS。
- 点「测试连接」会翻译固定短句，可能计费。测试期间无需启动语音识别。若返回 401 或 403，请检查权限。429 或 456 可检查频率限制和额度。

选择外部服务时，whicc 仅发送切换后开始并定稿的字幕、按设置启用的上文或匹配的术语。音频在本机识别。「仅原文」停止翻译。切换服务不会撤回已发出的请求。第三方服务的数据留存和收费由服务商决定。

## 看视频

1. 在「实时字幕」选择系统音频、麦克风或指定播放器。Windows 10 22H2 x64 的兼容模式尚未经真机验证。系统版本低于 Build 20348 时，「指定应用」置灰，悬停可查看原因。选择系统音频会采集默认输出设备的所有播放声音。浏览器多个标签页可能共用进程。默认不使用麦克风。
2. 选择源语言与目标语言。点击「开始」，等「识别中」再播放视频。「播放示例」在本机识别内置语音样本，使用选定服务翻译，不向扬声器播放声音。
3. 「字幕外观」支持仅原文、仅译文、原文加译文。选择「仅译文」后可以在布局行选择「段落阅读」。居中与左对齐都能显示历史，双语字幕按原文和译文成组排列。窗口较矮时可拖高窗口或用滚轮回看，End 返回最新。切换内容和对齐时，工具栏会短暂显示当前模式。悬停显示独立工具栏，齿轮打开主窗口。鼠标停在任一按钮上可查看操作提示，提示跟随界面语言。工具栏左侧两个图标显示当前模式。第一个依次切换双语（双气泡）、译文（地球）、原文（单气泡）。第二个用横线表示左对齐或居中，仅译文时还可切换到段落阅读（等长横线）。按住字幕正文拖动窗口。
4. 按 Ctrl + Enter 开始或停止。点击设置窗口的 × 或按 Alt+F4，可选择「在后台运行」「退出 whicc」或「取消」。选择后台运行或隐藏字幕窗口不会停止采集。点击托盘图标可重新打开设置，右键可停止采集或退出。也可在设置左下角选择「退出 whicc」，或在 whicc 窗口中按 Ctrl + Q。停止后历史仍在内存中，重新开始或退出后清空。

偏好设置保存在本机的 `%LOCALAPPDATA%\WhiccNative\settings.json`。新增服务的密钥单独保存在 Windows 凭据管理器。切换自定义地址时需要重新填写对应密钥。模型 ID 与地址是可见设置，请勿在其中填写密钥。

## 排查

- 如果程序找不到 DLL，确认 `runtime\nemo\bin` 在程序旁、显卡驱动满足要求。可先选「仅原文」测试识别，再加入翻译，减少同时占用的显存。
- 模型文件存在但不能加载，检查它是否与对应推理引擎、GGUF 版本兼容。CPU 选项只改变识别设备。
- 音频来源切换后需要重新开始。指定应用关闭时字幕会停止。全屏独占程序可能会遮挡浮窗。
- 术语表采用 UTF-8 的 TSV 文件，每行一项，左列原词、右列译法。示例见 `terminology.zh.tsv`。译法是给模型的提示，每种目标语言独立保存所选文件。「翻译时参考上一句原文」默认开启，可能改善指代，也可能带入不相关内容。可在「翻译服务」关闭。
- 运行以下文件检查，查看首次默认配置是否找到了依赖。输出路径须不存在。自定义设置、驱动和实际加载能力仍需通过「播放示例」验证。

~~~powershell
Start-Process .\whicc.exe -ArgumentList '--doctor files.json' -Wait
Get-Content -Encoding UTF8 files.json
~~~

## 凭据和本地翻译文件

在「常规」或「翻译服务」点「管理凭据」，按服务和地址选择已有凭据。选中后直接在翻译页替换或删除。新增时先选服务和地址，再填密钥。「保存密钥」仅更新这条凭据，不会切换服务。当前连接正在用它时，翻译会重新连接。「保存并启用」同时应用模型和服务。密钥存入当前 Windows 用户的凭据管理器，页面不会回显旧值。删除当前使用的密钥时，界面切回本地翻译。

「常规」显示本机 llama.cpp 引擎和翻译模型的路径及文件大小。「打开位置」在资源管理器中定位文件。「更换文件」可以分别选择其他磁盘上的 llama-server.exe 和 GGUF。外部 Ollama、LM Studio 或远程服务器的存储由各自服务管理。

- 需要换盘时，在目标磁盘安装完整的受信任引擎，例如在程序目录运行 `./Install-Whicc.ps1 -Llama -Destination D:\whicc`。选择 `D:\whicc\runtime\llama\llama-server.exe`，保留其同目录 DLL。请勿单独挪动 LM Studio 管理的程序文件。
- 「复制模型并切换」选择新的 .gguf 文件名。程序在后台复制，检查 GGUF 标识和长度，成功后切换。不会覆盖已有文件，原文件保留。空间紧张时，先验证新模型能翻译，再自行清理不再使用的旧副本。
- 「引擎自动查找」「模型自动查找」清除各自的手动指定。命令行查询可查看完整路径。

## 让本机 Agent 配置 whicc

给 Agent 的示例指令

> 请按 https://github.com/nbzz/whicc-win/blob/main/windows-native/INSTALL.md 在 Windows 上安装 whicc，配置 CUDA 版 Nemotron 3.5 ASR 和混元 Hy-MT3 7B Q8，播放示例并确认中英双语字幕正常显示。

如果用户指定了模型目录，将 `-ModelDir` 附在安装命令中。若已有旧模型且需要迁移，也要显式安装并校验新目录中的模型。验证时可以执行 `Start-Process .\whicc.exe -ArgumentList "--ui-test sample.json" -Wait` 并检查新生成的报告中 `streaming_ui` 为 `ok`、`history` 大于零。

默认流程先运行 `{"op":"default"}`。如果提示缺少组件，按返回的参数调用安装目录中的 Install-Whicc.ps1，再运行 default。源码版从 windows-native 目录运行安装脚本时附加 `-Destination .\dist`。检查返回的 backend 为 Local、device 为 CUDA，asr 和 weights 分别指向 Nemotron 3.5 和 Hy-MT3-7B-Q8_0.gguf，再用 inspect 回读。预设按标准文件名查找，不会用 1.8B 替代 7B。自定义文件名可使用 configure 指定路径。预设只检查文件存在性，实际推理请启动后点「播放示例」。示例在本机合成，需在 Windows 设置中安装英语语音包。

在同一 Windows 用户下启动 `whicc.exe --agent`，重定向 stdin 和 stdout。一次写入一个 UTF-8 JSON 对象并关闭输入，读取 JSON 输出。成功返回 ok=true 和退出码 0，失败返回 ok=false 和非零退出码。查询可与新版界面并存。写入前退出 whicc，避免正在运行的实例覆盖设置。只在用户明确授权的情况下操作凭据。真实密钥通过受保护的输入源传给子进程的标准输入，不放进命令行、文件、聊天或日志。

PowerShell 7 无密钥示例

```powershell
'{"op":"default"}' | .\whicc.exe --agent | ConvertFrom-Json
'{"op":"inspect"}' | .\whicc.exe --agent | ConvertFrom-Json
```

| op | 请求字段和作用 |
| --- | --- |
| default | 使用本机 CUDA、Nemotron 3.5 ASR 0.6B 和 Hy‑MT3 7B Q8。保留语言、显示模式、外观和已保存的其他服务。不会自动下载文件。 |
| inspect | 返回已启用的 backend、services、完整文件路径、语言和显示模式。credentials 只列服务和地址，vault_available 为 false 表示该进程无法读取凭据管理器。 |
| configure | 必填 backend，取 Local 或 inspect 返回的服务标识。可选 base、model、key、source、target、mode、ui_language、engine、weights、asr。仅更改所给选项。文件路径须为已存在的绝对路径，空字符串恢复自动查找。mode 可用 Both、Translated 或 Original。 |
| set_key | 必填 backend、base、key。添加或替换指定地址的凭据，不切换服务。 |
| delete_key | 必填 backend、base。删除该条凭据，当前服务必须鉴权时切回 Local。 |

Magpie 使用网关密钥。请勿使用管理网页的 k 参数。HTTP 仅用于可信局域网。configure 校验并保存设置，不调用付费接口、不启动采集。用 inspect 核对后，再按需要从界面测试连接。
