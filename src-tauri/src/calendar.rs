//! Всплывающее окно мини-календаря: открывается кликом по часам в баре, закрывается при потере фокуса.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager, PhysicalPosition, WindowEvent};

const LABEL: &str = "calendar";
/// Клик по часам сначала убирает фокус у окна (оно скрывается), а затем приходит сам клик.
const REOPEN_GUARD: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct CalState {
    hidden_by_blur: Mutex<Option<Instant>>,
}

/// Скрывать окно при потере фокуса.
pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let handle = app.clone();
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
                let state = handle.state::<CalState>();
                *state.hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

#[tauri::command]
pub async fn toggle_calendar(app: AppHandle) -> Result<(), String> {
    let win = crate::popup::ensure(&app, LABEL)?;

    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }

    let just_hidden = app
        .state::<CalState>()
        .hidden_by_blur
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }

    // По центру основного монитора, сразу под баром (под часами).
    let monitor = app
        .primary_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("основной монитор не найден")?;
    let scale = monitor.scale_factor();
    let size = win.outer_size().map_err(|e| e.to_string())?;
    let x = monitor.position().x + (monitor.size().width as i32 - size.width as i32) / 2;
    let bar_bottom = match app.get_webview_window("bar") {
        Some(bar) => {
            let p = bar.outer_position().map_err(|e| e.to_string())?;
            let s = bar.outer_size().map_err(|e| e.to_string())?;
            p.y + s.height as i32
        }
        None => monitor.position().y + (crate::BAR_HEIGHT * scale).round() as i32,
    };
    // У окна календаря свой внешний отступ 8px — вычитаем.
    let y = bar_bottom - (8.0 * scale).round() as i32;

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn hide_calendar(app: AppHandle) -> Result<(), String> {
    match app.get_webview_window(LABEL) {
        Some(win) => win.hide().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
