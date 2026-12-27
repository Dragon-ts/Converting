<p align="center">
  <img src="apps/desktop/assets/icon.png" width="88" alt="Converting 图标">
</p>

<h1 align="center">Converting</h1>

<p align="center">轻量、离线的音视频与图片格式转换工具，覆盖 Windows、Linux、macOS 与 Android 7.0+。</p>

Converting 用 Rust 构建。桌面端和 Android 端都包含「音频」「视频」「图片」三个页面，底栏从左到右分别是音频转换、视频转换和图片转换。选择或拖入本地文件，挑一个输出格式，然后另存为新文件。音频页支持预览播放，可以拖动进度条试听。所有处理都在本机完成，原文件不会被覆盖，转换过程可以随时取消。

## 快速开始

### 桌面端

从 Release 下载对应系统的压缩包，完整解压后运行 `converting`（Windows 为 `converting.exe`），无需安装。

- 桌面端顶部切换「音频」「视频」「图片」。每页标题下方列出支持的输入文件后缀。
- 把文件拖进窗口，或点击「选择文件…」。输入文件会在窗口内显示文件名和完整路径。
- 音频页选择文件后会显示预览卡片，包含播放/暂停按钮、可拖动的进度条和当前时间/总时长；切换到非音频页或窗口失去焦点时预览会自动暂停。预览需要本机有可用的音频输出设备，解码或播放失败时会显示原因。
- 桌面图片页一次转换一张图片，动图只取首帧。默认用百分比滑块等比缩放；也可指定宽高。选 JPG/WebP 可调质量，选 PNG 可调无损压缩等级。变更后自动更新缩略图与实际输出字节数。
- 在「输出」卡片中选择格式，点击「转换并另存…」，确认文件名后开始转换。默认建议名称为 `原名.converted.扩展名`。
- 输出必须是新文件，所在文件系统需要支持硬链接。再次点击同一个按钮可取消正在进行的任务。

### Android 端

从 Release 下载通用 `arm64-v8a` APK 并安装。界面同样包含「音频」「视频」「图片」三页，标题下方标注支持的输入文件后缀；文件来自系统文件选择器，输出保存为新的缓存文件。需要为输入和输出预留缓存空间。

音频页选择文件后会显示播放/暂停按钮、可拖动的进度条和时间显示，可试听第一条音轨；支持网易云音乐 `.ncm` 加密格式，预览时会先解密到缓存再播放。预览由系统 MediaPlayer 播放，因此只支持系统能解码的格式，不支持的输入会显示「无法预览此文件」。切入非音频页或应用退到后台时预览会自动暂停，旋转屏幕不会丢失播放位置。图片页转换静态图片，动图取首帧，不显示预览。

## 核心特点

- **本地处理**：不联网、不上传文件；转换结果只写入你选择的新文件。
- **音频预览**：音频页选择文件后可播放、暂停并拖动进度条，试听第一条音轨；预览失败不会影响格式转换。
- **一键取消**：任务在后台线程运行，界面持续显示状态和已处理字节数。
- **图片转换**：新增图片页，支持 PNG、JPG、WebP、BMP、GIF、TIFF（LZW）六种输出预设；动图取首帧，不保留原图元数据。
- **格式随环境自适应**：只列出当前 FFmpeg 实际支持的编码器与封装器组合，不提供会必然失败的选项。
- **桌面离线可用**：桌面包内置精简版 FFmpeg 8.1.4（GPLv3+，含 libx264、libvpx、libwebp 与 zlib 等），请保留解压后的 `media` 目录。
- **Android 内置引擎**：使用 FFmpegKit Full GPL 8.1.9（GPLv3，含 x264、libvpx、libwebp 等编码库）。ARM64 原生库解压后约 40 MB，许可文本随 APK 分发。
- **小体积界面**：桌面仅使用 eframe（MIT / Apache-2.0）、rfd（MIT）与 rodio（MIT / Apache-2.0），发布包附带 `THIRD-PARTY.txt`。

## 支持格式

实际列表取决于安装或内置的 FFmpeg 组件。所有转换都会重新编码，因此无损格式无法恢复原文件已经丢失的音质或画质，有损格式还会带来额外观感损失。界面标题下方会标注当前页支持的输入后缀：

- 音频页：`.mp3`、`.flac`、`.wav`、`.m4a`、`.opus`、`.ogg`、`.aac`、`.aiff`、`.wma`、`.wv`、`.ac3`、`.eac3`、`.caf`、`.au`、`.amr`，也可读取常见视频文件中的音轨；另支持网易云音乐加密格式 `.ncm`。
- 视频页：`.mp4`、`.mkv`、`.webm`、`.mov`、`.avi`、`.flv`、`.mpg`、`.ts`、`.wmv`、`.3gp`、`.vob`、`.ogv` 等常见视频文件。
- 图片页：`.png`、`.jpg`、`.jpeg`、`.webp`、`.bmp`、`.gif`、`.tif`、`.tiff`、`.ico`；动图只读取首帧。

### 音频预设（16 种）

MP3、FLAC、WAV、M4A（AAC / ALAC）、Opus、OGG Vorbis、AAC、AIFF、WMA、WavPack、AC-3、E-AC-3、CAF、AU、AMR-NB。

仅读取第一条音轨，不复制封面、章节和原文件标签。输入还可能是 APE、MP4、MKV、WebM 等容器中的音频，但不支持加密媒体和网络播放列表。采样精度、声道与码率见[音频预设表](crates/converters/audio/profiles/formats.tsv)；部分格式会转成立体声或单声道。

`.ncm` 是网易云音乐的加密音频容器。选中 `.ncm` 文件后，预设列表第一位是「无损导出」，按原格式（FLAC / M4A / MP3 等）直接转写、零质量损失，并写回歌曲名、歌手、专辑标签，MP3 / FLAC / M4A 还会嵌入封面；其余预设会先解密再重新编码。解密在本机完成，不依赖任何外部服务。

### 视频预设（9 种）

| 容器 | 视频编码 | 音频编码 |
| --- | --- | --- |
| MP4 | H.264 或 MPEG-4 | AAC |
| MKV | H.264 | AAC |
| WebM | VP9 | Opus |
| MOV | H.264 | AAC |
| AVI | MPEG-4 | MP3 |
| FLV | H.264 | AAC |
| MPG | MPEG-2 | MP2 |
| TS | H.264 | AAC |

转换第一条视频轨，并在存在时转换第一条音轨；不复制字幕、章节和原文件标签。输入可来自常见容器中的 H.264、HEVC、VP8/VP9、AV1、MPEG-4、MPEG-1/2、H.263、FLV、VC-1、WMV、Theora、Motion JPEG 等视频，但无法解码所有冷门或专有编码。输出宽高会按需调整为偶数，以兼容 H.264、VP9、MPEG-4 等编码器。编码器、质量参数、码率与封装选项见[视频预设表](crates/converters/video/profiles/video-formats.tsv)。

### 图片预设（6 种）

| 输出格式 | 说明 |
| --- | --- |
| PNG | 无损压缩，压缩级别 6 |
| JPG | 有损 JPEG，画质参数 2，转为 yuvj420p |
| WebP | 有损 WebP，质量 85，preset picture |
| BMP | 未压缩位图 |
| GIF | 调色板 GIF，单帧输出 |
| TIFF | LZW 压缩 |

图片转换只读取第一个视频流的一帧，不复制元数据、章节和字幕；动图（GIF、APNG 等）只输出首帧，透明通道仅在目标编码器支持时保留。编码器、封装器与参数见[图片预设表](crates/converters/image/profiles/image-formats.tsv)。

## Windows 首次运行提示

首次运行从网络下载的 `converting.exe` 时，Windows 可能弹出蓝色的 SmartScreen 提示，或浏览器先提示文件不常见。这是因为官方包**尚未使用 Authenticode 代码签名**，并不表示文件一定损坏。真正消除 SmartScreen 需要受信任的代码签名证书（OV/EV）并积累下载信誉；仓库不携带签名证书，因此目前不能通过普通代码绕过提示。

如果你确认下载来源可信，可以按以下步骤核验并运行：

1. 在 Release 页面下载 `SHA256SUMS`，并校验文件内容，例如在 PowerShell 中运行 `Get-FileHash .\Converting-0.6.0-windows-x86_64.zip -Algorithm SHA256`，结果应与校验文件一致。
2. 核验通过并解压后，右键 `converting.exe` 打开属性，在「详细信息」中应能看到产品名与版本号。
3. 若 SmartScreen 仍出现，点击「更多信息」→「仍要运行」。如果文件校验不通过或来源不明，请不要继续运行。

后续版本如果提供签名证书，会改为在 Windows 构建流程中执行 Authenticode 签名；在此之前，以上核验步骤是唯一可靠的完整性检查。

## 从源码运行

需要 Rust 1.88.0（rustup 会自动读取 `rust-toolchain.toml`）。桌面端依赖 OpenGL；Linux 还需要图形会话、libxkbcommon（X11 另需 libxkbcommon-x11）和文件选择门户，构建与运行音频预览还需要 ALSA（Ubuntu / Debian 开发环境安装 `libasound2-dev`，运行时需要系统提供 ALSA 运行库，Ubuntu 24.04 为 `libasound2t64`）；建议安装 Noto CJK 中文字体，未找到适用中文字体时界面使用英文。

```sh
cargo run --locked
cargo test --workspace --locked
```

无参数启动图形界面；`--version` 与 `--help` 用于查询版本与用法。也可以用 `cargo build --release --locked` 生成优化后的桌面程序。

桌面包查找 FFmpeg 的顺序为：绝对路径环境变量 `CONVERTING_FFMPEG`、程序旁的 `media/ffmpeg`（Windows 为 `media/ffmpeg.exe`）、系统 `PATH`。开发时可以直接安装 [FFmpeg](https://ffmpeg.org/download.html)，但请确保构建包含所需编码器与封装器。

### 媒体引擎与完整测试

发布包中的 FFmpeg 由 `scripts/build-media.sh` 构建，目标包括 `linux-x86_64`、`windows-x86_64`、`macos-arm64`、`macos-x86_64`。同版本的 `Converting-<版本>-media-sources.tar.gz` 包含对应源码与构建脚本；解压后执行例如：

```sh
bash scripts/build-media.sh linux-x86_64
```

安装带相关编码器与滤镜的 FFmpeg 后，可运行完整编码与回读测试：

```sh
cargo test --locked -p converting-audio --test roundtrip -- --ignored --nocapture
cargo test --locked -p converting-video --test roundtrip -- --ignored --nocapture
cargo test --locked -p converting-image --test roundtrip -- --ignored --nocapture
```

`media/licenses` 收录桌面 FFmpeg 的许可证；桌面界面图标由 `python scripts/generate_icon.py` 生成，产物同时用于 Windows、桌面窗口与 Android。

## 项目结构

| 路径 | 职责 |
| --- | --- |
| `crates/core` | 转换接口、同步任务执行、字节进度与协作式取消 |
| `crates/ffmpeg` | FFmpeg 查找、探测、安全参数、临时文件与子进程适配 |
| `crates/converters/audio` | 音频预设与 FFmpeg 调用，需要可随机访问的本地文件 |
| `crates/converters/video` | 视频预设与 FFmpeg 调用，需要可随机访问的本地文件 |
| `crates/converters/image` | 图片预设与 FFmpeg 调用，静态图片与动图首帧转换 |
| `crates/platform` | 本地文件读写及临时文件清理 |
| `ui` | 与 GUI 框架无关的能力和进度展示模型 |
| `apps/desktop` | eframe 桌面界面、Windows 图标与版本资源清单 |
| `apps/android` | Android 7.0+ ARM64 工程（minSdk 24），使用 FFmpegKit Full GPL |

## 自动构建与发布

[GitHub Actions](.github/workflows/build.yml) 在 PR 和推送 `main` 时执行格式检查、Clippy、测试与音视频、图片全预设回读；推送发布标签或手动运行时额外构建并上传 Windows x64 ZIP、Linux x64 与 macOS 双架构 tar.gz，以及 Android ARM64 APK。Rust 编译产物和内置 FFmpeg 媒体引擎会按平台与脚本哈希缓存；修改 `scripts/build-media.sh` 或 `scripts/media-sources.txt` 后，可在 `main` 手动运行一次工作流预热默认分支缓存。桌面包是可执行程序压缩包，不含安装器、Windows 代码签名或 macOS 公证。Linux 构建环境为 Ubuntu 24.04，macOS Intel 测试使用 Rosetta。

首次发布前需要：

1. 在 GitHub Settings → Environments 创建名为 `release` 的环境，限制为受保护的 `v*` 标签，配置审批与标签保护，并允许工作流的草稿任务使用 `contents: write`。
2. 在该环境配置 `ANDROID_KEYSTORE_BASE64`（签名库文件的单行 Base64）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD`。请使用专用发布密钥并离线备份；后续更新必须沿用，不能提交到仓库。未配置时正式签名失败，不会创建草稿。
3. 确认 `main` 构建通过，并按[项目规范](CONTRIBUTING.md)完成版本、锁文件、变更记录及各端验证。在已推送的发布提交上创建并推送附注标签：

```sh
git tag -a v0.6.0 -m "Release v0.6.0"
git push origin v0.6.0
```

只有与根版本号匹配的附注标签会进入发布流程。工作流在 `release` 环境中签名并验证 APK，汇总各端文件、媒体引擎源码与 `SHA256SUMS`，然后创建草稿 Release。人工核对产物、补充发布说明后再公开。不要移动标签。Android `versionCode` 使用工作流的 `github.run_number`，重试沿用同一编号；请按顺序发布，不要删除重建工作流，迁移时确保新编号高于历史最大值。

Android 构建使用 JDK 17、Gradle 8.11.1、AGP 8.9.2、SDK 35，直接打包 Java 代码与 FFmpegKit Full GPL AAR。Gradle 与 AGP 仅作为构建工具，不随 APK 分发；Android 端不依赖桌面 GUI 库。
