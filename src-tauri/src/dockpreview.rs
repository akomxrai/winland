//! Предпросмотр окон при наведении на значок в доке. Миниатюры рисует DWM (`DwmRegisterThumbnail`)
//! поверх прозрачного окна `dock_preview`; страница окна рисует подписи и кнопки, а положение
//! прямоугольников сообщает командой `preview_layout`.

use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicIsize, AtomicU64, Ordering},
        Mutex, Once, PoisonError,
    },
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Dwm::{
            DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
        },
        UI::WindowsAndMessaging::{
            GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, GA_ROOTOWNER, PostMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindowAsync, GWL_EXSTYLE,
            SW_MINIMIZE, SW_RESTORE,
            WM_CLOSE, WS_EX_NOACTIVATE,
        },
    },
};

use windows::Win32::System::Threading::GetCurrentProcessId;

use crate::dock::Dock;

const LABEL: &str = "dock_preview";
/// Размеры карточки и отступы (логические px) — совпадают с `dock-preview.css`.
const CARD_W: f64 = 216.0;
const CARD_H: f64 = 168.0;
const GAP: f64 = 8.0;
const HIDE_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Serialize)]
pub struct PreviewItem {
    hwnd: isize,
    title: String,
}

static ITEMS: Mutex<Vec<PreviewItem>> = Mutex::new(Vec::new());
static THUMBS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static GEN: AtomicU64 = AtomicU64::new(0);
/// Последнее активное окно НЕ из нашего процесса: клик по карточке может сделать активным само окно предпросмотра,
/// и тогда по `GetForegroundWindow` уже не понять, было ли целевое окно на переднем плане.
static LAST_FG: AtomicIsize = AtomicIsize::new(0);
static TRACKER: Once = Once::new();

fn is_ours(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    // SAFETY: дескриптор получен от системы; для мёртвого окна вернётся 0.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

fn root_of(hwnd: HWND) -> HWND {
    // SAFETY: см. выше.
    unsafe { GetAncestor(hwnd, GA_ROOTOWNER) }
}

/// Фоновая запись «последнего чужого окна на переднем плане».
fn start_fg_tracker() {
    TRACKER.call_once(|| {
        let _ = thread::Builder::new().name("preview-fg".into()).spawn(|| loop {
            // SAFETY: чтение состояния системы.
            let fg = unsafe { GetForegroundWindow() };
            if !fg.0.is_null() && !is_ours(fg) {
                LAST_FG.store(root_of(fg).0 as isize, Ordering::Relaxed);
            }
            thread::sleep(Duration::from_millis(60));
        });
    });
}

fn clear_thumbs() {
    let old = std::mem::take(&mut *THUMBS.lock().unwrap_or_else(PoisonError::into_inner));
    for thumb in old {
        // SAFETY: идентификатор получен из `DwmRegisterThumbnail`.
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
        }
    }
}

fn hide_now(app: &AppHandle) {
    clear_thumbs();
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}

/// Окно не должно забирать фокус у приложения, на которое наведён док.
fn no_activate(win: &WebviewWindow) {
    if let Ok(h) = win.hwnd() {
        let hwnd = HWND(h.0);
        // SAFETY: дескриптор принадлежит живому окну Tauri.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
        }
    }
}

/// Показывает предпросмотр окон элемента дока `id`; `cx` — центр значка (px окна дока).
#[tauri::command]
pub async fn preview_show(app: AppHandle, dock: State<'_, Dock>, id: String, cx: f64) -> Result<(), String> {
    start_fg_tracker();
    let mut wins = dock.windows_of(&id);
    wins.truncate(5);
    GEN.fetch_add(1, Ordering::SeqCst);
    if wins.is_empty() {
        hide_now(&app);
        return Ok(());
    }
    let items: Vec<PreviewItem> = wins.iter().map(|w| PreviewItem { hwnd: w.hwnd, title: w.title.clone() }).collect();
    *ITEMS.lock().unwrap_or_else(PoisonError::into_inner) = items.clone();

    let win = crate::popup::ensure(&app, LABEL)?;
    no_activate(&win);
    let dock_win = app.get_webview_window("dock").ok_or("окно dock не найдено")?;
    let scale = dock_win.scale_factor().map_err(|e| e.to_string())?;
    let dpos = dock_win.outer_position().map_err(|e| e.to_string())?;
    let n = items.len() as f64;
    let w = ((n * CARD_W + (n + 1.0) * GAP) * scale).round();
    let h = ((CARD_H + 2.0 * GAP) * scale).round();
    win.set_size(PhysicalSize::new(w as u32, h as u32)).map_err(|e| e.to_string())?;
    let mut x = dpos.x + (cx * scale).round() as i32 - (w / 2.0) as i32;
    if let Ok(Some(m)) = app.primary_monitor() {
        let min = m.position().x + 8;
        let max = (m.position().x + m.size().width as i32 - w as i32 - 8).max(min);
        x = x.clamp(min, max);
    }
    let y = dpos.y - h as i32 + (6.0 * scale).round() as i32;
    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    let _ = app.emit("dock-preview", &items);
    win.show().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn preview_items() -> Vec<PreviewItem> {
    ITEMS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[derive(Deserialize)]
pub struct ThumbRect {
    hwnd: isize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Привязывает миниатюры окон к прямоугольникам страницы (координаты — px страницы).
#[tauri::command]
pub fn preview_layout(app: AppHandle, rects: Vec<ThumbRect>) -> Result<(), String> {
    clear_thumbs();
    let win = app.get_webview_window(LABEL).ok_or("окно предпросмотра не создано")?;
    let scale = win.scale_factor().map_err(|e| e.to_string())?;
    let dest = HWND(win.hwnd().map_err(|e| e.to_string())?.0);
    let mut ids = Vec::new();
    for r in rects {
        let src = HWND(r.hwnd as *mut c_void);
        // SAFETY: оба дескриптора — живые окна верхнего уровня; ошибка (окно закрылось) просто пропускает миниатюру.
        let Ok(thumb) = (unsafe { DwmRegisterThumbnail(dest, src) }) else { continue };
        let (bx, by, bw, bh) = (r.x * scale, r.y * scale, r.w * scale, r.h * scale);
        let (mut dw, mut dh) = (bw, bh);
        // SAFETY: `thumb` только что зарегистрирован.
        if let Ok(size) = unsafe { DwmQueryThumbnailSourceSize(thumb) } {
            if size.cx > 0 && size.cy > 0 {
                let k = (bw / size.cx as f64).min(bh / size.cy as f64);
                dw = size.cx as f64 * k;
                dh = size.cy as f64 * k;
            }
        }
        let left = (bx + (bw - dw) / 2.0).round() as i32;
        let top = (by + (bh - dh) / 2.0).round() as i32;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left, top, right: left + dw.round() as i32, bottom: top + dh.round() as i32 },
            rcSource: RECT::default(),
            opacity: 255,
            fVisible: BOOL::from(true),
            fSourceClientAreaOnly: BOOL::from(false),
        };
        // SAFETY: структура полностью инициализирована.
        unsafe {
            let _ = DwmUpdateThumbnailProperties(thumb, &props);
        }
        ids.push(thumb);
    }
    *THUMBS.lock().unwrap_or_else(PoisonError::into_inner) = ids;
    Ok(())
}

/// Курсор ушёл: скрыть через короткую паузу, если не вернулся.
#[tauri::command]
pub fn preview_hide_soon(app: AppHandle) {
    let my_gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = thread::Builder::new().name("preview-hide".into()).spawn(move || {
        thread::sleep(HIDE_DELAY);
        if GEN.load(Ordering::SeqCst) == my_gen {
            hide_now(&app);
        }
    });
}

/// Курсор над предпросмотром: отменить отложенное скрытие.
#[tauri::command]
pub fn preview_keep() {
    GEN.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
pub fn preview_hide(app: AppHandle) {
    GEN.fetch_add(1, Ordering::SeqCst);
    hide_now(&app);
}

/// Клик по карточке: если окно уже активно — свернуть его, иначе развернуть и переключиться на него.
/// Работает в отдельном потоке и через `ShowWindowAsync`: обычный `ShowWindow` ждёт ответа чужого окна,
/// и если то зависло, завис бы и интерфейс самого Winland.
#[tauri::command]
pub fn preview_activate(app: AppHandle, hwnd: isize) {
    crate::guard::trace("preview_activate");
    preview_hide(app);
    let _ = thread::Builder::new().name("preview-activate".into()).spawn(move || {
        let target = HWND(hwnd as *mut c_void);
        // SAFETY: дескриптор пришёл от нашего же списка окон; для закрывшегося окна вызовы просто ничего не делают.
        unsafe {
            let minimized = IsIconic(target).as_bool();
            let fg = GetForegroundWindow();
            // Если активно наше окно (предпросмотр/док), считаем активным то, что было активно до него.
            let current = if fg.0.is_null() || is_ours(fg) { LAST_FG.load(Ordering::Relaxed) } else { root_of(fg).0 as isize };
            if !minimized && current == root_of(target).0 as isize {
                let _ = ShowWindowAsync(target, SW_MINIMIZE);
            } else {
                if minimized {
                    let _ = ShowWindowAsync(target, SW_RESTORE);
                }
                let _ = SetForegroundWindow(target);
            }
        }
    });
}

/// Закрыть окно кнопкой на карточке (как крестик в заголовке).
#[tauri::command]
pub fn preview_close_window(app: AppHandle, hwnd: isize) {
    // SAFETY: см. `preview_activate`.
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    preview_hide(app);
}
