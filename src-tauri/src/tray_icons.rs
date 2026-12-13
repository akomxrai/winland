//! Иконки области уведомлений (системный трей) Explorer.
//!
//! Читаем кнопки `ToolbarWindow32` панели задач и окна переполнения через общую память процесса
//! Explorer (классический способ). На новых сборках Windows 11 эти панели могут быть пустыми —
//! тогда в ответе будут нулевые счётчики, и панель трея покажет диагностику.

use std::{collections::HashSet, ffi::c_void};

use serde::Serialize;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM},
        System::{
            Diagnostics::Debug::ReadProcessMemory,
            Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx},
            Threading::{OpenProcess, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE},
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, FindWindowExW, FindWindowW, GetCursorPos, GetWindowThreadProcessId, IsWindow, PostMessageW,
            SendMessageW,
        },
    },
    core::{PCWSTR, w},
};

const TB_BUTTONCOUNT: u32 = 0x0418;
const TB_GETBUTTON: u32 = 0x0417;
const TBSTATE_HIDDEN: u8 = 0x08;
const WM_LBUTTONDOWN: isize = 0x0201;
const WM_LBUTTONUP: isize = 0x0202;
const WM_RBUTTONDOWN: isize = 0x0204;
const WM_RBUTTONUP: isize = 0x0205;
const WM_MOUSEMOVE: isize = 0x0200;
const WM_CONTEXTMENU: isize = 0x007B;
const NIN_SELECT: isize = 0x0400;
const BUTTON_SIZE: usize = 32; // sizeof(TBBUTTON) на x64
const TRAYDATA_SIZE: usize = 32;

#[derive(Serialize, Clone)]
pub struct TrayIcon {
    /// «hwnd:uid» — по нему пересылаем клик.
    pub id: String,
    pub title: String,
    /// PNG в Base64.
    pub icon: Option<String>,
}

#[derive(Serialize, Default)]
pub struct TrayScan {
    pub icons: Vec<TrayIcon>,
    /// Сколько панелей `ToolbarWindow32` нашли (диагностика).
    pub toolbars: u32,
    /// Сколько кнопок в них всего (диагностика).
    pub buttons: u32,
}

fn find_toolbars() -> Vec<HWND> {
    let mut out = Vec::new();
    unsafe {
        if let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) {
            if let Ok(notify) = FindWindowExW(Some(tray), None, w!("TrayNotifyWnd"), PCWSTR::null()) {
                let parent = FindWindowExW(Some(notify), None, w!("SysPager"), PCWSTR::null()).unwrap_or(notify);
                if let Ok(tb) = FindWindowExW(Some(parent), None, w!("ToolbarWindow32"), PCWSTR::null()) {
                    out.push(tb);
                }
            }
        }
        if let Ok(overflow) = FindWindowW(w!("NotifyIconOverflowWindow"), PCWSTR::null()) {
            if let Ok(tb) = FindWindowExW(Some(overflow), None, w!("ToolbarWindow32"), PCWSTR::null()) {
                out.push(tb);
            }
        }
    }
    out
}

unsafe fn read_mem(process: HANDLE, addr: usize, buf: &mut [u8]) -> bool {
    unsafe { ReadProcessMemory(process, addr as *const c_void, buf.as_mut_ptr() as *mut c_void, buf.len(), None).is_ok() }
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

/// Строка UTF-16 из памяти Explorer; пробуем уменьшать размер чтения, чтобы не упереться в границу страницы.
unsafe fn read_wstr(process: HANDLE, addr: usize) -> Option<String> {
    for bytes in [512usize, 128, 32] {
        let mut buf = vec![0u8; bytes];
        if unsafe { read_mem(process, addr, &mut buf) } {
            let wide: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            let s = String::from_utf16_lossy(&wide);
            return if s.trim().is_empty() { None } else { Some(s) };
        }
    }
    None
}

fn exe_stem(pid: u32) -> Option<String> {
    let p = crate::dock::exe_path(pid)?;
    std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned())
}

pub fn scan() -> TrayScan {
    let mut scan = TrayScan::default();
    let mut seen: HashSet<(isize, u32)> = HashSet::new();

    for tb in find_toolbars() {
        scan.toolbars += 1;
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(tb, Some(&mut pid));
            if pid == 0 {
                continue;
            }
            let Ok(process) = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE, false, pid) else {
                eprintln!("[tray] не удалось открыть процесс Explorer (pid {pid})");
                continue;
            };
            let remote = VirtualAllocEx(process, None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if remote.is_null() {
                let _ = CloseHandle(process);
                continue;
            }

            let count = SendMessageW(tb, TB_BUTTONCOUNT, Some(WPARAM(0)), Some(LPARAM(0))).0.max(0) as usize;
            scan.buttons += count as u32;

            for i in 0..count {
                let ok = SendMessageW(tb, TB_GETBUTTON, Some(WPARAM(i)), Some(LPARAM(remote as isize))).0;
                if ok == 0 {
                    continue;
                }
                let mut btn = [0u8; BUTTON_SIZE];
                if !read_mem(process, remote as usize, &mut btn) {
                    continue;
                }
                let state = btn[8];
                let data = u64_at(&btn, 16) as usize;
                let istring = u64_at(&btn, 24) as usize;
                if state & TBSTATE_HIDDEN != 0 || data == 0 {
                    continue;
                }

                let mut td = [0u8; TRAYDATA_SIZE];
                if !read_mem(process, data, &mut td) {
                    continue;
                }
                let hwnd = u64_at(&td, 0) as isize;
                let uid = u32_at(&td, 8);
                let hicon = u64_at(&td, 24) as isize;
                if hwnd == 0 || !seen.insert((hwnd, uid)) {
                    continue;
                }

                let owner = HWND(hwnd as *mut c_void);
                let mut owner_pid = 0u32;
                GetWindowThreadProcessId(owner, Some(&mut owner_pid));
                let stem = if owner_pid != 0 { exe_stem(owner_pid) } else { None };
                // Системные значки (громкость, сеть, часы) принадлежат Explorer — у нас есть свои.
                if stem.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("explorer")) {
                    continue;
                }

                let tip = if istring > 0x10000 { read_wstr(process, istring) } else { None };
                let title = tip.or(stem).unwrap_or_else(|| "Приложение".into());
                let icon = if hicon != 0 {
                    crate::icons::hicon_png_base64(windows::Win32::UI::WindowsAndMessaging::HICON(hicon as *mut c_void))
                } else {
                    None
                };
                scan.icons.push(TrayIcon { id: format!("{hwnd}:{uid}"), title, icon });
            }

            let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            let _ = CloseHandle(process);
        }
    }
    scan
}

/// Пересылает клик иконке: окну-владельцу уходит её callback-сообщение, как от настоящего трея.
fn forward_click(id: &str, button: &str) -> Result<(), String> {
    let (h, u) = id.split_once(':').ok_or("некорректный id иконки")?;
    let hwnd = HWND(h.parse::<isize>().map_err(|e| e.to_string())? as *mut c_void);
    let uid: u32 = u.parse().map_err(|e: std::num::ParseIntError| e.to_string())?;

    // callback-сообщение берём заново из свежего скана — оно не хранится в иконке.
    let callback = find_callback(hwnd, uid).ok_or("иконка больше не существует")?;
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("окно приложения закрыто".into());
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let _ = AllowSetForegroundWindow(u32::MAX);
        let right = button == "right";
        let (down, up) = if right { (WM_RBUTTONDOWN, WM_RBUTTONUP) } else { (WM_LBUTTONDOWN, WM_LBUTTONUP) };
        let post = |wparam: usize, lparam: isize| PostMessageW(Some(hwnd), callback, WPARAM(wparam), LPARAM(lparam));

        // Классическая форма (версия 0): wParam = uID, lParam = событие мыши. Сначала «наведение»,
        // как у настоящего трея — часть приложений без него не реагирует.
        let _ = post(uid as usize, WM_MOUSEMOVE);
        post(uid as usize, down).map_err(|e| e.to_string())?;
        post(uid as usize, up).map_err(|e| e.to_string())?;

        // Форма NOTIFYICON_VERSION_4: wParam = позиция курсора, LOWORD(lParam) = событие, HIWORD = uID.
        // Приложениям версии 0 эти сообщения безвредны, а приложения с v4 реагируют только на них.
        let mut pt = windows::Win32::Foundation::POINT::default();
        let _ = GetCursorPos(&mut pt);
        let pos = (pt.x as u16 as usize) | ((pt.y as u16 as usize) << 16);
        let v4 = |ev: isize| ev | ((uid as isize) << 16);
        let _ = post(pos, v4(WM_MOUSEMOVE));
        let _ = post(pos, v4(down));
        let _ = post(pos, v4(up));
        let _ = post(pos, v4(if right { WM_CONTEXTMENU } else { NIN_SELECT }));
    }
    Ok(())
}

/// Ищет `uCallbackMessage` иконки (hwnd, uid) в панелях трея.
fn find_callback(target: HWND, target_uid: u32) -> Option<u32> {
    for tb in find_toolbars() {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(tb, Some(&mut pid));
            let Ok(process) = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE, false, pid) else {
                continue;
            };
            let remote = VirtualAllocEx(process, None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if remote.is_null() {
                let _ = CloseHandle(process);
                continue;
            }
            let count = SendMessageW(tb, TB_BUTTONCOUNT, Some(WPARAM(0)), Some(LPARAM(0))).0.max(0) as usize;
            let mut found = None;
            for i in 0..count {
                if SendMessageW(tb, TB_GETBUTTON, Some(WPARAM(i)), Some(LPARAM(remote as isize))).0 == 0 {
                    continue;
                }
                let mut btn = [0u8; BUTTON_SIZE];
                if !read_mem(process, remote as usize, &mut btn) {
                    continue;
                }
                let data = u64_at(&btn, 16) as usize;
                let mut td = [0u8; TRAYDATA_SIZE];
                if data == 0 || !read_mem(process, data, &mut td) {
                    continue;
                }
                if u64_at(&td, 0) as isize == target.0 as isize && u32_at(&td, 8) == target_uid {
                    found = Some(u32_at(&td, 12));
                    break;
                }
            }
            let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
            let _ = CloseHandle(process);
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

#[tauri::command]
pub async fn tray_icons() -> TrayScan {
    scan()
}

#[tauri::command]
pub async fn tray_icon_click(app: tauri::AppHandle, id: String, button: String) -> Result<(), String> {
    forward_click(&id, &button)?;
    crate::tray_popup::hide(&app);
    Ok(())
}
