# 真实视频回环测试

[两轮 65 分钟实测与翻译质量抽查](docs/CS50.md)

## 结果如何解释

对有权处理的本地视频进行一次等速播放。FFmpeg 解码画面和音频。画面不显示，音轨送入 Windows 播放流。低电平同步音用于校准回环起点和增益。程序不会改动系统音量、静音或默认设备。不要在会议等敏感场景中执行全系统测试。

- `WHICC_TEST_PROCESS=1` 时只采集测试进程树，排除其他应用产生的声音。取消该环境变量可测整个默认设备。系统混音、进程回环、直接读 WAV 的数据应分开比较。
- 服务启动完成后再开始计时。只有回环音频会送入识别器。翻译、字幕修订和隐藏窗口绘制都使用应用中的真实路径。诊断记录额外的时间信息，会消耗部分内存。
- 英语 SRT 与视频同名时，结束后按词序对齐。末词精确匹配才计入延迟。原文延迟以该末词在最终分组里稳定出现的时刻计算。译文延迟使用首次包含这版原文的译文更新。两者均减去参考字幕结束时间。负数表示比 SRT 结束更早。播放到采集的同步偏差单列。
- P50 和 P95 采用最近秩。每五分钟单独统计，避免只看全程平均值。没有参考字幕的时间段不填零。单词编辑次数包括插入、删除、替换，受到稿件口语差异、标点分词、数字和说话人标签影响。该值不能代替翻译质量评审。
- 关注一段时间内是否出现持续上升、长时间待译、多次断流以及有编号却没有译文的记录。媒体静音、背景音乐或演示停顿时可能没有字幕。没有丢失编号不能证明语音零漏识别。

## 复现长测

在 Windows 11 上安装 FFmpeg，准备 [CS50 公开课 Week 0](https://cs50.harvard.edu/x/2025/weeks/0/) 的英文 SRT 和 SDR MP4。将两者命名为 `target/cs50.srt`、`target/cs50.mp4`。下列命令在 windows-native 下运行，需先完成本机构建并装好依赖。模型路径请按实际使用的位置设置。报告文件不能已经存在。

~~~powershell
$env:WHICC_TEST_PROCESS = '1'
$env:WHICC_GGUF = (Resolve-Path 'dist/models/Hy-MT3-7B-Q8_0.gguf').Path
$env:WHICC_TEST_PROGRESS = 'target/run.csv'
$job = Start-Process .\dist\whicc.exe -ArgumentList '--video-test target/cs50.mp4 3900 target/run.json' -WindowStyle Hidden -Wait -PassThru
if ($job.ExitCode -ne 0) { throw 'See target/run.json' }
Start-Process .\dist\whicc.exe -ArgumentList '--summarize-test target/run.json target/windows.json' -WindowStyle Hidden -Wait
Remove-Item Env:WHICC_TEST_PROCESS,Env:WHICC_GGUF,Env:WHICC_TEST_PROGRESS
~~~

`WHICC_TEST_PROGRESS` 每 30 秒写一行，依次是回环计时毫秒、累计音频块数（v0.1.4 起每块 20 ms，旧版每块 80 ms）、最新分组编号、已提交且未完成的组数、播放断流次数。另设 `WHICC_TEST_ARTICLE=1` 可以验证仅译文的段落模式，`WHICC_TEST_CONTEXT=1` 加入上文，`WHICC_TEST_GLOSSARY` 指向可选 TSV 文件。视频诊断不读取个人偏好，未设置时使用双语连续阅读、不带上文。应用正常启动默认参考上文。诊断使用保守的字幕对齐资源上限，SRT 超过 512000 字节或参考词数乘识别词数超过 5 亿时只出本机分段统计。

默认报告不包含语音内容。仅在允许记录文本的测试素材上，可以把 `WHICC_TEST_REVIEW` 设为一个未占用的本地文件名，保存分段原文和译文供质检。该文件不应加入 Git 或发行包。请在独立 PowerShell 窗口测试，完成后关闭该窗口以免复用诊断环境变量。

## 翻译质量检查

运行 `--quality-test target/quality.json`。程序先预热同一模型，再用交替顺序翻译 20 组独立编写的英文样例，比较单句和提供上句原文时的输出。两例另测术语表。检查数字、否定、单位、歧义、指代、漏译、重复和术语一致性。样本规模很小，结果只指导本项目设置，不能用于宣称模型排名。

## 界面验证

`cargo test --locked --release` 生成的 `target/previews` 图片使用真实绘制代码和示例文本。四档 DPI 检查语言组顺序、颜色、滚动、悬停前后正文是否移动。Windows 隐藏窗口测试另查控件和消息。多显示器、不同屏幕色彩、真人阅读舒适度、硬件出光和其他显卡需要单独实机验证。
