# 更新日志

## Unreleased

## 0.1.0 - 2026-12-20

- Windows、Linux、macOS 命令行入口：将 UTF-8 文件换行符统一为 LF，拒绝覆盖已有输出。
- Android ARM64：支持输入或粘贴文本，通过 JNI 使用共享 Rust 转换器。
- GitHub Actions：四端构建、APK 签名、SHA256SUMS 校验和 Release 草稿。
- 已知限制：桌面暂无 GUI；输出文件系统需要支持硬链接。Android 暂不支持文件选择。
