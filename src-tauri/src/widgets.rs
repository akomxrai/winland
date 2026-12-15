//! Данные для виджетов бара: заголовок активного окна, раскладка клавиатуры, загрузка CPU/RAM.

use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicIsize, Ordering},
    },
    thread,
    time::Duration,
};

use serde::Serialize;
use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, System};
use tauri::{AppHandle, Emitter};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::GetKeyboardLayout,
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, PostMessageW,
        },
    },
};

// Значения из winuser.h (заданы вручную, чтобы не зависеть от имён констант в крейте).
const WM_INPUTLANGCHANGEREQUEST: u32 = 0x0050;
const INPUTLANGCHANGE_FORWARD: usize = 0x0002;
const HKL_NEXT: isize = 1;

/// Последнее активное окно НЕ нашего процесса: после клика по бару фокус у нас,
/// а переключать раскладку нужно в том окне, где пользователь печатал.
static LAST_EXTERNAL: AtomicIsize = AtomicIsize::new(0);

#[derive(Serialize, Clone)]
struct ActiveWindow {
    title: String,
}

#[derive(Serialize, Clone)]
struct Layout {
    code: String,
}

#[derive(Serialize, Clone)]
struct Stats {
    /// Загрузка CPU, %.
    cpu: f32,
    /// Занято / всего памяти, байты.
    ram_used: u64,
    ram_total: u64,
}

/// Последние известные значения — фронтенд берёт их при старте, пока события ещё не пришли.
#[derive(Serialize, Clone)]
pub struct Snapshot {
    title: String,
    layout: String,
}

static SNAPSHOT: Mutex<Snapshot> = Mutex::new(Snapshot { title: String::new(), layout: String::new() });

/// Подпись раскладки по LANGID (младшее слово HKL). `0x0419` -> RU, `0x0409` -> ENG.
fn layout_label(lang_id: u16) -> String {
    match lang_id & 0x03FF {
        0x19 => "RU".into(),
        0x09 => "ENG".into(),
        0x22 => "UA".into(),
        0x23 => "BY".into(),
        0x07 => "DE".into(),
        0x0C => "FR".into(),
        0x0A => "ES".into(),
        0x10 => "IT".into(),
        0x15 => "PL".into(),
        0x16 => "PT".into(),
        0x04 => "ZH".into(),
        0x11 => "JA".into(),
        0x12 => "KO".into(),
        _ => format!("{lang_id:04X}"),
    }
}

/// Опрос активного окна: заголовок + раскладка его потока. Окна нашего процесса пропускаются
/// (бар, Control Center, лаунчер), чтобы клик по ним не затирал данные.
pub fn spawn_active_window(app: AppHandle) {
    crate::guard::supervise("active-window", move || {
        let own_pid = std::process::id();
        let mut last_title = String::new();
        let mut last_layout = String::new();

        loop {
            let current = unsafe {
                let hwnd = GetForegroundWindow();
                if hwnd.is_invalid() {
                    None
                } else {
                    let mut pid = 0u32;
                    let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid == own_pid {
                        None
                    } else {
                        LAST_EXTERNAL.store(hwnd.0 as isize, Ordering::SeqCst);

                        let mut buf = [0u16; 256];
                        let n = GetWindowTextW(hwnd, &mut buf);
                        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);

                        let hkl = GetKeyboardLayout(tid);
                        let lang = (hkl.0 as usize & 0xFFFF) as u16;
                        Some((title, layout_label(lang)))
                    }
                }
            };

            if let Some((title, layout)) = current {
                if title != last_title {
                    last_title = title.clone();
                    SNAPSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).title = title.clone();
                    let _ = app.emit("active-window", ActiveWindow { title });
                }
                if layout != last_layout {
                    last_layout = layout.clone();
                    SNAPSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).layout = layout.clone();
                    let _ = app.emit("layout", Layout { code: layout });
                }
            }
            thread::sleep(Duration::from_millis(400));
        }
    });
}

/// Секунд с последнего ввода (мышь или клавиатура).
pub fn idle_seconds() -> u32 {
    use windows::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: структура инициализирована, `cbSize` задан, как требует API.
    unsafe {
        let _ = GetLastInputInfo(&mut info);
        if info.dwTime == 0 {
            return 0;
        }
        GetTickCount().wrapping_sub(info.dwTime) / 1000
    }
}

/// Раз в секунду шлёт событие `stats` с CPU/RAM.
pub fn spawn_stats(app: AppHandle) {
    crate::guard::supervise("stats", move || {
        let mut sys = System::new();
        // Первое измерение CPU недостоверно — прогреваем.
        sys.refresh_cpu_usage();
        thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);

        loop {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            let _ = app.emit(
                "stats",
                Stats {
                    cpu: sys.global_cpu_usage(),
                    ram_used: sys.used_memory(),
                    ram_total: sys.total_memory(),
                },
            );
            thread::sleep(Duration::from_secs(1));
        }
    });
}

// ---------- команды ----------

#[tauri::command]
pub fn widgets_snapshot() -> Snapshot {
    SNAPSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Последнее активное окно не нашего процесса (0 — пока не было).
pub fn last_external() -> isize {
    LAST_EXTERNAL.load(Ordering::SeqCst)
}

/// Переключить раскладку в последнем активном окне (не нашем).
#[tauri::command]
pub fn switch_layout() -> Result<(), String> {
    let raw = LAST_EXTERNAL.load(Ordering::SeqCst);
    if raw == 0 {
        return Err("нет активного окна для переключения раскладки".into());
    }
    unsafe {
        PostMessageW(
            Some(HWND(raw as *mut c_void)),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(INPUTLANGCHANGE_FORWARD),
            LPARAM(HKL_NEXT),
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::layout_label;

    #[test]
    fn labels() {
        assert_eq!(layout_label(0x0419), "RU");
        assert_eq!(layout_label(0x0409), "ENG");
        assert_eq!(layout_label(0x0809), "ENG"); // en-GB
        assert_eq!(layout_label(0x0422), "UA");
        assert_eq!(layout_label(0x0001), "0001");
    }
}
