//! Мелкие утилиты для окна настроек: папка данных, журнал падений, запуск системных инструментов.

use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn data_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("APPDATA").ok_or("переменная APPDATA не задана")?;
    let dir = PathBuf::from(base).join("winland");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Открывает `%APPDATA%\winland` в проводнике.
#[tauri::command]
pub fn open_data_dir() -> Result<(), String> {
    let dir = data_dir()?;
    Command::new("explorer.exe").arg(dir).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Показывает `crash.log` в проводнике; если журнала нет, открывает папку данных.
#[tauri::command]
pub fn open_crash_log() -> Result<(), String> {
    let dir = data_dir()?;
    let log = dir.join("crash.log");
    let mut cmd = Command::new("explorer.exe");
    if log.exists() {
        cmd.arg(format!("/select,{}", log.display()));
    } else {
        cmd.arg(dir);
    }
    cmd.creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Запускает системный инструмент из фиксированного списка.
#[tauri::command]
pub fn launch_tool(id: String) -> Result<(), String> {
    let (exe, args): (&str, &[&str]) = match id.as_str() {
        "taskmgr" => ("taskmgr.exe", &[]),
        "devmgmt" => ("mmc.exe", &["devmgmt.msc"]),
        "services" => ("mmc.exe", &["services.msc"]),
        "diskmgmt" => ("mmc.exe", &["diskmgmt.msc"]),
        "sysinfo" => ("msinfo32.exe", &[]),
        "network" => ("control.exe", &["ncpa.cpl"]),
        "snip" => ("explorer.exe", &["ms-screenclip:"]),
        "winsettings" => ("explorer.exe", &["ms-settings:"]),
        other => return Err(format!("неизвестный инструмент: {other}")),
    };
    Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ()).map_err(|e| format!("не удалось запустить {exe}: {e}"))
}
