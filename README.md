# Converting

Converting 是一个用 Rust 构建的跨平台转换工具，目标是让用户通过简洁的图形界面完成不同类型的转换，同时保持较小的安装体积。

Windows、Linux、macOS 直接运行 `converting` 即可打开窗口。粘贴文本后点击「转换为 LF」并复制，或切换到「文件」选择或拖入一个 UTF-8 文件，另存为新文件。Android ARM64 提供文本编辑、转换和复制，暂不支持选文件。

![桌面文本转换窗口](docs/desktop.png)

桌面需支持 OpenGL。Linux 需要图形会话、libxkbcommon（X11 还需 libxkbcommon-x11）和文件选择门户，建议安装 Noto CJK 中文字体；未找到适用中文字体时使用英文界面。

## 快速运行

安装 rustup 后，在仓库根目录执行（工具链固定为 Rust 1.88.0）：

```sh
cargo run --locked
cargo run --locked -- tests/fixtures/lines.txt output.txt
cargo test --workspace --locked
```

示例将 UTF-8 文本的 CRLF、CR 统一为 LF。输出必须是新文件，所在文件系统需支持硬链接。

## 模块

- `crates/core`：转换接口、同步任务执行、字节进度和协作式取消。
- `crates/converters/text`：示例转换器。新增类型时在 `crates/converters/` 下创建独立 crate，实现 `Converter`，再由应用入口接入。
- `crates/platform`：本地文件读写及临时文件清理。
- `ui`：与 GUI 框架无关的能力和进度展示模型。
- `apps/desktop`：图形与命令行入口。eframe（MIT / Apache-2.0）提供窗口及渲染，rfd（MIT）提供文件选择；二者只在桌面端使用，增加数 MB 包体积。发布包附 `THIRD-PARTY.txt`。
- `apps/android`：Android 6.0+ ARM64 工程和 JNI 桥接。

## 自动构建与发布

[GitHub Actions](.github/workflows/build.yml) 在 PR、推送 `main` 或手动运行时检查代码并上传 Windows x64 ZIP、Linux x64 和 macOS 双架构的独立 tar.gz，以及 Android ARM64 调试 APK。桌面包为可执行程序，不含安装器、Windows 签名或 macOS 公证。Linux 构建环境为 Ubuntu 24.04，macOS Intel 测试使用 Rosetta。

首次发布前：

1. 在 GitHub Settings → Environments 创建 `release`，限制为受保护的 `v*` 标签，配置审批和标签保护。允许工作流的草稿任务使用 `contents: write`。
2. 在该环境添加 `ANDROID_KEYSTORE_BASE64`（签名库文件的单行 Base64）、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD`。使用专用发布密钥并离线备份；后续更新必须沿用。不要提交密钥。未配置时正式签名失败，不创建草稿。
3. 确认 `main` 构建通过，按 [项目规范](CONTRIBUTING.md) 完成版本、锁文件、变更记录及各端验证。在已推送的发布提交上执行：

```sh
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

仅推送与根版本匹配的附注标签会进入发布流程。工作流签名并验证 APK，汇总五个文件，生成 `SHA256SUMS` 并创建草稿。人工核对产物、补充发布说明后再公开。不要移动标签。Android `versionCode` 使用此工作流的 `github.run_number`，重试沿用同一编号；按顺序发布，不要删除重建工作流，迁移时须确保新编号高于历史最大值。

Android 构建使用 JDK 17、Gradle 8.11.1、AGP 8.9.2、SDK 35 和 NDK r28c。先将 Rust ARM64 动态库放入 `apps/android/src/main/jniLibs/arm64-v8a/`，再按工作流传入 `-PversionName` 和 `-PversionCode` 构建。Gradle 和 AGP 仅为构建工具，不随 APK 分发；Android 不依赖桌面 GUI 库。
