//! Окно лаунчера: Alt+Space, поиск приложений, встроенный калькулятор.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Manager, PhysicalPosition, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use crate::{apps::AppIndex, calc, dock::Dock};

const LABEL: &str = "launcher";
/// Защита от мгновенного повторного открытия сразу после закрытия по потере фокуса.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct LauncherState {
    hidden_by_blur: Mutex<Option<Instant>>,
}

#[derive(Serialize)]
pub struct QueryResult {
    /// Результат вычисления, если запрос — выражение.
    calc: Option<String>,
    hits: Vec<Hit>,
}

#[derive(Serialize)]
pub struct Hit {
    name: String,
    path: String,
    /// Уже закреплено на панели.
    pinned: bool,
}

/// (Пере)регистрирует глобальные хоткеи лаунчера: выбранную в настройках комбинацию
/// или, по умолчанию, Ctrl+Space и Alt+Space.
pub fn register_hotkeys(app: &AppHandle) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    if let Err(e) = gs.register(crate::clipboard::hotkey()) {
        eprintln!("[clipboard] не удалось зарегистрировать Ctrl+Alt+V: {e}");
    }
    let result = match crate::settings::launcher_hotkey() {
        Some(text) => {
            let sc: Shortcut = text.parse().map_err(|e| format!("не удалось разобрать комбинацию «{text}»: {e}"))?;
            gs.register(sc).map_err(|e| format!("«{text}» занята другой программой или недоступна: {e}"))
        }
        None => {
            for (sc, name) in [
                (Shortcut::new(Some(Modifiers::CONTROL), Code::Space), "Ctrl+Space"),
                (Shortcut::new(Some(Modifiers::ALT), Code::Space), "Alt+Space"),
            ] {
                if let Err(e) = gs.register(sc) {
                    // Комбинация занята другой программой — остальной шелл должен работать.
                    eprintln!("[launcher] не удалось зарегистрировать {name}: {e}");
                }
            }
            Ok(())
        }
    };
    crate::hotkeys::register_extra(app);
    result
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
                let state = handle.state::<LauncherState>();
                *state.hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

/// Показать/скрыть лаунчер (вызывается глобальным хоткеем).
pub fn toggle(app: &AppHandle) -> Result<(), String> {
    let win = app
        .get_webview_window(LABEL)
        .ok_or("окно launcher не найдено в tauri.conf.json")?;

    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }

    let just_hidden = app
        .state::<LauncherState>()
        .hidden_by_blur
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }

    // По центру основного монитора, в верхней трети.
    let monitor = app
        .primary_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("основной монитор не найден")?;
    let size = win.outer_size().map_err(|e| e.to_string())?;
    let x = monitor.position().x + (monitor.size().width as i32 - size.width as i32) / 2;
    let y = monitor.position().y + (monitor.size().height as f64 * 0.16) as i32;

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn launcher_query(index: State<AppIndex>, dock: State<Dock>, query: String) -> QueryResult {
    index.rescan_if_stale();
    let calc = calc::evaluate(&query);
    let pinned = dock.pinned_paths();
    let hits = if calc.is_some() {
        Vec::new()
    } else {
        index
            .query(&query)
            .into_iter()
            .map(|e| Hit {
                pinned: pinned.iter().any(|p| p.eq_ignore_ascii_case(&e.path)),
                name: e.name,
                path: e.path,
            })
            .collect()
    };
    QueryResult { calc, hits }
}

#[tauri::command]
pub fn launcher_launch(app: AppHandle, index: State<AppIndex>, path: String) -> Result<(), String> {
    index.launch(&path)?;
    hide_launcher(app)
}

/// Кнопка-логотип в баре (аналог «Пуска»): то же, что Alt+Space.
#[tauri::command]
pub fn toggle_launcher(app: AppHandle) -> Result<(), String> {
    toggle(&app)
}

#[tauri::command]
pub fn hide_launcher(app: AppHandle) -> Result<(), String> {
    match app.get_webview_window(LABEL) {
        Some(win) => win.hide().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
