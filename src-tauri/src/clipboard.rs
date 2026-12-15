//! История буфера обмена: текст, списки файлов и скриншоты (PrtScn, Win+Shift+S).
//! Фоновый поток следит за номером буфера (`GetClipboardSequenceNumber`) и забирает новое содержимое.
//! Приватность: история живёт только в этой сессии (текст — в памяти, картинки — в кэш-папке, которая
//! очищается при запуске), а содержимое, помеченное менеджерами паролей как скрытое, не записывается.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    io::Cursor,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::Engine;
use image::{DynamicImage, ImageFormat};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};
use windows::{
    Win32::{
        Foundation::{HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::w,
};

const LABEL: &str = "clipboard";
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// Сколько записей храним (закреплённые не вытесняются).
const MAX_TEXT: usize = 80;
const MAX_IMAGES: usize = 20;
/// Слишком большой текст не записываем.
const MAX_TEXT_CHARS: usize = 200_000;
/// Слишком большие картинки (в пикселях) пропускаем, чтобы не раздувать память.
const MAX_PIXELS: u64 = 40_000_000;

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIB: u32 = 8;

static PAUSED: AtomicBool = AtomicBool::new(false);

/// Глобальная комбинация открытия истории буфера.
pub fn hotkey() -> Shortcut {
    crate::hotkeys::combo("clipboard")
        .and_then(|text| text.parse().ok())
        .unwrap_or_else(|| Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyV))
}

#[derive(Clone, Serialize)]
pub struct Item {
    id: u64,
    /// "text" | "files" | "image"
    kind: &'static str,
    text: Option<String>,
    /// JPEG-миниатюра в виде data URL (для картинок).
    thumb: Option<String>,
    width: u32,
    height: u32,
    /// Мс с начала эпохи.
    time: u64,
    pinned: bool,
    #[serde(skip)]
    hash: u64,
    #[serde(skip)]
    path: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct View {
    items: Vec<Item>,
    paused: bool,
}

pub struct ClipState {
    items: Mutex<Vec<Item>>,
    next_id: AtomicU64,
    dir: Option<PathBuf>,
    hidden_by_blur: Mutex<Option<Instant>>,
}

impl ClipState {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        let dir = cache_dir.map(|d| d.join("clipboard"));
        if let Some(d) = &dir {
            let _ = std::fs::remove_dir_all(d); // история — только на время сессии
            let _ = std::fs::create_dir_all(d);
        }
        ClipState { items: Mutex::new(Vec::new()), next_id: AtomicU64::new(1), dir, hidden_by_blur: Mutex::new(None) }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

// ---------- доступ к буферу ----------

struct ClipGuard;
impl Drop for ClipGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Буфер может быть занят другой программой — пробуем несколько раз.
/// Для записи нужно окно-владелец: с `None` `EmptyClipboard` обнуляет владельца, и `SetClipboardData` отказывает.
fn open_clipboard(owner: Option<HWND>) -> Option<ClipGuard> {
    for _ in 0..8 {
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return Some(ClipGuard);
        }
        thread::sleep(Duration::from_millis(25));
    }
    None
}

unsafe fn read_global(format: u32) -> Option<Vec<u8>> {
    let handle = unsafe { GetClipboardData(format) }.ok()?;
    if handle.is_invalid() {
        return None;
    }
    let global = HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(global) };
    let ptr = unsafe { GlobalLock(global) };
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) }.to_vec();
    unsafe {
        let _ = GlobalUnlock(global);
    }
    Some(bytes)
}

fn available(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

enum Captured {
    Text(String),
    Files(String),
    /// PNG-байты исходной картинки.
    Image(Vec<u8>),
}

fn capture() -> Option<Captured> {
    let _guard = open_clipboard(None)?;
    unsafe {
        // Менеджеры паролей помечают такие данные — их в историю не пишем.
        let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if exclude != 0 && available(exclude) {
            return None;
        }

        if available(CF_UNICODETEXT) {
            if let Some(bytes) = read_global(CF_UNICODETEXT) {
                let units: Vec<u16> =
                    bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
                let text = String::from_utf16_lossy(&units);
                if !text.trim().is_empty() {
                    return Some(Captured::Text(text));
                }
            }
        }

        if available(CF_HDROP) {
            if let Ok(h) = GetClipboardData(CF_HDROP) {
                let drop = HDROP(h.0);
                let count = DragQueryFileW(drop, u32::MAX, None);
                let mut names = Vec::new();
                for i in 0..count.min(50) {
                    let len = DragQueryFileW(drop, i, None) as usize;
                    let mut buf = vec![0u16; len + 1];
                    let n = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                    names.push(String::from_utf16_lossy(&buf[..n.min(buf.len())]));
                }
                if !names.is_empty() {
                    return Some(Captured::Files(names.join("\n")));
                }
            }
        }

        // Современные программы (Ножницы, браузеры) кладут «PNG»; PrtScn — только DIB.
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        if png_format != 0 && available(png_format) {
            if let Some(bytes) = read_global(png_format) {
                if !bytes.is_empty() {
                    return Some(Captured::Image(bytes));
                }
            }
        }
        if available(CF_DIB) {
            if let Some(dib) = read_global(CF_DIB) {
                return dib_to_png(&dib).map(Captured::Image);
            }
        }
    }
    None
}

/// DIB (заголовок + пиксели) → PNG. Альфа-канал у снимков экрана часто нулевой, поэтому делаем картинку непрозрачной.
fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes([dib[o], dib[o + 1], dib[o + 2], dib[o + 3]]);
    let header = u32_at(0) as usize;
    let bit_count = u16::from_le_bytes([dib[14], dib[15]]) as u32;
    let compression = u32_at(16);
    let clr_used = u32_at(32);
    let mut offset = 14 + header;
    if compression == 3 && header == 40 {
        offset += 12; // маски каналов BI_BITFIELDS
    }
    if bit_count <= 8 {
        offset += (if clr_used != 0 { clr_used } else { 1 << bit_count }) as usize * 4;
    }
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&(offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    let img = image::load_from_memory_with_format(&bmp, ImageFormat::Bmp).ok()?;
    let mut rgba = img.to_rgba8();
    for px in rgba.pixels_mut() {
        px.0[3] = 255;
    }
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(rgba).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).ok()?;
    Some(out)
}

// ---------- история ----------

fn push(app: &AppHandle, captured: Captured) {
    let state = app.state::<ClipState>();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let item = match captured {
        Captured::Text(text) => {
            if text.chars().count() > MAX_TEXT_CHARS {
                return;
            }
            let hash = hash_bytes(text.as_bytes());
            Item { id, kind: "text", text: Some(text), thumb: None, width: 0, height: 0, time: now_ms(), pinned: false, hash, path: None }
        }
        Captured::Files(text) => {
            let hash = hash_bytes(text.as_bytes()) ^ 0xF11E;
            Item { id, kind: "files", text: Some(text), thumb: None, width: 0, height: 0, time: now_ms(), pinned: false, hash, path: None }
        }
        Captured::Image(png) => {
            let hash = hash_bytes(&png);
            // Повторная копия той же картинки — просто поднимаем наверх.
            if bump_existing(&state, hash) {
                let _ = app.emit("clipboard-changed", ());
                return;
            }
            let Ok(img) = image::load_from_memory(&png) else { return };
            let (width, height) = (img.width(), img.height());
            if (width as u64) * (height as u64) > MAX_PIXELS {
                return;
            }
            let mut jpg = Vec::new();
            let thumb = DynamicImage::ImageRgb8(img.thumbnail(380, 240).to_rgb8());
            if thumb.write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg).is_err() {
                return;
            }
            let thumb_url = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&jpg));
            let Some(dir) = &state.dir else { return };
            let path = dir.join(format!("{id}.png"));
            if std::fs::write(&path, &png).is_err() {
                return;
            }
            Item { id, kind: "image", text: None, thumb: Some(thumb_url), width, height, time: now_ms(), pinned: false, hash, path: Some(path) }
        }
    };

    {
        let mut items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Дубликат: убираем старую запись (закреплённость сохраняем), новая встаёт наверх.
        let mut pinned = false;
        if let Some(pos) = items.iter().position(|i| i.hash == item.hash) {
            let old = items.remove(pos);
            pinned = old.pinned;
            if old.path != item.path {
                if let Some(p) = &old.path {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let mut item = item;
        item.pinned = pinned;
        items.insert(0, item);
        evict(&mut items);
    }
    let _ = app.emit("clipboard-changed", ());
}

/// Если такая картинка уже есть — переносит её наверх и сообщает `true`.
fn bump_existing(state: &ClipState, hash: u64) -> bool {
    let mut items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(pos) = items.iter().position(|i| i.hash == hash) {
        let mut it = items.remove(pos);
        it.time = now_ms();
        items.insert(0, it);
        true
    } else {
        false
    }
}

fn evict(items: &mut Vec<Item>) {
    for (kind_is_image, limit) in [(false, MAX_TEXT), (true, MAX_IMAGES)] {
        loop {
            let count = items.iter().filter(|i| (i.kind == "image") == kind_is_image && !i.pinned).count();
            if count <= limit {
                break;
            }
            // Самая старая незакреплённая запись этого типа (вектор — от новых к старым).
            let Some(pos) = items.iter().rposition(|i| (i.kind == "image") == kind_is_image && !i.pinned) else { break };
            let old = items.remove(pos);
            if let Some(p) = old.path {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Запускает слежение за буфером.
pub fn spawn(app: AppHandle) {
    crate::guard::supervise("clipboard", move || {
        let mut last = 0u32;
        loop {
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != last {
                last = seq;
                if !PAUSED.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(80)); // даём владельцу дозаписать все форматы
                    // Битое содержимое буфера не должно ронять слежение.
                    if let Some(c) = std::panic::catch_unwind(capture).ok().flatten() {
                        push(&app, c);
                    }
                }
            }
            thread::sleep(Duration::from_millis(400));
        }
    });
}

// ---------- запись в буфер ----------

unsafe fn put(format: u32, data: &[u8]) -> Result<(), String> {
    let global = unsafe { GlobalAlloc(GMEM_MOVEABLE, data.len()) }.map_err(|e| e.to_string())?;
    let ptr = unsafe { GlobalLock(global) };
    if ptr.is_null() {
        return Err("не удалось заблокировать память".into());
    }
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len());
        let _ = GlobalUnlock(global);
        SetClipboardData(format, Some(HANDLE(global.0))).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn set_text(owner: Option<HWND>, text: &str) -> Result<(), String> {
    let _guard = open_clipboard(owner).ok_or("буфер обмена занят другой программой")?;
    let bytes: Vec<u8> = text.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect();
    unsafe {
        EmptyClipboard().map_err(|e| e.to_string())?;
        put(CF_UNICODETEXT, &bytes)
    }
}

fn set_image(owner: Option<HWND>, path: &PathBuf) -> Result<(), String> {
    let png = std::fs::read(path).map_err(|e| e.to_string())?;
    let rgba = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);

    // 32-битный DIB снизу вверх, порядок каналов BGRA.
    let mut dib = Vec::with_capacity(40 + w * h * 4);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(w as i32).to_le_bytes());
    dib.extend_from_slice(&(h as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    let raw = rgba.as_raw();
    for row in (0..h).rev() {
        for x in 0..w {
            let p = (row * w + x) * 4;
            dib.extend_from_slice(&[raw[p + 2], raw[p + 1], raw[p], raw[p + 3]]);
        }
    }

    let _guard = open_clipboard(owner).ok_or("буфер обмена занят другой программой")?;
    unsafe {
        EmptyClipboard().map_err(|e| e.to_string())?;
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        if png_format != 0 {
            let _ = put(png_format, &png);
        }
        put(CF_DIB, &dib)
    }
}

// ---------- команды ----------

fn view(state: &ClipState) -> View {
    let items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut out: Vec<Item> = items.iter().filter(|i| i.pinned).cloned().collect();
    out.extend(items.iter().filter(|i| !i.pinned).cloned());
    View { items: out, paused: PAUSED.load(Ordering::Relaxed) }
}

#[tauri::command]
pub fn clipboard_list(state: State<ClipState>) -> View {
    view(&state)
}

#[tauri::command]
pub async fn clipboard_copy(app: AppHandle, id: u64) -> Result<(), String> {
    let (kind, text, path) = {
        let state = app.state::<ClipState>();
        let items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let it = items.iter().find(|i| i.id == id).ok_or("запись уже удалена")?;
        (it.kind, it.text.clone(), it.path.clone())
    };
    // Окно-владелец буфера: окно бара живёт всегда.
    let owner = app.get_webview_window("bar").and_then(|w| w.hwnd().ok());
    match kind {
        "image" => set_image(owner, &path.ok_or("файл картинки не найден")?)?,
        _ => set_text(owner, &text.unwrap_or_default())?,
    }
    hide_clipboard(app).await;
    Ok(())
}

#[tauri::command]
pub fn clipboard_delete(app: AppHandle, state: State<ClipState>, id: u64) -> View {
    {
        let mut items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(pos) = items.iter().position(|i| i.id == id) {
            if let Some(p) = items.remove(pos).path {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let _ = app.emit("clipboard-changed", ());
    view(&state)
}

#[tauri::command]
pub fn clipboard_pin(app: AppHandle, state: State<ClipState>, id: u64) -> View {
    {
        let mut items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(it) = items.iter_mut().find(|i| i.id == id) {
            it.pinned = !it.pinned;
        }
    }
    let _ = app.emit("clipboard-changed", ());
    view(&state)
}

/// Очищает историю, кроме закреплённых записей.
#[tauri::command]
pub fn clipboard_clear(app: AppHandle, state: State<ClipState>) -> View {
    {
        let mut items = state.items.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        items.retain(|i| {
            if !i.pinned {
                if let Some(p) = &i.path {
                    let _ = std::fs::remove_file(p);
                }
            }
            i.pinned
        });
    }
    let _ = app.emit("clipboard-changed", ());
    view(&state)
}

#[tauri::command]
pub fn clipboard_set_paused(state: State<ClipState>, paused: bool) -> View {
    PAUSED.store(paused, Ordering::Relaxed);
    view(&state)
}

// ---------- окно ----------

/// Скрывать окно при потере фокуса.
pub fn init(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let handle = app.clone();
    let w = win.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
                *handle.state::<ClipState>().hidden_by_blur.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
        }
    });
}

/// Показать/скрыть историю. Окно может создаваться на лету — вызывать не из синхронной команды.
pub fn toggle(app: &AppHandle) -> Result<(), String> {
    let win = crate::popup::ensure(app, LABEL)?;
    if win.is_visible().map_err(|e| e.to_string())? {
        return win.hide().map_err(|e| e.to_string());
    }
    let just_hidden = app
        .state::<ClipState>()
        .hidden_by_blur
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if just_hidden {
        return Ok(());
    }

    // По центру основного монитора, сразу под баром.
    let monitor = app.primary_monitor().map_err(|e| e.to_string())?.ok_or("основной монитор не найден")?;
    let scale = monitor.scale_factor();
    let size = win.outer_size().map_err(|e| e.to_string())?;
    let x = monitor.position().x + (monitor.size().width as i32 - size.width as i32) / 2;
    let bar_bottom = match app.get_webview_window("bar") {
        Some(bar) => {
            let p = bar.outer_position().map_err(|e| e.to_string())?;
            let s = bar.outer_size().map_err(|e| e.to_string())?;
            p.y + s.height as i32
        }
        None => monitor.position().y + (crate::BAR_HEIGHT * scale).round() as i32,
    };
    // У окна свой внешний отступ 8px — вычитаем.
    let y = bar_bottom - (8.0 * scale).round() as i32;

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_always_on_top(true).map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_clipboard(app: AppHandle) -> Result<(), String> {
    toggle(&app)
}

#[tauri::command]
pub async fn hide_clipboard(app: AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}
