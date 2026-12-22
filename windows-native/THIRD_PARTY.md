# whicc Windows · 第三方组件

whicc 的源代码使用仓库根目录的 MIT + NO CLAUDE 许可（MITNC-1.0）。以下项目保留各自的授权和署名。分发前请核对实际打包内容以及图标、样本素材的授权。

## 压缩包内

- Windows 客户端由 Rust 编译。打包脚本按照 Cargo.lock 收集本目标的依赖、构建依赖及测试依赖的许可文件，详见压缩包内的 `licenses/index.txt` 和各依赖目录。构建依赖、测试依赖不一定链接到客户端。
- [Inter](https://github.com/rsms/inter) 和 [Noto Sans SC](https://github.com/google/fonts/tree/main/ofl/notosanssc) 使用 SIL Open Font License 1.1。字体与原始许可放在 assets 目录。
- [Material Icons](https://github.com/google/material-design-icons) 使用 Apache License 2.0。[Font Awesome Free](https://fontawesome.com/license/free) 字体使用 SIL OFL。原始许可随字体提供。
- 程序图标来自 whicc 项目提供的原始图像。示例由 Windows 英语语音在本机即时合成。仓库和安装包不含录音、课程视频或字幕文件。

## 可选下载

安装器使用固定的上游版本及 SHA-256。模型和运行库独立下载，客户端压缩包不含这些内容。

- [NeMo Speech.cpp v0.3.1](https://github.com/NVIDIA/NeMo-Speech.cpp/releases/tag/v0.3.1) 的 Windows x64 CUDA 包，许可、NOTICE 和第三方声明位于解压后的 `share/licenses/nemo-speech`。
- [Nemotron 3.5 ASR 0.6B](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b/tree/1c8deaecc64b91f034d73e08dd8b64625eb3395d) 的 Q8 GGUF。请查阅权重对应版本的模型卡和许可。
- 腾讯混元 [Hy-MT3-7B-GGUF](https://huggingface.co/tencent/Hy-MT3-7B-GGUF/tree/4447cb3fa166b0a9b7219fe942a7fa979ac46423) 和 [Hy-MT3-1.8B-GGUF](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF/tree/02969629feae5b30a9c084179517a5de188f8862)。[模型说明](https://huggingface.co/tencent/Hy-MT3-7B)介绍了术语及背景信息提示方式。
- [llama.cpp b13581](https://github.com/ggml-org/llama.cpp/releases/tag/b13581) 及配套的 CUDA 运行组件，适用上游许可和 [NVIDIA CUDA 许可条款](https://docs.nvidia.com/cuda/eula/index.html)。LM Studio 由用户另行安装和管理。
- FFmpeg 仅用于开发人员主动执行的本机视频诊断，不属于客户端运行依赖。
