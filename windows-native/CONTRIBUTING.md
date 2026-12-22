# 开发和打包

在 Windows 11 x64 上安装 Rust stable MSVC、Visual Studio C++ 构建工具与 Windows SDK。从仓库根目录开始。演示音频由 Windows 本地英语语音合成，可用 `cargo test offline_demo -- --ignored` 单独验证。字体和第三方声明位于 `windows-native/assets`。

~~~powershell
Set-Location windows-native
cargo fmt --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
.\New-WhiccPackage.ps1
.\Test-WhiccPackage.ps1
~~~

普通编译、单元测试和窗口验证不需要下载模型。需要 GPU 和音频设备的检查见 [BENCHMARKS.md](BENCHMARKS.md)。更改字幕渲染后，检查 `target/previews` 内每种模式的截图，并在一台有桌面的机器上实际拖动浮窗、切换显示器和键盘焦点。调试回放应使用有权处理的公开样本。反馈问题时请提供脱敏后的版本、Windows 缩放、音频格式、模型和复现步骤。不要在 issue 里附上个人路径、服务密钥、私人语音或字幕记录。

## 翻译界面

1. 将 [locales/en.json](locales/en.json) 复制为对应语言标签的 UTF-8 JSON 文件，例如 `locales/fr.json`。用该语言的自称填写 `_name`，如 `Français`。
2. 翻译各项的值，保留键名和占位符 `{n}`、`{name}`。例如 `language.ja` 只决定选择器中日语的显示名称。识别代码、模型提示词和术语表索引由程序单独管理。
3. 执行 `cargo test --locked --release`。构建脚本自动发现并嵌入语言包，检查键、空值与占位符。查看 `target/previews/ui_*.png`，检查各语言的首页、字幕外观和常规页。执行 `cargo build --locked --release` 后可在常规页选择新语言。

## 代码入口

| 模块 | 职责 |
| --- | --- |
| main、models、service | 设置、服务启动、模型路径、本机 HTTP 流和子进程回收 |
| sources、audio、asr、engine | 进程选择、WASAPI、音频重采样、识别进程、翻译队列 |
| captions、segment、language、article | 草稿修订、断句、术语提示、段落排版 |
| ui、panel、paint | Win32 消息、设置页面、DirectWrite 文字布局和字幕绘制 |
| i18n、locales、picker | 界面语言匹配、识别和翻译语言表、多语言搜索 |
| providers、provider_dialog、service、engine | 服务预设、Windows 凭据、请求协议、切换服务后的字幕范围 |
| render_tests、video、alignment、metrics | 离屏渲染、回环、参考字幕对齐、分时统计 |

## 翻译接口测试

[providers.json](providers.json) 集中定义各服务的初始地址与模型 ID，以 Rust 的 `Backend` 枚举名为键。它随程序编译，更新默认值后重新构建。现有用户保存的地址优先。协议和认证逻辑仍由 Rust 处理。请勿在预设文件中填写密钥。

常规测试通过本机模拟服务验证 Magpie 的身份检查、模型列表、路由组与翻译请求，以及哔哩哔哩的免密钥请求和流式响应。运行 `cargo test --locked --release service::tests::bilibili_live_sample -- --ignored --exact --nocapture` 可单独请求 B 站公开接口，发送固定英语例句，检查返回的中文译文。该测试默认跳过。

## 本地发行

`New-WhiccPackage.ps1` 从锁定依赖构建程序，在临时目录中按清单收集文件，生成 `dist/whicc-<版本>-windows-x64.zip` 和校验文件。不会上传、签名或建立 Git 标签。测试脚本验证 SHA-256、禁止打包的文件类型、许可清单、字体和解压后的窗口。更新版本时同步 Cargo.toml、Cargo.lock 和 whicc.rc。发布前检查模型 URL 与校验值、图标和演示素材授权、第三方许可和最低驱动要求。

对 GUI 的修改应保持键盘操作、音频采集状态和可见设置一致。变更识别进程接口时同步其 JSON Lines 文档。历史队列有容量上限，迟到的翻译不能覆盖新版原文。新增诊断默认不得写入真实音频或字幕文本。
