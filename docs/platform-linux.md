# Linux 平台说明

完整跨平台总方案和任务状态见 `docs/cross-platform-master-plan.md` 与 `docs/todo.md`。

Linux 当前环境先运行 `scripts/detect-environment.sh`。niri、Hyprland、GNOME、KDE 和其他发行版的真实会话验证必须记录会话、compositor、Portal backend、显示器布局和实际 provider。

## 会话选择

`CaptureService::linux()` 根据 `WAYLAND_DISPLAY`、`DISPLAY`、`XDG_SESSION_TYPE`、沙箱状态和 Wayland Registry 能力选择后端。

后端优先级如下。

- X11 使用 X11 根窗口和活动窗口捕获。
- Wayland 优先使用 Registry 能力和 compositor enhancement。
- KDE 使用 KWin ScreenShot2。
- wlroots 使用 grim，并保留 KWin 作为可用时的回退。
- Portal 作为沙箱和协议缺失时的能力回退。

## 全局快捷键

快捷键启动时会先检查 `org.freedesktop.portal.Desktop` 是否提供 `GlobalShortcuts` 接口。

Portal 注册失败时会回退到 KDE KGlobalAccel。最终后端通过 `nuxshot diagnose` 和控制中心状态上报。

监听线程必须持续运行。消息流结束时必须写入 stderr，并且不能让控制中心继续显示成功状态。

后续实现由 `ShortcutSupervisor` 管理注册、listener 生命周期、健康状态、重连和 UI 回传。Portal、KGlobalAccel、niri 配置桥接和 Hyprland 配置桥接都实现同一 `ShortcutProvider` 契约。

## 通知

通知优先调用 `org.freedesktop.Notifications` 的 `Notify` 方法。D-Bus 失败后调用 `notify-send`。

两条路径都失败时，错误必须保留 D-Bus 原因和 `notify-send` 的 stderr。禁止只返回“通知失败”。

## niri 验证顺序

```bash
nuxshot diagnose
busctl --user list | grep -E 'portal|Notifications'
busctl --user introspect org.freedesktop.portal.Desktop \
  /org/freedesktop/portal/desktop \
  org.freedesktop.DBus.Introspectable
command -v grim
command -v notify-send
```

重点检查以下项目。

- Portal 服务是否运行。
- Portal backend 是否支持 Screenshot 和 GlobalShortcuts。
- `org.freedesktop.Notifications` 是否有通知服务提供方。
- grim 是否能在当前 niri 会话中独立生成 PNG。
- 应用是否启动了 `tray` 或 `open`，快捷键监听线程是否已建立。
- 配置文件中的快捷键是否重复或格式无效。

## 性能重点

截图链路中的高风险位置如下。

- Wayland 通过 grim 时会经过子进程、PNG stdout 和 PNG 解码。当前已经移除中间临时文件，仍然存在子进程和 PNG 编解码成本。
- Portal area capture 当前是整桌面截图后再裁剪。
- 多显示器桌面合成会复制每个屏幕像素并进行一次缩放。
- KWin 通过 Unix pipe 传递原始像素，读取线程必须先于 D-Bus 回复排空 pipe。
- `Image::from_rgba` 会把像素从 RGBA 转成 Cairo 使用的 BGRA，可能产生额外复制。

性能修复必须记录捕获源、分辨率、耗时、像素复制次数和是否经过压缩编码。

设置 `NUXSHOT_PROFILE_CAPTURE=1` 可以输出当前阶段耗时。下一步优先比较 grim PNG、KWin raw pipe 和 Portal 文件读取的真实数据，再决定是否引入 compositor frame protocol 的进程内绑定。

最终捕获顺序是 `ext-image-copy-capture`、进程内 `wlr-screencopy`、grim bridge、Portal ScreenCast + PipeWire、Portal Screenshot。核心 provider 契约和长截图算法必须在没有真实桌面会话的主机上继续开发，真实 niri 和 Hyprland 只能作为 session 验收任务。
