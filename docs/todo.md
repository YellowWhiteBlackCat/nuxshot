# NuxShot TODO

## 使用方式

开始工作前运行：

```bash
scripts/detect-environment.sh
```

根据检测结果执行当前环境可以完成的任务。环境阻塞项必须记录解除条件，不能改变核心架构方向。

## DONE

- [x] Rust 1.101.0 工具链固定
- [x] Rust 2024 edition
- [x] zbus 6 迁移
- [x] Linux Portal 快捷键接口探测
- [x] Portal 快捷键失败回退 KDE KGlobalAccel
- [x] 通知 D-Bus 和 notify-send 错误链
- [x] CaptureProvider、ShortcutProvider、DesktopServices trait
- [x] `execute_stable` 长截图 provider 固定
- [x] grim 内存解码
- [x] Linux x86_64、arm64 打包入口
- [x] Linux deb、rpm、AppImage、Arch 工作流定义
- [x] Windows x64、arm64 MSIX 和 portable 工作流定义
- [x] macOS arm64、x86_64 app 和 zip 工作流定义
- [x] SHA-256 制品校验
- [x] 顶层 AGENTS 和平台文档
- [x] 环境识别脚本

## ACTIVE 核心架构

### Capture

- [ ] `CaptureFrame` 增加统一 stride、format、scale 和 damage 元数据
- [ ] 新增 `CaptureSession`，管理持续采样生命周期
- [ ] 新增 frame buffer pool，限制内存峰值
- [ ] 将 compositor provider 与长截图 `Strip` 完全解耦
- [ ] 增加 provider contract mock，覆盖失败、重连和尺寸变化
- [ ] 将 `BackendSelection` 扩展为 detected、active、fallback chain

### Wayland direct

- [ ] 生成 `ext-image-copy-capture-v1` Rust bindings
- [ ] 实现 wl_shm buffer pool
- [ ] 实现 frame ready、failed、damage 和 resize
- [ ] 实现 `zwlr-screencopy-v1` direct provider
- [ ] 保留 grim bridge 作为兼容 fallback
- [ ] 增加 dmabuf provider
- [ ] 增加 compositor capability tests

### Portal PipeWire

- [ ] 实现 ScreenCast CreateSession
- [ ] 实现 SelectSources 和 Start
- [ ] 实现 OpenPipeWireRemote
- [ ] 接入 PipeWire stream negotiation
- [ ] 映射 stream position、size、scale 和 source type
- [ ] 实现 restore token 更新
- [ ] 实现 stream 断开重连
- [ ] 实现多显示器和热插拔

### Shortcut supervisor

- [ ] 扩展 `ShortcutProvider` 返回 registration
- [ ] 增加 ShortcutHealth
- [ ] 增加 listener supervisor
- [ ] 将 listener 退出传回 UI
- [ ] 区分 detected backend 和 registered backend
- [ ] 增加 Portal session rebind
- [ ] 增加 KDE session rebind
- [ ] 增加 niri 配置片段生成器
- [ ] 增加 Hyprland 配置片段生成器
- [ ] 增加配置备份和回滚

## SESSION Linux 真实会话

- [ ] niri + grim 区域长截图
- [ ] niri + Portal Screenshot 长截图
- [ ] niri + Portal ScreenCast 长截图
- [ ] niri Portal GlobalShortcuts
- [ ] Hyprland + ext-image-copy
- [ ] Hyprland + wlr-screencopy
- [ ] Hyprland + grim
- [ ] GNOME Portal GlobalShortcuts
- [ ] KDE Portal 和 KGlobalAccel 回退
- [ ] 多显示器负坐标
- [ ] 混合 DPI
- [ ] 显示器热插拔
- [ ] 长截图 30 秒连续滚动

## ENVIRONMENT Linux 工具

- [ ] 安装 meson
- [ ] 重建 gtk4-layer-shell
- [ ] 安装 dpkg-dev 和 dpkg-deb
- [ ] 安装 rpmbuild
- [ ] 安装 linuxdeploy
- [ ] 安装 linuxdeploy GTK plugin
- [ ] 生成真实 deb、rpm、AppImage、Arch 制品
- [ ] 执行目标发行版安装 smoke test

## ENVIRONMENT Windows

- [ ] Windows x64 MSVC runner 编译
- [ ] Windows ARM64 MSVC runner 编译
- [ ] Windows SDK ARM64 linker
- [ ] Windows ARM64 OCR runtime
- [ ] Windows RegisterHotKey smoke test
- [ ] Windows Toast smoke test
- [ ] Windows MSIX install test
- [ ] Windows portable smoke test
- [ ] Windows exe 和 MSIX 签名

## ENVIRONMENT macOS

- [ ] macOS arm64 runner 编译
- [ ] macOS x86_64 runner 编译
- [ ] RegisterEventHotKey adapter
- [ ] Accessibility permission flow
- [ ] Screen Recording permission flow
- [ ] NSStatusItem smoke test
- [ ] Developer ID 签名
- [ ] notarization
- [ ] stapling 和 Gatekeeper test

## RELEASE

- [ ] release job 读取 tag 版本
- [ ] 制品版本与 Cargo 版本一致
- [ ] 制品架构与 target 一致
- [ ] 所有制品包含许可证
- [ ] 所有制品生成 SHA-256
- [ ] Linux 安装后 `nuxshot diagnose`
- [ ] Windows 安装后 `nuxshot diagnose`
- [ ] macOS 安装后 `nuxshot diagnose`
- [ ] Windows 签名验证
- [ ] macOS 签名验证
- [ ] macOS 公证验证
- [ ] GitHub Release 上传完整矩阵

## 解除条件

| 任务 | 当前阻塞 | 解除条件 |
| --- | --- | --- |
| Linux gtk4-layer-shell | 当前主机缺少 meson | 安装 meson、ninja 和 GTK4 开发包 |
| Linux deb | 当前主机缺少 dpkg-deb | 安装 dpkg-dev |
| Linux rpm | 当前主机缺少 rpmbuild | 安装 rpm-build |
| Linux AppImage | 当前主机缺少 linuxdeploy 或 appimagetool | 安装对应工具或在 CI runner 下载 |
| Windows MSVC | 当前主机是 Linux | Windows runner 和 Windows SDK |
| Windows ARM64 OCR | ort-sys 需要目标运行库 | 提供 ARM64 runtime 或实现 OCR capability fallback |
| macOS 原生 | 当前主机不是 macOS | macOS runner |
| Windows 签名 | 需要证书 | Release secrets |
| macOS 公证 | 需要 Apple 团队凭据 | Release secrets 和 notarization 权限 |
| niri 长截图 | 需要真实 session | niri runner 或设备会话 |
| Hyprland 长截图 | 需要真实 session | Hyprland runner 或设备会话 |
