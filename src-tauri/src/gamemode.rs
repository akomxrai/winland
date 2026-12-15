//! Режимы баров по тому, что сейчас на экране:
//! * игра на весь экран — скрыто всё (бар и док);
//! * фото/видео (просмотрщики, плееры, полноэкранное видео в браузере) — скрыт верхний бар;
//! * обычные приложения (Chrome, Discord и т.д.) — бары на месте.

use std::{mem::size_of, thread, time::Duration};

use tauri::{AppHandle, Manager};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
            GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_APPWINDOW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
};

use crate::appbar::BarsMode;

const TICK: Duration = Duration::from_millis(40);
/// Сколько тиков подряд должен держаться новый режим, чтобы бары переключились (против мигания).
const TO_GAME_TICKS: u32 = 5; // ~0,2 с
const TO_MEDIA_TICKS: u32 = 1; // фото/видео — сразу, на первом же тике (~40 мс)
const TO_NORMAL_TICKS: u32 = 4; // ~0,16 с — чтобы бар не мигал при переключении окон

/// Окна оболочки, которые бывают на весь экран, но играми/медиа не являются.
const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "XamlExplorerHostIslandWindow", // Alt+Tab / Win+Tab
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskSwitcherWnd",
];

/// Окна Chromium/Electron (Chrome, Edge, Discord, виджеты). Игрой не считаются; на весь экран
/// (F11, полноэкранное видео) — это «медиа»: прячется только верхний бар.
const CHROMIUM_CLASSES: &[&str] = &["Chrome_WidgetWin_0", "Chrome_WidgetWin_1"];

/// Программы, чьи окна бывают на весь экран, но играми не являются (обои, оболочка, оверлеи).
const IGNORED_EXES: &[&str] = &[
    "explorer.exe",
    "rainmeter.exe",
    "lively.exe",
    "livelywpf.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
    "wallpaperservice32.exe",
    "wallpaperservice64.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "screenclippinghost.exe",
    "snippingtool.exe",
];

/// Просмотрщики фото и видеоплееры: пока они в переднем плане, верхний бар скрыт.
const MEDIA_EXES: &[&str] = &[
    "microsoft.photos.exe",
    "photos.exe",
    "video.ui.exe",              // «Кино и ТВ»
    "microsoft.media.player.exe", // Медиаплеер Windows 11
    "wmplayer.exe",
    "vlc.exe",
    "mpv.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpc-be.exe",
    "mpc-be64.exe",
    "potplayer.exe",
    "potplayermini.exe",
    "potplayermini64.exe",
    "kmplayer.exe",
    "i_view32.exe",
    "i_view64.exe",
    "imageglass.exe",
    "nomacs.exe",
    "xnview.exe",
    "xnviewmp.exe",
    "fsviewer.exe",
];

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Определяет режим по окну переднего плана. Второй элемент — причина (для отладки).
fn classify() -> (BarsMode, String) {
    let normal = (BarsMode::Normal, String::new());
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || IsIconic(hwnd).as_bool() {
            return normal;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return normal;
        }
        let class = class_name(hwnd);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return normal;
        }

        // Только «настоящее» окно приложения: с заголовком, не инструмент/оверлей, не скрытое.
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 || crate::dock::is_cloaked(hwnd) {
            return normal;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW.0 == 0 && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return normal;
        }
        let Some(exe) = crate::dock::window_exe(hwnd) else { return normal };
        let exe_name = exe.rsplit(['\\', '/']).next().unwrap_or(&exe).to_lowercase();
        if IGNORED_EXES.contains(&exe_name.as_str()) {
            return normal;
        }

        let mut rc = RECT::default();
        let covers_monitor = GetWindowRect(hwnd, &mut rc).is_ok() && {
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(hmon, &mut mi).as_bool() && {
                let m = mi.rcMonitor;
                rc.left <= m.left && rc.top <= m.top && rc.right >= m.right && rc.bottom >= m.bottom
            }
        };
        let d3d_fullscreen = matches!(SHQueryUserNotificationState(), Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN);
        let is_media_exe = MEDIA_EXES.contains(&exe_name.as_str());

        if CHROMIUM_CLASSES.contains(&class.as_str()) {
            return if covers_monitor {
                (BarsMode::Media, format!("Chromium на весь экран: {exe_name}"))
            } else {
                normal
            };
        }
        if covers_monitor || d3d_fullscreen {
            return if is_media_exe {
                (BarsMode::Media, format!("плеер/просмотрщик на весь экран: {exe_name}"))
            } else {
                (BarsMode::Game, format!("полноэкранное окно: {exe_name}, класс {class}"))
            };
        }
        if is_media_exe {
            return (BarsMode::Media, format!("плеер/просмотрщик: {exe_name}"));
        }
        normal
    }
}

fn ticks_needed(to: BarsMode) -> u32 {
    match to {
        BarsMode::Game => TO_GAME_TICKS,
        BarsMode::Media => TO_MEDIA_TICKS,
        BarsMode::Normal => TO_NORMAL_TICKS,
    }
}

pub fn spawn(app: AppHandle) {
    // Аварийный выключатель: WINLAND_NO_GAMEMODE=1 (или прежний SERPANTINUM_NO_GAMEMODE) — бары никогда не прячутся.
    if std::env::var_os("WINLAND_NO_GAMEMODE").is_some() || std::env::var_os("SERPANTINUM_NO_GAMEMODE").is_some() {
        return;
    }
    crate::guard::supervise("gamemode", move || {
        let mut current = BarsMode::Normal;
        let mut pending = BarsMode::Normal;
        let mut count = 0u32;
        loop {
            let (candidate, reason) = if crate::settings::game_mode() {
                classify()
            } else {
                (BarsMode::Normal, "режим игры выключен в настройках".to_string())
            };
            if candidate == current {
                pending = current;
                count = 0;
            } else {
                if candidate == pending {
                    count += 1;
                } else {
                    pending = candidate;
                    count = 1;
                }
                if count >= ticks_needed(candidate) {
                    if cfg!(debug_assertions) {
                        eprintln!("[gamemode] режим {current:?} -> {candidate:?}; причина: {reason}");
                    }
                    if let (Some(bar), Some(dock)) = (app.get_webview_window("bar"), app.get_webview_window("dock")) {
                        match crate::appbar::set_bars_mode(&bar, &dock, crate::BAR_HEIGHT, candidate) {
                            Ok(()) => current = candidate,
                            Err(e) => eprintln!("[gamemode] {e}"),
                        }
                    }
                    pending = current;
                    count = 0;
                }
            }
            thread::sleep(TICK);
        }
    });
}
