//! Окно «Настройки»: открывается по центру экрана, не двигается и закрывается, если кликнуть мимо него.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WindowEvent};

const LABEL: &str = "settings";
/// Сразу после показа окно может на миг получить и потерять фокус; в эти миллисекунды потерю игнорируем.
const SHOW_GRACE: Duration = Duration::from_millis(400);

static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Скрывать окно при потере фокуса (вызывается при создании окна).
pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let fresh = SHOWN_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some_and(|t| t.elapsed() < SHOW_GRACE);
            if !fresh && w.is_visible().unwrap_or(false) {
                let _ = w.hide();
            }
        }
    });
}

/// Открывает окно по центру главного монитора; `page` — страница (по умолчанию «Профиль»).
#[tauri::command]
pub async fn open_settings(app: AppHandle, page: Option<String>) -> Result<(), String> {
    let fresh = app.get_webview_window(LABEL).is_none();
    let win = crate::popup::ensure(&app, LABEL)?;
    if let Ok(Some(monitor)) = app.primary_monitor() {
        if let Ok(size) = win.outer_size() {
            let pos = monitor.position();
            let m = monitor.size();
            let x = pos.x + (m.width as i32 - size.width as i32) / 2;
            let y = pos.y + (m.height as i32 - size.height as i32) / 2;
            let _ = win.set_position(PhysicalPosition::new(x, y));
        }
    }
    if let Some(cc) = app.get_webview_window("control_center") {
        let _ = cc.hide();
    }
    *SHOWN_AT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
    win.show().map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())?;
    let page = page.unwrap_or_else(|| "profile".to_string());
    // Только что созданное окно ещё грузит страницу: событие отправляем чуть позже, когда оно начнёт слушать.
    let handle = app.clone();
    std::thread::spawn(move || {
        if fresh {
            std::thread::sleep(Duration::from_millis(600));
        }
        let _ = handle.emit("settings-page", page);
    });
    Ok(())
}

#[tauri::command]
pub async fn close_settings(app: AppHandle) -> Result<(), String> {
    match app.get_webview_window(LABEL) {
        Some(win) => win.hide().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
