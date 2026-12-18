# MoeFlyout — Windows 10/11 Fluent 2 音量与锁定键现代弹窗（Rust 精简版）

由 **Moebyte** 基于 **Rust + Tauri v2 + 原生 Win32 / Core Audio API** 独立编写的 Windows 10 / 11 音量与锁定键现代弹窗工具，灵感源自 FluentFlyout，聚焦核心高频场景，追求极致轻量与克制美学。

## 核心特性

> 支持 **Windows 10 (1809+) / Windows 11 (x64)**

- **音量弹窗 (Volume Flyout)**
  - 原生调用 Windows Core Audio API（`IAudioEndpointVolume` + `IMMNotificationClient`）实时同步主音量、静音状态与默认播放设备热切换
  - 支持接管键盘音量快捷键并屏蔽 Windows 原生音量弹窗，彻底避免双弹窗重叠
  - 极简单行 Fluent 2 样式（可选显示输出设备名称），悬停浮现 WinUI 3 同心圆滑块支持拖动与滚轮微调
- **锁定键弹窗 (Lock Keys Flyout)**
  - 非阻塞低级键盘钩子（`WH_KEYBOARD_LL`）实时响应 `Caps Lock`、`Num Lock`、`Scroll Lock` 与可选 `Insert`
  - 极简居中锁图标 + 底部主题色状态指示条，支持单键过滤与“仅在开启时弹出”
- **原生毛玻璃与零干扰体验**
  - 启用 `ACCENT_ENABLE_ACRYLICBLURBEHIND` + `DWMWCP_ROUND`，在 `WS_EX_NOACTIVATE` 非焦点状态下始终保持真毛玻璃通透模糊，绝不抢占游戏/编辑器前台焦点
  - 自动同步 Windows 深浅色模式与系统主题色（Accent Color）
  - 6 方位停靠、自定义偏移、多显示器跟随鼠标、悬停暂停自动隐藏、开机自启与单实例守护
- **双模式发行（安装版 & 绿色便携版）**
  - **NSIS 安装版**：免管理员安装，中英双语向导，配置保存在 `%APPDATA%\MoeFlyout`
  - **绿色便携版（Portable）**：解压即用，同目录存在 `portable.txt`（或 `.portable` / `config.toml`）时自动将配置保存在同目录
  - 内置 GitHub Releases 在线版本检查

## 本地开发与构建

```powershell
# 安装前端依赖
npm install

# 开发模式运行
npm run tauri dev

# 构建 Release 安装包
npx tauri build --bundles nsis
```

## GitHub 自动发布

仓库内置 [.github/workflows/release.yml](.github/workflows/release.yml)。推送 `v*` 标签后会自动在 `windows-latest` 构建并发布 **NSIS 安装包**、**Portable 绿色压缩包** 与 **SHA256SUMS.txt** 校验文件。

## 开源协议

[MIT](./LICENSE)
