<p align="center"><img src="docs/icon.png" width="96" alt="Winland"></p>

**[English](README.md) · Русский**

# Winland

> **Экспериментальный проект**: попытка превратить Windows 10/11 в подобие Linux-десктопа (в духе Hyprland и тайловых оболочек): плавающие панели, лаунчер, горячие клавиши, тема из обоев. Проект учебный и в активной разработке, возможны баги; используйте на свой страх и риск.

Написан на **Tauri v2** (Rust + TypeScript, без фреймворков). Системную панель задач Windows Winland скрывает и возвращает при выходе.

## Скриншоты

<p align="center"><img src="docs/screenshots/desktop-dashboard.jpg" alt="Рабочий стол с баром и дашбордом на обоях" width="100%"></p>

| | |
| --- | --- |
| <img src="docs/screenshots/control-center.png" alt="Control Center"><br>Control Center с микшером по приложениям | <img src="docs/screenshots/dock-preview.png" alt="Предпросмотр окон в доке"><br>Док с предпросмотром окон (клик сворачивает) |
| <img src="docs/screenshots/settings-profile.png" alt="Настройки: профиль"><br>Настройки: профиль | <img src="docs/screenshots/settings-dashboard.png" alt="Настройки: дашборд"><br>Настройки: дашборд на обоях |

<p align="center"><img src="docs/screenshots/appearance.jpg" alt="Выбор цвета акцента" width="100%"><br>Цвет акцента: RGB, пресеты и свои цвета</p>

## Возможности

- **Верхний бар**: часы, календарь, погода, плеер (SMTC) с текстом песен, CPU/RAM, сеть и батарея, раскладка клавиатуры, трей.
- **Нижний док**: закреплённые и запущенные приложения, автоскрытие.
- **Лаунчер** (`Alt+Space` / `Ctrl+Space`, комбинацию можно поменять в настройках): поиск приложений и калькулятор.
- **История буфера обмена** (`Ctrl+Alt+V`): текст, файлы и скриншоты (PrtScn, Win+Shift+S), закрепление, поиск.
- **Control Center**: микшер громкости по приложениям, ночной свет, быстрые настройки, питание.
- **Тема из обоев**: палитра Material You генерируется из текущих обоев и обновляется на лету.
- **Цвет акцента**: свой цвет (RGB, оттенок, пресеты, сохранённые слоты) или цвет из обоев.
- **Дашборд на обоях**: карточки osu!, GitHub и времени за ПК прямо на рабочем столе.
- **Окно настроек**: профиль, инструменты, оформление, горячие клавиши, копия и обновления.
- **Автообновление**: Winland сам находит новые релизы на GitHub и устанавливает их.
- **Режим игры**: бары прячутся в полноэкранных играх.

## Требования

- Windows 10/11 и Microsoft WebView2 (в Windows 11 уже есть)
- [Node.js](https://nodejs.org/) LTS
- [Rust](https://rustup.rs/) (MSVC toolchain)

## Установка

**Проще всего:** скачайте `Winland_<версия>_x64-setup.exe` из [Releases](https://github.com/akomxrai/winland/releases), запустите и откройте Winland из меню «Пуск». Следующие версии поставятся сами.

Сборка из исходников, подробный пошаговый гайд: **[INSTALL.ru.md](docs/INSTALL.ru.md)** (зависимости, установка, обновление, удаление, решение проблем).

Коротко (сначала поставьте Git, Node.js и Rust, см. [INSTALL.ru.md](docs/INSTALL.ru.md); после установки откройте PowerShell заново):

```powershell
git clone https://github.com/akomxrai/winland.git
cd winland
npm install
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

## Запуск и сборка

```powershell
npm install
powershell -ExecutionPolicy Bypass -File .\scripts\run-dev.ps1      # режим разработки
powershell -ExecutionPolicy Bypass -File .\scripts\install.ps1      # релизная сборка, ярлыки и автозапуск
npm run installer                                           # Winland_<версия>_x64-setup.exe появится в папке проекта
```

Если системная панель задач пропала после аварийного завершения:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\restore-taskbar.ps1
```

Выйти из Winland можно кнопкой в настройках (шестерёнка справа в баре). Alt+F4 приложение намеренно не закрывает.

## Структура

| Путь | Что внутри |
| --- | --- |
| `index.html`, `*.html` | страницы окон (бар, док, лаунчер, всплывающие панели) |
| `src/` | TypeScript и CSS интерфейса |
| `src-tauri/src/` | Rust-бэкенд: AppBar, док, аудио, тема, буфер, медиа и др. |
| `src-tauri/windows/` | хуки установщика NSIS |
| `scripts/` | скрипты сборки, запуска и возврата панели задач |
| `docs/` | инструкции по установке, скриншоты |

## Лицензия

[MIT](LICENSE).
