> **NanoDock-vostin：非官方修改版**
>
> 本项目是 [DimoADE/NanoDock](https://github.com/DimoADE/NanoDock) v0.2.4 的非官方修改版，修改日期 2026-12-20，沿用 GPL-3.0 许可证。使用本修改版遇到的问题请不要反馈给原作者。本版本不提供自动更新，也不会连接官方仓库检查或安装更新。
>
> **界面重新设计**
> - 顶栏改成几块悬浮的玻璃胶囊，其余位置的点击会穿透到下面的窗口；时钟显示秒。
> - 重做了控制中心、时间与通知、网络、电池四个展开面板，控件更大；时间面板加入日历和天气。输入法面板沿用官方原样。
> - 左侧菜单重做为大菜单，常用工具和电源操作都在里面。
> - 托盘图标收进一张可展开的卡片，单色图标的颜色跟随文字。
> - 顶栏、卡片和面板使用液态玻璃，边缘有折射；菜单和顶栏的文字深浅随背景明暗切换。
> - 托盘卡片从箭头按钮处展开；打开面板时，光从被点的按钮向两侧扩散；大面板使用更厚的玻璃。
>
> **操作方式**
> - 顶栏自动隐藏时，在桌面上弹出所需的停留时间是设定值的一半。
> - dock 弹出后，在屏幕底边的空白处右键，可以打开任务管理器和 NanoDock 的 dock 设置（菜单里写作“任务栏设置”）；右键“应用程序”图标，会弹出与开始按钮相同的菜单。
>
> **修复**
> - dock 图标正在移动或放大时，右键有时没有反应。
> - NVIDIA 等托盘图标的右键菜单开在屏幕左上角，现在开在图标下方。
> - 点击蓝牙托盘图标可能让资源管理器崩溃，现在直接打开蓝牙设置。
> - 点击托盘图标时，原生任务栏短暂露出。
> - 闲置后首次打开托盘卡片时虚化出现得晚；虚化失败后现在会自动重试。
>
> **其他**
> - 停用自动更新，不会被替换回官方版；对外名称改为 NanoDock-vostin，设置目录不变。
> - 程序只在启动后清理一次内存，面板打开更快，长时间运行的内存占用可能更高。
>
> **去掉或改变的官方功能**
> - 控制中心里没有截图、台前调度、自定义按钮布局，也不能搜索和配对新的蓝牙设备；有线网卡的单独页面并入网络页。
> - 时间与通知面板里没有小组件和编辑小组件的入口，通知不能按组折叠。
> - dock 空白处的右键菜单去掉了官方的各项开关（下载堆栈、图标底板、重启 NanoDock 等）；自动隐藏和退出仍在左侧菜单的“全部工具”里。
> - 左侧菜单里的电源选项、磁盘管理、事件查看器和计算机管理，改在右键“应用程序”图标的菜单里。
> - 菜单里去掉了“语言”，设置里仍可更改。
> - 顶栏高度固定，原来的高度设置不再起作用；时钟固定显示秒。
>
> **已知限制**
>
> - 只在一台 Windows 11、单显示器的电脑上使用过，多显示器没有测试。
> - 程序没有数字签名。
> - 每次启动后第一次展开托盘卡片时，途中约 0.1 秒背后的文字没有完全模糊，原因没有查明。
> - 官方自带测试在合并前约 4518 项通过、约 82 项未通过，未逐项核实；本修改版没有重新运行测试。

<div align="center">

# NanoDock

**面向 Windows 11 的原生 macOS Liquid Glass 液态玻璃桌面壳与全生态效率套件**

基于 Rust、[Rune](https://github.com/anomalyco/rune)、DirectComposition `HostBackdrop` 与 `wgpu`（DirectX 12）原生构建

[English](README.md) | [简体中文](README.zh-CN.md)

[![系统支持](https://img.shields.io/badge/Windows%2011-22H2--25H2%20(x64)-0078D4?style=flat-square&logo=windows11&logoColor=white)](#环境要求与从源码构建)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024%20(1.85%2B)-DEA584?style=flat-square&logo=rust&logoColor=black)](#环境要求与从源码构建)
[![图形引擎](https://img.shields.io/badge/Graphics-DirectComposition%20%2B%20DX12-0A84FF?style=flat-square)](#1-liquid-glass-光学材质引擎)
[![开源协议](https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square)](LICENSE)

<br />

<img src="src/images/all.png" alt="NanoDock 全生态桌面实机总览" width="100%" />

*全生态桌面同屏实拍：顶部 Liquid Glass 菜单栏与系统托盘、桌面小组件、悬浮程序坞（Dock），以及原生内置的 NanoAppManager、NanoFiles、NanoMonitor 与 NanoArchive 套件。*

</div>

---

## 目录

- [核心亮点](#核心亮点)
- [Liquid Glass 桌面壳核心](#liquid-glass-桌面壳核心)
  - [1. Liquid Glass 光学材质引擎](#1-liquid-glass-光学材质引擎)
  - [2. 悬浮程序坞（Dock）、顶部菜单栏与实时系统托盘](#2-悬浮程序坞dock顶部菜单栏与实时系统托盘)
  - [3. Bento 控制中心与 WPN 系统通知中心](#3-bento-控制中心与-wpn-系统通知中心)
  - [4. 全屏与悬浮启动台（Launchpad）](#4-全屏与悬浮启动台launchpad)
  - [5. Spotlight 聚焦搜索、台前调度与沙盒桌面小组件](#5-spotlight-聚焦搜索台前调度与沙盒桌面小组件)
- [原生内置 Nano 效率生态套件](#原生内置-nano-效率生态套件)
  - [6. NanoFiles — 现代多标签文件管理器](#6-nanofiles--现代多标签文件管理器)
  - [7. NanoSearch — 毫秒级全盘文件搜索引擎](#7-nanosearch--毫秒级全盘文件搜索引擎)
  - [8. NanoMonitor — 硬件级任务管理器与资源监控](#8-nanomonitor--硬件级任务管理器与资源监控)
  - [9. NanoShot — 专业截图标注与离线 OCR 套件](#9-nanoshot--专业截图标注与离线-ocr-套件)
  - [10. NanoArchive — 纯 Rust 现代压缩与归档管理器](#10-nanoarchive--纯-rust-现代压缩与归档管理器)
  - [11. NanoAppManager — 一体化应用卸载、清理与隐私中心](#11-nanoappmanager--一体化应用卸载清理与隐私中心)
  - [12. 统一偏好设置中心（NanoDock Settings）](#12-统一偏好设置中心nanodock-settings)
- [工作区架构](#工作区架构)
- [下载与安装](#下载与安装)
- [环境要求与从源码构建](#环境要求与从源码构建)
- [命令行参数与全局快捷键](#命令行参数与全局快捷键)
- [安全机制与数据路径](#安全机制与数据路径)
- [致谢与许可证](#致谢与许可证)

---

## 核心亮点

- **100% 原生 Rust · 零 WebView**：桌面壳与全部内置效率套件统一运行在同一套渲染管线之上（`Rune` + `wgpu` DirectX 12 + DirectComposition `HostBackdrop`），无 Electron 内存开销、无割裂的双 UI 运行时，桌面静止时自动进入 `0 fps` 零功耗休眠。
- **类型化 Liquid Glass 光学契约**：内置 `Clear`、`Regular`、`Spotlight` 三级玻璃材质、高光微边、连续圆角（Squircle）、单采样域模糊与临界阻尼物理弹簧动效，原生遵循 Windows「降低透明度」与「减弱动态效果」系统设置。
- **无损桌面守护体系**：`ExplorerGuard` 从不结束 `explorer.exe`，绝不修改 `Winlogon` 注册表键；任意时刻按下 `Ctrl + Alt + Shift + Q` 即可瞬间完整还原原生 Windows 任务栏与系统状态。
- **全生态效率套件一体化融合**：将 **NanoFiles**、**NanoSearch**、**NanoMonitor**、**NanoShot**、**NanoArchive** 与 **NanoAppManager** 深度融合成统一的液态玻璃工作台，一套设计语言、一份配置文件、跨模块原生联动。

---

## Liquid Glass 桌面壳核心

### 1. Liquid Glass 光学材质引擎

在 `macos-optical` 与 `macos-kit` 中以类型化光学契约构建通透、富有层次的液态玻璃视觉体验：

- **三级光学材质分层**：`Clear`（顶部菜单栏与桌面微浮层）、`Regular`（悬浮 Dock、Bento 控制中心、WPN 通知卡片与功能浮窗）与 `Spotlight`（全屏启动台与聚焦搜索深邃磨砂覆层）。
- **预编译硬件着色器管线**：提供 `WGSL` + `DXBC` 预编译着色器，完整支持液态玻璃折射与高光微边、渐进模糊、圆锥色轮、连续圆角 Squircle 图标及解析运行状态圆点。
- **临界阻尼物理弹簧与 0 fps 静止休眠**：所有展开、弹跳、放大、扇形舒展与弹性落位均由真实物理弹簧驱动，动效静息后自动挂起渲染循环，不占用 GPU 资源。
- **多屏、高 DPI 与无障碍**：全面支持 Per-Monitor DPI v2、负坐标副屏、多显示器独立顶部菜单栏、Dock 跨屏动态迁移、亮/暗主题自动适配，以及 Windows「降低透明度」与「减弱动态效果」联动。

---

### 2. 悬浮程序坞（Dock）、顶部菜单栏与实时系统托盘

<div align="center">
  <img src="src/images/demo-dock-menubar.webp" alt="液态玻璃悬浮 Dock 与顶部菜单栏实机演示" width="96%" />
  <p><em>Windows 11 实机录制 — 悬浮液态玻璃 Dock 自动浮现、实时高斯鱼眼悬停放大、悬浮标签提示、下载堆叠及顶部通透菜单栏。</em></p>
</div>

- **悬浮液态玻璃程序坞（Dock）**：
  - **高斯鱼眼悬停放大**：光标滑过图标时实时触发钟形放大波浪、邻近图标弹性让位与悬浮玻璃文字胶囊提示。
  - **经典动效与窗口预览**：支持神奇灯（Genie）最小化与还原动效、应用启动物理弹跳、运行态解析光点指示，以及悬停弹出 **多窗口实时缩略图扇形卡片（Window Fan）**。
  - **下载堆叠与智能交互**：支持 **Downloads Stack** 扇形/网格展开最近下载文件、智能自动隐藏、全屏应用避让、拖拽图标固定/重排以及多显示器动态跟随。
- **28 DIP 顶部菜单栏与实时系统托盘**：
  - 支持 AppBar 工作区精准预留、当前焦点应用菜单、工作区与小组件快捷菜单。
  - **双模式系统托盘融合**：提供单线程只读 `tray_tap.dll` 实时监听与完全零 DLL 注入（`--no-tray-tap`）两种管线，安全无侵入。
  - **实时状态胶囊与玻璃浮窗**：内置 CPU 实时遥测微胶囊、输入法切换（`中 / EN`）、Wi-Fi、蓝牙及电源/电池液态玻璃浮窗。

---

### 3. Bento 控制中心与 WPN 系统通知中心

<div align="center">
  <img src="src/images/demo-control-notification.webp" alt="WPN 通知中心、Bento 液态玻璃控制中心与无线网络浮窗实机演示" width="96%" />
  <p><em>Windows 11 实机录制 — WPN 通知中心与附属小组件、通透折射 Bento 液态玻璃控制中心，以及顶部菜单栏实时无线网络浮窗。</em></p>
</div>

- **Bento 风格控制中心**：
  - 采用高光微边液态玻璃卡片网格，从右上角以物理弹簧曲线流畅展开。
  - **连接与系统控制**：集成 Wi-Fi 与蓝牙二级面板、有线网卡与 `TUN` 代理状态抽屉、勿扰模式、台前调度开关与一键唤起 **NanoShot** 截图。
  - **实时滑块与媒体中枢**：支持屏幕亮度与系统音量液态玻璃滑块实时拖动、GSMTC 全局媒体播放控制与动态频谱波形、底部实时 CPU/内存遥测条及 `简 | 台 | 港 | EN` 四语即时切换。
- **WPN 系统通知中心与悬浮横幅**：
  - 事件驱动监听 Windows 推送通知（`WPN`）并增量读取 `wpndatabase.db`，原生接管系统通知体验。
  - **悬浮液态玻璃 Toast 横幅**：新通知抵达时带高光流光扫过特效优雅滑入，不打断当前工作流。
  - **右侧通知中心面板**：顶部集成日历与天气附属液态玻璃小组件，下方按应用自动分组堆叠通知卡片，支持点击弹性展开与级联一键清除。

---

### 4. 全屏与悬浮启动台（Launchpad）

<div align="center">
  <img src="src/images/demo-launchpad.webp" alt="全屏与悬浮双形态液态玻璃启动台实机演示" width="96%" />
  <p><em>Windows 11 实机录制 — 全屏折射磨砂液态玻璃启动台与悬浮分类式液态玻璃启动台双形态切换展示。</em></p>
</div>

- **全屏与悬浮双形态**：从 Dock 或快捷键唤起，桌面背景实时平滑过渡为深邃液态玻璃高斯模糊层，应用网格以径向物理弹簧动效汇聚成型。
- **实时搜索与拼音首字母检索**：顶部液态玻璃胶囊搜索框支持应用名、中文与拼音首字母毫秒级筛选，匹配项实时弹性重排并高亮焦点。
- **文件夹与拖拽编排**：拖拽应用即可触发邻近图标实时让位与弹性落位动画，支持合并创建通透液态玻璃文件夹与在线重命名。
- **橡皮筋换页与秒开缓存**：支持边界橡皮筋回弹换页与惯性拖拽滚动；依托内存 LRU + 持久化二进制磁盘图标缓存（`RNICON01`），每次打开零闪烁秒出。

---

### 5. Spotlight 聚焦搜索、台前调度与沙盒桌面小组件

<div align="center">
  <img src="src/images/demo-widgets.webp" alt="沙盒桌面小组件与小组件库实机演示" width="96%" />
  <p><em>Windows 11 实机录制 — 实时桌面小组件（天气、日历、CPU/内存实时曲线遥测）、液态玻璃右键菜单与内置小组件库实时预览。</em></p>
</div>

- **Spotlight 聚焦搜索（`Alt + Space`）**：全局一键呼出液态玻璃搜索栏，覆盖已安装应用启动、已打开窗口切换、内联算式计算、系统快捷指令，并与 **NanoSearch** 联动实时呈现全盘文件结果。
- **台前调度（Stage Manager）**：硬件加速 3D 窗口分组侧栏，基于 Windows Graphics Capture（`WGC`）实时渲染活动窗口缩略图，支持可打断飞行过渡动画与多种布局预设。
- **沙盒桌面小组件系统（`shell-widget-ir` & `shell-widgets`）**：基于纯 Rust `rune-script` 沙盒安全运行时，内置 **11 款 `.rn` 桌面小组件**（时钟、Open-Meteo 天气、电池、待办事项、系统遥测、番茄专注、媒体中枢、行情、照片、快捷工具、便签），支持智能叠放、小组件库、独立配置、多屏画布与 `自动` / `全彩` / `单色融合` / `通透玻璃` / `色调染色` 五种视觉外观。
- **小组件创意工坊 & 本地 DIY 工作室**：在 **「小组件库 → 创意工坊」** 中，可一键生成 3 套 DIY `.rn` 脚手架（保存即 `100ms` 热重载，配合 `Ctrl + Shift + D` 开发者诊断模式实时调试），也可同步社区创意工坊或粘贴 HTTPS 直链导入第三方作品（安装前强制执行沙盒编译校验与权限/域名白名单安全审阅）。完整上手与开发文档见：**[小组件创意工坊 & DIY 开发教程](docs/widget-workshop-guide.md)**。

---

## 原生内置 Nano 效率生态套件

所有 Nano 套件均采用 NanoDock 统一的纯 Rust `Rune` + `macos-kit` 液态玻璃架构与图标缓存管线，零浏览器内核、零独立冗余设置窗，相互之间深度联动。

### 6. NanoFiles — 现代多标签文件管理器

<div align="center">
  <img src="src/images/NanoShot_20261218_171332.png" alt="NanoFiles 现代多标签文件管理器" width="92%" />
</div>

- **多标签与多视图浏览**：支持多标签页并行浏览、图标/列表/分栏视图切换、交互式路径面包屑导航，以及全异步大目录列举，浏览海量文件依然丝滑零卡顿。
- **左侧拖拽暂存架（Drop Shelf）**：可将来自不同目录的文件/图片临时拖入侧栏暂存架集中整理，跨路径批量移动、复制或一键打包更加高效。
- **快速访问、书签与文件传输**：内置主文件夹、快速访问、常用目录书签、磁盘卷导航及便捷文件传输入口。
- **全生态深度协同**：内置联动 **NanoArchive** 透明浏览/解压压缩包，调用 **NanoSearch** 实现 NTFS 目录毫秒级搜索，并作为 **NanoAppManager** 与 **NanoMonitor** 的默认目录定位入口。

---

### 7. NanoSearch — 毫秒级全盘文件搜索引擎

- **NTFS / ReFS MFT 枚举与 USN 增量日志引擎（`shell-search`）**：三档自适应架构，既支持免管理员权限并发扫描，也支持通过极简只读提权服务 `nanosearch-svc` 直读 NTFS/ReFS MFT 并通过带严格 ACL 的本地 Named Pipe 实时推送 USN 变更。
- **类 Everything 高级查询 DSL**：支持路径/后缀/大小/时间过滤、拼音首字母匹配、多线程打分高亮，以及持久化二进制索引快照（`NSIDX01`）与 USN 断点续传。
- **一次索引 · 三端赋能**：同时驱动独立 **NanoSearch** 专业搜索工作台（含 Quick Look 快速预览与结果高亮）、**Spotlight** 内联文件结果以及 **NanoFiles** 子目录瞬间检索。

---

### 8. NanoMonitor — 硬件级任务管理器与资源监控

*（可在顶部[全生态桌面实机总览](src/images/all.png)中下方查看实机界面，同时实时驱动顶部菜单栏遥测胶囊、控制中心与桌面遥测小组件。）*

- **内核级硬件与进程遥测（`shell-sysmon`）**：通过 `NtQuerySystemInformation` 单次快照采集进程与完整父子进程树，结合 PDH、DXGI / D3DKMT（GPU 3D/Video/Copy 与显存占用）、磁盘吞吐 + 只读 NVMe/SMART 健康状态及多网卡上下行实时曲线。
- **混合架构单核瓶颈识别**：针对大小核（P-Core / E-Core）分层展示并高亮被全局平均值掩盖的单核满载瓶颈。
- **深度进程检视与端口冲突释放**：支持检视进程线程、打开句柄、加载 DLL、内存映射、承载的系统服务及等待链（WCT）；基于 IP Helper API 秒查 TCP/UDP 监听端口，一键定位并释放开发端口占用。
- **安全进程控制与用户态调度器**：支持优雅关闭、优先级/EcoQoS 效率模式/CPU 核心亲和性调节与工作集裁剪；所有强杀统一经由 `shell-win32::terminate_pid_safely` 安全护栏（绝不误杀 `explorer.exe`、`dwm.exe` 等系统关键进程）。内置可选的用户态资源调度器，默认开启 **Dry-Run 演练审计模式**。

---

### 9. NanoShot — 专业截图标注与离线 OCR 套件

<div align="center">
  <img src="src/images/NanoShot.png" alt="NanoShot 专业截图标注与像素取色器" width="92%" />
</div>

- **多屏高 DPI 冻结抓屏（`shell-capture`）**：基于 DXGI Desktop Duplication / WGC 瞬时冻结多屏画面，支持 HDR→SDR 色调映射、负坐标副屏、智能窗口矩形吸附，并与 NanoDock `ScreenshotYieldController` 原生零闪烁协同避让。
- **像素级放大镜取色器**：选区时实时显示光标处像素网格放大镜、精确尺寸与坐标，支持 `[C]` 一键复制色值与 `[Shift]` 切换 `HEX / RGB`。
- **15 种非破坏性矢量与脱敏标注工具**：基于纯 Rust `tiny-skia` 管线，完整支持矩形、椭圆、箭头、折线、直线、自由画笔、自动递增序号圆章、内联文字、荧光高亮、像素马赛克、高斯模糊、聚光灯聚焦、局部放大镜与无限撤销/重做。
- **贴图、滚动截图、录屏与离线 OCR**：支持将带未合并图层的截图直接钉在桌面顶层（Pin-on-Top，支持滚轮缩放与透明度调节）、滚动长截图与录屏入口、20 条可编辑历史记录，以及调用系统原生 WinRT `Windows.Media.Ocr` 实现零云端离线文字识别。

---

### 10. NanoArchive — 纯 Rust 现代压缩与归档管理器

<div align="center">
  <img src="src/images/NanoArchive.png" alt="NanoArchive 包内多标签浏览与压缩率视图" width="49%" />
  <img src="src/images/NanoArchive-2.png" alt="NanoArchive 归档工作台与历史记录" width="49%" />
</div>

- **100% 纯 Rust 归档内核（`shell-archive`）**：零 C/C++ 编译依赖，原生支持 `ZIP`、`7z`、`RAR`、`TAR.ZST`、`TAR.XZ`、`TAR.GZ`、`BZ2` 与分卷压缩包自动识别。
- **智能解压与多编码防乱码**：智能判断包内根目录结构，自动避免解压“炸目录”；内置 UTF-8 / GBK / Shift-JIS 等多代码页自动识别，彻底告别跨平台压缩包中文乱码。
- **现代工作台与专业特性**：支持多标签包内浏览、单文件压缩率进度条与节省空间统计、包内实时搜索、拖拽打包/打开工作台、批量任务队列、格式转换、完整性校验、AES-256 加密与密码本、四重 Zip Slip 安全防护，以及合规的 Per-User Windows 系统格式关联。

---

### 11. NanoAppManager — 一体化应用卸载、清理与隐私中心

<div align="center">
  <img src="src/images/NanoAppManager.png" alt="NanoAppManager 一体化应用管理工作台" width="92%" />
</div>

- **以应用为中心的全景工作台（`shell-appmgr`）**：统一聚合传统桌面应用与 AppX/MSIX 现代应用，支持应用名与拼音即时搜索、运行状态指示、按体量排序与分类筛选。
- **空间分布可视化与一键清缓存**：清晰拆分展示每个应用的 **本体 / 数据 / 缓存** 占比与完整目录分布，支持一键安全释放可清理缓存、应用配置打包备份以及安全目录搬家（NTFS Junction）。
- **深度卸载与隔离区安全恢复**：完整覆盖标准/静默卸载与两阶段置信度残余扫描；所有被清理的残留项均进入 **隔离区恢复**，支持误删一键回滚，安全可靠。
- **开机自启与隐私联网管控**：集中管理多源自启动项、应用系统隐私权限、防火墙联网规则与实时运行进程，一屏掌控软件全生命周期。

---

### 12. 统一偏好设置中心（NanoDock Settings）

<div align="center">
  <img src="src/images/NanoDock-settings.png" alt="NanoDock 统一偏好设置中心" width="92%" />
</div>

- **所有能力收归一处**：侧栏清晰划分 **全局设置**（全局样式、服务设置、功能设置、快捷键）、**Dock 栏**（图标来源、尺寸、悬停放大与比例、间距、离底高度、模糊强度、显示模式、位置、最小化策略、右键菜单与启动台）、**托盘与菜单栏**（通用、控制中心、通知中心、时间）以及 **NanoFiles / NanoSearch / NanoMonitor / NanoShot / NanoArchive / NanoAppManager** 专属分组，统一持久化至 `%APPDATA%\rune-mac-shell\settings.json`。

---

## 工作区架构

全部 17 个 Rust crate 位于 `rune-mac-shell/crates/`：

| Crate | 职责 |
|---|---|
| `shell-app` | 主程序（`shell-app.exe`）、多窗口事件循环、系统服务总线、图标缓存与命令行入口 |
| `shell-ui` | 纯声明式 Rune UI 视图层（`#![forbid(unsafe_code)]`，零 `windows*` 依赖）、设计 Token、物理弹簧与四语国际化 |
| `macos-kit` | 设计系统 Token、SF 风格矢量图标与可复用 Liquid Glass Rune UI 控件库 |
| `macos-optical` | Liquid Glass、渐进模糊、圆锥色轮、Squircle 图标与解析圆点着色器（`WGSL` + `DXBC`） |
| `shell-compositor` | DirectComposition `HostBackdrop` 玻璃表面、`WM_NCHITTEST` 命中测试与浮层窗口样式 |
| `shell-win32` | `ExplorerGuard`、AppBar 工作区预留、窗口追踪、托盘状态融合、高 DPI 图标提取与 `RNICON01` 磁盘缓存 |
| `tray-tap-dll` | 极简单线程严格只读 `Shell_TrayWnd` 托盘监听 DLL（`tray_tap.dll`） |
| `shell-widget-ir` | 纯声明式桌面小组件 IR 模型、布局网格类型、外观模式与边界消毒 |
| `shell-widgets` | `rune-script` 沙盒小组件运行时、11 款内置 `.rn` 脚本、原子 KV 存储与 Open-Meteo 客户端 |
| `shell-files` | **NanoFiles** 异步文件系统引擎、暂存架、文件操作队列与系统 Shell 菜单集成 |
| `shell-search` | **NanoSearch** NTFS/ReFS MFT 与 USN 增量索引、查询 DSL、拼音匹配与 `NSIDX01` 快照 |
| `nanosearch-svc` | 可选极简只读提权 Windows 服务，通过带严格 ACL 的本地 Named Pipe 流式推送 USN 变更 |
| `shell-sysmon` | **NanoMonitor** 内核级进程/硬件遥测采样器、DXGI GPU 与端口查询、进程检视器与用户态调度器 |
| `shell-capture` | **NanoShot** 多屏 DXGI/WGC 冻结抓屏、`tiny-skia` 矢量标注、置顶贴图、编辑历史与 WinRT 离线 OCR |
| `shell-archive` | **NanoArchive** 纯 Rust 多格式归档内核、智能解压、防乱码检测、AES-256 密码本与系统关联 |
| `shell-appmgr` | **NanoAppManager** 多源应用图谱、卸载残余扫描、隔离区回滚、数据搬家、自启与隐私权限治理 |
| `macos-kit-studio` | 交互式组件工作台与光学着色器实验室（`publish = false`） |

---

## 下载与安装

预编译版本可直接运行于支持 DirectX 12 的 Windows 11 x64（22H2–25H2），无需安装 Rust 或 Visual Studio：

- **Windows 安装程序（推荐）**：[NanoDock-x64-Setup.exe](https://github.com/DimoADE/NanoDock/releases/latest/download/NanoDock-x64-Setup.exe)
  支持中英双语安装向导、免管理员每用户安装、开始菜单与桌面快捷方式、可选开机自启及系统标准卸载。
- **绿色便携压缩包**：[NanoDock-x64-portable.zip](https://github.com/DimoADE/NanoDock/releases/latest/download/NanoDock-x64-portable.zip)
  解压至任意目录即可运行 `NanoDock.exe`（同目录附带 `tray_tap.dll`、`README`、`CHANGELOG.md` 与 `LICENSE`）。
- **历史版本与更新日志**：[GitHub Releases](https://github.com/DimoADE/NanoDock/releases) | [CHANGELOG.md](CHANGELOG.md)
  浏览历史标签版本（`NanoDock-vX.Y.Z-x64-*`），并通过 `SHA256SUMS.txt` 校验文件完整性。
- **内置自动更新与更新提醒**：NanoDock 启动后自动在后台检查 GitHub Releases 的 `latest.json` 更新清单，发现新版本时弹出原生液态玻璃更新提醒横幅；也可在 **设置 → 关于与帮助 → 软件更新** 中手动检查、跳过版本，或一键下载并通过 **SHA-256 完整性校验** 后自动静默升级重启（同时支持安装版与绿色便携版）。推送 `v*` 标签即可由 GitHub Actions CI/CD 自动完成测试、打包、生成 `latest.json` 与发布。

### 快速安全体验提示

- **保留原生任务栏并排试用**：从开始菜单运行 **NanoDock (保留原任务栏安全模式)**，或执行 `NanoDock.exe --keep-taskbar`。
- **随时一键还原退出**：任意时刻按下 `Ctrl + Alt + Shift + Q`，立即恢复 Windows 原生任务栏、桌面图标、AppBar 工作区与通知状态并安全退出。
- **SmartScreen 提示**：开源版本未购买商业代码签名证书，首次运行若提示“Windows 已保护你的电脑”，选择 **更多信息** -> **仍要运行** 即可。

---

## 环境要求与从源码构建

### 环境要求

- **操作系统**：Windows 11 x64（22H2–25H2），支持 DirectX 12 的显卡
- **编译环境**：
  - Rust stable 工具链（Edition 2024，Rust 1.85+）
  - Visual Studio Build Tools（勾选 **使用 C++ 的桌面开发** / MSVC）与 Windows 11 SDK
  - 支持子模块的 Git

### 编译步骤

克隆仓库（包含子模块）：

```powershell
git clone --recursive https://github.com/DimoADE/NanoDock.git
cd NanoDock\rune-mac-shell
```

若此前克隆未加 `--recursive`：

```powershell
git submodule update --init --recursive
```

编译 Release 主程序（自动编译并内嵌 `tray_tap.dll`）：

```powershell
cargo build --release -p shell-app
```

构建产物位置：

- `rune-mac-shell\target\release\shell-app.exe`

启动交互式组件与光学实验室工作台：

```powershell
cargo run --release -p macos-kit-studio
```

> **DLL 加载安全说明**：为防止 DLL 搜索顺序劫持，`shell-app.exe` 仅优先加载同级目录的 `tray_tap.dll`；若不存在，则自动释放内嵌 DLL 至 `%LOCALAPPDATA%\rune-mac-shell\bin\`（绝不搜索 CWD、`%TEMP%` 或 `PATH`）。传入 `--no-tray-tap` 可完全不释放、不加载任何 DLL。

---

## 命令行参数与全局快捷键

```text
NanoDock [OPTIONS]
```

| 参数 | 说明 |
|---|---|
| `--keep-taskbar` | 保留原生 Windows 任务栏（安全并排试用模式） |
| `--no-appbar` | 不注册顶部 AppBar，不修改主屏工作区 |
| `--no-tray-tap` | 禁用只读 `tray_tap.dll`，使用零注入托盘管线 |
| `--no-wpn-takeover` | 禁用 WPN 通知接管并清理残留抑制标记 |
| `--hide-desktop-icons` | 运行期间隐藏桌面图标（`SysListView32`） |
| `--launcher-hotkey <SPEC>` | 自定义 Spotlight 全局快捷键（默认 `Alt+Space`） |
| `--lang <zh\|en>` | 设置界面语言（写入 `%APPDATA%\rune-mac-shell\settings.json`） |
| `--list-tray` | 输出只读托盘诊断信息（不隐藏任务栏或修改工作区） |
| `--debug-log` | 启用详细 `INFO` 日志并写入 `%TEMP%\rune-mac-shell.log` |
| `--startup-metrics` | 输出冷启动各阶段耗时指标 |
| `--benchmark-startup[=MS]` | 执行受控启动性能基准测试并退出 |
| `-V`, `--version` | 显示版本信息 |
| `-h`, `--help` | 显示命令行帮助 |

**全局快捷键**：

- `Alt + Space`（默认）：打开或关闭 Spotlight 搜索
- `Ctrl + Alt + Shift + Q`：紧急恢复 Windows 原生任务栏、桌面图标与通知状态并安全退出

---

## 安全机制与数据路径

- **无损桌面集成**：`ExplorerGuard` 从不结束 `explorer.exe`，也不修改 `Winlogon` 注册表键。正常退出、`Ctrl + Alt + Shift + Q` 或异常恢复保护都会自动还原任务栏和系统通知状态。
- **关于 `tray_tap.dll`**：`tray_tap.dll` 仅在 `Shell_TrayWnd` 线程内执行单线程、严格只读的 `WH_GETMESSAGE` 与 `SetWindowSubclass` 监听，不阻塞 Explorer。如安全软件对跨进程钩子存在启发式误报，可使用 `--no-tray-tap` 启动 100% 零 DLL 模式。
- **本地配置与存储路径**：
  - 持久化配置与布局：`%APPDATA%\rune-mac-shell\`（`settings.json`、`motion_config.json`、`launchpad_layout.json`、`tray_layout.json`、`notifications_dismissed.json`、`wpn_suppress.json`）
  - 二进制图标缓存与内嵌 DLL 缓存：`%LOCALAPPDATA%\rune-mac-shell\icon_cache\` 与 `%LOCALAPPDATA%\rune-mac-shell\bin\`
  - 诊断日志：`%TEMP%\rune-mac-shell.log`（需开启 `--debug-log`）及 `%TEMP%\rune-mac-shell-freeze.log`

---

## 致谢与许可证

- **上游项目引用 — [WindowsEx](https://github.com/GrenAnHao/WindowsEx)**：本项目最初基于 [GrenAnHao/WindowsEx](https://github.com/GrenAnHao/WindowsEx)（MIT 协议）进行开发与演进。在经历大量独立架构重构、Liquid Glass 体验打磨以及完整内置 Nano 效率生态套件（`NanoFiles`、`NanoSearch`、`NanoMonitor`、`NanoShot`、`NanoArchive`、`NanoAppManager`）扩展后，现作为独立开源项目维护。`WindowsEx` 的原始版权与 MIT 许可声明已完整保留于 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 中，特此致谢。
- **UI 与图形渲染引擎**：基于 [Rune](https://github.com/anomalyco/rune)（`anomalyco/rune`，MIT 协议）构建。
- **第三方开源声明**：更多引用与致谢清单见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

本项目基于 **[GNU General Public License v3.0（GPL-3.0）](LICENSE)** 开源。任何对本项目的分发或衍生修改版本均须同样遵循 GPL-3.0 协议并公开源代码，禁止闭源套壳分发。

NanoDock 为独立开源项目，与 Apple Inc. 或 Microsoft Corporation 无任何关联、授权或背书关系。"macOS"、"Liquid Glass" 与 "Windows" 均属于各自权利人的注册商标。
