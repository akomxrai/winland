<p align="center"><img src="docs/icon.png" width="96" alt="Winland"></p>

**[English](README.md) · Русский**

# Winland

> **Экспериментальный проект**: попытка превратить Windows 10/11 в подобие Linux-десктопа (в духе Hyprland и тайловых оболочек): плавающие панели, лаунчер, горячие клавиши, тема из обоев. Проект учебный и в активной разработке, возможны баги; используйте на свой страх и риск.

Написан на **Tauri v2** (Rust + TypeScript, без фреймворков). Системную панель задач Windows Winland скрывает и возвращает при выходе.

## Скриншоты

<p align="center"><img src="docs/screenshots/desktop-dock.jpg" alt="Рабочий стол с баром и доком" width="100%"></p>

| | |
| --- | --- |
| <img src="docs/screenshots/control-center.png" alt="Control Center"><br>Control Center | <img src="docs/screenshots/launcher.png" alt="Лаунчер"><br>Лаунчер |
| <img src="docs/screenshots/music.png" alt="Плеер с текстом песни"><br>Плеер и караоке | <img src="docs/screenshots/weather.png" alt="Погода"><br>Погода |
| <img src="docs/screenshots/calendar.png" alt="Календарь"><br>Календарь | <img src="docs/screenshots/desktop-collapsed.jpg" alt="Свёрнутый док"><br>Док сворачивается в линию |

## Возможности

- **Верхний бар**: часы, календарь, погода, плеер (SMTC) с текстом песен, CPU/RAM, сеть и батарея, раскладка клавиатуры, трей.
- **Нижний док**: закреплённые и запущенные приложения, автоскрытие.
- **Лаунчер** (`Alt+Space` / `Ctrl+Space`, комбинацию можно поменять в настройках): поиск приложений и калькулятор.
- **История буфера обмена** (`Ctrl+Alt+V`): текст, файлы и скриншоты (PrtScn, Win+Shift+S), закрепление, поиск.
- **Control Center**: микшер громкости по приложениям, ночной свет, быстрые настройки, питание.
- **Тема из обоев**: палитра Material You генерируется из текущих обоев и обновляется на лету.
- **Режим игры**: бары прячутся в полноэкранных играх.

## Требования

- Windows 10/11 и Microsoft WebView2 (в Windows 11 уже есть)
- [Node.js](https://nodejs.org/) LTS
- [Rust](https://rustup.rs/) (MSVC toolchain)

## Установка

Подробный пошаговый гайд: **[INSTALL.ru.md](INSTALL.ru.md)** (зависимости, установка, обновление, удаление, решение проблем).

Коротко (сначала поставьте Git, Node.js и Rust, см. [INSTALL.ru.md](INSTALL.ru.md); после установки откройте PowerShell заново):

```powershell
git clone https://github.com/akomxrai/winland.git
cd winland
npm install
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

## Запуск и сборка

```powershell
npm install
powershell -ExecutionPolicy Bypass -File .\run-dev.ps1      # режим разработки
powershell -ExecutionPolicy Bypass -File .\install.ps1      # релизная сборка, ярлыки и автозапуск
powershell -ExecutionPolicy Bypass -File .\pack.ps1         # архив для друга
```

Если системная панель задач пропала после аварийного завершения:

```powershell
powershell -ExecutionPolicy Bypass -File .\restore-taskbar.ps1
```

Выйти из Winland можно кнопкой в настройках (шестерёнка справа в баре). Alt+F4 приложение намеренно не закрывает.

## Структура

| Путь | Что внутри |
| --- | --- |
| `index.html`, `*.html` | страницы окон (бар, док, лаунчер, всплывающие панели) |
| `src/` | TypeScript и CSS интерфейса |
| `src-tauri/src/` | Rust-бэкенд: AppBar, док, аудио, тема, буфер, медиа и др. |
| `share/` | установщик и инструкция для друзей |

## Лицензия

[MIT](LICENSE).
