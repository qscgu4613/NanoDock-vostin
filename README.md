> **NanoDock-vostin: unofficial modified version**
>
> This is an unofficial modified version of [DimoADE/NanoDock](https://github.com/DimoADE/NanoDock) v0.2.4, modified on 2026-12-20 and distributed under the same GPL-3.0 license. Please do not report problems with this version to the original author. This version has no automatic updates and never contacts the official repository to check for or install updates.
>
> **Redesigned interface**
> - The top bar is now a set of floating glass pills; clicks anywhere else reach the window below. The clock shows seconds.
> - Control Center and the time and notifications, network and battery panels were rebuilt with larger controls; the time panel gained a calendar and weather. The input method panel is unchanged.
> - The left menu was rebuilt as a large menu with common tools and power actions.
> - Tray icons live in an expandable card; single-colour icons follow the text colour.
> - The bar, card and panels use liquid glass with refracting edges; bar and menu text adapts to the brightness behind it.
> - The tray card grows out of its button, light spreads from the pressed button, and large panels use thicker glass.
>
> **Behaviour**
> - With an auto-hiding top bar, the dwell time on the desktop is half of the configured value.
> - Right-clicking the empty bottom edge while the dock is shown offers Task Manager and the Dock settings of NanoDock (labelled "Taskbar settings"); the Applications icon offers the Start button menu.
>
> **Fixes**
> - Right-clicks on dock icons were sometimes lost while the icons were moving or magnified.
> - Context menus of tray icons such as NVIDIA opened in the top-left corner; they now open below the icon.
> - Clicking the Bluetooth tray icon could crash Explorer; it now opens Bluetooth settings directly.
> - The native taskbar flashed briefly when tray icons were clicked.
> - Blur arrived late when the tray card was first opened after idling; failed blur updates are now retried.
>
> **Other**
> - Automatic updates are disabled. The public name is NanoDock-vostin; the settings folder is unchanged.
> - Memory is trimmed only once after startup, so panels open faster, but memory use may be higher over time.
>
> **Official features removed or changed**
> - Control Center no longer offers screenshots, Stage Manager or a custom button layout, and cannot search for or pair new Bluetooth devices; the separate wired adapter page is part of the network page.
> - The time and notifications panel has no widgets and no widget editing, and notifications cannot be collapsed by group.
> - The right-click menu on empty Dock space lost the official switches (downloads stack, icon tiles, restarting NanoDock and others); auto-hide and quit remain under All Tools in the left menu.
> - Power options, Disk Management, Event Viewer and Computer Management moved from the left menu to the right-click menu of the Applications icon.
> - The language entry was removed from the menus; it is still available in the settings.
> - The top bar has a fixed height, so the height setting has no effect; the clock always shows seconds.
>
> **Known limitations**
>
> - Used only on one Windows 11 computer with a single monitor; multiple monitors are untested.
> - The program is not digitally signed.
> - On the first expansion of a tray card after each start, the text behind it is not fully blurred for about 0.1 seconds; the cause is not yet known.
> - Before the merge, the official test suite had about 4518 passing and about 82 failing tests, not checked one by one; the tests were not run again for this version.

<div align="center">

# NanoDock

**A Native macOS Liquid Glass Desktop Shell & All-in-One Productivity Suite for Windows 11**

Built in Rust with [Rune](https://github.com/anomalyco/rune), DirectComposition `HostBackdrop`, and `wgpu` (DirectX 12).

[English](README.md) | [简体中文](README.zh-CN.md)

[![Platform](https://img.shields.io/badge/Windows%2011-22H2--25H2%20(x64)-0078D4?style=flat-square&logo=windows11&logoColor=white)](#requirements)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024%20(1.85%2B)-DEA584?style=flat-square&logo=rust&logoColor=black)](#building-from-source)
[![Renderer](https://img.shields.io/badge/Graphics-DirectComposition%20%2B%20DX12-0A84FF?style=flat-square)](#liquid-glass-optical-material-engine)
[![License](https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square)](LICENSE)

<br />

<img src="src/images/all.png" alt="NanoDock Desktop Suite Overview" width="100%" />

*Full desktop showcase: Liquid Glass MenuBar & System Tray, Desktop Widgets, Floating Dock, NanoAppManager, NanoFiles, NanoMonitor, and NanoArchive running natively on Windows 11.*

</div>

---

## Table of Contents

- [Highlights](#highlights)
- [Liquid Glass Desktop Shell](#liquid-glass-desktop-shell)
  - [1. Liquid Glass Optical Material Engine](#1-liquid-glass-optical-material-engine)
  - [2. Floating Dock, Top MenuBar & Live System Tray](#2-floating-dock-top-menubar--live-system-tray)
  - [3. Bento Control Center & WPN Notification Center](#3-bento-control-center--wpn-notification-center)
  - [4. Fullscreen & Floating Launchpad](#4-fullscreen--floating-launchpad)
  - [5. Spotlight Search, Stage Manager & Sandboxed Desktop Widgets](#5-spotlight-search-stage-manager--sandboxed-desktop-widgets)
- [Integrated Nano Productivity Suite](#integrated-nano-productivity-suite)
  - [6. NanoFiles — Multi-Tab File Manager](#6-nanofiles--multi-tab-file-manager)
  - [7. NanoSearch — Instant Full-Disk File Search](#7-nanosearch--instant-full-disk-file-search)
  - [8. NanoMonitor — Activity Monitor & Resource Governor](#8-nanomonitor--activity-monitor--resource-governor)
  - [9. NanoShot — Precision Screenshot, Annotation & Offline OCR](#9-nanoshot--precision-screenshot-annotation--offline-ocr)
  - [10. NanoArchive — Pure-Rust Modern Archive Manager](#10-nanoarchive--pure-rust-modern-archive-manager)
  - [11. NanoAppManager — App Uninstaller, Cleaner & Privacy Center](#11-nanoappmanager--app-uninstaller-cleaner--privacy-center)
  - [12. Unified Settings Center](#12-unified-settings-center)
- [Workspace Architecture](#workspace-architecture)
- [Download & Installation](#download--installation)
- [Requirements & Building from Source](#requirements--building-from-source)
- [CLI Options & Global Hotkeys](#cli-options--global-hotkeys)
- [Safety, Privacy & Storage Paths](#safety-privacy--storage-paths)
- [Acknowledgements & License](#acknowledgements--license)

---

## Highlights

- **100% Native Rust & Zero WebView**: One unified rendering stack (`Rune` + `wgpu` DX12 + DirectComposition `HostBackdrop`) powers both the shell overlay and every built-in Nano utility—zero Electron, zero dual UI runtimes, and `0 fps` idle sleep.
- **Typed Liquid Glass Optics**: `Clear`, `Regular`, and `Spotlight` glass tiers with specular rims, continuous squircles, single-pass backdrop blur, critically damped spring physics, and full compliance with Windows `Reduce Transparency` and `Reduce Motion`.
- **Non-Destructive Windows Integration**: `ExplorerGuard` never terminates `explorer.exe` and never modifies `Winlogon` registry keys. Press `Ctrl + Alt + Shift + Q` at any moment for instant, clean restoration.
- **Complete Native Productivity Ecosystem**: Seamlessly combines **NanoFiles**, **NanoSearch**, **NanoMonitor**, **NanoShot**, **NanoArchive**, and **NanoAppManager** under one coherent design system and a single Settings Center.

---

## Liquid Glass Desktop Shell

### 1. Liquid Glass Optical Material Engine

NanoDock renders translucent glass surfaces through dedicated optical contracts in `macos-optical` and `macos-kit`:

- **Three Optical Tiers**: `Clear` (top MenuBar and ambient pills), `Regular` (Dock, Bento Control Center, Notification cards, popovers), and `Spotlight` (deep frosted Launchpad and Spotlight backdrop).
- **Hardware-Accelerated Shaders**: Precompiled `WGSL` and `DXBC` shaders for Liquid Glass refraction, progressive blur, conic color wheels, continuous squircle icons, and analytic running-indicator dots.
- **Physically Based Motion**: Critically damped spring curves for every expand, bounce, fan-out, and settle interaction—dropping automatically to `0 fps` when the desktop is idle.
- **Multi-Monitor, DPI & Accessibility**: Per-Monitor DPI v2, negative-coordinate secondary displays, independent MenuBars per monitor, dynamic Dock migration, automatic light/dark switching, and native support for Windows **Reduce Transparency** and **Reduce Motion**.

---

### 2. Floating Dock, Top MenuBar & Live System Tray

<div align="center">
  <img src="src/images/demo-dock-menubar.webp" alt="Liquid Glass Floating Dock & Top MenuBar Real Capture" width="96%" />
  <p><em>Real Windows 11 capture — Liquid Glass Floating Dock reveal, real-time Gaussian hover magnification, floating tooltips, Downloads Stack, and transparent Top MenuBar.</em></p>
</div>

- **Floating Liquid Glass Dock**:
  - Real-time **Gaussian hover magnification** with smooth neighbor displacement and floating glass tooltips.
  - **Genie minimize & restore animations**, spring launch bounce, and analytic running-dot indicators.
  - **Window Fan** live multi-window thumbnail stack on hover, plus interactive **Downloads Stack** fan/grid expansion.
  - **Smart Auto-Hide**, fullscreen dodge, drag-and-drop pinning/reordering, and dynamic cross-monitor migration.
- **28 DIP Top MenuBar & Live System Tray**:
  - Clean AppBar work-area reservation with active-application menus and quick workspace/widget controls.
  - Live system tray state fusion supporting both the strictly read-only `tray_tap.dll` observer and a completely DLL-free (`--no-tray-tap`) fallback pipeline.
  - Built-in live telemetry pill (CPU/RAM), input method switcher (`中 / EN`), Wi-Fi, Bluetooth, and Liquid Glass battery popover.

---

### 3. Bento Control Center & WPN Notification Center

<div align="center">
  <img src="src/images/demo-control-notification.webp" alt="Liquid Glass Bento Control Center, Wi-Fi Sheet & WPN Notification Center Real Capture" width="96%" />
  <p><em>Real Windows 11 capture — WPN Notification Center with accessory widgets, translucent Bento Liquid Glass Control Center, and live Top MenuBar Wi-Fi network popover.</em></p>
</div>

- **Bento-Style Control Center**:
  - Modular Liquid Glass cards with specular edge highlights and spring entrance choreography.
  - Quick connectivity toggles with secondary sheets for **Wi-Fi**, **Bluetooth**, wired NIC, and **TUN proxy** status.
  - Live **display brightness** and **audio volume** glass sliders, **GSMTC** media playback controls, **Do Not Disturb**, **Stage Manager**, and one-click **NanoShot** capture.
  - Live CPU/memory telemetry strip and instant four-locale language switching (`简 | 台 | 港 | EN`).
- **WPN Notification Center & Floating Toast Banners**:
  - Event-driven Windows Push Notification (`WPN`) listener with incremental `wpndatabase.db` ingestion.
  - Floating Liquid Glass **Toast banners** with specular sheen sweep and quick actions.
  - Right-side **Notification Center** featuring top calendar/weather accessory widgets, per-app grouped notification stacks with spring expand/collapse, and cascade clear animations.

---

### 4. Fullscreen & Floating Launchpad

<div align="center">
  <img src="src/images/demo-launchpad.webp" alt="Fullscreen and Floating Liquid Glass Launchpad Real Capture" width="96%" />
  <p><em>Real Windows 11 capture — Dual-mode Launchpad switching seamlessly between Fullscreen frosted Liquid Glass and Floating categorized glass drawer.</em></p>
</div>

- **Fullscreen & Floating Dual Modes**: Launch directly from the Dock or hotkey with frosted Liquid Glass backdrop blur and radial spring icon convergence.
- **Live Search & Pinyin Initial Matching**: Instantly filter applications by English name, Chinese characters, or Pinyin initials with real-time grid reflow.
- **App Organization & Folders**: Drag-and-drop reordering with live sibling make-way and elastic drop-settle animations; merge icons into translucent glass folders with inline renaming.
- **Fluid Pagination & Instant Reopen**: Rubber-band page swiping and momentum drag-scrolling, backed by a two-tier RAM LRU + persistent binary disk icon cache (`RNICON01`) for zero-flicker reopening.

---

### 5. Spotlight Search, Stage Manager & Sandboxed Desktop Widgets

<div align="center">
  <img src="src/images/demo-widgets.webp" alt="Sandboxed Desktop Widgets & Widget Gallery Real Capture" width="96%" />
  <p><em>Real Windows 11 capture — Live Desktop Widgets (Weather, Calendar, System Telemetry with real-time curves), Liquid Glass context menus, and the built-in Widget Gallery.</em></p>
</div>

- **Spotlight Search (`Alt + Space`)**: Instant global search bar for installed applications, open windows, inline math expressions, built-in commands, and seamless **NanoSearch** file results.
- **Stage Manager**: Hardware-accelerated 3D window grouping sidebar powered by Windows Graphics Capture (`WGC`) live thumbnails, interruptible flight transitions, and customizable layout presets.
- **Sandboxed Desktop Widgets (`shell-widget-ir` & `shell-widgets`)**: Pure-Rust `rune-script` sandboxed widget runtime shipping with **11 built-in `.rn` widgets** (Clock, Open-Meteo Weather, Batteries, Reminders, System Telemetry, Pomodoro, Desk Hub, Stocks, Photos, Shortcuts, and Notes), supporting Smart Stacks, Widget Gallery, multi-monitor desktop canvases, and 5 appearance modes (`Auto`, `FullColor`, `Vibrant`, `Clear`, `Tinted`).
- **DIY Widget Workshop (创意工坊)**: Open **Widget Gallery -> Workshop** to scaffold new `.rn` DIY widgets in one click, edit locally with `100ms` live hot-reload and `Ctrl + Shift + D` Dev Mode Inspector, or browse/import community widgets via HTTPS with mandatory pre-install sandbox permission & domain review. See the complete guide: **[Widget Workshop & DIY Tutorial](docs/widget-workshop-guide.md)**.

---

## Integrated Nano Productivity Suite

Every Nano utility shares NanoDock's pure-Rust `Rune` + `macos-kit` Liquid Glass architecture, icon pipeline, and unified Settings Center—with zero third-party browser engines or fragmented configuration files.

### 6. NanoFiles — Multi-Tab File Manager

<div align="center">
  <img src="src/images/NanoShot_20261218_171332.png" alt="NanoFiles Multi-Tab File Manager" width="92%" />
</div>

- **Modern Multi-Tab Workspace**: Clean tab bar, icon / list / column view switching, interactive path breadcrumbs, and asynchronous large-directory enumeration that keeps scrolling responsive.
- **Built-In Drop Shelf (暂存架)**: Drag files from multiple folders into the sidebar Drop Shelf to collect, batch-move, copy, or compress them across directories effortlessly.
- **Quick Access, Bookmarks & LAN Transfer**: Pin frequent folders, navigate local volumes cleanly, and share files rapidly via integrated file transfer tools.
- **Deep Ecosystem Linkage**: Browse archive contents natively via **NanoArchive**, accelerate in-folder search via **NanoSearch**, and reveal app directories directly from **NanoAppManager** and **NanoMonitor**.

---

### 7. NanoSearch — Instant Full-Disk File Search

- **NTFS / ReFS MFT & USN Journal Engine (`shell-search`)**: Adaptive three-tier architecture supporting both zero-elevation concurrent scanning and full-speed NTFS/ReFS MFT enumeration + real-time USN journal monitoring via the lightweight optional `nanosearch-svc` helper service.
- **Everything-Style Query DSL**: Supports path filters, extension matching, size/date operators, Pinyin initial matching, and persistent binary index snapshots (`NSIDX01`) with automatic USN resume.
- **One Index, Three Entry Points**: Simultaneously powers the standalone **NanoSearch** workbench (with live hit highlighting and Quick Look preview), **Spotlight** inline file hits, and **NanoFiles** sub-directory instant search.

---

### 8. NanoMonitor — Activity Monitor & Resource Governor

*(Visible in the lower center of the [Full Desktop Overview](src/images/all.png) and integrated into the Top MenuBar telemetry pill and Desktop Widgets.)*

- **Kernel-Grade Telemetry (`shell-sysmon`)**: Single-snapshot process & process-tree sampling via `NtQuerySystemInformation`, PDH counters, DXGI / D3DKMT GPU engine metrics (3D / Video / Copy & VRAM), disk throughput + read-only NVMe/SMART health, and per-interface network curves.
- **Hybrid P-Core / E-Core Bottleneck Detection**: Highlights single-core saturation that global CPU averages often hide.
- **Deep Process Inspector & Port Manager**: Inspect threads, open handles, loaded DLL modules, memory maps, hosted Windows services, and Wait Chains (WCT); list active TCP/UDP listening ports via IP Helper API to locate and release port conflicts in one click.
- **Safe Process Control & User-Mode Governor**: Gracefully close windows, adjust priority / EcoQoS / CPU affinity, trim working sets, or safely terminate process trees via `shell-win32::terminate_pid_safely` (protected system processes and `explorer.exe` are strictly shielded). Includes an opt-in user-mode resource governor with **Dry-Run** audit mode.

---

### 9. NanoShot — Precision Screenshot, Annotation & Offline OCR

<div align="center">
  <img src="src/images/NanoShot.png" alt="NanoShot Precision Screenshot & Annotation Overlay" width="92%" />
</div>

- **Multi-Monitor High-DPI Freeze Capture (`shell-capture`)**: Instant zero-flicker screen freeze via DXGI Desktop Duplication / WGC with HDR-to-SDR tone mapping, negative-coordinate monitor support, smart window snapping, and native `ScreenshotYieldController` coordination.
- **Pixel Magnifier & Color Picker**: Real-time pixel grid loupe displaying cursor coordinates, `HEX` and `RGB` values (`[C]` to copy, `[Shift]` to toggle format).
- **15 Non-Destructive Vector & Redaction Tools**: Powered by `tiny-skia`—rectangles, ellipses, arrows, polylines, lines, freehand brush, auto-incrementing step markers (`1, 2, 3…`), inline text, highlighter, mosaic/pixelate, blur, spotlight focus, local magnifier, and unlimited undo/redo.
- **Pin-on-Top, Scrolling Capture & Offline OCR**: Pin annotated captures above all windows with zoom/opacity controls, trigger scrolling capture or screen recording, browse 20 editable history snapshots, and extract text completely offline via native WinRT `Windows.Media.Ocr`.

---

### 10. NanoArchive — Pure-Rust Modern Archive Manager

<div align="center">
  <img src="src/images/NanoArchive.png" alt="NanoArchive Archive Browser & Compression Ratio View" width="49%" />
  <img src="src/images/NanoArchive-2.png" alt="NanoArchive Workbench & Recent Archives" width="49%" />
</div>

- **100% Pure-Rust Codec Core (`shell-archive`)**: Zero C/C++ build dependencies; supports `ZIP`, `7z`, `RAR`, `TAR.ZST`, `TAR.XZ`, `TAR.GZ`, `BZ2`, and automatic multi-volume split recognition.
- **Smart Extract & Anti-Mojibake Encoding**: Automatically prevents "archive bomb" folder clutter by creating a clean container folder when needed, and auto-detects UTF-8 / legacy CJK codepages to eliminate garbled filenames.
- **Workbench & Power Features**: Multi-tab archive browsing, visual per-file compression ratio bars, in-archive instant search, integrity verification, format conversion, batch task queue, AES-256 encryption with DPAPI-backed password vault, Zip Slip protection, and Per-User Windows file association.

---

### 11. NanoAppManager — App Uninstaller, Cleaner & Privacy Center

<div align="center">
  <img src="src/images/NanoAppManager.png" alt="NanoAppManager Master-Detail App Workbench" width="92%" />
</div>

- **App-Centric Lifecycle Workbench (`shell-appmgr`)**: Unifies classic desktop installers, portable apps, and AppX/MSIX packages into one clean Master-Detail view with instant name & Pinyin search, running-state indicators, and size sorting.
- **Storage Breakdown & Safe Cache Cleanup**: Visualizes exact disk usage split across **App Binary**, **User Data**, and **Cache** with directory jump links, one-click safe cache cleanup, configuration backup, and safe NTFS Junction data migration.
- **Deep Uninstaller with Quarantine Recovery**: Runs standard/silent uninstallers followed by confidence-scored leftover scanning; every cleaned file or registry trace can be rolled back safely from the **Quarantine Recovery (隔离区恢复)** view.
- **Startup, Privacy & Process Control**: Manage multi-source startup items, review privacy permissions & network firewall rules, and inspect live app processes—all strictly respecting NanoDock's safety guardrails.

---

### 12. Unified Settings Center

<div align="center">
  <img src="src/images/NanoDock-settings.png" alt="NanoDock Unified Settings Center" width="92%" />
</div>

- **One Place for Every Preference**: Categorized sidebar covering **Global** (appearance, services, features, hotkeys), **Dock** (icon size, magnification scale, spacing, bottom margin, glass blur strength, display mode, position, minimize behavior), **Tray & MenuBar** (general, Control Center, Notification Center, clock), and dedicated groups for every integrated Nano suite module—stored cleanly in `%APPDATA%\rune-mac-shell\settings.json`.

---

## Workspace Architecture

All 17 Rust crates live under `rune-mac-shell/crates/`:

| Crate | Responsibility |
|---|---|
| `shell-app` | Main executable (`shell-app.exe`), multi-window event loop, OS service hub, icon caches, and CLI |
| `shell-ui` | Pure declarative Rune UI (`#![forbid(unsafe_code)]`, zero `windows*` dependencies), tokens, springs, and four-locale i18n |
| `macos-kit` | Design-system tokens, SF-style vector icons, and reusable Liquid Glass Rune UI components |
| `macos-optical` | Liquid Glass, Progressive Blur, Conic Wheel, Squircle Icon, and Analytic Dot shaders (`WGSL` + `DXBC`) |
| `shell-compositor` | DirectComposition `HostBackdrop` glass surfaces, `WM_NCHITTEST` hit-testing, and overlay window styling |
| `shell-win32` | `ExplorerGuard`, AppBar reservation, window tracking, tray state fusion, icon extraction, and `RNICON01` disk cache |
| `tray-tap-dll` | Minimal single-thread strictly read-only `Shell_TrayWnd` tap DLL (`tray_tap.dll`) |
| `shell-widget-ir` | Pure declarative desktop widget IR schema, grid layout types, appearance modes, and boundary sanitization |
| `shell-widgets` | Sandboxed `rune-script` widget runtime, 11 built-in `.rn` widgets, atomic KV store, and Open-Meteo client |
| `shell-files` | **NanoFiles** asynchronous filesystem engine, Drop Shelf, file operations queue, and Shell context integration |
| `shell-search` | **NanoSearch** NTFS/ReFS MFT & USN incremental index, query DSL, Pinyin matcher, and `NSIDX01` snapshots |
| `nanosearch-svc` | Optional lightweight read-only Windows Service for elevated NTFS/ReFS USN streaming over ACL-protected Named Pipes |
| `shell-sysmon` | **NanoMonitor** kernel process/hardware sampler, DXGI GPU & port telemetry, inspector, and user-mode governor |
| `shell-capture` | **NanoShot** multi-monitor DXGI/WGC freeze capture, `tiny-skia` vector annotation, Pin-on-Top, history, and WinRT OCR |
| `shell-archive` | **NanoArchive** pure-Rust multi-format archive engine, smart extract, codepage detection, AES-256 vault, and Per-User associations |
| `shell-appmgr` | **NanoAppManager** multi-source app inventory, leftover scanner, quarantine recovery, storage migration, startup, and privacy control |
| `macos-kit-studio` | Interactive component workbench and optical shader lab (`publish = false`) |

---

## Download & Installation

Prebuilt binaries run on Windows 11 x64 (22H2–25H2) with a DirectX 12 GPU and require no Rust toolchain or Visual Studio installation:

- **Windows Installer (Recommended)**: [NanoDock-x64-Setup.exe](https://github.com/DimoADE/NanoDock/releases/latest/download/NanoDock-x64-Setup.exe)
  Per-user installation without admin privileges, bilingual Chinese/English wizard, Start Menu and Desktop shortcuts, optional launch at sign-in, and standard Windows uninstaller.
- **Portable Archive**: [NanoDock-x64-portable.zip](https://github.com/DimoADE/NanoDock/releases/latest/download/NanoDock-x64-portable.zip)
  Extract anywhere and run `NanoDock.exe` (includes sibling `tray_tap.dll`, `README`, `CHANGELOG.md`, and `LICENSE`).
- **Releases & Changelog**: [GitHub Releases](https://github.com/DimoADE/NanoDock/releases) | [CHANGELOG.md](CHANGELOG.md)
  Browse tagged builds (`NanoDock-vX.Y.Z-x64-*`) and verify checksums with `SHA256SUMS.txt`.
- **Built-in Auto-Update & Reminders**: NanoDock checks GitHub Releases (`latest.json`) silently in the background and surfaces a native Liquid Glass update reminder toast whenever a newer version is available. Open **Settings → About → Software Update** to check manually, skip a version, or download and apply a **SHA-256-verified** silent upgrade with automatic relaunch (supports both Installer and Portable editions). Pushing a `v*` tag automatically runs the GitHub Actions CI/CD pipeline to test, package, publish `latest.json`, and create a GitHub Release.

### Quick Safety Notes

- **Side-by-side trial**: Start NanoDock with the native taskbar intact via the Start Menu shortcut **NanoDock (Keep Windows Taskbar)** or `NanoDock.exe --keep-taskbar`.
- **Emergency restore & exit**: Press `Ctrl + Alt + Shift + Q` at any time to immediately restore the stock Windows taskbar, desktop icons, AppBar work area, and notification state, then exit cleanly.
- **SmartScreen notice**: Because open-source releases are unsigned, Windows SmartScreen may display a prompt on first launch; choose **More info** -> **Run anyway**.

---

## Requirements & Building from Source

### Requirements

- **OS**: Windows 11 x64 (22H2–25H2) with a DirectX 12 compatible GPU
- **Build Toolchain**:
  - Rust stable toolchain (Edition 2024, Rust 1.85+)
  - Visual Studio Build Tools with **Desktop development with C++** (MSVC) and Windows 11 SDK
  - Git with submodule support

### Build Steps

Clone the repository with submodules:

```powershell
git clone --recursive https://github.com/DimoADE/NanoDock.git
cd NanoDock\rune-mac-shell
```

If already cloned without `--recursive`:

```powershell
git submodule update --init --recursive
```

Build the release executable (compiles and embeds `tray_tap.dll` automatically):

```powershell
cargo build --release -p shell-app
```

Output binary:

- `rune-mac-shell\target\release\shell-app.exe`

Launch the interactive component and optical shader workbench:

```powershell
cargo run --release -p macos-kit-studio
```

> **DLL Loading Security**: To prevent DLL search-order hijacking, `shell-app.exe` checks only for a sibling `tray_tap.dll` next to the executable; otherwise it extracts the embedded DLL to `%LOCALAPPDATA%\rune-mac-shell\bin\` (never searching CWD, `%TEMP%`, or `PATH`). Pass `--no-tray-tap` to run without extracting or loading any DLL.

---

## CLI Options & Global Hotkeys

```text
NanoDock [OPTIONS]
```

| Option | Description |
|---|---|
| `--keep-taskbar` | Keep the native Windows taskbar visible (side-by-side testing mode) |
| `--no-appbar` | Do not register top AppBar or reserve primary monitor work area |
| `--no-tray-tap` | Disable read-only `tray_tap.dll` and use the injection-free tray pipeline |
| `--no-wpn-takeover` | Disable WPN toast takeover and clear any stale suppression marker |
| `--hide-desktop-icons` | Hide desktop icons (`SysListView32`) while NanoDock is running |
| `--launcher-hotkey <SPEC>` | Override global Spotlight hotkey (default: `Alt+Space`) |
| `--lang <zh\|en>` | Set UI language (`%APPDATA%\rune-mac-shell\settings.json`) |
| `--list-tray` | Print read-only tray diagnostics without modifying taskbar or work area |
| `--debug-log` | Write verbose `INFO` logs to `%TEMP%\rune-mac-shell.log` |
| `--startup-metrics` | Print cold-start timing milestones to stdout |
| `--benchmark-startup[=MS]` | Run bounded startup benchmark and exit |
| `-V`, `--version` | Print version information |
| `-h`, `--help` | Print CLI help |

**Global Hotkeys**:

- `Alt + Space` (default): Toggle Spotlight Search
- `Ctrl + Alt + Shift + Q`: Emergency restore and clean exit

---

## Safety, Privacy & Storage Paths

- **Non-Destructive Shell Integration**: `ExplorerGuard` never terminates `explorer.exe` and never writes to `Winlogon` registry keys. Normal exit, `Ctrl + Alt + Shift + Q`, and crash-recovery guards automatically restore the native taskbar and Windows notification settings.
- **About `tray_tap.dll`**: Installs a single-thread, strictly read-only `WH_GETMESSAGE` and `SetWindowSubclass` observer on `Shell_TrayWnd` without blocking Explorer. If a security suite flags cross-process hooks, run with `--no-tray-tap` for the 100% DLL-free tray pipeline.
- **Local Storage Paths**:
  - Persistent settings & layouts: `%APPDATA%\rune-mac-shell\` (`settings.json`, `motion_config.json`, `launchpad_layout.json`, `tray_layout.json`, `notifications_dismissed.json`, `wpn_suppress.json`)
  - Binary icon cache & embedded DLL cache: `%LOCALAPPDATA%\rune-mac-shell\icon_cache\` and `%LOCALAPPDATA%\rune-mac-shell\bin\`
  - Diagnostic logs: `%TEMP%\rune-mac-shell.log` (when `--debug-log` is enabled) and `%TEMP%\rune-mac-shell-freeze.log`

---

## Acknowledgements & License

- **Upstream Foundation — [WindowsEx](https://github.com/GrenAnHao/WindowsEx)**: NanoDock was initially built upon the open-source foundation of [GrenAnHao/WindowsEx](https://github.com/GrenAnHao/WindowsEx) (MIT License). Following extensive independent architectural refactoring, Liquid Glass UI refinement, and the addition of the full Nano productivity suite (`NanoFiles`, `NanoSearch`, `NanoMonitor`, `NanoShot`, `NanoArchive`, and `NanoAppManager`), NanoDock is now maintained as an independent project. The original copyright and MIT license notice for `WindowsEx` are preserved in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **UI & Graphics Engine**: Built with [Rune](https://github.com/anomalyco/rune) (`anomalyco/rune`, MIT License).
- **Third-Party Attribution**: See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for the complete list of third-party open-source notices.

Licensed under the **[GNU General Public License v3.0 (GPL-3.0)](LICENSE)**. Any redistributed or modified derivative versions of NanoDock must also be released under the GPL-3.0 license with source code made available.

NanoDock is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Apple Inc. or Microsoft Corporation. "macOS", "Liquid Glass", and "Windows" are trademarks of their respective owners.
