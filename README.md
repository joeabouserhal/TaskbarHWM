<p align="center">
  <img src="docs/images/icon.png" width="112" alt="TaskbarHWM icon">
</p>

<h1 align="center">TaskbarHWM</h1>

<p align="center">
  See how hard your PC is working, right on the Windows 11 taskbar.
</p>

<p align="center">
  <a href="https://github.com/joeabouserhal/TaskbarHWM/releases/latest"><b>Download the latest version</b></a>
</p>

<p align="center">
  <img src="docs/images/widget.png" alt="The widget on the taskbar, showing CPU, GPU and network readings">
</p>

TaskbarHWM puts your CPU, GPU, memory, disk and network readings in a small widget on the taskbar, so you can check
temperatures and speeds without opening anything. Click the widget for the full picture.

It is free, tiny (about 1 MB) and light: it usually sits at around 15 to 20 MB of memory.

## A quick look

<table>
  <tr>
    <td rowspan="2" valign="top" width="47%"><img src="docs/images/overview.png" alt="The pop-up above the widget, with current, minimum and maximum readings"></td>
    <td valign="top"><img src="docs/images/settings-general.png" alt="The General settings page"></td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/images/settings-widget.png" alt="The Widget settings page"></td>
  </tr>
</table>

## What you can do with it

* **Watch your hardware**: usage, temperature, clock speed and power for the CPU and GPU, plus memory, disk space and
  network speed.
* **See the lowest and highest values** since the app started, to find out how hot things got during a game.
* **Choose exactly what is shown**, separately for the taskbar and the pop-up.
* **Make it yours**: font, text size, spacing, labels, and the order of everything. It follows Windows' light or dark
  theme and your accent colour.
* **Use it on several displays**, and have it move to another one while a game fills your main screen.
* **Keep an eye on your Claude usage**, if you use Claude: how much of your 5-hour and weekly limits is gone, and when
  they reset.

## Getting started

1. Download `TaskbarHWM-Setup-<version>.exe` from the
   [latest release](https://github.com/joeabouserhal/TaskbarHWM/releases/latest) and run it.
2. Follow the wizard. If you leave *Start TaskbarHWM when I sign in* ticked, it is there every time you start your PC.
3. The widget appears on your taskbar. **Click it** for the pop-up, and **right-click it** for settings.

To update, run the newer installer. Your settings are kept.

You need **Windows 11 (64-bit)** and an account that can approve administrator prompts.

## Common questions

**Windows says it protected my PC. Is that normal?**
Yes. The installer isn't code-signed, so SmartScreen may not recognise it. Choose *More info*, then *Run anyway*. Each
release lists a SHA-256 checksum you can compare your download with.

**Why does it need administrator rights?**
Windows doesn't let ordinary programs read the CPU's temperature and power. TaskbarHWM uses a small, signed, open-source
driver called PawnIO for that, and the installer adds it if you don't have it.

**CPU temperature is missing.**
Open **Settings > CPU**. The PawnIO card there says what is wrong and, if the driver is missing, has a button to install
it. You may need to restart Windows afterwards.

**GPU temperature is missing.**
Install your graphics card's own driver from NVIDIA or AMD. That is where these readings come from.

**The widget disappears when I play a game.**
A fullscreen game covers the taskbar, and the widget with it. If you have a second display, turn on
**Settings > General > Move to another display**.

**It doesn't show on my second display.**
Turn on *Show my taskbar on all displays* in Windows' taskbar settings, then pick the display in **Settings > General**.

**How do I remove it?**
Use *Settings > Apps > Installed apps* in Windows, like any other app. See [Uninstalling](#uninstalling) for what is
left behind.

---

# Technical details

The rest of this page covers every option, what is installed where, how the readings are taken, and how to build the app.

It is written in Rust with plain Win32, Direct2D and DirectComposition: no GUI framework, no .NET, no background service.
Below, "flyout" is the pop-up that opens when you click the widget.

## All readings and options

| Section | Readings |
|---|---|
| CPU | usage, clock, temperature, power |
| GPU | usage, temperature, power, core clock, memory clock, VRAM, fan. Several GPUs are supported (for example an NVIDIA card plus an AMD or Intel integrated GPU): pick which appear on the taskbar; with more than one they are labelled GPU1, GPU2 |
| Memory | usage, used / total |
| Disks | every local drive: used / total, % used or free space, as one combined row or one row per drive |
| Network | download and upload speed, as one row or split into two. Count all adapters as a total, or only the ones you pick; show MB/s or Mbps |
| Claude | your Claude 5-hour and weekly usage and when each resets, read with Claude Code's `/usage` (see [Claude usage](#claude-usage)); optionally the latest terminal session's context use and cost |

Everything is optional. Settings has a navigation column:

* **General**: start with Windows, update speed, temperature unit and which displays show the widget.
* **Appearance**: the font, how see-through the flyout is, and progress bars.
* **Widget**: text size, spacing, row labels (icon, text or both) and their badge, and the order of rows and columns
  (drag to reorder).
* **Readings**, one page each for CPU, GPU, Memory, Disks, Network and Claude: for every reading, whether it appears in
  the flyout, on the taskbar, or both.
* **About**: the version, your settings file and the source code.

**Font** applies to both the widget and the flyout. It lists the installed fonts, each written in its own face; type to
search. Symbol and icon fonts are left out, and the default is Windows' Segoe UI Variable.

In the flyout, the CPU and GPU cards show each reading's **current, minimum and maximum**. Min and max are collected
the whole time the app runs, whether or not the flyout is open, and each card's **Reset** button starts them over.
Progress bars on these two cards are off by default; turn them on under **Settings > Appearance**.

Units ("GHz", "%", "GB") are drawn smaller and muted so the number stands out.

With several displays, **Settings > General > Displays** lets you show the widget on the taskbar of the main
display only (the default), on any displays you pick, or on all of them, including ones you connect later.
Other displays need Windows' *Show my taskbar on all displays* setting turned on, since the widget sits on a taskbar.

With more than one display, **Settings > General > Fullscreen apps > Move to another display** keeps the widget in
view while a game, video or other fullscreen app covers every display it is on: it shows on another display's taskbar
until the app closes or leaves fullscreen. With three or more displays you can pick which one, or let it use any free one.

The widget keeps clear of the taskbar's own buttons: it sits at the far left when the icons are centered, and next to the notification area when they are left-aligned or the widget is too wide for the left side. With an auto-hiding taskbar it slides in and out with it.

## Requirements

* Windows 11 (64-bit). Windows 10 works for the sensors but the widget is designed for the Windows 11 taskbar.
* Administrator rights. The app always runs elevated: reading CPU temperature and power needs a kernel driver.
* For GPU temperature, power and clocks, the GPU vendor's own driver: NVIDIA (NVML) or AMD (ADLX). Nothing is
  installed for these; the app uses the library the graphics driver already put in `System32`. Without them you
  still get GPU usage and VRAM.

## Installing, step by step

### With the installer

Run `TaskbarHWM-Setup-<version>.exe`. It is a normal wizard and asks for administrator rights.

1. **System check**: shows your Windows version, whether the PawnIO driver is installed, and whether an NVIDIA
   driver library was found. Nothing to do on this page.
2. **Install folder**: `C:\Program Files\TaskbarHWM` by default.
3. **Options**: *Start TaskbarHWM when I sign in* (see below).
4. **Install**: copies the files, then installs the PawnIO driver if it is missing or older than 2.2.0.
5. **Finish**: tells you whether the driver is active or needs a restart, and offers to launch the app.

On first launch the Settings page opens once so you can see what can be changed.

### Without the installer

Copy the `dist\app` folder anywhere and run `TaskbarHWM.exe`. If the PawnIO driver is not installed, the app
shows a card in **Settings > CPU** with an **Install driver** button; everything except CPU temperature
and power works without it.

## What is installed, and where

| What | Where | Notes |
|---|---|---|
| The app and its files | `C:\Program Files\TaskbarHWM\` | `TaskbarHWM.exe`, `PawnIOLib.dll`, licence notices, and the uninstaller |
| Start menu shortcut | Start menu > Programs > TaskbarHWM | |
| PawnIO driver (only if missing or older than 2.2.0) | Driver: `C:\Windows\System32\DriverStore\...\PawnIO.sys`, registered as the `PawnIO` service. Tools: `C:\Program Files\PawnIO\` | Installed by PawnIO's own installer, downloaded from its official GitHub release |
| Start-with-Windows entry (optional) | A Task Scheduler task named `TaskbarHWM`, set to run at sign-in with highest privileges | A scheduled task rather than a Run key, so there is no UAC prompt at sign-in |
| Your settings | `%APPDATA%\TaskbarHWM\config.toml` | Created on first run. If the file is ever unreadable it is kept as `config.toml.bad` before defaults are used |
| Crash report | `%LOCALAPPDATA%\TaskbarHWM\crash.log` | Only written if the app crashes |
| Claude relay (only if you click *Connect Claude Code*) | `%LOCALAPPDATA%\TaskbarHWM\claude-relay.ps1` and `claude-status.txt`; one `statusLine` entry in `%USERPROFILE%\.claude\settings.json`, with the original kept as `settings.json.taskbarhwm-backup` | See [Claude usage](#claude-usage). *Disconnect* (or uninstalling) removes the entry, the script and the saved numbers |

About PawnIO: it is a small, signed, open-source driver that lets programs read CPU model-specific registers
safely. TaskbarHWM uses it for CPU temperature and power on AMD (Zen) and Intel CPUs. The installer downloads
PawnIO's official installer, checks it against a pinned SHA-256 (and size), copies it into the admin-only install
folder, checks it again, runs it silently, and deletes it. If PawnIO reports that a restart is needed, the wizard
says so; CPU temperature and power start working after the restart, and the rest works immediately.

The PawnIO modules the app needs (`AMDFamily17.bin`, `IntelMSR.bin`) are compiled into `TaskbarHWM.exe`; only
`PawnIOLib.dll` sits beside it.

### Where the readings come from

| Reading | Source |
|---|---|
| CPU usage and clock | Windows performance counters |
| CPU temperature and power | PawnIO |
| GPU usage and VRAM (any vendor) | Windows performance counters and DXGI |
| NVIDIA GPU details | `nvml.dll` from the NVIDIA driver |
| AMD GPU details | `amdadlx64.dll` from the Radeon driver |
| GPU temperature (fallback for any vendor) | the Windows graphics kernel (D3DKMT) |
| Memory | `GlobalMemoryStatusEx` |
| Disks | drive letters of fixed and removable local drives (network and optical drives are skipped on purpose) |
| Network | the interface table's byte counters, physical adapters only (VPNs and virtual switches would be counted twice) |

Integrated AMD GPUs do not report their own power (the driver gives whole-chip power), so it is left blank
rather than shown wrongly.

## Claude usage

The Claude section shows your **5-hour** and **weekly** usage limits and when each resets, and the weekly limit of one
model if your plan has one. It works wherever you use Claude: chat, the desktop app, and Claude Code in a terminal,
because the limits belong to your account.

It needs **Claude Code installed and signed in with your Claude plan** (Pro, Max or Ultra); the desktop app alone isn't
enough. Every minute or two (you choose, in **Settings > Claude > Usage limits > Check every**) TaskbarHWM runs Claude Code's
built-in `/usage` command headlessly (`claude -p "/usage"`) and reads the result. That command makes no model request,
so it **costs nothing against your limits and can't start a limit window**. TaskbarHWM never reads your login or token
and doesn't contact Anthropic itself: the `claude` you installed does its own talking. It only polls while at least
one Claude reading is switched on, and also refreshes when you open the flyout.

The call is trimmed to start fast and touch nothing else: no connectors, no user settings or hooks, no tools, no saved
session. It keeps `claude-empty-mcp.json` in `%LOCALAPPDATA%\TaskbarHWM` for that. Claude Code is started with your
ordinary rights, not TaskbarHWM's administrator rights, because it lives in a folder any program of yours can write to.

If Claude Code is signed out, or uses an API key instead of a plan, it has no limits to report, and the page says so.

### Optional: context use and session cost

`/usage` doesn't include per-session details. If you also run Claude Code in a terminal, **Settings > Claude > Terminal
details > Connect Claude Code** adds those two readings through Claude Code's documented **status line** feature. It
runs a small PowerShell script, which has to be PowerShell because TaskbarHWM runs elevated and Claude Code launching
it would trigger an administrator prompt. The script:

1. is saved as `claude-relay.ps1` in `%LOCALAPPDATA%\TaskbarHWM`; it reads the JSON Claude Code hands it, keeps a few
   numbers in `claude-status.txt` next to itself, and prints nothing (so your status line stays as it is);
2. is registered by one `statusLine` entry in `%USERPROFILE%\.claude\settings.json`, after saving
   `settings.json.taskbarhwm-backup`; everything else in that file is left untouched.

**Disconnect** removes the entry again. If Claude Code already has a status line of its own, TaskbarHWM leaves it alone
and says so. Only terminal sessions run the status line (the desktop app and chat don't), and context use and cost
are per session: the widget shows the one that reported last.

## Uninstalling

Use *Apps > Installed apps*, or the uninstaller in the install folder. It closes the app, removes the files, the
shortcut and the scheduled task, takes TaskbarHWM out of Claude Code's status line if you had connected it, and asks
whether to delete your settings. **PawnIO is left installed** because
other programs may use it; remove it separately from *Apps > Installed apps* if you want it gone.

## Building

Prerequisites: Rust (MSVC toolchain). For the installer also Inno Setup 6.1 or newer
(`winget install JRSoftware.InnoSetup`).

There are two build flows. Both produce a release build whose exe asks for administrator rights.

### 1. The app only: `dist\app\`

```powershell
powershell -File scripts\build-app.ps1
```

```
dist\app\
  TaskbarHWM.exe          the app (static C runtime, no Visual C++ redistributable needed)
  PawnIOLib.dll           helper library for the PawnIO driver (official 2.2.0, unmodified)
  THIRD-PARTY-NOTICES.txt
  COPYING.LGPL-2.1.txt
```

Stop the running app first: the script refuses to overwrite files that are in use.

### 2. The installer: `dist\TaskbarHWM-Setup-<version>.exe`

```powershell
powershell -File scripts\build-installer.ps1
```

Builds the app, then compiles `installer\TaskbarHWM.iss`.

Silent install for scripts: `TaskbarHWM-Setup-0.1.5.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART`
(add `/TASKS="!autostart"` to skip autostart). `/DRYRUNPAWNIO` pretends PawnIO is missing and only downloads and
verifies its installer, which is useful for testing.

## Development

`cargo run` builds a debug exe that runs unelevated (CPU temperature and power then show as unavailable).
To get an unelevated *release* build for automated tests, set `TASKBARHWM_ASINVOKER=1` while building.

```
TaskbarHWM.exe --dump [file]        print a few seconds of sensor readings (CPUs, GPUs, memory, network)
TaskbarHWM.exe --autostart on|off   create or remove the sign-in task
TaskbarHWM.exe --claude on|off      connect or disconnect Claude Code's status line (what the Claude page's button does)
TaskbarHWM.exe --verify-installer   check the PawnIO download and hash steps without running the installer
TaskbarHWM.exe --verify-unelevated <file>   check that programs started for you don't get administrator rights
cargo test                          unit tests (sensor decoding, value formatting, network totals)
```

Environment switches for development: `HWM_CLAUDE_DIR` and `HWM_DATA_DIR` point the Claude connection at scratch
folders instead of your real `.claude` and `%LOCALAPPDATA%\TaskbarHWM` (the tests do this); `HWM_KEEP_OPEN=1` keeps
the flyout open when it loses focus;
`HWM_FAKE_PAWN=active|missing|restart|failed` previews the PawnIO card's states.
`HWM_GPU_REBUILD_SECS=3` makes the GPU sensors start over every 3 seconds, to exercise what happens after a driver update.

Source layout: `src\sensors` (CPU, GPU, memory, disk, network samplers), `src\metrics.rs` (the catalogue of
readings and how they are formatted and laid out), `src\ui` (the widget, the flyout and its drawing code),
`src\shell` (autostart and the driver setup), `installer` and `scripts` (the two build flows).

### Bumping PawnIO

`redist\PawnIOLib.dll` must be the official signed PawnIO build; the scripts check its SHA-256 and signature.
To bump PawnIO, update `scripts\common.ps1`, `installer\TaskbarHWM.iss` and `src\shell\setup.rs` together (URL,
size and hashes), then replace `redist\PawnIOLib.dll` and the modules in `res\pawnio\`.
`scripts\make-icon.ps1` regenerates `res\app.ico`.

## Licences

TaskbarHWM bundles the PawnIO helper library (LGPL-2.1) and uses PawnIO's official modules; see
`THIRD-PARTY-NOTICES.txt` and `COPYING.LGPL-2.1.txt`. The AMD ADLX and NVIDIA NVML interfaces are bound by hand
against the vendors' public headers, and their libraries come from the graphics driver, not from this project.
