# 更新日志 / Changelog

All notable changes to **NanoDock (`rune-mac-shell`)** are documented in this file.

---

## [v0.2.4-1-vostin] - 2026-12-20

Unofficial modified version of DimoADE/NanoDock v0.2.4 (NanoDock-vostin), GPL-3.0. See the top of README.md for the list of changes and known limitations.

- Top bar, tray cards and panels use Liquid Glass that follows the background brightness; tray cards expand from their button.
- Public name changed to NanoDock-vostin; internal identifiers are unchanged.
- Update checks are disabled; the manual check only shows an explanation.

---
## [v0.2.4] - 2026-12-20

# NanoDock v0.2.4 发布公告

## 重点修复与体验优化

- **彻底根治 `Win` 键开始菜单接管与 `Win+E` 修饰键卡死 / 吞键问题**：
  - 重构低级键盘钩子（`WH_KEYBOARD_LL`）状态机为零合成 `Win DOWN` 架构，并通过原子化释放序列屏蔽原生开始菜单激活，彻底解决打开 Nano 开始菜单后再次按 `Win` 键弹出原生菜单、偶发普通按键被识别为 `Win` 组合热键以及关闭 NanoFiles 瞬间按 `Win+E` 被吞键的问题。
- **修复内置更新器 HTTPS TLS 配置与自动更新崩溃问题**：
  - 显式配置内置更新器使用 Windows `native-tls`（Schannel）并强制 HTTPS，彻底解决 `nanodock-updater` 后台检查更新触发 `Rustls ... feature is not enabled` panic 导致原生任务栏回弹的问题。
- **NanoFiles 重命名、预览与交互体验优化**：
  - 修复按 `F2` 行内重命名及重命名弹窗时按 `Esc` 无法退出、点击外部空白无法退出的问题（列表/网格/分栏视图统一支持，文件重命名默认仅选中主干名）。
  - 新增文件行内快速预览、完善分栏视图与多窗口激活聚焦行为，并优化系统工具与 Windows 设置搜索索引。
- **系统通知归属、安全中心真实图标与 Dock 右键菜单升级**：
  - 蓝牙连接、可移动磁盘插入等系统告警在通知中心中的通知方名称改为「系统通知」（多语言本地化），不再显示为「NanoDock」。
  - Windows 安全中心通知改为提取系统真实盾牌图标（兼容 Win11 现代版 `Microsoft.SecHealthUI` 与传统安全中心组件），不再回退为单字母 `S`。
  - Dock 右键菜单新增「重启 NanoDock」与「退出 NanoDock」选项，并将 Dock 右键菜单单独升级为毛玻璃材质（不影响 Dock 本体、控制中心、通知中心或其他组件的液态玻璃材质）。
- **启动台、台前调度、托盘菜单与 NanoShot 综合打磨**：
  - 悬浮开始菜单新增内置搜索视图与导航，优化经典启动台与应用发现去重；改进多屏 Dock 合成、台前调度窗口过滤与托盘弹窗对齐，增强 NanoShot 历史记录浏览交互。

## 下载与校验

- **Windows 安装版（推荐）**：`NanoDock-v0.2.4-x64-Setup.exe`
- **绿色便携版**：`NanoDock-v0.2.4-x64-portable.zip`
- **完整性校验**：`SHA256SUMS.txt` / `latest.json`

---

# NanoDock v0.2.4 Release Notes

## Key Fixes & Improvements

- **Eliminated `Win`-Key Start Menu Leakage, `Win+E` Dropped Hotkeys & Stuck `Win` Modifiers**:
  - Refactored the low-level keyboard hook (`WH_KEYBOARD_LL`) state machine to a zero-synthetic-`Win`-DOWN architecture with atomic mask release, permanently fixing native Start Menu popups on second `Win` press, dropped `Win+E` hotkeys immediately after closing NanoFiles, and stuck `Win` modifier keys turning ordinary keystrokes into shortcuts.
- **Fixed Built-In Updater HTTPS TLS Panic**:
  - Explicitly configured `ureq` to use Windows `native-tls` (Schannel) with HTTPS-only enforcement so background update checks in `nanodock-updater` never panic with `Rustls ... feature is not enabled` or trigger emergency native taskbar restoration.
- **NanoFiles Rename, Preview & Interaction Fixes**:
  - Fixed `F2` inline rename and rename modal dialogs ignoring `Esc` and outside blank-area clicks across List, Grid, and Columns views, with filename stem pre-selection.
  - Added inline file preview, refined Columns view and window activation focus, and expanded Windows Settings & system tools search indexing.
- **Notification Center Polish & Frosted Dock Context Menu**:
  - Changed system device alerts (Bluetooth connections, removable disk insertions) to report as localized "System Notification" (`系统通知`) instead of "NanoDock".
  - Extracted the real Windows Security shield icon for security notifications (supporting both modern Win11 `Microsoft.SecHealthUI` and legacy Security Health executables) instead of falling back to `"S"`.
  - Added "Restart NanoDock" and "Quit NanoDock" items to the Dock right-click menu and switched only Dock context menus to Frosted Glass without altering any other component's material.
- **Launcher, Stage Manager, Tray & NanoShot Refinements**:
  - Added integrated search view and navigation in the Floating Start Menu, refined app discovery and Classic Launchpad behavior, improved multi-monitor Dock compositing, Stage Manager window filtering, Electron/CEF tray menu alignment, and NanoShot history interactions.

## Artifacts

- **Windows Installer (Recommended)**: `NanoDock-v0.2.4-x64-Setup.exe`
- **Portable Archive**: `NanoDock-v0.2.4-x64-portable.zip`
- **Checksums & Update Manifest**: `SHA256SUMS.txt`, `latest.json`

---

## [v0.2.3] - 2026-12-19

# NanoDock v0.2.3 发布公告

## 重点修复与体验优化

- **彻底修复全屏应用与全屏游戏边缘误触弹出回桌面问题**：
  - 在全屏应用或全屏游戏运行时（涵盖独占全屏 `QUNS_RUNNING_D3D_FULL_SCREEN`、全屏/视频状态 `QUNS_BUSY` 及无边框全屏），全面屏蔽鼠标移至屏幕顶部/底部/侧边边缘自动唤出托盘、Dock、跨屏 Dock 召唤与底部 Home Indicator，避免拉起 `HWND_TOPMOST` 覆层导致游戏被迫退出全屏或切回桌面。
  - 修复热角检测在沉浸全屏模式下未同步抑制的问题，防止全屏游戏时误触屏幕角落（如“显示桌面”热角）直接跳转回桌面。
  - 修复托盘设置为“始终显示”时进入全屏未自动隐藏顶部托盘的问题；非全屏最大化窗口下的顶部/底部边缘唤出以及通过快捷键主动打开的菜单仍保持正常可用。
- **修复自动更新与覆盖安装期间的进程交接问题**：
  - 修复内置更新器启动安装程序后未真正触发退出（误调 `fast_exit` 钩子注册而非 `quit_shell`）的问题，现在更新前会立即优雅退出并恢复原生任务栏，避免旧进程滞留导致安装中途被迫关闭后又重新拉起。
  - 延迟 `Local\RuneMacShellReplaceEvent` 释放至 `ExplorerGuard` 卸载与原生任务栏/桌面恢复完全结束后，并延长覆盖安装脚本（`NanoDock.iss`）与新实例替换启动等待上限（8 秒 / 3 秒），彻底消除新旧实例交接竞态。
  - 增强 Release 模式异常退出与 panic 日志记录，发生异常退出、收到 `WM_CLOSE` 或实例替换信号时自动记录诊断信息至 `%TEMP%\rune-mac-shell.log`，便于快速定位问题。
- **悬浮开始菜单与系统接管打磨**：
  - 悬浮开始菜单底栏支持展示当前 Windows 用户的真实账户头像，并新增外部点击自动关闭守卫与焦点失焦稳定处理。
  - 延后 `SessionEnd` 恢复逻辑并补齐启动同步，修复重启后原生任务栏偶发回弹、`Win+E` 接管与默认文件管理器未自动生效的问题。
  - 加固 `Win` 键低级钩子修饰键防卡死与脱钩派发逻辑，修复触发快捷键乱码及底部 Dock 靠近无法唤出的问题。
- **性能、内存与界面交互全面修复**：
  - **NanoSearch 零拷贝索引共享**：将索引快照改为 `Arc<RwLock<VolumeIndex>>` 共享，彻底消除多份全量索引拷贝导致的 800–900 MB 内存飙升与 `nanosearch-coordinator` 满载 CPU 问题。
  - **NanoMonitor 进程树视图优化**：树状视图改为默认展开并支持折叠后显示隐藏子进程数量、搜索自动展开祖先链路、PID 复用成环兜底，以及硬件子页自动使用平铺榜单，彻底解决进程只显示少数几行的问题。
  - **控制中心与通知中心零闪烁与二次点击关闭**：延迟 `CenterMist` 显现至第 0 帧解遮蔽同帧，消除打开瞬间暗雾闪烁与同尺寸异步刷新抖动；同步钩子线程防重开时间戳并直接对齐 `PopoverController` 实际打开状态，确保再次点击控制中心/通知中心可靠关闭。
  - **左上角菜单文案修正**：将菜单与 Spotlight 内置命令中的「退出 Rune Shell」统一修正为「退出 NanoDock」。

## 下载与校验

- **Windows 安装版（推荐）**：`NanoDock-v0.2.3-x64-Setup.exe`
- **绿色便携版**：`NanoDock-v0.2.3-x64-portable.zip`
- **完整性校验**：`SHA256SUMS.txt` / `latest.json`

---

# NanoDock v0.2.3 Release Notes

## Key Fixes & Improvements

- **Prevented Fullscreen Apps & Games from Ejecting to Desktop on Edge Hover**:
  - Suppressed mouse-edge reveal of the MenuBar, Dock, cross-monitor Dock summon, and bottom Home Indicator across all fullscreen monitors and immersive states (including `QUNS_RUNNING_D3D_FULL_SCREEN`, `QUNS_BUSY`, and borderless fullscreen), preventing `HWND_TOPMOST` overlay popups from kicking exclusive or flip-model fullscreen games back to the desktop.
  - Synchronized Hot Corner suppression with immersive fullscreen detection so corner gestures (such as Show Desktop) cannot accidentally minimize or interrupt fullscreen gameplay.
  - Fixed MenuBar failing to hide during fullscreen when MenuBar visibility is set to Always Show, while preserving normal edge-peek over non-fullscreen maximized windows and explicit keyboard shortcut triggers.
- **Hardened In-App Updater & Upgrade Process Handoff**:
  - Fixed a bug in the built-in updater where `rune::fast_exit(...)` only registered the exit hook instead of quitting the running shell (`rt.quit_shell()`), which could leave the previous instance alive until interrupted mid-upgrade.
  - Deferred releasing `Local\RuneMacShellReplaceEvent` until `ExplorerGuard` teardown and emergency taskbar/workarea restoration complete, and extended graceful shutdown timeouts in `NanoDock.iss` (3s → 8s) and replacement startup (1.5s → 3s) to eliminate instance handoff races.
  - Added release-mode diagnostic `WARN` logging to `%TEMP%\rune-mac-shell.log` for panics, unexpected `WM_CLOSE`, runtime errors, and instance replacement exits.
- **Floating Start Menu & Shell Takeover Polish**:
  - Added real Windows user account avatar loading in the Floating Start Menu footer, along with an outside-click dismiss guard and hardened focus-loss dismissal.
  - Deferred `SessionEnd` emergency restore and synchronized startup takeover states so native taskbar hiding, `Win+E` interception, and default file manager registration take effect automatically on launch.
  - Hardened the `Win`-key low-level hook against stuck modifiers via off-hook dispatch and fixed bottom Dock hover-summon reliability.
- **Performance, Memory & UI Interaction Fixes**:
  - **NanoSearch Zero-Copy Index Sharing**: Replaced full index clones with shared `Arc<RwLock<VolumeIndex>>`, eliminating the 800–900 MB memory spike and `nanosearch-coordinator` CPU storm.
  - **NanoMonitor Process Tree Overhaul**: Expanded tree view by default with collapsed descendant counts, search ancestor auto-expansion, PID-reuse cycle fallback, and flat tables on hardware tabs so all live processes remain visible.
  - **Zero-Flash & Reliable Re-Click Close for Control Center & Notification Center**: Deferred `CenterMist` reveal to Frame 0 uncloak, skipped redundant same-size backdrop re-syncs, synchronized hook-thread reopen guards, and reconciled MenuBar clicks against `PopoverController` live state.
  - **Branding Consistency**: Updated the top-left menu and Spotlight quit item from "Quit Rune Shell" to "Quit NanoDock".

## Artifacts

- **Windows Installer (Recommended)**: `NanoDock-v0.2.3-x64-Setup.exe`
- **Portable Archive**: `NanoDock-v0.2.3-x64-portable.zip`
- **Checksums & Update Manifest**: `SHA256SUMS.txt`, `latest.json`

---

## [v0.2.2] - 2026-12-19

# NanoDock v0.2.2 发布公告

## 亮点更新

- **全新轻量化首次引导与内置更新器**：重构首次启动欢迎向导为纯矢量界面，引导阶段启用 NanoFiles 时将自动开启 `Win+E` 与快捷入口接管；内置应用内自动检查更新与 SHA-256 校验分发流程。
- **小组件创意工坊（Widget Workshop）**：支持在桌面小组件库中一键创建本地 `.rn` DIY 小组件、热重载实时调试与社区作品安全导入，同时完善安全弹出外接设备与 NanoFiles 文件管理体验。
- **全屏启动台液态玻璃与交互重塑**：
  - 分组展开全面升级为项目真实的液态玻璃材质，支持从原位丝滑展开至启动台中心并自动淡出背景图标，点击任意空白处（含分组图标间隙）即优雅回缩。
  - 分组网格升级为动态 `n×m` 布局（每行上限同步启动台列数设置，最多展示 4 行，超出可平滑向下滚动）。
  - 为启动台打开与关闭补齐快速过渡动画，移除应用图标右上角多余的蓝色标记，右键卸载直接联动 NanoAppManager，不再跳转系统设置。

## 重点修复与体验优化

- **托盘控制中心与通知中心支持再次点击关闭**：修复主屏触发区坐标迁移缺失、时钟缺少捕获区域及外部点击守卫竞态问题；现在再次点击托盘中的控制中心或通知中心图标（含屏幕最顶部边缘）可直接关闭，通过快捷键或触发角打开后也可流畅点击关闭。
- **应用发现、图标去重与通知角标修复**：统一 Dock 与启动台的应用扫描、图标提取与去重策略，解决 Finder/Explorer 及部分应用图标重复、启动台部分应用点击无法打开、Dock 应用通知角标丢失以及窗口最小化/关闭导致桌面图标闪刷等问题。
- **台前调度（Stage Manager）与系统接管稳定性提升**：
  - 消除台前调度切窗与从 Dock 启动新应用时的闪黑与卡顿，后台窗口自然退回侧栏、目标窗口顺滑呈现。
  - 修复部分环境下 Windows 原生任务栏未能持续自动隐藏的问题，新增借用结束回扫与稳态看门狗守护。
  - 重构 `Win` 键延迟按下拦截状态机与 NanoFiles `Win+E` / 外部打开接管机制，大幅提升单按 `Win` 键接管稳定性，不再与原生开始菜单或资源管理器交替冲突。
- **性能与安装包体积优化**：
  - 全工作区渲染、捕获与后台服务深度减负：共享 D3D11 与光学设备缓存、WGC 脏区捕获、空闲显存与窗口缓存回收，以及 NanoSearch / NanoArchive / NanoFiles 引擎热路径提速。
  - 清理旧版冗余引导预览资源，显著缩减安装程序与绿色便携包体积。

## 下载与校验

- **Windows 安装版（推荐）**：`NanoDock-v0.2.2-x64-Setup.exe`
- **绿色便携版**：`NanoDock-v0.2.2-x64-portable.zip`
- **完整性校验**：`SHA256SUMS.txt` / `latest.json`

---

# NanoDock v0.2.2 Release Notes

## Highlights

- **Streamlined First-Run Onboarding & Built-In Updater**: Rebuilt the onboarding experience with crisp vector visuals and automatic `Win+E` / radial NanoFiles takeover when enabled during setup, alongside an in-app updater verified by SHA-256 manifests.
- **Widget Workshop & Productivity Suite Polish**: Create, live hot-reload, and safely import `.rn` DIY desktop widgets directly from the Widget Gallery, paired with improved external drive Safe Eject and NanoFiles desktop integration.
- **Liquid Glass Fullscreen Launchpad Overhaul**:
  - Expanded folders now render with real Liquid Glass material, smoothly animating from their grid position to the center while dimming background icons, and collapsing cleanly when clicking any empty space (including gaps between folder icons).
  - Replaced the fixed 3×3 folder layout with a responsive `n×m` grid matching your Launchpad column setting (up to 4 visible rows with smooth vertical scrolling for larger groups).
  - Added fast open/close transitions, removed the extraneous blue corner badge on app icons, and routed Launchpad right-click uninstall directly through NanoAppManager instead of Windows Settings.

## Key Fixes & Improvements

- **Re-Click to Close Control Center & Notification Center**: Fixed trigger-rect migration on the primary monitor, missing Clock capture regions, and outside-click dismiss races. Clicking Control Center or Notification Center again—even along the very top screen edge—now toggles the panel closed cleanly, including panels opened via shortcuts or Hot Corners.
- **App Discovery, Icon Deduplication & Dock Badges**: Unified app scanning and icon resolution across Dock and Launchpad to eliminate duplicate Finder/Explorer and app icons, fix unlaunchable Launchpad entries, restore missing Dock notification badges, and prevent desktop icon flicker when minimizing or closing windows.
- **Stage Manager & Windows Shell Takeover Hardening**:
  - Eliminated black-frame flashes and stutter when switching windows in Stage Manager or launching another app from the Dock.
  - Strengthened native Windows taskbar auto-hide protection with post-borrow reconciliation and a steady-state watchdog.
  - Reworked solo `Win`-key interception with deferred key-down handling and strengthened NanoFiles `Win+E` / folder takeover for rock-solid reliability without fighting the native Start Menu or File Explorer.
- **Performance & Slimmer Packages**:
  - Delivered broad CPU, GPU, and memory optimizations across the workspace: shared D3D11/optical device caches, dirty-rect WGC capture, idle swapchain/cache reclamation, and faster search/archive/files engines.
  - Removed legacy bundled onboarding preview images to significantly reduce both installer and portable archive sizes.

## Artifacts

- **Windows Installer (Recommended)**: `NanoDock-v0.2.2-x64-Setup.exe`
- **Portable Archive**: `NanoDock-v0.2.2-x64-portable.zip`
- **Checksums & Update Manifest**: `SHA256SUMS.txt`, `latest.json`

---

## [v0.1.6] - 2026-12-12

### 全 10 Crate 系统底层与内存安全加固 / Workspace-Wide Memory & Win32 Safety Hardening

- **异步管道与注入卸载零悬垂防护（`shell-win32` + `tray-tap-dll`）**：
  - `pipe_io` 引入 `OverlappedIoGuard` RAII 守卫，覆盖所有提前返回与栈展开路径的 `CancelIoEx` + `GetOverlappedResult`（含 `ERROR_IO_INCOMPLETE` 排空），杜绝栈上 `OVERLAPPED` 生命周期结束后的异步内核写入隐患。
  - `tray-tap-dll` 重排自卸载静默屏障：先等待 `in_flight_callbacks() == 0`，再校验同步 `SendMessageTimeoutW(WM_NULL)` 返回值，随后经 `PostThreadMessageW` 排空 `WH_GETMESSAGE` 钩子栈帧并二次复核后才安全卸载；跨进程共享内存全面移除 `&[u8]` 切片别名，切换为原子指针 + Seqlock 快照读取并按 `host_pid` 缓存只读映射视图。
- **Win32 子类化、FFI 异常边界与跨安全桌面状态自愈（`shell-compositor` + `shell-win32` + `shell-app`）**：
  - 全部 `SUBCLASSPROC` 持有栈帧级 `Arc` 保活并记录 `owner_tid` 实现跨线程安全解绑；所有 `extern "system"` Win32 回调（含 Stage Manager 双 `WndProc`、低级键盘钩子与 `WinEventProc`）统一补齐 `catch_unwind`（保持 `WinEventProc` 首行快速过滤红线），并将 `WM_NCCREATE` 规范委托给 `DefWindowProcW`。
  - 修复 `Win+L` 锁屏或 UAC 安全桌面切换吞掉 `VK_LWIN` 抬起事件后误拦截普通 `'X'` 键的粘滞问题；统一 32 位 `HWND` 无符号零扩展（`u32 as usize as isize`）消除高位句柄符号扩展失配；修复 Genie 神奇灯 `GENIE_HLSL` 预乘 Alpha 丢失与无句柄过滤 `PeekMessageW` 误吞消息问题。
- **小组件沙盒防爆与 IR 边界消毒（`shell-widget-ir` + `shell-widgets` + `shell-ui`）**：
  - 新增 `WidgetTree::sanitize` / `WidgetBackground::sanitize` 与 `MAX_WIDGET_*` 常量，在 IR 解码与图表渲染双端递归清洗全 17 种节点的 `NaN` / `±Infinity` 非有限浮点数并约束数值区间；`ir_decode` 引入全局 `512` 节点递减预算与 `Ref<Object>` 零拷贝借用，彻底拦截共享引用构造的 `$2^{24}$` 指数级 DAG 内存炸弹；函数探测升级为 `Vm::lookup_function` 精确符号查询，并将宿主日志动态路由至每实例独立槽位以安全共享编译缓存。

### 光学材质与设计组件美学精修 / Liquid Glass Optical & `macos-kit` Polish

- **液态透镜折射与无障碍开关精调（`macos-optical` + `macos-kit`）**：
  - 重构 `MagnifyLens`（按压态开关液态水滴透镜）边缘折射与内壁混合算法，彻底消除亮/暗色下的白环、黑洞伪影与电光青霓虹噪边；在 Windows「降低透明度（Reduce Transparency）」模式下收敛按压白块至滑轨内部并强化开/关轨道辨识度。
  - 修复 `MacSegmentedControl` 首帧高亮胶囊定位漂移；优化亮/暗色浮层背景透色平衡与低色度暗部抖动噪点；精修 `MacTooltip`、`MacMenuItem`、`MacPopover` 及无框斑马纹表格的 HIG 留白与图标统一性，并为毛玻璃合成通道接入局部 Scissor 裁剪降低 GPU 填充开销。

### 桌面 Shell 全场景三态视觉与交互升级 / Shell Three-State Visual & UX Refinement

- **实机全表面亮/暗主题与降低透明度实时联动（`shell-app` + `shell-ui`）**：
  - 启动及系统个性化变更时自动将亮/暗主题、`MotionConfig`、`Reduce Motion` 与 `Reduce Transparency` 实时扇出至主/副屏全部 `MenuBar`、`Dock`、`Popover`、`Spotlight`、`AppsLauncher` 与 `VolumeHud`，并在切换「降低透明度」时即时隐藏或恢复已打开浮层的 DComp 宿主模糊。
- **MenuBar、Dock、控制中心与菜单排版打磨（`shell-ui`）**：
  - **MenuBar**：底部分割线改为绝对定位，恢复内容区完整 `28 DIP` 垂直对称居中；全栏胶囊统一为 `22 DIP` 高度与同心 `5 DIP` 圆角（上下各留 `3 DIP` 呼吸边），应用名升级为 `700` 粗体并补齐 `1px` 护眼微阴影，彩色托盘图标补齐连续圆角裁剪。
  - **Dock 与 Tooltip**：修复亮色模式下分隔竖线隐形问题（改用 `LinearBurn` 深色细线），恢复暗色鱼眼 Tooltip 半透明磨砂质感、高光微边与柔顺淡出，并引入 $C^1$ 双曲正切边界柔化消除首尾边缘跳变。
  - **控制中心与下拉菜单**：控制中心左列五枚圆形印章锁齐 `X = 24 DIP` 轴线，亮度与音量升级为首尾 `244 DIP` 完全对齐的纯白填充滑轨，修复亮色模式遥测竖分割线反色并收敛底栏至紧凑 `34 DIP`；下拉菜单 `Win+I` 等组合快捷键改为紧凑自然字宽右对齐，无勾选项菜单自动折叠左侧空白勾选槽，移除「退出 Rune Shell」常驻刺眼红色警示态；无头 `--snap` 弹窗画布支持按场景内容（如级联二级子菜单与小组件画廊）动态扩容零裁切。
- **桌面小组件与 Stage Manager 3D 细节精修**：
  - 提升暗色桌面小组件玻璃底板对比度（达标 $\ge 4.62:1$），收缩模拟时钟数字圈半径避免 `"10"`/`"11"` 压撞刻度，修复 `ICON_CHECK_CIRCLE` 镂空勾号与等宽数字 `tnum` 排版；优化 `stocks_crypto`、`photos_memories`、`batteries_devices`、`weather_air`、`reminders_tasks` 内置脚本文案、夜间配色与空状态引导；Stage Manager 3D 卡片着色器（WGSL + HLSL）同步补齐亮色微轮廓线与降低透明度高对比实底描边。

### 多屏桌面小组件、交互竞态修复与空闲低功耗治理 / Multi-Monitor Widgets & Idle Power Optimization

- **多显示器桌面小组件与台前调度演进**：支持跨多显示器独立桌面小组件表面、跨屏弹窗路由与智能叠放（`multi_monitor_host`、`monitor_surfaces`、`popover_routing`、`smart_stack`），并拆分重构 Stage Manager 飞行发射与侧栏输入处理模块。
- **空闲 0Hz 休眠与热路径减负**：移除全屏应用运行时的 `50Hz` 空闲轮询与无鼠标移动时的 `180ms` 沉浸式探测；移除 `widget-worker` 无脏 KV 时的 `250ms` 唤醒上限使其真正进入 `0Hz` 休眠，支持按变更脚本路径精准热重载与隐藏实例延迟编译；托盘悬停探测前置 `35ms` 首行节流与 `2s` TTL 缓存；低级键盘钩子回调解耦至独立工作线程并将空闲等待放宽至 `120ms`。
- **高频 UI 与网络鲁棒性优化**：`AppsLauncher` 实现按可视行窗口的真视口虚拟化与预缓存检索串；`PopoverState::photo_cache` 增加 16 项上限 LRU 淘汰并在关闭时自动释放纹素内存；菜单确认闪烁期切页自动提交挂起动作；`SwrNetService` 升级为双阻塞工作线程、隔离网络失败状态（不再将空响应缓存为 `"fresh"`）并唤醒全部并发等待实例；天气自动定位与城市搜索补齐 `AtomicU64` 代数守卫。

### 发布产物 / Release Artifacts

- GitHub Releases 提供 Windows 安装程序 `NanoDock-v0.1.6-x64-Setup.exe`（及固定链接 `NanoDock-x64-Setup.exe`）、绿色便携压缩包 `NanoDock-v0.1.6-x64-portable.zip`（及固定链接 `NanoDock-x64-portable.zip`）与校验文件 `SHA256SUMS.txt`。

---

## [v0.1.5] - 2026-12-11

### 新增桌面小组件系统 / Desktop Widgets System (`shell-widget-ir` + `shell-widgets`)

- **沙盒脚本引擎与纯声明式 IR**：
  - 引入独立纯 Rust crate `shell-widget-ir` 与 `shell-widgets`（`#![forbid(unsafe_code)]`，零 `windows*` 依赖），基于 `rune-script 0.14` 沙盒执行用户与内置 `.rn` 小组件脚本（CPU 指令预算上限、内存隔离与持久化 KV 存储）。
- **11 款开箱即用内置小组件**：
  - `时钟与日程 (clock_calendar)`：60 FPS 平滑扫描秒针表盘、公历月历视图与日程提示。
  - `天气与空气 (weather_air)`：22° 晴雨梯度卡片、逐小时预报条，集成 Open-Meteo 实时天气、空气质量与中文/英文城市检索。
  - `电池与外设 (batteries_devices)`：多设备电量环形进度条、充电状态识别与低电量高亮。
  - `待办事项 (reminders_tasks)`：交互式待办清单勾选与本地 KV 持久化。
  - `系统遥测 (system_pulse)`：CPU、内存、磁盘用量卡片与实时折线走势（零 COM `kernel32` 快速采样）。
  - `番茄专注 (focus_pomodoro)`：25:00 计时圆环、开始/暂停/重置控制与休息切换。
  - `桌面媒体与中枢 (desk_hub)`：媒体播放/切歌控制、最近剪切板与快速工作状态卡片。
  - `行情观察 (stocks_crypto)`：实时涨跌幅追踪、价格走势与自选标的配置。
  - `回忆照片 (photos_memories)`：本地照片路径选择器、异步图像解码与相册轮播。
  - `快捷工具 (shortcuts_quick)`：常用系统操作与自定义命令快捷面板。
  - `便签 (notes_quick)`：桌面轻量便签记录与样式切换。
- **桌面空间编排、智能叠放与 4 种外观模式**：
  - GPU 桌面小组件图层（`shell-compositor/src/desktop_widgets.rs`）支持 `180 DIP` 网格自动吸附、碰撞避让重排与多显示工作区适配。
  - **智能叠放（Smart Stack）**：同尺寸小组件拖拽合叠、鼠标滚轮与指示圆点翻页切换、定时智能轮换。
  - **外观自适应**：支持 `自动（随桌面焦点变化）`、`全彩`、`单色融合（Vibrant）`、`通透玻璃（Clear）` 与 `色调染色（Tinted）` 模式，以及深色 / 浅色 / 减弱透明效果（Reduce Transparency）完整无障碍降级。
- **完整管理界面与无头调试工具链**：
  - **小组件库（`780×540`）**：支持分类侧栏、尺寸筛选（推荐 / 小 / 中 / 大 / 通知中心）、卡片预览交互、拖放上桌与 `+` 一键添加。
  - **智能叠放编辑器（`360×440`）**：可视化卡片轮播、上下排序、启用开关、智能轮换开关与移出到桌面。
  - **独立小组件设置（`380×500`）**：城市搜索、相册路径选择、标的自选与个性配置面板。
  - **通知中心附属小组件**：通知中心顶部新增 4 个 `AccRect` 附属小组件（时钟/天气/设备电量/系统遥测），支持一键切换 `息屏单色（AOD）`。
  - 顶部菜单栏新增 `小组件` 下拉菜单；新增 `--widget-dev`（`Ctrl+Shift+D`）实时检查器与 `--widget-audit <inspect|matrix|sim>` 离线巡检 CLI。

### 单文件 EXE 内嵌 `tray_tap.dll` / Single-File Embedded `tray_tap.dll`

- **编译期内嵌分发**：`shell-app/build.rs` 支持在编译期直接将 `tray_tap.dll` 打包进主程序二进制（并支持通过 `RUNE_EMBED_TRAY_TAP_DLL_PATH` 在 CI/本地构建一致复现）。
- **防劫持与内容寻址释放**：运行时优先检查可执行文件同目录是否存在可信 `tray_tap.dll`；若无外部文件，则自动以内容哈希名称原子写入 `%LOCALAPPDATA%\rune-mac-shell\bin\tray_tap-<sha256_16>.dll` 并自动清理过期版本缓存。
- **按需零写入**：传入 `--no-tray-tap` 或运行任何无头 `--snap` / `--desktop` / `--widget-audit` 模式时，全程零磁盘 DLL 释放。

### 全屏截图工具 Z-Order 自动避让 / Fullscreen Screenshot Overlay Yield

- 新增 `shell-win32::screenshot_overlay` 与 `shell-app::screenshot_yield`，实时识别微信、QQ、Snipaste、PixPin、ShareX、Windows 截图工具（Snipping Tool）、FastStone、Flameshot 等全屏截图浮层。
- 截图期间自动、无闪烁退让 MenuBar、Dock、Popover、桌面小组件与台前调度浮层，确保系统截图选区与标注层完整可用，截图结束即刻平滑恢复。

### 台前调度 (Stage Manager) 3D 飞行过渡与隐身重构 / 3D Flight & Cloak Refactor

- 引入可打断、速度保持的 `ActiveFlightController`（`flight_ctrl.rs`），优化窗口切组与缩略卡片的 3D 飞行过渡连贯性。
- 针对不可预热窗口（ULW / UIPI / GPUI）增加 WGC 帧保持能力，消除切换闪烁。
- 重构双路径零闪烁 `cloak.rs` 隐身控制器，并与桌面小组件底层 Z 序建立稳定协同策略。

### 系统托盘与溢出面板可靠性提升 / System Tray & Overflow UIA Reliability

- 增强 `tray/uia/invoke.rs` 对透明 XAML 浮层（`WS_EX_LAYERED` alpha 0）与溢出图标的探测与调用链路，支持已学习标签持久化，解决 Explorer 托管托盘图标（如 Windows Update）偶发点击无效的问题。
- 优化 `tap_rects.rs` 托盘图标坐标追踪与动态变化收敛。

### 渲染引擎升级、遥测优化、无头全桌面录制与架构模块化

- `vendor/rune` 升级至 upstream `becd42fc6`：空闲帧跳过冗余 SwapChain acquire、预编译 DX12 `uber.fs-k6.dxbc` 着色器、无头视频 `--shutter` 支持等。
- 新增零 COM `kernel32` 快速硬件采样（`sample_fast_cpu_memory_battery`）与本地 UTC 偏移/时区城市推导。
- 将 `shell-ui/colors` 与 `shell-ui/i18n` 拆分为模块化结构；打通 Rune `--desktop` 无头虚拟桌面的完整 MenuBar 触发、弹窗重定位、Widget 交互、快照渲染与 60fps MP4 视频录制。
- **发布产物说明**：同步提供单文件 `NanoDock-v0.1.5-win64.exe` / `NanoDock-win64.exe`、完整压缩包 `NanoDock-v0.1.5-win64.zip` 与 `SHA256SUMS.txt`。

---

## [v0.1.4] - 2026-12-10

### 3D 台前调度（Stage Manager）与控制中心交互升级
- **Stage Manager 3D 系统**：
  - 新增 3D 台前调度侧边栏与多种展开模式（默认横向平铺 / 原生微动 / 3D 扇形），提供 Apple / 灵动 / 柔顺三套物理弹簧预设；
  - 实现 1:1 角标聚类分离、单窗抽出与原组回流、物理抬升与半透明轮廓高亮、DirectComposition 合成与 WGC 实时缩略图，以及基于 `WM_INPUT` 的低延迟拖拽协同；
  - 控制中心新增「台前调度」双热区磁贴与二级配置浮窗，并统一为整条卡片悬停高亮（与顶部连接行体验一致）。

### 多语言国际化与 BCP 47 / MUI 标准化
- **繁体中文完整支持**：新增台湾繁体（`zh-TW`）与香港繁体（`zh-HK`）全量界面文案与日期时间格式，控制中心底部升级为 `简 | 台 | 港 | EN` 四段切换器。
- **BCP 47 + RFC 4647 + Windows MUI**：规范 `UiLocale` / `SystemLocale` / `settings.json` / CLI 为标准 BCP 47 标签（`zh-CN`、`zh-TW`、`zh-HK`、`en-US`）并兼容历史短码与地区扩展标签；接入 `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)` 首选语言列表协商；并将分散文案与格式化统一收口至 `shell-ui::i18n`。

### 浮窗预览、动画稳定与架构治理
- **多窗口扇形预览与电池弹窗**：新增 Dock 多窗口扇形浮动预览卡（Window Fan）与菜单栏电池功耗详情弹窗。
- **体验与稳定性修复**：消除 Genie 最小化/还原末端闪烁、优化 Close-to-Tray 应用唤醒与托盘位置同步，并修复副屏退出后残留空白与原生任务栏恢复问题。
- **源码模块化与自动化 Lint**：完成全工作区源码结构拆分，完善 `architecture_lints` 大小预算与架构红线门禁。

### 发版产物
- GitHub Releases 提供 `NanoDock-v0.1.4-win64.zip`、`NanoDock-v0.1.4-win64.exe`、固定链接 `NanoDock-win64.zip` / `NanoDock-win64.exe` 及 `SHA256SUMS.txt`。

---

## [v0.1.3] - 2026-12-07

### 动画曲线与观感优化（Genie Window Minimize / Restore）
- **Apple 原生非对称三次贝塞尔曲线**：
  - 最小化采用 `(0.42, 0.0, 0.84, 0.76)`：前段温和收拢轮廓、后段持续加速精准吸入 Dock。
  - 还原采用 `(0.22, 0.42, 0.30, 1.0)`：从 Dock 快速弹出并柔和减速落位至目标窗口矩形，同时保留运行时即时反向打断的临界阻尼弹簧平滑衔接。
- **消除顶边启停顿挫**：在 `shell-compositor` 中为 Genie 网格顶边引入 `ease_in_launch`，让窗口入坞与弹出过渡更加连贯自然。
- **跨 Crate 曲线一致性守护**：在 `shell-app` 集成测试中增加 `genie_fsm_and_compositor_asymmetric_curves_stay_identical`，保障状态机推演与渲染层时间曲线始终一致且不增加 crate 耦合。

### 全项目帧率与时钟调度优化
- **高分辨率定时器与显示器原生刷新率同步**：
  - 新增 `HighResTimerPeriodGuard`（互斥计数 RAII 保护的 `timeBeginPeriod(1)` / `timeEndPeriod(1)`，仅在动画激活期间提升 Windows 时钟精度至 `1 ms`，空闲归零即刻释放）与基于 `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` 的 `HighResWaitTimer`。
  - 新增多显示器刷新率查询 `query_monitor_refresh_period_s`（覆盖 `60–360 Hz`），消除 Genie 叠加层原本 `15.625 ms` 系统时钟量化与双重休眠卡顿。
- **GPU / Win32 热路径优化**：
  - Genie DXGI 交换链升级为三缓冲（`BufferCount: 3`），复用网格顶点行草稿缓冲消除每帧堆分配，并在 `ensure_overlay_z_order` 前置判断跳过冗余 `SetWindowPos`（同时完整保留 4x MSAA 弯曲边缘抗锯齿质量）。
  - `HostBackdropController` 在纯平移（尺寸与圆角未变化）时跳过 D2D `PathGeometry` / `SetPath` 重建。
- **解锁全 UI 高刷响应（保持静止 `0 fps`）**：
  - 移除菜单/弹出面板（`popover`）、Dock、MenuBar、通知横幅（`toast_banner`）、Home Indicator 弹簧及输入框光标在动画激活阶段对 `60 Hz` / `120 Hz` 的硬编码唤醒上限，统一通过 `Duration::ZERO` 交给 Rune `PollPace` 自动对齐显示器原生刷新率。

### 发版产物命名规范
- GitHub Releases 与本地发布包采用 `NanoDock-*` 命名规则：
  - 便携压缩包：`NanoDock-v0.1.3-win64.zip` 与固定链接 `NanoDock-win64.zip`（压缩包内主程序命名为 `NanoDock.exe`，同目录附带 `tray_tap.dll`、`CHANGELOG.md`、`README` 与 `LICENSE`）
  - 独立单文件：`NanoDock-v0.1.3-win64.exe` 与固定链接 `NanoDock-win64.exe`
  - 校验文件：`SHA256SUMS.txt`
- 更新 `shell-win32` 托盘自过滤判定（`is_self_shell_exe`），兼容源码构建名 `shell-app.exe` 与发版名 `NanoDock.exe` / `NanoDock-*.exe`。

---

## [v0.1.2] - 2026-12-07

- 发布独立单文件可执行程序支持及一键下载/快速安装文档（中/英文 README），补全核心交互能力说明（Genie 最小化、Gaussian Dock、Launchpad、Spotlight、Control Center、`TUN` 抽屉、WPN 分组通知）。

## [v0.1.1] - 2026-12-06

- 初始公开版本发布：基于 Rust、Rune、DirectComposition `HostBackdrop` 与 `wgpu`（DirectX 12）的 Windows 11 macOS Liquid Glass 桌面壳原型、自动化 CI 与 Release 打包流水线。
