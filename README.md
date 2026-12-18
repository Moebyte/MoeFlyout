# MoeFlyout — Windows 10/11 Fluent 2 音量与锁定键现代弹窗（Rust 精简版）

由 **Moebyte** 基于 **Rust + 原生 Win32 / Direct2D / Core Audio + Tauri v2** 独立编写的 Windows 10 / 11 音量与锁定键现代弹窗工具，灵感源自 FluentFlyout，采用与 FlowBar 一致的**单文件双进程架构**，兼顾极致低内存常驻与现代设置面板。

## 核心特性

> 支持 **Windows 10 (1809+) / Windows 11 (x64)**

- **单文件双进程架构（零 WebView2 常驻）**：
  - 默认运行纯 Rust + Win32 / Direct2D / DirectWrite 守护进程（**无 WebView2、无 Tokio、1 个进程、极低内存常驻**）；
  - 仅在打开「设置」时按需拉起 `--ui` Tauri 窗口，**关闭设置窗口即彻底退出 WebView2 进程，100% 释放全部 WebView2 内存**。
- **音量弹窗 (Volume Flyout)**
  - 原生调用 Windows Core Audio API（`IAudioEndpointVolume` + `IMMNotificationClient`）实时同步主音量、静音状态与默认播放设备热切换
  - 默认接管键盘音量快捷键并屏蔽 Windows 原生音量弹窗，避免双弹窗重叠
  - Direct2D GPU 硬件加速绘制，支持点击静音、悬停浮现 WinUI 3 同心圆滑块直接拖动与滚轮微调
- **锁定键弹窗 (Lock Keys Flyout)**
  - 非阻塞低级键盘钩子（`WH_KEYBOARD_LL`）实时响应 `Caps Lock`、`Num Lock`、`Scroll Lock` 与可选 `Insert`
  - 居中极简锁图标 + 底部主题色状态指示条，支持单键过滤与“仅在开启时弹出”
- **原生毛玻璃与零干扰体验**
  - 原生 `ACCENT_ENABLE_ACRYLICBLURBEHIND` + `DWMWCP_ROUND`，在 `WS_EX_NOACTIVATE` 非焦点状态下始终保持真毛玻璃通透模糊，不抢占前台焦点
  - 自动同步 Windows 深浅色与系统主题色、支持 6 方位停靠、自定义偏移、多显示器跟随鼠标、开机自启与单实例守护
- **双模式发行（安装版 & 绿色便携版）**
  - **NSIS 安装版**：免管理员安装，中英双语向导，配置保存在 `%APPDATA%\MoeFlyout`
  - **绿色便携版（Portable）**：同目录存在 `portable.txt`（或 `.portable` / `config.toml`）时自动将配置保存在同目录
  - 内置 GitHub Releases 在线版本检查

## 本地开发与构建

```powershell
# 安装前端依赖
npm install

# 构建 Release 安装包
npx tauri build --bundles nsis
```

## GitHub 自动发布

仓库内置 [.github/workflows/release.yml](.github/workflows/release.yml)。推送 `v*` 标签后会自动在 `windows-latest` 构建并发布 **NSIS 安装包**、**Portable 绿色压缩包** 与 **SHA256SUMS.txt** 校验文件。

## 开源协议

[MIT](./LICENSE)
