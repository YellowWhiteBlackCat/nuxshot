# 诊断与排错

## 第一入口

```bash
scripts/detect-environment.sh
nuxshot diagnose
nuxshot --version
```

`scripts/detect-environment.sh` 负责判断当前主机、桌面会话、Rust targets、打包工具和平台阻塞项。它只报告环境，不会修改用户配置，也不会因为某个平台不可用而跳过核心架构任务。

诊断输出包含会话类型、截图后端、后端原因、协议能力、快捷键后端、通知后端、托盘状态和能力列表。

需要截图耗时数据时使用以下方式启动。

```bash
NUXSHOT_PROFILE_CAPTURE=1 nuxshot full
NUXSHOT_PROFILE_CAPTURE=1 nuxshot capture
```

日志会记录 grim、KWin、Portal、像素转换和编辑器首帧的耗时、尺寸与原始像素量。日志只写 stderr，不改变默认输出。

## 通知不生效

1. 检查 `nuxshot diagnose` 的通知后端。
2. 运行 `busctl --user list` 检查 `org.freedesktop.Notifications`。
3. 运行 `command -v notify-send` 和 `notify-send NuxShot test`。
4. 查看 stderr 中的 D-Bus 原因和 `notify-send` stderr。
5. 确认偏好设置没有关闭通知。

## 快捷键不生效

1. 检查诊断中的最终快捷键后端。
2. 检查 Portal introspection 是否包含 `org.freedesktop.portal.GlobalShortcuts`。
3. 检查设置页返回的 warning。
4. 检查配置文件中的快捷键格式和重复项。
5. KDE 会话检查 KGlobalAccel 服务和组件注册。
6. niri 会话检查实际使用的 Portal backend 是否实现 GlobalShortcuts。

## 截图慢

先记录以下数据再改代码。

- 会话与 compositor。
- 显示器数量、逻辑尺寸、物理尺寸和缩放倍数。
- capture source。
- grim 进程、PNG 解码、KWin pipe、Portal 文件读取、像素转换和 UI 首帧耗时。
- 全屏复制、裁剪和合成的内存峰值。

Portal 区域截图仍然是整桌面截图后裁剪。多显示器合成仍然会复制像素并进行缩放。长期优化方向是直接绑定 compositor frame protocol，并为 Portal ScreenCast 引入 PipeWire 流式帧。

## CI 与发布

CI 失败先区分 Rust 依赖、系统开发库、目标架构工具链、打包工具、包元数据、签名权限和上传权限。制品生成后先运行 `scripts/validate-artifact.sh`，再检查安装后的 `nuxshot diagnose`。
