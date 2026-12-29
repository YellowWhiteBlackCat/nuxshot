# NuxShot 全局开发约定

## 项目目标

NuxShot 是跨平台截图、标注、OCR、条码识别和贴图工具。

代码必须保持平台边界清晰。业务层依赖平台契约，平台实现负责系统 API、权限、协议和打包差异。

## 文档层级

- 本文件定义全局规则、验证入口和平台矩阵。
- `docs/cross-platform-master-plan.md` 是跨平台总方案、环境判断、完整流程和验收标准。
- `docs/todo.md` 是唯一的跨平台 TODO 清单，任务必须标记环境依赖和解除条件。
- `docs/architecture.md` 定义模块边界和数据流。
- `docs/platform-linux.md` 定义 Linux 会话、Portal、通知、快捷键和截图后端。
- `docs/platform-windows-macos.md` 定义 Windows 与 macOS 的能力边界和打包要求。
- `docs/ci-release.md` 定义 CI、制品、架构和发布流程。
- `docs/diagnostics.md` 定义问题排查顺序和诊断输出。
- `scripts/detect-environment.sh` 输出当前开发环境快照和阻塞项。
- 目录内的 `AGENTS.md` 只补充该目录的局部规则，不能重复根目录内容。

修改平台行为时，必须同步更新对应文档和验证命令。

开始任何跨平台任务前先运行 `scripts/detect-environment.sh`。环境变化不改变核心架构方向。当前主机无法验证的平台任务必须进入 `docs/todo.md` 的对应环境队列，不能把核心实现标记为阻塞。

## 当前平台矩阵

| 平台 | 目标 | 截图 | 快捷键 | 通知 | 发布状态 |
| --- | --- | --- | --- | --- | --- |
| Linux X11 | x86_64、aarch64 | X11 根窗口 | KDE KGlobalAccel | Notifications D-Bus | deb、rpm、AppImage、Arch |
| Linux Wayland | x86_64、aarch64 | Registry、grim、Portal、KWin | Portal、KGlobalAccel 回退 | Notifications D-Bus、notify-send 回退 | deb、rpm、AppImage、Arch |
| Windows | x86_64、aarch64 | Windows 原生后端 | RegisterHotKey | Windows Toast | MSIX、portable，x64 NSIS |
| macOS | arm64、x86_64 | screencapture 后端 | 当前实现有限 | osascript | app、zip、SHA-256 |

平台能力必须通过 `src/platform/core.rs` 和 `src/platform/sdk.rs` 表达。业务代码不能直接调用平台 API。

能力状态必须区分以下层次。

- `implemented` 代码和测试已经存在。
- `build-verified` 对应 target 已经编译通过。
- `session-verified` 在真实桌面会话通过。
- `release-verified` 已打包、安装、签名或公证并通过 smoke test。

没有真实 runner 或桌面会话时，只能报告已完成的层次，不能把代码存在写成运行时验证完成。

## 依赖规则

- 项目工具链固定为 Rust `1.101.0`，源码使用 Rust `2024` edition。
- 直接依赖使用当前稳定版本，受到上游兼容约束时记录原因。
- `Cargo.lock` 必须提交。
- 依赖升级必须运行 `cargo update`、`cargo check --locked` 和相关测试。
- 跨大版本升级必须完成 API 迁移，不能通过回退版本掩盖编译问题。
- Linux D-Bus 代码统一使用 zbus 6 异步 API。同步业务入口可以通过 `zbus::block_on` 过渡，但禁止恢复 `zbus::blocking`。
- `rapidocr-core 0.3.1` 仍会传递引入 reqwest 0.12 和 sha2 0.10。NuxShot 直接依赖已经使用 reqwest 0.13 和 sha2 0.11，升级前先验证两套 API 的兼容性。

## 常用验证

```bash
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
npx --yes --package typescript tsc --noEmit \
  --jsx preserve --skipLibCheck --moduleResolution bundler \
  --module esnext --target es2020 \
  tests/tsx-shim.d.ts ui/model.ts ui/App.tsx ui/Preview.tsx
desktop-file-validate packaging/nuxshot.desktop
```

Linux 本地需要 GTK4、gtk4-layer-shell、X11、Wayland 和编译器开发包。构建产物使用临时 `CARGO_TARGET_DIR`，任务结束必须删除。

## 错误处理

- 不允许静默吞掉通知、快捷键、Portal、剪贴板或截图后端错误。
- 用户可见错误必须包含后端名称、失败阶段和可执行的排查方向。
- `nuxshot diagnose` 是所有平台问题的第一入口。
- 后端自动回退时必须记录原始错误，并在诊断输出中显示最终选中的后端。

## CI 与发布

CI 必须分为格式与单元测试、平台编译、制品构建、制品校验和发布五层。

每个发布制品必须同时记录目标三元组、架构、版本、提交 SHA、依赖许可证和校验和。

Linux 发布目标包括 x86_64 与 arm64 的 deb、rpm、AppImage 和 Arch 包。Windows 发布目标包括 x86_64 与 arm64。macOS 发布目标包括 arm64 与 x86_64。

当前工作流会生成 Linux 两架构的 deb、rpm、AppImage、Arch 包，Windows 两架构的 MSIX 和 portable zip，macOS 两架构的 app 和 zip。`v*` tag 会上传全部制品和校验文件。

签名、公证、真实桌面会话验证仍然需要发布环境完成。详细工作流见 `docs/ci-release.md`。

## 修改前检查

1. 运行 `scripts/detect-environment.sh` 并保存判断结果。
2. 先阅读本文件和相关目录文档。
3. 先确认平台契约和错误路径，再修改具体后端。
4. 先写可复现的诊断或测试，再调整回退逻辑。
5. 修改完成后运行最小验证，再运行完整验证。
6. 收工前检查进程、端口、临时目录和 Git 状态。

核心契约、host router、provider supervisor、诊断和测试属于环境独立工作，当前主机必须继续推进。真实桌面、原生 SDK、签名和公证属于平台环境工作，可以在对应 CI runner 完成。

## 当前工作分支

依赖与平台迁移工作在 `codex/modernize-dependencies` 分支进行。完成后应合并到 fork 的开发分支，再按发布文档建立版本分支。
