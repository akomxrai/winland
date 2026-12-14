<p align="center"><img src="docs/icon.png" width="72" alt="Winland"></p>

# Installing Winland

**English · [Русский](INSTALL.ru.md)**

> Winland is an **experimental project**: Windows 10/11 in the spirit of a Linux desktop. It hides the system taskbar and puts its own bar, dock and launcher in its place. Read [Troubleshooting](#troubleshooting) before the first launch: it explains how to get the regular taskbar back.

Works on Windows 10 (21H2+) and Windows 11. There are no prebuilt releases yet, so Winland is built from source. The first build takes 5-15 minutes.

## Contents

1. [Requirements](#1-requirements)
2. [Quick install](#2-quick-install)
3. [First launch](#3-first-launch)
4. [Hotkeys](#4-hotkeys)
5. [Updating](#5-updating)
6. [Development mode](#6-development-mode)
7. [Share with a friend](#7-share-with-a-friend)
8. [Uninstall](#8-uninstall)
9. [Troubleshooting](#troubleshooting)

## 1. Requirements

| What | Why | Install (PowerShell) |
| --- | --- | --- |
| Git | download the sources | `winget install Git.Git` |
| Node.js LTS | build the interface | `winget install OpenJS.NodeJS.LTS` |
| Rust (rustup) | build the backend | `winget install Rustlang.Rustup` |
| Visual Studio Build Tools (C++) | MSVC linker for Rust | see below |
| WebView2 Runtime | renders the windows | preinstalled on Windows 11; otherwise `winget install Microsoft.EdgeWebView2Runtime` |

Build Tools with the required components:

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

After installing, **close and reopen PowerShell**, otherwise `npm` and `cargo` will not be on PATH. Check:

```powershell
git --version
node --version
npm --version
cargo --version
```

All four must print a version. If `npm` is not found, add `C:\Program Files\nodejs` to PATH or reinstall Node.js.

> Tip: keep the project off your system drive if you can. `src-tauri\target` grows to several gigabytes after a build. Any folder works, for example `D:\Projects`.

## 2. Quick install

Install everything from section 1 first and reopen PowerShell. Then open PowerShell in the folder where you want the project (`cd` to it, e.g. `cd $HOME\Documents`) and run the commands one by one:

```powershell
git clone https://github.com/akomxrai/winland.git
cd winland
npm install
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

`install.ps1` does everything for you:

- stops a running Winland (and the old `tauri-app.exe`);
- builds the release: `npm run tauri build -- --no-bundle`;
- creates **Winland** and **Restore taskbar** shortcuts on the desktop;
- enables autostart.

Run scripts **from an open PowerShell window**, not by double-clicking: the window would close before you can read the output or errors.

## 3. First launch

Start the **Winland** shortcut on the desktop. The system taskbar disappears, a bar appears at the top and a dock at the bottom.

- Settings: the gear on the right of the bar (Control Center). It has night light, game mode, autostart, a switch for the system taskbar, the launcher hotkey and the quit button.
- To quit: the quit button at the bottom of settings. Alt+F4 intentionally does not close the app.
- Data (settings, pinned dock apps) lives in `%APPDATA%\winland`. It migrates automatically from older versions.

## 4. Hotkeys

| Shortcut | Action |
| --- | --- |
| `Alt+Space` or `Ctrl+Space` | launcher: app search, calculator |
| `Ctrl+Alt+V` | clipboard history: text, files, screenshots |

To change the launcher shortcut, use the "Open launcher" row at the bottom of the shell block in settings: click the button showing the current shortcut and press a new one (Esc cancels, Backspace resets to default). If another program already uses it, pick a different one.

## 5. Updating

```powershell
cd path\to\winland   # the folder you cloned into
git pull
npm install
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The script closes the running copy before building.

## 6. Development mode

```powershell
powershell -ExecutionPolicy Bypass -File .\run-dev.ps1
```

The UI hot-reloads and Rust code rebuilds on change. Logs and errors show in the console.

## 7. Share with a friend

```powershell
powershell -ExecutionPolicy Bypass -File .\pack.ps1
```

This produces `Winland-share.zip` with a ready exe and an installer: your friend needs neither Node.js nor Rust. The archive contains its own short instructions.

## 8. Uninstall

1. Quit Winland (button in settings) or run `Stop-Process -Name winland -Force`.
2. If the taskbar did not come back, run the **Restore taskbar** shortcut.
3. Delete the **Winland** and **Restore taskbar** shortcuts from the desktop.
4. Remove autostart: delete `Winland.lnk` from `shell:startup`.
5. Optionally delete the project folder and `%APPDATA%\winland`.

## Troubleshooting

**The Windows taskbar disappeared.** Run the "Restore taskbar" shortcut, or:

```powershell
powershell -ExecutionPolicy Bypass -File .\restore-taskbar.ps1
```

If that does not help, restart Explorer: Task Manager, `Windows Explorer`, Restart.

**`npm` or `cargo` not found.** Open a new PowerShell window after installing. Check PATH for `C:\Program Files\nodejs` and `%USERPROFILE%\.cargo\bin`.

**`link.exe not found` or a linker error during the build.** The "Desktop development with C++" component is missing. Install Build Tools with the command from section 1.

**Windows are white or empty.** WebView2 Runtime is missing: `winget install Microsoft.EdgeWebView2Runtime`.

**The build fails.** Run `npm run tauri build -- --no-bundle` by hand and open an issue with the last 30 lines of output and your `node`, `cargo` and Windows versions.

**A `.ps1` script closes immediately.** Run it from an open PowerShell window instead of double-clicking.

**Winland seems to be running twice.** It guards against a second instance. If the first one hangs, kill it: `Stop-Process -Name winland -Force`.

**The bar is not visible over a game.** That is game mode: panels hide in fullscreen apps. Turn it off with the "Game mode" switch in settings.
