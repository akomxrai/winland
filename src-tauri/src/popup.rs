//! Всплывающие окна (Control Center, календарь, трей, погода, музыка, буфер обмена, настройки, предпросмотр дока).
//! В `tauri.conf.json` у них стоит `"create": false`: окна создаются в фоне сразу после запуска (`prewarm`)
//! и больше не уничтожаются, поэтому открываются мгновенно. Цена: каждое окно WebView2 занимает несколько десятков МБ.

use std::{thread, time::Duration};

use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

/// Окна, которые создаются по описанию из конфигурации.
const LAZY: &[&str] = &["control_center", "settings", "clipboard", "music", "calendar", "weather", "tray_popup", "dock_preview"];

/// Возвращает окно, создавая его из `tauri.conf.json`, если его ещё нет.
/// Вызывать из async-команд или потоков, но не из синхронных команд (на Windows это блокирует цикл событий).
pub fn ensure(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    if let Some(win) = app.get_webview_window(label) {
        return Ok(win);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == label)
        .cloned()
        .ok_or_else(|| format!("окно {label} не найдено в tauri.conf.json"))?;
    let win = WebviewWindowBuilder::from_config(app, &config)
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    // Обработчик «скрыть при потере фокуса» у каждого модуля свой.
    match label {
        "control_center" => crate::control_center::init(app),
        "calendar" => crate::calendar::init(app),
        "tray_popup" => crate::tray_popup::init(app),
        "weather" => crate::weather::init(app),
        "music" => crate::media::init(app),
        "clipboard" => crate::clipboard::init(app),
        "settings" => crate::settings_window::init(app),
        _ => {}
    }
    Ok(win)
}

/// Создаёт все всплывающие окна в фоне (скрытыми), чтобы первое открытие не ждало загрузки страницы.
pub fn prewarm(app: AppHandle) {
    let _ = thread::Builder::new().name("popup-prewarm".into()).spawn(move || {
        thread::sleep(Duration::from_secs(3)); // даём бару и доку загрузиться первыми
        for label in LAZY {
            if let Err(e) = ensure(&app, label) {
                eprintln!("[popup] не удалось подготовить окно {label}: {e}");
            }
            thread::sleep(Duration::from_millis(250));
        }
    });
}
