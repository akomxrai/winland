//! Раскладной док: в покое — тонкая белая линия у нижнего края, при приближении курсора
//! раскрывается в пилюлю, при уходе курсора сворачивается обратно.

use std::{
    sync::atomic::{AtomicI32, Ordering},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

const TICK: Duration = Duration::from_millis(50);
/// Курсор должен продержаться у края столько тиков, чтобы док раскрылся (отсекаем случайные «пролёты»).
const EXPAND_AFTER: u32 = 2;
/// ...и столько тиков вне дока, чтобы он свернулся (~0,4 с).
const COLLAPSE_AFTER: u32 = 8;
/// Длительность CSS-анимации сворачивания; окно сужается только после неё.
const COLLAPSE_ANIM: Duration = Duration::from_millis(280);
/// Раскрытие срабатывает у нижнего края экрана в центральной части шириной в такую долю экрана.
const HOT_ZONE_WIDTH_FRACTION: f64 = 0.5;
/// Толщина «горячей» зоны у нижнего края, логические px.
const HOT_ZONE_PX: f64 = 4.0;
/// Запас над раскрытым доком, в котором курсор всё ещё считается «рядом», логические px.
const KEEP_MARGIN_PX: f64 = 14.0;
/// Запас по бокам от реальной ширины пилюли, логические px: курсор у краёв не должен сворачивать док.
const KEEP_SIDE_PX: f64 = 48.0;
/// Пока страница дока не сообщила ширину пилюли — центральная часть экрана такой доли ширины.
const FALLBACK_WIDTH_FRACTION: f64 = 0.35;

/// Ширина пилюли дока в логических px (0 — ещё не известна). Пилюля всегда по центру экрана.
static PILL_WIDTH: AtomicI32 = AtomicI32::new(0);

/// Страница дока сообщает ширину пилюли, пока док раскрыт: она меняется вместе с числом приложений.
#[tauri::command]
pub fn dock_report_bounds(width: f64) {
    if width.is_finite() && width > 0.0 {
        PILL_WIDTH.store(width.round() as i32, Ordering::Relaxed);
    }
}

pub fn spawn(app: AppHandle) {
    crate::guard::supervise("dock-autohide", move || {
        let (mut near, mut far) = (0u32, 0u32);
        // После сворачивания док раскрывается снова только когда курсор покинул горячую зону:
        // иначе курсор, замерший у нижнего края, гонял бы док туда-сюда.
        let mut armed = true;
        let mut ticks = 0u32;
        loop {
            thread::sleep(TICK);
            ticks += 1;

            let Some(win) = app.get_webview_window("dock") else { continue };
            if crate::appbar::dock_hidden() {
                near = 0;
                far = 0;
                continue;
            }
            let Ok(Some(monitor)) = win.primary_monitor() else { continue };
            let (pos, size, scale) = (*monitor.position(), *monitor.size(), monitor.scale_factor());

            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_err() {
                continue;
            }
            let bottom = pos.y + size.height as i32;
            let expanded = crate::appbar::dock_expanded();

            // Автоскрытие выключено в настройках — док всегда раскрыт.
            if !crate::settings::dock_autohide() {
                if !expanded {
                    match crate::appbar::set_dock_expanded(&win, true) {
                        Ok(()) => {
                            let _ = app.emit("dock-state", true);
                        }
                        Err(e) => eprintln!("[dock] раскрытие: {e}"),
                    }
                }
                near = 0;
                far = 0;
                continue;
            }

            // Раскрытая зона дока (с запасом сверху) — пока курсор в ней, док остаётся.
            let dock_top = bottom - (crate::DOCK_HEIGHT * scale).round() as i32 - (KEEP_MARGIN_PX * scale).round() as i32;
            // Горизонтально — реальная ширина пилюли (подстраивается под число приложений) плюс запас.
            // Пилюля по центру экрана, поэтому достаточно одной ширины.
            let center = pos.x + size.width as i32 / 2;
            let pw = PILL_WIDTH.load(Ordering::Relaxed);
            let keep_half = if pw > 0 {
                ((pw as f64 / 2.0 + KEEP_SIDE_PX) * scale).round() as i32
            } else {
                (size.width as f64 * FALLBACK_WIDTH_FRACTION / 2.0) as i32
            };
            let (keep_l, keep_r) = (center - keep_half, center + keep_half);
            let in_keep_zone = pt.y >= dock_top && pt.y < bottom && pt.x >= keep_l && pt.x <= keep_r;

            // Горячая зона: нижний край, центральная часть экрана.
            let half = (size.width as f64 * HOT_ZONE_WIDTH_FRACTION / 2.0) as i32;
            // Горячая зона обязана целиком лежать внутри зоны удержания: всё, что раскрывает док,
            // не должно тут же его сворачивать (иначе у боковых краёв бар «прыгает»).
            let (hot_l, hot_r) = ((center - half).max(keep_l), (center + half).min(keep_r));
            let in_hot_zone = pt.y >= bottom - (HOT_ZONE_PX * scale).round() as i32
                && pt.y < bottom
                && pt.x >= hot_l
                && pt.x <= hot_r;

            if expanded {
                if in_keep_zone {
                    far = 0;
                } else {
                    far += 1;
                }
                if far >= COLLAPSE_AFTER {
                    let _ = app.emit("dock-state", false);
                    thread::sleep(COLLAPSE_ANIM);
                    if let Err(e) = crate::appbar::set_dock_expanded(&win, false) {
                        eprintln!("[dock] сворачивание: {e}");
                    }
                    far = 0;
                    near = 0;
                    armed = false;
                }
            } else {
                if !in_hot_zone {
                    armed = true;
                }
                if in_hot_zone && armed {
                    near += 1;
                } else {
                    near = 0;
                }
                if near >= EXPAND_AFTER {
                    match crate::appbar::set_dock_expanded(&win, true) {
                        Ok(()) => {
                            let _ = app.emit("dock-state", true);
                        }
                        Err(e) => eprintln!("[dock] раскрытие: {e}"),
                    }
                    near = 0;
                    far = 0;
                }
            }

            // Раз в секунду повторяем состояние: страница могла перезагрузиться, а режим игры
            // пересоздаёт окно в свёрнутом виде.
            if ticks % 20 == 0 {
                let _ = app.emit("dock-state", crate::appbar::dock_expanded());
            }
        }
    });
}
