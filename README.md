# VK-Cool Lite

超轻量、零 GPU 占用的 **瓦尔基里（Valkyrie）带屏水冷（480×480）** 开源替代控制软件，基于 **Rust + Tauri v2 + WinUSB + PawnIO** 构建。

告别近 300 MB 的 32 位 Electron 缝合怪与动辄吃掉 10%~40% GPU 的官方控制软件，让水冷真正回归安静与低温。

---

## 实测性能对比（同机任务管理器口径）

> 测试平台：AMD Ryzen 7 9800X3D · 48GB DDR5 · NVIDIA RTX 4080 SUPER · 瓦尔基里 `Vk-Copl-08` (480×480) · 同步播放 60 FPS 本地视频 + 全部实时监控开启

| 对比指标 | 官方 `Myth.Cool`（后台） | 官方 `Myth.Cool`（前台） | **`VK-Cool Lite`（后台 60fps）** |
| :--- | :--- | :--- | :--- |
| **磁盘占用** | `297.3 MB` | `297.3 MB` | **`14.5 MB`**（单文件 `.exe`） |
| **进程数** | `7 ~ 8 个` | `8 ~ 9 个` | **`1 个`**（关窗即销毁 WebView2） |
| **CPU 占用** | `4.9%`（含 HwMonitor） | `5.7% ~ 7.2%` | **`0.2% ~ 0.4%`** |
| **GPU 占用** | `11.5%` | **`40.5%`** | **`0.0%`** |
| **内存（专用工作集）** | `388.9 MB` | `500.3 ~ 576.3 MB` | **`192.6 MB`**（含 360 帧 60fps 缓存；静态主题仅 ~25 MB） |

---

## 核心特性

* **物理级 0% GPU 占用**：选择视频时通过 `FFmpeg` 一次性预解码为屏幕原生 `480×480 BGR565/RGB565` 裸帧缓存在内存，循环播放时零视频解码、零图形上下文。
* **关窗即销毁前端进程**：打开设置窗口时享受 4K 高分屏适配的现代化亮色 UI；关闭窗口后彻底销毁全部 `WebView2` 进程，仅留单个原生 Rust 后台线程与托盘图标。
* **原生直连 WinUSB 推屏**：基于 `rusb` 直接与 `VID_374A / PID_A005`（宏晶微 MSDisplay v2 协议）通信，支持 `静态 / 15 / 24 / 30 / 60 FPS`、亮度整数查表法（LUT）调节、红蓝通道校准与断线自动重连。
* **独立直读 AMD CPU 温度**：内置微软 WHQL 官方签名的开源驱动 [PawnIO](https://github.com/namazso/PawnIO) 安装器与 `AMDFamily17.bin` 模块，单点直读 SMN 寄存器 `0x00059800`（支持 Zen 1 ~ Zen 5 / 9800X3D），搭配 NVIDIA `NVML` 与 Windows `GetSystemTimes`，无需常驻任何第三方硬件监控软件。
* **3 套高颜值内置屏幕主题**：**冰川白昼（Glacier）** / **极光丝绸（Aurora）** / **精密表盘（Precision）**，并支持自动识别拖入或选择的 `MP4 / MOV / MKV / WebM / GIF / PNG / JPG / WebP`。
* **配置自动持久化 & 单实例防冲突**：设置自动保存至 `%LOCALAPPDATA%\VK-Cool-Lite\config.json`，权限隔离 `WebView2` 目录防止提权切换残窗。

---

## 支持设备

* 已实机验证：**瓦尔基里 `Vk-Copl-08`（`USB\VID_374A&PID_A005`，480×480 宏晶微 MSDisplay v2 方案）**。
* 同方案兄弟型号（如 `PID 0xA002 / 0xA004` 或不同分辨率）仅需在 `src-tauri/src/usb_display.rs` 中调整 VID/PID 与分辨率即可扩展适配。

---

## 快速使用

1. **退出官方 `Myth.Cool`**（WinUSB 为独占接口，避免同时占用）。
2. 从 [Releases](../../releases) 下载 `vk-cool-lite.exe`（或自行从源码编译）。
3. **可选（支持视频转码）**：确保系统已安装 `ffmpeg`（位于 `PATH` 或 `C:\tools\ffmpeg\bin\ffmpeg.exe`）。
4. **启用 CPU 温度**：在界面「CPU 温度」行点击 **「安装驱动」** 完成内置的微软签名 `PawnIO` 驱动安装，随后点击 **「提权启用」**。
5. **免 UAC 桌面快捷方式 + 开机自启（可选）**：将 `install_shortcut.ps1` 与 `一键安装桌面快捷方式.bat` 放在 `vk-cool-lite.exe` 同级目录，双击 `.bat` 授权一次即可在桌面生成免弹窗快捷方式。

---

## 从源码构建

### 环境要求
* Rust (`stable`, `x86_64-pc-windows-msvc`)
* Node.js 18+ & npm
* Windows 10/11（自带 Edge WebView2）

### 构建步骤
```powershell
npm install
npm run tauri build -- --no-bundle
```
编译产物位于：`src-tauri/target/release/vk-cool-lite.exe`。

---

## 架构概览

```text
vk-cool-lite/
├── index.html                  # 亮色 4K HiDPI 现代化控制界面
├── src/main.js                 # 即改即生效交互、文件自动识别与拖拽支持
├── install_shortcut.ps1        # 计划任务免 UAC 快捷方式脚本
└── src-tauri/src/
    ├── usb_display.rs          # WinUSB / MSDisplay v2 协议直推与容错重连
    ├── compositor.rs           # RGB565 零分配渲染管线、LUT 亮度、3 套内置主题与 HUD
    ├── pawnio.rs               # PawnIO 驱动通信 & AMD SMN 0x59800 温度直读
    ├── telemetry.rs            # GetSystemTimes CPU 占用、NVML GPU 监控与单实例锁
    └── lib.rs                  # Tauri v2 生命周期、异步解码、配置持久化与托盘管理
```

---

## 致谢与许可

* 本项目采用 [MIT License](./LICENSE) 开源。
* 内置驱动安装器与传感器模块来源于开源项目 [PawnIO](https://github.com/namazso/PawnIO) 与 [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)，遵循各自原始许可协议。
