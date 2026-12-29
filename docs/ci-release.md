# CI 与发布

## 工作流

`.github/workflows/ci.yml` 按五层执行任务。

所有 Rust job 固定使用 Rust `1.101.0`。`Cargo.toml` 的 `rust-version` 同步为 `1.101`，`edition` 为 `2024`。

当前直接依赖使用 `reqwest 0.13`、`sha2 0.11`、`windows 0.101` 和 `windows-sys 0.101`。OCR 与 NSH 上游仍会传递引入旧主版本，锁文件保留这些独立版本以维持上游兼容。

1. `check` 运行格式检查、Rust 检查、测试、TSX 类型检查和 desktop entry 校验。
2. `linux-packages` 在 x86_64 和 arm64 runner 上编译真实二进制，生成 deb、rpm、AppImage 和 Arch 包。
3. `windows-build` 编译 x64 与 arm64，生成 MSIX、portable zip，x64 额外生成 NSIS 安装程序。
4. `macos-build` 编译 arm64 与 x86_64，生成 `.app`、zip 和校验文件。
5. `release` 只响应 `v*` tag，把所有 runner 的制品上传到 GitHub Release。

## 本地入口

Linux 全格式打包使用以下命令。

```bash
scripts/build-linux-packages.sh \
  --target x86_64-unknown-linux-gnu \
  --format all
```

单独保留旧入口时可以使用 `scripts/deb.sh [default|niri]`。两个入口都会按目标三元组映射包架构，并生成 SHA-256 文件。

Windows 使用 PowerShell 7.4、Windows SDK 和图标转换工具。

```powershell
./packaging/windows/build-msix.ps1 -Target x86_64-pc-windows-msvc
./packaging/windows/build-msix.ps1 -Target aarch64-pc-windows-msvc
./packaging/windows/build.ps1 -Target x86_64-pc-windows-msvc
```

macOS 使用以下命令构建两个目标。

```bash
packaging/macos/build-app.sh aarch64-apple-darwin
packaging/macos/build-app.sh x86_64-apple-darwin
```

## 制品内容

每个制品都包含版本和架构。Linux 包、Windows 包和 macOS bundle 都包含项目许可证与第三方许可证清单。Linux、Windows 安装包、Windows portable 和 macOS zip 会生成同名 `.sha256` 文件。Release 上传 macOS zip，避免把 `.app` 目录拆成独立文件。

CI 会使用 `scripts/validate-artifact.sh` 检查归档完整性、二进制路径、许可证和校验和。Linux AppImage 使用 `linuxdeploy`，检测到 GTK 插件时会尝试把 GTK 运行库一并收集。

## 发布边界

当前发布上传未签名制品。Windows MSIX 需要发布证书，macOS 需要签名、公证和团队凭据。Linux AppImage 的运行时兼容性需要在目标发行版安装后验证。

当前代码仍有三类需要真实环境确认的事项。

- niri Portal backend 是否提供 GlobalShortcuts。
- KDE、GNOME、niri 和银河麒麟会话中的通知、快捷键和托盘行为。
- Windows ARM64、macOS Intel 和 Linux arm64 的 OCR、系统权限与显示缩放行为。

## Environment-aware execution

Run `scripts/detect-environment.sh` before local work. It reports the current host, desktop session, Rust targets, packaging tools and blockers. A blocker only moves the corresponding platform task into the environment queue. It does not block core contracts, host routing, provider supervisors, diagnostics, tests or documentation.

The complete dependency and acceptance plan is in `docs/cross-platform-master-plan.md`. The active checklist is in `docs/todo.md`.
