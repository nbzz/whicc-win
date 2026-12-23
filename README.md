<div align="center">
  <img src="windows-native/assets/whicc.png" width="80" alt="whicc">
  <h1>whicc-win</h1>
  <p><strong>whicc 是一款 Windows 实时字幕工具，利用 NVIDIA 显卡的 CUDA 算力在本地识别语音并流式翻译。</strong></p>
  <p>看外语直播、上网课或开会时，原文和译文悬浮在当前窗口上方，边说边更新。</p>
  <p><strong>简体中文</strong> · <a href="README.en.md">English</a> · <a href="LICENSE"><strong>MIT + NO CLAUDE</strong></a></p>
</div>

**复制给 Agent，一句话安装** · **[完整安装指南](windows-native/INSTALL.md)**

```text
请按 https://github.com/nbzz/whicc-win/blob/main/windows-native/INSTALL.md
在 Windows 上安装 whicc，配置 CUDA 版 Nemotron 3.5 ASR 和混元 Hy-MT3 7B Q8，
播放示例并确认中英双语字幕正常显示。
```

[Windows 安装包与便携版](https://github.com/nbzz/whicc-win/releases/latest) · [macOS 版](https://github.com/nbzz/whicc/blob/main/README.zh.md) · [硬件支持](#硬件支持) · [翻译流水线](#翻译流水线) · [代码架构](#代码架构)

## 字幕效果

**原文 + 译文**　逐句配对，向上滚动可回看。

![双语字幕，英文原文下方显示对应中文译文](windows-native/docs/history.png)

**仅原文**

![仅显示英文识别结果](windows-native/docs/original.png)

**仅译文**

![仅显示对应的中文译文](windows-native/docs/translated.png)

<details>
<summary>查看居中双语和段落阅读效果</summary>

**居中双语**

![居中显示当前一句及其译文](windows-native/docs/center.png)

**段落阅读**

![连续译文合并为段落](windows-native/docs/article.png)

</details>

## 界面预览

| 实时字幕 | 翻译服务 |
| :--- | :--- |
| [![实时字幕首页，英语转简体中文，显示音量和模型状态](windows-native/docs/home.png)](windows-native/docs/home.png) | [![本地翻译界面，选择混元 7B、引擎位置、上文和术语表](windows-native/docs/translation.png)](windows-native/docs/translation.png) |
| 系统音频、麦克风或指定应用（Windows 11） | 模型、服务地址、密钥与术语表 |

点击设置窗口的 **×** 或按 `Alt+F4`，可选择**在后台运行**、**退出 whicc** 或**取消**。后台运行会保留当前字幕和识别状态，点击托盘图标可恢复设置。最小化会把设置窗口留在任务栏。字幕窗口的 **×** 只隐藏字幕。

## 为什么优先用本地引擎

直播里，讲者说到一半就可能改口。**本地引擎可以边听边译**，原文修订后，译文在原位更新。为避免把未确认的内容发到外部，whicc 对远程接口只提交定稿。

| | 本地识别 + 本地翻译 | 本地识别 + 在线翻译 |
| --- | --- | --- |
| 首次看到译文 | 可以从草稿开始 | 等待断句定稿和网络往返 |
| 网络和隐私 | 模型装好后可离线运行，音频和字幕留在本机 | 音频留在本机，字幕文本发给服务商 |
| 长时间使用 | 无按量 API 费用，占用本机算力 | 节省本机显存，受服务商配额、计费和网络影响 |

本地方案适合长时间观看和私人会议。显存紧张、同时运行游戏时，可将翻译交给局域网中的另一台电脑或在线服务。实际速度和译文质量取决于模型、硬件和语言组合。

## 硬件支持

- **Windows 11 x64** 已实测。可采集系统音频、麦克风，或只采集指定应用及其子进程。
- **Windows 10 22H2 x64** 为实验性支持，尚未在真机验证。请选择系统音频或麦克风。「指定应用」会置灰，悬停可查看原因。系统音频会包含其他应用的声音。

国内优先使用模型镜像，下载中断可续传。可在提示末尾加上「模型放到 `D:\whicc-models`」。

默认全本地方案首次下载约 10.65 GB，建议预留至少 16 GB 磁盘空间。播放示例需要 Windows 英语语音包。

| 硬件 | 推荐配置 |
| --- | --- |
| NVIDIA 显卡，驱动兼容 CUDA 13 | 默认使用 Nemotron 3.5 ASR 0.6B + Hy-MT3 7B Q8。已在 RTX 5080 16 GB 上完成 [65 分钟测试](windows-native/docs/CS50.md)。 |
| NVIDIA 显存有限 | 换用 Hy-MT3 1.8B Q8，或只在本机做识别。 |
| x64 CPU、AMD 或 Intel 显卡的电脑 | 识别设备可选 CPU，翻译可用局域网或在线服务。默认安装包未提供 AMD / Intel GPU 加速，CPU 实时性需实测。 |

<details>
<summary>翻译服务与隐私</summary>

**翻译服务** 支持 LM Studio、Ollama、Magpie、DeepL 及其他[兼容接口](windows-native/README.md#翻译设置)。地址、模型和密钥在同一页填写。**常规** 里可以管理 Windows 凭据、定位引擎和复制模型到其他磁盘。

使用内置识别引擎时，音频留在本机。启用远程翻译后，定稿文本、可选上文和匹配的术语可能发给服务商。Magpie 即使部署在本机，也可能转发到云端。

</details>

## 翻译流水线

**字幕已经上屏，识别器仍可能修订前面的词。** 下面用站台广播演示本地翻译如何处理修订。图中的版本号只用于说明先后顺序。

```mermaid
sequenceDiagram
    participant A as 识别与断句
    participant C as 字幕状态
    participant T as 本地翻译
    participant V as 悬浮窗口
    A->>C: 第 42 句 · 草稿 1 · The train leaves at nine
    C->>V: 先显示原文
    C->>T: 提交草稿 1
    T-->>C: 火车九点出发
    C->>V: 更新第 42 句的译文
    A->>C: 草稿 2 · 追加 from platform two
    C->>V: 追加原文，暂留仍有效的译文
    C->>T: 提交草稿 2
    A->>C: 草稿 3 · 把 nine 修订为 ten
    C->>V: 替换原文，撤下失效译文
    T-->>C: 草稿 2 的译文晚到
    C->>C: 版本已失效，丢弃
    A->>C: 第 42 句定稿
    C->>T: 提交定稿和可选上文
    loop 逐段返回
        T-->>C: 同一句的译文快照
        C->>V: 在原位置更新译文
    end
    C->>V: 将「火车十点从二号站台出发」保留为历史
```

| 环节 | 实现与取舍 |
| --- | --- |
| 连续语音切换语言 | [识别进程](windows-native/src/asr.rs) 每 20 ms 接收一批音频。模型已定稿但文字停止更新时，可利用最近最多 800 ms 已采集的声音找回下一句开头。短句混说和背景音乐仍可能造成漏词或误识别。 |
| 识别与断句 | [Segmenter](windows-native/src/segment.rs) 比较前后两次识别快照，找出稳定前缀和可读边界。视觉换行不重置识别器的声学上下文。 |
| 何时翻译 | [Captions](windows-native/src/captions.rs) 对同一句的草稿请求设置 310 ms 最小间隔，少于 3 个字符的草稿等待 400 ms。定稿直接提交。仅原文模式不启动翻译。 |
| 哪些内容可以发送 | [RemoteScope](windows-native/src/engine.rs) 对远程目标只放行启用后新开始且已定稿的句子。切换远程地址或模型时，不补发历史、当前半句或切换前的上文。 |
| 翻译排队 | [Translator](windows-native/src/service.rs) 合并待处理的草稿，保留定稿。工作线程的待处理队列最多容纳 8 个请求，超限时移出最早的请求并报告积压。同一句原文未变时可复用上一次译文。 |
| 结果回写 | [Captions::apply](windows-native/src/captions.rs) 用句子 ID 找到对应行，再检查版本和原文前缀。新的流式结果只有一两个字时，避免用它覆盖更完整的可读草稿。 |
| 换行与回看 | 保留最近 120 组。双语支持逐句配对和上下分区。分区模式下两种语言独立滚动，回看时按句同步。[排版层](windows-native/src/paint/wrap.rs) 尽量保留已有换行。[article.rs](windows-native/src/article.rs) 从当前译文重新组成段落，修订不会重复追加。 |

## 代码架构

Windows 客户端由 Rust 编写。主进程管理窗口、会话和字幕历史，识别工作进程与本地翻译服务各自加载模型。下图展示默认路径，以及替换翻译服务时的边界。

![主进程由会话调度识别与翻译，两条路径分别通过管道和 HTTP 连接外部进程](windows-native/docs/architecture.svg)

- **进程与线程**　[engine.rs](windows-native/src/engine.rs) 用容量为 128 个音频包（约 2.56 秒）的通道分隔采集和管道写入。识别输出与译文通过事件返回 `Session::tick`。更换翻译服务时，识别和采集可以继续运行。
- **接入翻译服务**　[providers.json](windows-native/providers.json) 定义默认地址和模型，[providers.rs](windows-native/src/providers.rs) 管理地址校验和凭据范围，[service.rs](windows-native/src/service.rs) 实现请求及响应解析。新增协议需要相应的适配代码。
- **配置与自动化**　[agent.rs](windows-native/src/agent.rs) 和设置界面共用配置文件。Agent 通过标准输入输出交换 JSON，查询只列凭据所属的服务和地址。密钥保存在 Windows 凭据管理器中。

## 65 分钟后，翻译会越积越慢吗？

在 Windows 11、RTX 5080 16 GB 上，用 Nemotron 3.5 ASR 和 Hy-MT3 7B Q8 对同一段 CS50 课程做了两轮等速回放。两轮都没有观察到持续积压。

| 测试构建 | 完成译文 | 前 10 分钟 P95 | 后 10 分钟 P95 |
| --- | ---: | ---: | ---: |
| 连续双语 | 1,077 组 | 890 ms | 726 ms |
| 仅译文段落 | 1,078 组 | 849 ms | 755 ms |

P95 从参考字幕结束算到对应译文首次更新，不含冷启动，整句可能仍在生成。两轮的后端和软件版本不同，不能据此比较排版模式的速度。[测试条件、分时统计和翻译质量抽查](windows-native/docs/CS50.md)

## 开发与贡献

安装 Rust stable MSVC、Visual Studio C++ 构建工具和 Windows SDK 后，从仓库根目录运行以下命令。

```powershell
Set-Location windows-native
.\build.ps1
.\dist\whicc.exe
```

源码构建和窗口测试无需模型。将模型和运行库安装到构建目录时，给安装脚本加上 `-Destination .\dist`。[Windows CI/CD](.github/workflows/windows-native.yml) 检查格式、Clippy、测试和解压后的程序。匹配版本的标签只创建发布草稿，由维护者审核后发布。

- [提交 Issue](CONTRIBUTING.md#提交-issue) 前请先查重，每条聚焦一个问题，附版本、复现步骤和脱敏后的结果。
- [提交 PR](CONTRIBUTING.md#提交-pull-request) 请说明改动范围和验证结果。界面改动附前后截图，性能改动附同条件数据。
- [安全问题](SECURITY.md) 请私下报告，不要公开密钥、私人字幕或录音。

[MIT + NO CLAUDE（MITNC-1.0）](LICENSE) · [第三方组件](windows-native/THIRD_PARTY.md) · [开发与测试](windows-native/CONTRIBUTING.md)

本项目采用 [MITNC-1.0](https://github.com/the-shop/mitnc/blob/main/LICENSE)。再分发须保留许可中的排除条款。第三方组件遵循各自许可。

## 友情链接

[LINUX DO](https://linux.do/) · 技术交流与开源分享社区
