//! Док задач в баре: закреплённые + открытые приложения, иконки, клики.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::Duration,
};

use tauri::{AppHandle, Emitter, Manager, State};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::Shell::ShellExecuteW,
        UI::WindowsAndMessaging::{
            EnumWindows, FindWindowExW, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow,
            GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
            IsIconic, IsWindowVisible, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindowAsync,
            WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
    core::{BOOL, PCWSTR, PWSTR, w},
};

use crate::{
    apps::AppIndex,
    dock_model::{self, DockItem, Pin, WinInfo},
    icons, lnk, widgets,
};

const POLL_INTERVAL: Duration = Duration::from_millis(600);

/// Состояние, которое меняют и поток опроса, и команды.
struct Live {
    /// pid -> путь к exe (чтобы не открывать процесс на каждом опросе)
    exe_cache: HashMap<u32, Option<String>>,
    /// порядок первого появления незакреплённых приложений
    order: Vec<String>,
    last: Vec<DockItem>,
}

pub struct Dock {
    pins: Mutex<Vec<Pin>>,
    pins_file: Option<PathBuf>,
    icons: Mutex<HashMap<String, Option<String>>>,
    live: Mutex<Live>,
}

impl Dock {
    /// Загружает `%APPDATA%\winland\pinned.json`; при первом запуске создаёт его
    /// с приложениями по умолчанию (Проводник, Терминал).
    pub fn load() -> Self {
        let pins_file = std::env::var_os("APPDATA")
            .map(|a| PathBuf::from(a).join("winland").join("pinned.json"));

        let pins = match pins_file.as_ref().map(|f| (f, fs::read_to_string(f))) {
            Some((_, Ok(text))) => serde_json::from_str::<Vec<Pin>>(&text).unwrap_or_else(|e| {
                // Файл испорчен — работаем с умолчаниями, но сам файл не затираем.
                eprintln!("[dock] pinned.json не разобран: {e}");
                dock_model::default_pins()
            }),
            Some((file, Err(_))) => {
                let defaults = dock_model::default_pins();
                write_pins(file, &defaults);
                defaults
            }
            None => dock_model::default_pins(),
        };

        Self {
            pins: Mutex::new(pins),
            pins_file,
            icons: Mutex::new(HashMap::new()),
            live: Mutex::new(Live { exe_cache: HashMap::new(), order: Vec::new(), last: Vec::new() }),
        }
    }

    /// Пути закреплённых приложений (для отметки в лаунчере).
    pub fn pinned_paths(&self) -> Vec<String> {
        self.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().map(|p| p.path.clone()).collect()
    }

    fn save(&self) {
        if let Some(file) = &self.pins_file {
            write_pins(file, &self.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        }
    }

    /// Пересобирает ленту и шлёт событие `dock`, если что-то изменилось.
    pub fn refresh(&self, app: &AppHandle) -> Vec<DockItem> {
        let pins = self.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut live = self.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

        let wins = collect_windows(&mut live.exe_cache);
        let active = active_window();
        let mut order = std::mem::take(&mut live.order);
        let items: Vec<DockItem> = dock_model::build_items(&pins, &wins, active, &mut order)
            .into_iter()
            .map(|(item, _)| item)
            .collect();
        live.order = order;

        if items != live.last {
            live.last = items.clone();
            let _ = app.emit("dock", &items);
        }
        items
    }

    /// Окна одного элемента дока (для предпросмотра при наведении).
    pub fn windows_of(&self, id: &str) -> Vec<WinInfo> {
        let pins = self.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut live = self.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let wins = collect_windows(&mut live.exe_cache);
        let mut order = live.order.clone();
        let hwnds: Vec<isize> = dock_model::build_items(&pins, &wins, active_window(), &mut order)
            .into_iter()
            .find(|(item, _)| item.id == id)
            .map(|(_, h)| h)
            .unwrap_or_default();
        wins.into_iter().filter(|w| hwnds.contains(&w.hwnd)).collect()
    }

    /// Все окна приложений на экране (для раскладки окон).
    pub fn all_windows(&self) -> Vec<WinInfo> {
        let mut live = self.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        collect_windows(&mut live.exe_cache)
    }

    /// PNG иконки в Base64 (с кэшем в памяти по пути).
    fn icon(&self, path: &str) -> Option<String> {
        let key = path.to_lowercase();
        if let Some(hit) = self.icons.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key) {
            return hit.clone();
        }
        // Тяжёлая работа — вне блокировки.
        let resolved = resolve_path(path);
        let mut png = icons::png_base64(&resolved);
        let mut cacheable = true;
        if png.is_none() {
            // Файл недоступен (WindowsApps, защищённый процесс) — берём иконку у открытого окна этого приложения.
            let wins = {
                let mut live = self.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                collect_windows(&mut live.exe_cache)
            };
            let want = dock_model::file_name_lower(&resolved);
            if let Some(w) = wins.iter().find(|w| dock_model::file_name_lower(&w.exe) == want) {
                png = icons::window_png_base64(w.hwnd);
                cacheable = png.is_some();
            }
        }
        if cacheable {
            self.icons.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key, png.clone());
        }
        png
    }
}

fn write_pins(file: &Path, pins: &[Pin]) {
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(pins) {
        let _ = fs::write(file, json);
    }
}

/// Имя из PATH (`explorer.exe`, `wt.exe`) -> полный путь; остальное возвращается как есть.
fn resolve_path(path: &str) -> String {
    if path.contains(['\\', '/']) {
        return path.to_string();
    }
    let found = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(path))
            .find(|candidate| candidate.is_file())
    });
    found.map_or_else(|| path.to_string(), |p| p.to_string_lossy().into_owned())
}

/// Имя процесса для сопоставления с окнами: из `.exe` напрямую, из `.lnk` — по цели ярлыка.
fn exe_of(path: &str) -> Option<String> {
    let lower = path.to_lowercase();
    if lower.ends_with(".exe") {
        return Some(dock_model::file_name(path).to_string());
    }
    if lower.ends_with(".lnk") {
        let target = lnk::target_path(&fs::read(path).ok()?)?;
        if target.to_lowercase().ends_with(".exe") {
            let name = dock_model::file_name(&target).to_string();
            // Discord/Slack и др. запускаются через Update.exe, а окно принадлежит другому exe —
            // тогда сопоставляем по имени ярлыка.
            if matches!(name.to_lowercase().as_str(), "update.exe" | "squirrel.exe" | "launcher.exe") {
                return None;
            }
            return Some(name);
        }
    }
    None
}

/// Запуск через оболочку (`ShellExecuteW "open"`): работает для `.exe`, `.lnk`, алиасов (`wt.exe`)
/// и имён из PATH. Для `.exe` рабочая папка — каталог самого файла (нужно Steam, Telegram и т.п.).
fn launch(path: &str) -> Result<(), String> {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let file = wide(path);

    let p = Path::new(path);
    let dir: Option<Vec<u16>> = if path.to_lowercase().ends_with(".exe") && p.is_absolute() {
        p.parent().map(|d| wide(&d.to_string_lossy()))
    } else {
        None // у .lnk рабочая папка берётся из самого ярлыка
    };

    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    // По документации значение > 32 — успех, иначе код ошибки.
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("не удалось запустить «{path}» (ShellExecuteW: код {code})"))
    }
}

// ---------- перечисление окон ----------

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = unsafe { &mut *(lparam.0 as *mut Vec<isize>) };
    list.push(hwnd.0 as isize);
    true.into()
}

pub(crate) fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(handle);
        res.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

/// Путь к exe окна с учётом UWP: у окон в `ApplicationFrameHost` реальный процесс — у дочернего CoreWindow.
pub(crate) fn window_exe(hwnd: HWND) -> Option<String> {
    let pid = window_pid(hwnd);
    if pid == 0 {
        return None;
    }
    let mut exe = exe_path(pid)?;
    if dock_model::file_name_lower(&exe) == "applicationframehost.exe" {
        let core = unsafe { FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) };
        if let Ok(core) = core {
            let real = window_pid(core);
            if real != 0 && real != pid {
                if let Some(e) = exe_path(real) {
                    exe = e;
                }
            }
        }
    }
    Some(exe)
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub(crate) fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut std::ffi::c_void,
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

/// Видимые «настоящие» окна приложений в порядке Z (верхнее первым).
fn collect_windows(exe_cache: &mut HashMap<u32, Option<String>>) -> Vec<WinInfo> {
    let mut handles: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut handles as *mut Vec<isize> as isize));
    }

    let own_pid = std::process::id();
    let mut seen_pids = Vec::new();
    let mut out = Vec::new();

    for raw in handles {
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let app_window = ex & WS_EX_APPWINDOW.0 != 0;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && !app_window {
                continue; // всплывающие панели, трей-окна и т.п.
            }
            // окна-владельцы (диалоги, всплывашки) — не отдельные приложения
            if !app_window && GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                continue;
            }
            if GetWindowTextLengthW(hwnd) == 0 {
                continue;
            }
            if is_cloaked(hwnd) {
                continue; // скрытые окна UWP / другого рабочего стола
            }
            if matches!(class_name(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
                continue;
            }

            let mut pid = window_pid(hwnd);
            if pid == own_pid || pid == 0 {
                continue;
            }

            // UWP-приложения живут в ApplicationFrameHost: реальный процесс — у дочернего CoreWindow.
            let mut exe = cached_exe(exe_cache, pid);
            if exe.as_deref().is_some_and(|e| dock_model::file_name_lower(e) == "applicationframehost.exe") {
                if let Ok(core) = FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) {
                    let real_pid = window_pid(core);
                    if real_pid != 0 && real_pid != pid {
                        pid = real_pid;
                        exe = cached_exe(exe_cache, pid);
                    }
                }
            }
            let Some(exe) = exe else { continue };
            seen_pids.push(pid);

            let mut title = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut title);
            out.push(WinInfo {
                hwnd: raw,
                exe,
                title: String::from_utf16_lossy(&title[..n.max(0) as usize]),
            });
        }
    }

    exe_cache.retain(|pid, _| seen_pids.contains(pid));
    out
}

fn cached_exe(cache: &mut HashMap<u32, Option<String>>, pid: u32) -> Option<String> {
    cache.entry(pid).or_insert_with(|| exe_path(pid)).clone()
}

/// Активное окно не нашего процесса (после клика по бару фокус у нас), 0 — если оно свёрнуто.
fn active_window() -> isize {
    let raw = widgets::last_external();
    if raw == 0 {
        return 0;
    }
    let hwnd = HWND(raw as *mut std::ffi::c_void);
    if unsafe { IsIconic(hwnd).as_bool() } { 0 } else { raw }
}

pub fn spawn_poller(app: AppHandle) {
    crate::guard::supervise("dock-poller", move || {
        loop {
            let dock = app.state::<Dock>();
            dock.refresh(&app);
            thread::sleep(POLL_INTERVAL);
        }
    });
}

// ---------- команды ----------

#[tauri::command]
pub async fn dock_items(app: AppHandle, dock: State<'_, Dock>) -> Result<Vec<DockItem>, String> {
    Ok(dock.refresh(&app))
}

#[tauri::command]
pub async fn dock_icon(dock: State<'_, Dock>, path: String) -> Result<Option<String>, String> {
    Ok(dock.icon(&path))
}

/// Клик по иконке: не запущено — запускаем; активно — сворачиваем; иначе разворачиваем и фокусируем.
#[tauri::command]
pub async fn dock_activate(app: AppHandle, dock: State<'_, Dock>, id: String) -> Result<(), String> {
    crate::guard::trace(&format!("dock_activate {id}"));
    // `async`: команда идёт не в главном потоке, а `ShowWindowAsync` не ждёт ответа чужого окна —
    // иначе зависшее приложение подвесило бы весь интерфейс Winland.
    let pins = dock.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let (item, hwnds) = {
        let mut live = dock.live.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let wins = collect_windows(&mut live.exe_cache);
        let active = active_window();
        let mut order = live.order.clone();
        dock_model::build_items(&pins, &wins, active, &mut order)
            .into_iter()
            .find(|(i, _)| i.id == id)
            .ok_or("элемент дока не найден")?
    };

    if hwnds.is_empty() {
        launch(&item.path)?;
    } else {
        let active = active_window();
        unsafe {
            if active != 0 && hwnds.contains(&active) {
                let _ = ShowWindowAsync(HWND(active as *mut std::ffi::c_void), SW_MINIMIZE);
            } else {
                let target = HWND(hwnds[0] as *mut std::ffi::c_void);
                if IsIconic(target).as_bool() {
                    let _ = ShowWindowAsync(target, SW_RESTORE);
                }
                let _ = SetForegroundWindow(target);
            }
        }
    }
    dock.refresh(&app);
    Ok(())
}

/// Для запущенного приложения ищем его ярлык в меню «Пуск» (путь к exe может меняться при обновлениях,
/// например у Discord), иначе закрепляем полный путь к exe.
fn prefer_shortcut(index: &AppIndex, name: &str, path: &str) -> (String, String) {
    if !path.to_lowercase().ends_with(".exe") {
        return (name.to_string(), path.to_string());
    }
    let exe = dock_model::file_name_lower(path);
    let stem = exe.trim_end_matches(".exe").to_string();
    for entry in index.query(&stem) {
        if entry.path.to_lowercase().ends_with(".lnk")
            && exe_of(&entry.path).is_some_and(|e| e.to_lowercase() == exe)
        {
            return (entry.name, entry.path);
        }
    }
    (name.to_string(), path.to_string())
}

/// Закрепить / открепить. Возвращает новое состояние («закреплено»).
#[tauri::command]
pub fn dock_toggle_pin(
    app: AppHandle,
    dock: State<Dock>,
    index: State<AppIndex>,
    name: String,
    path: String,
) -> Result<bool, String> {
    let now_pinned = {
        let mut pins = dock.pins.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Открепление: совпадение по пути (в т.ч. если закреплён ярлык этого exe).
        let exe_here = exe_of(&path);
        let found = pins.iter().position(|p| {
            p.path.eq_ignore_ascii_case(&path)
                || (exe_here.is_some() && p.exe.as_deref().zip(exe_here.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
        });
        if let Some(i) = found {
            pins.remove(i);
            false
        } else {
            let (name, path) = prefer_shortcut(&index, &name, &path);
            let exe = exe_of(&path);
            pins.push(Pin { name, path, exe });
            true
        }
    };
    dock.save();
    dock.refresh(&app);
    Ok(now_pinned)
}
