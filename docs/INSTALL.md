<p align="center"><img src="icon.png" width="72" alt="Winland"></p>

# Installing Winland

**English · [Русский](INSTALL.ru.md)**

> Winland is an **experimental project**: Windows 10/11 in the spirit of a Linux desktop. It hides the system taskbar and puts its own bar, dock and launcher in its place. Read [Troubleshooting](#troubleshooting) before the first launch: it explains how to get the regular taskbar back.

Works on Windows 10 (21H2+) and Windows 11. There are no prebuilt releases yet, so Winland is built from source. The first build takes 5-15 minutes.

## Installer (recommended)

If you have a `Winland_<version>_x64-setup.exe` file, you do not need PowerShell: double-click it and follow the wizard. It installs Winland for the current user (no administrator rights), creates Start menu and desktop shortcuts, and downloads WebView2 if it is missing. Start with Windows can be switched on in Winland settings ("General").

The installer also puts a **Restore Windows taskbar** shortcut on the desktop; it brings the regular taskbar back if the shell was killed. The uninstaller does the same automatically.

To build the installer yourself (needs the tools from section 1):

```
npm install
npm run installer
```

The finished `Winland_<version>_x64-setup.exe` appears right in the project folder. The sections below are for building and running Winland from source.

### Launching and updating

On the last page of the installer keep "Run Winland" ticked, or start **Winland** from the Start menu (or the desktop shortcut). Start with Windows can be switched on in Winland settings ("General").

Winland updates itself: it checks GitHub for new versions, shows an "Update available" banner in the settings window, and the "Update now" button downloads the installer, installs it and restarts the app. "Backup and updates" has a switch for fully automatic installs.

**Publishing an update (for the author):**

```
npm run version:set 0.2.1
git add -A && git commit -m "Winland 0.2.1"
git tag v0.2.1
git push && git push --tags
```

GitHub Actions builds the installer and publishes the release (`.github/workflows/release.yml`). The tag version must match the app version. Step-by-step (in Russian): [UPDATING.ru.md](UPDATING.ru.md).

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
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

`scripts\install.ps1` does everything for you:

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
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

The script closes the running copy before building.

## 6. Development mode

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\run-dev.ps1
```

The UI hot-reloads and Rust code rebuilds on change. Logs and errors show in the console.

## 7. Share with a friend

Build the installer with `npm run installer` and send the file `Winland_<version>_x64-setup.exe` from the project folder. Your friend needs neither Node.js nor Rust: they just run the file.

## 8. Uninstall

1. Quit Winland (button in settings) or run `Stop-Process -Name winland -Force`.
2. If the taskbar did not come back, run the **Restore taskbar** shortcut.
3. Delete the **Winland** and **Restore taskbar** shortcuts from the desktop.
4. Remove autostart: delete `Winland.lnk` from `shell:startup`.
5. Optionally delete the project folder and `%APPDATA%\winland`.

## Troubleshooting

**The Windows taskbar disappeared.** Run the "Restore taskbar" shortcut, or:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\restore-taskbar.ps1
```

If that does not help, restart Explorer: Task Manager, `Windows Explorer`, Restart.

**`npm` or `cargo` not found.** Open a new PowerShell window after installing. Check PATH for `C:\Program Files\nodejs` and `%USERPROFILE%\.cargo\bin`.

**`link.exe not found` or a linker error during the build.** The "Desktop development with C++" component is missing. Install Build Tools with the command from section 1.

**Windows are white or empty.** WebView2 Runtime is missing: `winget install Microsoft.EdgeWebView2Runtime`.

**The build fails.** Run `npm run tauri build -- --no-bundle` by hand and open an issue with the last 30 lines of output and your `node`, `cargo` and Windows versions.

**A `.ps1` script closes immediately.** Run it from an open PowerShell window instead of double-clicking.

**Winland seems to be running twice.** It guards against a second instance. If the first one hangs, kill it: `Stop-Process -Name winland -Force`.

**The bar is not visible over a game.** That is game mode: panels hide in fullscreen apps. Turn it off with the "Game mode" switch in settings.
