# whicc · Windows 原生字幕

[凭据管理、引擎和模型换盘、Agent 配置协议](INSTALL.md#凭据和本地翻译文件)

[首次安装](INSTALL.md) · [长视频测试](BENCHMARKS.md) · [开发与打包](CONTRIBUTING.md) · [依赖许可](THIRD_PARTY.md)

解压后双击 `whicc.exe`。源码构建的程序位于 `dist\whicc.exe`。启动时只打开设置首页，不采集音频。选择「播放示例」可静默识别 Windows 在本机合成的英语语音，需要已安装英语语音包。点「开始」使用 Windows 默认播放设备的混音，等到显示「识别中」再播放视频。麦克风需要主动选择。Windows 10 22H2 仅提供系统音频和麦克风，悬停在灰色的「指定应用」上可查看原因。在 Windows 11 上，要排除其他程序的通知和音乐，可在「音频来源」选择播放器或浏览器的进程。Windows 会采集它和它的子进程，同一个浏览器的多个标签页可能共用这些进程。程序退出后停止这路采集，不会切换到全系统。进程选择不保存到下一次启动。

Windows 客户端、WASAPI 采集、重采样、识别进程适配、字幕状态、翻译调度和界面均使用 Rust。界面通过 Win32、Direct2D、DirectWrite 绘制。推理由 NVIDIA NeMo Speech 和 llama.cpp 原生组件执行。无需 Python、Node、浏览器或旧版后端。当前范围为 Windows 文本字幕。

「关于 whicc」第一栏可打开 GitHub 项目、访问作者主页或通过默认邮件应用联系作者。

## 一句话配置

默认方案在本机运行 **Nemotron 3.5 ASR 0.6B + Hy‑MT3 7B Q8**。识别使用 NVIDIA CUDA，翻译由 whicc 启动本机 llama.cpp，无需 API 密钥。将下面这句话发给能操作本机的 Agent。

> 请按 whicc 的 INSTALL.md 配置本地实时字幕，用 CUDA 跑 Nemotron 3.5 ASR 0.6B，用 llama.cpp 跑混元 Hy‑MT3 7B Q8，优先复用已安装的模型和引擎，只补齐缺少的组件，保留我的语言和字幕外观，完成后回读验证。

退出 whicc 后，在解压目录用 PowerShell 7 运行以下命令也能应用这套预设。

~~~powershell
'{"op":"default"}' | .\whicc.exe --agent | ConvertFrom-Json
~~~

程序先检查 NeMo 运行库、识别模型、llama-server.exe 和 7B 权重。缺少组件时会列出安装参数，保留原配置。首次完整安装约下载 10.65 GB，建议至少预留 16 GB 磁盘空间。安装后再运行一次上面的命令。已装好 7B 的用户可以直接复用 LM Studio 中的标准文件，具体见[安装指南](INSTALL.md)。

## 操作

- 在「常规 → 界面语言」中选择跟随系统、简体中文、繁體中文、English、日本語或 한국어。默认跟随 Windows 显示语言，暂未支持的语种回退到英语。更改立即生效并自动保存，保留字幕历史、回看位置和当前识别及翻译设置。系统文件选择器、颜色对话框和外部服务返回的错误详情可能使用其他语言。

- 首页集成了音频、语言、识别和翻译服务、字幕外观以及开始、暂停、停止。点服务卡片可以打开对应设置。
- 音频来源可以按应用名或进程 ID 搜索。字体和语言支持中文名、英文名搜索，语言还可输入代码。用方向键或滚轮浏览，按 Enter 选中、Esc 返回。LM Studio 和 Ollama 可直接输入局域网地址，如 `192.168.1.20:1234` 或 `192.168.1.20:11434`。
- 识别支持自动检测及 [Nemotron 3.5](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b) 可直接转写的 32 个地区选项，不含需微调的 8 项。目标列表按 [Hy-MT3](https://huggingface.co/tencent/Hy-MT3-7B) 的 102 项语言和文字变体提供。模型质量因语言而异，自定义模型以实际能力为准。目标没有对应识别语言时禁用互换，地区变体互换时采用该语言的首选地区。自动识别互换时，原目标为英语则翻译到简体中文，其他情况翻译到英语。
- 字体列表显示内置字体和本机 DirectWrite 字体，含预览。字号可输入 14 到 72 的整数。字重从 300 到 900 共七档，部分系统字体会匹配到最接近的可用字重。阴影可选关闭、轻微、适中或明显。原文和译文共用字重和阴影，分别点选色块设置颜色，点「更多颜色」开启系统调色板。「恢复默认样式」重置字体、字号、字重、阴影、两种文字颜色和背景不透明度。
- 「语音识别」中可选均衡或快速。内置 Nemotron 使用 320 ms 或 160 ms 的流式解码步长，默认均衡。这是解码更新周期，实际显示延迟还包括音频缓冲、模型判断、翻译与绘制。自定义 ASR 进程自行决定解码参数。
- 「字幕外观」提供连续阅读、居中字幕两种布局，每种均支持仅原文、仅译文、原文加译文。可以设置字体、字号、原文色、译文色、背景不透明度和置顶。
- 选择「仅译文」后还可选「段落阅读」。译文按句更新，在同一行中连续排版，约五至六组后另起一段。滚动时冻结一份当前文字，按整行回看。切换识别或翻译语言、清空历史后释放这份文字。在仅译文下选择「连续阅读」可恢复逐句排列。
- 悬停字幕即可看到独立工具栏。鼠标停在任一按钮上可查看操作提示，提示跟随界面语言。工具栏左侧两个图标显示当前模式。第一个依次切换双语（双气泡）、译文（地球）、原文（单气泡）。第二个用横线表示左对齐或居中，仅译文时还可切换到段落阅读（等长横线）。按住字幕正文拖动窗口，拖动边缘调整尺寸。长句在窗内按整行滚动。手动调整高度后固定，切换布局、内容或字号可恢复自动高度。下次启动记住上次拖动的位置、宽度和手动高度。需要重置时打开「常规 → 字幕窗口位置和尺寸 → 恢复默认」。窗口较小时优先显示整行末尾。
- 滚轮或方向键回看最近 120 组字幕，Page Up / Page Down 每次移动三行或三组，Home 回看最早内容，End 或悬停工具栏的「回到最新」按钮返回最新。关闭「查看历史时暂停跟随」后，有新句时自动回到最新。停止保留历史，重新开始会清空。
- 仅原文会关闭应用启动的翻译进程。重新打开翻译时先补最近的缺失译文。切换目标语言会清除旧译文并重新排队。切换音源、源语言、ASR 模型或设备会重启识别。
- 点击设置窗口的 × 或按 Alt+F4，可选择「在后台运行」「退出 whicc」或「取消」。后台运行会隐藏设置，最小化则保留任务栏入口。隐藏或最小化浮窗不会停止采集。点击托盘图标或再次打开同一路径的程序可恢复设置。暂停会停止 WASAPI 客户端，已提交的内容仍可能返回。停止或退出 whicc 会释放本次启动的进程。使用外部 LM Studio 服务时，服务由用户管理。

| 快捷键 | 有焦点的 whicc 窗口 |
| --- | --- |
| Ctrl + Enter | 开始或停止 |
| Space | 暂停或继续。键盘焦点在控件上时激活该控件 |
| Ctrl + L / Esc | 显示或隐藏字幕 / 隐藏字幕 |
| Ctrl + , | 打开字幕外观 |
| Tab / Shift + Tab / Enter | 移动焦点 / 反向移动 / 激活 |
| ← / → | 调节已聚焦的透明度滑块 |

偏好设置保存在 `%LOCALAPPDATA%\WhiccNative\settings.json`。正常使用时 whicc 不写入音频和字幕历史。默认翻译只连接本机，选用外部服务会发送字幕文本。服务日志和数据留存由服务商管理。

## 构建与模型

需要 Windows 11 x64、Rust stable MSVC、Visual Studio C++ 构建工具和 Windows SDK。Noto Sans SC 随应用私有加载。以下命令在 `windows-native` 下执行。

~~~powershell
.\build.ps1 -InstallRuntime
cargo clippy --locked --release --all-targets -- -D warnings
~~~

`-InstallRuntime` 会在缺少内置识别运行库时下载 [NVIDIA NeMo Speech 0.3.1 Windows CUDA](https://github.com/NVIDIA/NeMo-Speech.cpp/releases/tag/v0.3.1) 并检查锁定的 SHA-256，解压到 `runtime\nemo`。已有运行库时可直接执行 `.\build.ps1`。CUDA 后端需要兼容 CUDA 13 的 NVIDIA 驱动，也可在语音识别页选择 CPU。CPU 仅改变识别设备，翻译仍由选定的服务处理。

这是项目内可运行版本。保留 `dist\assets` 字体、运行库以及对应权重。要把识别库、翻译引擎和两套权重安装到程序目录，可运行 `.\Install-Whicc.ps1 -Runtime -Llama -AsrModel -TranslationModel 7B -Destination .\dist`。构建脚本不下载或分发模型。识别和本地翻译页面都可以选择 GGUF 文件，选择的路径优先于下表默认值。替换权重需要模型与对应后端兼容。

| 组件 | 缺省值 | 环境变量 |
| --- | --- | --- |
| 项目根目录 | 从程序所在目录向上查找 windows-native/Cargo.toml | WHICC_ROOT |
| NeMo 原生 DLL 目录 | windows-native/runtime/nemo/bin | WHICC_NEMO |
| ASR 模型 | %LOCALAPPDATA%\whicc\models\nvidia--nemotron-3.5-asr-streaming-0.6b\nemotron-3.5-asr-streaming-0.6b.q8_0.gguf | WHICC_ASR |
| 翻译 GGUF | 优先 Hy-MT3-7B-Q8_0.gguf，其次 Hy-MT3-1.8B-Q8_0.gguf | WHICC_GGUF |
| llama-server.exe | 先查程序旁 runtime/llama，然后查 LM Studio 的 CUDA 12 后端 | WHICC_LLAMA |
| LM Studio | 默认端口 1234，模型 ID 默认为 hy-mt3-7b | WHICC_LM_MODEL、WHICC_LM_KEY |

手动选择的文件优先，其次是环境变量。自动查找识别权重时先看程序旁的 `models` 目录，再看上表的本机路径。翻译权重按模型大小依次在 `models`、`%USERPROFILE%\.lmstudio\models\tencent\Hy-MT3-<大小>-GGUF` 和项目 `build/simul` 下查找。在翻译服务页可以选择发现的模型或浏览 GGUF 文件。模型兼容性取决于运行库版本。

默认使用本机托管的 llama-server 进程。使用 LM Studio 时请先在本机或局域网主机启动服务并加载模型，在翻译页填写地址和模型 ID。接口需支持 OpenAI 兼容的流式 `/v1/chat/completions`。翻译失败时临时显示原文。全系统和麦克风模式使用 Windows 默认端点，切换系统默认端点后需要重新开始。指定应用使用 Windows 进程回环，按进程树隔离。此模式要求 Windows Build 20348 或更高版本，低于该版本时只提供系统音频和麦克风。

## 翻译设置

在「翻译服务」第一行选择服务，填写模型 ID 和密钥，点「保存并启用」。已选服务在下次启动时保留。可先停止采集，点「测试连接」翻译固定例句 `Hello, world!`。这会发出一次可能计费的请求，测试不读取字幕或术语表。预填模型 ID 可修改，可用性随账户、地区和服务商调整。

| 服务 | 接入方式 |
| --- | --- |
| llama.cpp、LM Studio | 内置 llama.cpp 自动分配回环端口。LM Studio 可编辑完整地址和模型 ID，可填局域网 IP 和端口 |
| [哔哩哔哩 Index-Translate](https://github.com/bilibili/Index-Translate/blob/main/inference/llm/call_api.py) | 免费公开 HTTPS 接口，固定使用 `Index-Translate-35B-A3B`，无密钥，关闭思考并流式接收译文。服务可用性和限流由上游决定 |
| [Magpie](https://usemagpie.ai/docs/integrate) | 本机或局域网路由网关。可从下拉框选择模型或路由组，也可输入完整 ID，如 `provider/model` 或 `group/live`。费用及数据去向取决于上游路由 |
| [Ollama](https://docs.ollama.com/api/openai-compatibility) | 默认连接本机 11434，填写已安装的模型 ID。可直接修改地址及端口 |
| [DeepSeek](https://api-docs.deepseek.com/)、[阿里云百炼](https://help.aliyun.com/zh/model-studio/compatibility-of-openai-with-dashscope)、[Kimi](https://platform.moonshot.cn/docs/api/chat)、[硅基流动](https://docs.siliconflow.cn/cn/api-reference/chat-completions/chat-completions) | 预设聊天接口，百炼使用北京地址，其他区域可自定义 |
| [OpenAI](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create)、[Gemini](https://ai.google.dev/gemini-api/docs/openai)、[OpenRouter](https://openrouter.ai/docs/quickstart) | 使用各自的 Chat Completions 接口 |
| [DeepL API Free / Pro](https://developers.deepl.com/api-reference/translate) | 按套餐选择端点，整句返回，可提供上文，不使用本地术语表。目标语言以服务商支持范围为准 |
| 自定义 | 填写基础地址，程序追加 `/chat/completions`。支持流式 SSE 或整句 JSON |

**编辑接口地址** 「测试连接」只用当前输入翻译固定示例，测试不会保存密钥或切换服务。切换服务或离开页面会丢弃未保存的编辑。 在「设置 → 翻译服务」中修改地址，选「保存并启用」后会按服务保存。预设服务可点「恢复默认」还原地址，模型 ID 单独保留。Magpie 使用「使用本机」。地址可填写基础路径，也可粘贴包含 `/chat/completions` 的完整聊天接口，DeepL 则使用 `/translate`。更换地址不会自动转换协议。不要将密钥放进网址。公网使用 HTTPS，本机及私有局域网 IP 可使用 HTTP。HTTP 会明文传输密钥和字幕，请仅在可信网络使用。

**本机 Magpie** 初次配置或点「使用本机」时，从 `%USERPROFILE%\.config\magpie\settings.json` 读取端口，若设置了 `XDG_CONFIG_HOME` 则优先使用该目录。找不到端口时使用 `127.0.0.1:3425`。未填写网关密钥时，whicc 检查 `/api/hello` 并使用本机应用标识 `magpie-whicc`。如果本机网关部署在容器内，也可填写网关密钥。

**[局域网 Magpie](https://usemagpie.ai/docs/remote)** 在网关所在电脑启用局域网共享，复制共享地址，为 whicc 创建有模型访问权限的网关密钥。在 whicc 的 Magpie 设置里填入地址（例如 `http://192.168.1.20:3425` 或 `192.168.1.20:3425`）和网关密钥。地址末尾的 `/v1` 可以省略。点击「刷新列表」读取当前密钥有权访问的模型，选择后点「保存并启用」。刷新仅请求模型列表，「测试连接」会发送例句。地址变化后重新刷新并保存。网关密钥按地址分别保存在 Windows 凭据管理器中。上游账号和密钥留在 Magpie。

**区分 Magpie 的两种密钥** [网页管理链接](https://usemagpie.ai/docs/docker)中的 `?k=` 是网页登录凭证。whicc 会移除这个参数，不会把它当作网关密钥。请在 Magpie 的「网关 → 网关密钥」中创建专用密钥。独立网关通常监听 3425。支持转发 `/v1` 的 Magpie Web 也可使用 3430，具体以实际映射为准。

需要密钥的新增接口按服务将密钥保存在 Windows 凭据管理器，绑定到接口地址。「翻译服务」可修改模型、替换或删除密钥。请求不跟随重定向。自定义地址和模型名保存在设置中，请勿在这些字段内填写密钥。

切换至云端或自定义接口后，仅发送新开始并定稿的句子，避免上传先前的历史和反复修订的草稿。翻译可携带已启用的上一句或匹配的术语。仅原文时停止翻译。若请求失败，暂停该服务并保留语音识别，排查后可点「重新连接」。重试或切换目标语言时，可能重新发送本次启用该服务后的句子。各服务的费用和数据保留策略由服务商决定。

![翻译设置](docs/translation.png)

「参考上一句原文」只把相邻的上一组原文作为背景，供本地模型判断指代，默认开启，可以在翻译服务页关闭。英语出现带逗号的明确否定对比时，独立处理这一句。对于时间跨度和截止时间的否定对比，提示中会改用等义的英文对比表达，原文不变。每种目标语言都可单独导入 UTF-8 术语表，格式见 [示例](examples/terminology.zh.tsv)。每行以一个制表符隔开原词和译法，# 开头为注释。最多 2048 项、256 KiB，单列最多 64 个字符。每次最多匹配 6 个术语，优先匹配更长的词。匹配时使用术语提示，其余时候根据设置使用背景或普通翻译。提示不保证模型总会采用指定译法。更改配置会重启翻译服务，保留已完成的译文。切换目标语言会重新翻译历史。

## 更换 ASR 引擎

默认由同一个 whicc.exe 启动独立识别进程。通过环境变量 `WHICC_ASR_WORKER` 可以改用可信的本地适配器可执行文件。更换进程不需要修改字幕渲染、音频采集或翻译队列。

- 启动参数为 `--asr-worker <语言或 auto> <cuda 或 cpu>`。
- 标准输入接收单声道 16 kHz、小端 f32 PCM，每次通常 20 ms，结束时关闭管道。没有 WAV 头。
- 标准输出只写 UTF-8 JSON Lines，每条后刷新缓冲。先返回 `{"kind":"ready","text":"cuda"}`，再返回 `draft` 或 `final`。text 字段表示当前分句的完整快照，可以修订。final 结束这一句，空 final 提交最后一版。
- 输入结束后冲刷尾句，再发 `{"kind":"end","text":""}`。错误用 `{"kind":"error","text":"错误说明"}`。不要向标准输出写普通日志。

## 断句与换行

流式识别给出整句快照。界面建立独立的阅读分段，优先选择稳定句末、分句标点和短语边界，保留小数和常见缩写。视觉断句不会重置模型的声学上下文。识别到文字后，若持续低音量或遇到全静音剪切点，识别器会先输出旧流的尾部，再复用已加载的模型开启新流。连续讲话时，若模型定稿且识别文字停止增长，识别器会尝试用最近最多 800 ms 已收到的声音恢复下一句的开头。它不等待未来音频，也不并行加载第二套模型。背景音乐、多人重叠和句内切换仍可能造成漏词、重复或误识别。极长无停顿的语音仍有安全长度限制。翻译请求使用分段编号与修订号，仍有效的前缀译文可以先显示，已被改写的原文不能接收旧翻译。

[阅读层](src/reading.rs) 立即显示新增文字。翻译模型从头生成时，保留较完整的草稿，允许局部修订，定稿到达后以定稿为准。[排版层](src/paint/wrap.rs) 按 DirectWrite 的实际测量结果保留仍放得下的换行位置。调整窗口宽度、字体或字号会重新排版。这些处理只影响显示。

- **逐句配对**把原文和对应译文排在一起，译文到达前保留位置。
- **上下分区**让原文和译文独立滚动。下一句原文先到时，上区立即显示，下区保留上一句译文。历史文字沿用所选颜色。相邻的短语在同一行接续，按可用宽度换行。滚轮回看仍按原始分段同步。
- 窗口较小时优先显示最新内容，有余量时保留刚定稿的上一句。

## 验证

`cargo test --locked --release` 运行音频、状态机和离屏渲染测试，预览 PNG 位于 `target\previews`。命令行诊断将结果写入尚不存在的 JSON 文件，成功时退出码为 0。可使用 PowerShell 的 `Start-Process -Wait -PassThru` 等待 GUI 子系统程序结束。

| 参数 | 验证范围 |
| --- | --- |
| --doctor report.json | 检查默认文件路径和组件存在性，不加载模型 |
| --quality-test report.json | 本地翻译 20 组评审样例，比较单句、上文和术语提示 |
| --summarize-test video.json report.json | 对既有诊断报告按 5 分钟统计延迟和完整性 |
| --demo | 打开应用并静默回放内置英语样本 |
| --window-test report.json | 隐藏创建主窗口、浮窗和独立工具栏，检查八个页面、七种显示组合与段落滚动 |
| --probe report.json | 初始化 WASAPI 默认播放端点，不开始录音 |
| --self-test report.json | 内置样本端到端识别与翻译，报告含最后四组字幕 |
| --ui-test report.json | 隐藏窗口完整回放示例，验证实时草稿、暂停、滚轮回看、恢复跟随及最终配对 |
| --ui-soak-test report.json | 隐藏窗口连续回放十轮，记录字幕重绘次数及 GDI、USER 句柄变化 |
| --switch-test report.json | 示例音频中暂停、恢复、切换三种模式与补译 |
| --soak-test report.json | 连续回放 36 轮样本，报告含最后四组字幕 |
| --replay-test input.wav 480 report.json | 按实时速度读取指定秒数的 16 kHz 单声道 PCM16 WAV，只输出统计值 |

### 系统回环与实际视频

以下两种诊断需要 PATH 里有 FFmpeg，正常使用字幕不需要。输入应是本机可信媒体文件，秒数选择 5–10800 的整数并小于媒体时长。报告路径须尚不存在。

~~~powershell
Start-Process .\dist\whicc.exe -ArgumentList '--video-test target/nasa.webm 118 target/report.json' -Wait -PassThru
~~~

- `--video-test` 要求视频流和音轨。FFmpeg 解码视频帧后丢弃画面，音频由独立 WASAPI 播放流按系统时钟送入默认输出端点。隐藏窗口使用正常的识别、翻译和 DirectWrite 绘制流程。
- `--track-test` 使用相同的回环流程，只要求有音轨。项目内的 `videoplayback (2).mp4` 是纯音频容器。
- 诊断播放器将自身信号限制在 −120 dBFS，不修改系统音量或静音开关。通过开头的低电平同步音校准采集时钟和增益，再把回环音频送入识别器。若系统出现其他明显声音、声卡吞掉微弱信号或媒体不完整，测试可能中止。请勿在会议等敏感场景使用全系统诊断。
- 设 `$env:WHICC_TEST_PROCESS='1'` 可以改用测试进程的应用回环。测试结束后可执行 `Remove-Item Env:WHICC_TEST_PROCESS` 恢复默认测试方式。独立进程和桌面混音采样链路不同，报告标有 `process_loopback`。
- 媒体旁若有同名英文 SRT，结束后会对英文分词做编辑距离对齐。仅匹配上的字幕尾词用于统计。报告中的 `source_vs_cue_end_ms` 为含稳定尾词的原文首次更新相对 SRT 结束的时间，`translation_revision_vs_cue_end_ms` 是包含对应原文修订的翻译首次更新相对同一时刻的时间，未必已完成整句翻译。基准时钟以回环接收同步音为原点，单列播放起点到回环的偏差。数据不是屏幕光子延迟、声学词尾的精确测量或译文质量评分。无 SRT 时不会估算绝对延迟。
- 设置 `$env:WHICC_TEST_SPLIT='1'` 可测试上下分区，默认测试逐句配对。报告中 `presentation` 对比同一批绘制帧进入阅读层前后的译文草稿，分别统计非追加改写、缩短、首字推迟和定稿不一致。改写和缩短不计定稿。这些计数不测量屏幕像素位移。
- 回环报告默认只保留数字、模型名、运行设置和分段时间。只有显式配置 `WHICC_TEST_REVIEW` 的视频诊断会另存识别文本和译文，请勿在私人素材上启用。若需要比较响应模式，可只在测试进程环境中将 `WHICC_RIGHT_CONTEXT` 设为 1 或 3。

诊断命令使用默认设置和环境变量，不覆盖个人偏好。首字时间从识别器就绪开始，包含样本前导静音，不是模型单次推理耗时。测试不衡量翻译准确率。

### 历史基准 · 1.8B

使用 [NASA Artemis I](https://svs.gsfc.nasa.gov/14195/) 发布的 WebM 视频和英文 SRT，对比前 118 秒。两次测试均使用默认播放设备全系统回环、Nemotron 3.5 0.6B Q8 CUDA 以及 Hy-MT3 1.8B Q8。以两个模式均能对齐的 27 个字幕末词为准，均衡模式的译文刷新中位数为 511 ms，P95 为 784 ms。快速模式对应为 483 ms 和 869 ms。快速模式让其中 18 处原文更早出现，仅有 12 处译文更早出现，因此以翻译为主时推荐均衡。

这些结果仅代表本机和本次素材。原始测量、断句对比和窗口截图在本机的 `target\loopback-report.md`，清理构建缓存会删除报告。复测时请在同一播放端点按两种响应模式分别运行上述诊断，使用不同的输出路径。根据 JSON 中的 `alignment.matched_cues` 按 `end_ms` 取交集，再分别计算延迟分位数。
