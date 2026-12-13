//! Редкие всплывающие окна (Control Center, календарь, трей, погода, музыка) создаются по требованию
//! и уничтожаются через `IDLE` после скрытия: каждое окно WebView2 держит свои процессы и десятки МБ.
//! В `tauri.conf.json` у них стоит `"create": false`. Лаунчер, бар и док живут постоянно.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

/// Окна, которые создаются лениво.
const LAZY: &[&str] = &["control_center", "calendar", "tray_popup", "weather", "music", "clipboard"];
/// Сколько скрытое окно живёт до уничтожения (повторное открытие за это время мгновенное).
const IDLE: Duration = Duration::from_secs(45);

fn seen() -> &'static Mutex<HashMap<String, Instant>> {
    static SEEN: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    SEEN.get_or_init(|| Mutex::new(HashMap::new()))
}

fn touch(label: &str) {
    seen().lock().unwrap().insert(label.to_string(), Instant::now());
}

/// Возвращает окно, создавая его из `tauri.conf.json`, если его ещё нет.
/// Вызывать из async-команд или потоков, но не из синхронных команд (на Windows это блокирует цикл событий).
pub fn ensure(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    touch(label);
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
        _ => {}
    }
    Ok(win)
}

/// Фоновый сторож: уничтожает давно скрытые всплывающие окна.
pub fn spawn_janitor(app: AppHandle) {
    let _ = thread::Builder::new().name("popup-janitor".into()).spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(10));
            for label in LAZY {
                let Some(win) = app.get_webview_window(label) else { continue };
                if win.is_visible().unwrap_or(false) {
                    touch(label);
                    continue;
                }
                let idle = seen().lock().unwrap().get(*label).is_none_or(|t| t.elapsed() >= IDLE);
                if idle {
                    let _ = win.destroy();
                }
            }
        }
    });
}
