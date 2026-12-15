//! Виртуальные рабочие столы Windows: количество и текущий читаются из реестра,
//! переключение — комбинацией Win+Ctrl+←/→ (официального API для этого нет).

use std::{ffi::c_void, sync::Mutex, thread, time::Duration};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows::{
    core::GUID,
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
                VK_CONTROL, VK_LEFT, VK_LWIN, VK_RIGHT,
            },
            Shell::{IVirtualDesktopManager, VirtualDesktopManager},
            WindowsAndMessaging::GetForegroundWindow,
        },
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

use crate::dock::Dock;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Desktops {
    count: usize,
    current: usize,
}

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

/// Последнее известное состояние: запасной вариант, когда определить текущий стол не удалось.
static STATE: Mutex<Option<Desktops>> = Mutex::new(None);

type Id = [u8; 16];

fn guid_bytes(g: &GUID) -> Id {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    b
}

/// Список рабочих столов (по порядку) и текущий по данным реестра. Текущий в реестре обновляется
/// не всегда, поэтому он только запасной.
fn registry() -> Option<(Vec<Id>, Option<Id>)> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut paths = vec![format!(r"{EXPLORER}\VirtualDesktops")];
    if let Ok(sessions) = hkcu.open_subkey(format!(r"{EXPLORER}\SessionInfo")) {
        for name in sessions.enum_keys().flatten() {
            paths.push(format!(r"{EXPLORER}\SessionInfo\{name}\VirtualDesktops"));
        }
    }
    for path in paths {
        let Ok(key) = hkcu.open_subkey(&path) else { continue };
        let Ok(raw) = key.get_raw_value("VirtualDesktopIDs") else { continue };
        let bytes: &[u8] = &raw.bytes[..];
        if bytes.len() < 16 {
            continue;
        }
        let ids: Vec<Id> = bytes.chunks_exact(16).filter_map(|c| c.try_into().ok()).collect();
        let current = key.get_raw_value("CurrentVirtualDesktop").ok().and_then(|v| Id::try_from(&v.bytes[..]).ok());
        return Some((ids, current));
    }
    None
}

/// Идентификатор текущего стола: берём любое окно, которое сейчас лежит на текущем столе.
fn current_by_com(mgr: &IVirtualDesktopManager, candidates: &[isize]) -> Option<Id> {
    for &raw in candidates {
        let hwnd = HWND(raw as *mut c_void);
        // SAFETY: дескриптор окна; для чужих или закрытых окон методы вернут ошибку.
        unsafe {
            if mgr.IsWindowOnCurrentVirtualDesktop(hwnd).map(|b| b.as_bool()).unwrap_or(false) {
                if let Ok(g) = mgr.GetWindowDesktopId(hwnd) {
                    let id = guid_bytes(&g);
                    if id != [0u8; 16] {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

fn read(mgr: Option<&IVirtualDesktopManager>, app: &AppHandle) -> Desktops {
    let Some((ids, reg_current)) = registry() else {
        return Desktops { count: 1, current: 0 };
    };
    let count = ids.len();
    let mut current = None;
    if let Some(mgr) = mgr {
        // SAFETY: просто чтение дескриптора активного окна.
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        let mut id = if fg != 0 { current_by_com(mgr, &[fg]) } else { None };
        if id.is_none() {
            let list: Vec<isize> = app.state::<Dock>().all_windows().iter().map(|w| w.hwnd).collect();
            id = current_by_com(mgr, &list);
        }
        current = id.and_then(|id| ids.iter().position(|x| *x == id));
    }
    let last = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).map(|d| d.current);
    let current = current
        .or_else(|| reg_current.and_then(|id| ids.iter().position(|x| *x == id)).filter(|_| last.is_none()))
        .or(last)
        .unwrap_or(0)
        .min(count.saturating_sub(1));
    Desktops { count, current }
}

/// Раз в полсекунды сверяет состояние и сообщает об изменениях событием `desktops`.
pub fn spawn(app: AppHandle) {
    crate::guard::supervise("desktops", move || {
        // SAFETY: инициализация COM для этого потока, результат не важен (уже может быть инициализирован).
        let mgr: Option<IVirtualDesktopManager> = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()
        };
        let mut last: Option<Desktops> = None;
        loop {
            let now = read(mgr.as_ref(), &app);
            *STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
            if last != Some(now) {
                last = Some(now);
                let _ = app.emit("desktops", now);
            }
            thread::sleep(Duration::from_millis(400));
        }
    });
}

#[tauri::command]
pub fn desktops_get() -> Desktops {
    STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unwrap_or(Desktops { count: 1, current: 0 })
}

fn key(vk: VIRTUAL_KEY, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

/// Переключает рабочий стол на `delta` шагов (отрицательное — влево).
pub fn switch(delta: i32) {
    let arrow = if delta < 0 { VK_LEFT } else { VK_RIGHT };
    for _ in 0..delta.unsigned_abs().min(9) {
        let inputs = [
            key(VK_LWIN, false, false),
            key(VK_CONTROL, false, false),
            key(arrow, false, true),
            key(arrow, true, true),
            key(VK_CONTROL, true, false),
            key(VK_LWIN, true, false),
        ];
        // SAFETY: массив корректно инициализирован, размер элемента передан верно.
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
        thread::sleep(Duration::from_millis(140));
    }
}

#[tauri::command]
pub async fn desktop_switch(delta: i32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || switch(delta)).await.map_err(|e| e.to_string())
}
