//! Окна бара (сверху) и дока (снизу).
//!
//! * Верхний бар — AppBar: резервирует полосу, приложения упираются в его нижний край.
//! * Нижний док — обычное окно «поверх всех» без резервирования: в покое тонкая линия по центру
//!   нижнего края, при наведении раскрывается в пилюлю. Он ложится поверх приложений, но не поверх игр
//!   (в играх режим `BarsMode::Game` прячет его целиком).

use std::{
    error::Error,
    ffi::c_void,
    mem::size_of,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
};

use tauri::WebviewWindow;
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Shell::{ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindowVisible,
            SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
            WM_APP, WS_EX_TOPMOST,
        },
    },
};

/// Сообщение для уведомлений AppBar (обработчик появится позже, пока не используется).
const CALLBACK_MSG: u32 = WM_APP + 1;

/// Что показывать на экране.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarsMode {
    /// Верхний бар и нижний док на месте.
    Normal,
    /// Фото/видео: верхний бар скрыт, док на месте.
    Media,
    /// Игра на весь экран: скрыто всё.
    Game,
}

/// HWND зарегистрированного верхнего бара (0 — не зарегистрирован). Статик, чтобы `ABM_REMOVE`
/// можно было вызвать откуда угодно: из `RunEvent::Exit`, panic-хука, обработчика Ctrl+C, `Drop`.
static BAR_HWND: AtomicIsize = AtomicIsize::new(0);
/// HWND нижнего дока.
static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
/// Док сейчас раскрыт (пилюля), а не свёрнут в тонкую линию.
static DOCK_EXPANDED: AtomicBool = AtomicBool::new(false);
/// Верхний бар намеренно спрятан (фото/видео, игра): резервирование снято, `place` его не показывает.
static BAR_HIDDEN: AtomicBool = AtomicBool::new(false);
/// Резервирование верхней полосы снято (при скрытии из-за игры). При скрытии из-за фото/видео
/// оно сохраняется: рабочая область не меняется, окна не «прыгают».
static BAR_RELEASED: AtomicBool = AtomicBool::new(false);
/// Нижний док намеренно спрятан (игра).
static DOCK_HIDDEN: AtomicBool = AtomicBool::new(false);
/// Прямоугольники, которые мы сами назначили окнам (физические px): если оболочка сдвинула окно,
/// сторож вернёт его. `None` — окно спрятано, ничего не трогаем.
static BAR_WANTED: Mutex<Option<RECT>> = Mutex::new(None);
static DOCK_WANTED: Mutex<Option<RECT>> = Mutex::new(None);

/// Сторож: при уничтожении состояния приложения возвращает панель задач и снимает резервирование.
pub struct AppBarGuard;

impl Drop for AppBarGuard {
    fn drop(&mut self) {
        crate::taskbar::restore_all();
    }
}

fn to_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Ставит окно в прямоугольник (физические px), «поверх всех», без активации, и показывает.
fn put(raw: isize, rc: RECT) -> Result<(), Box<dyn Error>> {
    unsafe {
        SetWindowPos(
            to_hwnd(raw),
            Some(HWND_TOPMOST),
            rc.left,
            rc.top,
            rc.right - rc.left,
            rc.bottom - rc.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
    }
    Ok(())
}

fn bar_abd(raw: isize) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: to_hwnd(raw),
        uCallbackMessage: CALLBACK_MSG,
        uEdge: ABE_TOP,
        ..Default::default()
    }
}

// ---------- верхний бар ----------

/// Регистрирует окно как AppBar по верхнему краю основного монитора и возвращает его HWND.
///
/// `height_logical` — полная высота окна в логических пикселях
/// (остров + вертикальные отступы).
pub fn register(win: &WebviewWindow, height_logical: f64) -> Result<isize, Box<dyn Error>> {
    let raw = win.hwnd()?.0 as isize;

    let mut abd = bar_abd(raw);
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut abd);
    }
    BAR_HWND.store(raw, Ordering::SeqCst);

    place(win, height_logical, false)?;
    Ok(raw)
}

/// Выставляет прямоугольник бара и окно под него.
///
/// * `below_taskbar == false` — строго в самый верх монитора (`Y = 0`); системная панель
///   задач скрыта, её старое резервирование нас не интересует.
/// * `below_taskbar == true` — вплотную под системной панелью, если она сверху
///   (берём `top` из `ABM_QUERYPOS`).
pub fn place(win: &WebviewWindow, height_logical: f64, below_taskbar: bool) -> Result<(), Box<dyn Error>> {
    if BAR_HIDDEN.load(Ordering::SeqCst) {
        return Ok(()); // бар спрятан — не показываем и не резервируем
    }
    let monitor = win.primary_monitor()?.ok_or("основной монитор не найден")?;
    let pos = monitor.position();
    let size = monitor.size();
    let scale = monitor.scale_factor();
    // Физические пиксели: логическая высота × DPI монитора.
    let height = (height_logical * scale).round() as i32;

    let left = pos.x;
    let right = pos.x + size.width as i32;

    let raw = win.hwnd()?.0 as isize;
    let mut abd = bar_abd(raw);
    abd.rc = RECT { left, top: pos.y, right, bottom: pos.y + height };

    unsafe {
        // Система сообщает, где реально свободно (с учётом других AppBar'ов и панели задач).
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
    }
    let top = if below_taskbar { abd.rc.top } else { pos.y };

    // Нужный нам прямоугольник — и для резервирования, и для окна.
    let wanted = RECT { left, top, right, bottom: top + height };
    abd.rc = wanted;
    unsafe {
        SHAppBarMessage(ABM_SETPOS, &mut abd);
    }
    // ВАЖНО: после ABM_SETPOS оболочка может ИЗМЕНИТЬ abd.rc (при пересечении с резервированием
    // системной панели на том же краю она сдвигает top вниз). Окно ставим строго по `wanted`.
    let shell_rc = abd.rc;

    if cfg!(debug_assertions) {
        eprintln!(
            "[appbar] scale={scale} monitor=({},{} {}x{}) below_taskbar={below_taskbar} \
             wanted=({},{} {}x{}) shell_rc=({},{} {}x{})",
            pos.x,
            pos.y,
            size.width,
            size.height,
            wanted.left,
            wanted.top,
            wanted.right - wanted.left,
            wanted.bottom - wanted.top,
            shell_rc.left,
            shell_rc.top,
            shell_rc.right - shell_rc.left,
            shell_rc.bottom - shell_rc.top,
        );
    }

    *BAR_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(wanted);
    put(raw, wanted)
}

// ---------- нижний док ----------

/// Прямоугольник дока (физические px): свёрнутый — узкая полоса-линия по центру внизу;
/// раскрытый — на всю ширину монитора, полной высоты.
fn dock_rect(win: &WebviewWindow, expanded: bool) -> Result<RECT, Box<dyn Error>> {
    let monitor = win.primary_monitor()?.ok_or("основной монитор не найден")?;
    let pos = monitor.position();
    let size = monitor.size();
    let scale = monitor.scale_factor();
    let bottom = pos.y + size.height as i32;
    let screen_w = size.width as i32;

    Ok(if expanded {
        let h = (crate::DOCK_HEIGHT * scale).round() as i32;
        RECT { left: pos.x, top: bottom - h, right: pos.x + screen_w, bottom }
    } else {
        let h = (crate::DOCK_COLLAPSED_HEIGHT * scale).round() as i32;
        let w = ((crate::DOCK_COLLAPSED_WIDTH * scale).round() as i32).min(screen_w);
        let left = pos.x + (screen_w - w) / 2;
        RECT { left, top: bottom - h, right: left + w, bottom }
    })
}

/// Ставит нижний док (свёрнутым) поверх всех окон. Резервирования нет.
pub fn register_dock(win: &WebviewWindow) -> Result<isize, Box<dyn Error>> {
    let raw = win.hwnd()?.0 as isize;
    DOCK_HWND.store(raw, Ordering::SeqCst);
    DOCK_EXPANDED.store(false, Ordering::SeqCst);
    if DOCK_HIDDEN.load(Ordering::SeqCst) {
        return Ok(raw);
    }
    let wanted = dock_rect(win, false)?;
    if cfg!(debug_assertions) {
        eprintln!(
            "[appbar] док rect=({},{} {}x{})",
            wanted.left,
            wanted.top,
            wanted.right - wanted.left,
            wanted.bottom - wanted.top
        );
    }
    *DOCK_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(wanted);
    put(raw, wanted)?;
    Ok(raw)
}

/// Раскрытый ли сейчас док.
pub fn dock_expanded() -> bool {
    DOCK_EXPANDED.load(Ordering::SeqCst)
}

/// Док спрятан (игра на весь экран).
pub fn dock_hidden() -> bool {
    DOCK_HIDDEN.load(Ordering::SeqCst)
}

/// Раскрывает док до полной высоты поверх приложений либо сворачивает до узкой линии.
pub fn set_dock_expanded(win: &WebviewWindow, expanded: bool) -> Result<(), Box<dyn Error>> {
    if DOCK_HIDDEN.load(Ordering::SeqCst) {
        return Ok(());
    }
    let wanted = dock_rect(win, expanded)?;
    let raw = win.hwnd()?.0 as isize;
    *DOCK_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(wanted);
    DOCK_EXPANDED.store(expanded, Ordering::SeqCst);
    put(raw, wanted)
}

// ---------- общее ----------

/// Вернуть бар и док на место/«поверх всех», если Explorer или другое окно их сдвинуло или сняло флаг.
pub fn keep_on_top() {
    for (slot, wanted) in [(&BAR_HWND, &BAR_WANTED), (&DOCK_HWND, &DOCK_WANTED)] {
        keep_one_on_top(slot.load(Ordering::SeqCst), wanted);
    }
}

fn keep_one_on_top(raw: isize, wanted: &Mutex<Option<RECT>>) {
    if raw == 0 {
        return;
    }
    // `None` — окно спрятано нами намеренно: не показываем его обратно.
    let Some(w) = *wanted.lock().unwrap_or_else(std::sync::PoisonError::into_inner) else { return };
    unsafe {
        let hwnd = to_hwnd(raw);
        let mut rc = RECT::default();
        if !IsWindowVisible(hwnd).as_bool()
            || (GetWindowRect(hwnd, &mut rc).is_ok()
                && (rc.left != w.left || rc.top != w.top || rc.right != w.right || rc.bottom != w.bottom))
        {
            let _ = put(raw, w);
            return;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex & (WS_EX_TOPMOST.0 as isize) == 0 {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Диагностика (только debug-сборка): видимость и реальный прямоугольник окна бара.
pub fn debug_report(tag: &str) {
    if !cfg!(debug_assertions) {
        return;
    }
    let raw = BAR_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        eprintln!("[appbar] {tag}: бар не зарегистрирован");
        return;
    }
    unsafe {
        let hwnd = to_hwnd(raw);
        let mut rc = RECT::default();
        let got = GetWindowRect(hwnd, &mut rc).is_ok();
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        eprintln!(
            "[appbar] {tag}: visible={} rect=({},{} {}x{}) got_rect={got} topmost={}",
            IsWindowVisible(hwnd).as_bool(),
            rc.left,
            rc.top,
            rc.right - rc.left,
            rc.bottom - rc.top,
            ex & (WS_EX_TOPMOST.0 as isize) != 0,
        );
    }
}

/// Переключает режим показа баров.
///
/// * `Media` — верхний бар просто скрывается (`SW_HIDE`), резервирование полосы остаётся: ничего не
///   пересчитывается, скрытие мгновенное и окна приложений не «прыгают».
/// * `Game` — снимаем и резервирование: игра получает весь экран.
pub fn set_bars_mode(
    bar: &WebviewWindow,
    dock: &WebviewWindow,
    bar_height: f64,
    mode: BarsMode,
) -> Result<(), Box<dyn Error>> {
    // --- верхний бар ---
    match mode {
        BarsMode::Normal => {
            if BAR_HIDDEN.load(Ordering::SeqCst) {
                BAR_HIDDEN.store(false, Ordering::SeqCst);
                if BAR_RELEASED.swap(false, Ordering::SeqCst) {
                    register(bar, bar_height)?;
                } else {
                    place(bar, bar_height, false)?;
                }
                bar.show()?;
            }
        }
        BarsMode::Media => {
            if !BAR_HIDDEN.load(Ordering::SeqCst) {
                BAR_HIDDEN.store(true, Ordering::SeqCst);
                *BAR_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None; // сторож больше не возвращает окно
                let raw = BAR_HWND.load(Ordering::SeqCst);
                if raw != 0 {
                    unsafe {
                        let _ = ShowWindow(to_hwnd(raw), SW_HIDE);
                    }
                } else {
                    bar.hide()?;
                }
            }
        }
        BarsMode::Game => {
            if !BAR_RELEASED.load(Ordering::SeqCst) {
                BAR_HIDDEN.store(true, Ordering::SeqCst);
                let raw = BAR_HWND.swap(0, Ordering::SeqCst);
                if raw != 0 {
                    let mut abd = bar_abd(raw);
                    unsafe {
                        SHAppBarMessage(ABM_REMOVE, &mut abd);
                    }
                }
                BAR_RELEASED.store(true, Ordering::SeqCst);
                *BAR_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                bar.hide()?;
            }
        }
    }

    // --- нижний док: прячется только в играх ---
    let hide_dock = mode == BarsMode::Game;
    if hide_dock != DOCK_HIDDEN.load(Ordering::SeqCst) {
        if hide_dock {
            DOCK_HIDDEN.store(true, Ordering::SeqCst);
            *DOCK_WANTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            dock.hide()?;
        } else {
            DOCK_HIDDEN.store(false, Ordering::SeqCst);
            register_dock(dock)?;
            dock.show()?;
        }
    }
    Ok(())
}

/// Снимает резервирование верхнего бара. Безопасно вызывать сколько угодно раз и из любого потока.
pub fn unregister_registered() {
    let raw = BAR_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        let mut abd = bar_abd(raw);
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }
}
