# NuxShot 跨平台总方案

## 文档用途

本文是 NuxShot 跨平台开发的总入口，记录架构边界、平台能力、环境识别、完整工作流、问题方案、TODO、阻塞条件和验收标准。

本文的判断以代码和工具检测结果为准。平台环境会变化，因此任何“当前阻塞”都必须写明解除条件。环境暂时不可用时，核心架构工作继续推进，平台专属验证移动到对应 runner 或真实设备。

当前版本以 `Cargo.toml` 为准。当前 Rust 工具链由 `rust-toolchain.toml` 固定。

## 必读文件

- `AGENTS.md` 记录全局开发规则。
- `docs/architecture.md` 记录模块边界和数据流。
- `docs/platform-linux.md` 记录 Linux 会话和后端。
- `docs/platform-windows-macos.md` 记录 Windows、macOS 和权限。
- `docs/ci-release.md` 记录 CI、制品和发布。
- `docs/diagnostics.md` 记录问题排查顺序。
- `docs/todo.md` 记录可执行任务清单。
- `scripts/detect-environment.sh` 识别当前开发环境。

## 当前环境快照

快照必须通过以下命令重新生成。

```bash
scripts/detect-environment.sh
```

2026 年 12 月 29 日当前工作环境的关键事实如下。

| 项目 | 当前值 |
| --- | --- |
| 主机 | CachyOS Linux x86_64 |
| 会话 | Wayland |
| 桌面 | niri |
| Rust | 1.101.0 |
| Edition | 2024 |
| Linux 目标 | x86_64、aarch64 |
| Windows 目标 | x86_64-pc-windows-msvc、aarch64-pc-windows-msvc、x86_64-pc-windows-gnu |
| macOS 目标 | x86_64-apple-darwin、aarch64-apple-darwin |
| 可用 Linux 工具 | grim、makepkg、clang、lld、desktop-file-validate |
| 当前缺少 | meson、dpkg-deb、rpmbuild、linuxdeploy、appimagetool、PowerShell、Xcode |
| 当前可以做 | Linux 核心、Wayland 诊断、协议抽象、Rust 测试、Arch 打包准备 |
| 当前需要 runner | Windows MSVC、macOS 原生、Windows 签名、macOS 签名公证 |

环境判断规则如下。

1. `Linux + Wayland` 可以运行 Linux 核心验证和 Wayland 会话诊断。
2. `Linux + niri` 可以验证 niri 进程、Portal、grim 和快捷键探测。
3. 缺少 `meson` 时，不能在当前主机重建 gtk4-layer-shell，核心 Rust 代码仍可继续验证。
4. 缺少 `dpkg-deb`、`rpmbuild`、`linuxdeploy` 或 `appimagetool` 时，包格式任务进入等待工具状态，不能修改核心架构。
5. Windows MSVC 构建必须在 Windows runner 验证，Linux 主机的 Rust target 只负责依赖解析和可选交叉检查。
6. macOS 编译、签名和公证必须在 macOS runner 完成。
7. 环境阻塞只影响对应平台任务，不能阻塞 `src/platform/core.rs`、`src/platform/sdk.rs`、host router、诊断、测试和文档。

## 核心架构规则

### 分层

```text
业务层
  -> PlatformServices
  -> SDK traits
  -> Host router / supervisor
  -> Platform adapters
  -> OS、桌面服务、协议和原生库
```

核心数据类型只能出现在平台无关层。

```text
CaptureRequest
CapturedFrame
DisplayInfo
PixelBuffer
ShortcutBinding
PlatformError
ShortcutHealth
BackendSelection
```

平台类型只能留在适配器内部。

```text
GdkMonitor
HWND
NSView
wl_surface
D-Bus Proxy
PipeWire node
KWin proxy
```

### 业务层禁用项

业务层不能直接调用以下内容。

- `grim`
- `notify-send`
- `busctl`
- KGlobalAccel
- Portal D-Bus
- Windows API
- macOS Carbon、Cocoa 或 CoreGraphics
- X11 原生句柄
- Wayland 原生对象

这些调用必须经过 provider、adapter 或 host supervisor。

### 回退规则

每次回退必须记录以下信息。

- 原始 provider
- 失败阶段
- 原始错误
- 选中的 provider
- 当前能力集合
- 可执行排查动作

禁止把回退后的成功状态写成“全平台支持”。

## 截图架构

### 当前路径

```text
CaptureService
  -> X11Capture
  -> WaylandEnhancement
       -> grim
       -> KWin ScreenShot2
  -> PortalCapture
       -> Portal Screenshot
       -> 文件读取
       -> PixelBuffer crop
```

`execute_stable()` 会在第一次成功捕获后固定 provider，长截图不会混合不同 provider。

### 最终路径

```text
WaylandCaptureProvider
├── ExtImageCopyProvider
├── WlrScreencopyProvider
├── PortalPipeWireProvider
└── PortalScreenshotProvider
```

优先级如下。

```text
ext-image-copy
  -> wlr-screencopy direct
  -> grim bridge
  -> Portal ScreenCast + PipeWire
  -> Portal Screenshot
```

### ext-image-copy 实现计划

新增独立 Wayland provider，使用进程内协议绑定。

1. 扫描 `wl_registry`。
2. 创建 image copy source。
3. 接收 buffer constraints。
4. 第一阶段使用 `wl_shm` buffer pool。
5. 第二阶段加入 dmabuf。
6. 处理 frame ready、failed、damage 和尺寸变化。
7. 输出统一 `CapturedFrame`。
8. 保留 grim 作为兼容回退。

当前环境是否安装 Wayland 开发包不影响协议契约、buffer 生命周期、错误类型和测试桩的开发。

### Portal ScreenCast + PipeWire 实现计划

Portal Screenshot 只作为低能力回退。持续长截图使用 ScreenCast session。

```text
CreateSession
  -> SelectSources
  -> Start
  -> OpenPipeWireRemote
  -> PipeWire stream negotiation
  -> frame buffer queue
  -> stream geometry mapping
  -> CaptureFrame
```

必须保存和更新 restore token。每次恢复 session 后保存新 token。多显示器使用 stream metadata 计算位置、逻辑尺寸、像素尺寸和 scale。

### 多显示器模型

禁止只依靠 GDK 显示器列表推断 Portal 像素坐标。统一使用以下数据。

```rust
pub struct StreamGeometry {
    pub source_id: String,
    pub logical_origin: Point,
    pub logical_size: Size,
    pub pixel_size: Size,
    pub scale: f64,
    pub source_type: SourceType,
}
```

验收必须覆盖负坐标、混合 DPI、不同分辨率、旋转显示器和热插拔。

## 长截图方案

### 算法层

现有 `scroll::Strip` 继续保留，负责以下能力。

- 多帧重叠检测
- 向下位移识别
- 向上滚动忽略
- 快速滚动参考帧更新
- 粘性区域裁剪
- 尺寸变化拒绝
- 最大高度保护
- 最大内存保护
- 预览帧更新

### 采样层

长截图不能直接调用具体桌面 API。采样必须使用：

```text
CaptureService::execute_stable(CaptureAction::Area)
```

### niri

niri 具备 screencopy 协议时使用直接 Wayland provider。没有 screencopy 协议时使用 Portal ScreenCast + PipeWire。Portal Screenshot 只能作为兼容路径，性能数据必须通过 `NUXSHOT_PROFILE_CAPTURE=1` 记录。

### Hyprland

Hyprland 优先使用 ext-image-copy 或 wlr-screencopy。grim 作为过渡 bridge。长截图期间 provider 固定，不允许在 grim、Portal、其他 provider 之间切换。

### 长截图完成标准

- 单显示器连续滚动成功。
- 快速滚动不重复拼接。
- 向上滚动不污染结果。
- Sticky header 不产生重复带。
- Portal stream 和 compositor direct frame 都能输出相同尺寸合同。
- provider 断开时 UI 显示后端和恢复动作。
- niri 和 Hyprland 真实会话分别通过 30 秒连续滚动测试。

## 快捷键架构

### 当前接口

`ShortcutProvider` 是统一入口。Linux 由 Portal GlobalShortcuts 和 KDE KGlobalAccel 组成组合 provider。

### 最终接口

```rust
pub trait ShortcutProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn register(&self, bindings: &[ShortcutBinding])
        -> Result<ShortcutRegistration, PlatformError>;
    fn unregister(&self) -> Result<(), PlatformError>;
    fn events(&self) -> Result<ShortcutEventStream, PlatformError>;
    fn health(&self) -> ShortcutHealth;
}
```

健康状态至少包含：

- `Registered`
- `Degraded`
- `Disconnected`
- `Unsupported`

### ShortcutSupervisor

新增 supervisor 管理以下生命周期。

1. 连接 provider。
2. 注册 bindings。
3. 启动 listener。
4. 将事件转成业务 action。
5. 监测 listener 退出。
6. 发送健康状态到 UI。
7. 按策略重连。
8. 回退时保留完整错误链。

### Linux provider 顺序

```text
Portal GlobalShortcuts
  -> KDE KGlobalAccel
  -> compositor config bridge
  -> Unsupported with actionable error
```

niri 和 Hyprland 没有统一的原生全局快捷键注册协议。Portal 不可用时，配置桥接器负责生成用户可确认的 compositor 配置片段，默认不静默修改用户文件。

### 配置桥接器

计划新增：

```text
NiriShortcutAdapter
HyprlandShortcutAdapter
```

能力包括：

- 读取配置位置
- 检查重复快捷键
- 生成 `nuxshot capture`、`nuxshot full` 等命令
- 输出可复制配置片段
- 用户确认后写入
- 生成备份
- 支持回滚
- 配置 reload 后重新探测

### 诊断要求

诊断必须区分：

```text
detected_backend
registered_backend
listener_health
fallback_reason
```

单独启动 `nuxshot diagnose` 时不能把“检测到 Portal 接口”误写成“本次注册成功”。

## 平台专属方案

### Linux

当前环境可以继续推进：

- Wayland Registry 探测
- grim provider
- Portal D-Bus provider
- 直接 Wayland provider 的契约和测试
- niri 会话诊断
- 快捷键 supervisor
- 多显示器几何模型
- Arch 打包

需要额外环境：

- gtk4-layer-shell 本地重建需要 meson
- deb 需要 dpkg-deb
- rpm 需要 rpmbuild
- AppImage 需要 linuxdeploy 或 appimagetool
- niri 和 Hyprland 真实验证需要对应会话

### Windows

Windows 任务必须在 Windows runner 完成。

- x64 和 ARM64 MSVC 编译
- Windows SDK 链接
- MSIX 生成
- RegisterHotKey 验证
- Windows Toast 验证
- ARM64 OCR runtime 探测
- 安装后 smoke test
- 签名

如果 ARM64 OCR runtime 不可用，OCR provider 必须回报能力缺失，截图主功能继续工作。

### macOS

macOS 任务必须在 macOS runner 完成。

- x86_64 和 arm64 编译
- RegisterEventHotKey 或 CGEvent adapter
- Screen Recording 权限
- Accessibility 权限
- NSStatusItem
- codesign
- notarization
- Gatekeeper 验证

`MacOsShortcuts::register` 必须从保存 binding 升级为真正的全局注册和 listener supervisor。

## CI 和发布流程

### CI 五层

1. `check`
   - Rust fmt
   - Rust check
   - Rust test
   - TSX type check
   - desktop entry
2. `platform-build`
   - Linux x86_64
   - Linux arm64
   - Windows x64
   - Windows arm64
   - macOS x86_64
   - macOS arm64
3. `package`
   - deb
   - rpm
   - AppImage
   - Arch
   - MSIX
   - portable
   - macOS zip
4. `artifact-validate`
   - 结构
   - 版本
   - 架构
   - 许可证
   - SHA-256
   - smoke test
5. `release`
   - tag
   - 签名
   - 公证
   - GitHub Release

### 版本和制品命名

版本来源是 `Cargo.toml`。当前模板版本为 `0.6.24`。

```text
NuxShot-{version}-linux-x86_64.deb
NuxShot-{version}-linux-x86_64.rpm
NuxShot-{version}-linux-x86_64.AppImage
NuxShot-{version}-linux-x86_64.pkg.tar.zst
NuxShot-{version}-linux-arm64.deb
NuxShot-{version}-linux-arm64.rpm
NuxShot-{version}-linux-arm64.AppImage
NuxShot-{version}-linux-arm64.pkg.tar.zst
NuxShot-{version}-windows-x64.msix
NuxShot-{version}-windows-x64-portable.zip
NuxShot-{version}-windows-x64-setup.exe
NuxShot-{version}-windows-arm64.msix
NuxShot-{version}-windows-arm64-portable.zip
NuxShot-{version}-macos-arm64.zip
NuxShot-{version}-macos-x86_64.zip
```

每个可发布文件都必须有同名 `.sha256`。macOS Release 上传 zip，`.app` 作为构建目录产物保留。

## 当前 TODO

详细清单见 `docs/todo.md`。任务状态必须使用以下分类：

- `DONE` 已实现并有测试
- `ACTIVE` 当前可以继续开发
- `ENVIRONMENT` 需要对应系统或工具
- `SESSION` 需要真实桌面会话
- `RELEASE` 需要签名、公证或发布权限
- `DESIGN` 需要先完成核心设计

核心任务不能标记为 `ENVIRONMENT`。核心任务必须在当前环境继续完成，平台验证任务才可以等待环境。

## 工作结束检查

```bash
scripts/detect-environment.sh
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
npx --yes --package typescript tsc --noEmit \
  --jsx preserve --skipLibCheck --moduleResolution bundler \
  --module esnext --target es2020 \
  tests/tsx-shim.d.ts ui/model.ts ui/App.tsx ui/Preview.tsx
desktop-file-validate packaging/nuxshot.desktop
git diff --check
git status --short --branch
```

所有一次性构建目录、进程和端口必须在任务结束前清理。系统中其他任务的进程和受保护服务不得被处理。
