//! Настройки оболочки (меню-шестерёнка): переключатели, автозапуск, быстрые ссылки на параметры Windows.
//! Значения живут в атомиках — потоки дока и игрового режима читают их без блокировок;
//! на диск пишем `settings.json` в папке конфигурации приложения.

use std::{
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{PCWSTR, w},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

static DOCK_AUTOHIDE: AtomicBool = AtomicBool::new(true);
static GAME_MODE: AtomicBool = AtomicBool::new(true);
static FILE: OnceLock<PathBuf> = OnceLock::new();
/// Комбинация открытия лаунчера, например `Ctrl+Shift+K`. `None` — по умолчанию (Alt+Space и Ctrl+Space).
static HOTKEY: Mutex<Option<String>> = Mutex::new(None);

/// Выбранная пользователем комбинация лаунчера.
pub fn launcher_hotkey() -> Option<String> {
    HOTKEY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Winland";
/// Имя записи автозапуска до переименования.
const OLD_RUN_VALUE: &str = "Serpantinum";

/// Автоскрытие нижнего дока включено.
pub fn dock_autohide() -> bool {
    DOCK_AUTOHIDE.load(Ordering::Relaxed)
}

/// Режим игры (прятать бары в полноэкранных играх) включён.
pub fn game_mode() -> bool {
    GAME_MODE.load(Ordering::Relaxed)
}

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(default = "yes")]
    dock_autohide: bool,
    #[serde(default = "yes")]
    game_mode: bool,
    #[serde(default)]
    launcher_hotkey: Option<String>,
}
fn yes() -> bool {
    true
}

#[derive(Serialize)]
pub struct SettingsView {
    dock_autohide: bool,
    game_mode: bool,
    autostart: bool,
    /// Пустая строка — комбинации по умолчанию.
    launcher_hotkey: String,
}

/// Читает `settings.json`. Вызывать в начале `setup`, до запуска потоков дока и игрового режима.
pub fn load(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let file = dir.join("settings.json");
    if let Some(s) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Stored>(&t).ok()) {
        DOCK_AUTOHIDE.store(s.dock_autohide, Ordering::Relaxed);
        GAME_MODE.store(s.game_mode, Ordering::Relaxed);
        *HOTKEY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s.launcher_hotkey.filter(|h| !h.trim().is_empty());
    }
    let _ = FILE.set(file);
}

fn save() {
    let Some(file) = FILE.get() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let stored = Stored { dock_autohide: dock_autohide(), game_mode: game_mode(), launcher_hotkey: launcher_hotkey() };
    if let Ok(json) = serde_json::to_string_pretty(&stored) {
        if let Err(e) = std::fs::write(file, json) {
            eprintln!("[settings] не удалось сохранить настройки: {e}");
        }
    }
}

fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE).or_else(|_| k.get_value::<String, _>(OLD_RUN_VALUE)))
        .is_ok()
}

fn set_autostart(on: bool) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
    let _ = key.delete_value(OLD_RUN_VALUE); // запись прежнего названия указывала бы на старый exe
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(RUN_VALUE, &format!("\"{}\"", exe.display())).map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_VALUE) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other.map_err(|e| e.to_string()),
        }
    }
}

fn view() -> SettingsView {
    SettingsView {
        dock_autohide: dock_autohide(),
        game_mode: game_mode(),
        autostart: autostart_enabled(),
        launcher_hotkey: launcher_hotkey().unwrap_or_default(),
    }
}

#[tauri::command]
pub fn settings_get() -> SettingsView {
    view()
}

#[tauri::command]
pub fn settings_set(key: String, value: bool) -> Result<SettingsView, String> {
    match key.as_str() {
        "dock_autohide" => DOCK_AUTOHIDE.store(value, Ordering::Relaxed),
        "game_mode" => GAME_MODE.store(value, Ordering::Relaxed),
        "autostart" => set_autostart(value)?,
        other => return Err(format!("неизвестная настройка: {other}")),
    }
    save();
    Ok(view())
}

/// Меняет комбинацию открытия лаунчера. Пустая строка — вернуть Alt+Space / Ctrl+Space.
/// Если новая комбинация не регистрируется (занята или неверна), остаётся прежняя.
#[tauri::command]
pub fn launcher_hotkey_set(app: AppHandle, combo: String) -> Result<SettingsView, String> {
    let new = Some(combo.trim().to_string()).filter(|c| !c.is_empty());
    let old = std::mem::replace(&mut *HOTKEY.lock().unwrap_or_else(std::sync::PoisonError::into_inner), new);
    if let Err(e) = crate::launcher::register_hotkeys(&app) {
        *HOTKEY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = old;
        let _ = crate::launcher::register_hotkeys(&app);
        return Err(e);
    }
    save();
    Ok(view())
}

/// На время записи новой комбинации хоткеи снимаются, чтобы нажатие не открывало лаунчер.
#[tauri::command]
pub fn launcher_hotkey_capture(app: AppHandle, on: bool) {
    if on {
        use tauri_plugin_global_shortcut::GlobalShortcutExt;
        let _ = app.global_shortcut().unregister_all();
    } else if let Err(e) = crate::launcher::register_hotkeys(&app) {
        eprintln!("[launcher] {e}");
    }
}

/// Открывает страницу «Параметров Windows». Принимаются только известные страницы.
#[tauri::command]
pub fn open_system_settings(page: String) -> Result<(), String> {
    let uri = match page.as_str() {
        "wifi" => "ms-settings:network-wifi",
        "network" => "ms-settings:network",
        "bluetooth" => "ms-settings:bluetooth",
        "display" => "ms-settings:display",
        "sound" => "ms-settings:sound",
        "power" => "ms-settings:powersleep",
        "personalization" => "ms-settings:personalization-background",
        "apps" => "ms-settings:appsfeatures",
        "update" => "ms-settings:windowsupdate",
        "home" => "ms-settings:",
        other => return Err(format!("неизвестная страница настроек: {other}")),
    };
    let wide: Vec<u16> = uri.encode_utf16().chain(Some(0)).collect();
    let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    let code = r.0 as isize;
    if code > 32 { Ok(()) } else { Err(format!("не удалось открыть «{uri}» (код {code})")) }
}

/// Завершает оболочку штатно: сработает `RunEvent::Exit` — вернётся системная панель задач.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
