//! Раскладка окон по зонам рабочей области (половины, четверти, трети) и автораскладка
//! (сетка, «главное окно + стопка»). Рабочая область берётся у Windows (`rcWork`), поэтому
//! бар и док уже вычтены.

use std::ffi::c_void;

use tauri::{AppHandle, Manager};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    },
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, IsIconic, IsZoomed, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    },
};

use crate::dock::Dock;

/// Расстояние между окнами, px.
const GAP: i32 = 6;

/// Доли рабочей области: (x, y, ширина, высота).
fn zone(action: &str) -> Option<(f64, f64, f64, f64)> {
    let third = 1.0 / 3.0;
    Some(match action {
        "tile_left" => (0.0, 0.0, 0.5, 1.0),
        "tile_right" => (0.5, 0.0, 0.5, 1.0),
        "tile_top" => (0.0, 0.0, 1.0, 0.5),
        "tile_bottom" => (0.0, 0.5, 1.0, 0.5),
        "tile_full" => (0.0, 0.0, 1.0, 1.0),
        "tile_center" => (0.15, 0.1, 0.7, 0.8),
        "tile_tl" => (0.0, 0.0, 0.5, 0.5),
        "tile_tr" => (0.5, 0.0, 0.5, 0.5),
        "tile_bl" => (0.0, 0.5, 0.5, 0.5),
        "tile_br" => (0.5, 0.5, 0.5, 0.5),
        "tile_third_1" => (0.0, 0.0, third, 1.0),
        "tile_third_2" => (third, 0.0, third, 1.0),
        "tile_third_3" => (2.0 * third, 0.0, third, 1.0),
        _ => return None,
    })
}

fn hwnd_of(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Окно, которое надо двигать: активное, а если активно не окно приложения — последнее внешнее.
fn target(app: &AppHandle) -> Option<(HWND, Vec<crate::dock_model::WinInfo>)> {
    let wins = app.state::<Dock>().all_windows();
    // SAFETY: `GetForegroundWindow` ничего не принимает.
    let fg = unsafe { GetForegroundWindow() }.0 as isize;
    let pick = [fg, crate::widgets::last_external()].into_iter().find(|h| *h != 0 && wins.iter().any(|w| w.hwnd == *h))?;
    Some((hwnd_of(pick), wins))
}

fn monitor_of(h: HWND) -> isize {
    // SAFETY: дескриптор окна; для несуществующего вернётся ближайший монитор.
    unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }.0 as isize
}

fn work_area(h: HWND) -> Option<RECT> {
    // SAFETY: структура инициализирована, `cbSize` задан.
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool().then_some(mi.rcWork)
    }
}

/// Двигает окно так, чтобы его видимая рамка заняла прямоугольник (невидимые границы Windows 10/11 учитываются).
fn set_rect(h: HWND, x: i32, y: i32, w: i32, height: i32) {
    // SAFETY: все указатели — на локальные инициализированные структуры нужного размера.
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let mut wr = RECT::default();
        if GetWindowRect(h, &mut wr).is_err() {
            return;
        }
        let mut fr = RECT::default();
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut fr as *mut RECT as *mut c_void, size_of::<RECT>() as u32).is_ok();
        let (il, it, ir, ib) = if ok { (fr.left - wr.left, fr.top - wr.top, wr.right - fr.right, wr.bottom - fr.bottom) } else { (0, 0, 0, 0) };
        let _ = SetWindowPos(h, None, x - il, y - it, w + il + ir, height + it + ib, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn place_frac(h: HWND, work: &RECT, (fx, fy, fw, fh): (f64, f64, f64, f64)) {
    let (w, ht) = ((work.right - work.left) as f64, (work.bottom - work.top) as f64);
    let x = work.left + (fx * w).round() as i32 + GAP / 2;
    let y = work.top + (fy * ht).round() as i32 + GAP / 2;
    let cw = ((fw * w).round() as i32 - GAP).max(100);
    let ch = ((fh * ht).round() as i32 - GAP).max(80);
    set_rect(h, x, y, cw, ch);
}

/// Выполняет действие раскладки (`tile_*`) над активным окном или над всеми окнами его монитора.
pub fn run(app: &AppHandle, action: &str) {
    let Some((hwnd, wins)) = target(app) else { return };
    let Some(work) = work_area(hwnd) else { return };
    match action {
        "tile_grid" | "tile_master" => {
            let mon = monitor_of(hwnd);
            let mut list = vec![hwnd];
            for w in &wins {
                let h = hwnd_of(w.hwnd);
                // SAFETY: дескриптор окна из актуального списка.
                if h == hwnd || unsafe { IsIconic(h) }.as_bool() || monitor_of(h) != mon {
                    continue;
                }
                list.push(h);
            }
            let n = list.len();
            if n == 1 {
                place_frac(hwnd, &work, (0.0, 0.0, 1.0, 1.0));
            } else if action == "tile_master" {
                place_frac(list[0], &work, (0.0, 0.0, 0.55, 1.0));
                let k = (n - 1) as f64;
                for (j, h) in list[1..].iter().enumerate() {
                    place_frac(*h, &work, (0.55, j as f64 / k, 0.45, 1.0 / k));
                }
            } else {
                let cols = (n as f64).sqrt().ceil() as usize;
                let rows = n.div_ceil(cols);
                for (i, h) in list.iter().enumerate() {
                    let (row, col) = (i / cols, i % cols);
                    // в последнем ряду окон может быть меньше — растягиваем их на всю ширину
                    let in_row = if row == rows - 1 { n - row * cols } else { cols };
                    place_frac(*h, &work, (col as f64 / in_row as f64, row as f64 / rows as f64, 1.0 / in_row as f64, 1.0 / rows as f64));
                }
            }
        }
        other => {
            if let Some(z) = zone(other) {
                place_frac(hwnd, &work, z);
            }
        }
    }
}
