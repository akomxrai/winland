<p align="center"><img src="docs/icon.png" width="96" alt="Winland"></p>

# Winland

**English · [Русский](README.ru.md)**

> **Experimental project**: an attempt to turn Windows 10/11 into something that feels like a Linux desktop (Hyprland-style tiling shells): floating panels, a launcher, hotkeys and a wallpaper-driven theme. It is a hobby project under active development. Expect bugs and use it at your own risk.

Built with **Tauri v2** (Rust + vanilla TypeScript). Winland hides the stock Windows taskbar and restores it on exit.

## Screenshots

<p align="center"><img src="docs/screenshots/desktop-dashboard.jpg" alt="Desktop with bar and wallpaper dashboard" width="100%"></p>

| | |
| --- | --- |
| <img src="docs/screenshots/control-center.png" alt="Control Center"><br>Control Center with per-app volume mixer | <img src="docs/screenshots/dock-preview.png" alt="Dock window preview"><br>Dock with window previews (click to minimize) |
| <img src="docs/screenshots/settings-profile.png" alt="Settings: profile"><br>Settings: profile | <img src="docs/screenshots/settings-dashboard.png" alt="Settings: dashboard"><br>Settings: wallpaper dashboard |

<p align="center"><img src="docs/screenshots/appearance.jpg" alt="Accent color picker" width="100%"><br>Accent color: RGB, presets and saved colors</p>

> The interface is currently in Russian. Localization is planned.

## Features

- **Top bar**: clock, calendar, weather, media player (SMTC) with synced lyrics, CPU/RAM, network and battery, keyboard layout, system tray.
- **Bottom dock**: pinned and running apps, auto-hide.
- **Launcher** (`Alt+Space` / `Ctrl+Space`, rebindable in settings): app search and a calculator.
- **Clipboard history** (`Ctrl+Alt+V`): text, files and screenshots (PrtScn, Win+Shift+S), pinning, search.
- **Control Center**: per-app volume mixer, night light, quick settings, power menu.
- **Wallpaper theme**: a Material You palette is generated from your current wallpaper and updates live.
- **Accent color**: pick your own color (RGB, hue, presets, saved slots) or follow the wallpaper.
- **Wallpaper dashboard**: osu!, GitHub and screen-time cards right on the desktop.
- **Settings window**: profile, tools, appearance, hotkeys, backup and updates.
- **Self-updating**: Winland finds new releases on GitHub and installs them for you.
- **Game mode**: bars hide while a fullscreen game is running.

## Install

**Easiest:** download `Winland_<version>_x64-setup.exe` from [Releases](https://github.com/akomxrai/winland/releases), run it and launch Winland from the Start menu. Later versions install themselves.

Build from source, full step-by-step guide: **[INSTALL.md](docs/INSTALL.md)** (dependencies, install, update, uninstall, troubleshooting).

In short (install Git, Node.js and Rust first, see [INSTALL.md](docs/INSTALL.md); reopen PowerShell afterwards):

```powershell
git clone https://github.com/akomxrai/winland.git
cd winland
npm install
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

You need Windows 10/11, [Node.js](https://nodejs.org/) LTS, [Rust](https://rustup.rs/) (MSVC toolchain) and WebView2 (preinstalled on Windows 11).

## Development

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\run-dev.ps1      # dev mode
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1      # release build, shortcuts, autostart
npm run installer                                           # Winland_<version>_x64-setup.exe appears in the project folder
```

If the Windows taskbar is missing after a crash:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\restore-taskbar.ps1
```

To quit Winland, use the button in settings (gear icon on the right of the bar). Alt+F4 intentionally does not close it.

## Project layout

| Path | Contents |
| --- | --- |
| `index.html`, `*.html` | window pages (bar, dock, launcher, popups) |
| `src/` | interface TypeScript and CSS |
| `src-tauri/src/` | Rust backend: AppBar, dock, audio, theme, clipboard, media and more |
| `src-tauri/windows/` | NSIS installer hooks |
| `scripts/` | build, dev-run and taskbar restore scripts |
| `docs/` | install guides, screenshots |

## License

[MIT](LICENSE)
