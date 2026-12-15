//! Системные эффекты Windows: анимация сворачивания окон и эффекты прозрачности.

use std::ffi::c_void;

use serde::Serialize;
use windows::{
    core::{PCWSTR, w},
    Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{
            ANIMATIONINFO, HWND_BROADCAST, SMTO_ABORTIFHUNG, SPI_GETANIMATION, SPI_SETANIMATION, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW, SystemParametersInfoW, WM_SETTINGCHANGE,
        },
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

#[derive(Serialize)]
pub struct WinFx {
    animations: bool,
    transparency: bool,
    /// Показывать расширения файлов.
    file_ext: bool,
    /// Показывать скрытые файлы.
    hidden_files: bool,
    /// Тёмная тема Windows и приложений.
    dark: bool,
}

/// Рассылает всем окнам `WM_SETTINGCHANGE`, чтобы изменение применилось без перезахода.
fn broadcast(param: PCWSTR) {
    // SAFETY: `param` указывает на статичную строку, завершённую нулём; результат не нужен.
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(param.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
}

fn explorer_value(name: &str) -> Option<u32> {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(ADVANCED).ok()?.get_value::<u32, _>(name).ok()
}

fn set_explorer_value(name: &str, value: u32) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(ADVANCED).map_err(|e| e.to_string())?;
    key.set_value(name, &value).map_err(|e| e.to_string())?;
    broadcast(w!("ShellState"));
    Ok(())
}

fn is_dark() -> bool {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(PERSONALIZE);
    let light = |name: &str| key.as_ref().ok().and_then(|k| k.get_value::<u32, _>(name).ok()).unwrap_or(1);
    light("AppsUseLightTheme") == 0
}

fn set_dark(on: bool) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(PERSONALIZE).map_err(|e| e.to_string())?;
    let v = u32::from(!on);
    key.set_value("AppsUseLightTheme", &v).map_err(|e| e.to_string())?;
    key.set_value("SystemUsesLightTheme", &v).map_err(|e| e.to_string())?;
    broadcast(w!("ImmersiveColorSet"));
    Ok(())
}

fn animations() -> bool {
    let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
    // SAFETY: `info` инициализирована, размер передан в `cbSize` и в `uiParam`.
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some(&mut info as *mut ANIMATIONINFO as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    info.iMinAnimate != 0
}

fn set_animations(on: bool) -> Result<(), String> {
    let mut info = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: i32::from(on) };
    // SAFETY: см. `animations`.
    unsafe {
        SystemParametersInfoW(
            SPI_SETANIMATION,
            info.cbSize,
            Some(&mut info as *mut ANIMATIONINFO as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| e.to_string())
    }
}

fn transparency() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(PERSONALIZE)
        .and_then(|k| k.get_value::<u32, _>("EnableTransparency"))
        .map(|v| v != 0)
        .unwrap_or(true)
}

fn set_transparency(on: bool) -> Result<(), String> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(PERSONALIZE).map_err(|e| e.to_string())?;
    key.set_value("EnableTransparency", &u32::from(on)).map_err(|e| e.to_string())?;
    broadcast(w!("ImmersiveColorSet"));
    Ok(())
}

#[tauri::command]
pub fn winfx_get() -> WinFx {
    WinFx {
        animations: animations(),
        transparency: transparency(),
        file_ext: explorer_value("HideFileExt") == Some(0),
        hidden_files: explorer_value("Hidden") == Some(1),
        dark: is_dark(),
    }
}

#[tauri::command]
pub fn winfx_set(key: String, value: bool) -> Result<WinFx, String> {
    match key.as_str() {
        "animations" => set_animations(value)?,
        "transparency" => set_transparency(value)?,
        "file_ext" => set_explorer_value("HideFileExt", u32::from(!value))?,
        "hidden_files" => set_explorer_value("Hidden", if value { 1 } else { 2 })?,
        "dark" => set_dark(value)?,
        other => return Err(format!("неизвестный параметр: {other}")),
    }
    Ok(winfx_get())
}
