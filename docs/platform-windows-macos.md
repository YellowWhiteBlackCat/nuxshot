# Windows 与 macOS 平台说明

## Windows

CI 会编译 x86_64 和 arm64，并生成 MSIX 与 portable zip。真实设备仍需要验证 Windows SDK、NSH Windows backend、OCR 二进制、DPI 和安装权限。

发布前必须验证以下能力。

- Windows Graphics Capture 或 GDI 的屏幕、窗口和 DPI 行为。
- RegisterHotKey 的组合键冲突与注销。
- Toast 注册、应用标识和升级后的通知权限。
- MSIX、NSIS 的版本、架构和签名元数据。

## macOS

打包脚本会生成 arm64 和 x86_64 的 `.app` 与 zip。当前 provider 使用 `screencapture`、pasteboard、osascript 和 NSStatusItem 适配层。

macOS 发布前必须处理屏幕录制、辅助功能、通知、应用签名和公证权限。`.app` 包包含版本、Info.plist、可执行文件和第三方许可证。
