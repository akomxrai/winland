//! Резервная копия настроек: один файл `winland-backup.json` на рабочем столе.
//! В неё входят настройки оболочки, дашборда и расположение карточек. Секрет osu! в копию не попадает.

use std::{fs, path::PathBuf};

use serde::Serialize;
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Manager};

/// Файлы настроек в папке приложения (без расширения `.json`).
const FILES: [&str; 2] = ["settings", "dashboard"];

fn target() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let desktop = home.join("Desktop");
    let dir = if desktop.is_dir() { desktop } else { home };
    dir.join("winland-backup.json")
}

fn read_json(path: &PathBuf) -> Option<Value> {
    fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// Сохраняет копию; `layout` — JSON с расположением карточек из окна центра управления.
#[tauri::command]
pub fn backup_export(app: AppHandle, layout: String) -> Result<String, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    let mut bundle = Map::new();
    bundle.insert("version".into(), json!(1));
    for name in FILES {
        let mut value = read_json(&dir.join(format!("{name}.json"))).unwrap_or(Value::Null);
        if let Some(obj) = value.as_object_mut() {
            obj.remove("osu_client_secret");
        }
        bundle.insert(name.into(), value);
    }
    bundle.insert("layout".into(), serde_json::from_str(&layout).unwrap_or(Value::Null));
    let path = target();
    let text = serde_json::to_string_pretty(&Value::Object(bundle)).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("не удалось записать {}: {e}", path.display()))?;
    Ok(path.display().to_string())
}

#[derive(Serialize)]
pub struct ImportResult {
    path: String,
    /// JSON с расположением карточек (может быть `null`).
    layout: String,
}

/// Читает копию и заменяет файлы настроек. Применяются они после перезапуска Winland.
#[tauri::command]
pub fn backup_import(app: AppHandle) -> Result<ImportResult, String> {
    let path = target();
    let text = fs::read_to_string(&path).map_err(|_| format!("файл не найден: {}", path.display()))?;
    let bundle: Value = serde_json::from_str(&text).map_err(|_| "файл копии повреждён".to_string())?;
    if bundle.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err("неизвестный формат копии".into());
    }
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for name in FILES {
        let Some(mut value) = bundle.get(name).filter(|v| v.is_object()).cloned() else { continue };
        let file = dir.join(format!("{name}.json"));
        // секрет osu! в копии нет — оставляем текущий
        if name == "dashboard" {
            if let Some(secret) = read_json(&file).and_then(|v| v.get("osu_client_secret").cloned()) {
                value["osu_client_secret"] = secret;
            }
        }
        let out = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        fs::write(&file, out).map_err(|e| e.to_string())?;
    }
    let layout = bundle.get("layout").cloned().unwrap_or(Value::Null).to_string();
    Ok(ImportResult { path: path.display().to_string(), layout })
}
