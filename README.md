# sf-btop

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](#安装与使用)
[![Release](https://img.shields.io/github/v/release/ParadoxRin/sf-btop)](https://github.com/ParadoxRin/sf-btop/releases)

**ScreenFetch × btop4win** — 一款基于 Windows 原生 **Direct2D + DirectWrite + DirectComposition** 打造的轻量级无边框桌面系统监视器。

![sf-btop Preview](docs/preview.png)

- **真透明桌面夹层**：通过 `WS_EX_NOREDIRECTIONBITMAP` + `CreateSwapChainForComposition` 精准嵌入 `Progman` 夹层（桌面图标在最上层、Wallpaper Engine 动态壁纸在底层），不遮挡也不模糊桌面图标。
- **极致轻量零依赖**：静态链接单文件（无需 VC++ 运行库），桌面主程序常驻约 `55–64 MB` 内存，原生 Win32 暗色设置中心仅 `~15 MB`。
- **全屏磨砂 & 任务栏自适应**：支持一整块全屏磨砂亚克力层与 `0%–95%` 遮罩调节，自动避让上 / 下 / 左 / 右任意位置任务栏与 Dock 栏。

---

## 主要特性

- **顶部状态栏**：主机名、运行时间、局域网 IP、时钟，以及 **6 种居中信息模式**（智能优先 / Windows 原生 SMTC 当前播放音乐 / 字符实时日月历与月相 / 系统高负载告警 / 24 条终端指令轮播 / 关闭）。
- **ScreenFetch & 全框自由画布**：
  - 预设 ASCII Logo + 8 项硬件信息独立开关与自定义覆盖；
  - 支持 **全框自由画布模式**（`12 行 × 72 字符`，支持中英文全角等宽对齐），支持 `{#RRGGBB}` 单色、`{#A->#B}` 行渐变、`@grad` / `@hgrad` / `@rainbow` 整图渐变，以及 `{OS}` / `{CPU}` / `{GPU}` / `{MEM}` / `{DISK}` / `{UPTIME}` / `{IP}` 等 12 种动态变量（支持 `{OS:24}` 固定宽度对齐边框）。
- **实时监控模块（全部 11 个组件支持独立开关）**：
  - **CPU**：总负载微像素条 + 历史像素波形 + 16 核两列实时条
  - **GPU**：DXGI 显存 + PDH 3D 引擎占用
  - **Apps**：仅统计带可见桌面窗口的用户软件（自动聚合多进程，排除后台服务）
  - **MEM**：Used / Avail / Windows 真实 `SystemCache` / Commit
  - **NET**：基于 Windows 内核 `GetIfTable2` 物理网卡计数器的上下镜像双波形
  - **Audio**：WASAPI 系统音频环回 FFT 3 频段（BASS / MID / HIGH）微像素连续波形
  - **Clocks & Notes**：多时区世界时钟、倒计时、左右自定义便签
- **WinUI 3 Fluent 控制台（实时预览）**：采用 Windows 11 文件管理器风格（`MicaAlt` 云母材质 + 左侧 `NavigationView` + Fluent 设置卡片 + 原生 `ToggleSwitch` / `Slider` / `ColorPicker` 调色盘），支持 6 分页配置、ASCII 符号与组件快捷插入、开机自启动开关，所有修改约 `0.1s` 内实时同步到桌面（关闭控制台即释放全部内存）。

---

## 安装与使用

### 直接下载安装包（推荐）
前往 [Releases 页面](https://github.com/ParadoxRin/sf-btop/releases) 下载 **`sf-btop-Setup-v0.3.0-x64.exe`**，双击安装即可（Windows 10 / 11 64 位，免装运行库）。

- 启动后常驻右下角系统托盘（`>_` 图标）
- **双击托盘图标**（或右键 → 打开设置面板）：打开实时预览设置中心
- **右键托盘图标**：暂停/恢复刷新、打开程序目录、退出

---

## 从源码编译

### 环境要求
- Windows 10 / 11 (`x86_64`)
- Rust (`x86_64-pc-windows-msvc`, 1.85+)
- 可选：[Inno Setup 6](https://jrsoftware.org/isinfo.php)（重新打包安装程序）

### 编译命令
```powershell
# 静态链接 Release 编译
cargo build --release

# Clippy 严格检查
cargo clippy --release -- -D warnings
```

产物位于 `target\release\sf-btop.exe`（支持 `--settings` 打开设置中心、`--windowed` 窗口预览模式）。

---

## 开源协议

本项目基于 **[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** 开源发布。
