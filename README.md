<p align="center"><img src="docs/icon.png" width="96" alt="Winland"></p>

# Winland

**English · [Русский](README.ru.md)**

> **Experimental project**: an attempt to turn Windows 10/11 into something that feels like a Linux desktop (Hyprland-style tiling shells): floating panels, a launcher, hotkeys and a wallpaper-driven theme. It is a hobby project under active development. Expect bugs and use it at your own risk.

Built with **Tauri v2** (Rust + vanilla TypeScript). Winland hides the stock Windows taskbar and restores it on exit.

## Screenshots

<p align="center"><img src="docs/screenshots/desktop-dock.jpg" alt="Desktop with bar and dock" width="100%"></p>

| | |
| --- | --- |
| <img src="docs/screenshots/control-center.png" alt="Control Center"><br>Control Center | <img src="docs/screenshots/launcher.png" alt="Launcher"><br>Launcher |
| <img src="docs/screenshots/music.png" alt="Player with synced lyrics"><br>Player with synced lyrics | <img src="docs/screenshots/weather.png" alt="Weather"><br>Weather |
| <img src="docs/screenshots/calendar.png" alt="Calendar"><br>Calendar | <img src="docs/screenshots/desktop-collapsed.jpg" alt="Collapsed dock"><br>Dock collapses to a line |

> The interface is currently in Russian. Localization is planned.

## Features

- **Top bar**: clock, calendar, weather, media player (SMTC) with synced lyrics, CPU/RAM, network and battery, keyboard layout, system tray.
- **Bottom dock**: pinned and running apps, auto-hide.
- **Launcher** (`Alt+Space` / `Ctrl+Space`, rebindable in settings): app search and a calculator.
- **Clipboard history** (`Ctrl+Alt+V`): text, files and screenshots (PrtScn, Win+Shift+S), pinning, search.
- **Control Center**: per-app volume mixer, night light, quick settings, power menu.
- **Wallpaper theme**: a Material You palette is generated from your current wallpaper and updates live.
- **Game mode**: bars hide while a fullscreen game is running.

## Install

Full step-by-step guide: **[INSTALL.md](INSTALL.md)** (dependencies, install, update, uninstall, troubleshooting).

In short (install Git, Node.js and Rust first, see [INSTALL.md](INSTALL.md); reopen PowerShell afterwards):

```powershell
git clone https://github.com/akomxrai/winland.git
cd winland
npm install
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

You need Windows 10/11, [Node.js](https://nodejs.org/) LTS, [Rust](https://rustup.rs/) (MSVC toolchain) and WebView2 (preinstalled on Windows 11).

## Development

```powershell
powershell -ExecutionPolicy Bypass -File .\run-dev.ps1      # dev mode
powershell -ExecutionPolicy Bypass -File .\install.ps1      # release build, shortcuts, autostart
powershell -ExecutionPolicy Bypass -File .\pack.ps1         # zip to share with a friend
```

If the Windows taskbar is missing after a crash:

```powershell
powershell -ExecutionPolicy Bypass -File .\restore-taskbar.ps1
```

To quit Winland, use the button in settings (gear icon on the right of the bar). Alt+F4 intentionally does not close it.

## Project layout

| Path | Contents |
| --- | --- |
| `index.html`, `*.html` | window pages (bar, dock, launcher, popups) |
| `src/` | interface TypeScript and CSS |
| `src-tauri/src/` | Rust backend: AppBar, dock, audio, theme, clipboard, media and more |
| `share/` | installer and instructions for friends |

## License

[MIT](LICENSE)
