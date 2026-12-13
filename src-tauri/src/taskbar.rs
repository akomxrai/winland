//! Системная панель задач Windows (`Shell_TrayWnd` и `Shell_SecondaryTrayWnd` на других мониторах):
//! скрытие, возврат и страховки, чтобы она всегда возвращалась на место.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Manager};
use windows::{
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible, SW_HIDE, SW_SHOW, ShowWindow},
    },
    core::{PCWSTR, w},
};

/// Хотим ли мы, чтобы системные панели были скрыты (читает и сторожевой поток).
static WANT_HIDDEN: AtomicBool = AtomicBool::new(false);

const WATCHDOG_INTERVAL: Duration = Duration::from_millis(1500);

/// Все окна с заданным классом верхнего уровня.
unsafe fn find_all(class: PCWSTR) -> Vec<HWND> {
    let mut found = Vec::new();
    let mut prev: Option<HWND> = None;
    for _ in 0..16 {
        match unsafe { FindWindowExW(None, prev, class, PCWSTR::null()) } {
            Ok(h) if !h.is_invalid() => {
                found.push(h);
                prev = Some(h);
            }
            _ => break,
        }
    }
    found
}

/// Основная панель + панели на остальных мониторах.
fn taskbar_windows() -> Vec<HWND> {
    unsafe {
        let mut all = find_all(w!("Shell_TrayWnd"));
        all.extend(find_all(w!("Shell_SecondaryTrayWnd")));
        all
    }
}

fn show_window(cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    for hwnd in taskbar_windows() {
        unsafe {
            let _ = ShowWindow(hwnd, cmd);
        }
    }
}

pub fn hide_all() {
    WANT_HIDDEN.store(true, Ordering::SeqCst);
    show_window(SW_HIDE);
}

/// Показать панели задач (резервирование нашего бара не трогаем).
pub fn show_all() {
    WANT_HIDDEN.store(false, Ordering::SeqCst);
    show_window(SW_SHOW);
}

pub fn is_hidden() -> bool {
    WANT_HIDDEN.load(Ordering::SeqCst)
}

/// Полный откат: вернуть системную панель и снять `ABM_REMOVE` с нашего бара.
/// Идемпотентна — вызывается из всех страховок.
pub fn restore_all() {
    show_all();
    crate::appbar::unregister_registered();
}

/// Explorer может снова показать панель (Win-клавиша, смена экрана, перезапуск проводника) —
/// пока мы хотим её скрытой, прячем заново. Заодно следим, чтобы бар оставался «поверх всех».
pub fn spawn_watchdog() {
    thread::spawn(|| {
        loop {
            thread::sleep(WATCHDOG_INTERVAL);
            crate::appbar::keep_on_top();
            if !WANT_HIDDEN.load(Ordering::SeqCst) {
                continue;
            }
            for hwnd in taskbar_windows() {
                unsafe {
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }
    });
}

/// Страховки на случай падения/закрытия: panic-хук и Ctrl+C / Ctrl+Break / закрытие консоли.
/// (`RunEvent::Exit` и `Drop` сторожа подключены в `lib.rs`.)
/// Вызывать как можно раньше — из `main`.
pub fn install_safety_hooks() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_all();
        default_hook(info);
    }));

    let _ = ctrlc::set_handler(|| {
        restore_all();
        std::process::exit(130);
    });
}

// ---------- команды для Control Center ----------

#[tauri::command]
pub fn system_taskbar_hidden() -> bool {
    is_hidden()
}

/// Скрыть/показать системную панель и тут же переставить наш бар:
/// без неё — в самый верх, с ней — вплотную под ней (если она сверху).
#[tauri::command]
pub fn system_taskbar_set_hidden(app: AppHandle, hidden: bool) -> Result<(), String> {
    if hidden {
        hide_all();
    } else {
        show_all();
    }
    let bar = app
        .get_webview_window("bar")
        .ok_or("окно bar не найдено")?;
    crate::appbar::place(&bar, crate::BAR_HEIGHT, !hidden).map_err(|e| e.to_string())
}
