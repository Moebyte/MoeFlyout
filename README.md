# MoeFlyout — Windows 10/11 Fluent 2 现代弹窗套件（Rust 精简版）

由 **Moebyte** 基于 **Rust + 原生 Win32 / Direct2D / Core Audio / WinRT + Tauri v2** 独立编写的 Windows 10 / 11 现代毛玻璃弹窗工具，采用**单文件双进程架构**，兼顾极致低占用（后台 ~3 MB 常驻、零 WebView2）与完整交互体验。

> 支持 **Windows 10 (1809+) / Windows 11 (x64)** · 迭代路线详见 [ROADMAP.md](ROADMAP.md)

## 资源占用实测（Windows 11 x64）

| 对比项 | 传统 .NET WPF 方案 | **MoeFlyout (单文件双进程)** |
| :--- | :---: | :---: |
| 磁盘体积 | ~220 MB | **~3.5 MB**（NSIS 安装包 ~1.3 MB） |
| 常驻进程数 | 1 | **1**（0 个 WebView2 常驻） |
| 常驻线程数 | ~38 | **~9** |
| 后台私有内存 | ~356 MB | **~2.6–4 MB** |

## 核心特性

- **单文件双进程架构（零 WebView2 常驻）**：
  - 后台运行纯 Rust + Win32 / Direct2D / DirectWrite 守护进程；
  - 仅打开「设置」时按需拉起 `--ui` Tauri 窗口，**关闭设置即彻底退出并 100% 释放全部 WebView2 内存**。
- **音量弹窗 & 一键切换输出设备**：
  - 原生 Windows Core Audio API 监听主音量、静音及设备热插拔，默认接管音量键并屏蔽 Windows 原生音量条；
  - 支持直接拖动滑块、滚轮微调、点击静音，**右键音量弹窗、点击设备名或通过托盘子菜单即可一键切换输出设备**。
- **锁定键弹窗**：
  - 非阻塞低级键盘钩子实时监听 `Caps Lock`、`Num Lock`、`Scroll Lock`、`Insert`，居中锁图标 + 底部主题色状态指示条。
- **轻量扩展模块（按需开关，纯原生零 WebView2）**：
  - **麦克风一键静音**（支持全局快捷键 `Ctrl+Alt+M` 等预设及托盘菜单）
  - **屏幕亮度弹窗**（Win32 原生 `\\.\LCD` 接口，台式机无内屏时自动零开销退出）
  - **超轻量媒体控制弹窗**（默认关闭，开启后通过 WinRT GSMTC + WIC + Direct2D 显示封面与切歌控制）
- **交互、材质与工程细节**：
  - Windows 11 原生 `ACCENT_ENABLE_ACRYLICBLURBEHIND` 真毛玻璃 + 微距缓入淡出动效，永不抢占前台焦点；
  - 支持**鼠标直接拖曳弹窗四边/四角自由拉伸缩放**与自定义字号，实时响应系统深浅色与强调色切换；
  - 支持**全屏游戏/视频免打扰模式**（正常 / 紧凑 / 自动隐藏）与**高权限计划任务自启**（兼容任务管理器等提权窗口）；
  - 内置 **SHA-256 校验一键更新**、双模式发行（NSIS 安装版含自动清理卸载钩子 + 绿色便携版）及自动化 Rust 单元测试。

## 本地开发与构建

```powershell
# 安装前端依赖
npm install

# 运行 Rust 单元测试
cd src-tauri
cargo test --lib

# 构建 NSIS 安装包与 Release 程序
cd ..
npx tauri build --bundles nsis
```

## 开源协议

[MIT](./LICENSE)
