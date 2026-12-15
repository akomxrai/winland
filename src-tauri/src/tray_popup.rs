//! Всплывающая панель трея: открывается шевроном в баре, закрывается при потере фокуса.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WindowEvent};

const LABEL: &str = "tray_popup";
const REOPEN_GUARD: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct PopupState {
    hidden_by_blur: Mutex<Option<Instant>>,
    /// Центр шеврона по X, физические px.
    anchor_x: Mutex<i32>,
}

pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let handle = app.clone();
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
                *handle.state::<PopupState>().hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

pub fn hide(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}

/// Ставит окно под шевроном: по центру от него, но в пределах монитора.
fn reposition(app: &AppHandle) -> Result<(), String> {
    let win = app.get_webview_window(LABEL).ok_or("окно tray_popup не найдено")?;
    let monitor = app.primary_monitor().map_err(|e| e.to_string())?.ok_or("основной монитор не найден")?;
    let scale = monitor.scale_factor();
    let size = win.outer_size().map_err(|e| e.to_string())?;
    // Страница могла позвать команду раньше, чем создано состояние, — тогда просто ничего не делаем.
    let Some(state) = app.try_state::<PopupState>() else { return Ok(()) };
    let anchor = *state.anchor_x.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    let left = monitor.position().x;
    let right = left + monitor.size().width as i32;
    let x = (anchor - size.width as i32 / 2).clamp(left, (right - size.width as i32).max(left));
    let bar_bottom = match app.get_webview_window("bar") {
        Some(bar) => {
            let p = bar.outer_position().map_err(|e| e.to_string())?;
            let s = bar.outer_size().map_err(|e| e.to_string())?;
            p.y + s.height as i32
        }
        None => monitor.position().y + (crate::BAR_HEIGHT * scale).round() as i32,
    };
    // У окна свой внешний отступ 8px — вычитаем.
    let y = bar_bottom - (8.0 * scale).round() as i32;
    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_tray_popup(app: AppHandle, anchor_x: i32) -> Result<(), String> {
    let win = crate::popup::ensure(&app, LABEL)?;
    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }
    let state = app.state::<PopupState>();
    let just_hidden = state.hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }
    *state.anchor_x.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = anchor_x;
    reposition(&app)?;
    win.show().map_err(|e| e.to_string())?;
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

/// Страница сообщает нужный размер (логические px, вместе с отступом 8px под тень).
#[tauri::command]
pub async fn tray_popup_resize(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    let win = app.get_webview_window(LABEL).ok_or("окно tray_popup не найдено")?;
    win.set_size(LogicalSize::new(width.max(80.0), height.max(60.0))).map_err(|e| e.to_string())?;
    reposition(&app)
}

#[tauri::command]
pub async fn hide_tray_popup(app: AppHandle) {
    hide(&app);
}
