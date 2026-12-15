//! Настраиваемые глобальные сочетания клавиш. Лаунчер настраивается отдельно (`settings.rs`),
//! здесь — остальные действия. Назначения лежат в `hotkeys.json`.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, OnceLock, PoisonError},
};

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

/// (идентификатор, название, сочетание по умолчанию).
const ACTIONS: &[(&str, &str, &str)] = &[
    ("clipboard", "История буфера обмена", "Ctrl+Alt+V"),
    ("settings", "Окно настроек Winland", ""),
    ("control_center", "Центр управления (шестерёнка)", ""),
    ("desktop_prev", "Рабочий стол слева", ""),
    ("desktop_next", "Рабочий стол справа", ""),
    ("dashboard_edit", "Расставить карточки дашборда", ""),
    ("tile_left", "Окно: левая половина", "Ctrl+Alt+ArrowLeft"),
    ("tile_right", "Окно: правая половина", "Ctrl+Alt+ArrowRight"),
    ("tile_top", "Окно: верхняя половина", "Ctrl+Alt+ArrowUp"),
    ("tile_bottom", "Окно: нижняя половина", "Ctrl+Alt+ArrowDown"),
    ("tile_full", "Окно: на всю рабочую область", "Ctrl+Alt+Enter"),
    ("tile_center", "Окно: по центру", "Ctrl+Alt+C"),
    ("tile_tl", "Окно: левый верхний угол", "Ctrl+Alt+Q"),
    ("tile_tr", "Окно: правый верхний угол", "Ctrl+Alt+E"),
    ("tile_bl", "Окно: левый нижний угол", "Ctrl+Alt+Z"),
    ("tile_br", "Окно: правый нижний угол", "Ctrl+Alt+X"),
    ("tile_third_1", "Окно: левая треть", "Ctrl+Alt+1"),
    ("tile_third_2", "Окно: средняя треть", "Ctrl+Alt+2"),
    ("tile_third_3", "Окно: правая треть", "Ctrl+Alt+3"),
    ("tile_grid", "Все окна: сетка", "Ctrl+Alt+G"),
    ("tile_master", "Все окна: главное слева, остальные справа", "Ctrl+Alt+M"),
];

/// Сочетание действия: назначенное пользователем или по умолчанию.
fn effective(id: &str, default: &str) -> Option<String> {
    combo(id).or_else(|| Some(default.to_string()).filter(|d| !d.is_empty()))
}

static MAP: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Назначенное пользователем сочетание (если есть).
pub fn combo(action: &str) -> Option<String> {
    MAP.lock().unwrap_or_else(PoisonError::into_inner).get(action).cloned().filter(|c| !c.is_empty())
}

pub fn load(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    let file = dir.join("hotkeys.json");
    if let Some(map) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<BTreeMap<String, String>>(&t).ok()) {
        *MAP.lock().unwrap_or_else(PoisonError::into_inner) = map;
    }
    let _ = FILE.set(file);
}

fn save() {
    let Some(file) = FILE.get() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(&*MAP.lock().unwrap_or_else(PoisonError::into_inner));
    if let Ok(json) = json {
        let _ = std::fs::write(file, json);
    }
}

/// Регистрирует сочетания всех действий, кроме буфера обмена (он регистрируется в `launcher::register_hotkeys`).
pub fn register_extra(app: &AppHandle) {
    let gs = app.global_shortcut();
    for &(id, _, default) in ACTIONS {
        if id == "clipboard" {
            continue;
        }
        let Some(text) = effective(id, default) else { continue };
        match text.parse::<Shortcut>() {
            Ok(sc) => {
                if let Err(e) = gs.register(sc) {
                    eprintln!("[hotkeys] «{text}» ({id}) не зарегистрирована: {e}");
                }
            }
            Err(e) => eprintln!("[hotkeys] не удалось разобрать «{text}» ({id}): {e}"),
        }
    }
}

/// Какое действие соответствует нажатой комбинации.
pub fn action_for(shortcut: &Shortcut) -> Option<&'static str> {
    ACTIONS.iter().filter(|(id, _, _)| *id != "clipboard").find_map(|&(id, _, default)| {
        let sc: Shortcut = effective(id, default)?.parse().ok()?;
        (sc == *shortcut).then_some(id)
    })
}

/// Выполняет действие. Окна создаются на лету, поэтому всё — вне потока событий.
pub fn run(app: &AppHandle, action: &str) {
    let app = app.clone();
    match action {
        "settings" => {
            tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::settings_window::open_settings(app, None).await {
                    eprintln!("[hotkeys] {e}");
                }
            });
        }
        "control_center" => {
            tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::control_center::toggle_control_center(app).await {
                    eprintln!("[hotkeys] {e}");
                }
            });
        }
        "desktop_prev" => {
            std::thread::spawn(|| crate::desktops::switch(-1));
        }
        "desktop_next" => {
            std::thread::spawn(|| crate::desktops::switch(1));
        }
        "dashboard_edit" => crate::dashboard::dashboard_edit(app, true),
        tile if tile.starts_with("tile_") => {
            let tile = tile.to_string();
            std::thread::spawn(move || crate::tiling::run(&app, &tile));
        }
        _ => {}
    }
}

#[derive(Serialize)]
pub struct HotkeyInfo {
    action: &'static str,
    label: &'static str,
    default: &'static str,
    combo: String,
}

fn list() -> Vec<HotkeyInfo> {
    ACTIONS
        .iter()
        .map(|&(id, label, default)| HotkeyInfo { action: id, label, default, combo: combo(id).unwrap_or_default() })
        .collect()
}

#[tauri::command]
pub fn hotkeys_get() -> Vec<HotkeyInfo> {
    list()
}

/// Назначает сочетание (пустая строка — вернуть по умолчанию). Если оно не регистрируется, остаётся прежнее.
#[tauri::command]
pub fn hotkey_set(app: AppHandle, action: String, combo: String) -> Result<Vec<HotkeyInfo>, String> {
    if !ACTIONS.iter().any(|(id, _, _)| *id == action) {
        return Err(format!("неизвестное действие: {action}"));
    }
    let combo = combo.trim().to_string();
    let parsed = if combo.is_empty() {
        None
    } else {
        Some(combo.parse::<Shortcut>().map_err(|e| format!("не удалось разобрать комбинацию «{combo}»: {e}"))?)
    };
    if let Some(sc) = parsed {
        for &(id, _, default) in ACTIONS {
            if id == action {
                continue;
            }
            let other = combo_or_default(id, default);
            if other.is_some_and(|o| o == sc) {
                return Err(format!("«{combo}» уже назначена на другое действие"));
            }
        }
    }
    let old = {
        let mut map = MAP.lock().unwrap_or_else(PoisonError::into_inner);
        let old = map.get(&action).cloned();
        if combo.is_empty() {
            map.remove(&action);
        } else {
            map.insert(action.clone(), combo.clone());
        }
        old
    };
    // Лаунчер и буфер регистрируются заново вместе с остальными.
    let _ = crate::launcher::register_hotkeys(&app);
    let registered = parsed.is_none_or(|sc| app.global_shortcut().is_registered(sc));
    if !registered {
        {
            let mut map = MAP.lock().unwrap_or_else(PoisonError::into_inner);
            match old {
                Some(o) => map.insert(action.clone(), o),
                None => map.remove(&action),
            };
        }
        let _ = crate::launcher::register_hotkeys(&app);
        return Err(format!("«{combo}» занята другой программой или недоступна"));
    }
    save();
    Ok(list())
}

fn combo_or_default(id: &str, default: &str) -> Option<Shortcut> {
    effective(id, default)?.parse().ok()
}
