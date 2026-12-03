# VK-Cool Lite

超轻量、零 GPU 占用的 **瓦尔基里（Valkyrie）带屏水冷** 开源替代控制软件，基于 **Rust + Tauri v2 + WinUSB + PawnIO** 构建。

告别近 300 MB 的 32 位 Electron 缝合怪与动辄吃掉 10%~40% GPU 的官方控制软件，让水冷真正回归安静与低温。

> [!IMPORTANT]
> **仅提供源码，不发布预编译 Release**：本仓库仅开源全部源代码，不提供预编译二进制安装包，请拉取源码后按下方说明在本地自行编译。

---

## 本机实测配置与硬件兼容说明（请先阅读）

本项目完全基于作者个人主机逆向与开发，**仅在以下唯一硬件环境中完成实机验证**：

| 部件 | 本机实际型号 / 参数 |
| :--- | :--- |
| **水冷型号** | **瓦尔基里 VK B360-LCD**（USB 屏幕设备名 `Vk-Copl-08`，`USB\VID_374A&PID_A005`，`480×480` 方形屏，宏晶微 MSDisplay v2 协议） |
| **CPU** | **AMD Ryzen 7 9800X3D**（Zen 5） |
| **主板** | **技嘉 GIGABYTE X870E AORUS PRO ICE** |
| **内存** | **48GB DDR5** |
| **显卡** | **NVIDIA GeForce RTX 4080 SUPER** |
| **操作系统** | Windows 11 x64 |

### ⚠️ 无法直接适配其他型号 — 需自行修改源码

由于作者手上没有其他型号的水冷及其他平台硬件，**本项目无法保证开箱适配其他水冷型号、屏幕分辨率或非 AMD+NVIDIA 组合**；如果你使用其他设备，需要按实际情况自行修改源码并重新编译：

1. **其他水冷型号 / 不同屏幕分辨率**：
   - 请先用 USB 抓包工具确认自己设备的 `VID / PID`、分辨率及通信协议，修改 [src-tauri/src/usb_display.rs](src-tauri/src/usb_display.rs) 中的 `VK_VID`、`VK_PID`、`FRAME_WIDTH`、`FRAME_HEIGHT` 与握手/分包逻辑，并同步调整 [src-tauri/src/compositor.rs](src-tauri/src/compositor.rs) 中的画面尺寸与 HUD 坐标。
2. **Intel CPU 用户**：
   - 目前的 **CPU 温度** 与 **CPU 功耗** 通过内置的微软签名 `PawnIO` + `AMDFamily17.bin`（SMN `0x00059800` 与 AMD RAPL MSR `0xC0010299 / 0xC001029B`）直读，适用于 AMD Zen 1 ~ Zen 5 处理器。
   - Intel CPU 用户需自行在 [src-tauri/src/pawnio.rs](src-tauri/src/pawnio.rs) 与 [src-tauri/src/telemetry.rs](src-tauri/src/telemetry.rs) 中补充 Intel MSR 读取模块（或自行开启 HWiNFO64 共享内存作为温度兜底）。
3. **AMD / Intel 显卡用户**：
   - 目前的 **GPU 温度 / GPU 功耗 / GPU 频率** 基于 NVIDIA `NVML` 读取；非 NVIDIA 显卡用户需自行在 [src-tauri/src/telemetry.rs](src-tauri/src/telemetry.rs) 中接入对应厂商 SDK。
   - **CPU 占用率、CPU 频率、GPU 占用率（Windows PDH 同任务管理器口径）、内存占用率** 均走 Windows 原生 API，AMD / Intel 全平台通用。

*(欢迎有其他水冷或硬件平台的朋友 Fork 自行适配，也欢迎提交 PR。)*

---

## 实测性能对比（本机任务管理器口径）

> 测试条件：同步播放 60 FPS 本地视频 + 全部实时监控开启

| 对比指标 | 官方 `Myth.Cool`（后台） | 官方 `Myth.Cool`（前台） | **`VK-Cool Lite`（后台 60fps）** |
| :--- | :--- | :--- | :--- |
| **磁盘占用** | `297.3 MB` | `297.3 MB` | **`~14.6 MB`**（单文件 `.exe`） |
| **进程数** | `7 ~ 8 个` | `8 ~ 9 个` | **`1 个`**（关窗即销毁 WebView2） |
| **CPU 占用** | `4.9%`（含 HwMonitor） | `5.7% ~ 7.2%` | **`0.2% ~ 0.4%`** |
| **GPU 占用** | `11.5%` | **`40.5%`** | **`0.0%`** |
| **内存（专用工作集）** | `388.9 MB` | `500.3 ~ 576.3 MB` | **`~192 MB`**（含 360 帧 60fps 缓存；静态/表盘主题仅 ~25 MB） |

---

## 核心特性

* **物理级 0% GPU 占用**：选择视频时通过 `FFmpeg` 一次性预解码为屏幕原生 `480×480 BGR565/RGB565` 裸帧缓存在内存，后台循环推屏零视频解码、零图形上下文；前台预览框同样直接复用内存帧（零 `<video>` 硬解），窗口失焦或最小化瞬间自动停帧。
* **关窗即销毁前端进程 & 可靠前台唤醒**：关闭窗口彻底销毁全部 `WebView2` 进程，仅留单个原生 Rust 后台线程与托盘图标；后台状态下点击托盘图标、桌面快捷方式或再次启动 `.exe` 会毫秒级唤醒并将窗口拉回最前台。
* **原生直读 10 项硬件监控（零第三方常驻软件）**：
  - `CPU 温度 (°C)` / `CPU 功耗 (W)`（AMD PawnIO SMN + RAPL MSR）
  - `CPU 占用 (%)` / `CPU 频率 (GHz)`（Windows 原生 `GetSystemTimes` + `CallNtPowerInformation` + PDH）
  - `GPU 温度 (°C)` / `GPU 功耗 (W)` / `GPU 频率 (MHz)`（NVIDIA `NVML`）
  - `GPU 占用 (%)`（Windows PDH `GPU Engine` 聚合，与任务管理器完全同口径）
  - `内存占用 (%)`（Windows 原生 `GlobalMemoryStatusEx`）
  - `时钟与日期`
* **6 套高清晰 480×480 内置秒针主题（4 亮色 + 2 深色）**：**冰川指针** / **晨曦极简** / **晴空仪表** / **薄荷青瓷** / **极光扫秒** / **机械表盘**，全部自带 1 FPS 实时走动机械秒针或 60 秒扫秒弧；同时支持拖入/选择 `MP4 / MOV / MKV / WebM / GIF / PNG / JPG / WebP`。
* **4K 全屏自适应 UI**：亮色高分屏对称双列界面，默认紧凑小窗与 2K/4K 最大化全屏均可矢量清晰铺满。

---

## 从源码构建与使用

### 环境要求
* Rust (`stable`, `x86_64-pc-windows-msvc`)
* Node.js 18+ & npm
* Windows 10/11（自带 Edge WebView2）
* 可选（如需视频转码）：安装 `ffmpeg`（位于系统 `PATH` 或 `C:\tools\ffmpeg\bin\ffmpeg.exe`）

### 构建步骤
```powershell
git clone https://github.com/ysyms/vk-cool-lite.git
cd vk-cool-lite
npm install
npm run tauri build -- --no-bundle
```
编译产物位于：`src-tauri/target/release/vk-cool-lite.exe`。

### 运行步骤
1. **先彻底退出官方 `Myth.Cool`**（WinUSB 为独占接口，避免同时占用）。
2. 双击运行编译好的 `vk-cool-lite.exe`（支持命令行参数 `--silent` 静默启动至托盘）。
3. **启用 AMD CPU 温度与功耗**：在界面「CPU 温度」旁点击 **「装驱动」** 安装内置微软签名的 `PawnIO` 驱动，随后点击 **「提权」** 以管理员运行。
4. **免 UAC 桌面快捷方式 + 开机自启（可选）**：直接双击仓库根目录的 `一键安装桌面快捷方式.bat` 授权一次即可在桌面生成免弹窗快捷方式。

---

## 架构概览

```text
vk-cool-lite/
├── index.html                  # 亮色 4K 自适应双列控制界面
├── src/main.js                 # 即改即生效交互、rAF 同频内存帧预览与拖拽支持
├── install_shortcut.ps1        # 计划任务免 UAC 快捷方式脚本
└── src-tauri/src/
    ├── usb_display.rs          # WinUSB / MSDisplay v2 协议直推与容错重连（改型号入口）
    ├── compositor.rs           # RGB565 零分配渲染、6 套带秒针表盘、自适应双行 HUD
    ├── pawnio.rs               # PawnIO 驱动通信 & AMD SMN 温度 / RAPL 功耗直读
    ├── telemetry.rs            # Windows PDH CPU 频率与 GPU 占用、NVML、单实例唤醒置顶
    └── lib.rs                  # Tauri v2 生命周期、异步解码、配置持久化与托盘管理
```

---

## 致谢与许可

* 本项目采用 [MIT License](./LICENSE) 开源。
* 内置驱动安装器与传感器模块来源于开源项目 [PawnIO](https://github.com/namazso/PawnIO) 与 [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)，遵循各自原始许可协议。
